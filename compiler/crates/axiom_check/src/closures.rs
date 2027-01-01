//! Checks closures: functions without a name that may use the variables around them.
//!
//! The body is checked like a function of its own. Every variable around it is there as a local that
//! only looks at the value; those the body really uses become part of the closure.

use crate::names::Meaning;
use crate::program::*;
use crate::statements::FunctionChecker;
use crate::types::{FunctionType, Ty};
use axiom_ast::{self as ast, Mode};
use axiom_diagnostics::{Diagnostic, Span};
use std::collections::BTreeMap;
use std::rc::Rc;

impl FunctionChecker<'_, '_> {
    /// Checks a closure. In `want`, the type that is needed, unknown parts are `Ty::Error`.
    pub fn closure(&mut self, tree: &ast::Closure, want: Option<&Ty>, span: Span) -> Value {
        let wanted = match want {
            Some(Ty::Function(f)) if f.external => {
                let wrong = "C can't call a closure";
                self.error(Diagnostic::new("c-type", tree.head, wrong, "declare an `extern fn` with this body outside of the function, and pass its name"));
                return self.failed(span);
            }
            Some(Ty::Function(f)) => Some(f.clone()),
            _ => None,
        };
        let errors = self.c.errors.len();
        let (params, mut result) = self.closure_signature(tree, wanted.as_deref());
        let count = params.len();

        let mut locals: Vec<Local> = Vec::new();
        for p in &params {
            let kind = match p.mode {
                Mode::Read => LocalKind::Borrowed,
                Mode::Mut => LocalKind::Changed,
                Mode::Own => LocalKind::Owned,
            };
            locals.push(Local { name: p.name.clone(), ty: p.ty.clone(), kind, mutable: false, moved: false, span: p.span, word: None });
        }
        let mut names: Vec<(String, LocalId)> = Vec::new();
        let mut around: Vec<LocalId> = Vec::new();
        for (name, id) in self.scopes.iter().flatten().filter(|(name, _)| name != "_") {
            names.push((name.clone(), locals.len()));
            around.push(*id);
            locals.push(Local { kind: LocalKind::Borrowed, mutable: false, moved: false, word: None, ..self.locals[*id].clone() });
        }
        names.extend(params.iter().enumerate().map(|(i, p)| (p.name.clone(), i)));
        let (module, generics) = (self.module, self.generics.clone());
        let mut inner = FunctionChecker {
            c: &mut *self.c,
            module,
            generics,
            result: result.clone(),
            result_span: tree.head,
            from: None,
            parameters: count,
            outside: count..locals.len(),
            locals,
            scopes: vec![names],
            loops: 0,
            marked: Vec::new(),
            mark_used: false,
            declaring: self.declaring.clone(),
            closure: Some(tree.head),
            used: BTreeMap::new(),
            to_threads: false,
            on_thread: self.to_threads,
        };
        let block = inner.whole_body(&tree.body);
        if tree.result.is_none() && (inner.result == Ty::Error || params.iter().any(|p| p.ty.has_error())) {
            result = Ty::Error;
        }
        let (locals, used) = (inner.locals, inner.used);
        let sound = self.c.errors.len() == errors;

        let captures: Vec<LocalId> = used.keys().copied().collect();
        let mut values = Vec::new();
        for (id, place) in &used {
            let outer = around[id - count];
            let value = self.local(outer, *place);
            values.push(if tree.own.is_some() { self.given_to_closure(value) } else { value });
        }
        if let Some(own) = tree.own
            && captures.is_empty()
            && sound
        {
            let wrong = "this closure uses no variables from outside, so there is nothing to take over";
            let word = Span { end: tree.head.start, ..own };
            self.error(Diagnostic::with_edit("one-form", own, wrong, word, ""));
        }
        if wanted.is_some_and(|w| w.params.len() != count) {
            return self.failed(span);
        }
        let ty = Ty::Function(Rc::new(FunctionType { external: false, params: params.iter().map(|p| (p.mode, p.ty.clone())).collect(), result: result.clone() }));
        let owned = tree.own.is_some() || captures.is_empty();
        let body = Body { sound, locals, block };
        self.c.program.closures.push(ClosureDef { params, result, captures, body, span: tree.head });
        let number = self.c.program.closures.len() - 1;
        Value { kind: ValueKind::Closure(number, values), ty, span, owned }
    }

    /// A use of a variable.
    pub fn local(&mut self, id: LocalId, span: Span) -> Value {
        if self.outside.contains(&id) {
            self.used.entry(id).or_insert(span);
        }
        self.c.note(span, Meaning::Local(self.locals[id].span));
        Value { kind: ValueKind::Local(id), ty: self.locals[id].ty.clone(), span, owned: false }
    }

    /// Whether a parameter can be declared with one mode where the other one is needed. What is copied anyway can be
    /// read or taken over, there is no difference.
    pub fn same_mode(&self, a: Mode, b: Mode, ty: &Ty) -> bool {
        a == b || a != Mode::Mut && b != Mode::Mut && self.c.program.is_copy(ty)
    }

