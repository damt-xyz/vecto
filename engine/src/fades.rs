//! Smooth colour fades would come out as bands: k-means splits them into a few palette colours and
//! the border between two bands is a ragged line that follows pixel noise. This stage finds the
//! areas a linear or radial gradient explains ([`find`]) and flattens them: the gradient is
//! subtracted and one flat colour put in its place, also under the anti-aliased rim of the shapes
//! on top. Everything downstream then sees an ordinary flat background, and the tracer paints the
//! gradient onto the finished region. Pictures without such an area return `None`.

use crate::color::Lab;
use crate::geometry::v2;
use crate::gradient::{Gradient, Stop};
use crate::image::{Image, Rgba};
use crate::math;
use crate::netsort::sort_f64;
use crate::palette;
use crate::par::{self, Cancel, Halt};
use crate::regions;
use crate::segmentation::OPAQUE;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// One gradient of the picture and the flat colour that stands in for it while tracing.
pub struct Fade {
    pub gradient: Arc<Gradient>,
    /// Replaces the gradient in the flattened picture; chosen to stand out from what lies on it.
    pub target: Rgba,
    /// Average colour of the area, for uses that need one colour (swatches, DXF layers).
    pub mean: Rgba,
}

pub struct Fades {
    pub list: Vec<Fade>,
    /// Per pixel: fade index + 1 where the gradient itself shows, 0 elsewhere.
    owner: Vec<u8>,
    /// Per pixel: fade index + 1 in the rim around an area, 0 elsewhere.
    rim: Vec<u8>,
    /// Pixels of flat shapes that lie on a gradient without an edge all round.
    shapes: Vec<bool>,
    /// The picture with every gradient replaced by its flat [`Fade::target`].
    pub flat: Image,
}

/// Largest second difference between neighbouring cell means (per channel): more is an edge.
const MAX_BEND: f32 = 4.0;
/// Largest value range inside a smooth cell, and step between two cells.
const MAX_CELL_RANGE: i32 = 20;
const MAX_CELL_STEP: f32 = 16.0;
/// Smallest smooth area worth a gradient, in cells; at least a thousandth of the picture.
const MIN_CELLS: usize = 48;
/// Smallest smooth area that can be a further part of a gradient (a letter of a word).
const MIN_PART: usize = 12;
/// Cells of an area that take part in measuring it.
const MAX_CELLS: usize = 12_000;
/// Smallest change (levels, largest channel) of an area that starts a search.
const MIN_RANGE: i32 = 10;
/// Oklab change a gradient must span: less than the palette merge distance never showed bands.
const MIN_CHANGE: f64 = 0.055;
/// Fit quality on the area's cells, in levels: median and 90th percentile of the error.
const MAX_MEDIAN_ERROR: f64 = 1.8;
const MAX_TAIL_ERROR: f64 = 5.5;
/// Largest share of the area that may show one and the same colour.
const MAX_PLATEAU: f64 = 0.55;
const MAX_STOPS: usize = 8;
/// Share of a smooth area the gradient must explain once flat shapes are taken out of it.
const MAIN_SHARE: f64 = 0.6;
const STOP_TOLERANCE: f64 = 1.2;
/// Error up to which a pixel inside a smooth area belongs to its gradient (soft shadows stay in).
const SOFT_ERROR: f64 = 16.0;
/// Error up to which a pixel outside the smooth cells is taken to show the gradient.
const TIGHT_ERROR: f64 = 8.0;
/// Between an area and the shapes on it the gradient goes on under soft shadows and JPEG ringing:
/// up to this error, this far, and as long as the (3x3 averaged) error changes no faster than this
/// per pixel; a faint shape has an edge, a shadow has none.
const MAX_CREEP_ERROR: f32 = 44.0;
const MAX_CREEP: i32 = 14;
const MAX_CREEP_STEP: f64 = 6.0;
/// Error an owned pixel may keep in the flattened picture, in 8x8 blocks with an edge in them.
/// That is where JPEG noise lives on flat colour, and how it is recognised later on; a compressed
/// fade has some everywhere, which would pass for the texture of a photo.
const KEPT_ERROR: f64 = 8.0;
/// Oklab distance to the shapes on a gradient at which its average colour is a good stand-in.
const GOOD_CLEARANCE: f64 = 0.2;
/// The same to colours elsewhere in the picture: enough not to be merged with them.
const OUTSIDE_CLEARANCE: f64 = 0.08;
/// Error from which a rim pixel is a shape's and not noise, when choosing the stand-in.
const SHAPE_ERROR: f64 = 30.0;
/// Rim of partly covered pixels around a gradient area, px.
const RIM: i32 = 4;
const RIM_SEARCH: usize = 3;
/// The rim reaches this much further where the gradient shows through within two pixels, up to this
/// error: between small letters, where JPEG colour bleeding keeps pixels from matching.
const WIDE_RIM: i32 = 18;
const SEEN_THROUGH: usize = 2;
const SEEN_THROUGH_ERROR: f64 = 14.0;

type Rgb = [f64; 3];

#[inline]
fn largest(v: Rgb) -> f64 {
    v[0].abs().max(v[1].abs()).max(v[2].abs())
}

#[inline]
fn pixel(px: &[u8], i: usize) -> Rgb {
    [px[i * 4] as f64, px[i * 4 + 1] as f64, px[i * 4 + 2] as f64]
}

#[inline]
fn sub(a: Rgb, b: Rgb) -> Rgb {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn rgb(c: Rgba) -> Rgb {
    [c.r as f64, c.g as f64, c.b as f64]
}

fn level(v: f64) -> u8 {
    v.round_ties_even().clamp(0.0, 255.0) as u8
}

/// How far the pixel is from the gradient, in levels of the worst channel.
#[inline]
fn error(px: &[u8], i: usize, gradient: &Gradient, w: usize) -> f64 {
    largest(sub(pixel(px, i), gradient.color_at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)))
}

impl Fades {
    /// Share of the picture's pixels that show a gradient.
    pub fn share(&self) -> f64 {
        self.owner.iter().filter(|&&o| o != 0).count() as f64 / self.owner.len() as f64
    }

    /// The flattened picture with the gradient areas transparent, so they don't cost palette
    /// colours; also the pixels of their rim that show nothing but the stand-in colour.
    pub fn without_fades(&self) -> Image {
        const SAME: f32 = 0.04;
        let targets: Vec<Lab> = self.list.iter().map(|f| Lab::of(f.target)).collect();
        let mut img = self.flat.clone();
        for ((p, &o), &r) in img.pixels.chunks_exact_mut(4).zip(&self.owner).zip(&self.rim) {
            if o != 0 || (r != 0 && Lab::from_rgb(p[0], p[1], p[2]).dist_sq(&targets[r as usize - 1]) < SAME * SAME) {
                p[3] = 0;
            }
        }
        img
    }

    /// Gives the gradient areas their labels (`first` + fade index); in the rim the nearer colour wins.
    pub fn claim(&self, labels: &mut [i32], centers: &[Lab], first: i32) {
        let px = &self.flat.pixels;
        for i in 0..labels.len() {
            if self.owner[i] != 0 {
                labels[i] = first + self.owner[i] as i32 - 1;
            } else if labels[i] < 0 && px[i * 4 + 3] >= OPAQUE {
                // the picture has no colour of its own beside its gradients
                let lab = Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
                labels[i] = first + palette::nearest(&lab, &centers[first as usize..]).0 as i32;
            } else if self.rim[i] != 0 && labels[i] >= 0 {
                let lab = Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
                let own = first + self.rim[i] as i32 - 1;
                if lab.dist_sq(&centers[own as usize]) < lab.dist_sq(&centers[labels[i] as usize]) {
                    labels[i] = own;
                }
            }
        }
    }

    /// Regions beside a gradient whose own colour is as close to it as two palette colours may be
    /// before they merge (`merge_distance`, Oklab) join it, specks from further away: JPEG colour
    /// bleeding, mostly. So does every region inside a gradient's area that shows just its colours,
    /// as the hole of a letter does whose neighbours are all letter. Known flat shapes stay.
    pub fn absorb_near(&self, source: &Image, labels: &mut [i32], centers: &[Lab], first: i32, merge_distance: f64, ct: Cancel) -> Result<(), Halt> {
        let extents = self.extents(source, ct)?;
        // once a hole is found, the ringing along its edge touches the gradient too
        if self.absorb_pass(source, labels, centers, first, merge_distance, &extents, ct)? {
            self.absorb_pass(source, labels, centers, first, merge_distance, &extents, ct)?;
        }
        Ok(())
    }

