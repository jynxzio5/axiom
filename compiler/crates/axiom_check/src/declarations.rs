//! Collects everything that stands outside functions and resolves its types.

use crate::checker::{BuiltinType, Checker, Constant, Definition, MAIN, PRELUDE};
use crate::names::Meaning;
use crate::program::*;
use crate::suggestions;
use crate::types::{FunctionId, FunctionType, IntType, InterfaceId, Ty, TypeId};
use axiom_ast::{self as ast, ItemKind, Mode, TypeKind};
use axiom_diagnostics::{Diagnostic, Span};
use std::rc::Rc;

/// What the methods of a type have in common.
struct Owner {
    name: String,
    generics: Vec<GenericDef>,
    self_type: Ty,
}

pub const BUILTIN_TYPES: [&str; 16] = ["int", "float", "bool", "str", "i8", "i16", "i32", "u8", "u16", "u32", "u64", "f32", "List", "Pool", "Id", "Ptr"];

impl Checker<'_> {
    pub fn declare(&mut self) {
        let trees: Vec<Vec<ast::Item>> = self.modules.iter().map(|m| m.tree.items.clone()).collect();
        for (module, items) in trees.iter().enumerate() {
            for item in items {
                self.declare_name(module, item);
            }
        }
        for (module, items) in trees.iter().enumerate() {
            for item in items {
                self.declare_generics(module, item);
            }
        }
        for (module, items) in trees.iter().enumerate() {
            for item in items {
                self.declare_contents(module, item);
            }
        }
        self.declared = true;
        for (ty, generic, generics, span) in std::mem::take(&mut self.keys) {
            self.check_bounds(&ty, &generic, &generics, span);
        }
        self.check_interfaces();
        self.check_sizes();
        self.find_main();
    }

    fn declare_name(&mut self, module: usize, item: &ast::Item) {
        let (name, definition) = match &item.kind {
            ItemKind::Struct(s) => (&s.name, self.add_type(module, item.public, &s.name, s.external, Shape::Struct(Vec::new()))),
            ItemKind::Enum(e) => (&e.name, self.add_type(module, item.public, &e.name, false, Shape::Enum(Vec::new()))),
            ItemKind::Interface(i) => {
                let id = InterfaceId(self.program.interfaces.len() as u32);
                self.program.interfaces.push(InterfaceDef { name: i.name.text.clone(), module, public: item.public, span: i.name.span, methods: Vec::new() });
                (&i.name, Definition::Interface(id))
            }
            ItemKind::Function(f) => (&f.name, Definition::Function(self.add_function(module, item.public, &f.name.text, f.name.span))),
            ItemKind::Const(c) => {
                self.constants.push(Constant { module, name: c.name.text.clone(), tree: c.value.clone(), value: None, running: false });
                (&c.name, Definition::Constant(self.constants.len() - 1))
            }
            ItemKind::Extern(block) => {
                for f in &block.functions {
                    let id = self.add_function(module, f.public, &f.function.name.text, f.function.name.span);
                    self.add_name(module, &f.function.name, Definition::Function(id), f.public);
                }
                return;
            }
            ItemKind::Use(_) | ItemKind::Builtin(_) => return,
        };
        if !self.modules[module].library {
            let first = name.text.trim_start_matches('_').chars().next().unwrap_or('a');
            let is_type = matches!(definition, Definition::Type(_) | Definition::Interface(_));
            let upper = is_type || matches!(definition, Definition::Constant(_));
            if first.is_lowercase() == upper {
                let (what, text) = match definition {
                    Definition::Constant(_) => ("a constant's name is written in capitals", name.text.to_uppercase()),
                    _ if is_type => ("a type's name starts with a capital letter", capitalised(&name.text)),
                    _ => ("a function's name is written in small letters", snake_case(&name.text)),
                };
                self.error(Diagnostic::with_edit("naming", name.span, what, name.span, text));
            }
        }
        self.add_name(module, name, definition, item.public);
    }

    fn add_name(&mut self, module: usize, name: &ast::Name, definition: Definition, public: bool) {
        let taken_by_compiler = BUILTIN_TYPES.contains(&name.text.as_str()) || module != PRELUDE && self.modules[PRELUDE].names.get(&name.text).is_some_and(|d| d.1);
        if taken_by_compiler {
            let wrong = format!("`{}` already has a meaning in every Axiom program", name.text);
            self.error(Diagnostic::with_edit("duplicate-name", name.span, wrong, name.span, format!("{}2", name.text)));
            return;
        }
        if let Some((_, _, first)) = self.modules[module].names.get(&name.text) {
            let wrong = format!("`{}` is already declared at {}", name.text, self.sources.start_of(*first));
            self.error(Diagnostic::with_edit("duplicate-name", name.span, wrong, name.span, format!("{}2", name.text)));
            return;
        }
        self.modules[module].names.insert(name.text.clone(), (definition, public, name.span));
    }

    fn add_type(&mut self, module: usize, public: bool, name: &ast::Name, external: bool, shape: Shape) -> Definition {
        let id = TypeId(self.program.types.len() as u32);
        self.program.types.push(TypeDef {
            name: name.text.clone(),
            module,
            public,
            span: name.span,
            external,
            generics: Vec::new(),
            interfaces: Vec::new(),
            shape,
            methods: Vec::new(),
        });
        Definition::Type(id)
    }

    fn add_function(&mut self, module: usize, public: bool, name: &str, span: Span) -> FunctionId {
        self.program.functions.push(FunctionDef {
            name: name.to_string(),
            module,
            public,
            span,
            kind: FunctionKind::Axiom,
            generics: Vec::new(),
            type_generics: 0,
            params: Vec::new(),
            result: Ty::Unit,
            from: None,
            body: None,
        });
        FunctionId(self.program.functions.len() as u32 - 1)
    }

    fn type_named(&self, module: usize, name: &ast::Name) -> Option<TypeId> {
        match self.modules[module].names.get(&name.text) {
            Some((Definition::Type(id), _, span)) if *span == name.span => Some(*id),
            _ => None,
        }
    }

    fn declare_generics(&mut self, module: usize, item: &ast::Item) {
        let (name, generics, interfaces) = match &item.kind {
            ItemKind::Struct(s) => (&s.name, &s.generics, &s.interfaces),
            ItemKind::Enum(e) => (&e.name, &e.generics, &e.interfaces),
            _ => return,
        };
        let Some(id) = self.type_named(module, name) else { return };
        let generics = self.generics(module, generics);
        self.program.types[id.0 as usize].generics = generics;
        for interface in interfaces {
            let Some(found) = self.interface(module, interface) else { continue };
            if found == self.prelude_interface("Order") {
                let wrong = "only numbers and texts have an order";
                let fix = "remove `Order`, and sort with `xs.sort_by(key)`, where `key` is a function that returns a number or text";
                self.error(Diagnostic::new("interface", interface.span, wrong, fix));
                continue;
            }
            if found == self.prelude_interface("Hash") {
                let wrong = "`Hash` is never written for a type: everything made of whole numbers, `bool` and texts has it";
                self.error(Diagnostic::new("interface", interface.span, wrong, "remove `Hash` here"));
                continue;
            }
            self.program.types[id.0 as usize].interfaces.push((found, interface.span));
        }
    }

    fn generics(&mut self, module: usize, generics: &[ast::Generic]) -> Vec<GenericDef> {
        let bounds = |checker: &mut Self, g: &ast::Generic| g.bounds.iter().filter_map(|b| checker.interface(module, b)).collect();
        let found: Vec<GenericDef> = generics.iter().map(|g| GenericDef { name: g.name.text.clone(), span: g.name.span, bounds: bounds(self, g) }).collect();
        found.iter().for_each(|g| self.note_generic(g));
        found
    }

    fn interface(&mut self, module: usize, ty: &ast::Type) -> Option<InterfaceId> {
        let TypeKind::Named { path, args } = &ty.kind else {
            self.error(Diagnostic::new("unknown-name", ty.span, "this is not an interface", "write the name of an interface, such as `Show`"));
            return None;
        };
        if let [name] = &path[..]
            && self.at_cursor(&name.text)
        {
            self.fit_interfaces(module);
        }
        let definition = match &path[..] {
            [name] => self.lookup(module, &name.text).inspect(|found| self.note(name.span, Meaning::of(*found))),
            [of, name] => match self.modules[module].uses.get(&of.text).copied() {
                Some((target, _)) => {
                    self.note(of.span, Meaning::Module(target));
                    Some(self.lookup_in(module, target, name)?)
                }
                None => None,
            },
            _ => None,
        };
        match definition {
            Some(Definition::Interface(id)) if args.is_empty() => Some(id),
            _ => {
                let text = self.sources.text(ty.span).to_string();
                let names: Vec<&str> = self.program.interfaces.iter().map(|i| i.name.as_str()).collect();
                let wrong = format!("there is no interface `{text}`");
                let error = match suggestions::closest(&text, names.iter().copied()) {
                    Some(found) => Diagnostic::with_edit("unknown-name", ty.span, wrong, ty.span, found),
                    None => Diagnostic::new("unknown-name", ty.span, wrong, format!("declare it with `interface {text} {{ ... }}`, or use one of these: {}", names.join(", "))),
                };
                self.error(error);
                None
            }
        }
    }

    fn declare_contents(&mut self, module: usize, item: &ast::Item) {
        match &item.kind {
            ItemKind::Struct(s) => {
                let Some(id) = self.type_named(module, &s.name) else { return };
                let owner = self.owner(id);
                let mut fields: Vec<FieldDef> = Vec::new();
                for field in &s.fields {
                    self.check_unique(&field.name, fields.iter().map(|f| f.name.as_str()), "field");
                    let ty = self.resolve(module, &owner.generics, &field.ty);
                    if s.external {
                        self.check_c_type(&ty, field.ty.span, true);
                    }
                    fields.push(FieldDef { name: field.name.text.clone(), public: field.public, ty, span: field.name.span });
                }
                let names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
                self.program.types[id.0 as usize].shape = Shape::Struct(fields);
                self.program.types[id.0 as usize].methods = self.methods(module, &owner, &s.methods, &names);
            }
            ItemKind::Enum(e) => {
                let Some(id) = self.type_named(module, &e.name) else { return };
                let owner = self.owner(id);
                let mut variants: Vec<VariantDef> = Vec::new();
                for variant in &e.variants {
                    self.check_unique(&variant.name, variants.iter().map(|v| v.name.as_str()), "variant");
                    if !self.modules[module].library && variant.name.text.starts_with(char::is_lowercase) {
                        let wrong = "a variant's name starts with a capital letter";
                        self.error(Diagnostic::with_edit("naming", variant.name.span, wrong, variant.name.span, capitalised(&variant.name.text)));
                    }
                    let fields = variant.fields.iter().map(|t| self.resolve(module, &owner.generics, t)).collect();
                    variants.push(VariantDef { name: variant.name.text.clone(), fields, span: variant.name.span });
                }
                if variants.is_empty() {
                    let wrong = format!("the enum `{}` has no variants, so no value of it can exist", e.name.text);
                    self.error(Diagnostic::new("empty-enum", e.name.span, wrong, "add at least one variant on a line of its own"));
                }
                self.program.types[id.0 as usize].shape = Shape::Enum(variants);
                self.program.types[id.0 as usize].methods = self.methods(module, &owner, &e.methods, &[]);
            }
            ItemKind::Interface(i) => {
                let Some((Definition::Interface(id), _, span)) = self.modules[module].names.get(&i.name.text).copied() else { return };
                if span != i.name.span {
                    return;
                }
                let owner = Owner { name: i.name.text.clone(), generics: vec![GenericDef { name: i.name.text.clone(), span: i.name.span, bounds: vec![id] }], self_type: Ty::Param(0, i.name.text.as_str().into()) };
                for f in &i.methods {
                    let function = self.add_function(module, true, &format!("{}.{}", i.name.text, f.name.text), f.name.span);
                    self.signature(module, function, f, Some(&owner), FunctionKind::Interface(id));
                    if f.params.first().is_none_or(|p| p.name.text != "self") {
                        let wrong = format!("`{}` has no `self`, so it can't be called on a value", f.name.text);
                        self.error(Diagnostic::new("self", f.name.span, wrong, "make `self` its first parameter"));
                    }
                    self.program.interfaces[id.0 as usize].methods.push(function);
                }
            }
            ItemKind::Function(f) => {
                let Some((Definition::Function(id), _, span)) = self.modules[module].names.get(&f.name.text).copied() else { return };
                if span == f.name.span {
                    let kind = if f.external { FunctionKind::Callback } else { FunctionKind::Axiom };
                    self.signature(module, id, f, None, kind);
                }
            }
            ItemKind::Extern(block) => {
                for f in &block.functions {
                    let Some((Definition::Function(id), _, span)) = self.modules[module].names.get(&f.function.name.text).copied() else { continue };
                    if span == f.function.name.span {
                        self.signature(module, id, &f.function, None, FunctionKind::C { library: block.library.clone() });
                    }
                }
            }
            ItemKind::Builtin(b) => {
                let generics = self.generics(module, &b.generics);
                let param = || Rc::new(Ty::Param(0, "T".into()));
                let self_type = match b.name.text.as_str() {
                    "List" => Ty::List(param()),
                    "Pool" => Ty::Pool(param()),
                    "Cell" => Ty::Cell(param()),
                    "Ptr" => Ty::Ptr(param()),
                    name => builtin_type(name).expect("the prelude only names known types"),
                };
                let interfaces = b.interfaces.iter().filter_map(|i| self.interface(module, i)).collect();
                self.builtins.insert(b.name.text.clone(), BuiltinType { interfaces, methods: Vec::new() });
                let owner = Owner { name: b.name.text.clone(), generics, self_type };
                let methods = self.methods(module, &owner, &b.methods, &[]);
                self.builtins.get_mut(&b.name.text).expect("just added").methods = methods;
            }
            ItemKind::Use(_) | ItemKind::Const(_) => {}
        }
    }

    fn owner(&self, id: TypeId) -> Owner {
        let def = self.program.type_def(id);
        let args: Vec<Ty> = def.generics.iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name.as_str().into())).collect();
        Owner { name: def.name.clone(), generics: def.generics.clone(), self_type: Ty::Named(id, args.into()) }
    }

    fn check_unique<'n>(&mut self, name: &ast::Name, mut others: impl Iterator<Item = &'n str>, what: &str) {
        if others.any(|o| o == name.text) {
            let wrong = format!("there are two {what}s called `{}`", name.text);
            self.error(Diagnostic::with_edit("duplicate-name", name.span, wrong, name.span, format!("{}2", name.text)));
        }
    }

    fn methods(&mut self, module: usize, owner: &Owner, methods: &[ast::Method], fields: &[String]) -> Vec<(String, FunctionId)> {
        let mut found: Vec<(String, FunctionId)> = Vec::new();
        for method in methods {
            let f = &method.function;
            self.check_unique(&f.name, found.iter().map(|(n, _)| n.as_str()).chain(fields.iter().map(String::as_str)), "member");
            if f.name.text == "clone" {
                let wrong = "every type already has `clone`";
                self.error(Diagnostic::new("duplicate-name", f.name.span, wrong, "delete this method, or give it another name"));
            }
            let id = self.add_function(module, method.public, &format!("{}.{}", owner.name, f.name.text), f.name.span);
            if f.params.first().is_none_or(|p| p.name.text != "self") {
                let wrong = format!("`{}` has no `self`, so it can't be called on a value", f.name.text);
                let fix = "make `self` its first parameter, or move the function out of the type";
                self.error(Diagnostic::new("self", f.name.span, wrong, fix));
            }
            self.signature(module, id, f, Some(owner), FunctionKind::Axiom);
            found.push((f.name.text.clone(), id));
        }
        found
    }

    fn signature(&mut self, module: usize, id: FunctionId, f: &ast::Function, owner: Option<&Owner>, kind: FunctionKind) {
        let mut generics = owner.map(|o| o.generics.clone()).unwrap_or_default();
        let type_generics = generics.len();
        generics.extend(self.generics(module, &f.generics));
        let c = matches!(kind, FunctionKind::C { .. } | FunctionKind::Callback);
        if c && let Some(generic) = f.generics.first() {
            self.error(Diagnostic::new("c-type", generic.name.span, "C functions have no type parameters", "write one function per type"));
        }
        let mut params: Vec<ParamDef> = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            self.check_unique(&p.name, params.iter().map(|p| p.name.as_str()), "parameter");
            let ty = match (&p.ty, owner) {
                (Some(ty), _) => {
                    let resolved = self.resolve(module, &generics, ty);
                    if c {
                        self.check_c_type(&resolved, ty.span, false);
                    }
                    resolved
                }
                (None, Some(owner)) if i == 0 => owner.self_type.clone(),
                _ => {
                    let wrong = if owner.is_some() { "`self` is always the first parameter" } else { "only functions inside a type have `self`" };
                    self.error(Diagnostic::new("self", p.name.span, wrong, "move it, or give the parameter another name and a type"));
                    Ty::Error
                }
            };
            self.note_parameter(module, &p.name, p.mode, &ty);
            params.push(ParamDef { name: p.name.text.clone(), mode: p.mode, ty, span: p.name.span });
        }
        let result = match &f.result {
            Some(ty) => {
                let resolved = self.resolve(module, &generics, ty);
                if c {
                    self.check_c_type(&resolved, ty.span, false);
                }
                resolved
            }
            None => Ty::Unit,
        };
        let mut from = None;
        if let Some(name) = &f.from {
            match params.iter().position(|p| p.name == name.text) {
                Some(i) if params[i].mode == Mode::Own => {
                    let wrong = format!("`{}` belongs to this function and is freed when it returns", name.text);
                    let fix = format!("remove `own` from the parameter `{}`, or remove `from {}` and return the value itself", name.text, name.text);
                    self.error(Diagnostic::new("borrow", name.span, wrong, fix));
                }
                Some(i) => {
                    from = Some(i);
                    self.note(name.span, Meaning::Local(params[i].span));
                }
                None => {
                    let wrong = format!("there is no parameter `{}`", name.text);
                    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                    let error = match suggestions::closest(&name.text, names.iter().copied()).or(if names.len() == 1 { Some(names[0]) } else { None }) {
                        Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                        None => Diagnostic::new("unknown-name", name.span, wrong, "name one of the parameters after `from`"),
                    };
                    self.error(error);
                }
            }
        }
        let builtin = f.body.is_none() && kind == FunctionKind::Axiom;
        let def = &mut self.program.functions[id.0 as usize];
        def.kind = if builtin { FunctionKind::Builtin } else { kind };
        def.generics = generics;
        def.type_generics = type_generics;
        def.params = params;
        def.result = result;
        def.from = from;
        if let Some(body) = &f.body {
            self.bodies.push((id, body.clone()));
        }
    }

    /// Reports types that C doesn't know.
    fn check_c_type(&mut self, ty: &Ty, span: Span, field: bool) {
        let inner = self.arguments_of(ty, "Option").map(|args| args[0].clone());
        let good = match inner.as_ref().unwrap_or(ty) {
            Ty::Ptr(_) => true,
            Ty::Function(f) => f.external,
            _ if inner.is_some() => false,
            Ty::Int(_) | Ty::F64 | Ty::F32 | Ty::Bool | Ty::Error => true,
            Ty::Unit | Ty::Never => !field,
            Ty::Named(id, _) => self.program.type_def(*id).external,
            _ => false,
        };
        if !good {
            let fix = match ty {
                Ty::Str => "use `Ptr[u8]` and pass `text.to_c()`, or `Ptr[u16]` and `text.to_c16()` for Windows functions that end in W".to_string(),
                Ty::List(of) => format!("use `Ptr[{}]` and pass the list's `.ptr()`", self.show(of)),
                Ty::Function(_) => "write `extern` before `fn` in this type".to_string(),
                Ty::Named(id, _) if !self.program.type_def(*id).external => format!("declare `{}` as `extern struct`", self.show(ty)),
                _ => "use a number, `bool`, `Ptr[T]`, `Option[Ptr[T]]`, an `extern struct` or an `extern fn` type".to_string(),
            };
            let wrong = format!("C has no type like `{}`", self.show(ty));
            self.error(Diagnostic::new("c-type", span, wrong, fix));
        }
    }

    /// Turns a written type into the real one. `generics` are the type parameters in scope.
    pub fn resolve(&mut self, module: usize, generics: &[GenericDef], ty: &ast::Type) -> Ty {
        let (path, args) = match &ty.kind {
            TypeKind::Function { external, params, result } => {
                let params = params.iter().map(|(mode, t)| (*mode, self.resolve(module, generics, t))).collect();
                let result = result.as_ref().map_or(Ty::Unit, |t| self.resolve(module, generics, t));
                return Ty::Function(Rc::new(FunctionType { external: *external, params, result }));
            }
            TypeKind::Named { path, args } => (path, args),
        };
        let resolved: Vec<Ty> = args.iter().map(|a| self.resolve(module, generics, a)).collect();
        let name = path.last().expect("a path has a name");
        let definition = match &path[..] {
            [_] => {
                if self.at_cursor(&name.text) {
                    self.fit_types(module, generics);
                }
                if let Some(i) = generics.iter().position(|g| g.name == name.text) {
                    self.note(name.span, self.meaning_of_generic(&generics[i]));
                    self.count_arguments(ty, &name.text, 0, &resolved);
                    return Ty::Param(i as u32, name.text.as_str().into());
                }
                if BUILTIN_TYPES.contains(&name.text.as_str()) || matches!(name.text.as_str(), "Unit" | "Never" | "Cell") {
                    self.note(name.span, Meaning::Builtin(name.text.clone()));
                }
                if let Some(ty_found) = builtin_type(&name.text) {
                    self.count_arguments(ty, &name.text, 0, &resolved);
                    return ty_found;
                }
                if matches!(name.text.as_str(), "List" | "Pool" | "Id" | "Ptr") || name.text == "Cell" && self.modules[module].library {
                    if !self.count_arguments(ty, &name.text, 1, &resolved) {
                        return Ty::Error;
                    }
                    let of = Rc::new(resolved[0].clone());
                    return match name.text.as_str() {
                        "List" => Ty::List(of),
                        "Pool" => Ty::Pool(of),
                        "Cell" => Ty::Cell(of),
                        "Id" => Ty::Id(of),
                        _ => Ty::Ptr(of),
                    };
                }
                self.lookup(module, &name.text).inspect(|found| self.note(name.span, Meaning::of(*found)))
            }
            [of, name] => match self.modules[module].uses.get(&of.text).copied() {
                Some((target, _)) => {
                    self.note(of.span, Meaning::Module(target));
                    match self.lookup_in(module, target, name) {
                        Some(found) => Some(found),
                        None => return Ty::Error,
                    }
                }
                None => {
                    self.unknown_module(module, of);
                    return Ty::Error;
                }
            },
            _ => None,
        };
        match definition {
            Some(Definition::Type(id)) => {
                let bounds = self.program.type_def(id).generics.clone();
                if !self.count_arguments(ty, &name.text, bounds.len(), &resolved) {
                    return Ty::Error;
                }
                for ((arg, g), written) in resolved.iter().zip(&bounds).zip(args) {
                    self.check_bounds(arg, g, generics, written.span);
                }
                Ty::Named(id, resolved.into())
            }
            Some(Definition::Interface(_)) => {
                let wrong = format!("`{}` is an interface, not a type", name.text);
                let fix = format!("make the function generic: write `[T: {}]` after its name and use `T` here", name.text);
                self.error(Diagnostic::new("type-mismatch", ty.span, wrong, fix));
                Ty::Error
            }
            _ => {
                let mut names: Vec<&str> = generics.iter().map(|g| g.name.as_str()).chain(BUILTIN_TYPES).chain(["Unit"]).collect();
                let types = |module: usize| self.modules[module].names.iter().filter(|(_, d)| matches!(d.0, Definition::Type(_))).map(|(n, _)| n.as_str());
                names.extend(types(module).chain(types(PRELUDE)));
                let wrong = format!("there is no type `{}`", name.text);
                let error = match suggestions::closest(&name.text, names) {
                    Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                    None => Diagnostic::new("unknown-name", name.span, wrong, format!("declare it with `struct {0} {{ ... }}` or `enum {0} {{ ... }}`", name.text)),
                };
                self.unknown_name(error);
                Ty::Error
            }
        }
    }

    /// Reports a missing name, unless a syntax error may have swallowed its declaration.
    pub fn unknown_name(&mut self, error: Diagnostic) {
        if self.syntax_errors.is_empty() {
            self.error(error);
        }
    }

    pub fn unknown_module(&mut self, module: usize, name: &ast::Name) {
        let used = self.modules[module].uses.keys().map(String::as_str);
        let wrong = format!("there is no module `{}` here", name.text);
        let error = match suggestions::closest(&name.text, used) {
            Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
            None if crate::library::public_modules().any(|m| m == name.text) => {
                let top = Span { start: 0, end: 0, ..name.span };
                Diagnostic::with_edit("unknown-name", name.span, wrong, top, format!("use std.{}\n", name.text))
            }
            None => Diagnostic::new("unknown-name", name.span, wrong, format!("add `use {}` at the top of the file", name.text)),
        };
        self.unknown_name(error);
    }

    fn count_arguments(&mut self, ty: &ast::Type, name: &str, wanted: usize, found: &[Ty]) -> bool {
        if found.len() == wanted {
            return true;
        }
        let count = |n: usize| if n == 1 { "1 type argument".to_string() } else { format!("{n} type arguments") };
        let wrong = format!("`{name}` takes {}, found {}", count(wanted), found.len());
        let fix = match wanted {
            0 => format!("write `{name}` only"),
            1 => format!("write the type it holds, such as `{name}[int]`"),
            _ => format!("write all of them, such as `{name}[{}]`", vec!["int"; wanted].join(", ")),
        };
        self.error(Diagnostic::new("type-mismatch", ty.span, wrong, fix));
        false
    }

    /// Reports a type argument that lacks an interface its parameter asks for.
    pub fn check_bounds(&mut self, arg: &Ty, generic: &GenericDef, generics: &[GenericDef], span: Span) {
        for &bound in &generic.bounds {
            if !self.declared && bound == self.prelude_interface("Hash") {
                let generic = GenericDef { bounds: vec![bound], ..generic.clone() };
                self.keys.push((arg.clone(), generic, generics.to_vec(), span));
                continue;
            }
            if !self.satisfies(arg, bound, generics) {
                let interface = self.program.interface(bound).name.clone();
                let wrong = format!("`{}` must support `{interface}`, but `{}` doesn't", generic.name, self.show(arg));
                let fix = self.how_to_support(arg, &interface);
                self.error(Diagnostic::new("interface", span, wrong, fix));
            }
        }
    }

    pub fn how_to_support(&self, ty: &Ty, interface: &str) -> String {
        match ty {
            Ty::Param(_, name) => format!("ask for it where `{name}` is declared: `[{name}: {interface}]`"),
            Ty::Function(_) if interface == "Show" => "call it, such as `f(...)`, and show the result".to_string(),
            Ty::Named(..) if interface == "Show" && self.program.map_types(ty).is_some() => "go over it with `for entry in ...` and write out what can be shown".to_string(),
            _ if interface == "Hash" => "use a key made of whole numbers, `bool` and texts; a `float` can be written into a text: `\"{x}\"`".to_string(),
            Ty::Named(..) if self.arguments_of(ty, "Option").is_some() || self.arguments_of(ty, "Result").is_some() => {
                "take the value out first with `match`, `?` or `.unwrap_or(...)`".to_string()
            }
            Ty::Named(id, _) if interface == "Show" && self.modules[self.program.type_def(*id).module].library => {
                "show a part of it, or what one of its methods returns".to_string()
            }
            Ty::Named(..) if interface == "Show" => format!("declare `{}: Show` and give it `fn show(self) -> str {{ ... }}`", self.show(ty)),
            Ty::Named(..) if interface != "Order" => format!("declare `{}: {interface}` and give it the interface's methods", self.show(ty)),
            _ => format!("use a type that supports `{interface}`"),
        }
    }

    /// Checks that every type has the methods of the interfaces it names.
    fn check_interfaces(&mut self) {
        for t in 0..self.program.types.len() {
            let interfaces = self.program.types[t].interfaces.clone();
            let methods = self.program.types[t].methods.clone();
            let self_type = self.owner(TypeId(t as u32)).self_type;
            for (interface, span) in interfaces {
                for wanted in self.program.interface(interface).methods.clone() {
                    let wanted = self.program.function(wanted);
                    let short = wanted.name.rsplit('.').next().unwrap_or("").to_string();
                    let params: Vec<(Mode, Ty)> = wanted.params.iter().map(|p| (p.mode, p.ty.substitute(std::slice::from_ref(&self_type)))).collect();
                    let result = wanted.result.substitute(std::slice::from_ref(&self_type));
                    let list: Vec<String> = params.iter().zip(&wanted.params).map(|((mode, ty), p)| {
                        if p.name == "self" { format!("{}self", mode_word(*mode)) } else { format!("{}{}: {}", mode_word(*mode), p.name, self.show(ty)) }
                    }).collect();
                    let arrow = if result == Ty::Unit { String::new() } else { format!(" -> {}", self.show(&result)) };
                    let from = wanted.from.map(|i| format!(" from {}", wanted.params[i].name)).unwrap_or_default();
                    let text = format!("fn {short}({}){arrow}{from}", list.join(", "));
                    let (interface_name, type_name) = (self.program.interface(interface).name.clone(), self.program.types[t].name.clone());
                    match methods.iter().find(|(n, _)| *n == short) {
                        None => {
                            let wrong = format!("`{type_name}` names `{interface_name}` but has no method `{short}`");
                            self.error(Diagnostic::new("interface", span, wrong, format!("add `{text} {{ ... }}` to `{type_name}`")));
                        }
                        Some((_, id)) => {
                            let f = self.program.function(*id);
                            let same = f.result == result && f.from == wanted.from && f.params.iter().map(|p| (p.mode, p.ty.clone())).eq(params.iter().cloned());
                            if !same {
                                let wrong = format!("`{short}` is not written as `{interface_name}` asks for");
                                self.error(Diagnostic::new("interface", f.span, wrong, format!("write its signature as `{text}`")));
                            }
                        }
                    }
                }
            }
        }
    }

    /// Reports types that contain themselves and would be endlessly large.
    fn check_sizes(&mut self) {
        fn contains(checker: &Checker, ty: &Ty, target: TypeId, seen: &mut Vec<TypeId>) -> bool {
            let Ty::Named(id, args) = ty else { return false };
            if *id == target {
                return true;
            }
            // A map keeps its content in lists.
            if checker.program.map_types(ty).is_some() {
                return false;
            }
            if args.iter().any(|a| contains(checker, a, target, seen)) {
                return true;
            }
            if seen.contains(id) {
                return false;
            }
            seen.push(*id);
            checker.parts(*id).iter().any(|(t, _)| contains(checker, t, target, seen))
        }
        for t in 0..self.program.types.len() {
            let id = TypeId(t as u32);
            let bad = self.parts(id).into_iter().find(|(ty, _)| contains(self, ty, id, &mut Vec::new()));
            if let Some((_, span)) = bad {
                let name = self.program.type_def(id).name.clone();
                let wrong = format!("`{name}` contains itself, so it would be endlessly large");
                let fix = format!("keep the values in a `Pool[{name}]` and link them with `Id[{name}]`, or use a `List[{name}]` for children");
                self.error(Diagnostic::new("recursive-type", span, wrong, fix));
                match &mut self.program.types[t].shape {
                    Shape::Struct(fields) => fields.clear(),
                    Shape::Enum(variants) => variants.iter_mut().for_each(|v| v.fields.clear()),
                }
            }
        }
    }

    fn parts(&self, id: TypeId) -> Vec<(Ty, Span)> {
        match &self.program.type_def(id).shape {
            Shape::Struct(fields) => fields.iter().map(|f| (f.ty.clone(), f.span)).collect(),
            Shape::Enum(variants) => variants.iter().flat_map(|v| v.fields.iter().map(|t| (t.clone(), v.span))).collect(),
        }
    }

    fn find_main(&mut self) {
        match self.modules[MAIN].names.get("main").copied() {
            Some((Definition::Function(id), _, span)) => {
                let f = self.program.function(id);
                if !f.params.is_empty() || f.result != Ty::Unit || !f.generics.is_empty() {
                    let wrong = "`main` has no parameters and no result";
                    let fix = "write it as `fn main()`; `env.args()` gives the command line, and `env.exit(code)` ends with an exit code";
                    self.error(Diagnostic::new("main", span, wrong, fix));
                }
                self.program.main = Some(id);
            }
            _ => {
                let file = self.sources.get(axiom_diagnostics::FileId(0));
                let end = Span::new(axiom_diagnostics::FileId(0), file.text.len(), file.text.len());
                let wrong = "the program has no `main` function to start with";
                self.unknown_name(Diagnostic::with_edit("main", end, wrong, end, "fn main() {\n}\n"));
            }
        }
    }
}

pub fn builtin_type(name: &str) -> Option<Ty> {
    Some(match name {
        "float" => Ty::F64,
        "f32" => Ty::F32,
        "bool" => Ty::Bool,
        "str" => Ty::Str,
        "Unit" => Ty::Unit,
        "Never" => Ty::Never,
        _ => Ty::Int(*IntType::ALL.iter().find(|i| i.name() == name)?),
    })
}

fn capitalised(name: &str) -> String {
    name.split('_').map(|part| part.chars().take(1).flat_map(char::to_uppercase).chain(part.chars().skip(1)).collect::<String>()).collect()
}

pub fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}
