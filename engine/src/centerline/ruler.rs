//! Straight lines, arcs and circles measured in the grey picture, before anything is turned into
//! black and white. A faint or thin line is still a continuous ridge of darkness there, while a
//! threshold breaks it into crumbs or loses it.
//!
//! Ridge points are found to a fraction of a pixel (Steger's line detector) at a few scales, grown
//! into the longest line or circle that explains them, and checked against the picture across their
//! whole length. What is accepted is taken out of the picture; lettering, solids and free curves
//! stay in it for the stages after this one.

use super::dashes::{self, Dash};
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::image::Image;
use crate::math;
use crate::par::{self, Cancel, Halt};
use crate::regions;
use crate::scan::{self, Tone};
use std::collections::HashMap;
use std::f64::consts::PI;

/// Blur (px) of each pass. A pass sees lines up to about 3.4 times as wide.
const SCALES: [f64; 3] = [1.0, 2.2, 4.5];
/// Weakest ridge (second derivative of the darkness, scale-free).
const RIDGE_MIN: f64 = 0.045;
/// A line this many times as long as wide is no part of a letter.
const FREE_LENGTH: f64 = 20.0;
/// Shorter ones count when both ends touch accepted ones; below this they never do.
const TIED_LENGTH: f64 = 3.0;
/// In a row of short ones that are tied only to one another (widths).
const CHAIN_LENGTH: f64 = 5.0;
/// Farthest a ridge point may lie from the line it belongs to (px), as a multiple of the scale.
const STRAY: f64 = 0.8;
/// Paper (px) a line may skip: ink that did not take, not the gap of a dashed line.
const SKIP: f64 = 2.5;
/// Dark stretch (px, per unit of scale) without a ridge of its own a line may cross.
const CROSS: f64 = 14.0;

const NONE: u32 = u32::MAX;

/// A point on the middle of a dark line.
#[derive(Clone, Copy)]
struct Ridge {
    at: Vec2,
    /// Along the line, either way.
    dir: Vec2,
    strength: f32,
    /// How much more it bends across than along: low where lines cross.
    clear: f32,
}

struct Ridges {
    w: usize,
    h: usize,
    points: Vec<Ridge>,
    /// Point per pixel.
    index: Vec<u32>,
    used: Vec<bool>,
}

/// `exp(-u)` for small `u`, the same on every platform.
fn fall(u: f64) -> f64 {
    let mut v = 1.0 - u / 4096.0;
    for _ in 0..12 {
        v *= v;
    }
    v
}

fn ridges(tone: &Tone, taken: &[bool], sigma: f64, ct: Cancel) -> Result<Ridges, Halt> {
    let (w, h) = (tone.w, tone.h);
    let r = (4.0 * sigma).ceil() as usize;
    let mut k: Vec<[f32; 3]> = Vec::new();
    let total: f64 = (0..=2 * r).map(|i| fall((i as f64 - r as f64) * (i as f64 - r as f64) / (2.0 * sigma * sigma))).sum();
    for i in 0..=2 * r {
        let x = i as f64 - r as f64;
        let g = fall(x * x / (2.0 * sigma * sigma)) / total;
        // derivatives of the darkness, not of the kernel: the sign of the first one turns
        k.push([g as f32, (x / (sigma * sigma) * g) as f32, ((x * x / (sigma * sigma) - 1.0) / (sigma * sigma) * g) as f32]);
    }
    const BAND: usize = 64;
    let bands = par::map(h.div_ceil(BAND), ct, |b| {
        let (from, to) = (b * BAND, ((b + 1) * BAND).min(h));
        let (top, bottom) = (from.saturating_sub(r), (to + r).min(h));
        // rows blurred along x: value, first and second derivative
        let mut rows = vec![[0f32; 3]; w * (bottom - top)];
        for y in top..bottom {
            let src = &tone.dark[y * w..(y + 1) * w];
            let out = &mut rows[(y - top) * w..(y - top + 1) * w];
            for (x, o) in out.iter_mut().enumerate() {
                let mut s = [0f32; 3];
                let (a, b) = (r - r.min(x), (2 * r).min(r + w - 1 - x));
                for (c, &d) in k[a..=b].iter().zip(&src[x + a - r..=x + b - r]) {
                    s[0] += c[0] * d;
                    s[1] += c[1] * d;
                    s[2] += c[2] * d;
                }
                *o = s;
            }
        }
        let mut found = Vec::new();
        let mut acc = vec![[0f32; 6]; w];
        for y in from..to {
            acc.fill([0.0; 6]);
            for yy in y.saturating_sub(r)..=(y + r).min(bottom - 1) {
                let c = k[yy + r - y];
                for (a, s) in acc.iter_mut().zip(&rows[(yy - top) * w..(yy - top + 1) * w]) {
                    a[0] += c[0] * s[0];
                    a[1] += c[0] * s[1];
                    a[2] += c[1] * s[0];
                    a[3] += c[0] * s[2];
                    a[4] += c[1] * s[1];
                    a[5] += c[2] * s[0];
                }
            }
            for (x, a) in acc.iter().enumerate() {
                // the wide lines a coarse pass is for are dark in the middle, unlike a hatched area
                if a[0] < 0.05 || taken[y * w + x] || (sigma > 1.0 && tone.dark[y * w + x] < 0.3) {
                    continue;
                }
                let [_, gx, gy, xx, xy, yy] = a.map(|v| v as f64);
                let half = ((xx - yy) * (xx - yy) / 4.0 + xy * xy).sqrt();
                let l = (xx + yy) / 2.0 - half;
                let strength = -l * sigma * sigma;
                if strength < RIDGE_MIN {
                    continue;
                }
                // across the line: the eigenvector of the strongest bend
                let (a, b) = (v2(xy, l - xx), v2(l - yy, xy));
                let n = if a.length_sq() > b.length_sq() { a } else { b }.normalized();
                let t = -(gx * n.x + gy * n.y) / l;
                let off = n * t;
                // a line between two pixels must not fall between them for the noise
                if off.x.abs() <= 0.7 && off.y.abs() <= 0.7 {
                    found.push(Ridge { at: v2(x as f64 + 0.5, y as f64 + 0.5) + off, dir: v2(-n.y, n.x), strength: strength as f32, clear: (strength - math::max(0.0, -(l + 2.0 * half)) * sigma * sigma) as f32 });
                }
            }
        }
        found
    })?;
    let points: Vec<Ridge> = bands.into_iter().flatten().collect();
    let mut index = vec![NONE; w * h];
    for (i, p) in points.iter().enumerate() {
        let cell = &mut index[(p.at.y as usize).min(h - 1) * w + (p.at.x as usize).min(w - 1)];
        if *cell == NONE || points[*cell as usize].strength < p.strength {
            *cell = i as u32;
        }
    }
    Ok(Ridges { w, h, used: vec![false; points.len()], points, index })
}

impl Ridges {
    /// The pixel a point lies in.
    fn index_of(&self, i: usize) -> usize {
        let p = self.points[i].at;
        (p.y as usize).min(self.h - 1) * self.w + (p.x as usize).min(self.w - 1)
    }

