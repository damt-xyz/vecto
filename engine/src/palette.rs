//! Palette inference: exact unique colours for small crisp palettes, otherwise k-means++ in Oklab
//! over (optionally edge-excluded) samples, followed by an agglomerative merge of perceptually
//! close clusters in automatic mode.

use crate::color::Lab;
use crate::image::Image;
use crate::options::Params;
use crate::par::{Cancel, Cancelled};
use crate::segmentation::OPAQUE;
use std::collections::{HashMap, HashSet};

const TARGET_SAMPLES: i32 = 120_000;
const EDGE_CHANNEL_DELTA: i32 = 24;

// Light tints: Oklab packs the near-white colours tight (cream #fff6e8, white and pale blue
// #f1f6ff are 0.031-0.034 apart), so the merge thresholds melt distinct pastel fills into one
// near-white. A large flat light fill (one exact colour holding at least TINT_SHARE of the
// sampled pixels, lightness at least TINT_MIN_L) is a deliberate colour: two such tints at least
// TINT_APART apart keep their own palette entries. JPEG ringing and anti-aliasing never pile that
// many pixels on one exact colour, and dark noise is excluded by the lightness gate.
const TINT_SHARE: f64 = 0.005;
const TINT_MIN_SAMPLES: i64 = 64;
const TINT_MIN_L: f32 = 0.85;
const TINT_APART: f64 = 0.025;

#[derive(Clone, Copy)]
struct Sample {
    color: Lab,
    weight: i64,
}

/// Returns the palette centres and the light tints that anchor it.
pub fn build(img: &Image, p: &Params, ct: Cancel) -> Result<(Vec<Lab>, Vec<Lab>), Cancelled> {
    if p.exact_palette
        && let Some(exact) = try_exact(img, p.kmeans_k as usize)
    {
        return Ok((exact, Vec::new()));
    }
    let samples = collect_samples(img, p.exclude_edge_samples, ct)?;
    if samples.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let tints = light_tints(&samples);
    let k = (p.kmeans_k as usize).min(samples.len());
    let (mut centers, weights) = kmeans(&samples, k, p.seed, ct)?;
    if p.merge_clusters {
        centers = merge_close(centers, &weights, p.merge_threshold, &tints);
    }
    Ok((centers, tints))
}

/// Exact light colours that fill a large flat area, heaviest first.
fn light_tints(samples: &[Sample]) -> Vec<Lab> {
    let total: i64 = samples.iter().map(|s| s.weight).sum();
    let min = TINT_MIN_SAMPLES.max((total as f64 * TINT_SHARE) as i64);
    let mut light: Vec<Sample> = samples.iter().filter(|s| s.weight >= min && s.color.l >= TINT_MIN_L).copied().collect();
    light.sort_by_key(|s| std::cmp::Reverse(s.weight));
    light.into_iter().map(|s| s.color).collect()
}

/// Per colour, the index of the heaviest light tint (`tints` is heaviest first) that lies within
/// `TINT_APART` and nearest to it, or -1.
pub fn anchor_tints(colors: &[Lab], tints: &[Lab]) -> Vec<i32> {
    let mut anchor = vec![-1; colors.len()];
    for t in (0..tints.len()).rev() {
        let mut best = None;
        let mut bd = TINT_APART * TINT_APART;
        for (c, color) in colors.iter().enumerate() {
            let d = color.dist_sq(&tints[t]) as f64;
            if d <= bd {
                bd = d;
                best = Some(c);
            }
        }
        if let Some(c) = best {
            anchor[c] = t as i32; // heavier tints come later and win
        }
    }
    anchor
}

/// Two colours anchored by distinct light tints must not merge.
pub fn tints_apart(ta: i32, tb: i32, tints: &[Lab]) -> bool {
    ta >= 0 && tb >= 0 && tints[ta as usize].dist_sq(&tints[tb as usize]) as f64 >= TINT_APART * TINT_APART
}

