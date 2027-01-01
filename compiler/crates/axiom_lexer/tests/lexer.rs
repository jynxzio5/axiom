use axiom_diagnostics::SourceMap;
use axiom_lexer::{TextPart, TokenKind, TokenKind::*, lex};

fn kinds(text: &str) -> Vec<TokenKind> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    let (tokens, errors) = lex(&sources, file);
    assert_eq!(errors, vec![], "in {text:?}");
    tokens.into_iter().map(|t| t.kind).collect()
}

fn errors(text: &str) -> Vec<(&'static str, String)> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    lex(&sources, file).1.into_iter().map(|e| (e.code, sources.start_of(e.span))).collect()
}

fn name(text: &str) -> TokenKind {
    Name(text.to_string())
}

#[test]
fn words_numbers_and_signs() {
    assert_eq!(kinds("let x_1 = 0xff + 1_000"), vec![Let, name("x_1"), Equal, Int(255), Plus, Int(1000), Newline, End]);
    assert_eq!(kinds("1.5 2e3 1..4"), vec![Float(1.5), Float(2000.0), Int(1), DotDot, Int(4), Newline, End]);
    assert_eq!(kinds("a -> b => c != d"), vec![name("a"), Arrow, name("b"), FatArrow, name("c"), NotEqual, name("d"), Newline, End]);
}

#[test]
fn line_breaks_count_only_outside_brackets() {
    assert_eq!(kinds("a\n\n\nb"), vec![name("a"), Newline, name("b"), Newline, End]);
    assert_eq!(kinds("(a,\nb)"), vec![OpenParen, name("a"), Comma, name("b"), CloseParen, Newline, End]);
    assert_eq!(kinds("a // note\nb"), vec![name("a"), Newline, name("b"), Newline, End]);
}

#[test]
fn texts_with_values_and_escapes() {
    let tokens = kinds(r#""a\n{{x}} {b + 1}!""#);
    let Text(parts) = &tokens[0] else { panic!("{tokens:?}") };
    assert_eq!(parts[0], TextPart::Text("a\n{x} ".to_string()));
    let TextPart::Value(value) = &parts[1] else { panic!("{parts:?}") };
    assert_eq!(value.iter().map(|t| t.kind.clone()).collect::<Vec<_>>(), vec![name("b"), Plus, Int(1)]);
    assert_eq!(parts[2], TextPart::Text("!".to_string()));
}

#[test]
fn a_text_inside_a_value() {
    let tokens = kinds(r#""{f("}}")}""#);
    let Text(parts) = &tokens[0] else { panic!("{tokens:?}") };
    assert!(matches!(&parts[0], TextPart::Value(value) if value.len() == 4));
}

#[test]
fn every_independent_error_is_reported() {
    assert_eq!(errors("a; b\nc && d\n\"open"), vec![("unknown-sign", "1:2".into()), ("unknown-sign", "2:3".into()), ("text", "3:1".into())]);
    assert_eq!(errors("'x' 5abc \"\\q\""), vec![("unknown-sign", "1:1".into()), ("number", "1:6".into()), ("text", "1:11".into())]);
    assert_eq!(errors("\"} {}\""), vec![("text", "1:2".into()), ("text", "1:4".into())]);
}

#[test]
fn a_text_over_several_lines_is_one_mistake() {
    let text = "let maze = \"#..\n.#.\n..#\"\nlet b = 1";
    let mut sources = SourceMap::new();
    let file = sources.add("test.ax", text);
    let found = lex(&sources, file).1;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].edits[0].text, "\"#..\\n.#.\\n..#\"");
    // Quotes that don't end the text: after a backslash, and inside of a value.
    let page = "let page = \"<html>\n<a href=\\\"x\\\">\n{rows.join(\"\")}\n</html>\"\nlet b = 1";
    let file = sources.add("page.ax", page);
    let found = lex(&sources, file).1;
    assert_eq!(found.len(), 1);
    assert!(found[0].edits[0].text.ends_with("</html>\""));
    // Where nobody can tell the end, there is one message and nothing after it.
    for text in ["let page = \"<html>\n<a href=\"x\">\n</html>\"\nlet b = ;", "let page = \"\"\"\n<a href=\"x\">\n\"\"\"\nlet b = ;"] {
        assert_eq!(errors(text).len(), 1, "{text}");
    }
    // A forgotten quote stays a forgotten quote.
    assert_eq!(errors("let a = \"abc\nlet b = \"def\"").len(), 1);
}
