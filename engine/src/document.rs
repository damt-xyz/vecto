//! What a trace returns.

use crate::centerline::dashes::Dash;
use crate::geometry::Cubic;
use crate::gradient::Gradient;
use crate::image::Rgba;
use crate::options::Params;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct PaletteEntry {
    pub color: Rgba,
    pub pixel_count: i32,
    /// When set, regions of this entry are painted with it; `color` is then its average.
    pub gradient: Option<Arc<Gradient>>,
    /// A colour that fills whole areas of the picture, exactly as it is there.
    pub solid: bool,
}

#[derive(Clone, Debug)]
pub struct RegionPath {
    pub palette_index: usize,
    /// Exact pixel count of the region.
    pub area: i32,
    /// Outer boundary and holes; holes wind the other way, so nonzero fill renders correctly.
    pub loops: Vec<Vec<Cubic>>,
}

/// A stroked centreline (line-art mode).
#[derive(Clone, Debug)]
pub struct StrokePath {
    pub palette_index: usize,
    pub width: f64,
    pub closed: bool,
    pub segments: Vec<Cubic>,
    /// Dashed: the pattern for a pen with round ends.
    pub dash: Option<Dash>,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub width: usize,
    pub height: usize,
    pub palette: Vec<PaletteEntry>,
    /// Largest area first, so backgrounds paint below details in any renderer.
    pub regions: Vec<RegionPath>,
    /// Painted after the fills.
    pub strokes: Vec<StrokePath>,
}

#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    pub params: Params,
    /// Small-text rows traced on their own finer lattice.
    pub text_rows: usize,
    pub gradient_count: usize,
    pub chain_count: usize,
    pub node_count: usize,
    pub palette_ms: u64,
    pub segment_ms: u64,
    pub boundary_ms: u64,
    pub fit_ms: u64,
    pub total_ms: u64,
}

#[derive(Clone, Debug)]
pub struct Trace {
    pub document: Document,
    /// Palette index per pixel, -1 = transparent.
    pub labels: Vec<i32>,
    pub diagnostics: Diagnostics,
}
