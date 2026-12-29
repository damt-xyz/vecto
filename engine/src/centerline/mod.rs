//! Line art: thin line-work becomes single stroked paths instead of the two-sided filled ribbons
//! the region pipeline would produce.
//!
//! Exact distance transform, medial-axis ridge, chain tracing that splits at junctions, spur
//! pruning, per-chain width, then the corner and curve stages boundary chains get. A component
//! becomes strokes when it is line-like: thin, long, and not part of a row of similar components
//! (text stays filled, which keeps it legible). Everything else keeps its fill, and the pixels
//! strokes paint are relabelled to paper, so the planar partition still tiles the canvas.
//!
//! The chains are then regularised into CAD primitives: straight runs become exact two-point
//! lines, circular strokes exact arcs; pieces a crossing or a scan gap split off one straight
//! stroke are welded, line ends land on exact intersections, and measured angles return to the
//! round values the draughtsman meant.

mod arcs;
mod circles;
pub mod dashes;
mod hatch;
mod junctions;
mod local;
pub mod ruler;
mod sides;
mod skeleton;
#[cfg(test)]
mod tests;
mod text;
mod walk;

use crate::bezier;
use crate::chain;
use crate::corner;
use crate::document::{PaletteEntry, StrokePath};
use crate::geometry::{Cubic, Vec2, v2};
use crate::image::Rgba;
use crate::math::{self, wrap};
use crate::netsort::sort_f64;
use crate::options::Params;
use crate::par::{Cancel, Halt};
use crate::regions;
use ruler::Spot;
use skeleton::Sheet;
use text::Letter;
use std::f64::consts::PI;
use walk::{Run, Walker};

/// A component is thin when its widest stroke is at most this many median widths.
const THIN_FACTOR: f64 = 2.0;
/// Parity slack on the thin test: even-width strokes have no centre pixel, so their largest
/// distance reads one half below the true half-width.
const THIN_SLACK: f64 = 0.75;
/// A component is long when its box side reaches this many median widths.
const LONG_FACTOR: f64 = 8.0;

/// One 4-connected ink component.
pub struct Comp {
    /// Ascending pixel indices.
    pixels: Vec<usize>,
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
    max_dim: i32,
    /// Width at the widest spot.
    width: f64,
    text_row: bool,
    centerline: bool,
}

impl Comp {
    fn box_w(&self) -> i32 {
        self.max_x - self.min_x + 1
    }
    fn box_h(&self) -> i32 {
        self.max_y - self.min_y + 1
    }
    fn center(&self) -> (f64, f64) {
        ((self.min_x + self.max_x) as f64 * 0.5, (self.min_y + self.max_y) as f64 * 0.5)
    }
}

