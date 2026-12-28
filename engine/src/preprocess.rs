use crate::image::Image;
use crate::par::{self, Cancel, Cancelled};

/// 3x3 per-channel median: knocks down sensor noise and JPEG speckle before clustering.
pub fn median3x3(src: &Image, ct: Cancel) -> Result<Image, Cancelled> {
    let (w, h) = (src.width, src.height);
    let mut dst = vec![0u8; w * h * 4];
    let sp = &src.pixels;
    par::rows(&mut dst, w * 4, ct, |y, row| {
        for x in 0..w {
            let mut v = [[0u8; 9]; 3];
            let mut n = 0;
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let si = (yy * w + xx) * 4;
                    for c in 0..3 {
                        v[c][n] = sp[si + c];
                    }
                    n += 1;
                }
            }
            for c in 0..3 {
                v[c][..n].sort_unstable();
                row[x * 4 + c] = v[c][n / 2];
            }
            row[x * 4 + 3] = sp[(y * w + x) * 4 + 3];
        }
    })?;
    Ok(Image { width: w, height: h, pixels: dst })
}
