//! Interior noise share: how much of the flat area inside regions varies from pixel to pixel.
//!
//! A pixel is interior when it is opaque and every pixel of its 5x5 neighbourhood has its label;
//! it is noisy when the 3x3 range of any channel reaches 3. Clean inputs measure at most 0.0023,
//! small 128 px ones 0.0203, JPEG q55 at least 0.0371. Downscaled text, blurred shadows and
//! dithered gradients also reach that share, so [`edge_block_roughness`] confirms JPEG ringing.

use crate::image::Image;
use crate::par::{self, Cancel, Cancelled};

pub const NOISY_SHARE: f64 = 0.03;

/// Specks smaller than this are absorbed on noisy inputs; the size low detail uses.
pub const NOISY_MIN_REGION_AREA: i32 = 14;

/// Share from which the input is textured (photos, textured art, old scans): there the thin
/// in-between colour bands are real shading, not fringes, and the share is texture, not ringing.
/// Measured: photos 0.96-1.0, an old patent scan 0.56, compressed flat art 0.037-0.28.
pub const TEXTURED_SHARE: f64 = 0.4;

/// Edge-block roughness from which a noise share is confirmed as JPEG ringing. Measured: JPEG
/// q85/q55 0.50-0.95, clean, resampled and dithered inputs at most 0.28.
pub const JPEG_EDGE_BLOCK_SHARE: f64 = 0.4;

fn share(parts: Vec<(i64, i64)>) -> f64 {
    let (all, hit) = parts.into_iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
    if all == 0 { 0.0 } else { hit as f64 / all as f64 }
}

/// Share of interior pixels that are noisy.
pub fn interior_noise_share(img: &Image, labels: &[i32], ct: Cancel) -> Result<f64, Cancelled> {
    let (w, h) = (img.width, img.height);
    let rows = par::map(h, ct, |y| {
        let (mut interior, mut noisy) = (0i64, 0i64);
        for x in 0..w {
            if labels[y * w + x] >= 0 && is_interior(labels, w, h, x, y) {
                interior += 1;
                noisy += (range3(&img.pixels, w, h, x, y) >= 3) as i64;
            }
        }
        (interior, noisy)
    })?;
    Ok(share(rows))
}

/// Share of the interior pixels in 8x8 blocks (aligned like JPEG's grid) that contain a label
/// change, which are rough: 3x3 range and 4-neighbour Laplacian both at least 3. JPEG quantisation
/// rings across the whole block of an edge; smooth gradients have a low Laplacian, dithering a low
/// range, and softness from resampling decays with distance from the edge.
pub fn edge_block_roughness(img: &Image, labels: &[i32], ct: Cancel) -> Result<f64, Cancelled> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let rows = par::map(h.div_ceil(8), ct, |br| {
        let (mut interior, mut rough) = (0i64, 0i64);
        let (y0, y1) = (br * 8, h.min(br * 8 + 8));
        for x0 in (0..w).step_by(8) {
            let x1 = w.min(x0 + 8);
            let first = labels[y0 * w + x0];
            if (y0..y1).all(|y| labels[y * w + x0..y * w + x1].iter().all(|&l| l == first)) {
                continue;
            }
            for y in y0.max(1)..y1.min(h - 1) {
                for x in x0.max(1)..x1.min(w - 1) {
                    if labels[y * w + x] < 0 || !is_interior(labels, w, h, x, y) {
                        continue;
                    }
                    interior += 1;
                    if range3(px, w, h, x, y) < 3 {
                        continue;
                    }
                    let pc = (y * w + x) * 4;
                    let lap = |c: usize| {
                        let v = |i: usize| px[i + c] as i32;
                        (4 * v(pc) - v(pc - 4) - v(pc + 4) - v(pc - w * 4) - v(pc + w * 4)).abs()
                    };
                    if lap(0).max(lap(1)).max(lap(2)) >= 3 {
                        rough += 1;
                    }
                }
            }
        }
        (interior, rough)
    })?;
    Ok(share(rows))
}

/// True when every pixel of the 5x5 neighbourhood (clipped at the border) has the label at (x, y).
#[inline]
fn is_interior(labels: &[i32], w: usize, h: usize, x: usize, y: usize) -> bool {
    let c = labels[y * w + x];
    let (x0, x1) = (x.saturating_sub(2), (x + 2).min(w - 1));
    (y.saturating_sub(2)..=(y + 2).min(h - 1)).all(|ny| labels[ny * w + x0..=ny * w + x1].iter().all(|&l| l == c))
}

/// Largest per-channel range of the 3x3 neighbourhood, clipped at the border.
#[inline]
fn range3(px: &[u8], w: usize, h: usize, x: usize, y: usize) -> i32 {
    let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
    let (x0, x1) = (x.saturating_sub(1), (x + 1).min(w - 1));
    for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for p in px[(ny * w + x0) * 4..(ny * w + x1 + 1) * 4].chunks_exact(4) {
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
    }
    (0..3).map(|c| hi[c] as i32 - lo[c] as i32).max().unwrap_or(0)
}
