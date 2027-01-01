//! Source files, positions in them, and compiler messages.
//!
//! Every message has the same parts: a code, the exact place, what is wrong and the exact fix.
//! `Diagnostic::new` asks for all of them, so a message without a fix can't be written.

mod diagnostic;
mod render;
mod source;

pub use diagnostic::{Diagnostic, Edit};
pub use render::{render_json, render_text};
pub use source::{FileId, SourceFile, SourceMap, Span};
