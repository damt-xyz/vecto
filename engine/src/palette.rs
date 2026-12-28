//! Palette inference. Exact unique colours for small crisp palettes. Otherwise two steps: the
//! picture's solid colours, each of which really fills an area, are kept exactly as they are; what
//! remains (soft edges, shading, texture) is grouped with k-means++ in Oklab.

use crate::color::Lab;
use crate::image::{Image, Rgba};
use crate::options::Params;
use crate::par::{Cancel, Cancelled};
use crate::segmentation::OPAQUE;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

const TARGET_SAMPLES: i32 = 120_000;
const EDGE_CHANNEL_DELTA: i32 = 24;
/// Largest difference (levels) between the two neighbours on opposite sides of a pixel in a level
/// area. Noise mostly stays below it; the flank of a soft shadow, however even its rings, does not.
const LEVEL_DELTA: i32 = 3;

/// Largest number of groups for what no solid colour explains.
const MAX_GROUPS: usize = 16;

/// Smallest share of the flat pixels a solid colour holds, and fewest samples of it.
const SOLID_SHARE: f64 = 0.002;
const SOLID_MIN_SAMPLES: i64 = 64;
/// Oklab radius of a solid colour: JPEG noise on a flat area stays within it. Near black a few RGB
/// levels span more, so there it is the distance of [`SOLID_LEVELS`] levels.
const SOLID_RADIUS: f32 = 0.012;
const SOLID_LEVELS: u8 = 3;
/// A solid colour stands out: it holds this many times the pixels of the shell around it (up to
/// [`SHELL`] radii). A soft fade or shading spreads its pixels evenly along a line, which puts as
/// many in the shell as in the core.
const SOLID_PEAK: f64 = 1.5;
const SHELL: f32 = 2.2;
/// Two solid colours this far apart (Oklab, and levels of the largest channel) are two colours.
const SOLID_APART: f32 = 0.025;
const SOLID_APART_LEVELS: i32 = 6;
/// A picture made of solid colours has at least this share of its flat pixels in them. In a photo or
/// a page of fades a few shades may stand out by chance; they are not colours of their own.
const SOLID_PICTURE: f64 = 0.4;
/// A solid colour is pure when one exact colour makes up this share of it: an even fill, without
/// noise. It counts whatever lies around it, and in any picture.
const PURE_SHARE: f64 = 0.6;
/// Most frequent exact colours tried as the middle of a solid colour.
const SOLID_CANDIDATES: usize = 192;

#[derive(Clone, Copy)]
struct Sample {
    rgb: u32,
    color: Lab,
    weight: i64,
    /// How many of them lie in a level area: only those can make a solid colour.
    level: i64,
}

/// A colour to label pixels with.
#[derive(Clone, Copy, Debug)]
pub struct Center {
    pub lab: Lab,
    /// Set for a solid colour of the picture, which is drawn exactly like this.
    pub solid: Option<Rgba>,
}

pub struct Palette {
    /// Solid colours first, largest first.
    pub centers: Vec<Center>,
    /// How much of the merge distance counts between a solid colour and another one.
    pub to_solid: f64,
}

impl From<Lab> for Center {
    fn from(lab: Lab) -> Center {
        Center { lab, solid: None }
    }
}

/// `taken`: colours that are spoken for (they stand in for gradients) and need no entry.
pub fn build(img: &Image, p: &Params, taken: &[Lab], ct: Cancel) -> Result<Palette, Cancelled> {
    let cap = p.max_colors as usize;
    if p.exact_palette
        && let Some(exact) = try_exact(img, cap)
    {
        return Ok(Palette { centers: exact.into_iter().map(Center::from).collect(), to_solid: 1.0 });
    }
    let (samples, flat) = collect_samples(img, p.exclude_edge_samples, ct)?;
    if samples.is_empty() {
        return Ok(Palette { centers: Vec::new(), to_solid: 1.0 });
    }
    let (mut solids, clean) = if flat { solid_colors(&samples, ct)? } else { (Vec::new(), false) };
    let to_solid = if clean { TO_SOLID } else { TO_NOISY_SOLID };
    if !p.merge_clusters && solids.len() >= cap {
        // a fixed number of colours that is smaller than the picture's own: the best compromise
        solids.clear();
    }
    solids.truncate(cap);
    let rest: Vec<Sample> =
        samples.iter().filter(|s| !solids.iter().any(|c| c.lab.dist_sq(&s.color) <= square(radius(c.lab)))).copied().collect();
    let groups = if p.merge_clusters { (cap - solids.len()).min(MAX_GROUPS) } else { cap - solids.len() };
    let k = groups.min(rest.len());
    let (groups, weights) = if k == 0 { (Vec::new(), Vec::new()) } else { kmeans(&rest, k, p.seed, ct)? };
    let mut centers = solids;
    if p.merge_clusters {
        merge_close(&mut centers, groups, &weights, p.merge_threshold, to_solid);
        let near = square((p.merge_threshold * TO_SOLID) as f32);
        centers.retain(|c| taken.iter().all(|t| t.dist_sq(&c.lab) > near));
    } else {
        centers.extend(groups.into_iter().map(Center::from));
    }
    Ok(Palette { centers, to_solid })
}

