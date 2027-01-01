use crate::{BinaryOp, Expr, Name};
use axiom_diagnostics::Span;

#[derive(Clone, Debug)]
pub struct Block {
    pub statements: Vec<Stmt>,
    /// From `{` to `}`.
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    /// `let name = value`, or `var` when mutable.
    Let { mutable: bool, name: Name, value: Expr },
    /// `target = value`, or `target += value` with an operator.
    Assign { target: Expr, op: Option<BinaryOp>, value: Expr },
    Return(Option<Expr>),
    If(If),
    While { condition: Expr, body: Block },
    /// With `own`, the loop takes the items instead of borrowing them.
    For { name: Name, own: Option<Span>, items: Expr, body: Block },
    Match(Match),
    Break,
    Continue,
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct If {
    pub condition: Expr,
    pub then: Block,
    pub otherwise: Option<Else>,
}

#[derive(Clone, Debug)]
pub enum Else {
    If(Box<Stmt>),
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct Match {
    /// `match own x`: the cases take the parts of `x` instead of borrowing them.
    pub own: Option<Span>,
    pub subject: Expr,
    pub arms: Vec<Arm>,
    /// The word `match` and the subject.
    pub head: Span,
    /// The closing `}`.
    pub end: Span,
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pattern: Pattern,
    pub body: ArmBody,
}

#[derive(Clone, Debug)]
pub enum ArmBody {
    Value(Expr),
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatternKind {
    /// `_`
    Any,
    /// A new name for the value.
    Bind(String),
    Int { value: u64, negative: bool },
    Bool(bool),
    Text(String),
    /// `none`, `some(x)`, `AgeError.OutOfRange(n)`
    Variant { path: Vec<Name>, args: Vec<Pattern> },
}
