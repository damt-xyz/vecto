//! Tests of single stages and of whole small traces. The .NET tests cover the rest through the
//! same public door the app uses.

use crate::color::Lab;
use crate::document::RegionPath;
use crate::geometry::Cubic;
use crate::image::{Image, Rgba};
use crate::math;
use crate::options::Options;
use crate::par::{self, Cancel};
use crate::{Trace, netsort, number, regions, scan, trace};
use std::sync::atomic::{AtomicBool, Ordering};

const WHITE: Rgba = Rgba::opaque(255, 255, 255);
const BLACK: Rgba = Rgba::opaque(0, 0, 0);

fn picture(w: usize, h: usize, color: impl Fn(usize, usize) -> Rgba) -> Image {
    let mut img = Image::blank(w, h);
    for y in 0..h {
        for x in 0..w {
            img.set(x, y, color(x, y));
        }
    }
    img
}

fn run(img: &Image) -> Trace {
    trace(img, &Options::default(), Cancel::never(), None).unwrap()
}

fn grey(v: u8) -> Rgba {
    Rgba::opaque(v, v, v)
}

/// A small fixed sequence of numbers in 0..n.
fn noise(n: u32) -> impl FnMut() -> u32 {
    let mut s = 0x2545_f491_4f6c_dd1du64;
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 32) as u32 % n
    }
}

// ------------------------------------------------------------------------------------- numbers

#[test]
fn maths_agrees_with_the_system() {
    for i in -2000..=2000 {
        let x = i as f64 * 0.00731;
        assert!((math::sin(x) - x.sin()).abs() < 1e-15 && (math::cos(x) - x.cos()).abs() < 1e-15, "{x}");
        if x.cos().abs() > 0.01 {
            assert!((math::tan(x) - x.tan()).abs() < 1e-12 * (1.0 + x.tan().abs()), "{x}");
        }
        let c = i as f64 / 2000.0;
        assert!((math::acos(c) - c.acos()).abs() < 1e-14, "{c}");
        for j in -3..=3 {
            let y = j as f64 * 0.37 + i as f64 * 1e-4;
            assert!((math::atan2(y, x) - y.atan2(x)).abs() < 1e-14, "{y} {x}");
        }
    }
    for n in [5, 12] {
        for i in 1..=1000 {
            let x = i as f64 / 1000.0 * (i % 7 + 1) as f64;
            let e = x.powf(1.0 / n as f64);
            assert!((math::root(x, n) - e).abs() <= 4e-16 * e, "{x} {n}");
        }
    }
    for i in 0..=4096 {
        let x = i as f32 / 4096.0;
        let near = (math::cbrt_f32(x).to_bits() as i64 - x.cbrt().to_bits() as i64).abs() <= 1;
        assert!(near, "{x}");
    }
}

/// These bits must come out on every platform.
#[test]
fn colours_have_the_same_bits_everywhere() {
    let c = Lab::from_rgb(200, 120, 40);
    assert_eq!([c.l, c.a, c.b].map(f32::to_bits), [1059422536, 1032263076, 1039114480]);
}

#[test]
fn numbers_are_written_like_dotnet_does() {
    let two = |v: f64| {
        let mut s = String::new();
        number::fixed(&mut s, v, 2);
        s
    };
    for (v, text) in [(0.0, "0.00"), (1.005, "1.01"), (2.675, "2.68"), (-0.001, "-0.00"), (-1.5, "-1.50"), (999.999, "1000.00"), (1234.5, "1234.50")] {
        assert_eq!(two(v), text);
    }
    let four = |v: f64| {
        let mut s = String::new();
        number::trimmed(&mut s, v, 4);
        s
    };
    for (v, text) in [(0.0, "0"), (0.5, "0.5"), (1.0, "1"), (0.33333, "0.3333"), (0.99999, "1"), (0.0001, "0.0001")] {
        assert_eq!(four(v), text);
    }
}

#[test]
fn sorting_with_ties_is_a_sort() {
    let mut next = noise(50);
    for n in [0, 1, 2, 3, 16, 17, 100, 5000] {
        let mut v: Vec<(u32, usize)> = (0..n).map(|i| (next(), i)).collect();
        let mut expected = v.clone();
        netsort::sort_by(&mut v, &mut |a, b| a.0.cmp(&b.0));
        assert!(v.windows(2).all(|p| p[0].0 <= p[1].0), "{n}");
        v.sort();
        expected.sort();
        assert_eq!(v, expected, "{n}: nothing lost");
    }
}

