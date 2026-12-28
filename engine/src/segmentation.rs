//! From colours to regions: nearest palette colour per pixel, anti-aliasing fringes handed to the
//! two colours they blend, small specks absorbed, connected components.

use crate::color::Lab;
use crate::image::Image;
use crate::math;
use crate::palette::{is_edge, nearest};
use crate::par::{self, Cancel, Cancelled};
use std::collections::HashMap;

/// Alpha from which a pixel counts as opaque.
pub const OPAQUE: u8 = 128;

pub struct Regions {
    /// 4-connected component per pixel; -1 = transparent.
    pub id: Vec<i32>,
    pub palette: Vec<i32>,
    pub area: Vec<i32>,
}

impl Regions {
    pub fn count(&self) -> usize {
        self.area.len()
    }
}

/// Nearest centre per pixel; -1 = transparent.
pub fn label(img: &Image, centers: &[Lab], ct: Cancel) -> Result<Vec<i32>, Cancelled> {
    let w = img.width;
    let mut labels = vec![-1i32; w * img.height];
    if centers.is_empty() {
        return Ok(labels);
    }
    par::rows(&mut labels, w, ct, |y, row| {
        let line = &img.pixels[y * w * 4..(y + 1) * w * 4];
        // flat art repeats the previous colour nearly everywhere
        let mut last = ([0u8; 3], -1i32);
        for (l, p) in row.iter_mut().zip(line.chunks_exact(4)) {
            if p[3] < OPAQUE {
                continue;
            }
            if last.1 < 0 || last.0 != p[..3] {
                last = ([p[0], p[1], p[2]], nearest(&Lab::from_rgb(p[0], p[1], p[2]), centers).0 as i32);
            }
            *l = last.1;
        }
    })?;
    Ok(labels)
}

/// Colours closer than this (Oklab) are told apart by their surroundings, not pixel by pixel.
const CLOSE: f32 = 0.06;
/// Such a pixel is certain on its own only this near to its colour.
const CERTAIN: f32 = 0.005;
/// Half the side of the window that decides about the others.
const SETTLE_RADIUS: usize = 2;

