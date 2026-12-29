//! Small text (letters up to 28 px) has strokes about one pixel wide. On the pixel lattice such
//! strokes fall apart into specks: nearest-colour labelling loses the half-covered pixels,
//! 4-connectivity cuts the diagonals, and the absorption pass eats the rest. This stage finds rows
//! of small letter-sized marks on a flat background, measures how much ink covers each pixel, and
//! re-segments only those rows on a finer lattice. The marks are erased from the main label map,
//! so everything else traces exactly as it would on a picture without the text; the letters are
//! then set into the enclosing region as holes that share their curves.

use crate::color::Lab;
use crate::document::PaletteEntry;
use crate::image::{Image, Rgba};
use crate::memory;
use crate::par::{self, Cancel, Halt};
use crate::regions::{self, Regions};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};

/// One word or line of small text, re-segmented on a finer lattice than the image.
pub struct TextPatch {
    /// Any source pixel of the text; after relabelling it lies in the enclosing region.
    pub anchor: usize,
    /// Source position of the patch's top-left corner.
    pub x: i32,
    pub y: i32,
    /// Size on the fine lattice (source pixels times [`SCALE`]).
    pub width: usize,
    pub height: usize,
    /// 0 = background, 1 = ink, on the fine lattice.
    pub labels: Vec<i32>,
    /// Background-to-ink blend whose 50% crossing is the letter edge.
    pub coverage: Image,
    pub back_label: i32,
    pub ink_label: i32,
}

pub const SCALE: usize = 4;
/// Curve tolerance for letters, as a share of the picture's own (medium detail: 0.18 source px).
pub const FIT_TOLERANCE_SHARE: f64 = 0.36;
/// Tallest mark treated as a small letter; bigger ones trace well on the pixel lattice.
const MAX_LETTER_HEIGHT: i32 = 28;
const MIN_LETTER_HEIGHT: i32 = 5;
/// A row needs this many letters, or joined letters this many heights wide.
const MIN_LETTERS: usize = 3;
const MIN_RUN_ASPECT: f64 = 2.0;
/// Widest gap inside a row, in letter heights: comma plus space between two x-height letters.
const MAX_WORD_GAP: f64 = 1.5;
/// Smallest region that counts as a background or a shape of its own.
const MIN_BACK_AREA: i32 = 400;
/// Oklab distance from the background: mark pixels, and the peak a real mark reaches.
const MARK_DIST: f32 = 0.07;
const MARK_PEAK: f32 = 0.13;
/// Oklab distance up to which two shades around a mark are one background: noise flickers between
/// two close greys, and a letter may cross from one onto the other.
const SAME_BACK: f32 = 0.06;
/// The pixels this near to a mark take its background, so the letter lies in it as a whole.
const HALO: usize = 2;
/// Ink coverage at which the letter edge is placed.
const EDGE_COVERAGE: f64 = 0.45;
/// Coverage under this is JPEG ringing, not ink.
const RINGING_COVERAGE: f64 = 0.10;
/// Largest share of mark pixels allowed off the background-ink colour line.
const MAX_OFF_AXIS_SHARE: f64 = 0.15;
const BLOCK_SIZE: i32 = 8;
/// Share of a mark's peak contrast below which pixels are a ringing bridge, not ink.
const BRIDGE_SHARE: f32 = 0.25;
/// Contrast a dot or dash needs, relative to its row, to be punctuation and not noise.
const DOT_PEAK_SHARE: f32 = 0.4;
const MARGIN: i32 = 3;
/// Pixels a palette colour needs outside small marks to count as one of the picture's own.
const MIN_SOLID: i32 = 60;

/// How many times further a straight stroke spreads along itself than across (as variance).
const BAR_SPREAD: f64 = 30.0;

const UNSET: i32 = -1;
const UNUSABLE: i32 = -2;

struct Mark {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    /// Enclosing background region.
    region: i32,
    peak: f32,
    pixels: Vec<usize>,
}

