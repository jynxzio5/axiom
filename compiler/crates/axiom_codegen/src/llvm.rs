//! LLVM through its C interface, loaded from `LLVM-C.dll` when it is needed.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(path: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(library: Handle, name: *const c_char) -> Handle;
}

/// Also look for other libraries next to this one.
const WITH_ITS_FOLDER: u32 = 0x8;

/// Declares LLVM's functions and finds them in the library.
macro_rules! functions {
    ($($name:ident: fn($($arg:ty),*) $(-> $result:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Llvm { $($name: unsafe extern "C" fn($($arg),*) $(-> $result)?,)* }

        impl Llvm {
            fn load(path: &Path) -> Result<Llvm, String> {
                use std::os::windows::ffi::OsStrExt;
                let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: the path ends with a zero.
                let library = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), WITH_ITS_FOLDER) };
                if library.is_null() {
                    return Err(format!("{} can't be loaded: {}", path.display(), std::io::Error::last_os_error()));
                }
                Ok(Llvm { $($name: {
                    let name = concat!(stringify!($name), "\0");
                    // SAFETY: the name ends with a zero.
                    let found = unsafe { GetProcAddress(library, name.as_ptr().cast()) };
                    if found.is_null() {
                        return Err(format!("{} has no function {}", path.display(), stringify!($name)));
                    }
                    // SAFETY: the types are those of LLVM's header files.
                    unsafe { std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) $(-> $result)?>(found) }
                },)* })
            }
        }
    };
}

functions! {
    LLVMInitializeX86TargetInfo: fn();
    LLVMInitializeX86Target: fn();
    LLVMInitializeX86TargetMC: fn();
    LLVMInitializeX86AsmPrinter: fn();
    LLVMContextCreate: fn() -> Handle;
    LLVMCreateMemoryBufferWithMemoryRangeCopy: fn(*const c_char, usize, *const c_char) -> Handle;
    LLVMParseIRInContext: fn(Handle, Handle, *mut Handle, *mut *mut c_char) -> c_int;
    LLVMVerifyModule: fn(Handle, c_int, *mut *mut c_char) -> c_int;
    LLVMGetTargetFromTriple: fn(*const c_char, *mut Handle, *mut *mut c_char) -> c_int;
    LLVMCreateTargetMachine: fn(Handle, *const c_char, *const c_char, *const c_char, c_int, c_int, c_int) -> Handle;
    LLVMCreateTargetDataLayout: fn(Handle) -> Handle;
    LLVMSetModuleDataLayout: fn(Handle, Handle);
    LLVMCreatePassBuilderOptions: fn() -> Handle;
    LLVMRunPasses: fn(Handle, *const c_char, Handle, Handle) -> Handle;
    LLVMGetErrorMessage: fn(Handle) -> *mut c_char;
    LLVMTargetMachineEmitToFile: fn(Handle, Handle, *const c_char, c_int, *mut *mut c_char) -> c_int;
}

const TRIPLE: &CStr = c"x86_64-pc-windows-msvc";
/// Every 64-bit processor since about 2009.
const PROCESSOR: &CStr = c"x86-64-v2";
const PASSES: &CStr = c"default<O2>";

const OPTIMISE: c_int = 2;
const RELOCATABLE: c_int = 2;
const DEFAULT_MODEL: c_int = 0;
const RETURN_STATUS: c_int = 2;
const OBJECT_FILE: c_int = 1;

/// The folder of the LLVM installation: `AXIOM_LLVM`, or the newest one in the user's programs.
pub fn llvm_folder() -> Result<PathBuf, String> {
    if let Some(folder) = std::env::var_os("AXIOM_LLVM") {
        return Ok(PathBuf::from(folder));
    }
    let mut places = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let folder = PathBuf::from(local).join("Programs").join("LLVM");
        places.extend(std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()));
        places.sort();
        places.reverse();
    }
    places.push(PathBuf::from("C:\\Program Files\\LLVM"));
    let found = places.into_iter().find(|p| p.join("bin").join("LLVM-C.dll").is_file());
    found.ok_or_else(|| "LLVM is missing; install it from https://github.com/llvm/llvm-project/releases, or set AXIOM_LLVM to its folder".to_string())
}

