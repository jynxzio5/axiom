//! Memory.
//!
//! Whoever frees a block says how large it is, so nothing stands in front of it. Small blocks come in 44 sizes.
//! Every thread keeps the free ones of each size in a list of its own and needs no lock for them. When it has
//! collected too many, it gives a whole batch to all threads, so that memory also finds its way back when one
//! thread only creates and another one only frees. Large blocks are left to Windows.
//!
//! With `AXIOM_CHECK_MEMORY=1` the program reports what was never freed, freed twice or used after it was freed;
//! the tests run every program like that.

use crate::local::local;
use crate::panics::{report, stop};
use crate::show::text;
use crate::system::{self, Lock};
use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicPtr, AtomicUsize, Ordering};

/// Every block starts at a multiple of this.
const STEP: usize = 16;
/// Up to here there is a size for every step, and from there on four sizes until it has doubled.
const FINE: usize = 256;
const LARGEST: usize = 32 * 1024 + EXTRA;
/// Blocks from 1 KB on are this much larger than a round number. At distances of exactly 4096 bytes, the same
/// positions of many blocks would push each other out of the processor's cache.
const EXTRA: usize = 64;
const WITH_EXTRA: usize = 896;
const SIZES: usize = 44;
/// A batch has about this many bytes ...
const BATCH: usize = 16 * 1024;
/// ... but never more blocks than this, and never fewer than two.
const MOST_IN_BATCH: usize = 256;
const SMALLEST_REGION: usize = 64 * 1024;
const LARGEST_REGION: usize = 4 * 1024 * 1024;

/// A block that nobody uses.
struct Free {
    next: *mut Free,
    /// In the first block of a batch that all threads can take.
    next_batch: *mut Free,
}

#[derive(Clone, Copy)]
struct Bin {
    free: *mut Free,
    /// A whole batch, or null.
    spare: *mut Free,
    /// At least as many as there are in `free`.
    count: usize,
}

/// The free memory of one thread.
pub struct Cache {
    bins: [Bin; SIZES],
    /// Memory that was never used.
    fresh: *mut u8,
    left: usize,
}

struct Shared {
    /// To look without the lock whether there is something.
    first: AtomicPtr<Free>,
    lock: Lock<()>,
}

static SHARED: [Shared; SIZES] = [const { Shared { first: AtomicPtr::new(null_mut()), lock: Lock::new(()) } }; SIZES];
/// How much memory Windows gave for small blocks.
static TAKEN: AtomicUsize = AtomicUsize::new(0);

#[inline(always)]
const fn bin_of(size: usize) -> usize {
    if size <= FINE {
        // A block of 0 bytes gets the smallest size, too.
        return if size == 0 { 0 } else { (size - 1) / STEP };
    }
    let last = if size <= WITH_EXTRA {
        size - 1
    } else if size <= WITH_EXTRA + EXTRA {
        WITH_EXTRA
    } else {
        size - 1 - EXTRA
    };
    let power = last.ilog2() as usize;
    FINE / STEP + (power - 8) * 4 + (last >> (power - 2) & 3)
}

const fn size_of_bin(bin: usize) -> usize {
    if bin < FINE / STEP {
        return (bin + 1) * STEP;
    }
    let rest = bin - FINE / STEP;
    let size = (5 + rest % 4) << (rest / 4 + 6);
    if size <= WITH_EXTRA { size } else { size + EXTRA }
}

const BATCHES: [u16; SIZES] = {
    let mut batches = [0; SIZES];
    let mut bin = 0;
    while bin < SIZES {
        let count = BATCH / size_of_bin(bin);
        batches[bin] = if count > MOST_IN_BATCH { MOST_IN_BATCH } else if count < 2 { 2 } else { count } as u16;
        // Every size belongs to its own bin.
        assert!(bin_of(size_of_bin(bin)) == bin && bin_of(size_of_bin(bin) + 1) == bin + 1);
        bin += 1;
    }
    batches
};

/// How many bytes fit into the block that a program gets for this size. Asking for all of them costs nothing.
#[inline]
pub fn room(size: usize) -> usize {
    if size > LARGEST { size } else { size_of_bin(bin_of(size)) }
}

/// The size of the next block for something that outgrows one of `old` bytes and needs at least `needed`.
pub fn next_size(old: usize, needed: usize) -> usize {
    room(needed.max((old * 2).saturating_sub(if old > WITH_EXTRA { EXTRA } else { 0 })))
}

