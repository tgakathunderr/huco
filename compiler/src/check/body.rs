//! One body being checked: a phrase, the main program or a test. Holds its
//! variables, its inference state and the reporting helpers.

use std::collections::HashMap;

use super::types::{a, Kind, Mismatch, Subst, Ty};
use super::Checker;
use crate::ast::{Block, Expr, ExprKind, PatPart, PhraseDef, PhraseKind, RecordDef, Stmt, Type};
use crate::diag::Diagnostic;
use crate::token::Span;

/// How a variable was made, which decides whether it can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Set,
    Let,
    Loop,
    Input,
    ChangingInput,
}

#[derive(Clone, Debug)]
pub(crate) struct Var {
    pub name: String,
    pub ty: Ty,
    pub origin: Origin,
    /// Set when `ty` is a narrowed `T` for a variable that is really `T or nothing`.
    pub narrowed_from: Option<Ty>,
}

/// What `return` must give back in this body.
#[derive(Clone, Debug)]
pub(crate) enum Return {
    /// The main program or a test: `return` ends it and gives nothing back.
    Program,
    Phrase { kind: PhraseKind, ty: Ty },
}

pub(crate) struct Body<'c, 'p> {
    pub ck: &'c mut Checker<'p>,
    pub subst: Subst,
    scopes: Vec<Vec<Var>>,
    /// Type parameters of the phrase being checked (`T` in `any T`).
    pub params: HashMap<String, Ty>,
    pub ret: Return,
    pub loops: usize,
    /// Empty collections written without a type, checked at the end (E0210).
    empties: Vec<(Ty, Span, &'static str)>,
    /// Every expression's type, settled at the end and handed to the checker.
    seen: Vec<(Span, Ty)>,
    /// Every variable's type, by the span of the name that makes it.
    seen_vars: Vec<(Span, Ty)>,
    /// The outside variables each GPU loop mentions (see `TypeInfo::gpu_outer`).
    seen_gpu: Vec<(Span, Vec<(String, Ty)>)>,
}

impl<'c, 'p> Body<'c, 'p> {
    pub fn new(ck: &'c mut Checker<'p>, ret: Return) -> Self {
        Body { ck, subst: Subst::default(), scopes: vec![Vec::new()], params: HashMap::new(), ret, loops: 0, empties: Vec::new(), seen: Vec::new(), seen_vars: Vec::new(), seen_gpu: Vec::new() }
    }