#[test]
fn parallel_work_comes_back_in_order() {
    assert_eq!(par::map(1000, Cancel::never(), |i| i * i).unwrap(), (0..1000).map(|i| i * i).collect::<Vec<_>>());
    let mut v = vec![0; 1000];
    par::rows(&mut v, 7, Cancel::never(), |y, row| row.fill(y)).unwrap();
    assert!(v.iter().enumerate().all(|(i, &y)| y == i / 7));
    let stop = AtomicBool::new(true);
    assert!(par::map(10, Cancel(&stop), |i| i).is_err());
}

// ------------------------------------------------------------------------------------- regions

/// One label per letter; '.' is transparent.
#[test]
fn work_inside_work_shares_the_processors() {
    use std::sync::atomic::AtomicUsize;
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let out = par::map(64, Cancel::never(), |a| {
        par::map(64, Cancel::never(), |b| {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_micros(200));
            now.fetch_sub(1, Ordering::SeqCst);
            a * 64 + b
        })
        .unwrap()
    });
    assert_eq!(out.unwrap().concat(), (0..64 * 64).collect::<Vec<_>>());
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    assert!(most.load(Ordering::SeqCst) <= processors, "{most:?} at once on {processors} processors");
}

#[test]
fn a_panic_in_one_thread_reaches_the_caller_and_the_threads_go_on() {
    for round in 0..50 {
        let broken = std::panic::catch_unwind(|| {
            par::map(64, Cancel::never(), |i| {
                std::thread::sleep(std::time::Duration::from_micros(50));
                assert!(i != round, "number {i}");
                i
            })
        });
        assert!(broken.is_err());
        assert_eq!(par::map(64, Cancel::never(), |i| i).unwrap(), (0..64).collect::<Vec<_>>());
    }
}

#[test]
fn many_at_once_share_the_threads() {
    std::thread::scope(|s| {
        for k in 0..40 {
            s.spawn(move || {
                for _ in 0..20 {
                    let sums = par::map(30, Cancel::never(), |a| par::map(30, Cancel::never(), |b| a * b + k).unwrap().iter().sum::<usize>()).unwrap();
                    assert_eq!(sums, (0..30).map(|a| a * 435 + 30 * k).collect::<Vec<_>>());
                }
            });
        }
    });
}

#[test]
fn a_block_nobody_has_is_refused() {
    use crate::memory;
    use crate::par::Halt;
    assert_eq!(memory::need(1 << 20), Ok(()));
    assert_eq!(memory::need(1 << 60), Err(Halt::OutOfMemory));
    assert_eq!(memory::need(usize::MAX), Err(Halt::OutOfMemory));
    // neither asking nor the end of a trace, which gives the reserve back, stops other work
    let img = discs(WHITE, &[Rgba::opaque(200, 30, 30)]);
    std::thread::scope(|s| {
        s.spawn(|| (0..30).for_each(|_| drop(run(&img))));
        for _ in 0..20_000 {
            assert!(!memory::is_low());
        }
    });
}

fn map(rows: &[&str]) -> (Vec<i32>, usize, usize) {
    let labels = rows.iter().flat_map(|r| r.bytes()).map(|b| if b == b'.' { -1 } else { (b - b'a') as i32 }).collect();
    (labels, rows[0].len(), rows.len())
}

fn absorb(rows: &[&str], min_area: i32, colors: Option<&[Lab]>) -> Vec<String> {
    let (mut l, w, h) = map(rows);
    regions::absorb_small(&mut l, w, h, min_area, colors, Cancel::never()).unwrap();
    l.chunks(w).map(|r| r.iter().map(|&v| if v < 0 { '.' } else { (b'a' + v as u8) as char }).collect()).collect()
}

#[test]
fn regions_are_numbered_in_reading_order() {
    let (l, w, h) = map(&["aab.", "baa.", "bbab", "aaab"]);
    let r = regions::components(&l, w, h, Cancel::never()).unwrap();
    assert_eq!(r.id, [0, 0, 1, -1, 2, 0, 0, -1, 2, 2, 0, 3, 0, 0, 0, 3]);
    assert_eq!((r.palette, r.area), (vec![0, 1, 1, 1], vec![8, 1, 3, 2]));
}

