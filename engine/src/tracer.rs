//! The pipeline: palette, label map, small-region absorption, planar boundary graph, per-chain
//! corner detection, smoothing and Bezier fitting, document assembly. Every stage is
//! deterministic for a given input and options.

use crate::bezier;
use crate::centerline::{self, ruler};
use crate::boundary::{self, ChainUse, Graph};
use crate::chain;
use crate::color::Lab;
use crate::corner;
use crate::document::{Diagnostics, Document, PaletteEntry, RegionPath, Trace};
use crate::fades;
use crate::geometry::{Cubic, Vec2, v2};
use crate::gradient::Gradient;
use crate::hairline;
use crate::image::{Image, Rgba};
use crate::junction;
use crate::math;
use crate::memory::{self, Running};
use crate::noise;
use crate::options::{Detail, Options, PaletteMode, Params, Style};
use crate::palette::{self, Palette};
use crate::par::{self, Cancel, Halt};
use crate::preprocess;
use crate::scan;
use crate::regions::{self, Regions};
use crate::segmentation::{self, OPAQUE};
use crate::smalltext::{self, TextPatch};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

/// The stages, in order.
pub const STAGES: [&str; 6] = ["palette", "segmentation", "centerline", "boundaries", "curves", "emit"];

/// What a picture without much detail needs at least, per pixel.
const PIXEL_BYTES: usize = 20;

/// Called with the name of the stage that starts and the share of the work done.
pub type Progress<'a> = &'a (dyn Fn(&str, f64) + Sync);

