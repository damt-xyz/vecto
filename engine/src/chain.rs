//! Per-chain geometry passes between boundary extraction and curve fitting. Everything works on
//! one chain at a time, so results stay identical for the two regions that share it.

use crate::geometry::{Vec2, dist_to_segment_sq, v2};
use crate::image::{Image, Rgba};
use crate::math::{self, wrap};
use std::collections::BTreeSet;
use std::f64::consts::PI;

/// A point and a unit direction.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub pt: Vec2,
    pub dir: Vec2,
}

fn ring_len(pts: &[Vec2], closed: bool) -> usize {
    if closed { pts.len() - 1 } else { pts.len() }
}

fn pin_mask(n: usize, closed: bool, pinned: &[i32]) -> Vec<bool> {
    let mut pin = vec![false; n];
    for &i in pinned {
        if i >= 0 && (i as usize) < n {
            pin[i as usize] = true;
        }
    }
    if !closed {
        pin[0] = true;
        pin[n - 1] = true;
    }
    pin
}

/// Clamped Laplacian smoothing: flattens the staircase into sub-pixel positions while never
/// drifting more than `clamp` px from the raster boundary. Chain ends and corners stay pinned.
pub fn smooth(pts: &mut [Vec2], closed: bool, pinned: &[i32], iterations: i32, lambda: f64, clamp: f64) {
    let n = ring_len(pts, closed);
    if n < 3 {
        return;
    }
    let orig = pts[..n].to_vec();
    let mut cur = orig.clone();
    let mut next = vec![Vec2::default(); n];
    let pin = pin_mask(n, closed, pinned);
    let mut lam = vec![lambda; n];
    // damp smoothing next to pinned corners: full strength bulges the flanks of sharp tips
    for i in (0..n).filter(|&i| pin[i]) {
        for d in 1..=2 {
            let factor = if d == 1 { 0.25 } else { 0.55 };
            for j in [i as i32 - d, i as i32 + d] {
                let k = if closed { wrap(j, n as i32) } else { j };
                if k >= 0 && k < n as i32 {
                    lam[k as usize] = math::min(lam[k as usize], lambda * factor);
                }
            }
        }
    }
    let clamp_sq = clamp * clamp;
    for _ in 0..iterations {
        for i in 0..n {
            if pin[i] {
                next[i] = cur[i];
                continue;
            }
            let prev = cur[if i == 0 { n - 1 } else { i - 1 }];
            let nxt = cur[if i == n - 1 { 0 } else { i + 1 }];
            let target = v2((prev.x + nxt.x) * 0.5, (prev.y + nxt.y) * 0.5);
            let mut p = cur[i] + (target - cur[i]) * lam[i];
            let drift = p - orig[i];
            if drift.length_sq() > clamp_sq {
                p = orig[i] + drift.normalized() * clamp;
            }
            next[i] = p;
        }
        std::mem::swap(&mut cur, &mut next);
    }
    pts[..n].copy_from_slice(&cur);
    if closed {
        pts[n] = pts[0];
    }
}

