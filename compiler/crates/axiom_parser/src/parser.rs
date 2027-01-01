use axiom_ast::Name;
use axiom_diagnostics::{Diagnostic, SourceMap, Span};
use axiom_lexer::{Token, TokenKind};

/// An error was reported; the caller should skip to a safe place.
pub struct Failed;
pub type Parsed<T> = Result<T, Failed>;

pub struct Parser<'a> {
    pub sources: &'a SourceMap,
    pub tokens: Vec<Token>,
    pub at: usize,
    pub errors: Vec<Diagnostic>,
    pub library: bool,
}

impl<'a> Parser<'a> {
    pub fn new(sources: &'a SourceMap, tokens: Vec<Token>, library: bool) -> Parser<'a> {
        Parser { sources, tokens, at: 0, errors: Vec::new(), library }
    }

    pub fn peek(&self) -> &TokenKind {
        &self.tokens[self.at.min(self.tokens.len() - 1)].kind
    }

    pub fn peek_at(&self, ahead: usize) -> &TokenKind {
        &self.tokens[(self.at + ahead).min(self.tokens.len() - 1)].kind
    }

    pub fn span(&self) -> Span {
        self.tokens[self.at.min(self.tokens.len() - 1)].span
    }

    /// The span of the token before the current one.
    pub fn last_span(&self) -> Span {
        self.tokens[self.at.saturating_sub(1).min(self.tokens.len() - 1)].span
    }

    pub fn advance(&mut self) -> Token {
        let token = self.tokens[self.at.min(self.tokens.len() - 1)].clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    pub fn accept(&mut self, kind: &TokenKind) -> bool {
        let found = self.peek() == kind;
        if found {
            self.advance();
        }
        found
    }

    pub fn is_name(&self, text: &str) -> bool {
        matches!(self.peek(), TokenKind::Name(name) if name == text)
    }

    pub fn fail<T>(&mut self, error: Diagnostic) -> Parsed<T> {
        self.errors.push(error);
        Err(Failed)
    }

    /// Requires a sign or keyword; `what` says what it would do here, as in "to close the block".
    pub fn expect(&mut self, kind: &TokenKind, what: &str) -> Parsed<Span> {
        if self.peek() == kind {
            return Ok(self.advance().span);
        }
        let sign = kind.spelling().unwrap_or("?");
        let wrong = format!("expected `{sign}` {what}, found {}", self.peek().describe());
        let at = if matches!(self.peek(), TokenKind::Newline | TokenKind::End) { self.last_span().after() } else { self.span().before() };
        self.fail(Diagnostic::with_edit("syntax", self.span(), wrong, at, sign))
    }

    pub fn name(&mut self, what: &str) -> Parsed<Name> {
        let span = self.span();
        match self.peek() {
            TokenKind::Name(text) => {
                let text = text.clone();
                self.advance();
                Ok(Name { text, span })
            }
            kind if TokenKind::keyword(kind.spelling().unwrap_or("")).is_some() => {
                let word = kind.spelling().unwrap_or("");
                let wrong = format!("`{word}` is a keyword and can't be the name of {what}");
                self.fail(Diagnostic::with_edit("syntax", span, wrong, span, format!("{word}_value")))
            }
            kind => {
                let wrong = format!("expected the name of {what}, found {}", kind.describe());
                self.fail(Diagnostic::new("syntax", span, wrong, format!("write a name here for {what}")))
            }
        }
    }

    pub fn skip_newlines(&mut self) {
        while self.accept(&TokenKind::Newline) {}
    }

    /// Requires the end of a statement: a line break, or the `}` of a block on one line.
    pub fn end_of_line(&mut self, after: &str) -> Parsed<()> {
        if self.accept(&TokenKind::Newline) || matches!(self.peek(), TokenKind::CloseBrace | TokenKind::End) {
            return Ok(());
        }
        let span = self.span();
        let wrong = format!("{} can't follow {after} on the same line", self.peek().describe());
        let fix = "start a new line here, or complete the expression";
        self.fail(Diagnostic::new("syntax", span, wrong, fix))
    }

    /// Skips the rest of a broken line, with any block that starts on it.
    pub fn skip_line(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                TokenKind::End => return,
                TokenKind::OpenBrace => depth += 1,
                TokenKind::CloseBrace if depth == 0 => return,
                TokenKind::CloseBrace => depth -= 1,
                TokenKind::Newline if depth == 0 => {
                    self.advance();
                    return;
                }
                _ => {}
            }
            self.advance();
        }
    }

    /// Reads the lines of a `{ ... }` body with `read`, going on after errors. Returns the span of the closing `}`.
    pub fn lines(&mut self, what: &str, mut read: impl FnMut(&mut Self) -> Parsed<()>) -> Parsed<Span> {
        self.expect(&TokenKind::OpenBrace, what)?;
        loop {
            self.skip_newlines();
            match self.peek() {
                TokenKind::CloseBrace => return Ok(self.advance().span),
                TokenKind::End => {
                    let span = self.span();
                    let wrong = format!("the file ends before the `}}` {}", what.replace("start", "end"));
                    return self.fail(Diagnostic::new("syntax", span, wrong, "add the missing `}`"));
                }
                _ => {
                    let before = self.at;
                    if read(self).is_err() {
                        self.skip_line();
                    }
                    if self.at == before {
                        self.advance();
                    }
                }
            }
        }
    }

    /// Reads `( ... )` or `[ ... ]` with commas between the parts. Returns the span of the closing sign.
    pub fn list(&mut self, close: &TokenKind, mut read: impl FnMut(&mut Self) -> Parsed<()>) -> Parsed<Span> {
        self.advance();
        loop {
            if self.peek() == close {
                return Ok(self.advance().span);
            }
            read(self)?;
            if self.peek() != close {
                let sign = close.spelling().unwrap_or("?");
                if self.peek() != &TokenKind::Comma {
                    let wrong = format!("expected `,` or `{sign}`, found {}", self.peek().describe());
                    let span = self.span();
                    let at = self.last_span().after();
                    let text = if matches!(self.peek(), TokenKind::Newline | TokenKind::End | TokenKind::OpenBrace) { sign } else { "," };
                    return self.fail(Diagnostic::with_edit("syntax", span, wrong, at, text));
                }
                self.advance();
            }
        }
    }
}
