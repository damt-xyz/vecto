//! Vecto's tracing engine: raw RGBA pixels in, a planar drawing out.

mod bezier;
mod boundary;
mod centerline;
mod chain;
pub mod color;
mod corner;
pub mod document;
mod fades;
pub mod ffi;
pub mod geometry;
pub mod gradient;
mod hairline;
pub mod image;
mod junction;
mod math;
mod memory;
mod netsort;
mod noise;
pub mod number;
pub mod options;
mod palette;
mod pool;
pub mod par;
mod preprocess;
mod regions;
mod scan;
mod segmentation;
mod smalltext;
pub mod svg;
mod tracer;

pub use document::{Document, Trace};
pub use image::{Image, Rgba};
pub use options::Options;
pub use par::{Cancel, Halt};
pub use tracer::{STAGES, trace};

#[cfg(test)]
mod tests;
