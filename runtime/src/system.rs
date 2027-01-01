//! Everything the runtime needs from Windows. No other file calls the operating system, so this is the only
//! one to write again for Mac and Linux.

use core::arch::asm;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ops::{Deref, DerefMut};
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AcquireSRWLockExclusive(lock: *mut *mut c_void);
    fn AddVectoredExceptionHandler(first: u32, handler: extern "system" fn(*const *const u32) -> i32) -> *mut c_void;
    fn AttachConsole(process: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, how: u32, flags: u32, template: Handle) -> Handle;
    fn CreateThread(security: *const c_void, stack: usize, start: extern "system" fn(*mut c_void) -> u32, value: *mut c_void, flags: u32, id: *mut u32) -> Handle;
    fn ExitProcess(code: u32) -> !;
    fn FlsAlloc(end: extern "system" fn(*mut c_void)) -> u32;
    fn FlsSetValue(index: u32, value: *mut c_void) -> i32;
    fn FormatMessageW(flags: u32, source: *const c_void, message: u32, language: u32, out: *mut u16, size: u32, values: *const c_void) -> u32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn GetCommandLineW() -> *const u16;
    fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
    fn GetEnvironmentVariableW(name: *const u16, out: *mut u16, size: u32) -> u32;
    fn GetFileInformationByHandleEx(file: Handle, class: i32, out: *mut c_void, size: u32) -> i32;
    fn GetFileSizeEx(file: Handle, size: *mut i64) -> i32;
    fn GetFileType(file: Handle) -> u32;
    fn GetFullPathNameW(name: *const u16, size: u32, out: *mut u16, part: *mut *mut u16) -> u32;
    fn GetLastError() -> u32;
    fn GetProcessHeap() -> Handle;
    fn GetStdHandle(which: u32) -> Handle;
    fn HeapAlloc(heap: Handle, flags: u32, size: usize) -> *mut u8;
    fn HeapFree(heap: Handle, flags: u32, memory: *mut u8) -> i32;
    fn HeapReAlloc(heap: Handle, flags: u32, memory: *mut u8, size: usize) -> *mut u8;
    fn ReadConsoleW(console: Handle, out: *mut u16, size: u32, read: *mut u32, control: *const c_void) -> i32;
    fn ReadFile(file: Handle, out: *mut u8, size: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
    fn ReleaseSRWLockExclusive(lock: *mut *mut c_void);
    fn SetStdHandle(which: u32, handle: Handle) -> i32;
    fn SetThreadStackGuarantee(size: *mut u32) -> i32;
    fn Sleep(milliseconds: u32);
    fn SwitchToThread() -> i32;
    fn TlsAlloc() -> u32;
    fn TryAcquireSRWLockExclusive(lock: *mut *mut c_void) -> u8;
    fn VirtualAlloc(at: *mut u8, size: usize, kind: u32, access: u32) -> *mut u8;
    fn WriteConsoleW(console: Handle, text: *const u16, count: u32, written: *mut u32, reserved: *const c_void) -> i32;
    fn WriteFile(file: Handle, bytes: *const u8, size: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
}

#[link(name = "api-ms-win-core-synch-l1-2-0", kind = "raw-dylib")]
unsafe extern "system" {
    fn WaitOnAddress(at: *const u32, same: *const u32, size: usize, milliseconds: u32) -> i32;
    fn WakeByAddressSingle(at: *const u32);
}

#[link(name = "bcryptprimitives", kind = "raw-dylib")]
unsafe extern "system" {
    fn ProcessPrng(out: *mut u8, size: usize) -> i32;
}

const INPUT: u32 = -10i32 as u32;
const OUTPUT: u32 = -11i32 as u32;
const ERRORS: u32 = -12i32 as u32;
const FOREVER: u32 = u32::MAX;

// ---- start and end

const STACK_OVERFLOW: u32 = 0xC000_00FD;
const NEXT_HANDLER: i32 = 0;

static ON_STACK_OVERFLOW: AtomicUsize = AtomicUsize::new(0);

extern "system" fn on_exception(info: *const *const u32) -> i32 {
    // SAFETY: Windows passes a valid record whose first field is the code.
    if unsafe { **info } == STACK_OVERFLOW {
        // SAFETY: only `on_stack_overflow` stores something there, before this handler exists.
        unsafe { core::mem::transmute::<usize, fn() -> !>(ON_STACK_OVERFLOW.load(Ordering::Relaxed))() };
    }
    NEXT_HANDLER
}

/// Runs `action` when a thread has used up its stack.
pub fn on_stack_overflow(action: fn() -> !) {
    ON_STACK_OVERFLOW.store(action as usize, Ordering::Relaxed);
    // SAFETY: a plain call to Windows.
    unsafe { AddVectoredExceptionHandler(1, on_exception) };
}

/// Keeps some of the current thread's stack free for the message when it is full.
pub fn prepare_stack() {
    let mut reserve = 64 * 1024;
    // SAFETY: a plain call to Windows.
    unsafe { SetThreadStackGuarantee(&mut reserve) };
}

pub fn exit(code: i32) -> ! {
    // SAFETY: a plain call to Windows.
    unsafe { ExitProcess(code as u32) }
}

/// Everything behind the program's name on the command line, as Windows keeps it.
pub fn command_line() -> &'static [u16] {
    // SAFETY: the text ends with a zero and stays as long as the program runs.
    unsafe { units(GetCommandLineW()) }
}

