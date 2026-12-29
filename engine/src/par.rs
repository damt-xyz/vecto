//! Small data-parallel helpers on scoped threads. Work is handed out in order but results never
//! depend on which thread ran them, so output is the same on any machine.

use crate::memory;
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Why a trace ended without a drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The caller cancelled it.
    Cancelled,
    /// The computer has not enough memory left for it.
    OutOfMemory,
}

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
        self.0.load(Ordering::Relaxed) || memory::is_low()
    }
    #[inline]
    pub fn check(&self) -> Result<(), Halt> {
        if memory::is_low() {
            Err(Halt::OutOfMemory)
        } else if self.is_set() {
            Err(Halt::Cancelled)
        } else {
            Ok(())
        }
    }
}

thread_local! {
    /// How many threads the work on this one may start; 0 means all the computer has.
    static SHARE: Cell<usize> = const { Cell::new(0) };
}

/// Threads for so many jobs, and the share each of them gets for parallel work of its own: jobs
/// inside jobs divide the processors instead of multiplying the threads.
fn workers(jobs: usize) -> (usize, usize) {
    if cfg!(target_family = "wasm") {
        return (1, 1);
    }
    let all = match SHARE.get() {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        share => share,
    };
    let threads = all.min(jobs).max(1);
    (threads, (all / threads).max(1))
}

/// Runs `work` on so many threads, this one included; on fewer when the system gives no more.
fn on_threads(threads: usize, share: usize, work: impl Fn() + Sync) {
    let work = &work;
    memory::room_for_stacks(threads);
    std::thread::scope(|s| {
        for _ in 1..threads {
            let run = move || {
                SHARE.set(share);
                work();
            };
            if std::thread::Builder::new().spawn_scoped(s, run).is_err() {
                break;
            }
        }
        let before = SHARE.replace(share);
        work();
        SHARE.set(before);
    });
}

/// Runs `f(row, slice)` for every `chunk`-sized piece of `data`.
pub fn rows<T: Send>(data: &mut [T], chunk: usize, ct: Cancel, f: impl Fn(usize, &mut [T]) + Sync) -> Result<(), Halt> {
    let n = data.len().div_ceil(chunk.max(1));
    let (threads, share) = workers(n);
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
    on_threads(threads, share, || {
        while !ct.is_set() {
            let Some((k, part)) = queue.lock().unwrap().next() else { break };
            for (j, row) in part.chunks_mut(chunk).enumerate().take_while(|_| !ct.is_set()) {
                f(k * run + j, row);
            }
        }
    });
    ct.check()
}

/// `(0..n).map(f)`, in order, computed in parallel.
pub fn map<R: Send>(n: usize, ct: Cancel, f: impl Fn(usize) -> R + Sync) -> Result<Vec<R>, Halt> {
    let (threads, share) = workers(n);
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
    on_threads(threads, share, || {
        let mut mine = Vec::new();
        while !ct.is_set() {
            let from = next.fetch_add(run, Ordering::Relaxed);
            if from >= n {
                break;
            }
            // a stopped trace ends in the middle of a run, and its results are never looked at
            mine.push((from, (from..(from + run).min(n)).take_while(|_| !ct.is_set()).map(&f).collect::<Vec<R>>()));
        }
        parts.lock().unwrap().extend(mine);
    });
    ct.check()?;
    let mut parts = parts.into_inner().unwrap();
    parts.sort_by_key(|p| p.0);
    Ok(parts.into_iter().flat_map(|p| p.1).collect())
}
