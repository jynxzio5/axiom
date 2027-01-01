//! Bugs stop the program and name the line: `panic at main.ax:12:9: division by zero`.

use crate::local::local;
use crate::program::flush_at_stop;
use crate::show::{Piece, text};
use crate::system;
use crate::values::Text;
use core::ffi::c_char;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

/// The place in the source, such as `main.ax:12:9`, as a zero-ended text.
pub type Place = *const c_char;

/// The exit code of a program that stopped because of a bug.
pub const EXIT_CODE: i32 = 101;

/// Set by the first thread that stops the program, so that only one bug is reported.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// Gets the message as well. Only `windowed.rs` sets it, so that other programs don't get any of that code.
static TELL: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

pub fn also_tell(action: fn(&str)) {
    // `black_box`, or the optimizer sees that only one function ever comes here and builds it into every program.
    TELL.store(core::hint::black_box(action as *mut ()), Ordering::Release);
}

pub fn stop(message: Text, place: Option<Place>) -> ! {
    // SAFETY: every thread only uses its own data.
    if unsafe { core::mem::replace(&mut (*local()).stopping, true) } {
        // Something went wrong while this thread was reporting a bug.
        system::exit(EXIT_CODE);
    }
    if STOPPING.swap(true, Ordering::Relaxed) {
        // Another thread is ending the program.
        loop {
            system::pause(1000);
        }
    }
    flush_at_stop();
    let message = match place {
        Some(place) => text!["panic at ", place, ": ", message],
        None => text!["panic: ", message],
    };
    system::write_error(text![message.text(), "\n"].text().as_bytes());
    let tell = TELL.load(Ordering::Acquire);
    if !tell.is_null() {
        // SAFETY: only `also_tell` stores something there.
        unsafe { core::mem::transmute::<*mut (), fn(&str)>(tell)(message.text()) };
    }
    system::exit(EXIT_CODE)
}

/// Ends the program with a message that isn't about a bug in it.
pub fn report(code: i32, message: Text) -> ! {
    system::write_error(text![message, "\n"].text().as_bytes());
    system::exit(code)
}

/// The runtime never panics on purpose, so this is a bug in it.
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let line = info.location().map_or(0, |l| l.line());
    stop(text!["the runtime of Axiom has a bug in line ", line as i64, " of ", info.location().map_or("", |l| l.file())], None)
}

pub fn stack_is_full() -> ! {
    stop(text!["the stack is full; a function probably calls itself without an end"], None)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic(message: &Text, place: Place) -> ! {
    stop(text![message.text()], Some(place))
}

/// For messages the compiler knows in full.
#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_fixed(message: *const c_char, place: Place) -> ! {
    stop(text![message], Some(place))
}

/// How many items a list has.
struct Items(i64);

impl Piece for Items {
    fn add_to(&self, text: &mut Text) {
        self.0.add_to(text);
        text.add(if self.0 == 1 { b" item" } else { b" items" });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_index(index: i64, len: i64, place: Place) -> ! {
    stop(text!["index ", index, " is outside the list, which has ", Items(len)], Some(place))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_range(start: i64, end: i64, len: i64, place: Place) -> ! {
    stop(text!["the range ", start, "..", end, " doesn't fit into the list, which has ", Items(len)], Some(place))
}

/// `map[key]` without an entry. `key` is empty when the key can't be shown.
#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_key(key: &Text, quoted: bool, place: Place) -> ! {
    let message = match key.text() {
        key if quoted => text!["the map has no key \"", key, "\""],
        "" => text!["the map doesn't have this key"],
        key => text!["the map has no key ", key],
    };
    stop(message, Some(place))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_int(value: i64, ty: *const c_char, place: Place) -> ! {
    stop(text![value, " doesn't fit into ", ty], Some(place))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_u64(value: u64, ty: *const c_char, place: Place) -> ! {
    stop(text![value, " doesn't fit into ", ty], Some(place))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_float(value: f64, ty: *const c_char, place: Place) -> ! {
    let mut message = Text::EMPTY;
    crate::show::ax_show_float(&mut message, value);
    stop(text![message, " doesn't fit into ", ty], Some(place))
}
