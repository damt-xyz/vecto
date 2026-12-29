use super::circles::{self, Circle};
use super::hatch::Line;
use super::junctions;
use super::skeleton::Sheet;
use crate::document::StrokePath;
use crate::geometry::{Cubic, Vec2, dist_to_segment_sq, v2};
use crate::par::Cancel;
use crate::regions;

/// A sheet painted by a test on pixel centres, with its 4-connected components.
fn sheet(w: usize, h: usize, ink: impl Fn(Vec2) -> bool) -> Sheet {
    let mask: Vec<i32> = (0..w * h).map(|i| ink(v2((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)) as i32 - 1).collect();
    Sheet::new(regions::components(&mask, w, h, Cancel::never()).unwrap().id, w, h)
}

fn ring(p: Vec2, center: Vec2, radius: f64, width: f64) -> bool {
    ((p - center).length() - radius).abs() <= width / 2.0
}

fn line(p: Vec2, a: Vec2, b: Vec2, width: f64) -> bool {
    dist_to_segment_sq(p, a, b) <= width * width / 4.0
}

fn propose(s: &Sheet) -> Vec<Circle> {
    let count = s.comp.iter().max().map_or(0, |m| (m + 1) as usize);
    circles::propose(s, &vec![true; count], Cancel::never()).unwrap()
}

#[track_caller]
fn assert_circle(c: &Circle, center: Vec2, radius: f64, width: f64) {
    assert!((c.center - center).length() <= 0.5, "centre {:?}", c.center);
    assert!((c.radius - radius).abs() <= 0.65, "radius {}", c.radius);
    assert!((c.width - width).abs() <= 0.8, "width {}", c.width);
}

#[test]
fn lone_rings_give_centre_radius_and_width() {
    for (radius, width) in [(8.0, 2.0), (19.0, 3.0), (36.0, 6.0), (118.11, 16.54), (180.0, 24.0)] {
        let side = (2.0f64 * (radius + width + 12.0)).ceil() as usize;
        let center = v2(side as f64 / 2.0 + 0.27, side as f64 / 2.0 - 0.31);
        let found = propose(&sheet(side, side, |p| ring(p, center, radius, width)));
        assert_eq!(found.len(), 1, "radius {radius}");
        assert_circle(&found[0], center, radius, width);
    }
}

#[test]
fn hatches_leaders_and_solids_outside_leave_one_circle() {
    let center = v2(94.3, 95.1);
    let attached = |p: Vec2| {
        [-22.0f64, -7.0, 10.0].iter().any(|dy| {
            let end = center.x - (36.0f64 * 36.0 - dy * dy).sqrt() + 1.0;
            line(p, v2(14.0, center.y + dy), v2(end, center.y + dy), 3.0)
        }) || line(p, v2(14.0, 69.0), v2(14.0, 110.0), 3.0)
            || line(p, center + v2(25.5, -25.5), v2(164.0, 25.4), 3.0)
            || line(p, v2(143.0, 15.0), v2(143.0, 58.0), 3.0)
    };
    let found = propose(&sheet(200, 200, |p| ring(p, center, 36.0, 6.0) || attached(p)));
    assert_eq!(found.len(), 1);
    assert_circle(&found[0], center, 36.0, 6.0);

    let center = v2(90.2, 90.4);
    let solid = |p: Vec2, from: f64| p.x >= from && p.x < 195.0 && p.y >= 53.0 && p.y < 128.0;
    let found = propose(&sheet(210, 190, |p| ring(p, center, 40.0, 6.0) || solid(p, 128.0)));
    assert_eq!(found.len(), 1);
    assert_circle(&found[0], center, 40.0, 6.0);
    // four pixels further left the solid cuts the paper inside the ring, which is no circle then
    assert!(propose(&sheet(210, 190, |p| ring(p, center, 40.0, 6.0) || solid(p, 124.0))).is_empty());
}

#[test]
fn what_is_not_a_whole_circle_is_none() {
    let o = v2(90.0, 90.0);
    let ellipse = |d: Vec2, a: f64, b: f64, half: f64| ((d.x * d.x / (a * a) + d.y * d.y / (b * b)).sqrt() - 1.0).abs() < half;
    let shapes: [(&str, &dyn Fn(Vec2) -> bool); 10] = [
        ("ellipse", &|d| ellipse(d, 42.0, 27.0, 0.075)),
        ("near-ellipse", &|d| ellipse(d, 42.0, 39.0, 0.06)),
        ("slot", &|d| (v2((d.x.abs() - 18.0).max(0.0), d.y).length() - 25.0).abs() < 3.0),
        ("rectangle", &|d| d.x.abs() < 42.0 && d.y.abs() < 42.0 && (d.x.abs() >= 36.0 || d.y.abs() >= 36.0)),
        ("partial", &|d| ring(d, v2(0.0, 0.0), 39.0, 6.0) && !(d.x > 0.0 && d.y.abs() < 9.0)),
        ("occluded", &|d| ring(d, v2(0.0, 0.0), 39.0, 6.0) || (d.length() < 39.0 && d.y > 5.0)),
        ("crossed", &|d| ring(d, v2(0.0, 0.0), 39.0, 6.0) || line(d, v2(-65.0, 0.0), v2(65.0, 0.0), 3.0)),
        ("island", &|d| ring(d, v2(0.0, 0.0), 39.0, 6.0) || d.length() < 2.0),
        ("round hole in a solid", &|d| d.length() >= 36.0 && d.x.abs() < 70.0 && d.y.abs() < 70.0),
        // the inner skin is closed, so the hole is round, but the ring's own ink is missing
        ("skin", &|d| ring(d, v2(0.0, 0.0), 40.0, 8.0) && !(d.x > 0.0 && d.y.abs() < 5.0 && d.length() > 37.0)),
    ];
    for (name, shape) in shapes {
        assert!(propose(&sheet(180, 180, |p| shape(p - o))).is_empty(), "{name}");
    }
}

#[test]
fn a_gap_is_not_bridged() {
    for diagonal in [false, true] {
        let s = sheet(150, 150, |p| {
            let d = p - v2(75.0, 75.0);
            let gap = d.x > 0.0 && if diagonal { (d.x - d.y).abs() < 1.5 } else { d.y.abs() < 0.6 };
            let inside = |v: f64, margin: f64| v >= margin && v < 150.0 - margin;
            let frame = inside(p.x, 8.0) && inside(p.y, 8.0) && !(inside(p.x, 11.0) && inside(p.y, 11.0));
            (ring(d, v2(0.0, 0.0), 35.0, 6.0) && !gap) || frame
        });
        assert!(propose(&s).is_empty(), "diagonal {diagonal}");
    }
}

#[test]
fn only_eligible_components_give_circles() {
    let rings = |p: Vec2| ring(p, v2(60.0, 60.0), 30.0, 6.0) || ring(p, v2(180.0, 60.0), 30.0, 6.0);
    let s = sheet(240, 120, rings);
    let right = s.id_at(v2(209.5, 60.5));
    let found = circles::propose(&s, &[right == 0, right == 1], Cancel::never()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].comp, right);
    assert_circle(&found[0], v2(180.0, 60.0), 30.0, 6.0);
    assert!(circles::propose(&s, &[false, false], Cancel::never()).unwrap().is_empty());
    // two rings joined by a line are one component with two circles
    let joined = propose(&sheet(240, 120, |p| rings(p) || line(p, v2(89.0, 60.0), v2(151.0, 60.0), 3.0)));
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0].comp, joined[1].comp);
}

