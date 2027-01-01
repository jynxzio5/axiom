//! Start, end, output and input of a program.

use crate::panics::stop;
use crate::values::{List, Text};
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::io::{IsTerminal, Write};

struct State {
    /// Text that was printed but not sent yet.
    output: Vec<u8>,
    /// Someone is watching, so every line appears at once.
    console: bool,
    thread: u32,
}

struct Shared(UnsafeCell<State>);
// SAFETY: version 1 has no threads, and callbacks from other threads are stopped before they get here.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(State { output: Vec::new(), console: false, thread: 0 }));

fn state() -> &'static mut State {
    // SAFETY: only one thread, and no function keeps the reference while calling another one that uses it.
    unsafe { &mut *STATE.0.get() }
}

const FULL: usize = 32 * 1024;
const STACK_OVERFLOW: u32 = 0xC000_00FD;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn AddVectoredExceptionHandler(first: u32, handler: extern "system" fn(*const *const u32) -> i32) -> *mut c_void;
    fn SetThreadStackGuarantee(size: *mut u32) -> i32;
}

extern "system" fn on_exception(info: *const *const u32) -> i32 {
    // SAFETY: Windows passes a valid record whose first field is the code.
    if unsafe { **info } == STACK_OVERFLOW {
        stop("the stack is full; a function probably calls itself without an end", None);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_start() {
    // SAFETY: plain calls to Windows; the handler only acts on a full stack.
    unsafe {
        let mut reserve = 64 * 1024;
        SetThreadStackGuarantee(&mut reserve);
        AddVectoredExceptionHandler(1, on_exception);
        state().thread = GetCurrentThreadId();
    }
    state().console = std::io::stdout().is_terminal();
    crate::memory::start_checks();
    crate::hashes::choose_seed();
}

/// Called when `main` returns.
#[unsafe(no_mangle)]
pub extern "C" fn ax_finish() {
    flush();
    crate::memory::finish_checks();
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_exit(code: i64) -> ! {
    flush();
    std::process::exit(code as i32)
}

/// Stops a callback that C makes on another thread.
#[unsafe(no_mangle)]
pub extern "C" fn ax_check_thread(place: crate::panics::Place) {
    // SAFETY: a plain call to Windows.
    if unsafe { GetCurrentThreadId() } != state().thread {
        eprintln!("C called this function on another thread, and Axiom has no threads yet");
        stop("callback on another thread", Some(place));
    }
}

/// Sends everything that was printed.
pub(crate) fn flush() {
    let output = std::mem::take(&mut state().output);
    if !output.is_empty() {
        let mut out = std::io::stdout().lock();
        // Nothing sensible can be done when the reader is gone.
        let _ = out.write_all(&output).and_then(|()| out.flush());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_print(text: &Text) {
    crate::memory::check_text(text.text().as_bytes());
    let state = state();
    state.output.extend_from_slice(text.text().as_bytes());
    state.output.push(b'\n');
    if state.console || state.output.len() > FULL {
        flush();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_eprint(text: &Text) {
    flush();
    eprintln!("{}", text.text());
}

/// Reads one line without its line break; `false` at the end of the input.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_input(line: &mut Text) -> bool {
    flush();
    let mut bytes = Vec::new();
    let read = std::io::BufRead::read_until(&mut std::io::stdin().lock(), b'\n', &mut bytes);
    if !matches!(read, Ok(count) if count > 0) {
        return false;
    }
    let text = String::from_utf8_lossy(&bytes);
    *line = List::of(text.trim_end_matches(['\n', '\r']).as_bytes());
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_args(out: &mut List) {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    *out = List::of_texts(args.iter().map(String::as_str));
}
