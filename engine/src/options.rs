#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Style {
    #[default]
    Auto,
    /// Aliased art (flat colours, hard edges): palette taken verbatim when small enough.
    Crisp,
    /// Anti-aliased art: palette inferred from flat areas, fringes excluded.
    Blended,
    /// Continuous-tone input: denoised first, tighter cluster merging.
    Photo,
    /// Scanned line drawings / CAD art: binarized to ink and paper before tracing; never chosen by Auto.
    LineArt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Detail {
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PaletteMode {
    #[default]
    Auto,
    FixedCount,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub palette_mode: PaletteMode,
    /// Upper bound on inferred colours with [`PaletteMode::Auto`].
    pub max_colors: i32,
    /// Exact colour count with [`PaletteMode::FixedCount`].
    pub color_count: i32,
    pub style: Style,
    pub detail: Detail,
    /// Paint smooth colour fades as real gradients instead of bands of flat colour. Automatic
    /// palette only: a fixed number of colours asks for flat fills.
    pub gradients: bool,
    /// `false` emits simplified polygons instead of fitted curves (debugging, inspection).
    pub curve_fitting: bool,
    /// Polygon-mode tolerance; negative: derive from the detail level, 0: exact lattice polygons.
    pub polygon_epsilon: f64,
    pub seed: i32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            palette_mode: PaletteMode::Auto,
            max_colors: 32,
            color_count: 12,
            style: Style::Auto,
            detail: Detail::Medium,
            gradients: true,
            curve_fitting: true,
            polygon_epsilon: -1.0,
            seed: 1,
        }
    }
}

/// Every tuning constant the pipeline actually runs with, resolved from options and image.
#[derive(Clone, Debug, Default)]
pub struct Params {
    pub style: Style,
    pub exact_palette: bool,
    pub exclude_edge_samples: bool,
    /// Upper bound on the palette (automatic), or its size.
    pub max_colors: i32,
    pub merge_clusters: bool,
    /// Oklab distance (black to white is about 1.0).
    pub merge_threshold: f64,
    /// px; smaller regions are absorbed into a neighbour.
    pub min_region_area: i32,
    pub median_prefilter: bool,
    pub noisy: bool,
    /// Continuous-tone input: fringe relabel and noisy treatment are skipped.
    pub textured: bool,
    pub noise_share: f64,
    pub smooth_iterations: i32,
    pub smooth_lambda: f64,
    /// px; largest drift of a boundary point from the raster crack.
    pub smooth_clamp: f64,
    /// Turn between adjacent optimal-polygon edges (lattice) to become a corner.
    pub corner_threshold_deg: f64,
    /// The same turn re-measured on the refined geometry to stay one.
    pub corner_keep_deg: f64,
    /// px; cap on edge refinement along the normal.
    pub subpixel_max_shift: f64,
    /// px; a corner may leave its lattice pin by at most this.
    pub corner_relocate_max_shift: f64,
    /// Flank directions this close to a multiple of 45 degrees snap exactly.
    pub angle_snap_deg: f64,
    /// px squared.
    pub fit_tolerance_sq: f64,
    pub polygon_epsilon: f64,
    pub curve_fitting: bool,
    pub seed: i32,
}
