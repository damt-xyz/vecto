//! Least-squares cubic Bezier fitting after Philip J. Schneider, "An Algorithm for Automatically
//! Fitting Digitized Curves" (Graphics Gems, 1990): fit with chord-length parameters,
//! Newton-Raphson reparameterisation, recursive split at the largest error. Corners and junctions
//! become segment boundaries with one-sided tangents, so they stay sharp.

use crate::geometry::{Cubic, Vec2, dist_to_segment_sq, v2};
use crate::math::{self, wrap};
use std::f64::consts::PI;

pub fn fit_chain(pts: &[Vec2], closed: bool, corners: &[i32], tol_sq: f64) -> Vec<Cubic> {
    let mut out = fit_core(pts, closed, corners, tol_sq, false);
    merge_collinear(&mut out, closed, tol_sq);
    out
}

/// The same for the middle line of pen strokes. It is found in whole pixels, so whatever a straight
/// line or a circle explains within the tolerance is one, and nothing is refined beyond that.
pub fn fit_stroke(pts: &[Vec2], closed: bool, tol_sq: f64) -> Vec<Cubic> {
    let mut out = fit_core(pts, closed, &[], tol_sq, true);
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

fn fit_core(pts: &[Vec2], closed: bool, corners: &[i32], tol_sq: f64, coarse: bool) -> Vec<Cubic> {
    let mut out = Vec::new();
    if pts.len() < 2 {
        return out;
    }
    if closed && corners.is_empty() {
        let n = pts.len() - 1;
        if n < 2 {
            return out;
        }
        if !coarse && let Some(oval) = ellipse(&pts[..n], tol_sq) {
            return oval.into();
        }
        // The seam lies wherever the boundary was entered first. It is no corner: the first round only
        // finds a joint in a better place, and the second starts there.
        let ring = |from: usize| -> Vec<Vec2> { (0..=n).map(|i| pts[(from + i) % n]).collect() };
        let joints = |d: &[Vec2]| {
            let t = passing_ring(d);
            Run { d, tol: tol_sq, coarse, start: t, end: t }.pieces()
        };
        let first = joints(pts);
        let d = ring(if coarse { 0 } else { first[first.len() / 2].a % n });
        let t = passing_ring(&d);
        Run { d: &d, tol: tol_sq, coarse, start: t, end: t }.emit(&mut out);
        return out;
    }
    let open = |d: &[Vec2], splits: &[i32], out: &mut Vec<Cubic>| {
        let mut prev = 0;
        for s in splits.iter().map(|&s| s as usize).chain([d.len() - 1]) {
            if s > prev {
                let d = &d[prev..=s];
                Run { d, tol: tol_sq, coarse, start: left_tangent(d, 0, d.len() - 1), end: -right_tangent(d, d.len() - 1, 0) }.emit(out);
                prev = s;
            }
        }
    };
    if closed {
        // rotate the ring so a corner is the seam, then fit corner to corner like an open chain
        let n = pts.len() as i32 - 1;
        let c0 = corners[0];
        let rotated: Vec<Vec2> = (0..=n).map(|i| pts[((c0 + i) % n) as usize]).collect();
        let mut splits: Vec<i32> = corners.iter().map(|c| wrap(c - c0, n)).filter(|&c| c != 0).collect();
        splits.sort_unstable();
        open(&rotated, &splits, &mut out);
    } else {
        open(pts, corners, &mut out);
    }
    out
}

/// What a stretch of the outline is drawn as.
#[derive(Clone, Copy)]
enum Shape {
    Line,
    Arc(Circle),
    Curve(Cubic),
}

#[derive(Clone, Copy)]
struct Piece {
    a: usize,
    b: usize,
    shape: Shape,
    /// Largest squared distance of a point from it, and that point.
    err: f64,
    worst: usize,
}

impl Piece {
    fn segments(&self) -> usize {
        if let Shape::Arc(c) = self.shape { c.pieces() } else { 1 }
    }
}

/// The outline from one corner to the next: smooth all the way.
struct Run<'a> {
    d: &'a [Vec2],
    tol: f64,
    /// See [`fit_stroke`].
    coarse: bool,
    /// Directions of travel at both ends.
    start: Vec2,
    end: Vec2,
}

