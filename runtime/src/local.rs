//! What every thread has for itself.

use crate::memory::Cache;
use crate::system;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

pub struct Local {
    pub cache: Cache,
    /// 1 for the thread in which `main` runs.
    pub number: u32,
    /// Started by the program. Threads that C started aren't counted among the running ones.
    pub counted: bool,
    /// Inside the work of `each`, where a second `each` runs on the same thread.
    pub spreading: bool,
    /// Reporting a bug.
    pub stopping: bool,
    /// 0 while the thread sleeps, see `threads.rs`.
    pub woken: AtomicU32,
}

const MAIN: u32 = 1;
static THREADS: AtomicU32 = AtomicU32::new(MAIN);
static mut MAIN_THREAD: Local = Local::new(MAIN, true);

impl Local {
    const fn new(number: u32, counted: bool) -> Local {
        Local { cache: Cache::EMPTY, number, counted, spreading: false, stopping: false, woken: AtomicU32::new(1) }
    }
}

/// Called once, by the thread of `main`, before everything else.
pub fn start() {
    if !system::prepare_threads() {
        system::exit(crate::panics::EXIT_CODE);
    }
    system::set_own_address((&raw mut MAIN_THREAD).cast());
}

/// Called at the start of a thread of the program.
pub fn enter() {
    create(true);
}

/// Called at its end. Afterwards the thread must not use any memory.
pub fn leave() {
    end(system::own_address());
}

extern "system" fn end(local: *mut c_void) {
    let local = local.cast::<Local>();
    if !local.is_null() {
        // SAFETY: `create` made it, and the thread is over.
        unsafe {
            (*local).cache.give_back();
            system::set_own_address(core::ptr::null_mut());
            system::free_block(local.cast());
        }
    }
}

#[cold]
fn create(counted: bool) -> *mut Local {
    let local = system::new_block(size_of::<Local>()).cast::<Local>();
    if local.is_null() {
        system::exit(crate::panics::EXIT_CODE);
    }
    // SAFETY: the memory is new and large enough.
    unsafe { local.write(Local::new(THREADS.fetch_add(1, Ordering::Relaxed) + 1, counted)) };
    system::set_own_address(local.cast());
    if !counted {
        system::at_end_of_thread(local.cast(), end);
    }
    local
}

/// The data of the current thread. Callers use it for a short time only and never keep it.
#[inline(always)]
pub fn local() -> *mut Local {
    let local = system::own_address().cast::<Local>();
    if local.is_null() { create(false) } else { local }
}
