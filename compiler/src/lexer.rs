//! Turns HUCO source text into tokens (spec/01-lexical.md).
//!
//! Besides splitting words, the lexer does three jobs that make the parser simple:
//! it drops articles (`a`, `an`, `the`), it decides where sentences end (full stop or
//! line break, with line continuation), and it turns indentation into `Indent` /
//! `Dedent` tokens.

use crate::diag::Diagnostic;
use crate::keywords::{is_article, is_hard_reserved, CONTINUATION_WORDS};
use crate::token::{Span, Sym, TextPart, Tok, Token};

/// How many columns a (forbidden) tab counts for, so lexing can carry on after the error.
const TAB_WIDTH: usize = 4;
const BOM: char = '\u{feff}';

/// Lexes a whole source file.
pub fn lex(src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer::new(src, 0, false);
    if src.starts_with(BOM) {
        lexer.pos = BOM.len_utf8();
    }
    lexer.run();
    (lexer.toks, lexer.diags)
}

struct Lexer<'s> {
    src: &'s str,
    pos: usize,
    /// Added to every span; non-zero when lexing a `{…}` inside text.
    base: usize,
    /// Lexing a `{…}` interpolation: no sentences or indentation.
    inline: bool,
    toks: Vec<Token>,
    diags: Vec<Diagnostic>,
    indents: Vec<usize>,
    parens: usize,
    /// The previous line ended with `:`, so the next line must open a block.
    expect_indent: bool,
    /// The previous line continues onto this one.
    continuing: bool,
    at_line_start: bool,
    /// The next word is the first word of a sentence (it may be capitalised).
    sentence_start: bool,
}

impl<'s> Lexer<'s> {
    fn new(src: &'s str, base: usize, inline: bool) -> Self {
        Self {
            src,
            pos: 0,
            base,
            inline,
            toks: Vec::new(),
            diags: Vec::new(),
            indents: vec![0],
            parens: 0,
            expect_indent: false,
            continuing: false,
            at_line_start: !inline,
            sentence_start: !inline,
        }
    }

    // ----- character helpers -----

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat_while(&mut self, keep: impl Fn(char) -> bool) {
        while let Some(c) = self.peek() {
            if !keep(c) {
                break;
            }
            self.pos += c.len_utf8();
        }
    }

