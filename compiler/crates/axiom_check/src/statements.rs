//! Checks function bodies, statement by statement.

use crate::checker::{Checker, MAIN};
use crate::program::*;
use crate::types::{FunctionId, Ty};
use axiom_ast::{self as ast, BinaryOp, Mode, StmtKind};
use axiom_diagnostics::{Diagnostic, Span};
use std::collections::BTreeMap;

pub struct FunctionChecker<'c, 'a> {
    pub c: &'c mut Checker<'a>,
    pub module: usize,
    pub generics: Vec<GenericDef>,
    pub result: Ty,
    pub result_span: Span,
    pub from: Option<usize>,
    pub parameters: usize,
    pub locals: Vec<Local>,
    /// The names of each open block.
    pub scopes: Vec<Vec<(String, LocalId)>>,
    pub loops: usize,
    /// Set by `unsafe` for the call directly after it.
    /// The calls that the `unsafe` around them covers, and whether one of them needs it.
    pub marked: Vec<Span>,
    pub mark_used: bool,
    /// The variable that is being declared, for a closure that wants to call itself.
    pub declaring: Option<String>,
    /// The signature, when this is a closure.
    pub closure: Option<Span>,
    /// The locals that stand for the variables around a closure.
    pub outside: std::ops::Range<LocalId>,
    /// Those that are used, and where first.
    pub used: BTreeMap<LocalId, Span>,
    /// The arguments that are being checked go to a function that starts threads.
    pub to_threads: bool,
    /// The body belongs to a closure that runs on another thread.
    pub on_thread: bool,
}

impl Checker<'_> {
    pub fn check_functions(&mut self) {
        for (id, tree) in std::mem::take(&mut self.bodies) {
            if self.syntax_errors.iter().any(|e| e.file == tree.span.file && e.start >= tree.span.start && e.start <= tree.span.end) {
                if self.names.is_none() {
                    continue;
                }
                // An editor wants to know the names while the text is unfinished, but not what follows from the gap.
                let errors = self.errors.len();
                self.check_body(id, &tree);
                self.errors.truncate(errors);
                continue;
            }
            let body = self.check_body(id, &tree);
            self.program.functions[id.0 as usize].body = Some(body);
        }
    }

    fn check_body(&mut self, id: FunctionId, tree: &ast::Block) -> Body {
        let def = self.program.function(id);
        let (module, mut generics, result, from, span) = (def.module, def.generics.clone(), def.result.clone(), def.from, def.span);
        if let Some(interface) = crate::checker::needed_of_items(&def.name).filter(|_| module == crate::checker::PRELUDE) {
            let interface = self.prelude_interface(interface);
            generics.iter_mut().for_each(|g| g.bounds.push(interface));
        }
        let params = def.params.clone();
        let errors = self.errors.len();
        let mut f = FunctionChecker {
            c: self,
            module,
            generics,
            result: result.clone(),
            result_span: span,
            from,
            parameters: params.len(),
            locals: Vec::new(),
            scopes: vec![Vec::new()],
            loops: 0,
            marked: Vec::new(),
            mark_used: false,
            declaring: None,
            closure: None,
            outside: 0..0,
            used: BTreeMap::new(),
            to_threads: false,
            on_thread: false,
        };
        for p in params {
            let kind = match p.mode {
                Mode::Read => LocalKind::Borrowed,
                Mode::Mut => LocalKind::Changed,
                Mode::Own => LocalKind::Owned,
            };
            f.scopes[0].push((p.name.clone(), f.locals.len()));
            f.locals.push(Local { name: p.name, ty: p.ty, kind, mutable: false, moved: false, span: p.span, word: None });
        }
        let block = f.whole_body(tree);
        let sound = f.c.errors.len() == errors;
        Body { sound, locals: f.locals, block }
    }
}

