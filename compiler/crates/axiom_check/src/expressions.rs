//! Checks expressions and finds their types.

use crate::checker::{Checker, Constant, Definition};
use crate::declarations::{BUILTIN_TYPES, builtin_type};
use crate::names::Meaning;
use crate::program::*;
use crate::statements::FunctionChecker;
use crate::suggestions;
use crate::types::{FunctionId, FunctionType, IntType, Ty, TypeId};
use axiom_ast::{self as ast, BinaryOp, ExprKind, Mode, TextPiece, TypeKind, UnaryOp};
use axiom_diagnostics::{Diagnostic, Span};
use std::rc::Rc;

/// Whether a value of type `got` can stand where `want` is needed. Never converts anything.
pub fn fits(want: &Ty, got: &Ty) -> bool {
    want == got || *got == Ty::Never || want.has_error() || got.has_error()
}

/// The same type, or the same one with parts that aren't known yet.
fn same_kind(a: &Ty, b: &Ty) -> bool {
    a == b || matches!((a, b), (Ty::Named(a, _), Ty::Named(b, _)) if a == b)
}

/// The parts of `a + b + c`.
fn chain<'t>(tree: &'t ast::Expr, parts: &mut Vec<&'t ast::Expr>) {
    match &tree.kind {
        ExprKind::Binary(BinaryOp::Add, a, b) => {
            chain(a, parts);
            chain(b, parts);
        }
        _ => parts.push(tree),
    }
}

fn is_literal(tree: &ast::Expr) -> bool {
    match &tree.kind {
        ExprKind::Int(_) | ExprKind::Float(_) => true,
        ExprKind::Unary(UnaryOp::Negate, of) => is_literal(of),
        _ => false,
    }
}

impl Checker<'_> {
    pub fn check_constants(&mut self) {
        for i in 0..self.constants.len() {
            self.constant(i);
        }
    }

    /// The value of a constant, checked on first use.
    pub fn constant(&mut self, index: usize) -> Value {
        let Constant { module, tree, value, running, name } = &self.constants[index];
        if let Some(value) = value {
            return value.clone();
        }
        let (module, tree, running, name) = (*module, tree.clone(), *running, name.clone());
        let mut failed = Value { kind: ValueKind::Error, ty: Ty::Error, span: tree.span, owned: true };
        if running {
            let wrong = format!("the value of `{name}` depends on itself");
            self.error(Diagnostic::new("constant", tree.span, wrong, "give it a value that doesn't use it"));
            return failed;
        }
        self.constants[index].running = true;
        let mut checker = FunctionChecker {
            c: self,
            module,
            generics: Vec::new(),
            result: Ty::Unit,
            result_span: tree.span,
            from: None,
            parameters: 0,
            locals: Vec::new(),
            scopes: vec![Vec::new()],
            loops: 0,
            marked: Vec::new(),
            mark_used: false,
            declaring: None,
            closure: None,
            outside: 0..0,
            used: std::collections::BTreeMap::new(),
            to_threads: false,
            on_thread: false,
        };
        let value = checker.value(&tree, None);
        fn fixed(value: &Value) -> bool {
            match &value.kind {
                ValueKind::Int(_) | ValueKind::Float(_) | ValueKind::Bool(_) | ValueKind::Text(_) | ValueKind::Error => true,
                ValueKind::Not(of) | ValueKind::Negate(of) | ValueKind::Convert(of) => fixed(of),
                ValueKind::Binary(_, a, b) => fixed(a) && fixed(b),
                _ => false,
            }
        }
        if fixed(&value) {
            failed = value;
        } else {
            let wrong = "a constant's value must be known before the program runs";
            self.error(Diagnostic::new("constant", tree.span, wrong, "use numbers, texts without `{ }`, `true`, `false`, other constants and operators; for everything else write a function"));
        }
        self.constants[index].value = Some(failed.clone());
        self.constants[index].running = false;
        failed
    }
}

impl FunctionChecker<'_, '_> {
    pub fn new_value(&self, kind: ValueKind, ty: Ty, span: Span) -> Value {
        Value { kind, ty, span, owned: true }
    }

    pub fn failed(&mut self, span: Span) -> Value {
        if self.c.errors.is_empty() {
            self.c.unexplained.get_or_insert(span);
        }
        self.new_value(ValueKind::Error, Ty::Error, span)
    }

    /// Checks an expression that must have the type `want`.
    pub fn expect(&mut self, tree: &ast::Expr, want: &Ty) -> Value {
        let value = self.value(tree, Some(want));
        if !fits(want, &value.ty) {
            self.mismatch(&value, want);
            return self.failed(tree.span);
        }
        value
    }

    /// The text of a value for a `{ }`, or its content when it is a literal text.
    pub fn text_of(&self, values: &[&Value]) -> String {
        let parts: Vec<String> = values
            .iter()
            .map(|v| {
                let text = self.c.sources.text(v.span);
                match v.kind {
                    ValueKind::Text(_) | ValueKind::Join(_) if text.starts_with('"') => text[1..text.len() - 1].to_string(),
                    _ => format!("{{{text}}}"),
                }
            })
            .collect();
        format!("\"{}\"", parts.concat())
    }

