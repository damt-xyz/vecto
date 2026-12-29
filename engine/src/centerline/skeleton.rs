//! Distance transform, medial-axis ridge and stroke widths.

use crate::geometry::{Vec2, v2};

/// The sheet's ink and everything measured on it, one entry per pixel.
pub struct Sheet {
    pub w: usize,
    pub h: usize,
    /// 4-connected ink component, -1 = paper.
    pub comp: Vec<i32>,
    /// Squared distance to the nearest paper pixel; 0 on paper.
    pub dt: Vec<i32>,
    pub skel: Vec<bool>,
    /// Stroke width measured at a skeleton pixel; 0 elsewhere.
    pub width: Vec<f64>,
}

impl Sheet {
    pub fn new(comp: Vec<i32>, w: usize, h: usize) -> Sheet {
        let dt = distance_sq(&comp, w, h);
        let mut s = Sheet { w, h, comp, dt, skel: Vec::new(), width: vec![0.0; w * h] };
        s.skel = s.ridge();
        for i in 0..w * h {
            if s.skel[i] {
                s.width[i] = s.measure(i);
            }
        }
        s
    }

    /// Centre of a pixel.
    #[inline]
    pub fn center(&self, q: usize) -> Vec2 {
        v2((q % self.w) as f64 + 0.5, (q / self.w) as f64 + 0.5)
    }

    /// Component at a point; -1 for paper and outside the sheet.
    #[inline]
    pub fn id_at(&self, p: Vec2) -> i32 {
        if p.x >= 0.0 && p.y >= 0.0 && p.x < self.w as f64 && p.y < self.h as f64 {
            self.comp[p.y as usize * self.w + p.x as usize]
        } else {
            -1
        }
    }

    /// The up to eight pixels around one, in reading order.
    #[inline]
    pub fn around(&self, p: usize) -> impl Iterator<Item = usize> + use<> {
        let (w, h) = (self.w as i32, self.h as i32);
        let (x, y) = (p as i32 % w, p as i32 / w);
        const D: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
        D.into_iter().filter_map(move |(dx, dy)| {
            let (xx, yy) = (x + dx, y + dy);
            (xx >= 0 && yy >= 0 && xx < w && yy < h).then_some((yy * w + xx) as usize)
        })
    }

    /// Twice the distance, minus one, measures to the paper pixels' centres, which is exact for odd
    /// widths; a twin row makes the width even, and the centre line runs between the two rows.
    pub fn measure(&self, i: usize) -> f64 {
        let width = 2.0 * (self.dt[i] as f64).sqrt() - 1.0;
        if self.twin(i).is_some() { width + 1.0 } else { width }
    }

    /// Width at a pixel, from its distance alone where the ridge has no sample.
    #[inline]
    pub fn local_width(&self, i: usize) -> f64 {
        if self.width[i] > 0.0 { self.width[i] } else { 2.0 * (self.dt[i] as f64).sqrt() - 1.0 }
    }

