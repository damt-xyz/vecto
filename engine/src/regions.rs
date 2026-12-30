//! Connected regions of a label map, found once as horizontal runs, and the clean-up of small ones
//! on the network of regions that touch: no step after the first looks at single pixels again.

use crate::color::Lab;
use crate::memory;
use crate::par::{self, Cancel, Halt};

/// 4-connected regions, numbered by their first pixel in reading order.
pub struct Regions {
    /// Region per pixel; -1 = transparent.
    pub id: Vec<i32>,
    pub palette: Vec<i32>,
    pub area: Vec<i32>,
}

impl Regions {
    pub fn count(&self) -> usize {
        self.area.len()
    }
}

/// The label map as horizontal runs of one label, and the region of every run.
struct Runs {
    w: usize,
    h: usize,
    /// First run of every row, and one past the last.
    row: Vec<usize>,
    /// Column where each run starts; it ends where the next one starts, or at the row's end.
    x: Vec<u32>,
    /// Region of each run; [`VOID`] for transparent ones.
    region: Vec<u32>,
    /// Label and area per region.
    label: Vec<i32>,
    area: Vec<i32>,
}

const VOID: u32 = u32::MAX;
/// All lists of [`Runs::new`] together, per run.
const RUN_BYTES: usize = 24;

fn root(parent: &mut [u32], mut a: u32) -> u32 {
    while parent[a as usize] != a {
        parent[a as usize] = parent[parent[a as usize] as usize];
        a = parent[a as usize];
    }
    a
}

impl Runs {
    fn new(labels: &[i32], w: usize, h: usize, ct: Cancel) -> Result<Runs, Halt> {
        let rows = par::map(h, ct, |y| {
            let line = &labels[y * w..(y + 1) * w];
            let mut runs: Vec<(u32, i32)> = Vec::new();
            for (x, &l) in line.iter().enumerate() {
                if x == 0 || l != line[x - 1] {
                    runs.push((x as u32, l));
                }
            }
            runs
        })?;
        let mut row = Vec::with_capacity(h + 1);
        let n: usize = rows.iter().map(Vec::len).sum();
        memory::need(n * RUN_BYTES)?;
        let (mut x, mut run_label) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for r in rows {
            row.push(x.len());
            x.extend(r.iter().map(|r| r.0));
            run_label.extend(r.iter().map(|r| r.1));
        }
        row.push(x.len());
        let mut runs = Runs { w, h, row, x, region: Vec::new(), label: Vec::new(), area: Vec::new() };
        // runs of one label that touch the row above join it
        let mut parent: Vec<u32> = (0..n as u32).collect();
        for y in 1..h {
            runs.each_overlap(y, |a, b, _| {
                if run_label[a] >= 0 && run_label[a] == run_label[b] {
                    let (ra, rb) = (root(&mut parent, a as u32), root(&mut parent, b as u32));
                    // the earlier run stays the root, so regions are numbered by their first pixel
                    parent[ra.max(rb) as usize] = ra.min(rb);
                }
            });
        }
        let mut region = vec![VOID; n];
        for y in 0..h {
            for i in runs.row[y]..runs.row[y + 1] {
                if run_label[i] < 0 {
                    continue;
                }
                let r = root(&mut parent, i as u32) as usize;
                if r == i {
                    region[i] = runs.label.len() as u32;
                    runs.label.push(run_label[i]);
                    runs.area.push(0);
                } else {
                    region[i] = region[r];
                }
                runs.area[region[i] as usize] += (runs.end(y, i) - runs.x[i]) as i32;
            }
        }
        runs.region = region;
        Ok(runs)
    }

    #[inline]
    fn end(&self, y: usize, i: usize) -> u32 {
        if i + 1 < self.row[y + 1] { self.x[i + 1] } else { self.w as u32 }
    }

    /// Calls `f` with every pair of runs that touch between row `y - 1` and row `y`, and how far.
    fn each_overlap(&self, y: usize, mut f: impl FnMut(usize, usize, u32)) {
        let (mut a, mut b) = (self.row[y - 1], self.row[y]);
        let mut from = 0;
        while a < self.row[y] && b < self.row[y + 1] {
            let (end_a, end_b) = (self.end(y - 1, a), self.end(y, b));
            let to = end_a.min(end_b);
            f(a, b, to - from);
            from = to;
            a += (end_a == to) as usize;
            b += (end_b == to) as usize;
        }
    }

