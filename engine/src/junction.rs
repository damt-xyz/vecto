//! Points where three or more regions meet. The boundary graph knows them only as pixel corners, up
//! to a pixel off, and every outline that ends there would bend towards it. Here each junction moves
//! to where the outlines around it, continued from a few pixels away, really meet. All chains that
//! share it get the same point, so the regions still fit together exactly.

use crate::boundary::Chain;
use crate::geometry::{Vec2, v2};
use crate::math;
use crate::par::{self, Cancel, Halt};

/// The points of an outline that count: nearer ones are bent towards the pixel corner, or show the
/// colour of the third region.
const FIRST: usize = 3;
const LAST: usize = 12;
/// px a junction may move: it was found on a pixel corner.
const MAX_MOVE: f64 = 1.6;
/// Largest distance (px) between the point found and the outlines that should meet there.
const MAX_MISS: f64 = 0.45;

pub fn relocate(chains: &mut [Chain], corners: &mut [Vec<i32>], w: usize, h: usize, noisy: bool, ct: Cancel) -> Result<(), Halt> {
    // every end of an open chain, sorted by where it is
    let mut ends: Vec<(u64, u32, bool)> = Vec::new();
    for (i, c) in chains.iter().enumerate().filter(|(_, c)| !c.closed) {
        let id = |p: Vec2| p.y as u64 * (w as u64 + 1) + p.x as u64;
        ends.push((id(c.points[0]), i as u32, false));
        ends.push((id(c.points[c.points.len() - 1]), i as u32, true));
    }
    ends.sort_unstable();
    let mut starts: Vec<usize> = (0..ends.len()).filter(|&i| i == 0 || ends[i].0 != ends[i - 1].0).collect();
    starts.push(ends.len());

    let (shared, found) = (&*chains, &*corners);
    let moved = par::map(starts.len() - 1, ct, |k| {
        let ends: Vec<End> = ends[starts[k]..starts[k + 1]].iter().map(|e| End::new(shared, found, e.1 as usize, e.2)).collect();
        solve(&ends, w as f64, h as f64, noisy)
    })?;
    for (k, m) in moved.into_iter().enumerate() {
        let Some(m) = m else { continue };
        for (e, near) in ends[starts[k]..starts[k + 1]].iter().zip(m.near) {
            let pts = &mut chains[e.1 as usize].points;
            let last = pts.len() - 1;
            let at = |i: usize| if e.2 { last - i } else { i };
            pts[at(0)] = m.to;
            if let Some(near) = near {
                for (i, p) in near.into_iter().enumerate() {
                    pts[at(i + 1)] = p;
                }
                corners[e.1 as usize].retain(|&c| at(c as usize) >= FIRST);
            }
        }
    }
    Ok(())
}

/// One chain seen from the junction it ends at.
struct End {
    at: Vec2,
    /// Up to [`LAST`] points from the junction on, as far as the chain's next corner or end.
    run: Vec<Vec2>,
}

impl End {
    fn new(chains: &[Chain], corners: &[Vec<i32>], chain: usize, from_end: bool) -> End {
        let pts = &chains[chain].points;
        let last = pts.len() - 1;
        let next = |i: &i32| if from_end { last - *i as usize } else { *i as usize };
        // a corner right beside the junction is the junction itself, on the wrong pixel
        let limit = corners[chain].iter().map(next).filter(|&i| i >= FIRST).min().unwrap_or(last).min(last);
        let at = |i: usize| pts[if from_end { last - i } else { i }];
        End { at: at(0), run: (0..=limit.min(LAST)).map(at).collect() }
    }

    fn reliable(&self) -> &[Vec2] {
        // the last point before a corner is bent as well
        let to = if self.run.len() > LAST { self.run.len() } else { self.run.len().saturating_sub(1) };
        &self.run[FIRST.min(to)..to]
    }

    fn direction(&self) -> Vec2 {
        let p = self.run[self.run.len().min(FIRST + 5) - 1];
        (p - self.at).normalized()
    }
}

struct Moved {
    to: Vec2,
    /// New places of the two points beside the junction, per end.
    near: Vec<Option<[Vec2; 2]>>,
}

/// r = a s² + b s + c in a frame of its own; s runs along the outline.
#[derive(Clone, Copy)]
struct Course {
    origin: Vec2,
    dir: Vec2,
    a: f64,
    b: f64,
    c: f64,
    /// Root mean square distance of its points, px.
    rms: f64,
}