    /// Unused ridge points in the pixels around a place.
    fn near(&self, p: Vec2, reach: i64) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
        (y - reach..=y + reach).flat_map(move |yy| (x - reach..=x + reach).map(move |xx| (xx, yy))).filter_map(move |(xx, yy)| {
            if xx < 0 || yy < 0 || xx >= self.w as i64 || yy >= self.h as i64 {
                return None;
            }
            let i = self.index[yy as usize * self.w + xx as usize];
            (i != NONE && !self.used[i as usize]).then_some(i as usize)
        })
    }
}

/// What a stroke is.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Line { a: Vec2, b: Vec2 },
    /// From `start` over `sweep` radians; a full turn is a circle.
    Arc { center: Vec2, radius: f64, start: f64, sweep: f64 },
}

#[derive(Clone, Debug)]
pub struct Found {
    pub shape: Shape,
    pub width: f64,
    /// Ends that lie on another stroke.
    pub tied: [bool; 2],
    pub dash: Option<Dash>,
}

impl Shape {
    pub fn length(&self) -> f64 {
        match *self {
            Shape::Line { a, b } => (b - a).length(),
            Shape::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }
    pub fn full(&self) -> bool {
        matches!(*self, Shape::Arc { sweep, .. } if sweep.abs() >= 2.0 * PI - 1e-9)
    }
    /// Place and direction at a distance from the start; both go on past the ends.
    fn walk(&self, s: f64) -> (Vec2, Vec2) {
        match *self {
            Shape::Line { a, b } => {
                let d = (b - a).normalized();
                (a + d * s, d)
            }
            Shape::Arc { center, radius, start, sweep } => {
                let t = start + s / radius * sweep.signum();
                let u = super::unit(t);
                (center + u * radius, v2(-u.y, u.x) * sweep.signum())
            }
        }
    }
    fn end(&self, k: usize) -> Vec2 {
        self.walk(if k == 0 { 0.0 } else { self.length() }).0
    }
    /// Distance along the shape nearest to a place, and the distance from it (positive to the left).
    pub fn locate(&self, p: Vec2) -> (f64, f64) {
        match *self {
            Shape::Line { a, b } => {
                let d = (b - a).normalized();
                ((p - a).dot(d), d.cross(p - a))
            }
            Shape::Arc { center, radius, start, sweep } => {
                let q = p - center;
                let mut t = (math::atan2(q.y, q.x) - start) * sweep.signum();
                // half of what the arc leaves open counts to either end
                let open = (2.0 * PI - sweep.abs()) / 2.0;
                while t < -open {
                    t += 2.0 * PI;
                }
                while t >= 2.0 * PI - open {
                    t -= 2.0 * PI;
                }
                (t * radius, -(q.length() - radius) * sweep.signum())
            }
        }
    }
    /// Makes it longer (or shorter) at both ends.
    fn grown(&self, first: f64, last: f64) -> Shape {
        match *self {
            Shape::Line { .. } => Shape::Line { a: self.walk(-first).0, b: self.walk(self.length() + last).0 },
            Shape::Arc { center, radius, start, sweep } => {
                let turn = sweep.signum();
                Shape::Arc { center, radius, start: start - first / radius * turn, sweep: sweep + (first + last) / radius * turn }
            }
        }
    }
    /// Moved to its left.
    fn shifted(&self, by: f64) -> Shape {
        match *self {
            Shape::Line { a, b } => {
                let d = (b - a).normalized();
                let n = v2(-d.y, d.x) * by;
                Shape::Line { a: a + n, b: b + n }
            }
            Shape::Arc { center, radius, start, sweep } => Shape::Arc { center, radius: radius - by * sweep.signum(), start, sweep },
        }
    }
    pub fn segments(&self) -> Vec<Cubic> {
        match *self {
            Shape::Line { a, b } => vec![Cubic::line(a, b)],
            Shape::Arc { center, radius, start, sweep } => {
                let n = (sweep.abs() / (PI / 2.0) - 1e-9).ceil().max(1.0) as usize;
                let step = sweep / n as f64;
                let k = 4.0 / 3.0 * math::tan(step / 4.0) * radius;
                let point = |i: usize| super::unit(start + step * if self.full() && i == n { 0.0 } else { i as f64 });
                (0..n)
                    .map(|i| {
                        let (u, v) = (point(i), point(i + 1));
                        let (p, q) = (center + u * radius, center + v * radius);
                        Cubic::new(p, p + v2(-u.y, u.x) * k, q - v2(-v.y, v.x) * k, q)
                    })
                    .collect()
            }
        }
    }
}

/// Running sums for the best line and circle through points.
#[derive(Clone, Copy, Default)]
struct Sums {
    origin: Vec2,
    n: f64,
    x: f64,
    y: f64,
    xx: f64,
    xy: f64,
    yy: f64,
    xz: f64,
    yz: f64,
    z: f64,
}

impl Sums {
    fn add(&mut self, p: Vec2) {
        let d = p - self.origin;
        let z = d.length_sq();
        self.n += 1.0;
        self.x += d.x;
        self.y += d.y;
        self.xx += d.x * d.x;
        self.xy += d.x * d.y;
        self.yy += d.y * d.y;
        self.xz += d.x * z;
        self.yz += d.y * z;
        self.z += z;
    }
    /// A place on the best line and its direction, turned to go along `with`.
    fn line(&self, with: Vec2) -> (Vec2, Vec2) {
        let (mx, my) = (self.x / self.n, self.y / self.n);
        let (a, b, d) = (self.xx / self.n - mx * mx, self.xy / self.n - mx * my, self.yy / self.n - my * my);
        let l = (a + d) / 2.0 + ((a - d) * (a - d) / 4.0 + b * b).sqrt();
        let (p, q) = (v2(b, l - a), v2(l - d, b));
        let u = if p.length_sq() > q.length_sq() { p } else { q };
        let u = if u.length_sq() < 1e-18 { with } else { u.normalized() };
        (self.origin + v2(mx, my), if u.dot(with) < 0.0 { u * -1.0 } else { u })
    }
    fn circle(&self) -> Option<(Vec2, f64)> {
        let (n, mx, my) = (self.n, self.x / self.n, self.y / self.n);
        let (a, b, d) = (self.xx / n - mx * mx, self.xy / n - mx * my, self.yy / n - my * my);
        let mz = self.z / n;
        let (p, q) = (self.xz / n - mx * mz, self.yz / n - my * mz);
        let det = a * d - b * b;
        if det <= 1e-9 * (a + d) * (a + d) {
            return None;
        }
        let c = v2((p * d - q * b) / (2.0 * det), (q * a - p * b) / (2.0 * det));
        let r2 = mz - 2.0 * (c.x * mx + c.y * my) + c.length_sq();
        (r2 > 0.0).then(|| (self.origin + c, r2.sqrt()))
    }
}

/// A course that points follow: a line, or a circle once they bend.
#[derive(Clone, Copy)]
enum Course {
    Line { at: Vec2, dir: Vec2 },
    Circle { center: Vec2, radius: f64, turn: f64 },
}

impl Course {
    /// Distance from the course.
    fn miss(&self, p: Vec2) -> f64 {
        match *self {
            Course::Line { at, dir } => dir.cross(p - at).abs(),
            Course::Circle { center, radius, .. } => ((p - center).length() - radius).abs(),
        }
    }
    /// One step on from a place.
    fn step(&self, p: Vec2, way: f64) -> (Vec2, Vec2) {
        match *self {
            Course::Line { at, dir } => {
                let on = at + dir * ((p - at).dot(dir) + way);
                (on, dir * way)
            }
            Course::Circle { center, radius, turn } => {
                let u = (p - center).normalized();
                let d = v2(-u.y, u.x) * (turn * way);
                (center + (u * radius + d).normalized() * radius, d)
            }
        }
    }
}

struct Search<'a> {
    tone: &'a Tone,
    sigma: f64,
}

