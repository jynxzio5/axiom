//! What `std/thread.ax` is built on: cells, and functions that run on other threads.
//!
//! A `Cell[T]` is the address of memory on the heap: 32 bytes for the runtime's `threads.rs`, which counts
//! how many values refer to the cell and keeps its lock, then the content.

use crate::function::Function;
use crate::layout::LEN;
use axiom_ast::Mode;
use axiom_check::types::Ty;

/// Where the content of a cell starts.
const CONTENT: u64 = 32;
/// Cells that different threads use must not lie in the same 64 bytes, which is what processors keep together.
const SMALLEST: u64 = 128;

impl Function<'_, '_> {
    /// The functions of `std/thread.ax` that are written in place.
    pub fn thread_function(&mut self, name: &str, type_args: &[Ty], values: &[String], out: Option<&str>, place: &str) -> Option<String> {
        match name {
            "here" => return Some(place.to_string()),
            "new_cell" => {
                self.g.declare("ax_cell_new", "ptr", "i64");
                let size = self.cell_size(&type_args[0]);
                let cell = self.value(&format!("call ptr @ax_cell_new(i64 {size})"));
                let content = self.offset(&cell, CONTENT);
                self.store(&type_args[0], &values[0], &content);
                self.line(&format!("store ptr {cell}, ptr {}", out.expect("a cell has an address")));
            }
            "cell_at" => {
                self.g.declare("ax_cell_share", "void", "ptr");
                let cell = self.value(&format!("inttoptr i64 {} to ptr", values[0]));
                self.line(&format!("call void @ax_cell_share(ptr {cell})"));
                self.line(&format!("store ptr {cell}, ptr {}", out.expect("a cell has an address")));
            }
            // C's functions are addresses, and `function_at` says what kind of function one is.
            "function_at" => return Some(values[0].clone()),
            "make_room" => {
                let size = self.size(&type_args[0]);
                self.g.declare("ax_list_room", "void", "ptr, i64, i64");
                self.line(&format!("call void @ax_list_room(ptr {}, i64 {size}, i64 {})", values[0], values[1]));
            }
            "fill" => {
                let items = self.value(&format!("load ptr, ptr {}", values[0]));
                let size = self.size(&type_args[0]);
                let at = self.item(&items, &values[1], size);
                self.store(&type_args[0], &values[2], &at);
            }
            "exchange" => {
                let (a, b) = (self.slot(&type_args[0]), self.slot(&type_args[0]));
                for (from, to) in [(&values[0], &a), (&values[1], &b), (&b, &values[0]), (&a, &values[1])] {
                    let value = self.load(&type_args[0], from);
                    self.store(&type_args[0], &value, to);
                }
            }
            "set_length" => self.store_i64(&values[1], &values[0], LEN),
            _ => return None,
        }
        Some("0".to_string())
    }

    pub fn cell_method(&mut self, method: &str, type_args: &[Ty], values: &[String], result: &Ty, out: Option<&str>, place: &str) -> String {
        let (content_ty, cell) = (&type_args[0], self.value(&format!("load ptr, ptr {}", values[0])));
        let content = self.offset(&cell, CONTENT);
        match method {
            "lock" => {
                self.g.declare("ax_cell_lock", "void", "ptr, ptr");
                self.line(&format!("call void @ax_cell_lock(ptr {cell}, ptr {place})"));
            }
            "unlock" => {
                self.g.declare("ax_cell_unlock", "void", "ptr, i64");
                self.line(&format!("call void @ax_cell_unlock(ptr {cell}, i64 {})", values[1]));
            }
            "sleep" => {
                self.g.declare("ax_cell_sleep", "void", "ptr, i64, ptr");
                self.line(&format!("call void @ax_cell_sleep(ptr {cell}, i64 {}, ptr {})", values[1], values[2]));
            }
            "look" => {
                let (code, env) = self.load_function(&values[1]);
                return self.call_symbol(&code, &[(Mode::Mut, content_ty.clone())], &[content], result, out, Some(&env));
            }
            "address" => return self.value(&format!("ptrtoint ptr {cell} to i64")),
            "take" => return self.hand_over(content_ty, &content, out),
            "put" => self.store(content_ty, &values[1], &content),
            other => unreachable!("the compiler doesn't know Cell.{other}"),
        }
        "0".to_string()
    }

    /// Frees the cell at `%p0` if nothing else refers to it.
    pub fn free_cell(&mut self, content_ty: &Ty) {
        self.g.declare("ax_cell_release", "zeroext i1", "ptr");
        let cell = self.value("load ptr, ptr %p0");
        let last = self.value(&format!("call zeroext i1 @ax_cell_release(ptr {cell})"));
        self.when(&last, |f| {
            let content = f.offset(&cell, CONTENT);
            f.free(&content, content_ty);
            let size = f.cell_size(content_ty);
            f.free_memory(&cell, &size.to_string());
        });
    }

    fn cell_size(&self, content_ty: &Ty) -> u64 {
        (CONTENT + self.size(content_ty)).max(SMALLEST)
    }

    /// Makes `%p0` refer to the same cell as `%p1`.
    pub fn share_cell(&mut self) {
        self.g.declare("ax_cell_share", "void", "ptr");
        let cell = self.value("load ptr, ptr %p1");
        self.line(&format!("call void @ax_cell_share(ptr {cell})"));
        self.line(&format!("store ptr {cell}, ptr %p0"));
    }
}
