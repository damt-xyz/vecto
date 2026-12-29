//! What happens when the computer runs out of memory. Rust ends the whole program then, and with it
//! the app and everything open in it. A trace keeps a small reserve instead: the first allocation
//! that fails gets it, the trace stops at its next check ([`Halt::OutOfMemory`]), and the caller
//! can say so. Single blocks larger than the reserve are asked for beforehand, see [`need`].

use crate::par::Halt;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

const RESERVE: Layout = match Layout::from_size_align(64 << 20, 4096) {
    Ok(l) => l,
    Err(_) => unreachable!(),
};

static RESERVED: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
/// The reserve has been used: every running trace stops.
static LOW: AtomicBool = AtomicBool::new(false);
static RUNNING: Mutex<usize> = Mutex::new(0);

#[global_allocator]
static ALLOCATOR: Guarded = Guarded;

struct Guarded;

/// Gives the reserve back to the system. False if it was gone already.
fn give_back() -> bool {
    let p = RESERVED.swap(std::ptr::null_mut(), Ordering::AcqRel);
    if !p.is_null() {
        // SAFETY: allocated in Running::new with this layout; the swap makes this thread its only owner
        unsafe { System.dealloc(p, RESERVE) };
    }
    !p.is_null()
}

/// Makes room in need, and has the running traces stop. False when there is no room to make.
#[cold]
fn use_reserve() -> bool {
    if give_back() {
        LOW.store(true, Ordering::Release);
        return true;
    }
    // perhaps another thread has just done it
    LOW.load(Ordering::Acquire)
}

// SAFETY: every call goes to the system allocator, a failed one once more
unsafe impl GlobalAlloc for Guarded {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if p.is_null() && use_reserve() { unsafe { System.alloc(layout) } } else { p }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if p.is_null() && use_reserve() { unsafe { System.alloc_zeroed(layout) } } else { p }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if q.is_null() && use_reserve() { unsafe { System.realloc(p, layout, size) } } else { q }
    }
}

/// Holds the reserve while any trace runs.
pub struct Running;

impl Running {
    pub fn new() -> Result<Running, Halt> {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if *running == 0 && !cfg!(target_family = "wasm") {
            // SAFETY: the layout is not empty
            let p = unsafe { System.alloc(RESERVE) };
            if p.is_null() {
                return Err(Halt::OutOfMemory);
            }
            RESERVED.store(p, Ordering::Release);
        }
        *running += 1;
        Ok(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        *running -= 1;
        if *running == 0 {
            give_back();
            LOW.store(false, Ordering::Release);
        }
    }
}

#[inline]
pub fn is_low() -> bool {
    LOW.load(Ordering::Relaxed)
}

/// Called before threads start. A stack that cannot grow ends the program just as surely, and no
/// allocation of ours sees it coming: when the memory is that tight, the reserve goes now.
pub fn room_for_stacks(threads: usize) {
    if need(threads * (256 << 10)).is_err() {
        use_reserve();
    }
}

/// Asks whether a block of so many bytes can be had, before work that needs it.
pub fn need(bytes: usize) -> Result<(), Halt> {
    // straight from the system, so that asking does not cost the reserve
    let Ok(layout) = Layout::from_size_align(bytes.max(1), 4096) else { return Err(Halt::OutOfMemory) };
    // SAFETY: the layout is not empty, and the block goes back untouched
    unsafe {
        let p = System.alloc(layout);
        if p.is_null() {
            return Err(Halt::OutOfMemory);
        }
        System.dealloc(p, layout);
    }
    Ok(())
}
