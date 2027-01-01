//! The native library linked into every Axiom program.
//!
//! The compiler calls these functions by name: a `builtin fn` of the standard library such as
//! `str.contains` is `ax_str_contains` here. Numbers and `bool` are passed by value, everything else
//! as a pointer. A function that returns a text or a list writes it to its first parameter.
//!
//! It doesn't use Rust's standard library, which would make every program more than 200 KB larger. `system.rs`
//! takes its place.

#![no_std]

extern crate alloc;

mod files;
mod hashes;
mod lists;
mod local;
mod memory;
mod panics;
mod pools;
mod program;
mod search;
mod show;
mod sorting;
mod system;
mod text;
mod threads;
mod values;
mod windowed;