pub fn trace(image: &Image, options: &Options, ct: Cancel, progress: Option<Progress>) -> Result<Trace, Halt> {
    let total = Instant::now();
    let _running = Running::new()?;
    memory::need(image.pixels.len() * PIXEL_BYTES / 4)?;
    let report = |stage: &str, done: f64| {
        if let Some(f) = progress {
            f(stage, done);
        }
    };
    let mut p = resolve(options, image);
    let mut drawn = None;
    let source: Cow<Image> = match p.style {
        Style::LineArt => {
            // what can be measured in the grey picture is drawn from there; the rest goes on
            Cow::Owned(scan::to_ink_paper(&drawn.insert(ruler::measure(image, ct)?).rest))
        }
        _ if p.median_prefilter => Cow::Owned(preprocess::median3x3(image, ct)?),
        _ => Cow::Borrowed(image),
    };
    let source = &*source;
    let (w, h) = (source.width, source.height);

    report("palette", 0.0);
    let clock = Instant::now();
    // smooth fades: from here on the picture has one flat colour in their place, and the gradients
    // themselves are painted onto the finished regions at the end
    let wanted = options.gradients && options.palette_mode == PaletteMode::Auto && !p.exact_palette;
    let fades = if wanted && matches!(p.style, Style::Blended | Style::Crisp) { fades::find(source, ct)? } else { None };
    let img = fades.as_ref().map_or(source, |f| &f.flat);
    let edges = palette::edge_mask(img, ct)?;
    let stand_ins: Vec<Lab> = fades.iter().flat_map(|f| &f.list).map(|f| Lab::of(f.target)).collect();
    let Palette { centers: colors, to_solid } = match &fades {
        Some(f) => palette::build(&f.without_fades(), &edges, &p, &stand_ins, ct)?,
        None => palette::build(img, &edges, &p, &[], ct)?,
    };
    let mut centers: Vec<Lab> = colors.iter().map(|c| c.lab).collect();
    let palette_ms = clock.elapsed().as_millis() as u64;

    report("segmentation", 0.25);
    let clock = Instant::now();
    let mut labels = segmentation::label(img, &centers, ct)?;
    let flat_colors = centers.len();
    if let Some(f) = &fades {
        centers.extend(&stand_ins);
        f.claim(&mut labels, &centers, flat_colors as i32);
    }
    if !p.exact_palette {
        // after the gradients have their pixels, often most of the picture
        segmentation::settle_close(img, &mut labels, &centers[..flat_colors], ct)?;
    }
    // Texture guard: on continuous-tone inputs (photos, textured art, old scans) the thin
    // in-between colour bands are real shading, not fringes, and a high interior noise share is
    // texture, not JPEG ringing, so both treatments are skipped there.
    let pre_share = noise::interior_noise_share(img, &labels, ct)?;
    p.textured = pre_share >= noise::TEXTURED_SHARE;
    // a photo with a few smooth patches stays a photo: gradients there would be patchwork
    if p.textured && fades.as_ref().is_some_and(|f| f.share() < 0.5) {
        return trace(image, &Options { gradients: false, ..options.clone() }, ct, progress);
    }
    let mut ramp_lines = false;
    if !p.exact_palette && !p.textured {
        let before = (pre_share < noise::NOISY_SHARE).then(|| labels.clone());
        segmentation::relabel_fringe(img, &edges, &mut labels, &centers, ct)?;
        if let Some(before) = before {
            ramp_lines = keep_ramp_lines(&mut labels, &before, &centers);
        }
    }
    let mut line_colors = Vec::new();
    if !p.textured && p.style != Style::LineArt {
        let measure = if pre_share < noise::NOISY_SHARE { &hairline::CLEAN } else { &hairline::NOISY };
        line_colors = hairline::keep(img, &edges, measure, &mut labels, &centers, ct)?;
    }
    let lines = line_colors.iter().any(Option::is_some);
    let opaque = labels.iter().filter(|&&l| l >= 0).count() as i32;
    let speck_cap = (opaque / 4).max(1);
    let min_area = p.min_region_area.min(speck_cap);
    if let Some(f) = &fades {
        f.absorb_near(source, &mut labels, &centers, flat_colors as i32, p.merge_threshold, ct)?;
    }
    // in a photo neighbouring shades are alike by nature: specks joining their likes would grow
    // into webs instead of disappearing
    let like = (!p.textured).then_some(&centers[..]);
    regions::absorb_small(&mut labels, w, h, min_area, like, ct)?;
    // a solid colour is drawn as it is; a gradient keeps its stand-in colour while the flattened
    // picture is traced
    let entry = |color: Rgba, gradient: Option<Arc<Gradient>>| PaletteEntry { color, pixel_count: 0, solid: gradient.is_none(), gradient };
    let mut fixed: Vec<Option<PaletteEntry>> = colors.iter().map(|c| c.solid.map(|s| entry(s, None))).collect();
    for (e, color) in fixed.iter_mut().zip(line_colors) {
        if e.is_none() {
            *e = color.map(|c| entry(c, None));
        }
    }
    if let Some(f) = &fades {
        fixed.extend(f.list.iter().map(|f| Some(entry(f.target, Some(f.gradient.clone())))));
    }
    let edges = if fades.is_some() { palette::edge_mask(source, ct)? } else { edges };
    let canvas = Canvas { img: source, edges };
    let mut palette = compact_palette(&canvas, &mut labels, &fixed, ct)?;
    if !p.exact_palette {
        palette = merge_similar_displays(&canvas, &mut labels, palette, to_solid, min_area, p.textured, ct)?;
    }
    p.noise_share = noise::interior_noise_share(img, &labels, ct)?;
    // The share alone also fires on downscaled text, blurred shadows and dithered gradients; only
    // JPEG ringing fills the 8x8 blocks around edges, so that confirms it
    if !p.textured && p.noise_share >= noise::NOISY_SHARE && noise::edge_block_roughness(img, &labels, ct)? >= noise::JPEG_EDGE_BLOCK_SHARE {
        p.noisy = true;
        p.smooth_iterations = 32;
        p.smooth_clamp = 1.5;
        // JPEG ringing leaves 6-13 px blobs along edges: clean them up like low detail does
        let noisy_min = p.min_region_area.max(noise::NOISY_MIN_REGION_AREA).min(speck_cap);
        if noisy_min > min_area {
            let colors: Vec<Lab> = palette.iter().map(|e| Lab::of(e.color)).collect();
            regions::absorb_small(&mut labels, w, h, noisy_min, Some(&colors), ct)?;
            palette = recount(&canvas, &mut labels, &palette, ct)?;
            p.min_region_area = noisy_min;
        }
    }
    // small text falls apart on the pixel lattice: lift it out here, trace it on a finer one below
    let mut text = Vec::new();
    if options.curve_fitting && p.style == Style::Blended && !p.textured {
        let max_colors = if options.palette_mode == PaletteMode::Auto { p.max_colors } else { 0 };
        text = smalltext::extract(img, &mut labels, &mut palette, max_colors, ct)?;
    }
    report("centerline", 0.4);
    // thin line-work becomes strokes; their pixels relabel to paper first, so the partition still
    // tiles the canvas exactly
    let mut strokes = Vec::new();
    if let Some(d) = &drawn {
        strokes = centerline::extract(&mut labels, &palette, &p, d.map.as_deref(), w, h, ct)?;
        let black = |e: &PaletteEntry| e.color.r < 128;
        let ink = palette.iter().position(black).unwrap_or_else(|| {
            palette.push(entry(Rgba::opaque(0, 0, 0), None));
            palette.len() - 1
        });
        strokes.extend(ruler::strokes(&d.strokes, ink));
    }
    let seg = regions::components(&labels, w, h, ct)?;
    let segment_ms = clock.elapsed().as_millis() as u64;

    report("boundaries", 0.45);
    let clock = Instant::now();
    let mut graph = boundary::trace(&seg.id, w, h, seg.count(), ct)?;
    let boundary_ms = clock.elapsed().as_millis() as u64;

    report("curves", 0.6);
    let clock = Instant::now();
    let color_of = |region: i32| (region >= 0).then(|| palette[seg.palette[region as usize] as usize].color);
    // kept ramp lines are 1-2 px wide and low-contrast: sub-pixel refinement can't hold their
    // staircase, so let the smoothing move them further
    if ramp_lines {
        p.smooth_clamp = math::max(p.smooth_clamp, RAMP_SMOOTH_CLAMP);
    }
    // the outlines of a drawing's ink are read from the grey picture
    let img = drawn.as_ref().map_or(img, |d| &d.rest);
    if p.curve_fitting {
        let refined = par::map(graph.chains.len(), ct, |c| refine(&graph.chains[c], img, &color_of, &p, !p.textured && (lines || !p.noisy)))?;
        let (mut corners, mut tolerance) = (Vec::with_capacity(refined.len()), Vec::with_capacity(refined.len()));
        for (c, o) in graph.chains.iter_mut().zip(refined) {
            c.points = o.points;
            corners.push(o.corners);
            tolerance.push(o.tolerance_sq);
        }
        // hard pixel edges meet on pixel corners
        if p.subpixel_max_shift > HARD_EDGE_SHIFT || p.exclude_edge_samples {
            junction::relocate(&mut graph.chains, &mut corners, w, h, p.noisy, ct)?;
        }
        let curves = par::map(graph.chains.len(), ct, |c| bezier::fit_chain(&graph.chains[c].points, graph.chains[c].closed, &corners[c], tolerance[c]))?;
        for (c, curve) in graph.chains.iter_mut().zip(curves) {
            c.curve = curve;
            c.points = Vec::new();
        }
    } else {
        for c in &mut graph.chains {
            c.curve = chain::simplify(&c.points, p.polygon_epsilon).windows(2).map(|s| Cubic::line(s[0], s[1])).collect();
        }
    }
    memory::need(text.iter().map(|t| t.labels.len()).sum::<usize>() * LETTER_BYTES)?;
    let letters = par::map(text.len(), ct, |t| trace_text(&text[t], &p, ct))?.into_iter().collect::<Result<Vec<_>, _>>()?;
    let fit_ms = clock.elapsed().as_millis() as u64;

    report("emit", 0.9);
    let mut order: Vec<usize> = (0..seg.count()).collect();
    order.sort_by_key(|&r| Reverse(seg.area[r]));
    let mut regions: Vec<RegionPath> = order
        .iter()
        .map(|&r| RegionPath {
            palette_index: seg.palette[r] as usize,
            area: seg.area[r],
            loops: graph.region_loops[r].iter().map(|l| build_loop(l, &graph)).collect(),
        })
        .collect();
    if !text.is_empty() {
        set_text(&text, &letters, &seg, &order, &mut regions, &mut labels, w);
        palette = drop_unused(&mut labels, palette, &mut regions);
    }
    if let Some(f) = &fades {
        for e in &mut palette {
            if let Some(g) = &e.gradient {
                e.color = f.list.iter().find(|f| Arc::ptr_eq(&f.gradient, g)).expect("the gradient's own fade").mean;
            }
        }
    }
    let diagnostics = Diagnostics {
        text_rows: text.len(),
        gradient_count: palette.iter().filter(|e| e.gradient.is_some()).count(),
        chain_count: graph.chains.len() + letters.iter().map(|l| l.graph.chains.len()).sum::<usize>(),
        node_count: regions.iter().flat_map(|r| &r.loops).map(Vec::len).sum(),
        params: p,
        palette_ms,
        segment_ms,
        boundary_ms,
        fit_ms,
        total_ms: total.elapsed().as_millis() as u64,
    };
    Ok(Trace { document: Document { width: w, height: h, palette, regions, strokes }, labels, diagnostics })
}

