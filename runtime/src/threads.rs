//! Threads, and what they share.
//!
//! A cell is memory with a lock in front of it that several values refer to; `Shared`, `Channel` and
//! `Thread` are built on it in `std/thread.ax`. Taking a free lock is one atomic step. Everything that has
//! to wait goes through `WORLD`, which therefore knows when nobody is left who could wake the others: such a
//! program stops with a list of who waits for what, instead of standing still forever.

use crate::local::{self, local};
use crate::memory::ax_alloc;
use crate::panics::{Place, stop};
use crate::program::after_main;
use crate::show::{Piece, text};
use crate::system::{self, Guard, Lock};
use crate::values::Text;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering};

/// What stands in front of a cell's content. The compiler's `threads.rs` knows the size, 32 bytes.
#[repr(C)]
pub struct Cell {
    /// How many values refer to it.
    owners: AtomicI64,
    state: AtomicU32,
    /// The number of the thread that holds the lock.
    holder: AtomicU32,
    /// Threads that sleep until the content changes.
    sleepers: AtomicU32,
    /// The content starts at a multiple of 16.
    _unused: [u32; 3],
}
const _: () = assert!(size_of::<Cell>() == 32);

const FREE: u32 = 0;
const HELD: u32 = 1;
/// Held, and others may be waiting for it.
const WANTED: u32 = 2;
const NOBODY: u32 = 0;
/// Most locks are held so shortly that looking again is faster than going to sleep. Measured, more looks are slower.
const LOOKS: u32 = 10;
/// The stack of a thread, as large as the one of the program itself.
const STACK: usize = 8 * 1024 * 1024;
/// More threads at the same time are a mistake: they would use up the memory and get in each other's way.
const MOST: usize = 5000;
/// Windows takes a longer time for "without an end".
const LONGEST_PAUSE: i64 = 1_000_000_000;
/// How many parts a thread gets of the work that `each` spreads. More parts make up for uneven ones.
const PARTS: i64 = 16;

/// What a thread waits for. `std/thread.ax` uses the first three as numbers.
#[derive(Clone, Copy, PartialEq)]
enum Reason {
    Message,
    Result,
    End,
    Lock,
    Others,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Reason::Message => "waits for a message, but nobody is left who could send one or call `close()`",
            Reason::Result => "waits for a thread to end",
            Reason::End => "started a thread that doesn't end",
            Reason::Lock => "waits for a `Shared` value that another thread is using",
            Reason::Others => "waits for the other threads of this call",
        }
    }
}

struct Waiter {
    address: usize,
    reason: Reason,
    place: Place,
    number: u32,
    counted: bool,
    woken: *const AtomicU32,
}
// SAFETY: the sleeping thread keeps `woken` until it was woken.
unsafe impl Send for Waiter {}

struct World {
    /// Threads that aren't waiting.
    running: usize,
    /// In the order in which they came.
    waiting: Vec<Waiter>,
}

static WORLD: Lock<World> = Lock::new(World { running: 1, waiting: Vec::new() });

fn number() -> u32 {
    // SAFETY: every thread only uses its own data.
    unsafe { (*local()).number }
}

impl World {
    /// Wakes the first thread that waits for this, or all of them, and returns how many it were.
    fn wake(&mut self, address: usize, lock: bool, all: bool) -> u32 {
        let mut count = 0;
        let mut i = 0;
        while i < self.waiting.len() && (all || count == 0) {
            let waiter = &self.waiting[i];
            if waiter.address != address || (waiter.reason == Reason::Lock) != lock {
                i += 1;
                continue;
            }
            let waiter = self.waiting.remove(i);
            self.running += waiter.counted as usize;
            // SAFETY: the thread sleeps until this changes.
            unsafe { (*waiter.woken).store(1, Ordering::Release) };
            system::wake(waiter.woken);
            count += 1;
        }
        count
    }

    /// Every thread waits, so nobody can wake another one any more.
    fn stand_still(&mut self) -> ! {
        self.waiting.sort_unstable_by_key(|w| w.number);
        let mut lines: Vec<(Text, usize)> = Vec::new();
        for waiter in &self.waiting {
            let line = text![waiter.place, " ", waiter.reason.text()];
            match lines.iter_mut().find(|(other, _)| other.text() == line.text()) {
                Some((_, count)) => *count += 1,
                None => lines.push((line, 1)),
            }
        }
        let mut message = text!["every thread waits for another one, so the program stands still"];
        for (line, count) in lines {
            text!["\n  ", line].add_to(&mut message);
            if count > 1 {
                text![" (", count as i64, " threads)"].add_to(&mut message);
            }
        }
        stop(message, self.waiting.first().map(|w| w.place))
    }

    /// The current thread has ended.
    fn leave(&mut self) {
        self.running -= 1;
        if self.running == 0 && !self.waiting.is_empty() {
            self.stand_still();
        }
    }
}

