//! Tokens produced by the lexer (spec/01-lexical.md §1.2).

/// A byte range in the source text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sym {
    LParen,
    RParen,
    Comma,
    Colon,
    Plus,
    Minus,
    Star,
    Slash,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl Sym {
    pub fn as_str(self) -> &'static str {
        match self {
            Sym::LParen => "(",
            Sym::RParen => ")",
            Sym::Comma => ",",
            Sym::Colon => ":",
            Sym::Plus => "+",
            Sym::Minus => "-",
            Sym::Star => "*",
            Sym::Slash => "/",
            Sym::Eq => "=",
            Sym::Ne => "!=",
            Sym::Lt => "<",
            Sym::Gt => ">",
            Sym::Le => "<=",
            Sym::Ge => ">=",
        }
    }
}

/// A piece of a text literal: plain characters, or the tokens of a `{…}` interpolation.
#[derive(Clone, Debug, PartialEq)]
pub enum TextPart {
    Lit(String),
    Interp(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// A word starting with a lowercase letter: a name or keyword.
    Word(String),
    /// A word starting with an uppercase letter.
    TypeName(String),
    Number { text: String, decimal: bool },
    Text(Vec<TextPart>),
    /// `'s` directly after a word.
    Possessive,
    Sym(Sym),
    /// The end of a sentence: a full stop or a line break.
    End,
    Indent,
    Dedent,
    Eof,
}

impl Tok {
    /// How this token is named in error messages.
    pub fn describe(&self) -> String {
        match self {
            Tok::Word(w) => format!("`{w}`"),
            Tok::TypeName(n) => format!("`{n}`"),
            Tok::Number { text, .. } => format!("the number {text}"),
            Tok::Text(_) => "some text".into(),
            Tok::Possessive => "`'s`".into(),
            Tok::Sym(s) => format!("`{}`", s.as_str()),
            Tok::End => "the end of the sentence".into(),
            Tok::Indent => "an indented line".into(),
            Tok::Dedent => "the end of the block".into(),
            Tok::Eof => "the end of the file".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}
