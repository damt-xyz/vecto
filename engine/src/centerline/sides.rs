//! The straight side that leaves an arc tangentially. Where the two run side by side the pixels
//! cannot say which of them painted a spot, so the side is measured where it is alone: ink beyond
//! the arc's band, then thin centred cross sections along its remote run. Only then is it extended
//! back through the overlap, on source ink alone. Paper, foreign ink beside the union, a side that
//! never reaches the arc, a steep crossing or an uneven or curved run rejects it, and chains and
//! fill stay as they were. The near end cannot be observed exactly: it is the join with the arc, or
//! earlier where ink outside the arc's own band still shows the side.

use super::arcs::Circle;
use super::local::Gauge;
use super::skeleton::Sheet;
use super::walk::Run;
use super::{delta, median, unit};
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::math;
use crate::netsort::sort_f64;
use crate::par::{Cancel, Halt};
use std::collections::{HashSet, VecDeque};
use std::f64::consts::PI;

const MAX_RESIDUAL: usize = 1 << 14;
const MAX_CLUSTERS: usize = 4;
/// Steepest crossing between side and arc tangent: about 25 degrees.
const MAX_CROSSING: f64 = 0.42;
/// Longest walk along a side, in sections.
const MAX_SECTIONS: usize = 8192;

/// An accepted arc and the angular intervals where it runs through a merged band.
pub struct Arc<'a> {
    pub circle: Circle,
    pub start: f64,
    pub sweep: f64,
    pub width: f64,
    pub bridges: &'a [(f64, f64)],
}

impl Arc<'_> {
    fn in_sweep(&self, p: Vec2) -> bool {
        let mut along = delta(self.circle.angle(p) - self.start) * self.sweep.signum();
        if along < 0.0 {
            along += 2.0 * PI;
        }
        along <= self.sweep.abs()
    }

    /// Half the painted band, with a pixel and a half of tolerance.
    fn band(&self) -> f64 {
        self.width / 2.0 + 1.5
    }

    fn covers(&self, p: Vec2) -> bool {
        self.in_sweep(p) && self.circle.off(p) <= self.band()
    }
}

#[derive(Clone, Copy)]
struct Side {
    near: Vec2,
    remote: Vec2,
    width: f64,
}

impl Side {
    fn covers(&self, p: Vec2) -> bool {
        let d = (self.remote - self.near).normalized();
        let t = (p - self.near).dot(d);
        t >= -self.width && t <= (self.remote - self.near).length() + self.width && (p - self.near).cross(d).abs() <= self.width / 2.0 + 1.5
    }
}

pub fn recover(arc: &Arc, chains: &[Run], owned: &mut [bool], id: i32, s: &Sheet, g: &Gauge, ink: usize, strokes: &mut Vec<StrokePath>, ct: Cancel) -> Result<(), Halt> {
    let cross = (2.0 * arc.circle.radius * arc.width).sqrt();
    let mut f = Finder {
        arc,
        s,
        id,
        thin: g.thin(),
        min_len: g.min_len() as f64,
        reach: math::max(3.0 * cross, 16.0 * arc.width),
        limit: math::max(g.thin(), 3.0 * arc.width),
        budget: 1 << 21,
        seen: HashSet::new(),
    };
    let mut accepted: Vec<Side> = Vec::new();
    let mut clusters = 0;
    for &(lo, hi) in arc.bridges {
        let origin = arc.circle.at((lo + hi) / 2.0, 0.0);
        let margin = cross / arc.circle.radius;
        let mut a = lo - margin;
        while a <= hi + margin {
            for side in [-1.0, 1.0] {
                let mut o = arc.band() + 0.5;
                while o <= arc.band() + arc.width {
                    let p = arc.circle.at(a, side * o);
                    o += 1.0;
                    if clusters >= MAX_CLUSTERS || !f.ink(p) || !f.seen.insert(p.y as usize * s.w + p.x as usize) {
                        continue;
                    }
                    clusters += 1;
                    ct.check()?;
                    let Some(far) = f.residual(p, origin) else { continue };
                    let Some(side) = f.measure(&far, origin) else { continue };
                    if !conflicting(&side, &accepted, arc, chains, owned, s) {
                        strokes.push(StrokePath {
                            dash: None,
                            palette_index: ink,
                            width: side.width,
                            closed: false,
                            segments: vec![Cubic::line(side.remote, side.near)],
                        });
                        accepted.push(side);
                    }
                }
            }
            a += 0.5 / arc.circle.radius;
        }
    }
    if accepted.is_empty() {
        return Ok(());
    }
    // ridges the union explains must not become strokes as well
    for (r, owned) in chains.iter().zip(owned).filter(|(r, owned)| !r.closed && !**owned) {
        *owned = r.pixels.iter().map(|&q| s.center(q)).all(|p| arc.covers(p) || accepted.iter().any(|l| l.covers(p)));
    }
    Ok(())
}

