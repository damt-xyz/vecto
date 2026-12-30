//! Interior noise share: how much of the flat area inside regions varies from pixel to pixel.
//!
//! A pixel is interior when it is opaque and every pixel of its 5x5 neighbourhood has its label;
//! it is noisy when the 3x3 range of any channel reaches 3. Clean inputs measure at most 0.0023,
//! small 128 px ones 0.0203, JPEG q55 at least 0.0371. Downscaled text, blurred shadows and
//! dithered gradients also reach that share, so [`edge_block_roughness`] confirms JPEG ringing.

use crate::image::Image;
use crate::par::{self, Cancel, Halt};
use crate::regions;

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
pub fn interior_noise_share(img: &Image, labels: &[i32], ct: Cancel) -> Result<f64, Halt> {
    let (w, h) = (img.width, img.height);
    let rows = par::map(h, ct, |y| {
        let inside = regions::even(labels, w, h, y, 2);
        let rough = rough_pixels(&img.pixels, w, h, y);
        let (mut interior, mut noisy) = (0i64, 0i64);
        for ((&l, &i), &r) in labels[y * w..(y + 1) * w].iter().zip(&inside).zip(&rough) {
            let i = i & (l >= 0) as u8;
            interior += i as i64;
            noisy += (i & r) as i64;
        }
        (interior, noisy)
    })?;
    Ok(share(rows))
}

/// Share of the interior pixels in 8x8 blocks (aligned like JPEG's grid) that contain a label
/// change, which are rough: 3x3 range and 4-neighbour Laplacian both at least 3. JPEG quantisation
/// rings across the whole block of an edge; smooth gradients have a low Laplacian, dithering a low
/// range, and softness from resampling decays with distance from the edge.
pub fn edge_block_roughness(img: &Image, labels: &[i32], ct: Cancel) -> Result<f64, Halt> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let rows = par::map(h.div_ceil(8), ct, |br| {
        let (mut interior, mut rough) = (0i64, 0i64);
        let (y0, y1) = (br * 8, h.min(br * 8 + 8));
        let inside: Vec<Vec<u8>> = (y0..y1).map(|y| regions::even(labels, w, h, y, 2)).collect();
        let ranges: Vec<Vec<u8>> = (y0..y1).map(|y| rough_pixels(px, w, h, y)).collect();
        for x0 in (0..w).step_by(8) {
            let x1 = w.min(x0 + 8);
            let first = labels[y0 * w + x0];
            if (y0..y1).all(|y| labels[y * w + x0..y * w + x1].iter().all(|&l| l == first)) {
                continue;
            }
            for y in y0.max(1)..y1.min(h - 1) {
                for x in x0.max(1)..x1.min(w - 1) {
                    if labels[y * w + x] < 0 || inside[y - y0][x] == 0 {
                        continue;
                    }
                    interior += 1;
                    if ranges[y - y0][x] == 0 {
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

/// Per pixel of row `y`: 1 where any channel's range over the 3x3 neighbourhood, clipped at the
/// border, reaches 3. Whole rows at a time, which the processor does 16 bytes at once.
fn rough_pixels(px: &[u8], w: usize, h: usize, y: usize) -> Vec<u8> {
    let line = |y: usize| &px[y * w * 4..(y + 1) * w * 4];
    // darkest and lightest of the three rows, with a neutral pixel at either end
    let (mut lo, mut hi) = (vec![255u8; (w + 2) * 4], vec![0u8; (w + 2) * 4]);
    for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for ((l, m), &v) in lo[4..].iter_mut().zip(&mut hi[4..]).zip(line(ny)) {
            *l = (*l).min(v);
            *m = (*m).max(v);
        }
    }
    let wide: Vec<u8> = (lo.iter().zip(&lo[4..]).zip(&lo[8..]).map(|((a, b), c)| *a.min(b).min(c)))
        .zip(hi.iter().zip(&hi[4..]).zip(&hi[8..]).map(|((a, b), c)| *a.max(b).max(c)))
        .map(|(l, m)| (m - l >= 3) as u8)
        .collect();
    wide.chunks_exact(4).map(|c| c[0] | c[1] | c[2]).collect()
}