impl Search<'_> {
    /// Follows the ridge both ways from a point, as far as one course explains it.
    fn grow(&self, r: &Ridges, seed: usize, bent: bool) -> (Vec<usize>, Course) {
        let first = r.points[seed];
        let mut sums = Sums { origin: first.at, ..Sums::default() };
        sums.add(first.at);
        let mut got = vec![seed];
        let mut course = Course::Line { at: first.at, dir: first.dir };
        let mut ends = [first.at; 2];
        let mut dirs = [first.dir * -1.0, first.dir];
        let mut open = [true; 2];
        let mut count = 1;
        let mut way = 0.0;
        // both ends by turns: the course is best known when it grows evenly
        while open[0] || open[1] {
            for k in 0..2 {
                let mut runs = 0;
                while open[k] && runs < 24 {
                    runs += 1;
                    // all the way round
                    if matches!(course, Course::Circle { radius, .. } if way > 2.0 * PI * radius) {
                        return (got, course);
                    }
                    match self.next(r, &course, got.len(), ends[k], dirs[k]) {
                        Some(i) => {
                            let p = r.points[i];
                            let turned = if p.dir.dot(dirs[k]) < 0.0 { p.dir * -1.0 } else { p.dir };
                            got.push(i);
                            way += p.at.dist_sq(ends[k]).sqrt();
                            sums.add(p.at);
                            ends[k] = p.at;
                            dirs[k] = turned;
                            let straight = |s: &Sums| {
                                let (at, dir) = s.line(first.dir);
                                Course::Line { at, dir }
                            };
                            course = if bent && got.len() >= 12 {
                                match sums.circle() {
                                    Some((center, radius)) if radius < 4000.0 => {
                                        let turn = if v2(-(first.at - center).y, (first.at - center).x).dot(first.dir) < 0.0 { -1.0 } else { 1.0 };
                                        Course::Circle { center, radius, turn }
                                    }
                                    _ => straight(&sums),
                                }
                            } else if got.len() >= 4 {
                                straight(&sums)
                            } else {
                                course
                            };
                        }
                        None => open[k] = false,
                    }
                }
            }
            // an end that was given up early gets another try, now that the course is known better
            if !open[0] && !open[1] && got.len() > count + count / 4 + 3 {
                count = got.len();
                open = [true; 2];
            }
        }
        (got, course)
    }

    /// The next ridge point past an end, over crossings and small losses of ink.
    fn next(&self, r: &Ridges, course: &Course, count: usize, from: Vec2, dir: Vec2) -> Option<usize> {
        let young = count < 12;
        let (stray, aim) = if young { (1.0 + 0.2 * self.sigma, 0.80) } else { (STRAY * math::max(1.0, 0.8 * self.sigma), 0.93) };
        let mut p = from;
        let mut paper = 0.0;
        let limit = if young { 3 } else { (CROSS * self.sigma) as usize };
        for _ in 0..limit {
            let way = match *course {
                Course::Line { dir: d, .. } => if d.dot(dir) < 0.0 { -1.0 } else { 1.0 },
                Course::Circle { center, turn, .. } => {
                    let u = p - center;
                    if (v2(-u.y, u.x) * turn).dot(dir) < 0.0 { -1.0 } else { 1.0 }
                }
            };
            let (q, d) = course.step(p, way);
            let best = r
                .near(q, 1)
                .filter(|&i| {
                    let o = r.points[i];
                    let ahead = (o.at - from).dot(d);
                    ahead > 0.3 && course.miss(o.at) <= stray && o.dir.dot(d).abs() >= aim * d.length()
                })
                .min_by(|&a, &b| r.points[a].at.dist_sq(q).total_cmp(&r.points[b].at.dist_sq(q)));
            if best.is_some() {
                return best;
            }
            if self.tone.at(q) < 0.12 {
                paper += 1.0;
                if paper > SKIP {
                    return None;
                }
            }
            p = q;
        }
        None
    }

    /// The points one start leads to, and the stroke they are if they are one.
    fn attempt(&self, r: &Ridges, seed: usize, bent: bool, least: f64) -> (Vec<usize>, Option<Found>) {
        let (mut got, course) = self.grow(r, seed, bent);
        if bent != matches!(course, Course::Circle { .. }) {
            return (got, None);
        }
        let mut whole = self.measure(r, &got, course, least < FREE_LENGTH);
        if let (None, Course::Line { dir, .. }) = (&whole, course) {
            // it may have run on over the gaps of a dashed line: then the dash it started in
            let part = self.one_dash(r, &got, dir);
            if part.len() >= 4 && part.len() < got.len() {
                let mut sums = Sums { origin: r.points[seed].at, ..Sums::default() };
                part.iter().for_each(|&i| sums.add(r.points[i].at));
                let (at, dir) = sums.line(dir);
                whole = self.measure(r, &part, Course::Line { at, dir }, least < FREE_LENGTH);
                got = part;
            }
        }
        let found = whole.filter(|f| {
            let long = f.shape.length() / math::max(f.width, 1.0);
            long >= least
                && match f.shape {
                    Shape::Line { .. } => true,
                    // small round things are lettering or solids
                    Shape::Arc { radius, sweep, .. } => radius >= 5.0 * math::max(f.width, 1.0) && sweep.abs() > 0.35,
                }
        });
        (got, found)
    }

    /// The points between the two gaps around the first one.
    fn one_dash(&self, r: &Ridges, got: &[usize], dir: Vec2) -> Vec<usize> {
        let from = r.points[got[0]].at;
        let n = v2(-dir.y, dir.x) * 0.5;
        let dark = |s: f64| {
            let p = from + dir * s;
            math::max(self.tone.at(p), math::max(self.tone.at(p + n), self.tone.at(p - n)))
        };
        let low = 0.4 * dark(0.0);
        let reach = |way: f64| {
            let far = got.iter().map(|&i| (r.points[i].at - from).dot(dir) * way).fold(0.0, math::max);
            let (mut s, mut paper) = (0.0, 0.0);
            while s < far && paper < 1.0 {
                s += 0.5;
                paper = if dark(s * way) < low { paper + 0.5 } else { 0.0 };
            }
            s - paper
        };
        let (back, on) = (reach(-1.0), reach(1.0));
        got.iter()
            .copied()
            .filter(|&i| {
                let s = (r.points[i].at - from).dot(dir);
                s >= -back && s <= on
            })
            .collect()
    }

    /// Turns points into a measured stroke, or nothing when the picture does not bear it out.
    fn measure(&self, r: &Ridges, got: &[usize], course: Course, short: bool) -> Option<Found> {
        if got.len() < 4 {
            return None;
        }
        let pts: Vec<Vec2> = got.iter().map(|&i| r.points[i].at).collect();
        // an arc through the corners of a zigzag is near its points, but not on them
        let off = pts.iter().map(|&p| course.miss(p) * course.miss(p)).sum::<f64>() / pts.len() as f64;
        let steady = if matches!(course, Course::Line { .. }) { 0.45 } else { 0.3 };
        if off.sqrt() > steady * math::max(1.0, 0.7 * self.sigma) {
            return None;
        }
        let shape = match course {
            Course::Line { at, dir } => {
                let t = |p: &Vec2| (*p - at).dot(dir);
                let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (math::min(l, t(p)), math::max(h, t(p))));
                // a chord of a curve bows; a line does not, apart from what a scanner bends
                let (mid, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
                if half < 1.0 {
                    return None;
                }
                let mut fit = [0.0; 5];
                for p in &pts {
                    let u = (t(p) - mid) / half;
                    if u.abs() <= 0.9 {
                        let (e, b) = (dir.cross(*p - at), u * u - 0.27);
                        fit[0] += b * b;
                        fit[1] += b * e;
                        fit[2] += 1.0;
                    }
                }
                let bow = if fit[0] > 0.0 { (fit[1] / fit[0]).abs() } else { 0.0 };
                // noise bends a short one too: neighbouring points share it, so it counts three times
                let doubt = if short && fit[0] > 0.0 { 3.0 * off.sqrt() / fit[0].sqrt() } else { 0.0 };
                if half > 8.0 && bow > 0.16 * math::max(1.0, self.sigma * 0.7) + 0.0008 * half + doubt {
                    return None;
                }
                Shape::Line { a: at + dir * lo, b: at + dir * hi }
            }
            Course::Circle { center, radius, turn } => {
                if radius < 3.0 * self.sigma {
                    return None;
                }
                // unroll the angles from the seed
                let start = r.points[got[0]].at - center;
                let base = math::atan2(start.y, start.x);
                let mut around: Vec<f64> = pts
                    .iter()
                    .map(|&p| {
                        let mut t = (math::atan2(p.y - center.y, p.x - center.x) - base) * turn;
                        if t < 0.0 {
                            t += 2.0 * PI;
                        }
                        t
                    })
                    .collect();
                around.sort_by(f64::total_cmp);
                // the widest opening is where the arc ends
                let (mut gap, mut at) = (around[0] + 2.0 * PI - around[around.len() - 1], 0);
                for i in 1..around.len() {
                    if around[i] - around[i - 1] > gap {
                        (gap, at) = (around[i] - around[i - 1], i);
                    }
                }
                let sweep = 2.0 * PI - gap;
                let start = base + around[at] * turn;
                if sweep > 1.5 * PI {
                    let whole = self.verify(Shape::Arc { center, radius, start, sweep: 2.0 * PI * turn });
                    if whole.is_some() {
                        return whole;
                    }
                }
                Shape::Arc { center, radius, start, sweep: sweep * turn }
            }
        };
        self.verify(shape)
    }

    fn verify(&self, shape: Shape) -> Option<Found> {
        let length = shape.length();
        let reach = (3.2 * self.sigma).ceil() + 1.0;
        let side = (reach * 2.0) as usize; // half-pixel steps
        let steps = (length.ceil() as usize).clamp(3, 600);
        let across = |s: f64| -> Vec<f64> {
            let (p, d) = shape.walk(s);
            let n = v2(-d.y, d.x);
            (0..=2 * side).map(|j| self.tone.at(p + n * ((j as f64 - side as f64) * 0.5))).collect()
        };
        let cuts: Vec<Vec<f64>> = (0..steps).map(|i| across(length * (i as f64 + 0.5) / steps as f64)).collect();
        // the middle one of all cuts: crossings and neighbours fall out
        let mut one = Vec::with_capacity(steps);
        let profile: Vec<f64> = (0..=2 * side)
            .map(|j| {
                one.clear();
                one.extend(cuts.iter().map(|c| c[j]));
                one.sort_by(f64::total_cmp);
                one[steps / 2]
            })
            .collect();
        // down to the paper on both sides; past it a neighbour may begin
        let foot = |way: i64| {
            let mut best = side as i64;
            for k in 1..=side as i64 {
                let j = side as i64 + way * k;
                if profile[j as usize] < profile[best as usize] {
                    best = j;
                }
                if k >= 3 && profile[j as usize] > profile[best as usize] + 0.15 {
                    break;
                }
            }
            best as usize
        };
        let (left, right) = (foot(-1), foot(1));
        let base = math::max(profile[left], profile[right]);
        let peak = profile[side - 1..=side + 1].iter().fold(0.0, |a, &b| math::max(a, b)) - base;
        if peak < 0.16 || base > 0.5 * (peak + base) {
            return None;
        }
        let (mut mass, mut moment) = (0.0, 0.0);
        for j in left..=right {
            let v = math::max(0.0, profile[j] - base);
            mass += v * 0.5;
            moment += v * 0.5 * (j as f64 - side as f64) * 0.5;
        }
        // a thin line never gets as dark as the ink is; a wide one shows its own darkness
        let wide = mass / peak;
        let width = if wide > 3.6 { wide } else { mass / math::max(peak, 0.92) };
        if width > 3.8 * self.sigma + 0.5 {
            return None;
        }
        let there = |c: &Vec<f64>| math::max(c[side], math::max(c[side - 1], c[side + 1])) - base > 0.35 * peak;
        if (cuts.iter().filter(|c| there(c)).count() as f64) < 0.88 * steps as f64 {
            return None;
        }
        // letters in a row and dashes line up too, but with paper in between
        let mut gaps = 0;
        let mut run = 0.0;
        for i in 0..=(length * 2.0) as usize {
            let (p, d) = shape.walk(i as f64 * 0.5);
            let n = v2(-d.y, d.x) * 0.5;
            let dark = math::max(self.tone.at(p), math::max(self.tone.at(p + n), self.tone.at(p - n))) - base;
            run = if dark < 0.35 * peak { run + 0.5 } else { 0.0 };
            gaps += (run == 1.0) as usize;
            if run > SKIP + 0.5 {
                return None;
            }
        }
        if gaps as f64 > length / (40.0 * math::max(width, 1.0)) {
            return None;
        }
        // lighter on both sides for most of the way
        let clear = |c: &Vec<f64>| math::max(c[left], c[right]) < 0.6 * math::max(c[side], peak);
        if (cuts.iter().filter(|c| clear(c)).count() as f64) < 0.5 * steps as f64 {
            return None;
        }
        let shape = shape.shifted(math::min(1.0, math::max(-1.0, moment / mass)));
        if shape.full() {
            return Some(Found { shape, width, tied: [true; 2], dash: None });
        }
        // the ink ends where it is half as dark; the round cap reaches half a width past the end
        let reach_out = |k: usize| {
            let from = if k == 0 { 0.0 } else { length };
            let way = if k == 0 { -1.0 } else { 1.0 };
            let dark = |s: f64| self.tone.at(shape.walk(from + way * s).0) - base > 0.5 * peak;
            let mut s = -3.0;
            // an arc that ends in a line would run on inside its ink
            let far = if matches!(shape, Shape::Arc { .. }) { width } else { CROSS * self.sigma };
            while s < far && dark(s + 0.25) {
                s += 0.25;
            }
            // into a solid it goes no further than it was seen
            math::min(s, if s >= far { width / 2.0 } else { s }) - width / 2.0
        };
        let (first, last) = (reach_out(0), reach_out(1));
        if length + first + last < 1.0 {
            return None;
        }
        Some(Found { shape: shape.grown(first, last), width, tied: [false; 2], dash: None })
    }
}

