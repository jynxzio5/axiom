use crate::{Block, Match, Mode, Name, Param, Type};
use axiom_diagnostics::Span;

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(u64),
    Float(f64),
    Bool(bool),
    Text(Vec<TextPiece>),
    Name(String),
    /// `value.name`, also `module.name` and `Enum.Variant`.
    Member(Box<Expr>, Name),
    /// `xs[0]`, also type arguments as in `List[int]()`.
    Index(Box<Expr>, Vec<Expr>),
    /// `0..10`
    Range(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Arg>),
    /// `value?`
    Try(Box<Expr>),
    Unsafe(Box<Expr>),
    List(Vec<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Match(Box<Match>),
    Closure(Box<Closure>),
    /// A function type used as a type argument.
    Type(Type),
}

/// `fn(x: int) -> bool { return x > limit }`
#[derive(Clone, Debug)]
pub struct Closure {
    /// `own fn(...)`: takes over the variables it uses instead of looking at them.
    pub own: Option<Span>,
    /// Types that were left out are missing; the checker reports them with the type that is needed.
    pub params: Vec<Param>,
    pub result: Option<Type>,
    pub body: Block,
    /// From `fn` to the end of the signature.
    pub head: Span,
}

#[derive(Clone, Debug)]
pub enum TextPiece {
    Text(String),
    Value(Expr),
}

/// `value`, `mut value` or `name: value`.
#[derive(Clone, Debug)]
pub struct Arg {
    pub mode: Mode,
    pub name: Option<Name>,
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Negate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
}

impl BinaryOp {
    pub fn sign(self) -> &'static str {
        match self {
            BinaryOp::Or => "or",
            BinaryOp::And => "and",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::BitAnd => "&",
            BinaryOp::BitOr => "|",
            BinaryOp::BitXor => "^",
            BinaryOp::ShiftLeft => "<<",
            BinaryOp::ShiftRight => ">>",
        }
    }

    pub fn is_comparison(self) -> bool {
        use BinaryOp::*;
        matches!(self, Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual)
    }

    pub fn is_bitwise(self) -> bool {
        use BinaryOp::*;
        matches!(self, BitAnd | BitOr | BitXor | ShiftLeft | ShiftRight)
    }
}
