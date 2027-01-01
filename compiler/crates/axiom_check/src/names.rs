//! What the names in a program stand for, for editors: explanations, the way to declarations, and what fits at the
//! cursor. The checker notes it on the way, but only when somebody asks through [`crate::inspect`].

use crate::checker::{Checker, Definition, PRELUDE};
use crate::declarations::BUILTIN_TYPES;
use crate::library;
use crate::program::*;
use crate::statements::FunctionChecker;
use crate::types::{FunctionId, InterfaceId, Ty, TypeId};
use axiom_ast::{self as ast, ItemKind, Mode};
use axiom_diagnostics::{SourceFile, Span};
use std::collections::HashMap;

/// Stands in the text instead of the name at the cursor when the question is what fits there.
pub const CURSOR: &str = "axiom_cursor";

const STATEMENT_WORDS: [&str; 20] = [
    "and", "break", "continue", "else", "false", "fn", "for", "if", "in", "let", "match", "mut", "not", "or", "own", "return", "true", "unsafe", "var", "while",
];

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Meaning {
    Module(usize),
    Type(TypeId),
    /// `int`, `List`, ...
    Builtin(String),
    Interface(InterfaceId),
    Function(FunctionId),
    /// The method that every type has.
    Clone,
    Constant(usize),
    Field(TypeId, usize),
    Variant(TypeId, usize),
    /// A variable, parameter or type parameter, by the place of its declaration.
    Local(Span),
}

impl Meaning {
    pub fn of(definition: Definition) -> Meaning {
        match definition {
            Definition::Type(id) => Meaning::Type(id),
            Definition::Interface(id) => Meaning::Interface(id),
            Definition::Function(id) => Meaning::Function(id),
            Definition::Constant(index) => Meaning::Constant(index),
        }
    }
}

struct Local {
    kind: &'static str,
    name: String,
    text: String,
    ty: String,
    comment: &'static str,
}

#[derive(Default)]
pub struct Names {
    pub uses: Vec<(Span, Meaning)>,
    locals: HashMap<Span, Local>,
    /// What fits at the cursor: the text, and what it stands for if it isn't a keyword.
    fitting: Vec<(String, Option<Meaning>)>,
    /// Files of the standard library that are open in the editor, with their current text.
    library: Vec<(String, String)>,
}

/// Everything there is to say about one thing that has a name.
pub struct Declaration {
    pub name: String,
    /// `function`, `method`, `type`, ...
    pub kind: &'static str,
    /// As it is written in Axiom: `fn area(self) -> float`.
    pub text: String,
    /// The type of a variable.
    pub ty: String,
    /// The type it belongs to.
    pub owner: String,
    /// `std.json`; empty for the program's main file.
    pub module: String,
    pub library: bool,
    /// The comment above it.
    pub comment: String,
    /// Missing for what only the compiler knows.
    pub place: Option<Span>,
}

/// A declaration with what is inside it. `span` is all of it.
pub struct Part {
    pub declaration: usize,
    pub span: Span,
    pub parts: Vec<Part>,
}

#[derive(Default)]
pub struct Inspection {
    pub declarations: Vec<Declaration>,
    /// Every name in the program's own files and in the open one, in order, with the number of its declaration.
    pub names: Vec<(Span, usize)>,
    /// What the open file declares.
    pub outline: Vec<Part>,
    pub fitting: Vec<(String, Option<usize>)>,
}

impl Names {
    pub fn new(library: Vec<(String, String)>) -> Names {
        Names { library, ..Names::default() }
    }
}

