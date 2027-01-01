//! Checks calls: functions, methods, conversions, and creating structs and variants.

use crate::checker::Definition;
use crate::expressions::{filled, unify};
use crate::program::*;
use crate::statements::FunctionChecker;
use crate::suggestions;
use crate::types::{FunctionId, FunctionType, Ty, TypeId};
use axiom_ast::{self as ast, ExprKind, Mode};
use axiom_diagnostics::{Diagnostic, Span};
use std::rc::Rc;

impl FunctionChecker<'_, '_> {
    pub fn call(&mut self, callee: &ast::Expr, args: &[ast::Arg], want: Option<&Ty>, span: Span) -> Value {
        let marked = std::mem::take(&mut self.allow_unsafe);
        if let ExprKind::Member(of, name) = &callee.kind {
            let module = match &of.kind {
                ExprKind::Name(module) if self.find(module).is_none() => self.c.modules[self.module].uses.get(module).copied(),
                _ => None,
            };
            if let Some((target, _)) = module {
                return match self.c.lookup_in(target, name) {
                    Some(definition) => self.call_definition(definition, callee, args, want, span, marked),
                    None => self.skip_arguments(args, span),
                };
            }
            if self.is_type_name(of) {
                return self.variant_member(of, name, Some(args), want, span);
            }
            return self.method_call(of, name, args, want, span, marked);
        }
        if let ExprKind::Name(name) = &callee.kind {
            if self.find(name).is_none() {
                if let Some(i) = ["some", "none", "ok", "err"].iter().position(|n| n == name) {
                    let id = self.c.prelude_type(if i < 2 { "Option" } else { "Result" });
                    return self.variant(id, None, i % 2, Some(args), want, span);
                }
                if let Some(definition) = self.c.lookup(self.module, name) {
                    return self.call_definition(definition, callee, args, want, span, marked);
                }
                if !self.is_type_name(callee) {
                    if let Some(ty) = suggestions::closest(name, crate::declarations::BUILTIN_TYPES).filter(|t| *t != "List" && *t != "Ptr") {
                        let wrong = format!("there is no `{name}` here");
                        self.error(Diagnostic::with_edit("unknown-name", callee.span, wrong, callee.span, ty));
                    } else {
                        self.unknown(name, callee.span);
                    }
                    return self.skip_arguments(args, span);
                }
            } else if let Some(Definition::Function(_)) = self.c.lookup(self.module, name)
                && !matches!(self.locals[self.find(name).unwrap_or(0)].ty, Ty::Function(_) | Ty::Error)
            {
                let declared = self.locals[self.find(name).unwrap_or(0)].span;
                let wrong = format!("`{name}` is a variable here and hides the function with the same name");
                self.error(Diagnostic::new("duplicate-name", callee.span, wrong, format!("rename the variable declared at {}", self.c.sources.start_of(declared))));
                return self.skip_arguments(args, span);
            }
        }
        if self.is_type_name(callee) {
            return self.create(callee, args, want, span);
        }
        let function = self.value(callee, None);
        self.call_value(function, args, span, marked)
    }

    /// Checks the arguments of a call that can't be checked itself.
    fn skip_arguments(&mut self, args: &[ast::Arg], span: Span) -> Value {
        for arg in args {
            self.value(&arg.value, None);
        }
        self.failed(span)
    }

    fn call_definition(&mut self, definition: Definition, callee: &ast::Expr, args: &[ast::Arg], want: Option<&Ty>, span: Span, marked: bool) -> Value {
        match definition {
            Definition::Function(id) => {
                let slots = vec![None; self.c.program.function(id).generics.len()];
                self.call_function(id, slots, None, args, want, span, callee.span, marked)
            }
            Definition::Type(_) => self.create(callee, args, want, span),
            _ => {
                let wrong = format!("`{}` can't be called", self.c.sources.text(callee.span));
                self.error(Diagnostic::new("type-mismatch", callee.span, wrong, "call a function here, or remove the parentheses"));
                self.skip_arguments(args, span)
            }
        }
    }

