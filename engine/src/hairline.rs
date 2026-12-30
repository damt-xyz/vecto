//! Lines about one pixel wide. No pixel of theirs may ever be fully covered: where one runs between
//! two rows of pixels both are half its colour, a slanted one touches its next pixel only corner to
//! corner, and its shades look like colours of their own. Left alone it falls into dashes, and those
//! into specks that are swept away. Here every such line is found by its middle, gets one colour
//! along its whole length, and is joined up. How wide it is, is measured later, by the ink across it
//! (`chain::subpixel_refine`).

use crate::color::Lab;
use crate::image::{Image, Rgba};
use crate::par::{self, Cancel, Halt};
use crate::segmentation::{OPAQUE, lab_to_rgb};
use std::collections::{HashMap, HashSet};

/// Steps from the middle to the background on either side: lines up to three pixels wide.
const REACH: [i32; 2] = [2, 3];
/// Oklab distance within which a pixel shows the background colour.
const SAME: f32 = 0.06;

/// What counts as a line, in a clean picture and in one with the noise of a JPEG.
pub struct Measure {
    /// Smallest contrast (sRGB, all channels together) of a middle pixel.
    contrast: f32,
    /// How far (levels) a pixel may lie beside the line between the two colours, and its share of the
    /// contrast. JPEG spreads colour over neighbouring pixels.
    beside: (f32, f32),
    /// Smallest extent (px). Shorter ones may be dots, serifs or the tips of shapes, or ringing, which
    /// ends with the block it is in.
    length: i32,
    /// Look at pixels that differ from a neighbour by this many levels.
    step: i32,
}

pub const CLEAN: Measure = Measure { contrast: 16.0, beside: (12.0, 0.25), length: 8, step: 8 };
pub const NOISY: Measure = Measure { contrast: 75.0, beside: (25.0, 0.35), length: 20, step: 24 };
/// One in so many pixels of a line has a colour that counts as its own.
const VOTES: usize = 6;
/// Least ink across a line, in pixels of its full colour.
const LEAST_INK: f32 = 0.35;

/// The middle of a thin line at one pixel.
#[derive(Clone, Copy)]
struct Crest {
    at: u32,
    ground: i32,
    /// Colour minus background, sRGB.
    tint: [f32; 3],
    /// Across the line, towards the background that is `reach` steps away on both sides.
    across: (i32, i32),
    reach: i32,
    /// Ink across, in sRGB levels times pixels.
    ink: f32,
}

const AROUND: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// Relabels the lines, and returns for every colour that is found in lines and fills no area how it
/// is drawn: like its strongest pixels, not like the average with all the half covered ones.
pub fn keep(img: &Image, edges: &[bool], m: &Measure, labels: &mut [i32], centers: &[Lab], ct: Cancel) -> Result<Vec<Option<Rgba>>, Halt> {
    let mut colors = vec![None; centers.len()];
    let (w, h) = (img.width, img.height);
    let rgb: Vec<[f32; 3]> = centers.iter().map(lab_to_rgb).collect();
    let src = &*labels;
    let crests: Vec<Crest> = par::map(h, ct, |y| (y * w..(y + 1) * w).filter(|&i| edges[i] || steps(img, i, m.step)).filter_map(|i| crest(img, src, centers, &rgb, m, i)).collect::<Vec<_>>())?.concat();
    if crests.is_empty() {
        return Ok(colors);
    }
    // per colour: how strong each crest of its lines is, and where it is
    let mut drawn: Vec<Vec<(f32, u32)>> = vec![Vec::new(); centers.len()];
    // lines: crests that touch, on one background and of one tint
    let at: HashMap<u32, u32> = crests.iter().enumerate().map(|(k, c)| (c.at, k as u32)).collect();
    let mut line = vec![u32::MAX; crests.len()];
    let mut members = Vec::new();
    for s in 0..crests.len() {
        if line[s] != u32::MAX {
            continue;
        }
        if s % 1024 == 0 {
            ct.check()?;
        }
        let id = s as u32;
        members.clear();
        members.push(s);
        line[s] = id;
        let mut next = 0;
        while next < members.len() {
            let c = crests[members[next]];
            next += 1;
            let (x, y) = (c.at as i32 % w as i32, c.at as i32 / w as i32);
            for (dx, dy) in AROUND {
                let (xx, yy) = (x + dx, y + dy);
                if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                    continue;
                }
                let Some(&n) = at.get(&((yy * w as i32 + xx) as u32)) else { continue };
                let o = crests[n as usize];
                if line[n as usize] == u32::MAX && o.ground == c.ground && dot(o.tint, c.tint) > 0.95 * length(o.tint) * length(c.tint) {
                    line[n as usize] = id;
                    members.push(n as usize);
                }
            }
        }
        if let Some(color) = draw(&crests, &members, m, img, &rgb, labels) {
            drawn[color].extend(members.iter().map(|&c| (length(crests[c].tint), crests[c].at)));
        }
    }
    let (mut all, mut flat) = (vec![0usize; centers.len()], vec![0usize; centers.len()]);
    for (&l, &edge) in labels.iter().zip(edges).filter(|(l, _)| **l >= 0) {
        all[l as usize] += 1;
        flat[l as usize] += !edge as usize;
    }
    for (l, mut crests) in drawn.into_iter().enumerate() {
        if crests.is_empty() || flat[l] >= (all[l] / 50).max(1) {
            continue;
        }
        crests.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        crests.truncate(crests.len().div_ceil(20));
        let mean = |c: usize| {
            let sum: usize = crests.iter().map(|&(_, at)| img.pixels[at as usize * 4 + c] as usize).sum();
            ((sum + crests.len() / 2) / crests.len()) as u8
        };
        colors[l] = Some(Rgba::opaque(mean(0), mean(1), mean(2)));
    }
    Ok(colors)
}

