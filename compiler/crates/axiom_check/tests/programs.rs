//! Checks the programs in the root `tests/` folder and the examples of the spec.
//!
//! `tests/errors/*.ax` must give exactly the messages in the `.err` file next to them.
//! Run with `AXIOM_ACCEPT=1` to write the current messages into those files, then read them.

use axiom_check::check;
use axiom_diagnostics::{SourceMap, render_text};
use std::path::{Path, PathBuf};

fn messages(path: &str, text: &str) -> String {
    let mut sources = SourceMap::new();
    let main = sources.add(path, text);
    let folder = tests_folder().join("errors");
    let mut load = |module: &str| {
        let file = format!("{}.ax", module.replace('.', "/"));
        std::fs::read_to_string(folder.join(&file)).ok().map(|text| (file, text.replace("\r\n", "\n")))
    };
    let (_, errors) = check(&mut sources, main, &mut load);
    render_text(&sources, &errors)
}

fn tests_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests")
}

fn programs(folder: &str) -> Vec<(String, String, PathBuf)> {
    let mut found: Vec<_> = std::fs::read_dir(tests_folder().join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "ax"))
        .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n"), path))
        .collect();
    found.sort();
    found
}

#[test]
fn wrong_programs_get_exactly_these_messages() {
    let accept = std::env::var_os("AXIOM_ACCEPT").is_some();
    let mut bad = Vec::new();
    for (name, text, path) in programs("errors") {
        let found = messages(&name, &text);
        let expected = path.with_extension("err");
        if accept {
            std::fs::write(&expected, &found).unwrap();
        } else if std::fs::read_to_string(&expected).unwrap_or_default().replace("\r\n", "\n") != found {
            bad.push(format!("--- {name}\n{found}"));
        }
    }
    assert!(bad.is_empty(), "different messages:\n{}", bad.join("\n"));
}

#[test]
fn right_programs_get_no_messages() {
    for (name, text, _) in programs("run") {
        assert_eq!(messages(&name, &text), "", "in {name}");
    }
}

#[test]
fn the_examples_of_the_spec_are_right() {
    let spec = include_str!("../../../../docs/spec/SPEC.md").replace("\r\n", "\n");
    for (i, rest) in spec.split("```axiom\n").skip(1).enumerate() {
        let mut example = rest.split("```").next().unwrap().to_string();
        if example.contains("List[User]") {
            example += "\nstruct User {\n    name: str\n    age: int\n}\n";
        }
        if !example.contains("fn main()") {
            example += "\nfn main() {\n}\n";
        }
        assert_eq!(messages("spec.ax", &example), "", "in example {}", i + 1);
    }
}

#[test]
fn the_examples_of_the_library_documents_are_right() {
    for (name, document) in [("ui.ax", include_str!("../../../../docs/library/UI.md")), ("net.ax", include_str!("../../../../docs/library/NET.md"))] {
        for (i, rest) in document.replace("\r\n", "\n").split("```axiom\n").skip(1).enumerate() {
            assert_eq!(messages(name, rest.split("```").next().unwrap()), "", "in example {} of {name}", i + 1);
        }
    }
}
