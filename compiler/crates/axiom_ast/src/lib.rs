//! The syntax tree: what the source text says, before any names or types are looked up.

mod expr;
mod item;
mod stmt;

pub use expr::*;
pub use item::*;
pub use stmt::*;

use axiom_diagnostics::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

/// How a parameter is passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mode {
    /// `x: T`: only read.
    Read,
    /// `mut x: T`: changed in place.
    Mut,
    /// `own x: T`: taken over.
    Own,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeKind {
    /// `int`, `List[str]`, `fs.Error`.
    Named { path: Vec<Name>, args: Vec<Type> },
    /// `fn(own A) -> B`, or `extern fn(A) -> B` for functions with C's calling rules.
    Function { external: bool, params: Vec<(Mode, Type)>, result: Option<Box<Type>> },
}
