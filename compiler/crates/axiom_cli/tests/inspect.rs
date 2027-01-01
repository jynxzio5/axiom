//! `axiom inspect` and `axiom source`, as editors use them.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn axiom(args: &[&str], sent: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_axiom")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(sent).unwrap();
    child.wait_with_output().unwrap()
}

fn sent(files: &[(&str, &str)]) -> Vec<u8> {
    files.iter().map(|(path, text)| format!("{path}\n{}\n{text}", text.len())).collect::<String>().into_bytes()
}

fn inspect(files: &[(&str, &str)], place: Option<&str>) -> String {
    let output = axiom(&["inspect", files[0].0].into_iter().chain(place).collect::<Vec<_>>(), &sent(files));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

/// What fits where the `|` stands.
fn fitting(text: &str) -> Vec<String> {
    let at = text.find('|').unwrap();
    let (line, column) = (text[..at].matches('\n').count() + 1, text[..at].rsplit('\n').next().unwrap().chars().count() + 1);
    let answer = inspect(&[("C:/nowhere/program.ax", &text.replacen('|', "", 1))], Some(&format!("{line}:{column}")));
    let list = answer.split_once("\"fitting\":[").unwrap().1;
    list.split("[\"").skip(1).map(|item| item.split_once('"').unwrap().0.to_string()).collect()
}

/// The same inside `main` of a program with a few types.
fn fitting_in_main(line: &str) -> Vec<String> {
    let head = "use std.json\n\nenum Shape {\n    Circle(float)\n    Nothing\n}\n\nstruct User {\n    name: str\n    age: int\n\n    fn greet(self) {\n    }\n}\n\n";
    fitting(&format!("{head}fn main() {{\n    let user = User(name: \"é😀\", age: 3)\n    let maybe = [1].get(0)\n{line}\n}}\n"))
}

#[test]
fn members_fit_behind_a_point() {
    let members = ["age", "clone", "greet", "name"];
    for line in ["    user.|", "    user.na|", "    user.|name", "    if user.|", "    if user.| {\n    }", "    let x = \"é😀 {user.|}\"", "    print(user.|)", "    while 1 < user.|", "    for x in user.|"] {
        assert_eq!(fitting_in_main(line), members, "{line}");
    }
    assert!(fitting_in_main("    if user.name.repeat(2).|").contains(&"to_upper".to_string()));
    assert!(fitting_in_main("    if \"a b\".split(\" \")[0].|").contains(&"to_upper".to_string()));
    assert_eq!(fitting_in_main("    json.|"), ["Error", "Value", "parse"]);
    assert_eq!(fitting_in_main("    let x = Shape.|"), ["Circle", "Nothing"]);
}

#[test]
fn only_what_makes_sense_fits() {
    assert_eq!(fitting_in_main("    let other = User(|)"), ["age: ", "name: "]);
    assert_eq!(fitting_in_main("    let other = User(name: \"x\", |)"), ["age: "]);
    assert_eq!(fitting_in_main("    match maybe {\n        |\n    }"), ["_", "none", "some"]);
    assert_eq!(fitting_in_main("    match maybe {\n        none => print(\"\")\n        so|\n    }"), ["_", "none", "some"]);
    for line in ["    // user.|", "    print(\"user.|\")", "    unknown.|"] {
        assert!(fitting_in_main(line).is_empty(), "{line}");
    }
    let scope = fitting_in_main("    |");
    assert!(["user", "maybe", "json", "User", "print", "main", "some", "while", "int"].iter().all(|n| scope.contains(&n.to_string())), "{scope:?}");
    assert!(!scope.contains(&"Show".to_string()), "an interface is no value");
    let types = fitting("fn f[T](x: |) {\n}\n");
    assert!(["T", "int", "List", "Map"].iter().all(|n| types.contains(&n.to_string())) && !types.contains(&"print".to_string()), "{types:?}");
    assert_eq!(fitting("fn f[T: |](x: T) {\n}\n"), ["Hash", "Order", "Show"]);
    assert_eq!(fitting("use std.|\n"), ["env", "fs", "http", "io", "json", "net", "process", "thread", "ui", "unicode"]);
    assert!(fitting("|\n").contains(&"struct".to_string()));
}

/// A module has no `main`, its program lies above it, and what is open in the editor counts as it is there.
#[test]
fn modules_are_seen_as_parts_of_a_program() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("inspect");
    std::fs::create_dir_all(folder.join("parts")).unwrap();
    std::fs::write(folder.join("base.ax"), "pub fn one() -> int {\n    return 1\n}\n").unwrap();
    let path = |name: &str| folder.join(name).display().to_string().replace('\\', "/");
    let module = "use base\n\npub fn two() -> int {\n    return base.one() + base.one()\n}\n";
    let answer = inspect(&[(&path("parts/sums.ax"), module)], None);
    assert!(answer.starts_with("{\"problems\":[],"), "{answer}");
    assert!(answer.contains("\"text\":\"fn one() -> int\"") && answer.contains("base.ax"), "{answer}");
    let changed = "pub fn one() -> str {\n    return \"1\"\n}\n";
    let answer = inspect(&[(&path("parts/sums.ax"), module), (&path("base.ax"), changed)], None);
    assert!(answer.contains("\"text\":\"fn one() -> str\"") && !answer.starts_with("{\"problems\":[],"), "{answer}");
}

#[test]
fn files_of_the_library_can_be_edited() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap().display().to_string().trim_start_matches(r"\\?\").replace('\\', "/");
    for file in ["std/prelude.ax", "std/json.ax", "packages/ui/window.ax"] {
        let text = std::fs::read_to_string(format!("{root}/{file}")).unwrap();
        let path = format!("{root}/{file}");
        let answer = inspect(&[(&path, &text)], None);
        assert!(answer.starts_with("{\"problems\":[],") && answer.contains(&format!("\"files\":[{{\"file\":\"{path}\"")), "{file}: {}", &answer[..300]);
        let answer = inspect(&[(&path, &format!("{text}\nfn wrong() -> int {{\n}}\n"))], None);
        assert!(answer.starts_with("{\"problems\":[{\"code\":\"missing-return\"") && answer.contains(&path), "{file}: {}", &answer[..300]);
    }
}

#[test]
fn a_broken_library_doesnt_stop_the_editor() {
    let prelude = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std/prelude.ax")).unwrap();
    let answer = inspect(&[("std/prelude.ax", &prelude.replace("pub enum Option[T]", "pub enum Opton[T]"))], None);
    assert!(answer.starts_with("{\"problems\":[{\"code\":\"internal\""), "{}", &answer[..300]);
    let answer = inspect(&[("std/prelude.ax", &prelude.replace("pub enum Option[T] {", "pub enum Option[T"))], None);
    assert!(answer.starts_with("{\"problems\":[{\"code\":\"syntax\""), "{}", &answer[..300]);
}

#[test]
fn the_library_can_be_read() {
    let output = axiom(&["source", "std.json"], b"");
    assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("pub fn parse(text: str)"));
    for (args, sent) in [(vec!["source", "json"], &b""[..]), (vec!["source", "std.nothing"], b""), (vec!["inspect", "a.ax"], b"a.ax\n9\nshort"), (vec!["inspect", "a.ax"], b"a.ax"), (vec!["inspect", "a.ax", "9:1"], b"a.ax\n1\n\n")] {
        let output = axiom(&args, sent);
        assert!(output.status.code() == Some(1) && String::from_utf8_lossy(&output.stderr).starts_with("error: "), "{args:?}");
    }
    assert_eq!(axiom(&["inspect", "a.ax", "here"], b"").status.code(), Some(2));
}