impl Run<'_> {
    fn emit(&self, out: &mut Vec<Cubic>) {
        let pieces = self.pieces();
        for (i, p) in pieces.iter().enumerate() {
            match p.shape {
                Shape::Line => out.push(Cubic::line(self.d[p.a], self.d[p.b])),
                Shape::Arc(c) => c.emit(self.d[p.a], self.d[p.b], out),
                Shape::Curve(c) => {
                    // a curve leaves a straight side in that side's direction
                    let side = |q: Option<&Piece>| q.filter(|q| matches!(q.shape, Shape::Line)).map(|q| (self.d[q.b] - self.d[q.a]).normalized());
                    let (before, after) = (side(i.checked_sub(1).map(|k| &pieces[k])), side(pieces.get(i + 1)));
                    let mut best = c;
                    if before.is_some() || after.is_some() {
                        let (t0, t1) = (before.unwrap_or(self.direction(p.a)), after.unwrap_or(self.direction(p.b)));
                        let (err, curve, _) = self.curve(p.a, p.b, t0, t1);
                        if err <= math::max(p.err * 1.5, self.tol * 0.5) {
                            best = curve;
                        }
                    }
                    out.push(best);
                }
            }
        }
    }

    /// Direction of travel at a point.
    fn direction(&self, i: usize) -> Vec2 {
        let last = self.d.len() - 1;
        if i == 0 {
            self.start
        } else if i == last {
            self.end
        } else {
            let t = -passing(self.d, i, 0, last);
            if t.length_sq() < 0.5 { (self.d[last] - self.d[0]).normalized() } else { t }
        }
    }

    /// Splits where it must, then has the joints find better places and drops those not needed.
    fn pieces(&self) -> Vec<Piece> {
        const ROUNDS: usize = 4;
        let mut p = Vec::new();
        self.split(0, self.d.len() - 1, &mut p, 0);
        if self.coarse {
            return p;
        }
        for _ in 0..ROUNDS {
            let mut changed = false;
            let mut i = 1;
            while i < p.len() {
                let one = self.piece(p[i - 1].a, p[i].b);
                if one.err <= self.tol && one.segments() < p[i - 1].segments() + p[i].segments() {
                    p[i - 1] = one;
                    p.remove(i);
                    changed = true;
                } else {
                    i += 1;
                }
            }
            for i in 1..p.len() {
                changed |= self.shift(&mut p, i);
            }
            if !changed {
                break;
            }
        }
        p
    }

    /// Moves the joint between two pieces to where the worse of them is best.
    fn shift(&self, p: &mut [Piece], i: usize) -> bool {
        /// Not worth a change, squared px.
        const FINE: f64 = 0.01;
        let (a, b) = (p[i - 1].a, p[i].b);
        let mut at = p[i].a;
        let mut cost = math::max(p[i - 1].err, p[i].err);
        let segments = p[i - 1].segments() + p[i].segments();
        let mut step = (at - a).min(b - at) / 2;
        let mut moved = false;
        while step >= 1 && cost > FINE {
            let mut better = false;
            for to in [at.wrapping_sub(step), at + step] {
                if to <= a || to >= b || to > self.d.len() {
                    continue;
                }
                let (l, r) = (self.piece(a, to), self.piece(to, b));
                let c = math::max(l.err, r.err);
                if c < cost * 0.95 && l.segments() + r.segments() <= segments {
                    (p[i - 1], p[i]) = (l, r);
                    (at, cost) = (to, c);
                    better = true;
                    moved = true;
                    break;
                }
            }
            if !better {
                step /= 2;
            }
        }
        moved
    }

    fn split(&self, a: usize, b: usize, out: &mut Vec<Piece>, depth: i32) {
        let one = self.piece(a, b);
        if one.err <= self.tol || b - a < 2 {
            out.push(one);
            return;
        }
        if depth > 28 {
            out.extend((a..b).map(|i| self.piece(i, i + 1)));
            return;
        }
        // icon outlines are [line][cap][line] with no corner between: peel truly straight runs off
        // either end instead of bowing one cubic over all of it
        const MIN_RUN: usize = 16;
        let straight = |i: usize, j: usize| {
            let span = &self.d[i..=j];
            line_error(span).0 <= self.tol * 0.35 && (self.coarse || !is_bowed(span))
        };
        let at = straight_from(a, b, MIN_RUN, straight);
        if at - a >= MIN_RUN && at < b {
            self.split(a, at, out, depth + 1);
            self.split(at, b, out, depth + 1);
            return;
        }
        let at = straight_to(a, b, MIN_RUN, straight);
        if b - at >= MIN_RUN && at > a {
            self.split(a, at, out, depth + 1);
            self.split(at, b, out, depth + 1);
            return;
        }
        let at = one.worst.clamp(a + 1, b - 1);
        self.split(a, at, out, depth + 1);
        self.split(at, b, out, depth + 1);
    }

    /// The best single shape for a stretch: a straight line or a circle when that is what it is,
    /// a curve otherwise.
    fn piece(&self, a: usize, b: usize) -> Piece {
        /// Squared px: a circle this close is one, whatever a free curve might reach.
        const ROUND: f64 = 0.0225;
        if b - a == 1 {
            return Piece { a, b, shape: Shape::Line, err: 0.0, worst: a };
        }
        let span = &self.d[a..=b];
        let (line, at) = line_error(span);
        let as_line = Piece { a, b, shape: Shape::Line, err: line, worst: a + at };
        if line <= self.tol && (self.coarse || !is_bowed(span)) {
            return as_line;
        }
        let arc = if span.len() >= 6 { Circle::through(span) } else { None };
        if let Some((c, err)) = arc
            && err <= if self.coarse { self.tol } else { math::min(ROUND, self.tol) }
            && span.len() >= 16
        {
            return Piece { a, b, shape: Shape::Arc(c), err, worst: a };
        }
        let (err, curve, at) = self.curve(a, b, self.direction(a), self.direction(b));
        let as_curve = Piece { a, b, shape: Shape::Curve(curve), err, worst: a + at };
        if let Some((c, e)) = arc
            && e <= self.tol
            && (err > self.tol || e < err)
        {
            return Piece { a, b, shape: Shape::Arc(c), err: e, worst: a };
        }
        if line < err { as_line } else { as_curve }
    }

    /// Squared error, curve, and the index within the span of its worst point.
    fn curve(&self, a: usize, b: usize, t0: Vec2, t1: Vec2) -> (f64, Cubic, usize) {
        const ROUNDS: usize = 12;
        let span = &self.d[a..=b];
        let mut u = chord_lengths(span);
        let mut bez = generate(span, &u, t0, -t1);
        let (mut err, mut worst) = max_error(span, &bez, &u);
        let mut best = (err, bez, worst);
        if err >= self.tol * 16.0 {
            return best;
        }
        // good enough is not the end: the same curve usually gets several times closer for free
        for round in 0..ROUNDS {
            for (t, p) in u.iter_mut().zip(span) {
                *t = newton_raphson(&bez, *p, *t);
            }
            bez = generate(span, &u, t0, -t1);
            let before = err;
            (err, worst) = max_error(span, &bez, &u);
            if err < best.0 {
                best = (err, bez, worst);
            }
            if err > before * 0.95 || (round >= 3 && best.0 > self.tol) {
                break;
            }
        }
        best
    }
}