/// Does the pixel differ from one of its four neighbours?
fn steps(img: &Image, i: usize, least: i32) -> bool {
    let (w, px) = (img.width, &img.pixels);
    let differs = |j: usize| px[j * 4..j * 4 + 4] != px[i * 4..i * 4 + 4] && (0..3).any(|c| (px[j * 4 + c] as i32 - px[i * 4 + c] as i32).abs() > least);
    let x = i % w;
    (x > 0 && differs(i - 1)) || (x + 1 < w && differs(i + 1)) || (i >= w && differs(i - w)) || (i + w < px.len() / 4 && differs(i + w))
}

/// Is this pixel the middle of a thin line: the same background on both sides, and the strongest
/// tint in between?
fn crest(img: &Image, labels: &[i32], centers: &[Lab], rgb: &[[f32; 3]], m: &Measure, i: usize) -> Option<Crest> {
    let (w, h) = (img.width as i32, img.height as i32);
    let (x, y) = (i as i32 % w, i as i32 / w);
    let px = &img.pixels;
    if px[i * 4 + 3] < OPAQUE {
        return None;
    }
    let mut best: Option<Crest> = None;
    for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
        for reach in REACH {
            let (ax, ay, bx, by) = (x - reach * dx, y - reach * dy, x + reach * dx, y + reach * dy);
            if ax < 0 || bx >= w || ay.min(by) < 0 || ay.max(by) >= h {
                break;
            }
            let (a, b) = ((ay * w + ax) as usize, (by * w + bx) as usize);
            let ground = labels[a];
            if ground < 0 || labels[b] != ground || [a, b].iter().any(|&p| Lab::from_rgb(px[p * 4], px[p * 4 + 1], px[p * 4 + 2]).dist_sq(&centers[ground as usize]) > SAME * SAME) {
                continue;
            }
            let tint = |p: usize| {
                let g = rgb[ground as usize];
                [px[p * 4] as f32 - g[0], px[p * 4 + 1] as f32 - g[1], px[p * 4 + 2] as f32 - g[2]]
            };
            let mine = tint(i);
            let strength = length(mine);
            if strength < m.contrast {
                break;
            }
            let mut ink = strength;
            let fits = (1..reach).all(|k| {
                [-k, k].into_iter().all(|k| {
                    let v = tint(((y + k * dy) * w + x + k * dx) as usize);
                    let along = dot(v, mine) / strength;
                    let off = (dot(v, v) - along * along).max(0.0).sqrt();
                    ink += along.max(0.0);
                    // of two equally strong ones the first is the middle
                    off <= m.beside.1 * strength + m.beside.0 && if k < 0 { along < strength } else { along <= strength }
                })
            });
            if !fits {
                continue;
            }
            let ink = if dx != 0 && dy != 0 { ink * std::f32::consts::SQRT_2 } else { ink };
            if best.is_none_or(|b| ink < b.ink) {
                best = Some(Crest { at: i as u32, ground, tint: mine, across: (dx, dy), reach, ink });
            }
            break;
        }
    }
    best
}

