//! Functions as values: the address of the code, and the address of what the function brings along.
//!
//! A closure keeps the values it uses in its *environment*: the address of a table with two functions
//! that free and copy it, then the values. A closure that only looks at its variables has flat copies of
//! them in memory on the stack; one that took them over (`own fn`) has them on the heap and frees them.
//! Functions with a name bring nothing along, so their environment is null.
//!
//! Code that is called through a value gets the environment as its last parameter `%env`.

use crate::function::{Function, Place};
use crate::generator::Generator;
use axiom_ast::Mode;
use axiom_check::program::Value;
use axiom_check::types::Ty;

/// Where the address of the environment is in a function value.
pub const ENV: u64 = 8;
/// An environment starts with the address of its table.
pub const TABLE: u64 = 8;

/// The functions behind a closure.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Code,
    /// `(env)`
    Free,
    /// `(env) -> env`
    Copy,
}

impl<'g, 'p> Function<'g, 'p> {
    pub fn store_function(&mut self, code: &str, env: &str, out: &str) {
        self.line(&format!("store ptr {code}, ptr {out}"));
        let at = self.offset(out, ENV);
        self.line(&format!("store ptr {env}, ptr {at}"));
    }

    /// The code and the environment of the function value at `at`.
    pub fn load_function(&mut self, at: &str) -> (String, String) {
        let code = self.value(&format!("load ptr, ptr {at}"));
        let env = self.offset(at, ENV);
        (code, self.value(&format!("load ptr, ptr {env}")))
    }

    /// Creates the value of a closure. `owned` says that it takes its variables over.
    pub fn closure_value(&mut self, number: usize, captures: &[Value], owned: bool, out: &str) {
        let args = self.args.clone();
        let code = self.g.closure(Part::Code, number, &args);
        if captures.is_empty() {
            self.store_function(&code, "null", out);
            return;
        }
        let types: Vec<Ty> = captures.iter().map(|c| self.ty(&c.ty)).collect();
        let (offsets, layout) = self.g.layouts.environment(&types);
        let env = if owned { self.allocate(&layout.size.to_string()) } else { self.stack(layout.size, layout.align) };
        let table = self.g.closure_table(number, &args);
        self.line(&format!("store ptr {table}, ptr {env}"));
        for (capture, offset) in captures.iter().zip(offsets) {
            let at = self.offset(&env, offset);
            self.write(capture, &at);
        }
        self.store_function(&code, &env, out);
    }

    /// Runs `each` with the table of an environment, if there is one.
    pub fn with_table(&mut self, env: &str, each: impl FnOnce(&mut Self, &str)) {
        let some = self.value(&format!("icmp ne ptr {env}, null"));
        self.when(&some, |f| {
            let table = f.value(&format!("load ptr, ptr {env}"));
            each(f, &table);
        });
    }

    // ---- writing them

    pub fn closure(g: &'g mut Generator<'p>, part: Part, number: usize, args: &[Ty], name: &str) {
        let program = g.program;
        let def = &program.closures[number];
        let types: Vec<Ty> = def.captures.iter().map(|&id| def.body.locals[id].ty.substitute(args)).collect();
        let (offsets, layout) = g.layouts.environment(&types);
        let result = if part == Part::Code { def.result.substitute(args) } else { Ty::Unit };
        let mut f = Function::new(g, args.to_vec(), result);
        match part {
            Part::Code => {
                f.locals = &def.body.locals;
                f.places = vec![Place::default(); def.body.locals.len()];
                for (&id, offset) in def.captures.iter().zip(offsets) {
                    f.places[id].at = f.offset("%env", offset);
                }
                f.hidden = Some("%env");
                let params: Vec<(Mode, Ty)> = def.params.iter().map(|p| (p.mode, p.ty.substitute(args))).collect();
                f.whole(name, &params, &def.body.block);
            }
            Part::Free => {
                for (ty, offset) in types.iter().zip(offsets) {
                    if f.owns_memory(ty) {
                        let at = f.offset("%env", offset);
                        f.free(&at, ty);
                    }
                }
                f.free_memory("%env", &layout.size.to_string());
                f.end("ret void");
                f.finish_as(name, "void", "ptr %env");
            }
            Part::Copy => {
                let new = f.allocate(&layout.size.to_string());
                let table = f.value("load ptr, ptr %env");
                f.line(&format!("store ptr {table}, ptr {new}"));
                for (ty, offset) in types.iter().zip(offsets) {
                    let (from, to) = (f.offset("%env", offset), f.offset(&new, offset));
                    let value = f.load(ty, &from);
                    f.copy(ty, &value, &to);
                }
                f.end(&format!("ret ptr {new}"));
                f.finish_as(name, "ptr", "ptr %env");
            }
        }
    }
}
