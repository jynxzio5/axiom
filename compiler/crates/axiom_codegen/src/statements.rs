//! Statements. Every statement is a scope of its own for the values nobody gave a name.

use crate::function::{Function, Loop, Place};
use crate::layout::LEN;
use axiom_ast::BinaryOp;
use axiom_check::program::{LocalId, LocalKind, Statement, Value, ValueKind};
use axiom_check::types::Ty;

impl Function<'_, '_> {
    pub fn statements(&mut self, statements: &[Statement]) {
        for statement in statements {
            self.open();
            let declared = self.statement(statement);
            self.close();
            // A variable outlives its statement: it is freed at the end of the block around it.
            if let Some(id) = declared {
                self.own_local(id);
            }
        }
    }

    /// Statements with a scope of their own.
    pub fn block_of(&mut self, statements: &[Statement]) {
        self.open();
        self.statements(statements);
        self.close();
    }

    fn statement(&mut self, statement: &Statement) -> Option<LocalId> {
        match statement {
            Statement::Let(id, value) => {
                self.declare(*id, value);
                return Some(*id);
            }
            Statement::Assign { target, op, value } => self.assign(target, *op, value),
            Statement::Return(value, _) => self.give_back(value.as_ref()),
            Statement::If { condition, then, otherwise } => {
                let condition = self.condition(condition);
                let (yes, no, after) = (self.label(), self.label(), self.label());
                self.branch(&condition, &yes, if otherwise.is_empty() { &after } else { &no });
                self.start(&yes);
                self.block_of(then);
                self.jump(&after);
                if !otherwise.is_empty() {
                    self.start(&no);
                    self.block_of(otherwise);
                }
                self.start(&after);
            }
            Statement::While { condition, body } => {
                let (head, inside, after) = (self.label(), self.label(), self.label());
                self.start(&head);
                let condition = self.condition(condition);
                self.branch(&condition, &inside, &after);
                self.start(&inside);
                self.loop_body(body, &head, &after);
                self.jump(&head);
                self.start(&after);
            }
            Statement::ForRange { local, start, end, body } => self.count_loop(*local, start, end, body),
            Statement::ForList { local, items, own, body } => self.list_loop(*local, items, *own, body),
            Statement::Break(_) => {
                let (end, depth) = self.loops.last().map(|l| (l.end.clone(), l.depth)).expect("the checker allows `break` only in loops");
                self.leave(depth);
                self.jump(&end);
            }
            Statement::Continue(_) => {
                let (next, depth) = self.loops.last().map(|l| (l.next.clone(), l.depth)).expect("the checker allows `continue` only in loops");
                self.leave(depth);
                self.jump(&next);
            }
            Statement::Value(value) => match &value.kind {
                ValueKind::Match(matched) => self.match_value(matched, &Ty::Unit, None),
                _ => {
                    self.read(value);
                }
            },
        }
        None
    }

    fn condition(&mut self, value: &Value) -> String {
        self.open();
        let result = self.read(value);
        self.close();
        result
    }

    fn declare(&mut self, id: LocalId, value: &Value) {
        let ty = self.ty(&value.ty);
        if self.locals[id].kind == LocalKind::Borrowed && self.scalar(&ty).is_none() {
            // Another name for something that exists.
            let at = self.read(value);
            self.places[id] = Place { at, flag: None };
            return;
        }
        let slot = self.slot(&ty);
        self.write(value, &slot);
        self.places[id] = Place { at: slot, flag: None };
    }

    fn assign(&mut self, target: &Value, op: Option<BinaryOp>, value: &Value) {
        let ty = self.ty(&target.ty);
        if let Some(op) = op {
            let change = self.read(value);
            let at = self.address(target);
            let old = self.load(&ty, &at);
            let new = self.calculate(op, &ty, &old, &change, target.span.to(value.span));
            self.store(&ty, &new, &at);
            return;
        }
        let new = self.take(value);
        let held = self.hold(value, &new);
        let at = self.address(target);
        self.release(held);
        let flag = if let ValueKind::Local(id) = &target.kind { self.places[*id].flag.clone() } else { None };
        // `x = y` for plain data: both may be the same memory, which is fine for a flat copy.
        match flag {
            Some(flag) => {
                let there = self.value(&format!("load i1, ptr {flag}"));
                self.when(&there, |f| f.free(&at, &ty));
                self.store(&ty, &new, &at);
                self.line(&format!("store i1 true, ptr {flag}"));
            }
            None => {
                self.free(&at, &ty);
                self.store(&ty, &new, &at);
            }
        }
    }

    fn give_back(&mut self, value: Option<&Value>) {
        let ty = self.result.clone();
        let Some(value) = value else {
            self.leave(0);
            self.end("ret void");
            return;
        };
        let result = self.take(value);
        if value.ty == Ty::Never {
            self.end("unreachable");
            return;
        }
        match self.scalar(&ty) {
            _ if ty == Ty::Unit => {
                self.leave(0);
                self.end("ret void");
            }
            Some(scalar) => {
                self.leave(0);
                self.end(&format!("ret {scalar} {result}"));
            }
            None => {
                self.store(&ty, &result, "%out");
                self.leave(0);
                self.end("ret void");
            }
        }
    }