    /// Writes one value per region into a pixel map.
    fn paint(&self, out: &mut [i32], ct: Cancel, value: impl Fn(u32) -> i32 + Sync) -> Result<(), Halt> {
        par::rows(out, self.w, ct, |y, line| {
            for i in self.row[y]..self.row[y + 1] {
                line[self.x[i] as usize..self.end(y, i) as usize].fill(value(self.region[i]));
            }
        })
    }
}

/// Per pixel of row `y`: 1 where all pixels within `reach` of it, in both directions and clipped at the
/// border, have one label. Whole rows at a time, which the processor does several labels at once.
pub fn even(labels: &[i32], w: usize, h: usize, y: usize, reach: usize) -> Vec<u8> {
    let own = &labels[y * w..(y + 1) * w];
    // like the pixels above and below it, and like the next one; beyond the border everything is
    let mut across = vec![1u8; w + 2 * reach];
    let mut along = vec![1u8; w + 2 * reach];
    for ny in (y.saturating_sub(reach)..=(y + reach).min(h - 1)).filter(|&ny| ny != y) {
        for ((e, a), b) in across[reach..].iter_mut().zip(own).zip(&labels[ny * w..(ny + 1) * w]) {
            *e &= (a == b) as u8;
        }
    }
    for ((e, a), b) in along[reach..].iter_mut().zip(own).zip(&own[1..]) {
        *e = (a == b) as u8;
    }
    let mut out = vec![1u8; w];
    for k in 0..=2 * reach {
        for (o, e) in out.iter_mut().zip(&across[k..]) {
            *o &= e;
        }
    }
    for k in 0..2 * reach {
        for (o, e) in out.iter_mut().zip(&along[k..]) {
            *o &= e;
        }
    }
    out
}

pub fn components(labels: &[i32], w: usize, h: usize, ct: Cancel) -> Result<Regions, Halt> {
    let runs = Runs::new(labels, w, h, ct)?;
    let mut id = vec![-1; w * h];
    runs.paint(&mut id, ct, |r| if r == VOID { -1 } else { r as i32 })?;
    Ok(Regions { id, palette: runs.label, area: runs.area })
}

/// Colour distance (Oklab) at which a neighbour of a speck counts half as much as an identical one.
const LIKENESS: f32 = 0.03;
/// Transparency next to a speck counts like a colour this far away.
const VOID_DISTANCE: f32 = 0.15;

