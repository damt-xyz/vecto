//! Least-squares cubic Bezier fitting after Philip J. Schneider, "An Algorithm for Automatically
//! Fitting Digitized Curves" (Graphics Gems, 1990): fit with chord-length parameters,
//! Newton-Raphson reparameterisation, recursive split at the largest error. Corners and junctions
//! become segment boundaries with one-sided tangents, so they stay sharp.

use crate::geometry::{Cubic, Vec2, dist_to_segment_sq, v2};
use crate::math::{self, wrap};
use std::f64::consts::PI;

pub fn fit_chain(pts: &[Vec2], closed: bool, corners: &[i32], tol_sq: f64) -> Vec<Cubic> {
    let mut out = fit_core(pts, closed, corners, tol_sq);
    merge_collinear(&mut out, closed, tol_sq);
    out
}

/// Consecutive straight segments whose shared vertex sits on the merged chord collapse into one
/// line: heals sides split by the chain seam or by splits at the largest error.
pub fn merge_collinear(segs: &mut Vec<Cubic>, closed: bool, tol_sq: f64) {
    let mut merged = true;
    while merged && segs.len() > 1 {
        merged = false;
        let limit = |len: usize| if closed { len } else { len - 1 };
        let mut i = 0;
        while i < limit(segs.len()) && segs.len() > 1 {
            let j = (i + 1) % segs.len();
            let (a, b) = (segs[i], segs[j]);
            i += 1;
            if !a.is_line() || !b.is_line() {
                continue;
            }
            let (start, mid, end) = (a.p0, a.p3, b.p3);
            if (end - start).length_sq() < 1e-12 || dist_to_segment_sq(mid, start, end) > tol_sq {
                continue;
            }
            segs[i - 1] = Cubic::line(start, end);
            segs.remove(j);
            merged = true;
            if j < i - 1 {
                i -= 1;
            }
        }
    }
}

fn fit_core(pts: &[Vec2], closed: bool, corners: &[i32], tol_sq: f64) -> Vec<Cubic> {
    let mut out = Vec::new();
    if pts.len() < 2 {
        return out;
    }
    if closed && !corners.is_empty() {
        // rotate the ring so a corner is the seam, then fit corner to corner like an open chain
        let n = pts.len() as i32 - 1;
        let c0 = corners[0];
        let rotated: Vec<Vec2> = (0..=n).map(|i| pts[((c0 + i) % n) as usize]).collect();
        let mut splits: Vec<i32> = corners.iter().map(|c| wrap(c - c0, n)).filter(|&c| c != 0).collect();
        splits.sort_unstable();
        fit_open(&rotated, &splits, tol_sq, &mut out);
    } else if closed {
        let n = pts.len() - 1;
        if n < 2 {
            return out;
        }
        // the wrap-around tangent keeps the seam smooth
        let mut t1 = (pts[1] - pts[n - 1]).normalized();
        if t1.length_sq() < 0.5 {
            t1 = (pts[1] - pts[0]).normalized();
        }
        fit_cubic(pts, 0, n, t1, -t1, tol_sq, &mut out, 0);
    } else {
        fit_open(pts, corners, tol_sq, &mut out);
    }
    out
}

fn fit_open(pts: &[Vec2], splits: &[i32], tol_sq: f64, out: &mut Vec<Cubic>) {
    let mut prev = 0;
    for s in splits.iter().map(|&s| s as usize).chain([pts.len() - 1]) {
        if s > prev {
            fit_cubic(pts, prev, s, left_tangent(pts, prev, s), right_tangent(pts, s, prev), tol_sq, out, 0);
            prev = s;
        }
    }
}

fn left_tangent(pts: &[Vec2], i: usize, limit: usize) -> Vec2 {
    (i + 1..=limit).map(|j| pts[j] - pts[i]).find(|t| t.length_sq() > 1e-12).map_or(v2(1.0, 0.0), Vec2::normalized)
}