/// Two solid colours can be so close that noise on one of them reaches the other: JPEG ringing
/// around letters on a dark panel flickers between two dark greys. Pixels that don't clearly show
/// their colour take the one nearest to the mean of the pixels of all those close colours around
/// them, which averages the noise away and leaves real edges where they are.
pub fn settle_close(img: &Image, labels: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<(), Cancelled> {
    let near: Vec<Vec<usize>> =
        centers.iter().map(|a| (0..centers.len()).filter(|&b| a.dist_sq(&centers[b]) < CLOSE * CLOSE).collect()).collect();
    if near.iter().all(|n| n.len() < 2) {
        return Ok(());
    }
    let (w, h) = (img.width, img.height);
    let color = |i: usize| Lab::from_rgb(img.pixels[i * 4], img.pixels[i * 4 + 1], img.pixels[i * 4 + 2]);
    let src = labels.to_vec();
    par::rows(labels, w, ct, |y, row| {
        for (x, l) in row.iter_mut().enumerate() {
            let i = y * w + x;
            if *l < 0 || near[*l as usize].len() < 2 || color(i).dist_sq(&centers[*l as usize]) < CERTAIN * CERTAIN {
                continue;
            }
            let group = &near[*l as usize];
            let (mut sum, mut n) = ([0f32; 3], 0f32);
            for yy in y.saturating_sub(SETTLE_RADIUS)..=(y + SETTLE_RADIUS).min(h - 1) {
                for xx in x.saturating_sub(SETTLE_RADIUS)..=(x + SETTLE_RADIUS).min(w - 1) {
                    let j = yy * w + xx;
                    if src[j] >= 0 && (src[j] == *l || group.contains(&(src[j] as usize))) {
                        let c = color(j);
                        sum = [sum[0] + c.l, sum[1] + c.a, sum[2] + c.b];
                        n += 1.0;
                    }
                }
            }
            let mean = Lab { l: sum[0] / n, a: sum[1] / n, b: sum[2] / n };
            let mut best = f32::MAX;
            for &c in group {
                let d = mean.dist_sq(&centers[c]);
                if d < best {
                    best = d;
                    *l = c as i32;
                }
            }
        }
    })
}

/// Neighbourhood radius for spotting the two colours a fringe pixel blends.
const FRINGE_RADIUS: i32 = 1;
/// Largest Oklab distance from the A-B segment for a pixel to count as a blend.
const FRINGE_MAX_RESIDUAL: f32 = 0.08;

/// Relabels anti-aliasing fringes: a pixel whose colour is a blend of two other palette colours A
/// and B often sits closest to a third centre C, so soft edges trace as long thin slivers of C,
/// too big for [`absorb_small`] to eat. When the pixel's Oklab colour lies close to the segment
/// between the centres of A and B (and closer to it than to its own centre), it is relabelled to A
/// or B, depending on which side of the sRGB midpoint it projects to: anti-aliasing blends in gamma
/// sRGB, and an Oklab-side decision sends partly-dark edge pixels to the light side, so thin dark
/// lines lose ink. Reads a snapshot, so the pass is deterministic in parallel. Relabels into a
/// colour are dropped when they would wash out its palette colour (see [`washes_out`]).
pub fn relabel_fringe(img: &Image, labels: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<(), Cancelled> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let max_r2 = FRINGE_MAX_RESIDUAL * FRINGE_MAX_RESIDUAL;
    let rgb: Vec<[f32; 3]> = centers.iter().map(lab_to_rgb).collect();
    let src = &*labels;
    let mut to = vec![-1i32; src.len()];
    par::rows(&mut to, w, ct, |y, row| {
        for x in 0..w {
            let i = y * w + x;
            let c = src[i];
            if c < 0 {
                continue;
            }
            const SPAN: usize = (2 * FRINGE_RADIUS + 1) as usize;
            let mut nb = [0i32; SPAN * SPAN];
            let mut n = 0;
            for dy in -FRINGE_RADIUS..=FRINGE_RADIUS {
                let yy = y as i32 + dy;
                if yy < 0 || yy >= h as i32 {
                    continue;
                }
                for dx in -FRINGE_RADIUS..=FRINGE_RADIUS {
                    let xx = x as i32 + dx;
                    if xx < 0 || xx >= w as i32 {
                        continue;
                    }
                    let l = src[yy as usize * w + xx as usize];
                    if l < 0 || l == c || nb[..n].contains(&l) {
                        continue;
                    }
                    nb[n] = l;
                    n += 1;
                }
            }
            if n < 2 {
                continue;
            }
            let pi = i * 4;
            let p = Lab::from_rgb(px[pi], px[pi + 1], px[pi + 2]);
            let dc = p.dist_sq(&centers[c as usize]);
            let (mut best_r, mut best_l) = (f32::MAX, -1);
            for a in 0..n {
                for b in a + 1..n {
                    let (ca, cb) = (&centers[nb[a] as usize], &centers[nb[b] as usize]);
                    let (ux, uy, uz) = (cb.l - ca.l, cb.a - ca.a, cb.b - ca.b);
                    let uu = ux * ux + uy * uy + uz * uz;
                    if uu < 1e-9 {
                        continue;
                    }
                    let t = ((p.l - ca.l) * ux + (p.a - ca.a) * uy + (p.b - ca.b) * uz) / uu;
                    if t <= 0.0 || t >= 1.0 {
                        continue;
                    }
                    let (qx, qy, qz) = (ca.l + t * ux - p.l, ca.a + t * uy - p.a, ca.b + t * uz - p.b);
                    let r = qx * qx + qy * qy + qz * qz;
                    if r < best_r {
                        best_r = r;
                        // the side is decided in gamma sRGB, or in Oklab when the two centres are
                        // indistinguishable in sRGB
                        let (ra, rb) = (&rgb[nb[a] as usize], &rgb[nb[b] as usize]);
                        let (sx, sy, sz) = (rb[0] - ra[0], rb[1] - ra[1], rb[2] - ra[2]);
                        let ss = sx * sx + sy * sy + sz * sz;
                        let mut ts = t;
                        if ss > 1e-6 {
                            ts = ((px[pi] as f32 - ra[0]) * sx + (px[pi + 1] as f32 - ra[1]) * sy + (px[pi + 2] as f32 - ra[2]) * sz) / ss;
                        }
                        best_l = if ts < 0.5 { nb[a] } else { nb[b] };
                    }
                }
            }
            if best_l >= 0 && best_r <= max_r2 && best_r < dc {
                row[x] = best_l;
            }
        }
    })?;
    keep_solid_regions(img, src, &mut to, centers);
    let blocked = washes_out(img, src, &to, centers.len());
    for (l, &t) in labels.iter_mut().zip(&to) {
        if t >= 0 && !blocked[t as usize] {
            *l = t;
        }
    }
    Ok(())
}

/// Keeps the fringe candidates of solid regions: a region whose pixels mostly sit on its own
/// palette colour and that holds only a handful of candidates is a real fill (e.g. the overlap of
/// two translucent shapes, whose colour genuinely is a blend of its neighbours), not an
/// anti-aliasing ring, and relabelling its few near-colour pixels cuts thin overlaps apart.
fn keep_solid_regions(img: &Image, src: &[i32], to: &mut [i32], centers: &[Lab]) {
    const CORE_DIST: f32 = 0.03;
    const KEEP_DIST: f32 = 0.08;
    const MAX_CAND: usize = 16;
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let dist = |i: usize, c: i32| Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]).dist_sq(&centers[c as usize]);
    let mut seen = vec![false; src.len()];
    let mut stack = Vec::new();
    let mut region = Vec::new();
    for s in 0..src.len() {
        if to[s] < 0 || seen[s] {
            continue;
        }
        let c = src[s];
        region.clear();
        stack.push(s);
        seen[s] = true;
        let (mut core, mut cand) = (0, 0);
        while let Some(i) = stack.pop() {
            region.push(i);
            if to[i] >= 0 {
                cand += 1;
            }
            if dist(i, c) < CORE_DIST * CORE_DIST {
                core += 1;
            }
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if !seen[j] && src[j] == c {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x < w - 1 {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y < h - 1 {
                visit(i + w);
            }
        }
        if 2 * core >= region.len() && 50 * cand <= region.len() && cand <= MAX_CAND {
            for &i in &region {
                if to[i] >= 0 && dist(i, c) < KEEP_DIST * KEEP_DIST {
                    to[i] = -1;
                }
            }
        }
    }
}

/// Per label: would the fringe pixels relabelled into it wash out its palette colour? That colour
/// is the mean of the label's flat pixels while they make up at least 1/50 of it, else the mean of
/// all its pixels. Fringe pixels are edge pixels, so on small bold text relabelling the ring into
/// the ink pushes the flat share under 1/50 and the ink turns grey. Such labels keep their fringes.
fn washes_out(img: &Image, src: &[i32], to: &[i32], nc: usize) -> Vec<bool> {
    let w = img.width;
    let mut count = vec![0i32; nc];
    let mut flat = vec![0i32; nc];
    let mut added = vec![0i32; nc];
    for i in 0..src.len() {
        if src[i] < 0 {
            continue;
        }
        let l = src[i] as usize;
        count[l] += 1;
        if !is_edge(img, i % w, i / w) {
            flat[l] += 1;
        }
        if to[i] >= 0 {
            added[to[i] as usize] += 1;
        }
    }
    (0..nc).map(|l| flat[l] >= (count[l] / 50).max(1) && flat[l] < ((count[l] + added[l]) / 50).max(1)).collect()
}

/// Oklab back to sRGB channels in 0-255 (Björn Ottosson's public-domain inverse).
pub fn lab_to_rgb(lab: &Lab) -> [f32; 3] {
    let l_ = lab.l + 0.3963377774f32 * lab.a + 0.2158037573f32 * lab.b;
    let m_ = lab.l - 0.1055613458f32 * lab.a - 0.0638541728f32 * lab.b;
    let s_ = lab.l - 0.0894841775f32 * lab.a - 1.2914855480f32 * lab.b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.0767416621f32 * l - 3.3077115913f32 * m + 0.2309699292f32 * s;
    let g = -1.2684380046f32 * l + 2.6097574011f32 * m - 0.3413193965f32 * s;
    let b = -0.0041960863f32 * l - 0.7034186147f32 * m + 1.7076147010f32 * s;
    [r, g, b].map(|v| linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0)
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        return v * 12.92;
    }
    // v^(1/2.4) = (v^(1/12))^5, the same on every platform
    let r = math::root(v as f64, 12);
    1.055 * (r * r * r * r * r) as f32 - 0.055
}

