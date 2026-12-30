//! Structural corner detection after Selinger, "Potrace: a polygon-based tracing algorithm"
//! (2003), sections 2.2-2.3, implemented from the paper. The staircase chain is first reduced to
//! its optimal polygon: the fewest straight segments (each within a half-pixel max-norm band,
//! extended by one vertex at both ends), ties broken by a deviation penalty. Corner decisions are
//! then made per polygon vertex from its own two edges only, so two right-angle corners three
//! lattice steps apart both survive, while a circle's polygon has many short, shallow turns.

use crate::chain::{self, Line, SHORT_RUN};
use crate::geometry::{Vec2, v2};
use crate::image::{Image, Rgba};
use crate::math::{self, wrap};
use std::f64::consts::PI;

/// Cap on one straight run's look-ahead; bounds the tables on long sides.
const MAX_RUN: usize = 24;
/// Closed chains: number of start offsets tried for the cyclic optimum.
const MAX_STARTS: usize = 12;

struct Path {
    count: i32,
    penalty: f64,
    vertices: Vec<usize>,
}

/// Polygon vertex indices (ascending, into the lattice chain). Open chains always include both
/// ends; closed chains (first == last point) list each vertex once. `None` when no straight runs
/// connect them, which cannot happen on a lattice staircase but does on centre lines.
pub fn optimal_polygon(pts: &[Vec2], closed: bool) -> Option<Vec<i32>> {
    let n = if closed { pts.len() - 1 } else { pts.len() };
    if n < 2 {
        return Some(Vec::new());
    }
    if closed && n < 4 {
        return Some((0..n as i32).collect());
    }
    let origin = pts[0];
    // closed: unrolled, so every start offset sees a full turn
    let p: Vec<Vec2> = (0..if closed { 3 * n } else { n }).map(|i| pts[i % n] - origin).collect();
    let reach = reach_lengths(&p, n, closed);
    let sums = PrefixSums::new(&p);

    let max_end = |i: usize| -> usize {
        if closed {
            let lo = (i + n - 1) % n;
            return (i as i32 + (reach[lo] as i32 - 2).min(n as i32 - 3)).max(0) as usize;
        }
        let l = i.saturating_sub(1);
        let far = l + reach[l];
        if far >= n - 1 { n - 1 } else { far.saturating_sub(1) }
    };
    let shortest = |from: usize, to: usize| -> Option<Path> {
        let m = to - from;
        let mut cnt = vec![i32::MAX; m + 1];
        let mut pen = vec![0f64; m + 1];
        let mut prev = vec![0usize; m + 1];
        cnt[0] = 0;
        for a in 0..m {
            if cnt[a] == i32::MAX {
                continue;
            }
            let i = from + a;
            for j in i + 1..=max_end(i).min(to) {
                let b = j - from;
                let c = cnt[a] + 1;
                if c > cnt[b] {
                    continue;
                }
                let pp = pen[a] + sums.penalty(i, j);
                if c < cnt[b] || pp < pen[b] - 1e-12 {
                    cnt[b] = c;
                    pen[b] = pp;
                    prev[b] = a;
                }
            }
        }
        if cnt[m] == i32::MAX {
            return None;
        }
        let mut vertices = Vec::new();
        let mut b = m;
        while b > 0 {
            vertices.push(from + b);
            b = prev[b];
        }
        vertices.push(from);
        vertices.reverse();
        if closed {
            vertices.pop(); // the end repeats the start
        }
        Some(Path { count: cnt[m], penalty: pen[m], vertices })
    };

    if !closed {
        return Some(shortest(0, n - 1)?.vertices.into_iter().map(|v| v as i32).collect());
    }
    // every polygon has a vertex within one clipped run of any index: start from the tightest
    // spot (usually a sharp corner) and try the offsets inside its run
    let mut s0 = 0;
    for i in 1..n {
        if reach[i] < reach[s0] {
            s0 = i;
        }
    }
    let starts = reach[s0].saturating_sub(1).clamp(1, MAX_STARTS);
    let mut best: Option<Path> = None;
    for k in 0..starts {
        let st = s0 + k;
        if let Some(p) = shortest(st, st + n)
            && best.as_ref().is_none_or(|b| p.count < b.count || (p.count == b.count && p.penalty < b.penalty - 1e-9))
        {
            best = Some(p);
        }
    }
    let mut result: Vec<i32> = best?.vertices.into_iter().map(|v| (v % n) as i32).collect();
    result.sort_unstable();
    Some(result)
}