/// Sub-pixel edge refinement: slides each boundary point along its normal to where the source
/// image's coverage crosses 50% between the two region colours. Anti-aliasing encodes the true
/// edge position at sub-pixel precision; the crack lattice discards it, this recovers it.
/// With `thin`, lines about a pixel wide get the width of their ink (see [`thin_edge`]); returns whether
/// this is the outline of one.
pub fn subpixel_refine(pts: &mut [Vec2], closed: bool, pinned: &[i32], img: &Image, left: Option<Rgba>, right: Option<Rgba>, max_shift: f64, thin: bool) -> bool {
    if left.is_none() && right.is_none() {
        return false;
    }
    let n = ring_len(pts, closed);
    if n < 3 {
        return false;
    }
    let pin = pin_mask(n, closed, pinned);
    let axis = Axis::new(left, right);
    if axis.is_none_or(|a| a.len_sq < 1.0) && left.is_some() && right.is_some() {
        return false; // indistinguishable colours: nothing to measure
    }
    let cover = |q: Vec2| {
        let s = sample(img, q.x, q.y);
        match axis {
            None if left.is_none() => 1.0 - s[3], // the left side is transparency
            None => s[3],
            Some(a) => a.cover(&s),
        }
    };
    let mut thin_points = 0;
    let result: Vec<Vec2> = (0..n)
        .map(|i| {
            let p = pts[i];
            if pin[i] {
                return p;
            }
            let prev = pts[if i > 0 { i - 1 } else if closed { n - 1 } else { 0 }];
            let nxt = pts[if i < n - 1 { i + 1 } else if closed { 0 } else { n - 1 }];
            let tangent = (nxt - prev).normalized();
            if tangent.length_sq() < 0.5 {
                return p;
            }
            let normal = v2(tangent.y, -tangent.x); // toward the left region (y down)
            if thin && let Some(t) = thin_edge(|s| cover(p + normal * s)) {
                thin_points += 1;
                return p + normal * t;
            }
            if thin && let Some(t) = thin_edge(|s| 1.0 - cover(p - normal * s)) {
                thin_points += 1;
                return p - normal * t;
            }
            let (f0, f1, f2) = (cover(p - normal), cover(p), cover(p + normal));
            let t = if (f0 - 0.5) * (f1 - 0.5) <= 0.0 && (f1 - f0).abs() > 1e-9 {
                -1.0 + (0.5 - f0) / (f1 - f0)
            } else if (f1 - 0.5) * (f2 - 0.5) <= 0.0 && (f2 - f1).abs() > 1e-9 {
                (0.5 - f1) / (f2 - f1)
            } else {
                return p;
            };
            if t.is_nan() { p } else { p + normal * t.clamp(-max_shift, max_shift) }
        })
        .collect();
    pts[..n].copy_from_slice(&result);
    if closed {
        pts[n] = pts[0];
    }
    2 * thin_points > n
}

/// The edge of a thin line, as a distance from the point the profile starts at, or None when what lies ahead is no thin line.
/// `cover` is the share of the line's colour at a distance ahead. A line about a pixel wide may never cover half of any
/// pixel, but the ink across it is always as much as it is wide, so its edges lie half of that beside its middle.
fn thin_edge(cover: impl Fn(f64) -> f64) -> Option<f64> {
    /// Lines wider than this have a middle that is fully covered, and their edges are where half is.
    const WIDEST: f64 = 2.2;
    const STEP: f64 = 0.25;
    const BACK: usize = 6;
    const SAMPLES: usize = 23;
    const PAPER: f64 = 0.04;
    if !(cover(2.6) < 0.25) {
        return None;
    }
    let f: [f64; SAMPLES] = std::array::from_fn(|i| cover((i as f64 - BACK as f64) * STEP));
    // the line is just ahead of its edge
    let peak = (BACK - 3..=BACK + 8).fold(BACK, |best, i| if f[i] > f[best] { i } else { best });
    if !(f[peak] > 0.2) {
        return None;
    }
    // as far as the paper on both sides, or the valley before another line
    let end = |ahead: bool| -> Option<usize> {
        let mut i = peak;
        while f[i] > PAPER {
            let j = if ahead { i + 1 } else { i.checked_sub(1)? };
            if j >= SAMPLES {
                return None;
            }
            if f[j] > f[i] + 0.02 {
                return (f[i] < 0.2).then_some(i);
            }
            i = j;
        }
        Some(i)
    };
    let (from, to) = (end(false)?, end(true)?);
    let (mut ink, mut middle) = (0.0, 0.0);
    for (i, &c) in f.iter().enumerate().take(to + 1).skip(from) {
        ink += c * STEP;
        middle += c * STEP * (i as f64 - BACK as f64) * STEP;
    }
    (ink <= WIDEST).then(|| (middle / ink - ink / 2.0).clamp(-1.5, 1.5))
}

/// The straight line in sRGB between the colours of the two regions beside a boundary.
#[derive(Clone, Copy)]
struct Axis {
    from: [f64; 3],
    dir: [f64; 3],
    len_sq: f64,
}