/// Repeatedly relabels regions smaller than `min_area` to a neighbour; this eats anti-aliasing
/// fringes and dust. The longest shared border wins, weighted by how alike the colours are: a
/// near-white crumb of JPEG noise between white and blue belongs to the white, while a fringe
/// halfway between two colours goes to the longer side. Without `colors` only the border counts.
/// A speck may turn transparent (-1), but only when it really borders transparent pixels: the
/// image edge is never mistaken for transparency. In each round all specks choose at once, looking
/// at the labels of the round before; then touching regions of one label unite.
pub fn absorb_small(labels: &mut [i32], w: usize, h: usize, min_area: i32, colors: Option<&[Lab]>, ct: Cancel) -> Result<(), Halt> {
    const ROUNDS: usize = 10;
    if min_area <= 1 {
        return Ok(());
    }
    let mut runs = Runs::new(labels, w, h, ct)?;
    let n = runs.area.len();
    let small: Vec<bool> = runs.area.iter().map(|&a| a < min_area).collect();
    if !small.contains(&true) {
        return Ok(());
    }
    // what every small region touches, in reading order: (neighbour, border). Counted, then filled:
    // in a noisy picture this is the largest list of the whole trace.
    let is_small = |r: u32| r != VOID && small[r as usize];
    let each_touch = |f: &mut dyn FnMut(u32, u32, u32)| -> Result<(), Halt> {
        let mut add = |a: u32, b: u32, len: u32| {
            if a != b {
                if is_small(a) {
                    f(a, b, len);
                }
                if is_small(b) {
                    f(b, a, len);
                }
            }
        };
        for y in 0..runs.h {
            ct.check()?;
            for i in runs.row[y] + 1..runs.row[y + 1] {
                add(runs.region[i - 1], runs.region[i], 1);
            }
            if y > 0 {
                runs.each_overlap(y, |a, b, len| add(runs.region[a], runs.region[b], len));
            }
        }
        Ok(())
    };
    let mut first = vec![0usize; n + 1];
    each_touch(&mut |r, _, _| first[r as usize + 1] += 1)?;
    for r in 0..n {
        first[r + 1] += first[r];
    }
    memory::need(first[n] * size_of::<(u32, u32)>() + n * 32)?;
    let mut at = first.clone();
    let mut border = vec![(0u32, 0u32); first[n]];
    each_touch(&mut |r, other, len| {
        border[at[r as usize]] = (other, len);
        at[r as usize] += 1;
    })?;
    drop(at);

    let mut parent: Vec<u32> = (0..n as u32).collect();
    // small regions that have united stay a chain of their original parts, so their borders can
    // still be walked: next part of each, and the last part of each root's chain
    let mut next: Vec<u32> = vec![VOID; n];
    let mut last: Vec<u32> = (0..n as u32).collect();
    let mut live: Vec<u32> = (0..n as u32).filter(|&r| small[r as usize]).collect();
    let mut slot = vec![u32::MAX; n];
    let mut tally: Vec<(u32, u32)> = Vec::new();
    for _ in 0..ROUNDS {
        ct.check()?;
        let mut chosen: Vec<(u32, i32)> = Vec::new();
        for &r in &live {
            let mut void = 0;
            let mut part = r;
            while part != VOID {
                for &(other, len) in &border[first[part as usize]..first[part as usize + 1]] {
                    let o = if other == VOID { VOID } else { root(&mut parent, other) };
                    if o == VOID || runs.label[o as usize] < 0 {
                        void += len;
                    } else if o != r {
                        let k = &mut slot[o as usize];
                        if *k == u32::MAX {
                            *k = tally.len() as u32;
                            tally.push((o, len));
                        } else {
                            tally[*k as usize].1 += len;
                        }
                    }
                }
                part = next[part as usize];
            }
            let own = runs.label[r as usize];
            let score = |len: u32, label: i32| match colors {
                None => len as f32,
                Some(_) if label < 0 => len as f32 / (VOID_DISTANCE + LIKENESS),
                Some(c) => len as f32 / (c[label as usize].dist_sq(&c[own as usize]).sqrt() + LIKENESS),
            };
            let mut target = -1;
            let mut best = if void > 0 { score(void, -1) } else { -1.0 };
            for (o, len) in tally.drain(..) {
                slot[o as usize] = u32::MAX;
                let label = runs.label[o as usize];
                let s = score(len, label);
                if s > best {
                    best = s;
                    target = label;
                }
            }
            if target != own {
                chosen.push((r, target));
            }
        }
        if chosen.is_empty() {
            break;
        }
        for &(r, label) in &chosen {
            runs.label[r as usize] = label;
        }
        // each walks the parts it has now: what unites with it meanwhile looks for itself, and a chain
        // that grew while it was walked would make a long row of specks quadratic
        let ends: Vec<u32> = chosen.iter().map(|&(r, _)| last[r as usize]).collect();
        for (k, (&(r, label), &end)) in chosen.iter().zip(&ends).enumerate() {
            if k % 1024 == 0 {
                ct.check()?;
            }
            if label < 0 {
                continue;
            }
            let mut me = root(&mut parent, r);
            let mut part = r;
            loop {
                for k in first[part as usize]..first[part as usize + 1] {
                    let other = border[k].0;
                    if other == VOID {
                        continue;
                    }
                    let o = root(&mut parent, other);
                    if o != me && runs.label[o as usize] == label {
                        let (keep, gone) = (me.min(o), me.max(o));
                        parent[gone as usize] = keep;
                        runs.area[keep as usize] += runs.area[gone as usize];
                        // a large region's own borders are not known, and never needed again
                        next[last[keep as usize] as usize] = gone;
                        last[keep as usize] = last[gone as usize];
                        me = keep;
                    }
                }
                if part == end {
                    break;
                }
                part = next[part as usize];
            }
        }
        for &(r, _) in &chosen {
            let r = root(&mut parent, r);
            live.push(r);
        }
        live.sort_unstable();
        live.dedup();
        live.retain(|&r| parent[r as usize] == r && runs.label[r as usize] >= 0 && runs.area[r as usize] < min_area);
    }
    for r in 0..n as u32 {
        let top = root(&mut parent, r);
        runs.label[r as usize] = runs.label[top as usize];
    }
    if runs.label.iter().all(|&l| l < 0) {
        return Ok(()); // nothing but specks on transparency: better those than an empty picture
    }
    runs.paint(labels, ct, |r| if r == VOID { -1 } else { runs.label[r as usize] })
}