/// Replaces the line-like ink with strokes and relabels their pixels to paper in place. Returns
/// the strokes in scan order.
///
/// `drawn` tells about the strokes that were found before: small ink beside them belongs to the
/// drawing, elsewhere it is lettering, and arrowheads stay filled.
pub fn extract(labels: &mut [i32], palette: &[PaletteEntry], p: &Params, drawn: Option<&[Spot]>, w: usize, h: usize, ct: Cancel) -> Result<Vec<StrokePath>, Halt> {
    let lum = |c: Rgba| 0.299 * c.r as f64 + 0.587 * c.g as f64 + 0.114 * c.b as f64;
    let (mut ink, mut paper) = (0, 0);
    for c in 1..palette.len() {
        if lum(palette[c].color) < lum(palette[ink].color) {
            ink = c;
        }
        if lum(palette[c].color) > lum(palette[paper].color) {
            paper = c;
        }
    }
    let mask: Vec<i32> = labels.iter().map(|&l| if l == ink as i32 { 0 } else { -1 }).collect();
    let Some((mut sheet, comps, median_width)) = analyse(&mask, drawn, w, h, ct)? else { return Ok(Vec::new()) };

    // components of mixed width (a solid attached to thin linework) give up only the ink their
    // thin parts actually stroke; they are also the only ones whose circles need a separate look
    let solid = |c: &Comp| drawn.is_some_and(|d| c.pixels.iter().any(|&i| d[i] == Spot::Solid));
    let local: Vec<bool> = comps.iter().map(|c| !c.centerline && text::local_eligible(c, median_width) && !solid(c)).collect();
    let circles = circles::propose(&sheet, &local, ct)?;

    let prune_len = ((2.0 * median_width).ceil() as usize).max(2);
    let grow_len = (median_width.ceil() as usize).max(4);
    let mut strokes: Vec<StrokePath> = Vec::new();
    for (id, c) in comps.iter().enumerate().filter(|(_, c)| c.centerline) {
        ct.check()?;
        let mut walker = Walker::new(id as i32, prune_len);
        walker.prune_spurs(&mut sheet, &c.pixels);
        // bridging closes the staircase gaps before widths are read
        walker.bridge_gaps(&mut sheet, &c.pixels);
        // the ends grow into the ink the ridge dropped before the crumbs are judged: that needs
        // the true tips
        let mut runs = walker.trace(&sheet, &c.pixels);
        runs.retain(|r| r.pixels.len() >= 2);
        for r in runs.iter_mut().filter(|r| !r.closed) {
            walker.extend(&sheet, &mut r.pixels, grow_len);
        }
        let before = strokes.len();
        for (run, width) in drop_cap_crumbs(runs, &walker, &sheet, median_width) {
            if width > 0.0 {
                strokes.extend(build_stroke(&run.pixels, run.closed, width, ink, p, &sheet));
            }
        }
        // only components that produced strokes give up their fill
        if strokes.len() > before {
            for &i in &c.pixels {
                labels[i] = paper as i32;
            }
        }
    }
    for (id, c) in comps.iter().enumerate().filter(|&(id, _)| local[id]) {
        ct.check()?;
        let gauge = local::Gauge { median: median_width, prune_len, grow_len };
        local::extract(c, id as i32, &mut sheet, &gauge, ink, p, &mut strokes, ct)?;
    }
    // accepted circles replace the ring fragments; later passes skip closed strokes, so a circle
    // keeps its measured geometry
    circles::integrate(&mut strokes, &circles, ink, &sheet);
    junctions::weld_collinear(&mut strokes);
    local::separate_primitives(&mut strokes, &local, &sheet);
    junctions::rationalize_angles(&mut strokes);
    junctions::snap_ends(&mut strokes);
    junctions::repair(&mut strokes, &circles, &local, &sheet);
    local::release_ink(&strokes, &local, &sheet, labels, paper as i32);
    Ok(strokes)
}

/// The connected pieces of ink, what kind each one is, and the usual width of a line; nothing on an
/// empty sheet.
type Analysis = Option<(Sheet, Vec<Comp>, f64)>;

fn analyse(mask: &[i32], drawn: Option<&[Spot]>, w: usize, h: usize, ct: Cancel) -> Result<Analysis, Halt> {
    let seg = regions::components(mask, w, h, ct)?;
    if seg.count() == 0 {
        return Ok(None);
    }
    let mut comps: Vec<Comp> = seg
        .area
        .iter()
        .map(|&n| Comp {
            pixels: Vec::with_capacity(n as usize),
            min_x: w as i32,
            min_y: h as i32,
            max_x: 0,
            max_y: 0,
            max_dim: 0,
            width: 0.0,
            text_row: false,
            centerline: false,
        })
        .collect();
    for (i, &id) in seg.id.iter().enumerate() {
        if id >= 0 {
            let c = &mut comps[id as usize];
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            c.pixels.push(i);
            (c.min_x, c.max_x) = (c.min_x.min(x), c.max_x.max(x));
            (c.min_y, c.max_y) = (c.min_y.min(y), c.max_y.max(y));
        }
    }
    let sheet = Sheet::new(seg.id, w, h);
    ct.check()?;
    let widths: Vec<f64> = (0..w * h).filter(|&i| sheet.skel[i]).map(|i| sheet.width[i]).collect();
    if widths.is_empty() {
        return Ok(None);
    }
    let median_width = median(&widths);

    for c in &mut comps {
        let deepest = c.pixels.iter().map(|&i| sheet.dt[i]).max().unwrap_or(0);
        c.width = 2.0 * (deepest as f64).sqrt() - 1.0;
        c.max_dim = c.box_w().max(c.box_h());
        let big = c.max_dim as f64 > text::TEXT_MAX_FACTOR * median_width;
        let has = |what: Spot| drawn.is_some_and(|d| c.pixels.iter().any(|&i| d[i] == what));
        c.centerline = text::is_line_like(c, median_width) && (big || drawn.is_none() || has(Spot::Beside)) && !has(Spot::Solid);
    }
    text::mark_rows(&mut comps, median_width, &sheet);
    text::mark_oriented_rows(&mut comps, median_width, &sheet);
    Ok(Some((sheet, comps, median_width)))
}

