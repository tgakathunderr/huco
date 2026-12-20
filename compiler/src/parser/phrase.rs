//! The phrase table and phrase-call matching (spec/03-phrases.md §3.3–3.6).

use std::collections::HashMap;

use super::{PResult, Parser};
use crate::ast::{Call, Expr, PatPart, PhraseKind, PhraseSig};
use crate::diag::Diagnostic;
use crate::token::Tok;

/// What the parser must know before it reads statements: every phrase pattern in
/// scope and the field names of every record type.
#[derive(Debug, Default)]
pub struct Tables {
    pub phrases: Vec<PhraseSig>,
    /// Statement phrases by first word.
    pub statement_index: HashMap<String, Vec<usize>>,
    /// Value phrases and word-first predicates by first word.
    pub value_index: HashMap<String, Vec<usize>>,
    /// Suffix predicates by the word after the subject.
    pub suffix_index: HashMap<String, Vec<usize>>,
    /// Field names of each record type and each data-carrying choice option.
    pub records: HashMap<String, Vec<String>>,
    /// Phrases with an id below this come from the prelude and are built in.
    pub prelude_count: usize,
}

impl Tables {
    /// Adds a phrase, or returns the id of an existing phrase with the same words and slot types.
    pub fn add_phrase(&mut self, sig: PhraseSig) -> Result<usize, usize> {
        let duplicate = self
            .phrases
            .iter()
            .position(|p| p.skeleton() == sig.skeleton() && p.slot_types() == sig.slot_types());
        if let Some(existing) = duplicate {
            return Err(existing);
        }
        let id = self.phrases.len();
        let word = sig.index_word().unwrap_or_default().to_string();
        let index = match (sig.kind, sig.is_suffix()) {
            (PhraseKind::Statement, _) => &mut self.statement_index,
            (_, false) => &mut self.value_index,
            (_, true) => &mut self.suffix_index,
        };
        index.entry(word).or_default().push(id);
        self.phrases.push(sig);
        Ok(id)
    }
}

/// Where a phrase call appears, which decides how far its last slot reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallCtx {
    /// A whole sentence; the last slot takes a full expression.
    Statement,
    /// Inside an expression; the last slot takes an operand only.
    Value,
    /// After a subject, like a comparison (`n is even`).
    Suffix,
}

struct Attempt {
    id: usize,
    args: Vec<Expr>,
    end: usize,
    fixed: usize,
    negated: bool,
}

impl<'a> Parser<'a> {
    /// Tries every candidate phrase at the current position (spec §3.4). The longest
    /// match wins, then the one with more fixed words. Returns `Ok(None)` if none match,
    /// leaving the position unchanged; the furthest failure is kept in
    /// `last_phrase_error`. The `bool` is true for a negated suffix predicate.
    pub(crate) fn match_phrase(&mut self, candidates: &[usize], ctx: CallCtx) -> PResult<Option<(Call, bool)>> {
        let start = self.pos;
        self.last_phrase_error = None;
        let mut successes = Vec::new();
        let mut furthest: Option<Diagnostic> = None;
        for &id in candidates {
            self.pos = start;
            match self.attempt(id, ctx) {
                Ok(a) => successes.push(a),
                Err(d) => {
                    if furthest.as_ref().is_none_or(|f| d.span.start > f.span.start) {
                        furthest = Some(d);
                    }
                }
            }
        }
        self.pos = start;
        let Some(best_key) = successes.iter().map(|a| (a.end, a.fixed)).max() else {
            self.last_phrase_error = furthest;
            return Ok(None);
        };
        let mut best: Vec<Attempt> =
            successes.into_iter().filter(|a| (a.end, a.fixed) == best_key).collect();
        let tables = self.tables;
        let skeleton = tables.phrases[best[0].id].skeleton();
        if best.iter().any(|a| tables.phrases[a.id].skeleton() != skeleton) {
            let forms: Vec<String> =
                best.iter().map(|a| format!("`{}`", tables.phrases[a.id].display())).collect();
            let span = self.span().to(self.toks[best_key.0 - 1].span);
            return Err(Diagnostic::new("E0211", "This matches two phrases equally well.", span)
                .with_help(format!("It could be {}. Rename one of them.", forms.join(" or "))));
        }
        self.pos = best_key.0;
        let phrases = best.iter().map(|a| a.id).collect();
        let first = best.swap_remove(0);
        Ok(Some((Call { phrases, args: first.args }, first.negated)))
    }

    fn attempt(&mut self, id: usize, ctx: CallCtx) -> PResult<Attempt> {
        let tables = self.tables;
        let parts = &tables.phrases[id].parts;
        let first = usize::from(ctx == CallCtx::Suffix);
        let mut args = Vec::new();
        let mut fixed = 0;
        let mut negated = false;
        for (i, part) in parts.iter().enumerate().skip(first) {
            match part {
                PatPart::Word(w) => {
                    if !self.at_pattern_word(w, ctx == CallCtx::Statement && i == first) {
                        return Err(self.expected(&format!("`{w}`")));
                    }
                    self.advance();
                    fixed += 1;
                    // `n is not even` negates a suffix predicate (spec §3.2).
                    let negatable = ctx == CallCtx::Suffix
                        && i == first
                        && matches!(w.as_str(), "is" | "has" | "can");
                    let next_is_not = matches!(parts.get(i + 1), Some(PatPart::Word(n)) if n == "not");
                    if negatable && !next_is_not && self.eat_word("not") {
                        negated = true;
                    }
                }
                PatPart::Slot { .. } => {
                    let arg = match parts.get(i + 1) {
                        Some(PatPart::Word(next)) => self.with_stops(&[next.as_str()], |p| p.parse_expr())?,
                        _ if ctx == CallCtx::Statement => self.parse_expr()?,
                        _ => self.parse_unary()?,
                    };
                    args.push(arg);
                }
            }
        }
        if ctx == CallCtx::Statement && !self.at_sentence_end() {
            return Err(Diagnostic::new(
                "E0101",
                format!("I didn't expect {} here; the phrase ends before it.", self.peek().describe()),
                self.span(),
            ));
        }
        Ok(Attempt { id, args, end: self.pos, fixed, negated })
    }

    /// At the start of a sentence a phrase's first word may be capitalised (spec §3.5).
    fn at_pattern_word(&self, w: &str, may_be_capitalised: bool) -> bool {
        match self.peek() {
            Tok::Word(x) => x == w,
            Tok::TypeName(x) => may_be_capitalised && x.to_lowercase() == w,
            _ => false,
        }
    }
}