/// Colour distance (Oklab) at which a neighbour of a speck counts half as much as an identical one.
const LIKENESS: f32 = 0.03;
/// Transparency next to a speck counts like a colour this far away.
const VOID_DISTANCE: f32 = 0.15;

/// Repeatedly relabels regions smaller than `min_area` to a neighbour; this eats anti-aliasing
/// fringes and dust. The longest shared border wins, weighted by how alike the colours are: a
/// near-white crumb of JPEG noise between white and blue belongs to the white, while a fringe
/// halfway between two colours goes to the longer side. Without `colors` only the border counts.
/// The target can be transparency (-1),
/// which deletes the speck, but only when the region really borders transparent pixels: the image
/// edge is never mistaken for transparency. A region with no border inside the image falls back
/// to -1.
pub fn absorb_small(labels: &mut [i32], w: usize, h: usize, min_area: i32, colors: Option<&[Lab]>, ct: Cancel) -> Result<(), Cancelled> {
    const PASSES: i32 = 10;
    if min_area <= 1 {
        return Ok(());
    }
    // Per pass, the pixels that changed (pixel, before, after). A pass is a pure function of the
    // labels, so once one undoes the previous one the rest just repeat that 2-cycle and the final
    // labels are known without running them.
    let mut log: Vec<(u32, i32, i32)> = Vec::new();
    let mut prev: Vec<(u32, i32, i32)> = Vec::new();
    // border tallies in first-seen order (ties go to the first-seen neighbour)
    let mut nb: Vec<(i32, i32)> = Vec::new();
    for pass in 0..PASSES {
        ct.check()?;
        let seg = components(labels, w, h);
        let rc = seg.count();
        let mut small: Vec<usize> = (0..rc).filter(|&r| seg.area[r] < min_area).collect();
        if small.is_empty() {
            return Ok(());
        }
        // pixels of every small region in ascending order, packed into one array
        let mut slot = vec![u32::MAX; rc];
        let mut first = vec![0usize; small.len() + 1];
        for (s, &r) in small.iter().enumerate() {
            slot[r] = s as u32;
            first[s + 1] = first[s] + seg.area[r] as usize;
        }
        let mut fill = first.clone();
        let mut pixels = vec![0u32; first[small.len()]];
        for (i, &id) in seg.id.iter().enumerate() {
            if id >= 0 && slot[id as usize] != u32::MAX {
                let s = slot[id as usize] as usize;
                pixels[fill[s]] = i as u32;
                fill[s] += 1;
            }
        }

        let mut at = vec![-1i32; rc + 1]; // at[neighbour + 1]: its index in the tally
        log.clear();
        small.sort_unstable_by_key(|&r| (seg.area[r], r));
        for &r in &small {
            let s = slot[r] as usize;
            let mine = &pixels[first[s]..first[s + 1]];
            let mut tally = |id: i32| {
                if id == r as i32 {
                    return;
                }
                let k = &mut at[(id + 1) as usize];
                if *k < 0 {
                    *k = nb.len() as i32;
                    nb.push((id, 1));
                } else {
                    nb[*k as usize].1 += 1;
                }
            };
            for &i in mine {
                let i = i as usize;
                let (x, y) = (i % w, i / w);
                if x > 0 {
                    tally(seg.id[i - 1]);
                }
                if x < w - 1 {
                    tally(seg.id[i + 1]);
                }
                if y > 0 {
                    tally(seg.id[i - w]);
                }
                if y < h - 1 {
                    tally(seg.id[i + w]);
                }
            }
            let (mut target, mut best) = (-1, -1.0);
            for (id, len) in nb.drain(..) {
                let score = match colors {
                    None => len as f32,
                    Some(c) => {
                        let d = if id < 0 { VOID_DISTANCE } else { c[seg.palette[id as usize] as usize].dist_sq(&c[seg.palette[r] as usize]).sqrt() };
                        len as f32 / (d + LIKENESS)
                    }
                };
                if score > best {
                    best = score;
                    target = id;
                }
                at[(id + 1) as usize] = -1;
            }
            let target = if target < 0 { -1 } else { seg.palette[target as usize] };
            for &i in mine {
                let l = &mut labels[i as usize];
                if *l != target {
                    log.push((i, *l, target));
                    *l = target;
                }
            }
        }
        if log.is_empty() {
            return Ok(()); // a fixed point: every later pass is the same no-op
        }
        if undoes(&log, &prev) {
            // back to where the labels were two passes ago; an odd number of remaining passes
            // ends on the other state of the cycle
            if (PASSES - 1 - pass) % 2 == 1 {
                for &(i, _, to) in &prev {
                    labels[i as usize] = to;
                }
            }
            return Ok(());
        }
        std::mem::swap(&mut log, &mut prev);
    }
    Ok(())
}

