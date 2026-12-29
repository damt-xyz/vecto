//! Where strokes meet: collinear pieces become one stroke, ends land on exact intersections, and
//! measured angles return to round values.

use super::circles::Circle;
use super::skeleton::Sheet;
use super::line_tol;
use crate::bezier;
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::math;
use std::collections::HashMap;
use std::f64::consts::PI;

type Cell = (i32, i32);

fn cell(p: Vec2, size: f64) -> Cell {
    ((p.x / size).floor() as i32, (p.y / size).floor() as i32)
}

/// Straight enough to take part in junctions.
fn straight(c: &Cubic) -> bool {
    c.is_line_within(0.05)
}

fn first(s: &StrokePath) -> Vec2 {
    s.segments[0].p0
}

fn last(s: &StrokePath) -> Vec2 {
    s.segments[s.segments.len() - 1].p3
}

/// Largest gap between the facing ends of two collinear pieces the weld still bridges: a crossing's
/// opposite arms share the junction pixel, and a broken scan line leaves a few paper pixels.
const MERGE_GAP: f64 = 4.5;
/// Largest direction mismatch (degrees) of a weldable pair.
pub const MERGE_ANGLE_DEG: f64 = 15.0;

/// Welds collinear pieces of one straight stroke across the junctions and scan gaps that split
/// them, always the first weldable pair in stroke order. A weld changes only the merged stroke, so
/// the next first pair is one of its own or the next untested one; candidates come from a grid of
/// stroke ends.
pub fn weld_collinear(strokes: &mut Vec<StrokePath>) {
    let n = strokes.len();
    if n < 2 {
        return;
    }
    let mut dead = vec![false; n];
    let mut grid: HashMap<Cell, Vec<usize>> = HashMap::new();
    for (i, s) in strokes.iter().enumerate().filter(|(_, s)| !s.closed) {
        for p in [first(s), last(s)] {
            grid.entry(cell(p, MERGE_GAP)).or_default().push(i);
        }
    }
    // the first stroke that welds with s: only later ones, or earlier ones too
    let partner = |strokes: &[StrokePath], dead: &[bool], grid: &HashMap<Cell, Vec<usize>>, s: usize, forward_only: bool| {
        let mut cand: Vec<usize> = Vec::new();
        for p in [first(&strokes[s]), last(&strokes[s])] {
            let (cx, cy) = cell(p, MERGE_GAP);
            for gy in cy - 1..=cy + 1 {
                for gx in cx - 1..=cx + 1 {
                    cand.extend(grid.get(&(gx, gy)).into_iter().flatten().filter(|&&t| t != s && !dead[t] && (!forward_only || t > s)));
                }
            }
        }
        cand.sort_unstable();
        cand.dedup();
        cand.into_iter().find_map(|t| {
            let (a, b) = (&strokes[s.min(t)], &strokes[s.max(t)]);
            if (a.width - b.width).abs() > math::max(1.0, 0.3 * math::min(a.width, b.width)) {
                return None;
            }
            weld(a, b).map(|merged| (t, merged))
        })
    };
    for i in 0..n {
        if dead[i] || strokes[i].closed {
            continue;
        }
        let mut hit = partner(strokes, &dead, &grid, i, true);
        let mut m = i;
        while let Some((j, segments)) = hit {
            let (lo, hi) = (m.min(j), m.max(j));
            for k in [lo, hi] {
                for p in [first(&strokes[k]), last(&strokes[k])] {
                    if let Some(list) = grid.get_mut(&cell(p, MERGE_GAP))
                        && let Some(at) = list.iter().position(|&t| t == k)
                    {
                        list.remove(at);
                    }
                }
            }
            strokes[lo].width = math::max(strokes[lo].width, strokes[hi].width);
            strokes[lo].segments = segments;
            dead[hi] = true;
            for p in [first(&strokes[lo]), last(&strokes[lo])] {
                grid.entry(cell(p, MERGE_GAP)).or_default().push(lo);
            }
            m = lo;
            hit = partner(strokes, &dead, &grid, m, false);
        }
    }
    let mut dead = dead.into_iter();
    strokes.retain(|_| !dead.next().unwrap());
}