/// What may be off by half a pixel in a large shape is half the width of a thin line. Not for hard
/// pixels: there the curve would follow their steps.
const THIN_TOLERANCE: f64 = 0.4;

/// A chain ready for its curves.
struct Outline {
    points: Vec<Vec2>,
    corners: Vec<i32>,
    tolerance_sq: f64,
}

/// Corners, smoothing and sub-pixel refinement for one chain: its points and which are corners. With
/// `thin`, lines about a pixel wide are measured by their ink.
fn refine(c: &boundary::Chain, img: &Image, color_of: &(dyn Fn(i32) -> Option<Rgba> + Sync), p: &Params, thin: bool) -> Outline {
    let (left, right) = (color_of(c.left), color_of(c.right));
    let is_thin = std::cell::Cell::new(false);
    let process = |pins: &[i32]| -> Vec<Vec2> {
        let mut pts = c.points.clone();
        chain::smooth(&mut pts, c.closed, pins, p.smooth_iterations, p.smooth_lambda, p.smooth_clamp);
        is_thin.set(chain::subpixel_refine(&mut pts, c.closed, pins, img, left, right, p.subpixel_max_shift, thin));
        // light second pass: per-point refinement estimates jitter; smoothing them (clamped to the
        // refined positions) costs under 0.25 px but many fewer nodes
        chain::smooth(&mut pts, c.closed, pins, 3, 0.5, 0.25);
        pts
    };
    // structural corners: optimal polygon of the lattice chain, then a per-vertex turn test on its
    // own two edges
    let mut poly = corner::optimal_polygon(&c.points, c.closed).expect("a lattice staircase always has a polygon");
    let mut corners = corner::corners(&c.points, c.closed, &mut poly, p.corner_threshold_deg);
    if thin {
        corner::square_ends(&c.points, c.closed, &mut corners);
    }
    let mut pts = process(&corners);
    if !corners.is_empty() {
        // corner validation: re-measure on the refined geometry, where the staircase's spikes are
        // gone. False corners (small circles!) would pin lattice dents and block the arc fit.
        let kept: Vec<i32> =
            corners.iter().copied().filter(|&v| corner::validate(&pts, c.closed, &corners, v, p.corner_keep_deg, img, left, right)).collect();
        if kept.len() != corners.len() {
            corners = kept;
            pts = process(&corners);
        }
        if p.noisy {
            chain::straighten_runs(&mut pts, c.closed, &corners);
        }
        // pinned lattice corners tilt their adjacent lines by up to about 0.5 px; move each to the
        // intersection of its refined flank lines instead
        chain::relocate_corners(&mut pts, c.closed, &corners, p.corner_relocate_max_shift, p.angle_snap_deg);
    }
    let tolerance_sq = p.fit_tolerance_sq * if is_thin.get() && p.exclude_edge_samples { THIN_TOLERANCE * THIN_TOLERANCE } else { 1.0 };
    Outline { points: pts, corners, tolerance_sq }
}

