//! The planar boundary graph of a region map. Boundaries live on the cracks between pixels; every
//! chain between two junction points is traced exactly once and shared by both adjacent regions,
//! which structurally rules out gaps and overlaps.

use crate::geometry::{Cubic, Vec2, v2};
use crate::memory;
use crate::par::{self, Cancel, Halt};
use std::collections::{HashMap, HashSet};

/// A maximal boundary polyline separating exactly two regions of the label map.
pub struct Chain {
    /// Pixel-corner lattice coordinates; closed chains repeat the first point at the end.
    pub points: Vec<Vec2>,
    /// Region on the left when walking `points` forward; -1 = void (transparent or outside).
    pub left: i32,
    pub right: i32,
    pub closed: bool,
    /// Fitted curve in `points` order; both adjacent regions reuse it verbatim (one reversed).
    pub curve: Vec<Cubic>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChainUse {
    pub chain: usize,
    pub forward: bool,
}

pub struct Graph {
    pub chains: Vec<Chain>,
    /// Per region: its boundary loops, each a cyclic sequence of chain traversals.
    pub region_loops: Vec<Vec<Vec<ChainUse>>>,
}

const E: usize = 0;
const S: usize = 1;
const W: usize = 2;
const N: usize = 3;
const DX: [i32; 4] = [1, 0, -1, 0];
const DY: [i32; 4] = [0, 1, 0, -1];
/// Successor preference at a junction, relative to the arrival direction: sharpest left turn
/// first, so contours pinch at checkerboard points instead of crossing.
const TURN_ORDER: [usize; 4] = [3, 0, 1, 2];

struct Tracer<'a> {
    region: &'a [i32],
    w: i32,
    h: i32,
    /// Horizontal crack (x,y)-(x+1,y): index y*w + x.
    h_visited: Vec<bool>,
    /// Vertical crack (x,y)-(x,y+1): index y*(w+1) + x.
    v_visited: Vec<bool>,
}

pub fn trace(region: &[i32], w: usize, h: usize, region_count: usize, ct: Cancel) -> Result<Graph, Halt> {
    let mut t = Tracer {
        region,
        w: w as i32,
        h: h as i32,
        h_visited: vec![false; (h + 1) * w],
        v_visited: vec![false; h * (w + 1)],
    };
    // Counted first: noise has millions of chains, and a list that doubles while it grows would take
    // three times the memory. An open chain has two ends at junctions, a cycle a region inside.
    let ends = par::map(h + 1, ct, |y| (0..=t.w).map(|x| t.degree(x, y as i32)).filter(|&d| d >= 3).sum::<usize>())?;
    let most = ends.iter().sum::<usize>() / 2 + region_count;
    memory::need(most * (size_of::<Chain>() + 8 * size_of::<Vec2>()) + region_count * size_of::<Vec<Vec<ChainUse>>>())?;
    let mut chains = Vec::with_capacity(most);
    // open chains start and end at junction points (3+ regions meet)
    for y in 0..=t.h {
        ct.check()?;
        for x in 0..=t.w {
            if t.degree(x, y) < 3 {
                continue;
            }
            for dir in 0..4 {
                if t.exists(x, y, dir) && !t.visited(x, y, dir) {
                    chains.push(t.walk(x, y, dir));
                }
            }
        }
    }
    // whatever is left over are pure cycles (a region enclosed by a single neighbour); every
    // cycle contains a horizontal crack, so sweeping those finds them all
    for y in 0..=t.h {
        ct.check()?;
        for x in 0..t.w {
            if t.exists(x, y, E) && !t.visited(x, y, E) {
                chains.push(t.walk(x, y, E));
            }
        }
    }
    let region_loops = t.assemble(&chains, region_count);
    Ok(Graph { chains, region_loops })
}

