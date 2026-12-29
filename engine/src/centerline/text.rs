//! Keeps lettering filled: glyphs stay legible as outlines, not as strokes. A component is
//! protected when it sits in a row of similar components, or when it is compact and not clearly a
//! simple drawn shape.

use super::skeleton::Sheet;
use super::{Comp, LONG_FACTOR, THIN_FACTOR, THIN_SLACK, median};
use crate::math;
use crate::netsort;

/// Text candidates are at most this many median widths across.
pub const TEXT_MAX_FACTOR: f64 = 20.0;
/// A row needs at least this many peers of the same size (Fletcher and Kasturi).
pub const TEXT_PEER_MIN: usize = 4;

/// Thin, long, and later not part of a text row: the component becomes strokes as a whole.
pub fn is_line_like(c: &Comp, median: f64) -> bool {
    c.width <= THIN_FACTOR * median + THIN_SLACK && c.max_dim as f64 >= LONG_FACTOR * median
}

/// Wide components beyond the global text scale may give up their thin parts, once rows of text
/// are protected.
pub fn local_eligible(c: &Comp, median: f64) -> bool {
    !c.text_row && c.max_dim as f64 > TEXT_MAX_FACTOR * median && c.width > THIN_FACTOR * median + THIN_SLACK
}

fn ridge_widths(s: &Sheet, c: &Comp) -> Vec<f64> {
    c.pixels.iter().map(|&i| s.width[i]).filter(|&v| v > 0.0).collect()
}

/// Repeated glyph-sized components stay filled. The component's own ridge median supplies a second
/// scale when hairlines dominate the sheet; compactness keeps long open hatch lines out of that
/// second set, and row context, rather than closure alone, tells glyphs from lone rings.
pub fn mark_rows(comps: &mut [Comp], median_width: f64, s: &Sheet) {
    let candidate = |c: &Comp| {
        let dim = c.max_dim as f64;
        if c.centerline && dim <= TEXT_MAX_FACTOR * median_width {
            return true;
        }
        // similar circles in a row must not lose a valid drawn circle
        if dim > TEXT_MAX_FACTOR * median_width && is_thin_annulus(c, s.w) {
            return false;
        }
        if c.max_dim > 4 * c.box_w().min(c.box_h()) {
            return false;
        }
        let widths = ridge_widths(s, c);
        !widths.is_empty() && dim <= TEXT_MAX_FACTOR * median(&widths)
    };
    let mut cand: Vec<usize> = (0..comps.len()).filter(|&i| candidate(&comps[i])).collect();
    cand.sort_by_key(|&i| comps[i].min_y);
    if cand.len() < TEXT_PEER_MIN + 1 {
        return;
    }
    let max_dim = cand.iter().map(|&i| comps[i].max_dim).max().unwrap_or(0);
    for ci in 0..cand.len() {
        let c = &comps[cand[ci]];
        let lo = cand.partition_point(|&i| comps[i].min_y < c.min_y - max_dim);
        let peers = (lo..cand.len())
            .take_while(|&o| comps[cand[o]].min_y <= c.max_y) // sorted: nothing later can overlap
            .filter(|&o| o != ci && are_peers(c, &comps[cand[o]]))
            .take(TEXT_PEER_MIN)
            .count();
        if peers >= TEXT_PEER_MIN {
            let c = &mut comps[cand[ci]];
            c.text_row = true;
            c.centerline = false;
        }
    }
}

/// Same text row: similar box size, vertically overlapping, horizontally close.
fn are_peers(a: &Comp, b: &Comp) -> bool {
    let (ha, hb, wa, wb) = (a.box_h(), b.box_h(), a.box_w(), b.box_w());
    if ha > 2 * hb || hb > 2 * ha || wa > 2 * wb || wb > 2 * wa || b.max_y < a.min_y || b.min_y > a.max_y {
        return false;
    }
    let gap = if b.min_x > a.max_x {
        b.min_x - a.max_x
    } else if a.min_x > b.max_x {
        a.min_x - b.max_x
    } else {
        return false;
    };
    gap <= 4 * ha.max(hb)
}

