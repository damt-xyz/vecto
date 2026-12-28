//! Preprocessing for scanned line drawings and CAD art: luminance, Sauvola adaptive threshold,
//! two-colour ink and paper raster, bridged diagonal contacts.

use crate::image::{Image, Rgba};
use crate::math;
use crate::par::{self, Cancel, Cancelled};
use crate::segmentation::OPAQUE;

/// Side of the Sauvola window (odd). It must comfortably exceed the widest expected stroke so a
/// stroke never dominates its own local statistics and erases itself; 31 px is about 2.6 mm of a
/// 300 DPI scan, safe for strokes up to about 10 px.
const WINDOW: usize = 31;
/// Sauvola sensitivity: lower means more ink. Tuned on the CAD-scan benchmark: the blurred halo
/// around a stroke must stay paper while the centre of a 1-px stroke stays ink (precision and
/// recall 0.97 each). Below about 0.34 halos widen every stroke by a pixel, above about 0.45
/// faint 1-px strokes dissolve.
const SENSITIVITY: f64 = 0.42;
/// Normalises the local standard deviation against the 8-bit range.
const DEVIATION_RANGE: f64 = 128.0;
/// A pixel below this luminance is ink regardless of the local threshold: inside a solid black
/// mark wider than the window every window is uniformly dark, the threshold collapses to about 0
/// and the mark's interior would turn into paper.
const SOLID_INK_FLOOR: f64 = 31.0;

/// The line-art front end: a two-colour opaque raster the standard pipeline then traces.
pub fn to_ink_paper(src: &Image, ct: Cancel) -> Result<Image, Cancelled> {
    let (w, h) = (src.width, src.height);
    let mut ink = ink_mask(src, ct)?;
    bridge_diagonal_contacts(&mut ink, w, h);
    let mut img = Image::blank(w, h);
    for (i, &ink) in ink.iter().enumerate() {
        let v = if ink { 0 } else { 255 };
        img.set(i % w, i / w, Rgba::opaque(v, v, v));
    }
    Ok(img)
}

/// Rec.601 luminance per pixel; transparent pixels count as paper.
fn luminance(src: &Image) -> Vec<u8> {
    let value = |p: &[u8]| {
        if p[3] < OPAQUE { 255 } else { (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64).round_ties_even() as u8 }
    };
    src.pixels.chunks_exact(4).map(value).collect()
}

/// Sauvola thresholding via integral images: a pixel is ink when its luminance is below
/// `m * (1 + k * (d / R - 1))` with the mean and deviation over the local window. Local statistics
/// make it immune to the uneven lighting that defeats any global threshold.
pub fn ink_mask(src: &Image, ct: Cancel) -> Result<Vec<bool>, Cancelled> {
    let (w, h) = (src.width, src.height);
    let lum = luminance(src);
    // integral images of the values and their squares, with a zero row and column in front
    let stride = w + 1;
    let mut sum = vec![(0i64, 0i64); stride * (h + 1)];
    for y in 0..h {
        let mut row = (0, 0);
        for x in 0..w {
            let v = lum[y * w + x] as i64;
            row = (row.0 + v, row.1 + v * v);
            let up = sum[y * stride + x + 1];
            sum[(y + 1) * stride + x + 1] = (up.0 + row.0, up.1 + row.1);
        }
    }
    let r = WINDOW / 2;
    let mut ink = vec![false; w * h];
    par::rows(&mut ink, w, ct, |y, row| {
        let (y0, y1) = (y.saturating_sub(r), (y + r).min(h - 1));
        for (x, ink) in row.iter_mut().enumerate() {
            let (x0, x1) = (x.saturating_sub(r), (x + r).min(w - 1));
            let n = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64;
            let (a, b) = (sum[(y1 + 1) * stride + x1 + 1], sum[y0 * stride + x1 + 1]);
            let (c, d) = (sum[(y1 + 1) * stride + x0], sum[y0 * stride + x0]);
            let mean = (a.0 - b.0 - c.0 + d.0) as f64 / n;
            let variance = math::max(0.0, (a.1 - b.1 - c.1 + d.1) as f64 / n - mean * mean);
            let t = math::max(mean * (1.0 + SENSITIVITY * (variance.sqrt() / DEVIATION_RANGE - 1.0)), SOLID_INK_FLOOR);
            *ink = (lum[y * w + x] as f64) < t;
        }
    })?;
    Ok(ink)
}

/// In every 2x2 block whose ink pixels touch only corner to corner, one of the two paper pixels
/// becomes ink (the one with more ink neighbours, the first on a tie). Without this, 4-connected
/// labelling splits a 1-px diagonal stroke into runs that small-region absorption then deletes.
/// Bridges are collected from a snapshot, so the pass does not depend on order.
pub fn bridge_diagonal_contacts(ink: &mut [bool], w: usize, h: usize) {
    let neighbours = |p: usize| {
        let (x, y) = (p % w, p / w);
        (x > 0 && ink[p - 1]) as u8 + (x < w - 1 && ink[p + 1]) as u8 + (y > 0 && ink[p - w]) as u8 + (y < h - 1 && ink[p + w]) as u8
    };
    let mut bridges = Vec::new();
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let i = y * w + x;
            let (tl, tr, bl, br) = (ink[i], ink[i + 1], ink[i + w], ink[i + w + 1]);
            if tl && br && !tr && !bl {
                bridges.push(if neighbours(i + 1) >= neighbours(i + w) { i + 1 } else { i + w });
            } else if tr && bl && !tl && !br {
                bridges.push(if neighbours(i) >= neighbours(i + w + 1) { i } else { i + w + 1 });
            }
        }
    }
    for b in bridges {
        ink[b] = true;
    }
}
