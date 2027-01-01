//! Collects everything a program needs, once each: functions with their type arguments, fixed texts,
//! helpers per type, and declarations of runtime and C functions.

use crate::closures::Part;
use crate::function::Function;
use crate::glue::Helper;
use crate::layout::Layouts;
use crate::link::starts_c;
use crate::units::{Definition, Parts, split};
use axiom_ast::Mode;
use axiom_check::program::{FunctionKind, Program};
use axiom_check::types::{FunctionId, FunctionType, Ty};
use axiom_diagnostics::{SourceMap, Span};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::fmt::Write;

/// Generic functions that call themselves with ever larger types would never end.
const MOST_INSTANCES: usize = 20_000;

/// A function with its type arguments.
pub type Instance = (FunctionId, Vec<Ty>);

/// A function other functions need, written later.
pub enum Todo {
    Instance(Instance, String),
    Helper(Helper, Ty, String),
    /// A function that builds an enum value.
    Constructor(Ty, usize, String),
    /// A function with a name as a value: it gets an environment and ignores it.
    Plain(Instance, String),
    /// A part of a closure with the type arguments of the function around it.
    Closure(Part, usize, Vec<Ty>, String),
    /// What C calls when it gets an `extern fn`.
    Callback(Instance, String),
}

pub struct Generator<'p> {
    pub program: &'p Program,
    pub sources: &'p SourceMap,
    pub layouts: Layouts<'p>,
    parts: Parts,
    declared: BTreeSet<String>,
    /// The function that is being written has type arguments, or is a helper for a type.
    generic: bool,
    fixed: HashMap<Vec<u8>, String>,
    names: HashMap<String, String>,
    taken: BTreeSet<String>,
    todo: Vec<Todo>,
    count: usize,
    pub libraries: BTreeSet<String>,
}

/// A program in LLVM IR.
pub struct Written {
    /// Large programs are split.
    pub units: Vec<String>,
    /// The C libraries it uses.
    pub libraries: BTreeSet<String>,
    /// It has C code and therefore starts the C library.
    pub starts_c: bool,
}

/// What takes the place of parts of the C library in a program that doesn't start it.
///
/// Microsoft's math functions report results such as infinity to the C library, which needs large parts of it and
/// crashes when it isn't started. Without C code nobody wants to hear of it, so these only pass the result on.
fn without_c() -> String {
    const TOO_LARGE: [&str; 2] = ["0x7FF0000000000000", "0xFFF0000000000000"];
    let mut functions: Vec<[String; 4]> = Vec::new();
    // `pow` uses these. The first three give a result with the sign, the others have it already.
    for (name, [plus, minus]) in [("oflow", TOO_LARGE), ("divzero", TOO_LARGE), ("uflow", ["0.0", "-0.0"])] {
        let body = format!("  %plus = icmp eq i32 %sign, 0\n  %result = select i1 %plus, double {plus}, double {minus}\n  ret double %result\n");
        functions.push(["double".to_string(), format!("__math_{name}"), "i32 %sign".to_string(), body]);
    }
    functions.push(["double".to_string(), "__math_invalid".to_string(), "double".to_string(), "  ret double 0x7FF8000000000000\n".to_string()]);
    for name in ["__math_check_oflow", "__math_check_uflow"] {
        functions.push(["double".to_string(), name.to_string(), "double %result".to_string(), "  ret double %result\n".to_string()]);
    }
    // `tan` and `atan2` also set flags of the processor that nobody reads.
    functions.push(["void".to_string(), "_set_statfp".to_string(), "i64".to_string(), "  ret void\n".to_string()]);
    // And the others these. There is a second version of each for FMA. `%bits` is the result.
    for fma in ["", "_fma"] {
        for (float, number, whole, quiet) in [("", "double", "i64", 1u64 << 51), ("f", "float", "i32", 1 << 22)] {
            let short = if float.is_empty() { "  %part = or i64 %bits, 0\n" } else { "  %part = trunc i64 %bits to i32\n" };
            let back = format!("  %result = bitcast {whole} %all to {number}\n  ret {number} %result\n");
            let params = format!("ptr, i32, i64 %bits, i32, i32, i32, {number}, {number}, i32");
            functions.push([number.to_string(), format!("_handle_error{float}{fma}"), params, format!("{short}  %all = or {whole} %part, 0\n{back}")]);
            functions.push([number.to_string(), format!("_handle_nan{float}{fma}"), "i64 %bits".to_string(), format!("{short}  %all = or {whole} %part, {quiet}\n{back}")]);
        }
    }
    // Rust's own library names this in its tables, but nothing ever unwinds the stack.
    functions.push(["void".to_string(), "__CxxFrameHandler3".to_string(), String::new(), "  unreachable\n".to_string()]);
    // No special versions for computers with FMA, whose results can differ in the last digit.
    let mut ir = String::from("\n$__use_fma3_lib = comdat any\n@__use_fma3_lib = global i32 0, comdat\n");
    for [result, name, params, body] in &functions {
        // As a `comdat`, the linker leaves out what isn't used.
        write!(ir, "\n${name} = comdat any\ndefine {result} @{name}({params}) #0 comdat {{\n{body}}}\n").expect("writing to a text never fails");
    }
    ir
}