    /// Reports a value of the wrong type with the most exact fix there is.
    pub fn mismatch(&mut self, value: &Value, want: &Ty) {
        let wanted = self.show(want);
        let text = self.c.sources.text(value.span).to_string();
        let wrong = format!("expected {}, found {}", self.a(want), self.a(&value.ty));
        if let Ty::Named(id, args) = &value.ty
            && *id == self.c.prelude_type("MapEntry")
            && let Some(i) = args.iter().position(|a| fits(want, a))
        {
            let part = if i == 0 { ".key" } else { ".value" };
            self.error(Diagnostic::with_edit("type-mismatch", value.span, wrong, value.span.after(), part));
            return;
        }
        if let (Some(wanted), Some(found)) = (self.c.arguments_of(want, "Result"), self.c.arguments_of(&value.ty, "Result"))
            && fits(&wanted[0], &found[0])
            && let Some(conversion) = self.conversion(&found[1], &wanted[1])
        {
            let error = Diagnostic::with_edit("type-mismatch", value.span, wrong, value.span.after(), conversion);
            self.error(self.with_use(error, &found[1]));
            return;
        }
        let result_error = self.c.arguments_of(&value.ty, "Result").map(|a| a[1].clone());
        let inner = self.c.arguments_of(&value.ty, "Option").or(self.c.arguments_of(&value.ty, "Result")).map(|a| a[0].clone());
        let edit = match want {
            Ty::F64 | Ty::F32 if matches!(value.kind, ValueKind::Int(_)) => Some(format!("{text}.0")),
            _ if want.is_number() && value.ty.is_number() => Some(format!("{wanted}({text})")),
            Ty::Str if value.ty == Ty::List(Rc::new(Ty::Int(IntType::U8))) => None,
            Ty::List(of) if value.ty == Ty::Str && **of == Ty::Int(IntType::U8) => Some(format!("{text}.bytes()")),
            Ty::Str if self.c.satisfies(&value.ty, self.c.prelude_interface("Show"), &self.generics) => Some(self.text_of(&[value])),
            Ty::Bool if value.ty.is_int() => Some(format!("{text} != 0")),
            Ty::List(of) if same_kind(of, &value.ty) => Some(format!("[{text}]")),
            _ if let Some(wrapper) = self.wrapper(want, &value.ty) => Some(format!("{wrapper}({text})")),
            _ if self.c.arguments_of(want, "Option").is_some_and(|a| fits(&a[0], &value.ty)) => Some(format!("some({text})")),
            _ if self.c.arguments_of(want, "Result").is_some_and(|a| fits(&a[0], &value.ty)) => Some(format!("ok({text})")),
            _ if self.c.arguments_of(want, "Result").is_some_and(|a| fits(&a[1], &value.ty)) => Some(format!("err({text})")),
            _ => None,
        };
        let error = match edit {
            Some(edit) => Diagnostic::with_edit("type-mismatch", value.span, wrong, value.span, edit),
            None if *want == Ty::Str && matches!(value.ty, Ty::List(_)) => {
                Diagnostic::new("type-mismatch", value.span, wrong, format!("read the bytes as text with `unicode.repair({text})` from `std.unicode`"))
            }
            None if inner.is_some_and(|i| fits(want, &i)) => {
                let same_error = result_error.as_ref().is_some_and(|e| self.c.arguments_of(&self.result, "Result").is_some_and(|a| a[1] == *e));
                if same_error || result_error.is_none() && self.c.arguments_of(&self.result, "Option").is_some() {
                    Diagnostic::with_edit("type-mismatch", value.span, wrong, value.span.after(), "?")
                } else {
                    Diagnostic::new("type-mismatch", value.span, wrong, "take the value out with `match`, or give a fallback with `.unwrap_or(...)`")
                }
            }
            None if (*want == Ty::INT || *want == Ty::F64) && value.ty == Ty::Str && !matches!(value.kind, ValueKind::Text(_)) => {
                let method = if want.is_float() { "parse_float" } else { "parse_int" };
                Diagnostic::new("type-mismatch", value.span, wrong, format!("write `{text}.{method}()`, which gives a `Result` because the text may not be a number"))
            }
            None => {
                let fix = match (self.fitting_signature(value, want), self.first_variant(want)) {
                    (Some(signature), _) => format!("declare it as `{signature}`"),
                    (None, Some(variant)) if matches!(value.ty, Ty::Function(_)) => format!("write the value itself here instead of a function, such as `{variant}`"),
                    _ => format!("use a value of type `{wanted}` here"),
                };
                Diagnostic::new("type-mismatch", value.span, wrong, fix)
            }
        };
        self.error(error);
    }

