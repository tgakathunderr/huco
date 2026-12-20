//! The HUCO parser (spec/02-grammar.md and spec/03-phrases.md).
//!
//! Parsing happens in two passes. The first ([`collect`]) reads only phrase headers
//! and type definitions, so that the second pass knows every phrase pattern before it
//! reads any statement. That is what lets phrases be used before they are defined.

mod collect;
mod defs;
mod expr;
mod phrase;
mod stmt;

pub use phrase::Tables;

use crate::ast::{Ident, Program};
use crate::diag::Diagnostic;
use crate::keywords::{is_hard_reserved, name_suggestion};
use crate::lexer;
use crate::token::{Span, Sym, Tok, Token};

pub(crate) type PResult<T> = Result<T, Diagnostic>;

/// Everything produced by parsing one source file.
pub struct ParseOutput {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    pub tables: Tables,
}

/// Lexes and parses one source file, with the core prelude in scope.
pub fn parse_source(src: &str) -> ParseOutput {
    let (tokens, mut diagnostics) = lexer::lex(src);
    let mut tables = Tables::default();
    collect::load_prelude(&mut tables);
    tables.prelude_count = tables.phrases.len();
    collect::collect(&tokens, &mut tables, &mut diagnostics);
    let (program, parse_diags) = {
        let mut parser = Parser::new(&tokens, &tables);
        let program = parser.parse_program();
        (program, parser.diags)
    };
    diagnostics.extend(parse_diags);
    diagnostics.sort_by_key(|d| d.span.start);
    diagnostics.dedup_by(|a, b| a.code == b.code && a.span == b.span);
    ParseOutput { program, diagnostics, tables }
}

