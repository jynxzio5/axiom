use crate::parser::{Parsed, Parser};
use axiom_ast::{Mode, Name, Type, TypeKind};
use axiom_diagnostics::Diagnostic;
use axiom_lexer::TokenKind;

impl Parser<'_> {
    pub fn type_(&mut self) -> Parsed<Type> {
        let start = self.span();
        let external = self.accept(&TokenKind::Extern);
        if external || self.peek() == &TokenKind::Fn {
            self.expect(&TokenKind::Fn, "for a function type")?;
            if self.peek() != &TokenKind::OpenParen {
                self.expect(&TokenKind::OpenParen, "to start the parameter types")?;
            }
            let mut params = Vec::new();
            self.list(&TokenKind::CloseParen, |p| {
                let mode = p.mode();
                params.push((mode, p.type_()?));
                Ok(())
            })?;
            let result = if self.accept(&TokenKind::Arrow) { Some(Box::new(self.type_()?)) } else { None };
            return Ok(Type { kind: TypeKind::Function { external, params, result }, span: start.to(self.last_span()) });
        }
        if matches!(self.peek(), TokenKind::Ampersand | TokenKind::Star) {
            let sign = self.advance();
            let wrong = "Axiom has no reference types; every parameter that isn't `mut` or `own` is only read";
            self.errors.push(Diagnostic::with_edit("syntax", sign.span, wrong, sign.span, ""));
        }
        if self.peek() == &TokenKind::OpenBracket {
            let wrong = "a list type is written `List[T]`";
            return self.fail(Diagnostic::with_edit("syntax", start, wrong, start.before(), "List"));
        }
        let path = self.path("a type")?;
        let mut args = Vec::new();
        if self.peek() == &TokenKind::OpenBracket {
            self.list(&TokenKind::CloseBracket, |p| {
                args.push(p.type_()?);
                Ok(())
            })?;
        } else if self.peek() == &TokenKind::Less {
            let span = self.span();
            return self.fail(Diagnostic::new("syntax", span, "type arguments are written in `[ ]`", "write `[` instead of `<` and `]` instead of `>`"));
        }
        if self.peek() == &TokenKind::Question {
            let span = self.span();
            self.advance();
            let ty = self.sources.text(start.to(span.before()));
            self.errors.push(Diagnostic::with_edit("syntax", span, "a value that may be missing has the type `Option[T]`", start.to(span), format!("Option[{ty}]")));
        }
        Ok(Type { kind: TypeKind::Named { path, args }, span: start.to(self.last_span()) })
    }

    /// `name` or `module.name`
    pub fn path(&mut self, what: &str) -> Parsed<Vec<Name>> {
        let mut path = vec![self.name(what)?];
        while self.accept(&TokenKind::Dot) {
            path.push(self.name(what)?);
        }
        Ok(path)
    }

    /// An optional `mut` or `own`.
    pub fn mode(&mut self) -> Mode {
        if self.accept(&TokenKind::Mut) {
            Mode::Mut
        } else if self.accept(&TokenKind::Own) {
            Mode::Own
        } else {
            Mode::Read
        }
    }
}
