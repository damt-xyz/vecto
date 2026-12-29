//! Thin linework inside components of mixed width. A solid attached to a drawing would veto every
//! line it touches; here single stretches of a chain are admitted instead: thin, long enough, and
//! of near-uniform width. Only the ink the final strokes paint is released; solids, junction cores
//! and anything unexplained stay filled.

use super::skeleton::Sheet;
use super::walk::{Run, Walker};
use super::{Comp, Fitted, LONG_FACTOR, STRAIGHT_MAX_SAG, STRAIGHT_MIN_POINTS, THIN_FACTOR, THIN_SLACK};
use super::{arcs, build_stroke, circles, fit_line, hatch, junctions, line_tol};
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, dist_to_segment_sq, v2};
use crate::math;
use crate::netsort::sort_f64;
use crate::options::Params;
use crate::par::{Cancel, Halt};
use std::collections::HashMap;
use std::f64::consts::PI;

/// The 10th and 90th percentile widths of a uniform run lie within these shares of its median.
pub const UNIFORM_LOW: f64 = 0.6;
pub const UNIFORM_HIGH: f64 = 1.4;

/// The sheet's scale and the lengths derived from it.
pub struct Gauge {
    pub median: f64,
    pub prune_len: usize,
    pub grow_len: usize,
}

impl Gauge {
    /// Widest spot that still counts as thin.
    pub fn thin(&self) -> f64 {
        THIN_FACTOR * self.median + THIN_SLACK
    }
    /// Shortest run worth a stroke, in pixels.
    pub fn min_len(&self) -> usize {
        (LONG_FACTOR * self.median).ceil() as usize
    }
}

pub fn extract(c: &Comp, id: i32, s: &mut Sheet, g: &Gauge, ink: usize, p: &Params, strokes: &mut Vec<StrokePath>, ct: Cancel) -> Result<(), Halt> {
    let (thin, min_len) = (g.thin(), g.min_len());
    let mut walker = Walker::new(id, g.prune_len);
    walker.prune_spurs(s, &c.pixels);
    walker.bridge_gaps(s, &c.pixels);
    let mut chains = walker.trace(s, &c.pixels);
    // lone ridge pixels can be all that is left between two staircase fragments: evidence for the
    // arc pass, never strokes of their own
    chains.extend(c.pixels.iter().filter(|&&q| s.skel[q] && walker.degree(s, q) == 0).map(|&q| Run { pixels: vec![q], closed: false }));
    weld_split_chains(&mut chains, id, s, g);
    let owned = arcs::recover(&chains, id, s, g, ink, strokes, ct)?;
    // read before the loop below grows the chains' tips
    let members = hatch::propose(&chains, &owned, &walker, id, s, g, ink, ct)?;
    let mut emit = Emitter { walker: &walker, s, g, ink, p, strokes };
    for (mut run, _) in chains.into_iter().zip(&owned).filter(|(_, owned)| !**owned) {
        if run.pixels.len() < min_len {
            continue;
        }
        if !run.closed {
            walker.extend(emit.s, &mut run.pixels, g.grow_len);
        }
        let is_thin: Vec<bool> = run.pixels.iter().map(|&q| emit.s.local_width(q) <= thin).collect();
        let closed = run.closed && is_thin.iter().all(|&t| t);
        let mut from = 0;
        for stretch in is_thin.chunk_by(|a, b| a == b) {
            let to = from + stretch.len();
            if stretch[0] && stretch.len() >= min_len {
                emit.run(&run.pixels[from..to], closed, true);
            }
            from = to;
        }
    }
    for m in members {
        if !hatch::duplicates(&m, strokes) {
            strokes.push(m);
        }
    }
    Ok(())
}

struct Emitter<'a> {
    walker: &'a Walker,
    s: &'a Sheet,
    g: &'a Gauge,
    ink: usize,
    p: &'a Params,
    strokes: &'a mut Vec<StrokePath>,
}