    fn loop_body(&mut self, body: &[Statement], next: &str, end: &str) {
        self.loops.push(Loop { next: next.to_string(), end: end.to_string(), depth: self.scopes.len() });
        self.block_of(body);
        self.loops.pop();
    }

    fn count_loop(&mut self, local: LocalId, start: &Value, end: &Value, body: &[Statement]) {
        let ty = self.ty(&start.ty);
        let scalar = self.scalar(&ty).expect("a loop counts with whole numbers");
        let (first, last) = (self.read(start), self.read(end));
        let slot = self.slot(&ty);
        self.places[local] = Place { at: slot.clone(), flag: None };
        self.line(&format!("store {scalar} {first}, ptr {slot}"));
        let (head, inside, next, after) = (self.label(), self.label(), self.label(), self.label());
        self.start(&head);
        let i = self.value(&format!("load {scalar}, ptr {slot}"));
        let more = self.compare(BinaryOp::Less, &ty, &i, &last);
        self.branch(&more, &inside, &after);
        self.start(&inside);
        self.loop_body(body, &next, &after);
        self.start(&next);
        // Can't overflow: the number was smaller than the end.
        let i = self.value(&format!("load {scalar}, ptr {slot}"));
        let i = self.value(&format!("add {scalar} {i}, 1"));
        self.line(&format!("store {scalar} {i}, ptr {slot}"));
        self.jump(&head);
        self.start(&after);
    }

    fn list_loop(&mut self, local: LocalId, items: &Value, own: bool, body: &[Statement]) {
        let list_ty = self.ty(&items.ty);
        let Ty::List(item) = list_ty.clone() else {
            self.map_loop(local, items, &list_ty, body);
            return;
        };
        let list = if own { self.take(items) } else { self.read(items) };
        let (data, len) = (self.value(&format!("load ptr, ptr {list}")), self.load_i64(&list, LEN));
        let (counter, size) = (self.stack(8, 8), self.size(&item));
        self.store_i64("0", &counter, 0);
        let rest = own.then(|| self.own_rest(&list, &counter, &list_ty));
        let (head, inside, after) = (self.label(), self.label(), self.label());
        self.start(&head);
        let i = self.load_i64(&counter, 0);
        let more = self.value(&format!("icmp slt i64 {i}, {len}"));
        self.branch(&more, &inside, &after);
        self.start(&inside);
        // Counted before the body runs: this item belongs to the variable now, the rest to the list.
        let next = self.value(&format!("add i64 {i}, 1"));
        self.store_i64(&next, &counter, 0);
        let at = self.item(&data, &i, size);
        self.loops.push(Loop { next: head.clone(), end: after.clone(), depth: self.scopes.len() });
        self.open();
        self.bind(local, &item, &at);
        self.statements(body);
        self.close();
        self.loops.pop();
        self.jump(&head);
        self.start(&after);
        // The scope of the statement frees what is left of the list.
        let _ = rest;
    }

    /// Goes over the entries of a map and leaves out its gaps.
    fn map_loop(&mut self, local: LocalId, items: &Value, ty: &Ty, body: &[Statement]) {
        let map = self.read(items);
        let (list, place) = self.map_places(&map, ty);
        let (data, len, size) = (self.value(&format!("load ptr, ptr {list}")), self.load_i64(&list, LEN), self.size(&place));
        let entry = self.ty(&self.locals[local].ty);
        let counter = self.stack(8, 8);
        self.store_i64("0", &counter, 0);
        let (head, inside, found, after) = (self.label(), self.label(), self.label(), self.label());
        self.start(&head);
        let i = self.load_i64(&counter, 0);
        let more = self.value(&format!("icmp slt i64 {i}, {len}"));
        self.branch(&more, &inside, &after);
        self.start(&inside);
        let next = self.value(&format!("add i64 {i}, 1"));
        self.store_i64(&next, &counter, 0);
        let at = self.item(&data, &i, size);
        let (taken, at) = self.map_entry(&at, &place);
        self.branch(&taken, &found, &head);
        self.start(&found);
        self.loops.push(Loop { next: head.clone(), end: after.clone(), depth: self.scopes.len() });
        self.open();
        self.bind(local, &entry, &at);
        self.statements(body);
        self.close();
        self.loops.pop();
        self.jump(&head);
        self.start(&after);
    }

    /// Gives a variable the value at `at`: taken over, copied or borrowed, as the checker decided.
    pub fn bind(&mut self, id: LocalId, ty: &Ty, at: &str) {
        if self.locals[id].kind == LocalKind::Borrowed && self.scalar(ty).is_none() {
            self.places[id] = Place { at: at.to_string(), flag: None };
            return;
        }
        let slot = self.slot(ty);
        let value = self.load(ty, at);
        self.store(ty, &value, &slot);
        self.places[id] = Place { at: slot, flag: None };
        self.own_local(id);
    }
}