/// # Safety
/// The text ends with a zero.
unsafe fn units<'a>(text: *const u16) -> &'a [u16] {
    let mut len = 0;
    unsafe {
        while *text.add(len) != 0 {
            len += 1;
        }
        core::slice::from_raw_parts(text, len)
    }
}

/// A name for Windows, with its zero at the end.
macro_rules! wide {
    ($text:literal) => {{
        const TEXT: &[u8] = $text.as_bytes();
        const WIDE: [u16; TEXT.len() + 1] = {
            let mut wide = [0; TEXT.len() + 1];
            let mut i = 0;
            while i < TEXT.len() {
                wide[i] = TEXT[i] as u16;
                i += 1;
            }
            wide
        };
        &WIDE
    }};
}

/// Whether the program is to check its own memory.
pub fn is_checking() -> bool {
    // SAFETY: the name ends with a zero, and nothing is written. The result is the room the value needs.
    unsafe { GetEnvironmentVariableW(wide!("AXIOM_CHECK_MEMORY").as_ptr(), null_mut(), 0) != 0 }
}

pub fn random() -> u64 {
    let mut number = 0u64;
    // SAFETY: there is room for 8 bytes. The call never fails.
    unsafe { ProcessPrng((&raw mut number).cast(), size_of::<u64>()) };
    number
}

// ---- memory

const READ_AND_WRITE: u32 = 0x4;
const RESERVE_AND_COMMIT: u32 = 0x3000;

/// Fresh memory in units of 64 KB, or null.
pub fn new_region(size: usize) -> *mut u8 {
    // SAFETY: a plain call to Windows.
    unsafe { VirtualAlloc(null_mut(), size, RESERVE_AND_COMMIT, READ_AND_WRITE) }
}

/// A large block, or null.
pub fn new_block(size: usize) -> *mut u8 {
    // SAFETY: a plain call to Windows.
    unsafe { HeapAlloc(GetProcessHeap(), 0, size) }
}

/// # Safety
/// The block comes from `new_block`.
pub unsafe fn resize_block(block: *mut u8, size: usize) -> *mut u8 {
    unsafe { HeapReAlloc(GetProcessHeap(), 0, block, size) }
}

/// # Safety
/// The block comes from `new_block`.
pub unsafe fn free_block(block: *mut u8) {
    unsafe { HeapFree(GetProcessHeap(), 0, block) };
}

// ---- threads

/// Where a thread's own 64 slots start in the block that Windows keeps for each thread.
const SLOTS: usize = 0x1480;
const SLOT_COUNT: u32 = 64;
/// Only reserve the address space for the stack; it gets memory when it is used.
const STACK_IS_RESERVED: u32 = 0x1_0000;

static SLOT: AtomicUsize = AtomicUsize::new(0);

/// Gives every thread a place for one address. Called once, before everything else.
pub fn prepare_threads() -> bool {
    // SAFETY: a plain call to Windows.
    let slot = unsafe { TlsAlloc() };
    SLOT.store(SLOTS + slot as usize * 8, Ordering::Relaxed);
    slot < SLOT_COUNT
}

/// The address that this thread keeps, at first null.
#[inline(always)]
pub fn own_address() -> *mut c_void {
    let address;
    // SAFETY: reads one of the thread's own slots.
    unsafe { asm!("mov {}, gs:[{}]", out(reg) address, in(reg) SLOT.load(Ordering::Relaxed), options(nostack, readonly, preserves_flags)) };
    address
}

