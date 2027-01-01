//! Functions without a body in the standard library. The small ones are written in place, the others
//! are calls of the runtime: `str.contains` is `ax_str_contains`.

use crate::function::Function;
use crate::layout::{CAP, LEN};
use axiom_ast::Mode;
use axiom_check::types::Ty;

/// Runtime functions that can stop the program and therefore get the place of the call.
const WITH_PLACE: [&str; 4] = ["str.repeat", "panic", "launch", "each"];

impl Function<'_, '_> {
    #[allow(clippy::too_many_arguments)]
    pub fn builtin(&mut self, name: &str, type_args: &[Ty], params: &[(Mode, Ty)], values: &[String], result: &Ty, out: Option<&str>, place: &str) -> String {
        if let Some(method) = name.strip_prefix("float.")
            && let Some(result) = self.float_method(method, values)
        {
            return result;
        }
        if let Some(method) = name.strip_prefix("List.") {
            return self.list_method(method, type_args, values, result, out, place);
        }
        if let Some(method) = name.strip_prefix("Pool.") {
            return self.pool_method(method, &type_args[0], values, out, place);
        }
        if let Some(method) = name.strip_prefix("Cell.") {
            return self.cell_method(method, type_args, values, result, out, place);
        }
        if let Some(method) = name.strip_prefix("Ptr.") {
            return self.ptr_method(method, &type_args[0], values, out);
        }
        if name == "reason" {
            let out = out.expect("a text has an address");
            self.store_empty(&Ty::Str, out);
            if self.can_show(&type_args[0]) {
                self.show_bytes(out, ": ");
                self.show(out, &type_args[0], &values[0]);
            }
            return String::new();
        }
        if name == "hash_of" {
            return self.hash_of(&type_args[0], &values[0]);
        }
        if let Some(result) = self.thread_function(name, type_args, values, out, place) {
            return result;
        }
        if name == "str.len" {
            return self.load_i64(&values[0], LEN);
        }
        self.runtime(name, params, values, result, out, WITH_PLACE.contains(&name).then_some(place))
    }

    /// Calls the runtime function for a `builtin fn`.
    fn runtime(&mut self, name: &str, params: &[(Mode, Ty)], values: &[String], result: &Ty, out: Option<&str>, place: Option<&str>) -> String {
        let symbol = format!("ax_{}", name.replace('.', "_"));
        let scalar = self.scalar(result);
        let mut types = Vec::new();
        let mut list = Vec::new();
        if scalar.is_none() {
            types.push("ptr".to_string());
            list.push(format!("ptr {}", out.expect("a large result has an address")));
        }
        for ((mode, ty), value) in params.iter().zip(values) {
            let ty = match self.scalar(ty) {
                _ if *mode == Mode::Mut => "ptr",
                Some("i1") => "i1 zeroext",
                other => other.unwrap_or("ptr"),
            };
            types.push(ty.to_string());
            list.push(format!("{ty} {value}"));
        }
        if let Some(place) = place {
            types.push("ptr".to_string());
            list.push(format!("ptr {place}"));
        }
        let (types, list) = (types.join(", "), list.join(", "));
        match scalar {
            _ if *result == Ty::Never => {
                self.g.declare_with(&symbol, "void", &types, "#1");
                self.line(&format!("call void @{symbol}({list})"));
            }
            Some(scalar) if *result != Ty::Unit => {
                let scalar = if scalar == "i1" { "zeroext i1" } else { scalar };
                self.g.declare(&symbol, scalar, &types);
                return self.value(&format!("call {scalar} @{symbol}({list})"));
            }
            _ => {
                self.g.declare(&symbol, "void", &types);
                self.line(&format!("call void @{symbol}({list})"));
            }
        }
        "0".to_string()
    }

    /// Functions LLVM knows itself.
    fn float_method(&mut self, method: &str, values: &[String]) -> Option<String> {
        let name = match method {
            "ln" => "log",
            "sqrt" | "floor" | "ceil" | "round" | "pow" | "exp" | "sin" | "cos" | "tan" | "atan2" => method,
            "is_nan" => return Some(self.value(&format!("fcmp uno double {0}, {0}", values[0]))),
            _ => return None,
        };
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        Some(self.intrinsic(name, "double", "double", &values))
    }

    /// Makes room for one more item and returns the address of the items.
    fn reserve(&mut self, list: &str, size: u64) -> String {
        let (len, cap) = (self.load_i64(list, LEN), self.load_i64(list, CAP));
        let full = self.value(&format!("icmp eq i64 {len}, {cap}"));
        self.when(&full, |f| {
            f.g.declare("ax_list_reserve", "void", "ptr, i64");
            f.line(&format!("call void @ax_list_reserve(ptr {list}, i64 {size})"));
        });
        self.value(&format!("load ptr, ptr {list}"))
    }

