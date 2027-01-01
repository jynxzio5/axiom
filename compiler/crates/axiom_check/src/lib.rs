//! Looks up names, checks types, ownership and borrows, and turns syntax trees into a [`Program`].

mod calls;
mod checker;
mod closures;
mod declarations;
mod expressions;
mod hints;
mod library;
mod matches;
mod modules;
mod ownership;
mod places;
pub mod program;
mod statements;
mod suggestions;
pub mod types;

use axiom_diagnostics::{Diagnostic, FileId, SourceMap};
use program::Program;

/// Finds the file of a module: `net.http` to its path for messages and its text.
pub type ModuleLoader<'a> = dyn FnMut(&str) -> Option<(String, String)> + 'a;

/// Checks a program that starts in `main`. The program is only complete when there are no messages.
pub fn check(sources: &mut SourceMap, main: FileId, load: &mut ModuleLoader) -> (Program, Vec<Diagnostic>) {
    let mut checker = checker::Checker::new(&mut *sources);
    checker.load_modules(main, load);
    checker.program.modules = checker.modules.iter().map(|m| program::ModuleInfo { name: m.name.clone(), library: m.library }).collect();
    checker.declare();
    checker.check_constants();
    checker.check_functions();
    let program = checker.program;
    let mut errors = checker.errors;
    if let Some(span) = checker.unexplained.filter(|_| errors.is_empty()) {
        errors.push(Diagnostic::new("internal", span, "the compiler can't make sense of this", "write it in a simpler way, in several steps with `let`"));
    }
    ownership::check(&program, sources, &mut errors);
    errors.sort_by_key(|e| (e.span.file, e.span.start, e.span.end));
    errors.dedup_by(|a, b| a.code == b.code && a.span == b.span);
    // One change that solves several mistakes is reported once, at the first of them.
    let mut changes = Vec::new();
    errors.retain(|e| {
        let new = e.edits.is_empty() || !changes.contains(&e.edits);
        changes.push(e.edits.clone());
        new
    });
    (program, errors)
}
