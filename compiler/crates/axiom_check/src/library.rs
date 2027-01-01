//! The standard library's source text, built into the compiler.

pub const PRELUDE: &str = include_str!("../../../../std/prelude.ax");

/// The module behind `use std.<name>`.
pub fn module(name: &str) -> Option<&'static str> {
    Some(match name {
        "env" => include_str!("../../../../std/env.ax"),
        "fs" => include_str!("../../../../std/fs.ax"),
        "io" => include_str!("../../../../std/io.ax"),
        _ => return None,
    })
}

pub const MODULES: [&str; 3] = ["env", "fs", "io"];
