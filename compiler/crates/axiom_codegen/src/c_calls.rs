//! C functions, with the calling rules of 64-bit Windows: a struct of 1, 2, 4 or 8 bytes travels as a
//! number, a larger one by address, and a large result is written to an address in the first parameter.

use crate::function::Function;
use crate::generator::{Generator, Instance};
use crate::layout::Layouts;
use axiom_ast::Mode;
use axiom_check::types::{FunctionType, Ty};
use axiom_diagnostics::Span;

pub struct Signature {
    pub result: &'static str,
    pub params: Vec<String>,
    /// The result is written to the address in the first parameter.
    hidden: bool,
}

/// How a value travels.
fn travels(layouts: &Layouts, ty: &Ty) -> Option<&'static str> {
    match layouts.scalar(ty) {
        Some("i1") => Some("i1 zeroext"),
        Some(scalar) => Some(scalar),
        None => match layouts.of(ty).size {
            1 => Some("i8"),
            2 => Some("i16"),
            4 => Some("i32"),
            8 => Some("i64"),
            _ => None,
        },
    }
}

pub fn signature(layouts: &Layouts, ty: &FunctionType) -> Signature {
    let result = match travels(layouts, &ty.result) {
        _ if matches!(ty.result, Ty::Unit | Ty::Never) => Some("void"),
        Some("i1 zeroext") => Some("zeroext i1"),
        other => other,
    };
    let mut params: Vec<String> = Vec::new();
    if result.is_none() {
        params.push("ptr".to_string());
    }
    for (mode, ty) in &ty.params {
        params.push(if *mode == Mode::Mut { "ptr" } else { travels(layouts, ty).unwrap_or("ptr") }.to_string());
    }
    Signature { result: result.unwrap_or("void"), params, hidden: result.is_none() }
}

/// A pointer that can't be null according to its type.
fn never_null(ty: &Ty) -> bool {
    matches!(ty, Ty::Ptr(_) | Ty::Function(_))
}

impl<'g, 'p> Function<'g, 'p> {
    /// Calls a C function.
    pub fn c_call(&mut self, symbol: &str, ty: &FunctionType, values: &[String], out: Option<&str>, span: Span) -> String {
        let signature = signature(&self.g.layouts, ty);
        let mut list = Vec::new();
        if signature.hidden {
            list.push(out.expect("a large result has an address").to_string());
        }
        for ((mode, ty), value) in ty.params.iter().zip(values) {
            if *mode == Mode::Mut || self.scalar(ty).is_some() {
                list.push(value.clone());
            } else if let Some(number) = travels(&self.g.layouts, ty) {
                list.push(self.value(&format!("load {number}, ptr {value}")));
            } else {
                // C may change its copy.
                let copy = self.slot(ty);
                self.store(ty, value, &copy);
                list.push(copy);
            }
        }
        let list: Vec<String> = signature.params.iter().zip(list).map(|(p, v)| format!("{p} {v}")).collect();
        let call = format!("call {} {symbol}({})", signature.result, list.join(", "));
        if signature.result == "void" {
            self.line(&call);
            return "0".to_string();
        }
        let result = self.value(&call);
        if self.scalar(&ty.result).is_none() {
            let out = out.expect("a struct has an address");
            self.line(&format!("store {} {result}, ptr {out}", signature.result));
            return String::new();
        }
        if never_null(&ty.result) {
            let null = self.value(&format!("icmp eq ptr {result}, null"));
            let wanted = self.g.program.show(&ty.result);
            self.stop_if_with(&null, &format!("C returned null; declare the result as `Option[{wanted}]` if that can happen"), span);
        }
        result
    }

    /// The function C gets for an `extern fn` with a body.
    pub fn callback(g: &'g mut Generator<'p>, (id, args): &Instance, name: &str) {
        let program = g.program;
        let def = program.function(*id);
        let params: Vec<(Mode, Ty)> = def.params.iter().map(|p| (p.mode, p.ty.clone())).collect();
        let ty = FunctionType { external: true, params: params.clone(), result: def.result.clone() };
        let signature = signature(&g.layouts, &ty);
        let mut f = Function::new(g, args.clone(), def.result.clone());
        let place = f.place_of(def.span);
        f.g.declare("ax_check_thread", "void", "ptr");
        f.line(&format!("call void @ax_check_thread(ptr {place})"));
        let mut values = Vec::new();
        for (i, (mode, ty)) in params.iter().enumerate() {
            let value = format!("%p{i}");
            if *mode != Mode::Mut && f.scalar(ty).is_none() {
                match travels(&f.g.layouts, ty) {
                    Some(number) => {
                        let slot = f.slot(ty);
                        f.line(&format!("store {number} {value}, ptr {slot}"));
                        values.push(slot);
                    }
                    None => values.push(value),
                }
                continue;
            }
            if *mode == Mode::Mut || never_null(ty) {
                let null = f.value(&format!("icmp eq ptr {value}, null"));
                let message = format!("C passed null for `{}`; declare it as `Option[...]` if that can happen", def.params[i].name);
                f.stop_if_with(&null, &message, def.span);
            }
            values.push(value);
        }
        let out = if signature.hidden { Some("%out".to_string()) } else if f.scalar(&def.result).is_none() { Some(f.slot(&def.result)) } else { None };
        let symbol = f.g.instance(*id, args.clone());
        let result = f.call_symbol(&symbol, &params, &values, &def.result, out.as_deref(), None);
        if signature.result == "void" {
            f.end("ret void");
        } else {
            let scalar = signature.result.trim_start_matches("zeroext ");
            let result = match out {
                Some(out) => f.value(&format!("load {scalar}, ptr {out}")),
                None => result,
            };
            f.end(&format!("ret {scalar} {result}"));
        }
        let mut names: Vec<String> = Vec::new();
        if signature.hidden {
            names.push("%out".to_string());
        }
        names.extend((0..params.len()).map(|i| format!("%p{i}")));
        let list: Vec<String> = signature.params.iter().zip(names).map(|(p, n)| format!("{p} {n}")).collect();
        f.finish_as(name, signature.result, &list.join(", "));
    }
}