fn message(text: *mut c_char) -> String {
    // SAFETY: LLVM returns a zero-ended text or null.
    if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

/// LLVM goes deep into large functions.
const STACK: usize = 64 * 1024 * 1024;

/// Checks and optimises units of LLVM IR, as many at the same time as the processor can, and writes an object file for
/// each. Returns their paths.
pub fn compile(units: &[String], objects: &Path) -> Result<Vec<PathBuf>, String> {
    let llvm = Llvm::load(&llvm_folder()?.join("bin").join("LLVM-C.dll"))?;
    // SAFETY: LLVM's functions are called as its documentation describes.
    unsafe {
        (llvm.LLVMInitializeX86TargetInfo)();
        (llvm.LLVMInitializeX86Target)();
        (llvm.LLVMInitializeX86TargetMC)();
        (llvm.LLVMInitializeX86AsmPrinter)();
    }
    let paths: Vec<PathBuf> = (0..units.len()).map(|i| if i == 0 { objects.to_path_buf() } else { objects.with_extension(format!("{i}.obj")) }).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some((unit, path)) = { let i = next.fetch_add(1, Ordering::Relaxed); units.get(i).zip(paths.get(i)) } {
            compile_unit(&llvm, unit, path)?;
        }
        Ok(())
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(units.len());
    let results: Vec<Result<(), String>> = std::thread::scope(|scope| {
        let started: Vec<_> = (0..threads).map(|_| std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work)).collect();
        started.into_iter().map(|thread| thread.map_err(|e| format!("no thread can be started: {e}"))?.join().map_err(|_| "LLVM has stopped".to_string())?).collect()
    });
    results.into_iter().collect::<Result<(), String>>()?;
    Ok(paths)
}

fn compile_unit(llvm: &Llvm, ir: &str, object: &Path) -> Result<(), String> {
    let object = CString::new(object.to_string_lossy().into_owned()).map_err(|_| "the path contains a zero".to_string())?;
    let mut error = null_mut();
    // SAFETY: LLVM's functions are called as its documentation describes, and every unit has a context of its own.
    // Nothing is given back, because the compiler ends right after this.
    unsafe {
        let context = (llvm.LLVMContextCreate)();
        let buffer = (llvm.LLVMCreateMemoryBufferWithMemoryRangeCopy)(ir.as_ptr().cast(), ir.len(), c"program".as_ptr());
        let mut module = null_mut();
        if (llvm.LLVMParseIRInContext)(context, buffer, &mut module, &mut error) != 0 {
            return Err(format!("LLVM can't read the program: {}", message(error)));
        }
        if (llvm.LLVMVerifyModule)(module, RETURN_STATUS, &mut error) != 0 {
            return Err(format!("LLVM found a mistake: {}", message(error)));
        }
        let mut target = null_mut();
        if (llvm.LLVMGetTargetFromTriple)(TRIPLE.as_ptr(), &mut target, &mut error) != 0 {
            return Err(message(error));
        }
        let machine = (llvm.LLVMCreateTargetMachine)(target, TRIPLE.as_ptr(), PROCESSOR.as_ptr(), c"".as_ptr(), OPTIMISE, RELOCATABLE, DEFAULT_MODEL);
        (llvm.LLVMSetModuleDataLayout)(module, (llvm.LLVMCreateTargetDataLayout)(machine));
        let failed = (llvm.LLVMRunPasses)(module, PASSES.as_ptr(), machine, (llvm.LLVMCreatePassBuilderOptions)());
        if !failed.is_null() {
            return Err(message((llvm.LLVMGetErrorMessage)(failed)));
        }
        if (llvm.LLVMTargetMachineEmitToFile)(machine, module, object.as_ptr(), OBJECT_FILE, &mut error) != 0 {
            return Err(message(error));
        }
    }
    Ok(())
}
