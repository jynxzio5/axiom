//! Expressions.
//!
//! Numbers, `bool` and pointers live in registers. Every other value is handled by the address of the
//! memory that holds it: a borrowed value is the address of the original or a flat copy of it, and
//! nobody frees it; an owned value is freed by whoever takes it.

use crate::function::{Function, Owned};
use crate::layout::{CAP, LEN};
use axiom_ast::BinaryOp;
use axiom_check::program::{Value, ValueKind};
use axiom_check::types::Ty;
use axiom_diagnostics::Span;

impl Function<'_, '_> {
    /// Calculates a value to look at. If nobody owns it yet, it is freed at the end of the statement.
    pub fn read(&mut self, value: &Value) -> String {
        let result = self.take(value);
        if value.owned {
            let ty = self.ty(&value.ty);
            self.own_value(&result, &ty);
        }
        result
    }

    /// Like `read`, but later changes to a variable don't show in the result.
    pub fn read_fixed(&mut self, value: &Value) -> String {
        let result = self.read(value);
        let ty = self.ty(&value.ty);
        if self.scalar(&ty).is_some() || self.owns_memory(&ty) || !matches!(value.kind, ValueKind::Local(_) | ValueKind::Field(..) | ValueKind::Index(..)) {
            return result;
        }
        let slot = self.slot(&ty);
        self.store(&ty, &result, &slot);
        slot
    }

    /// Calculates a value and hands it over: the caller has to free it if it is owned.
    pub fn take(&mut self, value: &Value) -> String {
        let ty = self.ty(&value.ty);
        match &value.kind {
            ValueKind::Local(_) | ValueKind::Field(..) | ValueKind::Index(..) => {
                let at = self.address(value);
                self.load(&ty, &at)
            }
            _ if self.scalar(&ty).is_some() => self.scalar_value(value, &ty),
            ValueKind::Try(of) => self.try_value(of, &ty).1,
            _ => {
                let slot = self.slot(&ty);
                self.write(value, &slot);
                slot
            }
        }
    }

    /// The address of a variable, a field or an item.
    pub fn address(&mut self, value: &Value) -> String {
        match &value.kind {
            ValueKind::Local(id) | ValueKind::Move(id) => self.places[*id].at.clone(),
            ValueKind::Field(of, i) => {
                let base = self.read(of);
                let of = self.ty(&of.ty);
                let offset = self.g.layouts.fields(&of)[*i].1;
                self.offset(&base, offset)
            }
            ValueKind::Index(of, at) => {
                let base = self.read(of);
                let index = self.read(at);
                match self.ty(&of.ty) {
                    Ty::List(item) => self.list_item(&base, &index, &item, value.span),
                    Ty::Pool(item) => self.pool_item(&base, &index, &item, value.span),
                    map => self.map_item(&base, &map, &index, value.span),
                }
            }
            _ => self.read(value),
        }
    }

    pub fn list_item(&mut self, list: &str, index: &str, item: &Ty, span: Span) -> String {
        let len = self.load_i64(list, LEN);
        let place = self.place_of(span);
        self.check_index(index, &len, &place);
        let items = self.value(&format!("load ptr, ptr {list}"));
        let size = self.size(item);
        self.item(&items, index, size)
    }

    pub fn check_index(&mut self, index: &str, len: &str, place: &str) {
        // Negative numbers are huge when read without their sign.
        let outside = self.value(&format!("icmp uge i64 {index}, {len}"));
        self.stop_if(&outside, |f| {
            f.g.declare_with("ax_panic_index", "void", "i64, i64, ptr", "#1");
            f.line(&format!("call void @ax_panic_index(i64 {index}, i64 {len}, ptr {place})"));
        });
    }

