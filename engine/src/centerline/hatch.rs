//! Lines of a regular hatch that are too broken to be admitted on their own. A one-pixel step in a
//! raster line leaves no ridge across it, so one drawn line can trace as a crumb, a main chain and
//! a crumb whose main chain misses the length limit. Such a line is redrawn only when its span in
//! the source, walked over cross-sections of uniform ink, passes that limit, and when it sits in a
//! regular parallel family with lines admitted independently.

use super::local::{Gauge, UNIFORM_HIGH, UNIFORM_LOW};
use super::skeleton::Sheet;
use super::text::TEXT_PEER_MIN;
use super::walk::{Run, Walker};
use super::{LONG_FACTOR, Fitted, fit_line, unit};
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::math;
use crate::netsort::{cmp_f64, sort_by, sort_f64};
use crate::par::{Cancel, Halt};
use std::f64::consts::PI;

/// Family members share a direction within this angle (degrees).
const ANGLE_TOL_DEG: f64 = 1.0;
/// Neighbouring gaps stay within this share of the first gap.
const PITCH_TOL: f64 = 0.12;
/// Shortest member, in its own widths.
const MIN_ASPECT: f64 = 12.0;
/// A member's span stays within this share of each peer's.
const SPAN_TOL: f64 = 0.3;
/// More straight candidates than this keep their fill (bounded work).
const MAX_MEMBERS: usize = 256;

pub struct Line {
    pub center: Vec2,
    pub dir: Vec2,
    /// Where the ink starts and ends along `dir`.
    pub lo: f64,
    pub hi: f64,
    pub width: f64,
    /// Long enough to become a stroke on its own.
    pub admitted: bool,
    /// Its ends, grown into the ink.
    pub a: Vec2,
    pub b: Vec2,
}

impl Line {
    fn span(&self) -> f64 {
        self.hi - self.lo
    }

    fn parallel(&self, o: &Line) -> bool {
        self.dir.cross(o.dir).abs() <= math::sin(ANGLE_TOL_DEG * PI / 180.0)
    }

    /// Two fragments of one drawn line.
    pub fn same(&self, o: &Line) -> bool {
        self.parallel(o)
            && (o.center - self.center).cross(self.dir).abs() <= math::max(self.width, o.width) / 2.0
            && self.overlap(o) >= 0.5 * math::min(self.span(), o.span())
    }

    pub fn overlap(&self, o: &Line) -> f64 {
        let along = (o.center - self.center).dot(self.dir);
        // fitted directions can straddle +/-90 degrees
        let (lo, hi) = if self.dir.dot(o.dir) < 0.0 { (-o.hi, -o.lo) } else { (o.lo, o.hi) };
        math::min(self.hi, along + hi) - math::max(self.lo, along + lo)
    }
}

pub fn propose(chains: &[Run], owned: &[bool], walker: &Walker, id: i32, s: &Sheet, g: &Gauge, ink: usize, ct: Cancel) -> Result<Vec<StrokePath>, Halt> {
    let mut lines: Vec<Line> = Vec::new();
    for (run, _) in chains.iter().zip(owned).filter(|(r, owned)| !r.closed && !**owned) {
        ct.check()?;
        let Some(line) = measure(&run.pixels, walker, id, s, g) else { continue };
        if lines.iter().any(|o| o.same(&line)) {
            continue;
        }
        if lines.len() == MAX_MEMBERS {
            return Ok(Vec::new());
        }
        lines.push(line);
    }
    if lines.len() < TEXT_PEER_MIN {
        return Ok(Vec::new());
    }
    let wanted = |k: usize| {
        let l = &lines[k];
        !l.admitted && l.span() >= g.min_len() as f64 && l.span() >= MIN_ASPECT * l.width && in_regular_family(&lines, k)
    };
    Ok((0..lines.len())
        .filter(|&k| wanted(k))
        .map(|k| StrokePath { palette_index: ink, width: lines[k].width, closed: false, segments: vec![Cubic::line(lines[k].a, lines[k].b)], dash: None })
        .collect())
}