pub(crate) struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
    tables: &'a Tables,
    /// Words that end the expression being parsed (spec §2.2).
    stops: Vec<String>,
    /// Errors from sentences the parser recovered from.
    diags: Vec<Diagnostic>,
    /// Why the last phrase match failed, for better messages.
    last_phrase_error: Option<Diagnostic>,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(toks: &'a [Token], tables: &'a Tables) -> Self {
        Self { toks, pos: 0, tables, stops: Vec::new(), diags: Vec::new(), last_phrase_error: None }
    }

    // ----- token access -----

    fn tok_at(&self, n: usize) -> &'a Token {
        let toks = self.toks;
        &toks[(self.pos + n).min(toks.len() - 1)]
    }

    fn peek(&self) -> &'a Tok {
        &self.tok_at(0).tok
    }

    fn peek_at(&self, n: usize) -> &'a Tok {
        &self.tok_at(n).tok
    }

    fn span(&self) -> Span {
        self.tok_at(0).span
    }

    fn prev_span(&self) -> Span {
        match self.pos {
            0 => self.span(),
            p => self.toks[p - 1].span,
        }
    }

    fn advance(&mut self) {
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
    }

    fn is_word(&self, w: &str) -> bool {
        self.is_word_at(0, w)
    }

    fn is_word_at(&self, n: usize, w: &str) -> bool {
        matches!(self.peek_at(n), Tok::Word(x) if x == w)
    }

    fn eat_word(&mut self, w: &str) -> bool {
        let found = self.is_word(w);
        if found {
            self.advance();
        }
        found
    }

    fn expect_word(&mut self, w: &str) -> PResult<()> {
        if self.eat_word(w) {
            Ok(())
        } else {
            Err(self.expected(&format!("`{w}`")))
        }
    }

    fn is_sym(&self, s: Sym) -> bool {
        matches!(self.peek(), Tok::Sym(x) if *x == s)
    }

    fn eat_sym(&mut self, s: Sym) -> bool {
        let found = self.is_sym(s);
        if found {
            self.advance();
        }
        found
    }

    fn expect_sym(&mut self, s: Sym) -> PResult<()> {
        if self.eat_sym(s) {
            Ok(())
        } else {
            Err(self.expected(&format!("`{}`", s.as_str())))
        }
    }

    fn eat_possessive(&mut self) -> bool {
        let found = matches!(self.peek(), Tok::Possessive);
        if found {
            self.advance();
        }
        found
    }

    fn eat_dedent(&mut self) {
        if matches!(self.peek(), Tok::Dedent) {
            self.advance();
        }
    }

    fn expected(&self, what: &str) -> Diagnostic {
        Diagnostic::new(
            "E0101",
            format!("I expected {what} here, but found {}.", self.peek().describe()),
            self.span(),
        )
    }

    fn at_sentence_end(&self) -> bool {
        matches!(self.peek(), Tok::End | Tok::Dedent | Tok::Eof)
    }

    fn expect_end(&mut self) -> PResult<()> {
        match self.peek() {
            Tok::End => {
                self.advance();
                Ok(())
            }
            Tok::Dedent | Tok::Eof => Ok(()),
            other => Err(Diagnostic::new(
                "E0101",
                format!("I didn't expect {} here; the sentence should end before it.", other.describe()),
                self.span(),
            )),
        }
    }

    /// Reads a name (a word that is not hard-reserved).
    fn ident(&mut self, what: &str) -> PResult<Ident> {
        match self.peek() {
            Tok::Word(w) if !is_hard_reserved(w) => {
                let id = Ident { name: w.clone(), span: self.span() };
                self.advance();
                Ok(id)
            }
            Tok::Word(w) => Err(Diagnostic::new(
                "E0105",
                format!("`{w}` is a HUCO word, so it can't be used as {what}."),
                self.span(),
            )
            .with_help(name_suggestion(w))),
            _ => Err(self.expected(what)),
        }
    }

    fn type_ident(&mut self, what: &str) -> PResult<Ident> {
        match self.peek() {
            Tok::TypeName(n) => {
                let id = Ident { name: n.clone(), span: self.span() };
                self.advance();
                Ok(id)
            }
            _ => Err(self.expected(what)),
        }
    }

    // ----- stop words -----

    fn is_stop(&self, w: &str) -> bool {
        self.stops.iter().any(|s| s == w)
    }

    fn with_stops<T>(&mut self, words: &[&str], f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let saved = self.stops.len();
        self.stops.extend(words.iter().map(|w| w.to_string()));
        let result = f(self);
        self.stops.truncate(saved);
        result
    }

    /// Parentheses hide outer stop words.
    fn without_stops<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let saved = std::mem::take(&mut self.stops);
        let result = f(self);
        self.stops = saved;
        result
    }

    // ----- program and recovery -----

    fn parse_program(&mut self) -> Program {
        let mut items = Vec::new();
        while !matches!(self.peek(), Tok::Eof) {
            let before = self.pos;
            match self.parse_top_sentence() {
                Ok(Some(item)) => items.push(item),
                Ok(None) => {}
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
            if self.pos == before {
                self.advance();
            }
        }
        Program { items }
    }

    /// Parses indented lines until the block ends, recovering from errors line by line.
    /// The `Indent` must already be consumed; the closing `Dedent` is consumed here.
    fn parse_indented<T>(&mut self, mut line: impl FnMut(&mut Self) -> PResult<Option<T>>) -> Vec<T> {
        let mut out = Vec::new();
        while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
            if matches!(self.peek(), Tok::End) {
                self.advance();
                continue;
            }
            let before = self.pos;
            match line(self) {
                Ok(Some(x)) => out.push(x),
                Ok(None) => {}
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
            if self.pos == before {
                self.advance();
            }
        }
        self.eat_dedent();
        out
    }

    /// Skips the rest of a broken sentence (and any block it opened), plus any
    /// `otherwise` / `if it fails` parts that belonged to it.
    fn recover(&mut self) {
        loop {
            self.skip_sentence();
            let belongs = self.is_word("otherwise")
                || (self.is_word("if") && self.is_word_at(1, "it") && self.is_word_at(2, "fails"));
            if !belongs {
                break;
            }
        }
    }

    fn skip_sentence(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::End if depth == 0 => {
                    self.advance();
                    return;
                }
                Tok::Indent => {
                    depth += 1;
                    self.advance();
                }
                Tok::Dedent => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                    self.advance();
                    if depth == 0 {
                        return;
                    }
                }
                _ => self.advance(),
            }
        }
    }
}
