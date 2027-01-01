//! Turns a checked program into native code: typed program → LLVM IR → machine code → `.exe`.
//!
//! - [`emit`] writes the whole program as LLVM IR, LLVM's own input language.
//! - [`compile`] lets LLVM check, optimise and translate it into an object file.
//! - [`link`] joins it with the runtime and C libraries.

mod builtins;
mod c_calls;
mod calls;
mod closures;
mod function;
mod generator;
mod glue;
mod layout;
mod link;
mod llvm;
mod maps;
mod matches;
mod numbers;
mod statements;
mod threads;
mod units;
mod values;

pub use generator::{Written, emit};
pub use link::{LinkInput, link};
pub use llvm::{compile, llvm_folder};
