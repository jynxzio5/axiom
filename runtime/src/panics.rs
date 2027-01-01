//! Bugs stop the program and name the line: `panic at main.ax:12:9: division by zero`.

use crate::values::Text;
use std::ffi::{CStr, c_char};

/// The place in the source, such as `main.ax:12:9`, as a zero-ended text.
pub type Place = *const c_char;

/// The exit code of a program that stopped because of a bug.
const EXIT_CODE: i32 = 101;

pub(crate) fn stop(message: &str, place: Option<Place>) -> ! {
    crate::program::flush();
    match place {
        // SAFETY: the compiler passes a fixed text.
        Some(place) => eprintln!("panic at {}: {message}", unsafe { CStr::from_ptr(place) }.to_string_lossy()),
        None => eprintln!("panic: {message}"),
    }
    std::process::exit(EXIT_CODE)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic(message: &Text, place: Place) -> ! {
    stop(message.text(), Some(place))
}

/// For messages the compiler knows in full.
///
/// # Safety
/// Both are zero-ended texts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_panic_fixed(message: *const c_char, place: Place) -> ! {
    stop(&unsafe { CStr::from_ptr(message) }.to_string_lossy(), Some(place))
}

fn items(count: i64) -> String {
    if count == 1 { "1 item".to_string() } else { format!("{count} items") }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_index(index: i64, len: i64, place: Place) -> ! {
    stop(&format!("index {index} is outside the list, which has {}", items(len)), Some(place))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_range(start: i64, end: i64, len: i64, place: Place) -> ! {
    stop(&format!("the range {start}..{end} doesn't fit into the list, which has {}", items(len)), Some(place))
}

/// `map[key]` without an entry. `key` is empty when the key can't be shown.
#[unsafe(no_mangle)]
pub extern "C" fn ax_panic_key(key: &Text, quoted: bool, place: Place) -> ! {
    let message = match key.text() {
        key if quoted => format!("the map has no key \"{key}\""),
        "" => "the map doesn't have this key".to_string(),
        key => format!("the map has no key {key}"),
    };
    stop(&message, Some(place))
}

/// # Safety
/// `ty` is a zero-ended text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_panic_int(value: i64, ty: *const c_char, place: Place) -> ! {
    stop(&format!("{value} doesn't fit into {}", unsafe { CStr::from_ptr(ty) }.to_string_lossy()), Some(place))
}

/// # Safety
/// `ty` is a zero-ended text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_panic_u64(value: u64, ty: *const c_char, place: Place) -> ! {
    stop(&format!("{value} doesn't fit into {}", unsafe { CStr::from_ptr(ty) }.to_string_lossy()), Some(place))
}

/// # Safety
/// `ty` is a zero-ended text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_panic_float(value: f64, ty: *const c_char, place: Place) -> ! {
    stop(&format!("{value:?} doesn't fit into {}", unsafe { CStr::from_ptr(ty) }.to_string_lossy()), Some(place))
}