/// Corner candidates: polygon vertices (never open-chain ends) whose turn between the two adjacent
/// polygon edges reaches `min_turn_deg`. The half-pixel band lets an optimal vertex sit a lattice
/// step or two off the actual corner, so each candidate first moves (within 2 steps, between its
/// neighbours) to the point nearest the intersection of its two edges' lattice lines; `poly` is
/// updated to match.
pub fn corners(pts: &[Vec2], closed: bool, poly: &mut [i32], min_turn_deg: f64) -> Vec<i32> {
    let mut result = Vec::new();
    let m = poly.len();
    if m < 3 {
        return result;
    }
    let n = (if closed { pts.len() - 1 } else { pts.len() }) as i32;
    let at = |i: i32| pts[(if closed { wrap(i, n) } else { i }) as usize];
    let steps = |from: i32, to: i32| if closed { wrap(to - from, n) } else { to - from };
    let lattice_line = |from: i32, to: i32, dir: i32| -> Line {
        let steps = if dir > 0 { steps(from, to) } else { steps(to, from) };
        let skip = if steps >= 8 { 2 } else { 0 };
        let span: Vec<Vec2> = (skip..=steps.min(16)).map(|s| at(from + dir * s)).collect();
        principal_line(&span)
    };
    let range = if closed { 0..m } else { 1..m - 1 };
    for k in range {
        let (ia, iv, ib) = (poly[(k + m - 1) % m], poly[k], poly[(k + 1) % m]);
        let (a, v, b) = (pts[ia as usize], pts[iv as usize], pts[ib as usize]);
        if turn(v - a, b - v) < min_turn_deg {
            continue;
        }
        // the lattice lines of both edges (their shoulders excluded) meet at the corner
        let (l_in, l_out) = (lattice_line(iv, ia, -1), lattice_line(iv, ib, 1));
        let mut best = iv;
        let cr = l_in.dir.cross(l_out.dir);
        if cr.abs() > 0.2 {
            let t = (l_out.pt - l_in.pt).cross(l_out.dir) / cr;
            let apex = l_in.pt + l_in.dir * t;
            let (back, fwd) = (steps(ia, iv), steps(iv, ib));
            let mut best_dist = v.dist_sq(apex);
            for d in -2..=2 {
                if d == 0 || d <= -back || d >= fwd {
                    continue;
                }
                let w = if closed { wrap(iv + d, n) } else { iv + d };
                let dist = pts[w as usize].dist_sq(apex);
                if dist < best_dist - 1e-9 {
                    best_dist = dist;
                    best = w;
                }
            }
        }
        poly[k] = best;
        result.push(best);
    }
    poly.sort_unstable();
    result.sort_unstable();
    result
}

/// Centroid and principal direction (oriented first to last) of a point run.
fn principal_line(span: &[Vec2]) -> Line {
    let (mut mx, mut my) = (0.0, 0.0);
    for q in span {
        mx += q.x;
        my += q.y;
    }
    mx /= span.len() as f64;
    my /= span.len() as f64;
    let (cxx, cxy, cyy) = chain::covariance(span.iter().copied(), mx, my);
    let theta = 0.5 * math::atan2(2.0 * cxy, cxx - cyy);
    let d = v2(math::cos(theta), math::sin(theta));
    Line { pt: v2(mx, my), dir: if d.dot(span[span.len() - 1] - span[0]) < 0.0 { -d } else { d } }
}

/// One side of a corner: the run from it to the next corner, at most ten points.
struct Flank {
    pt: Vec2,
    /// Pointing away from the corner.
    dir: Vec2,
    /// Run length before the shoulder is dropped.
    count: usize,
    /// The run's farthest distance from the corner.
    reach: f64,
    /// Does another corner end the run?
    pinned: bool,
}