/// Pieces of one line or circle that something interrupted become one, if the picture bears it out.
fn join(found: &mut Vec<Found>, tone: &Tone) {
    let mut places = Places::new();
    for (i, f) in found.iter().enumerate() {
        places.add(i, f);
    }
    let mut gone = vec![false; found.len()];
    for i in 0..found.len() {
        let mut k = 0;
        while k < 2 {
            if gone[i] || found[i].shape.full() {
                break;
            }
            let end = found[i].shape.end(k);
            let out = found[i].shape.walk(if k == 0 { 0.0 } else { found[i].shape.length() }).1 * if k == 0 { -1.0 } else { 1.0 };
            // pieces of one circle may lie apart: what is between them was too short to tell
            let round: Vec<usize> = match found[i].shape {
                Shape::Arc { center, radius, .. } => (0..found.len())
                    .filter(|&j| matches!(found[j].shape, Shape::Arc { center: c, radius: r, .. } if (c - center).length() < 6.0 && (r - radius).abs() < 4.0))
                    .collect(),
                _ => places.near(end),
            };
            let joined = round.into_iter().filter(|&j| j != i && !gone[j]).find_map(|j| {
                let (a, b) = (&found[i], &found[j]);
                let bent = matches!(a.shape, Shape::Arc { .. });
                let near = |m: usize| {
                    let d = b.shape.end(m) - end;
                    d.length() < 14.0 && d.dot(out) > -2.0 && d.cross(out).abs() < 1.5
                };
                if a.width > 1.6 * b.width + 0.3 || b.width > 1.6 * a.width + 0.3 || !(bent || near(0) || near(1)) {
                    return None;
                }
                let sigma = SCALES.into_iter().find(|s| math::max(a.width, b.width) < 3.4 * s).unwrap_or(SCALES[2]);
                let f = united(&a.shape, &b.shape, math::max(2.0, 0.4 * math::max(a.width, b.width))).into_iter().flatten().find_map(|s| Search { tone, sigma }.verify(s))?;
                (f.shape.length() > 0.98 * (a.shape.length() + b.shape.length())).then_some((j, f))
            });
            match joined {
                Some((j, f)) => {
                    gone[j] = true;
                    found[i] = f;
                    places.add(i, &found[i]);
                    k = 0;
                }
                None => k += 1,
            }
        }
    }
    let mut keep = gone.iter();
    found.retain(|_| !*keep.next().unwrap());
}