#[test]
fn a_speck_joins_its_longest_neighbour() {
    assert_eq!(absorb(&["aaaa", "abba", "cccc"], 3, None), ["aaaa", "aaaa", "cccc"]);
    // two rounds: the b's become one with the d first, and are then large enough to stay
    assert_eq!(absorb(&["aaaaaa", "abdbaa", "abbbaa", "aaaaaa"], 3, None), ["aaaaaa", "abbbaa", "abbbaa", "aaaaaa"]);
    // the picture's edge is no transparency, a real hole is one
    assert_eq!(absorb(&["baaa", "aaaa"], 2, None), ["aaaa", "aaaa"]);
    assert_eq!(absorb(&["....", ".b..", "..aa"], 2, None), ["....", "....", "..aa"]);
    // but not every speck of a picture disappears in it
    assert_eq!(absorb(&["....", ".b..", "...."], 2, None), ["....", ".b..", "...."]);
}

#[test]
fn a_speck_joins_the_neighbour_it_looks_like() {
    // near-white noise with a short border to white and a long one to blue
    let rows = ["aaaaaa", "bbccbb", "bbbbbb"];
    let lab = |c: Rgba| Lab::of(c);
    let colors = [lab(WHITE), lab(Rgba::opaque(40, 90, 220)), lab(Rgba::opaque(244, 246, 252))];
    assert_eq!(absorb(&rows, 3, None), ["aaaaaa", "bbbbbb", "bbbbbb"]);
    assert_eq!(absorb(&rows, 3, Some(&colors)), ["aaaaaa", "bbaabb", "bbbbbb"]);
}

// ---------------------------------------------------------------------------------- line scans

#[test]
fn ink_is_told_from_paper() {
    let is_ink = |img: &Image| {
        let tone = scan::Tone::new(img, Cancel::never()).unwrap();
        let ink = scan::to_ink_paper(&tone.grey(Cancel::never()).unwrap());
        ink.pixels.chunks_exact(4).map(|p| p[0] == 0).collect::<Vec<bool>>()
    };
    // faint ink under strongly uneven light
    let lit = picture(160, 120, |x, y| {
        let v = if (30..=32).contains(&y) && (20..140).contains(&x) { 90.0 } else { 250.0 };
        grey((v * (1.0 - 0.55 * x as f64 / 159.0)).round() as u8)
    });
    for (i, ink) in is_ink(&lit).into_iter().enumerate() {
        let (x, y) = (i % 160, i / 160);
        let stroke = (30..=32).contains(&y) && (20..140).contains(&x);
        assert!(!ink || stroke, "stray ink at {x},{y}");
        assert!(ink || !(stroke && x == 70), "the stroke is ink at {x},{y}");
    }
    // a solid mark wider than the window keeps its inside
    let inside = |x: usize, y: usize| (16..80).contains(&x) && (16..80).contains(&y);
    let solid = is_ink(&picture(96, 96, |x, y| if inside(x, y) { BLACK } else { WHITE }));
    assert!(solid.iter().enumerate().all(|(i, &ink)| ink == inside(i % 96, i / 96)));
    assert!(is_ink(&picture(40, 40, |_, _| BLACK)).iter().all(|&i| i));
    // transparent black is nothing, not ink
    assert!(!is_ink(&picture(64, 64, |x, _| if x < 32 { Rgba::default() } else { WHITE })).contains(&true));
}

#[test]
fn a_diagonal_becomes_one_piece() {
    let mut ink: Vec<bool> = (0..64 * 64).map(|i| i % 64 == i / 64 && (8..56).contains(&(i % 64))).collect();
    let pieces = |ink: &[bool]| {
        let l: Vec<i32> = ink.iter().map(|&i| i as i32 - 1).collect();
        regions::components(&l, 64, 64, Cancel::never()).unwrap().count()
    };
    assert_eq!(pieces(&ink), 48);
    scan::bridge_diagonal_contacts(&mut ink, 64, 64);
    assert_eq!(pieces(&ink), 1);
}

// ------------------------------------------------------------------------------------- colours

fn has(t: &Trace, c: Rgba) -> bool {
    t.document.palette.iter().any(|e| e.color == c)
}

/// Discs of the given colours in a row on a background.
fn discs(back: Rgba, colors: &[Rgba]) -> Image {
    picture(100 * colors.len(), 100, |x, y| {
        let (dx, dy) = ((x % 100) as i32 - 50, y as i32 - 50);
        // a soft edge, so the picture is not taken for flat pixel art
        match dx * dx + dy * dy {
            0..1500 => colors[x / 100],
            1500..1560 => {
                let mix = |a: u8, b: u8| ((a as u32 + b as u32) / 2) as u8;
                let c = colors[x / 100];
                Rgba::opaque(mix(c.r, back.r), mix(c.g, back.g), mix(c.b, back.b))
            }
            _ => back,
        }
    })
}