impl Axis {
    fn new(left: Option<Rgba>, right: Option<Rgba>) -> Option<Axis> {
        let (l, r) = (left?, right?);
        let from = [r.r as f64, r.g as f64, r.b as f64];
        let dir = [l.r as f64 - from[0], l.g as f64 - from[1], l.b as f64 - from[2]];
        Some(Axis { from, dir, len_sq: dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2] })
    }

    /// Share of the left colour in a sample.
    #[inline]
    fn cover(&self, s: &[f64; 4]) -> f64 {
        let dot = (s[0] - self.from[0]) * self.dir[0] + (s[1] - self.from[1]) * self.dir[1] + (s[2] - self.from[2]) * self.dir[2];
        (dot / self.len_sq).clamp(0.0, 1.0)
    }
}

/// Share of the left region's colour in the source at `q` (bilinear); NaN when the two colours
/// are indistinguishable.
pub fn cover_left(img: &Image, left: Option<Rgba>, right: Option<Rgba>, q: Vec2) -> f64 {
    let s = sample(img, q.x, q.y);
    match Axis::new(left, right) {
        None if left.is_none() => 1.0 - s[3],
        None => s[3],
        Some(a) if a.len_sq < 1.0 => f64::NAN,
        Some(a) => a.cover(&s),
    }
}

/// The same for one pixel; NaN outside the image, for indistinguishable colours, or when the
/// pixel's colour lies well off the line between the two (a third colour, not a blend).
pub fn pixel_cover_left(img: &Image, left: Option<Rgba>, right: Option<Rgba>, x: i32, y: i32) -> f64 {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return f64::NAN;
    }
    let p = img.get(x as usize, y as usize);
    let sa = p.a as f64 / 255.0;
    let Some(a) = Axis::new(left, right) else {
        return if left.is_none() { 1.0 - sa } else { sa };
    };
    if a.len_sq < 1.0 {
        return f64::NAN;
    }
    let d = [p.r as f64 - a.from[0], p.g as f64 - a.from[1], p.b as f64 - a.from[2]];
    let f = ((d[0] * a.dir[0] + d[1] * a.dir[1] + d[2] * a.dir[2]) / a.len_sq).clamp(0.0, 1.0);
    let e = [d[0] - f * a.dir[0], d[1] - f * a.dir[1], d[2] - f * a.dir[2]];
    if e[0] * e[0] + e[1] * e[1] + e[2] * e[2] > 0.0625 * a.len_sq { f64::NAN } else { f }
}

/// Bilinear sample in crack coordinates (pixel centres sit at +0.5); alpha in 0-1.
#[inline]
fn sample(img: &Image, x: f64, y: f64) -> [f64; 4] {
    let (u, v) = (x - 0.5, y - 0.5);
    let (x0, y0) = (u.floor() as i32, v.floor() as i32);
    let (fx, fy) = (u - x0 as f64, v - y0 as f64);
    let mut s = [0f64; 4];
    for dy in 0..=1 {
        for dx in 0..=1 {
            let xi = (x0 + dx).clamp(0, img.width as i32 - 1) as usize;
            let yi = (y0 + dy).clamp(0, img.height as i32 - 1) as usize;
            let w = (if dx == 0 { 1.0 - fx } else { fx }) * (if dy == 0 { 1.0 - fy } else { fy });
            let pi = (yi * img.width + xi) * 4;
            for c in 0..4 {
                s[c] += w * img.pixels[pi + c] as f64;
            }
        }
    }
    s[3] /= 255.0;
    s
}

/// px; the tip of a wider shape is a corner like any other.
const TIP_WIDTH: f64 = 2.5;

/// Runs between two pins shorter than this are a thin feature's end (see `corner::validate`).
pub const SHORT_RUN: usize = 6;