    fn rest_starts_with(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s)
    }

    // ----- output helpers -----

    fn error(&mut self, code: &'static str, msg: impl Into<String>, start: usize, end: usize) {
        let span = Span::new(self.base + start, self.base + end);
        self.diags.push(Diagnostic::new(code, msg, span));
    }

    fn push(&mut self, tok: Tok, start: usize) {
        self.sentence_start =
            matches!(tok, Tok::End | Tok::Indent | Tok::Dedent | Tok::Sym(Sym::Colon));
        let span = Span::new(self.base + start, self.base + self.pos);
        self.toks.push(Token { tok, span });
    }

    fn last(&self) -> Option<&Tok> {
        self.toks.last().map(|t| &t.tok)
    }

    /// Ends the current sentence, unless it is already ended or empty.
    fn push_end(&mut self, start: usize) {
        match self.last() {
            None | Some(Tok::End | Tok::Indent | Tok::Dedent | Tok::Sym(Sym::Colon)) => {
                self.sentence_start = true;
            }
            _ => self.push(Tok::End, start),
        }
    }

    // ----- main loop -----

    fn run(&mut self) {
        while self.pos < self.src.len() {
            if self.at_line_start {
                self.at_line_start = false;
                if self.parens == 0 && !self.continuing {
                    self.indentation();
                } else {
                    self.eat_while(|c| c == ' ' || c == '\t');
                }
                self.continuing = false;
                continue;
            }
            self.token();
        }
        self.finish();
    }

    fn finish(&mut self) {
        let end = self.src.len();
        self.pos = end;
        if !self.inline {
            self.push_end(end);
            if self.expect_indent {
                self.error("E0009", "The file ends right after a line ending with `:`, so the block is missing.", end, end);
            }
            while self.indents.len() > 1 {
                self.indents.pop();
                self.push(Tok::Dedent, end);
            }
        }
        if self.parens > 0 {
            self.error("E0006", "A `(` was never closed.", end, end);
        }
        self.push(Tok::Eof, end);
    }

    fn token(&mut self) {
        let start = self.pos;
        let Some(c) = self.peek() else { return };
        match c {
            '\n' => {
                self.bump();
                self.newline(start);
            }
            ' ' | '\t' | '\r' => {
                self.bump();
            }
            '-' if self.peek_at(1) == Some('-') => self.skip_comment(),
            '0'..='9' => self.number(),
            '"' | '\u{201C}' => self.text(),
            '.' => {
                self.bump();
                self.push_end(start);
            }
            c if c.is_alphabetic() => self.word(),
            _ => self.symbol(c, start),
        }
    }

    fn skip_comment(&mut self) {
        self.eat_while(|c| c != '\n');
    }

    fn newline(&mut self, start: usize) {
        self.at_line_start = true;
        if self.parens > 0 {
            return;
        }
        let continues = match self.last() {
            Some(Tok::Sym(Sym::Comma | Sym::Plus | Sym::Minus | Sym::Star | Sym::Slash)) => true,
            Some(Tok::Word(w)) => CONTINUATION_WORDS.contains(&w.as_str()),
            _ => false,
        };
        if continues {
            self.continuing = true;
        } else if matches!(self.last(), Some(Tok::Sym(Sym::Colon))) {
            self.expect_indent = true;
        } else {
            self.push_end(start);
        }
    }

    /// Reads the indentation at the start of a line and emits `Indent` / `Dedent`.
    fn indentation(&mut self) {
        let line_start = self.pos;
        let mut col = 0;
        while let Some(c) = self.peek() {
            match c {
                ' ' => col += 1,
                '\t' => {
                    self.error("E0001", "Indentation must use spaces, not tabs.", self.pos, self.pos + 1);
                    col += TAB_WIDTH;
                }
                _ => break,
            }
            self.bump();
        }
        // Blank and comment-only lines don't count.
        if self.peek().is_none() {
            return;
        }
        if self.rest_starts_with("--") {
            self.skip_comment();
        }
        if self.rest_starts_with("\r\n") || self.rest_starts_with("\n") {
            self.eat_while(|c| c == '\r');
            self.bump();
            self.at_line_start = true;
            return;
        }

        let here = self.pos;
        let top = *self.indents.last().unwrap_or(&0);
        if self.expect_indent {
            self.expect_indent = false;
            if col > top {
                self.indents.push(col);
                self.push(Tok::Indent, here);
                return;
            }
            self.error("E0009", "The line before ends with `:`, so this line should be indented further to start a block.", line_start, here);
        } else if col > top {
            self.error("E0004", "This line is indented, but the line above doesn't end with `:` to start a block.", line_start, here);
            return;
        }
        if col < top {
            while col < *self.indents.last().unwrap_or(&0) {
                self.indents.pop();
                self.push(Tok::Dedent, here);
            }
            if col != *self.indents.last().unwrap_or(&0) {
                self.error("E0004", "This line's indentation doesn't match any block above it.", line_start, here);
            }
        }
    }

    // ----- tokens -----

    fn word(&mut self) {
        let start = self.pos;
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        self.eat_while(word_char);
        while self.peek() == Some('-') {
            match self.peek_at(1) {
                Some(c) if c.is_alphabetic() => {
                    self.bump();
                    self.eat_while(word_char);
                }
                Some(c) if c.is_ascii_digit() => {
                    self.error(
                        "E0002",
                        "To subtract, put spaces around `-` (`x - 1`) or write `minus`. A `-` inside a name must be followed by a letter.",
                        self.pos,
                        self.pos + 1,
                    );
                    break;
                }
                _ => break,
            }
        }

        let text = &self.src[start..self.pos];
        let lower = text.to_lowercase();
        if is_article(&lower) {
            return; // articles are filler (spec §1.4)
        }
        let capitalised = text.chars().next().is_some_and(char::is_uppercase);
        let tok = if !capitalised {
            Tok::Word(text.to_string())
        } else if self.sentence_start && is_hard_reserved(&lower) {
            Tok::Word(lower) // `Set total to 0.`
        } else {
            if text.contains('-') {
                self.error("E0011", "Type names can't contain `-`.", start, self.pos);
            }
            Tok::TypeName(text.to_string())
        };
        self.push(tok, start);

        let apostrophe = matches!(self.peek(), Some('\'' | '\u{2019}'));
        let after = self.peek_at(2).is_some_and(|c| c.is_alphanumeric());
        if apostrophe && self.peek_at(1) == Some('s') && !after {
            let s = self.pos;
            self.bump();
            self.bump();
            self.push(Tok::Possessive, s);
        }
    }

    fn number(&mut self) {
        let start = self.pos;
        let mut decimal = false;
        if self.peek() == Some('0') && matches!(self.peek_at(1), Some('x' | 'X' | 'b' | 'B')) {
            self.bump();
            self.bump();
            self.eat_while(|c| c.is_ascii_hexdigit() || c == '_');
        } else {
            self.eat_while(|c| c.is_ascii_digit() || c == '_');
            // A `.` belongs to the number only if a digit follows (spec §1.5).
            if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
                decimal = true;
                self.bump();
                self.eat_while(|c| c.is_ascii_digit() || c == '_');
            }
            if matches!(self.peek(), Some('e' | 'E')) {
                let digit_follows = match self.peek_at(1) {
                    Some('+' | '-') => self.peek_at(2).is_some_and(|c| c.is_ascii_digit()),
                    Some(c) => c.is_ascii_digit(),
                    None => false,
                };
                if digit_follows {
                    decimal = true;
                    self.bump();
                    if matches!(self.peek(), Some('+' | '-')) {
                        self.bump();
                    }
                    self.eat_while(|c| c.is_ascii_digit());
                }
            }
        }
        if self.peek().is_some_and(char::is_alphabetic) {
            let s = self.pos;
            self.eat_while(|c| c.is_alphanumeric());
            self.error("E0010", "A number can't be followed directly by letters.", s, self.pos);
        }
        let text = self.src[start..self.pos].replace('_', "");
        self.push(Tok::Number { text, decimal }, start);
    }

    fn text(&mut self) {
        let start = self.pos;
        let triple = self.rest_starts_with("\"\"\"");
        if triple {
            self.pos += 3;
        } else {
            self.bump();
        }
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            let Some(c) = self.peek() else {
                self.error("E0003", "This text is missing its closing `\"`.", start, self.pos);
                break;
            };
            if triple {
                if self.rest_starts_with("\"\"\"") {
                    self.pos += 3;
                    break;
                }
            } else if c == '"' || c == '\u{201D}' {
                self.bump();
                break;
            } else if c == '\n' || c == '\r' {
                self.error("E0003", "This text is missing its closing `\"` before the end of the line.", start, self.pos);
                break;
            }
            match c {
                '\\' => self.escape(&mut lit),
                '{' if self.peek_at(1) == Some('{') => {
                    self.pos += 2;
                    lit.push('{');
                }
                '}' if self.peek_at(1) == Some('}') => {
                    self.pos += 2;
                    lit.push('}');
                }
                '{' => self.interpolation(&mut parts, &mut lit),
                '}' => {
                    let s = self.pos;
                    self.bump();
                    self.error("E0012", "A `}` in text must be written `}}`.", s, self.pos);
                }
                _ => {
                    lit.push(c);
                    self.bump();
                }
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(TextPart::Lit(lit));
        }
        self.push(Tok::Text(parts), start);
    }

    fn escape(&mut self, lit: &mut String) {
        let start = self.pos;
        self.bump();
        match self.bump() {
            Some('n') => lit.push('\n'),
            Some('t') => lit.push('\t'),
            Some('r') => lit.push('\r'),
            Some('"') => lit.push('"'),
            Some('\\') => lit.push('\\'),
            Some('u') if self.peek() == Some('{') => {
                self.bump();
                let hex_start = self.pos;
                self.eat_while(|c| c.is_ascii_hexdigit());
                let hex = &self.src[hex_start..self.pos];
                let closed = self.peek() == Some('}');
                if closed {
                    self.bump();
                }
                match u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) if closed => lit.push(ch),
                    _ => self.error("E0005", "This `\\u{…}` escape isn't a valid character.", start, self.pos),
                }
            }
            _ => self.error("E0005", "Unknown escape. Use `\\n`, `\\t`, `\\\"`, `\\\\` or `\\u{…}`.", start, self.pos),
        }
    }

    /// Lexes `{expression}` inside text with a sub-lexer.
    fn interpolation(&mut self, parts: &mut Vec<TextPart>, lit: &mut String) {
        let open = self.pos;
        self.bump();
        let Some(close) = self.interpolation_end(self.pos) else {
            self.error("E0012", "This `{` in text has no matching `}`. Write `{{` for a literal brace.", open, open + 1);
            lit.push('{');
            return;
        };
        if !lit.is_empty() {
            parts.push(TextPart::Lit(std::mem::take(lit)));
        }
        let src = self.src;
        let inner = &src[self.pos..close];
        if inner.trim().is_empty() {
            self.error("E0012", "Empty `{}` in text. Put a value inside, or write `{{}}`.", open, close + 1);
        }
        let mut sub = Lexer::new(inner, self.base + self.pos, true);
        sub.run();
        self.diags.append(&mut sub.diags);
        parts.push(TextPart::Interp(sub.toks));
        self.pos = close + 1;
    }

    /// Finds the `}` that closes an interpolation, skipping nested braces and text.
    fn interpolation_end(&self, from: usize) -> Option<usize> {
        let mut depth = 1;
        let mut in_text = false;
        let mut chars = self.src[from..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\n' => return None,
                '\\' if in_text => {
                    chars.next();
                }
                '"' | '\u{201C}' | '\u{201D}' => in_text = !in_text,
                '{' if !in_text => depth += 1,
                '}' if !in_text => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(from + i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn symbol(&mut self, c: char, start: usize) {
        self.bump();
        let sym = match c {
            '(' => {
                self.parens += 1;
                Sym::LParen
            }
            ')' => {
                if self.parens == 0 {
                    self.error("E0006", "This `)` has no matching `(`.", start, self.pos);
                    return;
                }
                self.parens -= 1;
                Sym::RParen
            }
            ',' => Sym::Comma,
            ':' => Sym::Colon,
            '+' => Sym::Plus,
            '-' => Sym::Minus,
            '*' => Sym::Star,
            '/' => Sym::Slash,
            '=' => Sym::Eq,
            '!' if self.peek() == Some('=') => {
                self.bump();
                Sym::Ne
            }
            '<' | '>' => {
                let or_equal = self.peek() == Some('=');
                if or_equal {
                    self.bump();
                }
                match (c, or_equal) {
                    ('<', false) => Sym::Lt,
                    ('<', true) => Sym::Le,
                    (_, false) => Sym::Gt,
                    (_, true) => Sym::Ge,
                }
            }
            '\'' | '\u{2019}' => {
                self.error("E0007", "An apostrophe is only allowed as `'s` straight after a word, like `ada's age`.", start, self.pos);
                return;
            }
            _ => {
                self.error("E0008", format!("HUCO doesn't use the character `{c}` here."), start, self.pos);
                return;
            }
        };
        self.push(Tok::Sym(sym), start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        let (toks, diags) = lex(src);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        toks.into_iter().map(|t| t.tok).collect()
    }

    fn word(w: &str) -> Tok {
        Tok::Word(w.into())
    }

    fn codes(src: &str) -> Vec<&'static str> {
        lex(src).1.into_iter().map(|d| d.code).collect()
    }

    #[test]
    fn articles_are_dropped() {
        assert_eq!(kinds("set the total to a price"), kinds("set total to price"));
    }

    #[test]
    fn full_stop_after_number_ends_sentence() {
        let toks = kinds("set x to 5.");
        assert_eq!(toks[3], Tok::Number { text: "5".into(), decimal: false });
        assert_eq!(toks[4], Tok::End);
    }

    #[test]
    fn decimal_and_exponent_numbers() {
        let toks = kinds("say 2.5e-3 and 1_000");
        assert_eq!(toks[1], Tok::Number { text: "2.5e-3".into(), decimal: true });
        assert_eq!(toks[3], Tok::Number { text: "1000".into(), decimal: false });
    }

    #[test]
    fn hyphens_join_words() {
        assert_eq!(kinds("say first-name")[1], word("first-name"));
    }

    #[test]
    fn hyphen_before_digit_is_an_error() {
        assert_eq!(codes("say x-1"), vec!["E0002"]);
    }

    #[test]
    fn capitalised_keyword_at_sentence_start_is_lowered() {
        assert_eq!(kinds("Set x to 1")[0], word("set"));
        assert_eq!(kinds("say Person")[1], Tok::TypeName("Person".into()));
    }

    #[test]
    fn indentation_produces_blocks() {
        let toks = kinds("if x:\n    say y\nsay z\n");
        let expected = vec![
            word("if"),
            word("x"),
            Tok::Sym(Sym::Colon),
            Tok::Indent,
            word("say"),
            word("y"),
            Tok::End,
            Tok::Dedent,
            word("say"),
            word("z"),
            Tok::End,
            Tok::Eof,
        ];
        assert_eq!(toks, expected);
    }

    #[test]
    fn tabs_are_rejected() {
        assert_eq!(codes("if x:\n\tsay y\n"), vec!["E0001"]);
    }

    #[test]
    fn trailing_and_continues_the_sentence() {
        let toks = kinds("set xs to list of 1 and\n    2\n");
        assert_eq!(toks.iter().filter(|t| **t == Tok::End).count(), 1);
        assert!(!toks.contains(&Tok::Indent));
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        assert_eq!(kinds("-- hello\n\nsay 1 -- note\n"), kinds("say 1"));
    }

    #[test]
    fn interpolation_is_lexed_inside_text() {
        let toks = kinds("say \"Hi {the name}!\"");
        let Tok::Text(parts) = &toks[1] else { panic!("expected text") };
        assert_eq!(parts.len(), 3);
        let TextPart::Interp(inner) = &parts[1] else { panic!("expected interpolation") };
        assert_eq!(inner[0].tok, word("name"));
    }

    #[test]
    fn possessive_is_its_own_token() {
        assert_eq!(kinds("say ada's age")[2], Tok::Possessive);
    }

    #[test]
    fn unclosed_text_is_reported() {
        assert_eq!(codes("say \"oops\n"), vec!["E0003"]);
    }

    #[test]
    fn unexpected_indentation_is_reported() {
        assert_eq!(codes("say 1\n    say 2\n"), vec!["E0004"]);
    }
}
