//! Turns tokens into a syntax tree.
//!
//! After an error the parser skips to the next statement or item and goes on, so one run reports every independent mistake.

mod closures;
mod expressions;
mod habits;
mod items;
mod parser;
mod patterns;
mod statements;
mod types;

use axiom_ast::File;
use axiom_diagnostics::{Diagnostic, FileId, SourceMap};

/// Parses one file. `library` allows the `builtin` declarations of the standard library.
pub fn parse(sources: &SourceMap, file: FileId, library: bool) -> (File, Vec<Diagnostic>) {
    let (tokens, mut errors) = axiom_lexer::lex(sources, file);
    let mut parser = parser::Parser::new(sources, tokens, library);
    let tree = parser.file();
    errors.append(&mut parser.errors);
    errors.sort_by_key(|e| e.span.start);
    (tree, errors)
}