    /// Calls a function that is stored in a variable or field.
    fn call_value(&mut self, function: Value, args: &[ast::Arg], span: Span, marked: bool) -> Value {
        let Ty::Function(ty) = function.ty.clone() else {
            if !function.ty.has_error() {
                let wrong = format!("{} can't be called", self.c.a(&function.ty));
                self.error(Diagnostic::new("type-mismatch", function.span, wrong, "call a function here, or remove the parentheses"));
            }
            return self.skip_arguments(args, span);
        };
        self.check_mark(ty.external, marked, span, "a C function");
        let params: Vec<ParamDef> = ty.params.iter().enumerate().map(|(i, (mode, ty))| ParamDef { name: format!("value{}", i + 1), mode: *mode, ty: ty.clone(), span }).collect();
        if !self.count(&params, args, span, "this function") {
            return self.skip_arguments(args, span);
        }
        let mut slots = Vec::new();
        let arguments = params.iter().zip(args).map(|(p, a)| self.argument(p, a, &mut slots)).collect();
        self.new_value(ValueKind::Call(Callee::Value(Box::new(function)), arguments), ty.result.clone(), span)
    }

    fn check_mark(&mut self, needed: bool, marked: bool, span: Span, what: &str) {
        if needed && !marked {
            let wrong = format!("the compiler can't check {what}, so this call has to be marked");
            self.error(Diagnostic::with_edit("unsafe", span, wrong, span.before(), "unsafe "));
        } else if marked && !needed {
            let start = Span { start: span.start.saturating_sub(7), end: span.start, ..span };
            let wrong = "`unsafe` is only for calls to C and for reading or writing through a `Ptr`";
            self.error(Diagnostic::with_edit("unsafe", span, wrong, start, ""));
        }
    }

    fn signature_text(&self, name: &str, params: &[ParamDef]) -> String {
        let list: Vec<String> = params.iter().filter(|p| p.name != "self").map(|p| format!("{}{}: {}", mode_word(p.mode), p.name, self.c.show(&p.ty))).collect();
        format!("{name}({})", list.join(", "))
    }

    fn count(&mut self, params: &[ParamDef], args: &[ast::Arg], span: Span, name: &str) -> bool {
        if params.len() == args.len() {
            return true;
        }
        let count = |n: usize| if n == 1 { "1 argument".to_string() } else { format!("{n} arguments") };
        let wrong = format!("`{name}` takes {}, found {}", count(params.len()), args.len());
        let fix = format!("call it as `{}`", self.signature_text(name, params));
        self.error(Diagnostic::new("arguments", span, wrong, fix));
        false
    }

    /// Checks one argument and fits it to its parameter.
    fn argument(&mut self, param: &ParamDef, arg: &ast::Arg, slots: &mut [Option<Ty>]) -> Argument {
        if let Some(name) = &arg.name {
            let wrong = "arguments of a function have no names, only the fields of a struct do";
            self.error(Diagnostic::with_edit("one-form", name.span, wrong, Span { end: arg.value.span.start, ..name.span }, ""));
        }
        let want = match arg.value.kind {
            // A closure also uses what is known so far: a function with unknown parts.
            ExprKind::Closure(_) => param.ty.map_params(&mut |i, _| Some(slots.get(i as usize).cloned().flatten().unwrap_or(Ty::Error))),
            _ => filled(&param.ty, slots),
        };
        let value = self.value(&arg.value, want.as_ref());
        if param.mode == Mode::Mut && arg.mode != Mode::Mut && !value.ty.has_error() {
            let wrong = format!("the function changes `{}`, so the call has to say `mut`", param.name);
            self.error(Diagnostic::with_edit("mut", arg.value.span, wrong, arg.value.span.before(), "mut "));
        } else if param.mode != Mode::Mut && arg.mode == Mode::Mut {
            let wrong = format!("the function doesn't change `{}`", param.name);
            let word = Span { start: arg.value.span.start - 4, end: arg.value.span.start, ..arg.value.span };
            self.error(Diagnostic::with_edit("mut", arg.value.span, wrong, word, ""));
        }
        let value = self.fit(value, &param.ty, slots);
        let value = match param.mode {
            Mode::Read => value,
            Mode::Own => self.own(value),
            Mode::Mut => {
                self.changeable(&value, "changing it");
                value
            }
        };
        Argument { mode: param.mode, value }
    }