impl FunctionChecker<'_, '_> {
    /// Checks the body of a function or closure, and that it always returns what it should.
    pub fn whole_body(&mut self, tree: &ast::Block) -> Vec<Statement> {
        let (block, ends) = self.block(tree, true);
        if !ends && !matches!(self.result, Ty::Unit | Ty::Error) {
            let last = Span { start: tree.span.end - 1, ..tree.span };
            let wrong = format!("this function can reach its end without returning {}", self.a(&self.result));
            let no_value = matches!(block.last(), Some(Statement::Value(value)) if value.ty == Ty::Unit);
            let error = match tree.statements.last() {
                // The habit of leaving out the last `return`.
                Some(ast::Stmt { kind: StmtKind::Expr(_), span }) if !no_value => Diagnostic::with_edit("missing-return", *span, "this value is not returned; `return` is always written", span.before(), "return "),
                Some(ast::Stmt { kind: StmtKind::Match(_), span }) => {
                    Diagnostic::new("missing-return", *span, wrong, "write `return` in front of this `match` if its cases are values, or `return` in every case")
                }
                _ => Diagnostic::new("missing-return", last, wrong, "add a `return` with a value before this `}`"),
            };
            self.c.errors.retain(|e| !(e.code == "unused-value" && e.span == error.span));
            self.error(error);
        }
        block
    }

    pub fn error(&mut self, error: Diagnostic) {
        self.c.error(error);
    }

    pub fn find(&self, name: &str) -> Option<LocalId> {
        self.scopes.iter().rev().flat_map(|s| s.iter().rev()).find(|(n, _)| n == name).map(|(_, id)| *id)
    }

    /// Adds a variable to the current block.
    pub fn add_local(&mut self, name: &str, span: Span, ty: Ty, kind: LocalKind, word: Option<(Span, bool)>) -> LocalId {
        if name != "_" {
            if let Some(other) = self.find(name) {
                let first = self.c.sources.start_of(self.locals[other].span);
                let wrong = format!("`{name}` is already declared at {first}, and one name means one value");
                self.error(Diagnostic::new("duplicate-name", span, wrong, format!("choose another name, such as `{name}2`, here and where this value is used")));
            } else if name.starts_with(char::is_uppercase) {
                let wrong = "a variable's name is written in small letters";
                self.error(Diagnostic::with_edit("naming", span, wrong, span, crate::declarations::snake_case(name)));
            }
        } else if word.is_some() {
            let wrong = "`_` can't hold a value";
            self.error(Diagnostic::new("naming", span, wrong, "give the variable a name; to leave out a case, write `_` in a `match`"));
        }
        self.c.note_variable(self.module, name, span, &ty, kind, word.map(|w| w.1));
        let id = self.locals.len();
        self.locals.push(Local { name: name.to_string(), ty, kind, mutable: word.is_some_and(|w| w.1), moved: false, span, word: word.map(|w| w.0) });
        self.scopes.last_mut().expect("a block is open").push((name.to_string(), id));
        id
    }

    /// Checks a block. The second result says that its end is never reached.
    pub fn block(&mut self, block: &ast::Block, function: bool) -> (Vec<Statement>, bool) {
        if !function {
            self.scopes.push(Vec::new());
        }
        let mut statements = Vec::new();
        let mut ends = false;
        for statement in &block.statements {
            if ends {
                let wrong = "this is never reached";
                self.error(Diagnostic::new("unreachable", statement.span, wrong, "delete it, or move it before the statement that leaves this block"));
                break;
            }
            ends = self.statement(statement, &mut statements);
        }
        if !function {
            self.scopes.pop();
        }
        (statements, ends)
    }

