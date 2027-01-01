//! The native library linked into every Axiom program.
//!
//! The compiler calls these functions by name: a `builtin fn` of the standard library such as
//! `str.contains` is `ax_str_contains` here. Numbers and `bool` are passed by value, everything else
//! as a pointer. A function that returns a text or a list writes it to its first parameter.

mod files;
mod hashes;
mod lists;
mod memory;
mod panics;
mod pools;
mod program;
mod show;
mod text;
mod values;

pub use files::*;
pub use hashes::*;
pub use lists::*;
pub use memory::*;
pub use panics::*;
pub use pools::*;
pub use program::*;
pub use show::*;
pub use text::*;
pub use values::{List, Text};