/// Sub-pixel corner relocation: each surviving corner moves from its lattice pin to the
/// intersection of the two flank lines fitted to the refined geometry on either side. Flank
/// directions within `snap_deg` of a multiple of 45 degrees snap exactly, and both corners of a
/// shared straight side fit the identical line, so snapped sides come out mathematically straight.
/// A short side between two corners (a thin bar's end) runs square to its long neighbour instead
/// of trusting its few bent points. Chain ends stay pinned.
pub fn relocate_corners(pts: &mut [Vec2], closed: bool, corners: &[i32], max_shift: f64, snap_deg: f64) {
    let n = ring_len(pts, closed);
    if n < 7 || corners.is_empty() {
        return;
    }
    let mut pins: BTreeSet<i32> = corners.iter().copied().collect();
    if !closed {
        pins.insert(0);
        pins.insert(n as i32 - 1);
    }
    let run = |c: i32, dir: i32| -> Vec<usize> {
        let mut idx = Vec::new();
        for step in 1..=n as i32 {
            let j = c + dir * step;
            let w = if closed { wrap(j, n as i32) } else { j };
            if w < 0 || w >= n as i32 || pins.contains(&w) {
                break;
            }
            idx.push(w as usize);
        }
        idx
    };

    // the end of a line about a pixel wide has no points of its own: it lies between its two corners,
    // square to the line
    let bar_end = |c: i32, dir: i32, run: &[usize], long: Line| -> Option<Line> {
        let next = if closed { wrap(c + dir, n as i32) } else { c + dir };
        (run.is_empty() && corners.binary_search(&next).is_ok())
            .then(|| Line { pt: (pts[c as usize] + pts[next as usize]) * 0.5, dir: v2(-long.dir.y, long.dir.x) })
    };

    let mut moved: Vec<(usize, Vec2)> = Vec::with_capacity(corners.len());
    for &c in corners {
        // the short end of a thin bar has too few, bent points for a line of its own: it runs
        // square to the long flank instead
        let (run_l, run_r) = (run(c, -1), run(c, 1));
        let (short_l, short_r) = (run_l.len() < SHORT_RUN, run_r.len() < SHORT_RUN);
        let mut left = if short_l && !short_r { None } else { flank_line(pts, run_l.clone(), snap_deg) };
        let mut right = if short_r && !short_l { None } else { flank_line(pts, run_r.clone(), snap_deg) };
        if left.is_none()
            && let Some(r) = right
        {
            left = short_flank(pts, &run_l, r).or_else(|| bar_end(c, -1, &run_l, r));
        }
        if right.is_none()
            && let Some(l) = left
        {
            right = short_flank(pts, &run_r, l).or_else(|| bar_end(c, 1, &run_r, l));
        }
        let (Some(l), Some(r)) = (left, right) else { continue };
        let cross = l.dir.x * r.dir.y - l.dir.y * r.dir.x;
        if cross.abs() < 0.2 {
            // near-parallel flanks: not a trustworthy corner, or the tip of a line about a pixel wide,
            // which belongs to the side it is on
            let ahead = |run: &[usize]| run.get(run.len().min(6).wrapping_sub(1)).map(|&w| pts[w] - pts[c as usize]);
            if let (Some(a), Some(b)) = (ahead(&run_l), ahead(&run_r))
                && a.dot(b) > 0.0
            {
                let p = pts[c as usize];
                let on = |line: Line| line.pt + line.dir * (p - line.pt).dot(line.dir);
                let (a, b) = (on(l), on(r));
                let near = if a.dist_sq(p) <= b.dist_sq(p) { a } else { b };
                if a.dist_sq(b) <= TIP_WIDTH * TIP_WIDTH && near.dist_sq(p) <= 1.0 {
                    moved.push((c as usize, near));
                }
            }
            continue;
        }
        let t = ((r.pt.x - l.pt.x) * r.dir.y - (r.pt.y - l.pt.y) * r.dir.x) / cross;
        let q = v2(l.pt.x + l.dir.x * t, l.pt.y + l.dir.y * t);
        if q.dist_sq(pts[c as usize]) > max_shift * max_shift {
            continue; // implausible jump: keep the pin
        }
        moved.push((c as usize, q));
        // the shoulders' own crossings are bent by the transverse edge this close to a corner:
        // project them onto the flank lines they were excluded from
        for (dir, line) in [(-1, l), (1, r)] {
            let j = c + dir;
            let w = if closed { wrap(j, n as i32) } else { j };
            if w < 0 || w >= n as i32 || pins.contains(&w) {
                continue;
            }
            let p = pts[w as usize];
            let proj = line.pt + line.dir * (p - line.pt).dot(line.dir);
            if proj.dist_sq(p) <= max_shift * max_shift {
                moved.push((w as usize, proj));
            }
        }
    }
    for (i, p) in moved {
        pts[i] = p;
    }
    if closed {
        pts[n] = pts[0];
    }
}

