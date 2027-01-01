//! Habits from other languages: what an agent may write out of routine, each with the exact Axiom form.
//!
//! Where the meaning is clear, the parser reports the habit and goes on as if it had been written
//! correctly, so that the same run also finds the mistakes after it.

use crate::parser::{Parsed, Parser};
use axiom_ast::*;
use axiom_diagnostics::{Diagnostic, Span};
use axiom_lexer::TokenKind;

/// Words that start a statement elsewhere: what is wrong, and what to write.
const STATEMENTS: &[(&str, &str, &str)] = &[
    ("try", "Axiom has no exceptions", "handle a `Result` with `match`, or pass its error up with `?`"),
    ("catch", "Axiom has no exceptions", "handle a `Result` with `match`, or pass its error up with `?`"),
    ("except", "Axiom has no exceptions", "handle a `Result` with `match`, or pass its error up with `?`"),
    ("throw", "Axiom has no exceptions", "let the function return a `Result` and write `return err(...)`"),
    ("raise", "Axiom has no exceptions", "let the function return a `Result` and write `return err(...)`"),
    ("do", "Axiom has no `do` loop", "write `while true { ... }` and leave it with `break`"),
    ("defer", "Axiom has no `defer`", "values are freed by themselves; write other final steps before each `return`"),
];

/// Words that another word replaces.
const WORDS: &[(&str, &str)] = &[("loop", "while true"), ("mut", "var"), ("elif", "else if"), ("switch", "match"), ("foreach", "for"), ("del", "remove")];

const ONE_VARIABLE: &str = "count with `for i in 0..xs.len()` and use `xs[i]`; in a map, `for entry in ages` gives `entry.key` and `entry.value`";

