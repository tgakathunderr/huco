//! Definitions and types (spec/02-grammar.md §2.5, spec/03-phrases.md §3.2, spec/04-types.md §4.2).

use super::{PResult, Parser};
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::keywords::is_hard_reserved;
use crate::token::{Sym, TextPart, Tok};

/// Words that cannot follow the subject of a suffix predicate, because they already
/// mean something after an expression (spec §3.2).
const NOT_SUFFIX_WORDS: &[&str] =
    &["plus", "minus", "times", "divided", "followed", "and", "or", "as", "contains", "does"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypeDefKind {
    Record,
    Choice,
}

impl<'a> Parser<'a> {
    /// A sentence at the top level of a file: a definition or a statement.
    pub(crate) fn parse_top_sentence(&mut self) -> PResult<Option<Item>> {
        match self.peek() {
            Tok::End => {
                self.advance();
                return Ok(None);
            }
            Tok::Indent | Tok::Dedent => {
                return Err(Diagnostic::new("E0004", "This indentation doesn't belong to any block.", self.span()));
            }
            _ => {}
        }
        let private = self.is_word("private");
        let offset = usize::from(private);
        if self.is_word_at(offset, "to") {
            let sig = self.parse_phrase_header()?;
            let body = self.parse_block()?;
            return Ok(Some(Item::Phrase(PhraseDef { sig, body })));
        }
        match self.type_def_kind(offset) {
            Some(TypeDefKind::Record) => return self.parse_record_def().map(|d| Some(Item::Record(d))),
            Some(TypeDefKind::Choice) => return self.parse_choice_def().map(|d| Some(Item::Choice(d))),
            None => {}
        }
        if private {
            return Err(Diagnostic::new("E0101", "`private` must be followed by a definition: `to …` or a type.", self.span()));
        }
        if self.is_word("test") {
            return self.parse_test().map(|t| Some(Item::Test(t)));
        }
        if self.eat_word("use") {
            let module = self.ident("a module name")?;
            self.expect_end()?;
            return Ok(Some(Item::Use(module)));
        }
        self.parse_statement().map(|s| Some(Item::Stmt(Box::new(s))))
    }

    /// Whether the tokens at `offset` start a record (`Person has:`) or choice (`Light is one of:`).
    pub(crate) fn type_def_kind(&self, offset: usize) -> Option<TypeDefKind> {
        if !matches!(self.peek_at(offset), Tok::TypeName(_)) {
            return None;
        }
        let mut i = offset + 1;
        if self.is_word_at(i, "of") {
            i += 1;
            loop {
                if !(self.is_word_at(i, "any") && matches!(self.peek_at(i + 1), Tok::TypeName(_))) {
                    return None;
                }
                i += 2;
                if !self.is_word_at(i, "and") {
                    break;
                }
                i += 1;
            }
        }
        if self.is_word_at(i, "has") && matches!(self.peek_at(i + 1), Tok::Sym(Sym::Colon)) {
            Some(TypeDefKind::Record)
        } else if self.is_word_at(i, "is") && self.is_word_at(i + 1, "one") && self.is_word_at(i + 2, "of") {
            Some(TypeDefKind::Choice)
        } else {
            None
        }
    }

    // ----- phrases -----

    /// `[private] to [find | decide if] <pattern> [, giving T]`, stopping before the `:`.
    pub(crate) fn parse_phrase_header(&mut self) -> PResult<PhraseSig> {
        let start = self.span();
        let private = self.eat_word("private");
        self.expect_word("to")?;
        let kind = if self.eat_word("find") {
            PhraseKind::Value
        } else if self.is_word("decide") && self.is_word_at(1, "if") {
            self.advance();
            self.advance();
            PhraseKind::Predicate
        } else {
            PhraseKind::Statement
        };
        let parts = self.parse_pattern()?;
        let giving = if self.eat_sym(Sym::Comma) {
            if kind != PhraseKind::Value {
                return Err(Diagnostic::new("E0101", "Only a `to find` phrase gives back a value.", self.prev_span())
                    .with_help("Start the phrase with `to find …` if it should give back a value."));
            }
            self.expect_word("giving")?;
            Some(self.parse_type()?)
        } else {
            None
        };
        if !self.is_sym(Sym::Colon) {
            return Err(self.expected("`:` at the end of the phrase's first line"));
        }
        let sig = PhraseSig { kind, parts, giving, private, span: start.to(self.prev_span()) };
        validate_pattern(&sig)?;
        Ok(sig)
    }

    fn parse_pattern(&mut self) -> PResult<Vec<PatPart>> {
        let mut parts = Vec::new();
        loop {
            match self.peek() {
                Tok::Word(w) if matches!(self.peek_at(1), Tok::Sym(Sym::LParen)) => {
                    if is_hard_reserved(w) {
                        let err = self.ident("an input name").unwrap_err();
                        return Err(err.with_help(
                            "Each input needs a name before its `(type)`. `a`, `an` and `the` are skipped, so they can't be names.",
                        ));
                    }
                    let name = Ident { name: w.clone(), span: self.span() };
                    self.advance();
                    self.advance();
                    let changing = self.eat_word("changing");
                    let ty = self.parse_type()?;
                    self.expect_sym(Sym::RParen)?;
                    parts.push(PatPart::Slot { name, ty, changing });
                }
                Tok::Word(w) => {
                    parts.push(PatPart::Word(w.clone()));
                    self.advance();
                }
                Tok::Sym(Sym::Comma | Sym::Colon) => return Ok(parts),
                Tok::TypeName(n) => {
                    return Err(Diagnostic::new(
                        "E0101",
                        format!("Words in a phrase start with a lowercase letter: write `{}`.", n.to_lowercase()),
                        self.span(),
                    ));
                }
                _ => return Err(self.expected("the words of the phrase")),
            }
        }
    }

    // ----- records and choices -----

    fn parse_type_params(&mut self) -> PResult<Vec<String>> {
        let mut params = Vec::new();
        if self.eat_word("of") {
            loop {
                self.expect_word("any")?;
                params.push(self.type_ident("a type variable like `T`")?.name);
                if !self.eat_word("and") {
                    break;
                }
            }
        }
        Ok(params)
    }

    fn parse_record_def(&mut self) -> PResult<RecordDef> {
        let private = self.eat_word("private");
        let name = self.type_ident("the type's name")?;
        let params = self.parse_type_params()?;
        self.expect_word("has")?;
        self.expect_sym(Sym::Colon)?;
        if !matches!(self.peek(), Tok::Indent) {
            return Err(Diagnostic::new("E0009", "List the fields on the lines below, indented.", self.span()));
        }
        self.advance();
        let fields = self.parse_indented(|p| p.parse_field().map(Some));
        Ok(RecordDef { name, params, fields, private })
    }

    fn parse_field(&mut self) -> PResult<Field> {
        let name = self.ident("a field name")?;
        let ty = self.parse_slot_type()?;
        let default = if self.eat_sym(Sym::Comma) {
            self.expect_word("default")?;
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_end()?;
        Ok(Field { name, ty, default })
    }

    fn parse_slot_type(&mut self) -> PResult<Type> {
        self.expect_sym(Sym::LParen)?;
        let ty = self.parse_type()?;
        self.expect_sym(Sym::RParen)?;
        Ok(ty)
    }

    pub(crate) fn parse_choice_def(&mut self) -> PResult<ChoiceDef> {
        let private = self.eat_word("private");
        let name = self.type_ident("the type's name")?;
        let params = self.parse_type_params()?;
        for w in ["is", "one", "of"] {
            self.expect_word(w)?;
        }
        self.expect_sym(Sym::Colon)?;
        let options = if matches!(self.peek(), Tok::Indent) {
            self.advance();
            self.parse_indented(|p| {
                let option = p.parse_option()?;
                p.expect_end()?;
                Ok(Some(option))
            })
        } else {
            let mut options = vec![self.parse_option()?];
            while self.eat_sym(Sym::Comma) || self.eat_word("and") {
                options.push(self.parse_option()?);
            }
            self.expect_end()?;
            options
        };
        Ok(ChoiceDef { name, params, options, private })
    }

    fn parse_option(&mut self) -> PResult<ChoiceOption> {
        match self.peek() {
            Tok::Word(_) => Ok(ChoiceOption::Plain(self.ident("an option name")?)),
            Tok::TypeName(_) => {
                let name = self.type_ident("an option name")?;
                let mut fields = Vec::new();
                if self.eat_word("with") {
                    loop {
                        let field = self.ident("a field name")?;
                        fields.push((field, self.parse_slot_type()?));
                        let separator = self.is_sym(Sym::Comma) || self.is_word("and");
                        let field_follows = matches!(self.peek_at(1), Tok::Word(_))
                            && matches!(self.peek_at(2), Tok::Sym(Sym::LParen));
                        if !(separator && field_follows) {
                            break;
                        }
                        self.advance();
                    }
                }
                Ok(ChoiceOption::Data { name, fields })
            }
            _ => Err(self.expected("an option name")),
        }
    }

    // ----- tests -----

    fn parse_test(&mut self) -> PResult<TestDef> {
        self.advance();
        let name = match self.peek() {
            Tok::Text(parts) => {
                let mut name = String::new();
                for part in parts {
                    match part {
                        TextPart::Lit(s) => name.push_str(s),
                        TextPart::Interp(_) => {
                            return Err(Diagnostic::new("E0101", "A test's name can't contain `{…}`.", self.span()));
                        }
                    }
                }
                name
            }
            _ => return Err(self.expected("the test's name in quotes")),
        };
        self.advance();
        let body = self.parse_block()?;
        Ok(TestDef { name, body })
    }

    // ----- types -----

    pub(crate) fn parse_type(&mut self) -> PResult<Type> {
        let base = self.parse_base_type()?;
        if self.is_word("or") && self.is_word_at(1, "nothing") {
            self.advance();
            self.advance();
            return Ok(Type::OrNothing(Box::new(base)));
        }
        Ok(base)
    }

    fn parse_base_type(&mut self) -> PResult<Type> {
        match self.peek() {
            Tok::Sym(Sym::LParen) => {
                self.advance();
                let ty = self.parse_type()?;
                self.expect_sym(Sym::RParen)?;
                Ok(ty)
            }
            Tok::TypeName(name) => {
                self.advance();
                let mut args = Vec::new();
                if self.is_word("of") && self.type_starts_at(1) {
                    self.advance();
                    args.push(self.parse_base_type()?);
                    while self.is_word("and") && self.type_starts_at(1) {
                        self.advance();
                        args.push(self.parse_base_type()?);
                    }
                }
                Ok(Type::Named { name: name.clone(), args })
            }
            Tok::Word(w) => match w.as_str() {
                "list" | "set" => {
                    self.advance();
                    self.expect_word("of")?;
                    let inner = Box::new(self.parse_base_type()?);
                    Ok(if w == "list" { Type::List(inner) } else { Type::Set(inner) })
                }
                "map" => {
                    self.advance();
                    self.expect_word("from")?;
                    let key = self.parse_base_type()?;
                    self.expect_word("to")?;
                    let value = self.parse_base_type()?;
                    Ok(Type::Map(Box::new(key), Box::new(value)))
                }
                "any" => {
                    self.advance();
                    Ok(Type::Any(self.type_ident("a type variable like `T`")?.name))
                }
                _ => Err(self.expected_type()),
            },
            _ => Err(self.expected_type()),
        }
    }

    fn type_starts_at(&self, n: usize) -> bool {
        match self.peek_at(n) {
            Tok::TypeName(_) | Tok::Sym(Sym::LParen) => true,
            Tok::Word(w) => matches!(w.as_str(), "list" | "set" | "map" | "any"),
            _ => false,
        }
    }

    fn expected_type(&self) -> Diagnostic {
        self.expected("a type, like `Integer`, `Text` or `list of Decimal`")
    }
}

/// Checks the rules for phrase patterns (spec §3.2).
fn validate_pattern(sig: &PhraseSig) -> PResult<()> {
    let span = sig.span;
    let Some(first) = sig.parts.first() else {
        return Err(Diagnostic::new("E0101", "This phrase has no words.", span));
    };
    let adjacent = sig.parts.windows(2).any(|w| matches!(w, [PatPart::Slot { .. }, PatPart::Slot { .. }]));
    if adjacent {
        return Err(Diagnostic::new("E0106", "Two inputs in a row can't be told apart.", span)
            .with_help("Put a word between them, like `join x (Text) with y (Text)`."));
    }
    match first {
        PatPart::Word(w) if is_hard_reserved(w) => Err(Diagnostic::new(
            "E0105",
            format!("`{w}` is a HUCO word, so a phrase can't start with it."),
            span,
        )),
        PatPart::Word(_) => Ok(()),
        PatPart::Slot { .. } if sig.kind != PhraseKind::Predicate => Err(Diagnostic::new(
            "E0101",
            "Only a `to decide if` phrase may start with an input.",
            span,
        )
        .with_help("Start the phrase with a word, like `to find double of x (Integer)`.")),
        PatPart::Slot { .. } => match sig.parts.get(1) {
            Some(PatPart::Word(w)) if NOT_SUFFIX_WORDS.contains(&w.as_str()) => Err(Diagnostic::new(
                "E0101",
                format!("`{w}` already has a meaning after a value, so it can't follow the first input."),
                span,
            )),
            Some(PatPart::Word(_)) => Ok(()),
            _ => Err(Diagnostic::new("E0101", "The first input must be followed by a word, like `is`.", span)),
        },
    }
}