    pub fn check_main(mut self, stmts: &[&Stmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
        self.finish();
    }

    pub fn check_block_top(mut self, block: &Block) {
        self.check_stmts(block);
        self.finish();
    }

    /// Checks a phrase definition and returns its return type.
    pub fn check_phrase(mut self, def: &PhraseDef) -> Ty {
        let mut unknown = Vec::new();
        for part in &def.sig.parts {
            let PatPart::Slot { name, ty, changing } = part else { continue };
            let t = self.lower_def(ty, &mut unknown);
            let origin = if *changing { Origin::ChangingInput } else { Origin::Input };
            self.note_var(name.span, &t);
            self.define(&name.name, t, origin);
        }
        let ty = match (&def.sig.giving, def.sig.kind) {
            (Some(g), _) => self.lower_def(g, &mut unknown),
            (None, PhraseKind::Value) => self.subst.fresh(Kind::Any),
            (None, PhraseKind::Predicate) => Ty::Bool,
            (None, PhraseKind::Statement) => Ty::Nothing,
        };
        self.ck.report_unknown_types(unknown, def.sig.span);
        self.ret = Return::Phrase { kind: def.sig.kind, ty: ty.clone() };
        self.check_stmts(&def.body);
        self.finish();
        let ty = self.subst.zonk(&ty);
        if self.subst.has_unknowns(&ty) { Ty::Error } else { ty }
    }

    pub fn check_field_defaults(&mut self, record: &RecordDef) {
        let mut map: HashMap<String, Ty> = record.params.iter().map(|p| (p.clone(), Ty::Param(p.clone()))).collect();
        for field in &record.fields {
            let Some(default) = &field.default else { continue };
            let t = self.ck.lower(&field.ty, &mut self.subst, &mut map, false, &mut Vec::new());
            let found = self.check_expr(default);
            self.expect(&t, &found, default);
        }
        self.finish();
    }

    /// Settles what is left and reports empty collections nothing settled.
    fn finish(&mut self) {
        self.subst.default_numbers();
        for (span, ty) in std::mem::take(&mut self.seen) {
            let ty = self.subst.zonk(&ty);
            self.ck.info.exprs.insert((span.start, span.end), ty);
        }
        for (span, ty) in std::mem::take(&mut self.seen_vars) {
            let ty = self.subst.zonk(&ty);
            self.ck.info.vars.insert((span.start, span.end), ty);
        }
        for (span, outer) in std::mem::take(&mut self.seen_gpu) {
            let outer = outer.into_iter().map(|(n, t)| (n, self.subst.zonk(&t))).collect();
            self.ck.info.gpu_outer.insert((span.start, span.end), outer);
        }
        for (ty, span, kind) in std::mem::take(&mut self.empties) {
            if self.subst.has_unknowns(&ty) {
                self.ck.diags.push(
                    Diagnostic::new("E0210", format!("I can't tell what goes in this empty {kind}."), span)
                        .with_help(format!("Write `empty {kind} of …`, for example `empty {kind} of Text`.")),
                );
            }
        }
    }

    pub fn note_type(&mut self, span: Span, ty: Ty) {
        self.seen.push((span, ty));
    }

    /// Records the type of the variable a name makes, for later stages.
    pub fn note_var(&mut self, span: Span, ty: &Ty) {
        self.seen_vars.push((span, ty.clone()));
    }

    /// Records the variables from outside a GPU loop that it mentions.
    pub fn note_gpu_loop(&mut self, stmt: &crate::ast::Stmt) {
        let outer = crate::gpu::mentioned(stmt).into_iter().filter_map(|n| self.lookup(&n).map(|v| (n, v.ty.clone()))).collect();
        self.seen_gpu.push((stmt.span, outer));
    }

    pub fn note_empty(&mut self, ty: Ty, span: Span, kind: &'static str) {
        self.empties.push((ty, span, kind));
    }

    /// A type written in this body, where phrase type parameters are fixed.
    pub fn lower_def(&mut self, t: &Type, unknown: &mut Vec<String>) -> Ty {
        self.ck.lower(t, &mut self.subst, &mut self.params, false, unknown)
    }

    pub fn lower_here(&mut self, t: &Type, span: Span) -> Ty {
        let mut unknown = Vec::new();
        let ty = self.lower_def(t, &mut unknown);
        self.ck.report_unknown_types(unknown, span);
        ty
    }

    // ----- scopes -----

    pub fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    pub fn scoped(&mut self, block: &Block, vars: Vec<(String, Ty, Origin)>) {
        self.push_scope();
        for (name, ty, origin) in vars {
            self.define(&name, ty, origin);
        }
        self.check_stmts(block);
        self.pop_scope();
    }

    pub fn define(&mut self, name: &str, ty: Ty, origin: Origin) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(Var { name: name.to_string(), ty, origin, narrowed_from: None });
        }
    }