fn measure(pixels: &[usize], walker: &Walker, id: i32, s: &Sheet, g: &Gauge) -> Option<Line> {
    let mut samples: Vec<f64> = pixels.iter().filter(|&&q| s.width[q] > 0.0 && walker.degree(s, q) == 2).map(|&q| s.width[q]).collect();
    if samples.len() < 2 {
        return None;
    }
    sort_f64(&mut samples);
    let med = samples[samples.len() / 2];
    if med <= 0.0
        || med > g.thin()
        || (pixels.len() as f64) < LONG_FACTOR * med
        || samples.len() * 2 < pixels.len()
        || samples[samples.len() / 10] < UNIFORM_LOW * med
        || samples[samples.len() * 9 / 10] > UNIFORM_HIGH * med
    {
        return None;
    }
    let pts: Vec<Vec2> = pixels.iter().map(|&q| s.center(q)).collect();
    let Fitted { center: origin, mut dir, .. } = fit_line(&pts, -1.0).unwrap_or_else(|| Fitted { center: pts[0], dir: unit(0.0), normal: v2(0.0, 1.0) });
    if dir.x < -1e-9 || (dir.x.abs() <= 1e-9 && dir.y < 0.0) {
        dir = dir * -1.0;
    }
    let normal = v2(-dir.y, dir.x);
    if pts.iter().any(|&p| (p - origin).dot(normal).abs() > 1.5) {
        return None;
    }
    // ink pixels from q along a normal; None: q is paper, or the section is wider than any band
    let limit = (UNIFORM_HIGH * med).ceil() as i32 + 1;
    let section = |q: Vec2, sign: f64| -> Option<i32> {
        if s.id_at(q) != id {
            return None;
        }
        (1..=limit).find(|&n| s.id_at(q + normal * (sign * n as f64)) != id).map(|n| n - 1)
    };
    let (mut shift, mut sections) = (0.0, 0);
    let mut walk = |sign: f64| -> f64 {
        let end = 4 * g.min_len() + pixels.len();
        let mut t = 0;
        while t <= end {
            let q = origin + dir * (sign * t as f64);
            let (Some(a), Some(b)) = (section(q, -1.0), section(q, 1.0)) else { break };
            let width = (a + b + 1) as f64;
            let off = (b - a) as f64 * 0.5;
            if width < UNIFORM_LOW * med || width > UNIFORM_HIGH * med || off.abs() > 1.5 {
                break;
            }
            shift += off;
            sections += 1;
            t += 1;
        }
        math::max(0.0, t as f64 - 1.0)
    };
    let hi = walk(1.0);
    let lo = -walk(-1.0);
    if sections == 0 {
        return None;
    }
    let center = origin + normal * (shift / sections as f64);
    // the same growth an admitted chain's tip gets: into this component's ink only
    let grow = |end: Vec2, dir: Vec2| {
        let free = (1..=g.grow_len).find(|&n| s.id_at(end + dir * n as f64) != id).map_or(g.grow_len, |n| n - 1);
        end + dir * free as f64
    };
    Some(Line {
        center,
        dir,
        lo,
        hi,
        width: med,
        admitted: pixels.len() >= g.min_len(),
        a: grow(center + dir * lo, dir * -1.0),
        b: grow(center + dir * hi, dir),
    })
}

fn in_regular_family(lines: &[Line], k: usize) -> bool {
    let seed = &lines[k];
    let normal = v2(-seed.dir.y, seed.dir.x);
    let mut peers: Vec<(f64, usize)> = lines
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            o.parallel(seed)
                && o.width >= 0.75 * seed.width
                && o.width <= seed.width / 0.75
                && (o.span() - seed.span()).abs() <= SPAN_TOL * seed.span()
                && seed.overlap(o) >= 0.5 * math::min(seed.span(), o.span())
        })
        .map(|(j, o)| ((o.center - seed.center).dot(normal), j))
        .collect();
    sort_by(&mut peers, &mut |a, b| cmp_f64(a.0, b.0));
    let Some(at) = peers.iter().position(|p| p.1 == k) else { return false };
    // the nearest gap on either side sets the pitch; ties go to the lower side
    let gap = |i: usize| peers[i + 1].0 - peers[i].0;
    let mut pitch = if at > 0 { gap(at - 1) } else { 0.0 };
    if at + 1 < peers.len() && (pitch == 0.0 || gap(at) < pitch) {
        pitch = gap(at);
    }
    if pitch < 2.5 * seed.width {
        return false;
    }
    let regular = |i: usize| (gap(i) - pitch).abs() <= PITCH_TOL * pitch;
    let (mut first, mut last) = (at, at);
    while first > 0 && regular(first - 1) {
        first -= 1;
    }
    while last + 1 < peers.len() && regular(last) {
        last += 1;
    }
    last - first + 1 >= TEXT_PEER_MIN && peers[first..=last].iter().filter(|p| lines[p.1].admitted).count() >= 2
}

/// Would the member overdraw a line that is already a stroke?
pub fn duplicates(member: &StrokePath, strokes: &[StrokePath]) -> bool {
    let m = &member.segments[0];
    let length = (m.p3 - m.p0).length();
    let dir = (m.p3 - m.p0).normalized();
    strokes.iter().any(|s| {
        s.segments.iter().filter(|g| g.is_line_within(0.05)).any(|g| {
            let d = g.p3 - g.p0;
            let len = d.length();
            if len < 1e-6 || (d * (1.0 / len)).cross(dir).abs() > math::sin(2.0 * PI / 180.0) {
                return false;
            }
            let to = g.p0 - m.p0;
            if to.cross(dir).abs() > (member.width + s.width) / 2.0 {
                return false;
            }
            let (a, b) = (to.dot(dir), (g.p3 - m.p0).dot(dir));
            math::min(length, math::max(a, b)) - math::max(0.0, math::min(a, b)) >= 0.5 * length
        })
    })
}