/// Lettering in a two-colour picture, with the pixels right beside it.
pub struct Lettering {
    /// Pixels of letters.
    pub sure: Vec<bool>,
    /// Number of the lone mark a pixel belongs to, or -1.
    pub lone: Vec<i32>,
    pub lone_count: usize,
    /// Pixels of small lone frames.
    pub frames: Vec<usize>,
}

pub fn lettering(ink: &[i32], w: usize, h: usize, ct: Cancel) -> Result<Lettering, Halt> {
    let mut l = Lettering { sure: vec![false; w * h], lone: vec![-1; w * h], lone_count: 0, frames: Vec::new() };
    let Some((sheet, comps, _)) = analyse(ink, None, w, h, ct)? else { return Ok(l) };
    for (c, letter) in comps.iter().zip(text::letters(&comps, &sheet)) {
        if letter == Letter::Frame {
            l.frames.extend(&c.pixels);
        }
        for around in c.pixels.iter().map(|&i| sheet.around(i)) {
            match letter {
                Letter::No | Letter::Frame => break,
                Letter::Yes => around.into_iter().for_each(|i| l.sure[i] = true),
                Letter::Lone => around.into_iter().for_each(|i| l.lone[i] = l.lone_count as i32),
            }
        }
        l.lone_count += (letter == Letter::Lone) as usize;
    }
    Ok(l)
}

pub fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    sort_f64(&mut v);
    if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 }
}

/// Measures every chain's stroke width and drops the crumbs a stroke's flat cap leaves beside the
/// true tip: short open chains whose every pixel sits inside the round cap of a longer chain's tip.
/// That cap already paints the ink. The width is the median over the chain's middle pixels
/// (junction ends and grown tips carry no sample of their own), or 0 without any sample.
fn drop_cap_crumbs(runs: Vec<Run>, walker: &Walker, s: &Sheet, median_width: f64) -> Vec<(Run, f64)> {
    let mut measured: Vec<(Run, f64)> = runs
        .into_iter()
        .map(|r| {
            let sampled = || r.pixels.iter().copied().filter(|&q| s.width[q] > 0.0);
            let mut samples: Vec<f64> = sampled().filter(|&q| walker.degree(s, q) == 2).map(|q| s.width[q]).collect();
            if samples.len() < 2 {
                samples = sampled().map(|q| s.width[q]).collect();
            }
            let width = if samples.is_empty() { 0.0 } else { median(&samples) };
            (r, width)
        })
        .collect();
    // a cap fragment spans about one stroke width; anything longer is a real short stroke
    let longest = (median_width.ceil() as usize).max(3);
    // the fitted tip sits within half a pixel of the grown one, and so do the crumb's pixels
    const SLACK: f64 = 1.0;
    let mut i = 0;
    while i < measured.len() {
        let (run, _) = &measured[i];
        let covered = !run.closed
            && run.pixels.len() <= longest
            && measured.iter().enumerate().any(|(j, (cover, width))| {
                let r = width / 2.0 + SLACK;
                i != j
                    && cover.pixels.len() > run.pixels.len()
                    && [cover.pixels[0], cover.pixels[cover.pixels.len() - 1]]
                        .into_iter()
                        .any(|cap| run.pixels.iter().all(|&q| s.center(q).dist_sq(s.center(cap)) <= r * r))
            });
        if covered {
            measured.remove(i);
        } else {
            i += 1;
        }
    }
    measured
}