/// Noting.
impl Checker<'_> {
    pub fn note(&mut self, span: Span, meaning: Meaning) {
        if let Some(names) = &mut self.names {
            names.uses.push((span, meaning));
        }
    }

    fn note_local(&mut self, span: Span, local: impl FnOnce(&Self) -> Local) {
        if self.names.is_none() {
            return;
        }
        let local = local(self);
        if let Some(names) = &mut self.names {
            names.locals.insert(span, local);
            names.uses.push((span, Meaning::Local(span)));
        }
    }

    pub fn note_parameter(&mut self, module: usize, name: &ast::Name, mode: Mode, ty: &Ty) {
        self.note_local(name.span, |c| {
            let (name, ty) = (name.text.clone(), c.written(module, ty));
            Local { kind: "parameter", text: format!("{}{name}: {ty}", mode_word(mode)), name, ty, comment: "" }
        });
    }

    /// `var` says whether it was declared with `var` or `let`, if with one of them.
    pub fn note_variable(&mut self, module: usize, name: &str, span: Span, ty: &Ty, kind: LocalKind, var: Option<bool>) {
        self.note_local(span, |c| {
            let (name, ty) = (name.to_string(), c.written(module, ty));
            let word = match var {
                Some(true) => "var ",
                Some(false) => "let ",
                None => "",
            };
            let comment = if kind == LocalKind::Borrowed { "Borrowed: the value belongs to something else." } else { "" };
            Local { kind: "variable", text: format!("{word}{name}: {ty}"), name, ty, comment }
        });
    }

    pub fn note_generic(&mut self, generic: &GenericDef) {
        self.note_local(generic.span, |c| Local { kind: "type parameter", name: generic.name.clone(), text: c.generic_text(generic), ty: String::new(), comment: "" });
    }

    /// In an interface its own name stands for the type that has it.
    pub fn meaning_of_generic(&self, generic: &GenericDef) -> Meaning {
        match self.program.interfaces.iter().position(|i| i.span == generic.span) {
            Some(i) => Meaning::Interface(InterfaceId(i as u32)),
            None => Meaning::Local(generic.span),
        }
    }

    /// The text of a library file: the one in the editor if it is open there.
    pub fn library_text(&self, path: &str, text: &str) -> String {
        let open = self.names.iter().flat_map(|n| &n.library).find(|(open, _)| open == path);
        open.map_or(text, |(_, current)| current).to_string()
    }
}

/// What fits at the cursor.
impl Checker<'_> {
    pub fn at_cursor(&self, name: &str) -> bool {
        self.names.is_some() && name == CURSOR
    }

    fn fits(&mut self, text: impl Into<String>, meaning: Option<Meaning>) {
        if let Some(names) = &mut self.names {
            names.fitting.push((text.into(), meaning));
        }
    }

    /// The names of `target` that `from` may use.
    pub fn fit_module(&mut self, from: usize, target: usize) {
        let all = from == target || self.modules[from].library && self.modules[target].library;
        let found: Vec<_> = self.modules[target].names.iter().filter(|(_, d)| all || d.1).map(|(n, d)| (n.clone(), Meaning::of(d.0))).collect();
        found.into_iter().for_each(|(name, meaning)| self.fits(name, Some(meaning)));
    }

    fn fit_used_modules(&mut self, module: usize) {
        let found: Vec<_> = self.modules[module].uses.iter().map(|(n, u)| (n.clone(), u.0)).collect();
        found.into_iter().for_each(|(name, target)| self.fits(name, Some(Meaning::Module(target))));
    }

    pub fn fit_interfaces(&mut self, module: usize) {
        for i in 0..self.program.interfaces.len() {
            let def = &self.program.interfaces[i];
            if def.module == module || def.module == PRELUDE && def.public {
                self.fits(def.name.clone(), Some(Meaning::Interface(InterfaceId(i as u32))));
            }
        }
    }

    pub fn fit_types(&mut self, module: usize, generics: &[GenericDef]) {
        for name in BUILTIN_TYPES {
            self.fits(name, Some(Meaning::Builtin(name.to_string())));
        }
        for generic in generics {
            self.fits(generic.name.clone(), Some(self.meaning_of_generic(generic)));
        }
        for i in 0..self.program.types.len() {
            let def = &self.program.types[i];
            if def.module == module || def.module == PRELUDE && def.public {
                self.fits(def.name.clone(), Some(Meaning::Type(TypeId(i as u32))));
            }
        }
        self.fit_used_modules(module);
        self.fits("fn", None);
    }

    /// Modules of the standard library after `use std.`
    pub fn fit_library(&mut self, name: &str) {
        match name.strip_suffix(CURSOR) {
            Some("") => self.fits("std", None),
            Some("std.") => library::public_modules().for_each(|m| self.fits(m, None)),
            _ => {}
        }
    }

    pub fn fit_variants(&mut self, id: TypeId, before: &str) {
        let Shape::Enum(variants) = &self.program.type_def(id).shape else { return };
        let names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
        for (i, name) in names.into_iter().enumerate() {
            self.fits(format!("{before}{name}"), Some(Meaning::Variant(id, i)));
        }
    }

    /// The fields that still have to be given when a struct is created.
    pub fn fit_fields(&mut self, id: TypeId, given: &[&str]) {
        let Shape::Struct(fields) = &self.program.type_def(id).shape else { return };
        let names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
        for (i, name) in names.into_iter().enumerate().filter(|(_, n)| !given.contains(&n.as_str())) {
            self.fits(format!("{name}: "), Some(Meaning::Field(id, i)));
        }
    }
}