    /// Calculates a value and writes it to new memory at `out`.
    pub fn write(&mut self, value: &Value, out: &str) {
        let ty = self.ty(&value.ty);
        if self.scalar(&ty).is_some() {
            let result = self.take(value);
            self.store(&ty, &result, out);
            return;
        }
        match &value.kind {
            ValueKind::Text(text) => self.store_text(text, out),
            ValueKind::Move(id) => {
                let place = self.places[*id].clone();
                self.store(&ty, &place.at, out);
                if let Some(flag) = place.flag {
                    self.line(&format!("store i1 false, ptr {flag}"));
                }
            }
            ValueKind::Slice(of, start, end) => self.slice(of, start, end, out, value.span),
            ValueKind::Join(parts) => {
                self.store_empty(&ty, out);
                let owner = self.own_value(out, &ty);
                for part in parts {
                    if let ValueKind::Text(text) = &part.kind {
                        self.show_bytes(out, text);
                        continue;
                    }
                    let result = self.read(part);
                    let part = self.ty(&part.ty);
                    self.show(out, &part, &result);
                }
                self.release(owner);
            }
            ValueKind::Struct(fields) => {
                let places = self.g.layouts.fields(&ty);
                let mut owners = Vec::new();
                for (i, field) in fields {
                    let at = self.offset(out, places[*i].1);
                    owners.push(self.write_part(field, &at));
                }
                owners.into_iter().for_each(|o| self.release(o));
            }
            ValueKind::Variant(variant, parts) => {
                let places = self.g.layouts.parts(&ty, *variant);
                let mut owners = Vec::new();
                for (part, (_, offset)) in parts.iter().zip(places) {
                    let at = self.offset(out, offset);
                    owners.push(self.write_part(part, &at));
                }
                owners.into_iter().for_each(|o| self.release(o));
                self.line(&format!("store i32 {variant}, ptr {out}"));
            }
            ValueKind::List(items) => self.list(items, &ty, out),
            ValueKind::Clone(of) => {
                let original = self.read(of);
                self.copy(&ty, &original, out);
            }
            ValueKind::Call(callee, args) => {
                self.call(callee, args, &ty, Some(out), value.span);
            }
            ValueKind::Match(matched) => self.match_value(matched, &ty, Some(out)),
            ValueKind::Function(id, args) => {
                let args = args.iter().map(|t| self.ty(t)).collect();
                let code = self.g.function_value(*id, args);
                self.store_function(&code, "null", out);
            }
            ValueKind::Constructor(of, variant) => {
                let of = self.ty(of);
                let code = self.g.constructor(&of, *variant);
                self.store_function(&code, "null", out);
            }
            ValueKind::Closure(number, captures) => self.closure_value(*number, captures, value.owned, out),
            _ => {
                let result = self.take(value);
                self.store(&ty, &result, out);
            }
        }
    }

    /// Writes one part of a larger value. Until the larger value is complete, the part is freed when
    /// the function leaves early.
    fn write_part(&mut self, value: &Value, at: &str) -> Option<usize> {
        self.write(value, at);
        let ty = self.ty(&value.ty);
        if value.owned { self.own_value(at, &ty) } else { None }
    }

    fn list(&mut self, items: &[Value], ty: &Ty, out: &str) {
        self.store_empty(ty, out);
        let Ty::List(item) = ty else { return };
        if items.is_empty() {
            return;
        }
        let size = self.size(item);
        let memory = self.allocate(&(size * items.len() as u64).to_string());
        self.line(&format!("store ptr {memory}, ptr {out}"));
        self.store_i64(&items.len().to_string(), out, CAP);
        let owner = self.own_value(out, ty);
        for (i, value) in items.iter().enumerate() {
            let at = self.offset(&memory, size * i as u64);
            self.write(value, &at);
            self.store_i64(&(i + 1).to_string(), out, LEN);
        }
        self.release(owner);
    }

    fn slice(&mut self, of: &Value, start: &Value, end: &Value, out: &str, span: Span) {
        let list = self.read(of);
        let (start, end) = (self.read(start), self.read(end));
        let place = self.place_of(span);
        let Ty::List(item) = self.ty(&of.ty) else {
            self.g.declare("ax_str_slice", "void", "ptr, ptr, i64, i64, ptr");
            self.line(&format!("call void @ax_str_slice(ptr {out}, ptr {list}, i64 {start}, i64 {end}, ptr {place})"));
            return;
        };
        let len = self.load_i64(&list, LEN);
        let late = self.value(&format!("icmp ugt i64 {end}, {len}"));
        let turned = self.value(&format!("icmp ugt i64 {start}, {end}"));
        let bad = self.value(&format!("or i1 {late}, {turned}"));
        self.stop_if(&bad, |f| {
            f.g.declare_with("ax_panic_range", "void", "i64, i64, i64, ptr", "#1");
            f.line(&format!("call void @ax_panic_range(i64 {start}, i64 {end}, i64 {len}, ptr {place})"));
        });
        let items = self.value(&format!("load ptr, ptr {list}"));
        let size = self.size(&item);
        let first = self.item(&items, &start, size);
        let count = self.value(&format!("sub i64 {end}, {start}"));
        self.line(&format!("store ptr {first}, ptr {out}"));
        self.store_i64(&count, out, LEN);
        self.store_i64("0", out, CAP);
    }