/// Sleeps until another thread calls `wake` for this address.
fn wait(mut world: Guard<World>, address: usize, reason: Reason, place: Place) {
    let me = local();
    // SAFETY: every thread only uses its own data, and lets others only change `woken`.
    let (woken, counted, number) = unsafe { (&(*me).woken, (*me).counted, (*me).number) };
    woken.store(0, Ordering::Relaxed);
    world.waiting.push(Waiter { address, reason, place, number, counted, woken });
    if counted {
        world.running -= 1;
        if world.running == 0 {
            world.stand_still();
        }
    }
    drop(world);
    while woken.load(Ordering::Acquire) == 0 {
        system::wait_while(woken, 0);
    }
}

/// A new cell with this size. The compiler then stores the content behind the head.
#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_new(size: i64) -> *mut Cell {
    let cell = ax_alloc(size).cast::<Cell>();
    let head = Cell { owners: AtomicI64::new(1), state: AtomicU32::new(FREE), holder: AtomicU32::new(NOBODY), sleepers: AtomicU32::new(0), _unused: [0; 3] };
    // SAFETY: the memory is new and large enough.
    unsafe { cell.write(head) };
    cell
}

/// One more value refers to the cell.
#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_share(cell: &Cell) {
    cell.owners.fetch_add(1, Ordering::Relaxed);
}

/// One value less refers to the cell. `true` says that it was the last one, which frees the cell.
#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_release(cell: &Cell) -> bool {
    cell.owners.fetch_sub(1, Ordering::AcqRel) == 1
}

/// Waits a moment for the lock. When others already sleep because of it, one more thread would only be in the way of
/// those that are awake.
fn look_again(cell: &Cell) -> bool {
    for _ in 0..LOOKS {
        core::hint::spin_loop();
        match cell.state.load(Ordering::Relaxed) {
            FREE if cell.state.compare_exchange(FREE, HELD, Ordering::Acquire, Ordering::Relaxed).is_ok() => return true,
            WANTED => return false,
            _ => {}
        }
    }
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_lock(cell: &Cell, place: Place) {
    let me = number();
    let free = || cell.state.compare_exchange(FREE, HELD, Ordering::Acquire, Ordering::Relaxed).is_ok();
    if !free() {
        if cell.holder.load(Ordering::Relaxed) == me {
            stop(text!["this `Shared` value is used inside its own `change`; use the parameter of the closure there"], Some(place));
        }
        if !look_again(cell) {
            loop {
                let (world, address) = (WORLD.lock(), &raw const *cell as usize);
                let others = world.waiting.iter().any(|w| w.address == address && w.reason == Reason::Lock);
                if !others && free() {
                    break;
                }
                // Whoever holds the lock sees `WANTED` when it lets go and then needs `world` to wake someone.
                if cell.state.swap(WANTED, Ordering::Acquire) == FREE {
                    break;
                }
                wait(world, address, Reason::Lock, place);
            }
        }
    }
    cell.holder.store(me, Ordering::Relaxed);
}

/// Lets go of the lock. `wake` is 1 to wake one of the threads that sleep here, and 2 to wake all.
#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_unlock(cell: &Cell, wake: i64) {
    let asleep = wake != 0 && cell.sleepers.load(Ordering::Relaxed) != 0;
    cell.holder.store(NOBODY, Ordering::Relaxed);
    let wanted = cell.state.swap(FREE, Ordering::Release) == WANTED;
    if wanted || asleep {
        let (mut world, address) = (WORLD.lock(), &raw const *cell as usize);
        if wanted {
            world.wake(address, true, false);
        }
        if asleep {
            let woken = world.wake(address, false, wake == 2);
            cell.sleepers.fetch_sub(woken, Ordering::Relaxed);
        }
    }
}

/// Lets go of the lock, sleeps until `ax_cell_unlock` wakes this thread, and takes the lock again.
#[unsafe(no_mangle)]
pub extern "C" fn ax_cell_sleep(cell: &Cell, reason: i64, place: Place) {
    crate::program::flush();
    let (mut world, address) = (WORLD.lock(), &raw const *cell as usize);
    cell.sleepers.fetch_add(1, Ordering::Relaxed);
    cell.holder.store(NOBODY, Ordering::Relaxed);
    if cell.state.swap(FREE, Ordering::Release) == WANTED {
        world.wake(address, true, false);
    }
    let reason = match reason {
        0 => Reason::Message,
        1 => Reason::Result,
        _ => Reason::End,
    };
    wait(world, address, reason, place);
    ax_cell_lock(cell, place);
}

