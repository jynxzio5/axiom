//! `axiom inspect`: everything an editor wants to know about a file while it is being written.

use crate::build::{read, shown, unified};
use axiom_check::names::{CURSOR, Declaration, Inspection, Part};
use axiom_diagnostics::{Diagnostic, FileId, SourceMap, Span, json_range, json_string, render_json_with};
use axiom_lexer::{TextPart, Token, TokenKind};
use std::path::{Path, PathBuf};

const NOTHING_FITS: &str = "{\"declarations\":[],\"fitting\":[]}\n";

const DECLARING_WORDS: [&str; 8] = ["const", "enum", "extern", "fn", "interface", "pub", "struct", "use"];

/// The open file and where the rest of its program is.
struct Open {
    /// The folder in which the paths of modules start.
    root: PathBuf,
    /// The path as it is shown, or the one inside the library.
    path: String,
    /// What a program has to write to use this file. Nothing when the file is the program itself.
    used_as: Option<String>,
    library: bool,
    files: Files,
}

/// The files that are open in the editor, as they are there: path and text.
type Files = Vec<(String, String)>;

/// Reads what the editor sends: for every file a line with its path, a line with the number of its bytes, and the text.
pub fn files(mut sent: &[u8]) -> Result<Files, String> {
    let wrong = |what: &str| format!("the standard input has {what}; for each file it needs a line with the path, a line with the number of bytes, and the text");
    let mut files = Vec::new();
    while !sent.is_empty() {
        let mut lines = sent.splitn(3, |b| *b == b'\n');
        let (path, size, rest) = (lines.next(), lines.next(), lines.next().ok_or(wrong("a file without text"))?);
        let word = |line: Option<&[u8]>| String::from_utf8_lossy(line.unwrap_or_default()).trim().to_string();
        let size: usize = word(size).parse().map_err(|_| wrong("a number of bytes that is no number"))?;
        let text = rest.get(..size).ok_or(wrong("less text than it says"))?;
        files.push((shown(Path::new(&word(path))), unified(&String::from_utf8_lossy(text))));
        sent = &rest[size..];
    }
    Ok(files)
}

/// Answers as JSON. With a place, the answer is what fits there, otherwise the messages, the names and the outline.
pub fn inspect(file: &str, files: Files, place: Option<(usize, usize)>) -> Result<String, String> {
    let text = match files.iter().find(|(path, _)| same(path, &shown(Path::new(file)))) {
        Some((_, text)) => text.clone(),
        None => read(Path::new(file))?,
    };
    let open = Open::find(Path::new(file), &text, files);
    open.answer_faults(&text, place.is_some());
    let Some(place) = place else {
        let (sources, inspection, messages) = open.check(&text);
        return Ok(open.answer(&sources, &inspection, &messages));
    };
    let (start, end) = word_at(&text, place).ok_or(format!("{file} has no line {} with a column {}", place.0, place.1))?;
    let marked = format!("{}{CURSOR}{}", &text[..start], &text[end..]);
    if !has_cursor(&marked) {
        return Ok(NOTHING_FITS.to_string());
    }
    let mut found = open.check(&marked);
    // The statement isn't finished, so the parser left it out. The value in front of the cursor can stand alone, or it
    // is the start of a case.
    for rest in ["", " => {\n}"] {
        if found.1.fitting.is_empty() {
            found = open.check(&alone(&text, start, rest));
        }
    }
    let (sources, mut inspection, _) = found;
    let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
    if inspection.fitting.is_empty() && matches!(&text[line..start], "" | "pub ") {
        inspection.fitting = DECLARING_WORDS.map(|word| (word.to_string(), None)).to_vec();
    }
    let fitting: Vec<String> = inspection.fitting.iter().map(|(text, number)| format!("[{},{}]", json_string(text), number.map_or("null".to_string(), |n| n.to_string()))).collect();
    Ok(format!("{{\"declarations\":[{}],\"fitting\":[{}]}}\n", open.declarations(&sources, &inspection.declarations), fitting.join(",")))
}

impl Open {
    fn find(file: &Path, text: &str, files: Files) -> Open {
        let path = shown(file);
        let folder = file.parent().unwrap_or(Path::new(""));
        // A file of the library, seen alone or in a copy of Axiom's source code.
        for root in [Path::new("")].into_iter().chain(folder.ancestors()) {
            let inside = shown(file.strip_prefix(root).unwrap_or(file));
            let Some(module) = axiom_check::library_module_at(&inside) else { continue };
            if inside == path || root.join(axiom_check::PRELUDE_PATH).is_file() {
                // The parts of a package are reached through the package.
                let public = module.split('.').next().unwrap_or(module);
                let used_as = if inside == axiom_check::PRELUDE_PATH { String::new() } else { format!("std.{public}") };
                return Open { root: root.to_path_buf(), path: inside, used_as: Some(used_as), library: true, files };
            }
        }
        if is_program(text) {
            return Open { root: folder.to_path_buf(), path, used_as: None, library: false, files };
        }
        // The paths of modules start in the folder of the main file, which is this one or one above it.
        let used: Vec<String> = text.lines().filter_map(|l| l.strip_prefix("use ")).filter(|m| !m.starts_with("std.")).map(|m| format!("{}.ax", m.split(' ').next().unwrap_or(m).replace('.', "/"))).collect();
        let root = folder.ancestors().filter(|root| used.iter().any(|m| root.join(m).is_file())).last().unwrap_or(folder);
        let module = shown(&file.strip_prefix(root).unwrap_or(file).with_extension("")).replace('/', ".");
        // A file such as `my-first.ax` can't be a module.
        let used_as = module.split('.').all(is_name).then_some(module);
        Open { root: root.to_path_buf(), path, used_as, library: false, files }
    }