impl Parser<'_> {
    /// The end of a line of code, or of the bracket around an expression.
    fn at_end(&self, ahead: usize) -> bool {
        use TokenKind::*;
        matches!(self.peek_at(ahead), Newline | CloseBrace | CloseParen | CloseBracket | End)
    }

    /// `x++` and `x--`
    pub fn is_step(&self) -> bool {
        matches!((self.peek(), self.peek_at(1)), (TokenKind::Plus, TokenKind::Plus) | (TokenKind::Minus, TokenKind::Minus)) && self.at_end(2)
    }

    pub fn step(&mut self, target: Expr) -> StmtKind {
        let op = if self.advance().kind == TokenKind::Plus { BinaryOp::Add } else { BinaryOp::Subtract };
        let end = self.advance().span;
        let sign = op.sign();
        let signs = target.span.after().to(end);
        self.errors.push(Diagnostic::with_edit("syntax", signs, format!("Axiom has no `{sign}{sign}`"), signs, format!(" {sign}= 1")));
        StmtKind::Assign { target, op: Some(op), value: Expr { kind: ExprKind::Int(1), span: end } }
    }

    /// Statements that don't exist here. Returns nothing if the statement is fine so far.
    pub fn foreign_statement(&mut self, start: Span) -> Option<Parsed<StmtKind>> {
        if self.peek() == &TokenKind::Const {
            self.errors.push(Diagnostic::with_edit("syntax", start, "`const` stands outside of functions; a value inside one is declared with `let`", start, "let"));
            let at = self.at;
            self.tokens[at].kind = TokenKind::Let;
            return Some(self.statement().map(|s| s.kind));
        }
        if self.peek() == &TokenKind::Fn && matches!(self.peek_at(1), TokenKind::Name(_)) {
            return Some(self.inner_function());
        }
        let TokenKind::Name(word) = self.peek().clone() else { return None };
        let block = self.peek_at(1) == &TokenKind::OpenBrace;
        if !block && !matches!(self.peek_at(1), TokenKind::Name(_) | TokenKind::Match | TokenKind::If) {
            return None;
        }
        if let Some((_, wrong, fix)) = STATEMENTS.iter().find(|(foreign, ..)| *foreign == word) {
            return Some(self.fail(Diagnostic::new("syntax", start, *wrong, *fix)));
        }
        let (_, own) = WORDS.iter().find(|(foreign, _)| *foreign == word)?;
        Some(self.fail(Diagnostic::with_edit("syntax", start, format!("Axiom has no `{word}`; it is written `{own}`"), start, *own)))
    }

    /// `if let` and `while let`
    pub fn no_let_condition(&mut self, word: &str) -> Parsed<()> {
        if !matches!(self.peek(), TokenKind::Let | TokenKind::Var) {
            return Ok(());
        }
        let fix = if word == "if" { "use `match` with a case for `some(x)` and one for `none`" } else { "write `while true` with a `match` inside whose `none` case is `break`" };
        let span = self.span();
        self.fail(Diagnostic::new("syntax", span, format!("Axiom has no `{word} let`"), fix))
    }

    /// The part after `for`, when it isn't `name in items`.
    pub fn foreign_loop(&mut self) -> Parsed<()> {
        let span = self.span();
        if self.peek() == &TokenKind::OpenParen {
            let pair = matches!((self.peek_at(1), self.peek_at(2)), (TokenKind::Name(_), TokenKind::Comma));
            let (wrong, fix) = if pair {
                ("a loop has one variable", ONE_VARIABLE)
            } else {
                ("a loop is written without parentheses", "count with `for i in 0..n { ... }`, or write `while condition { ... }`")
            };
            return self.fail(Diagnostic::new("syntax", span, wrong, fix));
        }
        if matches!(self.peek(), TokenKind::Name(_)) && self.peek_at(1) == &TokenKind::Comma {
            return self.fail(Diagnostic::new("syntax", span, "a loop has one variable", ONE_VARIABLE));
        }
        Ok(())
    }

    /// Words in front of a value: `new User(...)` and `f"..."`.
    pub fn foreign_prefix(&mut self) {
        let span = self.span();
        let TokenKind::Name(word) = self.peek().clone() else { return };
        let error = match self.peek_at(1) {
            TokenKind::Name(_) if word == "new" => Diagnostic::with_edit("syntax", span, "a value is created without `new`", span.to(self.tokens[self.at + 1].span.before()), ""),
            TokenKind::Text(_) if self.tokens[self.at + 1].span.start == span.end => {
                Diagnostic::with_edit("syntax", span, format!("a text has no `{word}` in front; every text can hold values in `{{ }}`"), span, "")
            }
            _ => return,
        };
        self.errors.push(error);
        self.advance();
    }

    /// Things after a value that continue it in other languages. Returns the value as Axiom writes it.
    pub fn foreign_suffix(&mut self, value: Expr) -> Parsed<Result<Expr, Expr>> {
        let whole = |p: &Self| value.span.to(p.last_span());
        match self.peek() {
            // `x as float`
            TokenKind::As => {
                self.advance();
                let ty = self.type_()?;
                let span = whole(self);
                let text = format!("{}({})", self.sources.text(ty.span), self.sources.text(value.span));
                self.errors.push(Diagnostic::with_edit("syntax", span, "a number is converted by calling its new type", span, text));
                let callee = Expr { span: ty.span, kind: ExprKind::Type(ty) };
                Ok(Ok(Expr { kind: ExprKind::Call(Box::new(callee), vec![Arg { mode: Mode::Read, name: None, value }]), span }))
            }
            // `User { name: "Ada" }`
            TokenKind::OpenBrace if matches!(&value.kind, ExprKind::Name(n) if n.starts_with(char::is_uppercase)) && self.starts_field() => {
                let open = self.advance().span;
                let mut args = Vec::new();
                loop {
                    self.skip_newlines();
                    if self.peek() == &TokenKind::CloseBrace {
                        break;
                    }
                    args.push(self.argument()?);
                    self.skip_newlines();
                    if !self.accept(&TokenKind::Comma) && self.peek() != &TokenKind::CloseBrace {
                        self.expect(&TokenKind::CloseBrace, "after the last field")?;
                    }
                }
                let last = self.last_span();
                let first = self.sources.text(open.to(self.span()))[1..].len() - self.sources.text(open.to(self.span()))[1..].trim_start_matches(' ').len();
                let close = self.advance().span;
                // The spaces inside the braces go with them.
                let gap = Span { end: open.end + first as u32, ..value.span.after().to(open) };
                let between = last.after().to(close);
                let close = if self.sources.text(between).trim_end_matches('}').chars().all(|c| c == ' ') { between } else { close };
                self.errors.push(Diagnostic::new("syntax", open, "a struct is created with parentheses", "").edit(gap, "(").edit(close, ")"));
                Ok(Ok(Expr { span: whole(self), kind: ExprKind::Call(Box::new(value), args) }))
            }
            // `key in ages` and `key not in ages`
            TokenKind::In | TokenKind::Not if self.peek() == &TokenKind::In || self.peek_at(1) == &TokenKind::In => {
                let not = self.accept(&TokenKind::Not);
                let word = self.advance().span;
                let items = self.postfix()?;
                let span = whole(self);
                let text = format!("{}{}.contains({})", if not { "not " } else { "" }, self.sources.text(items.span), self.sources.text(value.span));
                self.errors.push(Diagnostic::with_edit("syntax", word, "a list, map or text is asked with `contains`", span, text));
                let name = Name { text: "contains".to_string(), span: word };
                let callee = Expr { kind: ExprKind::Member(Box::new(items), name), span };
                let call = Expr { kind: ExprKind::Call(Box::new(callee), vec![Arg { mode: Mode::Read, name: None, value }]), span };
                Ok(Ok(if not { Expr { kind: ExprKind::Unary(UnaryOp::Not, Box::new(call)), span } } else { call }))
            }
            _ => Ok(Err(value)),
        }
    }

    /// `{"a": 1}` and `["a": 1]`
    pub fn no_map_literal<T>(&mut self, span: Span) -> Parsed<T> {
        let fix = "create an empty one with `Map[str, int]()`, with the types of its keys and values, and add each with `.set(key, value)`";
        self.fail(Diagnostic::new("syntax", span, "a map has no short form with its content", fix))
    }

    /// Whether a `{` is followed by `name:`, possibly on the next line.
    fn starts_field(&self) -> bool {
        let at = if self.peek_at(1) == &TokenKind::Newline { 2 } else { 1 };
        matches!(self.peek_at(at), TokenKind::Name(_)) && self.peek_at(at + 1) == &TokenKind::Colon
    }

    /// `a ? b : c`, seen after the `?`.
    pub fn is_choice(&self) -> bool {
        use TokenKind::*;
        matches!(self.peek_at(1), Int(_) | Float(_) | Text(_) | Name(_) | True | False | OpenParen) && self.tokens[self.at].span.start > self.last_span().end
    }

    /// `->` or `:` where a case has `=>`.
    pub fn case_arrow(&mut self) -> Parsed<()> {
        if matches!(self.peek(), TokenKind::Arrow | TokenKind::Colon) {
            let span = self.advance().span;
            self.errors.push(Diagnostic::with_edit("syntax", span, "a case is written with `=>`", span, "=>"));
            return Ok(());
        }
        self.expect(&TokenKind::FatArrow, "after the pattern").map(|_| ())
    }

    /// `age: int = 5`
    pub fn no_default(&mut self) -> Parsed<()> {
        if self.peek() == &TokenKind::Equal {
            let start = self.last_span().after();
            self.advance();
            self.expression()?;
            let span = start.to(self.last_span());
            let error = Diagnostic::new("syntax", span, "a field has no default value", "give the value where the struct is created");
            self.errors.push(error.edit(span, ""));
        }
        Ok(())
    }

    /// `-> void`
    pub fn no_empty_result(&mut self) -> bool {
        let TokenKind::Name(word) = self.peek().clone() else { return false };
        let empty = matches!(word.as_str(), "void" | "None" | "Unit" | "unit" | "Nothing") && matches!(self.peek_at(1), TokenKind::OpenBrace | TokenKind::Newline);
        if empty {
            let arrow = self.tokens[self.at - 2].span.after().to(self.span());
            self.advance();
            self.errors.push(Diagnostic::with_edit("syntax", arrow, "a function without a result has no `->`", arrow, ""));
        }
        empty
    }

    /// `List[int] = []` after a variable's name: the type belongs to the value.
    pub fn typed_empty_list(&mut self, types: Span, ty: &Type, value: &mut Expr) -> bool {
        if !matches!(&value.kind, ExprKind::List(items) if items.is_empty()) {
            return false;
        }
        let span = types.to(value.span);
        let text = format!(" = {}()", self.sources.text(ty.span));
        self.errors.push(Diagnostic::with_edit("syntax", span, "an empty list is written with its type, and a variable without", span, text));
        value.kind = ExprKind::Call(Box::new(Expr { kind: ExprKind::Type(ty.clone()), span: ty.span }), Vec::new());
        true
    }

    /// Words that start a declaration elsewhere.
    pub fn foreign_item(&mut self, word: &str, start: Span) -> Option<Parsed<ItemKind>> {
        let known = [
            ("def", "fn"), ("func", "fn"), ("function", "fn"), ("fun", "fn"), ("import", "use"), ("using", "use"), ("class", "struct"), ("record", "struct"),
            ("trait", "interface"), ("protocol", "interface"), ("public", "pub"), ("export", "pub"), ("static", "const"),
        ];
        if let Some((_, own)) = known.iter().find(|(foreign, _)| *foreign == word) {
            return Some(self.fail(Diagnostic::with_edit("syntax", start, format!("Axiom has no `{word}`; it is written `{own}`"), start, *own)));
        }
        let (wrong, fix) = match word {
            "impl" => ("the methods of a type stand inside its braces", "move them into `struct Name { ... }`; `struct Name: Show { ... }` names an interface"),
            "from" => ("Axiom uses whole modules", "write `use std.fs`, and then `fs.read_text(...)`"),
            "type" | "typedef" => ("Axiom has no second names for types", "use the type's own name, or declare a `struct` around it"),
            _ => return None,
        };
        Some(self.fail(Diagnostic::new("syntax", start, wrong, fix)))
    }
}
