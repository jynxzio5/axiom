//! Arithmetic. Results that don't fit stop the program.

use crate::function::Function;
use axiom_ast::BinaryOp;
use axiom_check::types::{IntType, Ty};
use axiom_diagnostics::Span;

impl Function<'_, '_> {
    /// Calls an LLVM function that exists for every number type.
    pub fn intrinsic(&mut self, name: &str, scalar: &str, result: &str, args: &[&str]) -> String {
        let suffix = match scalar {
            "double" => "f64",
            "float" => "f32",
            other => other,
        };
        let name = format!("llvm.{name}.{suffix}");
        self.g.declare(&name, result, &vec![scalar; args.len()].join(", "));
        let args: Vec<String> = args.iter().map(|a| format!("{scalar} {a}")).collect();
        self.value(&format!("call {result} @{name}({})", args.join(", ")))
    }

    #[allow(clippy::too_many_arguments)]
    fn checked(&mut self, name: &str, int: IntType, scalar: &str, a: &str, b: &str, sign: &str, span: Span) -> String {
        let name = format!("{}{name}.with.overflow", if int.signed() { "s" } else { "u" });
        let both = self.intrinsic(&name, scalar, &format!("{{ {scalar}, i1 }}"), &[a, b]);
        let result = self.value(&format!("extractvalue {{ {scalar}, i1 }} {both}, 0"));
        let overflow = self.value(&format!("extractvalue {{ {scalar}, i1 }} {both}, 1"));
        self.stop_if_with(&overflow, &format!("the result of `{sign}` doesn't fit into {}", int.name()), span);
        result
    }

    pub fn calculate(&mut self, op: BinaryOp, ty: &Ty, a: &str, b: &str, span: Span) -> String {
        let scalar = self.scalar(ty).expect("numbers fit into a register");
        let Ty::Int(int) = ty else {
            let name = match op {
                BinaryOp::Add => "fadd",
                BinaryOp::Subtract => "fsub",
                BinaryOp::Multiply => "fmul",
                BinaryOp::Divide => "fdiv",
                _ => "frem",
            };
            return self.value(&format!("{name} {scalar} {a}, {b}"));
        };
        match op {
            BinaryOp::Add => self.checked("add", *int, scalar, a, b, "+", span),
            BinaryOp::Subtract => self.checked("sub", *int, scalar, a, b, "-", span),
            BinaryOp::Multiply => self.checked("mul", *int, scalar, a, b, "*", span),
            BinaryOp::Divide | BinaryOp::Remainder => {
                let zero = self.value(&format!("icmp eq {scalar} {b}, 0"));
                self.stop_if_with(&zero, "division by zero", span);
                let word = if op == BinaryOp::Divide { "div" } else { "rem" };
                if !int.signed() {
                    return self.value(&format!("u{word} {scalar} {a}, {b}"));
                }
                let minus = self.value(&format!("icmp eq {scalar} {b}, -1"));
                if op == BinaryOp::Divide {
                    let lowest = self.value(&format!("icmp eq {scalar} {a}, {}", int.lowest()));
                    let overflow = self.value(&format!("and i1 {minus}, {lowest}"));
                    self.stop_if_with(&overflow, &format!("the result of `/` doesn't fit into {}", int.name()), span);
                    return self.value(&format!("sdiv {scalar} {a}, {b}"));
                }
                // The processor can't divide the lowest number by -1, but the remainder is always 0.
                let b = self.value(&format!("select i1 {minus}, {scalar} 1, {scalar} {b}"));
                self.value(&format!("srem {scalar} {a}, {b}"))
            }
            BinaryOp::BitAnd => self.value(&format!("and {scalar} {a}, {b}")),
            BinaryOp::BitOr => self.value(&format!("or {scalar} {a}, {b}")),
            BinaryOp::BitXor => self.value(&format!("xor {scalar} {a}, {b}")),
            BinaryOp::ShiftLeft | BinaryOp::ShiftRight => {
                let bits = int.bits();
                let bad = self.value(&format!("icmp uge {scalar} {b}, {bits}"));
                self.stop_if_with(&bad, &format!("an {} can only be shifted by 0 to {} bits", int.name(), bits - 1), span);
                let name = match (op, int.signed()) {
                    (BinaryOp::ShiftLeft, _) => "shl",
                    (_, true) => "ashr",
                    (_, false) => "lshr",
                };
                self.value(&format!("{name} {scalar} {a}, {b}"))
            }
            _ => unreachable!("comparisons are handled elsewhere"),
        }
    }

