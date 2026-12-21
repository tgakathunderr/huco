//! Statements and blocks (spec/02-grammar.md §2.4).

use super::phrase::CallCtx;
use super::{PResult, Parser};
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::keywords::{edit_distance, STATEMENT_TEMPLATES};
use crate::token::{Sym, Tok};

/// Suggestions are offered only for words this close to a known one.
const MAX_SUGGESTION_DISTANCE: usize = 2;

enum CaseLine {
    Case(Case),
    Otherwise(Block),
}

impl<'a> Parser<'a> {
    /// `: statement` on the same line, or `:` followed by an indented block.
    pub(crate) fn parse_block(&mut self) -> PResult<Block> {
        self.expect_sym(Sym::Colon)?;
        if matches!(self.peek(), Tok::Indent) {
            self.advance();
            return Ok(self.parse_indented(|p| p.parse_block_sentence()));
        }
        if self.at_sentence_end() {
            return Err(Diagnostic::new(
                "E0102",
                "After `:` write a statement on the same line, or an indented block on the lines below.",
                self.span(),
            ));
        }
        Ok(vec![self.parse_statement()?])
    }

    fn parse_block_sentence(&mut self) -> PResult<Option<Stmt>> {
        let private = usize::from(self.is_word("private"));
        let is_definition = self.is_word_at(private, "to")
            || self.is_word("test")
            || self.is_word("use")
            || self.type_def_kind(private).is_some();
        if is_definition {
            return Err(Diagnostic::new(
                "E0108",
                "Definitions can only be written at the top level of a file, not inside a block.",
                self.span(),
            ));
        }
        self.parse_statement().map(Some)
    }

    pub(crate) fn parse_statement(&mut self) -> PResult<Stmt> {
        let start = self.span();
        let word = match self.peek() {
            Tok::Word(w) => w.as_str(),
            _ => "",
        };
        let kind = match word {
            "set" => self.parse_set()?,
            "let" => self.parse_let()?,
            "add" => self.parse_add()?,
            "subtract" => self.parse_subtract()?,
            "multiply" | "divide" => self.parse_scale(word)?,
            "remove" => self.parse_remove()?,
            "say" | "write" => self.parse_output(word)?,
            "if" => self.parse_if()?,
            "while" => self.parse_while()?,
            "repeat" => self.parse_repeat()?,
            "for" => self.parse_for()?,
            "depending" => self.parse_depending()?,
            "try" => self.parse_try()?,
            "fail" => self.simple(|p| {
                p.expect_word("with")?;
                Ok(StmtKind::Fail(p.parse_expr()?))
            })?,
            "return" => self.simple(|p| {
                let value = if p.at_sentence_end() { None } else { Some(p.parse_expr()?) };
                Ok(StmtKind::Return(value))
            })?,
            "stop" => self.simple(|_| Ok(StmtKind::Stop))?,
            "skip" => self.simple(|_| Ok(StmtKind::Skip))?,
            "check" => self.simple(|p| {
                p.expect_word("that")?;
                Ok(StmtKind::Check(p.parse_expr()?))
            })?,
            "do" => self.parse_parallel()?,
            "on" if self.is_word_at(1, "graphics") && self.is_word_at(2, "card") => self.parse_on_gpu()?,
            "otherwise" => {
                return Err(Diagnostic::new(
                    "E0103",
                    "This `otherwise` has no matching `if` above it at the same indentation.",
                    start,
                ))
            }
            _ => self.parse_phrase_statement()?,
        };
        Ok(Stmt { kind, span: start.to(self.prev_span()) })
    }

    /// A one-line statement: skip the keyword, parse the rest, expect the sentence to end.
    fn simple(&mut self, rest: impl FnOnce(&mut Self) -> PResult<StmtKind>) -> PResult<StmtKind> {
        self.advance();
        let kind = rest(self)?;
        self.expect_end()?;
        Ok(kind)
    }

    // ----- variables and updates -----

    fn parse_set(&mut self) -> PResult<StmtKind> {
        self.simple(|p| {
            p.check_article_name("to")?;
            let place = p.parse_place()?;
            let ty = p.parse_annotation()?;
            if ty.is_some() && !matches!(place, Place::Name(_)) {
                return Err(Diagnostic::new(
                    "E0101",
                    "A type can only be written when creating a plain variable, like `set count (Integer) to 0`.",
                    p.prev_span(),
                ));
            }
            p.expect_word("to")?;
            let value = p.parse_expr()?;
            Ok(StmtKind::Set { place, ty, value })
        })
    }