/// The two strokes as one, when they face each other on one line.
fn weld(a: &StrokePath, b: &StrokePath) -> Option<Vec<Cubic>> {
    let tol = line_tol((a.width + b.width) / 2.0);
    let tol_sq = tol * tol;
    let min_dot = math::cos(MERGE_ANGLE_DEG * PI / 180.0);
    let reversed = |s: &[Cubic]| -> Vec<Cubic> { s.iter().rev().map(Cubic::reversed).collect() };
    for flip_a in [false, true] {
        for flip_b in [false, true] {
            // the facing end piece of each stroke
            let x = if flip_a { a.segments[0].reversed() } else { a.segments[a.segments.len() - 1] };
            let y = if flip_b { b.segments[b.segments.len() - 1].reversed() } else { b.segments[0] };
            if !straight(&x)
                || !straight(&y)
                || x.p3.dist_sq(y.p0) > MERGE_GAP * MERGE_GAP
                || (x.p3 - x.p0).normalized().dot((y.p3 - y.p0).normalized()) < min_dot
                || dist_to_line_sq(y.p0, x.p0, x.p3) > tol_sq
                || dist_to_line_sq(x.p3, y.p0, y.p3) > tol_sq
            {
                continue;
            }
            let mut joined = if flip_a { reversed(&a.segments) } else { a.segments.clone() };
            joined.extend(if flip_b { reversed(&b.segments) } else { b.segments.clone() });
            let before = joined.len();
            bezier::merge_collinear(&mut joined, false, tol_sq);
            if joined.len() < before {
                return Some(joined);
            }
        }
    }
    None
}

/// Squared distance from `p` to the infinite line through `a` and `b`.
fn dist_to_line_sq(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-12 {
        return p.dist_sq(a);
    }
    p.dist_sq(a + ab * ((p - a).dot(ab) / len2))
}

/// A straight stroke that ends against another straight stroke moves its end to the exact
/// intersection of the two lines. Only straight end pieces move, the intersection must lie on the
/// target, and the jump is capped at the width tolerance: anything farther would leave the ink.
pub fn snap_ends(strokes: &mut [StrokePath]) {
    const SIZE: f64 = 8.0;
    struct Target {
        a: Vec2,
        dir: Vec2,
        len: f64,
        owner: usize,
    }
    let mut lines: Vec<Target> = Vec::new();
    for (owner, s) in strokes.iter().enumerate() {
        for g in s.segments.iter().filter(|g| straight(g)) {
            let d = g.p3 - g.p0;
            let len = d.length();
            if len >= 2.0 {
                lines.push(Target { a: g.p0, dir: d * (1.0 / len), len, owner });
            }
        }
    }
    // each line is listed in the cells its segment crosses
    let mut grid: HashMap<Cell, Vec<usize>> = HashMap::new();
    for (k, l) in lines.iter().enumerate() {
        let (mut cx, mut cy) = cell(l.a, SIZE);
        let (ex, ey) = cell(l.a + l.dir * l.len, SIZE);
        let (sx, sy) = ((ex - cx).signum(), (ey - cy).signum());
        let start = |c: i32, s: i32, a: f64, d: f64| match s {
            1 => ((c + 1) as f64 * SIZE - a) / d,
            -1 => (c as f64 * SIZE - a) / d,
            _ => f64::INFINITY,
        };
        let (mut tx, mut ty) = (start(cx, sx, l.a.x, l.dir.x), start(cy, sy, l.a.y, l.dir.y));
        let (dx, dy) = (SIZE / l.dir.x.abs(), SIZE / l.dir.y.abs());
        grid.entry((cx, cy)).or_default().push(k);
        while cx != ex || cy != ey {
            // never step past the last cell, whatever the rounding says
            if cy == ey || (cx != ex && tx < ty) {
                cx += sx;
                tx += dx;
            } else {
                cy += sy;
                ty += dy;
            }
            grid.entry((cx, cy)).or_default().push(k);
        }
    }
    for s in 0..strokes.len() {
        if strokes[s].closed {
            continue;
        }
        let tol = line_tol(strokes[s].width);
        for head in [true, false] {
            let at = if head { 0 } else { strokes[s].segments.len() - 1 };
            let seg = strokes[s].segments[at];
            let (p, inner) = if head { (seg.p0, seg.p3) } else { (seg.p3, seg.p0) };
            let dir = (inner - p).normalized();
            if !straight(&seg) || dir.length_sq() < 0.5 {
                continue;
            }
            let (cx, cy) = cell(p, SIZE);
            let mut cand: Vec<usize> = Vec::new();
            for gy in cy - 2..=cy + 2 {
                for gx in cx - 2..=cx + 2 {
                    cand.extend(grid.get(&(gx, gy)).into_iter().flatten());
                }
            }
            cand.sort_unstable();
            cand.dedup();
            let mut best = None;
            let mut best_d2 = tol * tol;
            for l in cand.into_iter().map(|k| &lines[k]).filter(|l| l.owner != s) {
                let cross = dir.x * l.dir.y - dir.y * l.dir.x;
                if cross.abs() < 1e-9 {
                    continue;
                }
                let to = l.a - p;
                let u = (to.x * l.dir.y - l.dir.x * to.y) / cross;
                let v = (to.x * dir.y - dir.x * to.y) / cross;
                if v < -tol || v > l.len + tol || u < -tol {
                    continue;
                }
                let q = p + dir * u;
                let d2 = q.dist_sq(p);
                if d2 <= best_d2 {
                    best_d2 = d2;
                    best = Some(q);
                }
            }
            if let Some(q) = best {
                strokes[s].segments[at] = if head { Cubic::line(q, inner) } else { Cubic::line(inner, q) };
            }
        }
    }
}