/// A component's box in its own principal directions.
#[derive(Clone, Copy)]
struct Shape {
    along: f64,
    across: f64,
    cos: f64,
    sin: f64,
    /// Median ridge width.
    width: f64,
}

/// Extent of the pixels along and across the direction, relative to the box centre.
fn extent(c: &Comp, w: usize, cos: f64, sin: f64) -> [f64; 4] {
    let (cx, cy) = c.center();
    let mut e = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
    for &i in &c.pixels {
        let (x, y) = ((i % w) as f64 - cx, (i / w) as f64 - cy);
        let (u, v) = (x * cos + y * sin, -x * sin + y * cos);
        e = [math::min(e[0], u), math::max(e[1], u), math::min(e[2], v), math::max(e[3], v)];
    }
    e
}

/// Measures a component in its own directions; nothing when it has no ridge to tell its width.
fn shape_of(c: &Comp, s: &Sheet) -> Option<Shape> {
    let widths = ridge_widths(s, c);
    let (cx, cy) = c.center();
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for &i in &c.pixels {
        let (x, y) = ((i % s.w) as f64 - cx, (i / s.w) as f64 - cy);
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    if widths.is_empty() {
        return None;
    }
    let angle = 0.5 * math::atan2(2.0 * xy, xx - yy);
    let (cos, sin) = (math::cos(angle), math::sin(angle));
    let e = extent(c, s.w, cos, sin);
    Some(Shape { along: e[1] - e[0] + 1.0, across: e[3] - e[2] + 1.0, cos, sin, width: median(&widths) })
}

/// Tall thin letters reach this many of their own line widths; the finest drafting script has 14.
const LETTER_FACTOR: f64 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Letter {
    No,
    /// A lone frame, compact as it is.
    Frame,
    /// Compact like a letter, but alone: a small drawn thing, or a mark such as the A of a section.
    Lone,
    Yes,
}

/// Which components are lettering: marks that are compact for their own line width. A drawn circle
/// is none, nor is a lone frame; a straight stroke is left out, since hatching consists of those.
pub fn letters(comps: &[Comp], s: &Sheet) -> Vec<Letter> {
    let mut compact: Vec<(usize, Shape)> = Vec::new();
    for (k, c) in comps.iter().enumerate() {
        let Some(o) = shape_of(c, s) else { continue };
        let (long, short) = (math::max(o.along, o.across), math::min(o.along, o.across));
        // ridges of slanted strokes read thin; the widest spot helps, but a solid is no stroke
        let width = math::max(o.width, math::min(c.width, 2.0 * o.width));
        if long <= LETTER_FACTOR * (width + THIN_SLACK) && long < 5.0 * short && !is_thin_annulus(c, s.w) {
            compact.push((k, o));
        }
    }
    let mut letter = vec![Letter::No; comps.len()];
    for &(k, shape) in &compact {
        let c = &comps[k];
        letter[k] = if has_compact_peer(comps, k, &shape, &compact) {
            Letter::Yes
        } else if counters(c, shape.width, s.w, 2) == 1 && is_frame(c, &shape, s.w) {
            Letter::Frame
        } else {
            Letter::Lone
        };
    }
    letter
}

/// Protects components that would only become strokes in part, using a common row direction
/// through component centres: axis-aligned boxes may overlap in a diagonal word, ink need not.
pub fn mark_oriented_rows(comps: &mut [Comp], median_width: f64, s: &Sheet) {
    let mut cand: Vec<(usize, Shape)> = Vec::new();
    for (k, c) in comps.iter().enumerate() {
        // the component's own width keeps a long hairline from setting the glyph scale
        let Some(o) = shape_of(c, s) else { continue };
        let compact = math::max(o.along, o.across) <= 4.0 * math::min(o.along, o.across);
        if compact && c.max_dim as f64 <= TEXT_MAX_FACTOR * math::max(o.width, c.width) && !is_thin_annulus(c, s.w) {
            cand.push((k, o));
        }
    }
    mark_short_text(comps, &cand, median_width, s.w);
    if cand.len() < TEXT_PEER_MIN + 1 {
        return;
    }
    netsort::sort_by(&mut cand, &mut |a, b| (comps[a.0].min_x + comps[a.0].max_x).cmp(&(comps[b.0].min_x + comps[b.0].max_x)));
    let centres: Vec<f64> = cand.iter().map(|c| comps[c.0].center().0).collect();
    for &(k, _) in &cand {
        if comps[k].centerline || !local_eligible(&comps[k], median_width) {
            continue;
        }
        comps[k].text_row = in_oriented_row(comps, &cand, &centres, k);
    }
}

fn in_oriented_row(comps: &[Comp], cand: &[(usize, Shape)], centres: &[f64], k: usize) -> bool {
    let c = &comps[k];
    let (cx, cy) = c.center();
    let dim = c.max_dim as f64;
    let radius = 4.0 * dim;
    let lo = centres.partition_point(|&x| x < cx - radius);
    let mut near: Vec<(f64, f64, f64)> = Vec::new();
    for j in lo..cand.len() {
        if centres[j] > cx + radius {
            break;
        }
        let o = &comps[cand[j].0];
        if cand[j].0 == k || o.max_dim > 2 * c.max_dim || c.max_dim > 2 * o.max_dim {
            continue;
        }
        let (dx, dy) = (centres[j] - cx, o.center().1 - cy);
        let distance = (dx * dx + dy * dy).sqrt();
        if distance < 0.4 * c.max_dim.max(o.max_dim) as f64 || distance > radius {
            continue;
        }
        // a dense field of symbols is ambiguous: keep the fill rather than lose letters
        if near.len() == 64 {
            return true;
        }
        near.push((dx, dy, o.max_dim as f64));
    }
    near.iter().any(|axis| {
        let len = (axis.0 * axis.0 + axis.1 * axis.1).sqrt();
        let (ux, uy) = (axis.0 / len, axis.1 / len);
        near.iter().filter(|o| (o.0 * uy - o.1 * ux).abs() <= 0.25 * math::min(dim, o.2)).count() >= TEXT_PEER_MIN
    })
}

/// A compact component, within the text scale of its own ridge width, is ambiguous between a short
/// label and a small drawn shape. Only a lone full rectangular frame around exactly one opening is
/// taken for a drawn shape; everything else stays filled.
fn mark_short_text(comps: &mut [Comp], cand: &[(usize, Shape)], median_width: f64, w: usize) {
    let compact: Vec<(usize, Shape)> =
        cand.iter().filter(|(_, s)| math::max(s.along, s.across) <= TEXT_MAX_FACTOR * (s.width + THIN_SLACK)).copied().collect();
    for &(k, shape) in &compact {
        let c = &comps[k];
        if c.centerline || !local_eligible(c, median_width) {
            continue;
        }
        let drawn = counters(c, shape.width, w, 2) == 1 && is_frame(c, &shape, w) && !has_compact_peer(comps, k, &shape, &compact);
        comps[k].text_row = !drawn;
    }
}

/// A rectangle beside similar compact shapes is ambiguous with a row of block 0/O/D glyphs.
fn has_compact_peer(comps: &[Comp], k: usize, s: &Shape, compact: &[(usize, Shape)]) -> bool {
    let c = &comps[k];
    let (cx, cy) = c.center();
    compact.iter().any(|&(j, t)| {
        let o = &comps[j];
        if j == k || o.max_dim > 2 * c.max_dim || c.max_dim > 2 * o.max_dim || t.width > 2.0 * s.width || s.width > 2.0 * t.width {
            return false;
        }
        let (dx, dy) = (o.center().0 - cx, o.center().1 - cy);
        dx * dx + dy * dy <= 16.0 * c.max_dim as f64 * c.max_dim as f64
    })
}

/// Full rectangular outline in the component's own frame: nearly all ink lies in a band of the
/// ridge width along the oriented box, and every side is substantially inked.
fn is_frame(c: &Comp, s: &Shape, w: usize) -> bool {
    let band = s.width + 1.5;
    if s.along < 4.0 * band || s.across < 4.0 * band {
        return false;
    }
    let (cx, cy) = c.center();
    let [min_u, max_u, min_v, max_v] = extent(c, w, s.cos, s.sin);
    // coverage per side along its length, in unit bins
    let bins = |len: f64| vec![false; len.ceil() as usize + 1];
    let (mut top, mut bottom) = (bins(max_u - min_u), bins(max_u - min_u));
    let (mut left, mut right) = (bins(max_v - min_v), bins(max_v - min_v));
    let mut inside = 0;
    for &i in &c.pixels {
        let (x, y) = ((i % w) as f64 - cx, (i / w) as f64 - cy);
        let (u, v) = (x * s.cos + y * s.sin - min_u, -x * s.sin + y * s.cos - min_v);
        let mut any = false;
        for (near, side, at) in [
            (v <= band, &mut top, u),
            (max_v - min_v - v <= band, &mut bottom, u),
            (u <= band, &mut left, v),
            (max_u - min_u - u <= band, &mut right, v),
        ] {
            if near {
                side[at as usize] = true;
                any = true;
            }
        }
        inside += any as usize;
    }
    let full = |a: &[bool]| a.iter().filter(|&&b| b).count() as f64 / a.len() as f64 >= 0.9;
    inside as f64 >= 0.95 * c.pixels.len() as f64 && full(&top) && full(&bottom) && full(&left) && full(&right)
}

/// Enclosed openings, up to `limit`. Four-connected ink uses eight-connected paper, so diagonal
/// pinholes don't count; neither do openings smaller than a stroke-width square.
fn counters(c: &Comp, width: f64, w: usize, limit: usize) -> usize {
    let (bw, bh) = (c.box_w() as usize + 2, c.box_h() as usize + 2);
    let mut seen = vec![false; bw * bh];
    for &q in &c.pixels {
        seen[(q / w - c.min_y as usize + 1) * bw + q % w - c.min_x as usize + 1] = true;
    }
    let mut found = 0;
    let mut stack = Vec::new();
    for start in 0..seen.len() {
        if seen[start] {
            continue;
        }
        let (mut size, mut exterior) = (0, false);
        seen[start] = true;
        stack.push(start);
        while let Some(q) = stack.pop() {
            size += 1;
            let (x, y) = (q % bw, q / bw);
            exterior |= x == 0 || y == 0 || x == bw - 1 || y == bh - 1;
            for yy in y.saturating_sub(1)..=(y + 1).min(bh - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(bw - 1) {
                    if !std::mem::replace(&mut seen[yy * bw + xx], true) {
                        stack.push(yy * bw + xx);
                    }
                }
            }
        }
        if !exterior && size as f64 >= width * width {
            found += 1;
            if found >= limit {
                break;
            }
        }
    }
    found
}

/// Uniform radial ink in a near-square box: a drawn circle, unlike closure alone.
fn is_thin_annulus(c: &Comp, w: usize) -> bool {
    let (bw, bh) = (c.box_w() as f64, c.box_h() as f64);
    if bw.max(bh) > 1.1 * bw.min(bh) {
        return false;
    }
    let (cx, cy) = c.center();
    let (mut lo, mut hi) = (f64::INFINITY, 0.0);
    for &i in &c.pixels {
        let (x, y) = ((i % w) as f64 - cx, (i / w) as f64 - cy);
        let r2 = x * x + y * y;
        lo = math::min(lo, r2);
        hi = math::max(hi, r2);
    }
    let (inner, outer) = (lo.sqrt(), hi.sqrt());
    inner > 0.0 && outer - inner <= 0.25 * (outer + inner) * 0.5
}
