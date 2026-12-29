//! Walks one component's skeleton into chains.

use super::skeleton::Sheet;
use crate::math;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

/// A run of skeleton pixels; a closed one is a ring.
#[derive(Clone)]
pub struct Run {
    pub pixels: Vec<usize>,
    pub closed: bool,
}

/// Largest gap the ridge bridge reconnects: at staircase transitions the local-maximum ridge
/// drops 1-2 pixels, so rings shatter at their octants and a wobbly scan line's ridge breaks every
/// few pixels. The direction guard is what keeps the larger reach safe.
pub const BRIDGE_DIST: f64 = 4.5;
/// Largest angle between a bridge and the dead end's outward direction: bridges continue strokes,
/// they do not weld caps shut or jump between strokes that merely pass close by.
const BRIDGE_MAX_ANGLE_DEG: f64 = 45.0;

/// Chains split at junctions (three or more neighbours), junction pixels ride along as chain ends
/// so round caps cover the crossing, and junction-free cycles come out as closed rings. Pixels and
/// neighbours are visited in index order.
pub struct Walker {
    id: i32,
    prune_len: usize,
    visited: HashSet<usize>,
    used: HashSet<(usize, usize)>,
}

impl Walker {
    pub fn new(id: i32, prune_len: usize) -> Walker {
        Walker { id, prune_len, visited: HashSet::new(), used: HashSet::new() }
    }

    fn neighbours(&self, s: &Sheet, p: usize) -> impl Iterator<Item = usize> {
        s.around(p).filter(move |&q| s.skel[q] && s.comp[q] == self.id)
    }

    pub fn degree(&self, s: &Sheet, p: usize) -> usize {
        self.neighbours(s, p).count()
    }

    fn next(&self, s: &Sheet, p: usize, from: Option<usize>) -> Option<usize> {
        self.neighbours(s, p).find(|&q| Some(q) != from)
    }

    /// Removes dead-end branches of at most `prune_len` pixels that end at a junction; a branch
    /// that ends at another end is a real short stroke and stays. Each round collects every spur
    /// against the round's first skeleton and deletes them together: one by one, the twin fork
    /// branch of a stroke end would survive and weld itself onto the main chain.
    pub fn prune_spurs(&self, s: &mut Sheet, pixels: &[usize]) {
        loop {
            let mut spurs: Vec<Vec<usize>> = Vec::new();
            for &e in pixels {
                if !s.skel[e] || self.degree(s, e) != 1 {
                    continue;
                }
                let mut path = Vec::new();
                let (mut prev, mut cur) = (None, Some(e));
                while let Some(c) = cur {
                    path.push(c);
                    if (path.len() > 1 && self.degree(s, c) != 2) || path.len() > self.prune_len + 1 {
                        break;
                    }
                    cur = self.next(s, c, prev);
                    prev = Some(c);
                }
                if path.len() <= self.prune_len && self.degree(s, path[path.len() - 1]) >= 3 {
                    spurs.push(path);
                }
            }
            if spurs.is_empty() {
                return;
            }
            for path in spurs {
                for &q in &path[..path.len() - 1] {
                    s.skel[q] = false;
                }
            }
        }
    }

    /// Reconnects ridge gaps: two dead ends within [`BRIDGE_DIST`] whose connecting pixels are all
    /// ink of this component get the missing pixels added, as long as the bridge continues both
    /// chains. Lone ridge pixels count as dead ends too, and as junction remnants they are never
    /// used up: every arm may weld to one in a single pass. Repeats until no pair bridges, and
    /// measures the width at the added pixels.
    pub fn bridge_gaps(&self, s: &mut Sheet, pixels: &[usize]) {
        let mut added: Vec<usize> = Vec::new();
        loop {
            let ends: Vec<(usize, usize)> =
                pixels.iter().filter(|&&e| s.skel[e]).map(|&e| (e, self.degree(s, e))).filter(|e| e.1 <= 1).collect();
            let degree: HashMap<usize, usize> = ends.iter().copied().collect();
            let mut pairs: Vec<(i64, usize, usize, Vec<usize>)> = Vec::new();
            for (i, &(a, _)) in ends.iter().enumerate() {
                for &(b, _) in &ends[i + 1..] {
                    let (dx, dy) = delta(a, b, s.w);
                    let d2 = dx * dx + dy * dy;
                    // touching ends need no bridge
                    if d2 as f64 > BRIDGE_DIST * BRIDGE_DIST || d2 < 4 || !self.aligned(s, a, b) || !self.aligned(s, b, a) {
                        continue;
                    }
                    if let Some(line) = self.connect(s, a, b) {
                        pairs.push((d2, a, b, line));
                    }
                }
            }
            if pairs.is_empty() {
                break;
            }
            pairs.sort_by_key(|p| (p.0, p.1, p.2));
            let mut spent: HashSet<usize> = HashSet::new();
            for (_, a, b, line) in pairs {
                if spent.contains(&a) || spent.contains(&b) {
                    continue;
                }
                for q in line {
                    s.skel[q] = true;
                    added.push(q);
                }
                spent.extend([a, b].into_iter().filter(|e| degree[e] > 0));
            }
        }
        for q in added {
            s.width[q] = s.measure(q);
        }
    }

    /// Does the bridge from `a` to `b` continue a's chain? A lone pixel accepts any bridge.
    fn aligned(&self, s: &Sheet, a: usize, b: usize) -> bool {
        let Some(nb) = self.next(s, a, None) else { return true };
        let (ax, ay) = delta(nb, a, s.w);
        let (bx, by) = delta(a, b, s.w);
        let (ax, ay, bx, by) = (ax as f64, ay as f64, bx as f64, by as f64);
        let (la, lb) = ((ax * ax + ay * ay).sqrt(), (bx * bx + by * by).sqrt());
        la < 1e-9 || lb < 1e-9 || (ax * bx + ay * by) / (la * lb) >= math::cos(BRIDGE_MAX_ANGLE_DEG * PI / 180.0)
    }