/// A short side: through its points' centroid, square to the opposite flank unless its own chord
/// clearly says otherwise. Never snapped: a few bent shoulder points are no evidence for an exact
/// direction.
fn short_flank(pts: &[Vec2], idx: &[usize], other: Line) -> Option<Line> {
    if idx.is_empty() || idx.len() >= SHORT_RUN {
        return None;
    }
    let (mut mx, mut my) = (0.0, 0.0);
    for &w in idx {
        mx += pts[w].x;
        my += pts[w].y;
    }
    let pt = v2(mx / idx.len() as f64, my / idx.len() as f64);
    let square = v2(-other.dir.y, other.dir.x);
    if idx.len() >= 2 {
        let chord = (pts[idx[idx.len() - 1]] - pts[idx[0]]).normalized();
        if chord.dot(square).abs() < math::cos(35.0 * PI / 180.0) {
            return Some(Line { pt, dir: chord });
        }
    }
    Some(Line { pt, dir: square })
}

/// Line through the run from a corner to the next pin, without the vertex beside each pin.
fn flank_line(pts: &[Vec2], mut idx: Vec<usize>, snap_deg: f64) -> Option<Line> {
    if idx.len() >= 2 {
        idx.remove(0);
    }
    if idx.len() >= 2 {
        idx.pop();
    }
    if idx.len() < 2 {
        return None;
    }
    // straight run: fit every vertex (both corners of the side then share one line);
    // curved run: only the four vertices nearest the corner
    let (a, b) = (pts[idx[0]], pts[idx[idx.len() - 1]]);
    let chord = b - a;
    let len2 = chord.length_sq();
    let straight = len2 <= 1e-12
        || idx.iter().all(|&w| {
            let t = ((pts[w] - a).dot(chord) / len2).clamp(0.0, 1.0);
            pts[w].dist_sq(a + chord * t) <= 0.16 // 0.4 px
        });
    if !straight {
        idx.truncate(4);
    }
    let count = idx.len() as f64;
    let (mut mx, mut my) = (0.0, 0.0);
    for &w in &idx {
        mx += pts[w].x;
        my += pts[w].y;
    }
    mx /= count;
    my /= count;
    let (cxx, cxy, cyy) = covariance(idx.iter().map(|&w| pts[w]), mx, my);
    if cxx + cyy < 1e-12 {
        return None;
    }
    let mut theta = 0.5 * math::atan2(2.0 * cxy, cxx - cyy);
    let deg = theta * (180.0 / PI);
    let snapped = (deg / 45.0).round_ties_even() * 45.0;
    if (deg - snapped).abs() <= snap_deg {
        theta = snapped * (PI / 180.0);
    }
    Some(Line { pt: v2(mx, my), dir: v2(math::cos(theta), math::sin(theta)) })
}

pub fn covariance(pts: impl Iterator<Item = Vec2>, mx: f64, my: f64) -> (f64, f64, f64) {
    let (mut cxx, mut cxy, mut cyy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (dx, dy) = (p.x - mx, p.y - my);
        cxx += dx * dx;
        cxy += dx * dy;
        cyy += dy * dy;
    }
    (cxx, cxy, cyy)
}

/// Fewest interior points a run between pins needs before [`straighten_runs`] considers it.
const STRAIGHT_RUN_MIN_POINTS: usize = 10;
/// Runs already this straight (px) are left alone: there is no ringing to average out.
const STRAIGHT_RUN_MIN_DEV: f64 = 0.05;
/// Largest distance (px) of any run point from the fitted line for the run to count as straight.
const STRAIGHT_RUN_MAX_DEV: f64 = 1.0;
/// Largest bow (px, quadratic residual trend) a straight run may have; above it it is an arc.
const STRAIGHT_RUN_MAX_SAG: f64 = 0.25;

