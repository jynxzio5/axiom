//! Lists, without knowing what they hold.

use crate::memory::{ax_alloc, grow, next_size};
use crate::panics::stop;
use crate::show::text;
use crate::values::List;

/// A new list has room for this many items at least.
const FEWEST: i64 = 4;

/// Makes room for at least one more item.
#[unsafe(no_mangle)]
pub extern "C" fn ax_list_reserve(list: &mut List, item_size: i64) {
    if list.len < list.cap {
        return;
    }
    let Some(size) = (list.len + 1).max(FEWEST).checked_mul(item_size) else { stop(text!["the list is too large"], None) };
    let cap = next_size((list.cap * item_size) as usize, size as usize) as i64 / item_size;
    list.items = if list.cap == 0 {
        ax_alloc(cap * item_size)
    } else {
        // SAFETY: a list with a capacity owns its memory.
        unsafe { grow(list.items, (list.cap * item_size) as usize, (cap * item_size) as usize) }
    };
    list.cap = cap;
}

/// Gives an empty list memory for exactly `count` items.
#[unsafe(no_mangle)]
pub extern "C" fn ax_list_room(list: &mut List, item_size: i64, count: i64) {
    if count > 0 {
        let Some(size) = count.checked_mul(item_size) else { stop(text!["the list is too large"], None) };
        *list = List { items: ax_alloc(size), len: 0, cap: count };
    }
}
