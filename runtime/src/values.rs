//! How texts and lists look in memory. The compiler's `layout.rs` relies on exactly this.

use crate::memory::ax_alloc;

/// A `List[T]`. `cap` is 0 when the memory belongs to something else: a fixed text or a borrowed part.
#[repr(C)]
pub struct List {
    pub items: *mut u8,
    pub len: i64,
    pub cap: i64,
}

/// A `str`: a list of bytes that are always valid UTF-8.
pub type Text = List;

impl List {
    pub const EMPTY: List = List { items: std::ptr::null_mut(), len: 0, cap: 0 };

    /// # Safety
    /// The list must hold items of type `T`.
    pub unsafe fn slice<T>(&self) -> &[T] {
        if self.len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(self.items.cast(), self.len as usize) } }
    }

    /// The content of a `str`.
    pub fn text(&self) -> &str {
        // SAFETY: a `str` only ever gets valid UTF-8.
        unsafe { std::str::from_utf8_unchecked(self.slice()) }
    }

    /// A new list with a copy of `items`.
    pub fn of<T: Copy>(items: &[T]) -> List {
        if items.is_empty() {
            return List::EMPTY;
        }
        let memory = ax_alloc(size_of_val(items) as i64);
        // SAFETY: the memory is new and large enough.
        unsafe { std::ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), memory, size_of_val(items)) };
        List { items: memory, len: items.len() as i64, cap: items.len() as i64 }
    }

    /// A `List[str]` with a copy of every part.
    pub fn of_texts<'a>(parts: impl Iterator<Item = &'a str>) -> List {
        let mut list = List::EMPTY;
        for part in parts {
            let item = List::of(part.as_bytes());
            crate::lists::ax_list_reserve(&mut list, size_of::<List>() as i64);
            // SAFETY: there is room for one more item.
            unsafe { list.items.cast::<List>().add(list.len as usize).write(item) };
            list.len += 1;
        }
        list
    }
}