    /// Compares a value with a type that may still have open type parameters.
    fn fit(&mut self, value: Value, pattern: &Ty, slots: &mut [Option<Ty>]) -> Value {
        if unify(pattern, slots, &value.ty) {
            return value;
        }
        let known: Vec<Ty> = slots.iter().enumerate().map(|(i, s)| s.clone().unwrap_or(Ty::Param(i as u32, "_".into()))).collect();
        let want = if slots.is_empty() { pattern.clone() } else { pattern.substitute(&known) };
        self.mismatch(&value, &want);
        self.failed(value.span)
    }

    /// Turns the filled slots into type arguments and checks what the parameters ask for.
    fn finish_slots(&mut self, slots: Vec<Option<Ty>>, generics: &[GenericDef], span: Span, name: &str, fix: &str) -> Option<Vec<Ty>> {
        let mut args = Vec::new();
        for (slot, generic) in slots.into_iter().zip(generics) {
            let Some(ty) = slot else {
                if !self.c.errors.iter().any(|e| e.span.file == span.file && e.span.start >= span.start && e.span.end <= span.end) {
                    let wrong = format!("nothing here says what the type `{}` of `{name}` is", generic.name);
                    self.error(Diagnostic::new("type-mismatch", span, wrong, fix));
                }
                return None;
            };
            self.c.check_bounds(&ty, generic, &self.generics.clone(), span);
            args.push(ty);
        }
        Some(args)
    }

    #[allow(clippy::too_many_arguments)]
    fn call_function(&mut self, id: FunctionId, mut slots: Vec<Option<Ty>>, receiver: Option<Argument>, args: &[ast::Arg], want: Option<&Ty>, span: Span, name_span: Span, marked: bool) -> Value {
        let f = self.c.program.function(id);
        let (name, params, generics, result, from) = (f.name.clone(), f.params.clone(), f.generics.clone(), f.result.clone(), f.from);
        let c = matches!(f.kind, FunctionKind::C { .. });
        let callback = f.kind == FunctionKind::Callback;
        let raw = f.kind == FunctionKind::Builtin && matches!(name.as_str(), "Ptr.read" | "Ptr.write");
        self.check_mark(c || raw, marked, span, if raw { "what a `Ptr` points to" } else { "a C function" });
        if callback {
            let wrong = format!("`{name}` is meant to be called by C");
            self.error(Diagnostic::new("c-type", name_span, wrong, "pass its name to a C function, or move the shared code into a plain `fn`"));
        }
        // A method without `self` was reported where it is declared.
        let Some(own) = params.get(receiver.is_some() as usize..) else { return self.skip_arguments(args, span) };
        let short = name.rsplit('.').next().unwrap_or(&name).to_string();
        if !self.count(own, args, span, &short) {
            return self.skip_arguments(args, span);
        }
        if let Some(want) = want {
            let mut trial = slots.clone();
            if unify(&result, &mut trial, want) {
                slots = trial;
            }
        }
        let mut arguments: Vec<Argument> = receiver.into_iter().collect();
        for (param, arg) in own.iter().zip(args) {
            arguments.push(self.argument(param, arg, &mut slots));
        }
        let Some(type_args) = self.finish_slots(slots, &generics, span, &short, "give it an argument or a place that has a known type") else {
            return self.failed(span);
        };
        if let Some(interface) = crate::checker::needed_of_items(&name)
            && !self.c.modules[self.module].library
            && !self.c.satisfies(&type_args[0], self.c.prelude_interface(interface), &self.generics)
        {
            let item = self.c.show(&type_args[0]);
            let wrong = format!("`{short}` needs items that support `{interface}`, but `{item}` doesn't");
            let fix = if interface == "Order" {
                format!("sort by a number or text of each item, such as `xs.sort_by(fn(x: {item}) -> int {{ return ... }})`")
            } else {
                self.c.how_to_support(&type_args[0], interface)
            };
            self.error(Diagnostic::new("interface", span, wrong, fix));
        }
        if name == "List.contains" && !self.c.comparable(&type_args[0], &mut Vec::new()) {
            let wrong = "functions have no content that `contains` could compare";
            self.error(Diagnostic::new("interface", span, wrong, "go through the list with `for` and compare a name or number that you keep next to the function"));
        }
        if raw && !self.c.program.is_copy(&type_args[0]) && !type_args[0].has_error() {
            let wrong = format!("`{short}` copies memory, and {} can't be copied like that", self.c.a(&type_args[0]));
            self.error(Diagnostic::new("c-type", span, wrong, "use a pointer to numbers or to an `extern struct`"));
        }
        let ty = result.substitute(&type_args);
        let owned = from.is_none();
        Value { kind: ValueKind::Call(Callee::Function(id, type_args), arguments), ty, span, owned }
    }