#[test]
fn solid_colours_come_out_exactly() {
    // pairs that used to be averaged: cream and skin, grey and navy, two dark panels
    let colors = [
        Rgba::opaque(0xfc, 0xe4, 0xae),
        Rgba::opaque(0xf6, 0xd9, 0xc4),
        Rgba::opaque(0x3b, 0x40, 0x4d),
        Rgba::opaque(0x24, 0x40, 0x70),
        grey(0x1f),
        grey(0x14),
    ];
    let t = run(&discs(WHITE, &colors));
    for c in colors.into_iter().chain([WHITE]) {
        assert!(has(&t, c), "{c:?} is missing from {:?}", t.document.palette);
    }
}

#[test]
fn noise_does_not_multiply_colours() {
    let mut next = noise(5);
    let mut img = discs(Rgba::opaque(240, 236, 226), &[Rgba::opaque(190, 40, 40), Rgba::opaque(36, 72, 160)]);
    for p in img.pixels.chunks_exact_mut(4) {
        let shift = next() as i32 - 2;
        for v in &mut p[..3] {
            *v = (*v as i32 + shift).clamp(0, 255) as u8;
        }
    }
    let t = run(&img);
    assert_eq!(t.document.palette.len(), 3, "{:?}", t.document.palette);
    let near = |c: Rgba, d: Rgba| [(c.r, d.r), (c.g, d.g), (c.b, d.b)].iter().all(|(a, b)| a.abs_diff(*b) <= 1);
    for c in [Rgba::opaque(240, 236, 226), Rgba::opaque(190, 40, 40), Rgba::opaque(36, 72, 160)] {
        assert!(t.document.palette.iter().any(|e| near(e.color, c)), "{c:?}");
    }
}

#[test]
fn the_rings_of_a_shadow_are_no_colours_of_their_own() {
    // four levels per pixel: every ring has one exact shade, but none fills an area
    let img = picture(240, 240, |x, y| {
        let d = (x.abs_diff(120).max(y.abs_diff(120)) as i32 - 30).max(0);
        if d == 0 { Rgba::opaque(30, 90, 200) } else { grey((120 + 135 * d / 32).min(255) as u8) }
    });
    let t = run(&img);
    assert!(t.document.palette.len() <= 8, "{} colours", t.document.palette.len());
}

#[test]
fn thin_smooth_lines_do_not_vanish() {
    // two pixels wide at 45 degrees, softened over 4x4 samples: every pixel lies at an edge
    let ink = Rgba::opaque(192, 32, 64);
    let img = picture(128, 128, |x, y| {
        let hit = (0..16).filter(|k| {
            let (u, v) = (x as f64 + (k % 4) as f64 / 4.0 + 0.125 - 64.3, y as f64 + (k / 4) as f64 / 4.0 + 0.125 - 64.1);
            (u + v).abs() <= 56.0 && (u - v).abs() <= 2f64.sqrt()
        });
        let t = hit.count() as i32;
        let mix = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * t / 16) as u8;
        Rgba::opaque(mix(255, ink.r), mix(255, ink.g), mix(255, ink.b))
    });
    let t = run(&img);
    let line = t.document.palette.iter().find(|e| e.color.g < 90).expect("the line's colour");
    assert!((120..240).contains(&line.pixel_count), "{} pixels", line.pixel_count);
}

/// Share of the pixels (percent) whose drawn colour is visibly off.
fn visibly_off(img: &Image, t: &Trace) -> f64 {
    let off = (0..img.width * img.height).filter(|&i| {
        let Some(e) = usize::try_from(t.labels[i]).ok().map(|l| &t.document.palette[l]) else { return true };
        let drawn = match &e.gradient {
            Some(g) => g.color_at((i % img.width) as f64 + 0.5, (i / img.width) as f64 + 0.5),
            None => [e.color.r as f64, e.color.g as f64, e.color.b as f64],
        };
        (0..3).any(|c| (drawn[c] - img.pixels[i * 4 + c] as f64).abs() > 14.0)
    });
    off.count() as f64 * 100.0 / t.labels.len() as f64
}

/// A card with a fade from top to bottom on a page of one colour, with an optional white frame.
fn card(page: Rgba, top: Rgba, bottom: Rgba, frame: usize) -> Image {
    picture(400, 300, |x, y| {
        let inside = |d: usize| (60 - d..340 + d).contains(&x) && (50 - d..250 + d).contains(&y);
        let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * (y as f64 - 50.0) / 199.0).round() as u8;
        if inside(0) {
            Rgba::opaque(mix(top.r, bottom.r), mix(top.g, bottom.g), mix(top.b, bottom.b))
        } else if inside(frame) {
            WHITE
        } else {
            page
        }
    })
}

