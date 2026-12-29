//! Circles attached to other ink. A round, empty paper cavity whose ring has one uniform width is
//! a drawn circle, whatever touches it from outside; it is emitted as one closed stroke at its
//! measured geometry and replaces the ring fragments the chain walk produced. Interior crossings,
//! open rings and uncertain geometry yield nothing; outside hatches, leaders and solids may spoil
//! at most a quarter of the width rays.

use super::skeleton::Sheet;
use super::line_tol;
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, v2};
use crate::math;
use crate::netsort::sort_f64;
use crate::par::{Cancel, Halt};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Circle {
    /// The ink component the ring belongs to.
    pub comp: i32,
    pub center: Vec2,
    pub radius: f64,
    pub width: f64,
}

/// `eligible` and `protected` are per component; a protected component never yields a circle.
/// Linear in the number of pixels: verified round cavities are disjoint and width searches are
/// capped at 0.4 times the inner radius.
pub fn propose(s: &Sheet, eligible: &[bool], ct: Cancel) -> Result<Vec<Circle>, Halt> {
    let (w, h) = (s.w, s.h);
    let mut found = Vec::new();
    if !eligible.contains(&true) {
        return Ok(found);
    }
    let mut seen = vec![false; w * h];
    let mut queue: Vec<usize> = Vec::new();
    for seed in 0..w * h {
        if seed & 4095 == 0 {
            ct.check()?;
        }
        if s.comp[seed] >= 0 || seen[seed] {
            continue;
        }
        queue.clear();
        queue.push(seed);
        seen[seed] = true;
        let mut source = -1;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        let (mut border, mut admissible) = (false, true);
        let mut head = 0;
        while head < queue.len() {
            let p = queue[head];
            head += 1;
            let (x, y) = (p % w, p / w);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            border |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
            // eight-connected paper leaks through diagonal openings too: never close a gap
            // merely because four-connected flooding cannot see it
            for q in s.around(p) {
                let id = s.comp[q];
                if id < 0 {
                    if !std::mem::replace(&mut seen[q], true) {
                        queue.push(q);
                    }
                } else if q % w == x || q / w == y {
                    admissible &= eligible[id as usize] && (source < 0 || source == id);
                    if source < 0 {
                        source = id;
                    }
                }
            }
        }
        let count = queue.len();
        if border || !admissible || source < 0 || count < 40 {
            continue;
        }
        let (bw, bh) = ((x1 - x0 + 1) as f64, (y1 - y0 + 1) as f64);
        if (bw - bh).abs() > math::max(2.0, 0.04 * bw.max(bh)) || !(0.70..=0.86).contains(&(count as f64 / (bw * bh))) {
            continue;
        }
        // cell-face midpoints are unbiased samples of the interface; paper pixel centres would
        // underestimate the inner radius by about half a pixel
        let mut rim: Vec<Vec2> = Vec::new();
        for &p in &queue {
            let (x, y) = ((p % w) as f64, (p / w) as f64);
            for (q, at) in [(p - 1, v2(x, y + 0.5)), (p + 1, v2(x + 1.0, y + 0.5)), (p - w, v2(x + 0.5, y)), (p + w, v2(x + 0.5, y + 1.0))] {
                if s.comp[q] >= 0 {
                    rim.push(at);
                }
            }
        }
        let fit = fit_circle(&rim, 0.5, 1.0);
        let area = count as f64 / (PI * fit.radius * fit.radius);
        if fit.ok && fit.radius >= 4.0 && (0.96..=1.04).contains(&area) {
            found.extend(measure_ring(s, source, fit.center, fit.radius));
        }
    }
    Ok(found)
}

pub struct CircleFit {
    /// Do the points lie on the circle within the tolerances?
    pub ok: bool,
    pub center: Vec2,
    pub radius: f64,
}

/// Least-squares circle (Kåsa), centred first to avoid cancellation on large page coordinates.
/// Fixed pixel tolerances express raster uncertainty: scaling a wrong ellipse up must not make it
/// a circle.
pub fn fit_circle(points: &[Vec2], rms_tolerance: f64, max_tolerance: f64) -> CircleFit {
    let none = CircleFit { ok: false, center: v2(0.0, 0.0), radius: 0.0 };
    if points.len() < 24 {
        return none;
    }
    let n = points.len() as f64;
    let mean = points.iter().fold(Vec2::default(), |a, &p| a + p) * (1.0 / n);
    let (mut xx, mut yy, mut xy, mut xz, mut yz, mut zsum) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for &p in points {
        let d = p - mean;
        let z = d.length_sq();
        xx += d.x * d.x;
        yy += d.y * d.y;
        xy += d.x * d.y;
        xz += d.x * z;
        yz += d.y * z;
        zsum += z;
    }
    let det = xx * yy - xy * xy;
    if det <= 1e-12 * (xx + yy) * (xx + yy) {
        return none;
    }
    let offset = v2((xz * yy - yz * xy) / (2.0 * det), (yz * xx - xz * xy) / (2.0 * det));
    let center = mean + offset;
    let radius = (zsum / n + offset.length_sq()).sqrt();
    let (mut sq, mut worst) = (0.0, 0.0);
    for &p in points {
        let e = ((p - center).length() - radius).abs();
        worst = math::max(worst, e);
        sq += e * e;
    }
    let ok = radius.is_finite() && (sq / n).sqrt() <= rms_tolerance && worst <= max_tolerance;
    CircleFit { ok, center, radius }
}