impl Emitter<'_> {
    fn run(&mut self, run: &[usize], closed: bool, partition: bool) {
        let min_len = self.g.min_len();
        if run.len() < min_len {
            return;
        }
        let s = self.s;
        let sampled = |q: usize| s.width[q] > 0.0 && self.walker.degree(s, q) == 2;
        let mut samples: Vec<f64> = run.iter().filter(|&&q| sampled(q)).map(|&q| s.width[q]).collect();
        if samples.len() < min_len / 2 {
            return;
        }
        sort_f64(&mut samples);
        let med = samples[samples.len() / 2];
        if med <= 0.0 {
            return;
        }
        if samples[samples.len() / 10] >= UNIFORM_LOW * med && samples[samples.len() * 9 / 10] <= UNIFORM_HIGH * med {
            self.strokes.extend(build_stroke(run, closed, med, self.ink, self.p, s));
            return;
        }
        if !partition {
            return;
        }
        // A real change of weight must not veto the whole outline: split where the (median
        // filtered) width leaves the uniform band. Short transition pieces keep their fill.
        let radius = (self.g.median.ceil() as usize).max(2);
        let bands: Vec<i32> = (0..run.len())
            .map(|i| {
                let mut window: Vec<f64> = run[i.saturating_sub(radius)..=(i + radius).min(run.len() - 1)]
                    .iter()
                    .filter(|&&q| sampled(q))
                    .map(|&q| s.width[q])
                    .collect();
                sort_f64(&mut window);
                let v = if window.is_empty() { med } else { window[window.len() / 2] };
                (v > UNIFORM_HIGH * med) as i32 - (v < UNIFORM_LOW * med) as i32
            })
            .collect();
        let mut from = 0;
        for part in bands.chunk_by(|a, b| a == b) {
            self.run(&run[from..from + part.len()], false, false);
            from += part.len();
        }
    }
}

/// Welds the chain fragments of one straight line across the junction where another stroke ends on
/// it. A stem that ends on a line raises the distance along the line's axis, so the ridge drops the
/// axis for the stem's width and the line traces as facing fragments too short to be admitted. Both
/// facing pieces must be straight, thin, collinear and aligned; a third chain long enough to be a
/// stroke of its own must end transversely beside the gap; and every half step of the gap must be
/// this component's ink with a uniform cross section except where the stem widens it on one side.
/// After every weld the scan starts over, so the first weldable pair of ends wins.
fn weld_split_chains(chains: &mut Vec<Run>, id: i32, s: &Sheet, g: &Gauge) {
    let gap_max = 2.0 * g.median;
    let size = math::max(4.0, gap_max);
    let cell = |q: usize| (((q % s.w) as f64 / size) as i32, ((q / s.w) as f64 / size) as i32);
    let end = |r: &Run, e: usize| if e == 0 { r.pixels[0] } else { r.pixels[r.pixels.len() - 1] };
    'scan: loop {
        let mut grid: HashMap<(i32, i32), Vec<(usize, usize)>> = HashMap::new();
        for (i, r) in chains.iter().enumerate().filter(|(_, r)| !r.closed && r.pixels.len() >= 2) {
            for e in 0..2 {
                grid.entry(cell(end(r, e))).or_default().push((i, e));
            }
        }
        for i in 0..chains.len() {
            if chains[i].closed || chains[i].pixels.len() < 2 {
                continue;
            }
            for e in 0..2 {
                let (cx, cy) = cell(end(&chains[i], e));
                let mut near: Vec<(usize, usize)> = Vec::new();
                for y in cy - 1..=cy + 1 {
                    for x in cx - 1..=cx + 1 {
                        near.extend(grid.get(&(x, y)).into_iter().flatten().filter(|t| t.0 != i));
                    }
                }
                near.sort_unstable();
                for (j, f) in near {
                    if let Some(pixels) = weld_chains(chains, i, e, j, f, id, s, g, gap_max) {
                        chains[i] = Run { pixels, closed: false };
                        chains.remove(j);
                        continue 'scan;
                    }
                }
            }
        }
        return;
    }
}