/// A line one pixel wide ends in a single step across it: too little for the polygon, which puts one
/// corner somewhere near. Such ends are found on the lattice chain, and get both their corners.
pub fn square_ends(pts: &[Vec2], closed: bool, corners: &mut Vec<i32>) {
    const SIDE: i32 = SHORT_RUN as i32;
    let n = (if closed { pts.len() - 1 } else { pts.len() }) as i32;
    if n < 2 * SIDE + 2 {
        return;
    }
    let at = |i: i32| if closed { Some(pts[wrap(i, n) as usize]) } else { (0..n).contains(&i).then(|| pts[i as usize]) };
    for i in 0..n {
        let (Some(a), Some(b), Some(far_a), Some(far_b)) = (at(i), at(i + 1), at(i - SIDE), at(i + 1 + SIDE)) else { continue };
        let (back, fore) = (far_a - a, far_b - b);
        // both sides are straight, exactly side by side, and the step goes across
        if back != fore || back.length_sq() < 0.8 * (SIDE * SIDE) as f64 || (b - a).dot(back.normalized()).abs() > 0.35 {
            continue;
        }
        let next = if closed { wrap(i + 1, n) } else { i + 1 };
        corners.retain(|&c| {
            let far = |c: i32| (0..=SIDE).all(|s| c != if closed { wrap(i - s, n) } else { i - s } && c != if closed { wrap(i + 1 + s, n) } else { i + 1 + s });
            far(c)
        });
        corners.extend([i, next]);
        corners.sort_unstable();
        corners.dedup();
    }
}

/// Two corners side by side: the end of a line about one pixel wide, if long sides run back from both
/// in parallel and stay as close as that. Such an end is too short to be measured, and without its corners the whole line
/// would be one closed curve.
fn bar_end(pts: &[Vec2], closed: bool, corners: &[i32], c: i32) -> bool {
    /// px between the two sides
    const BAR: f64 = 1.8;
    let n = (if closed { pts.len() - 1 } else { pts.len() }) as i32;
    let at = |i: i32| if closed { Some(wrap(i, n)) } else { (0..n).contains(&i).then_some(i) };
    let is_corner = |i: i32| at(i).is_some_and(|i| corners.binary_search(&i).is_ok());
    // the long side that leaves corner `i` towards `dir`: how it runs, and a point some way along
    let side = |i: i32, dir: i32| -> Option<(Vec2, Vec2)> {
        for s in 1..=SHORT_RUN as i32 {
            if is_corner(i + dir * s) {
                return None;
            }
        }
        let far = pts[at(i + dir * SHORT_RUN as i32)? as usize];
        Some(((far - pts[at(i)? as usize]).normalized(), far))
    };
    [-1, 1].into_iter().any(|dir| {
        is_corner(c + dir)
            && matches!((side(c, -dir), side(c + dir, dir)), (Some((a, p)), Some((b, q))) if a.dot(b) > 0.9 && p.dist_sq(q) <= BAR * BAR)
    })
}

