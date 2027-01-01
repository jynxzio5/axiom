//! A checked program: every name resolved, every type known, every move decided.

use crate::types::{FunctionId, InterfaceId, Ty, TypeId};
use axiom_ast::{BinaryOp, Mode};
use axiom_diagnostics::Span;

pub struct Program {
    pub modules: Vec<ModuleInfo>,
    pub types: Vec<TypeDef>,
    pub interfaces: Vec<InterfaceDef>,
    pub functions: Vec<FunctionDef>,
    pub closures: Vec<ClosureDef>,
    pub main: Option<FunctionId>,
}

pub struct ModuleInfo {
    /// `net.http`; empty for the program's main file.
    pub name: String,
    /// Part of the standard library.
    pub library: bool,
}

#[derive(Clone, Debug)]
pub struct GenericDef {
    pub name: String,
    pub span: Span,
    pub bounds: Vec<InterfaceId>,
}

pub struct TypeDef {
    pub name: String,
    pub module: usize,
    pub public: bool,
    pub span: Span,
    /// C's memory layout.
    pub external: bool,
    pub generics: Vec<GenericDef>,
    pub interfaces: Vec<(InterfaceId, Span)>,
    pub shape: Shape,
    pub methods: Vec<(String, FunctionId)>,
}

pub enum Shape {
    Struct(Vec<FieldDef>),
    Enum(Vec<VariantDef>),
}

pub struct FieldDef {
    pub name: String,
    pub public: bool,
    pub ty: Ty,
    pub span: Span,
}

pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Ty>,
    pub span: Span,
}

pub struct InterfaceDef {
    pub name: String,
    pub module: usize,
    pub public: bool,
    pub span: Span,
    pub methods: Vec<FunctionId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FunctionKind {
    /// Written in Axiom.
    Axiom,
    /// Written in Axiom and callable from C.
    Callback,
    /// Done by the compiler or the runtime.
    Builtin,
    /// A C function from this library.
    C { library: String },
    /// A method of an interface; calls go to the method of the actual type.
    Interface(InterfaceId),
}

pub struct FunctionDef {
    /// `name` or `Type.name`.
    pub name: String,
    pub module: usize,
    pub public: bool,
    pub span: Span,
    pub kind: FunctionKind,
    /// The type's parameters first, then the function's own.
    pub generics: Vec<GenericDef>,
    /// How many of the generics belong to the type.
    pub type_generics: usize,
    pub params: Vec<ParamDef>,
    pub result: Ty,
    /// The parameter that the result borrows from.
    pub from: Option<usize>,
    pub body: Option<Body>,
}

/// The function behind a closure. Its type parameters are those of the function around it.
pub struct ClosureDef {
    pub params: Vec<ParamDef>,
    pub result: Ty,
    /// The locals of its body that hold what it uses from outside.
    pub captures: Vec<LocalId>,
    pub body: Body,
    /// Its signature.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ParamDef {
    pub name: String,
    pub mode: Mode,
    pub ty: Ty,
    pub span: Span,
}

/// The parameters are the first locals.
#[derive(Clone, Debug, Default)]
pub struct Body {
    /// Nothing is wrong with its names and types.
    pub sound: bool,
    pub locals: Vec<Local>,
    pub block: Vec<Statement>,
}

pub type LocalId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    /// Freed at the end of its block unless it was moved.
    Owned,
    /// Looks at a value that belongs to something else.
    Borrowed,
    /// A `mut` parameter: a place that belongs to the caller.
    Changed,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    pub kind: LocalKind,
    /// Declared with `var`.
    pub mutable: bool,
    /// Something takes the value over in at least one place.
    pub moved: bool,
    pub span: Span,
    /// `let` or `var` in front of the name, when there is one.
    pub word: Option<Span>,
}

#[derive(Clone, Debug)]
pub enum Statement {
    Let(LocalId, Value),
    Assign { target: Value, op: Option<BinaryOp>, value: Value },
    Return(Option<Value>, Span),
    If { condition: Value, then: Vec<Statement>, otherwise: Vec<Statement> },
    While { condition: Value, body: Vec<Statement> },
    ForRange { local: LocalId, start: Value, end: Value, body: Vec<Statement> },
    /// Over a list. With `own`, every item is taken out of it.
    ForList { local: LocalId, items: Value, own: bool, body: Vec<Statement> },
    Break(Span),
    Continue(Span),
    Value(Value),
}

