//! Types in statements (spec/02-grammar.md §2.4).

use std::collections::HashSet;

use super::access::{place_name, place_root};
use super::body::{Body, Origin, Return};
use super::expr::narrowings;
use super::types::{a, Kind, Ty};
use crate::ast::{Block, Branch, Case, CasePattern, Expr, Ident, Place, PhraseKind, Stmt, StmtKind, Type};

/// Whether a block always ends by leaving (so code after an `if` is narrowed).
fn leaves(block: &Block) -> bool {
    matches!(
        block.last().map(|s| &s.kind),
        Some(StmtKind::Return(_) | StmtKind::Fail(_) | StmtKind::Stop | StmtKind::Skip)
    )
}

impl Body<'_, '_> {
    pub fn check_stmts(&mut self, block: &Block) {
        for stmt in block {
            self.check_stmt(stmt);
        }
    }

    pub fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Set { place, ty, value } => self.check_set(place, ty.as_ref(), value),
            StmtKind::Let { name, ty, value } => {
                let t = self.typed_value(ty.as_ref(), value);
                self.note_var(name.span, &t);
                self.define(&name.name, t, Origin::Let);
            }
            StmtKind::Add { value, target } => self.check_add(value, target),
            StmtKind::Subtract { value: by, target } | StmtKind::Multiply { target, by } => {
                let word = if matches!(stmt.kind, StmtKind::Subtract { .. }) { "`subtract`" } else { "`multiply`" };
                self.check_number_update(target, by, word);
            }
            StmtKind::Divide { target, by } => self.check_divide(target, by),
            StmtKind::RemoveItem { index, from } => self.check_remove(from, index, true),
            StmtKind::Remove { value, from } => self.check_remove(from, value, false),
            StmtKind::Say(e) | StmtKind::Write(e) => {
                self.check_expr(e);
            }
            StmtKind::If { branches, otherwise } => self.check_if(branches, otherwise.as_ref()),
            StmtKind::While { cond, body } => {
                let t = self.check_expr(cond);
                self.require_bool(&t, cond);
                self.in_loop(|b| b.narrowed_block(body, &narrowings(cond).0));
            }
            StmtKind::RepeatTimes { count, body } => {
                let t = self.check_expr(count);
                self.unify_at(&Ty::Int, &t, count);
                self.in_loop(|b| b.scoped(body, Vec::new()));
            }
            StmtKind::RepeatForever { body } => self.in_loop(|b| b.scoped(body, Vec::new())),
            StmtKind::ForEach { var, iter, position, body } => self.check_for_each(var, iter, position.as_ref(), body),
            StmtKind::ForEachPair { key, value, iter, body } => self.check_for_pairs(key, value, iter, body),
            StmtKind::ForRange { var, from, to, step, body } => self.check_for_range(var, from, to, step.as_ref(), body),
            StmtKind::Depending { subject, cases, otherwise } => self.check_depending(subject, cases, otherwise.as_ref()),
            StmtKind::Try { body, problem, handler } => {
                self.scoped(body, Vec::new());
                if let Some(p) = problem {
                    self.note_var(p.span, &Ty::Text);
                }
                let vars = problem.iter().map(|p| (p.name.clone(), Ty::Text, Origin::Let)).collect();
                self.scoped(handler, vars);
            }
            StmtKind::Fail(e) => {
                let t = self.check_expr(e);
                self.unify_at(&Ty::Text, &t, e);
            }
            StmtKind::Return(value) => self.check_return(value.as_ref(), stmt),
            StmtKind::Stop | StmtKind::Skip => {
                if self.loops == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Stop) { "stop" } else { "skip" };
                    self.error("E0213", format!("`{word}` only works inside a loop."), stmt.span);
                }
            }
            StmtKind::Check(e) => {
                let t = self.check_expr(e);
                self.require_bool(&t, e);
            }
            StmtKind::Parallel(block) => self.check_parallel(block),
            StmtKind::OnGpu(block) => {
                self.note_gpu_loop(stmt);
                block.iter().for_each(|s| self.check_stmt(s));
            }
            StmtKind::Call(call) => {
                self.check_call(call, None, stmt.span);
            }
        }
    }

    fn in_loop(&mut self, f: impl FnOnce(&mut Self)) {
        self.loops += 1;
        f(self);
        self.loops -= 1;
    }

    fn narrowed_block(&mut self, block: &Block, names: &[String]) {
        self.push_scope();
        for n in names {
            self.narrow(n);
        }
        self.scoped(block, Vec::new());
        self.pop_scope();
    }

    /// The type of a `set`/`let` value, checked against a written type if there is one.
    fn typed_value(&mut self, ty: Option<&Type>, value: &Expr) -> Ty {
        let found = self.check_expr(value);
        let Some(written) = ty else { return found };
        let want = self.lower_here(written, value.span);
        self.expect(&want, &found, value);
        want
    }

    fn check_set(&mut self, place: &Place, ty: Option<&Type>, value: &Expr) {
        let Place::Name(id) = place else {
            let want = self.target(place);
            let found = self.check_expr(value);
            self.expect(&want, &found, value);
            return;
        };
        let Some(var) = self.lookup(&id.name).cloned() else {
            let t = self.typed_value(ty, value);
            self.note_var(id.span, &t);
            self.define(&id.name, t, Origin::Set);
            return;
        };
        self.require_changeable(&id.name, var.origin, id.span);
        let found = self.typed_value(ty, value);
        let want = var.narrowed_from.clone().unwrap_or(var.ty.clone());
        if self.expect(&want, &found, value) && var.narrowed_from.is_some() {
            // Setting a narrowed variable may make it nothing again.
            if let Some(v) = self.lookup_mut(&id.name) {
                v.ty = want;
                v.narrowed_from = None;
            }
        }
    }

    fn check_add(&mut self, value: &Expr, target: &Place) {
        let tt = self.target(target);
        let vt = self.check_expr(value);
        match self.subst.resolve(&tt) {
            Ty::List(e) | Ty::Set(e) => {
                self.expect(&e, &vt, value);
            }
            Ty::Text => {
                let help = "Text is joined with `followed by`: `set t to t followed by …`.";
                self.error_help("E0202", "Only numbers, lists and sets can be added to.", value.span, help);
            }
            _ => {
                let target_expr = Expr::new(crate::ast::ExprKind::Name(place_name(target).name.clone()), place_name(target).span);
                if self.number_operand(&tt, &target_expr, "`add`") & self.number_operand(&vt, value, "`add`") {
                    self.unify_number_target(&tt, &vt, &target_expr, value);
                }
            }
        }
    }

    fn check_number_update(&mut self, target: &Place, by: &Expr, word: &str) {
        let tt = self.target(target);
        let vt = self.check_expr(by);
        let id = place_name(target);
        let target_expr = Expr::new(crate::ast::ExprKind::Name(id.name.clone()), id.span);
        if self.number_operand(&tt, &target_expr, word) & self.number_operand(&vt, by, word) {
            self.unify_number_target(&tt, &vt, &target_expr, by);
        }
    }

    /// Makes a number variable and the value changing it the same type. A flexible
    /// variable used two ways is reported by its name (E0203).
    fn unify_number_target(&mut self, target: &Ty, value: &Ty, target_expr: &Expr, value_expr: &Expr) {
        if let Err(m) = self.subst.unify(target, value, value_expr.span) {
            let culprit = if m.flexible_settled_at.is_some() { target_expr } else { value_expr };
            let what = self.what(culprit);
            self.report(m, &what, culprit.span);
        }
    }

    fn check_divide(&mut self, target: &Place, by: &Expr) {
        let tt = self.target(target);
        let vt = self.check_expr(by);
        self.number_operand(&vt, by, "`divide`");
        let id = place_name(target);
        if self.subst.resolve(&tt) == Ty::Int {
            let message = "Dividing makes a decimal, but this is an Integer.";
            let help = format!("Use `set {0} to quotient of {0} and …`, or make it a Decimal.", self.ck.source(id.span));
            self.error_help("E0214", message, id.span, help);
            return;
        }
        let target_expr = Expr::new(crate::ast::ExprKind::Name(id.name.clone()), id.span);
        if self.subst.resolve(&tt) == Ty::Single {
            self.unify_at(&Ty::Single, &vt, by);
            return;
        }
        self.unify_at(&Ty::Dec, &tt, &target_expr);
    }

    fn check_remove(&mut self, from: &Place, what: &Expr, by_position: bool) {
        let ct = self.target(from);
        let wt = self.check_expr(what);
        match (self.subst.resolve(&ct), by_position) {
            (Ty::List(_), true) => {
                self.unify_at(&Ty::Int, &wt, what);
            }
            (Ty::List(e) | Ty::Set(e), false) | (Ty::Map(e, _), _) => {
                self.expect(&e, &wt, what);
            }
            (Ty::Error | Ty::Var(_), _) => {}
            (other, _) => {
                let message = format!("Only lists, sets and maps have things to remove, but this is {}.", a(&self.show(&other)));
                self.error("E0202", message, place_name(from).span);
            }
        }
    }

    fn check_if(&mut self, branches: &[Branch], otherwise: Option<&Block>) {
        // Each later branch sees what earlier conditions ruled out.
        let mut pushed = 0;
        let mut all_leave = true;
        for branch in branches {
            let t = self.check_expr(&branch.cond);
            self.require_bool(&t, &branch.cond);
            let (when_true, when_false) = narrowings(&branch.cond);
            self.narrowed_block(&branch.body, &when_true);
            all_leave &= leaves(&branch.body);
            self.push_scope();
            pushed += 1;
            for n in &when_false {
                self.narrow(n);
            }
        }
        if let Some(block) = otherwise {
            self.scoped(block, Vec::new());
        }
        for _ in 0..pushed {
            self.pop_scope();
        }
        // `if x is nothing: return` narrows `x` for the rest of the block.
        if otherwise.is_none() && all_leave {
            for branch in branches {
                for n in narrowings(&branch.cond).1 {
                    self.narrow(&n);
                }
            }
        }
    }

    fn check_for_each(&mut self, var: &Ident, iter: &Expr, position: Option<&Ident>, body: &Block) {
        let it = self.check_expr(iter);
        let open = self.is_open(&it);
        let elem = match self.subst.resolve(&it) {
            Ty::List(e) | Ty::Set(e) | Ty::Map(e, _) => *e,
            Ty::Text => Ty::Text,
            Ty::Var(_) if open => {
                let e = self.subst.fresh(Kind::Any);
                self.unify_at(&Ty::list(e.clone()), &it, iter);
                e
            }
            Ty::Error => Ty::Error,
            other => {
                let message = format!("`for each` goes through a list, set, map or text, but this is {}.", a(&self.show(&other)));
                self.error("E0202", message, iter.span);
                Ty::Error
            }
        };
        self.note_var(var.span, &elem);
        if let Some(p) = position {
            self.note_var(p.span, &Ty::Int);
        }
        let mut vars = vec![(var.name.clone(), elem, Origin::Loop)];
        vars.extend(position.map(|p| (p.name.clone(), Ty::Int, Origin::Loop)));
        self.in_loop(|b| b.scoped(body, vars));
    }

    fn check_for_pairs(&mut self, key: &Ident, value: &Ident, iter: &Expr, body: &Block) {
        let it = self.check_expr(iter);
        let (k, v) = (self.subst.fresh(Kind::Any), self.subst.fresh(Kind::Any));
        let map = Ty::Map(Box::new(k.clone()), Box::new(v.clone()));
        if self.subst.unify(&map, &it, iter.span).is_err() {
            let message = format!("`for each … and … in` goes through a map, but this is {}.", a(&self.show(&it)));
            self.error("E0202", message, iter.span);
        }
        self.note_var(key.span, &k);
        self.note_var(value.span, &v);
        let vars = vec![(key.name.clone(), k, Origin::Loop), (value.name.clone(), v, Origin::Loop)];
        self.in_loop(|b| b.scoped(body, vars));
    }

    fn check_for_range(&mut self, var: &Ident, from: &Expr, to: &Expr, step: Option<&Expr>, body: &Block) {
        let ft = self.check_expr(from);
        self.number_operand(&ft, from, "A counting loop");
        for e in std::iter::once(to).chain(step) {
            let t = self.check_expr(e);
            if self.number_operand(&t, e, "A counting loop") {
                self.unify_at(&ft, &t, e);
            }
        }
        self.note_var(var.span, &ft);
        self.in_loop(|b| b.scoped(body, vec![(var.name.clone(), ft, Origin::Loop)]));
    }

    fn check_return(&mut self, value: Option<&Expr>, stmt: &Stmt) {
        match (self.ret.clone(), value) {
            (Return::Program, None) | (Return::Phrase { kind: PhraseKind::Statement, .. }, None) => {}
            (Return::Program, Some(v)) => {
                self.check_expr(v);
                self.error_help("E0202", "The main program can't give back a value.", v.span, "Use `end program with code …` to stop with a code.");
            }
            (Return::Phrase { kind: PhraseKind::Statement, .. }, Some(v)) => {
                self.check_expr(v);
                let help = "Write `to find …, giving …` for a phrase that gives back a value.";
                self.error_help("E0202", "This phrase does something; it doesn't give back a value.", v.span, help);
            }
            (Return::Phrase { .. }, None) => {
                self.error("E0202", "This phrase gives back a value, so `return` needs one.", stmt.span);
            }
            (Return::Phrase { ty, .. }, Some(v)) => {
                let found = self.check_expr(v);
                self.expect(&ty, &found, v);
            }
        }
    }

    /// E0215: statements run at the same time must not change the same variable.
    fn check_parallel(&mut self, block: &Block) {
        let mut seen: HashSet<String> = HashSet::new();
        for stmt in block {
            self.check_stmt(stmt);
            for name in changed_names(stmt) {
                if !seen.insert(name.clone()) {
                    let message = format!("Two statements in `do these at the same time` both change `{name}`.");
                    self.error_help("E0215", message, stmt.span, "Run them one after the other, or give each its own variable.");
                }
            }
        }
    }

    fn check_depending(&mut self, subject: &Expr, cases: &[Case], otherwise: Option<&Block>) {
        let st = self.check_expr(subject);
        let mut covered: Vec<String> = Vec::new();
        for case in cases {
            self.push_scope();
            for pattern in &case.patterns {
                if let Some(option) = self.check_pattern(&st, pattern, subject) {
                    covered.push(option);
                }
            }
            self.scoped(&case.body, Vec::new());
            self.pop_scope();
        }
        if let Some(block) = otherwise {
            self.scoped(block, Vec::new());
            return;
        }
        let Ty::Named(choice, _) = self.subst.resolve(&st) else { return };
        let Some(info) = self.ck.choices.get(choice.as_str()) else { return };
        let missing: Vec<String> = info.options.iter().filter(|o| !covered.iter().any(|c| c == *o)).map(|o| format!("`{o}`")).collect();
        if !missing.is_empty() {
            let message = format!("This `depending on` doesn't handle {}.", missing.join(" or "));
            self.error_help("E0208", message, subject.span, "Add a case for each, or `anything else:`.");
        }
    }

    /// Checks one case pattern. Returns the choice option it covers, if any.
    fn check_pattern(&mut self, st: &Ty, pattern: &CasePattern, subject: &Expr) -> Option<String> {
        let literal = |b: &mut Self, t: Ty| {
            if b.subst.clone().expect(st, &t, subject.span).is_ok() {
                let _ = b.subst.expect(st, &t, subject.span);
            } else {
                b.unify_at(st, &t, subject);
            }
        };
        match pattern {
            CasePattern::Number { decimal, .. } => {
                let t = if *decimal { self.subst.fraction() } else { self.subst.flexible() };
                literal(self, t);
            }
            CasePattern::Text(_) => literal(self, Ty::Text),
            CasePattern::Bool(_) => literal(self, Ty::Bool),
            CasePattern::Nothing => {
                if !matches!(self.subst.resolve(st), Ty::Opt(_) | Ty::Var(_) | Ty::Error) {
                    self.error("E0202", format!("This can never be nothing: it is {}.", a(&self.show(st))), subject.span);
                }
            }
            CasePattern::Option(id) => return self.option_pattern(st, id, subject, None),
            CasePattern::Data { ty, bindings } => return self.option_pattern(st, ty, subject, Some(bindings)),
        }
        None
    }

    fn option_pattern(&mut self, st: &Ty, id: &Ident, subject: &Expr, bindings: Option<&[(Ident, Ident)]>) -> Option<String> {
        let Some(info) = self.ck.options.get(id.name.as_str()) else {
            self.unknown_name(&id.name, id.span);
            return None;
        };
        let (choice, fields) = (info.choice, info.fields);
        let params = self.ck.choices.get(choice).map_or(&[][..], |c| c.params);
        let args: Vec<Ty> = params.iter().map(|_| self.subst.fresh(Kind::Any)).collect();
        self.unify_at(&Ty::Named(choice.to_string(), args.clone()), st, subject);
        let mut map = super::Checker::param_map(params, &args);
        for (field, name) in bindings.unwrap_or(&[]) {
            let ty = match fields.and_then(|fs| fs.iter().find(|(f, _)| f.name == field.name)) {
                Some((_, t)) => self.ck.lower(t, &mut self.subst, &mut map, true, &mut Vec::new()),
                None => {
                    self.error("E0201", format!("`{}` has no field called `{}`.", id.name, field.name), field.span);
                    Ty::Error
                }
            };
            self.note_var(name.span, &ty);
            self.define(&name.name, ty, Origin::Let);
        }
        Some(id.name.clone())
    }
}

/// The variables a statement changes (for E0215).
fn changed_names(stmt: &Stmt) -> Vec<String> {
    let root = |p: &Place| place_name(p).name.clone();
    match &stmt.kind {
        StmtKind::Set { place, .. } => vec![root(place)],
        StmtKind::Let { name, .. } => vec![name.name.clone()],
        StmtKind::Add { target, .. }
        | StmtKind::Subtract { target, .. }
        | StmtKind::Multiply { target, .. }
        | StmtKind::Divide { target, .. } => vec![root(target)],
        StmtKind::RemoveItem { from, .. } | StmtKind::Remove { from, .. } => vec![root(from)],
        StmtKind::Call(call) => call.args.iter().filter_map(place_root).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}
