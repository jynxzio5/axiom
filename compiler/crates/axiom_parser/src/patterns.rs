use crate::parser::{Parsed, Parser};
use axiom_ast::{Pattern, PatternKind};
use axiom_diagnostics::Diagnostic;
use axiom_lexer::{TextPart, TokenKind};

impl Parser<'_> {
    pub fn pattern(&mut self) -> Parsed<Pattern> {
        let start = self.span();
        let kind = match self.peek().clone() {
            TokenKind::Name(word) if word == "_" => {
                self.advance();
                PatternKind::Any
            }
            TokenKind::Else => {
                return self.fail(Diagnostic::with_edit("syntax", start, "the case for everything else is written `_`", start, "_"));
            }
            TokenKind::Int(value) => {
                self.advance();
                PatternKind::Int { value, negative: false }
            }
            TokenKind::Minus if matches!(self.peek_at(1), TokenKind::Int(_)) => {
                self.advance();
                let TokenKind::Int(value) = self.advance().kind else { unreachable!() };
                PatternKind::Int { value, negative: true }
            }
            TokenKind::True | TokenKind::False => PatternKind::Bool(self.advance().kind == TokenKind::True),
            TokenKind::Text(parts) => {
                self.advance();
                match &parts[..] {
                    [] => PatternKind::Text(String::new()),
                    [TextPart::Text(text)] => PatternKind::Text(text.clone()),
                    _ => return self.fail(Diagnostic::new("syntax", start, "a pattern can't contain a `{value}`", "use `_` or a name here and compare with `if` in the case")),
                }
            }
            TokenKind::Name(_) => {
                let path = self.path("a pattern")?;
                let mut args = Vec::new();
                let called = self.peek() == &TokenKind::OpenParen;
                if called {
                    self.list(&TokenKind::CloseParen, |p| {
                        args.push(p.pattern()?);
                        Ok(())
                    })?;
                }
                let plain = path.len() == 1 && !called && path[0].text != "none";
                let lower = path[0].text.starts_with(|c: char| c.is_lowercase() || c == '_');
                if plain && lower { PatternKind::Bind(path[0].text.clone()) } else { PatternKind::Variant { path, args } }
            }
            other => {
                let wrong = format!("{} is not a pattern", other.describe());
                return self.fail(Diagnostic::new("syntax", start, wrong, "write a variant such as `some(x)`, a literal, a name, or `_` for everything else"));
            }
        };
        if matches!(self.peek(), TokenKind::Pipe | TokenKind::Or | TokenKind::Comma | TokenKind::If) && !matches!(self.peek_at(1), TokenKind::Newline) && self.peek() != &TokenKind::Comma {
            let span = self.span();
            return self.fail(Diagnostic::new("syntax", span, "a case has one pattern and no condition", "write one case per pattern, and conditions as an `if` inside the case"));
        }
        Ok(Pattern { kind, span: start.to(self.last_span()) })
    }
}
