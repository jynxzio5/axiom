//! Helpers the compiler writes for each type: free, copy, compare, and show as text.

use crate::function::{Function, Owned};
use crate::generator::{Generator, Instance};
use crate::layout::{CAP, LEN};
use axiom_ast::Mode;
use axiom_check::program::{FunctionKind, Shape};
use axiom_check::types::Ty;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Helper {
    /// `(value)`
    Free,
    /// `(items, from, to)`: frees some items of a list.
    FreeItems,
    /// `(out, value)`
    Copy,
    /// `(a, b) -> i1`
    Equal,
    /// `(text, value)`: adds the value to a text.
    Show,
    /// `(hash, value) -> hash`
    Hash,
}

impl Helper {
    pub fn name(self) -> &'static str {
        match self {
            Helper::Free => "free",
            Helper::FreeItems => "free items",
            Helper::Copy => "copy",
            Helper::Equal => "equal",
            Helper::Show => "show",
            Helper::Hash => "hash",
        }
    }
}

impl<'g, 'p> Function<'g, 'p> {
    // ---- calls of the helpers

    pub fn free(&mut self, at: &str, ty: &Ty) {
        if self.owns_memory(ty) {
            let helper = self.g.helper(Helper::Free, ty);
            self.line(&format!("call void {helper}(ptr {at})"));
        }
    }

    fn free_items(&mut self, items: &str, from: &str, to: &str, item: &Ty) {
        if self.owns_memory(item) {
            let helper = self.g.helper(Helper::FreeItems, item);
            self.line(&format!("call void {helper}(ptr {items}, i64 {from}, i64 {to})"));
        }
    }

    /// Frees the items of a list from `next` on, and the list's memory.
    pub fn free_rest(&mut self, list: &str, next: &str, ty: &Ty) {
        let Ty::List(item) = ty else { return };
        let items = self.load(&Ty::Ptr(item.clone()), list);
        let (from, len, cap) = (self.load_i64(next, 0), self.load_i64(list, LEN), self.load_i64(list, CAP));
        self.free_items(&items, &from, &len, item);
        let owned = self.value(&format!("icmp ne i64 {cap}, 0"));
        let size = self.size(item);
        self.when(&owned, |f| f.free_items_memory(&items, &cap, size));
    }

    /// Frees all items of a list and keeps its memory.
    pub fn clear(&mut self, list: &str, item: &Ty) {
        if self.owns_memory(item) {
            let items = self.load(&Ty::Ptr(item.clone().into()), list);
            let len = self.load_i64(list, LEN);
            self.free_items(&items, "0", &len, item);
        }
        self.store_i64("0", list, LEN);
    }

    /// Gives memory back. The size is the one it was asked for with.
    pub fn free_memory(&mut self, memory: &str, bytes: &str) {
        self.g.declare("ax_free", "void", "ptr, i64");
        self.line(&format!("call void @ax_free(ptr {memory}, i64 {bytes})"));
    }

    fn free_items_memory(&mut self, items: &str, cap: &str, size: u64) {
        let bytes = self.value(&format!("mul nuw nsw i64 {cap}, {size}"));
        self.free_memory(items, &bytes);
    }

    /// Writes an independent copy of a value to `out`.
    pub fn copy(&mut self, ty: &Ty, value: &str, out: &str) {
        if !self.owns_memory(ty) {
            self.store(ty, value, out);
        } else if *ty == Ty::Str {
            self.g.declare("ax_str_clone", "void", "ptr, ptr");
            self.line(&format!("call void @ax_str_clone(ptr {out}, ptr {value})"));
        } else {
            let helper = self.g.helper(Helper::Copy, ty);
            self.line(&format!("call void {helper}(ptr {out}, ptr {value})"));
        }
    }

