//! Lists, without knowing what they hold.

use crate::memory::{ax_alloc, ax_free, grow};
use crate::values::List;

/// Makes room for at least one more item.
#[unsafe(no_mangle)]
pub extern "C" fn ax_list_reserve(list: &mut List, item_size: i64) {
    if list.len < list.cap {
        return;
    }
    let cap = (list.cap * 2).max(4);
    let Some(size) = cap.checked_mul(item_size) else { crate::panics::stop("the list is too large", None) };
    list.items = if list.cap == 0 {
        ax_alloc(size)
    } else {
        // SAFETY: a list with a capacity owns its memory.
        unsafe { grow(list.items, size as usize) }
    };
    list.cap = cap;
}

/// Puts the items into a new order: first the one at `order[0]`, and so on.
#[unsafe(no_mangle)]
pub extern "C" fn ax_list_arrange(list: &mut List, order: &List, item_size: i64) {
    if list.len == 0 {
        return;
    }
    let size = item_size as usize;
    let items = ax_alloc(list.cap * item_size);
    // SAFETY: `order` holds every position of the list exactly once.
    unsafe {
        for (to, &from) in order.slice::<i64>().iter().enumerate() {
            std::ptr::copy_nonoverlapping(list.items.add(from as usize * size), items.add(to * size), size);
        }
        ax_free(list.items);
    }
    list.items = items;
}