fn right_tangent(pts: &[Vec2], i: usize, limit: usize) -> Vec2 {
    (limit..i).rev().map(|j| pts[j] - pts[i]).find(|t| t.length_sq() > 1e-12).map_or(v2(-1.0, 0.0), Vec2::normalized)
}

fn fit_cubic(d: &[Vec2], first: usize, last: usize, t_hat1: Vec2, t_hat2: Vec2, tol_sq: f64, out: &mut Vec<Cubic>, depth: i32) {
    if last - first == 1 {
        // too short to fit: thirds along the tangents
        let (p0, p3) = (d[first], d[last]);
        let dist = (p3 - p0).length() / 3.0;
        out.push(Cubic::new(p0, p0 + t_hat1 * dist, p3 + t_hat2 * dist, p3));
        return;
    }
    // simplest model first: a chord that explains every point within tolerance is a straight
    // line; the remaining staircase wobble is quantisation noise, not signal
    if line_fits(d, first, last, tol_sq) {
        out.push(Cubic::line(d[first], d[last]));
        return;
    }
    if depth > 28 {
        out.extend((first..last).map(|i| Cubic::line(d[i], d[i + 1])));
        return;
    }
    // circles get first claim on long spans: a cubic could squeak under tolerance on a quarter
    // ring, but the arc is the true model (and whole rings land here too)
    if last - first + 1 >= 16 && try_arc(d, first, last, tol_sq, out) {
        return;
    }
    // icon outlines are [line][cap][line] with no corner between: peel truly straight runs off
    // either end instead of bowing one cubic over all of it
    const MIN_RUN: usize = 16;
    let run_tol_sq = tol_sq * 0.35;
    let pj = longest_line_prefix(d, first, last, run_tol_sq, MIN_RUN);
    if pj - first >= MIN_RUN && pj < last {
        out.push(Cubic::line(d[first], d[pj]));
        fit_cubic(d, pj, last, left_tangent(d, pj, last), t_hat2, tol_sq, out, depth + 1);
        return;
    }
    let sj = longest_line_suffix(d, first, last, run_tol_sq, MIN_RUN);
    if last - sj >= MIN_RUN && sj > first {
        fit_cubic(d, first, sj, t_hat1, right_tangent(d, sj, first), tol_sq, out, depth + 1);
        out.push(Cubic::line(d[sj], d[last]));
        return;
    }
    let span = &d[first..=last];
    let mut u = chord_lengths(span);
    let mut bez = generate(span, &u, t_hat1, t_hat2);
    let (mut err, mut split) = max_error(span, &bez, &u);
    if err < tol_sq {
        out.push(bez);
        return;
    }
    if err < tol_sq * 16.0 {
        for _ in 0..4 {
            for (t, p) in u.iter_mut().zip(span) {
                *t = newton_raphson(&bez, *p, *t);
            }
            bez = generate(span, &u, t_hat1, t_hat2);
            (err, split) = max_error(span, &bez, &u);
            if err < tol_sq {
                out.push(bez);
                return;
            }
        }
    }
    // one cubic can't hold it; a circular arc often can (caps, dots, ring segments)
    if try_arc(d, first, last, tol_sq, out) {
        return;
    }
    let split = first + split;
    let mut center = (d[split - 1] - d[split + 1]).normalized();
    if center.length_sq() < 0.5 {
        center = (d[first] - d[last]).normalized();
    }
    if center.length_sq() < 0.5 {
        center = v2(0.0, 1.0);
    }
    fit_cubic(d, first, split, t_hat1, center, tol_sq, out, depth + 1);
    fit_cubic(d, split, last, -center, t_hat2, tol_sq, out, depth + 1);
}

fn line_fits(d: &[Vec2], a: usize, b: usize, tol_sq: f64) -> bool {
    (d[b] - d[a]).length_sq() >= 1e-12 && d[a + 1..b].iter().all(|&p| dist_to_segment_sq(p, d[a], d[b]) <= tol_sq)
}

