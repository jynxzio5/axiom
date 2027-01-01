use crate::parser::{Parsed, Parser};
use axiom_ast::*;
use axiom_diagnostics::{Diagnostic, Span};
use axiom_lexer::TokenKind;

impl Parser<'_> {
    pub fn block(&mut self, what: &str) -> Parsed<Block> {
        let start = self.span();
        let mut statements = Vec::new();
        let end = self.lines(what, |p| {
            statements.push(p.statement()?);
            p.end_of_line("this statement")
        })?;
        Ok(Block { statements, span: start.to(end) })
    }

    pub fn statement(&mut self) -> Parsed<Stmt> {
        let start = self.span();
        let kind = self.statement_kind(start)?;
        Ok(Stmt { kind, span: start.to(self.last_span()) })
    }

    fn statement_kind(&mut self, start: Span) -> Parsed<StmtKind> {
        match self.peek().clone() {
            TokenKind::Let | TokenKind::Var => {
                let mutable = self.advance().kind == TokenKind::Var;
                if self.peek() == &TokenKind::Mut {
                    let span = start.to(self.advance().span);
                    self.errors.push(Diagnostic::with_edit("syntax", span, "a variable that can change is declared with `var`", span, "var"));
                }
                let name = self.name("the variable")?;
                let ty = self.written_type()?;
                self.expect(&TokenKind::Equal, "before the variable's value")?;
                let mut value = self.expression()?;
                if let Some((span, ty)) = ty
                    && !self.typed_empty_list(span, &ty, &mut value)
                {
                    self.no_type_here(&name, span);
                }
                Ok(StmtKind::Let { mutable, name, value })
            }
            TokenKind::Return => {
                self.advance();
                let empty = matches!(self.peek(), TokenKind::Newline | TokenKind::CloseBrace | TokenKind::End);
                Ok(StmtKind::Return(if empty { None } else { Some(self.expression()?) }))
            }
            TokenKind::If => self.if_(),
            TokenKind::While => {
                self.advance();
                self.no_let_condition("while")?;
                let condition = self.expression()?;
                Ok(StmtKind::While { condition, body: self.block("to start the loop body")? })
            }
            TokenKind::For => {
                self.advance();
                self.foreign_loop()?;
                let name = self.name("the loop variable")?;
                self.expect(&TokenKind::In, "after the loop variable")?;
                let own = self.own_word();
                let items = self.expression()?;
                let items = self.range_after(items)?;
                Ok(StmtKind::For { name, own, items, body: self.block("to start the loop body")? })
            }
            TokenKind::Match => Ok(StmtKind::Match(self.match_()?)),
            TokenKind::Break => {
                self.advance();
                Ok(StmtKind::Break)
            }
            TokenKind::Continue => {
                self.advance();
                Ok(StmtKind::Continue)
            }
            TokenKind::Else => self.fail(Diagnostic::new("syntax", start, "this `else` has no `if`", "put `else` on the same line as the `}` of its `if`")),
            _ => match self.foreign_statement(start) {
                Some(result) => result,
                None => self.expression_statement(),
            },
        }
    }

    fn expression_statement(&mut self) -> Parsed<StmtKind> {
        let target = self.expression()?;
        if self.is_step() {
            return Ok(self.step(target));
        }
        let op = match self.peek() {
            TokenKind::Equal => None,
            TokenKind::PlusEqual => Some(BinaryOp::Add),
            TokenKind::MinusEqual => Some(BinaryOp::Subtract),
            TokenKind::StarEqual => Some(BinaryOp::Multiply),
            TokenKind::SlashEqual => Some(BinaryOp::Divide),
            TokenKind::PercentEqual => Some(BinaryOp::Remainder),
            _ => return Ok(StmtKind::Expr(target)),
        };
        self.advance();
        let value = self.expression()?;
        if let (None, ExprKind::Binary(repeated, left, right)) = (op, &value.kind) {
            use BinaryOp::*;
            let short = matches!(repeated, Add | Subtract | Multiply | Divide | Remainder);
            let name = self.sources.text(target.span);
            if short && self.sources.text(left.span) == name {
                let span = target.span.to(value.span);
                let text = format!("{name} {}= {}", repeated.sign(), self.sources.text(right.span));
                let wrong = format!("`{name}` is repeated; changing a value has one form");
                self.errors.push(Diagnostic::with_edit("one-form", span, wrong, span, text));
            }
        }
        Ok(StmtKind::Assign { target, op, value })
    }

    fn if_(&mut self) -> Parsed<StmtKind> {
        self.advance();
        self.no_let_condition("if")?;
        let condition = self.expression()?;
        let then = self.block("to start the `if` body")?;
        if self.peek() == &TokenKind::Newline && self.peek_at(1) == &TokenKind::Else {
            let gap = then.span.after().to(self.tokens[self.at + 1].span.before());
            self.errors.push(Diagnostic::with_edit("syntax", self.tokens[self.at + 1].span, "`else` stands on the same line as the `}` before it", gap, " "));
            self.advance();
        }
        let mut otherwise = None;
        if self.accept(&TokenKind::Else) {
            otherwise = Some(if self.peek() == &TokenKind::If {
                Else::If(Box::new(self.statement()?))
            } else {
                Else::Block(self.block("to start the `else` body")?)
            });
        }
        Ok(StmtKind::If(If { condition, then, otherwise }))
    }

    fn own_word(&mut self) -> Option<Span> {
        (self.peek() == &TokenKind::Own).then(|| self.advance().span)
    }

    pub fn match_(&mut self) -> Parsed<Match> {
        let start = self.advance().span;
        let own = self.own_word();
        let subject = self.expression()?;
        let head = start.to(self.last_span());
        let mut arms = Vec::new();
        let end = self.lines("to start the cases", |p| {
            let pattern = p.pattern()?;
            p.case_arrow()?;
            arms.push(Arm { pattern, body: p.arm_body()? });
            if p.peek() == &TokenKind::Comma {
                let span = p.advance().span;
                p.errors.push(Diagnostic::with_edit("syntax", span, "a case ends with the line, without `,`", span, ""));
            }
            p.end_of_line("this case")
        })?;
        Ok(Match { own, subject, arms, head, end })
    }

    fn arm_body(&mut self) -> Parsed<ArmBody> {
        if self.peek() == &TokenKind::OpenBrace {
            return Ok(ArmBody::Block(self.block("to start the case")?));
        }
        let statement = self.statement()?;
        Ok(match statement.kind {
            StmtKind::Expr(value) => ArmBody::Value(value),
            StmtKind::Match(inner) => {
                let span = statement.span;
                ArmBody::Value(Expr { kind: ExprKind::Match(Box::new(inner)), span })
            }
            _ => ArmBody::Block(Block { span: statement.span, statements: vec![statement] }),
        })
    }
}