/// Gives one line its colour, which it returns, and closes the steps where its pixels touch only corner to corner.
fn draw(crests: &[Crest], members: &[usize], measure: &Measure, img: &Image, rgb: &[[f32; 3]], labels: &mut [i32]) -> Option<usize> {
    let w = img.width as i32;
    let place = |c: &Crest| (c.at as i32 % w, c.at as i32 / w);
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, 0, 0);
    for &m in members {
        let (x, y) = place(&crests[m]);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if (x1 - x0).max(y1 - y0) + 1 < measure.length {
        return None;
    }
    let ground = crests[members[0]].ground;
    let g = rgb[ground as usize];
    // its colour is the strongest of those that a good part of its pixels have already. If they are all
    // taken for background, it is the weakest one that reaches its strongest pixels.
    let mut strengths: Vec<f32> = members.iter().map(|&m| length(crests[m].tint)).collect();
    strengths.sort_unstable_by(f32::total_cmp);
    let peak = strengths[strengths.len() * 9 / 10];
    let mut sum = [0f32; 3];
    for &m in members {
        for c in 0..3 {
            sum[c] += crests[m].tint[c];
        }
    }
    let mut votes = vec![0usize; rgb.len()];
    for &m in members {
        votes[labels[crests[m].at as usize] as usize] += 1;
    }
    let mut full: Option<(f32, usize, [f32; 3])> = None;
    let mut voted = false;
    for (l, c) in rgb.iter().enumerate() {
        let v = [c[0] - g[0], c[1] - g[1], c[2] - g[2]];
        let len = length(v);
        if l as i32 == ground || len < 0.5 * peak || dot(v, sum) <= 0.95 * len * length(sum) {
            continue;
        }
        if votes[l] * VOTES >= members.len() {
            if !voted || full.is_none_or(|f| len > f.0) {
                full = Some((len, l, v));
            }
            voted = true;
            continue;
        }
        if voted {
            continue;
        }
        // or the strongest there is, when none reaches them
        let better = |f: f32| if f >= 0.85 * peak { len >= 0.85 * peak && len < f } else { len > f };
        if full.is_none_or(|f| better(f.0)) {
            full = Some((len, l, v));
        }
    }
    let (full, color, v) = full?;
    let color = color as i32;
    let px = &img.pixels;
    let cover = |p: usize| dot([px[p * 4] as f32 - g[0], px[p * 4 + 1] as f32 - g[1], px[p * 4 + 2] as f32 - g[2]], v) / (full * full);
    let all: HashSet<(i32, i32)> = members.iter().map(|&m| place(&crests[m])).collect();
    let mut drawn: HashSet<(i32, i32)> = HashSet::with_capacity(members.len());
    for &m in members {
        let c = &crests[m];
        let (x, y) = place(c);
        // where the line goes on to two sides a faint pixel belongs to it; at its end that is the soft edge
        let next: Vec<_> = AROUND.iter().filter(|d| all.contains(&(x + d.0, y + d.1))).collect();
        let within = next.iter().any(|a| next.iter().any(|b| a.0 * b.0 + a.1 * b.1 < 0));
        if c.ink < LEAST_INK * full || (!within && cover(c.at as usize) < 0.5) {
            continue;
        }
        labels[c.at as usize] = color;
        drawn.insert((x, y));
        for k in (1 - c.reach..c.reach).filter(|&k| k != 0) {
            let p = ((y + k * c.across.1) * w + x + k * c.across.0) as usize;
            if labels[p] >= 0 && labels[p] != color && labels[p] != ground {
                labels[p] = if cover(p) >= 0.5 { color } else { ground };
            }
        }
    }
    for &m in members {
        let (x, y) = place(&crests[m]);
        if !drawn.contains(&(x, y)) {
            continue;
        }
        for dx in [-1, 1] {
            if !drawn.contains(&(x + dx, y + 1)) {
                continue;
            }
            let (a, b) = ((y * w + x + dx) as usize, ((y + 1) * w + x) as usize);
            if labels[a] != color && labels[b] != color {
                labels[if cover(a) >= cover(b) { a } else { b }] = color;
            }
        }
    }
    Some(color as usize)
}