/// Pixel centres to a fitted curve. A pixel with a twin row shifts half a pixel toward it, so the
/// centre line of an even-width stroke runs between its two rows.
fn build_stroke(pixels: &[usize], closed: bool, width: f64, ink: usize, p: &Params, s: &Sheet) -> Option<StrokePath> {
    let mut pts: Vec<Vec2> = pixels
        .iter()
        .map(|&i| {
            let c = s.center(i);
            let toward = |a: usize, b: usize| 0.5 * (b as i64 - a as i64).signum() as f64;
            s.twin(i).map_or(c, |t| v2(c.x + toward(i % s.w, t % s.w), c.y + toward(i / s.w, t / s.w)))
        })
        .collect();
    if closed {
        pts.push(pts[0]);
    }
    // Boundary chains are lattice staircases, so the optimal polygon always exists. Centre lines
    // are not: half-pixel shifts and bridges can wobble a chain end so that no straight run
    // reaches it. The simple fitter takes over there.
    let poly = if p.curve_fitting { corner::optimal_polygon(&pts, closed) } else { None };
    let segments = match poly {
        Some(mut poly) => {
            let corners = corner::corners(&pts, closed, &mut poly, p.corner_threshold_deg);
            chain::smooth(&mut pts, closed, &corners, 2, 0.5, 0.35);
            fit_primitives(pts, closed, &corners, width, p)
        }
        None => {
            let simple = chain::simplify(&pts, math::max(0.05, p.polygon_epsilon * STROKE_FIT_FACTOR));
            simple.windows(2).map(|s| Cubic::line(s[0], s[1])).collect()
        }
    };
    (!segments.is_empty()).then_some(StrokePath { palette_index: ink, width, closed, segments, dash: None })
}

/// Centre lines fit far tighter than boundaries: a boundary's wiggle costs nothing, but a stroke is
/// painted with its width, and one allowed to wander paints outside the ink.
const STROKE_FIT_FACTOR: f64 = 0.16;
/// Primitive tolerance as a share of the stroke width: a centre line that drifts less than half its
/// width still paints the same ink, so the simplest primitive within that wins.
const FIT_WIDTH_FACTOR: f64 = 0.5;
/// Limits on it (px): a floor for 1-px strokes, a cap so wide ones cannot drift a full half-width.
const FIT_TOL_MIN: f64 = 0.25;
const FIT_TOL_MAX: f64 = 1.5;
/// Directions this close to a multiple of 45 degrees snap exactly.
const ANGLE_SNAP_DEG: f64 = 1.5;
/// Largest bow (quadratic residual trend, px) of a straight run; above it the run is an arc.
const STRAIGHT_MAX_SAG: f64 = 0.3;
/// Fewest interior points a run needs before it can be claimed straight.
const STRAIGHT_MIN_POINTS: usize = 4;

/// How far a centre line may stray from a primitive.
fn line_tol(width: f64) -> f64 {
    (FIT_WIDTH_FACTOR * width).clamp(FIT_TOL_MIN, FIT_TOL_MAX)
}

/// The corner-split chain as clean primitives. Corners move to the intersection of their flank
/// lines; each run between corners becomes one exact line when a line explains it, and otherwise
/// goes to the curve fitter, which gives round strokes exact arcs and whole circles.
fn fit_primitives(mut pts: Vec<Vec2>, closed: bool, corners: &[i32], width: f64, p: &Params) -> Vec<Cubic> {
    let tol = line_tol(width);
    // a corner pushed off the thin ink would paint outside the scan
    chain::relocate_corners(&mut pts, closed, corners, math::min(p.corner_relocate_max_shift, tol), ANGLE_SNAP_DEG);
    let tol_sq = math::max(math::max(0.01, p.fit_tolerance_sq * STROKE_FIT_FACTOR), tol * tol);
    let n = (if closed { pts.len() - 1 } else { pts.len() }) as i32;
    let mut pins = corners.to_vec();
    if !closed {
        pins.extend([0, n - 1]);
    }
    pins.sort_unstable();
    pins.dedup();
    // no corner, or a ring with one: a single hypothesis for the whole chain
    if pins.len() < 2 {
        return bezier::fit_stroke(&pts, closed, tol_sq);
    }
    let at = |i: i32| pts[(if closed { wrap(i, n) } else { i }) as usize];
    let mut segs = Vec::new();
    for k in 0..if closed { pins.len() } else { pins.len() - 1 } {
        let a = pins[k];
        let b = if k + 1 < pins.len() { pins[k + 1] } else { pins[0] + n };
        let run: Vec<Vec2> = (a..=b).map(at).collect();
        if b - a < 2 {
            segs.push(Cubic::line(run[0], run[run.len() - 1]));
        } else if let Some((from, to)) = straight_line(&run, tol) {
            segs.push(Cubic::line(from, to));
        } else {
            segs.extend(bezier::fit_stroke(&run, false, tol_sq));
        }
    }
    segs
}