/// The last few pixels of a chain at one end, in chain order.
fn end_piece<'a>(pixels: &'a [usize], end: usize, g: &Gauge) -> &'a [usize] {
    let count = ((2.0 * g.median).ceil() as usize).min(pixels.len());
    if end == 0 { &pixels[..count] } else { &pixels[pixels.len() - count..] }
}

fn weld_chains(chains: &[Run], i: usize, e: usize, j: usize, f: usize, id: i32, s: &Sheet, g: &Gauge, gap_max: f64) -> Option<Vec<usize>> {
    let (a, b) = (&chains[i].pixels, &chains[j].pixels);
    let ends = |v: &[usize], e: usize| if e == 0 { (v[0], v[v.len() - 1]) } else { (v[v.len() - 1], v[0]) };
    let ((ea, fa), (eb, fb)) = (ends(a, e), ends(b, f));
    let (pa, pb) = (s.center(ea), s.center(eb));
    let gap = (pb - pa).length();
    // a weld that would close a ring leaves the far ends beside each other
    if gap < 0.5 || gap > gap_max || (s.center(fa) - s.center(fb)).length_sq() <= 4.0 {
        return None;
    }
    // both pieces must carry their own straight evidence: a remnant too short to test cannot be
    // told from the ridge of a crossing line
    let (piece_a, piece_b) = (end_piece(a, e, g), end_piece(b, f, g));
    let (fit_a, med_a) = straight_piece(piece_a, s, g)?;
    let (fit_b, med_b) = straight_piece(piece_b, s, g)?;
    let outward = |fit: &Fitted, piece: &[usize], e: usize, tip: Vec2| {
        let inner = if e == 0 { piece[piece.len() - 1] } else { piece[0] };
        if fit.dir.dot(tip - s.center(inner)) < 0.0 { fit.dir * -1.0 } else { fit.dir }
    };
    let (dir_a, dir_b) = (outward(&fit_a, piece_a, e, pa), outward(&fit_b, piece_b, f, pb));
    let chord = (pb - pa) * (1.0 / gap);
    if chord.dot(dir_a) <= 0.0
        || chord.dot(dir_b) >= 0.0
        || dir_a.dot(dir_b) > -math::cos(junctions::MERGE_ANGLE_DEG * PI / 180.0)
        || (pb - fit_a.center).dot(fit_a.normal).abs() > line_tol(med_a)
        || (pa - fit_b.center).dot(fit_b.normal).abs() > line_tol(med_b)
        || !has_stem(chains, (pa + pb) * 0.5, dir_a, i, j, s, g)
        || !ink_supported(pa, pb, chord, math::max(med_a, med_b), id, s)
    {
        return None;
    }
    let mut merged = Vec::with_capacity(a.len() + b.len());
    if e == 1 { merged.extend(a) } else { merged.extend(a.iter().rev()) }
    let bridge = merged.len();
    let mut t = 0.5;
    while t < gap {
        let p = pa + chord * t;
        let q = p.y.floor() as usize * s.w + p.x.floor() as usize;
        if q != ea && q != eb && merged[bridge..].last() != Some(&q) {
            merged.push(q);
        }
        t += 0.5;
    }
    if f == 0 { merged.extend(b) } else { merged.extend(b.iter().rev()) }
    Some(merged)
}

/// Median width of a thin piece, and its line.
fn thin_piece(piece: &[usize], s: &Sheet, g: &Gauge) -> Option<(Fitted, f64, Vec<Vec2>)> {
    if piece.len() < 2 {
        return None;
    }
    let mut widths: Vec<f64> = piece.iter().map(|&q| s.local_width(q)).collect();
    sort_f64(&mut widths);
    let med = widths[widths.len() / 2];
    if med <= 0.0 || med > g.thin() {
        return None;
    }
    let pts: Vec<Vec2> = piece.iter().map(|&q| s.center(q)).collect();
    Some((fit_line(&pts, -1.0)?, med, pts))
}