/// Corner validation on the current (refined) geometry, using only the vertex's own two polygon
/// edges. The corner stays when (1) the turn between its flank lines reaches `min_turn_deg` and
/// (2) the source image actually fills the corner: at the flank lines' intersection the convex
/// side's coverage is about interior angle / 360 for a real corner, but near zero where a curve (a
/// small circle) cuts across it. An acute tip's expected coverage is near zero too, so there (3)
/// the pixels around the apex must fit a sharp wedge better than a rounded tip.
pub fn validate(pts: &[Vec2], closed: bool, corners: &[i32], c: i32, min_turn_deg: f64, img: &Image, left: Option<Rgba>, right: Option<Rgba>) -> bool {
    let n = (if closed { pts.len() - 1 } else { pts.len() }) as i32;
    let corner = pts[c as usize];
    let flank = |dir: i32| -> Flank {
        const CAP: i32 = 10;
        let mut span: Vec<Vec2> = Vec::with_capacity(CAP as usize + 1);
        let mut pinned = false;
        for s in 1..=CAP {
            let j = c + dir * s;
            let w = if closed { wrap(j, n) } else { j };
            if w < 0 || w >= n {
                break;
            }
            if corners.binary_search(&w).is_ok() {
                pinned = true;
                break;
            }
            span.push(pts[w as usize]);
            if !closed && (w == 0 || w == n - 1) {
                break;
            }
        }
        let count = span.len();
        if count == 0 {
            return Flank { pt: corner, dir: v2(0.0, 0.0), count: 0, reach: 0.0, pinned: true };
        }
        let far = span.iter().map(|q| q.dist_sq(corner)).fold(f64::NEG_INFINITY, math::max);
        let reach = far.sqrt() + if pinned { 1.0 } else { 0.0 };
        if span.len() >= 4 {
            span.remove(0); // the bent shoulder
        }
        if span.len() < 2 {
            span.insert(0, corner);
        }
        let line = principal_line(&span);
        Flank { pt: line.pt, dir: line.dir, count, reach, pinned }
    };
    let (f_in, f_out) = (flank(-1), flank(1));
    if f_in.count == 0 || f_out.count == 0 {
        return bar_end(pts, closed, corners, c);
    }
    let (d_in, d_out) = (-f_in.dir, f_out.dir); // the first points into the corner
    let deg = turn(d_in, d_out);

    // the apex of two flank lines, or None when they are near-parallel or meet implausibly far
    // from the corner point
    let apex = |din: Vec2, dout: Vec2, max_dist: f64| -> Option<Vec2> {
        let cross = din.cross(dout);
        if cross.abs() < 0.2 {
            return None;
        }
        let t = (f_out.pt - f_in.pt).cross(dout) / cross;
        let a = f_in.pt + din * t;
        (a.dist_sq(corner) <= max_dist * max_dist).then_some(a)
    };
    // does the source fill the corner of these two flank lines?
    let filled = |din: Vec2, dout: Vec2, turn_deg: f64, need: f64| -> bool {
        if left.is_none() && right.is_none() {
            return true;
        }
        let Some(a) = apex(din, dout, 2.0) else { return true }; // no evidence either way
        let cover_left = chain::cover_left(img, left, right, a);
        if cover_left.is_nan() {
            return true;
        }
        // turning left (cross < 0 with y down) puts the wedge on the left side
        let cover = if din.cross(dout) < 0.0 { cover_left } else { 1.0 - cover_left };
        let expected = (180.0 - turn_deg) / 360.0;
        cover >= need * expected
    };
    // an acute tip (interior angle under 90 degrees) whose pixels say it is rounded
    let rounded_tip = || -> bool {
        if deg <= MIN_TIP_TURN_DEG || (left.is_none() && right.is_none()) {
            return false;
        }
        apex(d_in, d_out, 5.0).is_some_and(|a| round_tip(img, left, right, a, -d_in, d_out, &f_in, &f_out, corner))
    };

    let (short_in, short_out) = (f_in.count < SHORT_RUN, f_out.count < SHORT_RUN);
    // both edges short: a small round shape's polygon is the usual suspect, so demand more
    let need = if f_in.count < 8 && f_out.count < 8 { 0.6 } else { 0.3 };
    if short_in == short_out {
        return deg >= min_turn_deg && filled(d_in, d_out, deg, need) && !rounded_tip();
    }
    // a thin bar's end: two to five bent points whose own direction is mostly noise, so the
    // lattice polygon's turn stands and the image decides, with a square end, or the end's own
    // direction when that is a clear corner too
    let long = if short_in { d_out } else { d_in };
    let mut sq = v2(-long.y, long.x);
    if sq.dot(if short_in { d_in } else { d_out }) < 0.0 {
        sq = -sq;
    }
    if filled(if short_in { sq } else { d_in }, if short_in { d_out } else { sq }, 90.0, 0.3) {
        return true;
    }
    deg >= min_turn_deg && filled(d_in, d_out, deg, need)
}

/// Only acute tips (interior angle under 90 degrees) get the rounded-tip test.
const MIN_TIP_TURN_DEG: f64 = 90.0;
/// Tip radii tried against the sharp wedge (px).
const TIP_RADII: [f64; 7] = [0.5, 0.8, 1.1, 1.5, 2.0, 2.6, 3.3];

