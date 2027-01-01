//! Decides for every use of a value whether it is moved, copied or only borrowed.

use crate::program::*;
use crate::statements::FunctionChecker;
use crate::types::Ty;
use axiom_diagnostics::Diagnostic;

impl FunctionChecker<'_, '_> {
    /// The variable a place belongs to: `user` for `user.names[0]`.
    pub fn root(value: &Value) -> Option<LocalId> {
        match &value.kind {
            ValueKind::Local(id) | ValueKind::Move(id) => Some(*id),
            ValueKind::Field(of, _) | ValueKind::Index(of, _) => Self::root(of),
            _ => None,
        }
    }

    pub fn is_place(value: &Value) -> bool {
        match &value.kind {
            ValueKind::Local(_) => true,
            ValueKind::Field(of, _) | ValueKind::Index(of, _) => Self::is_place(of),
            _ => false,
        }
    }

    /// Makes the receiver own the value: moves a variable, keeps a new value, and reports a borrowed one.
    pub fn own(&mut self, mut value: Value) -> Value {
        if value.owned || value.ty.has_error() || value.ty == Ty::Never {
            return value;
        }
        if self.c.program.is_copy(&value.ty) {
            return value;
        }
        let head = value.clone_head();
        match value.kind {
            ValueKind::Local(id) if self.locals[id].kind == LocalKind::Owned => {
                self.locals[id].moved = true;
                value.kind = ValueKind::Move(id);
                value.owned = true;
                value
            }
            ValueKind::Variant(variant, parts) => {
                value.kind = ValueKind::Variant(variant, parts.into_iter().map(|p| self.own(p)).collect());
                value.owned = true;
                value
            }
            ValueKind::Match(mut matched) => {
                for arm in &mut matched.arms {
                    arm.value = arm.value.take().map(|v| self.own(v));
                }
                value.kind = ValueKind::Match(matched);
                value.owned = true;
                value
            }
            ValueKind::Closure(number, captures) => {
                let names: Vec<String> = captures.iter().map(|c| format!("`{}`", self.c.sources.text(c.span))).collect();
                let wrong = format!("this closure only looks at {}, so it can't be kept", names.join(", "));
                // What is only borrowed can't be taken over, so the closure needs a copy of it.
                let borrowed = captures.iter().filter_map(Self::root).find(|&id| self.locals[id].kind != LocalKind::Owned && !self.c.program.is_copy(&self.locals[id].ty));
                let error = match borrowed {
                    Some(id) => {
                        let name = &self.locals[id].name;
                        let fix = format!("write `let {name}2 = {name}.clone()` before the closure, use `{name}2` inside it, and start it with `own fn`");
                        Diagnostic::new("borrow", value.span, wrong, fix)
                    }
                    None => Diagnostic::new("borrow", value.span, wrong, "let it take over what it uses").edit(value.span.before(), "own "),
                };
                self.c.error(error);
                Value { kind: ValueKind::Closure(number, captures), owned: true, ..head }
            }
            kind => {
                let text = self.c.sources.text(value.span).to_string();
                let what = if text.len() > 40 || text.contains('\n') { "this value".to_string() } else { format!("`{text}`") };
                let wrong = format!("{what} is only borrowed here and can't be given away");
                self.c.error(Diagnostic::with_edit("borrow", value.span, wrong, value.span.after(), ".clone()"));
                Value { kind: ValueKind::Clone(Box::new(Value { kind, ..head.clone_head() })), owned: true, ..head }
            }
        }
    }

    /// For `let`: a variable is moved, a borrow stays a borrow.
    pub fn own_or_borrow(&mut self, value: Value) -> Value {
        match &value.kind {
            ValueKind::Local(id) if self.locals[*id].kind == LocalKind::Owned => self.own(value),
            ValueKind::Match(matched) => {
                let owned = |v: &Value| v.owned || matches!(v.kind, ValueKind::Local(id) if self.locals[id].kind == LocalKind::Owned);
                if matched.arms.iter().filter_map(|a| a.value.as_ref()).any(owned) { self.own(value) } else { value }
            }
            _ => value,
        }
    }

    /// Requires a place that may be changed, and explains how to make it one.
    pub fn changeable(&mut self, place: &Value, what: &str) -> bool {
        if place.ty.has_error() {
            return true;
        }
        let text = self.c.sources.text(place.span).to_string();
        let Some(root) = Self::root(place).filter(|_| Self::is_place(place)) else {
            let wrong = format!("`{text}` is not a variable, so {what} has no effect that lasts");
            self.c.error(Diagnostic::new("not-changeable", place.span, wrong, "put the value into a `var` first and use that"));
            return false;
        };
        let local = &self.locals[root];
        if local.mutable || local.kind == LocalKind::Changed {
            return true;
        }
        let name = local.name.clone();
        let wrong = format!("`{name}` can't be changed");
        if self.outside.contains(&root) {
            let wrong = format!("{wrong} in here, a closure only looks at the variables around it");
            let ty = self.show(&local.ty);
            if self.on_thread {
                let fix = format!("`return` what this closure finds out and put it into `{name}` afterwards, or make it a `thread.Shared({name})` and use its `.change(...)`");
                self.c.error(Diagnostic::new("not-changeable", place.span, wrong, fix));
                return false;
            }
            let fix = format!("give the closure a parameter `mut {name}2: {ty}` and pass the variable to it, or use a `for` loop instead of a closure");
            self.c.error(Diagnostic::new("not-changeable", place.span, wrong, fix));
            return false;
        }
        let error = match (local.word, root < self.parameters) {
            (Some(word), _) if local.kind == LocalKind::Owned || self.c.program.is_copy(&local.ty) => Diagnostic::with_edit("not-changeable", place.span, format!("{wrong}, it is declared with `let`"), word, "var"),
            (_, true) if local.kind == LocalKind::Owned && !self.c.program.is_copy(&local.ty) => {
                Diagnostic::new("not-changeable", place.span, format!("{wrong}, parameters stay as they are"), format!("start the function with `var new_{name} = {name}` and change that"))
            }
            (_, true) => Diagnostic::with_edit("not-changeable", place.span, format!("{wrong}, this parameter is only read"), local.span.before(), "mut "),
            _ => Diagnostic::new("not-changeable", place.span, format!("{wrong}, it only borrows its value"), format!("make a copy with `var new_{name} = {name}.clone()`, or change the original by index, such as `xs[i]`")),
        };
        self.c.error(error);
        false
    }
}

impl Value {
    /// The value's type and place, without its content.
    pub fn clone_head(&self) -> Value {
        Value { kind: ValueKind::Error, ty: self.ty.clone(), span: self.span, owned: self.owned }
    }
}