    fn method_call(&mut self, of: &ast::Expr, name: &ast::Name, args: &[ast::Arg], want: Option<&Ty>, span: Span, marked: bool) -> Value {
        let receiver = self.value(of, None);
        if receiver.ty.has_error() {
            return self.skip_arguments(args, span);
        }
        if name.text == "clone" {
            self.check_mark(false, marked, span, "");
            if !args.is_empty() {
                self.error(Diagnostic::new("arguments", span, "`clone` takes no arguments", "write `.clone()`"));
            }
            let ty = receiver.ty.clone();
            return self.new_value(ValueKind::Clone(Box::new(receiver)), ty, span);
        }
        let (methods, type_args) = self.c.methods_of(&receiver.ty, &self.generics);
        let Some((_, id)) = methods.iter().find(|(n, _)| *n == name.text).cloned() else {
            let is_field = match &receiver.ty {
                Ty::Named(id, _) => matches!(&self.c.program.type_def(*id).shape, Shape::Struct(fields) if fields.iter().any(|f| f.name == name.text)),
                _ => false,
            };
            if is_field {
                let field = self.field(receiver, name, of.span.to(name.span));
                return self.call_value(field, args, span, marked);
            }
            self.no_method(&receiver, name, &methods, span);
            return self.skip_arguments(args, span);
        };
        let f = self.c.program.function(id);
        let (mode, module, public, generics) = (f.params.first().map_or(Mode::Read, |p| p.mode), f.module, f.public, f.generics.len());
        if !public && !self.same_module(module) {
            let (wrong, declared) = (format!("the method `{}` is private to its module", name.text), f.span);
            let path = self.c.sources.get(declared.file).path.clone();
            let fix = if self.c.modules[module].library { self.public_members(&receiver.ty) } else { format!("write `pub` in front of it in {path}, or use a public method") };
            self.error(Diagnostic::new("private", name.span, wrong, fix));
        }
        let receiver = match mode {
            Mode::Read => receiver,
            Mode::Own => self.own(receiver),
            Mode::Mut => {
                self.changeable(&receiver, &format!("`{}`", name.text));
                receiver
            }
        };
        let mut slots: Vec<Option<Ty>> = type_args.into_iter().map(Some).collect();
        slots.resize(generics, None);
        self.call_function(id, slots, Some(Argument { mode, value: receiver }), args, want, span, name.span, marked)
    }