/// Largest squared distance of a point from the chord, and which one.
fn line_error(span: &[Vec2]) -> (f64, usize) {
    let (p, q) = (span[0], span[span.len() - 1]);
    if (q - p).length_sq() < 1e-12 {
        return (f64::MAX, span.len() / 2);
    }
    let mut worst = (0.0, span.len() / 2);
    for (i, &s) in span.iter().enumerate() {
        let e = dist_to_segment_sq(s, p, q);
        if e > worst.0 {
            worst = (e, i);
        }
    }
    worst
}

/// Does a stretch that would pass as a straight line bend steadily to one side? Then it is a flat
/// curve, and a line would show as an edge in it.
fn is_bowed(span: &[Vec2]) -> bool {
    /// px
    const BOW: f64 = 0.12;
    const MIN_POINTS: usize = 8;
    let n = span.len();
    if n < MIN_POINTS {
        return false;
    }
    let (p, q) = (span[0], span[n - 1]);
    let dir = (q - p).normalized();
    let len = (q - p).length();
    // the part of the distances that follows 4 t (1 - t), whatever their mean
    let shape = |t: f64| 4.0 * t * (1.0 - t) - 2.0 / 3.0;
    let (mut sr, mut ss, mut mean) = (0.0, 0.0, 0.0);
    let at = |s: Vec2| ((s - p).dot(dir) / len, dir.cross(s - p));
    for &s in span {
        let (t, r) = at(s);
        sr += r * shape(t);
        ss += shape(t) * shape(t);
        mean += r / n as f64;
    }
    let bow = sr / ss;
    let rest = span.iter().map(|&s| at(s)).map(|(t, r)| r - mean - bow * shape(t)).map(|e| e * e).sum::<f64>() / n as f64;
    bow.abs() > BOW && bow * bow > 1.5 * rest
}