impl Mark {
    fn new(region: i32) -> Self {
        Mark { x0: i32::MAX, y0: i32::MAX, x1: -1, y1: -1, region, peak: 0.0, pixels: Vec::new() }
    }
    fn w(&self) -> i32 {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> i32 {
        self.y1 - self.y0 + 1
    }
    /// One straight stroke: a ruled line or a dash, whatever its slope, but no joined-up word.
    fn is_bar(&self, w: usize) -> bool {
        let at = |i: usize| ((i % w) as f64, (i / w) as f64);
        let n = self.pixels.len() as f64;
        let (mut mx, mut my) = (0.0, 0.0);
        for (x, y) in self.pixels.iter().map(|&i| at(i)) {
            mx += x / n;
            my += y / n;
        }
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (x, y) in self.pixels.iter().map(|&i| at(i)) {
            let (dx, dy) = (x - mx, y - my);
            xx += dx * dx;
            xy += dx * dy;
            yy += dy * dy;
        }
        let root = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
        xx + yy + root >= BAR_SPREAD * (xx + yy - root)
    }
    fn add(&mut self, i: usize, w: usize) {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        self.pixels.push(i);
        self.x0 = self.x0.min(x);
        self.x1 = self.x1.max(x);
        self.y0 = self.y0.min(y);
        self.y1 = self.y1.max(y);
    }
}

/// Labels and coverage of a patch, per fine pixel.
const PATCH_BYTES: usize = 8;

struct Word {
    marks: Vec<usize>,
    ink: Rgba,
    back_label: i32,
    ink_label: i32,
}

/// Finds the text rows, erases them from `labels` and appends their ink colours to `palette` (at
/// most `max_colors` entries; beyond that the nearest existing colour is used).
pub fn extract(img: &Image, labels: &mut [i32], palette: &mut Vec<PaletteEntry>, max_colors: i32, ct: Cancel) -> Result<Vec<TextPatch>, Halt> {
    let seg = regions::components(labels, img.width, img.height, ct)?;
    let mut owner = vec![0i32; labels.len()]; // mark id + 1
    let marks = find_marks(img, labels, palette, &seg, &mut owner, ct)?;
    // a palette colour only the letters' own fringes made up is a guess at their ink, not a colour
    // of the picture: the ink measured here is better
    let mut solid = vec![0i32; palette.len()];
    for (&l, &o) in labels.iter().zip(&owner) {
        if l >= 0 && (o == 0 || marks[o as usize - 1].h() > MAX_LETTER_HEIGHT) {
            solid[l as usize] += 1;
        }
    }
    let left = solid.iter().filter(|&&n| n > 0).count() as i32;

    let mut rows = find_rows(&marks, img.width, ct)?;
    rows.sort_by_key(|r| Reverse(tallest(&marks, r)));
    let mut words: Vec<Word> = Vec::new();
    for row in rows {
        ct.check()?;
        let back_label = seg.palette[marks[row[0]].region as usize];
        let back = palette[back_label as usize].color;
        for (all, ink) in split_by_ink(img, &marks, &row, back) {
            // an icon beside the text has colours of its own: it stays with the main trace
            let word: Vec<usize> = all.into_iter().filter(|&m| off_axis_share(img, &marks[m], back, ink) <= MAX_OFF_AXIS_SHARE).collect();
            if word.is_empty() {
                continue;
            }
            let ink_label = ink_label(palette, &solid, back_label, ink, max_colors - left);
            if ink_label != back_label {
                words.push(Word { marks: word, ink, back_label, ink_label });
            } // else no colour is left to draw it in
        }
    }
    let size = |word: &Word| -> usize {
        let marks = || word.marks.iter().map(|&m| &marks[m]);
        let w = marks().map(|m| m.x1).max().unwrap() - marks().map(|m| m.x0).min().unwrap() + 1 + 2 * MARGIN;
        let h = marks().map(|m| m.y1).max().unwrap() - marks().map(|m| m.y0).min().unwrap() + 1 + 2 * MARGIN;
        w as usize * h as usize * SCALE * SCALE
    };
    memory::need(words.iter().map(size).sum::<usize>() * PATCH_BYTES)?;
    let patches = par::map(words.len(), ct, |k| build(img, &owner, &marks, &words[k], palette[words[k].back_label as usize].color, ct))?;
    let patches = patches.into_iter().collect::<Result<Vec<_>, _>>()?;
    for word in &words {
        for &m in &word.marks {
            for &i in &marks[m].pixels {
                labels[i] = word.back_label;
            }
        }
    }
    // the last touch of another shade around the letters goes as well
    let (w, h) = (img.width, img.height);
    let colors: Vec<Lab> = palette.iter().map(|e| Lab::of(e.color)).collect();
    for word in &words {
        for &i in word.marks.iter().flat_map(|&m| &marks[m].pixels) {
            let (x, y) = (i % w, i / w);
            for yy in y.saturating_sub(HALO)..=(y + HALO).min(h - 1) {
                for l in &mut labels[yy * w + x.saturating_sub(HALO)..=yy * w + (x + HALO).min(w - 1)] {
                    if *l >= 0 && *l != word.back_label && colors[*l as usize].dist_sq(&colors[word.back_label as usize]) < SAME_BACK * SAME_BACK {
                        *l = word.back_label;
                    }
                }
            }
        }
    }
    Ok(patches)
}

fn tallest(marks: &[Mark], row: &[usize]) -> i32 {
    row.iter().map(|&m| marks[m].h()).max().unwrap_or(0)
}

#[inline]
fn dist_sq(px: &[u8], i: usize, back: &Lab) -> f32 {
    Lab::from_rgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]).dist_sq(back)
}