#[test]
fn a_page_in_the_colour_of_a_gradient_keeps_its_own() {
    let rgb = Rgba::opaque;
    // the page is nearly the colour the gradient has somewhere in the middle
    for (page, top, bottom) in [
        (rgb(52, 110, 197), rgb(40, 90, 180), rgb(65, 130, 213)),
        (rgb(246, 75, 42), rgb(227, 63, 26), rgb(255, 87, 62)),
        (rgb(110, 201, 79), rgb(112, 196, 77), rgb(84, 231, 96)),
    ] {
        for frame in [0, 6] {
            let img = card(page, top, bottom, frame);
            let t = run(&img);
            let off = visibly_off(&img, &t);
            assert!(off < 1.0, "{page:?} with frame {frame}: {off:.2} % off, {:?}", t.document.palette);
            assert!(t.document.palette.iter().any(|e| e.gradient.is_some()));
        }
    }
}

#[test]
fn a_fade_to_black_or_white_stays_one_gradient() {
    // the fitted ends lie outside the colour range and must not be cut off there
    for (w, h) in [(200, 150), (320, 90)] {
        let img = picture(w, h, |x, _| grey((x * 255 / (w - 1)) as u8));
        let t = run(&img);
        assert_eq!(t.document.regions.len(), 1, "{w}x{h}: {:?}", t.document.palette);
        assert!(visibly_off(&img, &t) < 0.1);
    }
}

#[test]
fn the_holes_of_letters_on_a_gradient_show_the_gradient() {
    // thick rings: their holes touch nothing of the gradient around them
    let img = picture(500, 300, |x, y| {
        let t = x as f64 / 500.0 * 0.4 + y as f64 / 300.0 * 0.6;
        let back = [20.0 - 10.0 * t, 60.0 - 30.0 * t, 150.0 - 60.0 * t];
        let ring = (0..16).filter(|k| {
            let (u, v) = (x as f64 + (k % 4) as f64 / 4.0 + 0.125, y as f64 + (k / 4) as f64 / 4.0 + 0.125);
            let du = (u - 25.0) % 110.0 - 55.0;
            (25.0..465.0).contains(&u) && du * du + (v - 150.0) * (v - 150.0) < 1600.0 && du * du + (v - 150.0) * (v - 150.0) / 1.69 > 64.0
        });
        let c = ring.count() as f64 / 16.0;
        let mix = |b: f64, l: f64| (b + (l - b) * c).round() as u8;
        Rgba::opaque(mix(back[0], 244.0), mix(back[1], 246.0), mix(back[2], 251.0))
    });
    let t = run(&img);
    for x in [80, 190, 300, 410] {
        let e = &t.document.palette[t.labels[150 * 500 + x] as usize];
        assert!(e.gradient.is_some(), "the hole at {x} is flat {:?}", e.color);
    }
    assert_eq!(t.document.palette.len(), 2, "{:?}", t.document.palette);
}

#[test]
fn outlines_run_on_to_where_they_meet() {
    // discs partly behind a slope: three regions meet off the pixel corners
    let (sky, sun, hill) = (Rgba::opaque(255, 184, 107), Rgba::opaque(255, 243, 214), Rgba::opaque(75, 42, 110));
    for (cx, cy, r, turn, off) in [(100.3, 92.7, 41.0, 1.9, 12.0), (91.6, 104.2, 27.5, 5.0, -7.0), (104.8, 99.1, 55.0, 0.4, 20.0)] {
        let (nx, ny) = (math::cos(turn), math::sin(turn));
        let img = picture(200, 200, |x, y| {
            let mut sum = [0u32; 3];
            for k in 0..64 {
                let (u, v) = (x as f64 + (k % 8) as f64 / 8.0 + 0.0625 - cx, y as f64 + (k / 8) as f64 / 8.0 + 0.0625 - cy);
                let c = if u * nx + v * ny > off { hill } else if u * u + v * v < r * r { sun } else { sky };
                for (s, c) in sum.iter_mut().zip([c.r, c.g, c.b]) {
                    *s += c as u32;
                }
            }
            Rgba::opaque(((sum[0] + 32) / 64) as u8, ((sum[1] + 32) / 64) as u8, ((sum[2] + 32) / 64) as u8)
        });
        let t = run(&img);
        let disc = t.document.regions.iter().find(|p| t.document.palette[p.palette_index].color == sun).expect("the disc");
        let outline = &disc.loops[0];
        assert!(outline.len() <= 6, "{} segments", outline.len());
        let half = (r * r - off * off).sqrt();
        for side in [half, -half] {
            let (x, y) = (cx + nx * off - ny * side, cy + ny * off + nx * side);
            let miss = outline.iter().map(|c| math::min((c.p0.x - x).abs() + (c.p0.y - y).abs(), 99.0)).fold(99.0, math::min);
            assert!(miss < 0.6, "the outlines meet {miss:.2} px off at {x:.1}, {y:.1}");
        }
    }
}

