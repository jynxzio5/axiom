//! Builds and runs whole programs from the root `tests/` folder.
//!
//! - `tests/run/*.ax` must print exactly what the `.out` file says, and free all memory. A program of
//!   several files is a folder with a `main.ax`. An `.in` file is what the user types.
//! - C files in a program's `lib` folder become a library there, built with LLVM's own C compiler.
//! - `tests/stops/*.ax` get the numbers 1, 2, 3 ... as their argument until they end without a bug;
//!   every message must be in the `.err` file. `AXIOM_ACCEPT=1` writes the current messages there.
//! - Every folder in `examples/` must build, and give the answers listed below.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;

const BUG: i32 = 101;

fn tests_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests")
}

/// The runtime has to be next to the command. `cargo test` alone doesn't put it there.
fn build_runtime() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut command = Command::new(env!("CARGO"));
        command.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).args(["build", "-q", "-p", "axiom_runtime"]);
        if !cfg!(debug_assertions) {
            command.arg("--release");
        }
        assert!(command.status().unwrap().success());
    });
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_folder(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

fn build_c_libraries(folder: &Path) {
    for path in std::fs::read_dir(folder).into_iter().flatten().map(|e| e.unwrap().path()) {
        if path.extension().is_some_and(|e| e == "c") {
            let clang = axiom_codegen::llvm_folder().unwrap().join("bin").join("clang.exe");
            let status = Command::new(clang).arg("-shared").arg(&path).arg("-o").arg(path.with_extension("dll")).status().unwrap();
            assert!(status.success());
        }
    }
}

/// Copies the program to the folder for build output, so that the sources stay clean, and builds it.
fn build(path: &Path, kind: &str) -> Result<PathBuf, String> {
    let several = path.file_name().unwrap() == "main.ax";
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let place = if several { path.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned() } else { name.clone() };
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(kind).join(place);
    let file = format!("{name}.ax");
    if several {
        copy_folder(path.parent().unwrap(), &folder);
        build_c_libraries(&folder.join("lib"));
    } else {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(path, folder.join(&file)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_axiom")).current_dir(&folder).env("AXIOM_KEEP_IR", "1").args(["build", &file]).output().unwrap();
    if output.status.success() { Ok(folder.join("build").join(format!("{name}.exe"))) } else { Err(text(&output.stderr)) }
}

fn run(program: &Path, args: &[String], input: &Path) -> Output {
    let input = std::fs::File::open(input).map_or(Stdio::null(), Stdio::from);
    Command::new(program).current_dir(program.parent().unwrap()).env("AXIOM_CHECK_MEMORY", "1").args(args).stdin(input).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn programs(kind: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(tests_folder().join(kind)).unwrap().map(|entry| entry.unwrap().path());
    files.map(|path| if path.is_dir() { path.join("main.ax") } else { path }).filter(|path| path.extension().is_some_and(|e| e == "ax") && path.is_file()).collect()
}

/// Runs `test` for every program, several at once, and collects what went wrong.
fn all(kind: &str, test: impl Fn(&Path) -> Result<(), String> + Sync) {
    build_runtime();
    let left = Mutex::new(programs(kind));
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let Some(path) = left.lock().unwrap().pop() else { break };
                    if let Err(problem) = test(&path) {
                        wrong.lock().unwrap().push(format!("--- {}\n{problem}", path.strip_prefix(tests_folder()).unwrap().display()));
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn programs_print_what_they_should() {
    all("run", |path| {
        let output = run(&build(path, "run")?, &[], &path.with_extension("in"));
        let expected = std::fs::read_to_string(path.with_extension("out")).unwrap_or_default().replace("\r\n", "\n");
        let found = text(&output.stdout);
        if found == expected && output.status.success() && output.stderr.is_empty() {
            return Ok(());
        }
        let differs = expected.lines().zip(found.lines()).position(|(a, b)| a != b).unwrap_or(expected.lines().count().min(found.lines().count()));
        Err(format!(
            "{}, line {}\nexpected: {}\nfound:    {}\n{}",
            output.status,
            differs + 1,
            expected.lines().nth(differs).unwrap_or("(nothing)"),
            found.lines().nth(differs).unwrap_or("(nothing)"),
            text(&output.stderr)
        ))
    });
}

#[test]
fn bugs_stop_the_program_and_name_the_line() {
    let accept = std::env::var_os("AXIOM_ACCEPT").is_some();
    all("stops", |path| {
        let program = build(path, "stops")?;
        let mut found = String::new();
        for number in 1.. {
            let output = run(&program, &[number.to_string()], Path::new(""));
            match output.status.code() {
                Some(0) => break,
                Some(BUG) => found += &format!("{number}: {}", text(&output.stderr)),
                _ => return Err(format!("case {number} ended with {}\n{}", output.status, text(&output.stderr))),
            }
        }
        let expected = path.with_extension("err");
        if accept {
            std::fs::write(&expected, &found).unwrap();
        } else if std::fs::read_to_string(&expected).unwrap_or_default().replace("\r\n", "\n") != found {
            return Err(found);
        }
        Ok(())
    });
}

/// Arguments of an example, and what it must print: its output, or its error message.
const ANSWERS: &[(&str, &[&str], &str)] = &[
    ("hello", &[], "hello, world\n"),
    ("find", &["Ada", "names.txt"], "1: Ada\n3: Ada B.\n2 matching lines\n"),
    ("find", &["Ada", "missing.txt"], "cannot read missing.txt: missing.txt does not exist\n"),
    ("words", &["names.txt", "2"], "2 ada\n1 bob\n"),
    ("primes", &["1000000"], "78498 prime numbers below 1000000\n"),
    ("primes", &["2"], "0 prime numbers below 2\n"),
    ("calculator", &["2 * (3 + 4) - 5 / 2"], "11.5\n"),
    ("calculator", &["-(1.5 - 2)"], "0.5\n"),
    ("calculator", &["2 * (3 + "], "the formula ends too early\n"),
    ("calculator", &["1 / 0"], "division by zero\n"),
    ("todo", &["list"], ""),
    ("todo", &["add", "buy", "milk"], ""),
    ("todo", &["add", "call Ada"], ""),
    ("todo", &["done", "2"], ""),
    ("todo", &["list"], "1 - buy milk\n2 x call Ada\n"),
    ("todo", &["done", "7"], "there is no task 7\n"),
    (
        "notes_server",
        &["test"],
        concat!(
            "201 {\"number\":1,\"text\":\"buy bread\"}\n",
            "201 {\"number\":2,\"text\":\"<b>call</b> Ada\"}\n",
            "400 {\"error\":\"there is no \\\"text\\\" in {\\\"note\\\":1}\"}\n",
            "400 {\"error\":\"no valid JSON at 1:1: expected a value\"}\n",
            "204 404\n",
            "[{\"number\":2,\"text\":\"<b>call</b> Ada\"},{\"number\":3,\"text\":\"from the page\"}]\n",
            "<!doctype html>\n",
            "<meta charset=\"utf-8\">\n",
            "<title>Notes</title>\n",
            "<h1>Notes</h1>\n",
            "<ul><li>&lt;b&gt;call&lt;/b&gt; Ada</li><li>from the page</li></ul>\n",
            "<form method=\"post\" action=\"/\">\n",
            "<input name=\"text\" autofocus>\n",
            "<button>Add</button>\n",
            "</form>\n",
        ),
    ),
    ("notes_server", &[], "usage: notes_server <port>, or notes_server test\n"),
    ("paths", &[], "So#ooooo\n.o#o###o\n#ooo#..o\n..###.#o\n......#E\n15 steps\n"),
];

#[test]
fn the_examples_give_the_right_answers() {
    build_runtime();
    let examples = tests_folder().join("../examples");
    std::thread::scope(|scope| {
        for entry in std::fs::read_dir(examples).unwrap() {
            let path = entry.unwrap().path();
            if !path.is_dir() {
                continue;
            }
            scope.spawn(move || {
                let name = path.file_name().unwrap().to_str().unwrap();
                let program = build(&path.join("main.ax"), "examples").unwrap_or_else(|e| panic!("{name}: {e}"));
                let folder = program.parent().unwrap();
                std::fs::write(folder.join("names.txt"), "Ada\nBob\nAda B.\n").unwrap();
                let _ = std::fs::remove_file(folder.join("todo.txt"));
                for (_, args, answer) in ANSWERS.iter().filter(|(example, ..)| *example == name) {
                    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                    let output = run(&program, &args, Path::new(""));
                    assert_eq!(text(&output.stdout) + &text(&output.stderr), *answer, "{name} {args:?}");
                    assert!(matches!(output.status.code(), Some(0 | 1)), "{name} {args:?}: {}", output.status);
                }
            });
        }
    });
}

/// A server shows its message at once although nobody watches a pipe, and answers a client that isn't written in Axiom.
#[test]
fn a_server_shows_where_it_is_and_answers() {
    build_runtime();
    let program = build(&tests_folder().join("../examples/notes_server/main.ax"), "servers").unwrap();
    let mut server = Command::new(program).arg("0").stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
    let output = server.stdout.take().unwrap();
    let asked = std::thread::scope(|scope| {
        let client = scope.spawn(move || {
            let mut line = String::new();
            BufReader::new(output).read_line(&mut line).unwrap();
            let port: u16 = line.split("localhost:").nth(1)?.split(',').next()?.parse().ok()?;
            let mut connection = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            connection.write_all(b"POST /notes HTTP/1.1\r\nHost: localhost\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"text\": \"hi\"}").unwrap();
            let mut answer = String::new();
            connection.read_to_string(&mut answer).unwrap();
            Some(answer)
        });
        // Without the message, the client would wait for ever.
        for _ in 0..1000 {
            if client.is_finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        server.kill().unwrap();
        server.wait().unwrap();
        client.join().unwrap()
    });
    let answer = asked.expect("the server says where it is");
    assert!(answer.starts_with("HTTP/1.1 201 Created\r\n") && answer.ends_with("\r\n\r\n{\"number\":1,\"text\":\"hi\"}"), "{answer}");
}

/// A program only contains what it uses, without the C library. The runtime of a compiler for release is a bit smaller.
#[test]
fn small_programs_stay_small() {
    build_runtime();
    for (path, most) in [("../examples/hello/main.ax", 36), ("run/math.ax", 120)] {
        let program = build(&tests_folder().join(path), "sizes").unwrap();
        let size = std::fs::metadata(program).unwrap().len();
        assert!(size <= most * 1024, "{path} has {size} bytes");
    }
}
