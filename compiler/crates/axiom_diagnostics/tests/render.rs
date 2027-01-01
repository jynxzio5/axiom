use axiom_diagnostics::{Diagnostic, SourceMap, Span, render_json, render_text};

fn sample() -> (SourceMap, Diagnostic) {
    let mut sources = SourceMap::new();
    let text = "fn main() {\n    let count = 2\n    let price = 1.5\n    let total = count + price\n}\n";
    let file = sources.add("main.ax", text);
    let at = text.find("count + price").unwrap();
    let d = Diagnostic::with_edit(
        "type-mismatch",
        Span::new(file, at, at + 13),
        "`+` needs two values of the same type, but `count` is int and `price` is float",
        Span::new(file, at, at + 5),
        "float(count)",
    );
    (sources, d)
}

#[test]
fn text_matches_the_example_in_the_spec() {
    let (sources, d) = sample();
    let spec = include_str!("../../../../docs/spec/SPEC.md").replace("\r\n", "\n");
    assert!(spec.contains(render_text(&sources, &[d]).trim_end()));
}

#[test]
fn json_has_the_same_data() {
    let (sources, d) = sample();
    let json = render_json(&sources, &[d]);
    assert!(json.contains("\"line\":4,\"column\":17,\"end_line\":4,\"end_column\":29"));
    assert!(json.contains("\"text\":\"float(count)\""));
}

#[test]
fn columns_count_characters_not_bytes() {
    let mut sources = SourceMap::new();
    let file = sources.add("a.ax", "let ü = é");
    let at = "let ü = ".len();
    assert_eq!(sources.start_of(Span::new(file, at, at + 2)), "1:9");
}