fn peak(px: &[u8], m: &Mark, back: &Lab) -> f32 {
    m.pixels.iter().fold(0.0, |p, &i| p.max(dist_sq(px, i, back)))
}

/// Pixels of the 3x3 block around `i`, itself included, in reading order.
fn around(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    (y.saturating_sub(1)..=(y + 1).min(h - 1)).flat_map(move |yy| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |xx| yy * w + xx))
}

/// Marks: 8-connected groups of pixels that are not plain background, i.e. outside every large
/// region, or inside one but clearly off its colour (letters the absorption pass already ate).
fn find_marks(img: &Image, labels: &[i32], palette: &[PaletteEntry], seg: &Regions, owner: &mut [i32], ct: Cancel) -> Result<Vec<Mark>, Halt> {
    let (w, h) = (img.width, img.height);
    let px = &img.pixels;
    let lab: Vec<Lab> = palette.iter().map(|e| Lab::of(e.color)).collect();
    let mut is_mark = vec![false; labels.len()];
    par::rows(&mut is_mark, w, ct, |y, row| {
        for (x, m) in row.iter_mut().enumerate() {
            let i = y * w + x;
            *m = labels[i] >= 0
                && (seg.area[seg.id[i] as usize] < MIN_BACK_AREA || dist_sq(px, i, &lab[labels[i] as usize]) > MARK_DIST * MARK_DIST);
        }
    })?;

    let mut marks: Vec<Mark> = Vec::new();
    let mut stack = Vec::new();
    for s in 0..is_mark.len() {
        if !is_mark[s] || owner[s] != 0 {
            continue;
        }
        let mut m = Mark::new(UNSET);
        let mut beside: Vec<(i32, i32)> = Vec::new(); // the regions around it and how much they touch
        let id = marks.len() as i32 + 1;
        owner[s] = id;
        stack.push(s);
        while let Some(i) = stack.pop() {
            m.add(i, w);
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                m.region = UNUSABLE;
            }
            for j in around(i, w, h) {
                if is_mark[j] {
                    if owner[j] == 0 {
                        owner[j] = id;
                        stack.push(j);
                    }
                } else if labels[j] < 0 {
                    m.region = UNUSABLE;
                } else {
                    match beside.iter_mut().find(|b| b.0 == seg.id[j]) {
                        Some(b) => b.1 += 1,
                        None => beside.push((seg.id[j], 1)),
                    }
                }
            }
        }
        if m.region != UNUSABLE
            && let Some(&(main, _)) = beside.iter().max_by_key(|b| (b.1, Reverse(b.0)))
        {
            let color = |r: i32| &lab[seg.palette[r as usize] as usize];
            let one = beside.iter().all(|b| color(b.0).dist_sq(color(main)) < SAME_BACK * SAME_BACK);
            m.region = if one { main } else { UNUSABLE };
        }
        marks.push(m);
    }
    let back_of = |m: &Mark| lab[seg.palette[m.region as usize] as usize];
    for k in 0..marks.len() {
        if marks[k].region >= 0 && marks[k].h() <= MAX_LETTER_HEIGHT {
            let back = back_of(&marks[k]);
            marks[k].peak = peak(px, &marks[k], &back);
            split(px, w, h, &mut marks, owner, k, &back);
        }
    }
    for m in &mut marks {
        if m.region >= 0 && m.h() <= MAX_LETTER_HEIGHT && is_block(px, w, m, &back_of(m)) {
            m.region = UNUSABLE;
        }
    }
    Ok(marks)
}