    fn move_bytes(&mut self, to: &str, from: &str, count: &str, size: u64) {
        self.g.declare("llvm.memmove.p0.p0.i64", "void", "ptr, ptr, i64, i1");
        let bytes = self.value(&format!("mul i64 {count}, {size}"));
        self.line(&format!("call void @llvm.memmove.p0.p0.i64(ptr {to}, ptr {from}, i64 {bytes}, i1 false)"));
    }

    /// Hands a value in memory to the caller: in a register, or copied to `out`.
    pub fn hand_over(&mut self, ty: &Ty, at: &str, out: Option<&str>) -> String {
        let value = self.load(ty, at);
        if let Some(out) = out
            && self.scalar(ty).is_none()
        {
            self.store(ty, &value, out);
        }
        value
    }

    fn list_method(&mut self, method: &str, type_args: &[Ty], values: &[String], result: &Ty, out: Option<&str>, place: &str) -> String {
        let item = &type_args[0];
        let (list, size) = (&values[0], self.size(item));
        match method {
            "len" => return self.load_i64(list, LEN),
            "push" => {
                let items = self.reserve(list, size);
                let len = self.load_i64(list, LEN);
                let at = self.item(&items, &len, size);
                self.store(item, &values[1], &at);
                let len = self.value(&format!("add i64 {len}, 1"));
                self.store_i64(&len, list, LEN);
            }
            "pop" => return self.pop(list, item, size, result, out),
            "insert" => {
                let (index, len) = (&values[1], self.load_i64(list, LEN));
                let after = self.value(&format!("add i64 {len}, 1"));
                self.check_index(index, &after, place);
                let items = self.reserve(list, size);
                let at = self.item(&items, index, size);
                let next = self.item(&at, "1", size);
                let count = self.value(&format!("sub i64 {len}, {index}"));
                self.move_bytes(&next, &at, &count, size);
                self.store(item, &values[2], &at);
                self.store_i64(&after, list, LEN);
            }
            "remove" => {
                let (index, len) = (&values[1], self.load_i64(list, LEN));
                self.check_index(index, &len, place);
                let items = self.value(&format!("load ptr, ptr {list}"));
                let at = self.item(&items, index, size);
                let removed = self.hand_over(item, &at, out);
                let len = self.value(&format!("sub i64 {len}, 1"));
                let next = self.item(&at, "1", size);
                let count = self.value(&format!("sub i64 {len}, {index}"));
                self.move_bytes(&at, &next, &count, size);
                self.store_i64(&len, list, LEN);
                return removed;
            }
            "clear" => self.clear(list, item),
            "swap" => {
                let len = self.load_i64(list, LEN);
                self.check_index(&values[1], &len, place);
                self.check_index(&values[2], &len, place);
                let items = self.value(&format!("load ptr, ptr {list}"));
                let (a, b) = (self.item(&items, &values[1], size), self.item(&items, &values[2], size));
                let (x, y) = (self.slot(item), self.slot(item));
                for (from, to) in [(&a, &x), (&b, &y), (&y, &a), (&x, &b)] {
                    let value = self.load(item, from);
                    self.store(item, &value, to);
                }
            }
            "ptr" => {
                let (items, nothing) = (self.value(&format!("load ptr, ptr {list}")), self.g.nothing());
                let empty = self.value(&format!("icmp eq ptr {items}, null"));
                return self.value(&format!("select i1 {empty}, ptr {nothing}, ptr {items}"));
            }
            "sort" => match item {
                Ty::Str => self.sort_by_texts(list, list, size),
                number => {
                    self.g.declare("ax_sort_numbers", "void", "ptr, i64");
                    self.line(&format!("call void @ax_sort_numbers(ptr {list}, i64 {})", self.number_kind(number)));
                }
            },
            "sort_with" => match &type_args[1] {
                Ty::Str => self.sort_by_texts(list, &values[1], size),
                number => {
                    self.g.declare("ax_sort_by_numbers", "void", "ptr, ptr, i64, i64");
                    self.line(&format!("call void @ax_sort_by_numbers(ptr {list}, ptr {}, i64 {}, i64 {size})", values[1], self.number_kind(number)));
                }
            },
            other => unreachable!("the compiler doesn't know List.{other}"),
        }
        "0".to_string()
    }

    fn sort_by_texts(&mut self, list: &str, texts: &str, size: u64) {
        self.g.declare("ax_sort_by_texts", "void", "ptr, ptr, i64");
        self.line(&format!("call void @ax_sort_by_texts(ptr {list}, ptr {texts}, i64 {size})"));
    }

    /// What the runtime's `sorting.rs` has to know about a type of numbers.
    fn number_kind(&self, ty: &Ty) -> u64 {
        let size = self.size(ty).ilog2() as u64;
        match ty {
            Ty::Int(int) if int.signed() => size + 4,
            Ty::Int(_) => size,
            _ => size + 8,
        }
    }

