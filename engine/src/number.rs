//! Numbers as text, always with a point and never with thousands separators, and with the exact
//! digits the C# engine writes: it first takes 15 significant digits and then rounds those half
//! away from zero to the wanted decimals.

/// Exactly `decimals` digits after the point.
pub fn fixed(out: &mut String, v: f64, decimals: usize) {
    write(out, v, decimals, decimals);
}

/// At most `decimals` digits after the point, without trailing zeros.
pub fn trimmed(out: &mut String, v: f64, decimals: usize) {
    write(out, v, 0, decimals);
}

/// Between `min` and `max` digits after the point.
pub fn write(out: &mut String, v: f64, min: usize, max: usize) {
    use std::fmt::Write;
    if !v.is_finite() {
        out.push_str(if v.is_nan() { "NaN" } else if v > 0.0 { "Infinity" } else { "-Infinity" });
        return;
    }
    // d.dddddddddddddde±x
    let mut text = Digits::default();
    let _ = write!(text, "{:.14e}", v.abs());
    let (mantissa, exponent) = text.as_str().split_once('e').expect("scientific format");
    let exponent: i32 = exponent.parse().expect("exponent");
    let mut digits = [0u8; 16];
    let mut n = 0;
    for b in mantissa.bytes().filter(u8::is_ascii_digit) {
        digits[n] = b - b'0';
        n += 1;
    }
    let mut point = exponent + 1; // digits before the point
    let keep = point + max as i32;
    if keep < 0 {
        n = 0;
    } else if (keep as usize) < n {
        n = keep as usize;
        if digits[n] >= 5 {
            // carry
            loop {
                if n == 0 {
                    digits[0] = 1;
                    n = 1;
                    point += 1;
                    break;
                }
                n -= 1;
                if digits[n] < 9 {
                    digits[n] += 1;
                    n += 1;
                    break;
                }
            }
        }
    }
    while n > 0 && digits[n - 1] == 0 {
        n -= 1;
    }
    if v.is_sign_negative() {
        out.push('-');
    }
    let digit = |i: i32| if i >= 0 && (i as usize) < n { (digits[i as usize] + b'0') as char } else { '0' };
    if n == 0 || point <= 0 {
        out.push('0');
    } else {
        (0..point).for_each(|i| out.push(digit(i)));
    }
    let used = if n == 0 { 0 } else { (n as i32 - point).max(0) as usize };
    let decimals = used.max(min);
    if decimals > 0 {
        out.push('.');
        (0..decimals as i32).for_each(|i| out.push(if n == 0 { '0' } else { digit(point + i) }));
    }
}

/// A small text buffer on the stack.
struct Digits {
    b: [u8; 40],
    n: usize,
}

impl Default for Digits {
    fn default() -> Self {
        Digits { b: [0; 40], n: 0 }
    }
}

impl Digits {
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.b[..self.n]).expect("ascii")
    }
}

impl std::fmt::Write for Digits {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.b.get_mut(self.n..self.n + s.len()).ok_or(std::fmt::Error)?.copy_from_slice(s.as_bytes());
        self.n += s.len();
        Ok(())
    }
}
