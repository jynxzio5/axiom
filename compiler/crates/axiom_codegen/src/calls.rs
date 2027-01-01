//! Calls.
//!
//! Numbers are passed in registers, everything else by address. A function that returns something
//! larger than a register writes it to the address in its hidden first parameter.

use crate::function::Function;
use axiom_ast::Mode;
use axiom_check::program::{Argument, Callee, FunctionKind, Value, ValueKind};
use axiom_check::types::{FunctionType, Ty};
use axiom_diagnostics::Span;

/// Whether calculating the value can't change anything.
fn is_simple(value: &Value) -> bool {
    match &value.kind {
        ValueKind::Int(_) | ValueKind::Float(_) | ValueKind::Bool(_) | ValueKind::Text(_) | ValueKind::Local(_) => true,
        ValueKind::Field(of, _) => is_simple(of),
        _ => false,
    }
}

impl Function<'_, '_> {
    /// Calls a function. A result that doesn't fit into a register is written to `out`.
    pub fn call(&mut self, callee: &Callee, args: &[Argument], ty: &Ty, out: Option<&str>, span: Span) -> String {
        let function = if let Callee::Value(value) = callee { self.read(value) } else { String::new() };
        let simple = args.iter().all(|a| a.mode != Mode::Mut && is_simple(&a.value));
        let mut values = Vec::new();
        let mut held = Vec::new();
        for arg in args {
            values.push(match arg.mode {
                Mode::Mut => self.address(&arg.value),
                Mode::Own if arg.value.owned => {
                    let value = self.take(&arg.value);
                    held.push(self.hold(&arg.value, &value));
                    value
                }
                _ if simple => self.read(&arg.value),
                _ => self.read_fixed(&arg.value),
            });
        }
        held.into_iter().for_each(|h| self.release(h));
        let result = self.call_with(callee, &function, args, &values, ty, out, span);
        if *ty == Ty::Never {
            self.end("unreachable");
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn call_with(&mut self, callee: &Callee, function: &str, args: &[Argument], values: &[String], ty: &Ty, out: Option<&str>, span: Span) -> String {
        let (id, type_args) = match callee {
            Callee::Value(value) => {
                let Ty::Function(function_ty) = self.ty(&value.ty) else { unreachable!("only functions are called") };
                if function_ty.external {
                    return self.c_call(function, &function_ty, values, out, span);
                }
                let (code, env) = self.load_function(function);
                return self.call_symbol(&code, &function_ty.params, values, ty, out, Some(&env));
            }
            Callee::Function(id, type_args) => (*id, type_args.iter().map(|t| self.ty(t)).collect::<Vec<Ty>>()),
        };
        let program = self.g.program;
        let def = program.function(id);
        let params: Vec<(Mode, Ty)> = def.params.iter().map(|p| (p.mode, p.ty.substitute(&type_args))).collect();
        match &def.kind {
            FunctionKind::Builtin => {
                let place = self.place_of(span);
                self.builtin(&def.name, &type_args, &params, values, ty, out, &place)
            }
            FunctionKind::C { library } => {
                let function_ty = FunctionType { external: true, params, result: def.result.clone() };
                let symbol = self.g.c_function(&def.name, library, &function_ty);
                self.c_call(&symbol, &function_ty, values, out, span)
            }
            FunctionKind::Interface(_) => {
                let receiver = self.ty(&args[0].value.ty);
                let name = def.name.rsplit('.').next().unwrap_or(&def.name);
                let Some((symbol, library)) = self.method(&receiver, name) else {
                    // Numbers, `bool`, texts and lists only support `Show`.
                    let out = out.expect("`show` returns a text");
                    self.store_empty(&Ty::Str, out);
                    self.show(out, &receiver, &values[0]);
                    return String::new();
                };
                let place = if library { Some(self.place_of(span)) } else { None };
                self.call_symbol(&symbol, &params, values, ty, out, place.as_deref())
            }
            FunctionKind::Axiom | FunctionKind::Callback => {
                let symbol = self.g.instance(id, type_args);
                let place = if self.g.in_library(id) { Some(self.place_of(span)) } else { None };
                self.call_symbol(&symbol, &params, values, ty, out, place.as_deref())
            }
        }
    }

    /// Calls a function with Axiom's own calling rules. `hidden` is its last parameter, if it has one that
    /// the program doesn't see.
    pub fn call_symbol(&mut self, symbol: &str, params: &[(Mode, Ty)], values: &[String], result: &Ty, out: Option<&str>, hidden: Option<&str>) -> String {
        let scalar = self.scalar(result);
        let mut list = Vec::new();
        if scalar.is_none() {
            list.push(format!("ptr {}", out.expect("a large result has an address")));
        }
        for ((mode, ty), value) in params.iter().zip(values) {
            let ty = if *mode == Mode::Mut { "ptr" } else { self.scalar(ty).unwrap_or("ptr") };
            list.push(format!("{ty} {value}"));
        }
        list.extend(hidden.map(|p| format!("ptr {p}")));
        let list = list.join(", ");
        match scalar {
            Some(scalar) if !matches!(result, Ty::Unit | Ty::Never) => self.value(&format!("call {scalar} {symbol}({list})")),
            _ => {
                self.line(&format!("call void {symbol}({list})"));
                "0".to_string()
            }
        }
    }
}