fn longest_line_prefix(d: &[Vec2], first: usize, last: usize, tol_sq: f64, min_run: usize) -> usize {
    if first + min_run > last || !line_fits(d, first, first + min_run, tol_sq) {
        return first;
    }
    let mut j = first + min_run;
    while j + 8 <= last && line_fits(d, first, j + 8, tol_sq) {
        j += 8;
    }
    while j < last && line_fits(d, first, j + 1, tol_sq) {
        j += 1;
    }
    j
}

fn longest_line_suffix(d: &[Vec2], first: usize, last: usize, tol_sq: f64, min_run: usize) -> usize {
    if last < first + min_run || !line_fits(d, last - min_run, last, tol_sq) {
        return last;
    }
    let mut j = last - min_run;
    while j >= first + 8 && line_fits(d, j - 8, last, tol_sq) {
        j -= 8;
    }
    while j > first && line_fits(d, j - 1, last, tol_sq) {
        j -= 1;
    }
    j
}

/// Circular-arc hypothesis: algebraic least-squares circle (Kåsa) through the range, accepted when
/// every point sits within tolerance of it. Emitted as cubic pieces of at most 90 degrees whose
/// ends stay exactly at the range's ends (they are shared with neighbouring segments and chains).
fn try_arc(d: &[Vec2], first: usize, last: usize, tol_sq: f64, out: &mut Vec<Cubic>) -> bool {
    let span = &d[first..=last];
    if span.len() < 6 {
        return false;
    }
    let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in span {
        let (x, y) = (p.x, p.y);
        let z = x * x + y * y;
        sx += x;
        sy += y;
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
        sxz += x * z;
        syz += y * z;
        sz += z;
    }
    // x^2 + y^2 = A*x + B*y + C (linear least squares, 3x3 Cramer)
    let (m00, m01, m02) = (sxx, sxy, sx);
    let (m10, m11, m12) = (sxy, syy, sy);
    let (m20, m21, m22) = (sx, sy, span.len() as f64);
    let det = m00 * (m11 * m22 - m12 * m21) - m01 * (m10 * m22 - m12 * m20) + m02 * (m10 * m21 - m11 * m20);
    if det.abs() < 1e-9 {
        return false;
    }
    let det_a = sxz * (m11 * m22 - m12 * m21) - m01 * (syz * m22 - m12 * sz) + m02 * (syz * m21 - m11 * sz);
    let det_b = m00 * (syz * m22 - m12 * sz) - sxz * (m10 * m22 - m12 * m20) + m02 * (m10 * sz - syz * m20);
    let det_c = m00 * (m11 * sz - syz * m21) - m01 * (m10 * sz - syz * m20) + sxz * (m10 * m21 - m11 * m20);
    let (ca, cb, cc) = (det_a / det, det_b / det, det_c / det);
    let center = v2(ca / 2.0, cb / 2.0);
    let r2 = cc + center.length_sq();
    if r2 <= 0.25 || r2 > 1e10 {
        return false;
    }
    let radius = r2.sqrt();
    let tol = tol_sq.sqrt();
    if span.iter().any(|p| ((*p - center).length() - radius).abs() > tol) {
        return false;
    }

    // unwrapped total sweep (handles full rings, where the chord is zero)
    let angle = |p: Vec2| math::atan2(p.y - center.y, p.x - center.x);
    let mut sweep = 0.0;
    let mut prev = angle(span[0]);
    for p in &span[1..] {
        let ang = angle(*p);
        let mut delta = ang - prev;
        while delta > PI {
            delta -= 2.0 * PI;
        }
        while delta <= -PI {
            delta += 2.0 * PI;
        }
        sweep += delta;
        prev = ang;
    }
    if sweep.abs() < 0.05 || sweep.abs() > 2.05 * PI {
        return false;
    }

    let (p_start, p_end) = (d[first], d[last]);
    let (r_start, r_end) = ((p_start - center).length(), (p_end - center).length());
    let ang_start = angle(p_start);
    let pieces = ((sweep.abs() / (PI / 2.0)).ceil() as i32).max(1);
    let piece_sweep = sweep / pieces as f64;
    let k = 4.0 / 3.0 * math::tan(piece_sweep / 4.0);
    let mut e0 = p_start;
    for i in 0..pieces {
        let t1 = (i + 1) as f64 / pieces as f64;
        let a0 = ang_start + piece_sweep * i as f64;
        let a1 = ang_start + piece_sweep * (i + 1) as f64;
        let r0 = r_start + (r_end - r_start) * (i as f64 / pieces as f64);
        let r1 = r_start + (r_end - r_start) * t1;
        let e1 = if i == pieces - 1 { p_end } else { center + v2(math::cos(a1), math::sin(a1)) * r1 };
        let t0v = v2(-math::sin(a0), math::cos(a0));
        let t1v = v2(-math::sin(a1), math::cos(a1));
        out.push(Cubic::new(e0, e0 + t0v * (k * r0), e1 - t1v * (k * r1), e1));
        e0 = e1;
    }
    true
}