#[test]
fn a_sun_between_the_sky_and_a_mountain_loses_no_pixel() {
    // near the points where all three meet, the sun was taken for sky: it is no blend of sky and mountain
    let (sun, hill) = (Rgba::opaque(255, 243, 214), Rgba::opaque(75, 42, 110));
    let img = picture(300, 240, |x, y| {
        let mut sum = [0.0; 3];
        for k in 0..16 {
            let (u, v) = (x as f64 + (k % 4) as f64 / 4.0 + 0.125, y as f64 + (k / 4) as f64 / 4.0 + 0.125);
            let t = v / 240.0;
            let c = if v > 60.0 + 0.95 * u - 40.0 {
                [75.0, 42.0, 110.0]
            } else if (u - 170.0) * (u - 170.0) + (v - 130.0) * (v - 130.0) < 3600.0 {
                [255.0, 243.0, 214.0]
            } else {
                [228.0 + 27.0 * t, 87.0 + 97.0 * t, 122.0 - 15.0 * t]
            };
            sum = std::array::from_fn(|i| sum[i] + c[i] / 16.0);
        }
        Rgba::opaque(sum[0].round() as u8, sum[1].round() as u8, sum[2].round() as u8)
    });
    let t = run(&img);
    assert!(t.document.palette.iter().any(|e| e.gradient.is_some()));
    for (i, &l) in t.labels.iter().enumerate() {
        let c = img.get(i % 300, i / 300);
        if c == sun || c == hill {
            assert_eq!(t.document.palette[l as usize].color, c, "at {}, {}", i % 300, i / 300);
        }
    }
}

/// A soft-edged shape on a light page; `inside` answers for a point.
fn shape(w: usize, h: usize, inside: impl Fn(f64, f64) -> bool) -> Image {
    let (ink, page) = ([40.0, 60.0, 120.0], [250.0, 246.0, 238.0]);
    picture(w, h, |x, y| {
        let hit = (0..64).filter(|k| inside(x as f64 + (k % 8) as f64 / 8.0 + 0.0625, y as f64 + (k / 8) as f64 / 8.0 + 0.0625));
        let t = hit.count() as f64 / 64.0;
        let mix = |c: usize| (page[c] + (ink[c] - page[c]) * t).round() as u8;
        Rgba::opaque(mix(0), mix(1), mix(2))
    })
}

fn outline_of_the_shape(img: &Image) -> Vec<Cubic> {
    let t = run(img);
    let dark = t.document.regions.iter().find(|r| t.document.palette[r.palette_index].color.r < 100).expect("the shape");
    dark.loops[0].clone()
}

#[test]
fn an_ellipse_is_four_curves() {
    for (a, b, turn) in [(48.0, 30.0, 0.5), (20.0, 14.0, 0.0), (35.0, 33.0, 2.0)] {
        let (cx, cy) = (71.3, 68.6);
        let at = |x: f64, y: f64| {
            let (s, c) = (math::sin(turn), math::cos(turn));
            let (u, v) = ((x - cx) * c + (y - cy) * s, (y - cy) * c - (x - cx) * s);
            ((u / a) * (u / a) + (v / b) * (v / b)).sqrt()
        };
        let curves = outline_of_the_shape(&shape(140, 140, |x, y| at(x, y) < 1.0));
        assert_eq!(curves.len(), 4);
        for c in &curves {
            for i in 0..=8 {
                let p = c.eval(i as f64 / 8.0);
                assert!((at(p.x, p.y) - 1.0).abs() * b < 0.2, "{p:?} is off");
            }
        }
    }
}