impl FunctionChecker<'_, '_> {
    /// Notes the module in front of a path such as `shapes.LIMIT`.
    pub fn note_module_of(&mut self, path: &[ast::Name]) {
        if let [module, _] = path
            && let Some((target, _)) = self.c.modules[self.module].uses.get(&module.text).copied()
        {
            self.c.note(module.span, Meaning::Module(target));
        }
    }

    /// Everything a value or statement can start with.
    pub fn fit_scope(&mut self, want: Option<&Ty>) {
        if let Some(ty) = want {
            self.fit_variants_of(ty);
        }
        let locals: Vec<_> = self.scopes.iter().flatten().filter(|(n, _)| n != "_").map(|(n, id)| (n.clone(), self.locals[*id].span)).collect();
        locals.into_iter().for_each(|(name, span)| self.c.fits(name, Some(Meaning::Local(span))));
        for (i, name) in ["some", "none", "ok", "err"].into_iter().enumerate() {
            let id = self.c.prelude_type(if i < 2 { "Option" } else { "Result" });
            self.c.fits(name, Some(Meaning::Variant(id, i % 2)));
        }
        self.c.fit_module(self.module, self.module);
        if self.module != PRELUDE {
            self.c.fit_module(self.module, PRELUDE);
        }
        self.c.fit_used_modules(self.module);
        BUILTIN_TYPES.into_iter().for_each(|name| self.c.fits(name, Some(Meaning::Builtin(name.to_string()))));
        STATEMENT_WORDS.into_iter().for_each(|word| self.c.fits(word, None));
        if let Some(names) = &mut self.c.names {
            names.fitting.retain(|(_, meaning)| !matches!(meaning, Some(Meaning::Interface(_))));
        }
    }

    pub fn fit_patterns(&mut self, ty: &Ty) {
        self.fit_variants_of(ty);
        let words: &[&str] = if *ty == Ty::Bool { &["true", "false", "_"] } else { &["_"] };
        words.iter().for_each(|word| self.c.fits(*word, None));
    }

    /// The variants of an enum as they have to be written here.
    fn fit_variants_of(&mut self, ty: &Ty) {
        let Ty::Named(id, _) = ty else { return };
        let Shape::Enum(variants) = &self.c.program.type_def(*id).shape else { return };
        let paths: Vec<String> = variants.iter().filter_map(|v| self.variant_path(ty, &v.name)).map(|(_, path)| path).collect();
        for (i, path) in paths.into_iter().enumerate() {
            self.c.fits(path, Some(Meaning::Variant(*id, i)));
        }
    }

    /// What can stand after `value.`
    pub fn fit_members(&mut self, ty: &Ty) {
        if ty.has_error() {
            return;
        }
        if let Ty::Named(id, _) = ty
            && let def = self.c.program.type_def(*id)
            && let Shape::Struct(fields) = &def.shape
        {
            let fields: Vec<_> = fields.iter().enumerate().filter(|(_, f)| f.public || self.same_module(def.module)).map(|(i, f)| (i, f.name.clone())).collect();
            fields.into_iter().for_each(|(i, name)| self.c.fits(name, Some(Meaning::Field(*id, i))));
        }
        for (name, id) in self.c.methods_of(ty, &self.generics).0 {
            let f = self.c.program.function(id);
            if f.public || self.same_module(f.module) {
                self.c.fits(name, Some(Meaning::Function(id)));
            }
        }
        self.c.fits("clone", Some(Meaning::Clone));
    }
}