fn stroke(a: Vec2, b: Vec2, width: f64) -> StrokePath {
    StrokePath { palette_index: 0, width, closed: false, segments: vec![Cubic::line(a, b)] }
}

#[test]
fn a_line_across_a_circle_is_not_its_fragment() {
    let s = sheet(240, 200, |p| ring(p, v2(90.0, 100.0), 40.0, 6.0));
    let c = Circle { comp: 0, center: v2(90.0, 100.0), radius: 40.0, width: 6.0 };
    let arc = Cubic::new(v2(130.0, 100.0), v2(130.0, 122.09), v2(112.09, 140.0), v2(90.0, 140.0));
    let mut strokes = vec![
        stroke(v2(50.0, 100.0), v2(130.0, 100.0), 3.0),
        stroke(v2(58.0, 76.0), v2(122.0, 76.0), 3.0),
        stroke(v2(50.0, 60.0), v2(130.0, 60.0), 3.0),
        StrokePath { segments: vec![arc], ..stroke(v2(0.0, 0.0), v2(0.0, 0.0), 6.0) },
    ];
    circles::integrate(&mut strokes, &[c], 0, &s);
    // the three lines stay, the quarter of the ring gives way to the circle
    assert_eq!(strokes.len(), 4);
    assert!(strokes[..3].iter().all(|s| s.segments[0].is_line()) && strokes[3].closed);
}