fn square(v: f32) -> f32 {
    v * v
}

/// How far JPEG noise carries a pixel from its solid colour.
fn radius(c: Lab) -> f32 {
    // lightness of neutral greys: the distance a few levels make there
    static LEVELS: std::sync::LazyLock<[(f32, f32); 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|v| {
            let grey = |v: usize| Lab::from_rgb(v as u8, v as u8, v as u8);
            let (a, b) = (grey(v), grey((v + SOLID_LEVELS as usize).min(255)));
            (a.l, a.dist_sq(&b).sqrt())
        })
    });
    let at = LEVELS.partition_point(|g| g.0 < c.l).min(255);
    LEVELS[at].1.clamp(SOLID_RADIUS, SOLID_APART)
}

/// Are two solid colours too much alike to be two?
pub fn same_solid(a: &Center, b: &Center) -> bool {
    let (Some(p), Some(q)) = (a.solid, b.solid) else { return false };
    let levels = [(p.r, q.r), (p.g, q.g), (p.b, q.b)].iter().map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
    a.lab.dist_sq(&b.lab) < square(SOLID_APART.max(radius(a.lab) + radius(b.lab))) || levels < SOLID_APART_LEVELS
}

/// The colours that fill whole areas of the picture, largest first. Each is the mean of a tight
/// group of exact colours (one, on a clean picture) that clearly stands out from its surroundings.
/// Also returns whether the picture is clean.
fn solid_colors(samples: &[Sample], ct: Cancel) -> Result<(Vec<Center>, bool), Cancelled> {
    let total: i64 = samples.iter().map(|s| s.weight).sum();
    let least = SOLID_MIN_SAMPLES.max((total as f64 * SOLID_SHARE) as i64);
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by_key(|&i| Reverse(samples[i].level));
    let mut taken = vec![false; samples.len()];
    let mut found: Vec<Solid> = Vec::new();
    let mut tried = 0;
    for &i in &order {
        if samples[i].level == 0 {
            break;
        }
        if taken[i] {
            continue;
        }
        ct.check()?;
        tried += 1;
        if tried > SOLID_CANDIDATES {
            break;
        }
        // the middle of the group around the candidate
        let mut mid = samples[i].color;
        let mut core = Vec::new();
        let mut rgb = [0f64; 3];
        for _ in 0..2 {
            let r2 = square(radius(mid));
            core.clear();
            core.extend((0..samples.len()).filter(|&j| !taken[j] && samples[j].color.dist_sq(&mid) <= r2));
            let mut n = 0f64;
            rgb = [0.0; 3];
            for s in core.iter().map(|&j| &samples[j]) {
                let w = s.level as f64;
                n += w;
                for (c, shift) in [16, 8, 0].into_iter().enumerate() {
                    rgb[c] += (s.rgb >> shift & 255) as f64 * w;
                }
            }
            if n == 0.0 {
                break;
            }
            rgb = rgb.map(|v| v / n);
            mid = Lab::of(rounded(rgb));
        }
        let mass: i64 = core.iter().map(|&j| samples[j].level).sum();
        let (inner, outer) = (square(radius(mid)), square(SHELL * radius(mid)));
        let shell: i64 = samples
            .iter()
            .enumerate()
            .filter(|(j, s)| {
                let d = s.color.dist_sq(&mid);
                !taken[*j] && d > inner && d <= outer
            })
            .map(|(_, s)| s.level)
            .sum();
        // tried once, whatever comes of it
        taken[i] = true;
        let purity = samples[i].level as f64 / mass as f64;
        if mass < least || (purity < PURE_SHARE && (mass as f64) < SOLID_PEAK * shell as f64) {
            continue;
        }
        let center = Center { lab: mid, solid: Some(rounded(rgb)) };
        if found.iter().any(|f| same_solid(&f.center, &center)) {
            continue;
        }
        for &j in &core {
            taken[j] = true;
        }
        found.push(Solid { mass, purity, center });
    }
    let mass: i64 = found.iter().map(|f| f.mass).sum();
    if (mass as f64) < SOLID_PICTURE * total as f64 {
        found.retain(|f| f.purity >= PURE_SHARE);
    }
    found.sort_by_key(|f| Reverse(f.mass));
    // the picture is clean, not compressed, when its solid colours are pure; white and black don't
    // tell: noise is cut off there, so they look pure either way
    let grey = |c: Rgba| (c.r as i32 + c.g as i32 + c.b as i32) / 3;
    let telling: Vec<f64> = found.iter().filter(|f| f.center.solid.is_some_and(|c| (6..250).contains(&grey(c)))).map(|f| f.purity).collect();
    let clean = telling.iter().sum::<f64>() >= PURE_SHARE * telling.len() as f64;
    Ok((found.into_iter().map(|f| f.center).collect(), clean))
}

