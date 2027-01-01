use crate::{TextPart, Token, TokenKind};
use axiom_diagnostics::{Diagnostic, FileId, SourceMap, Span};

/// Reads a whole file. Always returns tokens, ending in `End`, even when there are errors. When the rest of the file
/// can't be read in a sensible way, `End` comes earlier.
pub fn lex(sources: &SourceMap, file: FileId) -> (Vec<Token>, Vec<Diagnostic>) {
    let text = &sources.get(file).text;
    let mut lexer = Lexer { text, file, at: if text.starts_with('\u{feff}') { 3 } else { 0 }, errors: Vec::new() };
    let mut tokens = lexer.tokens(false);
    let end = lexer.text.len();
    if !matches!(tokens.last(), None | Some(Token { kind: TokenKind::Newline, .. })) {
        tokens.push(Token { kind: TokenKind::Newline, span: Span::new(file, end, end) });
    }
    tokens.push(Token { kind: TokenKind::End, span: Span::new(file, end, end) });
    (tokens, lexer.errors)
}

struct Lexer<'a> {
    text: &'a str,
    file: FileId,
    at: usize,
    errors: Vec<Diagnostic>,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn span(&self, start: usize) -> Span {
        Span::new(self.file, start, self.at)
    }

    fn take_while(&mut self, keep: impl Fn(char) -> bool) {
        self.at += self.rest().find(|c| !keep(c)).unwrap_or(self.rest().len());
    }

    /// Reads tokens to the end of the file, or with `inside_text` to the `}` that closes a `{value}`.
    fn tokens(&mut self, inside_text: bool) -> Vec<Token> {
        let mut tokens: Vec<Token> = Vec::new();
        let mut open: Vec<TokenKind> = Vec::new();
        while let Some(c) = self.peek() {
            let start = self.at;
            let kind = match c {
                ' ' | '\t' | '\r' => {
                    self.at += 1;
                    continue;
                }
                '\n' if inside_text => break,
                '\n' => {
                    self.at += 1;
                    let ignored = matches!(open.last(), Some(TokenKind::OpenParen | TokenKind::OpenBracket));
                    if ignored || matches!(tokens.last(), None | Some(Token { kind: TokenKind::Newline, .. })) {
                        continue;
                    }
                    TokenKind::Newline
                }
                '/' if self.rest().starts_with("//") => {
                    self.take_while(|c| c != '\n');
                    continue;
                }
                '/' if self.rest().starts_with("/*") => {
                    self.at += self.rest().find("*/").map_or(self.rest().len(), |i| i + 2);
                    let span = self.span(start);
                    self.errors.push(Diagnostic::new("comment", span, "Axiom has no `/* */` comments", "start every comment line with `//`"));
                    continue;
                }
                '}' if inside_text && open.is_empty() => break,
                '"' => self.text_literal(),
                c if c.is_ascii_digit() => self.number(),
                c if c.is_alphabetic() || c == '_' => {
                    self.take_while(|c| c.is_alphanumeric() || c == '_');
                    let name = &self.text[start..self.at];
                    TokenKind::keyword(name).unwrap_or_else(|| TokenKind::Name(name.to_string()))
                }
                _ => match self.sign() {
                    Some(kind) => kind,
                    None => continue,
                },
            };
            match kind {
                TokenKind::OpenParen | TokenKind::OpenBracket | TokenKind::OpenBrace => open.push(kind.clone()),
                TokenKind::CloseParen | TokenKind::CloseBracket | TokenKind::CloseBrace => {
                    open.pop();
                }
                _ => {}
            }
            tokens.push(Token { kind, span: self.span(start) });
        }
        tokens
    }

    fn sign(&mut self) -> Option<TokenKind> {
        use TokenKind::*;
        let start = self.at;
        let two = match self.rest().as_bytes().get(..2) {
            Some(b"..") => Some(DotDot),
            Some(b"->") => Some(Arrow),
            Some(b"=>") => Some(FatArrow),
            Some(b"==") => Some(EqualEqual),
            Some(b"!=") => Some(NotEqual),
            Some(b"<=") => Some(LessEqual),
            Some(b">=") => Some(GreaterEqual),
            Some(b"+=") => Some(PlusEqual),
            Some(b"-=") => Some(MinusEqual),
            Some(b"*=") => Some(StarEqual),
            Some(b"/=") => Some(SlashEqual),
            Some(b"%=") => Some(PercentEqual),
            Some(b"<<") => Some(ShiftLeft),
            Some(b">>") => Some(ShiftRight),
            _ => None,
        };
        if two.is_some() {
            self.at += 2;
            return two;
        }
        let foreign = [("&&", "and"), ("||", "or"), ("::", "."), ("++", "+= 1"), ("--", "-= 1")];
        if let Some((sign, word)) = foreign.iter().find(|(sign, _)| self.rest().starts_with(sign)) {
            // `--` and `++` are fine as two signs, `a - -b`; only the others can't mean anything else.
            if !matches!(*sign, "++" | "--") {
                self.at += 2;
                let span = self.span(start);
                self.errors.push(Diagnostic::with_edit("unknown-sign", span, format!("Axiom has no `{sign}`; it is written `{word}`"), span, *word));
                return Some(match *sign {
                    "&&" => And,
                    "||" => Or,
                    _ => Dot,
                });
            }
        }
        let c = self.peek()?;
        self.at += c.len_utf8();
        let span = self.span(start);
        Some(match c {
            '(' => OpenParen,
            ')' => CloseParen,
            '[' => OpenBracket,
            ']' => CloseBracket,
            '{' => OpenBrace,
            '}' => CloseBrace,
            ',' => Comma,
            ':' => Colon,
            '.' => Dot,
            '?' => Question,
            '=' => Equal,
            '<' => Less,
            '>' => Greater,
            '+' => Plus,
            '-' => Minus,
            '*' => Star,
            '/' => Slash,
            '%' => Percent,
            '&' => Ampersand,
            '|' => Pipe,
            '^' => Caret,
            '!' => {
                // `panic!(...)`
                let word = self.text[..start].ends_with(|c: char| c.is_alphanumeric());
                if word && self.peek().is_some_and(|c| matches!(c, '(' | '[')) {
                    self.errors.push(Diagnostic::with_edit("unknown-sign", span, "Axiom has no macros, this is a plain call", span, ""));
                    return None;
                }
                self.errors.push(Diagnostic::with_edit("unknown-sign", span, "Axiom has no `!`; it is written `not`", span, "not "));
                Not
            }
            ';' => {
                self.errors.push(Diagnostic::with_edit("unknown-sign", span, "Axiom has no `;`; a line break ends a statement", span, ""));
                return None;
            }
            '#' => {
                self.errors.push(Diagnostic::with_edit("comment", span, "a comment starts with `//`", span, "//"));
                self.take_while(|c| c != '\n');
                return None;
            }
            '\'' | '`' => {
                let line = self.rest().find('\n').unwrap_or(self.rest().len());
                let end = self.rest()[..line].find(c).unwrap_or(line);
                let content = self.rest()[..end].to_string();
                self.at = (self.at + end + 1).min(self.text.len());
                let span = self.span(start);
                let text = format!("\"{}\"", content.replace('"', "\\\"").replace("${", "{"));
                self.errors.push(Diagnostic::with_edit("unknown-sign", span, "text is written with double quotes", span, text));
                return Some(Text(if content.is_empty() { Vec::new() } else { vec![TextPart::Text(content)] }));
            }
            c => {
                self.errors.push(Diagnostic::with_edit("unknown-sign", span, format!("`{c}` has no meaning in Axiom"), span, ""));
                return None;
            }
        })
    }

    fn number(&mut self) -> TokenKind {
        let start = self.at;
        for (prefix, radix) in [("0x", 16), ("0b", 2)] {
            if self.rest().starts_with(prefix) {
                self.at += 2;
                self.take_while(|c| c.is_ascii_alphanumeric() || c == '_');
                let digits = self.text[start + 2..self.at].replace('_', "");
                return TokenKind::Int(u64::from_str_radix(&digits, radix).unwrap_or_else(|_| {
                    let span = self.span(start);
                    let wrong = format!("`{}` is not a whole number that fits into 64 bits", &self.text[start..self.at]);
                    self.errors.push(Diagnostic::new("number", span, wrong, format!("write digits of base {radix} only, at most 64 bits")));
                    0
                }));
            }
        }
        let digit = |c: char| c.is_ascii_digit() || c == '_';
        self.take_while(digit);
        let mut float = false;
        let next = |lexer: &Self, i: usize| lexer.rest().as_bytes().get(i).copied().unwrap_or(0);
        if next(self, 0) == b'.' && next(self, 1).is_ascii_digit() {
            float = true;
            self.at += 1;
            self.take_while(digit);
        }
        if matches!(next(self, 0), b'e' | b'E') && (next(self, 1).is_ascii_digit() || (matches!(next(self, 1), b'+' | b'-') && next(self, 2).is_ascii_digit())) {
            float = true;
            self.at += 2;
            self.take_while(digit);
        }
        let digits = self.text[start..self.at].replace('_', "");
        let end = self.at;
        self.take_while(|c| c.is_alphanumeric() || c == '_');
        if self.at > end {
            let span = Span::new(self.file, end, self.at);
            let wrong = format!("`{}` can't follow a number directly", &self.text[end..self.at]);
            self.errors.push(Diagnostic::new("number", span, wrong, "delete it; to choose a number type, convert: `u8(5)`"));
        }
        if float {
            return TokenKind::Float(digits.parse().unwrap_or(0.0));
        }
        TokenKind::Int(digits.parse().unwrap_or_else(|_| {
            let span = Span::new(self.file, start, end);
            self.errors.push(Diagnostic::new("number", span, "this number does not fit into 64 bits", "use a smaller number, or a float such as `1e30`"));
            0
        }))
    }

    /// Whether a text without an end on this line was meant to go over several lines: the next line
    /// with a `"` has an odd number of them. Those inside of `{ }` or after a backslash don't count.
    fn closes_later(&self) -> bool {
        let quotes = |line: &str| {
            let (mut count, mut depth, mut escaped) = (0, 0usize, false);
            for c in line.chars() {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    '"' if depth == 0 => count += 1,
                    _ => {}
                }
            }
            count
        };
        self.text[self.at..].lines().skip(1).map(quotes).find(|&count| count > 0).is_some_and(|count| count % 2 == 1)
    }

    /// Whether the next line starts like no line of a program, so that it must belong to a text.
    fn text_follows(&self) -> bool {
        let line = self.text[self.at..].lines().skip(1).map(str::trim_start).find(|line| !line.is_empty());
        line.is_some_and(|line| line.starts_with(['<', '>', '\\', '#', '*', '|', '$', '%', '@', ';', ':', ',', '?']))
    }

    fn text_literal(&mut self) -> TokenKind {
        let start = self.at;
        self.at += 1;
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut several_lines = false;
        let triple = self.rest().starts_with("\"\"");
        loop {
            let at = self.at;
            if self.peek() == Some('\n') && (several_lines || self.closes_later()) {
                several_lines = true;
                self.at += 1;
                text.push('\n');
                continue;
            }
            let Some(c) = self.peek().filter(|&c| c != '\n') else {
                let span = self.span(start);
                if triple || self.text_follows() {
                    // Nobody can tell where it ends, so everything after it would only cause messages without sense.
                    let fix = "put the lines into a list: `[\"first\", \"second\"].join(\"\\n\")`; a quote inside a text is written `\\\"`, and `{` is written `{{`";
                    self.errors.push(Diagnostic::new("text", span, "a text stays on one line", fix));
                    self.text = &self.text[..self.at];
                    break;
                }
                let wrong = "this text has no closing `\"` on its line";
                let fix = "close the text on this line (a line break inside a text is written `\\n`)";
                self.errors.push(Diagnostic::new("text", span, wrong, fix).edit(span.after(), "\""));
                break;
            };
            self.at += c.len_utf8();
            match c {
                '"' => {
                    if several_lines {
                        let span = self.span(start);
                        let one_line = self.text[start..self.at].replace('\n', "\\n");
                        self.errors.push(Diagnostic::with_edit("text", span, "a text stays on one line; a line break inside it is written `\\n`", span, one_line));
                    }
                    break;
                }
                '\\' => self.escape(at, &mut text),
                '{' if self.peek() == Some('{') => {
                    self.at += 1;
                    text.push('{');
                }
                '}' => {
                    if self.peek() == Some('}') {
                        self.at += 1;
                    } else {
                        let span = self.span(at);
                        self.errors.push(Diagnostic::with_edit("text", span, "a plain `}` in a text is written `}}`", span, "}}"));
                    }
                    text.push('}');
                }
                '{' => {
                    let tokens = self.tokens(true);
                    let closed = self.peek() == Some('}');
                    self.at += closed as usize;
                    let span = self.span(at);
                    if !closed {
                        self.errors.push(Diagnostic::new("text", span, "this `{` is never closed", "add the missing `}` after the value; a plain `{` is written `{{`"));
                    } else if tokens.is_empty() {
                        self.errors.push(Diagnostic::with_edit("text", span, "there is no value between `{` and `}`; a plain `{}` is written `{{}}`", span, "{{}}"));
                        continue;
                    }
                    if !text.is_empty() {
                        parts.push(TextPart::Text(std::mem::take(&mut text)));
                    }
                    parts.push(TextPart::Value(tokens));
                }
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(TextPart::Text(text));
        }
        TokenKind::Text(parts)
    }

    fn escape(&mut self, at: usize, text: &mut String) {
        let Some(c) = self.peek().filter(|&c| c != '\n') else { return };
        self.at += c.len_utf8();
        match c {
            'n' => text.push('\n'),
            't' => text.push('\t'),
            'r' => text.push('\r'),
            '0' => text.push('\0'),
            '"' | '\\' => text.push(c),
            'u' if self.peek() == Some('{') => {
                self.at += 1;
                let digits = self.at;
                self.take_while(|c| c.is_ascii_hexdigit());
                let value = u32::from_str_radix(&self.text[digits..self.at], 16).ok().and_then(char::from_u32);
                let closed = self.peek() == Some('}');
                self.at += closed as usize;
                match value.filter(|_| closed) {
                    Some(c) => text.push(c),
                    None => {
                        let span = self.span(at);
                        self.errors.push(Diagnostic::new("text", span, "this is not a character", "write the character's hexadecimal number, such as `\\u{1F600}`"));
                    }
                }
            }
            c => {
                let span = self.span(at);
                let wrong = format!("`\\{c}` has no meaning in a text");
                let fix = "use one of `\\n \\t \\r \\0 \\\" \\\\ \\u{1F600}`; a plain backslash is written `\\\\`";
                self.errors.push(match c {
                    '{' | '}' => Diagnostic::with_edit("text", span, wrong, span, format!("{c}{c}")),
                    '\'' => Diagnostic::with_edit("text", span, wrong, span, "'"),
                    _ => Diagnostic::new("text", span, wrong, fix),
                });
            }
        }
    }
}
