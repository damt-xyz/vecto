use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[repr(C)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

#[inline]
pub const fn v2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y }
}

impl Add for Vec2 {
    type Output = Vec2;
    #[inline]
    fn add(self, b: Vec2) -> Vec2 {
        v2(self.x + b.x, self.y + b.y)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    #[inline]
    fn sub(self, b: Vec2) -> Vec2 {
        v2(self.x - b.x, self.y - b.y)
    }
}
impl Mul<f64> for Vec2 {
    type Output = Vec2;
    #[inline]
    fn mul(self, s: f64) -> Vec2 {
        v2(self.x * s, self.y * s)
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    #[inline]
    fn neg(self) -> Vec2 {
        v2(-self.x, -self.y)
    }
}

impl Vec2 {
    #[inline]
    pub fn dot(self, b: Vec2) -> f64 {
        self.x * b.x + self.y * b.y
    }
    #[inline]
    pub fn cross(self, b: Vec2) -> f64 {
        self.x * b.y - self.y * b.x
    }
    #[inline]
    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    #[inline]
    pub fn length_sq(self) -> f64 {
        self.x * self.x + self.y * self.y
    }
    #[inline]
    pub fn normalized(self) -> Vec2 {
        let len = self.length();
        if len < 1e-12 { v2(0.0, 0.0) } else { v2(self.x / len, self.y / len) }
    }
    #[inline]
    pub fn dist_sq(self, b: Vec2) -> f64 {
        let (dx, dy) = (self.x - b.x, self.y - b.y);
        dx * dx + dy * dy
    }
}

/// Squared distance from `p` to the segment `a`-`b`.
#[inline]
pub fn dist_to_segment_sq(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len = ab.length_sq();
    let t = if len < 1e-12 { 0.0 } else { ((p - a).dot(ab) / len).clamp(0.0, 1.0) };
    p.dist_sq(a + ab * t)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[repr(C)]
pub struct Cubic {
    pub p0: Vec2,
    pub p1: Vec2,
    pub p2: Vec2,
    pub p3: Vec2,
}

impl Cubic {
    #[inline]
    pub const fn new(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> Self {
        Cubic { p0, p1, p2, p3 }
    }

    #[inline]
    pub fn eval(&self, t: f64) -> Vec2 {
        let mt = 1.0 - t;
        let (a, b, c, d) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
        v2(
            a * self.p0.x + b * self.p1.x + c * self.p2.x + d * self.p3.x,
            a * self.p0.y + b * self.p1.y + c * self.p2.y + d * self.p3.y,
        )
    }

    /// Exactly the same geometry walked the other way, so two adjacent regions share one fit.
    #[inline]
    pub fn reversed(&self) -> Cubic {
        Cubic::new(self.p3, self.p2, self.p1, self.p0)
    }

    #[inline]
    pub fn line(a: Vec2, b: Vec2) -> Cubic {
        let d = (b - a) * (1.0 / 3.0);
        Cubic::new(a, a + d, a + d + d, b)
    }

    #[inline]
    pub fn is_line(&self) -> bool {
        self.is_line_within(0.02)
    }

    #[inline]
    pub fn is_line_within(&self, tol: f64) -> bool {
        let t2 = tol * tol;
        dist_to_segment_sq(self.p1, self.p0, self.p3) <= t2 && dist_to_segment_sq(self.p2, self.p0, self.p3) <= t2
    }
}