pub fn set_own_address(address: *mut c_void) {
    // SAFETY: writes one of the thread's own slots.
    unsafe { asm!("mov gs:[{}], {}", in(reg) SLOT.load(Ordering::Relaxed), in(reg) address, options(nostack, preserves_flags)) };
}

/// Calls `end` with `address` when the current thread, which C has started, ends.
pub fn at_end_of_thread(address: *mut c_void, end: extern "system" fn(*mut c_void)) {
    static INDEX: Lock<Option<u32>> = Lock::new(None);
    // SAFETY: plain calls to Windows.
    unsafe {
        let index = *INDEX.lock().get_or_insert_with(|| FlsAlloc(end));
        FlsSetValue(index, address);
    }
}

pub fn start_thread(stack: usize, start: extern "system" fn(*mut c_void) -> u32, value: *mut c_void) -> Result<(), u32> {
    // SAFETY: plain calls to Windows. `start` gets what it expects, as the caller makes sure.
    unsafe {
        let thread = CreateThread(null(), stack, start, value, STACK_IS_RESERVED, null_mut());
        if thread.is_null() {
            return Err(GetLastError());
        }
        CloseHandle(thread);
    }
    Ok(())
}

/// How many threads the processor can run at once.
pub fn cores() -> i64 {
    const ALL: u16 = 0xFFFF;
    // SAFETY: a plain call to Windows.
    unsafe { GetActiveProcessorCount(ALL) as i64 }
}

pub fn pause(milliseconds: u32) {
    // SAFETY: a plain call to Windows.
    unsafe { Sleep(milliseconds) };
}

pub fn let_others_run() {
    // SAFETY: a plain call to Windows.
    unsafe { SwitchToThread() };
}

/// Sleeps until the number changes. May also return earlier.
pub fn wait_while(number: &AtomicU32, same: u32) {
    // SAFETY: both addresses are valid.
    unsafe { WaitOnAddress(number.as_ptr(), &same, size_of::<u32>(), FOREVER) };
}

/// Wakes the thread that sleeps because of this number, which may already be gone.
pub fn wake(number: *const AtomicU32) {
    // SAFETY: Windows only compares the address.
    unsafe { WakeByAddressSingle(number.cast()) };
}

/// A value that one thread at a time may use.
pub struct Lock<T> {
    lock: UnsafeCell<*mut c_void>,
    content: UnsafeCell<T>,
}

// SAFETY: the lock lets only one thread at a time use the content.
unsafe impl<T: Send> Sync for Lock<T> {}

pub struct Guard<'a, T>(&'a Lock<T>);

impl<T> Lock<T> {
    pub const fn new(content: T) -> Lock<T> {
        Lock { lock: UnsafeCell::new(null_mut()), content: UnsafeCell::new(content) }
    }

    #[inline]
    pub fn lock(&self) -> Guard<'_, T> {
        // SAFETY: a lock of zeros is a free one.
        unsafe { AcquireSRWLockExclusive(self.lock.get()) };
        Guard(self)
    }

    pub fn try_lock(&self) -> Option<Guard<'_, T>> {
        // SAFETY: as above.
        (unsafe { TryAcquireSRWLockExclusive(self.lock.get()) } != 0).then_some(Guard(self))
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        // SAFETY: a guard only exists while the lock is held.
        unsafe { ReleaseSRWLockExclusive(self.0.lock.get()) };
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: as above.
        unsafe { &*self.0.content.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above.
        unsafe { &mut *self.0.content.get() }
    }
}

// ---- the console, and what the program was connected to instead

fn is_missing(handle: Handle) -> bool {
    handle.is_null() || handle as isize == -1
}

fn is_console(handle: Handle) -> bool {
    let mut mode = 0;
    // SAFETY: a plain call to Windows.
    !is_missing(handle) && unsafe { GetConsoleMode(handle, &mut mode) } != 0
}

/// Terminals such as the one of Git are pipes with a name like `\msys-1888ae32e00d56aa-pty0-to-master`.
fn is_terminal_pipe(handle: Handle) -> bool {
    const PIPE: u32 = 3;
    const NAME: i32 = 2;
    #[repr(C)]
    struct Name {
        bytes: u32,
        units: [u16; 260],
    }
    let mut name = Name { bytes: 0, units: [0; 260] };
    // SAFETY: the structure is the one of this class, with room for 260 units.
    unsafe {
        if is_missing(handle) || GetFileType(handle) != PIPE || GetFileInformationByHandleEx(handle, NAME, (&raw mut name).cast(), size_of::<Name>() as u32) == 0 {
            return false;
        }
    }
    let name = &name.units[..(name.bytes as usize / 2).min(260)];
    let has = |part: &[u8]| name.windows(part.len()).any(|w| w.iter().zip(part).all(|(&a, &b)| a == b as u16));
    (has(b"msys-") || has(b"cygwin-")) && has(b"-pty")
}