/// Total-least-squares line and how well points follow it.
struct Fitted {
    center: Vec2,
    dir: Vec2,
    normal: Vec2,
}

fn fit_line(pts: &[Vec2], snap_deg: f64) -> Option<Fitted> {
    let n = pts.len() as f64;
    let (mut mx, mut my) = (0.0, 0.0);
    for p in pts {
        mx += p.x;
        my += p.y;
    }
    mx /= n;
    my /= n;
    let (cxx, cxy, cyy) = chain::covariance(pts.iter().copied(), mx, my);
    if cxx + cyy < 1e-12 {
        return None;
    }
    let mut theta = 0.5 * math::atan2(2.0 * cxy, cxx - cyy);
    let deg = theta * (180.0 / PI);
    let snapped = (deg / 45.0).round_ties_even() * 45.0;
    if (deg - snapped).abs() <= snap_deg {
        theta = snapped * (PI / 180.0);
    }
    let dir = v2(math::cos(theta), math::sin(theta));
    Some(Fitted { center: v2(mx, my), dir, normal: v2(-dir.y, dir.x) })
}

impl Fitted {
    /// Largest distance of a point from the line.
    fn worst(&self, pts: &[Vec2]) -> f64 {
        pts.iter().fold(0.0, |w, &p| math::max(w, (p - self.center).dot(self.normal).abs()))
    }

    /// The residuals' quadratic trend along the line, a curve's signature: its sagitta, or `None`
    /// when it cannot be told.
    fn bow(&self, pts: &[Vec2]) -> Option<f64> {
        let (mut s0, mut s1) = (f64::MAX, f64::MIN);
        for &p in pts {
            let s = (p - self.center).dot(self.dir);
            s0 = math::min(s0, s);
            s1 = math::max(s1, s);
        }
        let (half, mid) = ((s1 - s0) / 2.0, (s0 + s1) / 2.0);
        if half < 1e-9 {
            return None;
        }
        // fit r = alpha*u^2 + beta*u + gamma with u in [-1, 1]
        let (mut su0, mut su1, mut su2, mut su3, mut su4) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut sr0, mut sr1, mut sr2) = (0.0, 0.0, 0.0);
        for &p in pts {
            let q = p - self.center;
            let u = (q.dot(self.dir) - mid) / half;
            let r = q.dot(self.normal);
            let u2 = u * u;
            su0 += 1.0;
            su1 += u;
            su2 += u2;
            su3 += u2 * u;
            su4 += u2 * u2;
            sr0 += r;
            sr1 += r * u;
            sr2 += r * u2;
        }
        let det = su4 * (su2 * su0 - su1 * su1) - su3 * (su3 * su0 - su1 * su2) + su2 * (su3 * su1 - su2 * su2);
        if det.abs() < 1e-12 {
            return None;
        }
        Some(((sr2 * (su2 * su0 - su1 * su1) - su3 * (sr1 * su0 - su1 * sr0) + su2 * (sr1 * su1 - su2 * sr0)) / det).abs())
    }
}

/// The exact line for one run between corners, or `None` when it is not straight. The two vertices
/// beside each corner are left out of the fit (cap geometry); the ends are the corners projected
/// onto the line, so a snapped line is exactly axis-aligned.
fn straight_line(run: &[Vec2], tol: f64) -> Option<(Vec2, Vec2)> {
    let inner = &run[1..run.len() - 1];
    if inner.len() < STRAIGHT_MIN_POINTS {
        return None;
    }
    let core = if inner.len() >= 6 { &inner[1..inner.len() - 1] } else { inner };
    let line = fit_line(core, ANGLE_SNAP_DEG)?;
    if line.worst(core) > tol || line.bow(inner)? > STRAIGHT_MAX_SAG {
        return None;
    }
    let project = |p: Vec2| line.center + line.dir * (p - line.center).dot(line.dir);
    Some((project(run[0]), project(run[run.len() - 1])))
}

/// The angle in (-180, 180] degrees, in radians.
fn delta(angle: f64) -> f64 {
    math::atan2(math::sin(angle), math::cos(angle))
}

fn unit(angle: f64) -> Vec2 {
    v2(math::cos(angle), math::sin(angle))
}
