//! Threads that stay for the next piece of work. A trace works in some thirty parallel steps, most of
//! them a fraction of a millisecond long on a small picture, and starting sixteen threads for each
//! took longer than the tracing itself.
//!
//! Whoever has work does it himself and only offers it to others: threads that are free join in, and
//! an offer nobody took is simply withdrawn. So nothing ever waits for a thread to come, work inside
//! work cannot block, and two traces at once share what there is.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

type Work<'a> = dyn Fn() + Sync + 'a;

/// Work that others may join.
struct Offer {
    id: u64,
    /// Lives as long as the offer is on the list or anyone is `inside`, see [`with_help`].
    work: &'static Work<'static>,
    /// How many more may join.
    places: usize,
    inside: usize,
    /// What went wrong in a thread that joined.
    panic: Option<Box<dyn Any + Send>>,
}

struct State {
    offers: Vec<Offer>,
    next: u64,
    threads: usize,
    free: usize,
}

static STATE: Mutex<State> = Mutex::new(State { offers: Vec::new(), next: 0, threads: 0, free: 0 });
static OFFERED: Condvar = Condvar::new();
static LEFT: Condvar = Condvar::new();

/// A thread that has had nothing to do for so long ends.
const PATIENCE: Duration = Duration::from_secs(5);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `work` on this thread, and on up to `helpers` others at the same time. Returns when all of
/// them are done with it. A panic in any of them continues here.
pub fn with_help(helpers: usize, work: &Work<'_>) {
    // SAFETY: only the lifetime is changed. `Withdraw` ends the offer and waits until nobody is inside
    // any more before this function returns or unwinds, so nobody uses the work after that.
    let lasting = unsafe { std::mem::transmute::<&Work<'_>, &'static Work<'static>>(work) };
    let most = std::thread::available_parallelism().map_or(1, |n| n.get()) - 1;
    let mut s = state();
    let id = s.next;
    s.next += 1;
    s.offers.push(Offer { id, work: lasting, places: helpers, inside: 0, panic: None });
    let offer = Withdraw(id);
    let start = helpers.saturating_sub(s.free).min(most.saturating_sub(s.threads));
    s.threads += start;
    drop(s);
    for k in 0..start {
        // fewer when the system gives no more
        if std::thread::Builder::new().name("vecto".into()).spawn(serve).is_err() {
            state().threads -= start - k;
            break;
        }
    }
    for _ in start..helpers {
        OFFERED.notify_one();
    }
    work();
    let panic = offer.end();
    if let Some(p) = panic {
        resume_unwind(p);
    }
}

/// Takes an offer back, also when the work itself panics here.
struct Withdraw(u64);

impl Withdraw {
    fn end(self) -> Option<Box<dyn Any + Send>> {
        let panic = self.take_back();
        std::mem::forget(self);
        panic
    }

    fn take_back(&self) -> Option<Box<dyn Any + Send>> {
        let mut s = state();
        let at = |s: &State| s.offers.iter().position(|o| o.id == self.0).expect("only its owner takes an offer back");
        let k = at(&s);
        s.offers[k].places = 0;
        while s.offers[at(&s)].inside > 0 {
            s = LEFT.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        let k = at(&s);
        s.offers.swap_remove(k).panic
    }
}

impl Drop for Withdraw {
    fn drop(&mut self) {
        self.take_back();
    }
}

/// The life of a helping thread.
fn serve() {
    let mut s = state();
    loop {
        // the newest first: it is the innermost, and the work around it waits for it
        if let Some(o) = s.offers.iter_mut().rev().find(|o| o.places > 0) {
            o.places -= 1;
            o.inside += 1;
            let (id, work) = (o.id, o.work);
            drop(s);
            let result = catch_unwind(AssertUnwindSafe(work));
            s = state();
            let o = s.offers.iter_mut().find(|o| o.id == id).expect("an offer stays while someone is inside");
            o.inside -= 1;
            if let Err(p) = result {
                o.panic.get_or_insert(p);
            }
            if o.inside == 0 {
                LEFT.notify_all();
            }
            continue;
        }
        s.free += 1;
        let (back, wait) = OFFERED.wait_timeout(s, PATIENCE).unwrap_or_else(|e| e.into_inner());
        s = back;
        s.free -= 1;
        if wait.timed_out() && s.offers.iter().all(|o| o.places == 0) {
            s.threads -= 1;
            return;
        }
    }
}