/// An expression with its type.
#[derive(Clone, Debug)]
pub struct Value {
    pub kind: ValueKind,
    pub ty: Ty,
    pub span: Span,
    /// Whoever receives the value has to free it. Otherwise it is only borrowed, or a plain copy.
    pub owned: bool,
}

#[derive(Clone, Debug)]
pub enum ValueKind {
    Int(i128),
    Float(f64),
    Bool(bool),
    Text(String),
    Unit,
    Local(LocalId),
    /// Takes the value out of a variable.
    Move(LocalId),
    Field(Box<Value>, usize),
    Index(Box<Value>, Box<Value>),
    Slice(Box<Value>, Box<Value>, Box<Value>),
    /// A text with values in it.
    Join(Vec<Value>),
    /// Fields as `(position, value)` in the order they are written.
    Struct(Vec<(usize, Value)>),
    Variant(usize, Vec<Value>),
    /// The items of a new list. Also `List[T]()` and `Pool[T]()`, without items.
    List(Vec<Value>),
    Call(Callee, Vec<Argument>),
    /// A function used as a value.
    Function(FunctionId, Vec<Ty>),
    /// An enum variant used as a function: the enum's type and the variant.
    Constructor(Ty, usize),
    /// The number of a closure, and the variables it uses: moved if the value is owned, otherwise only looked at.
    Closure(usize, Vec<Value>),
    Clone(Box<Value>),
    Not(Box<Value>),
    Negate(Box<Value>),
    Binary(BinaryOp, Box<Value>, Box<Value>),
    /// A number as another number type.
    Convert(Box<Value>),
    Try(Box<Value>),
    Match(Box<MatchValue>),
    Error,
}

#[derive(Clone, Debug)]
pub enum Callee {
    Function(FunctionId, Vec<Ty>),
    /// A function in a variable.
    Value(Box<Value>),
}

#[derive(Clone, Debug)]
pub struct Argument {
    pub mode: Mode,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub struct MatchValue {
    pub subject: Value,
    /// The cases take the parts of the subject.
    pub own: bool,
    pub arms: Vec<MatchArm>,
}

#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Vec<Statement>,
    /// The value of the case, unless its body never reaches the end.
    pub value: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Any,
    Bind(LocalId),
    Int(i128),
    Bool(bool),
    Text(String),
    Variant(usize, Vec<Pattern>),
}

/// "an `int`", "a `str`".
pub fn with_article(name: &str) -> String {
    let an = name.starts_with(['a', 'e', 'i', 'o', 'A', 'E', 'I', 'O']) || name == "f32" || name.starts_with("http");
    format!("{} `{name}`", if an { "an" } else { "a" })
}

impl Program {
    /// Whether the program has windows of its own, and so no console.
    pub fn is_windowed(&self) -> bool {
        self.modules.iter().any(|m| m.library && m.name == "std.ui")
    }

    pub fn type_def(&self, id: TypeId) -> &TypeDef {
        &self.types[id.0 as usize]
    }

    pub fn function(&self, id: FunctionId) -> &FunctionDef {
        &self.functions[id.0 as usize]
    }

    pub fn interface(&self, id: InterfaceId) -> &InterfaceDef {
        &self.interfaces[id.0 as usize]
    }

    fn prelude_type(&self, name: &str) -> TypeId {
        TypeId(self.types.iter().position(|t| t.module == 0 && t.name == name).expect("the prelude has this type") as u32)
    }

    /// The type `Option` of the prelude.
    pub fn option(&self) -> TypeId {
        self.prelude_type("Option")
    }

    /// The type `Map` of the prelude.
    pub fn map(&self) -> TypeId {
        self.prelude_type("Map")
    }