/// What tracing the letters takes, per pixel of their fine lattice.
const LETTER_BYTES: usize = 3;

/// A text patch's regions and curves on its own fine lattice.
struct Letters {
    /// Its pixel map is empty.
    seg: Regions,
    /// The region around all letters.
    outer: usize,
    graph: Graph,
}

/// The curve stages on a text patch's own lattice; tolerances are in its finer pixels.
fn trace_text(patch: &TextPatch, p: &Params, ct: Cancel) -> Result<Letters, Halt> {
    let seg = regions::components(&patch.labels, patch.width, patch.height, ct)?;
    let mut graph = boundary::trace(&seg.id, patch.width, patch.height, seg.count(), ct)?;
    let tol = smalltext::FIT_TOLERANCE_SHARE * smalltext::SCALE as f64;
    let fine = Params {
        curve_fitting: true,
        smooth_iterations: 8,
        smooth_clamp: 0.6,
        subpixel_max_shift: 0.75,
        fit_tolerance_sq: p.fit_tolerance_sq * tol * tol,
        noisy: false,
        ..p.clone()
    };
    let color_of = |region: i32| {
        (region >= 0).then(|| if seg.palette[region as usize] == 1 { Rgba::opaque(255, 255, 255) } else { Rgba::opaque(0, 0, 0) })
    };
    let letter = |c: &boundary::Chain| {
        let o = refine(c, &patch.coverage, &color_of, &fine, false);
        bezier::fit_chain(&o.points, c.closed, &o.corners, o.tolerance_sq)
    };
    let curves: Vec<_> = graph.chains.iter().map(|c| ct.check().map(|_| letter(c))).collect::<Result<_, _>>()?;
    for (c, curve) in graph.chains.iter_mut().zip(curves) {
        c.curve = curve;
        c.points = Vec::new();
    }
    let outer = seg.id[0] as usize;
    Ok(Letters { seg: Regions { id: Vec::new(), ..seg }, outer, graph })
}

