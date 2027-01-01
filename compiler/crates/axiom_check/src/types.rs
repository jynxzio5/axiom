//! The types of a checked program.

use axiom_ast::Mode;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum IntType {
    I8,
    I16,
    I32,
    /// `int`
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntType {
    pub const ALL: [IntType; 8] = [IntType::I8, IntType::I16, IntType::I32, IntType::I64, IntType::U8, IntType::U16, IntType::U32, IntType::U64];

    pub fn name(self) -> &'static str {
        match self {
            IntType::I8 => "i8",
            IntType::I16 => "i16",
            IntType::I32 => "i32",
            IntType::I64 => "int",
            IntType::U8 => "u8",
            IntType::U16 => "u16",
            IntType::U32 => "u32",
            IntType::U64 => "u64",
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            IntType::I8 | IntType::U8 => 8,
            IntType::I16 | IntType::U16 => 16,
            IntType::I32 | IntType::U32 => 32,
            IntType::I64 | IntType::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntType::I8 | IntType::I16 | IntType::I32 | IntType::I64)
    }

    pub fn lowest(self) -> i128 {
        if self.signed() { -(1i128 << (self.bits() - 1)) } else { 0 }
    }

    pub fn highest(self) -> i128 {
        if self.signed() { (1i128 << (self.bits() - 1)) - 1 } else { (1i128 << self.bits()) - 1 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct TypeId(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FunctionId(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct InterfaceId(pub u32);

#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Ty {
    Int(IntType),
    /// `float`
    F64,
    F32,
    Bool,
    Str,
    /// What a function without a result returns.
    Unit,
    /// The result of something that never comes back, such as `panic`.
    Never,
    List(Rc<Ty>),
    Pool(Rc<Ty>),
    /// Memory several values refer to, with a lock. Only the standard library uses it.
    Cell(Rc<Ty>),
    Id(Rc<Ty>),
    Ptr(Rc<Ty>),
    /// A struct or enum with its type arguments.
    Named(TypeId, Rc<[Ty]>),
    /// A type parameter by its position; methods count the parameters of their type first.
    Param(u32, Rc<str>),
    Function(Rc<FunctionType>),
    /// Stands for anything after an error, so one mistake is reported once.
    Error,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FunctionType {
    /// With C's calling rules.
    pub external: bool,
    pub params: Vec<(Mode, Ty)>,
    pub result: Ty,
}

impl Ty {
    pub const INT: Ty = Ty::Int(IntType::I64);

    pub fn is_int(&self) -> bool {
        matches!(self, Ty::Int(_))
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Ty::F64 | Ty::F32)
    }

    pub fn is_number(&self) -> bool {
        self.is_int() || self.is_float()
    }

    /// Replaces type parameters by `args`.
    pub fn substitute(&self, args: &[Ty]) -> Ty {
        self.map_params(&mut |i, _| args.get(i as usize).cloned()).unwrap_or(Ty::Error)
    }

    /// Replaces type parameters by what `with` returns; `None` as soon as `with` returns `None`.
    pub fn map_params(&self, with: &mut impl FnMut(u32, &Rc<str>) -> Option<Ty>) -> Option<Ty> {
        Some(match self {
            Ty::Param(i, name) => with(*i, name)?,
            Ty::List(of) => Ty::List(Rc::new(of.map_params(with)?)),
            Ty::Pool(of) => Ty::Pool(Rc::new(of.map_params(with)?)),
            Ty::Cell(of) => Ty::Cell(Rc::new(of.map_params(with)?)),
            Ty::Id(of) => Ty::Id(Rc::new(of.map_params(with)?)),
            Ty::Ptr(of) => Ty::Ptr(Rc::new(of.map_params(with)?)),
            Ty::Named(id, args) if !args.is_empty() => {
                let args: Option<Vec<Ty>> = args.iter().map(|a| a.map_params(with)).collect();
                Ty::Named(*id, args?.into())
            }
            Ty::Function(f) => {
                let params: Option<Vec<(Mode, Ty)>> = f.params.iter().map(|(m, t)| Some((*m, t.map_params(with)?))).collect();
                Ty::Function(Rc::new(FunctionType { external: f.external, params: params?, result: f.result.map_params(with)? }))
            }
            other => other.clone(),
        })
    }

    pub fn has_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::List(of) | Ty::Pool(of) | Ty::Cell(of) | Ty::Id(of) | Ty::Ptr(of) => of.has_error(),
            Ty::Named(_, args) => args.iter().any(Ty::has_error),
            Ty::Function(f) => f.result.has_error() || f.params.iter().any(|(_, t)| t.has_error()),
            _ => false,
        }
    }
}