/// Sharp corner or rounded tip? Both are rendered with box-filter anti-aliasing (4x4 per pixel)
/// from the same two flank lines and compared with the source pixels around the apex. A real
/// corner fits radius 0 best; a narrow rounded tip (a tapering stripe's end) fits a clearly better
/// radius. Pixels whose colour is no blend of the two regions are skipped. The arc's tangent
/// points must stay on the flanks: at most a flank's reach, or half of it when another corner
/// ends that flank.
fn round_tip(img: &Image, left: Option<Rgba>, right: Option<Rgba>, apex: Vec2, e1: Vec2, e2: Vec2, f1: &Flank, f2: &Flank, corner: Vec2) -> bool {
    let (e1, e2) = (e1.normalized(), e2.normalized());
    let cross = e1.cross(e2);
    if cross.abs() < 0.2 {
        return false;
    }
    // the wedge lies on the left of the chain when the path turns left
    let wedge_left = -cross < 0.0;
    let sgn = cross.signum();
    let half = math::acos(e1.dot(e2).clamp(-1.0, 1.0)) / 2.0;
    let (sin_h, tan_h) = (math::sin(half), math::tan(half));
    let bis = (e1 + e2).normalized();
    let limit = |f: &Flank| if f.pinned { f.reach / 2.0 } else { f.reach };
    let t_max = math::min(limit(f1), limit(f2));

    // window: pixels around the apex and the corner point, not beyond either flank's reach
    let mid = (apex + corner) * 0.5;
    let rad = 3.2 + apex.dist_sq(corner).sqrt() / 2.0;
    let mut obs: Vec<(f64, f64, f64)> = Vec::new();
    for y in (mid.y - rad).floor() as i32..=(mid.y + rad).ceil() as i32 {
        for x in (mid.x - rad).floor() as i32..=(mid.x + rad).ceil() as i32 {
            let q = v2(x as f64 + 0.5, y as f64 + 0.5);
            if q.dist_sq(mid) > rad * rad {
                continue;
            }
            let rel = q - apex;
            if rel.dot(e1) > f1.reach + 0.5 || rel.dot(e2) > f2.reach + 0.5 {
                continue;
            }
            let cl = chain::pixel_cover_left(img, left, right, x, y);
            if !cl.is_nan() {
                obs.push((x as f64, y as f64, if wedge_left { cl } else { 1.0 - cl }));
            }
        }
    }
    if obs.len() < 6 {
        return false;
    }
    let residual = |r: f64| -> f64 {
        let centre = apex + bis * (r / sin_h);
        let cut = r / tan_h * math::cos(half); // depth of the tangent points along the bisector
        let mut sum = 0.0;
        for &(x, y, cover) in &obs {
            let mut hit = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let q = v2(x + (sx as f64 + 0.5) / 4.0, y + (sy as f64 + 0.5) / 4.0) - apex;
                    if sgn * e1.cross(q) < 0.0 || sgn * q.cross(e2) < 0.0 {
                        continue;
                    }
                    if r > 0.0 && q.dot(bis) < cut && (q + apex).dist_sq(centre) > r * r {
                        continue;
                    }
                    hit += 1;
                }
            }
            let d = hit as f64 / 16.0 - cover;
            sum += d * d;
        }
        sum
    };
    let sharp = residual(0.0);
    let (mut best, mut best_r) = (f64::MAX, 0.0);
    for r in TIP_RADII {
        if r / tan_h > t_max {
            break;
        }
        let res = residual(r);
        if res < best {
            (best, best_r) = (res, r);
        }
    }
    best_r >= 0.8 && best < 0.7 * sharp - 0.02
}

/// Angle between two directions, in degrees.
fn turn(a: Vec2, b: Vec2) -> f64 {
    let (l1, l2) = (a.length(), b.length());
    if l1 < 1e-9 || l2 < 1e-9 {
        return 0.0;
    }
    math::acos((a.dot(b) / (l1 * l2)).clamp(-1.0, 1.0)) * (180.0 / PI)
}

/// Per start point, the number of steps that stay straight: the lattice points up to there all lie
/// within half a pixel (max norm) of one line, and the run does not use all four directions.
/// Incremental: the feasible lines y = a*x + c (|a| <= 1, and the steep mirror x = a*y + c) form a
/// convex region in (a, c) per slope sign; each point clips it by two half-planes.
fn reach_lengths(p: &[Vec2], n: usize, closed: bool) -> Vec<usize> {
    let mut regions: [Region; 4] = std::array::from_fn(|_| Region::default());
    let mut scratch = Region::default();
    (0..n)
        .map(|s| {
            for (r, reg) in regions.iter_mut().enumerate() {
                if r % 2 == 0 { reg.reset(0.0, 1.0) } else { reg.reset(-1.0, 0.0) }
            }
            let mut dirs = 0;
            let max_t = (if closed { n - 1 } else { n - 1 - s }).min(MAX_RUN);
            let mut t = 0;
            while t < max_t {
                let k = s + t + 1;
                let step = p[k] - p[k - 1];
                let d = if step.x > 0.5 {
                    1
                } else if step.x < -0.5 {
                    2
                } else if step.y > 0.5 {
                    4
                } else {
                    8
                };
                if dirs | d == 15 {
                    break;
                }
                let q = p[k] - p[s];
                let mut any = false;
                for (r, reg) in regions.iter_mut().enumerate() {
                    if reg.count == 0 {
                        continue;
                    }
                    let (u, v) = if r >= 2 { (q.y, q.x) } else { (q.x, q.y) }; // line v = a*u + c
                    // the line meets the square around (u, v) iff its range over [u - 1/2, u + 1/2]
                    // overlaps [v - 1/2, v + 1/2]
                    let (lo, hi) = if r % 2 == 0 { (u - 0.5, u + 0.5) } else { (u + 0.5, u - 0.5) };
                    reg.clip(lo, 1.0, v + 0.5, &mut scratch); // a*lo + c <= v + 1/2
                    reg.clip(-hi, -1.0, -(v - 0.5), &mut scratch); // a*hi + c >= v - 1/2
                    any |= reg.count > 0;
                }
                if !any {
                    break;
                }
                dirs |= d;
                t += 1;
            }
            t
        })
        .collect()
}