/// Two straight strokes whose directions agree within this (degrees) mean the same angle.
const CLUSTER_TOL_DEG: f64 = 1.0;
/// The drafting grid, and how close a measured angle must be to snap to it.
const GRID_STEP_DEG: f64 = 15.0;
const GRID_SNAP_DEG: f64 = 1.5;

/// A measured angle that lands near a round value is that value with scan error. Straight strokes
/// cluster by direction and take the cluster's mean, so parallel lines come out exactly parallel;
/// the mean snaps to the 15-degree grid when close, and otherwise to the nearest whole degree.
/// Each line turns about its midpoint and keeps its length. Clusters start at the first unused
/// stroke in scan order.
pub fn rationalize_angles(strokes: &mut [StrokePath]) {
    let single = |s: &StrokePath| {
        let g = &s.segments[0];
        !s.closed && s.segments.len() == 1 && straight(g) && (g.p3 - g.p0).length_sq() >= 4.0
    };
    let lines: Vec<usize> = (0..strokes.len()).filter(|&s| single(&strokes[s])).collect();
    let heading = |g: &Cubic| math::atan2(g.p3.y - g.p0.y, g.p3.x - g.p0.x) * (180.0 / PI);
    let ang: Vec<f64> = lines
        .iter()
        .map(|&s| {
            let deg = heading(&strokes[s].segments[0]) % 180.0;
            if deg < 0.0 { deg + 180.0 } else { deg }
        })
        .collect();
    // a member lies in the seed's one-degree bucket or a neighbour
    let slot = |a: f64| (a as i32).clamp(0, 179);
    let mut bucket: Vec<Vec<usize>> = vec![Vec::new(); 180];
    for (k, &a) in ang.iter().enumerate() {
        bucket[slot(a) as usize].push(k);
    }
    let apart = |a: f64, b: f64| {
        let d = (a - b).abs() % 180.0;
        math::min(d, 180.0 - d)
    };
    let mut target: Vec<Option<f64>> = vec![None; lines.len()];
    for i in 0..lines.len() {
        if target[i].is_some() {
            continue;
        }
        let mut cluster = vec![i];
        for db in -1..=1 {
            let near = &bucket[math::wrap(slot(ang[i]) + db, 180) as usize];
            cluster.extend(near.iter().filter(|&&j| j > i && target[j].is_none() && apart(ang[i], ang[j]) <= CLUSTER_TOL_DEG));
        }
        cluster.sort_unstable();
        // mean of line directions: double the angles, average, halve
        let (mut x, mut y) = (0.0, 0.0);
        for &k in &cluster {
            x += math::cos(2.0 * ang[k] * PI / 180.0);
            y += math::sin(2.0 * ang[k] * PI / 180.0);
        }
        let mut mean = math::atan2(y, x) * (180.0 / PI) / 2.0 % 180.0;
        if mean < 0.0 {
            mean += 180.0;
        }
        let grid = (mean / GRID_STEP_DEG).round_ties_even() * GRID_STEP_DEG % 180.0;
        let meant = if apart(mean, grid) <= GRID_SNAP_DEG { grid } else { mean.round_ties_even() % 180.0 };
        for k in cluster {
            target[k] = Some(meant);
        }
    }
    // signed turn between two headings, in (-180, 180]
    let turn = |from: f64, to: f64| {
        let d = (to - from) % 360.0;
        if d < -180.0 {
            d + 360.0
        } else if d > 180.0 {
            d - 360.0
        } else {
            d
        }
    };
    for (&s, meant) in lines.iter().zip(target) {
        let meant = meant.expect("every line is in a cluster");
        let g = &mut strokes[s].segments[0];
        // turn toward the nearer of the two headings, so nothing flips end for end
        let cur = heading(g);
        let deg = if turn(cur, meant).abs() <= turn(cur, meant + 180.0).abs() { meant } else { meant + 180.0 };
        let rad = deg * PI / 180.0;
        let dir = v2(math::cos(rad), math::sin(rad));
        let mid = v2((g.p0.x + g.p3.x) / 2.0, (g.p0.y + g.p3.y) / 2.0);
        let half = (g.p3 - g.p0).length() / 2.0;
        *g = Cubic::line(mid - dir * half, mid + dir * half);
    }
}

