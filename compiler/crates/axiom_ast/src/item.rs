use crate::{Block, Expr, Mode, Name, Type};
use axiom_diagnostics::Span;

#[derive(Clone, Debug, Default)]
pub struct File {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub public: bool,
    pub kind: ItemKind,
    /// All of it, from the first word to the last `}`.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ItemKind {
    Use(Use),
    Const(Const),
    Struct(Struct),
    Enum(Enum),
    Interface(Interface),
    Function(Function),
    /// `extern "library" { ... }`
    Extern(ExternBlock),
    /// `builtin str { ... }`: the methods of a type the compiler knows. Only in the standard library.
    Builtin(Builtin),
}

/// `use net.http as web`
#[derive(Clone, Debug)]
pub struct Use {
    pub path: Vec<Name>,
    pub alias: Option<Name>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Const {
    pub name: Name,
    pub value: Expr,
}

/// `T: Show`
#[derive(Clone, Debug)]
pub struct Generic {
    pub name: Name,
    pub bounds: Vec<Type>,
}

#[derive(Clone, Debug)]
pub struct Struct {
    pub name: Name,
    /// An `extern struct` has C's memory layout.
    pub external: bool,
    pub generics: Vec<Generic>,
    pub interfaces: Vec<Type>,
    pub fields: Vec<Field>,
    pub methods: Vec<Method>,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub public: bool,
    pub name: Name,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub struct Method {
    pub public: bool,
    pub function: Function,
}

#[derive(Clone, Debug)]
pub struct Enum {
    pub name: Name,
    pub generics: Vec<Generic>,
    pub interfaces: Vec<Type>,
    pub variants: Vec<Variant>,
    pub methods: Vec<Method>,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub name: Name,
    pub fields: Vec<Type>,
}

#[derive(Clone, Debug)]
pub struct Interface {
    pub name: Name,
    pub methods: Vec<Function>,
}

#[derive(Clone, Debug)]
pub struct Builtin {
    pub name: Name,
    pub generics: Vec<Generic>,
    pub interfaces: Vec<Type>,
    pub methods: Vec<Method>,
}

#[derive(Clone, Debug)]
pub struct ExternBlock {
    pub library: String,
    pub functions: Vec<Method>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: Name,
    pub generics: Vec<Generic>,
    pub params: Vec<Param>,
    pub result: Option<Type>,
    /// `from xs`: the result is a borrow of this parameter.
    pub from: Option<Name>,
    /// Missing in interfaces, `extern` blocks and `builtin` functions.
    pub body: Option<Block>,
    /// `extern fn` with a body: callable from C.
    pub external: bool,
    /// From `fn` to the end of the signature.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub mode: Mode,
    pub name: Name,
    /// Missing for `self`.
    pub ty: Option<Type>,
}
