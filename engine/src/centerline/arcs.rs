//! Arcs inside components of mixed width. Fragments of one circle are joined end to end, the
//! circle is refined from the ink's own cross sections, and its ends follow the ink. Cross
//! sections of the source, rather than a successful fit alone, authorise every gap.

use super::circles::{CircleFit, fit_circle};
use super::local::Gauge;
use super::sides;
use super::skeleton::Sheet;
use super::walk::Run;
use super::{delta, median, unit};
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::math;
use crate::netsort::{cmp_f64, sort_by, sort_f64};
use crate::par::{Cancel, Halt};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

#[derive(Clone, Copy)]
pub struct Circle {
    pub center: Vec2,
    pub radius: f64,
}

impl Circle {
    pub fn angle(&self, p: Vec2) -> f64 {
        math::atan2(p.y - self.center.y, p.x - self.center.x)
    }
    /// Point at an angle, `off` px outside the circle.
    pub fn at(&self, angle: f64, off: f64) -> Vec2 {
        self.center + unit(angle) * (self.radius + off)
    }
    /// Distance of a point from the circle line.
    pub fn off(&self, p: Vec2) -> f64 {
        ((p - self.center).length() - self.radius).abs()
    }
}

impl From<CircleFit> for Circle {
    fn from(f: CircleFit) -> Circle {
        Circle { center: f.center, radius: f.radius }
    }
}

/// An arc being built: its circle, stroke width and end angles.
struct Arc {
    circle: Circle,
    width: f64,
    start: f64,
    end: f64,
}

impl Arc {
    fn sweep(&self) -> f64 {
        self.end - self.start
    }
}

/// Which chains are explained by arcs, one flag per chain. New arcs are appended to `strokes`.
pub fn recover(chains: &[Run], id: i32, s: &Sheet, g: &Gauge, ink: usize, strokes: &mut Vec<StrokePath>, ct: Cancel) -> Result<Vec<bool>, Halt> {
    const CELL: usize = 8;
    const MAX_CANDIDATES: usize = 512;
    let mut owned = vec![false; chains.len()];
    let mut buckets: HashMap<(i32, i32), Vec<(usize, bool)>> = HashMap::new();
    let bucket = |q: usize| ((q % s.w / CELL) as i32, (q / s.w / CELL) as i32);
    for (i, r) in chains.iter().enumerate().filter(|(_, r)| !r.closed && !r.pixels.is_empty()) {
        buckets.entry(bucket(r.pixels[0])).or_default().push((i, false));
        if r.pixels.len() > 1 {
            buckets.entry(bucket(r.pixels[r.pixels.len() - 1])).or_default().push((i, true));
        }
    }
    let mut finder = Finder { s, id, thin: g.thin(), budget: 262_144, bridges: Vec::new() };
    let mut order: Vec<usize> = (0..chains.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(chains[i].pixels.len()));
    let mut candidates = 0;
    for seed in order {
        let run = &chains[seed];
        if run.closed || owned[seed] || run.pixels.len() < 24 || run.pixels.len() > 4096 {
            continue;
        }
        candidates += 1;
        if candidates > MAX_CANDIDATES {
            continue;
        }
        let Some((members, mut arc)) = finder.join(chains, &owned, &buckets, seed, g.min_len(), CELL) else { continue };
        if !finder.refine(&mut arc, g.min_len()) {
            continue;
        }
        strokes.push(arc_stroke(&arc, ink));
        for m in members {
            owned[m] = true;
        }
        if finder.bridges.is_empty() {
            continue;
        }
        // A continuation through a merged band explains far-side chains that never joined end to
        // end: those that lie wholly inside the sweep and band, mostly on the centre line.
        let sweep = arc.sweep();
        for (i, r) in chains.iter().enumerate() {
            if r.closed || r.pixels.len() < 2 || owned[i] {
                continue;
            }
            let mut on_circle = 0;
            let inside = r.pixels.iter().all(|&q| {
                let p = s.center(q);
                let off = arc.circle.off(p);
                let mut along = delta(arc.circle.angle(p) - arc.start) * sweep.signum();
                if along < 0.0 {
                    along += 2.0 * PI;
                }
                on_circle += (off <= arc.width / 2.0) as usize;
                off <= arc.width && along <= sweep.abs()
            });
            owned[i] = inside && on_circle * 2 >= r.pixels.len();
        }
        // the merged band also hides the straight side that made it: explain that side from the
        // source as the other half of the union
        let band = sides::Arc { circle: arc.circle, start: arc.start, sweep, width: arc.width, bridges: &finder.bridges };
        sides::recover(&band, chains, &mut owned, id, s, g, ink, strokes, ct)?;
    }
    Ok(owned)
}