    /// Compares two values by content.
    pub fn equal(&mut self, ty: &Ty, a: &str, b: &str) -> String {
        match (self.scalar(ty), ty) {
            (Some(scalar), Ty::F64 | Ty::F32) => self.value(&format!("fcmp oeq {scalar} {a}, {b}")),
            (Some(scalar), _) => self.value(&format!("icmp eq {scalar} {a}, {b}")),
            (None, Ty::Str) => {
                self.g.declare("ax_str_equal", "zeroext i1", "ptr, ptr");
                self.value(&format!("call zeroext i1 @ax_str_equal(ptr {a}, ptr {b})"))
            }
            _ => {
                let helper = self.g.helper(Helper::Equal, ty);
                self.value(&format!("call i1 {helper}(ptr {a}, ptr {b})"))
            }
        }
    }

    /// Adds a value to the text at `out`.
    pub fn show(&mut self, out: &str, ty: &Ty, value: &str) {
        let scalar = self.scalar(ty).unwrap_or("ptr");
        let (name, param, value) = match ty {
            Ty::Str => ("ax_show_text", "ptr", value.to_string()),
            Ty::Bool => ("ax_show_bool", "i1 zeroext", value.to_string()),
            Ty::F64 => ("ax_show_float", "double", value.to_string()),
            Ty::F32 => ("ax_show_f32", "float", value.to_string()),
            Ty::Int(int) if int.bits() == 64 => (if int.signed() { "ax_show_int" } else { "ax_show_u64" }, "i64", value.to_string()),
            Ty::Int(int) => {
                let wide = self.value(&format!("{} {scalar} {value} to i64", if int.signed() { "sext" } else { "zext" }));
                ("ax_show_int", "i64", wide)
            }
            _ => {
                let helper = self.g.helper(Helper::Show, ty);
                self.line(&format!("call void {helper}(ptr {out}, {scalar} {value})"));
                return;
            }
        };
        self.g.declare(name, "void", &format!("ptr, {param}"));
        self.line(&format!("call void @{name}(ptr {out}, {param} {value})"));
    }

    // ---- writing the helpers

    pub fn helper(g: &'g mut Generator<'p>, helper: Helper, ty: &Ty, name: &str) {
        let result = match helper {
            Helper::Equal => Ty::Bool,
            Helper::Hash => Ty::INT,
            _ => Ty::Unit,
        };
        let mut f = Function::new(g, Vec::new(), result);
        let pointer = (Mode::Mut, Ty::Unit);
        let params = match helper {
            Helper::Free => vec![pointer],
            Helper::FreeItems => vec![pointer, (Mode::Own, Ty::INT), (Mode::Own, Ty::INT)],
            Helper::Copy | Helper::Equal => vec![pointer.clone(), pointer],
            Helper::Show => vec![pointer, (Mode::Read, ty.clone())],
            Helper::Hash => vec![(Mode::Read, Ty::INT), pointer],
        };
        match helper {
            Helper::Free => f.write_free(ty),
            Helper::FreeItems => {
                let size = f.size(ty);
                f.count("%p1", "%p2", |f, i| {
                    let item = f.item("%p0", i, size);
                    f.free(&item, ty);
                });
            }
            Helper::Copy => f.write_copy(ty),
            Helper::Equal => f.write_equal(ty),
            Helper::Show => f.write_show(ty),
            Helper::Hash => f.write_hash(ty),
        }
        f.end(if helper == Helper::Equal { "ret i1 true" } else { "ret void" });
        f.finish(name, &params);
    }

    /// Runs `each` in a block of its own for every variant that needs it, chosen by the value at `at`.
    pub fn per_variant(&mut self, ty: &Ty, at: &str, mut each: impl FnMut(&mut Self, Vec<(Ty, u64)>)) {
        let Ty::Named(id, _) = ty else { return };
        let Shape::Enum(variants) = &self.g.program.type_def(*id).shape else { return };
        let tag = self.value(&format!("load i32, ptr {at}"));
        for i in 0..variants.len() {
            let parts = self.g.layouts.parts(ty, i);
            if !parts.is_empty() {
                let here = self.value(&format!("icmp eq i32 {tag}, {i}"));
                self.when(&here, |f| each(f, parts));
            }
        }
    }

