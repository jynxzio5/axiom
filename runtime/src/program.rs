//! Start, end, output and input of a program.

use crate::local;
use crate::show::text;
use crate::system::{self, Lock};
use crate::values::{List, Text};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, Ordering};

struct Output {
    /// Printed but not sent yet.
    text: Vec<u8>,
    /// Someone is watching, so every line appears at once. Unknown until something is sent for the first time.
    watched: Option<bool>,
}

static OUTPUT: Lock<Output> = Lock::new(Output { text: Vec::new(), watched: None });

const FULL: usize = 32 * 1024;

/// What has to happen after `main` when the program has started threads. Only `threads.rs` sets it, so
/// that a program without threads doesn't get any of that code.
static AFTER_MAIN: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

pub fn after_main(action: fn()) {
    // `black_box`, or the optimizer sees that only one function ever comes here and builds it into every program.
    AFTER_MAIN.store(core::hint::black_box(action as *mut ()), Ordering::Release);
}

unsafe extern "C" {
    /// Written by the compiler: `ax_start`, the program's `main`, `ax_finish`.
    fn main() -> i32;
    /// Part of Microsoft's compiler: lets its functions that copy memory find out what the processor can do.
    fn __isa_available_init() -> i32;
}

/// Where Windows starts a program that doesn't need the C library. Otherwise the C library calls `main`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_begin() -> ! {
    // SAFETY: both exist in every program.
    unsafe {
        __isa_available_init();
        system::exit(main())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_start() {
    local::start();
    system::prepare_stack();
    system::on_stack_overflow(crate::panics::stack_is_full);
    crate::memory::start_checks();
}

/// Called when `main` returns.
#[unsafe(no_mangle)]
pub extern "C" fn ax_finish() {
    let action = AFTER_MAIN.load(Ordering::Acquire);
    if !action.is_null() {
        // SAFETY: only `after_main` stores something there.
        unsafe { core::mem::transmute::<*mut (), fn()>(action)() };
    }
    flush();
    crate::memory::finish_checks();
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_exit(code: i64) -> ! {
    flush();
    system::exit(code as i32)
}

impl Output {
    fn send(&mut self) {
        if !self.text.is_empty() {
            system::write_output(&self.text);
            self.text.clear();
        }
    }
}

/// Sends everything that was printed.
pub fn flush() {
    OUTPUT.lock().send();
}

/// The same for the standard library. It calls this before it waits for something, so that nobody misses a message
/// of a program that stands still.
#[unsafe(no_mangle)]
pub extern "C" fn ax_flush() {
    flush();
}

/// The same when the program stops because of a bug. If that happened while this thread was printing,
/// the output is lost, but the message about the bug still comes.
pub fn flush_at_stop() {
    for _ in 0..100 {
        match OUTPUT.try_lock() {
            Some(mut output) => return output.send(),
            None => system::pause(1),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_print(text: &Text) {
    crate::memory::check_text(text.text().as_bytes());
    let mut output = OUTPUT.lock();
    output.text.extend_from_slice(text.text().as_bytes());
    output.text.push(b'\n');
    if output.text.len() > FULL || *output.watched.get_or_insert_with(system::is_watched) {
        output.send();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_eprint(text: &Text) {
    flush();
    // One piece, so that the lines of several threads don't get mixed.
    let piece = text![text.text(), "\n"];
    system::write_error(piece.text().as_bytes());
    unsafe { crate::memory::ax_free(piece.items, piece.cap) };
}

/// Like `ax_print`, but without the line break.
#[unsafe(no_mangle)]
pub extern "C" fn ax_write(text: &Text) {
    let mut output = OUTPUT.lock();
    output.text.extend_from_slice(text.text().as_bytes());
    if output.text.len() > FULL || *output.watched.get_or_insert_with(system::is_watched) {
        output.send();
    }
}

struct Input {
    bytes: [u8; 4096],
    start: usize,
    end: usize,
}

static INPUT: Lock<Input> = Lock::new(Input { bytes: [0; 4096], start: 0, end: 0 });

/// Reads one line without its line break; `false` at the end of the input.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_input(line: &mut Text) -> bool {
    flush();
    let mut input = INPUT.lock();
    let mut bytes = Vec::new();
    loop {
        if input.start == input.end {
            let count = system::read_input(&mut input.bytes);
            (input.start, input.end) = (0, count);
            if count == 0 {
                break;
            }
        }
        let rest = &input.bytes[input.start..input.end];
        let (count, done) = match rest.iter().position(|&b| b == b'\n') {
            Some(at) => (at + 1, true),
            None => (rest.len(), false),
        };
        bytes.extend_from_slice(&rest[..count]);
        input.start += count;
        if done {
            break;
        }
    }
    if bytes.is_empty() {
        return false;
    }
    let text = alloc::string::String::from_utf8_lossy(&bytes);
    *line = List::of(text.trim_end_matches(['\n', '\r']).as_bytes());
    true
}

/// Reads what is left of the input.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_rest(bytes: &mut List) {
    flush();
    let mut input = INPUT.lock();
    let mut all = input.bytes[input.start..input.end].to_vec();
    input.start = input.end;
    loop {
        let count = system::read_input(&mut input.bytes);
        if count == 0 {
            break;
        }
        all.extend_from_slice(&input.bytes[..count]);
    }
    *bytes = List::of(&all);
}

/// The words after the program's name, split as every Windows program splits them: a word with spaces stands in
/// `"`; `\"` is a `"` inside a word, and so is `""` inside of quotes; other `\` are normal characters.
#[unsafe(no_mangle)]
pub extern "C" fn ax_args(out: &mut List) {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let is_space = |unit: u16| unit == b' ' as u16 || unit == b'\t' as u16;
    let line = system::command_line();
    let mut words: Vec<alloc::string::String> = Vec::new();
    // The name only ends at a space outside of quotes, and `\` means nothing special in it.
    let mut quoted = false;
    let mut at = 0;
    while at < line.len() && (quoted || !is_space(line[at])) {
        quoted ^= line[at] == QUOTE;
        at += 1;
    }
    loop {
        while at < line.len() && is_space(line[at]) {
            at += 1;
        }
        if at == line.len() {
            break;
        }
        let mut word: Vec<u16> = Vec::new();
        quoted = false;
        while at < line.len() && (quoted || !is_space(line[at])) {
            let slashes = line[at..].iter().take_while(|&&unit| unit == BACKSLASH).count();
            at += slashes;
            if line.get(at) != Some(&QUOTE) {
                word.extend(core::iter::repeat_n(BACKSLASH, slashes));
                if slashes == 0 {
                    word.push(line[at]);
                    at += 1;
                }
                continue;
            }
            word.extend(core::iter::repeat_n(BACKSLASH, slashes / 2));
            at += 1;
            if slashes % 2 == 1 {
                word.push(QUOTE);
            } else if quoted && line.get(at) == Some(&QUOTE) {
                word.push(QUOTE);
                at += 1;
            } else {
                quoted = !quoted;
            }
        }
        words.push(alloc::string::String::from_utf16_lossy(&word));
    }
    *out = List::of_texts(words.iter().map(|word| word.as_str()));
}
