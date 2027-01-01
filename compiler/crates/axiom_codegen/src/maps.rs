//! `Map[K, V]` is written in Axiom, in `std/prelude.ax`. Here is what a library can't do itself: the
//! hash of a key, the place behind `map[key]`, and loops over the entries.

use crate::function::Function;
use axiom_ast::Mode;
use axiom_check::program::Shape;
use axiom_check::types::Ty;
use axiom_diagnostics::Span;

/// The variant of `MapPlace` that holds an entry.
const TAKEN: usize = 1;

/// Spreads the bits of a number over the whole product.
const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

impl Function<'_, '_> {
    /// The list of places in a map: its address and the type of its items.
    pub fn map_places(&mut self, map: &str, ty: &Ty) -> (String, Ty) {
        let (list, offset) = self.g.layouts.fields(ty).swap_remove(0);
        let Ty::List(place) = list else { unreachable!("a map starts with its entries") };
        (self.offset(map, offset), (*place).clone())
    }

    /// Whether the place at `at` holds an entry, and the address of the entry. Its key and value lie
    /// there like the fields of `MapEntry`.
    pub fn map_entry(&mut self, at: &str, place: &Ty) -> (String, String) {
        let tag = self.value(&format!("load i32, ptr {at}"));
        let taken = self.value(&format!("icmp eq i32 {tag}, {TAKEN}"));
        let offset = self.g.layouts.parts(place, TAKEN)[0].1;
        (taken, self.offset(at, offset))
    }

    /// The address of the value behind `map[key]`; stops the program if the key is missing.
    pub fn map_item(&mut self, map: &str, ty: &Ty, key: &str, span: Span) -> String {
        let Ty::Named(_, args) = ty else { unreachable!("a map is a struct") };
        let key_ty = args[0].clone();
        let (position, _) = self.method(ty, "position").expect("the prelude has it");
        let place = self.place_of(span);
        let params = [(Mode::Read, ty.clone()), (Mode::Read, key_ty.clone())];
        let number = self.call_symbol(&position, &params, &[map.to_string(), key.to_string()], &Ty::INT, None, Some(&place));
        let missing = self.value(&format!("icmp slt i64 {number}, 0"));
        self.stop_if(&missing, |f| {
            let text = f.slot(&Ty::Str);
            f.store_empty(&Ty::Str, &text);
            if f.can_show(&key_ty) {
                f.show(&text, &key_ty, key);
            }
            f.g.declare_with("ax_panic_key", "void", "ptr, i1 zeroext, ptr", "#1");
            f.line(&format!("call void @ax_panic_key(ptr {text}, i1 zeroext {}, ptr {place})", key_ty == Ty::Str));
        });
        let (list, item) = self.map_places(map, ty);
        let places = self.value(&format!("load ptr, ptr {list}"));
        let size = self.size(&item);
        let at = self.item(&places, &number, size);
        let offset = self.g.layouts.parts(&item, TAKEN)[1].1;
        self.offset(&at, offset)
    }

    pub fn can_show(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Int(_) | Ty::Bool | Ty::Str => true,
            Ty::Named(id, _) => self.g.program.type_def(*id).methods.iter().any(|(name, _)| name == "show"),
            _ => false,
        }
    }

    // ---- hashes

    /// The hash of a value, starting with a number that is different in every run of the program.
    pub fn hash_of(&mut self, ty: &Ty, value: &str) -> String {
        self.g.seed();
        let seed = self.value("load i64, ptr @ax_seed");
        let hash = self.hash(&seed, ty, value);
        self.value(&format!("trunc i64 {hash} to i32"))
    }

    /// Mixes a value into a hash.
    pub fn hash(&mut self, hash: &str, ty: &Ty, value: &str) -> String {
        match (ty, self.scalar(ty)) {
            (Ty::Unit | Ty::Never, _) => hash.to_string(),
            (_, Some("i64")) => self.mix(hash, value),
            (_, Some(scalar)) => {
                let wide = self.value(&format!("zext {scalar} {value} to i64"));
                self.mix(hash, &wide)
            }
            (Ty::Str, None) => {
                self.g.declare("ax_hash_text", "i64", "i64, ptr");
                self.value(&format!("call i64 @ax_hash_text(i64 {hash}, ptr {value})"))
            }
            _ => {
                let helper = self.g.helper(crate::glue::Helper::Hash, ty);
                self.value(&format!("call i64 {helper}(i64 {hash}, ptr {value})"))
            }
        }
    }

    fn mix(&mut self, hash: &str, number: &str) -> String {
        let mixed = self.value(&format!("xor i64 {hash}, {number}"));
        let wide = self.value(&format!("zext i64 {mixed} to i128"));
        let product = self.value(&format!("mul nuw i128 {wide}, {SPREAD}"));
        let low = self.value(&format!("trunc i128 {product} to i64"));
        let high = self.value(&format!("lshr i128 {product}, 64"));
        let high = self.value(&format!("trunc i128 {high} to i64"));
        self.value(&format!("xor i64 {low}, {high}"))
    }

    /// The helper `(hash, value) -> hash` for everything larger than a number.
    pub fn write_hash(&mut self, ty: &Ty) {
        let hash = self.stack(8, 8);
        self.line(&format!("store i64 %p0, ptr {hash}"));
        match ty {
            Ty::List(item) => {
                let (items, len, size) = (self.value("load ptr, ptr %p1"), self.load_i64("%p1", crate::layout::LEN), self.size(item));
                self.hash_into(&hash, &Ty::INT, &len);
                self.count("0", &len, |f, i| {
                    let at = f.item(&items, i, size);
                    let value = f.load(item, &at);
                    f.hash_into(&hash, item, &value);
                });
            }
            Ty::Named(id, _) if matches!(self.g.program.type_def(*id).shape, Shape::Struct(_)) => {
                let fields = self.g.layouts.fields(ty);
                self.hash_parts(&hash, fields);
            }
            _ => {
                let tag = self.value("load i32, ptr %p1");
                let wide = self.value(&format!("zext i32 {tag} to i64"));
                self.hash_into(&hash, &Ty::INT, &wide);
                self.per_variant(ty, "%p1", |f, parts| f.hash_parts(&hash, parts));
            }
        }
        let result = self.load_i64(&hash, 0);
        self.end(&format!("ret i64 {result}"));
    }

    fn hash_into(&mut self, hash: &str, ty: &Ty, value: &str) {
        let before = self.load_i64(hash, 0);
        let after = self.hash(&before, ty, value);
        self.store_i64(&after, hash, 0);
    }

    fn hash_parts(&mut self, hash: &str, parts: Vec<(Ty, u64)>) {
        for (part, offset) in parts {
            let at = self.offset("%p1", offset);
            let value = self.load(&part, &at);
            self.hash_into(hash, &part, &value);
        }
    }
}