/// Turning everything that was noted into an answer.
impl Checker<'_> {
    /// `open` is the path of the file in the editor.
    pub fn inspection(&mut self, open: &str) -> Inspection {
        self.note_declarations();
        let Names { mut uses, locals, mut fitting, .. } = self.names.take().expect("names were noted");
        let mut writer = Writer { c: self, locals, numbers: HashMap::new(), declarations: Vec::new() };
        let shown = |c: &Checker, span: Span| {
            let module = c.modules.iter().find(|m| m.file == span.file);
            module.is_some_and(|m| !m.library) || c.sources.get(span.file).path == open
        };
        uses.retain(|(span, _)| shown(writer.c, *span));
        uses.sort_by_key(|(span, _)| *span);
        uses.dedup_by_key(|(span, _)| *span);
        let names = uses.into_iter().map(|(span, meaning)| (span, writer.number(meaning))).collect();
        let outline = writer.outline(open);
        fitting.sort_by(|a, b| a.0.cmp(&b.0));
        fitting.dedup_by(|a, b| a.0 == b.0);
        let fitting = fitting.into_iter().map(|(text, meaning)| (text, meaning.map(|m| writer.number(m)))).collect();
        Inspection { declarations: writer.declarations, names, outline, fitting }
    }

    /// A declaration is also a place where the name stands.
    fn note_declarations(&mut self) {
        let mut found = Vec::new();
        for (i, t) in self.program.types.iter().enumerate() {
            let id = TypeId(i as u32);
            found.push((t.span, Meaning::Type(id)));
            match &t.shape {
                Shape::Struct(fields) => found.extend(fields.iter().enumerate().map(|(i, f)| (f.span, Meaning::Field(id, i)))),
                Shape::Enum(variants) => found.extend(variants.iter().enumerate().map(|(i, v)| (v.span, Meaning::Variant(id, i)))),
            }
        }
        found.extend(self.program.interfaces.iter().enumerate().map(|(i, d)| (d.span, Meaning::Interface(InterfaceId(i as u32)))));
        found.extend(self.program.functions.iter().enumerate().map(|(i, f)| (f.span, Meaning::Function(FunctionId(i as u32)))));
        for module in &self.modules {
            found.extend(module.names.values().filter(|(d, ..)| matches!(d, Definition::Constant(_))).map(|(d, _, span)| (*span, Meaning::of(*d))));
            found.extend(module.tree.items.iter().filter_map(|item| match &item.kind {
                ItemKind::Builtin(b) => Some((b.name.span, Meaning::Builtin(b.name.text.clone()))),
                _ => None,
            }));
        }
        found.into_iter().for_each(|(span, meaning)| self.note(span, meaning));
    }

    fn generic_text(&self, generic: &GenericDef) -> String {
        let bounds: Vec<&str> = generic.bounds.iter().map(|b| self.program.interface(*b).name.as_str()).collect();
        if bounds.is_empty() { generic.name.clone() } else { format!("{}: {}", generic.name, bounds.join(" + ")) }
    }

    fn generics_text(&self, generics: &[GenericDef]) -> String {
        let list: Vec<String> = generics.iter().map(|g| self.generic_text(g)).collect();
        if list.is_empty() { String::new() } else { format!("[{}]", list.join(", ")) }
    }

    fn function_text(&self, f: &FunctionDef) -> String {
        let external = if matches!(f.kind, FunctionKind::C { .. } | FunctionKind::Callback) { "extern " } else { "" };
        let params: Vec<String> = f.params.iter().map(|p| format!("{}{}{}", mode_word(p.mode), p.name, if p.name == "self" { String::new() } else { format!(": {}", self.show(&p.ty)) })).collect();
        let result = if f.result == Ty::Unit { String::new() } else { format!(" -> {}", self.show(&f.result)) };
        let from = f.from.map(|i| format!(" from {}", f.params[i].name)).unwrap_or_default();
        format!("{external}fn {}{}({}){result}{from}", f.name.rsplit('.').next().unwrap_or(""), self.generics_text(&f.generics[f.type_generics..]), params.join(", "))
    }

    fn type_text(&self, t: &TypeDef) -> String {
        const SHOWN: usize = 16;
        let (word, mut lines) = match &t.shape {
            Shape::Struct(fields) => {
                let library = self.modules[t.module].library;
                ("struct", fields.iter().filter(|f| f.public || !library).map(|f| format!("    {}: {}", f.name, self.show(&f.ty))).collect::<Vec<_>>())
            }
            Shape::Enum(variants) => ("enum", variants.iter().map(|v| format!("    {}", self.variant_text(v))).collect()),
        };
        if lines.len() > SHOWN {
            lines.truncate(SHOWN - 1);
            lines.push("    ...".to_string());
        }
        let interfaces: Vec<&str> = t.interfaces.iter().map(|(i, _)| self.program.interface(*i).name.as_str()).collect();
        let interfaces = if interfaces.is_empty() { String::new() } else { format!(": {}", interfaces.join(", ")) };
        let head = format!("{}{word} {}{}{interfaces}", if t.external { "extern " } else { "" }, t.name, self.generics_text(&t.generics));
        if lines.is_empty() { head } else { format!("{head} {{\n{}\n}}", lines.join("\n")) }
    }

    fn variant_text(&self, v: &VariantDef) -> String {
        let fields: Vec<String> = v.fields.iter().map(|t| self.show(t)).collect();
        if fields.is_empty() { v.name.clone() } else { format!("{}({})", v.name, fields.join(", ")) }
    }

    fn constant_text(&self, index: usize) -> String {
        let constant = &self.constants[index];
        let value = constant.value.as_ref();
        let ty = value.map_or("?".to_string(), |v| self.show(&v.ty));
        let written = self.sources.text(constant.tree.span);
        let written = if written.contains('\n') || written.chars().count() > 60 { "..." } else { written };
        format!("const {}: {ty} = {written}", constant.name)
    }
}

