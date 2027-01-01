//! Writes one LLVM function: instructions, blocks, memory on the stack, and what has to be freed where.

use crate::generator::{Generator, Instance};
use axiom_ast::Mode;
use axiom_check::program::{Local, LocalKind, Statement};
use axiom_check::types::Ty;
use axiom_diagnostics::Span;
use std::fmt::Write;

/// Something the function owns and has to free when the block ends.
#[derive(Clone)]
pub struct Cleanup {
    id: usize,
    pub what: Owned,
}

#[derive(Clone)]
pub enum Owned {
    /// A value in memory. The flag says whether it is still there.
    Value { at: String, ty: Ty, flag: Option<String> },
    /// A list whose items are taken one after the other: those from `next` on are still there.
    Rest { list: String, next: String, ty: Ty },
}

pub struct Loop {
    pub next: String,
    pub end: String,
    /// How many scopes are open outside the loop.
    pub depth: usize,
}

/// Where a variable is.
#[derive(Clone, Default)]
pub struct Place {
    pub at: String,
    /// Says whether the variable still has its value, when it may have been moved.
    pub flag: Option<String>,
}

pub struct Function<'g, 'p> {
    pub g: &'g mut Generator<'p>,
    /// The types that stand for the type parameters.
    pub args: Vec<Ty>,
    pub locals: &'p [Local],
    pub places: Vec<Place>,
    pub loops: Vec<Loop>,
    pub result: Ty,
    /// A hidden last parameter: `%place` in library functions, `%env` in code that is called through a value.
    pub hidden: Option<&'static str>,
    pub scopes: Vec<Vec<Cleanup>>,
    /// Memory on the stack, all at the start of the function.
    head: String,
    body: String,
    block: String,
    /// The current block already left.
    ended: bool,
    registers: usize,
    labels: usize,
    cleanups: usize,
}

impl<'g, 'p> Function<'g, 'p> {
    pub fn new(g: &'g mut Generator<'p>, args: Vec<Ty>, result: Ty) -> Function<'g, 'p> {
        Function {
            g,
            args,
            locals: &[],
            places: Vec::new(),
            loops: Vec::new(),
            result,
            hidden: None,
            scopes: vec![Vec::new()],
            head: String::new(),
            body: String::new(),
            block: "start".to_string(),
            ended: false,
            registers: 0,
            labels: 0,
            cleanups: 0,
        }
    }

    /// Writes a function of the program.
    pub fn instance(g: &'g mut Generator<'p>, (id, args): &Instance, name: &str) {
        let program = g.program;
        let def = program.function(*id);
        let body = def.body.as_ref().expect("only functions with a body are written");
        let hidden = g.in_library(*id).then_some("%place");
        let mut f = Function::new(g, args.clone(), def.result.substitute(args));
        f.locals = &body.locals;
        f.places = vec![Place::default(); body.locals.len()];
        f.hidden = hidden;
        let params: Vec<(Mode, Ty)> = def.params.iter().map(|p| (p.mode, p.ty.substitute(args))).collect();
        f.whole(name, &params, &body.block);
    }

    /// Writes a function from its parameters to its end. The parameters are its first variables.
    pub fn whole(mut self, name: &str, params: &[(Mode, Ty)], block: &'p [Statement]) {
        let f = &mut self;
        for (i, (mode, ty)) in params.iter().enumerate() {
            let value = format!("%p{i}");
            if *mode == Mode::Mut || f.scalar(ty).is_none() {
                f.places[i].at = value;
            } else {
                let slot = f.slot(ty);
                f.store(ty, &value, &slot);
                f.places[i].at = slot;
            }
            if *mode == Mode::Own {
                f.own_local(i);
            }
        }
        f.statements(block);
        if f.result == Ty::Unit {
            f.leave(0);
            f.end("ret void");
        } else {
            f.end("unreachable");
        }
        self.finish(name, params);
    }

    /// Puts the function into the module.
    pub fn finish(self, name: &str, params: &[(Mode, Ty)]) {
        let mut list = Vec::new();
        let result = match self.scalar(&self.result) {
            _ if matches!(self.result, Ty::Unit | Ty::Never) => "void",
            Some(scalar) => scalar,
            None => {
                list.push("ptr noalias %out".to_string());
                "void"
            }
        };
        for (i, (mode, ty)) in params.iter().enumerate() {
            let ty = if *mode == Mode::Mut { "ptr" } else { self.scalar(ty).unwrap_or("ptr") };
            list.push(format!("{ty} %p{i}"));
        }
        list.extend(self.hidden.map(|name| format!("ptr {name}")));
        self.finish_as(name, result, &list.join(", "));
    }