/// Puts the traced letters into the document. A patch's outermost region is the background the
/// text sits on, so its inner loops (the letter outlines) become holes of the enclosing region and
/// every other region (letters, and the background inside an "o") is added as its own path. Both
/// sides share the same curves, exactly like chains of the main graph.
fn set_text(text: &[TextPatch], letters: &[Letters], seg: &Regions, order: &[usize], regions: &mut Vec<RegionPath>, labels: &mut [i32], w: usize) {
    const K: usize = smalltext::SCALE;
    let at: HashMap<usize, usize> = order.iter().enumerate().map(|(i, &r)| (r, i)).collect();
    for (patch, l) in text.iter().zip(letters) {
        let map = |v: Vec2| v2(patch.x as f64 + v.x / K as f64, patch.y as f64 + v.y / K as f64);
        let host = at[&(seg.id[patch.anchor] as usize)];
        let mut inked = 0;
        for r in 0..l.seg.count() {
            let chains = &l.graph.chains;
            let loops = l.graph.region_loops[r].iter().filter(|ring| ring.iter().all(|u| chains[u.chain].left >= 0 && chains[u.chain].right >= 0)).map(
                |ring| build_loop(ring, &l.graph).into_iter().map(|c| Cubic::new(map(c.p0), map(c.p1), map(c.p2), map(c.p3))).collect(),
            );
            if r == l.outer {
                regions[host].loops.extend(loops);
                continue;
            }
            let area = (l.seg.area[r] as f64 / (K * K) as f64).round_ties_even() as i32;
            inked += area;
            let ink = l.seg.palette[r] == 1;
            let loops = loops.collect();
            regions.push(RegionPath { palette_index: if ink { patch.ink_label } else { patch.back_label } as usize, area, loops });
        }
        regions[host].area -= inked;

        // the segmentation view shows the image's own pixels: ink where it covers at least half
        for y in 0..patch.height / K {
            for x in 0..patch.width / K {
                let ink: i32 = (0..K * K).map(|k| patch.labels[(y * K + k / K) * patch.width + x * K + k % K]).sum();
                if 2 * ink >= (K * K) as i32 {
                    labels[(patch.y as usize + y) * w + patch.x as usize + x] = patch.ink_label;
                }
            }
        }
    }
    regions.sort_by_key(|r| Reverse(r.area)); // stable: ties keep their order
}

/// Recounts the palette after the text stage and drops colours no region uses any more.
fn drop_unused(labels: &mut [i32], palette: Vec<PaletteEntry>, regions: &mut [RegionPath]) -> Vec<PaletteEntry> {
    let mut count = vec![0i32; palette.len()];
    for &l in labels.iter().filter(|&&l| l >= 0) {
        count[l as usize] += 1;
    }
    let mut used = vec![false; palette.len()];
    for r in regions.iter() {
        used[r.palette_index] = true;
    }
    let mut map = vec![0usize; palette.len()];
    let mut kept = Vec::new();
    for (c, mut entry) in palette.into_iter().enumerate() {
        map[c] = kept.len();
        if used[c] || count[c] > 0 {
            entry.pixel_count = count[c];
            kept.push(entry);
        }
    }
    for l in labels.iter_mut().filter(|l| **l >= 0) {
        *l = map[*l as usize] as i32;
    }
    for r in regions {
        r.palette_index = map[r.palette_index];
    }
    kept
}

fn build_loop(ring: &[ChainUse], graph: &Graph) -> Vec<Cubic> {
    let mut segs = Vec::new();
    for u in ring {
        let curve = &graph.chains[u.chain].curve;
        if u.forward {
            segs.extend_from_slice(curve);
        } else {
            segs.extend(curve.iter().rev().map(Cubic::reversed));
        }
    }
    segs
}

/// Oklab; palette neighbours this close form a low-contrast ramp.
const RAMP_STEP: f64 = 0.1;
/// px
const RAMP_SMOOTH_CLAMP: f64 = 1.0;

/// Undoes fringe moves inside a low-contrast ramp: on small greyscale line art a colour with near
/// neighbours on both sides (white, light line, mid grey) is a thin line of its own, not
/// anti-aliasing, and relabelling it to a neighbour erases the line. Clean inputs only. Returns
/// whether any line was kept.
fn keep_ramp_lines(labels: &mut [i32], before: &[i32], centers: &[Lab]) -> bool {
    let close = |a: usize, b: usize| centers[a].dist_sq(&centers[b]) as f64 <= RAMP_STEP * RAMP_STEP;
    let near: Vec<usize> = (0..centers.len()).map(|a| (0..centers.len()).filter(|&b| a != b && close(a, b)).count()).collect();
    let mut kept = false;
    for (l, &from) in labels.iter_mut().zip(before) {
        if *l != from && near[from as usize] >= 2 && close(from as usize, *l as usize) {
            *l = from;
            kept = true;
        }
    }
    kept
}