/// Writes a program as LLVM IR. `own_libraries` is the program's own `lib` folder.
pub fn emit(program: &Program, sources: &SourceMap, own_libraries: &Path) -> Result<Written, String> {
    let mut g = Generator {
        program,
        sources,
        layouts: Layouts::new(program),
        parts: Parts::default(),
        declared: BTreeSet::new(),
        generic: false,
        fixed: HashMap::new(),
        names: HashMap::new(),
        taken: BTreeSet::new(),
        todo: Vec::new(),
        count: 0,
        libraries: BTreeSet::new(),
    };
    let main = program.main.ok_or("the program has no `main`")?;
    let main = g.instance(main, Vec::new());
    for name in ["ax_start", "ax_finish"] {
        g.declare(name, "void", "");
    }
    while let Some(todo) = g.todo.pop() {
        g.count += 1;
        if g.count > MOST_INSTANCES {
            return Err("a generic function calls itself with ever larger types, so the program has no end".to_string());
        }
        g.generic = match &todo {
            Todo::Instance((_, args), _) | Todo::Plain((_, args), _) | Todo::Callback((_, args), _) | Todo::Closure(_, _, args, _) => !args.is_empty(),
            Todo::Helper(..) | Todo::Constructor(..) => true,
        };
        match todo {
            Todo::Instance(instance, name) => Function::instance(&mut g, &instance, &name),
            Todo::Helper(helper, ty, name) => Function::helper(&mut g, helper, &ty, &name),
            Todo::Constructor(ty, variant, name) => Function::constructor(&mut g, &ty, variant, &name),
            Todo::Plain(instance, name) => Function::plain(&mut g, &instance, &name),
            Todo::Closure(part, number, args, name) => Function::closure(&mut g, part, number, &args, &name),
            Todo::Callback(instance, name) => Function::callback(&mut g, &instance, &name),
        }
    }
    let mut start = String::new();
    for (needed, name) in [(program.is_windowed(), "ax_start_windowed"), (g.names.contains_key("@ax_seed"), "ax_choose_seed")] {
        if needed {
            g.declare(name, "void", "");
            start += &format!("  call void @{name}()\n");
        }
    }
    g.define("@main", "i32", "", format!("  call void @ax_start()\n{start}  call void {main}()\n  call void @ax_finish()\n  ret i32 0\n"));
    let end = "\nattributes #0 = { nounwind uwtable }\nattributes #1 = { noreturn nounwind cold }\n!0 = !{!\"branch_weights\", i32 1, i32 2000}\n";
    let mut units = split(&g.parts, end);
    let starts_c = starts_c(&g.libraries, own_libraries);
    if !starts_c {
        units[0] += &without_c();
    }
    Ok(Written { units, libraries: g.libraries, starts_c })
}

impl<'p> Generator<'p> {
    pub fn define(&mut self, symbol: &str, result: &str, params: &str, body: String) {
        self.parts.functions.push(Definition { symbol: symbol.to_string(), result: result.to_string(), params: params.to_string(), body, generic: self.generic });
    }

    fn global(&mut self, symbol: &str, value: &str) {
        self.parts.globals.push((symbol.to_string(), format!("{symbol} = {value}")));
    }

    fn global_once(&mut self, symbol: &str, value: &str) {
        if self.names.insert(symbol.to_string(), symbol.to_string()).is_none() {
            self.global(symbol, value);
        }
    }

    fn symbol(&mut self, key: String, wanted: String, todo: impl FnOnce(String) -> Todo) -> String {
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let mut name = wanted.clone();
        let mut number = 2;
        while !self.taken.insert(name.clone()) {
            name = format!("{wanted} {number}");
            number += 1;
        }
        let symbol = format!("@\"{name}\"");
        self.names.insert(key, symbol.clone());
        self.todo.push(todo(symbol.clone()));
        symbol
    }

    fn instance_name(&self, id: FunctionId, args: &[Ty]) -> String {
        let f = self.program.function(id);
        let module = &self.program.modules[f.module].name;
        let module = if module.is_empty() { "main" } else { module };
        let types: Vec<String> = args.iter().map(|t| self.program.show(t)).collect();
        let types = if types.is_empty() { String::new() } else { format!("[{}]", types.join(", ")) };
        format!("{module}.{}{types}", f.name)
    }

    /// The symbol of a function written in Axiom.
    pub fn instance(&mut self, id: FunctionId, args: Vec<Ty>) -> String {
        let key = format!("fn {} {args:?}", id.0);
        let name = self.instance_name(id, &args);
        self.symbol(key, name, |symbol| Todo::Instance((id, args), symbol))
    }

