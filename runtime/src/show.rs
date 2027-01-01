//! Values as text, each added to the end of a text that is being built.

use crate::memory::{ax_alloc, grow, next_size};
use crate::values::{List, Text};
use core::ffi::{CStr, c_char};
use core::fmt::Write;

/// Every number from 00 to 99.
static PAIRS: [u8; 200] = {
    let mut pairs = [0; 200];
    let mut i = 0;
    while i < 100 {
        pairs[i * 2] = b'0' + (i / 10) as u8;
        pairs[i * 2 + 1] = b'0' + (i % 10) as u8;
        i += 1;
    }
    pairs
};
/// The digits of the largest 64-bit number.
const DIGITS: usize = 20;

impl List {
    /// Makes room for this many more bytes at the end of a text.
    #[inline]
    pub fn reserve(&mut self, bytes: usize) {
        if (self.cap - self.len) < bytes as i64 {
            self.enlarge(bytes);
        }
    }

    #[inline(never)]
    fn enlarge(&mut self, bytes: usize) {
        let cap = next_size(self.cap as usize, self.len as usize + bytes);
        self.items = if self.cap == 0 {
            ax_alloc(cap as i64)
        } else {
            // SAFETY: a text with a capacity owns its memory.
            unsafe { grow(self.items, self.cap as usize, cap) }
        };
        self.cap = cap as i64;
    }

    /// Adds bytes at the end of a text.
    #[inline]
    pub fn add(&mut self, bytes: &[u8]) {
        self.reserve(bytes.len());
        // SAFETY: there is room for the bytes.
        unsafe { self.items.add(self.len as usize).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        self.len += bytes.len() as i64;
    }

    fn add_number(&mut self, mut number: u64, negative: bool) {
        self.reserve(DIGITS + 1);
        let mut digits = [0u8; DIGITS + 1];
        let mut at = digits.len();
        // SAFETY: a number has at most 20 digits and a sign, and the pairs are below 100.
        unsafe {
            let pair = |digits: &mut [u8; DIGITS + 1], at: usize, two: u64| digits.as_mut_ptr().add(at).copy_from_nonoverlapping(PAIRS.as_ptr().add(two as usize * 2), 2);
            while number >= 100 {
                at -= 2;
                pair(&mut digits, at, number % 100);
                number /= 100;
            }
            if number >= 10 {
                at -= 2;
                pair(&mut digits, at, number);
            } else {
                at -= 1;
                digits[at] = b'0' + number as u8;
            }
            if negative {
                at -= 1;
                *digits.get_unchecked_mut(at) = b'-';
            }
            let count = digits.len() - at;
            self.items.add(self.len as usize).copy_from_nonoverlapping(digits.as_ptr().add(at), count);
            self.len += count as i64;
        }
    }
}

/// What a message of the runtime is made of.
pub trait Piece {
    fn add_to(&self, text: &mut Text);
}

impl Piece for &str {
    fn add_to(&self, text: &mut Text) {
        text.add(self.as_bytes());
    }
}

impl Piece for i64 {
    fn add_to(&self, text: &mut Text) {
        text.add_number(self.unsigned_abs(), *self < 0);
    }
}

impl Piece for u64 {
    fn add_to(&self, text: &mut Text) {
        text.add_number(*self, false);
    }
}

impl Piece for Text {
    fn add_to(&self, text: &mut Text) {
        text.add(self.text().as_bytes());
    }
}

/// A fixed text from the compiler, which ends with a zero.
impl Piece for *const c_char {
    fn add_to(&self, text: &mut Text) {
        // SAFETY: as above.
        text.add(unsafe { CStr::from_ptr(*self) }.to_bytes());
    }
}

/// A text made of pieces. `core::fmt` could do the same, but would make every program several kilobytes larger.
macro_rules! text {
    [$($piece:expr),* $(,)?] => {{
        let mut text = $crate::values::Text::EMPTY;
        $($crate::show::Piece::add_to(&$piece, &mut text);)*
        text
    }};
}
pub(crate) use text;

/// For floats, where `core::fmt` does the hard part.
pub struct Writer<'a>(pub &'a mut Text);

impl Write for Writer<'_> {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        self.0.add(text.as_bytes());
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_text(out: &mut Text, text: &Text) {
    crate::memory::check_text(text.text().as_bytes());
    out.add(text.text().as_bytes());
}

/// # Safety
/// `bytes` is a fixed text with this length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_show_bytes(out: &mut Text, bytes: *const u8, len: i64) {
    out.add(unsafe { core::slice::from_raw_parts(bytes, len as usize) });
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_int(out: &mut Text, value: i64) {
    value.add_to(out);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_show_u64(out: &mut Text, value: u64) {
    value.add_to(out);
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
    out.add(if value { b"true" } else { b"false" });
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_float_fixed(out: &mut Text, value: f64, digits: i64) {
    *out = Text::EMPTY;
    let _ = write!(Writer(out), "{value:.*}", digits.clamp(0, 300) as usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_join_texts(out: &mut Text, parts: &List, separator: &Text) {
    *out = Text::EMPTY;
    // SAFETY: the list holds texts.
    let parts = unsafe { parts.slice::<Text>() };
    let separator = separator.text().as_bytes();
    let size: usize = parts.iter().map(|part| part.len as usize + separator.len()).sum();
    if size > separator.len() {
        out.reserve(size - separator.len());
    }
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.add(separator);
        }
        out.add(part.text().as_bytes());
    }
}