impl Course {
    fn through(pts: &[Vec2], noisy: bool) -> Option<Course> {
        /// A straight line this good (px) is not bent to follow the noise.
        const STRAIGHT: f64 = 0.05;
        const STRAIGHT_NOISY: f64 = 0.15;
        let n = pts.len();
        if n < 3 {
            return None;
        }
        let mut m = v2(0.0, 0.0);
        for &p in pts {
            m = m + p * (1.0 / n as f64);
        }
        let (cxx, cxy, cyy) = crate::chain::covariance(pts.iter().copied(), m.x, m.y);
        let theta = 0.5 * math::atan2(2.0 * cxy, cxx - cyy);
        let mut line = Course { origin: m, dir: v2(math::cos(theta), math::sin(theta)), a: 0.0, b: 0.0, c: 0.0, rms: 0.0 };
        line.rms = line.spread(pts);
        if n < 6 || line.rms < if noisy { STRAIGHT_NOISY } else { STRAIGHT } {
            return Some(line);
        }
        // least squares; s is centred, so its first moment is zero
        let (mut s2, mut s3, mut s4, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for &p in pts {
            let (s, r) = line.local(p);
            s2 += s * s;
            s3 += s * s * s;
            s4 += s * s * s * s;
            r1 += r * s;
            r2 += r * s * s;
        }
        let k = n as f64;
        let det = s4 * s2 - s3 * s3 - s2 * s2 * s2 / k;
        if det.abs() < 1e-9 {
            return Some(line);
        }
        let a = (r2 * s2 - r1 * s3) / det;
        let mut bow = Course { a, b: (r1 - a * s3) / s2, c: -a * s2 / k, ..line };
        bow.rms = bow.spread(pts);
        Some(if bow.rms < 0.6 * line.rms { bow } else { line })
    }

    fn local(&self, p: Vec2) -> (f64, f64) {
        let q = p - self.origin;
        (q.dot(self.dir), self.dir.cross(q))
    }

    fn point(&self, s: f64, off: f64) -> Vec2 {
        let r = (self.a * s + self.b) * s + self.c + off;
        self.origin + self.dir * s + v2(-self.dir.y, self.dir.x) * r
    }

    /// Signed distance of a point, and the direction in which it grows.
    fn distance(&self, p: Vec2) -> (f64, Vec2) {
        let (s, r) = self.local(p);
        let slope = 2.0 * self.a * s + self.b;
        let g = v2(-self.dir.y, self.dir.x) - self.dir * slope;
        let len = g.length();
        ((r - (self.a * s + self.b) * s - self.c) / len, g * (1.0 / len))
    }

    fn spread(&self, pts: &[Vec2]) -> f64 {
        (pts.iter().map(|&p| self.distance(p).0).map(|d| d * d).sum::<f64>() / pts.len() as f64).sqrt()
    }
}

fn solve(ends: &[End], w: f64, h: f64, noisy: bool) -> Option<Moved> {
    /// Two ends that are one outline passing through: this well (px) one course fits both.
    const THROUGH: f64 = 0.12;
    const THROUGH_NOISY: f64 = 0.3;
    let at = ends[0].at;
    // a very short outline, or two junctions side by side: nothing to go by
    if ends.len() < 3 || ends.iter().any(|e| e.run.len() <= FIRST) {
        return None;
    }
    let mut course: Vec<Option<Course>> = vec![None; ends.len()];
    let mut weight = vec![0f64; ends.len()];
    let mut joined = vec![false; ends.len()];
    loop {
        let mut best: Option<(usize, usize, Course)> = None;
        for i in 0..ends.len() {
            for j in i + 1..ends.len() {
                if joined[i] || joined[j] || ends[i].direction().dot(ends[j].direction()) > -0.85 {
                    continue;
                }
                let both = [ends[i].reliable(), ends[j].reliable()].concat();
                if ends[i].reliable().len() < 3 || ends[j].reliable().len() < 3 {
                    continue;
                }
                if let Some(c) = Course::through(&both, noisy)
                    && c.rms <= if noisy { THROUGH_NOISY } else { THROUGH }
                    && best.as_ref().is_none_or(|b| c.rms < b.2.rms)
                {
                    best = Some((i, j, c));
                }
            }
        }
        let Some((i, j, c)) = best else { break };
        (joined[i], joined[j]) = (true, true);
        (course[i], course[j]) = (Some(c), Some(c));
        // it lies between its points there, not beyond them; half of it for either end
        (weight[i], weight[j]) = (2.0, 2.0);
    }
    for (i, e) in ends.iter().enumerate().filter(|(i, _)| !joined[*i]) {
        course[i] = Course::through(e.reliable(), noisy);
        weight[i] = course[i].map_or(0.0, |c| if c.a != 0.0 { 0.4 } else { 1.0 });
    }

    // the point with the least squared distance to all of them, held a little to where it was
    const HOLD: f64 = 0.03;
    let mut p = at;
    for _ in 0..8 {
        let (mut xx, mut xy, mut yy) = (HOLD, 0.0, HOLD);
        let (mut bx, mut by) = (HOLD * (at.x - p.x), HOLD * (at.y - p.y));
        for (c, &k) in course.iter().zip(&weight) {
            let Some(c) = c else { continue };
            let (d, g) = c.distance(p);
            xx += k * g.x * g.x;
            xy += k * g.x * g.y;
            yy += k * g.y * g.y;
            bx -= k * d * g.x;
            by -= k * d * g.y;
        }
        let det = xx * yy - xy * xy;
        let step = v2((bx * yy - by * xy) / det, (by * xx - bx * xy) / det);
        p = p + step;
        if step.length_sq() < 1e-8 {
            break;
        }
    }
    // the picture's own edge stays where it is
    if at.x == 0.0 || at.x == w {
        p.x = at.x;
    }
    if at.y == 0.0 || at.y == h {
        p.y = at.y;
    }
    let shortest = ends.iter().map(|e| e.run.len() - 1).min().unwrap_or(0) as f64;
    // written so that a NaN fails as well
    if !(p.dist_sq(at).sqrt() <= math::min(MAX_MOVE, shortest / 3.0)) || course.iter().flatten().any(|c| !(c.distance(p).0.abs() <= MAX_MISS)) {
        return None;
    }
    let near = ends
        .iter()
        .zip(&course)
        .map(|(e, c)| {
            let c = c.as_ref()?;
            let (from, to) = (c.local(p).0, c.local(e.run[FIRST]).0);
            let off = c.local(p).1 - (c.a * from + c.b) * from - c.c;
            let point = |k: f64| c.point(from + (to - from) * k / FIRST as f64, off * (1.0 - k / FIRST as f64));
            Some([point(1.0), point(2.0)])
        })
        .collect();
    Some(Moved { to: p, near })
}