impl Shared {
    fn give(&self, batch: *mut Free) {
        let _held = self.lock.lock();
        // SAFETY: the batch belongs to nobody else, and every block has room for two addresses.
        unsafe { (*batch).next_batch = self.first.load(Ordering::Relaxed) };
        self.first.store(batch, Ordering::Relaxed);
    }

    fn take(&self) -> *mut Free {
        if self.first.load(Ordering::Relaxed).is_null() {
            return null_mut();
        }
        let _held = self.lock.lock();
        let batch = self.first.load(Ordering::Relaxed);
        if !batch.is_null() {
            // SAFETY: nobody takes it at the same time.
            self.first.store(unsafe { (*batch).next_batch }, Ordering::Relaxed);
        }
        batch
    }
}

impl Cache {
    pub const EMPTY: Cache = Cache { bins: [Bin { free: null_mut(), spare: null_mut(), count: 0 }; SIZES], fresh: null_mut(), left: 0 };

    /// # Safety
    /// The block has the size of this bin, and nobody uses it.
    #[inline(always)]
    unsafe fn put(&mut self, bin: usize, block: *mut u8) {
        let all = &mut self.bins[bin];
        let block = block.cast::<Free>();
        unsafe { (*block).next = all.free };
        all.free = block;
        all.count += 1;
        if all.count >= BATCHES[bin] as usize {
            self.set_aside(bin);
        }
    }

    #[cold]
    fn set_aside(&mut self, bin: usize) {
        let all = &mut self.bins[bin];
        if !all.spare.is_null() {
            SHARED[bin].give(all.spare);
        }
        *all = Bin { free: null_mut(), spare: all.free, count: 0 };
    }

    #[inline(always)]
    fn get(&mut self, bin: usize) -> *mut u8 {
        let all = &mut self.bins[bin];
        let block = all.free;
        if block.is_null() {
            return self.find(bin);
        }
        // SAFETY: a block in the list is free.
        all.free = unsafe { (*block).next };
        all.count -= 1;
        block.cast()
    }

    /// A block when the thread's list is empty, or null without memory.
    #[inline(never)]
    fn find(&mut self, bin: usize) -> *mut u8 {
        let all = &mut self.bins[bin];
        let mut batch = core::mem::replace(&mut all.spare, null_mut());
        if batch.is_null() {
            batch = SHARED[bin].take();
        }
        if !batch.is_null() {
            // SAFETY: as above.
            *all = Bin { free: unsafe { (*batch).next }, spare: null_mut(), count: BATCHES[bin] as usize };
            return batch.cast();
        }
        let size = size_of_bin(bin);
        if self.left < size && !self.add_region() {
            return null_mut();
        }
        let block = self.fresh;
        // SAFETY: that much is left.
        self.fresh = unsafe { block.add(size) };
        self.left -= size;
        block
    }

    /// The more memory a program uses, the more it gets at once.
    fn add_region(&mut self) -> bool {
        let size = (TAKEN.load(Ordering::Relaxed) / 4).next_multiple_of(SMALLEST_REGION).clamp(SMALLEST_REGION, LARGEST_REGION);
        let region = system::new_region(size);
        if region.is_null() {
            return false;
        }
        TAKEN.fetch_add(size, Ordering::Relaxed);
        self.use_up();
        (self.fresh, self.left) = (region, size);
        true
    }

    /// Puts what is left of the fresh memory into the lists, in blocks as large as possible.
    fn use_up(&mut self) {
        while self.left >= STEP {
            let mut bin = bin_of(self.left.min(LARGEST));
            if size_of_bin(bin) > self.left {
                bin -= 1;
            }
            // SAFETY: that much is left.
            unsafe {
                let block = self.fresh;
                self.fresh = block.add(size_of_bin(bin));
                self.left -= size_of_bin(bin);
                self.put(bin, block);
            }
        }
    }

    /// Gives everything to the other threads.
    pub fn give_back(&mut self) {
        self.use_up();
        for (bin, all) in self.bins.iter_mut().enumerate() {
            for batch in [all.free, all.spare] {
                if !batch.is_null() {
                    SHARED[bin].give(batch);
                }
            }
        }
        *self = Cache::EMPTY;
    }
}

/// A block for this many bytes, or null.
#[inline(always)]
fn take(size: usize) -> *mut u8 {
    if size > LARGEST {
        return system::new_block(size);
    }
    // SAFETY: every thread only uses its own cache.
    unsafe { (*local()).cache.get(bin_of(size)) }
}

/// # Safety
/// The block comes from `take` with the same size.
#[inline(always)]
unsafe fn give(block: *mut u8, size: usize) {
    unsafe {
        if size > LARGEST {
            return system::free_block(block);
        }
        (*local()).cache.put(bin_of(size), block);
    }
}