/// Oklab distance under which two display colours are one.
const DISPLAY_MERGE_THRESHOLD: f64 = 0.05;

/// JPEG ringing can split one source colour into two palette entries whose display colours are
/// near-identical (#020202 and #040404): the ringing cluster sits farther than the merge threshold
/// from black, so grouping keeps it, and the display average moves both back to the source colour.
/// Such entries are united here (smaller into larger, anything into a solid colour), leftover
/// specks absorbed and the palette recomputed. Two solid colours stay apart.
fn merge_similar_displays(canvas: &Canvas, labels: &mut [i32], palette: Vec<PaletteEntry>, to_solid: f64, min_area: i32, textured: bool, ct: Cancel) -> Result<Vec<PaletteEntry>, Halt> {
    let n = palette.len();
    if n < 2 {
        return Ok(palette);
    }
    let lab: Vec<Lab> = palette.iter().map(|e| Lab::of(e.color)).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    let mut size: Vec<i64> = palette.iter().map(|e| e.pixel_count as i64).collect();
    fn root(parent: &[usize], mut x: usize) -> usize {
        while parent[x] != x {
            x = parent[x];
        }
        x
    }
    let mut merged = false;
    let mut apart = vec![false; n];
    for i in 0..n {
        for j in i + 1..n {
            let reach = DISPLAY_MERGE_THRESHOLD * if palette[i].solid != palette[j].solid { to_solid } else { 1.0 };
            if lab[i].dist_sq(&lab[j]) as f64 > reach * reach
                || palette[i].gradient.is_some()
                || palette[j].gradient.is_some()
            {
                continue;
            }
            let (ri, rj) = (root(&parent, i), root(&parent, j));
            if ri == rj {
                continue;
            }
            // a set's root is its solid colour, so no chain of near neighbours unites two of them
            if palette[ri].solid && palette[rj].solid {
                apart[ri] = true;
                apart[rj] = true;
                continue;
            }
            let (big, small) = if (palette[ri].solid, size[ri]) >= (palette[rj].solid, size[rj]) { (ri, rj) } else { (rj, ri) };
            parent[small] = big;
            size[big] += size[small];
            merged = true;
        }
    }
    let (w, h) = (canvas.img.width, canvas.img.height);
    let any_apart = apart.contains(&true);
    if !merged && !any_apart {
        return Ok(palette);
    }
    for l in labels.iter_mut().filter(|l| **l >= 0) {
        *l = root(&parent, *l as usize) as i32;
    }
    if any_apart {
        absorb_solid_specks(labels, &apart, w, h, ct)?;
    }
    regions::absorb_small(labels, w, h, min_area, (!textured).then_some(&lab[..]), ct)?;
    recount(canvas, labels, &palette, ct)
}

/// Anti-aliasing pixels along other edges can land on a solid colour that has a near neighbour
/// (pale blue beside an ink outline on white) and would show as specks of it. Small components of
/// such colours go to the neighbour they share the longest border with.
fn absorb_solid_specks(labels: &mut [i32], kept: &[bool], w: usize, h: usize, ct: Cancel) -> Result<(), Halt> {
    ct.check()?;
    let seg = regions::components(labels, w, h, ct)?;
    let speck: Vec<bool> = (0..seg.count()).map(|r| seg.area[r] < noise::NOISY_MIN_REGION_AREA && kept[seg.palette[r] as usize]).collect();
    let mut border: HashMap<(usize, i32), i32> = HashMap::new();
    for i in 0..labels.len() {
        let r = seg.id[i];
        if r < 0 || !speck[r as usize] {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let beside = [(x > 0).then(|| i - 1), (x < w - 1).then(|| i + 1), (y > 0).then(|| i - w), (y < h - 1).then(|| i + w)];
        for j in beside.into_iter().flatten() {
            if seg.id[j] != r && labels[j] >= 0 {
                *border.entry((r as usize, labels[j])).or_insert(0) += 1;
            }
        }
    }
    // longest border wins, ties to the lower label, so the result is order-free
    let mut best = vec![(0, -1); seg.count()];
    for ((r, l), len) in border {
        let b = &mut best[r];
        if len > b.0 || (len == b.0 && l < b.1) {
            *b = (len, l);
        }
    }
    for (l, &r) in labels.iter_mut().zip(&seg.id) {
        if r >= 0 && speck[r as usize] && best[r as usize].1 >= 0 {
            *l = best[r as usize].1;
        }
    }
    Ok(())
}

/// The picture display colours are measured on, and where its edges are.
struct Canvas<'a> {
    img: &'a Image,
    edges: Vec<bool>,
}

