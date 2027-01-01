//! What editors are told about the names of a program.

#[path = "../../axiom_codegen/tests/support/damage.rs"]
mod support;

use axiom_check::names::{CURSOR, Inspection};
use axiom_diagnostics::{Diagnostic, FileId, SourceMap, render_text};
use axiom_lexer::{TextPart, Token, TokenKind};
use std::path::{Path, PathBuf};
use support::{Random, damage};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|text| text.replace("\r\n", "\n"))
}

fn axiom_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        if entry.is_dir() {
            axiom_files(&entry, found);
        } else if entry.extension().is_some_and(|e| e == "ax") {
            found.push(entry);
        }
    }
}

/// Inspects a program, or a file of the library by its path in there.
fn inspect(path: &str, text: &str, folder: &Path) -> (SourceMap, FileId, Inspection, Vec<Diagnostic>) {
    let mut sources = SourceMap::new();
    let mut load = |module: &str| {
        let path = folder.join(format!("{}.ax", module.replace('.', "/")));
        read(&path).map(|text| (path.display().to_string(), text))
    };
    let (main, library) = match axiom_check::library_module_at(path) {
        Some("prelude") => (sources.add("", "fn main() {\n}\n"), vec![(path.to_string(), text.to_string())]),
        Some(module) => (sources.add("", format!("use std.{}\nfn main() {{\n}}\n", axiom_check::way_to_library_module(module))), vec![(path.to_string(), text.to_string())]),
        None => (sources.add(path, text), Vec::new()),
    };
    let (inspection, messages) = axiom_check::inspect(&mut sources, main, path, library, &mut load);
    let open = (0..).map(FileId).find(|id| sources.get(*id).path == path).unwrap();
    (sources, open, inspection, messages)
}

fn names_in<'t>(tokens: &'t [Token], found: &mut Vec<&'t Token>) {
    for token in tokens {
        match &token.kind {
            TokenKind::Name(name) if !matches!(name.as_str(), "from" | "builtin" | "_") => found.push(token),
            TokenKind::Text(parts) => parts.iter().for_each(|p| if let TextPart::Value(tokens) = p { names_in(tokens, found) }),
            _ => {}
        }
    }
}

#[test]
fn every_name_means_something() {
    let mut files = Vec::new();
    for folder in ["std", "packages", "examples", "benchmarks", "tests/run"] {
        axiom_files(&root().join(folder), &mut files);
    }
    let mut count = 0;
    for file in files {
        let text = read(&file).unwrap();
        let inside = file.strip_prefix(root()).unwrap().display().to_string().replace('\\', "/");
        // The modules of a program are seen through its main file.
        if axiom_check::library_module_at(&inside).is_none() && !text.contains("\nfn main()") {
            continue;
        }
        let (sources, open, inspection, messages) = inspect(&inside, &text, file.parent().unwrap());
        assert!(messages.is_empty(), "{inside}: {}", render_text(&sources, &messages));
        let (tokens, _) = axiom_lexer::lex(&sources, open);
        let mut names = Vec::new();
        names_in(&tokens, &mut names);
        for name in names {
            let meaning = inspection.names.iter().find(|(span, _)| span.file == open && span.start <= name.span.start && span.end >= name.span.end);
            let Some((_, number)) = meaning else { panic!("{inside}:{}: nobody knows what `{}` means", sources.start_of(name.span), sources.text(name.span)) };
            let declaration = &inspection.declarations[*number];
            assert!(declaration.kind == "module" || declaration.name == sources.text(name.span), "{inside}:{}: `{}` is taken for `{}`", sources.start_of(name.span), sources.text(name.span), declaration.name);
            count += 1;
        }
    }
    assert!(count > 10_000, "only {count} names");
}

#[test]
fn editors_get_the_same_messages() {
    let folder = root().join("tests/errors");
    for path in std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "ax")) {
        let text = read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut sources = SourceMap::new();
        let main = sources.add(&name, &text);
        let (_, expected) = axiom_check::check(&mut sources, main, &mut |module| read(&folder.join(format!("{}.ax", module.replace('.', "/")))).map(|text| (module.to_string(), text)));
        let (others, _, _, found) = inspect(&name, &text, &folder);
        // Only the paths of modules are written differently here.
        let all = |sources: &SourceMap, messages: &[Diagnostic]| messages.iter().map(|m| (sources.range(m.span), m.code, m.wrong.replace(&folder.display().to_string(), ""), m.edits.len())).collect::<Vec<_>>();
        assert_eq!(all(&sources, &expected), all(&others, &found), "{name}");
    }
}

#[test]
fn unfinished_programs_are_no_problem() {
    let rounds: usize = std::env::var("AXIOM_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(40);
    let mut files = Vec::new();
    axiom_files(&root().join("tests/run"), &mut files);
    axiom_files(&root().join("std"), &mut files);
    // Without its prelude the compiler can't work; `axiom inspect` has an answer for that.
    files.retain(|f| (f.parent().unwrap().ends_with("run") || f.parent().unwrap().ends_with("std")) && !f.ends_with("prelude.ax"));
    std::thread::scope(|scope| {
        for (number, files) in files.chunks(files.len().div_ceil(4)).enumerate() {
            scope.spawn(move || {
                let mut random = Random(0x9E37_79B9_7F4A_7C15 ^ (number as u64 + 1));
                for file in files {
                    let text = read(file).unwrap();
                    let inside = file.strip_prefix(root()).unwrap().display().to_string().replace('\\', "/");
                    for _ in 0..rounds {
                        let mut damaged = damage(&text, &mut random);
                        inspect(&inside, &damaged, file.parent().unwrap());
                        // The same while somebody types.
                        let mut at = random.below(damaged.len() + 1);
                        while !damaged.is_char_boundary(at) {
                            at -= 1;
                        }
                        damaged.insert_str(at, &[CURSOR.to_string(), format!(".{CURSOR}"), format!(" {CURSOR} ")][random.below(3)]);
                        inspect(&inside, &damaged, file.parent().unwrap());
                    }
                }
            });
        }
    });
}