    fn statement(&mut self, statement: &ast::Stmt, out: &mut Vec<Statement>) -> bool {
        match &statement.kind {
            StmtKind::Let { mutable, name, value } => {
                self.declaring = Some(name.text.clone());
                let value = self.value(value, None);
                self.declaring = None;
                let value = if *mutable { self.own(value) } else { self.own_or_borrow(value) };
                let never = value.ty == Ty::Never;
                if value.ty == Ty::Unit {
                    let wrong = "this call returns nothing that a variable could hold";
                    self.error(Diagnostic::with_edit("type-mismatch", value.span, wrong, statement.span.to(value.span.before()).before().to(value.span.before()), ""));
                }
                let copy = self.c.program.is_copy(&value.ty);
                let kind = if value.owned || copy { LocalKind::Owned } else { LocalKind::Borrowed };
                let word = Span { end: statement.span.start + 3, ..statement.span };
                let id = self.add_local(&name.text, name.span, value.ty.clone(), kind, Some((word, *mutable)));
                out.push(Statement::Let(id, value));
                never
            }
            StmtKind::Assign { target, op, value } => {
                self.assign(target, *op, value, out);
                false
            }
            StmtKind::Return(value) => {
                let value = value.as_ref().map(|v| self.returned(v));
                if value.is_none() && !matches!(self.result, Ty::Unit | Ty::Error) {
                    let wrong = format!("this function returns {}, but there is no value here", self.a(&self.result));
                    self.error(Diagnostic::new("type-mismatch", statement.span, wrong, "write the value after `return`"));
                }
                out.push(Statement::Return(value, statement.span));
                true
            }
            StmtKind::If(tree) => {
                let condition = self.condition(&tree.condition);
                let (then, then_ends) = self.block(&tree.then, false);
                let (otherwise, else_ends) = match &tree.otherwise {
                    None => (Vec::new(), false),
                    Some(ast::Else::Block(block)) => self.block(block, false),
                    Some(ast::Else::If(inner)) => {
                        let mut statements = Vec::new();
                        let ends = self.statement(inner, &mut statements);
                        (statements, ends)
                    }
                };
                out.push(Statement::If { condition, then, otherwise });
                then_ends && else_ends
            }
            StmtKind::While { condition, body } => {
                let forever = matches!(condition.kind, ast::ExprKind::Bool(true));
                let condition = self.condition(condition);
                self.loops += 1;
                let (body, _) = self.block(body, false);
                self.loops -= 1;
                let ends = forever && !has_break(&body);
                out.push(Statement::While { condition, body });
                ends
            }
            StmtKind::For { name, own, items, body } => {
                self.for_loop(name, *own, items, body, out);
                false
            }
            StmtKind::Match(tree) => {
                let (value, ends) = self.match_value(tree, None, statement.span, false);
                out.push(Statement::Value(value));
                ends
            }
            StmtKind::Break | StmtKind::Continue => {
                let word = if matches!(statement.kind, StmtKind::Break) { "break" } else { "continue" };
                if self.loops == 0 {
                    let wrong = format!("`{word}` stands outside a loop");
                    self.error(Diagnostic::new("loop", statement.span, wrong, "delete it, or use `return` to leave the function"));
                }
                out.push(if word == "break" { Statement::Break(statement.span) } else { Statement::Continue(statement.span) });
                true
            }
            StmtKind::Expr(tree) => {
                let value = self.value(tree, None);
                let ends = value.ty == Ty::Never;
                self.unused(&value);
                out.push(Statement::Value(value));
                ends
            }
        }
    }

    /// Reports values that a statement throws away but shouldn't.
    pub fn unused(&mut self, value: &Value) {
        if value.ty.has_error() || matches!(value.ty, Ty::Unit | Ty::Never) {
            return;
        }
        if let Some(args) = self.c.arguments_of(&value.ty, "Result") {
            let wrong = format!("this can fail with `{}`, and the failure is ignored", self.show(&args[1]));
            let error = match self.c.arguments_of(&self.result, "Result") {
                Some(result) if result[1] == args[1] => Diagnostic::with_edit("unused-result", value.span, wrong, value.span.after(), "?"),
                _ => Diagnostic::new("unused-result", value.span, wrong, "handle both cases: `match ... { ok(_) => ...` and `err(e) => ... }`"),
            };
            self.error(error);
            return;
        }
        let is = |module: &str, name: &str| matches!(&value.ty, Ty::Named(id, _) if self.c.program.is_library_type(*id, module, name));
        if is("std.http", "Request") {
            self.error(Diagnostic::with_edit("unused-value", value.span, "nothing sends this request", value.span.after(), ".send()"));
        } else if is("std.http", "Server") {
            let wrong = "nothing keeps this server, so the program would wait right here until it was stopped";
            self.error(Diagnostic::new("unused-value", value.span, wrong, "keep it with `let server = ...`, and call `server.wait()` where the program has nothing else to do"));
        } else if is("std.thread", "Thread") {
            let wrong = "nothing keeps this thread, so the program would wait right here until it has ended";
            self.error(Diagnostic::new("unused-value", value.span, wrong, "keep it, such as in `let worker = ...`, or `push` it to a list; the program waits for it where that is freed"));
        } else if !matches!(value.kind, ValueKind::Call(..) | ValueKind::Try(_) | ValueKind::Match(_)) {
            let wrong = "this value is not used";
            self.error(Diagnostic::new("unused-value", value.span, wrong, "delete it, or use it, such as in `let x = ...` or `return ...`"));
        }
    }