/// A side already explained, or a ridge running along it and on past what the union explains (a
/// change of weight, say), would retrace it: leave that to the chain.
fn conflicting(side: &Side, accepted: &[Side], arc: &Arc, chains: &[Run], owned: &[bool], s: &Sheet) -> bool {
    let mid = side.near + (side.remote - side.near) * 0.5;
    accepted.iter().any(|l| l.covers(mid))
        || chains.iter().zip(owned).filter(|(r, owned)| !r.closed && !**owned).any(|(r, _)| {
            let (mut along, mut beyond) = (0, 0);
            for p in r.pixels.iter().map(|&q| s.center(q)) {
                if side.covers(p) {
                    along += 1;
                } else if !arc.covers(p) && !accepted.iter().any(|l| l.covers(p)) {
                    beyond += 1;
                }
            }
            along as f64 >= 3.0 * side.width && beyond as f64 > side.width
        })
}

struct Finder<'a> {
    arc: &'a Arc<'a>,
    s: &'a Sheet,
    id: i32,
    thin: f64,
    min_len: f64,
    reach: f64,
    /// Widest section worth measuring.
    limit: f64,
    budget: i64,
    seen: HashSet<usize>,
}

impl Finder<'_> {
    fn at(&self, p: Vec2) -> bool {
        self.s.id_at(p) == self.id
    }

    fn ink(&mut self, p: Vec2) -> bool {
        self.budget -= 1;
        self.budget >= 0 && self.at(p)
    }

    /// Bounded flood over the ink beyond the arc's band; returns the pixels clear of it, or `None`
    /// for a solid.
    fn residual(&mut self, seed: Vec2, origin: Vec2) -> Option<Vec<Vec2>> {
        let c = self.arc.circle;
        let w = self.s.w;
        let mut queue = VecDeque::from([seed.y as usize * w + seed.x as usize]);
        let mut far = Vec::new();
        let mut visited = 0;
        while let Some(q) = queue.pop_front() {
            visited += 1;
            if visited > MAX_RESIDUAL {
                return None;
            }
            let p = self.s.center(q);
            if c.off(p) >= 1.5 * self.arc.width {
                far.push(p);
            }
            for n in self.s.around(q) {
                let p = self.s.center(n);
                if !self.seen.contains(&n) && self.ink(p) && c.off(p) > self.arc.band() && (p - origin).length() <= self.reach {
                    self.seen.insert(n);
                    queue.push_back(n);
                }
            }
        }
        Some(far)
    }

    fn measure(&mut self, far: &[Vec2], origin: Vec2) -> Option<Side> {
        let arc_width = self.arc.width;
        let c = self.arc.circle;
        if (far.len() as f64) < 4.0 * arc_width * arc_width {
            return None;
        }
        let mut axis = Axis::of(far)?;
        if axis.elongation < 9.0 {
            return None;
        }
        if (axis.mean - origin).dot(axis.dir) < 0.0 {
            axis.dir = axis.dir * -1.0;
        }
        let (mut lo, mut hi) = axis.extent(far);
        for pass in 0..3 {
            let (centers, mut widths) = self.sections(&axis, lo, hi);
            if (centers.len() as f64) < 0.8 * (hi - lo) || (centers.len() as f64) < 4.0 * arc_width {
                return None;
            }
            axis = axis.refined(&centers)?;
            let width = median(&widths);
            if width < 2.0 || width > self.thin {
                return None;
            }
            sort_f64(&mut widths);
            let spread = math::max(2.0, 0.15 * width);
            if widths[widths.len() / 10] < width - spread || widths[widths.len() * 9 / 10] > width + spread {
                return None;
            }
            (lo, hi) = axis.extent(&centers);
            // follow the thin run to its real remote end: the long lever arm makes the fit
            let (mut full, mut tip) = (hi, hi);
            let mut t = hi + 0.5;
            while t <= hi + MAX_SECTIONS as f64 {
                let Some((value, shift)) = self.across(axis.at(t), axis.dir) else { break };
                if value <= 0.0 || !self.at(axis.at(t)) {
                    break;
                }
                if (value - width).abs() > math::max(2.5, 0.15 * width) || shift.abs() > 2.0 {
                    // past a narrowing cap or a spoiled section only a cap may follow
                    if t - tip > width {
                        break;
                    }
                } else {
                    tip = t;
                    if value >= width - 1.0 {
                        full = t;
                    }
                }
                t += 0.5;
            }
            hi = tip;
            let full_point = axis.at(full);
            let (all, _) = self.sections(&axis, lo, hi);
            if (all.len() as f64) < 0.9 * (hi - lo) {
                return None;
            }
            axis = axis.refined(&all)?;
            if all.iter().any(|&p| (p - axis.mean).cross(axis.dir).abs() > 0.85) {
                return None;
            }
            (lo, hi) = axis.extent(&all);
            full = math::min((full_point - axis.mean).dot(axis.dir), hi);
            if pass == 2 {
                return if hi - lo < math::max(self.min_len, 8.0 * width) { None } else { self.join(&axis, lo, hi, full, width, &c) };
            }
        }
        None
    }

    /// Extends the measured side back to the arc and forward to its painted end.
    fn join(&mut self, axis: &Axis, lo: f64, hi: f64, full: f64, width: f64, c: &Circle) -> Option<Side> {
        let arc_width = self.arc.width;
        let d = axis.dir;
        let normal = v2(-d.y, d.x);
        // backward through the overlap: paper, and ink that neither of the two explains, stop it
        let half = width / 2.0;
        let inset = math::max(0.5, half - 1.0);
        let (mut walk, mut evidence) = (lo, lo);
        let mut t = lo - 0.5;
        while t >= lo - 4.0 * self.reach {
            let q = axis.at(t);
            if !self.ink(q) || !self.ink(q + normal * inset) || !self.ink(q - normal * inset) || self.foreign(q, normal) {
                break;
            }
            walk = t;
            for side in [-1.0, 1.0] {
                let edge = q + normal * (side * (half - 0.75));
                if self.ink(edge) && c.off(edge) > arc_width / 2.0 + 1.0 {
                    evidence = t;
                }
            }
            t -= 0.5;
        }
        // the geometric join: the line's backward crossing of the circle, else its foot
        let from = axis.mean - c.center;
        let b = from.dot(d);
        let disc = b * b - from.length_sq() + c.radius * c.radius;
        let back = if disc >= 0.0 { -b - disc.sqrt() } else { -b };
        let (joint, reached) = (axis.at(back), axis.at(walk));
        let touching = (arc_width + width) / 2.0;
        if c.off(joint) > touching
            || (joint - c.center).normalized().dot(d).abs() > MAX_CROSSING
            || c.off(reached) > touching
            || (!self.arc.in_sweep(joint) && !self.arc.in_sweep(reached))
        {
            return None;
        }
        let near = math::max(walk, math::min(back, evidence));
        // a butt end has full sections up to its edge; a round one tapers past them
        let mut painted = hi;
        while painted < hi + width && self.ink(axis.at(painted + 0.5)) {
            painted += 0.5;
        }
        let remote = if painted - full >= width / 4.0 { math::max(painted - half, hi - half) } else { full };
        let remote = math::min(remote, hi);
        if remote - near < math::max(self.min_len, 8.0 * width) {
            return None;
        }
        let (mut samples, mut paper) = (0, 0);
        let mut t = near;
        while t <= remote {
            let mut o = -inset;
            while o <= inset {
                samples += 1;
                paper += !self.ink(axis.at(t) + normal * o) as i32;
                o += 1.0;
            }
            t += 0.5;
        }
        if self.budget < 0 || paper as f64 > samples as f64 * 0.01 {
            return None;
        }
        Some(Side { near: axis.at(near), remote: axis.at(remote), width })
    }

    /// Ink beside the line that is not the arc's band: the only thick section the union explains.
    fn foreign(&mut self, q: Vec2, normal: Vec2) -> bool {
        for side in [-1.0, 1.0] {
            let mut o = 0.0;
            while o <= self.limit && self.ink(q + normal * (side * o)) {
                o += 0.5;
            }
            if o > self.limit {
                return true;
            }
            let last = q + normal * (side * (o - 0.5));
            if o - 0.5 > self.limit / 2.0 && self.arc.circle.off(last) > self.arc.band() {
                return true;
            }
        }
        false
    }

    /// Width of the ink across the line and how far its middle lies to the side.
    fn across(&mut self, q: Vec2, d: Vec2) -> Option<(f64, f64)> {
        let normal = v2(-d.y, d.x);
        let mut inside = 0.0;
        while inside <= self.limit && self.ink(q - normal * inside) {
            inside += 0.5;
        }
        let mut outside = 0.0;
        while outside <= self.limit && self.ink(q + normal * outside) {
            outside += 0.5;
        }
        let ok = inside > 0.0 && outside > 0.0 && inside <= self.limit && outside <= self.limit;
        ok.then_some((inside + outside - 0.5, (outside - inside) / 2.0))
    }

    /// Middles and widths of the thin sections along the line.
    fn sections(&mut self, axis: &Axis, lo: f64, hi: f64) -> (Vec<Vec2>, Vec<f64>) {
        let normal = v2(-axis.dir.y, axis.dir.x);
        let (mut centers, mut widths) = (Vec::new(), Vec::new());
        let mut t = lo;
        while t <= hi && centers.len() < MAX_SECTIONS {
            let q = axis.at(t);
            if let Some((value, shift)) = self.across(q, axis.dir)
                && value > 0.0
                && value <= self.thin + 2.0
            {
                centers.push(q + normal * shift);
                widths.push(value);
            }
            t += 1.0;
        }
        (centers, widths)
    }
}