struct Writer<'c, 'a> {
    c: &'c Checker<'a>,
    locals: HashMap<Span, Local>,
    numbers: HashMap<Meaning, usize>,
    declarations: Vec<Declaration>,
}

impl Writer<'_, '_> {
    fn number(&mut self, meaning: Meaning) -> usize {
        if let Some(number) = self.numbers.get(&meaning) {
            return *number;
        }
        let declaration = self.declaration(&meaning);
        self.declarations.push(declaration);
        self.numbers.insert(meaning, self.declarations.len() - 1);
        self.declarations.len() - 1
    }

    fn declaration(&self, meaning: &Meaning) -> Declaration {
        let program = &self.c.program;
        let make = |kind, name: &str, text: String, module: usize, place: Option<Span>| Declaration {
            name: name.to_string(),
            kind,
            text,
            ty: String::new(),
            owner: String::new(),
            module: self.c.modules[module].name.clone(),
            library: self.c.modules[module].library,
            comment: place.map_or(String::new(), |p| comment_above(self.c.sources.get(p.file), p)),
            place,
        };
        match meaning {
            Meaning::Module(number) => {
                let module = &self.c.modules[*number];
                let top = Span::new(module.file, 0, 0);
                let comment = comment_at_top(self.c.sources.get(module.file));
                Declaration { comment, ..make("module", &module.name, format!("use {}", module.name), *number, Some(top)) }
            }
            Meaning::Type(id) => {
                let t = program.type_def(*id);
                make("type", &t.name, self.c.type_text(t), t.module, Some(t.span))
            }
            Meaning::Builtin(name) => {
                let found = self.c.modules[PRELUDE].tree.items.iter().find_map(|item| match &item.kind {
                    ItemKind::Builtin(b) if b.name.text == *name => Some(b),
                    _ => None,
                });
                let text = match name.as_str() {
                    "List" | "Pool" | "Id" | "Ptr" | "Cell" => format!("{name}[T]"),
                    _ => name.clone(),
                };
                let declaration = make("type", name, text, PRELUDE, found.map(|b| b.name.span));
                match name.as_str() {
                    "Never" => Declaration { comment: "The result of something that never comes back.".to_string(), ..declaration },
                    "Id" => Declaration { comment: "The place of a value in a `Pool`. It stays valid until that value is removed.".to_string(), ..declaration },
                    _ => declaration,
                }
            }
            Meaning::Interface(id) => {
                let i = program.interface(*id);
                let methods: Vec<String> = i.methods.iter().map(|f| format!("    {}\n", self.c.function_text(program.function(*f)))).collect();
                let text = if methods.is_empty() { format!("interface {}", i.name) } else { format!("interface {} {{\n{}}}", i.name, methods.concat()) };
                make("interface", &i.name, text, i.module, Some(i.span))
            }
            Meaning::Function(id) => {
                let f = program.function(*id);
                let (owner, name) = f.name.rsplit_once('.').unwrap_or(("", &f.name));
                let kind = if owner.is_empty() { "function" } else { "method" };
                Declaration { owner: owner.to_string(), ..make(kind, name, self.c.function_text(f), f.module, Some(f.span)) }
            }
            Meaning::Clone => {
                let comment = "A copy of the whole value. Every type has it.".to_string();
                Declaration { comment, ..make("method", "clone", "fn clone(self)".to_string(), PRELUDE, None) }
            }
            Meaning::Constant(index) => {
                let constant = &self.c.constants[*index];
                let place = self.c.modules[constant.module].names.get(&constant.name).map(|n| n.2);
                make("constant", &constant.name, self.c.constant_text(*index), constant.module, place)
            }
            Meaning::Field(id, i) => {
                let t = program.type_def(*id);
                let Shape::Struct(fields) = &t.shape else { unreachable!("only structs have fields") };
                let text = format!("{}: {}", fields[*i].name, self.c.show(&fields[*i].ty));
                Declaration { owner: t.name.clone(), ..make("field", &fields[*i].name, text, t.module, Some(fields[*i].span)) }
            }
            Meaning::Variant(id, i) => {
                let t = program.type_def(*id);
                let Shape::Enum(variants) = &t.shape else { unreachable!("only enums have variants") };
                Declaration { owner: t.name.clone(), ..make("variant", &variants[*i].name, self.c.variant_text(&variants[*i]), t.module, Some(variants[*i].span)) }
            }
            Meaning::Local(span) => {
                let module = self.c.modules.iter().position(|m| m.file == span.file).unwrap_or(PRELUDE);
                match self.locals.get(span) {
                    Some(l) => Declaration { ty: l.ty.clone(), comment: l.comment.to_string(), ..make(l.kind, &l.name, l.text.clone(), module, Some(*span)) },
                    None => make("variable", self.c.sources.text(*span), self.c.sources.text(*span).to_string(), module, Some(*span)),
                }
            }
        }
    }