const CAP: usize = 48;

/// A small convex polygon in (a, c) line-parameter space, clipped in place.
struct Region {
    v: Box<[(f64, f64); CAP]>,
    count: usize,
}

impl Default for Region {
    fn default() -> Self {
        Region { v: Box::new([(0.0, 0.0); CAP]), count: 0 }
    }
}

impl Region {
    fn reset(&mut self, a_lo: f64, a_hi: f64) {
        self.v[..4].copy_from_slice(&[(a_lo, -2.0), (a_hi, -2.0), (a_hi, 2.0), (a_lo, 2.0)]);
        self.count = 4;
    }

    /// Sutherland-Hodgman clip by alpha*a + beta*c <= gamma (closed, tiny slack).
    #[inline]
    fn clip(&mut self, alpha: f64, beta: f64, gamma: f64, scratch: &mut Region) {
        const EPS: f64 = 1e-6; // lattice lines touch the band exactly all the time
        let count = self.count;
        if count == 0 {
            return;
        }
        let side = |p: (f64, f64)| alpha * p.0 + beta * p.1 - gamma;
        // usual case: every vertex is inside and nothing changes
        if count < CAP && self.v[..count].iter().all(|&p| side(p) <= EPS) {
            return;
        }
        let mut m = 0;
        let mut p = self.v[count - 1];
        let mut fp = side(p);
        for i in 0..count {
            if m >= CAP - 1 {
                break;
            }
            let q = self.v[i];
            let fq = side(q);
            if (fp <= EPS) != (fq <= EPS) {
                let t = fp / (fp - fq);
                scratch.v[m] = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                m += 1;
            }
            if fq <= EPS {
                scratch.v[m] = q;
                m += 1;
            }
            (p, fp) = (q, fq);
        }
        std::mem::swap(&mut self.v, &mut scratch.v);
        self.count = m;
    }
}

/// Segment penalty (paper section 2.2.3 in spirit): chord length times the RMS distance of the
/// covered lattice points from the chord, in constant time from prefix sums.
struct PrefixSums<'a> {
    p: &'a [Vec2],
    /// x, y, xx, xy, yy
    s: Vec<[f64; 5]>,
}

impl<'a> PrefixSums<'a> {
    fn new(p: &'a [Vec2]) -> Self {
        let mut s = vec![[0f64; 5]; p.len() + 1];
        for (i, q) in p.iter().enumerate() {
            let a = s[i];
            s[i + 1] = [a[0] + q.x, a[1] + q.y, a[2] + q.x * q.x, a[3] + q.x * q.y, a[4] + q.y * q.y];
        }
        PrefixSums { p, s }
    }

    #[inline]
    fn penalty(&self, i: usize, j: usize) -> f64 {
        let e = self.p[j] - self.p[i];
        let l = (e.x * e.x + e.y * e.y).sqrt();
        if l < 1e-12 {
            return 0.0;
        }
        let (ux, uy) = (e.x / l, e.y / l);
        let c = (j - i + 1) as f64;
        let (a, b) = (&self.s[i], &self.s[j + 1]);
        let (sx, sy, sxx, sxy, syy) = (b[0] - a[0], b[1] - a[1], b[2] - a[2], b[3] - a[3], b[4] - a[4]);
        // signed distance from the chord = w(p) - w(p_i), w(p) = x*uy - y*ux
        let sw = uy * sx - ux * sy;
        let sww = uy * uy * sxx - 2.0 * ux * uy * sxy + ux * ux * syy;
        let w0 = self.p[i].x * uy - self.p[i].y * ux;
        let ss = math::max(0.0, sww - 2.0 * w0 * sw + c * w0 * w0);
        l * (ss / c).sqrt()
    }
}
