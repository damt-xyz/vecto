//! From colours to labels: nearest palette colour per pixel, close colours settled by their
//! surroundings, anti-aliasing fringes handed to the two colours they blend.

use crate::color::Lab;
use crate::image::Image;
use crate::math;
use crate::palette::nearest;
use crate::par::{self, Cancel, Halt};
use crate::regions;

/// Alpha from which a pixel counts as opaque.
pub const OPAQUE: u8 = 128;

/// Nearest centre per pixel; -1 = transparent.
pub fn label(img: &Image, centers: &[Lab], ct: Cancel) -> Result<Vec<i32>, Halt> {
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
pub fn settle_close(img: &Image, labels: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<(), Halt> {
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
            // labels beyond the colours belong to gradients
            if *l < 0 || near.get(*l as usize).is_none_or(|n| n.len() < 2) || color(i).dist_sq(&centers[*l as usize]) < CERTAIN * CERTAIN {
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
pub fn relabel_fringe(img: &Image, edges: &[bool], labels: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<(), Halt> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let max_r2 = FRINGE_MAX_RESIDUAL * FRINGE_MAX_RESIDUAL;
    let rgb: Vec<[f32; 3]> = centers.iter().map(lab_to_rgb).collect();
    let src = &*labels;
    let mut to = vec![-1i32; src.len()];
    par::rows(&mut to, w, ct, |y, row| {
        let even = regions::even(src, w, h, y, FRINGE_RADIUS as usize);
        for x in 0..w {
            let i = y * w + x;
            let c = src[i];
            if c < 0 || even[x] == 1 {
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
    keep_solid_regions(img, src, &mut to, centers, ct)?;
    let blocked = washes_out(edges, src, &to, centers.len());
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
fn keep_solid_regions(img: &Image, src: &[i32], to: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<(), Halt> {
    const CORE_DIST: f32 = 0.03;
    const KEEP_DIST: f32 = 0.08;
    const MAX_CAND: i32 = 16;
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let dist = |i: usize| Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]).dist_sq(&centers[src[i] as usize]);
    let seg = regions::components(src, w, h, ct)?;
    let mut cand = vec![0i32; seg.count()];
    for (&r, &t) in seg.id.iter().zip(to.iter()) {
        if t >= 0 {
            cand[r as usize] += 1;
        }
    }
    let few: Vec<bool> = cand.iter().zip(&seg.area).map(|(&c, &n)| c > 0 && c <= MAX_CAND && 50 * c as i64 <= n as i64).collect();
    if !few.contains(&true) {
        return Ok(());
    }
    let core = par::map(h, ct, |y| {
        let mut core: Vec<(usize, i32)> = Vec::new();
        for i in y * w..(y + 1) * w {
            let r = seg.id[i];
            if r >= 0 && few[r as usize] && dist(i) < CORE_DIST * CORE_DIST {
                match core.last_mut() {
                    Some(c) if c.0 == r as usize => c.1 += 1,
                    _ => core.push((r as usize, 1)),
                }
            }
        }
        core
    })?;
    let mut inside = vec![0i32; seg.count()];
    for (r, n) in core.into_iter().flatten() {
        inside[r] += n;
    }
    for i in 0..src.len() {
        if to[i] >= 0 {
            let r = seg.id[i] as usize;
            if few[r] && 2 * inside[r] as i64 >= seg.area[r] as i64 && dist(i) < KEEP_DIST * KEEP_DIST {
                to[i] = -1;
            }
        }
    }
    Ok(())
}

/// Per label: would the fringe pixels relabelled into it wash out its palette colour? That colour
/// is the mean of the label's flat pixels while they make up at least 1/50 of it, else the mean of
/// all its pixels. Fringe pixels are edge pixels, so on small bold text relabelling the ring into
/// the ink pushes the flat share under 1/50 and the ink turns grey. Such labels keep their fringes.
fn washes_out(edges: &[bool], src: &[i32], to: &[i32], nc: usize) -> Vec<bool> {
    let mut count = vec![0i32; nc];
    let mut flat = vec![0i32; nc];
    let mut added = vec![0i32; nc];
    for i in 0..src.len() {
        if src[i] < 0 {
            continue;
        }
        let l = src[i] as usize;
        count[l] += 1;
        if !edges[i] {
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