    fn no_method(&mut self, receiver: &Value, name: &ast::Name, methods: &[(String, FunctionId)], span: Span) {
        let text = self.c.sources.text(receiver.span).to_string();
        let wrong = format!("{} has no method `{}`", self.c.a(&receiver.ty), name.text);
        let methods: Vec<(String, FunctionId)> = methods.iter().filter(|(_, id)| self.c.program.function(*id).public || self.same_module(self.c.program.function(*id).module)).cloned().collect();
        let map = self.c.program.map_types(&receiver.ty).is_some();
        let has = |method: &str| methods.iter().any(|(n, _)| n == method);
        let plain = name.text.replace('_', "").to_lowercase();
        let error = match plain.as_str() {
            "isempty" if has("len") => Diagnostic::with_edit("unknown-name", name.span, wrong, span, format!("{text}.len() == 0")),
            "tostring" | "tostr" | "str" => Diagnostic::with_edit("unknown-name", name.span, wrong, span, self.text_of(&[receiver])),
            "unwrap" if has("expect") => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span.to(span.after()), "expect(\"why this can't fail\")"),
            "isnone" | "issome" | "isok" | "iserr" if has("expect") => Diagnostic::new("unknown-name", name.span, wrong, "use `match`, or compare: `x == none`"),
            "pushstr" | "append" | "concat" if receiver.ty == Ty::Str => Diagnostic::new("unknown-name", name.span, wrong, format!("build a new text: `{text} = \"{{{text}}}...\"`")),
            "iter" | "into_iter" | "intoiter" if has("push") => Diagnostic::with_edit("unknown-name", name.span, wrong, receiver.span.after().to(span.after()), ""),
            "items" | "entries" | "iter" | "values" if map => {
                let fix = format!("go over the map itself: `for entry in {text} {{ ... }}` with `entry.key` and `entry.value`");
                Diagnostic::new("unknown-name", name.span, wrong, fix)
            }
            "getordefault" | "setdefault" | "entry" if map => Diagnostic::new("unknown-name", name.span, wrong, format!("write `{text}.get(key).unwrap_or(...)`, and store a new value with `{text}.set(key, value)`")),
            "add" | "push" | "append" | "put" if map => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, "set"),
            "map" | "filter" | "foreach" | "fold" | "reduce" | "any" | "all" => Diagnostic::new("unknown-name", name.span, wrong, "write a `for` loop, the one way to go over many values; collect results with `push`"),
            _ => match suggestions::closest(&name.text, methods.iter().map(|(n, _)| n.as_str())) {
                Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                None if methods.is_empty() => Diagnostic::new("unknown-name", name.span, wrong, "write a function that takes the value as an argument"),
                None => Diagnostic::new("unknown-name", name.span, wrong, self.public_members(&receiver.ty)),
            },
        };
        self.error(error);
    }

    /// `User(name: "Ada")`, `List[int]()` or `float(n)`.
    fn create(&mut self, callee: &ast::Expr, args: &[ast::Arg], want: Option<&Ty>, span: Span) -> Value {
        if let Some((id, type_args)) = self.user_type_of(callee) {
            if id == self.c.prelude_type("Map") {
                return self.create_map(id, type_args, args, want, span, callee.span);
            }
            return self.create_struct(id, type_args, args, want, span, callee.span);
        }
        if let ExprKind::Name(name) = &callee.kind
            && matches!(name.as_str(), "List" | "Pool" | "Id" | "Ptr")
        {
            let text = match want {
                Some(ty @ (Ty::List(_) | Ty::Pool(_))) => self.c.show(ty),
                _ => format!("{name}[int]"),
            };
            let wrong = format!("nothing here says what the `{name}` holds");
            self.error(Diagnostic::with_edit("type-mismatch", callee.span, wrong, callee.span, text));
            return self.skip_arguments(args, span);
        }
        let Some(ty) = self.written_type(callee) else {
            let wrong = format!("`{}` is not a type", self.c.sources.text(callee.span));
            self.error(Diagnostic::new("type-mismatch", callee.span, wrong, "write a type with names and brackets, such as `List[List[int]]()`"));
            return self.skip_arguments(args, span);
        };
        match &ty {
            Ty::List(_) | Ty::Pool(_) => {
                if !args.is_empty() {
                    let shown = self.c.show(&ty);
                    let wrong = format!("`{shown}()` creates an empty one and takes no arguments");
                    self.error(Diagnostic::new("arguments", span, wrong, "write a list with items as `[a, b]`, or add them with `push`"));
                    return self.skip_arguments(args, span);
                }
                self.new_value(ValueKind::List(Vec::new()), ty, span)
            }
            _ if ty.is_number() => self.convert(ty, args, span),
            Ty::Str => {
                let value = args.first().map(|a| self.value(&a.value, None));
                let text = value.map_or("\"\"".to_string(), |v| self.text_of(&[&v]));
                self.error(Diagnostic::with_edit("one-form", span, "a value becomes a text by standing in one", span, text));
                self.new_value(ValueKind::Error, Ty::Str, span)
            }
            Ty::Error => self.skip_arguments(args, span),
            _ => {
                let wrong = format!("{} can't be created like this", self.c.a(&ty));
                self.error(Diagnostic::new("type-mismatch", span, wrong, "use a value that already has this type"));
                self.skip_arguments(args, span)
            }
        }
    }

    /// `Map[str, int]()`
    fn create_map(&mut self, id: TypeId, type_args: Option<Vec<Ty>>, args: &[ast::Arg], want: Option<&Ty>, span: Span, name_span: Span) -> Value {
        let Some(type_args) = type_args else {
            let text = match want {
                Some(ty) if self.c.program.map_types(ty).is_some() => self.c.show(ty),
                _ => "Map[str, int]".to_string(),
            };
            let wrong = "nothing here says what the `Map` holds";
            self.error(Diagnostic::with_edit("type-mismatch", name_span, wrong, name_span, text));
            return self.skip_arguments(args, span);
        };
        let ty = Ty::Named(id, type_args.into());
        if !args.is_empty() {
            let wrong = format!("`{}()` creates an empty one and takes no arguments", self.c.show(&ty));
            self.error(Diagnostic::new("arguments", span, wrong, "add each value with `.set(key, value)`"));
            return self.skip_arguments(args, span);
        }
        self.new_value(ValueKind::List(Vec::new()), ty, span)
    }

    fn user_type_of(&mut self, callee: &ast::Expr) -> Option<(TypeId, Option<Vec<Ty>>)> {
        let head = match &callee.kind {
            ExprKind::Index(of, _) => of,
            _ => callee,
        };
        if let ExprKind::Name(name) = &head.kind
            && !matches!(self.c.lookup(self.module, name), Some(Definition::Type(_)))
        {
            return None;
        }
        self.named_type(callee)
    }

    /// `float(n)`, `u8(n)`
    fn convert(&mut self, ty: Ty, args: &[ast::Arg], span: Span) -> Value {
        let shown = self.c.show(&ty);
        let [arg] = args else {
            let wrong = format!("`{shown}(...)` converts exactly one number");
            self.error(Diagnostic::new("arguments", span, wrong, format!("write `{shown}(x)`")));
            return self.skip_arguments(args, span);
        };
        let value = self.value(&arg.value, if ty.is_int() { Some(&ty) } else { None });
        if value.ty.has_error() {
            return self.new_value(ValueKind::Error, ty, span);
        }
        if value.ty.is_number() {
            return self.new_value(ValueKind::Convert(Box::new(value)), ty, span);
        }
        let text = self.c.sources.text(value.span).to_string();
        let wrong = format!("`{shown}(...)` converts numbers, but this is {}", self.c.a(&value.ty));
        let error = match (&value.ty, ty.is_float()) {
            (Ty::Str, true) => Diagnostic::new("type-mismatch", span, wrong, format!("write `{text}.parse_float()`, which gives a `Result` because the text may not be a number")),
            (Ty::Str, false) => Diagnostic::new("type-mismatch", span, wrong, format!("write `{text}.parse_int()`, which gives a `Result` because the text may not be a number")),
            (Ty::Bool, _) => Diagnostic::new("type-mismatch", span, wrong, "use `match x { true => 1 ...` and `false => 0 }`"),
            _ => Diagnostic::new("type-mismatch", span, wrong, "use a number here"),
        };
        self.error(error);
        self.failed(span)
    }

    fn create_struct(&mut self, id: TypeId, type_args: Option<Vec<Ty>>, args: &[ast::Arg], want: Option<&Ty>, span: Span, name_span: Span) -> Value {
        let def = self.c.program.type_def(id);
        let (name, generics, module) = (def.name.clone(), def.generics.clone(), def.module);
        let Shape::Struct(fields) = &def.shape else {
            let Shape::Enum(variants) = &def.shape else { unreachable!() };
            let names: Vec<String> = variants.iter().map(|v| format!("`{name}.{}`", v.name)).collect();
            let wrong = format!("`{name}` is an enum; a value of it is one of its variants");
            self.error(Diagnostic::new("type-mismatch", name_span, wrong, format!("write one of these: {}", names.join(", "))));
            return self.skip_arguments(args, span);
        };
        let fields: Vec<(String, Ty, bool)> = fields.iter().map(|f| (f.name.clone(), f.ty.clone(), f.public)).collect();
        let example = fields.iter().map(|(n, t, _)| format!("{n}: {}", self.c.show(t))).collect::<Vec<_>>().join(", ");
        if let Some((private, ..)) = fields.iter().find(|f| !f.2)
            && !self.same_module(module)
        {
            let wrong = format!("`{name}` has the private field `{private}`, so only its own module can create one");
            self.error(Diagnostic::new("private", span, wrong, format!("call a public function of the module that returns a `{name}`, or write `pub` before the field")));
        }
        let mut slots: Vec<Option<Ty>> = match type_args {
            Some(args) => args.into_iter().map(Some).collect(),
            None => vec![None; generics.len()],
        };
        if let Some(Ty::Named(wanted, wanted_args)) = want
            && *wanted == id
            && !wanted_args.iter().any(Ty::has_error)
        {
            for (slot, arg) in slots.iter_mut().zip(wanted_args.iter()) {
                slot.get_or_insert(arg.clone());
            }
        }
        let mut values: Vec<(usize, Value)> = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let Some(field_name) = &arg.name else {
                let guess = match &arg.value.kind {
                    ExprKind::Name(n) if fields.iter().any(|f| f.0 == *n) => Some(n.clone()),
                    _ => fields.get(i).filter(|_| args.len() == fields.len()).map(|f| f.0.clone()),
                };
                let wrong = "the fields of a struct are written with their names";
                let error = match guess {
                    Some(guess) => Diagnostic::with_edit("arguments", arg.value.span, wrong, arg.value.span.before(), format!("{guess}: ")),
                    None => Diagnostic::new("arguments", arg.value.span, wrong, format!("write `{name}({})`", example)),
                };
                self.error(error);
                self.value(&arg.value, None);
                continue;
            };
            let Some(at) = fields.iter().position(|f| f.0 == field_name.text) else {
                let wrong = format!("`{name}` has no field `{}`", field_name.text);
                let error = match suggestions::closest(&field_name.text, fields.iter().map(|f| f.0.as_str())) {
                    Some(found) => Diagnostic::with_edit("unknown-name", field_name.span, wrong, field_name.span, found),
                    None => Diagnostic::new("unknown-name", field_name.span, wrong, format!("its fields are `{}`", example)),
                };
                self.error(error);
                self.value(&arg.value, None);
                continue;
            };
            if values.iter().any(|(other, _)| *other == at) {
                let wrong = format!("the field `{}` is given twice", field_name.text);
                self.error(Diagnostic::new("duplicate-name", field_name.span, wrong, "delete one of the two"));
            }
            let want = filled(&fields[at].1, &slots);
            let value = self.value(&arg.value, want.as_ref());
            let value = self.fit(value, &fields[at].1, &mut slots);
            values.push((at, self.own(value)));
        }
        let missing: Vec<String> = fields.iter().enumerate().filter(|(i, _)| !values.iter().any(|(at, _)| at == i)).map(|(_, f)| format!("{}: {}", f.0, self.c.show(&f.1))).collect();
        if !missing.is_empty() && args.iter().all(|a| a.name.as_ref().is_some_and(|n| fields.iter().any(|f| f.0 == n.text))) {
            let wrong = format!("`{name}` is missing {}", if missing.len() == 1 { "a field" } else { "fields" });
            self.error(Diagnostic::new("arguments", span, wrong, format!("add `{}` with a value", missing.join(", "))));
        }
        let text = format!("write the types, such as `{name}[{}](...)`", vec!["int"; generics.len()].join(", "));
        let Some(type_args) = self.finish_slots(slots, &generics, span, &name, &text) else { return self.failed(span) };
        self.new_value(ValueKind::Struct(values), Ty::Named(id, type_args.into()), span)
    }

    /// Creates an enum value. Without `args`, a variant that holds values stands for the function that creates it.
    pub fn variant(&mut self, id: TypeId, type_args: Option<Vec<Ty>>, index: usize, args: Option<&[ast::Arg]>, want: Option<&Ty>, span: Span) -> Value {
        let def = self.c.program.type_def(id);
        let Shape::Enum(variants) = &def.shape else { unreachable!() };
        let (fields, generics) = (variants[index].fields.clone(), def.generics.clone());
        let short = variants[index].name.clone();
        let borrowing = def.module == 0 && matches!(def.name.as_str(), "Option" | "Result");
        let name = if borrowing { short.clone() } else { format!("{}.{short}", def.name) };
        let mut slots: Vec<Option<Ty>> = match type_args {
            Some(args) => args.into_iter().map(Some).collect(),
            None => vec![None; generics.len()],
        };
        let self_type = Ty::Named(id, generics.iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name.as_str().into())).collect::<Vec<_>>().into());
        if args.is_none() && !fields.is_empty() {
            let ty = Ty::Function(Rc::new(FunctionType { external: false, params: fields.iter().map(|f| (Mode::Own, f.clone())).collect(), result: self_type.clone() }));
            if let Some(want) = want {
                unify(&ty, &mut slots, want);
            }
            if let Some(Ty::Named(..)) = want {
                let wrong = format!("`{name}` holds {} value{}", fields.len(), if fields.len() == 1 { "" } else { "s" });
                let text = format!("({})", fields.iter().map(|f| self.c.show(f)).collect::<Vec<_>>().join(", "));
                self.error(Diagnostic::new("arguments", span, wrong, format!("write the value in parentheses: `{name}{text}`")));
                return self.failed(span);
            }
            let Some(type_args) = self.finish_slots(slots, &generics, span, &name, "call it with a value") else { return self.failed(span) };
            let enum_type = self_type.substitute(&type_args);
            return self.new_value(ValueKind::Constructor(enum_type, index), ty.substitute(&type_args), span);
        }
        if let Some(want) = want {
            let mut trial = slots.clone();
            if unify(&self_type, &mut trial, want) {
                slots = trial;
            }
        }
        let args = args.unwrap_or(&[]);
        let mut values = Vec::new();
        let unit = fields.len() == 1 && args.is_empty() && matches!(filled(&fields[0], &slots), Some(Ty::Unit) | None) && borrowing;
        if unit {
            unify(&fields[0], &mut slots, &Ty::Unit);
            values.push(self.new_value(ValueKind::Unit, Ty::Unit, span));
        } else if fields.len() != args.len() {
            let wrong = format!("`{name}` holds {} value{}, found {}", fields.len(), if fields.len() == 1 { "" } else { "s" }, args.len());
            let known: Vec<String> = fields.iter().map(|f| self.c.show(&filled(f, &slots).unwrap_or(f.clone()))).collect();
            let fix = if fields.is_empty() { format!("write `{name}`") } else { format!("write `{name}({})` with a value for each type", known.join(", ")) };
            self.error(Diagnostic::new("arguments", span, wrong, fix));
            return self.skip_arguments(args, span);
        }
        for (arg, field) in args.iter().zip(&fields) {
            if let Some(field_name) = &arg.name {
                let wrong = "the values of a variant have no names";
                self.error(Diagnostic::with_edit("one-form", field_name.span, wrong, Span { end: arg.value.span.start, ..field_name.span }, ""));
            }
            let want = filled(field, &slots);
            let value = self.value(&arg.value, want.as_ref());
            let value = self.fit(value, field, &mut slots);
            // `some(x)`, `ok(x)` and `err(x)` may carry a borrow out of a function with `from`.
            let value = if borrowing { self.own_or_borrow(value) } else { self.own(value) };
            values.push(value);
        }
        let fix = format!("write the types, such as `{}[{}].{short}`", self.c.program.type_def(id).name, vec!["int"; generics.len()].join(", "));
        let Some(type_args) = self.finish_slots(slots, &generics, span, &name, &fix) else { return self.failed(span) };
        let owned = values.iter().all(|v| v.owned || self.c.program.is_copy(&v.ty));
        Value { kind: ValueKind::Variant(index, values), ty: self_type.substitute(&type_args), span, owned }
    }
}
