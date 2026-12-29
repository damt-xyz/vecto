//! The door for web pages: WebAssembly calls that take pixels and return the finished SVG. Runs in
//! a worker on one thread; to cancel, the page ends the worker.

use crate::image::Image;
use crate::options::{Detail, Options, PaletteMode, Style};
use crate::par::Cancel;
use crate::{svg, tracer};

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// Number of the stage that starts, and the share of the work done.
    safe fn progress(stage: i32, done: f64);
}

/// The last drawing; the page reads it before the next call.
#[repr(C)]
pub struct Drawing {
    svg: *const u8,
    svg_len: usize,
    regions: usize,
    nodes: usize,
    /// Colours as R, G, B, 0 = plain or 1 = gradient, largest area first.
    colors: *const u8,
    color_count: usize,
}

/// Memory for the picture: `width * height * 4` bytes, RGBA. [`vecto_draw`] gives it back.
#[unsafe(no_mangle)]
pub extern "C" fn vecto_pixels(width: usize, height: usize) -> *mut u8 {
    let mut pixels = Vec::<u8>::new();
    if pixels.try_reserve_exact(width * height * 4).is_err() {
        return std::ptr::null_mut();
    }
    std::mem::ManuallyDrop::new(pixels).as_mut_ptr()
}

/// Traces the picture written to `pixels`. `colors` is a fixed number of colours, or 0 for
/// automatic. Null when the trace did not work out. The result stays in memory: a page uses a new
/// module, or a new worker, now and then.
///
/// # Safety
/// `pixels` must come from [`vecto_pixels`] with the same size, and be used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vecto_draw(pixels: *mut u8, width: usize, height: usize, style: usize, detail: usize, colors: i32, gradients: i32) -> *const Drawing {
    let bytes = width * height * 4;
    // SAFETY: the parts of the vector made in vecto_pixels, filled by the page
    let image = Image { width, height, pixels: unsafe { Vec::from_raw_parts(pixels, bytes, bytes) } };
    let options = Options {
        style: *[Style::Auto, Style::Crisp, Style::Blended, Style::Photo, Style::LineArt].get(style).unwrap_or(&Style::Auto),
        detail: *[Detail::Low, Detail::Medium, Detail::High].get(detail).unwrap_or(&Detail::Medium),
        palette_mode: if colors > 0 { PaletteMode::FixedCount } else { PaletteMode::Auto },
        color_count: colors.max(1),
        gradients: gradients != 0,
        ..Options::default()
    };
    let report = |stage: &str, done: f64| progress(tracer::STAGES.iter().position(|s| *s == stage).map_or(-1, |i| i as i32), done);
    let Ok(t) = tracer::trace(&image, &options, Cancel::never(), Some(&report)) else { return std::ptr::null() };
    drop(image);
    let svg = svg::write(&t.document).into_bytes().leak();
    let mut palette: Vec<_> = t.document.palette.iter().collect();
    palette.sort_by_key(|e| std::cmp::Reverse(e.pixel_count));
    let colors: Vec<u8> = palette.iter().flat_map(|e| [e.color.r, e.color.g, e.color.b, e.gradient.is_some() as u8]).collect();
    let color_count = palette.len();
    Box::leak(Box::new(Drawing {
        svg: svg.as_ptr(),
        svg_len: svg.len(),
        regions: t.document.regions.len(),
        nodes: t.diagnostics.node_count,
        colors: colors.leak().as_ptr(),
        color_count,
    }))
}
