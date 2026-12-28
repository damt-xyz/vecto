//! Palette inference. Exact unique colours for small crisp palettes. Otherwise two steps: the
//! picture's solid colours, each of which really fills an area, are kept exactly as they are; what
//! remains (soft edges, shading, texture) is grouped with k-means++ in Oklab.

use crate::color::Lab;
use crate::image::{Image, Rgba};
use crate::options::Params;
use crate::par::{self, Cancel, Cancelled};
use crate::segmentation::OPAQUE;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

const TARGET_SAMPLES: usize = 120_000;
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
pub fn build(img: &Image, edges: &[bool], p: &Params, taken: &[Lab], ct: Cancel) -> Result<Palette, Cancelled> {
    let cap = p.max_colors as usize;
    if p.exact_palette
        && let Some(exact) = try_exact(img, cap)
    {
        return Ok(Palette { centers: exact.into_iter().map(Center::from).collect(), to_solid: 1.0 });
    }
    let (samples, busy) = collect_samples(img, p.exclude_edge_samples.then_some(edges), ct)?;
    if samples.is_empty() {
        return Ok(Palette { centers: Vec::new(), to_solid: 1.0 });
    }
    let (mut solids, clean) = if busy { (Vec::new(), false) } else { solid_colors(&samples, ct)? };
    let to_solid = match (p.exclude_edge_samples, clean) {
        // the shades of soft edges are among the groups: they belong to the colours beside them
        (false, _) => 1.0,
        (_, true) => TO_SOLID,
        (_, false) => TO_NOISY_SOLID,
    };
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
    if p.exclude_edge_samples && !busy {
        add_thin_colors(img, edges, &mut centers, taken, cap, ct)?;
    }
    Ok(Palette { centers, to_solid })
}

/// Oklab distance from every known colour at which the colour of thin lines counts as one of its own.
const THIN_DIST: f32 = 0.12;
/// Mixtures of two known colours lie this close to the line between them.
const THIN_MIXTURE: f32 = 0.05;
/// Fewest pixels of it, and one per this many of the picture.
const THIN_MIN: usize = 12;
const THIN_PER_PIXELS: usize = 20_000;