/// JPEG ringing bridges neighbouring marks (an icon and the word beside it). Where only pixels far
/// weaker than the mark's peak join two parts, each part becomes a mark of its own and the weak
/// pixels go to the part they are closest to.
fn split(px: &[u8], w: usize, h: usize, marks: &mut Vec<Mark>, owner: &mut [i32], k: usize, back: &Lab) {
    if marks[k].w() <= marks[k].h() {
        return;
    }
    let (id, before) = (k as i32 + 1, marks.len() as i32);
    let whole = std::mem::replace(&mut marks[k], Mark::new(UNUSABLE));
    for &i in &whole.pixels {
        owner[i] = -1;
    }
    let strong = |i: usize| dist_sq(px, i, back) >= BRIDGE_SHARE * BRIDGE_SHARE * whole.peak;
    let mut parts: Vec<Mark> = Vec::new();
    let mut queue = VecDeque::new();
    let mut stack = Vec::new();
    for &s in &whole.pixels {
        if owner[s] != -1 || !strong(s) {
            continue;
        }
        let part = if parts.is_empty() { id } else { before + parts.len() as i32 };
        parts.push(Mark::new(whole.region));
        owner[s] = part;
        stack.push(s);
        while let Some(i) = stack.pop() {
            queue.push_back(i);
            for j in around(i, w, h) {
                if owner[j] == -1 && strong(j) {
                    owner[j] = part;
                    stack.push(j);
                }
            }
        }
    }
    while let Some(i) = queue.pop_front() {
        let part = owner[i];
        parts[if part == id { 0 } else { (part - before) as usize }].add(i, w);
        for j in around(i, w, h) {
            if owner[j] == -1 {
                owner[j] = part;
                queue.push_back(j);
            }
        }
    }
    for m in &mut parts {
        m.peak = peak(px, m, back);
    }
    let mut parts = parts.into_iter();
    marks[k] = parts.next().expect("a mark's strongest pixel is strong");
    marks.extend(parts);
}

/// Does the mark hold a solid square of ink? No stroke of a small letter is that thick; colour
/// swatches, bullets and icons are, and they trace well as they are.
fn is_block(px: &[u8], w: usize, m: &Mark, back: &Lab) -> bool {
    if m.w() < BLOCK_SIZE || m.h() < BLOCK_SIZE {
        return false;
    }
    let (mw, mh) = (m.w() as usize, m.h() as usize);
    let mut side = vec![0i32; (mw + 1) * (mh + 1)]; // largest full square ending at each pixel
    for &i in &m.pixels {
        if dist_sq(px, i, back) > 0.25 * m.peak {
            side[(i / w - m.y0 as usize + 1) * (mw + 1) + i % w - m.x0 as usize + 1] = 1;
        }
    }
    for y in 1..=mh {
        for x in 1..=mw {
            let k = y * (mw + 1) + x;
            if side[k] != 0 {
                side[k] = 1 + side[k - 1].min(side[k - mw - 1]).min(side[k - mw - 2]);
                if side[k] >= BLOCK_SIZE {
                    return true;
                }
            }
        }
    }
    false
}