#[test]
fn a_flat_curve_is_no_straight_line_and_a_straight_side_no_curve() {
    // the upper side sinks by 1.5 px in the middle over 120 px, the others are straight, one of them sloping
    let curves = outline_of_the_shape(&shape(160, 100, |x, y| {
        let t = (x - 20.0) / 120.0;
        t > 0.0 && t < 1.0 && y > 20.3 + 6.0 * t * (1.0 - t) && y < 80.0 - 7.0 * t
    }));
    let straight: Vec<f64> = curves.iter().filter(|c| c.is_line()).map(|c| (c.p3 - c.p0).length()).collect();
    assert!(curves.len() <= 5, "{} segments", curves.len());
    assert_eq!(straight.iter().filter(|&&l| l > 40.0).count(), 3, "{straight:?}");
}

// -------------------------------------------------------------------------------- whole traces

#[test]
fn a_trace_can_be_cancelled_and_reports_its_stages() {
    let img = discs(WHITE, &[Rgba::opaque(200, 30, 30)]);
    let stop = AtomicBool::new(false);
    let halt = |stage: &str, _: f64| stop.store(stage == "boundaries", Ordering::Relaxed);
    assert!(trace(&img, &Options::default(), Cancel(&stop), Some(&halt)).is_err());
    let seen = std::sync::Mutex::new(Vec::new());
    let note = |stage: &str, done: f64| seen.lock().unwrap().push((stage.to_string(), done));
    trace(&img, &Options::default(), Cancel::never(), Some(&note)).unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), crate::STAGES);
    assert!(seen.windows(2).all(|p| p[0].1 < p[1].1));
}

#[test]
fn what_is_there_is_drawn_however_small() {
    use crate::options::Style;
    let one = picture(5, 5, |x, y| if (x, y) == (2, 2) { BLACK } else { Rgba::default() });
    let three = picture(9, 9, |x, y| if x % 4 == 0 && y == 4 { BLACK } else { Rgba::default() });
    let dither = picture(8, 8, |x, y| if (x + y) % 2 == 0 { BLACK } else { Rgba::default() });
    for (name, img) in [("one", &one), ("three", &three), ("dither", &dither)] {
        for style in [Style::Auto, Style::Crisp, Style::Blended, Style::Photo] {
            let t = trace(img, &Options { style, ..Options::default() }, Cancel::never(), None).unwrap();
            assert!(!t.document.regions.is_empty(), "{name} {style:?}");
        }
    }
}

