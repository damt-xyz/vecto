//! The C# engine's `List<T>.Sort(comparison)`: an introspective sort that is not stable. Where a
//! comparison leaves ties, later stages see the order this exact algorithm produces, so it is
//! reproduced here instead of using Rust's own sort. Sorts without ties use Rust's.

use std::cmp::Ordering;

pub fn sort_by<T: Copy>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    if keys.len() > 1 {
        let depth = 2 * (usize::BITS - keys.len().leading_zeros()) as i32;
        intro(keys, depth, cmp);
    }
}

fn swap_if_greater<T: Copy>(k: &mut [T], i: usize, j: usize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    if cmp(&k[i], &k[j]) == Ordering::Greater {
        k.swap(i, j);
    }
}

fn intro<T: Copy>(keys: &mut [T], mut depth: i32, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let mut size = keys.len();
    while size > 1 {
        if size <= 16 {
            match size {
                2 => swap_if_greater(keys, 0, 1, cmp),
                3 => {
                    swap_if_greater(keys, 0, 1, cmp);
                    swap_if_greater(keys, 0, 2, cmp);
                    swap_if_greater(keys, 1, 2, cmp);
                }
                _ => insertion(&mut keys[..size], cmp),
            }
            return;
        }
        if depth == 0 {
            heap(&mut keys[..size], cmp);
            return;
        }
        depth -= 1;
        let p = pivot(&mut keys[..size], cmp);
        intro(&mut keys[p + 1..size], depth, cmp);
        size = p;
    }
}

fn pivot<T: Copy>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) -> usize {
    let hi = keys.len() - 1;
    let middle = hi >> 1;
    swap_if_greater(keys, 0, middle, cmp);
    swap_if_greater(keys, 0, hi, cmp);
    swap_if_greater(keys, middle, hi, cmp);
    let p = keys[middle];
    keys.swap(middle, hi - 1);
    let (mut left, mut right) = (0, hi - 1);
    while left < right {
        loop {
            left += 1;
            if cmp(&keys[left], &p) != Ordering::Less {
                break;
            }
        }
        loop {
            right -= 1;
            if cmp(&p, &keys[right]) != Ordering::Less {
                break;
            }
        }
        if left >= right {
            break;
        }
        keys.swap(left, right);
    }
    if left != hi - 1 {
        keys.swap(left, hi - 1);
    }
    left
}

fn heap<T: Copy>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let n = keys.len();
    for i in (1..=n >> 1).rev() {
        down(keys, i, n, cmp);
    }
    for i in (2..=n).rev() {
        keys.swap(0, i - 1);
        down(keys, 1, i - 1, cmp);
    }
}

fn down<T: Copy>(keys: &mut [T], mut i: usize, n: usize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let d = keys[i - 1];
    while i <= n >> 1 {
        let mut child = 2 * i;
        if child < n && cmp(&keys[child - 1], &keys[child]) == Ordering::Less {
            child += 1;
        }
        if cmp(&d, &keys[child - 1]) != Ordering::Less {
            break;
        }
        keys[i - 1] = keys[child - 1];
        i = child;
    }
    keys[i - 1] = d;
}

fn insertion<T: Copy>(keys: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    for i in 0..keys.len() - 1 {
        let t = keys[i + 1];
        let mut j = i as isize;
        while j >= 0 && cmp(&t, &keys[j as usize]) == Ordering::Less {
            keys[j as usize + 1] = keys[j as usize];
            j -= 1;
        }
        keys[(j + 1) as usize] = t;
    }
}

/// Plain ascending sort of doubles (`List<double>.Sort()`), NaN first like C#.
pub fn sort_f64(v: &mut [f64]) {
    v.sort_unstable_by(|a, b| cmp_f64(*a, *b));
}

/// `double.CompareTo`: NaN below everything, both zeros equal.
#[inline]
pub fn cmp_f64(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or_else(|| b.is_nan().cmp(&a.is_nan()))
}