/// Rows of letter-sized marks on one background, left to right, with their dots and dashes.
fn find_rows(marks: &[Mark], w: usize, ct: Cancel) -> Result<Vec<Vec<usize>>, Halt> {
    let mut usable: Vec<usize> = (0..marks.len()).filter(|&m| marks[m].region >= 0 && marks[m].h() <= MAX_LETTER_HEIGHT).collect();
    usable.sort_by_key(|&m| (marks[m].x0, marks[m].y0));
    let letters: Vec<usize> =
        usable.iter().copied().filter(|&m| marks[m].h() >= MIN_LETTER_HEIGHT && marks[m].peak >= MARK_PEAK * MARK_PEAK).collect();
    let mut parent: Vec<usize> = (0..letters.len()).collect();
    fn root(parent: &mut [usize], mut a: usize) -> usize {
        while parent[a] != a {
            parent[a] = parent[parent[a]];
            a = parent[a];
        }
        a
    }
    let bands = Bands::new(marks, &letters);
    for a in 0..letters.len() {
        if a % 1024 == 0 {
            ct.check()?;
        }
        let p = &marks[letters[a]];
        for band in bands.between(p.y0 - MAX_LETTER_HEIGHT, p.y1) {
            for &b in &band[band.partition_point(|&b| b <= a)..] {
                let q = &marks[letters[b]];
                let gap = (q.x0 - p.x1) as f64;
                if gap > MAX_WORD_GAP * MAX_LETTER_HEIGHT as f64 {
                    break; // sorted by x0: nothing closer follows
                }
                if p.region != q.region {
                    continue;
                }
                let (tall, low) = (p.h().max(q.h()), p.h().min(q.h()));
                let overlap = p.y1.min(q.y1) - p.y0.max(q.y0) + 1;
                if gap <= MAX_WORD_GAP * tall as f64 && low * 5 >= tall * 2 && overlap * 2 >= low {
                    let (rb, ra) = (root(&mut parent, b), root(&mut parent, a));
                    parent[rb] = ra;
                }
            }
        }
    }
    let mut group: HashMap<usize, usize> = HashMap::new();
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (i, &m) in letters.iter().enumerate() {
        let r = root(&mut parent, i);
        let g = *group.entry(r).or_insert_with(|| {
            rows.push(Vec::new());
            rows.len() - 1
        });
        rows[g].push(m);
    }
    rows.retain(|r| is_row(marks, r) && !(r.len() == 1 && marks[r[0]].is_bar(w)));
    let mut taken: HashSet<usize> = rows.iter().flatten().copied().collect();
    let bands = Bands::new(marks, &usable);
    for (i, row) in rows.iter_mut().enumerate() {
        if i % 256 == 0 {
            ct.check()?;
        }
        let height = tallest(marks, row);
        let faint = DOT_PEAK_SHARE * DOT_PEAK_SHARE * row.iter().fold(0f32, |p, &m| p.max(marks[m].peak)); // weaker specks are ringing
        let x0 = row.iter().map(|&m| marks[m].x0).min().unwrap() - height;
        let x1 = row.iter().map(|&m| marks[m].x1).max().unwrap() + height;
        let y0 = row.iter().map(|&m| marks[m].y0).min().unwrap() - height / 3;
        let y1 = row.iter().map(|&m| marks[m].y1).max().unwrap() + height / 3;
        let region = marks[row[0]].region;
        for band in bands.between(y0, y1) {
            // sorted by x0, and no mark that counts is wider than twice the height
            for &u in &band[band.partition_point(|&u| marks[usable[u]].x0 < x0 - 2 * height)..] {
                let k = usable[u];
                let m = &marks[k];
                if m.x0 > x1 {
                    break;
                }
                if taken.contains(&k) || m.region != region || m.w() > 2 * height || m.peak < faint {
                    continue;
                }
                if m.x1 >= x0 && m.y0 >= y0 && m.y1 <= y1 {
                    row.push(k);
                    taken.insert(k);
                }
            }
        }
        row.sort_by_key(|&m| (marks[m].x0, marks[m].y0));
    }
    Ok(rows)
}

