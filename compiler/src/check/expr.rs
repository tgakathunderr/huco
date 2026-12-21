//! Types of expressions (spec/02-grammar.md §2.5, 04-types.md).

use super::body::{capital, Body};
use super::types::{a, Kind, Ty};
use crate::ast::{BinOp, CmpOp, EmptyKind, Expr, ExprKind, TextSeg, Type};

/// Names narrowed by a condition: (when it is true, when it is false).
pub(crate) type Narrowing = (Vec<String>, Vec<String>);

/// Which variables a condition proves are not nothing (spec §4.6).
pub(crate) fn narrowings(cond: &Expr) -> Narrowing {
    match &cond.kind {
        ExprKind::IsNothing { value, negated } => match &value.kind {
            ExprKind::Name(n) if *negated => (vec![n.clone()], Vec::new()),
            ExprKind::Name(n) => (Vec::new(), vec![n.clone()]),
            _ => Default::default(),
        },
        ExprKind::Not(inner) => {
            let (t, f) = narrowings(inner);
            (f, t)
        }
        ExprKind::Binary { op: BinOp::And, left, right } => {
            let (mut t, _) = narrowings(left);
            t.extend(narrowings(right).0);
            (t, Vec::new())
        }
        ExprKind::Binary { op: BinOp::Or, left, right } => {
            let (_, mut f) = narrowings(left);
            f.extend(narrowings(right).1);
            (Vec::new(), f)
        }
        _ => Default::default(),
    }
}

impl Body<'_, '_> {
    /// The type of an expression. It is also kept for code generation.
    pub fn check_expr(&mut self, e: &Expr) -> Ty {
        let t = self.infer_expr(e);
        self.note_type(e.span, t.clone());
        t
    }

    fn infer_expr(&mut self, e: &Expr) -> Ty {
        match &e.kind {
            ExprKind::Integer(_) => self.subst.flexible(),
            ExprKind::Decimal(_) => self.subst.fraction(),
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Nothing => Ty::Nothing,
            ExprKind::Text(segs) => {
                for seg in segs {
                    if let TextSeg::Expr(inner) = seg {
                        self.check_expr(inner);
                    }
                }
                Ty::Text
            }
            ExprKind::Name(n) => self.check_name(n, e),
            ExprKind::List(items) => Ty::list(self.same_type(items)),
            ExprKind::Set(items) => Ty::Set(Box::new(self.same_type(items))),
            ExprKind::Map(pairs) => self.check_map(pairs),
            ExprKind::Empty(kind) => self.check_empty(kind, e),
            ExprKind::New { ty, fields } => self.check_new(ty, fields, e.span),
            ExprKind::Item { index, of } => {
                let container = self.check_expr(of);
                self.item_type(&container, index, of)
            }
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => {
                let container = self.check_expr(of);
                self.field_type(&container, name, of)
            }
            ExprKind::Call(call) => self.check_call(call, None, e.span),
            ExprKind::Predicate { subject, call, .. } => self.check_call(call, Some(subject), e.span),
            ExprKind::Neg(inner) => {
                let t = self.check_expr(inner);
                self.number_operand(&t, inner, "`-`");
                t
            }
            ExprKind::Not(inner) => {
                self.condition_operand(inner);
                Ty::Bool
            }
            ExprKind::Binary { op, left, right } => self.check_binary(*op, left, right),
            ExprKind::Compare { op, left, right } => self.check_compare(*op, left, right),
            ExprKind::IsType { value, ty, .. } => {
                self.check_expr(value);
                self.lower_here(ty, e.span);
                Ty::Bool
            }
            ExprKind::IsNothing { value, .. } => {
                self.check_expr(value);
                Ty::Bool
            }
            ExprKind::Contains { container, element, .. } => self.check_contains(container, element),
            ExprKind::As { value, ty } => self.check_as(value, ty, e),
            ExprKind::OrElse { value, fallback } => self.check_or_else(value, fallback),
        }
    }

