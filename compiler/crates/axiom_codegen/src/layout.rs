//! How values look in memory. `runtime/src/values.rs` and `pools.rs` rely on the same layout.
//!
//! | Type | Memory |
//! |---|---|
//! | numbers, `bool` | as in C |
//! | `str`, `List[T]` | address, length, capacity; capacity 0 means the memory belongs to something else |
//! | `Pool[T]` | address of the slots, slots used, capacity, values, first free slot |
//! | `Cell[T]` | address of memory it shares with its copies (see `threads.rs`) |
//! | `Id[T]` | 64 bits: generation and slot number |
//! | struct | its fields in order, aligned as in C |
//! | enum | a 32-bit number for the variant, then the variant's values |
//! | `fn` | address of the code, address of what a closure brings along (see `closures.rs`) |
//! | `extern fn` | address of the code |
//! | `Option` of a pointer or `extern fn` | just the pointer; null is `none` |

use axiom_check::program::{Program, Shape};
use axiom_check::types::{Ty, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub size: u64,
    pub align: u64,
}

pub struct Layouts<'p> {
    program: &'p Program,
    option: TypeId,
    known: RefCell<HashMap<Ty, Layout>>,
}

/// Where the length, the capacity and so on are.
pub const LEN: u64 = 8;
pub const CAP: u64 = 16;
/// A pool slot starts with its generation and the next free slot.
pub const SLOT_HEAD: u64 = 8;

/// Pointers and C functions are single addresses that are never null.
pub fn is_address(ty: &Ty) -> bool {
    match ty {
        Ty::Ptr(_) => true,
        Ty::Function(f) => f.external,
        _ => false,
    }
}

impl<'p> Layouts<'p> {
    pub fn new(program: &'p Program) -> Layouts<'p> {
        Layouts { program, option: program.option(), known: RefCell::default() }
    }

    /// An `Option` that is stored as a pointer that may be null.
    pub fn nullable(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Named(id, args) if *id == self.option && is_address(&args[0]))
    }

    /// The LLVM type of values that fit into a register. Everything else is handled by its address.
    pub fn scalar(&self, ty: &Ty) -> Option<&'static str> {
        Some(match ty {
            Ty::Int(int) => match int.bits() {
                8 => "i8",
                16 => "i16",
                32 => "i32",
                _ => "i64",
            },
            Ty::F64 => "double",
            Ty::F32 => "float",
            Ty::Bool => "i1",
            Ty::Unit | Ty::Never | Ty::Error => "i8",
            Ty::Id(_) => "i64",
            _ if is_address(ty) => "ptr",
            _ if self.nullable(ty) => "ptr",
            _ => return None,
        })
    }

    pub fn of(&self, ty: &Ty) -> Layout {
        if let Some(scalar) = self.scalar(ty) {
            let size = match scalar {
                "i1" | "i8" => 1,
                "i16" => 2,
                "i32" | "float" => 4,
                _ => 8,
            };
            return Layout { size, align: size };
        }
        match ty {
            Ty::Str | Ty::List(_) => return Layout { size: 24, align: 8 },
            Ty::Pool(_) => return Layout { size: 40, align: 8 },
            Ty::Function(_) => return Layout { size: 16, align: 8 },
            Ty::Cell(_) => return Layout { size: 8, align: 8 },
            _ => {}
        }
        if let Some(layout) = self.known.borrow().get(ty) {
            return *layout;
        }
        let Ty::Named(id, args) = ty else { unreachable!("{ty:?} has no layout") };
        let layout = match &self.program.type_def(*id).shape {
            Shape::Struct(fields) => {
                let types: Vec<Ty> = fields.iter().map(|f| f.ty.substitute(args)).collect();
                let end = self.place(&types, 0).1;
                Layout { size: end.size.next_multiple_of(end.align).max(1), align: end.align }
            }
            Shape::Enum(variants) => {
                let mut whole = Layout { size: 4, align: 4 };
                let start = self.payload(ty);
                for variant in variants.iter().filter(|v| !v.fields.is_empty()) {
                    let types: Vec<Ty> = variant.fields.iter().map(|t| t.substitute(args)).collect();
                    let end = self.place(&types, start).1;
                    whole = Layout { size: whole.size.max(end.size), align: whole.align.max(end.align) };
                }
                Layout { size: whole.size.next_multiple_of(whole.align), align: whole.align }
            }
        };
        self.known.borrow_mut().insert(ty.clone(), layout);
        layout
    }

    /// Puts values one after the other, starting at `start`. Also returns where they end.
    fn place(&self, types: &[Ty], start: u64) -> (Vec<u64>, Layout) {
        let mut end = Layout { size: start, align: 1 };
        let mut offsets = Vec::new();
        for ty in types {
            let layout = self.of(ty);
            let at = end.size.next_multiple_of(layout.align);
            offsets.push(at);
            end = Layout { size: at + layout.size, align: end.align.max(layout.align) };
        }
        (offsets, end)
    }

    /// Where the values of an enum's variants start.
    fn payload(&self, ty: &Ty) -> u64 {
        let Ty::Named(id, args) = ty else { return 4 };
        let Shape::Enum(variants) = &self.program.type_def(*id).shape else { return 4 };
        variants.iter().flat_map(|v| &v.fields).map(|t| self.of(&t.substitute(args)).align).max().unwrap_or(1).max(4)
    }

    /// The fields of a struct: type and offset.
    pub fn fields(&self, ty: &Ty) -> Vec<(Ty, u64)> {
        let Ty::Named(id, args) = ty else { return Vec::new() };
        let Shape::Struct(fields) = &self.program.type_def(*id).shape else { return Vec::new() };
        let types: Vec<Ty> = fields.iter().map(|f| f.ty.substitute(args)).collect();
        let offsets = self.place(&types, 0).0;
        types.into_iter().zip(offsets).collect()
    }

    /// The values of an enum's variant: type and offset.
    pub fn parts(&self, ty: &Ty, variant: usize) -> Vec<(Ty, u64)> {
        let Ty::Named(id, args) = ty else { return Vec::new() };
        let Shape::Enum(variants) = &self.program.type_def(*id).shape else { return Vec::new() };
        let types: Vec<Ty> = variants[variant].fields.iter().map(|t| t.substitute(args)).collect();
        let offsets = self.place(&types, self.payload(ty)).0;
        types.into_iter().zip(offsets).collect()
    }

    /// Where a closure keeps the values it uses, and the memory it needs for them.
    pub fn environment(&self, types: &[Ty]) -> (Vec<u64>, Layout) {
        let (offsets, end) = self.place(types, crate::closures::TABLE);
        (offsets, Layout { size: end.size, align: end.align.max(8) })
    }

    /// The offset of the value in a pool's slot, and the size of a slot.
    pub fn slot(&self, item: &Ty) -> (u64, u64) {
        let layout = self.of(item);
        let offset = SLOT_HEAD.next_multiple_of(layout.align);
        (offset, (offset + layout.size).next_multiple_of(layout.align.max(4)))
    }
}