/// The furthest point up to which the outline runs straight from `first`, or `first` itself when
/// that is less than `min_run`.
fn straight_from(first: usize, last: usize, min_run: usize, straight: impl Fn(usize, usize) -> bool) -> usize {
    if first + min_run > last || !straight(first, first + min_run) {
        return first;
    }
    let mut j = first + min_run;
    while j + 8 <= last && straight(first, j + 8) {
        j += 8;
    }
    while j < last && straight(first, j + 1) {
        j += 1;
    }
    j
}

/// The same towards the end.
fn straight_to(first: usize, last: usize, min_run: usize, straight: impl Fn(usize, usize) -> bool) -> usize {
    if last < first + min_run || !straight(last - min_run, last) {
        return last;
    }
    let mut j = last - min_run;
    while j >= first + 8 && straight(j - 8, last) {
        j -= 8;
    }
    while j > first && straight(j - 1, last) {
        j -= 1;
    }
    j
}

#[derive(Clone, Copy)]
struct Circle {
    center: Vec2,
    /// Angle from the first point to the last, with its sign; a whole ring is 2 pi.
    sweep: f64,
}

impl Circle {
    /// Algebraic least-squares circle (Kåsa) through the points, and the largest squared distance.
    fn through(span: &[Vec2]) -> Option<(Circle, f64)> {
        // around the first point: squares of page coordinates would cost digits
        let o = span[0];
        let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for p in span {
            let (x, y) = (p.x - o.x, p.y - o.y);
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
            return None;
        }
        let det_a = sxz * (m11 * m22 - m12 * m21) - m01 * (syz * m22 - m12 * sz) + m02 * (syz * m21 - m11 * sz);
        let det_b = m00 * (syz * m22 - m12 * sz) - sxz * (m10 * m22 - m12 * m20) + m02 * (m10 * sz - syz * m20);
        let det_c = m00 * (m11 * sz - syz * m21) - m01 * (m10 * sz - syz * m20) + sxz * (m10 * m21 - m11 * m20);
        let (ca, cb, cc) = (det_a / det, det_b / det, det_c / det);
        let c = v2(ca / 2.0, cb / 2.0);
        let r2 = cc + c.length_sq();
        if r2 <= 0.25 || r2 > 1e10 {
            return None;
        }
        let radius = r2.sqrt();
        let center = o + c;
        let off = |p: &Vec2| (*p - center).length() - radius;
        let err = span.iter().map(|p| off(p) * off(p)).fold(0.0, math::max);

        // unwrapped total sweep (handles full rings, where the chord is zero)
        let mut sweep = 0.0;
        for w in span.windows(2) {
            let (a, b) = (w[0] - center, w[1] - center);
            sweep += math::atan2(a.cross(b), a.dot(b));
        }
        (sweep.abs() >= 0.05 && sweep.abs() <= 2.05 * PI).then_some((Circle { center, sweep }, err))
    }

    fn pieces(&self) -> usize {
        ((self.sweep.abs() / (PI / 2.0) - 1e-6).ceil() as usize).max(1)
    }