    fn condition(&mut self, tree: &ast::Expr) -> Value {
        self.expect(tree, &Ty::Bool)
    }

    fn returned(&mut self, tree: &ast::Expr) -> Value {
        let result = self.result.clone();
        if result == Ty::Unit {
            let value = self.value(tree, None);
            if !matches!(value.ty, Ty::Unit | Ty::Never | Ty::Error) {
                let wrong = format!("this function has no result type, but returns {}", self.a(&value.ty));
                let ty = self.show(&value.ty);
                let error = match self.closure {
                    Some(head) => Diagnostic::with_edit("type-mismatch", value.span, wrong, head.after(), format!(" -> {ty}")),
                    None => Diagnostic::new("type-mismatch", value.span, wrong, format!("write `-> {ty}` after the parameters, or return without a value")),
                };
                // The same mistake at every `return` is one mistake.
                self.result = Ty::Error;
                self.error(error);
            }
            return value;
        }
        let value = self.expect(tree, &result);
        if self.from.is_none() {
            return self.own(value);
        }
        self.check_borrowed_result(&value);
        value
    }

    /// In a function with `from`, the result must be a borrow, a plain copy or a fixed text.
    fn check_borrowed_result(&mut self, value: &Value) {
        if value.ty.has_error() || self.c.program.is_copy(&value.ty) {
            return;
        }
        match &value.kind {
            ValueKind::Text(_) => {}
            ValueKind::Match(matched) => matched.arms.iter().filter_map(|a| a.value.as_ref()).for_each(|v| self.check_borrowed_result(v)),
            ValueKind::Variant(_, parts) => parts.iter().for_each(|v| self.check_borrowed_result(v)),
            _ if value.owned => {
                let name = self.from.map(|i| self.locals[i].name.clone()).unwrap_or_default();
                let wrong = format!("this is a new value, but the signature promises a borrow `from {name}`");
                self.error(Diagnostic::new("borrow", value.span, wrong, format!("return a part of `{name}`, or remove `from {name}` from the signature and return values of your own")));
            }
            _ => {}
        }
    }

    fn assign(&mut self, target: &ast::Expr, op: Option<BinaryOp>, value: &ast::Expr, out: &mut Vec<Statement>) {
        if let ast::ExprKind::Name(name) = &target.kind
            && self.find(name).is_none()
            && self.c.lookup(self.module, name).is_none()
            && op.is_none()
        {
            let wrong = format!("there is no variable `{name}` yet");
            self.value(value, None);
            self.c.unknown_name(Diagnostic::with_edit("unknown-name", target.span, wrong, target.span.before(), "var "));
            return;
        }
        let place = self.value(target, None);
        let shared = matches!(&place.ty, Ty::Named(id, _) if self.c.program.is_library_type(*id, "std.thread", "Shared"));
        if shared {
            // Changing what is inside is the usual wish; a whole new `Shared` value is allowed in a `var`.
            let errors = self.c.errors.len();
            let inner = self.value(value, None);
            if let Some(text) = self.shared_change(&place, op, &inner).filter(|_| !inner.ty.has_error()) {
                let all = target.span.to(inner.span);
                self.error(Diagnostic::with_edit("one-form", all, "a `Shared` value changes in a closure, while no other thread can use it", all, text));
                return;
            }
            self.c.errors.truncate(errors);
        }
        let good = self.changeable(&place, "changing it");
        let value = self.expect(value, &place.ty);
        if let (None, ValueKind::Index(map, key)) = (op, &place.kind)
            && self.c.program.map_types(&map.ty).is_some()
        {
            let all = target.span.to(value.span);
            let text = |span: Span| self.c.sources.text(span).to_string();
            let copy = |v: &Value| {
                let moves = matches!(v.kind, ValueKind::Local(id) if self.locals[id].kind == LocalKind::Owned && std::ptr::eq(v, &value));
                if v.owned || moves || self.c.program.is_copy(&v.ty) { "" } else { ".clone()" }
            };
            let fixed = format!("{}.set({}{}, {}{})", text(map.span), text(key.span), copy(key), text(value.span), copy(&value));
            self.error(Diagnostic::with_edit("one-form", all, "a value is put into a map with `set`", all, fixed));
            return;
        }
        if let Some(op) = op
            && !place.ty.is_number()
            && !place.ty.has_error()
        {
            let (name, wrong) = (self.c.sources.text(place.span).to_string(), format!("`{}=` needs numbers, but this is {}", op.sign(), self.a(&place.ty)));
            let error = match (&place.ty, op) {
                (Ty::Str, BinaryOp::Add) => {
                    let all = target.span.to(value.span);
                    Diagnostic::with_edit("type-mismatch", all, wrong, all, format!("{name} = {}", self.text_of(&[&place, &value])))
                }
                (Ty::List(_), BinaryOp::Add) => Diagnostic::new("type-mismatch", place.span, wrong, format!("add one item with `{name}.push(item)`")),
                _ => Diagnostic::new("type-mismatch", place.span, wrong, "assign the new value with `=`"),
            };
            self.error(error);
            return;
        }
        let value = self.own(value);
        if good {
            out.push(Statement::Assign { target: place, op, value });
        }
    }

