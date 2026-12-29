//! Dashed and dash-dot lines: pieces of one line with even gaps are one line with a pattern, as they
//! were drawn, not dozens of strokes.

use super::median;
use super::ruler::{Found, Places, Shape};
use crate::geometry::{Vec2, v2};
use crate::math;
use crate::scan::Tone;

/// Lengths of dash and gap by turns, and where in it the line starts. Measured on the ink; the round
/// caps are taken off when it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Dash {
    pub pattern: Vec<f64>,
    pub offset: f64,
}

/// Widest gap between two dashes, in line widths, and at least so many pixels.
const GAP: f64 = 14.0;
const GAP_MIN: f64 = 16.0;
/// A dash is at most this many line widths long.
const LONGEST: f64 = 90.0;
/// Sampling step along the line (px).
const STEP: f64 = 0.25;

/// The line through the ends of the pieces.
fn axis(ends: &[Vec2], along: Vec2) -> (Vec2, Vec2) {
    let mid = ends.iter().fold(v2(0.0, 0.0), |a, &p| a + p) * (1.0 / ends.len() as f64);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for &p in ends {
        let d = p - mid;
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
    }
    let t = 0.5 * math::atan2(2.0 * xy, xx - yy);
    let d = super::unit(t);
    (mid, if d.dot(along) < 0.0 { d * -1.0 } else { d })
}

/// Unites the dashes in `found`.
pub fn unite(found: &mut Vec<Found>, tone: &Tone) {
    let mut places = Places::new();
    for (i, f) in found.iter().enumerate() {
        places.add(i, f);
    }
    let piece = |f: &Found| matches!(f.shape, Shape::Line { .. }) && (f.dash.is_some() || f.shape.length() < LONGEST * math::max(f.width, 1.0));
    let mut gone = vec![false; found.len()];
    let mut seen = vec![false; found.len()];
    let mut made = Vec::new();
    for i in 0..found.len() {
        if seen[i] || gone[i] || !piece(&found[i]) {
            continue;
        }
        let chain = follow(found, &places, &gone, i, &piece);
        for &j in &chain {
            seen[j] = true;
        }
        if chain.len() < 2 || (chain.len() < 3 && chain.iter().all(|&j| found[j].dash.is_none())) {
            continue;
        }
        if let Some(lines) = measure(found, &places, &chain, tone) {
            for &j in &chain {
                gone[j] = true;
            }
            made.extend(lines);
        }
    }
    let mut keep = gone.iter();
    found.retain(|_| !*keep.next().unwrap());
    found.extend(made);
}

/// The pieces that go on along the same line, both ways, from first to last.
fn follow(found: &[Found], places: &Places, gone: &[bool], from: usize, piece: &impl Fn(&Found) -> bool) -> Vec<usize> {
    let mut chain = vec![from];
    let Shape::Line { a, b } = found[from].shape else { return chain };
    let along = (b - a).normalized();
    let mut ends = vec![a, b];
    let width = math::max(found[from].width, 1.0);
    for way in [1.0, -1.0] {
        loop {
            let (mid, d) = if ends.len() > 2 { axis(&ends, along) } else { ((a + b) * 0.5, along) };
            let at = |p: Vec2| (p - mid).dot(d) * way;
            let tip = ends.iter().map(|&p| at(p)).fold(f64::MIN, math::max);
            let limit = math::max(GAP_MIN, GAP * width);
            let mut best: Option<(f64, usize)> = None;
            let mut s = 0.0;
            while s <= limit {
                for j in places.near(mid + d * ((tip + s) * way)) {
                    let f = &found[j];
                    if gone[j] || chain.contains(&j) || !piece(f) || f.width > 1.6 * width + 0.4 || width > 1.6 * f.width + 0.4 {
                        continue;
                    }
                    let Shape::Line { a: p, b: q } = f.shape else { continue };
                    let gap = math::min(at(p), at(q)) - tip;
                    if gap < 0.5 || gap > limit || best.is_some_and(|b| b.0 <= gap) {
                        continue;
                    }
                    let off = |v: Vec2| d.cross(v - mid).abs();
                    let slack = if ends.len() > 4 { 1.0 } else { 1.2 + 0.03 * (gap + f.shape.length()) };
                    if off(p) < slack && off(q) < slack {
                        best = Some((gap, j));
                    }
                }
                s += 12.0;
            }
            let Some((_, j)) = best else { break };
            chain.push(j);
            let Shape::Line { a: p, b: q } = found[j].shape else { break };
            ends.extend([p, q]);
        }
    }
    chain
}