/// Marks by the height of their upper edge, so that a page full of text is not searched as a whole
/// for the neighbours of every letter.
struct Bands(Vec<Vec<usize>>);

impl Bands {
    /// Positions in `list` per band, in the order of the list.
    fn new(marks: &[Mark], list: &[usize]) -> Bands {
        let mut bands = Vec::new();
        for (i, &m) in list.iter().enumerate() {
            let k = (marks[m].y0 / MAX_LETTER_HEIGHT) as usize;
            if bands.len() <= k {
                bands.resize(k + 1, Vec::new());
            }
            bands[k].push(i);
        }
        Bands(bands)
    }

    /// The bands with all marks whose upper edge lies between the two heights.
    fn between(&self, y0: i32, y1: i32) -> &[Vec<usize>] {
        let to = ((y1.max(0) / MAX_LETTER_HEIGHT) as usize + 1).min(self.0.len());
        &self.0[((y0.max(0) / MAX_LETTER_HEIGHT) as usize).min(to)..to]
    }
}

fn is_row(marks: &[Mark], row: &[usize]) -> bool {
    let height = tallest(marks, row);
    row.len() >= MIN_LETTERS
        || row.iter().map(|&m| marks[m].w()).sum::<i32>() as f64 >= MIN_RUN_ASPECT * height as f64
        || (row.len() == 2
            && 3 * (marks[row[1]].x0 - marks[row[0]].x1) <= height
            && 4 * marks[row[0]].h().min(marks[row[1]].h()) >= 3 * height)
}

/// Ink colour of a row; words clearly paler than, or of another hue to, the row's strongest ink (a
/// grey word after a black one) get their own.
fn split_by_ink(img: &Image, marks: &[Mark], row: &[usize], back: Rgba) -> Vec<(Vec<usize>, Rgba)> {
    let height = tallest(marks, row);
    // letters make the words; a dot or dash is too small to measure and joins the nearest one
    let mut words: Vec<Vec<usize>> = Vec::new();
    let mut end = 0;
    for &m in row.iter().filter(|&&m| marks[m].h() >= MIN_LETTER_HEIGHT) {
        if words.is_empty() || marks[m].x0 - end > (height / 5).max(2) {
            words.push(Vec::new());
        }
        end = if words.len() == 1 && words[0].is_empty() { marks[m].x1 } else { end.max(marks[m].x1) };
        words.last_mut().unwrap().push(m);
    }
    let spans: Vec<(i32, i32)> =
        words.iter().map(|v| (v.iter().map(|&m| marks[m].x0).min().unwrap(), v.iter().map(|&m| marks[m].x1).max().unwrap())).collect();
    for &m in row.iter().filter(|&&m| marks[m].h() < MIN_LETTER_HEIGHT) {
        let gap = |s: (i32, i32)| (s.0 - marks[m].x1).max(marks[m].x0 - s.1).max(0);
        let mut near = 0;
        for k in 1..spans.len() {
            if gap(spans[k]) < gap(spans[near]) {
                near = k;
            }
        }
        words[near].push(m);
    }
    words.sort_by_key(|v| Reverse(v.iter().map(|&m| marks[m].pixels.len()).sum::<usize>()));
    let mut groups: Vec<(Vec<usize>, Rgba)> = Vec::new();
    for word in words {
        let ink = estimate_ink(img, marks, &word, back);
        match groups.iter_mut().find(|g| same_ink(g.1, ink, back)) {
            Some(g) => g.0.extend(word),
            None => groups.push((word, ink)),
        }
    }
    for g in &mut groups {
        g.1 = estimate_ink(img, marks, &g.0, back);
    }
    groups
}

