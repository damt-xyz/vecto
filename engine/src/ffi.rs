//! The C interface the .NET app and command line use (`Vecto.Core/NativeEngine.cs`).
//!
//! One call traces a picture and returns one block of little-endian bytes the caller reads and
//! gives back. [`FORMAT`] changes whenever that layout or [`RawOptions`] does; both sides check it,
//! so a stale library fails with a message instead of garbage.

use crate::document::Trace;
use crate::image::{Image, Rgba};
use crate::options::{Detail, Options, PaletteMode, Style};
use crate::par::{Cancel, Halt};
use crate::tracer;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicBool;

pub const FORMAT: u32 = 2;

const OK: i32 = 0;
const CANCELLED: i32 = 1;
const INVALID: i32 = 2;
/// A bug in the engine; the block holds the message.
const FAILED: i32 = 3;
const OUT_OF_MEMORY: i32 = 4;

#[repr(C)]
pub struct RawOptions {
    pub palette_mode: i32,
    pub max_colors: i32,
    pub color_count: i32,
    pub style: i32,
    pub detail: i32,
    pub gradients: i32,
    pub curve_fitting: i32,
    pub seed: i32,
    pub polygon_epsilon: f64,
}

/// Called on the tracing thread with the number of the stage that starts and the share done.
type RawProgress = Option<unsafe extern "C" fn(stage: i32, done: f64, context: *mut c_void)>;

/// A block of bytes owned by the engine; give it back with [`vecto_free`].
#[repr(C)]
pub struct Block {
    pub data: *mut u8,
    pub len: usize,
    pub capacity: usize,
}

impl Block {
    fn new(bytes: Vec<u8>) -> Block {
        let mut b = std::mem::ManuallyDrop::new(bytes);
        Block { data: b.as_mut_ptr(), len: b.len(), capacity: b.capacity() }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn vecto_format() -> u32 {
    FORMAT
}

/// Traces an RGBA picture. Returns 0 and fills `out`, or 1 when `cancel` became non-zero, 2 for
/// arguments that make no sense, 3 for an internal error (`out` then holds its message as UTF-8), 4
/// when the memory ran out.
///
/// # Safety
/// `pixels` must point to `width * height * 4` bytes, `options` to a [`RawOptions`], `cancel` to a
/// byte that stays valid during the call or be null, and `out` to a writable [`Block`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vecto_trace(
    pixels: *const u8,
    width: i32,
    height: i32,
    options: *const RawOptions,
    cancel: *const u8,
    progress: RawProgress,
    context: *mut c_void,
    out: *mut Block,
) -> i32 {
    if pixels.is_null() || options.is_null() || out.is_null() || width < 1 || height < 1 {
        return INVALID;
    }
    let (w, h) = (width as usize, height as usize);
    let Some(bytes) = w.checked_mul(h).and_then(|n| n.checked_mul(4)).filter(|&n| n <= isize::MAX as usize) else {
        return INVALID;
    };
    // SAFETY: the caller promises these pointers and sizes
    let (pixels, options) = unsafe { (std::slice::from_raw_parts(pixels, bytes), &*options) };
    let Some(options) = read_options(options) else { return INVALID };
    // SAFETY: AtomicBool has the layout of a byte; the caller writes only 0 or 1 to it
    let cancel = if cancel.is_null() { Cancel::never() } else { Cancel(unsafe { &*cancel.cast::<AtomicBool>() }) };
    let context = Context(context);
    let report = |stage: &str, done: f64| {
        let context = &context;
        if let Some(f) = progress {
            let stage = tracer::STAGES.iter().position(|s| *s == stage).map_or(-1, |i| i as i32);
            // SAFETY: the caller's own function and context, called on the caller's thread
            unsafe { f(stage, done, context.0) };
        }
    };
    let run = || {
        let mut copy = Vec::new();
        copy.try_reserve_exact(bytes).map_err(|_| Halt::OutOfMemory)?;
        copy.extend_from_slice(pixels);
        let image = Image { width: w, height: h, pixels: copy };
        tracer::trace(&image, &options, cancel, Some(&report)).and_then(|t| encode(&t))
    };
    let (code, block) = match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(bytes)) => (OK, bytes),
        Ok(Err(Halt::Cancelled)) => return CANCELLED,
        Ok(Err(Halt::OutOfMemory)) => return OUT_OF_MEMORY,
        Err(panic) => {
            let text = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
            (FAILED, text.unwrap_or_else(|| "unknown error".into()).into_bytes())
        }
    };
    // SAFETY: checked for null above; writable by contract
    unsafe { out.write(Block::new(block)) };
    code
}

/// Gives a block back.
///
/// # Safety
/// `block` must come from [`vecto_trace`] and be freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vecto_free(block: Block) {
    if !block.data.is_null() {
        // SAFETY: these are the parts of the vector taken apart in Block::new
        drop(unsafe { Vec::from_raw_parts(block.data, block.len, block.capacity) });
    }
}

