//! Platform-independent replacements for `cbrt`, `pow` and the trigonometric functions.
//!
//! The C runtime on Windows and glibc on Linux do not round those functions correctly and differ
//! by a last bit now and then, which flips borderline decisions. Everything here uses only
//! `+ - * /` and `sqrt` on doubles (exact IEEE) with a fixed number of steps, so every platform
//! computes the same bits.

use std::f64::consts::PI;

const ONE_BITS: i64 = 0x3FF0_0000_0000_0000;

/// `x^(1/n)` for `x >= 0`, `n >= 2`.
#[inline]
pub fn root(x: f64, n: i32) -> f64 {
    if !(x > 0.0) {
        return 0.0;
    }
    // seed: divide the exponent (and mantissa, linearly) by n in the bit pattern
    let bits = x.to_bits() as i64;
    let mut y = f64::from_bits(((bits - ONE_BITS) / n as i64 + ONE_BITS) as u64);
    for _ in 0..8 {
        let mut p = y;
        for _ in 2..n {
            p *= y; // y^(n-1)
        }
        y = ((n - 1) as f64 * y + x / p) / n as f64;
    }
    y
}

/// Cube root for colours, `x >= 0`: two Halley steps, each of which triples the correct digits of
/// the seed, are exact to the last bit of an `f32`.
#[inline]
pub fn cbrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let x = x as f64;
    let mut y = f64::from_bits(((x.to_bits() as i64 - ONE_BITS) / 3 + ONE_BITS) as u64);
    for _ in 0..2 {
        let y3 = y * y * y;
        y = y * (y3 + 2.0 * x) / (2.0 * y3 + x);
    }
    y as f32
}

const PI_O2_HI: f64 = 1.57079632679489655800e+00; // pi/2 split for Cody-Waite reduction
const PI_O2_LO: f64 = 6.12323399573676603587e-17;

/// Reduces x to r in [-pi/4, pi/4] with `x = r + q*pi/2`; returns `(q mod 4, r)`.
#[inline]
fn reduce(x: f64) -> (i32, f64) {
    let q = (x * (2.0 / PI)).round_ties_even();
    let r = (x - q * PI_O2_HI) - q * PI_O2_LO;
    ((q as i64 & 3) as i32, r)
}

// Taylor series on |r| <= pi/4; terms to r^19 / r^20 put the truncation below 1e-20.
#[inline]
fn sin_poly(r: f64) -> f64 {
    let r2 = r * r;
    let mut t = 0.0;
    let mut n = 19;
    while n >= 3 {
        t = (t + 1.0) * -r2 / (n * (n - 1)) as f64;
        n -= 2;
    }
    r + r * t
}

#[inline]
fn cos_poly(r: f64) -> f64 {
    let r2 = r * r;
    let mut t = 0.0;
    let mut n = 20;
    while n >= 2 {
        t = (t + 1.0) * -r2 / (n * (n - 1)) as f64;
        n -= 2;
    }
    1.0 + t
}

pub fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    match reduce(x) {
        (0, r) => sin_poly(r),
        (1, r) => cos_poly(r),
        (2, r) => -sin_poly(r),
        (_, r) => -cos_poly(r),
    }
}

pub fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    match reduce(x) {
        (0, r) => cos_poly(r),
        (1, r) => -sin_poly(r),
        (2, r) => -cos_poly(r),
        (_, r) => sin_poly(r),
    }
}

pub fn tan(x: f64) -> f64 {
    sin(x) / cos(x)
}

pub fn atan(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let neg = x < 0.0;
    let mut x = if neg { -x } else { x };
    let inv = x > 1.0;
    if inv {
        x = 1.0 / x;
    }
    // two half-angle steps: atan(x) = 2 atan(x / (1 + sqrt(1 + x^2))) -> |x| <= tan(pi/16)
    x /= 1.0 + (1.0 + x * x).sqrt();
    x /= 1.0 + (1.0 + x * x).sqrt();
    let x2 = x * x;
    let mut s = 0.0;
    let mut n = 31;
    while n >= 1 {
        s = s * -x2 + 1.0 / n as f64; // 1 - x2/3 + x4/5 - ...
        n -= 2;
    }
    let mut a = 4.0 * (x * s);
    if inv {
        a = PI / 2.0 - a;
    }
    if neg { -a } else { a }
}

pub fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return if y > 0.0 {
            PI / 2.0
        } else if y < 0.0 {
            -PI / 2.0
        } else if x.is_sign_negative() {
            PI.copysign(y)
        } else {
            y
        };
    }
    let a = atan(y / x);
    if x > 0.0 {
        return a;
    }
    if y < 0.0 || (y == 0.0 && y.is_sign_negative()) { a - PI } else { a + PI }
}

/// `acos` for x in [-1, 1] (clamped).
pub fn acos(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let x = x.clamp(-1.0, 1.0);
    atan2(((1.0 - x) * (1.0 + x)).sqrt(), x)
}

/// `Math.Min` of the C# engine: a NaN on either side wins.
#[inline]
pub fn min(a: f64, b: f64) -> f64 {
    if a < b || a.is_nan() { a } else { b }
}

/// `Math.Max` of the C# engine: a NaN on either side wins.
#[inline]
pub fn max(a: f64, b: f64) -> f64 {
    if a > b || a.is_nan() { a } else { b }
}

/// Index into a ring of `n`.
#[inline]
pub fn wrap(i: i32, n: i32) -> i32 {
    ((i % n) + n) % n
}