    fn check(&self, text: &str) -> (SourceMap, Inspection, Vec<Diagnostic>) {
        let mut sources = SourceMap::new();
        let mut load = |module: &str| {
            let path = self.root.join(format!("{}.ax", module.replace('.', "/")));
            // The open file counts as it is in the editor.
            if self.used_as.as_deref() == Some(module) && !self.library {
                return Some((self.path.clone(), text.to_string()));
            }
            let path_shown = shown(&path);
            let text = self.files.iter().find(|(open, _)| same(open, &path_shown)).map(|(_, text)| text.clone());
            text.or_else(|| read(&path).ok()).map(|text| (path_shown, text))
        };
        let inside = |path: &str| shown(Path::new(path).strip_prefix(&self.root).unwrap_or(Path::new(path)));
        let mut library: Files = if self.library { self.files.iter().map(|(path, text)| (inside(path), text.clone())).filter(|(path, _)| *path != self.path).collect() } else { Vec::new() };
        if self.library {
            library.push((self.path.clone(), text.to_string()));
        }
        let main = match &self.used_as {
            None => sources.add(&self.path, text),
            Some(module) if module.is_empty() => sources.add("", "fn main() {\n}\n"),
            Some(module) => sources.add("", format!("use {module}\nfn main() {{\n}}\n")),
        };
        let (inspection, mut messages) = axiom_check::inspect(&mut sources, main, &self.path, library, &mut load);
        if self.used_as.is_some() {
            messages.retain(|m| m.span.file != FileId(0));
        } else if !is_program(text) {
            // Somebody has only just started to write.
            messages.retain(|m| m.code != "main");
        }
        (sources, inspection, messages)
    }

    /// From now on the editor also gets an answer when the compiler stops because of a fault. It relies on the library,
    /// which is incomplete while somebody writes it.
    fn answer_faults(&self, text: &str, fitting: bool) {
        let open = Open { root: self.root.clone(), path: self.path.clone(), used_as: None, library: self.library, files: Vec::new() };
        let text = text.to_string();
        std::panic::set_hook(Box::new(move |fault| {
            eprintln!("{fault}");
            if fitting {
                print!("{NOTHING_FITS}");
            } else {
                let (sources, messages) = open.only_syntax(&text);
                print!("{}", open.answer(&sources, &Inspection::default(), &messages));
            }
            std::process::exit(0);
        }));
    }

    fn only_syntax(&self, text: &str) -> (SourceMap, Vec<Diagnostic>) {
        let mut sources = SourceMap::new();
        let file = sources.add(&self.path, text);
        let (_, mut messages) = axiom_parser::parse(&sources, file, self.library);
        if messages.is_empty() {
            let fix = if self.library { "the compiler needs everything that was declared here before; undo the last change" } else { "undo the last change, and report the program that did this" };
            messages.push(Diagnostic::new("internal", Span::new(file, 0, 0), "the compiler has stopped because of a fault of its own", fix));
        }
        (sources, messages)
    }

    /// The path of a file for the editor: that of the real file, or the one inside the library.
    fn place_of(&self, path: &str) -> String {
        if self.library && !self.root.as_os_str().is_empty() { shown(&self.root.join(path)) } else { path.to_string() }
    }

    fn answer(&self, sources: &SourceMap, inspection: &Inspection, messages: &[Diagnostic]) -> String {
        let mut files: Vec<String> = Vec::new();
        for names in inspection.names.chunk_by(|a, b| a.0.file == b.0.file) {
            let path = &sources.get(names[0].0.file).path;
            if path.is_empty() {
                continue;
            }
            let names: Vec<String> = names.iter().map(|(span, number)| {
                let ((line, column), (_, end)) = sources.range(*span);
                format!("[{line},{column},{end},{number}]")
            }).collect();
            files.push(format!("{{\"file\":{},\"names\":[{}]}}", json_string(&self.place_of(path)), names.join(",")));
        }
        format!(
            "{{\"problems\":{},\"declarations\":[{}],\"files\":[{}],\"outline\":[{}]}}\n",
            render_json_with(sources, messages, &|path| self.place_of(path)).trim_end(),
            self.declarations(sources, &inspection.declarations),
            files.join(","),
            outline(sources, &inspection.outline)
        )
    }