fn chord_lengths(d: &[Vec2]) -> Vec<f64> {
    let mut u = vec![0f64; d.len()];
    for i in 1..d.len() {
        u[i] = u[i - 1] + (d[i] - d[i - 1]).length();
    }
    let total = u[d.len() - 1];
    if total < 1e-12 {
        return (0..d.len()).map(|i| i as f64 / (d.len() - 1) as f64).collect();
    }
    for t in &mut u[1..] {
        *t /= total;
    }
    u
}

fn generate(d: &[Vec2], u: &[f64], t_hat1: Vec2, t_hat2: Vec2) -> Cubic {
    let (p0, p3) = (d[0], d[d.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in d.iter().zip(u) {
        let mt = 1.0 - t;
        let (b0, b1, b2, b3) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
        let (a0, a1) = (t_hat1 * b1, t_hat2 * b2);
        c00 += a0.dot(a0);
        c01 += a0.dot(a1);
        c11 += a1.dot(a1);
        let tmp = *p - (p0 * (b0 + b1) + p3 * (b2 + b3));
        x0 += a0.dot(tmp);
        x1 += a1.dot(tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let (mut alpha_l, mut alpha_r) = (0.0, 0.0);
    if det.abs() > 1e-12 {
        alpha_l = (x0 * c11 - x1 * c01) / det;
        alpha_r = (c00 * x1 - c01 * x0) / det;
    }
    let len = (p3 - p0).length();
    let eps = 1e-6 * len;
    if alpha_l < eps || alpha_r < eps || alpha_l > 3.0 * len || alpha_r > 3.0 * len {
        alpha_l = len / 3.0;
        alpha_r = alpha_l;
    }
    Cubic::new(p0, p0 + t_hat1 * alpha_l, p3 + t_hat2 * alpha_r, p3)
}

/// Largest squared error and the index in `d` where it occurs (never an end).
fn max_error(d: &[Vec2], bez: &Cubic, u: &[f64]) -> (f64, usize) {
    let last = d.len() - 1;
    let (mut max, mut split) = (0.0, last / 2);
    for i in 1..last {
        let e = bez.eval(u[i]).dist_sq(d[i]);
        if e > max {
            (max, split) = (e, i);
        }
    }
    (max, split)
}

fn newton_raphson(q: &Cubic, p: Vec2, u: f64) -> f64 {
    let (d10, d11, d12) = ((q.p1 - q.p0) * 3.0, (q.p2 - q.p1) * 3.0, (q.p3 - q.p2) * 3.0);
    let (d20, d21) = ((d11 - d10) * 2.0, (d12 - d11) * 2.0);
    let mt = 1.0 - u;
    let q1u = d10 * (mt * mt) + d11 * (2.0 * mt * u) + d12 * (u * u);
    let q2u = d20 * mt + d21 * u;
    let diff = q.eval(u) - p;
    let num = diff.dot(q1u);
    let den = q1u.dot(q1u) + diff.dot(q2u);
    if den.abs() < 1e-12 { u } else { (u - num / den).clamp(0.0, 1.0) }
}