    /// Checks an expression. `want` is the type that is needed, when it is known; the caller compares it.
    pub fn value(&mut self, tree: &ast::Expr, want: Option<&Ty>) -> Value {
        let span = tree.span;
        match &tree.kind {
            ExprKind::Int(value) => self.int_literal(*value as i128, want, span),
            ExprKind::Float(value) => {
                let ty = if want == Some(&Ty::F32) { Ty::F32 } else { Ty::F64 };
                self.new_value(ValueKind::Float(*value), ty, span)
            }
            ExprKind::Bool(value) => self.new_value(ValueKind::Bool(*value), Ty::Bool, span),
            ExprKind::Text(pieces) => self.text_literal(pieces, span),
            ExprKind::Name(name) => self.name(name, want, span),
            ExprKind::Member(of, name) => self.member(of, name, want, span),
            ExprKind::Index(of, args) => self.index(of, args, span),
            ExprKind::Range(..) => {
                let wrong = "a range is not a value";
                self.error(Diagnostic::new("type-mismatch", span, wrong, "use it in `for i in 0..n` or as `xs[0..n]`"));
                self.failed(span)
            }
            ExprKind::Call(callee, args) => self.call(callee, args, want, span),
            ExprKind::Try(of) => self.try_value(of, span),
            ExprKind::Unsafe(of) => {
                let before = (std::mem::replace(&mut self.marked, crate::calls::chain(of)), std::mem::take(&mut self.mark_used));
                let value = self.value(of, want);
                if !self.mark_used && !value.ty.has_error() {
                    self.needless_unsafe(span, of.span);
                }
                (self.marked, self.mark_used) = before;
                value
            }
            ExprKind::List(items) => self.list_literal(items, want, span),
            ExprKind::Unary(UnaryOp::Not, of) => {
                let value = self.expect(of, &Ty::Bool);
                self.new_value(ValueKind::Not(Box::new(value)), Ty::Bool, span)
            }
            ExprKind::Unary(UnaryOp::Negate, of) => {
                if let ExprKind::Int(value) = of.kind {
                    return self.int_literal(-(value as i128), want, span);
                }
                let value = self.value(of, want);
                let unsigned = matches!(value.ty, Ty::Int(int) if !int.signed());
                if (!value.ty.is_number() || unsigned) && !value.ty.has_error() {
                    let wrong = format!("{} can't be negative", self.a(&value.ty));
                    let fix = if unsigned { "convert it first: `-int(...)`" } else { "use a number here" };
                    self.error(Diagnostic::new("type-mismatch", span, wrong, fix));
                    return self.failed(span);
                }
                let ty = value.ty.clone();
                self.new_value(ValueKind::Negate(Box::new(value)), ty, span)
            }
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, want, span),
            ExprKind::Match(tree) => self.match_value(tree, want, span, true).0,
            ExprKind::Closure(tree) => self.closure(tree, want, span),
            ExprKind::Type(_) => {
                self.error(Diagnostic::new("type-mismatch", span, "a type is not a value", "write a value here"));
                self.failed(span)
            }
        }
    }

    fn needless_unsafe(&mut self, span: Span, inner: Span) {
        let word = span.to(inner.before());
        let word = Span { end: inner.start, ..word };
        self.error(Diagnostic::with_edit("unsafe", span, "`unsafe` is only for calls to C and for reading or writing through a `Ptr`", word, ""));
    }

    fn int_literal(&mut self, value: i128, want: Option<&Ty>, span: Span) -> Value {
        let int = match want {
            Some(Ty::Int(int)) => *int,
            _ => IntType::I64,
        };
        if value < int.lowest() || value > int.highest() {
            let wrong = format!("{value} doesn't fit into `{}`, which goes from {} to {}", int.name(), int.lowest(), int.highest());
            self.error(Diagnostic::new("number", span, wrong, "use a smaller number or a larger type"));
        }
        self.new_value(ValueKind::Int(value), Ty::Int(int), span)
    }

    fn text_literal(&mut self, pieces: &[TextPiece], span: Span) -> Value {
        match pieces {
            [] => return self.new_value(ValueKind::Text(String::new()), Ty::Str, span),
            [TextPiece::Text(text)] => return self.new_value(ValueKind::Text(text.clone()), Ty::Str, span),
            _ => {}
        }
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                TextPiece::Text(text) => parts.push(self.new_value(ValueKind::Text(text.clone()), Ty::Str, span)),
                TextPiece::Value(tree) => {
                    let value = self.value(tree, None);
                    let show = self.c.prelude_interface("Show");
                    if !self.c.satisfies(&value.ty, show, &self.generics) {
                        let wrong = format!("{} can't stand in a text, it doesn't support `Show`", self.a(&value.ty));
                        let fix = self.c.how_to_support(&value.ty, "Show");
                        self.error(Diagnostic::new("interface", value.span, wrong, fix));
                    }
                    parts.push(value);
                }
            }
        }
        self.new_value(ValueKind::Join(parts), Ty::Str, span)
    }

    fn name(&mut self, name: &str, want: Option<&Ty>, span: Span) -> Value {
        if let Some(id) = self.find(name) {
            return self.local(id, span);
        }
        if self.c.at_cursor(name) {
            self.fit_scope(want);
            return self.failed(span);
        }
        match self.c.lookup(self.module, name) {
            Some(definition) => {
                self.c.note(span, Meaning::of(definition));
                self.definition(definition, name, want, span)
            }
            None => {
                let prelude = ["some", "none", "ok", "err"].iter().position(|n| *n == name);
                if let Some(i) = prelude {
                    let id = self.c.prelude_type(if i < 2 { "Option" } else { "Result" });
                    self.c.note(span, Meaning::Variant(id, i % 2));
                    return self.variant(id, None, i % 2, None, want, span);
                }
                if !self.reports_short_variant(name, want, span) {
                    self.unknown(name, span);
                }
                self.failed(span)
            }
        }
    }

    /// Reports an unknown name that is a variant of the type that is wanted here.
    pub fn reports_short_variant(&mut self, name: &str, want: Option<&Ty>, span: Span) -> bool {
        let Some((_, path)) = want.and_then(|ty| self.variant_path(ty, name)) else { return false };
        let wrong = format!("there is no `{name}` here; the variant is written `{path}`");
        self.error(Diagnostic::with_edit("unknown-name", span, wrong, span, path));
        true
    }

    /// A type as the program has to write it here, such as `net.Error`.
    pub fn show(&self, ty: &Ty) -> String {
        self.c.written(self.module, ty)
    }

    /// The same with its article, for messages: "an `int`".
    pub fn a(&self, ty: &Ty) -> String {
        crate::program::with_article(&self.show(ty))
    }

    /// The variant of an enum that holds just a value of this type: `json.Value.Text` for a `str`.
    fn wrapper(&self, want: &Ty, inner: &Ty) -> Option<String> {
        let Ty::Named(id, args) = want else { return None };
        let Shape::Enum(variants) = &self.c.program.type_def(*id).shape else { return None };
        let mut fitting = variants.iter().filter(|v| v.fields.len() == 1 && v.fields[0].substitute(args) == *inner);
        let only = fitting.next().filter(|_| fitting.next().is_none())?;
        self.variant_path(want, &only.name).map(|(_, path)| path)
    }

    /// What turns one error into another, when that is clear: `.map_err(...)`.
    fn conversion(&self, from: &Ty, to: &Ty) -> Option<String> {
        if let Some(wrapper) = self.wrapper(to, from) {
            return Some(format!(".map_err({wrapper})"));
        }
        let shows = *to == Ty::Str && self.c.satisfies(from, self.c.prelude_interface("Show"), &self.generics);
        let name = ["e", "error", "e2"].into_iter().find(|n| self.find(n).is_none())?;
        shows.then(|| format!(".map_err(fn(own {name}: {}) -> str {{ return \"{{{name}}}\" }})", self.show(from)))
    }

    /// Adds the line with `use` that a fix needs when it names this type.
    fn with_use(&self, error: Diagnostic, ty: &Ty) -> Diagnostic {
        let Some(module) = self.c.unused_module(self.module, ty) else { return error };
        let top = Span { start: 0, end: 0, ..error.span };
        let line = format!("use std.{module}\n");
        error.edit(top, line)
    }

    fn first_variant(&self, ty: &Ty) -> Option<String> {
        let Ty::Named(id, _) = ty else { return None };
        let Shape::Enum(variants) = &self.c.program.type_def(*id).shape else { return None };
        let name = variants.first()?.name.clone();
        self.variant_path(ty, &name).map(|(_, path)| path)
    }

    /// How a function has to be declared so that it fits where it is passed to.
    fn fitting_signature(&self, value: &Value, want: &Ty) -> Option<String> {
        let (ValueKind::Function(id, _), Ty::Function(wanted)) = (&value.kind, want) else { return None };
        let f = self.c.program.function(*id);
        if f.module != self.module || wanted.external || wanted.params.iter().any(|(_, ty)| ty.has_error()) {
            return None;
        }
        let name = |i: usize, ty: &Ty| match (f.params.get(i), ty) {
            (Some(param), _) => param.name.clone(),
            (None, Ty::Named(id, _)) => self.c.program.type_def(*id).name.to_lowercase(),
            _ => format!("value{}", i + 1),
        };
        let params: Vec<String> = wanted.params.iter().enumerate().map(|(i, (mode, ty))| format!("{}{}: {}", mode_word(*mode), name(i, ty), self.c.written(self.module, ty))).collect();
        let result = if wanted.result == Ty::Unit { String::new() } else { format!(" -> {}", self.c.written(self.module, &wanted.result)) };
        Some(format!("fn {}({}){result}", f.name, params.join(", ")))
    }

    fn definition(&mut self, definition: Definition, name: &str, want: Option<&Ty>, span: Span) -> Value {
        match definition {
            Definition::Constant(index) => Value { span, ..self.c.constant(index) },
            Definition::Function(id) => self.function_value(id, want, span),
            Definition::Type(_) | Definition::Interface(_) => {
                let wrong = format!("`{name}` is a type, not a value");
                self.error(Diagnostic::new("type-mismatch", span, wrong, format!("create a value of it, such as `{name}(...)`")));
                self.failed(span)
            }
        }
    }

    /// Reports a name that means nothing here.
    pub fn unknown(&mut self, name: &str, span: Span) {
        let mut names: Vec<String> = self.scopes.iter().flatten().map(|(n, _)| n.clone()).collect();
        names.extend(self.c.modules[self.module].names.keys().cloned());
        names.extend(self.c.modules[0].names.iter().filter(|(_, d)| d.1).map(|(n, _)| n.clone()));
        names.extend(["some", "none", "ok", "err", "true", "false"].map(str::to_string));
        names.extend(BUILTIN_TYPES.map(str::to_string));
        names.sort();
        let wrong = format!("there is no `{name}` here");
        let error = match name {
            "assert" => Diagnostic::new("unknown-name", span, wrong, "write `if not (condition) { panic(\"what is wrong\") }`"),
            "len" => Diagnostic::new("unknown-name", span, wrong, "the length is a method: write `xs.len()`"),
            "HashSet" | "Set" | "set" => Diagnostic::new("unknown-name", span, wrong, "use a `Map[T, bool]` and ask it with `contains(key)`"),
            "range" => Diagnostic::new("unknown-name", span, wrong, "a range is written `0..n`"),
            "input" | "readline" => Diagnostic::new("unknown-name", span, wrong, "write `use std.io` at the top of the file and call `io.read_line()`"),
            _ if self.closure.is_some() && self.declaring.as_deref() == Some(name) => {
                Diagnostic::new("unknown-name", span, "a closure can't use itself, it is only finished after its `}`", format!("declare `fn {name}(...)` outside of this function, with what it needs as parameters"))
            }
            "self" => Diagnostic::new("unknown-name", span, wrong, "only functions inside a type with `self` as their first parameter have it"),
            _ if crate::library::public_modules().any(|m| m == name) => {
                let top = Span { start: 0, end: 0, ..span };
                Diagnostic::with_edit("unknown-name", span, wrong, top, format!("use std.{name}\n"))
            }
            _ => match suggestions::closest(name, names.iter().map(String::as_str)) {
                Some(found) => Diagnostic::with_edit("unknown-name", span, wrong, span, found),
                None => Diagnostic::new("unknown-name", span, wrong, format!("declare it first, such as with `let {name} = ...`, or correct the name")),
            },
        };
        self.c.unknown_name(error);
    }

    /// The type of a function when it is used as a value.
    fn function_value(&mut self, id: FunctionId, want: Option<&Ty>, span: Span) -> Value {
        let f = self.c.program.function(id);
        let external = matches!(f.kind, FunctionKind::C { .. } | FunctionKind::Callback);
        let wanted = |i: usize, own: Mode, ty: &Ty| match want {
            Some(Ty::Function(f)) => f.params.get(i).map(|p| p.0).filter(|mode| self.same_mode(*mode, own, ty)).unwrap_or(own),
            _ => own,
        };
        let params: Vec<(Mode, Ty)> = f.params.iter().enumerate().map(|(i, p)| (wanted(i, p.mode, &p.ty), p.ty.clone())).collect();
        let ty = Ty::Function(Rc::new(FunctionType { external, params, result: f.result.clone() }));
        let (count, name, from) = (f.generics.len(), f.name.clone(), f.from);
        if from.is_some() {
            let wrong = format!("`{name}` returns a borrow, so it can only be called directly");
            self.error(Diagnostic::new("borrow", span, wrong, "write a small function that returns a `.clone()` and pass that one"));
            return self.failed(span);
        }
        let mut slots = vec![None; count];
        if let Some(want) = want {
            unify(&ty, &mut slots, want);
        }
        let Some(args) = slots.into_iter().collect::<Option<Vec<Ty>>>() else {
            let wrong = format!("it isn't clear for which types `{name}` is meant here");
            self.error(Diagnostic::new("type-mismatch", span, wrong, "write a function without type parameters that calls it, and pass that one"));
            return self.failed(span);
        };
        let ty = ty.substitute(&args);
        self.new_value(ValueKind::Function(id, args), ty, span)
    }

    /// Whether an expression names a type, as in `List[int]` or `shapes.Circle`.
    fn names_type(&self, tree: &ast::Expr) -> bool {
        match &tree.kind {
            ExprKind::Name(name) => {
                self.find(name).is_none()
                    && (BUILTIN_TYPES.contains(&name.as_str())
                        || builtin_type(name).is_some()
                        || self.generics.iter().any(|g| g.name == *name)
                        || matches!(self.c.lookup(self.module, name), Some(Definition::Type(_))))
            }
            ExprKind::Member(of, name) => match &of.kind {
                ExprKind::Name(module) if self.find(module).is_none() => self.c.modules[self.module]
                    .uses
                    .get(module)
                    .is_some_and(|(target, _)| matches!(self.c.modules[*target].names.get(&name.text), Some((Definition::Type(_), ..)))),
                _ => false,
            },
            ExprKind::Index(of, _) => self.names_type(of),
            ExprKind::Type(_) => true,
            _ => false,
        }
    }

    /// Reads an expression as a type.
    fn as_type(tree: &ast::Expr) -> Option<ast::Type> {
        let kind = match &tree.kind {
            ExprKind::Name(name) => TypeKind::Named { path: vec![ast::Name { text: name.clone(), span: tree.span }], args: Vec::new() },
            ExprKind::Member(of, name) => match Self::as_type(of)?.kind {
                TypeKind::Named { mut path, args } if args.is_empty() => {
                    path.push(name.clone());
                    TypeKind::Named { path, args }
                }
                _ => return None,
            },
            ExprKind::Index(of, items) => match Self::as_type(of)?.kind {
                TypeKind::Named { path, args } if args.is_empty() => TypeKind::Named { path, args: items.iter().map(Self::as_type).collect::<Option<_>>()? },
                _ => return None,
            },
            ExprKind::Type(ty) => return Some(ty.clone()),
            _ => return None,
        };
        Some(ast::Type { kind, span: tree.span })
    }

    /// The struct or enum an expression names, with its type arguments when they are written.
    fn user_type(&mut self, tree: &ast::Expr) -> Option<(TypeId, Option<Vec<Ty>>)> {
        if let ExprKind::Index(..) = &tree.kind {
            let ty = Self::as_type(tree)?;
            return match self.c.resolve(self.module, &self.generics.clone(), &ty) {
                Ty::Named(id, args) => Some((id, Some(args.to_vec()))),
                _ => None,
            };
        }
        let definition = match &tree.kind {
            ExprKind::Name(name) => self.c.lookup(self.module, name).inspect(|found| self.c.note(tree.span, Meaning::of(*found))),
            ExprKind::Member(of, name) => match &of.kind {
                ExprKind::Name(module) => {
                    let target = self.c.modules[self.module].uses.get(module)?.0;
                    self.c.note(of.span, Meaning::Module(target));
                    self.c.lookup_in(self.module, target, name)
                }
                _ => None,
            },
            _ => None,
        };
        match definition {
            Some(Definition::Type(id)) => Some((id, None)),
            _ => None,
        }
    }

    fn member(&mut self, of: &ast::Expr, name: &ast::Name, want: Option<&Ty>, span: Span) -> Value {
        if let ExprKind::Name(module) = &of.kind
            && self.find(module).is_none()
            && let Some((target, _)) = self.c.modules[self.module].uses.get(module).copied()
        {
            self.c.note(of.span, Meaning::Module(target));
            return match self.c.lookup_in(self.module, target, name) {
                Some(definition) => self.definition(definition, &name.text, want, span),
                None => self.failed(span),
            };
        }
        if self.names_type(of) {
            return self.variant_member(of, name, None, want, span);
        }
        if self.reports_hidden_module(of, name) {
            return self.failed(span);
        }
        let value = self.value(of, None);
        self.field(value, name, span)
    }

    /// A variable with the name of a module hides it. Reports that when only the module has what is asked for.
    pub fn reports_hidden_module(&mut self, of: &ast::Expr, name: &ast::Name) -> bool {
        let ExprKind::Name(variable) = &of.kind else { return false };
        let Some(id) = self.find(variable) else { return false };
        let Some((target, _)) = self.c.modules[self.module].uses.get(variable) else { return false };
        if !self.c.modules[*target].names.contains_key(&name.text) {
            return false;
        }
        let ty = self.locals[id].ty.clone();
        let has_field = matches!(&ty, Ty::Named(id, _) if matches!(&self.c.program.type_def(*id).shape, Shape::Struct(fields) if fields.iter().any(|f| f.name == name.text)));
        if has_field || ty.has_error() || self.c.methods_of(&ty, &self.generics).0.iter().any(|(n, _)| *n == name.text) {
            return false;
        }
        let wrong = format!("`{variable}` is a variable here and hides the module with the same name");
        let fix = format!("rename the variable declared at {}", self.c.sources.start_of(self.locals[id].span));
        self.error(Diagnostic::new("duplicate-name", of.span, wrong, fix));
        true
    }

    /// `Enum.Variant`, with the arguments of a call when there is one.
    pub fn variant_member(&mut self, of: &ast::Expr, name: &ast::Name, args: Option<&[ast::Arg]>, want: Option<&Ty>, span: Span) -> Value {
        let Some((id, type_args)) = self.user_type(of) else {
            let wrong = format!("`{}` has nothing called `{}`", self.c.sources.text(of.span), name.text);
            self.error(Diagnostic::new("unknown-name", name.span, wrong, "call methods on a value of the type, not on the type itself"));
            return self.failed(span);
        };
        if self.c.at_cursor(&name.text) {
            self.c.fit_variants(id, "");
            return self.failed(span);
        }
        let def = self.c.program.type_def(id);
        let type_name = def.name.clone();
        match &def.shape {
            Shape::Enum(variants) => match variants.iter().position(|v| v.name == name.text) {
                Some(i) => {
                    self.c.note(name.span, Meaning::Variant(id, i));
                    self.variant(id, type_args, i, args, want, span)
                }
                None => {
                    let names: Vec<&str> = variants.iter().map(|v| v.name.as_str()).collect();
                    let wrong = format!("the enum `{type_name}` has no variant `{}`", name.text);
                    let error = match suggestions::closest(&name.text, names.iter().copied()) {
                        Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                        None => Diagnostic::new("unknown-name", name.span, wrong, format!("use one of its variants: {}", names.join(", "))),
                    };
                    self.error(error);
                    self.failed(span)
                }
            },
            Shape::Struct(_) => {
                let wrong = format!("`{type_name}` is a struct; `{}` can't be taken from the type itself", name.text);
                self.error(Diagnostic::new("unknown-name", name.span, wrong, format!("create a value with `{type_name}(...)` and use `.{}` on it; functions without `self` stand outside the type", name.text)));
                self.failed(span)
            }
        }
    }

    /// Advice for something that a type of the library doesn't have, see `hints.rs`.
    pub fn advice(&self, ty: &Ty, what: &str, text: &str) -> Option<String> {
        let Ty::Named(id, _) = ty else { return None };
        let def = self.c.program.type_def(*id);
        if !self.c.modules[def.module].library {
            return None;
        }
        crate::hints::advice(&def.name, what, text)
    }

    /// The message for a member that isn't there, when it belongs to what is inside the `Option` or `Result`, or to
    /// what comes out of a request after it was sent.
    pub fn inside(&self, value: &Value, name: &ast::Name, wrong: &str) -> Option<Diagnostic> {
        let has = |ty: &Ty| {
            let (methods, _) = self.c.methods_of(ty, &self.generics);
            let mut names: Vec<String> = methods.into_iter().filter(|(_, id)| self.c.program.function(*id).public || self.same_module(self.c.program.function(*id).module)).map(|(n, _)| n).collect();
            if let Ty::Named(id, _) = ty
                && let def = self.c.program.type_def(*id)
                && let Shape::Struct(fields) = &def.shape
            {
                names.extend(fields.iter().filter(|f| f.public || self.same_module(def.module)).map(|f| f.name.clone()));
            }
            suggestions::closest(&name.text, names.iter().map(String::as_str)).is_some()
        };
        let result = self.c.arguments_of(&value.ty, "Result");
        if let Some(args) = result.clone().or(self.c.arguments_of(&value.ty, "Option")) {
            let own = self.c.methods_of(&value.ty, &self.generics).0;
            if suggestions::closest(&name.text, own.iter().map(|(n, _)| n.as_str())).is_some() || name.text == "unwrap" || !has(&args[0]) {
                return None;
            }
            let passes = match &result {
                Some(args) => self.c.arguments_of(&self.result, "Result").is_some_and(|r| r[1] == args[1]),
                None => self.c.arguments_of(&self.result, "Option").is_some(),
            };
            return Some(if passes {
                Diagnostic::with_edit("unknown-name", name.span, wrong, value.span.after(), "?")
            } else {
                Diagnostic::new("unknown-name", name.span, wrong, "take the value out first: with `match`, `.unwrap_or(...)` or `.expect(...)`")
            });
        }
        let Ty::Named(id, _) = &value.ty else { return None };
        let def = self.c.program.type_def(*id);
        let first = matches!(name.text.as_str(), "expect" | "unwrap" | "unwrap_or" | "map_err" | "?");
        (first && def.name == "Request" && self.c.modules[def.module].library).then(|| Diagnostic::with_edit("unknown-name", name.span, wrong, value.span.after(), ".send()"))
    }

    /// What a program can use of a library type.
    pub fn public_members(&self, ty: &Ty) -> String {
        let methods = self.c.methods_of(ty, &self.generics).0;
        let names: Vec<&str> = methods.iter().filter(|(_, id)| self.c.program.function(*id).public).map(|(n, _)| n.as_str()).collect();
        format!("use one of its methods: {}", names.join(", "))
    }

    pub fn field(&mut self, value: Value, name: &ast::Name, span: Span) -> Value {
        if self.c.at_cursor(&name.text) {
            self.fit_members(&value.ty);
            return self.failed(span);
        }
        if value.ty.has_error() {
            return self.failed(span);
        }
        let mut names = Vec::new();
        if let Ty::Named(id, args) = &value.ty {
            let def = self.c.program.type_def(*id);
            if let Shape::Struct(fields) = &def.shape {
                if let Some(i) = fields.iter().position(|f| f.name == name.text) {
                    let ty = fields[i].ty.substitute(args);
                    if let Some(names) = &mut self.c.names {
                        names.uses.push((name.span, Meaning::Field(*id, i)));
                    }
                    if !fields[i].public && !self.same_module(def.module) {
                        let wrong = format!("the field `{}` of `{}` is private to its module", name.text, def.name);
                        if self.c.modules[def.module].library {
                            let fix = self.public_members(&value.ty);
                            self.error(Diagnostic::new("private", name.span, wrong, fix));
                            return self.failed(span);
                        }
                        let error = Diagnostic::with_edit("private", name.span, wrong, fields[i].span.before(), "pub ");
                        self.error(error);
                    }
                    return Value { kind: ValueKind::Field(Box::new(value), i), ty, span, owned: false };
                }
                names = fields.iter().filter(|f| f.public || self.same_module(def.module)).map(|f| f.name.clone()).collect();
            }
        }
        let methods = self.c.methods_of(&value.ty, &self.generics).0;
        let wrong = format!("{} has no field `{}`", self.a(&value.ty), name.text);
        let text = self.c.sources.text(value.span).to_string();
        if let Some(fix) = self.advice(&value.ty, &name.text, &text) {
            self.error(Diagnostic::new("unknown-name", name.span, wrong, fix));
            return self.failed(span);
        }
        if let Some(error) = self.inside(&value, name, &wrong) {
            self.error(error);
            return self.failed(span);
        }
        let error = if methods.iter().any(|(n, _)| *n == name.text) {
            let wrong = format!("`{}` is a method and has to be called", name.text);
            Diagnostic::with_edit("unknown-name", name.span, wrong, name.span.after(), "()")
        } else {
            match suggestions::closest(&name.text, names.iter().map(String::as_str)) {
                Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                None => match suggestions::closest(&name.text, methods.iter().map(|(n, _)| n.as_str())) {
                    Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, format!("{found}()")),
                    None if names.is_empty() => Diagnostic::new("unknown-name", name.span, wrong, "use one of its methods, or a value of another type"),
                    None => Diagnostic::new("unknown-name", name.span, wrong, format!("use one of its fields: {}", names.join(", "))),
                },
            }
        };
        self.error(error);
        self.failed(span)
    }

    fn index(&mut self, of: &ast::Expr, args: &[ast::Expr], span: Span) -> Value {
        if self.names_type(of) {
            let text = self.c.sources.text(span).to_string();
            self.error(Diagnostic::with_edit("type-mismatch", span, format!("`{text}` is a type, not a value"), span.after(), "()"));
            return self.failed(span);
        }
        let list = self.value(of, None);
        if list.ty.has_error() && args.iter().all(|a| self.names_type(a)) {
            return self.failed(span);
        }
        let [arg] = args else {
            let wrong = "a list has one index";
            self.error(Diagnostic::new("type-mismatch", span, wrong, "for a list of lists write `grid[y][x]`"));
            return self.failed(span);
        };
        if let ExprKind::Range(start, end) = &arg.kind {
            let (start, end) = (self.expect(start, &Ty::INT), self.expect(end, &Ty::INT));
            if !matches!(list.ty, Ty::Str | Ty::List(_) | Ty::Error) {
                let wrong = format!("only a `List` or a `str` has parts, not {}", self.a(&list.ty));
                self.error(Diagnostic::new("type-mismatch", span, wrong, "use a list or a text here"));
                return self.failed(span);
            }
            let ty = list.ty.clone();
            return Value { kind: ValueKind::Slice(Box::new(list), Box::new(start), Box::new(end)), ty, span, owned: false };
        }
        let (item, wanted) = match &list.ty {
            map if self.c.program.map_types(map).is_some() => {
                let (key, value) = self.c.program.map_types(map).expect("just checked");
                (value.clone(), key.clone())
            }
            Ty::List(of) => ((**of).clone(), Ty::INT),
            Ty::Pool(of) => ((**of).clone(), Ty::Id(of.clone())),
            Ty::Error => (Ty::Error, Ty::Error),
            other => {
                let text = self.c.sources.text(list.span).to_string();
                let wrong = format!("{} has no items to pick with `[ ]`", self.a(other));
                let i = self.c.sources.text(arg.span).to_string();
                let fix = match other {
                    Ty::Str => format!("write `{text}[{i}..{i} + 1]` for one byte, or go through `{text}.chars()`"),
                    _ => self.advice(other, "[]", &text).unwrap_or("use a `List`, a `Map` or a `Pool` here".to_string()),
                };
                self.error(Diagnostic::new("type-mismatch", span, wrong, fix));
                return self.failed(span);
            }
        };
        let at = if wanted == Ty::Error { self.value(arg, None) } else { self.expect(arg, &wanted) };
        Value { kind: ValueKind::Index(Box::new(list), Box::new(at)), ty: item, span, owned: false }
    }

    fn list_literal(&mut self, items: &[ast::Expr], want: Option<&Ty>, span: Span) -> Value {
        let mut item_type = match want {
            Some(Ty::List(of)) => Some((**of).clone()),
            _ => None,
        };
        if items.is_empty() {
            let text = item_type.as_ref().map_or("List[int]()".to_string(), |t| format!("List[{}]()", self.show(t)));
            self.error(Diagnostic::with_edit("one-form", span, "an empty list is written with its type", span, text));
            return self.failed(span);
        }
        let mut values = Vec::new();
        for item in items {
            let value = match &item_type {
                Some(ty) => self.expect(item, ty),
                None => self.value(item, None),
            };
            if item_type.is_none() && !value.ty.has_error() {
                item_type = Some(value.ty.clone());
            }
            values.push(self.own(value));
        }
        let ty = Ty::List(Rc::new(item_type.unwrap_or(Ty::Error)));
        self.new_value(ValueKind::List(values), ty, span)
    }

    fn try_value(&mut self, of: &ast::Expr, span: Span) -> Value {
        let value = self.value(of, None);
        let sign = Span { start: span.end - 1, ..span };
        if value.ty.has_error() || self.result.has_error() {
            return self.failed(span);
        }
        let result = self.show(&self.result);
        if let Some(args) = self.c.arguments_of(&value.ty, "Option") {
            if self.c.arguments_of(&self.result, "Option").is_none() {
                let wrong = format!("`?` passes a missing value up, but this function returns `{result}`");
                let fix = "handle `none` here with `match` or `.unwrap_or(...)`, or turn it into an error with `.ok_or(...)`";
                self.error(Diagnostic::new("type-mismatch", sign, wrong, fix));
            }
            let owned = value.owned || matches!(value.kind, ValueKind::Local(id) if self.locals[id].kind == LocalKind::Owned);
            let value = if owned { self.own(value) } else { value };
            return Value { kind: ValueKind::Try(Box::new(value)), ty: args[0].clone(), span, owned };
        }
        let Some(args) = self.c.arguments_of(&value.ty, "Result") else {
            let wrong = format!("`?` needs a `Result` or an `Option`, but this is {}", self.a(&value.ty));
            let error = match self.inside(&value, &ast::Name { text: "?".to_string(), span: sign }, &wrong) {
                Some(error) => Diagnostic { code: "type-mismatch", ..error },
                None => Diagnostic::with_edit("type-mismatch", sign, wrong, sign, ""),
            };
            self.error(error);
            return value;
        };
        let error_type = self.show(&args[1]);
        match self.c.arguments_of(&self.result, "Result") {
            None => {
                let wrong = format!("`?` passes an error up, but this function returns `{result}`");
                let main = self.c.sources.text(self.result_span) == "main";
                let fix = if main {
                    format!("handle both cases here with `match`; `main` can't pass on a `{error_type}`")
                } else {
                    format!("handle both cases here with `match`, or let the function return `Result[{result}, {error_type}]`")
                };
                self.error(Diagnostic::new("type-mismatch", sign, wrong, fix));
            }
            Some(own) if own[1] != args[1] => {
                let wrong = format!("this fails with `{error_type}`, but the function returns errors as `{}`", self.show(&own[1]));
                let error = match self.conversion(&args[1], &own[1]) {
                    Some(conversion) => self.with_use(Diagnostic::with_edit("type-mismatch", sign, wrong, sign.before(), conversion), &args[1]),
                    None => {
                        let fix = format!("turn the error into {} before the `?` with `.map_err(f)`, where `f` is a function or an enum variant that takes {}", self.a(&own[1]), self.a(&args[1]));
                        Diagnostic::new("type-mismatch", sign, wrong, fix)
                    }
                };
                self.error(error);
            }
            Some(_) => {}
        }
        let value = self.own(value);
        self.new_value(ValueKind::Try(Box::new(value)), args[0].clone(), span)
    }

    /// Checks two values that must have the same type; a literal takes the type of the other one.
    pub fn same_numbers(&mut self, a: &ast::Expr, b: &ast::Expr) -> (Value, Value) {
        let (a, b) = self.pair(a, b, None);
        if !fits(&a.ty, &b.ty) {
            self.mismatch(&b, &a.ty);
        }
        (a, b)
    }

    fn pair(&mut self, a: &ast::Expr, b: &ast::Expr, want: Option<&Ty>) -> (Value, Value) {
        if is_literal(a) && !is_literal(b) {
            let b = self.value(b, want);
            let a = self.value(a, Some(&b.ty));
            return (a, b);
        }
        let a = self.value(a, want);
        let b = self.value(b, Some(&a.ty));
        (a, b)
    }

    fn binary(&mut self, op: BinaryOp, a: &ast::Expr, b: &ast::Expr, want: Option<&Ty>, span: Span) -> Value {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let (a, b) = (self.expect(a, &Ty::Bool), self.expect(b, &Ty::Bool));
            return self.new_value(ValueKind::Binary(op, Box::new(a), Box::new(b)), Ty::Bool, span);
        }
        if op == BinaryOp::Add {
            // "a" + b + "c": one message for the whole chain.
            let mut parts = Vec::new();
            chain(a, &mut parts);
            chain(b, &mut parts);
            if parts.len() > 2 && parts.iter().any(|p| matches!(p.kind, ExprKind::Text(_))) {
                let values: Vec<Value> = parts.into_iter().map(|p| self.value(p, None)).collect();
                let text = self.text_of(&values.iter().collect::<Vec<_>>());
                let wrong = "`+` is only for numbers; values are put into a text with `{ }`";
                self.error(Diagnostic::with_edit("type-mismatch", span, wrong, span, text));
                return self.new_value(ValueKind::Error, Ty::Str, span);
            }
        }
        let want = want.filter(|w| w.is_number() && !op.is_comparison());
        let (a, b) = self.pair(a, b, want);
        if a.ty.has_error() || b.ty.has_error() {
            return self.failed(span);
        }
        let sign = op.sign();
        let (shown_a, shown_b) = (self.show(&a.ty), self.show(&b.ty));
        if op == BinaryOp::Add && (a.ty == Ty::Str || b.ty == Ty::Str) {
            let wrong = "`+` is only for numbers; values are put into a text with `{ }`";
            let text = self.text_of(&[&a, &b]);
            self.error(Diagnostic::with_edit("type-mismatch", span, wrong, span, text));
            return self.new_value(ValueKind::Error, Ty::Str, span);
        }
        if a.ty != b.ty {
            let (text_a, text_b) = (self.c.sources.text(a.span).to_string(), self.c.sources.text(b.span).to_string());
            let wrong = format!("`{sign}` needs two values of the same type, but `{text_a}` is {shown_a} and `{text_b}` is {shown_b}");
            let convert = |v: &Value, text: &str, to: &str| if matches!(v.kind, ValueKind::Int(_)) && to == "float" { format!("{text}.0") } else { format!("{to}({text})") };
            let error = match (&a.ty, &b.ty) {
                (Ty::Int(x), Ty::Int(y)) if x.bits() < y.bits() => Diagnostic::with_edit("type-mismatch", span, wrong, a.span, convert(&a, &text_a, &shown_b)),
                (Ty::Int(_), t) if t.is_float() => Diagnostic::with_edit("type-mismatch", span, wrong, a.span, convert(&a, &text_a, &shown_b)),
                (t, u) if t.is_number() && u.is_number() => Diagnostic::with_edit("type-mismatch", span, wrong, b.span, convert(&b, &text_b, &shown_a)),
                _ => {
                    let inner = |ty: &Ty| self.c.arguments_of(ty, "Option").or(self.c.arguments_of(ty, "Result")).map(|a| a[0].clone());
                    let fix = if inner(&a.ty).is_some_and(|t| t == b.ty) || inner(&b.ty).is_some_and(|t| t == a.ty) {
                        "take the value out first with `match`, `?` or `.unwrap_or(...)`".to_string()
                    } else {
                        format!("compare or calculate two values of type `{shown_a}`, or two of type `{shown_b}`")
                    };
                    Diagnostic::new("type-mismatch", span, wrong, fix)
                }
            };
            self.error(error);
            return self.failed(span);
        }
        let problem = match op {
            BinaryOp::Equal | BinaryOp::NotEqual => (!self.c.comparable(&a.ty, &mut Vec::new())).then(|| self.c.why_not_comparable(&a.ty, &format!("`{sign}`"))),
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
                let order = self.c.prelude_interface("Order");
                (!self.c.satisfies(&a.ty, order, &self.generics)).then(|| {
                    let fix = match &a.ty {
                        Ty::Param(_, name) => format!("ask for it where `{name}` is declared: `[{name}: Order]`"),
                        _ => "compare a number or a text that belongs to each value, such as `a.age < b.age`".to_string(),
                    };
                    (format!("{} has no order, so `{sign}` can't compare it", self.a(&a.ty)), fix)
                })
            }
            _ if op.is_bitwise() => (!a.ty.is_int()).then(|| (format!("`{sign}` needs whole numbers, but this is {}", self.a(&a.ty)), "use `and`, `or` and `not` for bool values".to_string())),
            _ => (!a.ty.is_number()).then(|| (format!("`{sign}` needs numbers, but this is {}", self.a(&a.ty)), "use numbers here, such as a field of the value".to_string())),
        };
        if let Some((wrong, fix)) = problem {
            self.error(Diagnostic::new("type-mismatch", span, wrong, fix));
            return self.failed(span);
        }
        let ty = if op.is_comparison() { Ty::Bool } else { a.ty.clone() };
        self.new_value(ValueKind::Binary(op, Box::new(a), Box::new(b)), ty, span)
    }

    pub fn is_type_name(&self, tree: &ast::Expr) -> bool {
        self.names_type(tree)
    }

    pub fn written_type(&mut self, tree: &ast::Expr) -> Option<Ty> {
        let ty = Self::as_type(tree)?;
        Some(self.c.resolve(self.module, &self.generics.clone(), &ty))
    }

    pub fn named_type(&mut self, tree: &ast::Expr) -> Option<(TypeId, Option<Vec<Ty>>)> {
        self.user_type(tree)
    }
}

