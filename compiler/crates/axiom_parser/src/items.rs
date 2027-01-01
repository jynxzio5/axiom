use crate::parser::{Parsed, Parser};
use axiom_ast::*;
use axiom_diagnostics::{Diagnostic, Span};
use axiom_lexer::{TextPart, TokenKind};

impl Parser<'_> {
    pub fn file(&mut self) -> File {
        let mut file = File::default();
        loop {
            self.skip_newlines();
            if self.peek() == &TokenKind::End {
                return file;
            }
            let before = self.at;
            match self.item() {
                Ok(item) => file.items.push(item),
                Err(_) => {
                    self.skip_line();
                    // A `}` left over from the broken item.
                    self.accept(&TokenKind::CloseBrace);
                }
            }
            if self.at == before {
                self.advance();
            }
        }
    }

    fn item(&mut self) -> Parsed<Item> {
        let start = self.span();
        let public = self.accept(&TokenKind::Pub);
        let kind = self.item_kind()?;
        let span = start.to(self.last_span());
        self.end_of_line("this declaration")?;
        Ok(Item { public, kind, span })
    }

    fn item_kind(&mut self) -> Parsed<ItemKind> {
        let start = self.span();
        if self.library && self.is_name("builtin") {
            self.advance();
            if self.peek() == &TokenKind::Fn {
                // Without a body: written in the runtime.
                return Ok(ItemKind::Function(self.signature(false)?));
            }
            let name = self.name("a built-in type")?;
            let generics = self.generics()?;
            let interfaces = self.interfaces()?;
            let mut methods = Vec::new();
            self.lines("to start the methods", |p| {
                let public = p.accept(&TokenKind::Pub);
                let mut function = p.signature(false)?;
                if p.peek() == &TokenKind::OpenBrace {
                    function.body = Some(p.block("to start the function body")?);
                }
                methods.push(Method { public, function });
                p.end_of_line("this method")
            })?;
            return Ok(ItemKind::Builtin(Builtin { name, generics, interfaces, methods }));
        }
        match self.peek().clone() {
            TokenKind::Use => {
                self.advance();
                let path = self.path("a module")?;
                let alias = if self.accept(&TokenKind::As) { Some(self.name("the module here")?) } else { None };
                Ok(ItemKind::Use(Use { path, alias, span: start.to(self.last_span()) }))
            }
            TokenKind::Const => {
                self.advance();
                let name = self.name("the constant")?;
                if let Some((span, _)) = self.written_type()? {
                    self.no_type_here(&name, span);
                }
                self.expect(&TokenKind::Equal, "before the constant's value")?;
                Ok(ItemKind::Const(Const { name, value: self.expression()? }))
            }
            TokenKind::Struct => self.struct_(false),
            TokenKind::Enum => self.enum_(),
            TokenKind::Interface => {
                self.advance();
                let name = self.name("the interface")?;
                let mut methods = Vec::new();
                self.lines("to start the interface", |p| {
                    methods.push(p.signature(false)?);
                    p.end_of_line("this method")
                })?;
                Ok(ItemKind::Interface(Interface { name, methods }))
            }
            TokenKind::Fn => Ok(ItemKind::Function(self.function()?)),
            TokenKind::Extern => match self.peek_at(1).clone() {
                TokenKind::Struct => {
                    self.advance();
                    self.struct_(true)
                }
                TokenKind::Fn => {
                    self.advance();
                    let mut function = self.function()?;
                    function.external = true;
                    Ok(ItemKind::Function(function))
                }
                TokenKind::Text(parts) => {
                    self.advance();
                    self.advance();
                    let library = match &parts[..] {
                        [TextPart::Text(text)] => text.clone(),
                        _ => {
                            let span = self.last_span();
                            return self.fail(Diagnostic::new("syntax", span, "this is not the name of a C library", "write the plain library name, such as `\"user32\"`"));
                        }
                    };
                    let mut functions = Vec::new();
                    self.lines("to start the list of C functions", |p| {
                        let public = p.accept(&TokenKind::Pub);
                        functions.push(Method { public, function: p.signature(true)? });
                        p.end_of_line("this function")
                    })?;
                    Ok(ItemKind::Extern(ExternBlock { library, functions }))
                }
                _ => {
                    let wrong = "`extern` must be followed by a C library's name in quotes, `struct` or `fn`";
                    self.fail(Diagnostic::new("syntax", start, wrong, "write `extern \"library\" { ... }`, `extern struct` or `extern fn`"))
                }
            },
            TokenKind::Let | TokenKind::Var => {
                let wrong = "a variable can't stand outside a function";
                self.fail(Diagnostic::new("syntax", start, wrong, "make it a `const`, or move it into a function"))
            }
            TokenKind::Name(word) => {
                let result = self.foreign_item(&word, start);
                result.unwrap_or_else(|| self.no_item(start))
            }
            _ => self.no_item(start),
        }
    }

    fn no_item(&mut self, start: Span) -> Parsed<ItemKind> {
        let wrong = format!("{} can't stand outside a function", self.peek().describe());
        let fix = "move it into a function such as `fn main() { ... }`; only `use`, `const`, `extern`, `struct`, `enum`, `interface` and `fn` stand outside";
        self.fail(Diagnostic::new("syntax", start, wrong, fix))
    }

    /// Reads the type in `let x: int = 1`, with the span from the `:` on. Axiom never writes it.
    pub fn written_type(&mut self) -> Parsed<Option<(Span, Type)>> {
        if self.peek() != &TokenKind::Colon {
            return Ok(None);
        }
        let start = self.advance().span;
        let ty = self.type_()?;
        Ok(Some((start.to(self.last_span()), ty)))
    }

    pub fn no_type_here(&mut self, name: &Name, span: Span) {
        let wrong = format!("the type of `{}` is not written, it comes from the value", name.text);
        self.errors.push(Diagnostic::with_edit("syntax", span, wrong, span, ""));
    }

    fn generics(&mut self) -> Parsed<Vec<Generic>> {
        let mut generics = Vec::new();
        if self.peek() == &TokenKind::OpenBracket {
            self.list(&TokenKind::CloseBracket, |p| {
                let name = p.name("a type parameter")?;
                let mut bounds = Vec::new();
                if p.accept(&TokenKind::Colon) {
                    bounds.push(p.type_()?);
                    while p.accept(&TokenKind::Plus) {
                        bounds.push(p.type_()?);
                    }
                }
                generics.push(Generic { name, bounds });
                Ok(())
            })?;
        }
        Ok(generics)
    }

    fn interfaces(&mut self) -> Parsed<Vec<Type>> {
        let mut interfaces = Vec::new();
        if self.accept(&TokenKind::Colon) {
            interfaces.push(self.type_()?);
            while self.accept(&TokenKind::Comma) {
                interfaces.push(self.type_()?);
            }
        }
        Ok(interfaces)
    }

    /// Reports a `,` at the end of a field or variant, where a line break is enough.
    fn no_comma(&mut self, what: &str) {
        if self.peek() == &TokenKind::Comma {
            let span = self.advance().span;
            let error = if self.peek() == &TokenKind::Newline {
                Diagnostic::with_edit("syntax", span, format!("a {what} ends with the line, without `,`"), span, "")
            } else {
                Diagnostic::new("syntax", span, format!("each {what} stands on its own line"), "start a new line instead of the `,`")
            };
            self.errors.push(error);
            // Go on as if the line had ended.
            if self.peek() != &TokenKind::Newline {
                self.at -= 1;
                self.tokens[self.at].kind = TokenKind::Newline;
            }
        }
    }

    fn method(&mut self, public: bool) -> Parsed<Method> {
        let function = self.function()?;
        self.end_of_line("this method")?;
        Ok(Method { public, function })
    }

    fn struct_(&mut self, external: bool) -> Parsed<ItemKind> {
        self.advance();
        let name = self.name("the struct")?;
        let generics = self.generics()?;
        let interfaces = self.interfaces()?;
        let (mut fields, mut methods) = (Vec::new(), Vec::new());
        self.lines("to start the struct", |p| {
            let public = p.accept(&TokenKind::Pub);
            if p.peek() == &TokenKind::Fn {
                methods.push(p.method(public)?);
                return Ok(());
            }
            let name = p.name("a field")?;
            p.expect(&TokenKind::Colon, "between the field's name and type")?;
            let ty = p.type_()?;
            fields.push(Field { public, name, ty });
            p.no_default()?;
            p.no_comma("field");
            p.end_of_line("this field")
        })?;
        Ok(ItemKind::Struct(Struct { name, external, generics, interfaces, fields, methods }))
    }

    fn enum_(&mut self) -> Parsed<ItemKind> {
        self.advance();
        let name = self.name("the enum")?;
        let generics = self.generics()?;
        let interfaces = self.interfaces()?;
        let (mut variants, mut methods) = (Vec::new(), Vec::new());
        self.lines("to start the enum", |p| {
            let public = p.accept(&TokenKind::Pub);
            if p.peek() == &TokenKind::Fn {
                methods.push(p.method(public)?);
                return Ok(());
            }
            let name = p.name("a variant")?;
            let mut fields = Vec::new();
            if p.peek() == &TokenKind::OpenParen {
                p.list(&TokenKind::CloseParen, |p| {
                    fields.push(p.type_()?);
                    Ok(())
                })?;
            }
            variants.push(Variant { name, fields });
            p.no_comma("variant");
            p.end_of_line("this variant")
        })?;
        Ok(ItemKind::Enum(Enum { name, generics, interfaces, variants, methods }))
    }

    fn function(&mut self) -> Parsed<Function> {
        let mut function = self.signature(false)?;
        function.body = Some(self.block("to start the function body")?);
        Ok(function)
    }

    /// `fn name[T](a: A) -> B from a`, without a body.
    fn signature(&mut self, external: bool) -> Parsed<Function> {
        let start = self.span();
        self.expect(&TokenKind::Fn, "to start a function")?;
        let name = self.name("the function")?;
        let generics = self.generics()?;
        if self.peek() != &TokenKind::OpenParen {
            self.expect(&TokenKind::OpenParen, "to start the parameters")?;
        }
        let params = self.params(false)?;
        let mut result = None;
        let mut from = None;
        self.no_colon_result()?;
        if self.accept(&TokenKind::Arrow) && !self.no_empty_result() {
            result = Some(self.type_()?);
            if self.is_name("from") {
                self.advance();
                from = Some(self.name("the parameter that the result borrows from")?);
            }
        }
        Ok(Function { name, generics, params, result, from, body: None, external, span: start.to(self.last_span()) })
    }

    pub fn no_colon_result(&mut self) -> Parsed<()> {
        if self.peek() == &TokenKind::Colon {
            let span = self.span();
            return self.fail(Diagnostic::with_edit("syntax", span, "the result type is written after `->`", span, " ->"));
        }
        Ok(())
    }

    /// Reads `(a: A, mut b: B)`. A `closure` may leave out types here; the checker knows more about them.
    pub fn params(&mut self, closure: bool) -> Parsed<Vec<Param>> {
        let mut params = Vec::new();
        self.list(&TokenKind::CloseParen, |p| {
            let mut mode = p.mode();
            let name = p.name("a parameter")?;
            let ty = if name.text == "self" || closure && p.peek() != &TokenKind::Colon {
                None
            } else {
                if p.peek() != &TokenKind::Colon {
                    let wrong = format!("the parameter `{}` has no type", name.text);
                    let fix = format!("write its type after it, such as `{}: int`", name.text);
                    return p.fail(Diagnostic::new("syntax", name.span, wrong, fix));
                }
                p.advance();
                if matches!(p.peek(), TokenKind::Mut | TokenKind::Own) {
                    let span = p.span();
                    let word = p.peek().spelling().unwrap_or("").to_string();
                    mode = p.mode();
                    let error = Diagnostic::new("syntax", span, format!("`{word}` stands before the parameter's name"), "");
                    p.errors.push(error.edit(name.span.before(), format!("{word} ")).edit(span.to(p.span().before()), ""));
                }
                Some(p.type_()?)
            };
            params.push(Param { mode, name, ty });
            Ok(())
        })?;
        Ok(params)
    }
}