    /// Returns whether a hole joined.
    fn absorb_pass(&self, source: &Image, labels: &mut [i32], centers: &[Lab], first: i32, merge_distance: f64, extents: &[Extent], ct: Cancel) -> Result<bool, Halt> {
        const SPECK: i32 = 100;
        const SPECK_REACH: f64 = 1.8;
        const CRUMB: i32 = 30;
        const CRUMB_REACH: f64 = 2.6;
        const MAX_ERROR: f64 = 24.0;
        /// Largest such hole, as a share of the gradient's area.
        const HOLE_SHARE: i64 = 20;
        /// What the gradient may be worse than a region's own colour, levels.
        const NEARER: f64 = 2.0;
        /// A region whose colour is this far (Oklab) from the gradient at its first pixel is not worth
        /// measuring.
        const HOPELESS: f32 = 0.2;
        /// Edges ring in a JPEG, and a small hole is all edge. Ringing goes both ways: the average
        /// colour of such a hole still fits, though its pixels are off by this many times more.
        const RINGING: f64 = 2.5;
        /// Fewest pixels away from the edge to tell.
        const INNER: i32 = 6;
        let (w, h) = (source.width, source.height);
        let px = &source.pixels;
        let seg = regions::components(labels, w, h, ct)?;
        #[derive(Clone, Default)]
        struct Part {
            border: i32,
            /// Border with a gradient, and that gradient's label.
            beside: i32,
            next: i32,
            seen: bool,
            candidate: bool,
            error: f64,
            /// The same to the colour it has now.
            label_error: f64,
            shape: i32,
            own: Rgb,
            fade: Rgb,
            /// Pixels away from its edge, which carry nothing of the neighbours' colours, and their
            /// colour, minus the gradient's, and error.
            inner: i32,
            inner_off: Rgb,
            inner_error: f64,
        }
        let mut parts = vec![Part::default(); seg.count()];
        let colors: Vec<Rgb> = centers.iter().map(|c| crate::segmentation::lab_to_rgb(c).map(|v| v as f64)).collect();
        let mut meet = |i: usize, j: usize| {
            let (a, b) = (labels[i], labels[j]);
            if a == b {
                return;
            }
            for (from, to, at) in [(a, b, i), (b, a, j)] {
                if from >= 0 && from < first {
                    let p = &mut parts[seg.id[at] as usize];
                    p.border += 1;
                    if to >= first {
                        p.beside += 1;
                        p.next = to;
                    }
                }
            }
        };
        for i in 0..labels.len() {
            if labels[i] < 0 {
                continue;
            }
            if i % w < w - 1 {
                meet(i, i + 1);
            }
            if i + w < labels.len() {
                meet(i, i + w);
            }
        }
        ct.check()?;
        // a region that touches none may be a hole: the first pixel says which gradient surrounds it
        for (i, &r) in seg.id.iter().enumerate() {
            if r < 0 || labels[i] >= first {
                continue;
            }
            let p = &mut parts[r as usize];
            if p.beside == 0 && p.next == 0 {
                p.next = -1;
                let (x, y) = (i % w, i / w);
                let inside = |e: &Extent| x > e.x0 && x < e.x1 && y > e.y0 && y < e.y1 && (seg.area[r as usize] as i64) * HOLE_SHARE < e.pixels;
                let nearest = |k: &usize| largest(sub(pixel(px, i), self.list[*k].gradient.color_at(x as f64 + 0.5, y as f64 + 0.5)));
                if let Some(k) = (0..extents.len()).filter(|&k| inside(&extents[k])).min_by(|a, b| nearest(a).total_cmp(&nearest(b))) {
                    p.next = first + k as i32;
                }
            }
            if !p.seen {
                p.seen = true;
                p.candidate = p.next >= first && {
                    let c = self.list[(p.next - first) as usize].gradient.color_at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                    Lab::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8).dist_sq(&centers[labels[i] as usize]) < HOPELESS * HOPELESS
                };
            }
        }
        for (i, &r) in seg.id.iter().enumerate() {
            if r < 0 || !parts[r as usize].candidate {
                continue;
            }
            let p = &mut parts[r as usize];
            let c = self.list[(p.next - first) as usize].gradient.color_at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let v = pixel(px, i);
            for k in 0..3 {
                p.own[k] += v[k];
                p.fade[k] += c[k];
            }
            let off = sub(v, c);
            p.error += largest(off);
            p.label_error += largest(sub(v, colors[labels[i] as usize]));
            p.shape += self.shapes[i] as i32;
            let (x, y) = (i % w, i / w);
            if x > 0 && x + 1 < w && y > 0 && y + 1 < h && [i - 1, i + 1, i - w, i + w].iter().all(|&j| seg.id[j] == r) {
                p.inner += 1;
                p.inner_off = std::array::from_fn(|k| p.inner_off[k] + off[k]);
                p.inner_error += largest(off);
            }
        }
        for (r, (p, &n)) in parts.iter_mut().zip(&seg.area).enumerate() {
            if !p.candidate {
                continue;
            }
            let reach = merge_distance * if n <= CRUMB { CRUMB_REACH } else if n <= SPECK { SPECK_REACH } else { 1.0 };
            let mean = |s: Rgb| Lab::from_rgb((s[0] / n as f64) as u8, (s[1] / n as f64) as u8, (s[2] / n as f64) as u8);
            // half of the border, a third of a speck's
            let beside = p.beside > 0 && if n <= SPECK { 3 * p.beside >= p.border } else { 2 * p.beside >= p.border };
            let same = extents[(p.next - first) as usize].same_error;
            let inner = p.inner as f64;
            let same = p.inner >= INNER && largest(p.inner_off) <= same * inner && p.inner_error <= RINGING * same * inner;
            let limit = if beside || same { MAX_ERROR } else { 0.0 };
            // an outline in a dark blue of its own is no part of a dark blue gradient
            let nearer = p.error <= p.label_error + NEARER * n as f64;
            p.candidate = nearer && 5 * p.shape < n && p.error <= limit * n as f64 && mean(p.own).dist_sq(&mean(p.fade)) as f64 <= reach * reach;
            // a crumb of edge pixels that would be drawn in nearly the gradient's colour anyway
            if n <= CRUMB && p.beside > 0 {
                p.candidate |= centers[seg.palette[r] as usize].dist_sq(&mean(p.fade)) as f64 <= merge_distance * merge_distance;
            }
        }
        for (l, &r) in labels.iter_mut().zip(&seg.id) {
            if r >= 0 && parts[r as usize].candidate {
                *l = parts[r as usize].next;
            }
        }
        Ok(parts.iter().any(|p| p.candidate && p.beside == 0))
    }

    /// Where every gradient lies and how well its own pixels follow it.
    fn extents(&self, source: &Image, ct: Cancel) -> Result<Vec<Extent>, Halt> {
        const SAMPLE: usize = 7; // every so many pixels of a row
        let w = source.width;
        let rows = par::map(source.height, ct, |y| {
            let mut e = vec![Extent::default(); self.list.len()];
            let mut errors = vec![(0f64, 0u32); self.list.len()];
            for x in 0..w {
                let i = y * w + x;
                let Some(k) = (self.owner[i] as usize).checked_sub(1) else { continue };
                e[k].add(x, x + 1, y, y + 1, 1);
                if x % SAMPLE == 0 {
                    let c = self.list[k].gradient.color_at(x as f64 + 0.5, y as f64 + 0.5);
                    errors[k].0 += largest(sub(pixel(&source.pixels, i), c));
                    errors[k].1 += 1;
                }
            }
            (e, errors)
        })?;
        let mut all = vec![Extent::default(); self.list.len()];
        let mut errors = vec![(0f64, 0u32); self.list.len()];
        for (e, r) in rows {
            for k in 0..all.len() {
                if e[k].pixels > 0 {
                    all[k].add(e[k].x0, e[k].x1, e[k].y0, e[k].y1, e[k].pixels);
                }
                errors[k].0 += r[k].0;
                errors[k].1 += r[k].1;
            }
        }
        for (e, (sum, n)) in all.iter_mut().zip(errors) {
            e.same_error = same_error(sum / n.max(1) as f64);
        }
        Ok(all)
    }
}

/// Average error (levels) up to which a small area shows a gradient, given that of the open area:
/// edges ring in a JPEG, so a small gap is noisier.
fn same_error(open: f64) -> f64 {
    math::min(1.5 + 2.5 * open, 8.0)
}

#[derive(Clone, Copy, Default)]
struct Extent {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    pixels: i64,
    /// Average error (levels) up to which a region is the gradient itself.
    same_error: f64,
}

impl Extent {
    fn add(&mut self, x0: usize, x1: usize, y0: usize, y1: usize, pixels: i64) {
        if self.pixels == 0 {
            (self.x0, self.y0) = (x0, y0);
        }
        (self.x0, self.y0) = (self.x0.min(x0), self.y0.min(y0));
        (self.x1, self.y1) = (self.x1.max(x1), self.y1.max(y1));
        self.pixels += pixels;
    }
}

// -------------------------------------------------------------------------------------- cells

/// Mean colour of square pixel cells and whether each lies in a smooth area.
struct Grid {
    cell: usize,
    w: usize,
    h: usize,
    color: Vec<[f32; 3]>,
    smooth: Vec<bool>,
}

impl Grid {
    #[inline]
    fn x(&self, i: usize) -> f64 {
        ((i % self.w) as f64 + 0.5) * self.cell as f64
    }
    #[inline]
    fn y(&self, i: usize) -> f64 {
        ((i / self.w) as f64 + 0.5) * self.cell as f64
    }
    #[inline]
    fn rgb(&self, i: usize) -> Rgb {
        self.color[i].map(f64::from)
    }
    /// How far the cell is from the gradient, in levels of the worst channel.
    #[inline]
    fn error(&self, i: usize, gradient: &Gradient) -> f64 {
        largest(sub(gradient.color_at(self.x(i), self.y(i)), self.rgb(i)))
    }
}

