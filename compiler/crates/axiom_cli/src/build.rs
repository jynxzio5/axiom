//! From a file to a finished program.

use axiom_check::program::Program;
use axiom_codegen::{LinkInput, Written};
use axiom_diagnostics::{Diagnostic, SourceMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub enum Problem {
    /// Mistakes in the program.
    Messages(SourceMap, Vec<Diagnostic>),
    /// Something outside the program, such as a missing file.
    Other(String),
}

impl From<String> for Problem {
    fn from(text: String) -> Problem {
        Problem::Other(text)
    }
}

pub fn read(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("{} does not exist", path.display()),
        _ => format!("{} can't be read: {error}", path.display()),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text", path.display()))?;
    Ok(unified(&text))
}

/// Without what differs between editors: a mark at the start, and how lines end.
pub fn unified(text: &str) -> String {
    text.trim_start_matches('\u{FEFF}').replace("\r\n", "\n")
}

/// Paths in messages always look the same.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn check(file: &str) -> Result<(SourceMap, Program), Problem> {
    let path = PathBuf::from(file);
    if path.extension().is_none_or(|e| e != "ax") {
        return Err(Problem::Other(format!("{file} is not an Axiom file; their names end in .ax")));
    }
    let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut sources = SourceMap::new();
    let main = sources.add(shown(&path), read(&path)?);
    let mut load = |module: &str| {
        let path = folder.join(format!("{}.ax", module.replace('.', "/")));
        read(&path).ok().map(|text| (shown(&path), text))
    };
    let (program, messages) = axiom_check::check(&mut sources, main, &mut load);
    if messages.is_empty() { Ok((sources, program)) } else { Err(Problem::Messages(sources, messages)) }
}

/// With `AXIOM_TIMES`, shows how long each step takes. For people who work on the compiler.
struct Watch(Option<Instant>);

impl Watch {
    fn new() -> Watch {
        Watch(std::env::var_os("AXIOM_TIMES").map(|_| Instant::now()))
    }

    fn tell(&mut self, step: &str) {
        if let Watch(Some(start)) = self {
            eprintln!("{:6.1} ms  {step}", start.elapsed().as_secs_f64() * 1000.0);
            *start = Instant::now();
        }
    }
}

/// Builds `build/<name>.exe` next to the program and returns its path.
pub fn build(file: &str) -> Result<PathBuf, Problem> {
    let mut watch = Watch::new();
    let (sources, program) = check(file)?;
    watch.tell("check");
    let path = std::path::absolute(file).map_err(|e| format!("{file}: {e}"))?;
    let (folder, name) = (path.parent().unwrap_or(Path::new("")), path.file_stem().unwrap_or_default());
    let own_libraries = folder.join("lib");
    let Written { units, libraries, starts_c } = axiom_codegen::emit(&program, &sources, &own_libraries)?;
    let output = folder.join("build").join(name).with_extension("exe");
    let build = output.parent().unwrap_or(folder);
    std::fs::create_dir_all(build).map_err(|e| format!("{} can't be created: {e}", build.display()))?;
    // For people who work on the compiler.
    if std::env::var_os("AXIOM_KEEP_IR").is_some() {
        for (i, unit) in units.iter().enumerate() {
            std::fs::write(output.with_extension(if i == 0 { "ll".to_string() } else { format!("{i}.ll") }), unit).map_err(|e| e.to_string())?;
        }
    }
    watch.tell(&format!("write LLVM IR, {} units", units.len()));
    let objects = axiom_codegen::compile(&units, &output.with_extension("obj"))?;
    watch.tell("LLVM");
    axiom_codegen::link(&LinkInput { objects: &objects, output: &output, runtime: &runtime()?, libraries: &libraries, own_libraries: &own_libraries, starts_c, windowed: program.is_windowed() })?;
    watch.tell("link");
    // The object files are only needed for linking; a leftover does no harm.
    for object in &objects {
        let _ = std::fs::remove_file(object);
    }
    copy_libraries(&own_libraries, build)?;
    Ok(output)
}

/// The runtime lies next to the `axiom` command.
fn runtime() -> Result<PathBuf, String> {
    let command = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = command.with_file_name("axiom_runtime.lib");
    if path.is_file() { Ok(path) } else { Err(format!("{} is missing; it belongs next to the axiom command", path.display())) }
}

/// Puts the program's own `.dll` files next to it, where Windows looks for them.
fn copy_libraries(from: &Path, to: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) {
            std::fs::copy(&path, to.join(entry.file_name())).map_err(|e| format!("{} can't be copied: {e}", path.display()))?;
        }
    }
    Ok(())
}
