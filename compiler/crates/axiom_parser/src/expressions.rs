use crate::parser::{Parsed, Parser};
use axiom_ast::*;
use axiom_diagnostics::Diagnostic;
use axiom_lexer::{TextPart, Token, TokenKind};

/// Operators from weakest to strongest. Comparisons can't be chained and bitwise operators can't be mixed.
fn binary(kind: &TokenKind) -> Option<(BinaryOp, u8)> {
    use BinaryOp::*;
    Some(match kind {
        TokenKind::Or => (Or, 1),
        TokenKind::And => (And, 2),
        TokenKind::EqualEqual => (Equal, 4),
        TokenKind::NotEqual => (NotEqual, 4),
        TokenKind::Less => (Less, 4),
        TokenKind::LessEqual => (LessEqual, 4),
        TokenKind::Greater => (Greater, 4),
        TokenKind::GreaterEqual => (GreaterEqual, 4),
        TokenKind::Ampersand => (BitAnd, 5),
        TokenKind::Pipe => (BitOr, 5),
        TokenKind::Caret => (BitXor, 5),
        TokenKind::ShiftLeft => (ShiftLeft, 5),
        TokenKind::ShiftRight => (ShiftRight, 5),
        TokenKind::Plus => (Add, 6),
        TokenKind::Minus => (Subtract, 6),
        TokenKind::Star => (Multiply, 7),
        TokenKind::Slash => (Divide, 7),
        TokenKind::Percent => (Remainder, 7),
        _ => return None,
    })
}

const NOT: u8 = 3;
const COMPARISON: u8 = 4;
const BITWISE: u8 = 5;