    fn parse_let(&mut self) -> PResult<StmtKind> {
        self.simple(|p| {
            p.check_article_name("be")?;
            let name = p.ident("a variable name")?;
            let ty = p.parse_annotation()?;
            p.expect_word("be")?;
            let value = p.parse_expr()?;
            Ok(StmtKind::Let { name, ty, value })
        })
    }

    /// `set a to 1` reads as `set to 1`, because articles are dropped; say so.
    fn check_article_name(&self, next: &str) -> PResult<()> {
        if !self.is_word(next) {
            return Ok(());
        }
        Err(Diagnostic::new("E0105", format!("A variable name is missing before `{next}`."), self.span())
            .with_help("`a`, `an` and `the` are skipped when reading, so they can't be used as names."))
    }

    fn parse_annotation(&mut self) -> PResult<Option<Type>> {
        if !self.eat_sym(Sym::LParen) {
            return Ok(None);
        }
        let ty = self.parse_type()?;
        self.expect_sym(Sym::RParen)?;
        Ok(Some(ty))
    }

    pub(crate) fn parse_place(&mut self) -> PResult<Place> {
        let mut place = if self.eat_word("item") {
            let index = self.with_stops(&["of"], |p| p.parse_unary())?;
            self.expect_word("of")?;
            Place::Item { index: Box::new(index), of: Box::new(self.parse_place()?) }
        } else {
            let name = self.ident("a variable name")?;
            if self.is_word("of") && !self.is_stop("of") {
                self.advance();
                Place::Field { name, of: Box::new(self.parse_place()?) }
            } else {
                Place::Name(name)
            }
        };
        while self.eat_possessive() {
            let name = self.ident("a field name")?;
            place = Place::Possessive { of: Box::new(place), name };
        }
        Ok(place)
    }

    fn parse_add(&mut self) -> PResult<StmtKind> {
        self.simple(|p| {
            let value = p.with_stops(&["to"], |p| p.parse_expr())?;
            p.expect_word("to")?;
            Ok(StmtKind::Add { value, target: p.parse_place()? })
        })
    }

    fn parse_subtract(&mut self) -> PResult<StmtKind> {
        self.simple(|p| {
            let value = p.with_stops(&["from"], |p| p.parse_expr())?;
            p.expect_word("from")?;
            Ok(StmtKind::Subtract { value, target: p.parse_place()? })
        })
    }

    fn parse_scale(&mut self, word: &str) -> PResult<StmtKind> {
        let multiply = word == "multiply";
        self.simple(|p| {
            let target = p.parse_place()?;
            p.expect_word("by")?;
            let by = p.parse_expr()?;
            Ok(if multiply { StmtKind::Multiply { target, by } } else { StmtKind::Divide { target, by } })
        })
    }

    fn parse_remove(&mut self) -> PResult<StmtKind> {
        self.simple(|p| {
            let by_position = p.eat_word("item");
            let value = p.with_stops(&["from"], |p| p.parse_expr())?;
            p.expect_word("from")?;
            let from = p.parse_place()?;
            Ok(if by_position { StmtKind::RemoveItem { index: value, from } } else { StmtKind::Remove { value, from } })
        })
    }

    fn parse_output(&mut self, word: &str) -> PResult<StmtKind> {
        let say = word == "say";
        self.simple(|p| {
            let value = p.parse_expr()?;
            Ok(if say { StmtKind::Say(value) } else { StmtKind::Write(value) })
        })
    }

    // ----- control flow -----

    fn parse_if(&mut self) -> PResult<StmtKind> {
        if self.is_word_at(1, "it") && self.is_word_at(2, "fails") {
            return Err(Diagnostic::new("E0104", "`if it fails` must come straight after a `try` block.", self.span()));
        }
        self.advance();
        let mut branches = vec![self.parse_branch()?];
        let mut otherwise = None;
        while self.eat_word("otherwise") {
            if self.eat_word("if") {
                branches.push(self.parse_branch()?);
            } else {
                otherwise = Some(self.parse_block()?);
                break;
            }
        }
        Ok(StmtKind::If { branches, otherwise })
    }

    fn parse_branch(&mut self) -> PResult<Branch> {
        let cond = self.parse_expr()?;
        let body = self.parse_block()?;
        Ok(Branch { cond, body })
    }

    fn parse_while(&mut self) -> PResult<StmtKind> {
        self.advance();
        let cond = self.parse_expr()?;
        Ok(StmtKind::While { cond, body: self.parse_block()? })
    }

