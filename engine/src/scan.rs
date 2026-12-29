//! Preprocessing for scanned line drawings and CAD art: how dark the ink is on its paper, and the
//! two-colour ink and paper raster the regions are found in, with bridged diagonal contacts.

use crate::geometry::Vec2;
use crate::image::{Image, Rgba};
use crate::math;
use crate::par::{self, Cancel, Halt};

/// Ink fainter than this is measured against it, so stains and noise do not count as ink.
const FAINT: f32 = 0.5;
/// How far (px) a pixel looks for the ink it belongs to.
const REACH: usize = 3;

/// Darkness per pixel: 0 is the paper around it, 1 the darkest ink of the sheet.
pub struct Tone {
    pub w: usize,
    pub h: usize,
    pub dark: Vec<f32>,
}

impl Tone {
    /// Paper is estimated in blocks, so uneven light and yellowed corners do not count as ink.
    pub fn new(img: &Image, ct: Cancel) -> Result<Tone, Halt> {
        const BLOCK: usize = 32;
        let (w, h) = (img.width, img.height);
        let lum: Vec<u8> = img
            .pixels
            .chunks_exact(4)
            .map(|p| {
                let l = 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
                (255.0 + (l - 255.0) * p[3] as f64 / 255.0).round_ties_even() as u8
            })
            .collect();
        let mut all = [0usize; 256];
        for &l in &lum {
            all[l as usize] += 1;
        }
        let share = |hist: &[usize; 256], part: f64| {
            let (want, mut n) = ((hist.iter().sum::<usize>() as f64 * part) as usize, 0);
            hist.iter().position(|&c| {
                n += c;
                n > want
            })
        };
        let ink = share(&all, 0.005).unwrap_or(0) as f64;
        let (bw, bh) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
        let mut light = par::map(bw * bh, ct, |b| {
            let (x0, y0) = (b % bw * BLOCK, b / bw * BLOCK);
            let mut hist = [0usize; 256];
            for y in y0..(y0 + BLOCK).min(h) {
                for &l in &lum[y * w + x0..y * w + (x0 + BLOCK).min(w)] {
                    hist[l as usize] += 1;
                }
            }
            share(&hist, 0.65).unwrap_or(255) as f64
        })?;
        let around = |values: &[f64], b: usize| {
            let (x, y) = (b % bw, b / bw);
            let mut v = Vec::with_capacity(9);
            for yy in y.saturating_sub(1)..=(y + 1).min(bh - 1) {
                v.extend_from_slice(&values[yy * bw + x.saturating_sub(1)..=yy * bw + (x + 1).min(bw - 1)]);
            }
            v
        };
        // A block full of ink is much darker than the ones around it and gets their paper, from the
        // rim of a solid inwards; paper that light falls on unevenly changes little by little.
        for _ in 0..bw + bh {
            let filled: Vec<f64> = (0..bw * bh)
                .map(|b| {
                    let most = around(&light, b).into_iter().fold(0.0, math::max);
                    if light[b] < 0.6 * most { most } else { light[b] }
                })
                .collect();
            if filled == light {
                break;
            }
            light = filled;
        }
        // an even black sheet
        let light: Vec<f64> = light.into_iter().map(|l| if l < 90.0 { 255.0 } else { l }).collect();
        let light: Vec<f64> = (0..bw * bh)
            .map(|b| {
                // evened out over neighbours on opposite sides, so a slope stays a slope at the rim
                let (x, y) = (b % bw, b / bw);
                let (mut sum, mut n) = (light[b], 1.0);
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, bh)] {
                    // the last one is the other diagonal: one row up instead of down
                    let (up, down) = if dy == bh { (y + 1, y.wrapping_sub(1)) } else { (y.wrapping_sub(dy), y + dy) };
                    let (left, right) = (x.wrapping_sub(dx), x + dx);
                    if up < bh && down < bh && left < bw && right < bw {
                        sum += light[up * bw + left] + light[down * bw + right];
                        n += 2.0;
                    }
                }
                sum / n
            })
            .collect();
        let mut dark = vec![0f32; w * h];
        par::rows(&mut dark, w, ct, |y, row| {
            let fy = ((y as f64 + 0.5) / BLOCK as f64 - 0.5).clamp(0.0, (bh - 1) as f64);
            let (y0, ty) = (fy as usize, fy - fy.floor());
            let y1 = (y0 + 1).min(bh - 1);
            for (x, d) in row.iter_mut().enumerate() {
                let fx = ((x as f64 + 0.5) / BLOCK as f64 - 0.5).clamp(0.0, (bw - 1) as f64);
                let (x0, tx) = (fx as usize, fx - fx.floor());
                let x1 = (x0 + 1).min(bw - 1);
                let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
                let paper = mix(mix(light[y0 * bw + x0], light[y0 * bw + x1], tx), mix(light[y1 * bw + x0], light[y1 * bw + x1], tx), ty);
                *d = math::max(0.0, (paper - lum[y * w + x] as f64) / math::max(paper - ink, 40.0)) as f32;
            }
        })?;
        Ok(Tone { w, h, dark })
    }

    /// Darkness between pixel centres; paper outside the sheet.
    pub fn at(&self, p: Vec2) -> f64 {
        let (x, y) = (p.x - 0.5, p.y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let get = |dx: i64, dy: i64| {
            let (x, y) = (x0 as i64 + dx, y0 as i64 + dy);
            if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 { 0.0 } else { self.dark[y as usize * self.w + x as usize] as f64 }
        };
        (get(0, 0) * (1.0 - tx) + get(1, 0) * tx) * (1.0 - ty) + (get(0, 1) * (1.0 - tx) + get(1, 1) * tx) * ty
    }

    /// The ink as a grey picture in which every line is black in its middle and half as dark at its
    /// edge, however faint, thin or blurred it is.
    pub fn grey(&self, ct: Cancel) -> Result<Image, Halt> {
        let (w, h) = (self.w, self.h);
        let mut wide = vec![0f32; w * h];
        par::rows(&mut wide, w, ct, |y, row| {
            let src = &self.dark[y * w..(y + 1) * w];
            for (x, o) in row.iter_mut().enumerate() {
                *o = src[x.saturating_sub(REACH)..=(x + REACH).min(w - 1)].iter().fold(0.0, |a: f32, &b| a.max(b));
            }
        })?;
        let mut out = Image::blank(w, h);
        par::rows(&mut out.pixels, w * 4, ct, |y, row| {
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let peak = (y.saturating_sub(REACH)..=(y + REACH).min(h - 1)).fold(FAINT, |a, yy| a.max(wide[yy * w + x]));
                let v = 255 - (self.dark[y * w + x] / peak * 255.0 + 0.5) as u8;
                p.copy_from_slice(&[v, v, v, 255]);
            }
        })?;
        Ok(out)
    }
}

/// The line-art front end: a two-colour opaque raster the standard pipeline then traces.
pub fn to_ink_paper(grey: &Image) -> Image {
    let (w, h) = (grey.width, grey.height);
    let mut ink: Vec<bool> = grey.pixels.chunks_exact(4).map(|p| p[0] < 128).collect();
    bridge_diagonal_contacts(&mut ink, w, h);
    let mut img = Image::blank(w, h);
    for (i, &ink) in ink.iter().enumerate() {
        let v = if ink { 0 } else { 255 };
        img.set(i % w, i / w, Rgba::opaque(v, v, v));
    }
    img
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
