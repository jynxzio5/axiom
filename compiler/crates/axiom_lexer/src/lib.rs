//! Turns source text into tokens.
//!
//! A line break ends a statement, so it is a token of its own. Inside `( )` and `[ ]` it means nothing and is left out.

mod lexer;
mod token;

pub use lexer::lex;
pub use token::{TextPart, Token, TokenKind};