/// Does `log` restore exactly the labels `prev` changed?
fn undoes(log: &[(u32, i32, i32)], prev: &[(u32, i32, i32)]) -> bool {
    if log.len() != prev.len() {
        return false;
    }
    let before: HashMap<u32, i32> = prev.iter().map(|&(i, from, _)| (i, from)).collect();
    log.iter().all(|(i, _, to)| before.get(i) == Some(to))
}

/// 4-connected components, numbered by their first pixel in reading order.
pub fn components(labels: &[i32], w: usize, h: usize) -> Regions {
    let mut id = vec![-1i32; w * h];
    let mut area = Vec::new();
    let mut palette = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..labels.len() {
        if labels[i] < 0 || id[i] >= 0 {
            continue;
        }
        let (r, lab) = (area.len() as i32, labels[i]);
        let mut n = 0;
        stack.push(i);
        id[i] = r;
        while let Some(p) = stack.pop() {
            n += 1;
            let x = p % w;
            let mut visit = |q: usize| {
                if id[q] < 0 && labels[q] == lab {
                    id[q] = r;
                    stack.push(q);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x < w - 1 {
                visit(p + 1);
            }
            if p >= w {
                visit(p - w);
            }
            if p < w * (h - 1) {
                visit(p + w);
            }
        }
        area.push(n);
        palette.push(lab);
    }
    Regions { id, palette, area }
}
