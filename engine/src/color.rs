//! sRGB to Oklab (Björn Ottosson's public-domain transform), used for every perceptual colour
//! distance. Display colours stay in sRGB.

use crate::image::Rgba;
use crate::math;
use std::cell::Cell;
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

/// The last colours converted on this thread, by a hash of the colour. Neighbouring pixels repeat
/// theirs, in flat art nearly always, and three cube roots take longer than looking one up.
const REMEMBERED: usize = 1024;

thread_local! {
    /// The colour, with a bit above it that tells it from an empty place, and what it converts to.
    static CONVERTED: Box<[Cell<(u32, Lab)>]> = vec![Cell::new((0, Lab::default())); REMEMBERED].into();
}

impl Lab {
    #[inline]
    pub fn from_rgb(r8: u8, g8: u8, b8: u8) -> Lab {
        let key = 1 << 24 | (r8 as u32) << 16 | (g8 as u32) << 8 | b8 as u32;
        CONVERTED.with(|c| {
            let place = &c[(key.wrapping_mul(0x9e37_79b1) >> 22) as usize % REMEMBERED];
            let (k, lab) = place.get();
            if k == key {
                return lab;
            }
            let lab = Lab::convert(r8, g8, b8);
            place.set((key, lab));
            lab
        })
    }

    fn convert(r8: u8, g8: u8, b8: u8) -> Lab {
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
}