/// Major axis of a point set; the elongation is its variance ratio.
struct Axis {
    mean: Vec2,
    dir: Vec2,
    elongation: f64,
}

impl Axis {
    fn of(points: &[Vec2]) -> Option<Axis> {
        if points.len() < 2 {
            return None;
        }
        let mean = points.iter().fold(Vec2::default(), |a, &p| a + p) * (1.0 / points.len() as f64);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for &p in points {
            let v = p - mean;
            xx += v.x * v.x;
            xy += v.x * v.y;
            yy += v.y * v.y;
        }
        let root = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
        let (major, minor) = ((xx + yy + root) / 2.0, (xx + yy - root) / 2.0);
        let dir = unit(0.5 * math::atan2(2.0 * xy, xx - yy));
        (major > 0.0).then_some(Axis { mean, dir, elongation: major / math::max(minor, 1e-9) })
    }

    /// The axis of other points, pointing the same way.
    fn refined(&self, points: &[Vec2]) -> Option<Axis> {
        let mut a = Axis::of(points)?;
        if a.dir.dot(self.dir) < 0.0 {
            a.dir = a.dir * -1.0;
        }
        Some(a)
    }

    fn at(&self, t: f64) -> Vec2 {
        self.mean + self.dir * t
    }

    fn extent(&self, points: &[Vec2]) -> (f64, f64) {
        points.iter().map(|&p| (p - self.mean).dot(self.dir)).fold((f64::INFINITY, f64::NEG_INFINITY), |a, t| (math::min(a.0, t), math::max(a.1, t)))
    }
}