    pub fn finish_as(self, name: &str, result: &str, params: &str) {
        write!(self.g.out, "\ndefine internal {result} {name}({params}) #0 {{\nstart:\n{}{}}}\n", self.head, self.body).expect("writing to a text never fails");
    }

    // ---- instructions

    pub fn line(&mut self, text: &str) {
        if self.ended {
            // Never runs, but LLVM wants every instruction to be in a block.
            let label = self.label();
            self.start(&label);
        }
        self.body += "  ";
        self.body += text;
        self.body.push('\n');
    }

    /// Writes an instruction with a result.
    pub fn value(&mut self, text: &str) -> String {
        let name = format!("%v{}", self.registers);
        self.registers += 1;
        self.line(&format!("{name} = {text}"));
        name
    }

    /// Ends the block.
    pub fn end(&mut self, text: &str) {
        if !self.ended {
            self.line(text);
            self.ended = true;
        }
    }


    pub fn label(&mut self) -> String {
        self.labels += 1;
        format!("b{}", self.labels)
    }

    /// Starts a block; the one before continues into it.
    pub fn start(&mut self, label: &str) {
        self.jump(label);
        writeln!(self.body, "{label}:").expect("writing to a text never fails");
        self.block = label.to_string();
        self.ended = false;
    }

    pub fn jump(&mut self, label: &str) {
        self.end(&format!("br label %{label}"));
    }

    pub fn branch(&mut self, condition: &str, yes: &str, no: &str) {
        self.end(&format!("br i1 {condition}, label %{yes}, label %{no}"));
    }

    /// The block that is being written, for `phi`.
    pub fn block(&self) -> String {
        self.block.clone()
    }

    /// Runs `then` only if the condition holds.
    pub fn when(&mut self, condition: &str, then: impl FnOnce(&mut Self)) {
        let (yes, after) = (self.label(), self.label());
        self.branch(condition, &yes, &after);
        self.start(&yes);
        then(self);
        self.start(&after);
    }

    /// Stops the program if the condition holds. `report` calls the runtime.
    pub fn stop_if(&mut self, condition: &str, report: impl FnOnce(&mut Self)) {
        let (bad, good) = (self.label(), self.label());
        self.end(&format!("br i1 {condition}, label %{bad}, label %{good}, !prof !0"));
        self.start(&bad);
        report(self);
        self.end("unreachable");
        self.start(&good);
    }

    pub fn stop_if_with(&mut self, condition: &str, message: &str, span: Span) {
        let message = self.g.message(message);
        let place = self.place_of(span);
        self.stop_if(condition, |f| {
            f.g.declare_with("ax_panic_fixed", "void", "ptr, ptr", "#1");
            f.line(&format!("call void @ax_panic_fixed(ptr {message}, ptr {place})"));
        });
    }

    /// Counts from `from` to `to` (not included) and runs `each` with the number.
    pub fn count(&mut self, from: &str, to: &str, each: impl FnOnce(&mut Self, &str)) {
        let (head, body, after) = (self.label(), self.label(), self.label());
        let counter = self.stack(8, 8);
        self.line(&format!("store i64 {from}, ptr {counter}"));
        self.start(&head);
        let i = self.value(&format!("load i64, ptr {counter}"));
        let more = self.value(&format!("icmp slt i64 {i}, {to}"));
        self.branch(&more, &body, &after);
        self.start(&body);
        each(self, &i);
        let next = self.value(&format!("add i64 {i}, 1"));
        self.line(&format!("store i64 {next}, ptr {counter}"));
        self.jump(&head);
        self.start(&after);
    }

    // ---- memory

    pub fn ty(&self, ty: &Ty) -> Ty {
        if self.args.is_empty() { ty.clone() } else { ty.substitute(&self.args) }
    }