/// Component 1 is `ink`, component 2 `foreign`.
fn junction(size: usize, ink: impl Fn(Vec2) -> i32) -> Sheet {
    Sheet::new((0..size * size).map(|i| ink(v2((i % size) as f64 + 0.5, (i / size) as f64 + 0.5))).collect(), size, size)
}

const LOCAL: [bool; 3] = [false, true, false];

/// The end of a stem that meets a bar at (150, 150), after the junction pass.
fn stem_end(scale: f64, degrees: f64, crossing: bool, gap: bool, foreign: bool, parallel: bool) -> Vec2 {
    let origin = v2(150.0, 150.0);
    let (sin, cos) = f64::sin_cos(degrees.to_radians());
    let map = |x: f64, y: f64| origin + v2(x * cos - y * sin, x * sin + y * cos) * scale;
    let end = if crossing { 20.0 } else { 6.0 };
    let bar = if parallel { stroke(map(7.0, -65.0), map(7.0, 65.0), 4.0 * scale) } else { stroke(map(-65.0, 0.0), map(65.0, 0.0), 16.0 * scale) };
    let mut strokes = vec![stroke(map(0.0, end), map(0.0, -65.0), 8.0 * scale), bar];
    let s = junction(400, |p| {
        let q = p - origin;
        let (a, b) = ((q.x * cos + q.y * sin) / scale, (-q.x * sin + q.y * cos) / scale);
        let bar = if parallel { (a - 7.0).abs() <= 2.0 && b.abs() <= 65.0 } else { a.abs() <= 65.0 && b.abs() <= 8.0 };
        let stem = a.abs() <= 4.0 && b >= -65.0 && b <= end;
        match (bar || stem) && !(gap && b.abs() < 2.0) {
            false => -1,
            true if foreign && bar && !stem => 2,
            true => 1,
        }
    });
    junctions::repair(&mut strokes, &[], &LOCAL, &s);
    assert_eq!(strokes[0].width, 8.0 * scale);
    strokes[0].segments[0].p0
}

#[test]
fn a_stem_ends_on_the_axis_of_its_bar() {
    for (scale, degrees) in [(1.0, 0.0), (2.0, 0.0), (1.0, 37.0), (2.0, 90.0)] {
        let p = stem_end(scale, degrees, false, false, false, false);
        assert!((p - v2(150.0, 150.0)).length() < 1e-6, "{scale} {degrees}: {p:?}");
    }
    // a crossing, a gap, another component's bar and a parallel neighbour leave it alone
    assert_eq!(stem_end(1.0, 0.0, true, false, false, false), v2(150.0, 170.0));
    assert_eq!(stem_end(1.0, 0.0, false, true, false, false), v2(150.0, 156.0));
    assert_eq!(stem_end(1.0, 0.0, false, false, true, false), v2(150.0, 156.0));
    assert_eq!(stem_end(1.0, 0.0, false, false, true, true), v2(150.0, 156.0));
}

#[test]
fn a_circle_shortens_only_an_end_inside_its_band() {
    let center = v2(200.0, 200.0);
    let circle = Circle { comp: 1, center, radius: 60.0, width: 12.0 };
    for (end, expected) in [(143.0, 140.0), (155.0, 155.0)] {
        let mut strokes = vec![stroke(v2(end, 200.0), v2(50.0, 200.0), 4.0)];
        let s = junction(400, |p| {
            let ink = (p.dist_sq(center).sqrt() - 60.0).abs() <= 6.0 || (p.x >= 50.0 && p.x <= end && (p.y - 200.0).abs() <= 2.0);
            if ink { 1 } else { -1 }
        });
        junctions::repair(&mut strokes, &[circle], &LOCAL, &s);
        assert!((strokes[0].segments[0].p0.x - expected).abs() < 1e-6);
    }
}

