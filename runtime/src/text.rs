//! The methods of `str`.

use crate::panics::{Place, stop};
use crate::search::find;
use crate::show::text;
use crate::values::{List, Text};
use alloc::string::String;
use alloc::vec::Vec;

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
        stop(text!["the range ", start, "..", end, " doesn't fit into the text, which has ", text.len, " bytes"], Some(place));
    }
    for at in [start, end] {
        if !t.is_char_boundary(at as usize) {
            stop(text!["byte ", at, " is in the middle of a character; cut at a position from `find`, or use `chars()`"], Some(place));
        }
    }
    // SAFETY: the range is inside the text. An empty text may have no address, and then the range is 0..0.
    let items = if start == 0 { text.items } else { unsafe { text.items.add(start as usize) } };
    *out = Text { items, len: end - start, cap: 0 };
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_contains(text: &Text, part: &Text) -> bool {
    find(text.text().as_bytes(), part.text().as_bytes()).is_some()
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_starts_with(text: &Text, part: &Text) -> bool {
    text.text().as_bytes().starts_with(part.text().as_bytes())
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_ends_with(text: &Text, part: &Text) -> bool {
    text.text().as_bytes().ends_with(part.text().as_bytes())
}

/// Where `part` starts, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_position(text: &Text, part: &Text) -> i64 {
    find(text.text().as_bytes(), part.text().as_bytes()).map_or(-1, |at| at as i64)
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
    let (mut rest, old, new) = (text.text().as_bytes(), old.text().as_bytes(), new.text().as_bytes());
    *out = Text::EMPTY;
    out.reserve(rest.len());
    while !old.is_empty()
        && let Some(at) = find(rest, old)
    {
        out.add(&rest[..at]);
        out.add(new);
        rest = &rest[at + old.len()..];
    }
    out.add(rest);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_str_repeat(out: &mut Text, text: &Text, times: i64, place: Place) {
    if times < 0 {
        stop(text!["a text can't be repeated ", times, " times"], Some(place));
    }
    let Some(size) = text.len.checked_mul(times).filter(|&size| size <= isize::MAX as i64 / 2) else { stop(text!["the text is too large"], Some(place)) };
    *out = Text::EMPTY;
    out.reserve(size as usize);
    for _ in 0..if size == 0 { 0 } else { times } {
        out.add(text.text().as_bytes());
    }
}

/// An empty separator gives the whole text as the only part.
#[unsafe(no_mangle)]
pub extern "C" fn ax_str_split(out: &mut List, text: &Text, separator: &Text) {
    let (mut rest, separator) = (text.text().as_bytes(), separator.text().as_bytes());
    *out = List::EMPTY;
    // SAFETY: the list only gets texts.
    unsafe {
        while !separator.is_empty()
            && let Some(at) = find(rest, separator)
        {
            out.push(List::of(&rest[..at]));
            rest = &rest[at + separator.len()..];
        }
        out.push(List::of(rest));
    }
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
    *out = List::EMPTY;
    out.reserve(text.len as usize + 1);
    out.add(text.text().as_bytes());
    out.add(&[0]);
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
    use core::num::IntErrorKind;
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

#[unsafe(no_mangle)]
pub extern "C" fn ax_is_text(bytes: &List) -> bool {
    // SAFETY: the compiler passes a `List[u8]`.
    core::str::from_utf8(unsafe { bytes.slice() }).is_ok()
}

/// Bytes that `ax_is_text` found to be valid.
#[unsafe(no_mangle)]
pub extern "C" fn ax_text_of(out: &mut Text, bytes: &List) {
    // SAFETY: as above.
    *out = List::of(unsafe { bytes.slice::<u8>() });
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_repair(out: &mut Text, bytes: &List) {
    // SAFETY: as above.
    *out = List::of(String::from_utf8_lossy(unsafe { bytes.slice() }).as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_text_of16(out: &mut Text, units: &List) {
    // SAFETY: the compiler passes a `List[u16]`.
    *out = List::of(String::from_utf16_lossy(unsafe { units.slice() }).as_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_codes(out: &mut List, text: &Text) {
    let codes: Vec<u32> = text.text().chars().map(u32::from).collect();
    *out = List::of(&codes);
}