struct Context(*mut c_void);
// SAFETY: only handed back to the caller's function, on the thread that called vecto_trace
unsafe impl Sync for Context {}

fn read_options(o: &RawOptions) -> Option<Options> {
    Some(Options {
        palette_mode: *[PaletteMode::Auto, PaletteMode::FixedCount].get(o.palette_mode as usize)?,
        max_colors: o.max_colors,
        color_count: o.color_count,
        style: *[Style::Auto, Style::Crisp, Style::Blended, Style::Photo, Style::LineArt].get(o.style as usize)?,
        detail: *[Detail::Low, Detail::Medium, Detail::High].get(o.detail as usize)?,
        gradients: o.gradients != 0,
        curve_fitting: o.curve_fitting != 0,
        polygon_epsilon: o.polygon_epsilon,
        seed: o.seed,
    })
}

struct Writer(Vec<u8>);

impl Writer {
    fn int(&mut self, v: usize) {
        self.0.extend((v as i32).to_le_bytes());
    }
    fn num(&mut self, v: f64) {
        self.0.extend(v.to_le_bytes());
    }
    fn flag(&mut self, v: bool) {
        self.int(v as usize);
    }
    fn color(&mut self, c: Rgba) {
        self.0.extend([c.r, c.g, c.b, c.a]);
    }
    fn curves(&mut self, segs: &[crate::geometry::Cubic]) {
        self.int(segs.len());
        for s in segs {
            for p in [s.p0, s.p1, s.p2, s.p3] {
                self.num(p.x);
                self.num(p.y);
            }
        }
    }
}

/// Everything the caller shows or saves, in the order `NativeEngine.Read` expects.
fn encode(t: &Trace) -> Result<Vec<u8>, Halt> {
    let (doc, d, p) = (&t.document, &t.diagnostics, &t.diagnostics.params);
    let curves = doc.regions.iter().flat_map(|r| &r.loops).chain(doc.strokes.iter().map(|s| &s.segments));
    let curves: usize = curves.map(|c| 4 + 64 * c.len()).sum();
    let mut bytes = Vec::new();
    let size = curves + t.labels.len() * 4 + doc.regions.len() * 12 + doc.strokes.len() * 80 + doc.palette.len() * 200 + 1024;
    bytes.try_reserve_exact(size).map_err(|_| Halt::OutOfMemory)?;
    let mut w = Writer(bytes);
    w.int(doc.width);
    w.int(doc.height);

    w.int(doc.palette.len());
    for e in &doc.palette {
        w.color(e.color);
        w.int(e.pixel_count as usize);
        w.flag(e.gradient.is_some());
        if let Some(g) = &e.gradient {
            w.flag(g.radial);
            for v in [g.start.x, g.start.y, g.end.x, g.end.y, g.radius_x, g.radius_y] {
                w.num(v);
            }
            w.int(g.stops.len());
            for s in &g.stops {
                w.num(s.offset);
                w.color(s.color);
            }
        }
    }
    w.int(doc.regions.len());
    for r in &doc.regions {
        w.int(r.palette_index);
        w.int(r.area as usize);
        w.int(r.loops.len());
        r.loops.iter().for_each(|l| w.curves(l));
    }
    w.int(doc.strokes.len());
    for s in &doc.strokes {
        w.int(s.palette_index);
        w.num(s.width);
        w.flag(s.closed);
        w.curves(&s.segments);
        let pattern = s.dash.as_ref().map_or(&[][..], |d| &d.pattern);
        w.int(pattern.len());
        pattern.iter().for_each(|&v| w.num(v));
        w.num(s.dash.as_ref().map_or(0.0, |d| d.offset));
    }

    for v in [d.text_rows, d.gradient_count, d.chain_count, d.node_count] {
        w.int(v);
    }
    for v in [d.palette_ms, d.segment_ms, d.boundary_ms, d.fit_ms, d.total_ms] {
        w.int(v as usize);
    }
    w.int(p.style as usize);
    w.int(p.max_colors as usize);
    w.int(p.min_region_area as usize);
    w.int(p.smooth_iterations as usize);
    w.int(p.seed as usize);
    for v in [p.exact_palette, p.exclude_edge_samples, p.merge_clusters, p.median_prefilter, p.noisy, p.textured, p.curve_fitting] {
        w.flag(v);
    }
    for v in [
        p.merge_threshold,
        p.noise_share,
        p.smooth_lambda,
        p.smooth_clamp,
        p.corner_threshold_deg,
        p.corner_keep_deg,
        p.subpixel_max_shift,
        p.corner_relocate_max_shift,
        p.angle_snap_deg,
        p.fit_tolerance_sq,
        p.polygon_epsilon,
    ] {
        w.num(v);
    }
    w.0.extend(t.labels.iter().flat_map(|l| l.to_le_bytes()));
    Ok(w.0)
}
