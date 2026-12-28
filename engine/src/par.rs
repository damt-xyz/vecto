//! Small data-parallel helpers on scoped threads. Work is handed out in order but results never
//! depend on which thread ran them, so output is the same on any machine.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Returned when the caller cancelled the trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

/// Cooperative cancellation: the stages poll it between rows.
#[derive(Clone, Copy)]
pub struct Cancel<'a>(pub &'a AtomicBool);

static NEVER: AtomicBool = AtomicBool::new(false);

impl Cancel<'_> {
    pub fn never() -> Cancel<'static> {
        Cancel(&NEVER)
    }
    #[inline]
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    #[inline]
    pub fn check(&self) -> Result<(), Cancelled> {
        if self.is_set() { Err(Cancelled) } else { Ok(()) }
    }
}

fn workers(jobs: usize) -> usize {
    if cfg!(target_family = "wasm") {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(jobs).max(1)
}

/// Runs `f(row, slice)` for every `chunk`-sized piece of `data`.
pub fn rows<T: Send>(data: &mut [T], chunk: usize, ct: Cancel, f: impl Fn(usize, &mut [T]) + Sync) -> Result<(), Cancelled> {
    let n = data.len().div_ceil(chunk.max(1));
    let threads = workers(n);
    if threads == 1 {
        for (y, row) in data.chunks_mut(chunk).enumerate() {
            ct.check()?;
            f(y, row);
        }
        return ct.check();
    }
    // hand out runs of rows, so the lock is taken a few hundred times at most
    let run = (n / (threads * 8)).max(1);
    let queue = Mutex::new(data.chunks_mut(chunk * run).enumerate());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while !ct.is_set() {
                    let Some((k, part)) = queue.lock().unwrap().next() else { break };
                    for (j, row) in part.chunks_mut(chunk).enumerate() {
                        f(k * run + j, row);
                    }
                }
            });
        }
    });
    ct.check()
}

/// `(0..n).map(f)`, in order, computed in parallel.
pub fn map<R: Send>(n: usize, ct: Cancel, f: impl Fn(usize) -> R + Sync) -> Result<Vec<R>, Cancelled> {
    let threads = workers(n);
    if threads == 1 {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            ct.check()?;
            out.push(f(i));
        }
        return Ok(out);
    }
    let run = (n / (threads * 16)).max(1);
    let next = AtomicUsize::new(0);
    let parts = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut mine = Vec::new();
                while !ct.is_set() {
                    let from = next.fetch_add(run, Ordering::Relaxed);
                    if from >= n {
                        break;
                    }
                    mine.push((from, (from..(from + run).min(n)).map(&f).collect::<Vec<R>>()));
                }
                parts.lock().unwrap().extend(mine);
            });
        }
    });
    ct.check()?;
    let mut parts = parts.into_inner().unwrap();
    parts.sort_by_key(|p| p.0);
    Ok(parts.into_iter().flat_map(|p| p.1).collect())
}