/// A function as a value, see `closures.rs` in the compiler.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Function {
    code: *const u8,
    /// Starts with the address of a table: how to free it, and how to copy it. Null without one.
    env: *mut *const unsafe extern "C" fn(*mut u8),
}
// SAFETY: a closure never changes what it brings along, and what it owns belongs to nobody else.
unsafe impl Send for Function {}
// SAFETY: as above.
unsafe impl Sync for Function {}

impl Function {
    /// # Safety
    /// It must be a function without parameters and without a result, and it must own what it uses.
    unsafe fn run(self) {
        unsafe {
            core::mem::transmute::<*const u8, unsafe extern "C" fn(*mut u8)>(self.code)(self.env.cast());
            if !self.env.is_null() {
                (**self.env)(self.env.cast());
            }
        }
    }
}

/// Starts a thread of the program that runs `work(value)`. `running` already counts it.
fn start(work: extern "system" fn(*mut c_void) -> u32, value: *mut c_void, place: Place) {
    if let Err(error) = system::start_thread(STACK, work, value) {
        stop(text!["no thread can be started (os error ", error as i64, ")"], Some(place));
    }
}

extern "system" fn run(work: *mut c_void) -> u32 {
    local::enter();
    system::prepare_stack();
    // SAFETY: `ax_launch` made it from an `own fn()`, which `start` in `std/thread.ax` passes.
    unsafe { Box::from_raw(work.cast::<Function>()).run() };
    local::leave();
    WORLD.lock().leave();
    0
}

/// Starts a thread that runs `work` and frees it.
#[unsafe(no_mangle)]
pub extern "C" fn ax_launch(work: &Function, place: Place) {
    after_main(finish);
    let mut world = WORLD.lock();
    if world.running + world.waiting.len() >= MOST {
        stop(text![MOST as i64, " threads run at the same time; use `thread.map`, or a few threads that take their work from a channel"], Some(place));
    }
    world.running += 1;
    drop(world);
    start(run, Box::into_raw(Box::new(*work)).cast(), place);
}

/// Called when `main` has returned. Its threads have sent their results, but may still be tidying up.
fn finish() {
    while WORLD.lock().running > 1 {
        system::let_others_run();
    }
}

/// The work of `each`, which lies on the stack of the thread that waits for it.
struct Spread {
    work: Function,
    next: AtomicI64,
    count: i64,
    part: i64,
    /// Threads that aren't done yet.
    left: AtomicUsize,
}

impl Spread {
    fn run(&self) {
        // SAFETY: the compiler passes a `fn(int)`.
        let code = unsafe { core::mem::transmute::<*const u8, unsafe extern "C" fn(i64, *mut u8)>(self.work.code) };
        loop {
            let from = self.next.fetch_add(self.part, Ordering::Relaxed);
            if from >= self.count {
                break;
            }
            for i in from..self.count.min(from + self.part) {
                // SAFETY: as above.
                unsafe { code(i, self.work.env.cast()) };
            }
        }
    }
}

extern "system" fn help(spread: *mut c_void) -> u32 {
    local::enter();
    system::prepare_stack();
    // SAFETY: `ax_each` waits until `left` is 0.
    let spread = unsafe { &*spread.cast::<Spread>() };
    // SAFETY: every thread only uses its own data.
    unsafe { (*local()).spreading = true };
    spread.run();
    local::leave();
    let mut world = WORLD.lock();
    if spread.left.fetch_sub(1, Ordering::Relaxed) == 1 {
        world.wake(&raw const *spread as usize, false, false);
    }
    world.leave();
    0
}

/// Runs `work` with every number from 0 to `count` - 1, on as many threads as the processor can run at once.
#[unsafe(no_mangle)]
pub extern "C" fn ax_each(count: i64, work: &Function, place: Place) {
    let me = local();
    // SAFETY: every thread only uses its own data.
    let threads = if unsafe { (*me).spreading } { 1 } else { system::cores().min(count).max(1) };
    let spread = Spread { work: *work, next: AtomicI64::new(0), count, part: (count / (threads * PARTS)).max(1), left: AtomicUsize::new(threads as usize - 1) };
    if threads == 1 {
        return spread.run();
    }
    after_main(finish);
    WORLD.lock().running += threads as usize - 1;
    for _ in 1..threads {
        start(help, (&raw const spread).cast_mut().cast(), place);
    }
    // SAFETY: as above.
    unsafe { (*me).spreading = true };
    spread.run();
    let world = WORLD.lock();
    if spread.left.load(Ordering::Relaxed) != 0 {
        wait(world, &raw const spread as usize, Reason::Others, place);
    }
    // SAFETY: as above.
    unsafe { (*me).spreading = false };
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_sleep(milliseconds: i64) {
    crate::program::flush();
    let mut left = milliseconds;
    while left > 0 {
        let part = left.min(LONGEST_PAUSE);
        system::pause(part as u32);
        left -= part;
    }
}
