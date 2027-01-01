use crate::names::{Meaning, Names};
use crate::program::*;
use crate::types::{FunctionId, InterfaceId, Ty, TypeId};
use axiom_ast as ast;
use axiom_diagnostics::{Diagnostic, FileId, SourceMap, Span};
use std::collections::HashMap;

/// What a name outside functions stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Definition {
    Type(TypeId),
    Interface(InterfaceId),
    Function(FunctionId),
    Constant(usize),
}

#[derive(Default)]
pub struct Module {
    /// `net.http`; empty for the program's own file.
    pub name: String,
    pub library: bool,
    pub file: FileId,
    pub tree: ast::File,
    pub names: HashMap<String, (Definition, bool, Span)>,
    /// Modules by the name they have here.
    pub uses: HashMap<String, (usize, Span)>,
}

/// The methods of a type the compiler knows, as declared in the prelude.
#[derive(Default, Clone)]
pub struct BuiltinType {
    pub interfaces: Vec<InterfaceId>,
    pub methods: Vec<(String, FunctionId)>,
}

pub struct Constant {
    pub module: usize,
    pub name: String,
    pub tree: ast::Expr,
    pub value: Option<Value>,
    pub running: bool,
}

pub struct Checker<'a> {
    pub sources: &'a mut SourceMap,
    pub errors: Vec<Diagnostic>,
    /// Something was given up on before there was any message. Reported if none follows.
    pub unexplained: Option<Span>,
    pub syntax_errors: Vec<Span>,
    pub program: Program,
    /// The prelude is module 0, the program's own file module 1.
    pub modules: Vec<Module>,
    pub builtins: HashMap<String, BuiltinType>,
    pub constants: Vec<Constant>,
    /// Function bodies that still have to be checked.
    pub bodies: Vec<(FunctionId, ast::Block)>,
    /// Whether the contents of all types are known.
    pub declared: bool,
    /// Type arguments that have to support `Hash`, which depends on the contents of types.
    pub keys: Vec<(Ty, GenericDef, Vec<GenericDef>, Span)>,
    /// What every name stands for, when an editor asks for it.
    pub names: Option<Names>,
}

/// Two list methods ask something of the items, which `builtin List[T]` has no way to say.
pub fn needed_of_items(method: &str) -> Option<&'static str> {
    match method {
        "List.sort" => Some("Order"),
        "List.join" | "Map.show" => Some("Show"),
        _ => None,
    }
}

pub const PRELUDE: usize = 0;
pub const MAIN: usize = 1;