/// A solid colour on trial: the pixels in its core and the share of its most frequent exact colour.
struct Solid {
    mass: i64,
    purity: f64,
    center: Center,
}

fn rounded(rgb: [f64; 3]) -> Rgba {
    let c = rgb.map(|v| v.round_ties_even() as u8);
    Rgba::opaque(c[0], c[1], c[2])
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

/// Unique colours with how often they occur: collapses flat artwork to a handful of points. Also
/// returns whether only flat pixels were counted.
fn collect_samples(img: &Image, exclude_edges: bool, ct: Cancel) -> Result<(Vec<Sample>, bool), Cancelled> {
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
        return Ok((Vec::new(), false));
    }
    let stride = (eligible / TARGET_SAMPLES).max(1);
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut histogram: Vec<Sample> = Vec::new(); // in first-seen order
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
                histogram.push(Sample { rgb: k, color: lab_of(k), weight: 0, level: 0 });
                histogram.len() - 1
            });
            histogram[slot].weight += 1;
            histogram[slot].level += is_level(img, x, y) as i64;
        }
    }
    Ok((histogram, flat_only))
}

/// Is the picture level here: no slope across the pixel, left to right or top to bottom?
fn is_level(img: &Image, x: usize, y: usize) -> bool {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let i = (y * w + x) * 4;
    let even = |a: usize, b: usize| (0..3).all(|c| (px[a + c] as i32 - px[b + c] as i32).abs() <= LEVEL_DELTA);
    (x == 0 || x + 1 == w || even(i - 4, i + 4)) && (y == 0 || y + 1 == h || even(i - w * 4, i + w * 4))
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

/// Joining a solid colour, which does not move, carries a group all the way; two groups meet in the
/// middle. So on a clean picture a group must be this much closer to a solid colour to join it. On
/// a compressed one the shades around a solid colour are its own noise.
const TO_SOLID: f64 = 0.65;
const TO_NOISY_SOLID: f64 = 0.8;

/// Unites the closest colours until all are at least `threshold` apart (Oklab), and appends what is
/// left of the groups to the solid colours. A solid colour never moves and never disappears.
fn merge_close(centers: &mut Vec<Center>, groups: Vec<Lab>, counts: &[i64], threshold: f64, to_solid: f64) {
    let solids = centers.len();
    let mut weights: Vec<f64> = vec![0.0; solids];
    weights.extend(counts.iter().map(|&c| c.max(1) as f64));
    centers.extend(groups.into_iter().map(Center::from));
    loop {
        let mut best = f64::MAX;
        let (mut bi, mut bj) = (0, 0);
        for i in 0..centers.len() {
            for j in solids.max(i + 1)..centers.len() {
                let reach = if i < solids { to_solid } else { 1.0 };
                let d = centers[i].lab.dist_sq(&centers[j].lab) as f64 / (reach * reach);
                if d < best {
                    (best, bi, bj) = (d, i, j);
                }
            }
        }
        if best > threshold * threshold {
            return;
        }
        if bi >= solids {
            let (wi, wj) = (weights[bi], weights[bj]);
            let tw = wi + wj;
            let mix = |a: f32, b: f32| ((a as f64 * wi + b as f64 * wj) / tw) as f32;
            let (a, b) = (centers[bi].lab, centers[bj].lab);
            centers[bi].lab = Lab { l: mix(a.l, b.l), a: mix(a.a, b.a), b: mix(a.b, b.b) };
            weights[bi] = tw;
        }
        centers.remove(bj);
        weights.remove(bj);
    }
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
