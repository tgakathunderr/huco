//! Expressions (spec/02-grammar.md §2.3), from lowest precedence to highest.

use super::phrase::CallCtx;
use super::{PResult, Parser};
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::keywords::is_hard_reserved;
use crate::token::{Span, Sym, TextPart, Tok, Token};

/// Hard-reserved words that can still start a value.
const VALUE_KEYWORDS: &[&str] = &["true", "false", "nothing", "list", "set", "map", "empty", "new", "item", "not"];

fn boxed(kind: impl FnOnce(Box<Expr>, Box<Expr>) -> ExprKind, left: Expr, right: Expr) -> Expr {
    let span = left.span.to(right.span);
    Expr::new(kind(Box::new(left), Box::new(right)), span)
}

fn binary(op: BinOp, left: Expr, right: Expr) -> Expr {
    boxed(|left, right| ExprKind::Binary { op, left, right }, left, right)
}

impl<'a> Parser<'a> {
    /// A word that works as an operator here: present and not a stop word.
    fn at_op(&self, w: &str) -> bool {
        self.is_word(w) && !self.is_stop(w)
    }

    pub(crate) fn parse_expr(&mut self) -> PResult<Expr> {
        let mut left = self.parse_or()?;
        while self.at_op("or") && self.is_word_at(1, "else") {
            self.advance();
            self.advance();
            let right = self.parse_or()?;
            left = boxed(|value, fallback| ExprKind::OrElse { value, fallback }, left, right);
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> PResult<Expr> {
        let mut left = self.parse_and()?;
        while self.at_op("or") && !self.is_word_at(1, "else") {
            self.advance();
            left = binary(BinOp::Or, left, self.parse_and()?);
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> PResult<Expr> {
        let mut left = self.parse_not()?;
        while self.at_op("and") {
            self.advance();
            left = binary(BinOp::And, left, self.parse_not()?);
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> PResult<Expr> {
        let start = self.span();
        if self.eat_word("not") {
            let inner = self.parse_not()?;
            let span = start.to(inner.span);
            return Ok(Expr::new(ExprKind::Not(Box::new(inner)), span));
        }
        self.parse_comparison()
    }

    // ----- comparisons (they don't chain) -----

    fn parse_comparison(&mut self) -> PResult<Expr> {
        let left = self.parse_concat()?;
        if let Some((call, negated)) = self.suffix_call()? {
            let span = left.span.to(self.prev_span());
            return Ok(Expr::new(ExprKind::Predicate { subject: Box::new(left), call, negated }, span));
        }
        if self.at_op("is") {
            self.advance();
            return self.parse_is(left);
        }
        if self.at_op("contains") {
            self.advance();
            let element = self.parse_concat()?;
            return Ok(boxed(|container, element| ExprKind::Contains { container, element, negated: false }, left, element));
        }
        if self.at_op("does") && self.is_word_at(1, "not") && self.is_word_at(2, "contain") {
            for _ in 0..3 {
                self.advance();
            }
            let element = self.parse_concat()?;
            return Ok(boxed(|container, element| ExprKind::Contains { container, element, negated: true }, left, element));
        }
        let op = match self.peek() {
            Tok::Sym(Sym::Eq) => CmpOp::Eq,
            Tok::Sym(Sym::Ne) => CmpOp::Ne,
            Tok::Sym(Sym::Lt) => CmpOp::Lt,
            Tok::Sym(Sym::Gt) => CmpOp::Gt,
            Tok::Sym(Sym::Le) => CmpOp::Le,
            Tok::Sym(Sym::Ge) => CmpOp::Ge,
            _ => return Ok(left),
        };
        self.advance();
        let right = self.parse_concat()?;
        Ok(boxed(|left, right| ExprKind::Compare { op, left, right }, left, right))
    }

    /// A suffix predicate after a subject, like `is even` in `n is even`.
    fn suffix_call(&mut self) -> PResult<Option<(Call, bool)>> {
        let Tok::Word(w) = self.peek() else { return Ok(None) };
        if self.is_stop(w) {
            return Ok(None);
        }
        let tables = self.tables;
        match tables.suffix_index.get(w.as_str()) {
            Some(candidates) => self.match_phrase(candidates, CallCtx::Suffix),
            None => Ok(None),
        }
    }

    /// Everything after `is`: `nothing`, a type, `less than`, … or a plain value.
    fn parse_is(&mut self, left: Expr) -> PResult<Expr> {
        let negated = self.eat_word("not");
        if self.eat_word("nothing") {
            let span = left.span.to(self.prev_span());
            return Ok(Expr::new(ExprKind::IsNothing { value: Box::new(left), negated }, span));
        }
        if matches!(self.peek(), Tok::TypeName(_)) {
            let ty = self.parse_type()?;
            let span = left.span.to(self.prev_span());
            return Ok(Expr::new(ExprKind::IsType { value: Box::new(left), ty, negated }, span));
        }
        let mut op = if negated { CmpOp::Ne } else { CmpOp::Eq };
        let ordering = [
            ("less", "than", CmpOp::Lt),
            ("more", "than", CmpOp::Gt),
            ("greater", "than", CmpOp::Gt),
            ("at", "least", CmpOp::Ge),
            ("at", "most", CmpOp::Le),
        ];
        if !negated {
            if let Some(&(_, _, found)) = ordering.iter().find(|(a, b, _)| self.is_word(a) && self.is_word_at(1, b)) {
                self.advance();
                self.advance();
                op = found;
            }
        }
        // `is equal to` is a longer `is`; inside `add x is equal to …` the `to` belongs to `add`.
        if self.is_word("equal") && self.is_word_at(1, "to") && !self.is_stop("to") {
            self.advance();
            self.advance();
        }
        let right = self.parse_concat()?;
        Ok(boxed(|left, right| ExprKind::Compare { op, left, right }, left, right))
    }

    // ----- arithmetic -----

    fn parse_concat(&mut self) -> PResult<Expr> {
        let mut left = self.parse_additive()?;
        while self.at_op("followed") && self.is_word_at(1, "by") {
            self.advance();
            self.advance();
            left = binary(BinOp::Concat, left, self.parse_additive()?);
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> PResult<Expr> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = if self.at_op("plus") || self.is_sym(Sym::Plus) {
                BinOp::Add
            } else if self.at_op("minus") || self.is_sym(Sym::Minus) {
                BinOp::Sub
            } else {
                return Ok(left);
            };
            self.advance();
            left = binary(op, left, self.parse_multiplicative()?);
        }
    }

    fn parse_multiplicative(&mut self) -> PResult<Expr> {
        let mut left = self.parse_conversion()?;
        loop {
            let op = if self.at_op("times") || self.is_sym(Sym::Star) {
                BinOp::Mul
            } else if self.at_op("divided") && self.is_word_at(1, "by") {
                self.advance();
                BinOp::Div
            } else if self.is_sym(Sym::Slash) {
                BinOp::Div
            } else {
                return Ok(left);
            };
            self.advance();
            left = binary(op, left, self.parse_conversion()?);
        }
    }

    fn parse_conversion(&mut self) -> PResult<Expr> {
        let mut value = self.parse_unary()?;
        while self.at_op("as") {
            self.advance();
            let ty = self.parse_type()?;
            let span = value.span.to(self.prev_span());
            value = Expr::new(ExprKind::As { value: Box::new(value), ty }, span);
        }
        Ok(value)
    }

    pub(crate) fn parse_unary(&mut self) -> PResult<Expr> {
        let start = self.span();
        if self.eat_sym(Sym::Minus) {
            let inner = self.parse_unary()?;
            let span = start.to(inner.span);
            return Ok(Expr::new(ExprKind::Neg(Box::new(inner)), span));
        }
        self.parse_operand()
    }

    pub(crate) fn parse_operand(&mut self) -> PResult<Expr> {
        let mut value = self.parse_primary()?;
        while self.eat_possessive() {
            let name = self.ident("a field name after `'s`")?;
            let span = value.span.to(name.span);
            value = Expr::new(ExprKind::Possessive { of: Box::new(value), name }, span);
        }
        Ok(value)
    }

    // ----- primaries -----

    fn parse_primary(&mut self) -> PResult<Expr> {
        let start = self.span();
        let kind = match self.peek() {
            Tok::Number { text, decimal } => {
                self.advance();
                if *decimal { ExprKind::Decimal(text.clone()) } else { ExprKind::Integer(text.clone()) }
            }
            Tok::Text(parts) => {
                let segs = self.text_segments(parts)?;
                self.advance();
                ExprKind::Text(segs)
            }
            Tok::Sym(Sym::LParen) => {
                self.advance();
                let inner = self.without_stops(|p| p.parse_expr())?;
                self.expect_sym(Sym::RParen)?;
                inner.kind
            }
            Tok::Word(w) => return self.parse_word_primary(w),
            Tok::TypeName(n) => {
                return Err(Diagnostic::new("E0101", format!("`{n}` is a type, not a value."), start)
                    .with_help(format!("To make a new one, write `new {n} with …`.")));
            }
            _ => return Err(self.expected("a value")),
        };
        Ok(Expr::new(kind, start.to(self.prev_span())))
    }

    fn parse_word_primary(&mut self, w: &'a str) -> PResult<Expr> {
        let start = self.span();
        let kind = match w {
            "true" | "false" => {
                self.advance();
                ExprKind::Bool(w == "true")
            }
            "nothing" => {
                self.advance();
                ExprKind::Nothing
            }
            "list" | "set" if self.is_word_at(1, "of") => self.parse_collection(w == "set")?,
            "map" if self.is_word_at(1, "of") => self.parse_map()?,
            "empty" => self.parse_empty()?,
            "new" => self.parse_new()?,
            "item" => self.parse_item()?,
            "it" => {
                return Err(Diagnostic::new("E0101", "`it` isn't available yet; name the value instead.", start));
            }
            _ if is_hard_reserved(w) => {
                return Err(Diagnostic::new("E0101", format!("I expected a value here, but found the HUCO word `{w}`."), start));
            }
            _ => return self.parse_name_or_call(w),
        };
        Ok(Expr::new(kind, start.to(self.prev_span())))
    }

    /// A value phrase call, a field access (`name of person`) or a plain name.
    fn parse_name_or_call(&mut self, w: &'a str) -> PResult<Expr> {
        let start = self.span();
        let tables = self.tables;
        if let Some(candidates) = tables.value_index.get(w) {
            if let Some((call, _)) = self.match_phrase(candidates, CallCtx::Value)? {
                return Ok(Expr::new(ExprKind::Call(call), start.to(self.prev_span())));
            }
            let is_of_phrase =
                |&i: &usize| matches!(tables.phrases[i].parts.get(1), Some(PatPart::Word(x)) if x == "of");
            // `WORD of …` is a phrase call when a phrase starts that way (spec §3.6).
            if self.is_word_at(1, "of") && !self.is_stop("of") && candidates.iter().any(is_of_phrase) {
                let forms: Vec<String> = candidates
                    .iter()
                    .filter(|i| is_of_phrase(i))
                    .map(|&i| format!("`{}`", tables.phrases[i].display()))
                    .collect();
                let err = self.last_phrase_error.take().unwrap_or_else(|| self.expected("the rest of the phrase"));
                return Err(err.with_help(format!("This phrase is written: {}", forms.join(" or "))));
            }
        }
        let name = Ident { name: w.to_string(), span: start };
        self.advance();
        if self.is_word("of") && !self.is_stop("of") {
            self.advance();
            let of = self.parse_operand()?;
            let span = start.to(of.span);
            return Ok(Expr::new(ExprKind::Field { name, of: Box::new(of) }, span));
        }
        Ok(Expr::new(ExprKind::Name(name.name), start))
    }

    /// Whether the token `n` ahead could start a value.
    fn value_starts_at(&self, n: usize) -> bool {
        match self.peek_at(n) {
            Tok::Number { .. } | Tok::Text(_) | Tok::Sym(Sym::LParen | Sym::Minus) => true,
            Tok::Word(w) => !is_hard_reserved(w) || VALUE_KEYWORDS.contains(&w.as_str()),
            _ => false,
        }
    }

    /// Consumes `,`, `and` or `, and` between collection elements, if another element follows.
    fn eat_element_separator(&mut self) -> bool {
        if self.is_sym(Sym::Comma) {
            let oxford = usize::from(self.is_word_at(1, "and"));
            if self.value_starts_at(1 + oxford) && !self.is_word_at(1, "with") {
                for _ in 0..=oxford {
                    self.advance();
                }
                return true;
            }
            return false;
        }
        if self.is_word("and") && self.value_starts_at(1) {
            self.advance();
            return true;
        }
        false
    }

    fn parse_element(&mut self, extra_stop: Option<&str>) -> PResult<Expr> {
        match extra_stop {
            Some(w) => self.with_stops(&["and", w], |p| p.parse_expr()),
            None => self.with_stops(&["and"], |p| p.parse_expr()),
        }
    }

    /// `list of 1, 2 and 3` / `set of …`. Collection literals are greedy (spec §2.3).
    fn parse_collection(&mut self, is_set: bool) -> PResult<ExprKind> {
        self.advance();
        self.advance();
        let mut items = vec![self.parse_element(None)?];
        while self.eat_element_separator() {
            items.push(self.parse_element(None)?);
        }
        Ok(if is_set { ExprKind::Set(items) } else { ExprKind::List(items) })
    }

    fn parse_map(&mut self) -> PResult<ExprKind> {
        self.advance();
        self.advance();
        let mut entries = Vec::new();
        loop {
            let key = self.parse_element(Some("to"))?;
            self.expect_word("to")?;
            entries.push((key, self.parse_element(None)?));
            if !self.eat_element_separator() {
                return Ok(ExprKind::Map(entries));
            }
        }
    }

    fn parse_empty(&mut self) -> PResult<ExprKind> {
        self.advance();
        let kind = if self.eat_word("list") {
            EmptyKind::List(if self.eat_word("of") { Some(self.parse_type()?) } else { None })
        } else if self.eat_word("set") {
            EmptyKind::Set(if self.eat_word("of") { Some(self.parse_type()?) } else { None })
        } else if self.eat_word("map") {
            if self.eat_word("from") {
                let key = self.parse_type()?;
                self.expect_word("to")?;
                EmptyKind::Map(Some((key, self.parse_type()?)))
            } else {
                EmptyKind::Map(None)
            }
        } else {
            return Err(self.expected("`list`, `set` or `map` after `empty`"));
        };
        Ok(ExprKind::Empty(kind))
    }

    /// `new Person with name "Ada" and age 36`.
    fn parse_new(&mut self) -> PResult<ExprKind> {
        self.advance();
        let ty = self.type_ident("a type name after `new`")?;
        let tables = self.tables;
        let known = tables.records.get(&ty.name);
        let mut fields = Vec::new();
        if self.eat_word("with") {
            loop {
                let field = self.ident("a field name")?;
                fields.push((field, self.parse_element(None)?));
                let separator = self.is_sym(Sym::Comma) || self.is_word("and");
                let oxford = usize::from(self.is_sym(Sym::Comma) && self.is_word_at(1, "and"));
                let next_is_field = match self.peek_at(1 + oxford) {
                    Tok::Word(w) => known.is_none_or(|names| names.contains(w)),
                    _ => false,
                };
                if !(separator && next_is_field) {
                    break;
                }
                for _ in 0..=oxford {
                    self.advance();
                }
            }
        }
        Ok(ExprKind::New { ty, fields })
    }

    /// `item 2 of xs`.
    fn parse_item(&mut self) -> PResult<ExprKind> {
        self.advance();
        let index = self.with_stops(&["of"], |p| p.parse_unary())?;
        self.expect_word("of")?;
        let of = self.parse_operand()?;
        Ok(ExprKind::Item { index: Box::new(index), of: Box::new(of) })
    }

    fn text_segments(&self, parts: &[TextPart]) -> PResult<Vec<TextSeg>> {
        parts
            .iter()
            .map(|part| match part {
                TextPart::Lit(s) => Ok(TextSeg::Lit(s.clone())),
                TextPart::Interp(toks) => self.interpolation(toks).map(TextSeg::Expr),
            })
            .collect()
    }

    fn interpolation(&self, toks: &[Token]) -> PResult<Expr> {
        if toks.len() <= 1 {
            // Already reported by the lexer (empty `{}`).
            return Ok(Expr::new(ExprKind::Text(Vec::new()), toks.first().map_or(Span::default(), |t| t.span)));
        }
        let mut sub = Parser::new(toks, self.tables);
        let value = sub.parse_expr()?;
        if !matches!(sub.peek(), Tok::Eof) {
            return Err(sub.expected("the closing `}` of the `{…}`"));
        }
        Ok(value)
    }
}