    /// The twin row pixel of an even-width stroke: a 4-neighbour that is ink, not skeleton, with
    /// equal distance, and itself part of a parallel row: it has an equal ink partner besides this
    /// pixel, or equal ink on both sides along the row. So thin diagonals and curves, whose
    /// cleanup leaves lone equal pixels, keep their true width instead of doubling.
    pub fn twin(&self, i: usize) -> Option<usize> {
        let (w, h) = (self.w as i32, self.h as i32);
        let (x, y) = (i as i32 % w, i as i32 / w);
        let d = self.dt[i];
        let ink = |x: i32, y: i32| -> Option<usize> {
            if x < 0 || y < 0 || x >= w || y >= h {
                return None;
            }
            let q = (y * w + x) as usize;
            (self.comp[q] >= 0 && self.dt[q] == d).then_some(q)
        };
        [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().find_map(|(dx, dy)| {
            let (xx, yy) = (x + dx, y + dy);
            let q = ink(xx, yy).filter(|&q| !self.skel[q])?;
            // when the opposite neighbour is equal too, the pixel lies inside a wider plateau and
            // is the true centre itself; shifting it would wobble the stroke off the ink
            if ink(x - dx, y - dy).is_some() {
                return None;
            }
            let partner = |x: i32, y: i32| ink(x, y).is_some_and(|q| !self.skel[q]);
            if partner(xx - 1, yy) || partner(xx + 1, yy) || partner(xx, yy - 1) || partner(xx, yy + 1) {
                return Some(q);
            }
            // a zigzag row's own pixels are skeleton here: the band must continue on both sides
            let band = if dy == 0 {
                ink(xx, yy - 1).is_some() && ink(xx, yy + 1).is_some()
            } else {
                ink(xx - 1, yy).is_some() && ink(xx + 1, yy).is_some()
            };
            band.then_some(q)
        })
    }

    /// Medial axis: a pixel survives when its distance is a local maximum among its 4-neighbours.
    /// Unlike iterative thinning this cannot erode a structure away: the 2-px strip a bridged 1-px
    /// diagonal turns into keeps its full extent. The cleanup then flattens plateaus to 1-px chains.
    fn ridge(&self) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        let mut skel: Vec<bool> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let d = self.dt[i];
                self.comp[i] >= 0
                    && (x == 0 || self.dt[i - 1] <= d)
                    && (x == w - 1 || self.dt[i + 1] <= d)
                    && (y == 0 || self.dt[i - w] <= d)
                    && (y == h - 1 || self.dt[i + w] <= d)
            })
            .collect();
        self.cleanup(&mut skel);
        skel
    }

    /// Phase 1 deletes, in reading order, every pixel with three or more skeleton neighbours that
    /// stay connected without it, until stable, so plateaus collapse. Phase 2 then deletes the third
    /// corner of every triangle: a pixel whose exactly two neighbours touch each other. Left in
    /// place, triangles read as junctions, and spur pruning eats the real stroke arms attached to
    /// them. Inside a plateau the triangle rule would cascade, so it must run after phase 1.
    fn cleanup(&self, skel: &mut [bool]) {
        // only the pixels that started out as skeleton can ever change
        let pixels: Vec<usize> = (0..skel.len()).filter(|&i| skel[i]).collect();
        let near = |a: usize, b: usize| {
            let w = self.w as i32;
            let (a, b) = (a as i32, b as i32);
            (a % w - b % w).abs() <= 1 && (a / w - b / w).abs() <= 1
        };
        let mut nb = Vec::with_capacity(8);
        let mut removed = true;
        while removed {
            removed = false;
            for &i in &pixels {
                if !skel[i] {
                    continue;
                }
                nb.clear();
                nb.extend(self.around(i).filter(|&q| skel[q]));
                if nb.len() >= 3 && connected(&nb, near) {
                    skel[i] = false;
                    removed = true;
                }
            }
            let mut triangles = true;
            while triangles {
                triangles = false;
                for &i in &pixels {
                    if !skel[i] {
                        continue;
                    }
                    nb.clear();
                    nb.extend(self.around(i).filter(|&q| skel[q]));
                    if nb.len() == 2 && near(nb[0], nb[1]) {
                        skel[i] = false;
                        triangles = true;
                    }
                }
            }
        }
    }
}

/// Do the up to eight pixels form one 8-connected group?
fn connected(nb: &[usize], near: impl Fn(usize, usize) -> bool) -> bool {
    let mut seen = 1u8;
    let mut stack = [0usize; 8];
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let k = stack[sp];
        for j in 0..nb.len() {
            if seen & (1 << j) == 0 && near(nb[k], nb[j]) {
                seen |= 1 << j;
                stack[sp] = j;
                sp += 1;
            }
        }
    }
    seen.count_ones() as usize == nb.len()
}

const INF: f64 = 1e12;

/// Exact squared Euclidean distance from every ink pixel to the nearest paper pixel
/// (Felzenszwalb and Huttenlocher): the one-dimensional transform over rows, then columns.
fn distance_sq(comp: &[i32], w: usize, h: usize) -> Vec<i32> {
    let n = w.max(h);
    let mut line = Line1d { d: vec![0.0; n], v: vec![0; n], z: vec![0.0; n + 1] };
    let mut f = vec![0f64; n];
    let mut dt = vec![0f64; w * h];
    for y in 0..h {
        for x in 0..w {
            f[x] = if comp[y * w + x] >= 0 { INF } else { 0.0 };
        }
        line.transform(&f[..w]);
        dt[y * w..(y + 1) * w].copy_from_slice(&line.d[..w]);
    }
    for x in 0..w {
        for y in 0..h {
            f[y] = dt[y * w + x];
        }
        line.transform(&f[..h]);
        for y in 0..h {
            dt[y * w + x] = line.d[y];
        }
    }
    dt.into_iter().map(|v| if v > i32::MAX as f64 { i32::MIN } else { v.round_ties_even() as i32 }).collect()
}

/// Scratch space of the one-dimensional transform.
struct Line1d {
    d: Vec<f64>,
    v: Vec<usize>,
    z: Vec<f64>,
}

impl Line1d {
    /// `d[i]` = the smallest `(i - j)^2 + f[j]` over all j, as the lower envelope of parabolas.
    fn transform(&mut self, f: &[f64]) {
        let (v, z) = (&mut self.v, &mut self.z);
        let meet = |q: usize, p: usize| {
            let (a, b) = (q as f64, p as f64);
            ((f[q] + a * a) - (f[p] + b * b)) / (2.0 * (a - b))
        };
        let mut k = 0;
        v[0] = 0;
        z[0] = -INF;
        z[1] = INF;
        for q in 1..f.len() {
            let mut s = meet(q, v[k]);
            while s <= z[k] {
                k -= 1;
                s = meet(q, v[k]);
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = INF;
        }
        k = 0;
        for q in 0..f.len() {
            while z[k + 1] < q as f64 {
                k += 1;
            }
            let d = q as f64 - v[k] as f64;
            self.d[q] = d * d + f[v[k]];
        }
    }
}