    /// Adds a narrowed view of a variable (spec §4.6).
    pub fn narrow(&mut self, name: &str) {
        let Some(var) = self.lookup(name).cloned() else { return };
        let Ty::Opt(inner) = self.subst.resolve(&var.ty) else { return };
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(Var { name: var.name, ty: *inner, origin: var.origin, narrowed_from: Some(var.ty) });
        }
    }

    pub fn lookup(&self, name: &str) -> Option<&Var> {
        self.scopes.iter().rev().flat_map(|s| s.iter().rev()).find(|v| v.name == name)
    }

    pub fn lookup_mut(&mut self, name: &str) -> Option<&mut Var> {
        self.scopes.iter_mut().rev().flat_map(|s| s.iter_mut().rev()).find(|v| v.name == name)
    }

    /// Names close to a misspelt one, for "Did you mean …?".
    pub fn suggestion(&self, name: &str) -> Option<String> {
        let vars = self.scopes.iter().flatten().map(|v| v.name.as_str());
        let options = self.ck.options.keys().copied();
        vars.chain(options)
            .filter(|n| crate::keywords::edit_distance(n, name) <= 2.max(name.len() / 4))
            .min_by_key(|n| crate::keywords::edit_distance(n, name))
            .map(str::to_string)
    }

    pub fn unknown_name(&mut self, name: &str, span: Span) {
        let mut d = Diagnostic::new("E0201", format!("I don't know anything called `{name}`."), span);
        if let Some(s) = self.suggestion(name) {
            d = d.with_help(format!("Did you mean `{s}`?"));
        }
        self.ck.diags.push(d);
    }

    // ----- reporting -----

    pub fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        self.ck.diags.push(Diagnostic::new(code, message, span));
    }

    pub fn error_help(&mut self, code: &'static str, message: impl Into<String>, span: Span, help: impl Into<String>) {
        self.ck.diags.push(Diagnostic::new(code, message, span).with_help(help));
    }

    /// `x` for a variable, otherwise "this".
    pub fn what(&self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Name(n) => format!("`{n}`"),
            _ => "this".into(),
        }
    }

    /// Requires `found` to fit where `expected` is needed; reports a mismatch at `e`.
    pub fn expect(&mut self, expected: &Ty, found: &Ty, e: &Expr) -> bool {
        match self.subst.expect(expected, found, e.span) {
            Ok(()) => true,
            Err(m) => {
                let what = self.what(e);
                self.report(m, &what, e.span);
                false
            }
        }
    }

    pub fn unify_at(&mut self, expected: &Ty, found: &Ty, e: &Expr) -> bool {
        match self.subst.unify(expected, found, e.span) {
            Ok(()) => true,
            Err(m) => {
                let what = self.what(e);
                self.report(m, &what, e.span);
                false
            }
        }
    }

    /// A type as messages show it: whole-number literals not yet settled are Integers.
    pub fn show(&self, t: &Ty) -> Ty {
        let mut settled = self.subst.clone();
        settled.default_numbers();
        settled.zonk(t)
    }

    /// Whether a type is still completely open (not even known to be a number).
    pub fn is_open(&self, t: &Ty) -> bool {
        matches!(self.subst.resolve(t), Ty::Var(_)) && self.subst.kind(t) == Some(Kind::Any)
    }

    /// Turns a mismatch into the right diagnostic (E0202, E0203 or E0206).
    pub fn report(&mut self, m: Mismatch, what: &str, span: Span) {
        let Mismatch { expected, found, flexible_settled_at } = m;
        let (expected, found) = (self.show(&expected), self.show(&found));
        let int_dec = matches!((&expected, &found), (Ty::Int, Ty::Dec) | (Ty::Dec, Ty::Int));
        if let (true, Some(first)) = (int_dec, flexible_settled_at) {
            let line = self.ck.line_of(first);
            let message = format!("{} is used as a whole number and as a decimal (it was settled on line {line}).", capital(what));
            let help = "A whole number like `0` becomes a Decimal only if every use needs one; convert with `as Decimal`.";
            return self.error_help("E0203", message, span, help);
        }
        if let Ty::Opt(inner) = &found {
            if !matches!(expected, Ty::Opt(_)) && self.subst.clone().unify(&expected, inner, span).is_ok() {
                let name = what.trim_matches('`');
                let help = if what.starts_with('`') {
                    format!("Check `if {name} is not nothing` first, or use `{name} or else …`.")
                } else {
                    "Check it with `is not nothing` first, or add `or else …`.".to_string()
                };
                return self.error_help("E0206", format!("{} might be nothing.", capital(what)), span, help);
            }
        }
        let message = format!("{} is {}, but {} is needed here.", capital(what), a(&found), a(&expected));
        match (&expected, &found) {
            (Ty::Dec, Ty::Int | Ty::Single) => self.error_help("E0202", message, span, "Write `… as Decimal` to convert it."),
            (Ty::Single, Ty::Int | Ty::Dec) => self.error_help("E0202", message, span, "Write `… as Single` to convert it."),
            (Ty::Int, Ty::Dec | Ty::Single) => {
                self.error_help("E0202", message, span, "Use `round …`, `floor of …` or `… as Integer` to make a whole number.")
            }
            (Ty::Text, _) => self.error_help("E0202", message, span, "Write `… as Text` to get its text form."),
            _ => self.error("E0202", message, span),
        }
    }
}

pub fn capital(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