    fn parse_repeat(&mut self) -> PResult<StmtKind> {
        self.advance();
        if self.eat_word("forever") {
            return Ok(StmtKind::RepeatForever { body: self.parse_block()? });
        }
        let count = self.with_stops(&["times"], |p| p.parse_expr())?;
        self.expect_word("times")?;
        Ok(StmtKind::RepeatTimes { count, body: self.parse_block()? })
    }

    fn parse_for(&mut self) -> PResult<StmtKind> {
        self.advance();
        self.expect_word("each")?;
        let var = self.ident("a name for each value")?;
        if self.eat_word("in") {
            let iter = self.parse_expr()?;
            let position = if self.eat_sym(Sym::Comma) {
                self.expect_word("with")?;
                self.expect_word("position")?;
                Some(self.ident("a name for the position")?)
            } else {
                None
            };
            return Ok(StmtKind::ForEach { var, iter, position, body: self.parse_block()? });
        }
        if self.eat_word("and") {
            let value = self.ident("a name for each value")?;
            self.expect_word("in")?;
            let iter = self.parse_expr()?;
            return Ok(StmtKind::ForEachPair { key: var, value, iter, body: self.parse_block()? });
        }
        if self.eat_word("from") {
            let from = self.with_stops(&["to"], |p| p.parse_expr())?;
            self.expect_word("to")?;
            let to = self.with_stops(&["by"], |p| p.parse_expr())?;
            let step = if self.eat_word("by") { Some(self.parse_expr()?) } else { None };
            return Ok(StmtKind::ForRange { var, from, to, step, body: self.parse_block()? });
        }
        Err(self.expected("`in`, `from` or `and` after the loop's name"))
    }

    fn parse_depending(&mut self) -> PResult<StmtKind> {
        self.advance();
        self.expect_word("on")?;
        let subject = self.parse_expr()?;
        self.expect_sym(Sym::Colon)?;
        if !matches!(self.peek(), Tok::Indent) {
            return Err(Diagnostic::new(
                "E0102",
                "Write the cases of `depending on` on the lines below, indented.",
                self.span(),
            ));
        }
        self.advance();
        let lines = self.parse_indented(|p| p.parse_case().map(Some));
        let mut cases = Vec::new();
        let mut otherwise = None;
        for line in lines {
            match line {
                CaseLine::Case(c) => cases.push(c),
                CaseLine::Otherwise(b) => otherwise = Some(b),
            }
        }
        Ok(StmtKind::Depending { subject, cases, otherwise })
    }

    fn parse_case(&mut self) -> PResult<CaseLine> {
        if self.is_word("anything") && self.is_word_at(1, "else") {
            self.advance();
            self.advance();
            return Ok(CaseLine::Otherwise(self.parse_block()?));
        }
        let mut patterns = vec![self.parse_case_pattern()?];
        while self.eat_word("or") {
            patterns.push(self.parse_case_pattern()?);
        }
        Ok(CaseLine::Case(Case { patterns, body: self.parse_block()? }))
    }

    fn parse_case_pattern(&mut self) -> PResult<CasePattern> {
        let negative = self.eat_sym(Sym::Minus);
        match self.peek() {
            Tok::Number { text, decimal } => {
                self.advance();
                let text = if negative { format!("-{text}") } else { text.clone() };
                return Ok(CasePattern::Number { text, decimal: *decimal });
            }
            _ if negative => return Err(self.expected("a number after `-`")),
            _ => {}
        }
        match self.peek() {
            Tok::Text(parts) => {
                let mut text = String::new();
                for part in parts {
                    match part {
                        crate::token::TextPart::Lit(s) => text.push_str(s),
                        crate::token::TextPart::Interp(_) => {
                            return Err(Diagnostic::new("E0101", "A case can't contain `{…}`.", self.span()))
                        }
                    }
                }
                self.advance();
                Ok(CasePattern::Text(text))
            }
            Tok::Word(w) if w == "true" || w == "false" => {
                let value = w == "true";
                self.advance();
                Ok(CasePattern::Bool(value))
            }
            Tok::Word(w) if w == "nothing" => {
                self.advance();
                Ok(CasePattern::Nothing)
            }
            Tok::Word(_) => Ok(CasePattern::Option(self.ident("a choice option")?)),
            Tok::TypeName(_) => {
                let ty = self.type_ident("an option name")?;
                let mut bindings = Vec::new();
                if self.eat_word("with") {
                    loop {
                        let field = self.ident("a field name")?;
                        let var = self.ident("a name for the field's value")?;
                        bindings.push((field, var));
                        let separator = self.is_sym(Sym::Comma) || self.is_word("and");
                        if !(separator && matches!(self.peek_at(1), Tok::Word(_))) {
                            break;
                        }
                        self.advance();
                    }
                }
                Ok(CasePattern::Data { ty, bindings })
            }
            _ => Err(self.expected("a case: a value, a choice option or `anything else`")),
        }
    }

