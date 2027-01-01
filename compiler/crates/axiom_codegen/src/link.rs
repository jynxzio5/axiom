//! Joins the object file with the runtime and the C libraries into an `.exe`, with LLVM's linker.

use crate::llvm_folder;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct LinkInput<'a> {
    pub object: &'a Path,
    pub output: &'a Path,
    /// `axiom_runtime.lib`
    pub runtime: &'a Path,
    /// The names in `extern "..."`.
    pub libraries: &'a BTreeSet<String>,
    /// The program's own `lib` folder, searched before the system's.
    pub own_libraries: PathBuf,
}

/// What the runtime needs from Windows.
const SYSTEM: [&str; 5] = ["kernel32.lib", "ntdll.lib", "userenv.lib", "ws2_32.lib", "dbghelp.lib"];
/// `extern "c"` is the C standard library, which is always there.
const C_LIBRARY: &str = "c";
/// The stack for a program's calls: 8 MB.
const STACK: &str = "/stack:8388608";

pub fn link(input: &LinkInput) -> Result<(), String> {
    let mut command = Command::new(llvm_folder()?.join("bin").join("lld-link.exe"));
    command.args(["/nologo", "/subsystem:console", "/defaultlib:libcmt", "/opt:ref", "/opt:icf", "/incremental:no", "/errorlimit:20", STACK]);
    command.arg(format!("/out:{}", input.output.display()));
    command.arg(format!("/libpath:{}", input.own_libraries.display()));
    command.arg(input.object).arg(input.runtime).args(SYSTEM);
    command.args(input.libraries.iter().filter(|l| *l != C_LIBRARY).map(|l| format!("{l}.lib")));
    let result = command.output().map_err(|e| format!("the linker can't be started: {e}"))?;
    if result.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&result.stderr).into_owned() + &String::from_utf8_lossy(&result.stdout);
    Err(explain(&text, input))
}

/// Turns the linker's messages into what to do about them.
fn explain(text: &str, input: &LinkInput) -> String {
    let lib = input.own_libraries.display();
    let after = |line: &str, word: &str| line.split_once(word).map(|(_, rest)| rest.trim().trim_matches('\'').to_string());
    let mut messages = Vec::new();
    for line in text.lines() {
        if let Some(name) = after(line, "could not open ") {
            let name = name.split('\'').next().unwrap_or_default().trim_end_matches(':').to_string();
            messages.push(format!("there is no library {name}; put it into {lib}, or correct the name in `extern`"));
        } else if let Some(name) = after(line, "undefined symbol: ") {
            messages.push(format!("no library has a C function `{name}`; correct its name, or the library's name in `extern`"));
        } else if line.contains("failed to write output") || line.contains("permission denied") {
            messages.push(format!("{} can't be written; close the program if it is still running", input.output.display()));
        }
    }
    if messages.is_empty() { format!("the linker failed: {}", text.trim()) } else { messages.join("\n") }
}