/// Noisy (JPEG) inputs: ringing shifts an edge differently in every 8x8 block, so a straight
/// side's refined points wave with a block-length wavelength no local smoothing removes. Each run
/// between two pins that is straight within that noise is projected onto one line, averaged over
/// the whole side. Only the point next to each pin is left out of the fit; once a run is accepted
/// every point of it is projected.
pub fn straighten_runs(pts: &mut [Vec2], closed: bool, corners: &[i32]) {
    let n = ring_len(pts, closed);
    if n < STRAIGHT_RUN_MIN_POINTS {
        return;
    }
    let mut pins = corners.to_vec();
    if !closed {
        pins.push(0);
        pins.push(n as i32 - 1);
    }
    pins.sort_unstable();
    pins.dedup();
    if pins.is_empty() || (closed && pins.len() < 2) {
        return;
    }
    let runs = if closed { pins.len() } else { pins.len() - 1 };
    for k in 0..runs {
        let a = pins[k];
        let b = if k + 1 < pins.len() { pins[k + 1] } else { pins[0] + n as i32 };
        let idx: Vec<usize> = (a + 1..b).map(|j| if closed { (j % n as i32) as usize } else { j as usize }).collect();
        if idx.len() < STRAIGHT_RUN_MIN_POINTS {
            continue;
        }
        // the line comes from the run without the point next to each pin
        let inner = &idx[1..idx.len() - 1];
        let m = inner.len() as f64;
        let (mut mx, mut my) = (0.0, 0.0);
        for &i in inner {
            mx += pts[i].x;
            my += pts[i].y;
        }
        mx /= m;
        my /= m;
        let (cxx, cxy, cyy) = covariance(inner.iter().map(|&i| pts[i]), mx, my);
        let theta = 0.5 * math::atan2(2.0 * cxy, cxx - cyy);
        let dir = v2(math::cos(theta), math::sin(theta));
        let nrm = v2(-dir.y, dir.x);
        let c = v2(mx, my);
        // residual along the line: largest deviation and least-squares quadratic trend
        let (mut s0, mut s1, mut worst) = (f64::MAX, f64::MIN, 0.0);
        for &i in inner {
            let q = pts[i] - c;
            let (s, r) = (q.dot(dir), q.dot(nrm));
            s0 = math::min(s0, s);
            s1 = math::max(s1, s);
            worst = math::max(worst, r.abs());
        }
        if worst > STRAIGHT_RUN_MAX_DEV || worst < STRAIGHT_RUN_MIN_DEV {
            continue;
        }
        let (half, mid) = ((s1 - s0) / 2.0, (s0 + s1) / 2.0);
        if half < 1.0 {
            continue;
        }
        // fit r = alpha*u^2 + beta*u + gamma with u in [-1, 1]; the bow's sagitta is about |alpha|
        let (mut su0, mut su1, mut su2, mut su3, mut su4) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut sr0, mut sr1, mut sr2) = (0.0, 0.0, 0.0);
        for &i in inner {
            let q = pts[i] - c;
            let u = (q.dot(dir) - mid) / half;
            let r = q.dot(nrm);
            let u2 = u * u;
            su0 += 1.0;
            su1 += u;
            su2 += u2;
            su3 += u2 * u;
            su4 += u2 * u2;
            sr0 += r;
            sr1 += r * u;
            sr2 += r * u2;
        }
        let det = su4 * (su2 * su0 - su1 * su1) - su3 * (su3 * su0 - su1 * su2) + su2 * (su3 * su1 - su2 * su2);
        if det.abs() < 1e-12 {
            continue;
        }
        let alpha = (sr2 * (su2 * su0 - su1 * su1) - su3 * (sr1 * su0 - su1 * sr0) + su2 * (sr1 * su1 - su2 * sr0)) / det;
        if alpha.abs() > STRAIGHT_RUN_MAX_SAG {
            continue;
        }
        for &i in &idx {
            let q = pts[i] - c;
            pts[i] = c + dir * q.dot(dir);
        }
    }
    if closed {
        pts[n] = pts[0];
    }
}

/// Douglas-Peucker with distance to the segment (handles closed chains where first == last).
pub fn simplify(pts: &[Vec2], epsilon: f64) -> Vec<Vec2> {
    if epsilon <= 0.0 || pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b - a < 2 {
            continue;
        }
        let (mut worst, mut at) = (-1.0, 0);
        for i in a + 1..b {
            let d = dist_to_segment_sq(pts[i], pts[a], pts[b]);
            if d > worst {
                (worst, at) = (d, i);
            }
        }
        if worst > epsilon * epsilon {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    pts.iter().zip(keep).filter(|p| p.1).map(|p| *p.0).collect()
}