fn build_grid(img: &Image, ct: Cancel) -> Result<Grid, Halt> {
    let c = if img.width.max(img.height) <= 400 { 2 } else { 4 };
    let (gw, gh, w) = (img.width / c, img.height / c, img.width);
    let mut g = Grid { cell: c, w: gw, h: gh, color: Vec::new(), smooth: Vec::new() };
    if gw == 0 || gh == 0 {
        return Ok(g);
    }
    let px = &img.pixels;
    let cells = par::map(gw * gh, ct, |i| {
        let (cx, cy) = (i % gw, i / gw);
        let (mut lo, mut hi, mut sum, mut a) = ([255u8; 3], [0u8; 3], [0i32; 3], 255u8);
        for y in cy * c..cy * c + c {
            for p in px[(y * w + cx * c) * 4..(y * w + cx * c + c) * 4].chunks_exact(4) {
                for k in 0..3 {
                    sum[k] += p[k] as i32;
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
                a &= p[3];
            }
        }
        let n = 1f32 / (c * c) as f32;
        let calm = a == 255 && (0..3).all(|k| hi[k] as i32 - lo[k] as i32 <= MAX_CELL_RANGE);
        (sum.map(|s| s as f32 * n), calm)
    })?;
    let v = |i: usize| &cells[i].0;
    let straight = |i: usize, at: usize, n: usize, step: usize| {
        if n < 3 {
            return true;
        }
        let m = if at == 0 { i + step } else if at == n - 1 { i - step } else { i }; // one-sided at the edge
        (0..3).all(|k| (v(m - step)[k] - 2.0 * v(m)[k] + v(m + step)[k]).abs() <= MAX_BEND)
    };
    g.smooth = par::map(gw * gh, ct, |i| cells[i].1 && straight(i, i % gw, gw, 1) && straight(i, i / gw, gh, gw))?;
    g.color = cells.into_iter().map(|c| c.0).collect();
    Ok(g)
}

fn areas(g: &Grid) -> Vec<Vec<usize>> {
    let mut areas = Vec::new();
    let mut seen = vec![false; g.smooth.len()];
    let mut stack = Vec::new();
    for s in 0..seen.len() {
        if seen[s] || !g.smooth[s] {
            continue;
        }
        let mut area = Vec::new();
        seen[s] = true;
        stack.push(s);
        while let Some(i) = stack.pop() {
            area.push(i);
            let mut visit = |j: usize| {
                if !seen[j] && g.smooth[j] && (0..3).all(|k| (g.color[i][k] - g.color[j][k]).abs() <= MAX_CELL_STEP) {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            let (x, y) = (i % g.w, i / g.w);
            if x > 0 {
                visit(i - 1);
            }
            if x < g.w - 1 {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - g.w);
            }
            if y < g.h - 1 {
                visit(i + g.w);
            }
        }
        if area.len() >= MIN_PART {
            area.sort_unstable();
            areas.push(area);
        }
    }
    areas
}

/// Largest channel range over the area, without its most extreme 2% at either end.
fn range(g: &Grid, area: &[usize]) -> i32 {
    let skip = area.len() as i32 / 50;
    (0..3)
        .map(|k| {
            let mut hist = [0i32; 256];
            for &i in area {
                hist[g.color[i][k] as usize] += 1;
            }
            // the first value from either end beyond the skipped cells
            let mut n = 0;
            let past = |n: &mut i32, v: i32| {
                *n += hist[v as usize];
                *n > skip
            };
            let lo = (0..256).find(|&v| past(&mut n, v)).unwrap_or(0);
            n = 0;
            let hi = (0..256).rev().find(|&v| past(&mut n, v)).unwrap_or(0);
            hi - lo
        })
        .max()
        .unwrap_or(0)
        .max(0)
}

// ------------------------------------------------------------------------------------ fitting

/// The shape of a gradient: which points share a colour. Colours follow from the profile.
/// Linear: (a, b) is the unit direction. Radial: (a, b) is the centre, k the vertical stretch.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    radial: bool,
    a: f64,
    b: f64,
    k: f64,
}

impl Shape {
    #[inline]
    fn t(&self, x: f64, y: f64) -> f64 {
        if !self.radial {
            return x * self.a + y * self.b;
        }
        let (dx, dy) = (x - self.a, (y - self.b) * self.k);
        (dx * dx + dy * dy).sqrt()
    }

    /// Direction from u in [-1, 1): half a turn without trigonometry (same bits on every platform).
    fn line(u: f64) -> Shape {
        Shape { radial: false, a: (1.0 - u * u) / (1.0 + u * u), b: 2.0 * u / (1.0 + u * u), k: 1.0 }
    }
}

const BINS: usize = 48;

/// Colour points of an area and scratch space to score shapes on them.
#[derive(Clone)]
struct Samples {
    x: Vec<f64>,
    y: Vec<f64>,
    c: [Vec<f64>; 3],
    t: Vec<f64>,
    e: Vec<f64>,
    profile: [[f64; BINS]; 3],
}

impl Samples {
    fn new(g: &Grid, cells: &[usize], max: usize) -> Samples {
        let n = max.min(cells.len());
        let pick: Vec<usize> = (0..n).map(|k| cells[k * cells.len() / n]).collect();
        Samples {
            x: pick.iter().map(|&i| g.x(i)).collect(),
            y: pick.iter().map(|&i| g.y(i)).collect(),
            c: std::array::from_fn(|k| pick.iter().map(|&i| g.color[i][k] as f64).collect()),
            t: vec![0.0; n],
            e: vec![0.0; n],
            profile: [[0.0; BINS]; 3],
        }
    }

    /// The scores of many shapes, in their order; none depends on another.
    fn scores(&self, shapes: &[Shape], ct: Cancel) -> Vec<f64> {
        const TOGETHER: usize = 6;
        let parts = par::map(shapes.len().div_ceil(TOGETHER), ct, |k| {
            let mut own = self.clone();
            shapes[k * TOGETHER..].iter().take(TOGETHER).map(|s| own.score(s)).collect::<Vec<_>>()
        });
        // a stopped trace never looks at them
        parts.map_or_else(|_| vec![f64::MAX; shapes.len()], |p| p.concat())
    }

    /// Error of the best colour profile along the shape: root mean square in levels, single errors
    /// capped, so shadows and other extras on the gradient don't steer the fit.
    fn score(&mut self, s: &Shape) -> f64 {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for ((t, &x), &y) in self.t.iter_mut().zip(&self.x).zip(&self.y) {
            *t = s.t(x, y);
            if *t < lo {
                lo = *t;
            }
            if *t > hi {
                hi = *t;
            }
        }
        let f = (BINS - 1) as f64 / math::max(1e-9, hi - lo);
        for t in &mut self.t {
            *t = (*t - lo) * f;
        }
        self.fill(f64::MAX);
        self.errors();
        self.fill(math::max(4.0, 1.5 * self.percentile(0.75)));
        self.errors();
        let mut sum = 0.0;
        for e in &self.e {
            sum += math::min(e * e, 144.0);
        }
        (sum / self.e.len() as f64).sqrt()
    }

    /// Mean colour per bin over the points with an error up to `cut`, gaps interpolated.
    fn fill(&mut self, cut: f64) {
        let mut n = [0i32; BINS];
        self.profile = [[0.0; BINS]; 3];
        let [pr, pg, pb] = &mut self.profile;
        for k in 0..self.t.len() {
            if self.e[k] > cut {
                continue;
            }
            let b = (self.t[k] + 0.5) as usize;
            pr[b] += self.c[0][k];
            pg[b] += self.c[1][k];
            pb[b] += self.c[2][k];
            n[b] += 1;
        }
        for p in &mut self.profile {
            let mut prev: Option<usize> = None;
            for b in 0..BINS {
                if n[b] == 0 {
                    continue;
                }
                p[b] /= n[b] as f64;
                match prev {
                    None => {
                        let first = p[b];
                        p[..b].fill(first);
                    }
                    Some(a) => {
                        for m in a + 1..b {
                            let q = (m - a) as f64 / (b - a) as f64;
                            p[m] = p[a] + q * (p[b] - p[a]);
                        }
                    }
                }
                prev = Some(b);
            }
            if let Some(a) = prev {
                let last = p[a];
                p[a + 1..].fill(last);
            }
        }
    }

    fn errors(&mut self) {
        let [pr, pg, pb] = &self.profile;
        let [cr, cg, cb] = &self.c;
        for k in 0..self.t.len() {
            let b = (self.t[k] as usize).min(BINS - 2);
            let q = self.t[k] - b as f64;
            let e = (pr[b] + q * (pr[b + 1] - pr[b]) - cr[k]).abs();
            let e = math::max(e, (pg[b] + q * (pg[b + 1] - pg[b]) - cg[k]).abs());
            self.e[k] = math::max(e, (pb[b] + q * (pb[b + 1] - pb[b]) - cb[k]).abs());
        }
    }

    fn percentile(&self, p: f64) -> f64 {
        let mut hist = [0i32; 257];
        for e in &self.e {
            hist[((e * 8.0) as usize).min(256)] += 1;
        }
        let need = (p * self.e.len() as f64) as i32;
        let (mut b, mut n) = (0, 0);
        while b < 256 {
            n += hist[b];
            if n > need {
                break;
            }
            b += 1;
        }
        (b + 1) as f64 / 8.0
    }
}

fn best_shape(g: &Grid, cells: &[usize], ct: Cancel) -> Shape {
    let mut s = Samples::new(g, cells, 2500);
    // linear: every direction, then halving steps around the best
    let (mut u, mut best) = (0.0, f64::MAX);
    let turns: Vec<f64> = (0..36).map(|k| -1.0 + (k as f64 + 0.5) / 18.0).collect();
    let lines: Vec<Shape> = turns.iter().map(|&v| Shape::line(v)).collect();
    for (e, &v) in s.scores(&lines, ct).into_iter().zip(&turns) {
        if e < best {
            (best, u) = (e, v);
        }
    }
    let mut attempt = |s: &mut Samples, v: f64, u: &mut f64| {
        let e = s.score(&Shape::line(v));
        if e < best {
            best = e;
            *u = v;
        }
    };
    let mut step = 1.0 / 36.0;
    while step > 1e-4 {
        let at = u;
        attempt(&mut s, at - step, &mut u);
        attempt(&mut s, at + step, &mut u);
        step /= 2.0;
    }
    let line = Shape::line(u);
    if best < 0.6 || ct.is_set() {
        return line;
    }

    // radial: a coarse grid of centres in and around the area, then coordinate descent
    let least = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let most = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (x0, x1, y0, y1) = (least(&s.x), most(&s.x), least(&s.y), most(&s.y));
    let size = math::max(x1 - x0, y1 - y0);
    let mut round = Shape { radial: true, a: 0.0, b: 0.0, k: 1.0 };
    let mut best_round = f64::MAX;
    let centres = (-2..=6).flat_map(|iy| (-2..=6).map(move |ix| (ix as f64, iy as f64)));
    let coarse: Vec<Shape> = centres
        .flat_map(|(ix, iy)| [0.5, 1.0, 2.0].map(|k| Shape { radial: true, a: x0 + (x1 - x0) * ix / 4.0, b: y0 + (y1 - y0) * iy / 4.0, k }))
        .collect();
    for (e, v) in s.scores(&coarse, ct).into_iter().zip(coarse) {
        if e < best_round - 1e-6 {
            (best_round, round) = (e, v);
        }
    }
    let mut attempt = |v: Shape, round: &mut Shape| {
        if v.k < 0.2 || v.k > 5.0 {
            return;
        }
        let e = s.score(&v);
        if e < best_round - 1e-6 {
            best_round = e;
            *round = v;
        }
    };
    let (mut step, mut stretch) = (size / 8.0, 0.25);
    for _ in 0..9 {
        for _ in 0..12 {
            let from = round;
            attempt(Shape { a: round.a - step, ..round }, &mut round);
            attempt(Shape { a: round.a + step, ..round }, &mut round);
            attempt(Shape { b: round.b - step, ..round }, &mut round);
            attempt(Shape { b: round.b + step, ..round }, &mut round);
            attempt(Shape { k: round.k / (1.0 + stretch), ..round }, &mut round);
            attempt(Shape { k: round.k * (1.0 + stretch), ..round }, &mut round);
            if round == from {
                break;
            }
        }
        step /= 2.0;
        stretch /= 2.0;
    }
    if best_round < 0.8 * best - 0.1 { round } else { line }
}

/// At most `MAX_CELLS` of the cells, evenly spread: plenty to measure an area by.
fn thin(cells: &[usize]) -> Vec<usize> {
    if cells.len() <= MAX_CELLS {
        return cells.to_vec();
    }
    (0..MAX_CELLS).map(|k| cells[k * cells.len() / MAX_CELLS]).collect()
}

/// A stretch of the profile: mean position and colour of the cells in it.
#[derive(Clone, Copy, Default)]
struct Bin {
    t: f64,
    c: Rgb,
    n: f64,
}

/// Colours along the shape, reduced to as few stops as the tolerance allows. Each stretch of the
/// profile is represented by the mean position and mean colour of its cells, so a straight ramp
/// stays exactly straight; cells far off the profile (shadows) are left out.
fn paint(g: &Grid, cells: &[usize], shape: &Shape) -> Option<Gradient> {
    let cells = thin(cells);
    let t: Vec<f64> = cells.iter().map(|&i| shape.t(g.x(i), g.y(i))).collect();
    let lo = t.iter().copied().fold(f64::MAX, math::min);
    let hi = t.iter().copied().fold(f64::MIN, math::max);
    let cell2 = (2 * g.cell) as f64;
    let count = ((hi - lo) / cell2).clamp(8.0, 128.0) as usize;
    let width = (hi - lo) / count as f64;
    if hi - lo < cell2 {
        return None;
    }
    let slot = |v: f64| (((v - lo) / width) as usize).min(count - 1);
    let mut keep = vec![true; t.len()];
    let mut error = vec![0f64; t.len()];
    let mut bins: Vec<Bin> = Vec::new();
    for _ in 0..3 {
        let mut all = vec![Bin::default(); count];
        for k in 0..t.len() {
            if !keep[k] {
                continue;
            }
            let b = &mut all[slot(t[k])];
            let c = g.rgb(cells[k]);
            b.t += t[k];
            for j in 0..3 {
                b.c[j] += c[j];
            }
            b.n += 1.0;
        }
        // a stretch with next to no cells says little: noise there must not cost a stop
        let few = math::max(3.0, 0.1 * t.len() as f64 / count as f64);
        bins = all.iter().filter(|b| b.n >= few).map(|b| Bin { t: b.t / b.n, c: b.c.map(|v| v / b.n), n: b.n }).collect();
        if bins.len() < 3 {
            return None;
        }
        // per stretch: the first kept bin at or after it
        let mut n = 0;
        let next: Vec<usize> = (0..=count)
            .map(|b| {
                while n < bins.len() - 1 && bins[n].t < lo + b as f64 * width {
                    n += 1;
                }
                n
            })
            .collect();
        for k in 0..t.len() {
            let mut n = next[slot(t[k])].max(1);
            while n < bins.len() - 1 && bins[n].t < t[k] {
                n += 1;
            }
            let (a, b) = (&bins[n - 1], &bins[n]);
            let q = ((t[k] - a.t) / (b.t - a.t)).clamp(0.0, 1.0);
            let c = g.rgb(cells[k]);
            error[k] = largest(std::array::from_fn(|j| a.c[j] + q * (b.c[j] - a.c[j]) - c[j]));
        }
        let mut sorted = error.clone();
        sort_f64(&mut sorted);
        let cut = math::max(3.0, 2.0 * sorted[t.len() * 3 / 4]);
        for (k, e) in keep.iter_mut().zip(&error) {
            *k = *e <= cut;
        }
    }

    // the stretch that deviates most from the stops and has none near it yet
    let worst = |at: &[f64], stop: &[Rgb]| -> Option<usize> {
        let mut worst = None;
        let mut most = STOP_TOLERANCE;
        for (k, b) in bins.iter().enumerate() {
            let d = deviation(at, stop, b);
            if d > most && !at.iter().any(|v| (v - b.t).abs() < 1.5 * width) {
                most = d;
                worst = Some(k);
            }
        }
        worst
    };
    // add a stop where the profile deviates most, let the inner stops settle, repeat
    let mut at = vec![bins[0].t, bins[bins.len() - 1].t];
    let mut stop = fit_stops(&at, &bins).0;
    while at.len() < MAX_STOPS
        && let Some(k) = worst(&at, &stop)
    {
        at.push(bins[k].t);
        sort_f64(&mut at);
        stop = settle(&mut at, &bins, width);
    }
    let mut k = 1;
    while k + 1 < at.len() {
        // a stop the others can do without
        let mut fewer = at.clone();
        fewer.remove(k);
        let trial = settle(&mut fewer, &bins, width);
        if worst(&fewer, &trial).is_some() {
            k += 1;
        } else {
            (at, stop) = (fewer, trial);
            k = 1;
        }
    }

    // the cells stop short of the area's edge: carry the end slopes on to it
    let reach = (3 * g.cell) as f64;
    let by = if shape.radial { math::min(reach, at[0]) } else { reach };
    extend(&mut at, &mut stop, 0, 1, by);
    let last = at.len() - 1;
    extend(&mut at, &mut stop, last, last - 1, reach);

    let (t0, t1) = (at[0], at[last]);
    let zero = if shape.radial { 0.0 } else { t0 }; // radial offsets count from the centre
    let mut stops: Vec<Stop> = Vec::with_capacity(at.len());
    for (v, c) in at.iter().zip(&stop) {
        let offset = round_to(((v - zero) / (t1 - zero)).clamp(0.0, 1.0), 1e4);
        if stops.last().is_some_and(|s| offset <= s.offset) {
            return None;
        }
        stops.push(Stop { offset, color: Rgba::opaque(level(c[0]), level(c[1]), level(c[2])) });
    }
    let at_cents = |x: f64, y: f64| v2(round_to(x, 100.0), round_to(y, 100.0));
    if shape.radial {
        let centre = at_cents(shape.a, shape.b);
        return Some(Gradient {
            radial: true,
            start: centre,
            end: centre,
            radius_x: round_to(t1, 100.0),
            radius_y: round_to(t1 / shape.k, 100.0),
            stops,
        });
    }
    // anchored next to the area, so the handles sit where one would expect them in an editor
    let (mut mx, mut my) = (0.0, 0.0);
    for &i in &cells {
        mx += g.x(i);
        my += g.y(i);
    }
    mx /= cells.len() as f64;
    my /= cells.len() as f64;
    let mt = shape.t(mx, my);
    Some(Gradient {
        radial: false,
        start: at_cents(mx + (t0 - mt) * shape.a, my + (t0 - mt) * shape.b),
        end: at_cents(mx + (t1 - mt) * shape.a, my + (t1 - mt) * shape.b),
        radius_x: 0.0,
        radius_y: 0.0,
        stops,
    })
}

fn round_to(v: f64, steps: f64) -> f64 {
    (v * steps).round_ties_even() / steps
}

/// Moves an end stop outward along its segment's slope, never beyond doubling the segment, nor to
/// where a channel would leave its range: cut off there, the colour would no longer fit its place.
fn extend(at: &mut [f64], stop: &mut [Rgb], end: usize, next: usize, by: f64) {
    let span = (at[next] - at[end]).abs();
    if by <= 0.0 || span < 1e-6 {
        return;
    }
    const SLACK: f64 = 2.0; // levels; a channel that is as good as constant holds nothing up
    let mut far = math::min(by, span) / span;
    for c in 0..3 {
        let step = stop[end][c] - stop[next][c];
        let room = if step > 0.0 { 255.0 + SLACK - stop[end][c] } else { stop[end][c] + SLACK };
        if step.abs() * far > room {
            far = math::max(room / step.abs(), 0.0);
        }
    }
    for c in 0..3 {
        stop[end][c] = (stop[end][c] + far * (stop[end][c] - stop[next][c])).clamp(0.0, 255.0);
    }
    if at[end] > at[next] {
        at[end] += far * span;
    } else {
        at[end] -= far * span;
    }
}

fn deviation(at: &[f64], stop: &[Rgb], b: &Bin) -> f64 {
    let mut n = 1;
    while n < at.len() - 1 && at[n] < b.t {
        n += 1;
    }
    let q = ((b.t - at[n - 1]) / (at[n] - at[n - 1])).clamp(0.0, 1.0);
    largest(std::array::from_fn(|c| stop[n - 1][c] + q * (stop[n][c] - stop[n - 1][c]) - b.c[c]))
}

/// Moves the inner stops, in shrinking steps, to where the colours fit best.
fn settle(at: &mut [f64], bins: &[Bin], width: f64) -> Vec<Rgb> {
    let (mut stop, mut best) = fit_stops(at, bins);
    let mut step = 4.0 * width;
    while step >= width / 4.0 {
        for k in 1..at.len() - 1 {
            for side in [-1.0, 1.0] {
                let from = at[k];
                let to = from + side * step;
                if to < at[k - 1] + 1.5 * width || to > at[k + 1] - 1.5 * width {
                    continue;
                }
                at[k] = to;
                let (trial, e) = fit_stops(at, bins);
                if e < best - 1e-9 {
                    best = e;
                    stop = trial;
                } else {
                    at[k] = from;
                }
            }
        }
        step /= 2.0;
    }
    stop
}

/// Weighted least-squares colours for stops at the given positions (tridiagonal normal equations)
/// and their error.
fn fit_stops(at: &[f64], bins: &[Bin]) -> (Vec<Rgb>, f64) {
    let n = at.len();
    let mut diag = vec![1e-9; n];
    let mut off = vec![0f64; n];
    let mut rhs = vec![[0f64; 3]; n];
    let mut s = 1;
    for b in bins {
        while s < n - 1 && at[s] < b.t {
            s += 1;
        }
        let q = ((b.t - at[s - 1]) / (at[s] - at[s - 1])).clamp(0.0, 1.0);
        let w = b.n.sqrt();
        diag[s - 1] += w * (1.0 - q) * (1.0 - q);
        diag[s] += w * q * q;
        off[s - 1] += w * q * (1.0 - q);
        for c in 0..3 {
            rhs[s - 1][c] += w * (1.0 - q) * b.c[c];
            rhs[s][c] += w * q * b.c[c];
        }
    }
    for k in 1..n {
        let f = off[k - 1] / diag[k - 1];
        diag[k] -= f * off[k - 1];
        for c in 0..3 {
            rhs[k][c] -= f * rhs[k - 1][c];
        }
    }
    for c in 0..3 {
        rhs[n - 1][c] /= diag[n - 1];
        for k in (0..n - 1).rev() {
            rhs[k][c] = (rhs[k][c] - off[k] * rhs[k + 1][c]) / diag[k];
        }
    }
    let mut error = 0.0;
    for b in bins {
        let d = deviation(at, &rhs, b);
        error += b.n.sqrt() * d * d;
    }
    (rhs, error)
}

/// Do the median and the 90th percentile of the gradient's error over the cells stay in bounds?
fn fits(g: &Grid, cells: &[usize], gradient: &Gradient) -> bool {
    let mut e: Vec<f64> = thin(cells).into_iter().map(|i| g.error(i, gradient)).collect();
    sort_f64(&mut e);
    e[e.len() / 2] <= MAX_MEDIAN_ERROR && e[e.len() * 9 / 10] <= MAX_TAIL_ERROR
}

/// Largest Oklab distance between two stops.
fn change(gradient: &Gradient) -> f64 {
    let lab: Vec<Lab> = gradient.stops.iter().map(|s| Lab::of(s.color)).collect();
    let mut most = 0.0;
    for a in &lab {
        for b in &lab {
            most = math::max(most, a.dist_sq(b) as f64);
        }
    }
    most.sqrt()
}

/// A flat shape inside a smooth area: its box in cells and its colour.
#[derive(Clone, Copy)]
struct FlatPart {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    c: [f32; 3],
}

/// Takes flat shapes out of a smooth area. Where a flat shape has just the gradient's colour there
/// is no edge between them, so the two share one smooth area; the shape shows as cells of one
/// colour that the gradient doesn't explain, and claims the cells of that colour between them.
/// Returns the remaining cells and the shapes' cells with their colour.
fn without_shapes(g: &Grid, cells: &[usize], gradient: &Gradient) -> (Vec<usize>, Vec<(usize, Rgba)>) {
    let same = |i: usize, c: &[f32; 3]| (0..3).all(|k| (g.color[i][k] - c[k]).abs() <= 2.5);
    // how far the gradient is from the shape's colour here
    let away = |i: usize, c: &[f32; 3]| largest(sub(gradient.color_at(g.x(i), g.y(i)), c.map(f64::from)));
    let mut gone = vec![false; g.smooth.len()];
    for &i in cells {
        gone[i] = g.error(i, gradient) > MAX_TAIL_ERROR;
    }
    let mut left = gone.clone();
    let mut parts: Vec<FlatPart> = Vec::new();
    let mut stack = Vec::new();
    for &s in cells {
        if !std::mem::take(&mut left[s]) {
            continue;
        }
        let mut part = Vec::new();
        stack.push(s);
        while let Some(i) = stack.pop() {
            part.push(i);
            let mut visit = |j: usize| {
                if std::mem::take(&mut left[j]) {
                    stack.push(j);
                }
            };
            if i % g.w > 0 {
                visit(i - 1);
            }
            if i % g.w < g.w - 1 {
                visit(i + 1);
            }
            if i >= g.w {
                visit(i - g.w);
            }
            if i + g.w < g.smooth.len() {
                visit(i + g.w);
            }
        }
        if part.len() < MIN_PART {
            continue;
        }
        let c: [f32; 3] = std::array::from_fn(|k| {
            let mut v: Vec<f32> = part.iter().map(|&i| g.color[i][k]).collect();
            v.sort_unstable_by(f32::total_cmp);
            v[v.len() / 2]
        });
        if part.iter().filter(|&&i| same(i, &c)).count() * 10 < part.len() * 8 {
            continue;
        }
        // a strip along the gradient's own lines of equal colour is flat as well, but no shape
        let (mut near, mut far) = (f64::INFINITY, f64::NEG_INFINITY);
        for &i in &part {
            let d = away(i, &c);
            near = near.min(d);
            far = far.max(d);
        }
        if far - near >= MIN_RANGE as f64 {
            let xs = || part.iter().map(|i| i % g.w);
            let ys = || part.iter().map(|i| i / g.w);
            parts.push(FlatPart { x0: xs().min().unwrap(), y0: ys().min().unwrap(), x1: xs().max().unwrap(), y1: ys().max().unwrap(), c });
        }
    }
    // the gradient passes through the shape's colour somewhere inside it: the halves on either side
    // of that stretch are one shape
    let mut a = 0;
    while a < parts.len() {
        let mut b = a + 1;
        while b < parts.len() {
            let (p, q) = (parts[a], parts[b]);
            b += 1;
            if (0..3).any(|k| (p.c[k] - q.c[k]).abs() > 2.5) {
                continue;
            }
            let overlap = |p0: usize, p1: usize, q0: usize, q1: usize| {
                p1.min(q1) as i64 - p0.max(q0) as i64 >= ((p1 - p0).max(q1 - q0) / 2) as i64
            };
            let beside = overlap(p.y0, p.y1, q.y0, q.y1);
            if !beside && !overlap(p.x0, p.x1, q.x0, q.x1) {
                continue;
            }
            let (gx0, gy0, gx1, gy1) = if beside {
                (p.x1.min(q.x1), p.y0.max(q.y0), p.x0.max(q.x0), p.y1.min(q.y1))
            } else {
                (p.x0.max(q.x0), p.y1.min(q.y1), p.x1.min(q.x1), p.y0.max(q.y0))
            };
            if !(gy0..=gy1).all(|y| (gx0..=gx1).all(|x| away(y * g.w + x, &p.c) <= 2.0 * MAX_TAIL_ERROR)) {
                continue;
            }
            parts[a] = FlatPart { x0: p.x0.min(q.x0), y0: p.y0.min(q.y0), x1: p.x1.max(q.x1), y1: p.y1.max(q.y1), c: p.c };
            parts.remove(b - 1); // one part fewer each time, so this ends
            b = a + 1;
        }
        a += 1;
    }
    let mut shapes = Vec::new();
    let mut claimed = vec![false; g.smooth.len()];
    for p in &parts {
        for &i in cells {
            let (x, y) = (i % g.w, i / g.w);
            if x >= p.x0 && x <= p.x1 && y >= p.y0 && y <= p.y1 && same(i, &p.c) {
                gone[i] = true;
                if !std::mem::replace(&mut claimed[i], true) {
                    let c = p.c.map(|v| (v as f64).round_ties_even() as u8);
                    shapes.push((i, Rgba::opaque(c[0], c[1], c[2])));
                }
            }
        }
    }
    (cells.iter().copied().filter(|&i| !gone[i]).collect(), shapes)
}

/// Is the area mostly fade? A flat shape with a soft shadow across one corner is not: it keeps its
/// flat colour.
fn sloped(g: &Grid, cells: &[usize], gradient: &Gradient) -> bool {
    let cells = thin(cells);
    gradient.stops.iter().all(|stop| {
        let same = cells.iter().filter(|&&i| largest(sub(gradient.color_at(g.x(i), g.y(i)), rgb(stop.color))) <= 3.0).count();
        same as f64 <= MAX_PLATEAU * cells.len() as f64
    })
}

// ------------------------------------------------------------------------------------ finding

/// Groups of touching cells of one colour, whatever lies between them and the rest.
fn flat_groups(g: &Grid) -> Vec<(Vec<usize>, [f32; 3])> {
    /// Largest distance (levels) of a cell from the first one of its group.
    const SAME: f32 = 2.0;
    let mut groups = Vec::new();
    let mut seen = vec![false; g.color.len()];
    let mut stack = Vec::new();
    for s in 0..seen.len() {
        if seen[s] || !g.smooth[s] {
            continue;
        }
        let first = g.color[s];
        let mut group = Vec::new();
        seen[s] = true;
        stack.push(s);
        while let Some(i) = stack.pop() {
            group.push(i);
            let mut visit = |j: usize| {
                if !seen[j] && g.smooth[j] && (0..3).all(|k| (g.color[j][k] - first[k]).abs() <= SAME) {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            let (x, y) = (i % g.w, i / g.w);
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < g.w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - g.w);
            }
            if y + 1 < g.h {
                visit(i + g.w);
            }
        }
        if group.len() >= MIN_PART {
            let mut sum = [0f32; 3];
            for &i in &group {
                for k in 0..3 {
                    sum[k] += g.color[i][k] - first[k];
                }
            }
            let n = group.len() as f32;
            groups.push((group, [first[0] + sum[0] / n, first[1] + sum[1] / n, first[2] + sum[2] / n]));
        }
    }
    groups
}

/// A flat area beside a gradient can have just its colour somewhere along the border, and no edge
/// between them there. It gives itself away by staying the same where the gradient changes: such
/// cells are flat shapes, and no part of the gradient. A calm stretch in the midst of the gradient
/// is none: most of its cells were found to belong there, and the gradient explains them.
fn set_flat_areas_apart(g: &Grid, groups: &[(Vec<usize>, [f32; 3])], found: &mut Found) {
    /// Change (levels) the gradient would show across the area; the ends of a badly fitted one are
    /// off by less.
    const CHANGE: f64 = 20.0;
    let mut flat = vec![false; g.color.len()];
    let mut own = vec![false; g.color.len()];
    for &i in &found.cells {
        own[i] = true;
    }
    for (group, color) in groups.iter().filter(|g| g.0.len() >= MIN_CELLS) {
        if 2 * group.iter().filter(|&&i| own[i] && g.error(i, &found.gradient) <= MAX_TAIL_ERROR).count() > group.len() {
            continue;
        }
        let stride = (group.len() / 400).max(1);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &i in group.iter().step_by(stride) {
            let c = found.gradient.color_at(g.x(i), g.y(i));
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        if (0..3).all(|k| hi[k] - lo[k] < CHANGE) {
            continue;
        }
        let c = color.map(|v| (v as f64).round_ties_even() as u8);
        for &i in group {
            flat[i] = true;
            found.shapes.push((i, Rgba::opaque(c[0], c[1], c[2])));
        }
    }
    found.cells.retain(|&i| !flat[i]);
}

struct Found {
    cells: Vec<usize>,
    gradient: Gradient,
    shapes: Vec<(usize, Rgba)>,
}

pub fn find(img: &Image, ct: Cancel) -> Result<Option<Fades>, Halt> {
    let g = build_grid(img, ct)?;
    if g.w < 4 || g.h < 4 {
        return Ok(None);
    }
    let mut areas = areas(&g);
    areas.sort_by_key(|a| (std::cmp::Reverse(a.len()), a[0]));
    let least = MIN_CELLS.max(g.smooth.len() / 1000);
    let main: Vec<&Vec<usize>> = areas.iter().take_while(|a| a.len() >= least).filter(|a| range(&g, a) >= MIN_RANGE).take(64).collect();
    if main.is_empty() {
        return Ok(None);
    }
    let shapes = par::map(main.len(), ct, |k| best_shape(&g, main[k], ct))?;

    let mut found: Vec<Found> = Vec::new();
    let mut weak: Vec<Vec<usize>> = Vec::new(); // fades too slight to show bands on their own
    for (area, shape) in main.iter().zip(&shapes) {
        // a part of a gradient already found, cut off by something lying across it
        if let Some(f) = found.iter_mut().find(|f| fits(&g, area, &f.gradient)) {
            f.cells.extend_from_slice(area);
            continue;
        }
        let mut cells = area.to_vec();
        let mut flat_cells = Vec::new();
        let Some(mut gradient) = paint(&g, &cells, shape) else { continue };
        if !fits(&g, &cells, &gradient) {
            (cells, flat_cells) = without_shapes(&g, &cells, &gradient);
            if (cells.len() as f64) < MAIN_SHARE * area.len() as f64 {
                continue;
            }
            match paint(&g, &cells, shape) {
                Some(second) if fits(&g, &cells, &second) => gradient = second,
                _ => continue,
            }
            let shape: HashSet<usize> = flat_cells.iter().map(|s| s.0).collect();
            cells = area.iter().copied().filter(|i| !shape.contains(i)).collect();
        }
        if !sloped(&g, &cells, &gradient) {
            continue;
        }
        if change(&gradient) >= MIN_CHANGE {
            found.push(Found { cells, gradient, shapes: flat_cells });
        } else {
            weak.push(cells);
        }
    }
    // one gradient running across several shapes, like the letters of a word
    if weak.len() > 1 {
        let joined = |parts: &[Vec<usize>]| {
            let mut all = parts.concat();
            all.sort_unstable();
            all
        };
        let mut parts = weak;
        parts.extend(areas.iter().filter(|a| a.len() < least).take(200).cloned());
        let mut all = joined(&parts);
        for pass in 0..3 {
            if all.len() < least {
                break;
            }
            let shape = best_shape(&g, &all, ct);
            ct.check()?;
            let Some(gradient) = paint(&g, &all, &shape) else { break };
            let before = parts.len();
            parts.retain(|a| fits(&g, a, &gradient));
            if parts.len() < 2 {
                break;
            }
            all = joined(&parts);
            if parts.len() == before || pass == 2 {
                if change(&gradient) >= MIN_CHANGE && fits(&g, &all, &gradient) {
                    found.push(Found { cells: all, gradient, shapes: Vec::new() });
                }
                break;
            }
        }
    }
    if found.is_empty() {
        return Ok(None);
    }

    let groups = flat_groups(&g);
    for f in &mut found {
        set_flat_areas_apart(&g, &groups, f);
    }
    found.retain(|f| !f.cells.is_empty());
    if found.is_empty() {
        return Ok(None);
    }

    let mut owner = vec![0u8; img.width * img.height];
    let mut taken = Taken { map: vec![false; owner.len()], list: Vec::new() };
    for (k, f) in found.iter().enumerate() {
        ct.check()?;
        own(img, &g, f, &mut owner, k as u8 + 1, &mut taken, ct)?;
    }
    let gradients: Vec<Arc<Gradient>> = found.into_iter().map(|f| Arc::new(f.gradient)).collect();
    let (list, rim, flat) = flatten(img, gradients, &owner, ct)?;
    Ok(Some(Fades { list, owner, rim, shapes: taken.map, flat }))
}

/// Pixels of flat shapes taken out of gradient areas.
struct Taken {
    map: Vec<bool>,
    list: Vec<usize>,
}

/// Marks the pixels that show the gradient: those of the smooth cells, then pieces around and
/// between the shapes on top (inside an "o", the strip next to an edge). A piece counts only when
/// real edges bound it: where a flat shape merely passes through the gradient's colour the match
/// fades out gradually instead.
fn own(img: &Image, g: &Grid, f: &Found, owner: &mut [u8], id: u8, taken: &mut Taken, ct: Cancel) -> Result<(), Halt> {
    let (w, h, c) = (img.width, img.height, g.cell);
    let px = &img.pixels;
    let gradient = &f.gradient;
    // pixels of flat shapes taken out of the area: nearer to the shape's colour than to the gradient
    for &(cell, color) in &f.shapes {
        let (cx, cy) = (cell % g.w, cell / g.w);
        for y in cy.saturating_sub(1) * c..h.min((cy + 2) * c) {
            for x in cx.saturating_sub(1) * c..w.min((cx + 2) * c) {
                let i = y * w + x;
                if !taken.map[i] && largest(sub(pixel(px, i), rgb(color))) <= error(px, i, gradient, w) {
                    taken.map[i] = true;
                    taken.list.push(i);
                }
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for &cell in &f.cells {
        let (cx, cy) = (cell % g.w * c, cell / g.w * c);
        x0 = x0.min(cx);
        y0 = y0.min(cy);
        x1 = x1.max(cx + c);
        y1 = y1.max(cy + c);
    }
    let gap = 24.max(w.max(h) * 3 / 100);
    (x0, y0) = (x0.saturating_sub(gap), y0.saturating_sub(gap));
    (x1, y1) = (w.min(x1 + gap), h.min(y1 + gap));
    let (bw, bh) = (x1 - x0, y1 - y0);
    let mut err = vec![0f32; bw * bh];
    par::rows(&mut err, bw, ct, |y, row| {
        for (x, e) in row.iter_mut().enumerate() {
            let i = (y + y0) * w + x + x0;
            *e = if px[i * 4 + 3] < 255 { 999.0 } else { error(px, i, gradient, w) as f32 };
        }
    })?;
    for &i in &taken.list {
        let (x, y) = (i % w, i / w);
        if x >= x0 && x < x1 && y >= y0 && y < y1 {
            err[(y - y0) * bw + x - x0] = 999.0;
        }
    }
    for &cell in &f.cells {
        let (cx, cy) = (cell % g.w * c, cell / g.w * c);
        for y in cy..cy + c {
            for x in cx..cx + c {
                if owner[y * w + x] == 0 && err[(y - y0) * bw + x - x0] as f64 <= SOFT_ERROR {
                    owner[y * w + x] = id;
                }
            }
        }
    }

    // how well the open area follows the gradient tells how well a small piece has to
    let (mut sum, mut n) = (0f64, 0u32);
    for &cell in &f.cells {
        let i = (cell / g.w * c + c / 2) * w + cell % g.w * c + c / 2;
        if owner[i] == id {
            sum += err[(i / w - y0) * bw + i % w - x0] as f64;
            n += 1;
        }
    }
    let same = same_error(sum / n.max(1) as f64);

    let at = |k: usize| (k / bw + y0) * w + k % bw + x0;
    // index of the box pixel r steps from (x, y) in direction d
    let step = |x: usize, y: usize, d: usize, r: i64| -> Option<usize> {
        const D: [(i64, i64); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        let (xx, yy) = (x as i64 + r * D[d].0, y as i64 + r * D[d].1);
        (xx >= 0 && yy >= 0 && xx < bw as i64 && yy < bh as i64).then(|| yy as usize * bw + xx as usize)
    };
    let mut seen = vec![false; err.len()];
    let mut piece = Vec::new();
    let mut stack = Vec::new();
    for s in 0..err.len() {
        if seen[s] || err[s] as f64 > TIGHT_ERROR || owner[at(s)] != 0 {
            continue;
        }
        piece.clear();
        seen[s] = true;
        stack.push(s);
        let (mut hard, mut leak, mut near, mut rays) = (0, 0, 0, 0);
        while let Some(k) = stack.pop() {
            piece.push(k);
            let (x, y) = (k % bw, k / bw);
            for d in 0..4 {
                let Some(n) = step(x, y, d, 1) else { continue };
                let o = owner[at(n)];
                if o == id {
                    near += 1;
                    rays += 1;
                    continue;
                }
                if o == 0 && err[n] as f64 <= TIGHT_ERROR {
                    if !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                    continue;
                }
                // an edge leaves the gradient's colour within two pixels
                let far = step(x, y, d, 2).map_or(err[n], |m| err[n].max(err[m]));
                if o != 0 || far as f64 >= 3.0 * TIGHT_ERROR {
                    hard += 1;
                } else {
                    // the match fades out, unless it is back a few pixels on: then this was noise
                    if (3..=7).any(|r| step(x, y, d, r).is_some_and(|m| err[m] as f64 <= TIGHT_ERROR)) {
                        continue;
                    }
                    leak += 1;
                }
                rays += 1;
                for r in 2..=gap as i64 {
                    let Some(m) = step(x, y, d, r) else { break };
                    if owner[at(m)] == id {
                        near += 1;
                        break;
                    }
                }
            }
        }
        if leak * 4 > hard + leak || near * 4 < rays {
            continue;
        }
        // every pixel is about right, but a dark outline beside a dark gradient is off the same way
        // everywhere
        let mut off = [0f64; 3];
        for &k in &piece {
            let i = at(k);
            let d = sub(pixel(px, i), gradient.color_at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5));
            off = std::array::from_fn(|j| off[j] + d[j]);
        }
        if largest(off) > same * piece.len() as f64 {
            continue;
        }
        for &k in &piece {
            owner[at(k)] = id;
        }
    }

    // average error around a pixel, with its sign
    let mean = |k: usize| -> Rgb {
        let (x, y) = (k % bw, k / bw);
        let mut s = [0f64; 3];
        let mut n = 0;
        for yy in y.saturating_sub(1)..=(y + 1).min(bh - 1) {
            for xx in x.saturating_sub(1)..=(x + 1).min(bw - 1) {
                let p = pixel(px, (yy + y0) * w + xx + x0);
                for j in 0..3 {
                    s[j] += p[j];
                }
                n += 1;
            }
        }
        // the gradient is as good as straight over three pixels: its middle stands for the average
        sub(s.map(|v| v / n as f64), gradient.color_at((x + x0) as f64 + 0.5, (y + y0) as f64 + 0.5))
    };
    let mut from: Vec<usize> = (0..err.len())
        .filter(|&k| owner[at(k)] == id && (0..4).any(|d| step(k % bw, k / bw, d, 1).is_some_and(|n| owner[at(n)] == 0)))
        .collect();
    for _ in 0..MAX_CREEP {
        if from.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for &k in &from {
            let mut here: Option<Rgb> = None;
            for d in 0..4 {
                let Some(n) = step(k % bw, k / bw, d, 1) else { continue };
                if err[n] > MAX_CREEP_ERROR || owner[at(n)] != 0 {
                    continue;
                }
                let a = *here.get_or_insert_with(|| mean(k));
                if largest(sub(a, mean(n))) > MAX_CREEP_STEP {
                    continue;
                }
                owner[at(n)] = id;
                next.push(n);
            }
        }
        from = next;
    }
    Ok(())
}

// --------------------------------------------------------------------------------- flattening

/// Returns the fades with their colours, the rim map and the flattened picture.
fn flatten(img: &Image, gradients: Vec<Arc<Gradient>>, owner: &[u8], ct: Cancel) -> Result<(Vec<Fade>, Vec<u8>, Image), Halt> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let mut rim = vec![0u8; owner.len()];
    // the rim: rings of unowned pixels around the areas, nearest area first
    let mut ring: Vec<usize> = Vec::new();
    for i in 0..owner.len() {
        if owner[i] != 0 || px[i * 4 + 3] < OPAQUE {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let beside = [(x > 0).then(|| i - 1), (x < w - 1).then(|| i + 1), (y > 0).then(|| i - w), (y < h - 1).then(|| i + w)];
        if let Some(j) = beside.into_iter().flatten().find(|&j| owner[j] != 0) {
            rim[i] = owner[j];
            ring.push(i);
        }
    }
    let mut from = 0;
    for step in 1..WIDE_RIM {
        let to = ring.len();
        if from >= to {
            break;
        }
        while from < to {
            let i = ring[from];
            from += 1;
            let mut grow = |j: usize| {
                if owner[j] != 0 || rim[j] != 0 || px[j * 4 + 3] < OPAQUE {
                    return;
                }
                if step >= RIM {
                    let gradient = &gradients[rim[i] as usize - 1];
                    let (jx, jy) = (j % w, j / w);
                    let seen = (jy.saturating_sub(SEEN_THROUGH)..=(jy + SEEN_THROUGH).min(h - 1)).any(|y| {
                        (jx.saturating_sub(SEEN_THROUGH)..=(jx + SEEN_THROUGH).min(w - 1))
                            .any(|x| owner[y * w + x] == rim[i] || error(px, y * w + x, gradient, w) <= SEEN_THROUGH_ERROR)
                    });
                    if !seen {
                        return;
                    }
                }
                rim[j] = rim[i];
                ring.push(j);
            };
            let (x, y) = (i % w, i / w);
            if x > 0 {
                grow(i - 1);
            }
            if x < w - 1 {
                grow(i + 1);
            }
            if y > 0 {
                grow(i - w);
            }
            if y < h - 1 {
                grow(i + w);
            }
        }
    }

    // What lies on the other side of each rim pixel: another gradient, or the nearby pixel that differs
    // most from this one. Where a third area begins, a sun between the sky and a mountain, that can be
    // the wrong neighbour: then it is the third colour that explains the pixel.
    enum Other {
        Fade(usize),
        Pixel(usize),
    }
    let other = par::map(ring.len(), ct, |k| {
        let i = ring[k];
        let me = rim[i];
        let gradient = &gradients[me as usize - 1];
        let mut best = i;
        let mut most = error(px, i, gradient, w);
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(RIM_SEARCH)..=(y + RIM_SEARCH).min(h - 1) {
            for xx in x.saturating_sub(RIM_SEARCH)..=(x + RIM_SEARCH).min(w - 1) {
                let j = yy * w + xx;
                if owner[j] == me || px[j * 4 + 3] < OPAQUE {
                    continue;
                }
                let e = error(px, j, gradient, w);
                if e > most {
                    (most, best) = (e, j);
                }
            }
        }
        /// A blend this good (levels) is not questioned.
        const EXPLAINED: f64 = 10.0;
        /// A colour this far from every blend of the gradient and the first neighbour is a third one,
        /// and no ringing.
        const THIRD: f64 = 28.0;
        /// It fills an area, if only nine pixels, within this many levels. What JPEG smears over an
        /// edge does not.
        const EVEN: f64 = 6.0;
        let fills_area = |j: usize| {
            let (x, y) = (j % w, j / w);
            let f = pixel(px, j);
            x > 0 && y > 0 && x + 1 < w && y + 1 < h && (y - 1..=y + 1).all(|yy| (x - 1..=x + 1).all(|xx| largest(sub(pixel(px, yy * w + xx), f)) <= EVEN))
        };
        let (v, c) = (pixel(px, i), gradient.color_at(x as f64 + 0.5, y as f64 + 0.5));
        let first = pixel(px, best);
        let off = off_blend(v, c, first);
        if off > EXPLAINED {
            most = 0.0;
            for yy in y.saturating_sub(RIM_SEARCH)..=(y + RIM_SEARCH).min(h - 1) {
                for xx in x.saturating_sub(RIM_SEARCH)..=(x + RIM_SEARCH).min(w - 1) {
                    let j = yy * w + xx;
                    if owner[j] == me || px[j * 4 + 3] < OPAQUE {
                        continue;
                    }
                    let (e, f) = (error(px, j, gradient, w), pixel(px, j));
                    if e > most && off_blend(f, c, first) >= THIRD && 3.0 * off_blend(v, c, f) <= off && fills_area(j) {
                        (most, best) = (e, j);
                    }
                }
            }
        }
        if owner[best] != 0 { Other::Fade(owner[best] as usize - 1) } else { Other::Pixel(best) }
    })?;

    let mut outside = colors_outside(px, owner, &rim);
    let fades: Vec<Fade> = gradients
        .iter()
        .enumerate()
        .map(|(f, gradient)| {
            let id = f as u8 + 1;
            let mut beside: Vec<Lab> = Vec::new();
            for k in (0..ring.len()).step_by((ring.len() / 4000).max(1)) {
                if rim[ring[k]] == id
                    && let Other::Pixel(j) = other[k]
                    && error(px, j, gradient, w) >= SHAPE_ERROR
                {
                    beside.push(Lab::from_rgb(px[j * 4], px[j * 4 + 1], px[j * 4 + 2]));
                }
            }
            let mean = mean_color(px, owner, id);
            let target = stand_in(gradient, mean, &beside, &outside);
            outside.push(Lab::of(target));
            Fade { gradient: gradient.clone(), target, mean }
        })
        .collect();

    const BLOCK: usize = 8;
    let blocks = w.div_ceil(BLOCK);
    let mut edgy = vec![false; blocks * h.div_ceil(BLOCK)];
    for &i in &ring {
        edgy[i / w / BLOCK * blocks + i % w / BLOCK] = true;
    }
    let mut flat = img.clone();
    par::rows(&mut flat.pixels, w * 4, ct, |y, row| {
        for x in 0..w {
            let i = y * w + x;
            if owner[i] == 0 {
                continue;
            }
            let fade = &fades[owner[i] as usize - 1];
            let mut v = rgb(fade.target);
            if edgy[y / BLOCK * blocks + x / BLOCK] {
                let e = sub(pixel(px, i), fade.gradient.color_at(x as f64 + 0.5, y as f64 + 0.5));
                for c in 0..3 {
                    v[c] += e[c].clamp(-KEPT_ERROR, KEPT_ERROR);
                }
            }
            for c in 0..3 {
                row[x * 4 + c] = level(v[c]);
            }
        }
    })?;
    for (&i, other) in ring.iter().zip(&other) {
        let fade = &fades[rim[i] as usize - 1];
        let here = |g: &Gradient| g.color_at((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        let c = here(&fade.gradient);
        // the other side's colour here, and in the flattened picture
        let (f, s) = match *other {
            Other::Fade(k) => (here(&fades[k].gradient), rgb(fades[k].target)),
            Other::Pixel(j) => (pixel(px, j), pixel(px, j)),
        };
        let u = sub(f, c);
        let uu = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
        let v = pixel(px, i);
        let d = sub(v, c);
        let cover = if uu < 1.0 { 0.0 } else { ((d[0] * u[0] + d[1] * u[1] + d[2] * u[2]) / uu).clamp(0.0, 1.0) };
        // what is not a blend of the two sides counts only as far as the other side covers the pixel
        let base = rgb(fade.target);
        for k in 0..3 {
            let mixed = base[k] + cover * (s[k] - base[k]) + cover * (v[k] - c[k] - cover * (f[k] - c[k]));
            flat.pixels[i * 4 + k] = level(mixed);
        }
    }
    Ok((fades, rim, flat))
}

/// How far (levels, largest channel) a colour is from every blend of two others.
fn off_blend(v: Rgb, a: Rgb, b: Rgb) -> f64 {
    let (u, d) = (sub(b, a), sub(v, a));
    let uu = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
    let t = if uu < 1.0 { 0.0 } else { ((d[0] * u[0] + d[1] * u[1] + d[2] * u[2]) / uu).clamp(0.0, 1.0) };
    largest(std::array::from_fn(|k| d[k] - t * u[k]))
}

fn mean_color(px: &[u8], owner: &[u8], id: u8) -> Rgba {
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for i in (0..owner.len()).step_by((owner.len() / 200_000).max(1)) {
        if owner[i] == id {
            for c in 0..3 {
                sum[c] += px[i * 4 + c] as u64;
            }
            n += 1;
        }
    }
    let n = n.max(1);
    Rgba::opaque((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8)
}

/// Colours that fill a noticeable part of the picture outside its gradients.
fn colors_outside(px: &[u8], owner: &[u8], rim: &[u8]) -> Vec<Lab> {
    /// Share of the sampled pixels from which a colour counts.
    const SHARE: usize = 2000;
    let mut bins: HashMap<u32, ([u64; 3], u64)> = HashMap::new();
    let mut n = 0;
    for i in (0..owner.len()).step_by((owner.len() / 200_000).max(1)) {
        if owner[i] != 0 || rim[i] != 0 || px[i * 4 + 3] < OPAQUE {
            continue;
        }
        n += 1;
        let p = &px[i * 4..i * 4 + 3];
        let bin = bins.entry((p[0] as u32 >> 3) << 10 | (p[1] as u32 >> 3) << 5 | p[2] as u32 >> 3).or_default();
        for c in 0..3 {
            bin.0[c] += p[c] as u64;
        }
        bin.1 += 1;
    }
    let mut colors: Vec<(u32, Lab)> = bins
        .into_iter()
        .filter(|(_, (_, k))| *k as usize > n / SHARE)
        .map(|(key, (s, k))| (key, Lab::from_rgb((s[0] / k) as u8, (s[1] / k) as u8, (s[2] / k) as u8)))
        .collect();
    colors.sort_unstable_by_key(|c| c.0); // a hash map has no order of its own
    colors.into_iter().map(|c| c.1).collect()
}

/// The stand-in is the average colour, unless a shape on the gradient or a colour elsewhere in the
/// picture is too much like it and would melt into it in the flattened picture. Then the
/// gradient's own colours are tried, and after them any colour: the mildest one, nearest to the
/// average, that keeps clear of all others. (Not simply the farthest: next to a very dark one,
/// JPEG noise weighs far more.)
fn stand_in(gradient: &Gradient, mean: Rgba, beside: &[Lab], outside: &[Lab]) -> Rgba {
    // at least 1 is good
    let clearance = |c: Rgba| -> f64 {
        let lab = Lab::of(c);
        let mut d: Vec<f32> = beside.iter().map(|v| v.dist_sq(&lab)).collect();
        d.sort_unstable_by(f32::total_cmp);
        let near = d.get(d.len() / 20).map_or(1.0, |d| (*d as f64).sqrt() / GOOD_CLEARANCE);
        let far = outside.iter().map(|v| v.dist_sq(&lab)).fold(f32::MAX, f32::min);
        near.min((far as f64).sqrt() / OUTSIDE_CLEARANCE)
    };
    let mut target = mean;
    let mut best = clearance(mean);
    if best >= 1.0 {
        return target;
    }
    let mut attempt = |c: Rgba, best: &mut f64| {
        let d = clearance(c);
        if d > *best {
            *best = d;
            target = c;
        }
    };
    for pair in gradient.stops.windows(2) {
        let (p, s) = (pair[0].color, pair[1].color);
        for q in 0..=4 {
            let mix = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * q / 4) as u8;
            attempt(Rgba::opaque(mix(p.r, s.r), mix(p.g, s.g), mix(p.b, s.b)), &mut best);
        }
    }
    // half the wished-for distance will do before a colour from outside the gradient is worth it
    if best >= 0.5 {
        return target;
    }
    const LEVELS: [u8; 5] = [16, 72, 128, 184, 240];
    let from = Lab::of(mean);
    let mut any: Vec<Rgba> = LEVELS.iter().flat_map(|&r| LEVELS.iter().flat_map(move |&g| LEVELS.iter().map(move |&b| Rgba::opaque(r, g, b)))).collect();
    any.sort_by(|a, b| Lab::of(*a).dist_sq(&from).total_cmp(&Lab::of(*b).dist_sq(&from)));
    for c in any {
        attempt(c, &mut best);
        if best >= 1.0 {
            break;
        }
    }
    target
}