    /// Resolves the signature and compares it with what is needed; the needed one is taken if they differ.
    fn closure_signature(&mut self, tree: &ast::Closure, wanted: Option<&FunctionType>) -> (Vec<ParamDef>, Ty) {
        let fitting = wanted.filter(|w| w.params.len() == tree.params.len());
        let mut wrong = None;
        let mut params: Vec<ParamDef> = Vec::new();
        for (i, p) in tree.params.iter().enumerate() {
            let name = &p.name.text;
            if name != "_" && (self.find(name).is_some() || params.iter().any(|other| other.name == *name)) {
                let wrong = format!("`{name}` is already declared, and one name means one value");
                self.error(Diagnostic::new("duplicate-name", p.name.span, wrong, format!("choose another name, such as `{name}2`, here and in the closure")));
            }
            let written = p.ty.as_ref().map(|ty| self.c.resolve(self.module, &self.generics.clone(), ty));
            let needed = fitting.map(|w| &w.params[i]).filter(|(_, ty)| !ty.has_error());
            let (mode, ty) = match (written, needed) {
                (Some(ty), None) => (p.mode, ty),
                (Some(ty), Some((mode, needed))) => {
                    if !ty.has_error() && (ty != *needed || !self.same_mode(p.mode, *mode, &ty)) {
                        wrong.get_or_insert("this closure doesn't have the signature that is needed here");
                    }
                    (*mode, needed.clone())
                }
                (None, Some((mode, needed))) => {
                    wrong = Some("a closure states its types like every function");
                    (*mode, needed.clone())
                }
                (None, None) => {
                    let wrong = format!("the parameter `{name}` has no type");
                    self.error(Diagnostic::new("syntax", p.name.span, wrong, format!("write its type after it, such as `{name}: int`")));
                    (p.mode, Ty::Error)
                }
            };
            self.c.note_parameter(self.module, &p.name, mode, &ty);
            params.push(ParamDef { name: name.clone(), mode, ty, span: p.name.span });
        }
        let written = tree.result.as_ref().map(|ty| self.c.resolve(self.module, &self.generics.clone(), ty));
        let needed = fitting.map(|w| &w.result).filter(|ty| !ty.has_error());
        let result = match needed {
            Some(needed) => {
                if written.as_ref().map_or(*needed != Ty::Unit, |w| !w.has_error() && w != needed) {
                    wrong.get_or_insert("this closure doesn't have the signature that is needed here");
                }
                needed.clone()
            }
            None => written.unwrap_or(Ty::Unit),
        };
        if let Some(wrong) = wrong {
            let types: Vec<(Mode, Ty)> = params.iter().map(|p| (p.mode, p.ty.clone())).collect();
            let fixed = self.head_text(params.iter().map(|p| p.name.clone()).collect(), &types, &result);
            self.error(if result.has_error() || types.iter().any(|t| t.1.has_error()) {
                Diagnostic::new("type-mismatch", tree.head, wrong, format!("write all types: `{}`", fixed.replace('?', "...")))
            } else {
                Diagnostic::with_edit("type-mismatch", tree.head, wrong, tree.head, fixed)
            });
        }
        if let Some(wanted) = wanted.filter(|w| w.params.len() != tree.params.len()) {
            let names = (0..wanted.params.len()).map(|i| tree.params.get(i).map_or(format!("value{}", i + 1), |p| p.name.text.clone())).collect();
            let fixed = self.head_text(names, &wanted.params, &wanted.result).replace('?', "...");
            let wrong = format!("a closure with {} parameter{} is needed here, this one has {}", wanted.params.len(), if wanted.params.len() == 1 { "" } else { "s" }, tree.params.len());
            self.error(Diagnostic::new("type-mismatch", tree.head, wrong, format!("start it with `{fixed}`")));
        }
        (params, result)
    }

    /// How a signature is written.
    fn head_text(&self, names: Vec<String>, params: &[(Mode, Ty)], result: &Ty) -> String {
        let list: Vec<String> = names.iter().zip(params).map(|(n, (mode, ty))| format!("{}{n}: {}", mode_word(*mode), self.show(ty))).collect();
        let arrow = if *result == Ty::Unit { String::new() } else { format!(" -> {}", self.show(result)) };
        format!("fn({}){arrow}", list.join(", "))
    }

    /// Moves a variable into a closure, or copies a number.
    fn given_to_closure(&mut self, value: Value) -> Value {
        if let ValueKind::Local(id) = value.kind
            && self.locals[id].kind != LocalKind::Owned
            && !self.c.program.is_copy(&value.ty)
            && !value.ty.has_error()
        {
            let name = self.locals[id].name.clone();
            let wrong = format!("`{name}` is only borrowed here, so the closure can't take it over");
            let fix = format!("write `let {name}2 = {name}.clone()` before the closure, and use `{name}2` inside it");
            self.error(Diagnostic::new("borrow", value.span, wrong, fix));
            return Value { kind: ValueKind::Error, owned: true, ..value };
        }
        self.own(value)
    }
}