    fn is_struct(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Named(id, _) if matches!(self.g.program.type_def(*id).shape, Shape::Struct(_)))
    }

    /// Runs `each` with the address of every value in a pool.
    fn per_slot(&mut self, pool: &str, item: &Ty, each: impl FnOnce(&mut Self, &str, &str, &str)) {
        let (offset, size) = self.g.layouts.slot(item);
        let slots = self.value(&format!("load ptr, ptr {pool}"));
        let len = self.load_i64(pool, LEN);
        self.count("0", &len, |f, i| {
            let slot = f.item(&slots, i, size);
            let generation = f.value(&format!("load i32, ptr {slot}"));
            let odd = f.value(&format!("trunc i32 {generation} to i1"));
            f.when(&odd, |f| {
                let value = f.offset(&slot, offset);
                each(f, i, &generation, &value);
            });
        });
    }

    fn write_free(&mut self, ty: &Ty) {
        match ty {
            Ty::Function(_) => {
                let (_, env) = self.load_function("%p0");
                self.with_table(&env, |f, table| {
                    let free = f.value(&format!("load ptr, ptr {table}"));
                    f.line(&format!("call void {free}(ptr {env})"));
                });
            }
            Ty::Str | Ty::List(_) | Ty::Pool(_) => {
                let cap = self.load_i64("%p0", CAP);
                let owned = self.value(&format!("icmp ne i64 {cap}, 0"));
                self.when(&owned, |f| {
                    let items = f.value("load ptr, ptr %p0");
                    let size = match ty {
                        Ty::List(item) => {
                            let len = f.load_i64("%p0", LEN);
                            f.free_items(&items, "0", &len, item);
                            f.size(item)
                        }
                        Ty::Pool(item) => {
                            if f.owns_memory(item) {
                                f.per_slot("%p0", item, |f, _, _, value| f.free(value, item));
                            }
                            f.g.layouts.slot(item).1
                        }
                        _ => 1,
                    };
                    f.free_items_memory(&items, &cap, size);
                });
            }
            Ty::Cell(content) => self.free_cell(content),
            _ if self.is_struct(ty) => {
                if let Some(symbol) = self.own_free(ty) {
                    let place = self.g.message("the end of a value");
                    self.line(&format!("call void {symbol}(ptr %p0, ptr {place})"));
                }
                for (field, offset) in self.g.layouts.fields(ty) {
                    if self.owns_memory(&field) {
                        let at = self.offset("%p0", offset);
                        self.free(&at, &field);
                    }
                }
            }
            _ => self.per_variant(ty, "%p0", |f, parts| {
                for (part, offset) in parts {
                    if f.owns_memory(&part) {
                        let at = f.offset("%p0", offset);
                        f.free(&at, &part);
                    }
                }
            }),
        }
    }

    /// The method `free` of a type in the standard library, which runs before its fields are freed.
    fn own_free(&mut self, ty: &Ty) -> Option<String> {
        let Ty::Named(id, _) = ty else { return None };
        if !self.g.program.has_free(*id) {
            return None;
        }
        self.method(ty, "free").map(|(symbol, _)| symbol)
    }

    fn copy_parts(&mut self, parts: Vec<(Ty, u64)>) {
        for (part, offset) in parts {
            let (from, to) = (self.offset("%p1", offset), self.offset("%p0", offset));
            let value = self.load(&part, &from);
            self.copy(&part, &value, &to);
        }
    }

    fn write_copy(&mut self, ty: &Ty) {
        match ty {
            Ty::Function(_) => {
                let (code, env) = self.load_function("%p1");
                self.store_function(&code, "null", "%p0");
                self.with_table(&env, |f, table| {
                    let at = f.offset(table, 8);
                    let copy = f.value(&format!("load ptr, ptr {at}"));
                    let new = f.value(&format!("call ptr {copy}(ptr {env})"));
                    f.store_function(&code, &new, "%p0");
                });
            }
            Ty::Cell(_) => self.share_cell(),
            Ty::List(item) => {
                let (items, len, size) = (self.value("load ptr, ptr %p1"), self.load_i64("%p1", LEN), self.size(item));
                self.store_empty(ty, "%p0");
                let some = self.value(&format!("icmp ne i64 {len}, 0"));
                self.when(&some, |f| {
                    let bytes = f.value(&format!("mul i64 {len}, {size}"));
                    let new = f.allocate(&bytes);
                    f.line(&format!("store ptr {new}, ptr %p0"));
                    f.store_i64(&len, "%p0", LEN);
                    f.store_i64(&len, "%p0", CAP);
                    if f.owns_memory(item) {
                        f.count("0", &len, |f, i| {
                            let (from, to) = (f.item(&items, i, size), f.item(&new, i, size));
                            f.copy(item, &from, &to);
                        });
                    } else {
                        f.copy_bytes(&new, &items, &bytes);
                    }
                });
            }
            Ty::Pool(item) => {
                self.store(ty, "%p1", "%p0");
                let (slots, cap, size) = (self.value("load ptr, ptr %p1"), self.load_i64("%p1", CAP), self.g.layouts.slot(item).1);
                let some = self.value(&format!("icmp ne i64 {cap}, 0"));
                self.when(&some, |f| {
                    let bytes = f.value(&format!("mul i64 {cap}, {size}"));
                    let new = f.allocate(&bytes);
                    f.line(&format!("store ptr {new}, ptr %p0"));
                    f.copy_bytes(&new, &slots, &bytes);
                    if f.owns_memory(item) {
                        // Ids keep working in the copy, every value gets its own memory.
                        let (offset, size) = f.g.layouts.slot(item);
                        f.per_slot("%p1", item, |f, i, _, value| {
                            let slot = f.item(&new, i, size);
                            let to = f.offset(&slot, offset);
                            f.copy(item, value, &to);
                        });
                    }
                });
            }
            _ if self.is_struct(ty) => {
                let fields = self.g.layouts.fields(ty);
                self.copy_parts(fields);
            }
            _ => {
                let tag = self.value("load i32, ptr %p1");
                self.line(&format!("store i32 {tag}, ptr %p0"));
                self.per_variant(ty, "%p1", |f, parts| f.copy_parts(parts));
            }
        }
    }

    fn differ_if(&mut self, condition: &str) {
        self.when(condition, |f| f.end("ret i1 false"));
    }

    fn equal_parts(&mut self, parts: Vec<(Ty, u64)>) {
        for (part, offset) in parts {
            let (a, b) = (self.offset("%p0", offset), self.offset("%p1", offset));
            self.equal_at(&part, &a, &b);
        }
    }

    fn equal_at(&mut self, ty: &Ty, a: &str, b: &str) {
        let (a, b) = (self.load(ty, a), self.load(ty, b));
        let same = self.equal(ty, &a, &b);
        let different = self.value(&format!("xor i1 {same}, true"));
        self.differ_if(&different);
    }

    fn write_equal(&mut self, ty: &Ty) {
        match ty {
            // Only generic code gets here: two functions are equal if they are the same one.
            Ty::Function(_) => {
                let (a, b) = (self.load_function("%p0"), self.load_function("%p1"));
                for (a, b) in [(a.0, b.0), (a.1, b.1)] {
                    let different = self.value(&format!("icmp ne ptr {a}, {b}"));
                    self.differ_if(&different);
                }
            }
            // The same: only generic code gets here, and two cells are equal if they are the same one.
            Ty::Cell(_) => {
                let (a, b) = (self.value("load ptr, ptr %p0"), self.value("load ptr, ptr %p1"));
                let different = self.value(&format!("icmp ne ptr {a}, {b}"));
                self.differ_if(&different);
            }
            // The order in which keys were added doesn't matter, so the map compares itself.
            _ if self.g.program.map_types(ty).is_some() => {
                let (same, _) = self.method(ty, "same").expect("the prelude has it");
                let place = self.g.message("==");
                let same = self.value(&format!("call i1 {same}(ptr %p0, ptr %p1, ptr {place})"));
                self.end(&format!("ret i1 {same}"));
            }
            Ty::List(item) => {
                let (a, b) = (self.load_i64("%p0", LEN), self.load_i64("%p1", LEN));
                let different = self.value(&format!("icmp ne i64 {a}, {b}"));
                self.differ_if(&different);
                let (x, y, size) = (self.value("load ptr, ptr %p0"), self.value("load ptr, ptr %p1"), self.size(item));
                self.count("0", &a, |f, i| {
                    let (p, q) = (f.item(&x, i, size), f.item(&y, i, size));
                    f.equal_at(item, &p, &q);
                });
            }
            Ty::Pool(item) => {
                // The same ids with the same values: as many, and each one is in the other pool too.
                let (a, b) = (self.load_i64("%p0", 24), self.load_i64("%p1", 24));
                let different = self.value(&format!("icmp ne i64 {a}, {b}"));
                self.differ_if(&different);
                let (offset, size) = self.g.layouts.slot(item);
                self.per_slot("%p0", item, |f, i, generation, value| {
                    let id = f.make_id(i, generation);
                    let there = f.pool_has("%p1", size, &id);
                    let missing = f.value(&format!("xor i1 {there}, true"));
                    f.differ_if(&missing);
                    let slots = f.value("load ptr, ptr %p1");
                    let slot = f.item(&slots, i, size);
                    let other = f.offset(&slot, offset);
                    f.equal_at(item, value, &other);
                });
            }
            _ if self.is_struct(ty) => {
                let fields = self.g.layouts.fields(ty);
                self.equal_parts(fields);
            }
            _ => {
                let (a, b) = (self.value("load i32, ptr %p0"), self.value("load i32, ptr %p1"));
                let different = self.value(&format!("icmp ne i32 {a}, {b}"));
                self.differ_if(&different);
                self.per_variant(ty, "%p0", |f, parts| f.equal_parts(parts));
            }
        }
    }

    fn write_show(&mut self, ty: &Ty) {
        match ty {
            Ty::List(item) => {
                self.show_fixed("[");
                let (items, len, size) = (self.value("load ptr, ptr %p1"), self.load_i64("%p1", LEN), self.size(item));
                self.count("0", &len, |f, i| {
                    let later = f.value(&format!("icmp ne i64 {i}, 0"));
                    f.when(&later, |f| f.show_fixed(", "));
                    let at = f.item(&items, i, size);
                    let value = f.load(item, &at);
                    f.show("%p0", item, &value);
                });
                self.show_fixed("]");
            }
            // The type's own `show`.
            _ => {
                let (symbol, library) = self.method(ty, "show").expect("the checker made sure of `Show`");
                let text = self.slot(&Ty::Str);
                let place = if library { format!(", ptr {}", self.g.message("show")) } else { String::new() };
                let scalar = self.scalar(ty).unwrap_or("ptr");
                self.line(&format!("call void {symbol}(ptr {text}, {scalar} %p1{place})"));
                self.show("%p0", &Ty::Str, &text);
                self.free(&text, &Ty::Str);
            }
        }
    }

    fn show_fixed(&mut self, text: &str) {
        self.show_bytes("%p0", text);
    }

    /// Adds a fixed text to the text at `out`.
    pub fn show_bytes(&mut self, out: &str, text: &str) {
        let bytes = self.g.fixed(text.as_bytes());
        self.g.declare("ax_show_bytes", "void", "ptr, ptr, i64");
        self.line(&format!("call void @ax_show_bytes(ptr {out}, ptr {bytes}, i64 {})", text.len()));
    }

    /// The address of a `str` with a fixed content.
    pub fn fixed_text(&mut self, text: &str) -> String {
        let at = self.slot(&Ty::Str);
        self.store_text(text, &at);
        at
    }

    pub fn store_text(&mut self, text: &str, at: &str) {
        let bytes = if text.is_empty() { "null".to_string() } else { self.g.fixed(text.as_bytes()) };
        self.line(&format!("store ptr {bytes}, ptr {at}"));
        self.store_i64(&text.len().to_string(), at, LEN);
        self.store_i64("0", at, CAP);
    }

    pub fn allocate(&mut self, bytes: &str) -> String {
        self.g.declare("ax_alloc", "noalias ptr", "i64");
        self.value(&format!("call noalias ptr @ax_alloc(i64 {bytes})"))
    }

    pub fn copy_bytes(&mut self, to: &str, from: &str, bytes: &str) {
        self.g.declare("llvm.memcpy.p0.p0.i64", "void", "ptr, ptr, i64, i1");
        self.line(&format!("call void @llvm.memcpy.p0.p0.i64(ptr {to}, ptr {from}, i64 {bytes}, i1 false)"));
    }

    /// The method a type has under this name: its symbol, and whether it takes the hidden place.
    pub fn method(&mut self, ty: &Ty, name: &str) -> Option<(String, bool)> {
        let Ty::Named(id, args) = ty else { return None };
        let method = self.g.program.type_def(*id).methods.iter().find(|(n, _)| n == name)?.1;
        Some((self.g.instance(method, args.to_vec()), self.g.in_library(method)))
    }

    // ---- small functions around others

    /// A function that builds an enum value, such as `AppError.NotFound` used as a value.
    pub fn constructor(g: &'g mut Generator<'p>, ty: &Ty, variant: usize, name: &str) {
        let mut f = Function::new(g, Vec::new(), ty.clone());
        f.hidden = Some("%env");
        let parts = f.g.layouts.parts(ty, variant);
        let params: Vec<(Mode, Ty)> = parts.iter().map(|(t, _)| (Mode::Own, t.clone())).collect();
        if f.g.layouts.nullable(ty) {
            f.end("ret ptr %p0");
        } else {
            f.line(&format!("store i32 {variant}, ptr %out"));
            for (i, (part, offset)) in parts.iter().enumerate() {
                let at = f.offset("%out", *offset);
                f.store(part, &format!("%p{i}"), &at);
            }
            f.end("ret void");
        }
        f.finish(name, &params);
    }

    /// A function with a name as it is called through a value. Library functions also get the place of the call.
    pub fn plain(g: &'g mut Generator<'p>, (id, args): &Instance, name: &str) {
        let def = g.program.function(*id);
        let params: Vec<(Mode, Ty)> = def.params.iter().map(|p| (p.mode, p.ty.substitute(args))).collect();
        let result = def.result.substitute(args);
        let builtin = def.kind == FunctionKind::Builtin;
        let mut f = Function::new(g, args.clone(), result.clone());
        f.hidden = Some("%env");
        let values: Vec<String> = (0..params.len()).map(|i| format!("%p{i}")).collect();
        let place = f.g.message(&format!("a call of `{}` through a variable", def.name));
        let out = if f.scalar(&result).is_none() { Some("%out".to_string()) } else { None };
        let value = if builtin {
            f.builtin(&def.name, args, &params, &values, &result, out.as_deref(), &place)
        } else {
            let symbol = f.g.instance(*id, args.clone());
            let place = f.g.in_library(*id).then_some(place.as_str());
            f.call_symbol(&symbol, &params, &values, &result, out.as_deref(), place)
        };
        match f.scalar(&result) {
            Some(scalar) if result != Ty::Unit => f.end(&format!("ret {scalar} {value}")),
            _ => f.end("ret void"),
        }
        f.finish(name, &params);
    }

    /// Something to free later, for callers outside this module.
    pub fn own_rest(&mut self, list: &str, next: &str, ty: &Ty) -> usize {
        self.own(Owned::Rest { list: list.to_string(), next: next.to_string(), ty: ty.clone() })
    }
}
