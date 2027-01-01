//! Loads the files of a program, following `use`.

use crate::checker::{Checker, MAIN, Module};
use crate::names::Meaning;
use crate::{ModuleLoader, library, suggestions};
use axiom_ast::ItemKind;
use axiom_diagnostics::{Diagnostic, FileId, Span};
use std::collections::HashMap;

impl Checker<'_> {
    pub fn load_modules(&mut self, main: FileId, load: &mut ModuleLoader) {
        let text = self.library_text(library::PRELUDE_PATH, library::PRELUDE);
        let prelude = self.sources.add(library::PRELUDE_PATH, text);
        self.add_module("std.prelude".to_string(), prelude, true);
        self.add_module(String::new(), main, false);
        let mut known: HashMap<String, Option<usize>> = HashMap::new();
        let mut next = MAIN;
        while next < self.modules.len() {
            let uses: Vec<_> = self.modules[next]
                .tree
                .items
                .iter()
                .filter_map(|item| if let ItemKind::Use(u) = &item.kind { Some(u.clone()) } else { None })
                .collect();
            for used in uses {
                let name = used.path.iter().map(|n| n.text.as_str()).collect::<Vec<_>>().join(".");
                let target = match known.get(&name) {
                    Some(target) => *target,
                    None => {
                        let target = self.load_module(&name, used.span, self.modules[next].library, load);
                        known.insert(name.clone(), target);
                        target
                    }
                };
                let Some(target) = target else { continue };
                self.note(used.path[0].span.to(used.path.last().expect("a path has a name").span), Meaning::Module(target));
                if let Some(alias) = &used.alias {
                    self.note(alias.span, Meaning::Module(target));
                }
                let short = used.alias.as_ref().or(used.path.last()).expect("a path has a name").clone();
                let same_name = self.modules[next].uses.get(&short.text).copied();
                if let Some((other, _)) = same_name {
                    let wrong = if other == target { format!("`{name}` is already used above") } else { format!("another module is already called `{}` here", short.text) };
                    let error = if other == target {
                        Diagnostic::with_edit("duplicate-name", used.span, wrong, used.span, "")
                    } else {
                        Diagnostic::with_edit("duplicate-name", used.span, wrong, used.span.after(), format!(" as {}", name.replace('.', "_")))
                    };
                    self.error(error);
                    continue;
                }
                if let Some(alias) = &used.alias
                    && !self.modules[next].tree.items.iter().any(|item| {
                        matches!(&item.kind, ItemKind::Use(u) if u.span != used.span && u.path.last().map(|n| &n.text) == used.path.last().map(|n| &n.text))
                    })
                {
                    let last = used.path.last().expect("a path has a name").span;
                    let wrong = "`as` is only for two modules with the same name";
                    self.error(Diagnostic::with_edit("one-form", alias.span, wrong, last.after().to(alias.span), ""));
                }
                self.modules[next].uses.insert(short.text, (target, used.span));
            }
            next += 1;
        }
    }

    fn load_module(&mut self, name: &str, span: Span, library: bool, load: &mut ModuleLoader) -> Option<usize> {
        if self.at_cursor(name.rsplit('.').next().unwrap_or(name)) {
            self.fit_library(name);
            return None;
        }
        if let Some(part) = name.strip_prefix("std.") {
            // The parts of a package are its own business.
            let Some((path, text)) = library::module(part).filter(|_| library || crate::library::is_public(part)) else {
                let wrong = format!("the standard library has no module `{part}`");
                let error = match suggestions::closest(part, library::public_modules()) {
                    Some(found) => Diagnostic::with_edit("unknown-module", span, wrong, span, format!("use std.{found}")),
                    None => Diagnostic::new("unknown-module", span, wrong, format!("use one of these: {}", library::public_modules().map(|m| format!("std.{m}")).collect::<Vec<_>>().join(", "))),
                };
                self.error(error);
                return None;
            };
            let text = self.library_text(path, text);
            let file = self.sources.add(path, text);
            return Some(self.add_module(name.to_string(), file, true));
        }
        let Some((path, text)) = load(name) else {
            let wrong = format!("there is no file {}.ax", name.replace('.', "/"));
            let fix = match library::module(name).filter(|_| library::is_public(name)) {
                Some(_) => format!("write `use std.{name}` for the standard library's module"),
                None => "create the file; its path starts in the folder of the program's main file".to_string(),
            };
            self.error(Diagnostic::new("unknown-module", span, wrong, fix));
            return None;
        };
        let file = self.sources.add(path, text);
        Some(self.add_module(name.to_string(), file, false))
    }

    fn add_module(&mut self, name: String, file: FileId, library: bool) -> usize {
        let (tree, errors) = axiom_parser::parse(self.sources, file, library);
        self.syntax_errors.extend(errors.iter().map(|e| e.span));
        self.errors.extend(errors);
        self.modules.push(Module { name, library, file, tree, ..Module::default() });
        self.modules.len() - 1
    }
}