#[test]
fn a_round_cap_stays_inside_a_filled_wall() {
    let center = v2(250.0, 250.0);
    for (scale, degrees, wall) in [(1.0, 0.0, true), (2.0, 37.0, true), (1.0, 90.0, true), (1.0, 0.0, false), (2.0, 37.0, false)] {
        let (sin, cos) = f64::sin_cos(f64::to_radians(degrees));
        let (dir, normal) = (v2(cos, sin), v2(-sin, cos));
        let width = 8.0 * scale;
        let mut strokes = vec![stroke(center, center + dir * (90.0 * scale), width)];
        let s = junction(500, |p| {
            let (u, v) = ((p - center).dot(dir) / scale, (p - center).dot(normal) / scale);
            let stem = (0.0..=90.0).contains(&u) && v.abs() <= 4.0;
            let bar = wall && (-1.0..=12.0).contains(&u) && v.abs() <= 40.0;
            if stem || bar { 1 } else { -1 }
        });
        junctions::repair(&mut strokes, &[], &LOCAL, &s);
        let end = strokes[0].segments[0].p0;
        if !wall {
            assert_eq!(end, center);
            continue;
        }
        let pulled = (end - center).dot(dir);
        assert!((0.0..=width / 2.0).contains(&pulled), "{pulled}");
        // every pixel of the outer half of the cap lies within two pixels of the ink
        let fits = |q: Vec2| {
            let reach = width / 2.0 + 0.5;
            let r = reach as i32 + 2;
            (-r..=r).all(|dy| {
                (-r..=r).all(|dx| {
                    let pixel = v2(q.x.floor() + dx as f64 + 0.5, q.y.floor() + dy as f64 + 0.5);
                    let d = pixel - q;
                    d.dot(dir) > 0.0
                        || d.length_sq() >= reach * reach
                        || (-2..=2).any(|y| (-2..=2).any(|x| s.id_at(pixel + v2(x as f64, y as f64)) == 1))
                })
            })
        };
        assert!(fits(end), "{scale} {degrees}: the cap paints paper");
        assert!(pulled < 0.001 || !fits(end - dir * 0.25), "{scale} {degrees}: pulled back further than needed");
    }
}

#[test]
fn hatch_lines_overlap_the_same_in_either_direction() {
    // on either side of the +/-90 degree seam, walked from an off-centre start
    let eps = 1e-8f64;
    let up = v2(eps, (1.0 - eps * eps).sqrt());
    let down = v2(eps, -up.y);
    let line = |center: Vec2, dir: Vec2, lo: f64, hi: f64| Line {
        center,
        dir,
        lo,
        hi,
        width: 9.0,
        admitted: true,
        a: center + dir * lo,
        b: center + dir * hi,
    };
    let seed = line(v2(0.0, 0.0), up, -10.0, 100.0);
    for (along, overlaps, same) in [(0.0, true, true), (30.0, true, true), (-70.0, false, false), (70.0, false, false), (200.0, false, false)] {
        let forward = line(up * along, up, -10.0, 100.0);
        let reversed = line(up * along, down, -100.0, 10.0);
        assert!((seed.overlap(&forward) - seed.overlap(&reversed)).abs() < 1e-6);
        assert!((seed.overlap(&forward) - line(v2(0.0, 0.0), down, -100.0, 10.0).overlap(&forward)).abs() < 1e-6);
        assert_eq!(seed.overlap(&reversed) >= 55.0, overlaps, "{along}");
        assert_eq!(seed.same(&reversed), same, "{along}");
    }
    assert!(!seed.same(&line(v2(30.0, 0.0), down, -100.0, 10.0)));
    assert!(!seed.same(&line(v2(0.0, 0.0), v2(1.0, 0.0), -10.0, 100.0)));
}
