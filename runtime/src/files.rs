//! Files. Results are numbers: 0 for success, otherwise what went wrong.

use crate::values::{List, Text};
use std::io::{Error, ErrorKind, Write};

const NOT_FOUND: i64 = 1;
const NOT_ALLOWED: i64 = 2;
const NOT_TEXT: i64 = 3;
const OTHER: i64 = 4;

fn code(error: &Error, message: &mut Text) -> i64 {
    match error.kind() {
        ErrorKind::NotFound => NOT_FOUND,
        ErrorKind::PermissionDenied => NOT_ALLOWED,
        _ => {
            *message = List::of(error.to_string().as_bytes());
            OTHER
        }
    }
}

/// Reads a file into `text`, or an explanation when the result is `OTHER`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_file(path: &Text, text: &mut Text) -> i64 {
    match std::fs::read(path.text()) {
        Ok(bytes) => match std::str::from_utf8(&bytes) {
            // Some Windows programs put an invisible mark in front of a text.
            Ok(content) => {
                *text = List::of(content.trim_start_matches('\u{FEFF}').as_bytes());
                0
            }
            Err(_) => NOT_TEXT,
        },
        Err(error) => code(&error, text),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_write_file(path: &Text, text: &Text, append: bool, message: &mut Text) -> i64 {
    let file = std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(path.text());
    match file.and_then(|mut file| file.write_all(text.text().as_bytes())) {
        Ok(()) => 0,
        Err(error) => code(&error, message),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_file_exists(path: &Text) -> bool {
    std::path::Path::new(path.text()).exists()
}
