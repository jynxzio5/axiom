//! Damages the test programs at random places. The compiler may never crash, every message needs a
//! place and a fix, and a program without messages has to be valid for LLVM.

#[path = "support/damage.rs"]
mod support;

use axiom_diagnostics::SourceMap;
use std::path::{Path, PathBuf};
use support::{Random, damage};

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else if path.extension().is_some_and(|e| e == "ax") {
            found.push(path);
        }
    }
    found.sort();
}

#[test]
fn damaged_programs_never_crash_the_compiler() {
    let rounds = std::env::var("AXIOM_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(60);
    let mut programs = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests"), &mut programs);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("damaged");
    std::fs::create_dir_all(&folder).unwrap();
    std::thread::scope(|scope| {
        // `AXIOM_ONLY=3` repeats a single program.
        let only: Option<usize> = std::env::var("AXIOM_ONLY").ok().and_then(|n| n.parse().ok());
        for (number, path) in programs.iter().enumerate().filter(|(n, _)| only.is_none_or(|o| o == *n)) {
            let folder = &folder;
            let run = move || {
                let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
                let mut random = Random(0x9E37_79B9_7F4A_7C15 ^ (number as u64 + 1));
                let name = format!("{number}_{}", path.file_stem().unwrap().to_string_lossy());
                for round in 0..rounds {
                    let damaged = damage(&text, &mut random);
                    // Written first, so that the program is there after a crash.
                    let file = folder.join(format!("{name}.ax"));
                    std::fs::write(&file, &damaged).unwrap();
                    let mut sources = SourceMap::new();
                    let main = sources.add("damaged.ax", damaged);
                    let (program, messages) = axiom_check::check(&mut sources, main, &mut |_| None);
                    for message in &messages {
                        assert!(!message.wrong.is_empty() && (!message.fix.is_empty() || !message.edits.is_empty()), "{name}: a message without a fix: {}", message.wrong);
                    }
                    axiom_diagnostics::render_text(&sources, &messages);
                    axiom_diagnostics::render_json(&sources, &messages);
                    if messages.is_empty() {
                        let written = axiom_codegen::emit(&program, &sources, folder).unwrap_or_else(|e| panic!("{name}, round {round}: {e}"));
                        axiom_codegen::compile(&written.units, &folder.join(format!("{name}.obj"))).unwrap_or_else(|e| panic!("{name}, round {round}: {e}"));
                    }
                }
            };
            std::thread::Builder::new().name(path.file_stem().unwrap().to_string_lossy().into_owned()).stack_size(16 << 20).spawn_scoped(scope, run).unwrap();
        }
    });
}