    fn pop(&mut self, list: &str, item: &Ty, size: u64, result: &Ty, out: Option<&str>) -> String {
        let nullable = self.g.layouts.nullable(result);
        let out = match out {
            Some(out) => out.to_string(),
            None => self.slot(result),
        };
        self.line(&if nullable { format!("store ptr null, ptr {out}") } else { format!("store i32 1, ptr {out}") });
        let len = self.load_i64(list, LEN);
        let some = self.value(&format!("icmp ne i64 {len}, 0"));
        let offset = if nullable { 0 } else { self.g.layouts.parts(result, 0)[0].1 };
        self.when(&some, |f| {
            let len = f.value(&format!("sub i64 {len}, 1"));
            f.store_i64(&len, list, LEN);
            let items = f.value(&format!("load ptr, ptr {list}"));
            let at = f.item(&items, &len, size);
            let value = f.load(item, &at);
            let to = f.offset(&out, offset);
            f.store(item, &value, &to);
            if !nullable {
                f.line(&format!("store i32 0, ptr {out}"));
            }
        });
        self.load(result, &out)
    }

    // ---- pools

    pub fn make_id(&mut self, index: &str, generation: &str) -> String {
        let wide = self.value(&format!("zext i32 {generation} to i64"));
        let high = self.value(&format!("shl i64 {wide}, 32"));
        self.value(&format!("or i64 {high}, {index}"))
    }

    pub fn pool_has(&mut self, pool: &str, slot_size: u64, id: &str) -> String {
        self.g.declare("ax_pool_contains", "zeroext i1", "ptr, i64, i64");
        self.value(&format!("call zeroext i1 @ax_pool_contains(ptr {pool}, i64 {slot_size}, i64 {id})"))
    }

    /// The address of the value an id stands for; stops the program if it was removed.
    fn pool_value(&mut self, pool: &str, id: &str, item: &Ty, place: &str) -> String {
        let (offset, size) = self.g.layouts.slot(item);
        let there = self.pool_has(pool, size, id);
        let missing = self.value(&format!("xor i1 {there}, true"));
        let message = self.g.message("this id is outdated, its value was removed from the pool");
        self.stop_if(&missing, |f| {
            f.g.declare_with("ax_panic_fixed", "void", "ptr, ptr", "#1");
            f.line(&format!("call void @ax_panic_fixed(ptr {message}, ptr {place})"));
        });
        let index = self.value(&format!("and i64 {id}, 4294967295"));
        let slots = self.value(&format!("load ptr, ptr {pool}"));
        let slot = self.item(&slots, &index, size);
        self.offset(&slot, offset)
    }

    pub fn pool_item(&mut self, pool: &str, id: &str, item: &Ty, span: axiom_diagnostics::Span) -> String {
        let place = self.place_of(span);
        self.pool_value(pool, id, item, &place)
    }

    fn pool_method(&mut self, method: &str, item: &Ty, values: &[String], out: Option<&str>, place: &str) -> String {
        let pool = &values[0];
        let (offset, size) = self.g.layouts.slot(item);
        match method {
            "len" => self.load_i64(pool, 24),
            "contains" => self.pool_has(pool, size, &values[1]),
            "add" => {
                self.g.declare("ax_pool_add", "i64", "ptr, i64");
                let id = self.value(&format!("call i64 @ax_pool_add(ptr {pool}, i64 {size})"));
                let index = self.value(&format!("and i64 {id}, 4294967295"));
                let slots = self.value(&format!("load ptr, ptr {pool}"));
                let slot = self.item(&slots, &index, size);
                let at = self.offset(&slot, offset);
                self.store(item, &values[1], &at);
                id
            }
            "remove" => {
                let at = self.pool_value(pool, &values[1], item, place);
                let removed = self.hand_over(item, &at, out);
                self.g.declare("ax_pool_remove", "void", "ptr, i64, i64");
                self.line(&format!("call void @ax_pool_remove(ptr {pool}, i64 {size}, i64 {})", values[1]));
                removed
            }
            "ids" => {
                self.g.declare("ax_pool_ids", "void", "ptr, ptr, i64");
                self.line(&format!("call void @ax_pool_ids(ptr {}, ptr {pool}, i64 {size})", out.expect("a list has an address")));
                String::new()
            }
            other => unreachable!("the compiler doesn't know Pool.{other}"),
        }
    }

    fn ptr_method(&mut self, method: &str, item: &Ty, values: &[String], out: Option<&str>) -> String {
        match method {
            "read" => self.hand_over(item, &values[0], out),
            "write" => {
                self.store(item, &values[1], &values[0]);
                "0".to_string()
            }
            "offset" => {
                let size = self.size(item);
                self.value(&format!("getelementptr [{size} x i8], ptr {}, i64 {}", values[0], values[1]))
            }
            "address" => self.value(&format!("ptrtoint ptr {} to i64", values[0])),
            other => unreachable!("the compiler doesn't know Ptr.{other}"),
        }
    }
}