/// One shape for two pieces that lie on it, or nothing when they do not. Two arcs may be parts of a
/// full circle, which is tried first.
fn united(a: &Shape, b: &Shape, slack: f64) -> [Option<Shape>; 2] {
    const NOTHING: [Option<Shape>; 2] = [None, None];
    let (la, lb) = (a.length(), b.length());
    let share = lb / (la + lb);
    match (*a, *b) {
        (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => {
            let (d, e) = ((q - p).normalized(), (s - r).normalized());
            // short pieces know their direction less well
            if d.cross(e).abs() > 0.02 + 1.5 / math::min(la, lb) {
                return NOTHING;
            }
            let ends = [p, q, r, s];
            let t = |v: Vec2| (v - p).dot(d);
            let (from, to) = ends.into_iter().fold((p, p), |(l, h), v| (if t(v) < t(l) { v } else { l }, if t(v) > t(h) { v } else { h }));
            let whole = Shape::Line { a: from, b: to };
            [ends.into_iter().all(|v| whole.locate(v).1.abs() < 1.2).then_some(whole), None]
        }
        (Shape::Arc { center, radius, start, sweep }, Shape::Arc { center: c, radius: r, .. }) => {
            if (center - c).length() > slack || (radius - r).abs() > slack {
                return NOTHING;
            }
            let mid = center + (c - center) * share;
            let turn = sweep.signum();
            let whole = Shape::Arc { center: mid, radius: radius + (r - radius) * share, start, sweep: 2.0 * PI * turn };
            let angle = |v: Vec2| {
                let mut t = (math::atan2(v.y - mid.y, v.x - mid.x) - start) * turn;
                while t < 0.0 {
                    t += 2.0 * PI;
                }
                t
            };
            // both pieces cover their own stretch of the circle; the largest hole stays open
            let mut parts = [(0.0, sweep.abs()), {
                let (m, half) = (angle(b.walk(lb / 2.0).0), lb / r / 2.0);
                (m - half, m + half)
            }];
            if parts[1].0 < 0.0 {
                parts[1] = (parts[1].0 + 2.0 * PI, parts[1].1 + 2.0 * PI);
            }
            let after = parts[1].0 - parts[0].1;
            let before = 2.0 * PI - parts[1].1;
            let (from, len) = if after <= before { (0.0, parts[1].1) } else { (parts[1].0 - 2.0 * PI, parts[0].1 - (parts[1].0 - 2.0 * PI)) };
            let part = Shape::Arc { center: mid, radius: radius + (r - radius) * share, start: start + from * turn, sweep: len * turn };
            [(math::max(after, before) < PI / 2.0).then_some(whole), Some(part)]
        }
        _ => NOTHING,
    }
}

/// Which strokes pass a place.
pub struct Places {
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl Places {
    const SIZE: f64 = 16.0;
    pub fn new() -> Places {
        Places { cells: HashMap::new() }
    }
    fn cell(p: Vec2) -> (i32, i32) {
        ((p.x / Self::SIZE).floor() as i32, (p.y / Self::SIZE).floor() as i32)
    }
    pub fn add(&mut self, i: usize, f: &Found) {
        let n = (f.shape.length() / 8.0).ceil() as usize;
        let mut last = None;
        for k in 0..=n {
            let c = Self::cell(f.shape.walk(f.shape.length() * k as f64 / n.max(1) as f64).0);
            if last != Some(c) {
                let list = self.cells.entry(c).or_default();
                if list.last() != Some(&(i as u32)) {
                    list.push(i as u32);
                }
                last = Some(c);
            }
        }
    }
    pub fn near(&self, p: Vec2) -> Vec<usize> {
        let (x, y) = Self::cell(p);
        let mut v: Vec<usize> = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter_map(|c| self.cells.get(&c)).flatten().map(|&i| i as usize).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Where a stroke, drawn on, meets another one, nearest to a place.
fn meet(a: &Shape, b: &Shape, near: Vec2) -> Option<Vec2> {
    let on_line = |p: Vec2, d: Vec2, center: Vec2, radius: f64| {
        let m = (center - p).dot(d);
        let h = radius * radius - (p + d * m - center).length_sq();
        (h >= 0.0).then(|| {
            let (u, v) = (p + d * (m - h.sqrt()), p + d * (m + h.sqrt()));
            if u.dist_sq(near) <= v.dist_sq(near) { u } else { v }
        })
    };
    match (*a, *b) {
        (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => {
            let (d, e) = ((q - p).normalized(), (s - r).normalized());
            let sin = d.cross(e);
            // too flat an angle says nothing about where they meet
            (sin.abs() > 0.12).then(|| p + d * ((r - p).cross(e) / sin))
        }
        (Shape::Line { a: p, b: q }, Shape::Arc { center, radius, .. }) | (Shape::Arc { center, radius, .. }, Shape::Line { a: p, b: q }) => {
            on_line(p, (q - p).normalized(), center, radius)
        }
        (Shape::Arc { center: c, radius: r, .. }, Shape::Arc { center: e, radius: s, .. }) => {
            let d = e - c;
            let l = d.length();
            if l < 1e-6 {
                return None;
            }
            let m = (l * l + r * r - s * s) / (2.0 * l);
            let u = d * (1.0 / l);
            on_line(c + u * m, v2(-u.y, u.x), c, r)
        }
    }
}

/// Where a line touches a circle without crossing it, and how far from there they look like one.
fn touch(a: &Shape, b: &Shape, slack: f64) -> Option<(Vec2, f64)> {
    let ((Shape::Line { a: p, b: q }, Shape::Arc { center, radius, .. }) | (Shape::Arc { center, radius, .. }, Shape::Line { a: p, b: q })) = (*a, *b) else {
        return None;
    };
    let d = (q - p).normalized();
    let foot = p + d * (center - p).dot(d);
    ((foot - center).length() - radius).abs().le(&slack).then(|| (foot, (2.0 * radius * 2.0 * slack).sqrt()))
}

/// Puts the ends that touch another stroke exactly on it.
fn tie(found: &mut [Found], places: &Places, which: impl Iterator<Item = usize>, known: &[bool]) {
    for i in which {
        if found[i].shape.full() {
            continue;
        }
        for k in 0..2 {
            let end = found[i].shape.end(k);
            let mut best: Option<(f64, Vec2)> = None;
            for j in places.near(end) {
                if j == i || !known[j] {
                    continue;
                }
                let o = &found[j];
                let reach = (o.width + found[i].width) / 2.0 + 2.0;
                let (s, off) = o.shape.locate(end);
                if off.abs() > reach || s < -reach || s > o.shape.length() + reach {
                    continue;
                }
                if let Some((x, stretch)) = touch(&found[i].shape, &o.shape, math::max(1.6, 0.3 * o.width)) {
                    // flat against each other, both seem to go on past the place where they touch
                    let at = found[i].shape.locate(x).0;
                    let past = if k == 0 { at } else { found[i].shape.length() - at };
                    let s = o.shape.locate(x).0;
                    if past.abs() < stretch + reach && s > -stretch - reach && s < o.shape.length() + stretch + reach {
                        best = Some((-1.0, x));
                    }
                    continue;
                }
                let Some(x) = meet(&found[i].shape, &o.shape, end) else { continue };
                let (at, s) = (found[i].shape.locate(x).0, o.shape.locate(x).0);
                let past = if k == 0 { at } else { found[i].shape.length() - at };
                // the ink of a line that ends on another one ends where that one does
                let gap = (past - (o.width - found[i].width) / 2.0).abs();
                if gap <= reach && s >= -1.5 * reach && s <= o.shape.length() + 1.5 * reach && best.is_none_or(|b| gap < b.0) {
                    best = Some((gap, x));
                }
            }
            if let Some((_, x)) = best {
                let s = found[i].shape.locate(x).0;
                let (first, last) = if k == 0 { (-s, 0.0) } else { (0.0, s - found[i].shape.length()) };
                if found[i].shape.length() + first + last > 1.0 {
                    found[i].shape = found[i].shape.grown(first, last);
                    found[i].tied[k] = true;
                }
            }
        }
    }
}

/// The measured strokes and what is left.
pub struct Drawn {
    pub strokes: Vec<Found>,
    /// The ink that is no stroke, as a grey picture.
    pub rest: Image,
    /// What a pixel is to the strokes; nothing without any.
    pub map: Option<Vec<Spot>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Free,
    /// On a stroke or right beside it, or part of a small frame.
    Beside,
    /// Lettering, or an arrowhead or a dot on a stroke: a filled shape, however slim.
    Solid,
}

/// Finds the lines, arcs and circles of a drawing and returns them with a grey picture of the ink
/// that is left.
pub fn measure(img: &Image, ct: Cancel) -> Result<Drawn, Halt> {
    let mut tone = Tone::new(img, ct)?;
    // lettering is none of it, however straight its stems are
    let grey = tone.grey(ct)?;
    let ink: Vec<i32> = scan::to_ink_paper(&grey).pixels.chunks_exact(4).map(|p| if p[0] == 0 { 0 } else { -1 }).collect();
    let letters = super::lettering(&ink, tone.w, tone.h, ct)?;
    let mut taken = letters.sure.clone();
    // a lone mark is let go when a full circle in it shows that it is drawn
    let mut locked = vec![true; letters.lone_count];
    let mut found: Vec<Found> = Vec::new();
    for sigma in SCALES {
        let mut r = ridges(&tone, &taken, sigma, ct)?;
        let search = Search { tone: &tone, sigma };
        let mut order: Vec<u32> = (0..r.points.len() as u32).collect();
        order.sort_by(|&a, &b| r.points[b as usize].clear.total_cmp(&r.points[a as usize].clear).then(a.cmp(&b)));
        // long lines, then arcs, then the short lines that a small circle also is made of
        for (bent, least) in [(false, FREE_LENGTH), (true, 9.0), (false, TIED_LENGTH)] {
            let mut tried = vec![false; r.points.len()];
            let (mut from, mut size) = (0, 64);
            while from < order.len() {
                // Many starts are tried at once and then accepted one by one. A result stands when
                // none of its points went to an earlier one, so it is the same as one at a time.
                let mut batch = Vec::with_capacity(size);
                while batch.len() < size && from < order.len() {
                    let seed = order[from] as usize;
                    if !r.used[seed] && !tried[seed] {
                        batch.push(seed);
                    }
                    from += 1;
                }
                // where nearly every start is a line, trying many at once would find each many times
                let mut results = if batch.len() < 128 { Vec::new() } else { par::map(batch.len(), ct, |k| Some(search.attempt(&r, batch[k], bent, least)))? };
                results.resize_with(batch.len(), || None);
                let mut accepted = 0;
                for (&seed, result) in batch.iter().zip(results) {
                    if r.used[seed] || tried[seed] {
                        continue;
                    }
                    let (got, f) = match result {
                        Some(done) if !done.0.iter().any(|&i| r.used[i]) => done,
                        _ => search.attempt(&r, seed, bent, least),
                    };
                    // of a long one only the middle: another start may still reach the rest
                    let spent = if got.len() < 20 { got.len() } else { got.len().div_ceil(3) };
                    for &i in &got[..spent] {
                        tried[i] = true;
                    }
                    let Some(f) = f else { continue };
                    let mark = letters.lone[r.index_of(seed)];
                    if mark >= 0 && locked[mark as usize] {
                        if !f.shape.full() {
                            continue;
                        }
                        locked[mark as usize] = false;
                    }
                    accepted += 1;
                    for &i in &got {
                        r.used[i] = true;
                    }
                    cover(&f, tone.w, tone.h, 1.0, |i| {
                        taken[i] = true;
                        if r.index[i] != NONE {
                            r.used[r.index[i] as usize] = true;
                        }
                    });
                    found.push(f);
                }
                size = if accepted * 8 > batch.len() { (size / 2).max(64) } else { (size * 2).min(8192) };
            }
        }
    }
    join(&mut found, &tone);
    // what the first round makes is found again by its neighbours in the second
    dashes::unite(&mut found, &tone);
    dashes::unite(&mut found, &tone);
    square_up(&mut found);
    let found = settle(found);
    let solid = erase(&mut tone, &found, ct)?;
    let map = (!found.is_empty()).then(|| {
        let mut m = vec![Spot::Free; tone.w * tone.h];
        found.iter().for_each(|f| cover(f, tone.w, tone.h, 3.0, |i| m[i] = Spot::Beside));
        solid.into_iter().for_each(|i| m[i] = Spot::Solid);
        letters.frames.iter().for_each(|&i| m[i] = Spot::Beside);
        for (i, spot) in m.iter_mut().enumerate() {
            if letters.sure[i] || (letters.lone[i] >= 0 && locked[letters.lone[i] as usize]) {
                *spot = Spot::Solid;
            }
        }
        m
    });
    Ok(Drawn { strokes: found, rest: tone.grey(ct)?, map })
}

/// Angles as they were meant. Lines that are nearly parallel share one angle, one near a multiple of
/// 15 degrees gets exactly that, any other a whole degree; but no end moves farther than one can
/// see. A sheet that lay crooked in the scanner has its own zero.
fn square_up(found: &mut [Found]) {
    const DEG: f64 = PI / 180.0;
    let mut lines: Vec<(f64, f64, usize)> = Vec::new();
    for (i, f) in found.iter().enumerate() {
        if let Shape::Line { a, b } = f.shape {
            let d = b - a;
            let mut t = math::atan2(d.y, d.x) / DEG;
            if t < -0.5 {
                t += 180.0;
            }
            if t >= 179.5 {
                t -= 180.0;
            }
            lines.push((t, d.length(), i));
        }
    }
    // how the sheet lies: the middle, by length, of what is nearly level or upright
    let mut near: Vec<(f64, f64)> = lines
        .iter()
        .map(|&(t, l, _)| (t - (t / 90.0).round_ties_even() * 90.0, l))
        .filter(|&(t, l)| t.abs() < 5.0 && l > 40.0)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let total: f64 = near.iter().map(|n| n.1).sum();
    let mut sum = 0.0;
    let tilt = near.iter().find(|n| {
        sum += n.1;
        sum * 2.0 >= total
    });
    let tilt = tilt.map_or(0.0, |t| t.0);
    // the sheet has to agree about it, and a tenth of a degree is nothing
    let agree: f64 = near.iter().filter(|n| (n.0 - tilt).abs() < 0.3).map(|n| n.1).sum();
    let tilt = if tilt.abs() > 0.12 && near.len() > 4 && agree > 0.6 * total { tilt } else { 0.0 };
    lines.iter_mut().for_each(|l| l.0 -= tilt);
    lines.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
    let mut from = 0;
    while from < lines.len() {
        let mut to = from + 1;
        while to < lines.len() && lines[to].0 - lines[to - 1].0 < 0.6 && lines[to].0 - lines[from].0 < 1.5 {
            to += 1;
        }
        let family = &lines[from..to];
        let weight: f64 = family.iter().map(|l| l.1).sum();
        let mean = family.iter().map(|l| l.0 * l.1).sum::<f64>() / weight;
        let grid = (mean / 15.0).round_ties_even() * 15.0;
        let meant = if (mean - grid).abs() <= 1.5 { grid } else { mean.round_ties_even() };
        for &(t, l, i) in family {
            let Shape::Line { a, b } = found[i].shape else { continue };
            let slack = (0.35 * found[i].width).clamp(1.2, 1.8);
            let fits = |to: f64| ((to - t) * DEG).abs() * l / 2.0 <= slack;
            let Some(to) = [meant, mean].into_iter().find(|&m| fits(m)) else { continue };
            // exact where it matters most: level and upright lines are that to the last digit
            let turn = to + tilt;
            let d = match turn {
                0.0 => v2(1.0, 0.0),
                90.0 => v2(0.0, 1.0),
                _ => super::unit(turn * DEG),
            };
            let d = if d.dot(b - a) < 0.0 { d * -1.0 } else { d };
            let mid = (a + b) * 0.5;
            found[i].shape = Shape::Line { a: mid - d * (l / 2.0), b: mid + d * (l / 2.0) };
        }
        from = to;
    }
}

/// Decides about the short ones, ties the ends and evens out the widths.
fn settle(mut found: Vec<Found>) -> Vec<Found> {
    let mut places = Places::new();
    let mut known: Vec<bool> = found.iter().map(|f| f.shape.full() || f.dash.is_some() || f.shape.length() >= FREE_LENGTH * math::max(f.width, 1.0)).collect();
    for (i, f) in found.iter().enumerate() {
        places.add(i, f);
    }
    let sure: Vec<usize> = (0..found.len()).filter(|&i| known[i]).collect();
    tie(&mut found, &places, sure.into_iter(), &known);
    // short ones join when what they touch is certain
    for _ in 0..4 {
        let open: Vec<usize> = (0..found.len()).filter(|&i| !known[i]).collect();
        tie(&mut found, &places, open.iter().copied(), &known);
        let mut any = false;
        for i in open {
            let one = found[i].tied[0] || found[i].tied[1];
            if found[i].tied == [true; 2] || (one && has_parallel(&found, &places, &known, i)) {
                known[i] = true;
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    chained(&mut found, &places, &mut known);
    // the first ones could not know yet what else there is to end on
    let all: Vec<usize> = (0..found.len()).filter(|&i| known[i]).collect();
    tie(&mut found, &places, all.into_iter(), &known);
    let mut keep = known.iter();
    found.retain(|_| *keep.next().unwrap());
    even_widths(&mut found);
    found
}

/// Short lines that only end on one another, like the three sides of a chimney on a roof: each of them waits for the
/// next one to be certain. Together they are, when every end lies on another of them or on a certain stroke, and the
/// row starts from a certain one. A letter has loose ends, or stands alone.
fn chained(found: &mut [Found], places: &Places, known: &mut [bool]) {
    let mut open: Vec<usize> = (0..found.len())
        .filter(|&i| !known[i] && matches!(found[i].shape, Shape::Line { .. }) && found[i].shape.length() >= CHAIN_LENGTH * math::max(found[i].width, 1.0))
        .collect();
    let mut hope = known.to_vec();
    open.iter().for_each(|&i| hope[i] = true);
    // without one that has a loose end, its neighbours may have one, too
    let tried = loop {
        let mut trial = found.to_vec();
        open.iter().for_each(|&i| trial[i].tied = [false; 2]);
        tie(&mut trial, places, open.iter().copied(), &hope);
        let before = open.len();
        open.retain(|&i| {
            hope[i] = trial[i].tied == [true; 2];
            hope[i]
        });
        if open.len() == before {
            break trial;
        }
    };
    let touches = |i: usize, j: usize| {
        (0..2).any(|k| {
            let (s, off) = tried[j].shape.locate(tried[i].shape.end(k));
            let reach = tried[i].width + tried[j].width;
            off.abs() <= reach / 2.0 && s >= -reach && s <= tried[j].shape.length() + reach
        })
    };
    loop {
        let next: Vec<usize> = open.iter().copied().filter(|&i| !known[i] && (0..2).any(|k| places.near(tried[i].shape.end(k)).into_iter().any(|j| j != i && known[j] && (touches(i, j) || touches(j, i))))).collect();
        if next.is_empty() {
            return;
        }
        for i in next {
            found[i] = tried[i].clone();
            known[i] = true;
        }
    }
}

/// Is there an accepted line of the same direction and width beside it, as in a hatched area?
fn has_parallel(found: &[Found], places: &Places, known: &[bool], i: usize) -> bool {
    let Shape::Line { a, b } = found[i].shape else { return false };
    let (d, mid, w) = ((b - a).normalized(), (a + b) * 0.5, found[i].width);
    let n = v2(-d.y, d.x);
    let reach = (14.0 * w / 12.0).ceil() as i32;
    let mut beside: Vec<usize> = (-reach..=reach).flat_map(|k| places.near(mid + n * (12.0 * k as f64))).collect();
    beside.sort_unstable();
    beside.dedup();
    beside.into_iter().any(|j| {
        let Shape::Line { a: p, b: q } = found[j].shape else { return false };
        let o = found[j].width;
        j != i && known[j] && d.cross((q - p).normalized()).abs() < 0.04 && o < 1.5 * w + 0.3 && w < 1.5 * o + 0.3 && {
            let (s, off) = found[j].shape.locate(mid);
            s > 0.0 && s < found[j].shape.length() && off.abs() > 1.5 * w && off.abs() < 14.0 * w
        }
    })
}

/// A drawing has a few pen widths. Measured ones that are close are the same pen.
fn even_widths(found: &mut [Found]) {
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|&a, &b| found[a].width.total_cmp(&found[b].width).then(a.cmp(&b)));
    let mut from = 0;
    while from < order.len() {
        let low = found[order[from]].width;
        let to = from + order[from..].iter().take_while(|&&i| found[i].width <= low * 1.22 + 0.2).count();
        // long lines are measured best
        let total: f64 = order[from..to].iter().map(|&i| found[i].shape.length()).sum();
        let mut sum = 0.0;
        let mut pen = low;
        for &i in &order[from..to] {
            sum += found[i].shape.length();
            if sum * 2.0 >= total {
                pen = found[i].width;
                break;
            }
        }
        for &i in &order[from..to] {
            found[i].width = pen;
        }
        from = to;
    }
}

/// Calls `f` for every pixel whose centre is under a stroke, widened by `more`.
fn cover(f: &Found, w: usize, h: usize, more: f64, mut each: impl FnMut(usize)) {
    let r = f.width / 2.0 + more;
    let n = (f.shape.length() / 0.7).ceil().max(1.0) as usize;
    for k in 0..=n {
        let p = f.shape.walk(f.shape.length() * k as f64 / n as f64).0;
        let (x0, x1) = ((p.x - r - 0.5).ceil().max(0.0) as usize, (p.x + r - 0.5).floor().min(w as f64 - 1.0));
        let (y0, y1) = ((p.y - r - 0.5).ceil().max(0.0) as usize, (p.y + r - 0.5).floor().min(h as f64 - 1.0));
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                if v2(x as f64 + 0.5, y as f64 + 0.5).dist_sq(p) <= r * r {
                    each(y * w + x);
                }
            }
        }
    }
}

/// Paper where the strokes are, except where something else crosses them. Returns the pixels of the
/// arrowheads.
fn erase(tone: &mut Tone, found: &[Found], ct: Cancel) -> Result<Vec<usize>, Halt> {
    let mut solid = Vec::new();
    let (w, h) = (tone.w, tone.h);
    let mut owned = vec![false; w * h];
    // which stroke, or that there are several
    const MANY: u32 = u32::MAX;
    let mut whose = vec![0u32; w * h];
    for (k, f) in found.iter().enumerate() {
        let me = k as u32 + 1;
        cover(f, w, h, math::max(2.5, 0.3 * f.width + 1.0), |i| whose[i] = if whose[i] == 0 || whose[i] == me { me } else { MANY });
        cover(f, w, h, 1.3, |i| owned[i] = true);
    }
    let other = |p: Vec2| {
        let (x, y) = (p.x.floor(), p.y.floor());
        x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 && {
            let i = y as usize * w + x as usize;
            !owned[i] && tone.dark[i] > 0.45
        }
    };
    let mut keep = vec![false; w * h];
    let mut widths = Vec::with_capacity(found.len());
    for (me, f) in found.iter().enumerate() {
        widths.push(f.width);
        let l = f.shape.length();
        let n = l.ceil().max(1.0) as usize;
        let mut spare = |k: usize, more: f64| {
            let (p, d) = f.shape.walk(l * k as f64 / n as f64);
            let spot = Found { shape: Shape::Line { a: p, b: p + d * 0.01 }, width: f.width, tied: [false; 2], dash: None };
            cover(&spot, w, h, more, |i| keep[i] = true);
        };
        // An arrowhead or a dot on the line: for a few pixels the ink is wider than the line, on
        // both sides, and no other stroke is there to explain it.
        let thick = |p: Vec2| {
            let (x, y) = (p.x.floor(), p.y.floor());
            x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 && whose[y as usize * w + x as usize] == me as u32 + 1 && tone.at(p) > 0.32
        };
        let mut run = 0;
        for k in 0..=n + 1 {
            let (p, d) = f.shape.walk(l * k as f64 / n as f64);
            let side = |by: f64| v2(-d.y, d.x) * (f.width / 2.0 + by);
            if k <= n && (other(p + side(2.2)) || other(p - side(2.2))) {
                spare(k, 1.3);
            }
            let out = math::max(1.0, 0.3 * f.width);
            if k <= n && thick(p + side(out)) && thick(p - side(out)) {
                run += 1;
                continue;
            }
            if run >= 3 {
                // its tip is no wider than the line
                (k.saturating_sub(run + 7)..=(k + 6).min(n)).for_each(|k| spare(k, 4.0));
                let (from, to) = (l * (k - run) as f64 / n as f64, l * k.min(n) as f64 / n as f64);
                let core = Shape::Line { a: f.shape.walk(from).0, b: f.shape.walk(to).0 };
                cover(&Found { shape: core, width: 1.0, tied: [false; 2], dash: None }, w, h, 0.3, |i| solid.push(i));
            }
            run = 0;
        }
    }
    for i in 0..w * h {
        if owned[i] && !keep[i] {
            tone.dark[i] = 0.0;
        }
    }
    if found.is_empty() {
        return Ok(solid);
    }
    // slivers of ink beside a line were part of it
    let pen = super::median(&widths);
    let labels: Vec<i32> = tone.dark.iter().map(|&d| if d > 0.2 { 0 } else { -1 }).collect();
    let left = regions::components(&labels, w, h, ct)?;
    let mut beside = vec![false; left.count()];
    for i in 0..w * h {
        if left.id[i] >= 0 {
            let (x, y) = (i % w, i / w);
            beside[left.id[i] as usize] |= owned[i] || (x > 0 && owned[i - 1]) || (x + 1 < w && owned[i + 1]) || (y > 0 && owned[i - w]) || (y + 1 < h && owned[i + w]);
        }
    }
    let least = 2.0 * pen * pen + 6.0;
    for i in 0..w * h {
        let id = left.id[i];
        if id >= 0 && beside[id as usize] && (left.area[id as usize] as f64) < least {
            tone.dark[i] = 0.0;
        }
    }
    Ok(solid)
}

/// The strokes in the drawing's ink colour.
pub fn strokes(found: &[Found], ink: usize) -> Vec<StrokePath> {
    found.iter().map(|f| StrokePath { palette_index: ink, width: f.width, closed: f.shape.full(), segments: f.shape.segments(), dash: f.dash.as_ref().map(|d| d.for_round_caps(f.width)) }).collect()
}
