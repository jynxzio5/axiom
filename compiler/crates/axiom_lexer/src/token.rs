use axiom_diagnostics::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// A piece of a text literal: plain text, or the tokens of a `{value}`.
#[derive(Clone, Debug, PartialEq)]
pub enum TextPart {
    Text(String),
    Value(Vec<Token>),
}

macro_rules! tokens {
    (words { $($word:ident $spelling:literal)* } signs { $($sign:ident $sign_spelling:literal)* }) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum TokenKind {
            Name(String),
            Int(u64),
            Float(f64),
            Text(Vec<TextPart>),
            Newline,
            End,
            $($word,)*
            $($sign,)*
        }

        impl TokenKind {
            /// The keyword with this spelling.
            pub fn keyword(name: &str) -> Option<TokenKind> {
                match name { $($spelling => Some(TokenKind::$word),)* _ => None }
            }

            /// The spelling of a keyword or sign.
            pub fn spelling(&self) -> Option<&'static str> {
                match self {
                    $(TokenKind::$word => Some($spelling),)*
                    $(TokenKind::$sign => Some($sign_spelling),)*
                    _ => None,
                }
            }
        }
    };
}

tokens! {
    words {
        And "and" As "as" Break "break" Const "const" Continue "continue" Else "else" Enum "enum" Extern "extern"
        False "false" Fn "fn" For "for" If "if" In "in" Interface "interface" Let "let" Match "match"
        Mut "mut" Not "not" Or "or" Own "own" Pub "pub" Return "return" Struct "struct" True "true" Unsafe "unsafe"
        Use "use" Var "var" While "while"
    }
    signs {
        OpenParen "(" CloseParen ")" OpenBracket "[" CloseBracket "]" OpenBrace "{" CloseBrace "}"
        Comma "," Colon ":" Dot "." DotDot ".." Arrow "->" FatArrow "=>" Question "?"
        Equal "=" EqualEqual "==" NotEqual "!=" Less "<" LessEqual "<=" Greater ">" GreaterEqual ">="
        Plus "+" Minus "-" Star "*" Slash "/" Percent "%"
        PlusEqual "+=" MinusEqual "-=" StarEqual "*=" SlashEqual "/=" PercentEqual "%="
        Ampersand "&" Pipe "|" Caret "^" ShiftLeft "<<" ShiftRight ">>"
    }
}

impl TokenKind {
    /// How messages name this token.
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Name(name) => format!("`{name}`"),
            TokenKind::Int(value) => format!("`{value}`"),
            TokenKind::Float(value) => format!("`{value:?}`"),
            TokenKind::Text(_) => "a text".to_string(),
            TokenKind::Newline => "the end of the line".to_string(),
            TokenKind::End => "the end of the file".to_string(),
            other => format!("`{}`", other.spelling().unwrap_or("?")),
        }
    }
}
