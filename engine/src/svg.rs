//! SVG 1.1 output: one path per region, holes as subpaths, two decimals, near-straight cubics
//! collapsed to line commands.

use crate::document::{Document, PaletteEntry};
use crate::geometry::{Cubic, Vec2};
use crate::image::Rgba;
use crate::number;
use std::fmt::Write;

pub fn write(doc: &Document) -> String {
    let mut s = String::with_capacity(1 << 16);
    let (w, h) = (doc.width, doc.height);
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
    s.push_str("<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n");
    let _ = writeln!(
        s,
        "<svg width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\" version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\">"
    );
    gradients(&mut s, &doc.palette);
    for region in &doc.regions {
        let entry = &doc.palette[region.palette_index];
        if entry.gradient.is_some() {
            let _ = write!(s, "<path fill=\"url(#gradient-{})", region.palette_index + 1);
        } else {
            s.push_str("<path fill=\"");
            hex(&mut s, entry.color);
        }
        s.push_str("\" opacity=\"1.00\" d=\"");
        for ring in region.loops.iter().filter(|l| !l.is_empty()) {
            path(&mut s, ring, true);
        }
        s.push_str("\" />\n");
    }
    for stroke in &doc.strokes {
        s.push_str("<path fill=\"none\" stroke=\"");
        hex(&mut s, doc.palette[stroke.palette_index].color);
        s.push_str("\" stroke-width=\"");
        number::fixed(&mut s, stroke.width, 2);
        s.push_str("\" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
        if let Some(dash) = &stroke.dash {
            s.push_str(" stroke-dasharray=\"");
            for (i, &v) in dash.pattern.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                number::fixed(&mut s, v, 2);
            }
            s.push_str("\" stroke-dashoffset=\"");
            number::fixed(&mut s, dash.offset, 2);
            s.push('"');
        }
        s.push_str(" opacity=\"1.00\" d=\"");
        // Z only closes true rings: an open stroke must not gain a closing chord
        path(&mut s, &stroke.segments, stroke.closed);
        s.push_str("\" />\n");
    }
    s.push_str("</svg>\n");
    s
}

fn hex(s: &mut String, c: Rgba) {
    let _ = write!(s, "#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
}

fn point(s: &mut String, p: Vec2) {
    s.push(' ');
    number::fixed(s, p.x, 2);
    s.push(' ');
    number::fixed(s, p.y, 2);
}

fn path(s: &mut String, segs: &[Cubic], close: bool) {
    s.push_str(" M");
    point(s, segs[0].p0);
    for seg in segs {
        if seg.is_line() {
            s.push_str(" L");
        } else {
            s.push_str(" C");
            point(s, seg.p1);
            point(s, seg.p2);
        }
        point(s, seg.p3);
    }
    if close {
        s.push_str(" Z");
    }
}

/// Gradient definitions in image coordinates; nothing at all for a document without gradients.
fn gradients(s: &mut String, palette: &[PaletteEntry]) {
    if palette.iter().all(|e| e.gradient.is_none()) {
        return;
    }
    s.push_str("<defs>\n");
    let attr = |s: &mut String, name: &str, v: f64| {
        s.push_str(name);
        s.push_str("=\"");
        number::fixed(s, v, 2);
        s.push('"');
    };
    for (i, g) in palette.iter().enumerate().filter_map(|(i, e)| Some((i, e.gradient.as_ref()?))) {
        let tag = if g.radial { "radialGradient" } else { "linearGradient" };
        let _ = write!(s, "<{tag} id=\"gradient-{}\" gradientUnits=\"userSpaceOnUse\"", i + 1);
        if !g.radial {
            attr(s, " x1", g.start.x);
            attr(s, " y1", g.start.y);
            attr(s, " x2", g.end.x);
            attr(s, " y2", g.end.y);
        } else if g.radius_x == g.radius_y {
            attr(s, " cx", g.start.x);
            attr(s, " cy", g.start.y);
            attr(s, " r", g.radius_x);
        } else {
            // an ellipse is a unit circle, stretched and moved into place
            s.push_str(" cx=\"0\" cy=\"0\" r=\"1\" gradientTransform=\"matrix(");
            number::fixed(s, g.radius_x, 2);
            s.push_str(" 0 0 ");
            number::fixed(s, g.radius_y, 2);
            point(s, g.start);
            s.push_str(")\"");
        }
        s.push_str(">\n");
        for stop in &g.stops {
            s.push_str("<stop offset=\"");
            number::trimmed(s, stop.offset, 4);
            s.push_str("\" stop-color=\"");
            hex(s, stop.color);
            s.push_str("\" />\n");
        }
        let _ = writeln!(s, "</{tag}>");
    }
    s.push_str("</defs>\n");
}
