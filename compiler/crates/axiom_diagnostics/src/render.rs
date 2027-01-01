use crate::{Diagnostic, Edit, SourceMap, Span};

fn range_text(sources: &SourceMap, span: Span) -> String {
    let ((l1, c1), (l2, c2)) = sources.range(span);
    if (l1, c1) == (l2, c2) { format!("{l1}:{c1}") } else { format!("{l1}:{c1}-{l2}:{c2}") }
}

fn edit_text(sources: &SourceMap, edit: &Edit) -> String {
    if let Some(line) = edit.text.strip_suffix('\n').filter(|_| edit.span.start == edit.span.end) {
        format!("insert the line `{line}` at {}", sources.start_of(edit.span))
    } else if edit.span.start == edit.span.end {
        format!("insert `{}` at {}", edit.text, sources.start_of(edit.span))
    } else if edit.text.is_empty() {
        format!("delete {}", range_text(sources, edit.span))
    } else {
        format!("replace {} with `{}`", range_text(sources, edit.span), edit.text)
    }
}

fn fix_text(sources: &SourceMap, diagnostic: &Diagnostic) -> String {
    let edits: Vec<String> = diagnostic.edits.iter().map(|e| edit_text(sources, e)).collect();
    match (diagnostic.fix.is_empty(), edits.is_empty()) {
        (true, _) => edits.join(", and "),
        (false, true) => diagnostic.fix.clone(),
        (false, false) => format!("{}: {}", diagnostic.fix, edits.join(", and ")),
    }
}

/// The messages as text for people and agents.
pub fn render_text(sources: &SourceMap, diagnostics: &[Diagnostic]) -> String {
    let mut out = String::new();
    for d in diagnostics {
        let file = sources.get(d.span.file);
        let ((line, column), (last_line, last_column)) = sources.range(d.span);
        let source_line = file.line(line).replace('\t', " ");
        let end = if last_line == line { last_column } else { source_line.chars().count().max(column) };
        out += &format!("error[{}] {}:{}\n", d.code, file.path, range_text(sources, d.span));
        out += &format!("{source_line}\n{}{}\n", " ".repeat(column - 1), "^".repeat(end + 1 - column));
        out += &format!("wrong: {}\nfix: {}\n\n", d.wrong, fix_text(sources, d));
    }
    out
}

pub fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

/// The place of a span as the fields of a JSON object.
pub fn json_range(sources: &SourceMap, span: Span) -> String {
    let ((l1, c1), (l2, c2)) = sources.range(span);
    format!("\"line\":{l1},\"column\":{c1},\"end_line\":{l2},\"end_column\":{c2},\"empty\":{}", span.start == span.end)
}

/// The same messages as one JSON array, for tools.
pub fn render_json(sources: &SourceMap, diagnostics: &[Diagnostic]) -> String {
    render_json_with(sources, diagnostics, &|path| path.to_string())
}

/// The same with other paths than the ones the files have here.
pub fn render_json_with(sources: &SourceMap, diagnostics: &[Diagnostic], path: &dyn Fn(&str) -> String) -> String {
    let items: Vec<String> = diagnostics
        .iter()
        .map(|d| {
            let edits: Vec<String> = d
                .edits
                .iter()
                .map(|e| format!("{{{},\"text\":{}}}", json_range(sources, e.span), json_string(&e.text)))
                .collect();
            format!(
                "{{\"code\":{},\"file\":{},{},\"wrong\":{},\"fix\":{},\"edits\":[{}]}}",
                json_string(d.code),
                json_string(&path(&sources.get(d.span.file).path)),
                json_range(sources, d.span),
                json_string(&d.wrong),
                json_string(&fix_text(sources, d)),
                edits.join(",")
            )
        })
        .collect();
    format!("[{}]\n", items.join(","))
}
