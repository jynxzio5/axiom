//! Programs with a window of their own. Windows gives them no console, so nothing black opens next to them.

use crate::system;
use alloc::vec::Vec;

/// Called after `ax_start`. What the program prints goes to the console it was started from, if there is one.
#[unsafe(no_mangle)]
pub extern "C" fn ax_start_windowed() {
    system::use_parents_console();
    crate::panics::also_tell(show);
}

/// Without a console, nobody would learn why the window is gone.
fn show(bug: &str) {
    if system::has_no_console() {
        let bug: Vec<u16> = bug.encode_utf16().chain([0]).collect();
        system::show_bug(&bug);
    }
}