/// Compacts an existing palette; solid colours and gradients keep their colour.
fn recount(canvas: &Canvas, labels: &mut [i32], palette: &[PaletteEntry], ct: Cancel) -> Result<Vec<PaletteEntry>, Halt> {
    let fixed: Vec<_> = palette.iter().map(|e| (e.solid || e.gradient.is_some()).then(|| e.clone())).collect();
    compact_palette(canvas, labels, &fixed, ct)
}

/// Drops empty palette entries and computes display colours. They average only flat (non-edge)
/// pixels when a cluster has enough of them, so anti-aliasing can't tint the fill: a pure white
/// area stays #ffffff.
fn compact_palette(canvas: &Canvas, labels: &mut [i32], fixed: &[Option<PaletteEntry>], ct: Cancel) -> Result<Vec<PaletteEntry>, Halt> {
    #[derive(Clone, Copy, Default)]
    struct Sum {
        rgb: [i64; 3],
        n: i32,
    }
    impl Sum {
        fn add(&mut self, o: &Sum) {
            for c in 0..3 {
                self.rgb[c] += o.rgb[c];
            }
            self.n += o.n;
        }
    }
    let (w, h) = (canvas.img.width, canvas.img.height);
    let src = &*labels;
    // per label: all its pixels, and the flat ones
    let rows = par::map(h, ct, |y| {
        let mut sums = vec![[Sum::default(); 2]; fixed.len()];
        for i in (y * w..(y + 1) * w).filter(|&i| src[i] >= 0) {
            let p = &canvas.img.pixels[i * 4..i * 4 + 3];
            let one = Sum { rgb: [p[0] as i64, p[1] as i64, p[2] as i64], n: 1 };
            let s = &mut sums[src[i] as usize];
            s[0].add(&one);
            if !canvas.edges[i] {
                s[1].add(&one);
            }
        }
        sums
    })?;
    let mut all = vec![Sum::default(); fixed.len()];
    let mut flat = all.clone();
    for (l, s) in rows.iter().flat_map(|r| r.iter().enumerate()) {
        all[l].add(&s[0]);
        flat[l].add(&s[1]);
    }
    let mut map = vec![-1i32; fixed.len()];
    let mut entries = Vec::new();
    for (c, fixed) in fixed.iter().enumerate() {
        if all[c].n == 0 {
            continue;
        }
        map[c] = entries.len() as i32;
        entries.push(match fixed {
            Some(e) => PaletteEntry { pixel_count: all[c].n, ..e.clone() },
            None => {
                let s = if flat[c].n >= (all[c].n / 50).max(1) { flat[c] } else { all[c] };
                let mean = s.rgb.map(|v| (v / s.n as i64) as u8);
                PaletteEntry { color: Rgba::opaque(mean[0], mean[1], mean[2]), pixel_count: all[c].n, gradient: None, solid: false }
            }
        });
    }
    for l in labels.iter_mut().filter(|l| **l >= 0) {
        *l = map[*l as usize];
    }
    Ok(entries)
}

/// With no more colours than this a picture has hard edges, unless they turn out to be soft.
const FEW_COLORS: usize = 64;

/// Most colours a picture may have to be taken as it is, colour by colour. With more, some of them
/// are soft edges or noise.
const EXACT_COLORS: i32 = 16;

/// px; see `subpixel_max_shift` in [`resolve`].
const HARD_EDGE_SHIFT: f64 = 0.35;