#[inline]
pub fn key(px: &[u8], i: usize) -> u32 {
    (px[i] as u32) << 16 | (px[i + 1] as u32) << 8 | px[i + 2] as u32
}

fn lab_of(key: u32) -> Lab {
    Lab::from_rgb((key >> 16) as u8, (key >> 8) as u8, key as u8)
}

fn try_exact(img: &Image, cap: usize) -> Option<Vec<Lab>> {
    let px = &img.pixels;
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    for i in (0..px.len()).step_by(4) {
        if px[i + 3] >= OPAQUE && seen.insert(key(px, i)) {
            order.push(key(px, i));
            if order.len() > cap {
                return None;
            }
        }
    }
    Some(order.into_iter().map(lab_of).collect())
}

/// Unique colours with how often they occur: collapses flat artwork to a handful of points.
fn collect_samples(img: &Image, exclude_edges: bool, ct: Cancel) -> Result<Vec<Sample>, Cancelled> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let (mut opaque, mut flat) = (0i32, 0i32);
    for y in 0..h {
        ct.check()?;
        for x in 0..w {
            if px[(y * w + x) * 4 + 3] >= OPAQUE {
                opaque += 1;
                if exclude_edges && !is_edge(img, x, y) {
                    flat += 1;
                }
            }
        }
    }
    // if almost everything is gradient (photos), edge exclusion would starve the sampler
    let flat_only = exclude_edges && flat >= opaque / 4;
    let eligible = if flat_only { flat } else { opaque };
    if eligible == 0 {
        return Ok(Vec::new());
    }
    let stride = (eligible / TARGET_SAMPLES).max(1);
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut histogram: Vec<(u32, i64)> = Vec::new(); // in first-seen order
    let mut n = 0;
    for y in 0..h {
        ct.check()?;
        for x in 0..w {
            let i = (y * w + x) * 4;
            if px[i + 3] < OPAQUE || (flat_only && is_edge(img, x, y)) {
                continue;
            }
            n += 1;
            if (n - 1) % stride != 0 {
                continue;
            }
            let k = key(px, i);
            let slot = *at.entry(k).or_insert_with(|| {
                histogram.push((k, 0));
                histogram.len() - 1
            });
            histogram[slot].1 += 1;
        }
    }
    Ok(histogram.into_iter().map(|(k, weight)| Sample { color: lab_of(k), weight }).collect())
}

/// Does the pixel differ clearly from one of its four neighbours?
#[inline]
pub fn is_edge(img: &Image, x: usize, y: usize) -> bool {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let i = (y * w + x) * 4;
    let differs = |j: usize| (0..3).any(|c| (px[j + c] as i32 - px[i + c] as i32).abs() > EDGE_CHANNEL_DELTA);
    (x > 0 && differs(i - 4)) || (x + 1 < w && differs(i + 4)) || (y > 0 && differs(i - w * 4)) || (y + 1 < h && differs(i + w * 4))
}