    fn declarations(&self, sources: &SourceMap, declarations: &[Declaration]) -> String {
        let one = |d: &Declaration| {
            let place = d.place.map_or(String::new(), |span| {
                let file = json_string(&self.place_of(&sources.get(span.file).path));
                format!(",\"file\":{file},{}", json_range(sources, span))
            });
            format!(
                "{{\"name\":{},\"kind\":{},\"text\":{},\"type\":{},\"owner\":{},\"module\":{},\"library\":{},\"comment\":{}{place}}}",
                json_string(&d.name),
                json_string(d.kind),
                json_string(&d.text),
                json_string(&d.ty),
                json_string(&d.owner),
                json_string(&d.module),
                d.library,
                json_string(&d.comment)
            )
        };
        declarations.iter().map(one).collect::<Vec<_>>().join(",")
    }
}

fn outline(sources: &SourceMap, parts: &[Part]) -> String {
    let one = |p: &Part| format!("{{\"declaration\":{},{},\"parts\":[{}]}}", p.declaration, json_range(sources, p.span), outline(sources, &p.parts));
    parts.iter().map(one).collect::<Vec<_>>().join(",")
}

/// Windows doesn't tell capitals from small letters in paths.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn is_program(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("fn main("))
}

fn is_name(word: &str) -> bool {
    word.starts_with(|c: char| c.is_alphabetic() || c == '_') && word.chars().all(is_letter) && TokenKind::keyword(word).is_none()
}

fn is_letter(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The bytes of the name that the cursor stands in or directly behind; empty where there is none.
fn word_at(text: &str, (line, column): (usize, usize)) -> Option<(usize, usize)> {
    let mut lines = text.split('\n');
    let start: usize = lines.by_ref().take(line.checked_sub(1)?).map(|l| l.len() + 1).sum();
    let content = lines.next()?;
    let at = start + content.char_indices().map(|(i, _)| i).chain([content.len()]).nth(column.checked_sub(1)?)?;
    let word = text[..at].trim_end_matches(is_letter).len();
    Some((word, text.len() - text[at..].trim_start_matches(is_letter).len()))
}

/// Whether the cursor stands in code, not in a comment or text.
fn has_cursor(text: &str) -> bool {
    fn among(tokens: &[Token]) -> bool {
        tokens.iter().any(|token| match &token.kind {
            TokenKind::Name(name) => name == CURSOR,
            TokenKind::Text(parts) => parts.iter().any(|p| matches!(p, TextPart::Value(tokens) if among(tokens))),
            _ => false,
        })
    }
    let mut sources = SourceMap::new();
    let file = sources.add("", text);
    among(&axiom_lexer::lex(&sources, file).0)
}

/// The text with the line of the cursor reduced to the value in front of it, and `rest` behind it: `if user.name.`
/// becomes `user.name.`
fn alone(text: &str, word: usize, rest: &str) -> String {
    let line = text[..word].rfind('\n').map_or(0, |i| i + 1);
    let end = text[word..].find('\n').map_or(text.len(), |i| word + i);
    let bytes = text.as_bytes();
    let mut start = word;
    while start > line && bytes[start - 1] == b'.' {
        start -= 1;
        // A name, or what stands in brackets or quotes with the name in front of it.
        loop {
            let before = start;
            start = text[line..start].trim_end_matches('?').len() + line;
            if start > line && matches!(bytes[start - 1], b')' | b']' | b'"') {
                start = opening(&text[line..start]) + line;
            }
            start = text[line..start].trim_end_matches(is_letter).len() + line;
            if start == before || start > line && bytes[start - 1] == b'.' {
                break;
            }
        }
    }
    let block = if text[line..end].trim_end().ends_with('{') { "\nif true {" } else { "" };
    format!("{}{}{CURSOR}{rest}{block}{}", &text[..line], &text[start..word], &text[end..])
}

/// Where the bracket or quote opens that closes at the end of `line`; its start when it opens nowhere.
fn opening(line: &str) -> usize {
    let mut depth = 0;
    let mut quoted = false;
    for (i, c) in line.char_indices().rev() {
        match c {
            '"' => {
                quoted = !quoted;
                if !quoted && depth == 0 {
                    return i;
                }
            }
            _ if quoted => {}
            ')' | ']' => depth += 1,
            '(' | '[' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    0
}

/// The place written as `line:column`.
pub fn place(text: &str) -> Option<(usize, usize)> {
    let (line, column) = text.split_once(':')?;
    Some((line.parse().ok()?, column.parse().ok()?))
}

/// The text of a module of the standard library: `std.json`.
pub fn source(module: &str) -> Result<&'static str, String> {
    let wrong = || format!("the standard library has no module `{module}`; its name is written like `std.json`");
    axiom_check::library_source(module.strip_prefix("std.").ok_or_else(wrong)?).ok_or_else(wrong)
}