    /// Values that fit into a register.
    fn scalar_value(&mut self, value: &Value, ty: &Ty) -> String {
        match &value.kind {
            ValueKind::Int(number) => number.to_string(),
            ValueKind::Float(number) => {
                let number = if *ty == Ty::F32 { f64::from(*number as f32) } else { *number };
                format!("0x{:016X}", number.to_bits())
            }
            ValueKind::Bool(yes) => yes.to_string(),
            ValueKind::Move(id) => {
                let at = self.places[*id].at.clone();
                self.load(ty, &at)
            }
            // An `Option` of a pointer: the pointer itself, or null.
            ValueKind::Variant(_, parts) => match parts.first() {
                Some(part) => self.take(part),
                None => "null".to_string(),
            },
            ValueKind::Call(callee, args) => self.call(callee, args, ty, None, value.span),
            ValueKind::Function(id, args) => self.g.function_value(*id, args.clone()),
            ValueKind::Clone(of) => self.read(of),
            ValueKind::Not(of) => {
                let of = self.read(of);
                self.value(&format!("xor i1 {of}, true"))
            }
            ValueKind::Negate(of) => {
                let of = self.read(of);
                self.negate(ty, &of, value.span)
            }
            ValueKind::Binary(op, a, b) => self.binary(*op, a, b, value.span),
            ValueKind::Convert(of) => {
                let result = self.read(of);
                let from = self.ty(&of.ty);
                self.convert(&from, ty, &result, value.span)
            }
            ValueKind::Try(of) => self.try_value(of, ty).1,
            ValueKind::Match(matched) => {
                let slot = self.slot(ty);
                self.match_value(matched, ty, Some(&slot));
                self.load(ty, &slot)
            }
            _ => "0".to_string(),
        }
    }

    fn binary(&mut self, op: BinaryOp, a: &Value, b: &Value, span: Span) -> String {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let first = self.read(a);
            let (more, after) = (self.label(), self.label());
            let from = self.block();
            if op == BinaryOp::And { self.branch(&first, &more, &after) } else { self.branch(&first, &after, &more) }
            self.start(&more);
            // What the second part creates is only there when it ran.
            self.open();
            let second = self.read(b);
            self.close();
            let to = self.block();
            self.start(&after);
            return self.value(&format!("phi i1 [ {}, %{from} ], [ {second}, %{to} ]", op == BinaryOp::Or));
        }
        let ty = self.ty(&a.ty);
        let (x, y) = (self.read_fixed(a), self.read(b));
        match op {
            BinaryOp::Equal => self.equal(&ty, &x, &y),
            BinaryOp::NotEqual => {
                let same = self.equal(&ty, &x, &y);
                self.value(&format!("xor i1 {same}, true"))
            }
            _ if op.is_comparison() => self.compare(op, &ty, &x, &y),
            _ => self.calculate(op, &ty, &x, &y, span),
        }
    }

    /// `of?`: leaves the function with the error, or gives the address and the value of what is inside.
    fn try_value(&mut self, of: &Value, ty: &Ty) -> (Option<String>, String) {
        let source = self.ty(&of.ty);
        let result = self.take(of);
        let (good, bad) = (self.label(), self.label());
        let nullable = self.g.layouts.nullable(&source);
        let failed = if nullable {
            self.value(&format!("icmp eq ptr {result}, null"))
        } else {
            let tag = self.value(&format!("load i32, ptr {result}"));
            self.value(&format!("icmp ne i32 {tag}, 0"))
        };
        self.branch(&failed, &bad, &good);
        self.start(&bad);
        let target = self.result.clone();
        if self.g.layouts.nullable(&target) {
            self.leave(0);
            self.end("ret ptr null");
        } else {
            // `none` and `err` are both variant 1.
            self.line("store i32 1, ptr %out");
            let (from, to) = if nullable { (Vec::new(), Vec::new()) } else { (self.g.layouts.parts(&source, 1), self.g.layouts.parts(&target, 1)) };
            for ((part, from), (_, to)) in from.into_iter().zip(to) {
                let (from, to) = (self.offset(&result, from), self.offset("%out", to));
                let error = self.load(&part, &from);
                self.store(&part, &error, &to);
            }
            self.leave(0);
            self.end("ret void");
        }
        self.start(&good);
        if nullable {
            return (None, result);
        }
        let at = self.g.layouts.parts(&source, 0)[0].1;
        let at = self.offset(&result, at);
        let value = self.load(ty, &at);
        (Some(at), value)
    }

    /// Keeps a value until `release`, so that leaving the function early frees it.
    pub fn hold(&mut self, value: &Value, at: &str) -> Option<usize> {
        let ty = self.ty(&value.ty);
        if value.owned && self.owns_memory(&ty) { Some(self.own(Owned::Value { at: at.to_string(), ty, flag: None })) } else { None }
    }
}
