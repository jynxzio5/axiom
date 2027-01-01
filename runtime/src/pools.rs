//! `Pool[T]`: values in numbered slots. An `Id` is the slot's number with its generation in the upper
//! half; removing a value changes the generation, so old ids stop matching.

use crate::memory::{ax_alloc, grow};
use crate::values::List;

#[repr(C)]
pub struct Pool {
    slots: *mut u8,
    /// Slots that were ever used.
    len: i64,
    cap: i64,
    /// Values in the pool.
    count: i64,
    /// The first free slot plus 1, or 0.
    free: u32,
}

/// At the start of every slot, 8 bytes long. The value follows at the offset the compiler chose.
#[repr(C)]
struct Head {
    /// Odd while the slot holds a value.
    generation: u32,
    next_free: u32,
}

impl Pool {
    /// # Safety
    /// `index` must be smaller than `len`, and `size` the size of the pool's slots.
    unsafe fn head<'a>(&self, index: u32, size: i64) -> &'a mut Head {
        unsafe { &mut *self.slots.add(index as usize * size as usize).cast::<Head>() }
    }
}

/// Takes a slot for a new value and returns its id. The compiler then stores the value.
#[unsafe(no_mangle)]
pub extern "C" fn ax_pool_add(pool: &mut Pool, slot_size: i64) -> u64 {
    pool.count += 1;
    // SAFETY: the slot exists or is created first.
    unsafe {
        if pool.free != 0 {
            let index = pool.free - 1;
            let head = pool.head(index, slot_size);
            head.generation += 1;
            let (generation, next) = (head.generation, head.next_free);
            pool.free = next;
            return (generation as u64) << 32 | index as u64;
        }
        if pool.len == pool.cap {
            let cap = (pool.cap * 2).max(4);
            if cap > u32::MAX as i64 {
                crate::panics::stop(crate::show::text!["the pool is too large"], None);
            }
            pool.slots = if pool.cap == 0 { ax_alloc(cap * slot_size) } else { grow(pool.slots, (pool.cap * slot_size) as usize, (cap * slot_size) as usize) };
            pool.cap = cap;
        }
        let index = pool.len as u32;
        pool.len += 1;
        *pool.head(index, slot_size) = Head { generation: 1, next_free: 0 };
        1 << 32 | index as u64
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_pool_contains(pool: &Pool, slot_size: i64, id: u64) -> bool {
    let index = id as u32;
    // SAFETY: the index is checked first.
    (index as i64) < pool.len && unsafe { pool.head(index, slot_size) }.generation == (id >> 32) as u32
}

/// Frees the slot of an id that was checked before. The compiler has taken the value out.
#[unsafe(no_mangle)]
pub extern "C" fn ax_pool_remove(pool: &mut Pool, slot_size: i64, id: u64) {
    let index = id as u32;
    pool.count -= 1;
    // SAFETY: the id is valid.
    let head = unsafe { pool.head(index, slot_size) };
    head.generation = head.generation.wrapping_add(1);
    // A slot that has used up all generations stays empty, so no old id ever matches again.
    if head.generation != 0 {
        head.next_free = core::mem::replace(&mut pool.free, index + 1);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_pool_ids(out: &mut List, pool: &Pool, slot_size: i64) {
    *out = List::EMPTY;
    for index in 0..pool.len as u32 {
        // SAFETY: `index` is below `len`, and the list only gets ids.
        unsafe {
            let generation = pool.head(index, slot_size).generation;
            if generation % 2 == 1 {
                out.push((generation as u64) << 32 | index as u64);
            }
        }
    }
}