fn resolve(o: &Options, img: &Image) -> Params {
    // Auto never selects line art: it is a deliberate mode for scans, and a census of colours is
    // meaningless on a noisy scan
    let unique = if o.style == Style::LineArt { 0 } else { count_unique_opaque(img, 1025) };
    let soft = (o.style == Style::Crisp || (o.style == Style::Auto && unique <= FEW_COLORS)) && has_soft_edges(img);
    let style = match o.style {
        Style::Auto if unique <= FEW_COLORS && !soft => Style::Crisp,
        Style::Auto => Style::Blended,
        s => s,
    };
    let cap = (if o.palette_mode == PaletteMode::FixedCount { o.color_count } else { o.max_colors }).clamp(1, 64);
    // line art traces a two-colour raster, so its palette is exact by construction
    let exact = style == Style::LineArt || (style == Style::Crisp && !soft && unique as i32 <= cap.min(EXACT_COLORS));
    let min_area = match style {
        Style::Photo => (24, 12, 6),
        Style::Crisp => (10, 5, 2),
        // thin strokes are the point of the mode: only true specks may be eaten
        Style::LineArt => (6, 3, 2),
        _ => (14, 6, 3),
    };
    let by_detail = |v: (f64, f64, f64)| match o.detail {
        Detail::Low => v.0,
        Detail::Medium => v.1,
        Detail::High => v.2,
    };
    Params {
        style,
        exact_palette: exact,
        exclude_edge_samples: soft || matches!(style, Style::Blended | Style::Photo),
        max_colors: cap,
        merge_clusters: o.palette_mode == PaletteMode::Auto && !exact,
        merge_threshold: if style == Style::Photo { 0.03 } else { 0.055 },
        min_region_area: by_detail((min_area.0 as f64, min_area.1 as f64, min_area.2 as f64)) as i32,
        median_prefilter: style == Style::Photo,
        smooth_iterations: 8,
        smooth_lambda: 0.55,
        smooth_clamp: 0.6,
        corner_threshold_deg: 45.0,
        corner_keep_deg: 55.0,
        // hard pixel edges, or clean ones with few shades: refinement should only confirm the crack
        // position there, not chase anti-aliasing that isn't there
        subpixel_max_shift: if soft || style == Style::Crisp { HARD_EDGE_SHIFT } else { 0.75 },
        corner_relocate_max_shift: 1.5,
        angle_snap_deg: 1.0,
        // strokes are measured in whole pixels of ink, not by soft edges: no use in being stricter there
        fit_tolerance_sq: by_detail(if style == Style::LineArt { (1.0, 0.25, 0.09) } else { (1.0, 0.16, 0.05) }),
        polygon_epsilon: if o.polygon_epsilon >= 0.0 { o.polygon_epsilon } else { by_detail((1.6, 0.8, 0.4)) },
        curve_fitting: o.curve_fitting,
        seed: o.seed,
        noisy: false,
        textured: false,
        noise_share: 0.0,
    }
}

/// Does the picture have anti-aliased edges? Its shades there are mixtures of the two colours on
/// either side, so they lie exactly on the line between them, and there are several per pair of
/// colours. The in-between tones of pixel art are chosen by hand and miss that line.
fn has_soft_edges(img: &Image) -> bool {
    /// Largest distance (levels) of a mixture from the line: rounding.
    const OFF_LINE: f32 = 1.5;
    /// Smallest step (levels) between the two colours that can show several mixtures.
    const MIN_STEP: i32 = 24;
    const MIN_SHADES: usize = 3;
    let (w, h) = (img.width as i32, img.height as i32);
    let at = |x: i32, y: i32| {
        let p = &img.pixels[(y * w + x) as usize * 4..];
        [p[0] as i32, p[1] as i32, p[2] as i32, p[3] as i32]
    };
    let is_mixture = |c: [i32; 4], a: [i32; 4], b: [i32; 4]| {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        if u.iter().all(|v| v.abs() < MIN_STEP) || c == a || c == b || [a, b, c].iter().any(|p| p[3] < 255) {
            return false;
        }
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let dot = |p: [i32; 3], q: [i32; 3]| (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]) as f32;
        let t = dot(v, u) / dot(u, u);
        t > 0.02 && t < 0.98 && (0..3).all(|k| (v[k] as f32 - t * u[k] as f32).abs() <= OFF_LINE)
    };
    let mut shades: HashMap<([i32; 4], [i32; 4]), HashSet<[i32; 4]>> = HashMap::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let c = at(x, y);
            if c == at(x - 1, y) && c == at(x, y - 1) {
                continue; // inside a flat area
            }
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                let (a, b) = (at(x - dx, y - dy), at(x + dx, y + dy));
                if is_mixture(c, a, b) {
                    let found = shades.entry((a.min(b), a.max(b))).or_default();
                    found.insert(c);
                    if found.len() >= MIN_SHADES {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn count_unique_opaque(img: &Image, cap: usize) -> usize {
    let mut set = HashSet::new();
    let mut last = u32::MAX;
    for p in img.pixels.chunks_exact(4) {
        if p[3] < OPAQUE {
            continue;
        }
        let k = palette::key(p, 0);
        if k != last {
            last = k;
            set.insert(k);
            if set.len() >= cap {
                break;
            }
        }
    }
    set.len()
}