impl<'a> Checker<'a> {
    pub fn new(sources: &'a mut SourceMap) -> Checker<'a> {
        Checker {
            sources,
            errors: Vec::new(),
            unexplained: None,
            syntax_errors: Vec::new(),
            program: Program { modules: Vec::new(), types: Vec::new(), interfaces: Vec::new(), functions: Vec::new(), closures: Vec::new(), main: None },
            modules: Vec::new(),
            builtins: HashMap::new(),
            constants: Vec::new(),
            bodies: Vec::new(),
            declared: false,
            keys: Vec::new(),
            names: None,
        }
    }

    pub fn error(&mut self, error: Diagnostic) {
        self.errors.push(error);
    }

    pub fn show(&self, ty: &Ty) -> String {
        self.program.show(ty)
    }

    /// The name of the library's module that has this type, when `module` doesn't use it: `net` for an error of `std.http`.
    pub fn unused_module(&self, module: usize, ty: &Ty) -> Option<&str> {
        let Ty::Named(id, _) = ty else { return None };
        let from = self.program.type_def(*id).module;
        let other = &self.modules[from];
        if !other.library || from == module || from == PRELUDE || self.modules[module].uses.values().any(|m| m.0 == from) {
            return None;
        }
        other.name.strip_prefix("std.").filter(|name| crate::library::is_public(name))
    }

    /// A type as it has to be written in this module: `ui.Window[Message]`.
    pub fn written(&self, module: usize, ty: &Ty) -> String {
        self.program.show_named(ty, &|id| {
            let (def, ty) = (self.program.type_def(id), Ty::Named(id, [].into()));
            let used = self.modules[module].uses.iter().filter(|(_, m)| m.0 == def.module && def.module != module).min_by_key(|(_, m)| m.1.start).map(|(n, _)| n.as_str());
            match used.or(self.unused_module(module, &ty)) {
                Some(name) => format!("{name}.{}", def.name),
                None => def.name.clone(),
            }
        })
    }

    pub fn a(&self, ty: &Ty) -> String {
        self.program.a(ty)
    }

    /// A name of the prelude, such as `Option`.
    pub fn prelude_type(&self, name: &str) -> TypeId {
        match self.modules[PRELUDE].names.get(name) {
            Some((Definition::Type(id), ..)) => *id,
            _ => panic!("the prelude has no type {name}"),
        }
    }

    pub fn prelude_interface(&self, name: &str) -> InterfaceId {
        match self.modules[PRELUDE].names.get(name) {
            Some((Definition::Interface(id), ..)) => *id,
            _ => panic!("the prelude has no interface {name}"),
        }
    }

    /// The type arguments when `ty` is `Option` or `Result`.
    pub fn arguments_of(&self, ty: &Ty, name: &str) -> Option<Vec<Ty>> {
        match ty {
            Ty::Named(id, args) if *id == self.prelude_type(name) => Some(args.to_vec()),
            _ => None,
        }
    }

    /// Looks up a name in a module, then in the prelude.
    pub fn lookup(&self, module: usize, name: &str) -> Option<Definition> {
        if let Some((definition, ..)) = self.modules[module].names.get(name) {
            return Some(*definition);
        }
        match self.modules[PRELUDE].names.get(name) {
            Some((definition, true, _)) => Some(*definition),
            _ => None,
        }
    }

    /// Looks up `module.name` and reports it when it is missing or private.
    pub fn lookup_in(&mut self, from: usize, target: usize, name: &ast::Name) -> Option<Definition> {
        if self.at_cursor(&name.text) {
            self.fit_module(from, target);
        }
        let module = &self.modules[target];
        match module.names.get(&name.text).copied() {
            // The modules of the standard library may use each other's private parts.
            Some((definition, public, _)) if public || module.library && self.modules[from].library => {
                self.note(name.span, Meaning::of(definition));
                Some(definition)
            }
            // What the library keeps to itself is nobody's business.
            Some((_, false, declared)) if !module.library => {
                let place = module.name.clone();
                let wrong = format!("`{}` is private to the module `{place}`", name.text);
                let fix = format!("write `pub` before its declaration in {}", self.sources.get(declared.file).path);
                self.error(Diagnostic::new("private", name.span, wrong, fix));
                None
            }
            _ => {
                let public = module.names.iter().filter(|(_, d)| d.1).map(|(n, _)| n.as_str());
                let found = crate::suggestions::closest(&name.text, public).map(str::to_string);
                let wrong = format!("the module `{}` has no `{}`", module.name, name.text);
                let mut all: Vec<&str> = module.names.iter().filter(|(_, d)| d.1).map(|(n, _)| n.as_str()).collect();
                all.sort();
                // The variant of an enum that was written without the enum.
                let variant = module.names.iter().find_map(|(owner, (definition, public, _))| match definition {
                    Definition::Type(id) if *public && matches!(&self.program.type_def(*id).shape, Shape::Enum(variants) if variants.iter().any(|v| v.name == name.text)) => Some(format!("{owner}.{}", name.text)),
                    _ => None,
                });
                let error = match found.or(variant) {
                    _ if let Some(fix) = crate::hints::advice(&module.name, &name.text, "").filter(|_| module.library) => Diagnostic::new("unknown-name", name.span, wrong, fix),
                    Some(found) => Diagnostic::with_edit("unknown-name", name.span, wrong, name.span, found),
                    None => Diagnostic::new("unknown-name", name.span, wrong, format!("use one of its public names: {}", all.join(", "))),
                };
                self.error(error);
                None
            }
        }
    }

    /// Whether a type supports an interface. `generics` are the parameters in scope.
    pub fn satisfies(&self, ty: &Ty, interface: InterfaceId, generics: &[GenericDef]) -> bool {
        let builtin = |name: &str| self.builtins.get(name).is_some_and(|b| b.interfaces.contains(&interface));
        match ty {
            Ty::Error | Ty::Never => true,
            Ty::Param(i, _) => generics.get(*i as usize).is_some_and(|g| g.bounds.contains(&interface)),
            _ if interface == self.prelude_interface("Hash") => self.hashable(ty, generics, &mut Vec::new()),
            _ if self.program.map_types(ty).is_some_and(|(key, value)| !self.satisfies(key, interface, generics) || !self.satisfies(value, interface, generics)) => false,
            Ty::Named(id, _) => self.program.type_def(*id).interfaces.iter().any(|(i, _)| *i == interface),
            Ty::List(of) => builtin("List") && self.satisfies(of, interface, generics),
            _ => Checker::builtin_name(ty).is_some_and(builtin),
        }
    }

    /// Whether a type can be the key of a `Map`: everything made of whole numbers, `bool` and texts.
    fn hashable(&self, ty: &Ty, generics: &[GenericDef], inside: &mut Vec<TypeId>) -> bool {
        match ty {
            Ty::Int(_) | Ty::Bool | Ty::Str | Ty::Unit | Ty::Id(_) | Ty::Error | Ty::Never => true,
            Ty::List(of) => self.hashable(of, generics, inside),
            Ty::Param(i, _) => generics.get(*i as usize).is_some_and(|g| g.bounds.contains(&self.prelude_interface("Hash"))),
            Ty::Named(id, args) => {
                if self.program.map_types(ty).is_some() {
                    return false;
                }
                if inside.contains(id) {
                    return true;
                }
                inside.push(*id);
                let parts: Vec<Ty> = match &self.program.type_def(*id).shape {
                    Shape::Struct(fields) => fields.iter().map(|f| f.ty.substitute(args)).collect(),
                    Shape::Enum(variants) => variants.iter().flat_map(|v| &v.fields).map(|t| t.substitute(args)).collect(),
                };
                parts.iter().all(|t| self.hashable(t, generics, inside))
            }
            _ => false,
        }
    }

    /// Whether `==` means something for a type: functions have no content to compare, and what threads
    /// share can change at any time.
    pub fn comparable(&self, ty: &Ty, inside: &mut Vec<TypeId>) -> bool {
        match ty {
            Ty::Function(f) => f.external,
            Ty::Cell(_) => false,
            Ty::List(of) | Ty::Pool(of) => self.comparable(of, inside),
            Ty::Named(id, args) => {
                if !args.iter().all(|a| self.comparable(a, inside)) {
                    return false;
                }
                if inside.contains(id) {
                    return true;
                }
                inside.push(*id);
                match &self.program.type_def(*id).shape {
                    Shape::Struct(fields) => fields.iter().all(|f| self.comparable(&f.ty, inside)),
                    Shape::Enum(variants) => variants.iter().flat_map(|v| &v.fields).all(|t| self.comparable(t, inside)),
                }
            }
            _ => true,
        }
    }

    /// What is wrong with comparing values of a type that isn't comparable, and what to do instead.
    pub fn why_not_comparable(&self, ty: &Ty, with: &str) -> (String, String) {
        match ty {
            Ty::Function(_) => (format!("functions have no content that {with} could compare"), "compare a name or number that you keep next to the function".to_string()),
            Ty::Named(id, _) if self.program.is_library_type(*id, "std.thread", "Shared") => {
                (format!("other threads can change {} at any time, so {with} can't compare it", self.a(ty)), "compare copies of the values with `.get()`".to_string())
            }
            _ => (format!("{} holds something that {with} can't compare, such as a function", self.a(ty)), "compare a part of it, such as a name or a number".to_string()),
        }
    }

    /// The name under which a built-in type's methods are declared.
    pub fn builtin_name(ty: &Ty) -> Option<&'static str> {
        Some(match ty {
            Ty::Int(int) => int.name(),
            Ty::F64 => "float",
            Ty::F32 => "f32",
            Ty::Bool => "bool",
            Ty::Str => "str",
            Ty::List(_) => "List",
            Ty::Pool(_) => "Pool",
            Ty::Cell(_) => "Cell",
            Ty::Ptr(_) => "Ptr",
            _ => return None,
        })
    }

    /// The methods of a type, with the type arguments they get from it.
    pub fn methods_of(&self, ty: &Ty, generics: &[GenericDef]) -> (Vec<(String, FunctionId)>, Vec<Ty>) {
        match ty {
            Ty::Named(id, args) => (self.program.type_def(*id).methods.clone(), args.to_vec()),
            Ty::Param(i, _) => {
                let bounds = generics.get(*i as usize).map(|g| g.bounds.clone()).unwrap_or_default();
                let methods = bounds.iter().flat_map(|b| &self.program.interface(*b).methods);
                (methods.map(|&f| (self.program.function(f).name.rsplit('.').next().unwrap_or("").to_string(), f)).collect(), vec![ty.clone()])
            }
            _ => {
                let methods = Checker::builtin_name(ty).and_then(|n| self.builtins.get(n)).map(|b| b.methods.clone()).unwrap_or_default();
                let args = match ty {
                    Ty::List(of) | Ty::Pool(of) | Ty::Cell(of) | Ty::Ptr(of) => vec![(**of).clone()],
                    _ => Vec::new(),
                };
                (methods, args)
            }
        }
    }
}
