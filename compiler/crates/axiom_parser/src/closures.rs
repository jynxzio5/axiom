//! Closures: functions without a name that stand where a value does.

use crate::parser::{Parsed, Parser};
use axiom_ast::*;
use axiom_diagnostics::{Diagnostic, Span};
use axiom_lexer::TokenKind;

const HOW: &str = "write it as `fn(n: int) -> int { return n + 1 }`, with the types of its parameters and result";

impl Parser<'_> {
    /// Whether the `fn` here starts a closure and not a type such as `fn(int) -> bool`.
    pub fn is_closure(&mut self) -> bool {
        use TokenKind::*;
        let (at, errors) = (self.at, self.errors.len());
        self.advance();
        let first = if matches!(self.peek_at(1), Mut | Own) { 2 } else { 1 };
        let named = matches!(self.peek_at(first), Name(_)) && self.peek_at(first + 1) == &Colon;
        let parens = self.peek() == &OpenParen && self.skip_parens();
        let found = named
            || parens
                && match self.peek() {
                    OpenBrace | FatArrow => true,
                    Arrow => {
                        self.advance();
                        self.type_().is_ok() && matches!(self.peek(), OpenBrace | FatArrow)
                    }
                    _ => false,
                };
        self.at = at;
        self.errors.truncate(errors);
        found
    }

    /// Goes past `( ... )`.
    fn skip_parens(&mut self) -> bool {
        let mut depth = 0;
        loop {
            match self.advance().kind {
                TokenKind::OpenParen => depth += 1,
                TokenKind::CloseParen => depth -= 1,
                TokenKind::End => return false,
                _ => {}
            }
            if depth == 0 {
                return true;
            }
        }
    }

    /// Reads a closure from its `(` on. `start` is the word `fn`.
    pub fn closure(&mut self, own: Option<Span>, start: Span) -> Parsed<ExprKind> {
        if self.peek() != &TokenKind::OpenParen {
            self.expect(&TokenKind::OpenParen, "to start the parameters")?;
        }
        let params = self.params(true)?;
        self.no_colon_result()?;
        let mut result = None;
        if self.accept(&TokenKind::Arrow) && !self.no_empty_result() {
            result = Some(self.type_()?);
        }
        let head = start.to(self.last_span());
        if self.is_name("from") && matches!(self.peek_at(1), TokenKind::Name(_)) {
            let gap = head.after().to(self.tokens[self.at + 1].span);
            self.advance();
            self.advance();
            self.errors.push(Diagnostic::with_edit("syntax", gap, "a closure always returns a value of its own", gap, ""));
        }
        let body = if self.peek() == &TokenKind::FatArrow { self.short_body()? } else { self.block("to start the closure's body")? };
        Ok(ExprKind::Closure(Box::new(Closure { own, params, result, body, head })))
    }

    /// `=> x + 1`, which Axiom writes as `{ return x + 1 }`.
    fn short_body(&mut self) -> Parsed<Block> {
        let arrow = self.advance().span;
        if self.peek() == &TokenKind::OpenBrace {
            let gap = arrow.to(self.span().before());
            self.errors.push(Diagnostic::with_edit("syntax", arrow, "a closure's body follows its signature without `=>`", gap, ""));
            return self.block("to start the closure's body");
        }
        let value = self.expression()?;
        let error = Diagnostic::new("syntax", arrow, "a closure's body stands in braces, and its value is returned with `return`", "");
        self.errors.push(error.edit(arrow, "{ return").edit(value.span.after(), " }"));
        let span = value.span;
        Ok(Block { statements: vec![Stmt { kind: StmtKind::Return(Some(value)), span }], span })
    }

    /// `|n| n + 1`, `n => n + 1`, `(a, b) => a + b` and `lambda n: n + 1`
    pub fn no_foreign_closure(&mut self) -> Parsed<()> {
        use TokenKind::*;
        let start = self.span();
        let found = match self.peek() {
            Pipe => true,
            Name(word) if word == "lambda" => matches!(self.peek_at(1), Name(_) | Colon),
            Name(_) => self.peek_at(1) == &FatArrow,
            OpenParen => {
                let at = self.at;
                let found = self.skip_parens() && self.peek() == &FatArrow;
                self.at = at;
                found
            }
            _ => false,
        };
        if found { self.fail(Diagnostic::new("syntax", start, "a closure is a function without a name", HOW)) } else { Ok(()) }
    }

    /// `fn inner(x: int) { ... }` inside a function: a closure in a variable.
    pub fn inner_function(&mut self) -> Parsed<StmtKind> {
        let start = self.advance().span;
        let name = self.name("the closure")?;
        let words = start.to(name.span);
        if self.peek() != &TokenKind::OpenParen {
            return self.fail(Diagnostic::new("syntax", words, "a function can't stand inside another one", "move it out, and pass it what it needs as parameters"));
        }
        let text = format!("let {} = fn", name.text);
        self.errors.push(Diagnostic::with_edit("syntax", words, "a function inside another one is a closure in a variable", words, text));
        let kind = self.closure(None, start)?;
        let value = Expr { kind, span: start.to(self.last_span()) };
        Ok(StmtKind::Let { mutable: false, name, value })
    }
}
