//! A checked program: every name resolved, every type known, every move decided.

use crate::types::{FunctionId, InterfaceId, Ty, TypeId};
use axiom_ast::{BinaryOp, Mode};
use axiom_diagnostics::Span;

pub struct Program {
    pub modules: Vec<ModuleInfo>,
    pub types: Vec<TypeDef>,
    pub interfaces: Vec<InterfaceDef>,
    pub functions: Vec<FunctionDef>,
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

impl Program {
    pub fn type_def(&self, id: TypeId) -> &TypeDef {
        &self.types[id.0 as usize]
    }

    pub fn function(&self, id: FunctionId) -> &FunctionDef {
        &self.functions[id.0 as usize]
    }

    pub fn interface(&self, id: InterfaceId) -> &InterfaceDef {
        &self.interfaces[id.0 as usize]
    }

    /// The type `Option` of the prelude.
    pub fn option(&self) -> TypeId {
        TypeId(self.types.iter().position(|t| t.module == 0 && t.name == "Option").expect("the prelude has Option") as u32)
    }

    /// Whether values are copied instead of moved: numbers and what consists only of them.
    pub fn is_copy(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Str | Ty::List(_) | Ty::Pool(_) | Ty::Param(..) => false,
            Ty::Named(id, args) => match &self.type_def(*id).shape {
                Shape::Struct(fields) => fields.iter().all(|f| self.is_copy(&f.ty.substitute(args))),
                Shape::Enum(variants) => variants.iter().flat_map(|v| &v.fields).all(|t| self.is_copy(&t.substitute(args))),
            },
            _ => true,
        }
    }

    /// A type with its article, for messages: "an `int`".
    pub fn a(&self, ty: &Ty) -> String {
        let name = self.show(ty);
        let an = name.starts_with(['a', 'e', 'i', 'o', 'A', 'E', 'I', 'O']) || name == "f32";
        format!("{} `{name}`", if an { "an" } else { "a" })
    }

    /// A type as it is written in Axiom.
    pub fn show(&self, ty: &Ty) -> String {
        let list = |types: &[Ty]| types.iter().map(|t| self.show(t)).collect::<Vec<_>>().join(", ");
        match ty {
            Ty::Int(int) => int.name().to_string(),
            Ty::F64 => "float".to_string(),
            Ty::F32 => "f32".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Str => "str".to_string(),
            Ty::Unit => "Unit".to_string(),
            Ty::Never => "Never".to_string(),
            Ty::List(of) => format!("List[{}]", self.show(of)),
            Ty::Pool(of) => format!("Pool[{}]", self.show(of)),
            Ty::Id(of) => format!("Id[{}]", self.show(of)),
            Ty::Ptr(of) => format!("Ptr[{}]", self.show(of)),
            Ty::Named(id, args) if args.is_empty() => self.type_def(*id).name.clone(),
            Ty::Named(id, args) => format!("{}[{}]", self.type_def(*id).name, list(args)),
            Ty::Param(_, name) => name.to_string(),
            Ty::Function(f) => {
                let params: Vec<String> = f.params.iter().map(|(mode, ty)| format!("{}{}", mode_word(*mode), self.show(ty))).collect();
                let result = if f.result == Ty::Unit { String::new() } else { format!(" -> {}", self.show(&f.result)) };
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