/// More than a few of them?
fn odd(them: impl ExactSizeIterator<Item = bool>) -> bool {
    let n = them.len();
    them.filter(|&t| t).count() * 4 > n
}

/// One dashed line, or its dashes put exactly on the line when they are uneven; nothing when the
/// ink between the pieces is something else.
fn measure(found: &[Found], places: &Places, chain: &[usize], tone: &Tone) -> Option<Vec<Found>> {
    let mut ends = Vec::new();
    let mut widths = Vec::new();
    let mut along = v2(1.0, 0.0);
    for &i in chain {
        let Shape::Line { a, b } = found[i].shape else { return None };
        ends.extend([a, b]);
        widths.push(found[i].width);
        along = (b - a).normalized();
    }
    let width = median(&widths);
    let (mid, d) = axis(&ends, along);
    let n = v2(-d.y, d.x);
    let at = |p: Vec2| (p - mid).dot(d);
    // the ink reaches half a width past the ends; a dot may still follow the last long dash
    let from = ends.iter().map(|&p| at(p)).fold(f64::MAX, math::min) - width / 2.0 - 1.0;
    let to = ends.iter().map(|&p| at(p)).fold(f64::MIN, math::max) + width / 2.0 + 1.0;
    let count = ((to - from) / STEP) as usize + 1;
    let place = |i: usize| mid + d * (from + i as f64 * STEP);
    // other strokes that cross hide what the line does there
    let mut hidden = vec![false; count];
    let mut i = 0;
    while i < count {
        for j in places.near(place(i)) {
            if chain.contains(&j) {
                continue;
            }
            let (s, off) = found[j].shape.locate(place(i));
            if off.abs() <= found[j].width / 2.0 + width / 2.0 + 1.2 && s > -width && s < found[j].shape.length() + width {
                hidden[i] = true;
            }
        }
        i += 1;
    }
    let dark: Vec<f64> = (0..count).map(|i| math::max(tone.at(place(i)), math::max(tone.at(place(i) + n * 0.5), tone.at(place(i) - n * 0.5)))).collect();
    let ink: Vec<f64> = (0..count).filter(|&i| !hidden[i] && dark[i] > 0.3).map(|i| dark[i]).collect();
    if ink.len() < 8 {
        return None;
    }
    let half = 0.5 * median(&ink);
    let on = |i: usize| dark[i] > half;
    // letters have more ink beside the line
    let side = n * (width / 2.0 + 2.0);
    let (mut clear, mut all) = (0, 0);
    for i in (0..count).filter(|&i| on(i) && !hidden[i]) {
        all += 1;
        clear += (tone.at(place(i) + side) < half && tone.at(place(i) - side) < half) as usize;
    }
    if (clear as f64) < 0.9 * all as f64 {
        return None;
    }
    // runs of ink and paper, with the ends that can be seen
    struct Run {
        ink: bool,
        from: f64,
        to: f64,
        sure: bool,
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut start = 0;
    let mut sure = true;
    for i in 1..=count {
        if i < count && on(i) == on(i - 1) {
            continue;
        }
        let seen = i == count || !(hidden[i] || hidden[i - 1]);
        // what crosses a dash may also hide a gap in it
        let whole = !hidden[start..i].contains(&true);
        let s = |k: usize| if k == 0 || k == count { k as f64 * STEP } else {
            // between two samples, where the darkness passes the half
            let t = (half - dark[k - 1]) / (dark[k] - dark[k - 1]);
            (k as f64 - 1.0 + t) * STEP
        };
        runs.push(Run { ink: on(i - 1), from: from + s(start), to: from + s(i), sure: sure && seen && whole });
        sure = seen;
        start = i;
    }
    let first = runs.iter().find(|r| r.ink)?.from;
    let last = runs.iter().rfind(|r| r.ink)?.to;
    let gaps: Vec<f64> = runs.iter().filter(|r| !r.ink && r.sure && r.from > first && r.to < last).map(|r| r.to - r.from).collect();
    let inks: Vec<f64> = runs.iter().filter(|r| r.ink && r.sure).map(|r| r.to - r.from).collect();
    if gaps.len() < 2 || inks.len() < 3 {
        return None;
    }
    let gap = median(&gaps);
    // an arrowhead may fill a gap and lost ink may widen one, but not often
    if odd(gaps.iter().map(|&g| g < 0.4 * gap || g > 2.2 * gap)) {
        return None;
    }
    let line = |from: f64, to: f64, dash: Option<Dash>| {
        let (a, b) = (from + width / 2.0, math::max(to - width / 2.0, from + width / 2.0 + 0.02));
        Found { shape: Shape::Line { a: mid + d * a, b: mid + d * b }, width, tied: [false; 2], dash }
    };
    // long ones and dots
    let mut sorted = inks.clone();
    sorted.sort_by(f64::total_cmp);
    let limit = (sorted[0] * sorted[sorted.len() - 1]).sqrt();
    let two = sorted[sorted.len() - 1] > 2.0 * sorted[0];
    let is_long = |r: &Run| !two || r.to - r.from > limit;
    let of = |long: bool| -> Vec<f64> { runs.iter().filter(|r| r.ink && r.sure && is_long(r) == long).map(|r| r.to - r.from).collect() };
    let (long, short) = (of(true), of(false));
    let regular = || -> Option<Found> {
        if long.len() < 2 {
            return None;
        }
        // dots between two long ones that follow each other in plain sight
        let mut dots = Vec::new();
        let mut since: Option<usize> = None;
        for r in &runs {
            if r.ink && is_long(r) {
                if let Some(n) = since {
                    dots.push(n);
                }
                since = r.sure.then_some(0);
            } else if r.ink {
                since = since.map(|n| n + 1);
            }
            if !r.sure {
                since = None;
            }
        }
        dots.sort_unstable();
        let dots = *dots.get(dots.len() / 2)?;
        if two != (dots > 0) || dots > 2 {
            return None;
        }
        let (dash, dot) = (median(&long), if two { median(&short) } else { 0.0 });
        // the arms of letters in a row are short and far apart
        if dash < 4.0 * width || gap > 0.8 * dash {
            return None;
        }
        let usual = |l: f64| (l - dash).abs() <= math::max(1.5, 0.15 * dash);
        if odd(long.iter().map(|&l| !usual(l))) {
            return None;
        }
        let mut period = dash + gap + dots as f64 * (dot + gap);
        // the long dashes sit on an even ruler: its step and start by least squares
        let centers: Vec<f64> = runs.iter().filter(|r| r.ink && r.sure && is_long(r) && usual(r.to - r.from)).map(|r| (r.from + r.to) / 2.0).collect();
        if centers.len() < 2 {
            return None;
        }
        let mut origin = centers[0];
        for _ in 0..4 {
            let (mut n, mut sk, mut sc, mut skk, mut skc) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for &c in &centers {
                let k = ((c - origin) / period).round_ties_even();
                n += 1.0;
                sk += k;
                sc += c;
                skk += k * k;
                skc += k * c;
            }
            let det = n * skk - sk * sk;
            if det < 0.5 {
                return None;
            }
            period = (n * skc - sk * sc) / det;
            origin = (sc - period * sk) / n;
        }
        let off = |c: &f64| {
            let k = (c - origin) / period;
            (k - k.round_ties_even()).abs() * period
        };
        if odd(centers.iter().map(|c| off(c) > math::max(1.5, 0.05 * period))) {
            return None;
        }
        let gap = (period - dash - dots as f64 * dot) / (dots + 1) as f64;
        if gap < 0.5 {
            return None;
        }
        let mut pattern = vec![dash, gap];
        for _ in 0..dots {
            pattern.extend([dot, gap]);
        }
        let into = (first - (origin - dash / 2.0)) / period;
        Some(line(first, last, Some(Dash { pattern, offset: (into - into.floor()) * period })))
    };
    Some(match regular() {
        Some(f) => vec![f],
        None => runs.iter().filter(|r| r.ink).map(|r| line(r.from, r.to, None)).collect(),
    })
}

impl Dash {
    /// The pattern as a pen with round ends draws it: those reach half a width past every dash.
    pub fn for_round_caps(&self, width: f64) -> Dash {
        let pattern = self.pattern.chunks_exact(2).flat_map(|p| {
            let on = math::max(p[0] - width, 0.01);
            [on, p[0] + p[1] - on]
        });
        Dash { pattern: pattern.collect(), offset: self.offset }
    }
}