    /// Cubic pieces of at most 90 degrees whose ends stay exactly at the given points (they are
    /// shared with neighbouring pieces and chains).
    fn emit(&self, from: Vec2, to: Vec2, out: &mut Vec<Cubic>) {
        let center = self.center;
        let (r_start, r_end) = ((from - center).length(), (to - center).length());
        let ang_start = math::atan2(from.y - center.y, from.x - center.x);
        let pieces = self.pieces();
        let piece_sweep = self.sweep / pieces as f64;
        let k = 4.0 / 3.0 * math::tan(piece_sweep / 4.0);
        let mut e0 = from;
        for i in 0..pieces {
            let t1 = (i + 1) as f64 / pieces as f64;
            let a0 = ang_start + piece_sweep * i as f64;
            let a1 = ang_start + piece_sweep * (i + 1) as f64;
            let r0 = r_start + (r_end - r_start) * (i as f64 / pieces as f64);
            let r1 = r_start + (r_end - r_start) * t1;
            let e1 = if i == pieces - 1 { to } else { center + v2(math::cos(a1), math::sin(a1)) * r1 };
            let t0v = v2(-math::sin(a0), math::cos(a0));
            let t1v = v2(-math::sin(a1), math::cos(a1));
            out.push(Cubic::new(e0, e0 + t0v * (k * r0), e1 - t1v * (k * r1), e1));
            e0 = e1;
        }
    }
}

/// A closed outline that is a circle or an ellipse, as four curves. Centre, axes and tilt come from
/// the area it encloses, where the noise of single points averages out.
fn ellipse(ring: &[Vec2], tol_sq: f64) -> Option<[Cubic; 4]> {
    /// Root mean square distance (px) of its points.
    const SPREAD: f64 = 0.2;
    /// Axes nearer to each other than this (px) make a circle.
    const ROUND: f64 = 0.25;
    /// Half the height (px) up to which a long shape is a line.
    const FLAT: f64 = 2.0;
    /// A tilt this small (degrees) is none.
    const UPRIGHT: f64 = 1.5;
    let n = ring.len();
    if n < 8 {
        return None;
    }
    // area, centroid and second moments of the polygon, around its first point
    let o = ring[0];
    let (mut area, mut mx, mut my, mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (ring[i] - o, ring[(i + 1) % n] - o);
        let c = p.cross(q);
        area += c / 2.0;
        mx += c * (p.x + q.x) / 6.0;
        my += c * (p.y + q.y) / 6.0;
        xx += c * (p.x * p.x + p.x * q.x + q.x * q.x) / 12.0;
        yy += c * (p.y * p.y + p.y * q.y + q.y * q.y) / 12.0;
        xy += c * (p.x * q.y + 2.0 * p.x * p.y + 2.0 * q.x * q.y + q.x * p.y) / 24.0;
    }
    if area.abs() < 4.0 {
        return None;
    }
    let (cx, cy) = (mx / area, my / area);
    let (xx, xy, yy) = (xx / area - cx * cx, xy / area - cx * cy, yy / area - cy * cy);
    let half = (((xx - yy) / 2.0) * ((xx - yy) / 2.0) + xy * xy).sqrt();
    let (big, small) = ((xx + yy) / 2.0 + half, (xx + yy) / 2.0 - half);
    if !(small > 0.0) {
        return None;
    }
    let (mut a, mut b) = (2.0 * big.sqrt(), 2.0 * small.sqrt());
    // a line with rounded ends is within a fraction of a pixel of a very flat ellipse, except at its tips
    if b < FLAT && a > 5.0 * b {
        return None;
    }
    let mut tilt = 0.5 * math::atan2(2.0 * xy, xx - yy);
    if a - b < ROUND {
        a = (a * b).sqrt();
        b = a;
        tilt = 0.0;
    }
    let quarter = (tilt / (PI / 2.0)).round_ties_even() * (PI / 2.0);
    if (tilt - quarter).abs() < UPRIGHT * PI / 180.0 {
        tilt = quarter;
    }
    let center = o + v2(cx, cy);
    let (u, v) = (v2(math::cos(tilt), math::sin(tilt)), v2(-math::sin(tilt), math::cos(tilt)));
    let mut sum = 0.0;
    for &p in ring {
        let q = p - center;
        let (s, t) = (q.dot(u), q.dot(v));
        let g = 2.0 * ((s / (a * a)) * (s / (a * a)) + (t / (b * b)) * (t / (b * b))).sqrt();
        let off = ((s / a) * (s / a) + (t / b) * (t / b) - 1.0) / g;
        // written so that a NaN fails as well
        if !(off * off <= tol_sq) {
            return None;
        }
        sum += off * off;
    }
    if (sum / n as f64).sqrt() > SPREAD {
        return None;
    }
    // same way round as the ring
    let v = if area < 0.0 { -v } else { v };
    let k = 4.0 / 3.0 * math::tan(PI / 8.0);
    let at = |i: usize| -> (Vec2, Vec2) {
        // vertex and the direction of travel there, scaled for the handles
        match i % 4 {
            0 => (center + u * a, v * (b * k)),
            1 => (center + v * b, u * (-a * k)),
            2 => (center - u * a, v * (-b * k)),
            _ => (center - v * b, u * (a * k)),
        }
    };
    Some(std::array::from_fn(|i| {
        let ((p, t), (q, s)) = (at(i), at(i + 1));
        Cubic::new(p, p + t, q - s, q)
    }))
}