/// Measures the ring's width on rays from the centre.
fn measure_ring(s: &Sheet, source: i32, center: Vec2, inner: f64) -> Option<Circle> {
    const STEP: f64 = 0.25;
    const PAPER: i32 = -1;
    const OUTSIDE: i32 = -2;
    let at = |p: Vec2| -> i32 {
        if p.x < 0.0 || p.y < 0.0 || p.x >= s.w as f64 || p.y >= s.h as f64 { OUTSIDE } else { s.id_at(p) }
    };
    let max_width = math::max(4.0, inner * 0.4);
    // at most half a pixel along even the outermost searched circumference
    let samples = (2.0 * PI * (inner + max_width + 2.0) / 0.5).ceil() as usize;
    let direction = |i: usize| {
        let a = 2.0 * PI * i as f64 / samples as f64;
        v2(math::cos(a), math::sin(a))
    };
    let mut widths = Vec::with_capacity(samples);
    for i in 0..samples {
        let d = direction(i);
        let start = inner - 2.0;
        if at(center + d * start) != PAPER {
            return None;
        }
        let mut enter: Option<f64> = None;
        let mut r = start + STEP;
        while r <= inner + max_width + 2.0 {
            let id = at(center + d * r);
            match enter {
                None if id == PAPER => {}
                None => {
                    if id != source || (r - STEP / 2.0 - inner).abs() > 1.25 {
                        return None;
                    }
                    enter = Some(r - STEP / 2.0);
                }
                Some(from) if id != source => {
                    if id == PAPER {
                        widths.push(r - STEP / 2.0 - from);
                    }
                    break;
                }
                Some(_) => {}
            }
            r += STEP;
        }
    }
    let enough = samples as f64 * 0.75;
    if (widths.len() as f64) < enough {
        return None;
    }
    sort_f64(&mut widths);
    let width = (widths[(widths.len() - 1) / 2] + widths[widths.len() / 2]) / 2.0;
    if width < 1.5 || width > max_width {
        return None;
    }
    let tolerance = math::max(1.5, width * 0.15);
    if (widths.iter().filter(|v| (**v - width).abs() <= tolerance).count() as f64) < enough {
        return None;
    }
    // every angle must have source ink at the centre line and both quarter widths, within one
    // pixel: a thin ring's ideal sample can land on a paper corner beside its ink
    let radius = inner + width / 2.0;
    let supported = |p: Vec2| {
        let (x, y) = (p.x as i32, p.y as i32);
        (-1..=1).any(|dy| {
            (-1..=1).any(|dx| {
                let (qx, qy) = (x + dx, y + dy);
                qx >= 0 && qy >= 0 && qx < s.w as i32 && qy < s.h as i32 && s.comp[qy as usize * s.w + qx as usize] == source
            })
        })
    };
    for i in 0..samples {
        let d = direction(i);
        if !(-1..=1).all(|band| supported(center + d * (radius + band as f64 * width * 0.25))) {
            return None;
        }
    }
    Some(Circle { comp: source, center, radius, width })
}

/// Replaces every circle's own ring fragments with the circle. A fragment goes only when its whole
/// painted band lies inside the circle's band and rides only the circle's component; hatches,
/// leaders and solids leave the band and stay.
pub fn integrate(strokes: &mut Vec<StrokePath>, circles: &[Circle], ink: usize, s: &Sheet) {
    for c in circles {
        // a fitted fragment may ride the ring within the line tolerance, and a grown tip adds its cap
        let band = c.width / 2.0 + line_tol(c.width) + 0.75;
        strokes.retain(|stroke| !owned_by(stroke, c, s, band));
        strokes.push(stroke_of(c, ink));
    }
}

/// Every segment is walked in half-pixel steps, straight ones too: a chord whose ends sit on the
/// ring crosses the hollow centre. The band is tightened by the step, which covers the points in
/// between, and by the stroke's own half width.
fn owned_by(stroke: &StrokePath, c: &Circle, s: &Sheet, band: f64) -> bool {
    const STEP: f64 = 0.5;
    let reach = band - STEP - stroke.width / 2.0;
    if reach < 0.0 {
        return false;
    }
    stroke.segments.iter().all(|seg| {
        let steps = ((hull_length(seg) / STEP).ceil() as i32).max(1);
        (0..=steps).all(|k| {
            let q = seg.eval(k as f64 / steps as f64);
            let id = s.id_at(q);
            ((q - c.center).length() - c.radius).abs() <= reach && (id < 0 || id == c.comp)
        })
    })
}

/// Length of the control polygon: never less than the curve's own.
pub fn hull_length(seg: &Cubic) -> f64 {
    (seg.p1 - seg.p0).length() + (seg.p2 - seg.p1).length() + (seg.p3 - seg.p2).length()
}

/// The usual four-piece cubic circle (largest radial error about 0.00027 of the radius).
fn stroke_of(c: &Circle, ink: usize) -> StrokePath {
    let k = (4.0 / 3.0 * math::tan(PI / 8.0)) * c.radius;
    let (o, r) = (c.center, c.radius);
    let (east, north, west, south) = (o + v2(r, 0.0), o + v2(0.0, r), o - v2(r, 0.0), o - v2(0.0, r));
    StrokePath {
        palette_index: ink,
        width: c.width,
        closed: true,
        dash: None,
        segments: vec![
            Cubic::new(east, east + v2(0.0, k), north + v2(k, 0.0), north),
            Cubic::new(north, north - v2(k, 0.0), west + v2(0.0, k), west),
            Cubic::new(west, west - v2(0.0, k), south - v2(k, 0.0), south),
            Cubic::new(south, south + v2(k, 0.0), east - v2(0.0, k), east),
        ],
    }
}
