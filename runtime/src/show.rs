//! Values as text, each added to the end of a text that is being built.

use crate::memory::{ax_alloc, grow};
use crate::values::Text;
use std::fmt::Write;

fn add(out: &mut Text, bytes: &[u8]) {
    let needed = out.len + bytes.len() as i64;
    if needed > out.cap {
        let cap = needed.max(out.cap * 2).max(16);
        out.items = if out.cap == 0 {
            ax_alloc(cap)
        } else {
            // SAFETY: a text with a capacity owns its memory.
            unsafe { grow(out.items, cap as usize) }
        };
        out.cap = cap;
    }
    // SAFETY: there is room for the bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.items.add(out.len as usize), bytes.len()) };
    out.len = needed;
}

struct Writer<'a>(&'a mut Text);

impl Write for Writer<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        add(self.0, text.as_bytes());
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_text(out: &mut Text, text: &Text) {
    crate::memory::check_text(text.text().as_bytes());
    add(out, text.text().as_bytes());
}

/// # Safety
/// `bytes` is a fixed text with this length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_show_bytes(out: &mut Text, bytes: *const u8, len: i64) {
    add(out, unsafe { std::slice::from_raw_parts(bytes, len as usize) });
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_int(out: &mut Text, value: i64) {
    let _ = write!(Writer(out), "{value}");
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_u64(out: &mut Text, value: u64) {
    let _ = write!(Writer(out), "{value}");
}

/// A float always shows that it is one: `22.0`, not `22`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_show_float(out: &mut Text, value: f64) {
    let _ = write!(Writer(out), "{value:?}");
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_f32(out: &mut Text, value: f32) {
    let _ = write!(Writer(out), "{value:?}");
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_bool(out: &mut Text, value: bool) {
    add(out, if value { b"true" } else { b"false" });
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_float_fixed(out: &mut Text, value: f64, digits: i64) {
    *out = Text::EMPTY;
    let _ = write!(Writer(out), "{value:.*}", digits.clamp(0, 300) as usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_join_texts(out: &mut Text, parts: &crate::values::List, separator: &Text) {
    *out = Text::EMPTY;
    // SAFETY: the list holds texts.
    for (i, part) in unsafe { parts.slice::<Text>() }.iter().enumerate() {
        if i > 0 {
            add(out, separator.text().as_bytes());
        }
        add(out, part.text().as_bytes());
    }
}