    /// What a file declares, in the order of the text.
    fn outline(&mut self, open: &str) -> Vec<Part> {
        let Some(module) = self.c.modules.iter().rev().find(|m| self.c.sources.get(m.file).path == open) else { return Vec::new() };
        // Names that are declared twice have no number, and no place in the outline.
        let known: HashMap<Span, Meaning> = self.numbers.keys().filter_map(|m| Some((self.declarations[self.numbers[m]].place?, m.clone()))).collect();
        let part = |name: &ast::Name, span: Span, parts: Vec<Part>| {
            let declaration = self.numbers[known.get(&name.span)?];
            Some(Part { declaration, span, parts })
        };
        let function = |f: &ast::Function| part(&f.name, f.body.as_ref().map_or(f.span, |b| f.span.to(b.span)), Vec::new());
        let methods = |list: &[ast::Method]| list.iter().filter_map(|m| function(&m.function)).collect::<Vec<_>>();
        let mut outline = Vec::new();
        for item in &module.tree.items {
            match &item.kind {
                ItemKind::Use(_) => {}
                ItemKind::Const(c) => outline.extend(part(&c.name, item.span, Vec::new())),
                ItemKind::Struct(s) => {
                    let mut parts: Vec<Part> = s.fields.iter().filter_map(|f| part(&f.name, f.name.span.to(f.ty.span), Vec::new())).collect();
                    parts.extend(methods(&s.methods));
                    outline.extend(part(&s.name, item.span, parts));
                }
                ItemKind::Enum(e) => {
                    let end = |v: &ast::Variant| v.fields.last().map_or(v.name.span, |t| v.name.span.to(t.span));
                    let mut parts: Vec<Part> = e.variants.iter().filter_map(|v| part(&v.name, end(v), Vec::new())).collect();
                    parts.extend(methods(&e.methods));
                    outline.extend(part(&e.name, item.span, parts));
                }
                ItemKind::Interface(i) => outline.extend(part(&i.name, item.span, i.methods.iter().filter_map(&function).collect())),
                ItemKind::Function(f) => outline.extend(part(&f.name, item.span, Vec::new())),
                ItemKind::Extern(block) => outline.extend(methods(&block.functions)),
                ItemKind::Builtin(b) => outline.extend(part(&b.name, item.span, methods(&b.methods))),
            }
        }
        outline
    }
}

/// The comment in the lines directly above a declaration.
fn comment_above(file: &SourceFile, place: Span) -> String {
    let (line, _) = file.position(place.start as usize);
    let above = (1..line).rev().map(|l| file.line(l).trim()).take_while(|l| l.starts_with("//"));
    let mut lines: Vec<&str> = above.collect();
    lines.reverse();
    without_slashes(&lines)
}

fn comment_at_top(file: &SourceFile) -> String {
    let lines: Vec<&str> = file.text.lines().map(str::trim).take_while(|l| l.starts_with("//")).collect();
    without_slashes(&lines)
}

fn without_slashes(lines: &[&str]) -> String {
    let plain = |line: &&str| line.trim_start_matches('/').strip_prefix(' ').unwrap_or(line.trim_start_matches('/')).to_string();
    lines.iter().map(plain).collect::<Vec<_>>().join("\n")
}