/// Whether someone is watching what the program prints.
pub fn is_watched() -> bool {
    // SAFETY: a plain call to Windows.
    let output = unsafe { GetStdHandle(OUTPUT) };
    is_console(output) || is_terminal_pipe(output)
}

fn write(handle: Handle, mut bytes: &[u8]) {
    if is_missing(handle) {
        return;
    }
    if is_console(handle) {
        return write_to_console(handle, bytes);
    }
    while !bytes.is_empty() {
        let mut written = 0;
        // SAFETY: the bytes are valid. Nothing sensible can be done when the reader is gone.
        if unsafe { WriteFile(handle, bytes.as_ptr(), bytes.len().min(1 << 30) as u32, &mut written, null_mut()) } == 0 || written == 0 {
            return;
        }
        bytes = &bytes[written as usize..];
    }
}

/// The console gets UTF-16, because its own idea of bytes depends on the country.
fn write_to_console(console: Handle, bytes: &[u8]) {
    let mut units = [0u16; 2048];
    let mut count = 0;
    let send = |units: &[u16]| {
        let mut rest = units;
        while !rest.is_empty() {
            let mut written = 0;
            // SAFETY: the units are valid.
            if unsafe { WriteConsoleW(console, rest.as_ptr(), rest.len() as u32, &mut written, null()) } == 0 || written == 0 {
                return;
            }
            rest = rest.get(written as usize..).unwrap_or_default();
        }
    };
    // SAFETY: a program only prints texts.
    for unit in unsafe { core::str::from_utf8_unchecked(bytes) }.encode_utf16() {
        // A character of two units must not be cut in half.
        if count + 2 > units.len() && !(0xDC00..0xE000).contains(&unit) {
            send(&units[..count]);
            count = 0;
        }
        units[count] = unit;
        count += 1;
    }
    send(&units[..count]);
}

pub fn write_output(text: &[u8]) {
    // SAFETY: a plain call to Windows.
    write(unsafe { GetStdHandle(OUTPUT) }, text);
}

pub fn write_error(text: &[u8]) {
    // SAFETY: a plain call to Windows.
    write(unsafe { GetStdHandle(ERRORS) }, text);
}

/// Reads what is there, at most as much as fits. The result is how many bytes it were, 0 at the end of the input.
pub fn read_input(bytes: &mut [u8]) -> usize {
    /// Ctrl+Z at the start of a line ends the input.
    const END: u16 = 0x1A;
    // SAFETY: a plain call to Windows.
    let input = unsafe { GetStdHandle(INPUT) };
    let mut read = 0;
    if !is_console(input) {
        // SAFETY: there is room for the bytes.
        let done = unsafe { ReadFile(input, bytes.as_mut_ptr(), bytes.len() as u32, &mut read, null_mut()) } != 0;
        return if done { read as usize } else { 0 };
    }
    // Each unit becomes at most three bytes. One is kept free for the second half of a character.
    let mut units = [0u16; 1024];
    let most = (bytes.len() / 3).min(units.len()) - 1;
    // SAFETY: there is room for the units.
    unsafe {
        if ReadConsoleW(input, units.as_mut_ptr(), most as u32, &mut read, null()) == 0 {
            return 0;
        }
        if read > 0 && (0xD800..0xDC00).contains(&units[read as usize - 1]) {
            let mut more = 0;
            ReadConsoleW(input, units.as_mut_ptr().add(read as usize), 1, &mut more, null());
            read += more;
        }
    }
    let units = &units[..read as usize];
    if units.first() == Some(&END) {
        return 0;
    }
    let mut count = 0;
    for character in char::decode_utf16(units.iter().copied()) {
        count += character.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut bytes[count..]).len();
    }
    count
}

/// Connects a program with a window of its own to the console it was started from, if there is one.
pub fn use_parents_console() {
    const PARENT: u32 = u32::MAX;
    const READ_WRITE: u32 = 0xC000_0000;
    const SHARED: u32 = 3;
    const EXISTING: u32 = 3;
    // SAFETY: plain calls to Windows with a zero-ended name.
    unsafe {
        if is_missing(GetStdHandle(ERRORS)) && AttachConsole(PARENT) != 0 {
            let console = CreateFileW(wide!("CONOUT$").as_ptr(), READ_WRITE, SHARED, null(), EXISTING, 0, null_mut());
            for which in [OUTPUT, ERRORS] {
                if is_missing(GetStdHandle(which)) && !is_missing(console) {
                    SetStdHandle(which, console);
                }
            }
        }
    }
}