/// Fills `slots`, the type parameters of `pattern`, so that it becomes `actual`.
pub fn unify(pattern: &Ty, slots: &mut [Option<Ty>], actual: &Ty) -> bool {
    match (pattern, actual) {
        (_, Ty::Error | Ty::Never) => true,
        (Ty::Param(i, _), _) if (*i as usize) < slots.len() => match &slots[*i as usize] {
            Some(found) => fits(found, actual),
            None => {
                slots[*i as usize] = Some(actual.clone());
                true
            }
        },
        (Ty::List(a), Ty::List(b)) | (Ty::Pool(a), Ty::Pool(b)) | (Ty::Cell(a), Ty::Cell(b)) | (Ty::Id(a), Ty::Id(b)) | (Ty::Ptr(a), Ty::Ptr(b)) => unify(a, slots, b),
        (Ty::Named(a, xs), Ty::Named(b, ys)) => a == b && xs.iter().zip(ys.iter()).all(|(x, y)| unify(x, slots, y)),
        (Ty::Function(a), Ty::Function(b)) => {
            a.external == b.external
                && a.params.len() == b.params.len()
                && a.params.iter().zip(&b.params).all(|((m, x), (n, y))| m == n && unify(x, slots, y))
                && unify(&a.result, slots, &b.result)
        }
        _ => fits(pattern, actual),
    }
}

/// The type with the known parameters filled in, or `None` while one is missing.
pub fn filled(pattern: &Ty, slots: &[Option<Ty>]) -> Option<Ty> {
    pattern.map_params(&mut |i, _| slots.get(i as usize).cloned().flatten())
}