    /// Whether `ty` is a `Map`; returns the types of its keys and values.
    pub fn map_types<'t>(&self, ty: &'t Ty) -> Option<(&'t Ty, &'t Ty)> {
        match ty {
            Ty::Named(id, args) if self.type_def(*id).module == 0 && self.type_def(*id).name == "Map" => Some((&args[0], &args[1])),
            _ => None,
        }
    }

    /// Whether `ty` is a `Channel` of `std.thread`; returns the type of its messages.
    pub fn channel_type<'t>(&self, ty: &'t Ty) -> Option<&'t Ty> {
        match ty {
            Ty::Named(id, args) if self.is_library_type(*id, "std.thread", "Channel") => Some(&args[0]),
            _ => None,
        }
    }

    pub fn is_library_type(&self, id: TypeId, module: &str, name: &str) -> bool {
        let def = self.type_def(id);
        def.name == name && self.modules.get(def.module).is_some_and(|m| m.library && m.name == module)
    }

    /// Whether values are copied instead of moved: numbers and what consists only of them.
    pub fn is_copy(&self, ty: &Ty) -> bool {
        match ty {
            // Two copies would both free what the numbers in it stand for.
            Ty::Named(id, _) if self.has_free(*id) => false,
            Ty::Str | Ty::List(_) | Ty::Pool(_) | Ty::Cell(_) | Ty::Param(..) => false,
            // A closure may own what it uses. C's functions are just addresses.
            Ty::Function(f) => f.external,
            Ty::Named(id, args) => match &self.type_def(*id).shape {
                Shape::Struct(fields) => fields.iter().all(|f| self.is_copy(&f.ty.substitute(args))),
                Shape::Enum(variants) => variants.iter().flat_map(|v| &v.fields).all(|t| self.is_copy(&t.substitute(args))),
            },
            _ => true,
        }
    }

    /// Whether a type of the standard library has a method `free`, which runs before its fields are freed.
    pub fn has_free(&self, id: TypeId) -> bool {
        let def = self.type_def(id);
        self.modules[def.module].library && def.methods.iter().any(|(name, _)| name == "free")
    }

    /// A type with its article, for messages: "an `int`".
    pub fn a(&self, ty: &Ty) -> String {
        with_article(&self.show(ty))
    }

    /// A type as it is written in Axiom.
    pub fn show(&self, ty: &Ty) -> String {
        self.show_named(ty, &|id| self.type_def(id).name.clone())
    }

    /// The same with other names for structs and enums, such as with the module in front.
    pub fn show_named(&self, ty: &Ty, name: &dyn Fn(TypeId) -> String) -> String {
        let show = |ty: &Ty| self.show_named(ty, name);
        let list = |types: &[Ty]| types.iter().map(show).collect::<Vec<_>>().join(", ");
        match ty {
            Ty::Int(int) => int.name().to_string(),
            Ty::F64 => "float".to_string(),
            Ty::F32 => "f32".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Str => "str".to_string(),
            Ty::Unit => "Unit".to_string(),
            Ty::Never => "Never".to_string(),
            Ty::List(of) => format!("List[{}]", show(of)),
            Ty::Pool(of) => format!("Pool[{}]", show(of)),
            Ty::Cell(of) => format!("Cell[{}]", show(of)),
            Ty::Id(of) => format!("Id[{}]", show(of)),
            Ty::Ptr(of) => format!("Ptr[{}]", show(of)),
            Ty::Named(id, args) if args.is_empty() => name(*id),
            Ty::Named(id, args) => format!("{}[{}]", name(*id), list(args)),
            Ty::Param(_, param) => param.to_string(),
            Ty::Function(f) => {
                let params: Vec<String> = f.params.iter().map(|(mode, ty)| format!("{}{}", mode_word(*mode), show(ty))).collect();
                let result = if f.result == Ty::Unit { String::new() } else { format!(" -> {}", show(&f.result)) };
                format!("{}fn({}){result}", if f.external { "extern " } else { "" }, params.join(", "))
            }
            Ty::Error => "?".to_string(),
        }
    }
}

pub fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Read => "",
        Mode::Mut => "mut ",
        Mode::Own => "own ",
    }
}