    /// The pixels between two ends, or `None` when one is not this component's ink or all of them
    /// are skeleton already (such a line bridges nothing and would only use up the ends).
    fn connect(&self, s: &Sheet, a: usize, b: usize) -> Option<Vec<usize>> {
        let w = s.w as i64;
        let (bx, by) = (b as i64 % w, b as i64 / w);
        let (mut x, mut y) = (a as i64 % w, a as i64 / w);
        let (dx, dy) = ((bx - x).abs(), (by - y).abs());
        let (sx, sy) = (if bx >= x { 1 } else { -1 }, if by >= y { 1 } else { -1 });
        let mut err = dx - dy;
        let mut line = Vec::new();
        while x != bx || y != by {
            let e2 = 2 * err;
            if e2 > -dy {
                err -= dy;
                x += sx;
            }
            if e2 < dx {
                err += dx;
                y += sy;
            }
            if x == bx && y == by {
                break;
            }
            let q = (y * w + x) as usize;
            if s.comp[q] != self.id {
                return None;
            }
            line.push(q);
        }
        line.iter().any(|&q| !s.skel[q]).then_some(line)
    }

    /// Grows an open chain into the ink the ridge missed at its ends: towards a stroke tip the
    /// distance shrinks while a neighbour along the line still holds the high ground, so the ridge
    /// drops the last pixels. Only true dead ends grow, up to the first paper pixel, the image edge
    /// or a junction; plain skeleton pixels (the U a flat cap leaves) are absorbed.
    pub fn extend(&self, s: &Sheet, chain: &mut Vec<usize>, max_grow: usize) {
        if chain.len() < 2 {
            return;
        }
        let grow = |p: usize, q: usize| -> Vec<usize> {
            let mut grown = Vec::new();
            if self.degree(s, p) != 1 {
                return grown;
            }
            let (dx, dy) = delta(q, p, s.w);
            let (sx, sy) = (dx.signum(), dy.signum());
            let (w, h) = (s.w as i64, s.h as i64);
            let (mut x, mut y) = (p as i64 % w, p as i64 / w);
            while grown.len() < max_grow {
                x += sx;
                y += sy;
                if x < 0 || y < 0 || x >= w || y >= h {
                    break;
                }
                let c = (y * w + x) as usize;
                if s.comp[c] != self.id || (s.skel[c] && self.degree(s, c) >= 3) {
                    break;
                }
                grown.push(c);
            }
            grown
        };
        let head = grow(chain[0], chain[1]);
        chain.splice(0..0, head.into_iter().rev());
        let tail = grow(chain[chain.len() - 1], chain[chain.len() - 2]);
        chain.extend(tail);
    }

    pub fn trace(&mut self, s: &Sheet, pixels: &[usize]) -> Vec<Run> {
        let mut chains = Vec::new();
        for &e in pixels {
            if s.skel[e] && !self.visited.contains(&e) && self.degree(s, e) == 1 {
                let pixels = self.walk(s, e, None);
                chains.push(Run { pixels, closed: false });
            }
        }
        for &j in pixels {
            if !s.skel[j] || self.degree(s, j) < 3 {
                continue;
            }
            let nb: Vec<usize> = self.neighbours(s, j).collect();
            for n in nb {
                if self.used.contains(&(j, n)) {
                    continue;
                }
                if self.degree(s, n) >= 3 {
                    self.used.extend([(j, n), (n, j)]);
                    chains.push(Run { pixels: vec![j, n], closed: false });
                    continue;
                }
                if self.visited.contains(&n) {
                    continue;
                }
                let pixels = self.walk(s, j, Some(n));
                // a walk straight back to its own junction is an artifact of the end-of-stroke
                // triangle when it is spur-sized; a genuine ring is far longer
                if pixels[pixels.len() - 1] == j && pixels.len() - 1 < self.prune_len {
                    continue;
                }
                chains.push(Run { pixels, closed: false });
            }
        }
        for &r in pixels {
            if s.skel[r] && !self.visited.contains(&r) && self.degree(s, r) == 2 {
                chains.push(self.walk_ring(s, r));
            }
        }
        chains
    }

    fn walk(&mut self, s: &Sheet, start: usize, first: Option<usize>) -> Vec<usize> {
        let mut chain = vec![start];
        if first.is_none() {
            self.visited.insert(start);
        }
        let mut prev = start;
        let mut cur = first.or_else(|| self.next(s, start, None));
        while let Some(c) = cur {
            let d = self.degree(s, c);
            if d == 2 && self.visited.contains(&c) {
                break;
            }
            chain.push(c);
            if d <= 2 {
                self.visited.insert(c);
            }
            if d != 2 {
                break;
            }
            cur = self.next(s, c, Some(prev));
            prev = c;
        }
        chain
    }

    fn walk_ring(&mut self, s: &Sheet, start: usize) -> Run {
        let mut pixels = vec![start];
        self.visited.insert(start);
        let mut prev = start;
        let mut cur = self.next(s, start, None);
        while let Some(c) = cur.filter(|c| *c != start && !self.visited.contains(c)) {
            pixels.push(c);
            self.visited.insert(c);
            cur = self.next(s, c, Some(prev));
            prev = c;
        }
        Run { pixels, closed: cur == Some(start) }
    }
}

/// Steps from pixel `a` to pixel `b`.
fn delta(a: usize, b: usize, w: usize) -> (i64, i64) {
    ((b % w) as i64 - (a % w) as i64, (b / w) as i64 - (a / w) as i64)
}
