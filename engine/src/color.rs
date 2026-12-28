//! sRGB to Oklab (Björn Ottosson's public-domain transform), used for every perceptual colour
//! distance. Display colours stay in sRGB.

use crate::image::Rgba;
use crate::math;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Lab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

static TO_LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let c = i as f64 / 255.0;
        (if c <= 0.04045 { c / 12.92 } else { pow24((c + 0.055) / 1.055) }) as f32
    })
});

// x^2.4 = x^2 * (x^2)^(1/5), so the table is identical on every platform
fn pow24(x: f64) -> f64 {
    x * x * math::root(x * x, 5)
}

impl Lab {
    #[inline]
    pub fn from_rgb(r8: u8, g8: u8, b8: u8) -> Lab {
        let lut = &*TO_LINEAR;
        let (r, g, b) = (lut[r8 as usize], lut[g8 as usize], lut[b8 as usize]);
        let l = 0.4122214708f32 * r + 0.5363325363f32 * g + 0.0514459929f32 * b;
        let m = 0.2119034982f32 * r + 0.6806995451f32 * g + 0.1073969566f32 * b;
        let s = 0.0883024619f32 * r + 0.2817188376f32 * g + 0.6299787005f32 * b;
        let (l_, m_, s_) = (math::cbrt_f32(l), math::cbrt_f32(m), math::cbrt_f32(s));
        Lab {
            l: 0.2104542553f32 * l_ + 0.7936177850f32 * m_ - 0.0040720468f32 * s_,
            a: 1.9779984951f32 * l_ - 2.4285922050f32 * m_ + 0.4505937099f32 * s_,
            b: 0.0259040371f32 * l_ + 0.7827717662f32 * m_ - 0.8086757660f32 * s_,
        }
    }

    #[inline]
    pub fn of(c: Rgba) -> Lab {
        Lab::from_rgb(c.r, c.g, c.b)
    }

    #[inline]
    pub fn dist_sq(&self, o: &Lab) -> f32 {
        let (dl, da, db) = (self.l - o.l, self.a - o.a, self.b - o.b);
        dl * dl + da * da + db * db
    }

    /// Squared distance from the line segment between two colours.
    pub fn off_line(&self, a: &Lab, b: &Lab) -> f32 {
        let (u, v) = ([b.l - a.l, b.a - a.a, b.b - a.b], [self.l - a.l, self.a - a.a, self.b - a.b]);
        let uu = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
        let t = if uu < 1e-9 { 0.0 } else { ((v[0] * u[0] + v[1] * u[1] + v[2] * u[2]) / uu).clamp(0.0, 1.0) };
        self.dist_sq(&Lab { l: a.l + t * u[0], a: a.a + t * u[1], b: a.b + t * u[2] })
    }
}