#[test]
fn odd_pictures_do_not_stop_the_engine() {
    use crate::options::{Detail, PaletteMode, Style};
    let mut next = noise(256);
    let speckle: Vec<Rgba> = (0..40 * 30).map(|_| Rgba { r: next() as u8, g: next() as u8, b: next() as u8, a: next() as u8 }).collect();
    let pictures = [
        picture(1, 1, |_, _| BLACK),
        picture(1, 9, |_, y| grey(y as u8 * 20)),
        picture(300, 1, |x, _| grey((x / 2) as u8)),
        picture(3, 3, |x, y| if x == 1 && y == 1 { BLACK } else { WHITE }),
        picture(20, 20, |_, _| Rgba::default()),
        picture(50, 50, |_, _| BLACK),
        picture(40, 30, |x, y| speckle[y * 40 + x]),
        picture(64, 64, |x, y| if (x + y) % 2 == 0 { BLACK } else { WHITE }),
        picture(90, 90, |x, y| grey(((x * x + y * y) / 64) as u8)),
    ];
    for (i, img) in pictures.iter().enumerate() {
        for style in [Style::Auto, Style::Crisp, Style::Blended, Style::Photo, Style::LineArt] {
            for (palette_mode, color_count) in [(PaletteMode::Auto, 0), (PaletteMode::FixedCount, 1), (PaletteMode::FixedCount, 7)] {
                for (detail, curve_fitting) in [(Detail::Low, true), (Detail::High, true), (Detail::Medium, false)] {
                    let o = Options { style, palette_mode, color_count, detail, curve_fitting, ..Options::default() };
                    let t = trace(img, &o, Cancel::never(), None).unwrap();
                    let n = t.document.palette.len() as i32;
                    assert!(t.labels.iter().all(|&l| l >= -1 && l < n), "picture {i} {o:?}");
                    if palette_mode == PaletteMode::FixedCount && style != Style::LineArt {
                        assert!(n <= color_count, "picture {i} {o:?}: {n} colours");
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------- hairlines

/// A line of this width (px) between two points, softened, dark blue on near white.
fn hairline(w: usize, h: usize, a: (f64, f64), b: (f64, f64), width: f64) -> Image {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    shape(w, h, |x, y| {
        let (u, v) = (((x - a.0) * dx + (y - a.1) * dy) / len, ((x - a.0) * dy - (y - a.1) * dx) / len);
        (0.0..=len).contains(&u) && v.abs() <= width / 2.0
    })
}

/// Area of the shapes that are dark, in pixels of the full colour `full` (its red), and how many
/// there are. A line that lies between two rows of pixels is wider and paler, with the same ink.
fn ink(t: &Trace, page: f64, full: f64) -> (f64, usize) {
    let red = |r: &RegionPath| t.document.palette[r.palette_index].color.r as f64;
    let dark: Vec<_> = t.document.regions.iter().filter(|r| red(r) < 128.0).collect();
    let area = |loops: &[Vec<Cubic>]| -> f64 {
        let points = |l: &Vec<Cubic>| l.iter().flat_map(|c| (0..16).map(|i| c.eval(i as f64 / 16.0))).collect::<Vec<_>>();
        loops.iter().map(points).map(|p| (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()])).sum::<f64>() / 2.0).sum::<f64>().abs()
    };
    (dark.iter().map(|r| area(&r.loops) * (page - red(r)) / (page - full)).sum(), dark.len())
}

#[test]
fn a_line_one_pixel_wide_is_one_line_at_every_angle() {
    for degrees in [0.0, 3.0, 10.0, 22.0, 35.0, 45.0, 60.0, 77.0, 90.0, 135.0] {
        for width in [1.0, 1.5] {
            let (s, c) = (math::sin(degrees * std::f64::consts::PI / 180.0), math::cos(degrees * std::f64::consts::PI / 180.0));
            let img = hairline(160, 160, (80.3 - 60.0 * c, 80.4 - 60.0 * s), (80.3 + 60.0 * c, 80.4 + 60.0 * s), width);
            let t = run(&img);
            let (area, shapes) = ink(&t, 250.0, 40.0);
            assert_eq!(shapes, 1, "{degrees} degrees, {width} px: in {shapes} pieces");
            assert!((area / (120.0 * width) - 1.0).abs() < 0.16, "{degrees} degrees, {width} px: {area:.0} px of ink instead of {}", 120.0 * width);
        }
    }
}

#[test]
fn a_thin_ring_stays_closed() {
    let img = shape(120, 120, |x, y| (((x - 60.2) * (x - 60.2) + (y - 59.7) * (y - 59.7)).sqrt() - 40.0).abs() <= 0.5);
    let (area, shapes) = ink(&run(&img), 250.0, 40.0);
    assert_eq!(shapes, 1);
    assert!((area / (2.0 * std::f64::consts::PI * 40.0) - 1.0).abs() < 0.12, "{area:.0} px");
}

#[test]
fn a_diagonal_of_hard_pixels_is_one_line_in_its_own_colour() {
    let ink = Rgba::opaque(17, 24, 39);
    let t = run(&picture(100, 100, |x, y| if x == y && (10..90).contains(&x) { ink } else { WHITE }));
    assert!(has(&t, ink), "{:?}", t.document.palette.iter().map(|e| e.color).collect::<Vec<_>>());
    assert_eq!(self::ink(&t, 255.0, 17.0).1, 1);
}

#[test]
fn a_flat_line_is_no_ellipse() {
    let t = run(&picture(160, 40, |x, y| if y == 20 && (20..140).contains(&x) { BLACK } else { WHITE }));
    let line = t.document.regions.iter().find(|r| t.document.palette[r.palette_index].color.r < 128).expect("the line");
    for p in line.loops[0].iter().map(|c| c.p0) {
        assert!((19.0..=141.0).contains(&p.x) && (19.0..=22.0).contains(&p.y), "{p:?} lies beside the line");
    }
    assert!((ink(&t, 255.0, 0.0).0 - 120.0).abs() < 15.0, "{}", ink(&t, 255.0, 0.0).0);
}

#[test]
fn more_solid_colours_than_the_palette_holds() {
    // 40 fields of their own colour, and a few pixels of others: once this stopped the engine
    let img = picture(400, 250, |x, y| {
        let k = (x / 50 + y / 50 * 8) as u32;
        let shift = if x % 50 >= 40 && y % 50 >= 40 { 20 } else { 0 };
        Rgba::opaque((k * 37 % 230) as u8 + shift, (k * 83 % 230) as u8, (k * 149 % 230) as u8 + shift)
    });
    let t = run(&img);
    assert_eq!(t.document.palette.len(), 32);
}
