//! Runs damaged programs that the compiler still accepts: they may print anything or stop with a bug,
//! but never touch freed memory, free twice or leave memory behind.

#[path = "../../axiom_codegen/tests/support/damage.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::{Random, damage};

/// Programs that only print: damaged ones can do no harm.
const PROGRAMS: [&str; 17] = ["memory", "generics", "lists", "structs", "errors", "graph", "plain_data", "texts", "numbers", "closures", "callbacks", "maps", "threads", "fields", "arguments", "constants", "json_values"];
const SECONDS: u64 = 2;

/// Runs a program and returns its exit code, or nothing if it doesn't end.
fn run(program: &Path) -> Option<i32> {
    let mut child = Command::new(program).env("AXIOM_CHECK_MEMORY", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        if start.elapsed() > Duration::from_secs(SECONDS) {
            child.kill().unwrap();
            child.wait().unwrap();
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn accepted_programs_are_memory_safe() {
    let rounds: usize = std::env::var("AXIOM_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(40);
    let status = Command::new(env!("CARGO")).current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).args(["build", "-q", "-p", "axiom_runtime"]).status();
    assert!(cfg!(not(debug_assertions)) || status.unwrap().success());
    let accepted = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for (number, name) in PROGRAMS.iter().enumerate() {
            let accepted = &accepted;
            scope.spawn(move || {
                let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../tests/run/{name}.ax"))).unwrap().replace("\r\n", "\n");
                let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("damaged_runs").join(name);
                std::fs::create_dir_all(&folder).unwrap();
                let seed = std::env::var("AXIOM_SEED").ok().and_then(|r| r.parse().ok()).unwrap_or(0u64);
                let mut random = Random(0xD1B5_4A32_D192_ED03 ^ (number as u64 + 1) ^ seed << 8);
                for round in 0..rounds {
                    let damaged = damage(&text, &mut random);
                    if damaged == text {
                        continue;
                    }
                    let mut sources = axiom_diagnostics::SourceMap::new();
                    let main = sources.add("damaged.ax", damaged.clone());
                    if !axiom_check::check(&mut sources, main, &mut |_| None).1.is_empty() {
                        continue;
                    }
                    std::fs::write(folder.join("damaged.ax"), &damaged).unwrap();
                    let build = Command::new(env!("CARGO_BIN_EXE_axiom")).current_dir(&folder).args(["build", "damaged.ax"]).stderr(Stdio::null()).status().unwrap();
                    assert!(build.success(), "{name}, round {round}: checked without a message, but not built");
                    accepted.fetch_add(1, Ordering::Relaxed);
                    let code = run(&folder.join("build").join("damaged.exe"));
                    if !matches!(code, Some(0 | 101) | None) {
                        std::fs::write(folder.join("unsafe.ax"), &damaged).unwrap();
                        panic!("{name}, round {round}: ended with {code:?}; the program is in {}", folder.join("unsafe.ax").display());
                    }
                }
            });
        }
    });
    println!("{} damaged programs ran", accepted.into_inner());
}