    /// How `hits += 1` is written for a `Shared` value.
    fn shared_change(&self, place: &Value, op: Option<BinaryOp>, value: &Value) -> Option<String> {
        let Ty::Named(id, args) = &place.ty else { return None };
        if !self.c.program.is_library_type(*id, "std.thread", "Shared") || value.ty == place.ty {
            return None;
        }
        let text = |span: Span| self.c.sources.text(span).to_string();
        let sign = op.map_or(String::new(), |op| op.sign().to_string());
        Some(format!("{}.change(fn(mut value: {}) {{ value {sign}= {} }})", text(place.span), self.show(&args[0]), text(value.span)))
    }

    fn for_loop(&mut self, name: &ast::Name, own: Option<Span>, items: &ast::Expr, body: &ast::Block, out: &mut Vec<Statement>) {
        if let ast::ExprKind::Range(start, end) = &items.kind {
            let (start, end) = self.same_numbers(start, end);
            if !start.ty.is_int() && !start.ty.has_error() {
                let wrong = format!("a loop counts with whole numbers, not with `{}`", self.show(&start.ty));
                self.error(Diagnostic::new("type-mismatch", start.span.to(end.span), wrong, "convert both ends with `int(...)`"));
            }
            if let Some(own) = own {
                self.error(Diagnostic::with_edit("one-form", own, "numbers are copied, `own` means nothing here", own, ""));
            }
            self.scopes.push(Vec::new());
            let local = self.add_local(&name.text, name.span, start.ty.clone(), LocalKind::Owned, None);
            let body = self.loop_body(body);
            out.push(Statement::ForRange { local, start, end, body });
            return;
        }
        let mut list = self.value(items, None);
        let item = match &list.ty {
            Ty::List(of) => (**of).clone(),
            Ty::Error => Ty::Error,
            map if self.c.program.map_types(map).is_some() => {
                self.map_loop(name, own, list, body, out);
                return;
            }
            channel if self.c.program.channel_type(channel).is_some() => {
                self.channel_loop(name, own, list, body, out);
                return;
            }
            other => {
                let text = self.c.sources.text(list.span).to_string();
                let wrong = format!("a loop goes over a `List` or a range, not over {}", self.a(other));
                let fix = match other {
                    Ty::Str => format!("write `{text}.chars()`, `{text}.lines()` or `{text}.split(\",\")`"),
                    Ty::Int(_) => format!("count from 0 with `0..{text}`"),
                    Ty::Pool(_) => format!("go over the ids with `{text}.ids()` and use `{text}[id]`"),
                    _ => self.advice(other, "for", &text).unwrap_or("make a list of what the loop should go over".to_string()),
                };
                self.error(Diagnostic::new("type-mismatch", list.span, wrong, fix));
                Ty::Error
            }
        };
        list = self.taken_apart(list, own);
        let owned = list.owned;
        self.scopes.push(Vec::new());
        let kind = if owned || self.c.program.is_copy(&item) { LocalKind::Owned } else { LocalKind::Borrowed };
        let local = self.add_local(&name.text, name.span, item, kind, None);
        let body = self.loop_body(body);
        out.push(Statement::ForList { local, items: list, own: owned, body });
    }

