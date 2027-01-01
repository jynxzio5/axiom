//! Files. Results are numbers: 0 for success, otherwise what went wrong.

use crate::memory::{ax_alloc, ax_free, grow};
use crate::show::text;
use crate::system::{self, Access, File};
use crate::values::{List, Text};
use alloc::string::String;
use alloc::vec::Vec;

const NOT_FOUND: i64 = 1;
const NOT_ALLOWED: i64 = 2;
const NOT_TEXT: i64 = 3;
const OTHER: i64 = 4;

/// Windows only takes longer names when they are whole and say so.
const LONG: usize = 248;

/// Something went wrong: the number Windows gives it, or `NO_NAME`.
type Problem = u32;
const NO_NAME: Problem = u32::MAX;

/// The name as Windows wants it, with a zero at the end.
fn name(path: &Text) -> Result<Vec<u16>, Problem> {
    if path.text().as_bytes().contains(&0) {
        return Err(NO_NAME);
    }
    let name: Vec<u16> = path.text().encode_utf16().chain([0]).collect();
    if name.len() < LONG || path.text().starts_with("\\\\") {
        return Ok(name);
    }
    let mut full: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    let start = full.len();
    full.resize(start + system::full_path(&name, &mut []), 0);
    let len = system::full_path(&name, &mut full[start..]);
    full.truncate(start + len + 1);
    Ok(full)
}

fn code(problem: Problem, message: &mut Text) -> i64 {
    match problem {
        // No such file, folder, drive, computer or share.
        2 | 3 | 15 | 53 | 67 => NOT_FOUND,
        5 => NOT_ALLOWED,
        NO_NAME => {
            *message = text!["a name can't have the character 0"];
            OTHER
        }
        _ => {
            let mut units = [0; 512];
            let len = system::explain(problem, &mut units);
            let explanation = String::from_utf16_lossy(&units[..len]);
            *message = text![explanation.trim_end(), " (os error ", problem as i64, ")"];
            OTHER
        }
    }
}

/// All bytes of a file.
fn read(path: &Text) -> Result<List, Problem> {
    let file = File::open(&name(path)?, Access::Read)?;
    // One more byte than there should be, to notice the end without asking for more memory.
    let mut cap = file.size() + 1;
    let mut items = ax_alloc(cap as i64);
    let mut len = 0;
    loop {
        // SAFETY: there is room from `len` to `cap`, and the list owns its memory.
        unsafe {
            if len == cap {
                items = grow(items, cap, cap * 2);
                cap *= 2;
            }
            match file.read(items.add(len), cap - len) {
                Ok(0) => break,
                Ok(count) => len += count,
                Err(problem) => {
                    ax_free(items, cap as i64);
                    return Err(problem);
                }
            }
        }
    }
    Ok(List { items, len: len as i64, cap: cap as i64 })
}

/// Reads a file into `text`, or an explanation when the result is `OTHER`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_read_file(path: &Text, text: &mut Text) -> i64 {
    /// Some Windows programs put this invisible mark in front of a text.
    const MARK: &[u8] = "\u{FEFF}".as_bytes();
    let mut list = match read(path) {
        Ok(list) => list,
        Err(problem) => return code(problem, text),
    };
    // SAFETY: the list has bytes and owns its memory.
    unsafe {
        let content = list.slice::<u8>();
        if core::str::from_utf8(content).is_err() {
            ax_free(list.items, list.cap);
            return NOT_TEXT;
        }
        let mut rest = content;
        while let Some(after) = rest.strip_prefix(MARK) {
            rest = after;
        }
        let (start, len) = (content.len() - rest.len(), rest.len());
        if start > 0 {
            core::ptr::copy(list.items.add(start), list.items, len);
            list.len = len as i64;
        }
    }
    *text = list;
    0
}

fn write(path: &Text, bytes: &[u8], access: Access, message: &mut Text) -> i64 {
    match name(path).and_then(|name| File::open(&name, access)).and_then(|file| file.write(bytes)) {
        Ok(()) => 0,
        Err(problem) => code(problem, message),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_write_file(path: &Text, text: &Text, append: bool, message: &mut Text) -> i64 {
    write(path, text.text().as_bytes(), if append { Access::Append } else { Access::Create }, message)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_file_exists(path: &Text) -> bool {
    name(path).is_ok_and(|name| system::exists(&name))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_load_bytes(path: &Text, bytes: &mut List, message: &mut Text) -> i64 {
    match read(path) {
        Ok(content) => {
            *bytes = content;
            0
        }
        Err(problem) => code(problem, message),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_save_bytes(path: &Text, bytes: &List, message: &mut Text) -> i64 {
    // SAFETY: the compiler passes a `List[u8]`.
    write(path, unsafe { bytes.slice::<u8>() }, Access::Create, message)
}