fn straight_piece(piece: &[usize], s: &Sheet, g: &Gauge) -> Option<(Fitted, f64)> {
    let (line, med, pts) = thin_piece(piece, s, g)?;
    let ok = piece.len() >= STRAIGHT_MIN_POINTS && line.worst(&pts) <= line_tol(med) && line.bow(&pts)? <= STRAIGHT_MAX_SAG;
    ok.then_some((line, med))
}

/// The ending stem: a third chain at least half the admission length with an end beside the gap
/// whose end piece points across the weld. It only vouches that the junction is real, so a
/// one-pixel jog where it lands on the line does not disqualify it.
fn has_stem(chains: &[Run], mid: Vec2, dir: Vec2, i: usize, j: usize, s: &Sheet, g: &Gauge) -> bool {
    let radius = 2.0 * g.median;
    chains.iter().enumerate().any(|(k, r)| {
        k != i
            && k != j
            && !r.closed
            && r.pixels.len() * 2 >= g.min_len()
            && (0..2).any(|end| {
                let q = if end == 0 { r.pixels[0] } else { r.pixels[r.pixels.len() - 1] };
                (s.center(q) - mid).length_sq() <= radius * radius
                    && thin_piece(end_piece(&r.pixels, end, g), s, g).is_some_and(|(line, ..)| line.dir.dot(dir).abs() <= math::cos(PI / 4.0))
            })
    })
}

/// Is the gap this component's ink with a band of the line's own width? Where the stem widens the
/// section, one side keeps the line's half band, for no longer than the stem is wide.
fn ink_supported(pa: Vec2, pb: Vec2, chord: Vec2, med: f64, id: i32, s: &Sheet) -> bool {
    let normal = v2(-chord.y, chord.x);
    let half = 0.3 * med..=0.7 * med;
    let limit = (0.7 * med).ceil() as i32 + 1;
    let run = |q: Vec2, step: Vec2| {
        let mut n = 0;
        while n < limit && s.id_at(q + step * (n + 1) as f64) == id {
            n += 1;
        }
        n
    };
    let mut zone = 0.0;
    let steps = ((pb - pa).length() * 2.0).ceil() as i32;
    for k in 0..=steps {
        let q = pa + (pb - pa) * (k as f64 / steps as f64);
        if s.id_at(q) != id {
            return false;
        }
        let (a, b) = (run(q, normal), run(q, normal * -1.0));
        let width = (a + b + 1) as f64;
        if width >= UNIFORM_LOW * med && width <= UNIFORM_HIGH * med && (a - b).abs() <= 3 {
            zone = 0.0;
            continue;
        }
        zone += 0.5;
        if (!half.contains(&(a as f64)) && !half.contains(&(b as f64))) || zone > 2.0 * med {
            return false;
        }
    }
    true
}

/// Long exact lines inside a fitted chain become strokes of their own, with the width measured
/// along them; short cap pieces stay with their curve, closed rings stay whole.
pub fn separate_primitives(strokes: &mut Vec<StrokePath>, local: &[bool], s: &Sheet) {
    let is_local = |id: i32| id >= 0 && local[id as usize];
    let mut result: Vec<StrokePath> = Vec::with_capacity(strokes.len());
    for stroke in strokes.drain(..) {
        let primitive = |g: &Cubic| g.is_line() && (g.p3 - g.p0).length() >= LONG_FACTOR * stroke.width && is_local(s.id_at(g.eval(0.5)));
        if stroke.closed || stroke.segments.len() < 2 || !stroke.segments.iter().any(primitive) {
            result.push(stroke);
            continue;
        }
        let part = |segments: Vec<Cubic>, width: f64| StrokePath { palette_index: stroke.palette_index, width, closed: false, segments, dash: None };
        for run in stroke.segments.chunk_by(|a, b| !primitive(a) && !primitive(b)) {
            if primitive(&run[0]) {
                result.push(part(run.to_vec(), width_along(&run[0], stroke.width, &is_local, s)));
                continue;
            }
            // tiny straight remnants of a corner or cap are no objects: their ink stays filled
            let tiny = run.iter().all(Cubic::is_line) && run.iter().map(|g| (g.p3 - g.p0).length()).sum::<f64>() < 2.0 * stroke.width;
            if !tiny {
                result.push(part(run.to_vec(), stroke.width));
            }
        }
    }
    *strokes = result;
}