    pub fn scalar(&self, ty: &Ty) -> Option<&'static str> {
        self.g.layouts.scalar(ty)
    }

    pub fn size(&self, ty: &Ty) -> u64 {
        self.g.layouts.of(ty).size
    }

    /// Whether a value owns memory.
    pub fn owns_memory(&self, ty: &Ty) -> bool {
        !self.g.program.is_copy(ty)
    }

    pub fn stack(&mut self, size: u64, align: u64) -> String {
        let name = format!("%s{}", self.registers);
        self.registers += 1;
        writeln!(self.head, "  {name} = alloca [{size} x i8], align {align}").expect("writing to a text never fails");
        name
    }

    /// Memory on the stack for one value.
    pub fn slot(&mut self, ty: &Ty) -> String {
        let layout = self.g.layouts.of(ty);
        self.stack(layout.size, layout.align)
    }

    pub fn offset(&mut self, at: &str, bytes: u64) -> String {
        if bytes == 0 { at.to_string() } else { self.value(&format!("getelementptr inbounds i8, ptr {at}, i64 {bytes}")) }
    }

    /// The address of item number `index`.
    pub fn item(&mut self, items: &str, index: &str, size: u64) -> String {
        self.value(&format!("getelementptr inbounds [{size} x i8], ptr {items}, i64 {index}"))
    }

    /// A value in memory as it is handed around: numbers are loaded, everything else stays an address.
    pub fn load(&mut self, ty: &Ty, at: &str) -> String {
        match self.scalar(ty) {
            Some(scalar) => self.value(&format!("load {scalar}, ptr {at}")),
            None => at.to_string(),
        }
    }

    pub fn store(&mut self, ty: &Ty, value: &str, at: &str) {
        match self.scalar(ty) {
            Some(scalar) => self.line(&format!("store {scalar} {value}, ptr {at}")),
            None => {
                let layout = self.g.layouts.of(ty);
                self.g.declare("llvm.memcpy.p0.p0.i64", "void", "ptr, ptr, i64, i1");
                self.line(&format!("call void @llvm.memcpy.p0.p0.i64(ptr align {0} {at}, ptr align {0} {value}, i64 {1}, i1 false)", layout.align, layout.size));
            }
        }
    }

    pub fn load_i64(&mut self, at: &str, offset: u64) -> String {
        let at = self.offset(at, offset);
        self.value(&format!("load i64, ptr {at}"))
    }

    pub fn store_i64(&mut self, value: &str, at: &str, offset: u64) {
        let at = self.offset(at, offset);
        self.line(&format!("store i64 {value}, ptr {at}"));
    }

    /// Writes an empty text, list or pool: all zeros.
    pub fn store_empty(&mut self, ty: &Ty, at: &str) {
        let layout = self.g.layouts.of(ty);
        self.g.declare("llvm.memset.p0.i64", "void", "ptr, i8, i64, i1");
        self.line(&format!("call void @llvm.memset.p0.i64(ptr align {} {at}, i8 0, i64 {}, i1 false)", layout.align, layout.size));
    }

    /// The place for a message about a bug.
    pub fn place_of(&mut self, span: Span) -> String {
        if self.hidden == Some("%place") { "%place".to_string() } else { self.g.place(span) }
    }

    // ---- what has to be freed

    pub fn open(&mut self) {
        self.scopes.push(Vec::new());
    }

    /// Ends the innermost scope and frees what belongs to it.
    pub fn close(&mut self) {
        if !self.ended {
            self.leave(self.scopes.len() - 1);
        }
        self.scopes.pop();
    }

    pub fn own(&mut self, what: Owned) -> usize {
        self.cleanups += 1;
        let id = self.cleanups;
        self.scopes.last_mut().expect("a scope is open").push(Cleanup { id, what });
        id
    }

    /// Makes the function free a value at the end of the scope, if it owns memory.
    pub fn own_value(&mut self, at: &str, ty: &Ty) -> Option<usize> {
        self.owns_memory(ty).then(|| self.own(Owned::Value { at: at.to_string(), ty: ty.clone(), flag: None }))
    }

    /// The value belongs to something else from here on.
    pub fn release(&mut self, id: Option<usize>) {
        if let Some(id) = id {
            for scope in &mut self.scopes {
                scope.retain(|c| c.id != id);
            }
        }
    }

    /// Makes the function free a variable, unless it was moved by then.
    pub fn own_local(&mut self, id: usize) {
        let (locals, ty) = (self.locals, self.ty(&self.locals[id].ty));
        if locals[id].kind != LocalKind::Owned || !self.owns_memory(&ty) {
            return;
        }
        if locals[id].moved {
            let flag = self.stack(1, 1);
            self.line(&format!("store i1 true, ptr {flag}"));
            self.places[id].flag = Some(flag);
        }
        let Place { at, flag } = self.places[id].clone();
        self.own(Owned::Value { at, ty, flag });
    }

    /// Frees everything in the scopes from `depth` on, without closing them.
    pub fn leave(&mut self, depth: usize) {
        if self.ended {
            return;
        }
        let all: Vec<Owned> = self.scopes[depth..].iter().rev().flat_map(|s| s.iter().rev()).map(|c| c.what.clone()).collect();
        for owned in all {
            match owned {
                Owned::Value { at, ty, flag: None } => self.free(&at, &ty),
                Owned::Value { at, ty, flag: Some(flag) } => {
                    let there = self.value(&format!("load i1, ptr {flag}"));
                    self.when(&there, |f| f.free(&at, &ty));
                }
                Owned::Rest { list, next, ty } => self.free_rest(&list, &next, &ty),
            }
        }
    }
}