    fn check_name(&mut self, n: &str, e: &Expr) -> Ty {
        if let Some(var) = self.lookup(n) {
            return var.ty.clone();
        }
        if let Some(choice) = self.ck.options.get(n).map(|o| o.choice) {
            if self.ck.options[n].fields.is_some() {
                let message = format!("`{n}` carries data, so it is made with `new {n} with …`.");
                self.error("E0202", message, e.span);
                return Ty::Error;
            }
            let count = self.ck.choices.get(choice).map_or(0, |c| c.params.len());
            let args = (0..count).map(|_| self.subst.fresh(Kind::Any)).collect();
            return Ty::Named(choice.to_string(), args);
        }
        self.unknown_name(n, e.span);
        Ty::Error
    }

    /// The common type of a list or set literal's items.
    fn same_type(&mut self, items: &[Expr]) -> Ty {
        let elem = self.subst.fresh(Kind::Any);
        for item in items {
            let t = self.check_expr(item);
            self.unify_at(&elem, &t, item);
        }
        elem
    }

    fn check_map(&mut self, pairs: &[(Expr, Expr)]) -> Ty {
        let (k, v) = (self.subst.fresh(Kind::Any), self.subst.fresh(Kind::Any));
        for (key, value) in pairs {
            let kt = self.check_expr(key);
            self.unify_at(&k, &kt, key);
            let vt = self.check_expr(value);
            self.unify_at(&v, &vt, value);
        }
        Ty::Map(Box::new(k), Box::new(v))
    }

    fn check_empty(&mut self, kind: &EmptyKind, e: &Expr) -> Ty {
        let written = |t: &Type, body: &mut Self| body.lower_here(t, e.span);
        match kind {
            EmptyKind::List(Some(t)) => Ty::list(written(t, self)),
            EmptyKind::Set(Some(t)) => Ty::Set(Box::new(written(t, self))),
            EmptyKind::Map(Some((k, v))) => {
                let k = written(k, self);
                Ty::Map(Box::new(k), Box::new(written(v, self)))
            }
            EmptyKind::List(None) => {
                let t = Ty::list(self.subst.fresh(Kind::Any));
                self.note_empty(t.clone(), e.span, "list");
                t
            }
            EmptyKind::Set(None) => {
                let t = Ty::Set(Box::new(self.subst.fresh(Kind::Any)));
                self.note_empty(t.clone(), e.span, "set");
                t
            }
            EmptyKind::Map(None) => {
                let t = Ty::Map(Box::new(self.subst.fresh(Kind::Any)), Box::new(self.subst.fresh(Kind::Any)));
                self.note_empty(t.clone(), e.span, "map");
                t
            }
        }
    }

    /// Requires a number. Reports E0206 for a value that may be nothing, else E0202.
    pub fn number_operand(&mut self, t: &Ty, e: &Expr, op: &str) -> bool {
        if self.subst.require_number(t) {
            return true;
        }
        let what = self.what(e);
        match self.subst.resolve(t) {
            Ty::Opt(inner) if inner.is_number() || matches!(*inner, Ty::Var(_)) => {
                let help = format!("Check it with `is not nothing` first, or write `{} or else 0`.", self.ck.source(e.span));
                self.error_help("E0206", format!("{} might be nothing.", capital(&what)), e.span, help);
            }
            other => {
                let message = format!("{op} works on numbers, but {what} is {}.", a(&self.show(&other)));
                self.error("E0202", message, e.span);
            }
        }
        false
    }

    /// Checks one side of `and`, `or` or `not`: it must be true or false.
    pub fn condition_operand(&mut self, e: &Expr) {
        let t = self.check_expr(e);
        self.require_bool(&t, e);
    }