/// A connected outline can change weight at a corner: the median of the nearest ridge widths along
/// this line's interior, or the chain's own width without a uniform measurement.
fn width_along(g: &Cubic, width: f64, is_local: &dyn Fn(i32) -> bool, s: &Sheet) -> f64 {
    let length = (g.p3 - g.p0).length();
    let reach = (line_tol(width) + 1.0).ceil() as i32;
    let mut samples: Vec<f64> = Vec::new();
    let mut d = 2.0 * width;
    while d < length - 2.0 * width {
        let pt = g.p0 + (g.p3 - g.p0) * (d / length);
        let (cx, cy) = (pt.x as i32, pt.y as i32);
        let (mut nearest, mut value) = (f64::INFINITY, 0.0);
        for y in (cy - reach).max(0)..=(cy + reach).min(s.h as i32 - 1) {
            for x in (cx - reach).max(0)..=(cx + reach).min(s.w as i32 - 1) {
                let q = y as usize * s.w + x as usize;
                if s.width[q] > 0.0 && is_local(s.comp[q]) {
                    let dist = pt.dist_sq(s.center(q));
                    if dist < nearest {
                        (nearest, value) = (dist, s.width[q]);
                    }
                }
            }
        }
        if value > 0.0 {
            samples.push(value);
        }
        d += 1.0;
    }
    if (samples.len() as f64) < LONG_FACTOR * width {
        return width;
    }
    sort_f64(&mut samples);
    let med = samples[samples.len() / 2];
    let uniform = samples[samples.len() / 10] >= UNIFORM_LOW * med && samples[samples.len() * 9 / 10] <= UNIFORM_HIGH * med;
    if uniform { med } else { width }
}

/// Relabels to paper what the final strokes paint inside partly released components: the source
/// ink within each stroke's round band, half a pixel wider along the way. At an open curved end the
/// pixels beyond the end's own plane must lie inside the painted cap.
pub fn release_ink(strokes: &[StrokePath], local: &[bool], s: &Sheet, labels: &mut [i32], paper: i32) {
    if !local.contains(&true) {
        return;
    }
    for stroke in strokes {
        let r = stroke.width / 2.0 + 0.5;
        let cap2 = stroke.width * stroke.width / 4.0;
        for seg in &stroke.segments {
            let curved = !seg.is_line();
            let first = curved && !stroke.closed && *seg == stroke.segments[0];
            let last = curved && !stroke.closed && *seg == stroke.segments[stroke.segments.len() - 1];
            let steps = if curved { ((circles::hull_length(seg) * 2.0).ceil() as i32).max(1) } else { 1 };
            let mut a = seg.p0;
            for k in 1..=steps {
                let b = seg.eval(k as f64 / steps as f64);
                let low = |v: f64| (v - r).floor().max(0.0) as usize;
                let high = |v: f64, n: usize| ((v + r).ceil() as i64).min(n as i64 - 1);
                for y in low(math::min(a.y, b.y)) as i64..=high(math::max(a.y, b.y), s.h) {
                    for x in low(math::min(a.x, b.x)) as i64..=high(math::max(a.x, b.x), s.w) {
                        let i = y as usize * s.w + x as usize;
                        if labels[i] == paper || s.comp[i] < 0 || !local[s.comp[i] as usize] {
                            continue;
                        }
                        let q = s.center(i);
                        if (first && (q - seg.p0).dot(seg.p1 - seg.p0) < 0.0 && q.dist_sq(seg.p0) > cap2)
                            || (last && (q - seg.p3).dot(seg.p3 - seg.p2) > 0.0 && q.dist_sq(seg.p3) > cap2)
                        {
                            continue;
                        }
                        if dist_to_segment_sq(q, a, b) <= r * r {
                            labels[i] = paper;
                        }
                    }
                }
                a = b;
            }
        }
    }
}