    pub fn negate(&mut self, ty: &Ty, value: &str, span: Span) -> String {
        let scalar = self.scalar(ty).expect("numbers fit into a register");
        match ty {
            Ty::Int(int) => self.checked("sub", *int, scalar, "0", value, "-", span),
            _ => self.value(&format!("fneg {scalar} {value}")),
        }
    }

    /// `<`, `<=`, `>` and `>=`
    pub fn compare(&mut self, op: BinaryOp, ty: &Ty, a: &str, b: &str) -> String {
        let word = match op {
            BinaryOp::Less => "lt",
            BinaryOp::LessEqual => "le",
            BinaryOp::Greater => "gt",
            _ => "ge",
        };
        match ty {
            Ty::Str => {
                self.g.declare("ax_str_compare", "i32", "ptr, ptr");
                let order = self.value(&format!("call i32 @ax_str_compare(ptr {a}, ptr {b})"));
                self.value(&format!("icmp s{word} i32 {order}, 0"))
            }
            Ty::Int(int) => {
                let scalar = self.scalar(ty).expect("numbers fit into a register");
                self.value(&format!("icmp {}{word} {scalar} {a}, {b}", if int.signed() { "s" } else { "u" }))
            }
            _ => {
                let scalar = self.scalar(ty).expect("numbers fit into a register");
                self.value(&format!("fcmp o{word} {scalar} {a}, {b}"))
            }
        }
    }

    /// A number as another number type.
    pub fn convert(&mut self, from: &Ty, to: &Ty, value: &str, span: Span) -> String {
        let (Some(a), Some(b)) = (self.scalar(from), self.scalar(to)) else { unreachable!("numbers fit into a register") };
        if from == to {
            return value.to_string();
        }
        match (from, to) {
            (Ty::Int(x), Ty::Int(y)) => {
                let wide = if x.bits() == 64 { value.to_string() } else { self.value(&format!("{} {a} {value} to i64", if x.signed() { "sext" } else { "zext" })) };
                if x.lowest() < y.lowest() || x.highest() > y.highest() {
                    let signed = x.signed();
                    let sign = if signed { "s" } else { "u" };
                    let mut bad = Vec::new();
                    if x.lowest() < y.lowest() {
                        bad.push(self.value(&format!("icmp slt i64 {wide}, {}", y.lowest())));
                    }
                    if x.highest() > y.highest() {
                        bad.push(self.value(&format!("icmp {sign}gt i64 {wide}, {}", y.highest())));
                    }
                    let bad = if bad.len() == 2 { self.value(&format!("or i1 {}, {}", bad[0], bad[1])) } else { bad.remove(0) };
                    self.stop_conversion(&bad, if signed { "ax_panic_int" } else { "ax_panic_u64" }, "i64", &wide, y.name(), span);
                }
                if y.bits() == 64 { wide } else { self.value(&format!("trunc i64 {wide} to {b}")) }
            }
            (Ty::Int(x), _) => self.value(&format!("{} {a} {value} to {b}", if x.signed() { "sitofp" } else { "uitofp" })),
            (_, Ty::Int(y)) => {
                let wide = if *from == Ty::F64 { value.to_string() } else { self.value(&format!("fpext float {value} to double")) };
                let whole = self.intrinsic("trunc", "double", "double", &[&wide]);
                // Both ends are powers of two, so they are exact as floats; `uno` also catches NaN.
                let (low, high) = (y.lowest() as f64, (y.highest() + 1) as f64);
                let below = self.value(&format!("fcmp ult double {whole}, 0x{:016X}", low.to_bits()));
                let above = self.value(&format!("fcmp uge double {whole}, 0x{:016X}", high.to_bits()));
                let bad = self.value(&format!("or i1 {below}, {above}"));
                self.stop_conversion(&bad, "ax_panic_float", "double", &wide, y.name(), span);
                self.value(&format!("{} double {whole} to {b}", if y.signed() { "fptosi" } else { "fptoui" }))
            }
            (Ty::F64, _) => self.value(&format!("fptrunc double {value} to float")),
            _ => self.value(&format!("fpext float {value} to double")),
        }
    }

    fn stop_conversion(&mut self, bad: &str, report: &str, scalar: &str, value: &str, ty: &str, span: Span) {
        let (name, place) = (self.g.message(ty), self.place_of(span));
        self.stop_if(bad, |f| {
            f.g.declare_with(report, "void", &format!("{scalar}, ptr, ptr"), "#1");
            f.line(&format!("call void @{report}({scalar} {value}, ptr {name}, ptr {place})"));
        });
    }
}
