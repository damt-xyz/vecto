use crate::geometry::Vec2;
use crate::image::Rgba;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stop {
    pub offset: f64,
    pub color: Rgba,
}

/// A linear or radial colour gradient in image coordinates, with the semantics every output
/// format shares: colours interpolate in sRGB between the stops and stay constant beyond them.
#[derive(Clone, PartialEq, Debug)]
pub struct Gradient {
    pub radial: bool,
    /// Linear: where offset 0 lies. Radial: the centre.
    pub start: Vec2,
    /// Linear: where offset 1 lies.
    pub end: Vec2,
    /// Radial: horizontal and vertical radius at offset 1; they differ for an ellipse.
    pub radius_x: f64,
    pub radius_y: f64,
    /// At least two, in order of offset, each offset in 0-1.
    pub stops: Vec<Stop>,
}

impl Gradient {
    /// Position along the gradient; 0 and 1 are its ends, values outside are possible.
    #[inline]
    pub fn offset_at(&self, x: f64, y: f64) -> f64 {
        if self.radial {
            let (dx, dy) = ((x - self.start.x) / self.radius_x, (y - self.start.y) / self.radius_y);
            return (dx * dx + dy * dy).sqrt();
        }
        let (ux, uy) = (self.end.x - self.start.x, self.end.y - self.start.y);
        ((x - self.start.x) * ux + (y - self.start.y) * uy) / (ux * ux + uy * uy)
    }

    /// Unrounded colour (0-255 per channel) at a point of the image.
    #[inline]
    pub fn color_at(&self, x: f64, y: f64) -> [f64; 3] {
        let t = self.offset_at(x, y);
        let rgb = |c: Rgba| [c.r as f64, c.g as f64, c.b as f64];
        let mut a = &self.stops[0];
        if t <= a.offset {
            return rgb(a.color);
        }
        for b in &self.stops[1..] {
            if t < b.offset {
                let s = (t - a.offset) / (b.offset - a.offset);
                let mix = |p: u8, q: u8| p as f64 + s * (q as i32 - p as i32) as f64;
                return [mix(a.color.r, b.color.r), mix(a.color.g, b.color.g), mix(a.color.b, b.color.b)];
            }
            a = b;
        }
        rgb(a.color)
    }
}