#[cold]
fn out_of_memory(size: usize) -> ! {
    stop(text!["there is no memory for ", size as i64, " more bytes"], None)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_alloc(size: i64) -> *mut u8 {
    let size = size as usize;
    if CHECKING.load(Ordering::Relaxed) {
        return checked_alloc(size);
    }
    let block = take(size);
    if block.is_null() {
        out_of_memory(size);
    }
    block
}

/// # Safety
/// `memory` comes from `ax_alloc` with this size, and isn't used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_free(memory: *mut u8, size: i64) {
    unsafe {
        if CHECKING.load(Ordering::Relaxed) {
            return checked_free(memory, size as usize);
        }
        give(memory, size as usize);
    }
}

/// Makes a block larger and keeps its content.
///
/// # Safety
/// `memory` comes from `ax_alloc` with the size `old`, and isn't used afterwards.
pub unsafe fn grow(memory: *mut u8, old: usize, size: usize) -> *mut u8 {
    unsafe {
        if old > LARGEST && !CHECKING.load(Ordering::Relaxed) {
            let block = system::resize_block(memory, size);
            if block.is_null() {
                out_of_memory(size);
            }
            return block;
        }
        let new = ax_alloc(size as i64);
        core::ptr::copy_nonoverlapping(memory, new, old);
        ax_free(memory, old as i64);
        new
    }
}

/// For the lists and texts that the runtime itself needs. They aren't checked.
struct Runtime;

#[global_allocator]
static RUNTIME: Runtime = Runtime;

// SAFETY: blocks start at multiples of 16, and nothing in the runtime needs more than that.
unsafe impl GlobalAlloc for Runtime {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let block = take(layout.size());
        if block.is_null() {
            out_of_memory(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        unsafe { give(block, layout.size()) };
    }
}

// ---- checks

static CHECKING: AtomicBool = AtomicBool::new(false);
/// How many blocks are in use, and how many bytes they have.
static BLOCKS: AtomicI64 = AtomicI64::new(0);
static BYTES: AtomicI64 = AtomicI64::new(0);

/// In front of every block while the program checks itself. Freed blocks keep it, because nobody gets them again.
struct Head {
    state: usize,
    size: usize,
}

const USED: usize = 0x5553_4544_5553_4544;
const FREED: usize = 0x4652_4545_4652_4545;

pub fn start_checks() {
    CHECKING.store(system::is_checking(), Ordering::Relaxed);
}

fn checked_alloc(size: usize) -> *mut u8 {
    let block = take(size + size_of::<Head>());
    if block.is_null() {
        out_of_memory(size);
    }
    BLOCKS.fetch_add(1, Ordering::Relaxed);
    BYTES.fetch_add(size as i64, Ordering::Relaxed);
    // SAFETY: there is room for the head.
    unsafe {
        block.cast::<Head>().write(Head { state: USED, size });
        // Nobody may rely on what is in new memory.
        block.add(size_of::<Head>()).write_bytes(0xCC, size);
        block.add(size_of::<Head>())
    }
}

/// # Safety
/// As for `ax_free`.
unsafe fn checked_free(memory: *mut u8, size: usize) {
    unsafe {
        let head = memory.sub(size_of::<Head>()).cast::<Head>();
        if (*head).state == FREED {
            report(103, text!["memory: a block was freed twice"]);
        }
        if (*head).state != USED {
            report(103, text!["memory: something was freed that is no block"]);
        }
        if (*head).size != size {
            report(103, text!["memory: a block of ", (*head).size as i64, " bytes was freed as one of ", size as i64]);
        }
        BLOCKS.fetch_sub(1, Ordering::Relaxed);
        BYTES.fetch_sub((*head).size as i64, Ordering::Relaxed);
        (*head).state = FREED;
        // Makes a later use visible: these bytes are no text and no address, and nobody gets them again.
        memory.write_bytes(0xDD, (*head).size);
    }
}

/// Reports blocks that were never freed.
pub fn finish_checks() {
    if CHECKING.load(Ordering::Relaxed) && BLOCKS.load(Ordering::Relaxed) != 0 {
        report(102, text!["memory: ", BLOCKS.load(Ordering::Relaxed), " blocks with ", BYTES.load(Ordering::Relaxed), " bytes were never freed"]);
    }
}

/// Stops if a text is made of freed memory.
#[inline]
pub fn check_text(bytes: &[u8]) {
    if CHECKING.load(Ordering::Relaxed) && core::str::from_utf8(bytes).is_err() {
        report(104, text!["memory: a text was used after it was freed"]);
    }
}