/// From `b` to `a`, per channel.
fn diff(a: Rgba, b: Rgba) -> [f64; 3] {
    [a.r as f64 - b.r as f64, a.g as f64 - b.g as f64, a.b as f64 - b.b as f64]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn same_ink(a: Rgba, b: Rgba, back: Rgba) -> bool {
    let (a, b) = (diff(a, back), diff(b, back));
    let (la, lb) = (dot(a, a).sqrt(), dot(b, b).sqrt());
    if la < 1.0 || lb < 1.0 {
        return true;
    }
    dot(a, b) / (la * lb) > 0.98 && la.min(lb) > 0.62 * la.max(lb)
}

/// Mean of the 8% of mark pixels farthest from the background.
fn estimate_ink(img: &Image, marks: &[Mark], word: &[usize], back: Rgba) -> Rgba {
    let px = &img.pixels;
    let sq = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
    let mut far: Vec<(Reverse<i32>, usize)> = word
        .iter()
        .flat_map(|&m| &marks[m].pixels)
        .map(|&i| (Reverse(sq(px[i * 4], back.r) + sq(px[i * 4 + 1], back.g) + sq(px[i * 4 + 2], back.b)), i))
        .collect();
    far.sort_unstable();
    let n = far.len().min((far.len() * 8 / 100).max(3));
    let mut sum = [0u64; 3];
    for &(_, i) in &far[..n] {
        for c in 0..3 {
            sum[c] += px[i * 4 + c] as u64;
        }
    }
    let n = n as u64;
    Rgba::opaque((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8)
}

/// Share of a mark's pixels that are not a blend of background and ink (other colours present).
fn off_axis_share(img: &Image, mark: &Mark, back: Rgba, ink: Rgba) -> f64 {
    let u = diff(ink, back);
    let uu = dot(u, u);
    if uu < 1.0 {
        return 1.0;
    }
    let off = mark.pixels.iter().filter(|&&i| {
        let p = &img.pixels[i * 4..];
        let v = diff(Rgba::opaque(p[0], p[1], p[2]), back);
        let t = dot(v, u) / uu;
        let e = [v[0] - t * u[0], v[1] - t * u[1], v[2] - t * u[2]];
        dot(e, e) > 0.09 * uu
    });
    off.count() as f64 / mark.pixels.len() as f64
}

/// Palette entry to paint the ink with. Thin strokes never reach their full colour, so a palette
/// colour a little further along the same background-to-ink direction is the same ink.
fn ink_label(palette: &mut Vec<PaletteEntry>, solid: &[i32], back_label: i32, ink: Rgba, max_new: i32) -> i32 {
    let back = palette[back_label as usize].color;
    let v = diff(ink, back);
    let len = dot(v, v).sqrt();
    let mut best = -1;
    let mut best_off = f64::MAX;
    for (c, entry) in palette.iter().enumerate() {
        if c as i32 == back_label || (c < solid.len() && max_new > 0 && solid[c] < MIN_SOLID) {
            continue;
        }
        let u = diff(entry.color, back);
        let uu = dot(u, u);
        if uu < 1.0 {
            continue;
        }
        let t = dot(v, u) / uu;
        let e = [v[0] - t * u[0], v[1] - t * u[1], v[2] - t * u[2]];
        let off = dot(e, e).sqrt() / len;
        if !(0.85..=1.12).contains(&t) || off > 0.15 {
            continue;
        }
        let score = off + (1.0 - t).abs();
        if score < best_off {
            best_off = score;
            best = c as i32;
        }
    }
    if best >= 0 {
        return best;
    }
    if palette.len() as i32 - (solid.len() as i32) < max_new {
        palette.push(PaletteEntry { color: ink, pixel_count: 0, gradient: None, solid: false });
        return palette.len() as i32 - 1;
    }
    // no colour slot left: nearest existing colour, hue before lightness (grey text must not turn teal)
    let lab = Lab::of(ink);
    let mut bd = f32::MAX;
    for (c, entry) in palette.iter().enumerate() {
        let q = Lab::of(entry.color);
        let (dl, da, db) = (q.l - lab.l, 3.0 * (q.a - lab.a), 3.0 * (q.b - lab.b));
        let d = dl * dl + da * da + db * db;
        if d < bd {
            bd = d;
            best = c as i32;
        }
    }
    best
}

/// Ink coverage of the marks, enlarged with a Catmull-Rom kernel and cut at the letter edge.
fn build(img: &Image, owner: &[i32], all: &[Mark], word: &Word, back: Rgba, ct: Cancel) -> Result<TextPatch, Halt> {
    let (w, h) = (img.width as i32, img.height as i32);
    let marks = || word.marks.iter().map(|&m| &all[m]);
    let x0 = marks().map(|m| m.x0).min().unwrap() - MARGIN;
    let y0 = marks().map(|m| m.y0).min().unwrap() - MARGIN;
    let pw = (marks().map(|m| m.x1).max().unwrap() + MARGIN + 1 - x0) as usize;
    let ph = (marks().map(|m| m.y1).max().unwrap() + MARGIN + 1 - y0) as usize;
    let mine: HashSet<usize> = word.marks.iter().copied().collect();
    let u = diff(word.ink, back);
    let uu = dot(u, u);

    // coverage of the marks and of the plain background within one pixel of them
    let mut cover = vec![0f64; pw * ph];
    for m in marks() {
        for &i in &m.pixels {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y) = (i as i32 % w + dx, i as i32 / w + dy);
                    if x < 0 || y < 0 || x >= w || y >= h {
                        continue;
                    }
                    let j = (y * w + x) as usize;
                    if owner[j] != 0 && !mine.contains(&(owner[j] as usize - 1)) {
                        continue;
                    }
                    let p = &img.pixels[j * 4..];
                    let t = dot(diff(Rgba::opaque(p[0], p[1], p[2]), back), u) / uu;
                    cover[(y - y0) as usize * pw + (x - x0) as usize] = if t < RINGING_COVERAGE { 0.0 } else { t.min(1.0) };
                }
            }
        }
    }

    let kernel: [(i32, [f64; 4]); SCALE] = std::array::from_fn(|k| {
        let u = (k as f64 + 0.5) / SCALE as f64 - 0.5;
        let shift = if u < 0.0 { -1 } else { 0 };
        (shift, catmull_rom(u - shift as f64))
    });
    let tap = |at: usize, k: usize, n: usize| ((at / SCALE) as i32 + kernel[at % SCALE].0 - 1 + k as i32).clamp(0, n as i32 - 1) as usize;
    let (fw, fh) = (pw * SCALE, ph * SCALE);
    let mut wide = vec![0f64; fw * ph];
    for y in 0..ph {
        for x in 0..fw {
            let mut s = 0.0;
            for k in 0..4 {
                s += kernel[x % SCALE].1[k] * cover[y * pw + tap(x, k, pw)];
            }
            wide[y * fw + x] = s;
        }
    }
    let mut labels = vec![0i32; fw * fh];
    let mut coverage = Image::blank(fw, fh);
    for y in 0..fh {
        for x in 0..fw {
            let mut s = 0.0;
            for k in 0..4 {
                s += kernel[y % SCALE].1[k] * wide[tap(y, k, ph) * fw + x];
            }
            s = s.clamp(0.0, 1.0);
            // the letter edge goes to 50% so the sub-pixel refinement finds it there
            s = if s < EDGE_COVERAGE { 0.5 * s / EDGE_COVERAGE } else { 0.5 + 0.5 * (s - EDGE_COVERAGE) / (1.0 - EDGE_COVERAGE) };
            let border = x == 0 || y == 0 || x == fw - 1 || y == fh - 1;
            labels[y * fw + x] = (s >= 0.5 && !border) as i32;
            let v = (255.0 * s).round_ties_even() as u8;
            coverage.set(x, y, Rgba::opaque(v, v, v));
        }
    }
    regions::absorb_small(&mut labels, fw, fh, (SCALE * SCALE) as i32, None, ct)?;
    Ok(TextPatch {
        anchor: all[word.marks[0]].pixels[0],
        x: x0,
        y: y0,
        width: fw,
        height: fh,
        labels,
        coverage,
        back_label: word.back_label,
        ink_label: word.ink_label,
    })
}

fn catmull_rom(t: f64) -> [f64; 4] {
    [
        0.5 * (-t + 2.0 * t * t - t * t * t),
        0.5 * (2.0 - 5.0 * t * t + 3.0 * t * t * t),
        0.5 * (t + 4.0 * t * t - 3.0 * t * t * t),
        0.5 * (-t * t + t * t * t),
    ]
}