    fn parse_try(&mut self) -> PResult<StmtKind> {
        self.advance();
        let body = self.parse_block()?;
        let follows = self.is_word("if") && self.is_word_at(1, "it") && self.is_word_at(2, "fails");
        if !follows {
            return Err(Diagnostic::new("E0104", "A `try` block must be followed by `if it fails:`.", self.span()));
        }
        for _ in 0..3 {
            self.advance();
        }
        let problem = if self.eat_word("with") { Some(self.ident("a name for the problem")?) } else { None };
        let handler = self.parse_block()?;
        Ok(StmtKind::Try { body, problem, handler })
    }

    /// `on the graphics card, for each …:` (the article is dropped by the lexer).
    fn parse_on_gpu(&mut self) -> PResult<StmtKind> {
        let start = self.span();
        for _ in 0..3 {
            self.advance();
        }
        self.expect_sym(Sym::Comma)?;
        if !self.is_word("for") {
            return Err(Diagnostic::new("E0101", "After `on the graphics card,` write a `for each …:` loop.", self.span()));
        }
        let loop_kind = self.parse_for()?;
        if matches!(loop_kind, StmtKind::ForEachPair { .. }) {
            let message = "A loop over the keys and values of a map can't run on the graphics card.";
            return Err(Diagnostic::new("E0101", message, start));
        }
        Ok(StmtKind::OnGpu(vec![Stmt { kind: loop_kind, span: start.to(self.prev_span()) }]))
    }

    fn parse_parallel(&mut self) -> PResult<StmtKind> {
        self.advance();
        for w in ["these", "at", "same", "time"] {
            self.expect_word(w)?;
        }
        Ok(StmtKind::Parallel(self.parse_block()?))
    }

    // ----- phrases and unknown sentences -----

    fn parse_phrase_statement(&mut self) -> PResult<StmtKind> {
        let tables = self.tables;
        let start = self.span();
        let key = match self.peek() {
            Tok::Word(w) => Some(w.clone()),
            Tok::TypeName(n) if !tables.records.contains_key(n) => Some(n.to_lowercase()),
            _ => None,
        };
        if let Some(candidates) = key.as_deref().and_then(|k| tables.statement_index.get(k)) {
            if let Some((call, _)) = self.match_phrase(candidates, CallCtx::Statement)? {
                self.expect_end()?;
                return Ok(StmtKind::Call(call));
            }
            let err = self.last_phrase_error.take().unwrap_or_else(|| self.expected("the rest of the phrase"));
            let forms: Vec<String> = candidates.iter().map(|&i| format!("`{}`", tables.phrases[i].display())).collect();
            return Err(err.with_help(format!("This phrase is written: {}", forms.join(" or "))));
        }
        // A value written on its own line?
        let save = self.pos;
        if let Ok(value) = self.parse_expr() {
            if !matches!(value.kind, ExprKind::Name(_)) && self.at_sentence_end() {
                return Err(Diagnostic::new("E0107", "This works out a value but doesn't use it.", start.to(value.span))
                    .with_help("Did you mean `say …` to show it, or `set … to …` to keep it?"));
            }
        }
        self.pos = save;
        Err(self.unknown_sentence())
    }

    fn unknown_sentence(&self) -> Diagnostic {
        let base = Diagnostic::new("E0101", "I don't understand this sentence.", self.span());
        let first = match self.peek() {
            Tok::Word(w) => w.clone(),
            Tok::TypeName(n) => n.to_lowercase(),
            other => return base.with_label(format!("a sentence can't start with {}", other.describe())),
        };
        let statements = STATEMENT_TEMPLATES.iter().map(|(w, t)| (w.to_string(), t.to_string()));
        let phrases = self.tables.statement_index.iter().map(|(w, ids)| (w.clone(), self.tables.phrases[ids[0]].display()));
        let best = statements
            .chain(phrases)
            .map(|(w, template)| (edit_distance(&first, &w), template))
            .filter(|(d, _)| (1..=MAX_SUGGESTION_DISTANCE).contains(d))
            .min();
        match best {
            Some((_, template)) => base.with_help(format!("Did you mean `{template}`?")),
            None => base.with_label(format!("no statement or phrase starts with `{first}`")),
        }
    }
}