fn kmeans(pts: &[Sample], k: usize, seed: i32, ct: Cancel) -> Result<(Vec<Lab>, Vec<i64>), Cancelled> {
    let mut rng = XorShift::new(seed);
    let mut centers = vec![Lab::default(); k];

    // k-means++ seeding (weight-aware roulette)
    centers[0] = pts[(rng.next_f64() * pts.len() as f64) as usize].color;
    let mut min_dist: Vec<f32> = pts.iter().map(|p| p.color.dist_sq(&centers[0])).collect();
    for c in 1..k {
        let mut total = 0f64;
        for (p, d) in pts.iter().zip(&min_dist) {
            total += (d * p.weight as f32) as f64;
        }
        let r = rng.next_f64() * total;
        let mut pick = pts.len() - 1;
        let mut acc = 0f64;
        for (i, (p, d)) in pts.iter().zip(&min_dist).enumerate() {
            acc += (d * p.weight as f32) as f64;
            if acc >= r {
                pick = i;
                break;
            }
        }
        centers[c] = pts[pick].color;
        for (p, d) in pts.iter().zip(&mut min_dist) {
            *d = d.min(p.color.dist_sq(&centers[c]));
        }
    }

    // Lloyd iterations
    let mut assign = vec![usize::MAX; pts.len()];
    let mut weights = vec![0i64; k];
    let mut sums = vec![[0f64; 3]; k];
    for _ in 0..48 {
        ct.check()?;
        let mut changed = false;
        weights.fill(0);
        sums.fill([0.0; 3]);
        let mut far_idx = 0;
        let mut far_dist = -1f32;
        for (i, p) in pts.iter().enumerate() {
            let (best, bd) = nearest(&p.color, &centers);
            if assign[i] != best {
                assign[i] = best;
                changed = true;
            }
            let wf = p.weight as f32;
            weights[best] += p.weight;
            sums[best][0] += (p.color.l * wf) as f64;
            sums[best][1] += (p.color.a * wf) as f64;
            sums[best][2] += (p.color.b * wf) as f64;
            if bd > far_dist {
                far_dist = bd;
                far_idx = i;
            }
        }
        for c in 0..k {
            if weights[c] == 0 {
                centers[c] = pts[far_idx].color;
                changed = true;
                continue;
            }
            let n = weights[c] as f64;
            centers[c] = Lab { l: (sums[c][0] / n) as f32, a: (sums[c][1] / n) as f32, b: (sums[c][2] / n) as f32 };
        }
        if !changed {
            break;
        }
    }
    Ok((centers, weights))
}

/// Index of the nearest centre (the first one on a tie) and its squared distance.
#[inline]
pub fn nearest(lab: &Lab, centers: &[Lab]) -> (usize, f32) {
    let mut best = 0;
    let mut bd = f32::MAX;
    for (c, center) in centers.iter().enumerate() {
        let d = lab.dist_sq(center);
        if d < bd {
            bd = d;
            best = c;
        }
    }
    (best, bd)
}

fn merge_close(mut labs: Vec<Lab>, counts: &[i64], threshold: f64, tints: &[Lab]) -> Vec<Lab> {
    let mut weights: Vec<f64> = counts.iter().map(|&c| c.max(1) as f64).collect();
    let mut anchors = anchor_tints(&labs, tints);
    let t2 = threshold * threshold;
    while labs.len() > 1 {
        let mut best = f64::MAX;
        let (mut bi, mut bj) = (0, 0);
        for i in 0..labs.len() {
            for j in i + 1..labs.len() {
                if tints_apart(anchors[i], anchors[j], tints) {
                    continue;
                }
                let d = labs[i].dist_sq(&labs[j]) as f64;
                if d < best {
                    (best, bi, bj) = (d, i, j);
                }
            }
        }
        if best > t2 {
            break;
        }
        // the merged cluster keeps the heavier (lower-index) tint anchor
        if anchors[bi] < 0 || (anchors[bj] >= 0 && anchors[bj] < anchors[bi]) {
            anchors[bi] = anchors[bj];
        }
        anchors.remove(bj);
        let (wi, wj) = (weights[bi], weights[bj]);
        let tw = wi + wj;
        let mix = |a: f32, b: f32| ((a as f64 * wi + b as f64 * wj) / tw) as f32;
        labs[bi] = Lab { l: mix(labs[bi].l, labs[bj].l), a: mix(labs[bi].a, labs[bj].a), b: mix(labs[bi].b, labs[bj].b) };
        weights[bi] = tw;
        labs.remove(bj);
        weights.remove(bj);
    }
    labs
}

struct XorShift(u64);

impl XorShift {
    fn new(seed: i32) -> Self {
        XorShift((seed as u32 as u64).wrapping_mul(2654435761).wrapping_add(1))
    }
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 as u32 as f64 / 4294967296.0
    }
}