/// Whether messages about bugs would get lost.
pub fn has_no_console() -> bool {
    // SAFETY: a plain call to Windows.
    is_missing(unsafe { GetStdHandle(ERRORS) })
}

/// Shows a bug in a window of its own. The text ends with a zero.
pub fn show_bug(text: &[u16]) {
    const ERROR_SIGN: u32 = 0x10;
    // SAFETY: both texts end with a zero.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), wide!("The program has stopped").as_ptr(), ERROR_SIGN) };
}

// ---- files

pub struct File(Handle);

#[derive(Clone, Copy, PartialEq)]
pub enum Access {
    Read,
    Create,
    Append,
}

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: nobody else closes it.
        unsafe { CloseHandle(self.0) };
    }
}

impl File {
    /// Opens the file with this zero-ended name. An error is the number Windows gives it.
    pub fn open(name: &[u16], access: Access) -> Result<File, u32> {
        const ALL_SHARED: u32 = 7;
        const NORMAL: u32 = 0x80;
        // What may be done with it, and how: an existing one, an empty one, or the one that is there or else a new one.
        let (rights, how) = match access {
            Access::Read => (0x8000_0000, 3),
            Access::Create => (0x4000_0000, 2),
            Access::Append => (0x0012_0114, 4),
        };
        // SAFETY: the name ends with a zero.
        let file = unsafe { CreateFileW(name.as_ptr(), rights, ALL_SHARED, null(), how, NORMAL, null_mut()) };
        // SAFETY: a plain call to Windows.
        if is_missing(file) { Err(unsafe { GetLastError() }) } else { Ok(File(file)) }
    }

    pub fn size(&self) -> usize {
        let mut size = 0;
        // SAFETY: a plain call to Windows.
        unsafe { GetFileSizeEx(self.0, &mut size) };
        size as usize
    }

    /// Reads at most `size` bytes to `out`, and 0 at the end.
    ///
    /// # Safety
    /// There is room for that many bytes.
    pub unsafe fn read(&self, out: *mut u8, size: usize) -> Result<usize, u32> {
        let mut read = 0;
        unsafe {
            if ReadFile(self.0, out, size.min(1 << 30) as u32, &mut read, null_mut()) == 0 {
                return Err(GetLastError());
            }
        }
        Ok(read as usize)
    }

    pub fn write(&self, mut bytes: &[u8]) -> Result<(), u32> {
        while !bytes.is_empty() {
            let mut written = 0;
            // SAFETY: the bytes are valid.
            unsafe {
                if WriteFile(self.0, bytes.as_ptr(), bytes.len().min(1 << 30) as u32, &mut written, null_mut()) == 0 {
                    return Err(GetLastError());
                }
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }
}

/// Whether there is a file or a folder with this zero-ended name.
pub fn exists(name: &[u16]) -> bool {
    const ALL_SHARED: u32 = 7;
    const EXISTING: u32 = 3;
    /// Also works for folders.
    const FOLDERS_TOO: u32 = 0x0200_0000;
    /// Nobody else may open it, so it is there.
    const IN_USE: u32 = 32;
    // SAFETY: the name ends with a zero.
    unsafe {
        let file = CreateFileW(name.as_ptr(), 0, ALL_SHARED, null(), EXISTING, FOLDERS_TOO, null_mut());
        if is_missing(file) {
            return GetLastError() == IN_USE;
        }
        CloseHandle(file);
    }
    true
}

/// The whole path of a zero-ended name, written to `out`. The result is its length, or the room it needs.
pub fn full_path(name: &[u16], out: &mut [u16]) -> usize {
    // SAFETY: the name ends with a zero, and Windows writes at most as much as fits.
    unsafe { GetFullPathNameW(name.as_ptr(), out.len() as u32, out.as_mut_ptr(), null_mut()) as usize }
}

/// What Windows says about an error, written to `out`, and how long that is.
pub fn explain(error: u32, out: &mut [u16]) -> usize {
    /// Its own messages, without places for values.
    const FROM_SYSTEM: u32 = 0x1200;
    // SAFETY: Windows writes at most as much as fits.
    unsafe { FormatMessageW(FROM_SYSTEM, null(), error, 0, out.as_mut_ptr(), out.len() as u32, null()) as usize }
}