impl Parser<'_> {
    pub fn expression(&mut self) -> Parsed<Expr> {
        self.operators(0)
    }

    fn operators(&mut self, weakest: u8) -> Parsed<Expr> {
        let start = self.span();
        let mut left = if self.peek() == &TokenKind::Not {
            self.advance();
            let value = self.operators(NOT)?;
            Expr { span: start.to(value.span), kind: ExprKind::Unary(UnaryOp::Not, Box::new(value)) }
        } else {
            self.unary()?
        };
        while let Some((op, strength)) = binary(self.peek()) {
            if self.is_step() || strength < weakest || strength == weakest && weakest == NOT {
                break;
            }
            let sign = self.advance().span;
            let right = self.operators(strength + 1)?;
            // `(a & b) == c` needs its parentheses: the languages an agent knows disagree on this order.
            for side in [&left, &right] {
                if let ExprKind::Binary(inner, ..) = side.kind {
                    let parenthesised = self.sources.text(side.span).starts_with('(') && self.sources.text(side.span).ends_with(')') && self.is_wrapped(side);
                    let mixed = strength == BITWISE || inner.is_bitwise();
                    if mixed && inner != op && !parenthesised && !matches!(op, BinaryOp::And | BinaryOp::Or) {
                        let wrong = format!("`{}` and `{}` are mixed without parentheses", inner.sign(), op.sign());
                        let error = Diagnostic::new("operator-order", side.span.to(sign), wrong, "say what comes first");
                        let error = error.edit(side.span.before(), "(").edit(side.span.after(), ")");
                        self.errors.push(error);
                    }
                }
            }
            let span = left.span.to(right.span);
            left = Expr { kind: ExprKind::Binary(op, Box::new(left), Box::new(right)), span };
            if strength == COMPARISON && matches!(binary(self.peek()), Some((_, COMPARISON))) {
                let sign = self.span();
                let ExprKind::Binary(_, _, middle) = &left.kind else { unreachable!() };
                let text = format!(" and {}", self.sources.text(middle.span));
                return self.fail(Diagnostic::with_edit("syntax", sign, "comparisons can't be chained", left.span.after(), text));
            }
        }
        Ok(left)
    }

    /// Whether the first `(` of the text belongs to its last `)`.
    fn is_wrapped(&self, expr: &Expr) -> bool {
        let mut depth = 0;
        let text = self.sources.text(expr.span);
        for (i, c) in text.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return i + 1 == text.len();
            }
        }
        false
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let start = self.span();
        match self.peek() {
            TokenKind::Minus => {
                self.advance();
                let value = self.unary()?;
                Ok(Expr { span: start.to(value.span), kind: ExprKind::Unary(UnaryOp::Negate, Box::new(value)) })
            }
            TokenKind::Unsafe => {
                self.advance();
                let value = self.unary()?;
                Ok(Expr { span: start.to(value.span), kind: ExprKind::Unsafe(Box::new(value)) })
            }
            TokenKind::Ampersand => {
                let wrong = "Axiom has no `&`; reading borrows by itself, and changing is written `mut`";
                self.fail(Diagnostic::with_edit("syntax", start, wrong, start, ""))
            }
            _ => self.postfix(),
        }
    }

    pub fn postfix(&mut self) -> Parsed<Expr> {
        let mut value = self.primary()?;
        loop {
            let start = value.span;
            let kind = match self.peek() {
                TokenKind::Dot => {
                    self.advance();
                    let name = self.name("a field or method")?;
                    ExprKind::Member(Box::new(value), name)
                }
                TokenKind::OpenBracket => {
                    let mut args = Vec::new();
                    self.list(&TokenKind::CloseBracket, |p| {
                        let arg = p.expression()?;
                        args.push(p.range_after(arg)?);
                        Ok(())
                    })?;
                    if args.is_empty() {
                        let span = self.last_span();
                        return self.fail(Diagnostic::new("syntax", span, "there is nothing between `[` and `]`", "write an index such as `[0]`, or a type such as `List[int]()`"));
                    }
                    ExprKind::Index(Box::new(value), args)
                }
                TokenKind::OpenParen => {
                    let mut args = Vec::new();
                    self.list(&TokenKind::CloseParen, |p| {
                        args.push(p.argument()?);
                        Ok(())
                    })?;
                    ExprKind::Call(Box::new(value), args)
                }
                TokenKind::Question => {
                    if self.is_choice() {
                        let span = self.span();
                        return self.fail(Diagnostic::new("syntax", span, "Axiom has no `a ? b : c`", "use `match a { ... }` with a line for `true => b` and one for `false => c`"));
                    }
                    self.advance();
                    ExprKind::Try(Box::new(value))
                }
                TokenKind::Newline if self.peek_at(1) == &TokenKind::Dot => {
                    let gap = self.last_span().after().to(self.tokens[self.at + 1].span.before());
                    let error = Diagnostic::with_edit("syntax", self.tokens[self.at + 1].span, "a line break ends the statement, so a line can't start with `.`", gap, "");
                    self.errors.push(error);
                    self.advance();
                    continue;
                }
                _ => match self.foreign_suffix(value)? {
                    Ok(changed) => {
                        value = changed;
                        continue;
                    }
                    Err(value) => return Ok(value),
                },
            };
            value = Expr { kind, span: start.to(self.last_span()) };
        }
    }

    pub fn argument(&mut self) -> Parsed<Arg> {
        let mut name = None;
        if matches!(self.peek(), TokenKind::Name(_)) && self.peek_at(1) == &TokenKind::Colon {
            name = Some(self.name("a field")?);
            self.advance();
        }
        // `own fn(...)` is a closure that takes its variables over.
        let closure = self.peek() == &TokenKind::Own && self.peek_at(1) == &TokenKind::Fn;
        let mode = if closure { Mode::Read } else { self.mode() };
        if mode == Mode::Own {
            let span = self.last_span();
            self.errors.push(Diagnostic::with_edit("syntax", span, "`own` is only written in the signature, not in the call", span, ""));
        }
        Ok(Arg { mode, name, value: self.expression()? })
    }

    /// After an expression that may start a range: reads `..end`.
    pub fn range_after(&mut self, start: Expr) -> Parsed<Expr> {
        if self.peek() != &TokenKind::DotDot {
            return Ok(start);
        }
        let sign = self.advance().span;
        if self.peek() == &TokenKind::Equal {
            let span = self.span();
            return self.fail(Diagnostic::new("syntax", span, "a range never includes its end", "write the end plus 1: `0..n + 1`"));
        }
        if matches!(self.peek(), TokenKind::CloseBracket | TokenKind::OpenBrace) {
            return self.fail(Diagnostic::new("syntax", sign, "a range always has a start and an end", "write the end after `..`, such as `1..xs.len()`"));
        }
        let end = self.expression()?;
        let span = start.span.to(end.span);
        Ok(Expr { kind: ExprKind::Range(Box::new(start), Box::new(end)), span })
    }

    fn primary(&mut self) -> Parsed<Expr> {
        self.foreign_prefix();
        self.no_foreign_closure()?;
        let start = self.span();
        let kind = match self.peek().clone() {
            TokenKind::Int(value) => {
                self.advance();
                ExprKind::Int(value)
            }
            TokenKind::Float(value) => {
                self.advance();
                ExprKind::Float(value)
            }
            TokenKind::True | TokenKind::False => ExprKind::Bool(self.advance().kind == TokenKind::True),
            TokenKind::Text(parts) => {
                self.advance();
                let mut pieces = Vec::new();
                for part in parts {
                    pieces.push(match part {
                        TextPart::Text(text) => TextPiece::Text(text),
                        TextPart::Value(tokens) => TextPiece::Value(self.embedded(tokens)?),
                    });
                }
                ExprKind::Text(pieces)
            }
            TokenKind::Name(name) => {
                self.advance();
                ExprKind::Name(name)
            }
            TokenKind::OpenParen => {
                self.advance();
                let inner = self.expression()?;
                if self.peek() == &TokenKind::Comma {
                    let span = self.span();
                    return self.fail(Diagnostic::new("syntax", span, "Axiom has no tuples", "declare a `struct` with a named field for each value"));
                }
                let end = self.expect(&TokenKind::CloseParen, "to close the parentheses")?;
                return Ok(Expr { kind: inner.kind, span: start.to(end) });
            }
            TokenKind::OpenBracket => {
                let mut items = Vec::new();
                self.list(&TokenKind::CloseBracket, |p| {
                    items.push(p.expression()?);
                    if items.len() == 1 && p.peek() == &TokenKind::Colon {
                        return p.no_map_literal(start);
                    }
                    Ok(())
                })?;
                ExprKind::List(items)
            }
            TokenKind::Match => ExprKind::Match(Box::new(self.match_()?)),
            TokenKind::Own if self.peek_at(1) == &TokenKind::Fn => {
                self.advance();
                let word = self.advance().span;
                self.closure(Some(start), word)?
            }
            TokenKind::Fn if self.is_closure() => {
                self.advance();
                self.closure(None, start)?
            }
            TokenKind::Fn | TokenKind::Extern => ExprKind::Type(self.type_()?),
            TokenKind::If => {
                let wrong = "`if` is a statement and has no value";
                return self.fail(Diagnostic::new("syntax", start, wrong, "use `match condition { true => a, ... }` with one case per line, or a `var` that the `if` sets"));
            }
            TokenKind::OpenBrace => return self.no_map_literal(start),
            other => {
                let wrong = format!("expected a value, found {}", other.describe());
                return self.fail(Diagnostic::new("syntax", start, wrong, "write a value here, or remove what comes before it"));
            }
        };
        Ok(Expr { kind, span: start.to(self.last_span()) })
    }

    /// Parses the tokens of a `{value}` inside a text.
    fn embedded(&mut self, mut tokens: Vec<Token>) -> Parsed<Expr> {
        let Some(last) = tokens.last().map(|t| t.span.after()) else { return Err(crate::parser::Failed) };
        tokens.push(Token { kind: TokenKind::End, span: last });
        let mut inner = Parser::new(self.sources, tokens, self.library);
        let result = inner.expression();
        if result.is_ok() && inner.peek() != &TokenKind::End {
            let span = inner.span();
            let wrong = format!("{} can't stand here; `{{ }}` holds one value and no format", inner.peek().describe());
            inner.errors.push(Diagnostic::new("syntax", span, wrong, "keep only the value, and format it with a method such as `x.fixed(2)`"));
        }
        self.errors.append(&mut inner.errors);
        result
    }
}