/// Line ends inside a junction of partly released components: an end that lies within another
/// stroke's painted band moves on to that stroke's axis, and a round cap that would paint paper
/// beyond a filled wall pulls back. Both only ever shorten a line.
pub fn repair(strokes: &mut [StrokePath], circles: &[Circle], local: &[bool], s: &Sheet) {
    const SIZE: f64 = 16.0;
    struct Target {
        a: Vec2,
        b: Vec2,
        width: f64,
        owner: usize,
        circle: Option<usize>,
    }
    if !local.contains(&true) {
        return;
    }
    let mut targets: Vec<Target> = Vec::new();
    for (owner, st) in strokes.iter().enumerate().filter(|(_, s)| !s.closed) {
        targets.extend(st.segments.iter().filter(|g| straight(g)).map(|g| Target { a: g.p0, b: g.p3, width: st.width, owner, circle: None }));
    }
    for (k, c) in circles.iter().enumerate() {
        let n = ((2.0 * PI * c.radius / 4.0).ceil() as i32).max(16);
        let at = |i: i32| c.center + super::unit(2.0 * PI * i as f64 / n as f64) * c.radius;
        targets.extend((0..n).map(|i| Target { a: at(i), b: at(i + 1), width: c.width, owner: usize::MAX, circle: Some(k) }));
    }
    let mut grid: HashMap<Cell, Vec<usize>> = HashMap::new();
    for (k, t) in targets.iter().enumerate() {
        let steps = (((t.b - t.a).length() / 4.0).ceil() as i32).max(1);
        let reach = (t.width / 2.0 / SIZE).ceil() as i32 + 1;
        for i in 0..=steps {
            let (cx, cy) = cell(t.a + (t.b - t.a) * (i as f64 / steps as f64), SIZE);
            for y in cy - reach..=cy + reach {
                for x in cx - reach..=cx + reach {
                    let list = grid.entry((x, y)).or_default();
                    if list.last() != Some(&k) {
                        list.push(k);
                    }
                }
            }
        }
    }
    let is_local = |id: i32| id >= 0 && local[id as usize];
    let replace = |g: &Cubic, head: bool, q: Vec2| {
        let (a, b) = if head { (q, g.p3) } else { (g.p0, q) };
        Cubic::new(a, a + (b - a) * (1.0 / 3.0), a + (b - a) * (2.0 / 3.0), b)
    };
    for i in 0..strokes.len() {
        if strokes[i].closed {
            continue;
        }
        let width = strokes[i].width;
        for head in [true, false] {
            let at = if head { 0 } else { strokes[i].segments.len() - 1 };
            let g = strokes[i].segments[at];
            let (p, inner) = if head { (g.p0, g.p3) } else { (g.p3, g.p0) };
            let length = (inner - p).length();
            if !straight(&g) || length < 4.0 * width {
                continue;
            }
            let dir = (inner - p) * (1.0 / length);
            let id = s.id_at(p);
            if !is_local(id) || s.id_at(p + dir * width) != id {
                continue;
            }
            let mut best = f64::INFINITY;
            let (mut point, mut ambiguous) = (p, false);
            for t in grid.get(&cell(p, SIZE)).into_iter().flatten().map(|&k| &targets[k]).filter(|t| t.owner != i) {
                let tangent = (t.b - t.a).normalized();
                let (u, normal);
                if let Some(c) = t.circle.map(|c| &circles[c]) {
                    if c.comp != id || ((p - c.center).length() - c.radius).abs() > t.width / 2.0 {
                        continue;
                    }
                    let to = p - c.center;
                    let dot = to.dot(dir);
                    let disc = dot * dot - to.length_sq() + c.radius * c.radius;
                    if disc < 0.0 {
                        continue;
                    }
                    let root = disc.sqrt();
                    u = if -dot - root <= 0.05 { -dot + root } else { -dot - root };
                    normal = (p + dir * u - c.center).normalized();
                } else {
                    let cross = dir.x * tangent.y - dir.y * tangent.x;
                    if cross.abs() < 0.25 {
                        continue;
                    }
                    let to = t.a - p;
                    u = (to.x * tangent.y - to.y * tangent.x) / cross;
                    let along = (p + dir * u - t.a).dot(tangent);
                    normal = v2(-tangent.y, tangent.x);
                    if along < 0.0 || along > (t.b - t.a).length() || (p - t.a).dot(normal).abs() > t.width / 2.0 {
                        continue;
                    }
                }
                if u <= 0.05 || u > 2.0 * t.width || u >= length - 2.0 * width {
                    continue;
                }
                let q = p + dir * u;
                let quarter = normal * (t.width * 0.35);
                if s.id_at(q) != id || s.id_at(q + quarter) != id || s.id_at(q - quarter) != id || !half_steps(u).all(|d| s.id_at(p + dir * d) == id) {
                    continue;
                }
                if u < best - 0.5 {
                    (best, point, ambiguous) = (u, q, false);
                } else if (u - best).abs() <= 0.5 && point.dist_sq(q) > 0.25 {
                    ambiguous = true;
                }
            }
            if best.is_finite() && !ambiguous {
                strokes[i].segments[at] = replace(&g, head, point);
            }
        }
    }
    // A filled wall can own a junction even when no target line was recovered there. With long
    // support across the end, only the outward half of the round cap must fit the same component.
    for st in strokes.iter_mut() {
        if st.closed || st.segments.len() != 1 || !straight(&st.segments[0]) {
            continue;
        }
        let radius = st.width / 2.0;
        for head in [true, false] {
            let g = st.segments[0];
            let (p, inner) = if head { (g.p0, g.p3) } else { (g.p3, g.p0) };
            let length = (inner - p).length();
            if !length.is_finite() || !radius.is_finite() || radius <= 0.0 || length < 8.0 * st.width {
                continue;
            }
            let dir = (inner - p) * (1.0 / length);
            let normal = v2(-dir.y, dir.x);
            let id = s.id_at(p);
            if !is_local(id) {
                continue;
            }
            let wall = |sign: f64| {
                let mut t = radius + 1.0;
                while t <= 2.0 * st.width {
                    if s.id_at(p + normal * (sign * t)) != id {
                        return false;
                    }
                    t += 0.5;
                }
                true
            };
            if (!wall(1.0) && !wall(-1.0)) || !half_steps(2.0 * st.width).all(|t| s.id_at(p + dir * t) == id) {
                continue;
            }
            // only paint more than two pixels away from the ink counts as painting paper: the
            // raster boundary and the fitted line each carry a pixel of uncertainty
            let supported = |q: Vec2| {
                let reach = radius.ceil() as i32;
                let (qx, qy) = (q.x.floor() as i32, q.y.floor() as i32);
                (qy - reach..=qy + reach).all(|y| {
                    (qx - reach..=qx + reach).all(|x| {
                        let pixel = v2(x as f64 + 0.5, y as f64 + 0.5);
                        let d = pixel - q;
                        d.dot(dir) > 0.0
                            || d.length_sq() >= (radius + 0.5) * (radius + 0.5)
                            || (-2..=2).any(|dy| (-2..=2).any(|dx| s.id_at(pixel + v2(dx as f64, dy as f64)) == id))
                    })
                })
            };
            if supported(p) {
                continue;
            }
            let mut pull = 0.25;
            while pull <= radius {
                let q = p + dir * pull;
                if s.id_at(q) == id && supported(q) {
                    st.segments[0] = replace(&g, head, q);
                    break;
                }
                pull += 0.25;
            }
        }
    }
}

/// 0, 0.5, 1, ... up to `end`.
fn half_steps(end: f64) -> impl Iterator<Item = f64> {
    (0..).map(|k| k as f64 * 0.5).take_while(move |t| *t <= end)
}
