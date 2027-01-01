use crate::Span;

/// A change to the source text that is part of a fix.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub span: Span,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    /// Short stable name of the kind of error, such as `type-mismatch`.
    pub code: &'static str,
    pub span: Span,
    /// What is wrong.
    pub wrong: String,
    /// What to do about it, in words. Edits are described after it automatically.
    pub fix: String,
    /// The fix as exact text changes, when it is one.
    pub edits: Vec<Edit>,
}

impl Diagnostic {
    /// A message whose fix is described in words.
    pub fn new(code: &'static str, span: Span, wrong: impl Into<String>, fix: impl Into<String>) -> Diagnostic {
        Diagnostic { code, span, wrong: wrong.into(), fix: fix.into(), edits: Vec::new() }
    }

    /// A message whose fix is one exact text change. An empty `at` inserts, an empty `text` deletes.
    pub fn with_edit(code: &'static str, span: Span, wrong: impl Into<String>, at: Span, text: impl Into<String>) -> Diagnostic {
        Diagnostic::new(code, span, wrong, "").edit(at, text)
    }

    /// Adds an exact text change to the fix.
    pub fn edit(mut self, span: Span, text: impl Into<String>) -> Diagnostic {
        self.edits.push(Edit { span, text: text.into() });
        self
    }
}