/// Every pixel of a line up to about three pixels wide lies at an edge, so its colour is missing
/// from the flat samples, and the line would vanish. This looks at the edge pixels that are no
/// mixture of their neighbours, but the crest of something thin, and adds the colours found there
/// that no known colour explains. Thin lines rarely reach their full colour, so the strongest tenth
/// of the pixels stands for it.
fn add_thin_colors(img: &Image, edges: &[bool], centers: &mut Vec<Center>, taken: &[Lab], cap: usize, ct: Cancel) -> Result<(), Cancelled> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let known: Vec<Lab> = centers.iter().map(|c| c.lab).chain(taken.iter().copied()).collect();
    if known.is_empty() || centers.len() >= cap {
        return Ok(());
    }
    let distance = |c: &Lab, known: &[Lab]| nearest(c, known).1;
    let color = |i: usize| Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
    // an edge pixel shows a mixture of two of its neighbours; the crest of a thin line stands out
    // from all of them, or is like some and unlike the others
    let is_mixture = |i: usize, c: &Lab| {
        let (x, y) = (i % w, i / w);
        let mut around = [Lab::default(); 9];
        let mut n = 0;
        for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                around[n] = color(yy * w + xx);
                n += 1;
            }
        }
        let unlike = |o: &Lab| o.dist_sq(c) > square(THIN_MIXTURE);
        (0..n).any(|p| unlike(&around[p]) && (p + 1..n).any(|q| unlike(&around[q]) && c.off_line(&around[p], &around[q]) < square(THIN_MIXTURE / 2.0)))
    };
    let crests = par::map(h, ct, |y| {
        (y * w..(y + 1) * w)
            .filter(|&i| edges[i] && px[i * 4 + 3] >= OPAQUE)
            .map(|i| (i, color(i)))
            .filter(|(i, c)| distance(c, &known) >= square(THIN_DIST) && !is_mixture(*i, c))
            .collect::<Vec<_>>()
    })?;
    let mut crests: Vec<(usize, Lab)> = crests.concat();
    let least = THIN_MIN.max(w * h / THIN_PER_PIXELS);
    let mut known = known;
    while crests.len() >= least && centers.len() < cap {
        let mut by_distance: Vec<(f32, usize)> = crests.iter().map(|(i, c)| (distance(c, &known), *i)).collect();
        by_distance.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let strongest = color(by_distance[crests.len() / 20].1);
        // of the strongest ones, those of one colour
        let mut rgb = [0f64; 3];
        let mut n = 0f64;
        for &(_, i) in &by_distance[..crests.len().div_ceil(10)] {
            if color(i).dist_sq(&strongest) <= square(THIN_DIST / 2.0) {
                for (c, sum) in rgb.iter_mut().enumerate() {
                    *sum += px[i * 4 + c] as f64;
                }
                n += 1.0;
            }
        }
        let found = rounded(rgb.map(|v| v / n));
        let lab = Lab::of(found);
        let before = crests.len();
        crests.retain(|(_, c)| c.dist_sq(&lab) >= square(THIN_DIST) && !known.iter().any(|k| c.off_line(k, &lab) < square(THIN_MIXTURE)));
        if before - crests.len() >= least {
            centers.push(Center { lab, solid: Some(found) });
        }
        known.push(lab);
    }
    Ok(())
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
    // sorted by lightness, so only a narrow slice can be near a colour
    let mut by_light: Vec<Sample> = samples.iter().filter(|s| s.level > 0).copied().collect();
    by_light.sort_by(|a, b| a.color.l.total_cmp(&b.color.l).then(a.rgb.cmp(&b.rgb)));
    let samples = &by_light;
    let slice = |mid: &Lab, r: f32| samples.partition_point(|s| s.color.l < mid.l - r)..samples.partition_point(|s| s.color.l <= mid.l + r);
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by_key(|&i| (Reverse(samples[i].level), samples[i].rgb));
    let mut taken = vec![false; samples.len()];
    let mut found: Vec<Solid> = Vec::new();
    let mut tried = 0;
    for &i in &order {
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
            let r = radius(mid);
            core.clear();
            core.extend(slice(&mid, r).filter(|&j| !taken[j] && samples[j].color.dist_sq(&mid) <= square(r)));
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
        let shell: i64 = slice(&mid, SHELL * radius(mid))
            .filter(|&j| {
                let d = samples[j].color.dist_sq(&mid);
                !taken[j] && d > inner && d <= outer
            })
            .map(|j| samples[j].level)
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

/// Unique colours with how often they occur: collapses flat artwork to a handful of points. With
/// `edges`, pixels at edges are left out, unless the picture is busy, almost all edges: that is
/// the second result.
fn collect_samples(img: &Image, edges: Option<&[bool]>, ct: Cancel) -> Result<(Vec<Sample>, bool), Cancelled> {
    let w = img.width;
    let px = &img.pixels;
    let opaque = |i: &usize| px[i * 4 + 3] >= OPAQUE;
    let counts = par::map(img.height, ct, |y| {
        let row = || (y * w..(y + 1) * w).filter(opaque);
        (row().count(), edges.map_or(0, |e| row().filter(|&i| !e[i]).count()))
    })?;
    let (all, flat) = counts.iter().fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
    // a photo would starve the sampler
    let busy = edges.is_some() && flat < all / 4;
    let edges = edges.filter(|_| !busy);
    let eligible = if edges.is_some() { flat } else { all };
    if eligible == 0 {
        return Ok((Vec::new(), busy));
    }
    let stride = (eligible / TARGET_SAMPLES).max(1);
    // every stride-th eligible pixel in reading order; each row knows how many came before it
    let mut before = Vec::with_capacity(counts.len());
    let mut n = 0;
    for c in &counts {
        before.push(n);
        n += if edges.is_some() { c.1 } else { c.0 };
    }
    let picks = par::map(img.height, ct, |y| {
        (y * w..(y + 1) * w)
            .filter(opaque)
            .filter(|&i| edges.is_none_or(|e| !e[i]))
            .enumerate()
            .filter(|(k, _)| (before[y] + k) % stride == 0)
            .map(|(_, i)| (key(px, i * 4), is_level(img, i % w, y)))
            .collect::<Vec<_>>()
    })?;
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut histogram: Vec<Sample> = Vec::new(); // in first-seen order
    for (rgb, level) in picks.into_iter().flatten() {
        let slot = *at.entry(rgb).or_insert_with(|| {
            histogram.push(Sample { rgb, color: lab_of(rgb), weight: 0, level: 0 });
            histogram.len() - 1
        });
        histogram[slot].weight += 1;
        histogram[slot].level += level as i64;
    }
    Ok((histogram, busy))
}

/// Is the picture level here: no slope across the pixel, left to right or top to bottom?
fn is_level(img: &Image, x: usize, y: usize) -> bool {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let i = (y * w + x) * 4;
    let even = |a: usize, b: usize| (0..3).all(|c| (px[a + c] as i32 - px[b + c] as i32).abs() <= LEVEL_DELTA);
    (x == 0 || x + 1 == w || even(i - 4, i + 4)) && (y == 0 || y + 1 == h || even(i - w * 4, i + w * 4))
}

/// Per pixel: does it differ clearly from one of its four neighbours?
pub fn edge_mask(img: &Image, ct: Cancel) -> Result<Vec<bool>, Cancelled> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let mut mask = vec![false; w * h];
    par::rows(&mut mask, w, ct, |y, row| {
        for (x, m) in row.iter_mut().enumerate() {
            let i = (y * w + x) * 4;
            let differs = |j: usize| (0..3).any(|c| (px[j + c] as i32 - px[i + c] as i32).abs() > EDGE_CHANNEL_DELTA);
            *m = (x > 0 && differs(i - 4)) || (x + 1 < w && differs(i + 4)) || (y > 0 && differs(i - w * 4)) || (y + 1 < h && differs(i + w * 4));
        }
    })?;
    Ok(mask)
}

/// Points one thread assigns at a time.
const BLOCK: usize = 4096;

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
        let blocks = par::map(pts.len().div_ceil(BLOCK), ct, |b| {
            let part = b * BLOCK..pts.len().min((b + 1) * BLOCK);
            let mut near = Vec::with_capacity(BLOCK);
            let mut sum = vec![(0i64, [0f64; 3]); k];
            for p in &pts[part] {
                let (best, bd) = nearest(&p.color, &centers);
                near.push((best, bd));
                let wf = p.weight as f32;
                let s = &mut sum[best];
                s.0 += p.weight;
                s.1 = [s.1[0] + (p.color.l * wf) as f64, s.1[1] + (p.color.a * wf) as f64, s.1[2] + (p.color.b * wf) as f64];
            }
            (near, sum)
        })?;
        for (b, (near, sum)) in blocks.into_iter().enumerate() {
            for (j, (best, bd)) in near.into_iter().enumerate() {
                let i = b * BLOCK + j;
                changed |= assign[i] != best;
                assign[i] = best;
                if bd > far_dist {
                    far_dist = bd;
                    far_idx = i;
                }
            }
            for (c, (n, s)) in sum.into_iter().enumerate() {
                weights[c] += n;
                for j in 0..3 {
                    sums[c][j] += s[j];
                }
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