    /// `for entry in map`: looks at each entry, in the order the keys were added.
    fn map_loop(&mut self, name: &ast::Name, own: Option<Span>, map: Value, body: &ast::Block, out: &mut Vec<Statement>) {
        if let Some(own) = own {
            let wrong = "a map can't be taken apart";
            self.error(Diagnostic::with_edit("one-form", own, wrong, own, ""));
        }
        let Ty::Named(_, args) = &map.ty else { unreachable!("a map is a struct") };
        let entry = Ty::Named(self.c.prelude_type("MapEntry"), args.clone());
        self.scopes.push(Vec::new());
        let kind = if self.c.program.is_copy(&entry) { LocalKind::Owned } else { LocalKind::Borrowed };
        let local = self.add_local(&name.text, name.span, entry, kind, None);
        let body = self.loop_body(body);
        out.push(Statement::ForList { local, items: map, own: false, body });
    }

    /// `for message in channel` is a loop that receives until there is nothing left:
    /// `while true { match channel.receive() { some(message) => ...  none => break } }`.
    fn channel_loop(&mut self, name: &ast::Name, own: Option<Span>, channel: Value, body: &ast::Block, out: &mut Vec<Statement>) {
        let span = channel.span;
        if let Some(own) = own {
            let wrong = "every message already belongs to you";
            self.error(Diagnostic::with_edit("one-form", own, wrong, own, ""));
        }
        if channel.owned {
            let wrong = "this channel has no name, so nobody else can send to it";
            self.error(Diagnostic::new("borrow", span, wrong, "give it a variable of its own first"));
        }
        let message = self.c.program.channel_type(&channel.ty).expect("it is a channel").clone();
        let receive = self.c.methods_of(&channel.ty, &[]).0.into_iter().find(|(n, _)| n == "receive").expect("the library has it").1;
        let option = Ty::Named(self.c.prelude_type("Option"), vec![message.clone()].into());
        let call = ValueKind::Call(Callee::Function(receive, vec![message.clone()]), vec![Argument { mode: Mode::Read, value: channel }]);
        let subject = self.new_value(call, option, span);
        self.scopes.push(Vec::new());
        let local = self.add_local(&name.text, name.span, message, LocalKind::Owned, None);
        let body = self.loop_body(body);
        let arms = vec![
            MatchArm { pattern: Pattern::Variant(0, vec![Pattern::Bind(local)]), body, value: None },
            MatchArm { pattern: Pattern::Variant(1, Vec::new()), body: vec![Statement::Break(span)], value: None },
        ];
        let step = self.new_value(ValueKind::Match(Box::new(MatchValue { subject, own: true, arms })), Ty::Unit, span);
        let forever = Value { kind: ValueKind::Bool(true), ty: Ty::Bool, span, owned: false };
        out.push(Statement::While { condition: forever, body: vec![Statement::Value(step)] });
    }

    /// For `match` and `for`: `own x` moves the variable, a new value is taken apart anyway.
    pub fn taken_apart(&mut self, value: Value, own: Option<Span>) -> Value {
        let Some(word) = own else { return value };
        if value.owned {
            let wrong = "this is a new value, its parts already belong to you";
            self.error(Diagnostic::with_edit("one-form", word, wrong, word, ""));
            return value;
        }
        self.own(value)
    }

    fn loop_body(&mut self, body: &ast::Block) -> Vec<Statement> {
        self.loops += 1;
        let (body, _) = self.block(body, false);
        self.loops -= 1;
        self.scopes.pop();
        body
    }

    /// Whether a name of the module may be used here although it isn't `pub`.
    pub fn same_module(&self, module: usize) -> bool {
        self.module == module || self.c.modules[self.module].library && self.c.modules[module].library && module != MAIN
    }
}

fn has_break(body: &[Statement]) -> bool {
    body.iter().any(|s| match s {
        Statement::Break(_) => true,
        Statement::If { then, otherwise, .. } => has_break(then) || has_break(otherwise),
        Statement::Value(Value { kind: ValueKind::Match(m), .. }) | Statement::Let(_, Value { kind: ValueKind::Match(m), .. }) | Statement::Return(Some(Value { kind: ValueKind::Match(m), .. }), _) => {
            m.arms.iter().any(|a| has_break(&a.body))
        }
        _ => false,
    })
}