impl Tracer<'_> {
    #[inline]
    fn reg(&self, x: i32, y: i32) -> i32 {
        if (x as u32) < self.w as u32 && (y as u32) < self.h as u32 { self.region[(y * self.w + x) as usize] } else { -1 }
    }

    #[inline]
    fn exists(&self, x: i32, y: i32, dir: usize) -> bool {
        match dir {
            E => x < self.w && self.reg(x, y - 1) != self.reg(x, y),
            S => y < self.h && self.reg(x - 1, y) != self.reg(x, y),
            W => x > 0 && self.reg(x - 1, y - 1) != self.reg(x - 1, y),
            _ => y > 0 && self.reg(x - 1, y - 1) != self.reg(x, y - 1),
        }
    }

    #[inline]
    fn slot(&mut self, x: i32, y: i32, dir: usize) -> &mut bool {
        match dir {
            E => &mut self.h_visited[(y * self.w + x) as usize],
            S => &mut self.v_visited[(y * (self.w + 1) + x) as usize],
            W => &mut self.h_visited[(y * self.w + x - 1) as usize],
            _ => &mut self.v_visited[((y - 1) * (self.w + 1) + x) as usize],
        }
    }

    #[inline]
    fn visited(&mut self, x: i32, y: i32, dir: usize) -> bool {
        *self.slot(x, y, dir)
    }

    #[inline]
    fn degree(&self, x: i32, y: i32) -> usize {
        let (a, b, c, d) = (self.reg(x - 1, y - 1), self.reg(x, y - 1), self.reg(x - 1, y), self.reg(x, y));
        (x < self.w && b != d) as usize + (y < self.h && c != d) as usize + (x > 0 && a != c) as usize + (y > 0 && a != b) as usize
    }

    /// Regions left and right of the crack leaving (x, y) toward `dir`; y points down.
    fn sides(&self, x: i32, y: i32, dir: usize) -> (i32, i32) {
        match dir {
            E => (self.reg(x, y - 1), self.reg(x, y)),
            S => (self.reg(x, y), self.reg(x - 1, y)),
            W => (self.reg(x - 1, y), self.reg(x - 1, y - 1)),
            _ => (self.reg(x - 1, y - 1), self.reg(x, y - 1)),
        }
    }

    fn walk(&mut self, start_x: i32, start_y: i32, start_dir: usize) -> Chain {
        let mut points = vec![v2(start_x as f64, start_y as f64)];
        let (left, right) = self.sides(start_x, start_y, start_dir);
        let (mut x, mut y, mut dir) = (start_x, start_y, start_dir);
        let mut closed = false;
        loop {
            *self.slot(x, y, dir) = true;
            x += DX[dir];
            y += DY[dir];
            points.push(v2(x as f64, y as f64));
            if self.degree(x, y) != 2 {
                break; // a junction (covers loops hanging off one junction too)
            }
            if x == start_x && y == start_y {
                closed = true;
                break;
            }
            let back = (dir + 2) & 3;
            if let Some(d) = (0..4).find(|&d| d != back && self.exists(x, y, d)) {
                dir = d;
            }
        }
        Chain { points, left, right, closed, curve: Vec::new() }
    }

    fn assemble(&self, chains: &[Chain], region_count: usize) -> Vec<Vec<Vec<ChainUse>>> {
        let mut loops: Vec<Vec<Vec<ChainUse>>> = vec![Vec::new(); region_count];
        let mut by_departure: HashMap<(i32, i32, usize), ChainUse> = HashMap::new();
        for (i, c) in chains.iter().enumerate() {
            let p = &c.points;
            let last = p.len() - 1;
            for (region, forward) in [(c.left, true), (c.right, false)] {
                if region < 0 {
                    continue;
                }
                let me = ChainUse { chain: i, forward };
                if c.closed {
                    // a closed chain is a complete loop for each side on its own
                    loops[region as usize].push(vec![me]);
                } else if forward {
                    by_departure.insert((self.point_id(p[0]), region, dir_between(p[0], p[1])), me);
                } else {
                    by_departure.insert((self.point_id(p[last]), region, dir_between(p[last], p[last - 1])), me);
                }
            }
        }

        let mut seen = HashSet::new();
        for (i, c) in chains.iter().enumerate() {
            if c.closed {
                continue;
            }
            for (region, forward) in [(c.left, true), (c.right, false)] {
                let start = ChainUse { chain: i, forward };
                if region < 0 || seen.contains(&start) {
                    continue;
                }
                let mut ring = Vec::new();
                let mut cur = start;
                loop {
                    ring.push(cur);
                    seen.insert(cur);
                    let p = &chains[cur.chain].points;
                    let last = p.len() - 1;
                    let (end, arrive) = if cur.forward {
                        (self.point_id(p[last]), dir_between(p[last - 1], p[last]))
                    } else {
                        (self.point_id(p[0]), dir_between(p[1], p[0]))
                    };
                    let next = TURN_ORDER
                        .iter()
                        .find_map(|t| by_departure.get(&(end, region, (arrive + t) & 3)))
                        .expect("boundary graph inconsistency: no successor at junction");
                    if *next == start {
                        break;
                    }
                    cur = *next;
                }
                loops[region as usize].push(ring);
            }
        }
        loops
    }

    fn point_id(&self, p: Vec2) -> i32 {
        p.y as i32 * (self.w + 1) + p.x as i32
    }
}

fn dir_between(a: Vec2, b: Vec2) -> usize {
    if b.x > a.x {
        E
    } else if b.x < a.x {
        W
    } else if b.y > a.y {
        S
    } else {
        N
    }
}
