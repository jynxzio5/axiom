//! Builds every program in `benchmarks/` in Axiom and in Rust, runs both in turns, and writes a table with the
//! shortest time of each, because everything else on the computer can only make a program slower.
//!
//! `cargo run --release -p axiom_benchmark [name ...]` after `cargo build --release`. Names choose some of them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// How long one program in one language may be measured.
const ENOUGH: Duration = Duration::from_millis(1500);
const FEWEST_RUNS: usize = 3;
const MOST_RUNS: usize = 15;

fn build(command: &mut Command) -> Duration {
    let start = Instant::now();
    let output = command.output().unwrap_or_else(|e| panic!("{command:?} can't be started: {e}"));
    assert!(output.status.success(), "{command:?}\n{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    start.elapsed()
}

fn run(program: &Path) -> (Duration, String) {
    let start = Instant::now();
    let output = Command::new(program).output().unwrap_or_else(|e| panic!("{} can't be started: {e}", program.display()));
    let time = start.elapsed();
    assert!(output.status.success(), "{} failed: {}", program.display(), String::from_utf8_lossy(&output.stderr));
    (time, String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn kilobytes(program: &Path) -> u64 {
    std::fs::metadata(program).map_or(0, |m| m.len() / 1024)
}

fn main() {
    let chosen: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks");
    let axiom = std::env::current_exe().expect("a program knows its path").with_file_name("axiom.exe");
    let mut folders: Vec<PathBuf> = std::fs::read_dir(root).expect("benchmarks/ exists").map(|e| e.expect("a folder can be read").path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    println!("| Task | Axiom | Rust | Axiom needs | Size in KB | Build in ms |\n|---|---|---|---|---|---|");
    for folder in folders {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !chosen.is_empty() && !chosen.contains(&name) {
            continue;
        }
        let out = folder.join("build");
        std::fs::create_dir_all(&out).expect("the folder for the programs can be created");
        let (ours, theirs) = (out.join("main.exe"), out.join("rust.exe"));
        let our_build = build(Command::new(&axiom).arg("build").arg(folder.join("main.ax")));
        // The C runtime is built in, as in Axiom's programs.
        let their_build = build(Command::new("rustc").args(["--edition=2024", "-Copt-level=3", "-Cstrip=symbols", "-Ctarget-feature=+crt-static", "-o"]).arg(&theirs).arg(folder.join("main.rs")));
        let (mut best, mut best_rust) = (Duration::MAX, Duration::MAX);
        let start = Instant::now();
        for i in 0..MOST_RUNS {
            if i >= FEWEST_RUNS && start.elapsed() > 2 * ENOUGH {
                break;
            }
            let ((time, answer), (rust_time, rust_answer)) = (run(&ours), run(&theirs));
            assert_eq!(answer, rust_answer, "{name}: the answers differ");
            (best, best_rust) = (best.min(time), best_rust.min(rust_time));
        }
        let share = 100.0 * best.as_secs_f64() / best_rust.as_secs_f64();
        println!(
            "| {name} | {} ms | {} ms | {share:.0} % | {} / {} | {} / {} |",
            best.as_millis(),
            best_rust.as_millis(),
            kilobytes(&ours),
            kilobytes(&theirs),
            our_build.as_millis(),
            their_build.as_millis()
        );
    }
}
