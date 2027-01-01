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
pub mod names;
mod ownership;
mod places;
pub mod program;
mod statements;
mod suggestions;
pub mod types;

use axiom_diagnostics::{Diagnostic, FileId, SourceMap};
pub use library::{PRELUDE_PATH, module_at as library_module_at, source as library_source, way_to as way_to_library_module};
use names::Inspection;
use program::Program;

/// Finds the file of a module: `net.http` to its path for messages and its text.
pub type ModuleLoader<'a> = dyn FnMut(&str) -> Option<(String, String)> + 'a;

/// Checks a program that starts in `main`. The program is only complete when there are no messages.
pub fn check(sources: &mut SourceMap, main: FileId, load: &mut ModuleLoader) -> (Program, Vec<Diagnostic>) {
    let mut checker = checker::Checker::new(&mut *sources);
    checker.everything(main, load);
    finish(checker)
}

/// Checks a program for an editor, which also wants to know what every name stands for. `open` is the path of the file
/// it asks about. `library` has the paths and texts of library files that stand in for the built-in ones.
pub fn inspect(sources: &mut SourceMap, main: FileId, open: &str, library: Vec<(String, String)>, load: &mut ModuleLoader) -> (Inspection, Vec<Diagnostic>) {
    let mut checker = checker::Checker::new(&mut *sources);
    checker.names = Some(names::Names::new(library));
    checker.everything(main, load);
    let inspection = checker.inspection(open);
    (inspection, finish(checker).1)
}

fn finish(checker: checker::Checker) -> (Program, Vec<Diagnostic>) {
    let checker::Checker { sources, program, mut errors, unexplained, .. } = checker;
    if let Some(span) = unexplained.filter(|_| errors.is_empty()) {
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

impl checker::Checker<'_> {
    fn everything(&mut self, main: FileId, load: &mut ModuleLoader) {
        self.load_modules(main, load);
        self.program.modules = self.modules.iter().map(|m| program::ModuleInfo { name: m.name.clone(), library: m.library }).collect();
        self.declare();
        self.check_constants();
        self.check_functions();
    }
}
