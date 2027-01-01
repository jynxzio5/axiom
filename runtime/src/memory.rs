//! Memory. With `AXIOM_CHECK_MEMORY=1` the program reports what was never freed, freed twice or used
//! after it was freed; the tests run every program like that.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::collections::HashMap;

/// In front of every block: its size.
const HEAD: usize = 16;

struct Checks(UnsafeCell<Option<HashMap<usize, usize>>>);
// SAFETY: version 1 has no threads, and callbacks from other threads are stopped.
unsafe impl Sync for Checks {}
static CHECKS: Checks = Checks(UnsafeCell::new(None));

fn checks() -> Option<&'static mut HashMap<usize, usize>> {
    // SAFETY: only one thread, and no reference is kept between calls.
    unsafe { (*CHECKS.0.get()).as_mut() }
}

pub(crate) fn start_checks() {
    if std::env::var_os("AXIOM_CHECK_MEMORY").is_some() {
        // SAFETY: as above.
        unsafe { *CHECKS.0.get() = Some(HashMap::new()) };
    }
}

/// Reports blocks that were never freed.
pub(crate) fn finish_checks() {
    if let Some(blocks) = checks()
        && !blocks.is_empty()
    {
        let bytes: usize = blocks.values().sum();
        eprintln!("memory: {} blocks with {bytes} bytes were never freed", blocks.len());
        std::process::exit(102);
    }
}

/// Stops if a text is made of freed memory.
pub(crate) fn check_text(bytes: &[u8]) {
    if checks().is_some() && std::str::from_utf8(bytes).is_err() {
        eprintln!("memory: a text was used after it was freed");
        std::process::exit(104);
    }
}

fn layout(size: usize) -> Layout {
    match Layout::from_size_align(size + HEAD, HEAD) {
        Ok(layout) => layout,
        Err(_) => out_of_memory(size),
    }
}

fn out_of_memory(size: usize) -> ! {
    crate::panics::stop(&format!("there is no memory for {size} more bytes"), None)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_alloc(size: i64) -> *mut u8 {
    let size = size as usize;
    // SAFETY: the layout is never empty.
    unsafe {
        let block = System.alloc(layout(size));
        if block.is_null() {
            out_of_memory(size);
        }
        block.cast::<usize>().write(size);
        let memory = block.add(HEAD);
        if let Some(blocks) = checks() {
            blocks.insert(memory as usize, size);
        }
        memory
    }
}

/// # Safety
/// `memory` comes from `ax_alloc` and isn't used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_free(memory: *mut u8) {
    unsafe {
        if let Some(blocks) = checks() {
            let Some(size) = blocks.remove(&(memory as usize)) else {
                eprintln!("memory: a block was freed twice");
                std::process::exit(103);
            };
            // Makes a later use visible: these bytes are no text and no address, and nobody gets them again.
            memory.write_bytes(0xDD, size);
            return;
        }
        let block = memory.sub(HEAD);
        System.dealloc(block, layout(block.cast::<usize>().read()));
    }
}

/// Makes a block larger and keeps its content.
///
/// # Safety
/// `memory` comes from `ax_alloc` and isn't used afterwards.
pub(crate) unsafe fn grow(memory: *mut u8, size: usize) -> *mut u8 {
    unsafe {
        let block = memory.sub(HEAD);
        let old = block.cast::<usize>().read();
        if checks().is_some() {
            let new = ax_alloc(size as i64);
            std::ptr::copy_nonoverlapping(memory, new, old);
            ax_free(memory);
            return new;
        }
        let block = System.realloc(block, layout(old), layout(size).size());
        if block.is_null() {
            out_of_memory(size);
        }
        block.cast::<usize>().write(size);
        block.add(HEAD)
    }
}