/// Points a direction is taken from. Neighbours are about a pixel apart and off by a tenth, so two
/// of them alone say little.
const TANGENT_POINTS: usize = 6;

fn left_tangent(pts: &[Vec2], i: usize, limit: usize) -> Vec2 {
    leaving(pts[i], (i + 1..=limit.min(i + TANGENT_POINTS)).map(|j| pts[j]))
        .or_else(|| (i + 1..=limit).map(|j| pts[j] - pts[i]).find(|t| t.length_sq() > 1e-12))
        .map_or(v2(1.0, 0.0), Vec2::normalized)
}

fn right_tangent(pts: &[Vec2], i: usize, limit: usize) -> Vec2 {
    leaving(pts[i], (limit.max(i.saturating_sub(TANGENT_POINTS))..i).rev().map(|j| pts[j]))
        .or_else(|| (limit..i).rev().map(|j| pts[j] - pts[i]).find(|t| t.length_sq() > 1e-12))
        .map_or(v2(-1.0, 0.0), Vec2::normalized)
}

/// Direction in which a curve leaves `from` towards the given points: `from + a s + b s²` by least
/// squares, s being the distance walked.
fn leaving(from: Vec2, pts: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let (mut s2, mut s3, mut s4) = (0.0, 0.0, 0.0);
    let (mut p1, mut p2) = (v2(0.0, 0.0), v2(0.0, 0.0));
    let (mut s, mut prev, mut n) = (0.0, from, 0);
    for p in pts {
        s += (p - prev).length();
        prev = p;
        let (q, ss) = (p - from, s * s);
        s2 += ss;
        s3 += ss * s;
        s4 += ss * ss;
        p1 = p1 + q * s;
        p2 = p2 + q * ss;
        n += 1;
    }
    let det = s2 * s4 - s3 * s3;
    // with few points a straight line is the better guess
    let t = if n >= 4 && det > 1e-9 { p1 * (s4 / det) - p2 * (s3 / det) } else { p1 };
    (t.length_sq() > 1e-12).then_some(t)
}

/// Direction of a curve at one of its points, backwards, from the points on both sides.
fn passing(d: &[Vec2], at: usize, first: usize, last: usize) -> Vec2 {
    let k = (TANGENT_POINTS / 2 + 1).min(at - first).min(last - at);
    let mut t = v2(0.0, 0.0);
    for j in 1..=k {
        // least squares over evenly spaced points: the farther pair counts more
        t = t + (d[at - j] - d[at + j]) * j as f64;
    }
    t.normalized()
}

/// Direction of travel at the seam of a ring whose first point is repeated at the end.
fn passing_ring(d: &[Vec2]) -> Vec2 {
    let n = d.len() - 1;
    let k = (TANGENT_POINTS / 2 + 1).min(n / 2);
    let mut t = v2(0.0, 0.0);
    for j in 1..=k {
        t = t + (d[j % n] - d[n - j]) * j as f64;
    }
    if t.length_sq() < 1e-12 { (d[1] - d[0]).normalized() } else { t.normalized() }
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