    pub fn require_bool(&mut self, t: &Ty, e: &Expr) -> bool {
        if self.subst.unify(&Ty::Bool, t, e.span).is_ok() {
            return true;
        }
        let found = self.show(t);
        let message = format!("A condition must be true or false, but this is {}.", a(&found));
        self.error("E0205", message, e.span);
        false
    }

    fn check_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Ty {
        match op {
            BinOp::And | BinOp::Or => {
                self.condition_operand(left);
                // In `x is not nothing and x is more than 3`, `x` is narrowed on the right.
                let narrowed = if op == BinOp::And { narrowings(left).0 } else { narrowings(left).1 };
                self.push_scope();
                for name in &narrowed {
                    self.narrow(name);
                }
                let rt = self.check_expr(right);
                self.pop_scope();
                if !(op == BinOp::Or && self.is_bare_alternative(left, right, &rt)) {
                    self.require_bool(&rt, right);
                }
                Ty::Bool
            }
            BinOp::Concat => {
                self.check_expr(left);
                self.check_expr(right);
                Ty::Text
            }
            BinOp::Div => {
                let (lt, rt) = (self.check_expr(left), self.check_expr(right));
                let ok = self.number_operand(&lt, left, "`divided by`") & self.number_operand(&rt, right, "`divided by`");
                // Singles divide to a Single; everything else to a Decimal.
                let single = [&lt, &rt].iter().any(|t| self.subst.resolve(t) == Ty::Single);
                if ok && single {
                    return self.check_arithmetic_types(&lt, &rt, left, right);
                }
                Ty::Dec
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul => self.check_arithmetic(op, left, right),
        }
    }

    /// E0204: `x is 5 or 6`, where the right side is not a condition.
    fn is_bare_alternative(&mut self, left: &Expr, right: &Expr, rt: &Ty) -> bool {
        let ExprKind::Compare { op: CmpOp::Eq, left: subject, .. } = &left.kind else { return false };
        if self.subst.clone().unify(&Ty::Bool, rt, right.span).is_ok() {
            return false;
        }
        let (s, r) = (self.ck.source(subject.span), self.ck.source(right.span));
        let message = "`or` joins two conditions, but the right side is not a condition.";
        self.error_help("E0204", message, right.span, format!("Did you mean `{} or {s} is {r}`?", self.ck.source(left.span)));
        true
    }

    fn check_arithmetic(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Ty {
        let word = match op {
            BinOp::Add => "`plus`",
            BinOp::Sub => "`minus`",
            _ => "`times`",
        };
        let (lt, rt) = (self.check_expr(left), self.check_expr(right));
        let ok = self.number_operand(&lt, left, word) & self.number_operand(&rt, right, word);
        if !ok {
            return Ty::Error;
        }
        self.check_arithmetic_types(&lt, &rt, left, right)
    }

    /// Both sides of arithmetic must be the same kind of number (E0202): the
    /// message says which side to convert, to the wider of the two.
    fn check_arithmetic_types(&mut self, lt: &Ty, rt: &Ty, left: &Expr, right: &Expr) -> Ty {
        let Err(m) = self.subst.unify(lt, rt, right.span) else { return lt.clone() };
        let (l, r) = (self.show(lt), self.show(rt));
        if m.flexible_settled_at.is_some() {
            let what = self.what(right);
            self.report(m, &what, right.span);
            return Ty::Error;
        }
        // Convert toward a Single if one side is a Single, else toward a Decimal.
        let target = if l == Ty::Single || r == Ty::Single { Ty::Single } else { Ty::Dec };
        let (kept, other, other_ty) = if l == target { (left, right, &r) } else { (right, left, &l) };
        let (kw, ow) = (self.what(kept), self.what(other));
        let message = format!("{} is {} but {ow} is {}, and they can't be mixed.", capital(&kw), a(&target), a(other_ty));
        let help = format!("Write `{} as {target}`.", self.ck.source(other.span));
        self.error_help("E0202", message, other.span, help);
        Ty::Error
    }

    fn check_compare(&mut self, op: CmpOp, left: &Expr, right: &Expr) -> Ty {
        let (lt, rt) = (self.check_expr(left), self.check_expr(right));
        let fits = |body: &mut Self, x: &Ty, y: &Ty| {
            let mut trial = body.subst.clone();
            let ok = trial.unify(x, y, left.span).is_ok() || {
                trial = body.subst.clone();
                trial.expect(x, y, left.span).is_ok()
            } || {
                trial = body.subst.clone();
                trial.expect(y, x, left.span).is_ok()
            };
            if ok {
                body.subst = trial;
            }
            ok
        };
        if !fits(self, &lt, &rt) {
            let (l, r) = (self.show(&lt), self.show(&rt));
            let message = format!("These can't be compared: one side is {} and the other is {}.", a(&l), a(&r));
            let help = match (l.is_number() && r.is_number(), l == Ty::Single || r == Ty::Single) {
                (true, true) => Some("Convert one side with `as Single`."),
                (true, false) => Some("Convert one side with `as Decimal`."),
                _ => None,
            };
            match help {
                Some(h) => self.error_help("E0202", message, right.span, h),
                None => self.error("E0202", message, right.span),
            }
            return Ty::Bool;
        }
        if !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            let t = self.subst.resolve(&lt);
            if !matches!(t, Ty::Int | Ty::Dec | Ty::Single | Ty::Text | Ty::Var(_) | Ty::Param(_) | Ty::Error) {
                let message = format!("Only numbers and text can be put in order, but this is {}.", a(&self.show(&t)));
                self.error("E0202", message, left.span);
            }
        }
        Ty::Bool
    }

    fn check_contains(&mut self, container: &Expr, element: &Expr) -> Ty {
        let (ct, et) = (self.check_expr(container), self.check_expr(element));
        let open = self.is_open(&ct);
        match self.subst.resolve(&ct) {
            Ty::List(t) | Ty::Set(t) | Ty::Map(t, _) => {
                self.expect(&t, &et, element);
            }
            Ty::Text => {
                self.unify_at(&Ty::Text, &et, element);
            }
            Ty::Var(_) if open => {
                let list = Ty::list(et);
                self.unify_at(&list, &ct, container);
            }
            Ty::Error => {}
            other => {
                let message = format!("Only lists, sets, maps and text can contain things, but this is {}.", a(&other));
                self.error("E0202", message, container.span);
            }
        }
        Ty::Bool
    }

    fn check_as(&mut self, value: &Expr, ty: &Type, e: &Expr) -> Ty {
        let from = self.check_expr(value);
        let target = self.lower_here(ty, e.span);
        let from = self.subst.resolve(&from);
        let allowed = match (&target, &from) {
            (_, Ty::Var(_) | Ty::Error) | (Ty::Error, _) | (Ty::Text, _) => true,
            (Ty::Int | Ty::Dec | Ty::Single, Ty::Int | Ty::Dec | Ty::Single | Ty::Text) => true,
            (Ty::Int | Ty::Dec | Ty::Single, _) => false,
            _ => {
                let message = "Only `as Integer`, `as Decimal`, `as Single` and `as Text` convert values.";
                self.error("E0202", message, e.span);
                return Ty::Error;
            }
        };
        if !allowed {
            let message = format!("{} can't be turned into {}.", capital(&a(&self.show(&from))), a(&target));
            self.error("E0202", message, e.span);
        }
        target
    }

    fn check_or_else(&mut self, value: &Expr, fallback: &Expr) -> Ty {
        let vt = self.check_expr(value);
        let ft = self.check_expr(fallback);
        match self.subst.resolve(&vt) {
            Ty::Opt(inner) => {
                self.expect(&inner, &ft, fallback);
                *inner
            }
            _ => {
                self.expect(&vt, &ft, fallback);
                vt
            }
        }
    }
}