struct Finder<'a> {
    s: &'a Sheet,
    id: i32,
    thin: f64,
    /// Remaining cross sections: bounds the work on dense sheets.
    budget: i64,
    /// Angular intervals where an accepted continuation crosses a merged arc and line band; no
    /// thin radial section is expected inside them.
    bridges: Vec<(f64, f64)>,
}

impl Finder<'_> {
    fn ink(&self, p: Vec2) -> bool {
        self.s.id_at(p) == self.id
    }

    fn spend(&mut self) -> bool {
        self.budget -= 1;
        self.budget >= 0
    }

    fn in_bridge(&self, a: f64) -> bool {
        self.bridges.iter().any(|b| a >= b.0 - 1e-9 && a <= b.1 + 1e-9)
    }

    fn fit(points: &[Vec2]) -> CircleFit {
        fit_circle(points, 0.65, 1.5)
    }

    fn uniform(&self, run: &[usize], width: f64) -> bool {
        if run.is_empty() {
            return false;
        }
        let mut w: Vec<f64> = run.iter().map(|&q| self.s.local_width(q)).collect();
        sort_f64(&mut w);
        w[w.len() - 1] <= self.thin && w[w.len() / 10] >= 0.8 * width && w[w.len() * 9 / 10] <= 1.2 * width
    }

    /// Ink from `p` along `dir` in half steps, at most a little beyond `limit`.
    fn reach(&self, p: Vec2, dir: Vec2, limit: f64) -> f64 {
        let mut d = 0.0;
        while d <= limit && self.ink(p + dir * d) {
            d += 0.5;
        }
        d
    }

    /// Width of the ink across the circle and how far its middle lies outside the circle line, when
    /// the section is centred and of the arc's own width.
    fn section(&mut self, a: f64, c: &Circle, width: f64) -> Option<(f64, f64)> {
        if !self.spend() {
            return None;
        }
        let n = unit(a);
        let p = c.center + n * c.radius;
        if !(-2..=2).all(|band| self.ink(p + n * (band as f64 * width * 0.2))) {
            return None;
        }
        let (inside, outside) = (self.reach(p, -n, width), self.reach(p, n, width));
        let measured = inside + outside - 0.5;
        let ok = inside <= width
            && outside <= width
            && (inside - outside).abs() <= 3.0
            && (measured - width).abs() <= math::max(2.5, width * 0.15)
            && measured > 0.0;
        ok.then_some((measured, (outside - inside) * 0.5))
    }

    fn has_section(&mut self, a: f64, c: &Circle, width: f64) -> bool {
        self.section(a, c, width).is_some()
    }

    /// Is every half pixel of the sweep a thin centred section, a known bridge, or, next to a
    /// tangent end, at least ink?
    fn supported(&mut self, start: f64, sweep: f64, c: &Circle, width: f64, start_tangent: bool, end_tangent: bool) -> bool {
        let steps = (sweep.abs() * c.radius * 2.0).ceil() as i64;
        if steps > 4096 || steps > self.budget {
            return false;
        }
        for k in 0..=steps {
            let a = start + sweep * k as f64 / steps.max(1) as f64;
            if self.has_section(a, c, width) {
                continue;
            }
            if self.in_bridge(a) {
                if !self.spend() || !self.ink(c.at(a, 0.0)) {
                    return false;
                }
                continue;
            }
            if !((start_tangent && k as f64 * 0.5 <= width) || (end_tangent && (steps - k) as f64 * 0.5 <= width)) {
                return false;
            }
            for band in -1..=1 {
                if !self.spend() || !self.ink(c.at(a, band as f64 * width * 0.25)) {
                    return false;
                }
            }
        }
        true
    }

    /// Grows a seed chain into all fragments of its circle, end to end.
    fn join(&mut self, chains: &[Run], owned: &[bool], buckets: &HashMap<(i32, i32), Vec<(usize, bool)>>, seed: usize, min_len: usize, cell: usize) -> Option<(HashSet<usize>, Arc)> {
        let s = self.s;
        let mut points: Vec<Vec2> = chains[seed].pixels.iter().map(|&q| s.center(q)).collect();
        let fit = Self::fit(&points);
        if !fit.ok {
            return None;
        }
        let mut c = Circle::from(fit);
        let width = median(&chains[seed].pixels.iter().map(|&q| s.local_width(q)).collect::<Vec<_>>());
        if width < 2.0 || width > self.thin || c.radius < 3.0 * width || !self.uniform(&chains[seed].pixels, width) {
            return None;
        }
        let last = points[points.len() - 1];
        let turn = (points[points.len() / 2] - points[0]).cross(last - points[0]);
        if turn == 0.0 {
            return None;
        }
        let direction = turn.signum();
        let start = c.angle(points[0]);
        let mut end = start;
        for &p in &points[1..] {
            let next = end + delta(c.angle(p) - end);
            if (next - end) * direction < -0.02 {
                return None;
            }
            end = next;
        }
        if (end - start).abs() < 0.35 || (end - start).abs() > PI * 1.9 {
            return None;
        }
        let mut members = HashSet::from([seed]);
        for side in 0..2 {
            for _ in 0..64 {
                let tip = if side == 0 { points[0] } else { points[points.len() - 1] };
                let onward = direction * if side == 0 { -1.0 } else { 1.0 };
                let mut matches: Vec<(usize, Vec<Vec2>)> = Vec::new();
                let (bx, by) = ((tip.x as usize / cell) as i32, (tip.y as usize / cell) as i32);
                for yy in by - 1..=by + 1 {
                    for xx in bx - 1..=bx + 1 {
                        let Some(entries) = buckets.get(&(xx, yy)) else { continue };
                        if entries.len() > 16 {
                            return None; // a dense junction is ambiguous
                        }
                        for &(i, at_end) in entries {
                            let run = &chains[i].pixels;
                            if members.contains(&i) || owned[i] || run.len() + points.len() > 4096 {
                                continue;
                            }
                            let mut ordered: Vec<Vec2> = run.iter().map(|&q| s.center(q)).collect();
                            if at_end {
                                ordered.reverse();
                            }
                            let (q, other) = (ordered[0], ordered[ordered.len() - 1]);
                            let (near, far) = ((q - tip).length_sq(), (other - tip).length_sq());
                            // a tiny chain can have both ends here: it is one continuation, not two
                            if far < near || (at_end && far == near) || (q - tip).length() > math::min(8.0, width * 0.55) || !self.uniform(run, width) {
                                continue;
                            }
                            // a short partial circle has an uncertain centre: refit with the new
                            // fragment before accepting it
                            let slack = (c.radius * 0.05).clamp(2.0, 4.0);
                            if ordered.iter().any(|&p| c.off(p) > slack) {
                                continue;
                            }
                            let both: Vec<Vec2> = points.iter().chain(&ordered).copied().collect();
                            let joined = Self::fit(&both);
                            if !joined.ok || (joined.center - c.center).length() > slack || (joined.radius - c.radius).abs() > slack {
                                continue;
                            }
                            let advance = delta(c.angle(ordered[ordered.len() - 1]) - c.angle(tip)) * onward;
                            if advance <= 0.0 || advance > PI / 2.0 {
                                continue;
                            }
                            let inner = if side == 0 { points[12.min(points.len() - 1)] } else { points[points.len().saturating_sub(13)] };
                            let tangent =
                                if ordered.len() >= 8 { ordered[12.min(ordered.len() - 1)] - ordered[0] } else { ordered[ordered.len() - 1] - inner };
                            if tangent.dot(q - c.center).abs() > 0.45 * tangent.length() * c.radius {
                                continue;
                            }
                            if self.supported(c.angle(tip), delta(c.angle(q) - c.angle(tip)), &c, width, false, false) {
                                matches.push((i, ordered));
                            }
                        }
                    }
                }
                if matches.is_empty() {
                    break;
                }
                // several successive fragments can be within reach; they are no branches when
                // their angular intervals are apart
                let progress = |p: Vec2| delta(c.angle(p) - c.angle(tip)) * onward;
                let mut order: Vec<(f64, usize)> = matches.iter().enumerate().map(|(k, m)| (progress(m.1[0]), k)).collect();
                sort_by(&mut order, &mut |a, b| cmp_f64(a.0, b.0));
                for pair in order.windows(2) {
                    let (a, b) = (&matches[pair[0].1], &matches[pair[1].1]);
                    if a.1.len() >= 8 && b.1.len() >= 8 && pair[1].0 < progress(a.1[a.1.len() - 1]) - 0.001 {
                        return None;
                    }
                }
                let (i, mut found) = matches.swap_remove(order[0].1);
                members.insert(i);
                if side == 0 {
                    found.reverse();
                    points.splice(0..0, found);
                } else {
                    points.extend(found);
                }
                c = Self::fit(&points).into();
            }
        }
        let fit = Self::fit(&points);
        if points.len() < min_len || !fit.ok {
            return None;
        }
        c = fit.into();
        let start = c.angle(points[0]);
        let mut end = start;
        for &p in &points[1..] {
            end += delta(c.angle(p) - end);
        }
        if (end - start) * direction <= 0.0 {
            return None;
        }
        let mut arc = Arc { circle: c, width, start, end };
        self.recentre(&mut arc, &points);
        Some((members, arc))
    }

    /// The ridge can sit one pixel to one side of a rotated ribbon: refits the circle to the
    /// unbiased middles of its cross sections before the ends are extended.
    fn recentre(&mut self, arc: &mut Arc, points: &[Vec2]) {
        let c = arc.circle;
        let rays = ((arc.sweep().abs() * c.radius).ceil() as i64).min(4096);
        let (mut middle, mut widths) = (Vec::new(), Vec::new());
        for k in 0..=rays {
            let a = arc.start + arc.sweep() * k as f64 / rays.max(1) as f64;
            if let Some((w, shift)) = self.section(a, &c, arc.width) {
                middle.push(c.at(a, shift));
                widths.push(w);
            }
        }
        if middle.len() < 24 {
            return;
        }
        let fit = Self::fit(&middle);
        if fit.ok && (fit.center - c.center).length() <= 2.0 && (fit.radius - c.radius).abs() <= 2.0 {
            let refined = Circle::from(fit);
            if points.iter().all(|&q| refined.off(q) <= 1.5) {
                let sweep = arc.sweep();
                let (first, last) = (c.at(arc.start, 0.0), c.at(arc.end, 0.0));
                arc.circle = refined;
                arc.start = refined.angle(first);
                arc.end = arc.start + sweep + delta(refined.angle(last) - refined.angle(first) - sweep);
            }
        }
        let observed = median(&widths);
        if observed <= self.thin && (observed - arc.width).abs() <= math::max(2.0, arc.width * 0.15) {
            arc.width = observed;
        }
    }

    /// Follows short continuations the source supports, then checks and measures the whole arc.
    fn refine(&mut self, arc: &mut Arc, min_len: usize) -> bool {
        let direction = arc.sweep().signum();
        // a branch may spoil the outermost sections: start from the thin side of it
        arc.start = self.trim(arc, arc.start, direction);
        arc.end = self.trim(arc, arc.end, -direction);
        let (start, mut start_tangent) = self.grow(arc, arc.start, -direction);
        arc.start = start;
        let (end, mut end_tangent) = self.grow(arc, arc.end, direction);
        arc.end = end;
        self.bridges.clear();
        if start_tangent && self.go_on(arc, true, -direction) {
            start_tangent = false;
        }
        if end_tangent && self.go_on(arc, false, direction) {
            end_tangent = false;
        }
        let (c, sweep) = (arc.circle, arc.sweep());
        let length = c.radius * sweep.abs();
        if sweep.abs() < PI / 3.0
            || sweep.abs() > PI * 1.9
            || length < min_len as f64
            || !self.supported(arc.start, sweep, &c, arc.width, start_tangent, end_tangent)
        {
            return false;
        }
        let mut widths = Vec::new();
        let sections = length.ceil() as i64;
        for k in 0..=sections {
            let a = arc.start + sweep * k as f64 / sections as f64;
            if let Some((w, _)) = self.section(a, &c, arc.width) {
                widths.push(w);
                continue;
            }
            let from_end = |n: i64| n as f64 * c.radius * sweep.abs() / sections as f64 <= arc.width;
            if !self.in_bridge(a) && !(start_tangent && from_end(k)) && !(end_tangent && from_end(sections - k)) {
                return false;
            }
        }
        let measured = if widths.is_empty() { return false } else { median(&widths) };
        if measured > self.thin || (measured - arc.width).abs() > math::max(2.0, arc.width * 0.15) {
            return false;
        }
        arc.width = measured;
        true
    }

    fn trim(&mut self, arc: &Arc, angle: f64, sign: f64) -> f64 {
        let step = 0.5 / arc.circle.radius;
        let mut k = 0;
        while k as f64 <= 4.0 * arc.width {
            let a = angle + sign * step * k as f64;
            if self.has_section(a, &arc.circle, arc.width) {
                return a;
            }
            k += 1;
        }
        angle
    }

    /// Extends one end while the sections stay thin, then looks for a straight side that leaves
    /// the arc tangentially there; with one, the end moves to the tangent point. Returns the end
    /// angle and whether it is such a tangent point.
    fn grow(&mut self, arc: &Arc, angle: f64, sign: f64) -> (f64, bool) {
        let (c, width) = (arc.circle, arc.width);
        let step = 0.5 / c.radius;
        let mut grown = angle;
        for k in 1..=(4.0 * width / 0.5).ceil() as i32 {
            let next = angle + sign * step * k as f64;
            if !self.has_section(next, &c, width) {
                break;
            }
            grown = next;
        }
        // A tangent side goes on filling radial sections after the circular band has ended. Its
        // remote centre line is read directly from the source, far enough out that a real circular
        // continuation cannot pass for a straight one.
        let reach = math::max(6.0 * width, 3.0 * (c.radius * width).sqrt());
        let mut tangents: Vec<f64> = Vec::new();
        let mut d = -4.0 * width;
        while d <= 4.0 * width {
            tangents.extend(self.tangent_point(&c, width, angle, sign, grown, grown + sign * d / c.radius, reach));
            d += 1.0;
        }
        if tangents.is_empty() {
            return (grown, false);
        }
        sort_f64(&mut tangents);
        // single sections shift with the raster: the middle half must agree
        if (tangents[tangents.len() * 3 / 4] - tangents[tangents.len() / 4]) * c.radius > 2.0 {
            return (angle, false);
        }
        (median(&tangents), true)
    }

    /// Angle at which the straight side seen from direction `a` touches the circle, when there is
    /// one and it is really attached.
    fn tangent_point(&mut self, c: &Circle, width: f64, angle: f64, sign: f64, grown: f64, a: f64, reach: f64) -> Option<f64> {
        let normal = unit(a);
        let axis = v2(-normal.y, normal.x) * sign;
        let origin = c.center + normal * c.radius;
        let mut seen: Vec<Vec2> = Vec::new();
        for k in 0..=16 {
            let p = origin + axis * (reach * (1.0 / 3.0 + k as f64 / 24.0));
            if !self.spend() || !self.ink(p) {
                break;
            }
            let (inside, outside) = (self.reach(p, -normal, width), self.reach(p, normal, width));
            let measured = inside + outside - 0.5;
            if inside <= width && outside <= width && (measured - width).abs() <= math::max(2.5, width * 0.15) {
                seen.push(p + normal * ((outside - inside) * 0.5));
            }
        }
        if seen.len() < 12 || (seen[seen.len() - 1] - seen[0]).length() < reach * 0.5 {
            return None;
        }
        let mean = seen.iter().fold(Vec2::default(), |a, &q| a + q) * (1.0 / seen.len() as f64);
        let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
        for &q in &seen {
            let v = q - mean;
            xx += v.x * v.x;
            yy += v.y * v.y;
            xy += v.x * v.y;
        }
        let mut line = unit(0.5 * math::atan2(2.0 * xy, xx - yy));
        if seen.iter().any(|&q| (q - mean).cross(line).abs() > 0.75) {
            return None;
        }
        let foot = mean + line * (c.center - mean).dot(line);
        if c.off(foot) > 1.5 {
            return None;
        }
        let target = angle + delta(c.angle(foot) - angle);
        if (target - grown).abs() * c.radius > 4.0 * width {
            return None;
        }
        if (target - angle) * sign < 0.0 {
            // The ridge already overran into the side. Moving back is safe only while this same side
            // paints the overrun and no circular continuation exists beyond its band.
            if self.has_section(target + sign * 4.0 * width / c.radius, c, width) {
                return None;
            }
            let steps = ((angle - target).abs() * c.radius * 2.0).ceil() as i32;
            for k in 1..=steps {
                let radial = unit(target + (angle - target) * k as f64 / steps as f64);
                let point = c.center + radial * c.radius;
                if (point - foot).cross(line).abs() > width / 2.0 || !self.ink(point) {
                    return None;
                }
                for band in [-1.0, 1.0] {
                    let edge = point + radial * (band * width * 0.4);
                    if (edge - foot).cross(line).abs() > width / 2.0 + 0.5 && self.ink(edge) {
                        return None;
                    }
                }
            }
        }
        if line.dot(axis) < 0.0 {
            line = line * -1.0;
        }
        // the side must be attached all the way: parallel sides and crossings nearby do not join
        let mut connected = true;
        let mut t = 0.0;
        while t <= reach {
            if !self.spend() || !self.ink(foot + line * t) {
                connected = false;
                break;
            }
            t += 0.5;
        }
        (self.supported(angle, target - angle, c, width, false, true) && connected).then_some(target)
    }

    /// A near-tangent straight side paints over the circular band, so radial sections there are
    /// thick and the end stops at the line's foot. Goes on past it only if the band is painted
    /// along the centre line and no wider than the two side by side, a thin centred run of the same
    /// circle resumes beyond it, and the longer arc newly explains that far ink while inventing
    /// almost no paper. Tries the fitted circle and two refits to the observed near arc.
    fn go_on(&mut self, arc: &mut Arc, at_start: bool, sign: f64) -> bool {
        let (c, width) = (arc.circle, arc.width);
        let (angle, other) = if at_start { (arc.start, arc.end) } else { (arc.end, arc.start) };
        let mut hypotheses = vec![c];
        let length = (angle - other).abs() * c.radius;
        for margin in [0.0, (2.0 * c.radius * width).sqrt()] {
            let mut near = Vec::new();
            let mut t = if margin > 0.0 { width } else { 0.0 };
            while t <= length - margin {
                let a = other + (angle - other) * t / math::max(1.0, length);
                if let Some((_, shift)) = self.section(a, &c, width) {
                    near.push(c.at(a, shift));
                }
                t += 1.0;
            }
            let fit = Self::fit(&near);
            if fit.ok && (fit.center - c.center).length() <= 3.0 && (fit.radius - c.radius).abs() <= 3.0 {
                hypotheses.push(fit.into());
            }
        }
        hypotheses.into_iter().any(|h| self.attempt(arc, h, at_start, sign))
    }

    fn attempt(&mut self, arc: &mut Arc, mut c: Circle, at_start: bool, sign: f64) -> bool {
        let (old, width) = (arc.circle, arc.width);
        let (angle, other) = if at_start { (arc.start, arc.end) } else { (arc.end, arc.start) };
        // two short refits: a partial circle drifts away from its observed span, so the far run is
        // confirmed against a fit that includes it
        for pass in 0..3 {
            let Some((far_start, mut far_end)) = self.far_run(&c, width, angle, sign, other) else { return false };
            let far_length = (far_end - far_start).abs() * c.radius;
            let near_length = (angle - other).abs() * c.radius;
            let mut middles = |from: f64, step: &dyn Fn(f64) -> f64, length: f64| {
                let mut points = Vec::new();
                let mut t = 0.0;
                while t <= length {
                    let a = from + step(t);
                    if let Some((_, shift)) = self.section(a, &c, width) {
                        points.push(c.at(a, shift));
                    }
                    t += 1.0;
                }
                points
            };
            let near = middles(other, &|t| (angle - other) * t / math::max(1.0, near_length), near_length);
            let far = middles(far_start, &|t| sign * t / c.radius, far_length);
            if far.len() < 2 || near.len() < 24 {
                return false;
            }
            let refit = Self::fit(&near.iter().chain(&far).copied().collect::<Vec<_>>());
            if !refit.ok || (refit.center - old.center).length() > 3.0 || (refit.radius - old.radius).abs() > 3.0 {
                return false;
            }
            let settled = (refit.center - c.center).length() <= 0.25 && (refit.radius - c.radius).abs() <= 0.25;
            if !settled && pass < 2 {
                c = refit.into();
                continue;
            }
            // the far run must be this circle, not a parallel or offset band
            if far_length < 3.0 * width || (far.len() as f64) < 2.0 * width || far.iter().chain(&near).any(|&q| c.off(q) > 1.5) {
                return false;
            }
            // against the source over the whole added sweep
            let (mut samples, mut invented, mut explained) = (0, 0, 0);
            let total = (far_end - angle).abs() * c.radius;
            let bridge = (far_start - angle).abs() * c.radius;
            let half = math::max(0.5, width / 2.0 - 1.0);
            let mut t = 0.0;
            while t <= total {
                let n = unit(angle + sign * t / c.radius);
                let mut o = -half;
                while o <= half {
                    if !self.spend() {
                        return false;
                    }
                    samples += 1;
                    if !self.ink(c.center + n * (c.radius + o)) {
                        invented += 1;
                    } else if t >= bridge {
                        explained += 1;
                    }
                    o += 1.0;
                }
                t += 0.5;
            }
            if invented as f64 > samples as f64 * 0.01 || ((explained - 2 * invented) as f64) < 10.0 * width {
                return false;
            }
            // the ends and earlier bridges, seen from the confirmed circle
            let moved = |a: f64| a + delta(c.angle(old.at(a, 0.0)) - a);
            let (new_angle, new_other) = (moved(angle), moved(other));
            for b in &mut self.bridges {
                *b = (moved(b.0), moved(b.1));
            }
            self.bridges.push((math::min(new_angle, far_start), math::max(new_angle, far_start)));
            // the walk was bounded: a far run still thin there goes on to its own source end
            let limit = new_other + sign * PI * 1.85;
            let step = 0.5 / c.radius;
            while (limit - far_end) * sign > step && self.has_section(far_end + sign * step, &c, width) {
                far_end += sign * step;
            }
            arc.circle = c;
            (arc.start, arc.end) = if at_start { (far_end, new_other) } else { (new_other, far_end) };
            return true;
        }
        false
    }

    /// The last thin run of the circle beyond the merged band. At the foot the two bands coincide
    /// and sections are still thin; the band thickens as the side departs. The raster can open a
    /// brief thin window inside it, so only a run up to paper or the walk's bound counts.
    fn far_run(&mut self, c: &Circle, width: f64, angle: f64, sign: f64, other: f64) -> Option<(f64, f64)> {
        let max_band = (3.0 * (2.0 * c.radius * width).sqrt() / 0.5).ceil() as i32;
        let room = PI * 1.85 - (angle - other).abs();
        let max_steps = math::min((math::min(PI / 2.0, room) * c.radius / 0.5).ceil(), 4096.0) as i32;
        let step = 0.5 / c.radius;
        let (mut thick, mut after) = (0, 0);
        let mut run: Option<(f64, f64)> = None;
        for k in 1..=max_steps {
            let next = angle + sign * step * k as f64;
            if self.has_section(next, c, width) {
                if thick > 0 {
                    run = Some(match run {
                        Some((from, _)) if after == 0 => (from, next),
                        _ => (next, next),
                    });
                    after = 0;
                }
                continue;
            }
            if !self.painted(next, c, width) {
                break;
            }
            thick += 1;
            if thick > max_band {
                return None;
            }
            after += run.is_some() as i32;
        }
        // a short spoiled tail (an end cap or touching fill) still ends the run
        if thick < 2 || after as f64 * 0.5 > width { None } else { run }
    }

    /// Is the circle line painted here by a band no wider than two strokes side by side?
    fn painted(&mut self, a: f64, c: &Circle, width: f64) -> bool {
        let n = unit(a);
        let p = c.center + n * c.radius;
        if !(-2..=2).all(|band| self.ink(p + n * (band as f64 * width * 0.2))) {
            return false;
        }
        let limit = 2.0 * width + 1.0;
        let (inside, outside) = (self.reach(p, -n, limit), self.reach(p, n, limit));
        self.budget -= ((inside + outside) * 2.0) as i64;
        inside <= limit && outside <= limit && inside + outside - 0.5 <= 2.2 * width + 1.0
    }
}

fn arc_stroke(arc: &Arc, ink: usize) -> StrokePath {
    let (c, sweep) = (arc.circle, arc.sweep());
    let count = (sweep.abs() / (PI / 2.0)).ceil() as i32;
    let k = c.radius * 4.0 / 3.0 * math::tan(sweep / count as f64 / 4.0);
    let mut a = unit(arc.start);
    let segments = (1..=count)
        .map(|i| {
            let b = unit(arc.start + sweep * i as f64 / count as f64);
            let (p0, p3) = (c.center + a * c.radius, c.center + b * c.radius);
            let piece = Cubic::new(p0, p0 + v2(-a.y, a.x) * k, p3 - v2(-b.y, b.x) * k, p3);
            a = b;
            piece
        })
        .collect();
    StrokePath { palette_index: ink, width: arc.width, closed: false, segments, dash: None }
}