    pub fn helper(&mut self, helper: Helper, ty: &Ty) -> String {
        let key = format!("{helper:?} {ty:?}");
        let name = format!("{} {}", helper.name(), self.program.show(ty));
        self.symbol(key, name, |symbol| Todo::Helper(helper, ty.clone(), symbol))
    }

    pub fn constructor(&mut self, ty: &Ty, variant: usize) -> String {
        let key = format!("new {variant} {ty:?}");
        let name = format!("new {} {variant}", self.program.show(ty));
        self.symbol(key, name, |symbol| Todo::Constructor(ty.clone(), variant, symbol))
    }

    /// The symbol of a function that is used as a value.
    pub fn function_value(&mut self, id: FunctionId, args: Vec<Ty>) -> String {
        let f = self.program.function(id);
        let name = self.instance_name(id, &args);
        match &f.kind {
            FunctionKind::C { library } => {
                let params: Vec<(Mode, Ty)> = f.params.iter().map(|p| (p.mode, p.ty.clone())).collect();
                let ty = FunctionType { external: true, params, result: f.result.clone() };
                self.c_function(&f.name, library, &ty)
            }
            FunctionKind::Callback => self.symbol(format!("callback {}", id.0), format!("callback {name}"), |symbol| Todo::Callback((id, args), symbol)),
            _ => self.symbol(format!("plain {} {args:?}", id.0), format!("plain {name}"), |symbol| Todo::Plain((id, args), symbol)),
        }
    }

    /// The symbol of a part of a closure.
    pub fn closure(&mut self, part: Part, number: usize, args: &[Ty]) -> String {
        let span = self.program.closures[number].span;
        let types: Vec<String> = args.iter().map(|t| self.program.show(t)).collect();
        let name = format!("closure {} {part:?} [{}]", self.sources.start_of(span), types.join(", "));
        self.symbol(format!("closure {number} {part:?} {args:?}"), name, |symbol| Todo::Closure(part, number, args.to_vec(), symbol))
    }

    /// The table at the start of a closure's environment: how to free it and how to copy it.
    pub fn closure_table(&mut self, number: usize, args: &[Ty]) -> String {
        let (free, copy) = (self.closure(Part::Free, number, args), self.closure(Part::Copy, number, args));
        let key = format!("table {free}");
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let name = format!("@table.{}", self.names.len());
        self.global(&name, &format!("private unnamed_addr constant [2 x ptr] [ptr {free}, ptr {copy}]"));
        self.names.insert(key, name.clone());
        name
    }

    /// Declares the runtime's random number that every hash starts with.
    pub fn seed(&mut self) {
        self.global_once("@ax_seed", "external global i64");
    }

    /// Library functions get the place of their call as a hidden last parameter, so that a bug is
    /// reported in the program and not in the library.
    pub fn in_library(&self, id: FunctionId) -> bool {
        self.program.modules[self.program.function(id).module].library
    }

    pub fn declare(&mut self, name: &str, result: &str, params: &str) {
        self.declare_with(name, result, params, "nounwind");
    }

    pub fn declare_with(&mut self, name: &str, result: &str, params: &str, attributes: &str) {
        if self.declared.insert(name.to_string()) {
            self.parts.declarations.push((format!("@{name}"), format!("declare {result} @{name}({params}) {attributes}")));
        }
    }

    /// Declares a C function and returns its symbol.
    pub fn c_function(&mut self, name: &str, library: &str, ty: &FunctionType) -> String {
        self.libraries.insert(library.to_string());
        let signature = crate::c_calls::signature(&self.layouts, ty);
        self.declare(name, signature.result, &signature.params.join(", "));
        format!("@{name}")
    }

    /// The address of fixed bytes.
    pub fn fixed(&mut self, bytes: &[u8]) -> String {
        if let Some(name) = self.fixed.get(bytes) {
            return name.clone();
        }
        let name = format!("@text.{}", self.fixed.len());
        let mut text = String::new();
        for &byte in bytes {
            match byte {
                // `@` starts a name in LLVM IR, and `units.rs` looks for names.
                b'@' | b'"' | b'\\' | 0..=31 | 127.. => write!(text, "\\{byte:02X}").expect("writing to a text never fails"),
                _ => text.push(byte as char),
            }
        }
        self.global(&name, &format!("private unnamed_addr constant [{} x i8] c\"{text}\", align 1", bytes.len()));
        self.fixed.insert(bytes.to_vec(), name.clone());
        name
    }

    /// A fixed text that ends with a zero, for messages.
    pub fn message(&mut self, text: &str) -> String {
        let bytes: Vec<u8> = text.bytes().chain([0]).collect();
        self.fixed(&bytes)
    }

    /// `main.ax:12:9`
    pub fn place(&mut self, span: Span) -> String {
        let text = format!("{}:{}", self.sources.get(span.file).path, self.sources.start_of(span));
        self.message(&text)
    }

    /// A list of zeros that empty lists point to when C asks for their address.
    pub fn nothing(&mut self) -> String {
        self.global_once("@nothing", "private constant [16 x i8] zeroinitializer, align 16");
        "@nothing".to_string()
    }
}
