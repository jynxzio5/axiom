//! The methods of `str`.

use crate::panics::{Place, stop};
use crate::values::{List, Text};

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_equal(a: &Text, b: &Text) -> bool {
    a.text() == b.text()
}

/// Negative, 0 or positive, as `a` comes before, with or after `b`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_compare(a: &Text, b: &Text) -> i32 {
    a.text().cmp(b.text()) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_clone(out: &mut Text, text: &Text) {
    *out = List::of(text.text().as_bytes());
}

/// `text[start..end]`, a borrowed part.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_slice(out: &mut Text, text: &Text, start: i64, end: i64, place: Place) {
    let t = text.text();
    if start < 0 || end < start || end > text.len {
        stop(&format!("the range {start}..{end} doesn't fit into the text, which has {} bytes", text.len), Some(place));
    }
    for at in [start, end] {
        if !t.is_char_boundary(at as usize) {
            stop(&format!("byte {at} is in the middle of a character; cut at a position from `find`, or use `chars()`"), Some(place));
        }
    }
    // SAFETY: the range is inside the text. An empty text may have no address, and then the range is 0..0.
    let items = if start == 0 { text.items } else { unsafe { text.items.add(start as usize) } };
    *out = Text { items, len: end - start, cap: 0 };
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_contains(text: &Text, part: &Text) -> bool {
    text.text().contains(part.text())
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_starts_with(text: &Text, part: &Text) -> bool {
    text.text().starts_with(part.text())
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_ends_with(text: &Text, part: &Text) -> bool {
    text.text().ends_with(part.text())
}

/// Where `part` starts, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_position(text: &Text, part: &Text) -> i64 {
    text.text().find(part.text()).map_or(-1, |at| at as i64)
}

/// A borrowed part, like a slice.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_trim(out: &mut Text, text: &Text) {
    let part = text.text().trim();
    *out = Text { items: part.as_ptr().cast_mut(), len: part.len() as i64, cap: 0 };
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_to_upper(out: &mut Text, text: &Text) {
    *out = List::of(text.text().to_uppercase().as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_to_lower(out: &mut Text, text: &Text) {
    *out = List::of(text.text().to_lowercase().as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_replace(out: &mut Text, text: &Text, old: &Text, new: &Text) {
    let result = if old.len == 0 { text.text().to_string() } else { text.text().replace(old.text(), new.text()) };
    *out = List::of(result.as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_repeat(out: &mut Text, text: &Text, times: i64, place: Place) {
    if times < 0 {
        stop(&format!("a text can't be repeated {times} times"), Some(place));
    }
    if text.len.checked_mul(times).is_none_or(|size| size > isize::MAX as i64 / 2) {
        stop("the text is too large", Some(place));
    }
    *out = List::of(text.text().repeat(times as usize).as_bytes());
}

/// An empty separator gives the whole text as the only part.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_split(out: &mut List, text: &Text, separator: &Text) {
    *out = if separator.len == 0 { List::of_texts(std::iter::once(text.text())) } else { List::of_texts(text.text().split(separator.text())) };
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_lines(out: &mut List, text: &Text) {
    *out = List::of_texts(text.text().lines());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_chars(out: &mut List, text: &Text) {
    let t = text.text();
    *out = List::of_texts(t.char_indices().map(|(i, c)| &t[i..i + c.len_utf8()]));
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_bytes(out: &mut List, text: &Text) {
    *out = List::of(text.text().as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_to_c(out: &mut List, text: &Text) {
    let bytes: Vec<u8> = text.text().bytes().chain([0]).collect();
    *out = List::of(&bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_to_c16(out: &mut List, text: &Text) {
    let units: Vec<u16> = text.text().encode_utf16().chain([0]).collect();
    *out = List::of(&units);
}

const OK: i64 = 0;
const EMPTY: i64 = 1;
const INVALID: i64 = 2;
const TOO_LARGE: i64 = 3;

/// Reads a whole number, with spaces around it allowed. The result says what is wrong.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_int(text: &Text, value: &mut i64) -> i64 {
    use std::num::IntErrorKind;
    match text.text().trim().parse() {
        Ok(number) => {
            *value = number;
            OK
        }
        Err(error) => match error.kind() {
            IntErrorKind::Empty => EMPTY,
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => TOO_LARGE,
            _ => INVALID,
        },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_read_float(text: &Text, value: &mut f64) -> i64 {
    let text = text.text().trim();
    if text.is_empty() {
        return EMPTY;
    }
    // Only digits; words like "inf" and "nan" are not numbers.
    if text.bytes().any(|b| b.is_ascii_alphabetic() && !b.eq_ignore_ascii_case(&b'e')) {
        return INVALID;
    }
    match text.parse::<f64>() {
        Ok(number) if number.is_infinite() => TOO_LARGE,
        Ok(number) => {
            *value = number;
            OK
        }
        Err(_) => INVALID,
    }
}
