//! Lowering expressions. Each expression is lowered to an operand in its natural
//! form, then converted to the form its checked type is stored in.

use super::lower::{mty, type_mty, unsupported, FnLower, L};
use super::mir::{BinOp, CheckedOp, Cmp, MTy, Operand, Rt, Rvalue, Terminator, UnOp};
use super::runtime_values::MAX_RAW_FIELDS;
use crate::ast::{BinOp as AstOp, CmpOp, EmptyKind, Expr, ExprKind, Ident, TextSeg, Type};
use crate::token::Span;

/// A whole-number literal as the interpreter reads it (`12`, `0xFF`, `0b101`).
pub(crate) fn parse_int(text: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = lower.strip_prefix("0b") {
        i64::from_str_radix(bin, 2).ok()
    } else {
        lower.parse().ok()
    }
}

pub(crate) fn cmp(op: CmpOp) -> Cmp {
    match op {
        CmpOp::Eq => Cmp::Eq,
        CmpOp::Ne => Cmp::Ne,
        CmpOp::Lt => Cmp::Lt,
        CmpOp::Gt => Cmp::Gt,
        CmpOp::Le => Cmp::Le,
        CmpOp::Ge => Cmp::Ge,
    }
}

impl FnLower<'_, '_> {
    /// How an expression's checked type is stored, if the checker recorded it.
    pub(crate) fn ety(&self, e: &Expr) -> Option<MTy> {
        self.lw.info.expr(e.span).map(mty)
    }

    /// An expression's value in the form its checked type is stored in.
    pub(crate) fn value(&mut self, e: &Expr) -> L<(Operand, MTy)> {
        let (v, t) = self.value_raw(e)?;
        Ok(match self.ety(e) {
            Some(want) if want != t => (self.coerce(v, t, want), want),
            _ => (v, t),
        })
    }

    /// An expression's value in a given form.
    pub(crate) fn expr_as(&mut self, e: &Expr, want: MTy) -> L<Operand> {
        let (v, t) = self.value(e)?;
        Ok(self.coerce(v, t, want))
    }

    fn value_raw(&mut self, e: &Expr) -> L<(Operand, MTy)> {
        let span = e.span;
        Ok(match &e.kind {
            ExprKind::Integer(text) => match parse_int(text) {
                Some(i) => (Operand::Int(i), MTy::Int),
                None => return unsupported("a whole number this big", span),
            },
            ExprKind::Decimal(text) => (Operand::Dec(text.parse().unwrap_or(f64::NAN)), MTy::Dec),
            ExprKind::Bool(b) => (Operand::Bool(*b), MTy::Bool),
            ExprKind::Nothing => (self.rt_value(Rt::NothingVal, Vec::new(), MTy::Val, span), MTy::Val),
            ExprKind::Text(segs) => (self.text(segs)?, MTy::Val),
            ExprKind::Name(n) => self.name(n, span)?,
            ExprKind::List(xs) => (self.collection(Rt::MakeList, xs, span)?, MTy::Val),
            ExprKind::Set(xs) => (self.collection(Rt::MakeSet, xs, span)?, MTy::Val),
            ExprKind::Map(entries) => {
                let mut items = Vec::new();
                for (k, v) in entries {
                    items.push(self.expr_as(k, MTy::Val)?);
                    items.push(self.expr_as(v, MTy::Val)?);
                }
                (self.rt_array_value(Rt::MakeMap, Vec::new(), items, MTy::Val, span), MTy::Val)
            }
            ExprKind::Empty(kind) => {
                let rt = match kind {
                    EmptyKind::List(_) => Rt::MakeList,
                    EmptyKind::Set(_) => Rt::MakeSet,
                    EmptyKind::Map(_) => Rt::MakeMap,
                };
                (self.rt_array_value(rt, Vec::new(), Vec::new(), MTy::Val, span), MTy::Val)
            }
            ExprKind::New { ty, fields } => (self.construct(ty, fields, span)?, MTy::Val),
            ExprKind::Item { .. } | ExprKind::Field { .. } | ExprKind::Possessive { .. }
                if self.steps_from_variable(e).is_some_and(|n| n >= 2) =>
            {
                let Some(path) = self.expr_path(e)? else { return unsupported("an unknown variable", span) };
                let t = match self.ety(e) {
                    Some(t @ (MTy::Int | MTy::Dec | MTy::Bool)) => t,
                    _ => MTy::Val,
                };
                (self.rt_array_value(Rt::PathAs(t), vec![Operand::Local(path.root)], path.steps, t, span), t)
            }
            ExprKind::Item { index, of } => {
                let c = self.expr_as(of, MTy::Val)?;
                let (i, it) = self.value(index)?;
                match (it, self.ety(e)) {
                    (MTy::Int, Some(t @ (MTy::Int | MTy::Dec | MTy::Bool))) => (self.rt_value(Rt::ItemIntAs(t), vec![c, i], t, span), t),
                    (MTy::Int, _) => (self.rt_value(Rt::ItemInt, vec![c, i], MTy::Val, span), MTy::Val),
                    _ => {
                        let i = self.boxed(i, it);
                        (self.rt_value(Rt::Item, vec![c, i], MTy::Val, span), MTy::Val)
                    }
                }
            }
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => {
                if let Some(read) = self.alias_read(e, span) {
                    return Ok(read);
                }
                let r = self.expr_as(of, MTy::Val)?;
                let id = self.lw.text(&name.name);
                let position = self.field_position(self.lw.info.expr(of.span), &name.name);
                match self.ety(e) {
                    Some(t @ (MTy::Int | MTy::Dec | MTy::Bool)) => (self.rt_value(Rt::FieldAs(id, position, t), vec![r], t, span), t),
                    _ => (self.rt_value(Rt::Field(id, position), vec![r], MTy::Val, span), MTy::Val),
                }
            }
            ExprKind::Call(call) => match self.call(call, None, span)? {
                Some(result) => result,
                None => return unsupported("a statement phrase used as a value", span),
            },
            ExprKind::Predicate { subject, call, negated } => {
                let Some((v, t)) = self.call(call, Some(subject), span)? else {
                    return unsupported("a statement phrase used as a condition", span);
                };
                let v = self.coerce(v, t, MTy::Bool);
                (self.negate_if(v, *negated), MTy::Bool)
            }
            _ => self.operator(e)?,
        })
    }

    fn operator(&mut self, e: &Expr) -> L<(Operand, MTy)> {
        let span = e.span;
        Ok(match &e.kind {
            ExprKind::Neg(x) => match self.value(x)? {
                (v, MTy::Int) => {
                    let site = self.lw.site(span);
                    (self.assign_temp(MTy::Int, Rvalue::Checked(CheckedOp::NegInt, v, Operand::Int(0), site)), MTy::Int)
                }
                (v, MTy::Single) => (self.assign_temp(MTy::Single, Rvalue::Unary(UnOp::NegSingle, v)), MTy::Single),
                (v, t) => {
                    let v = self.coerce(v, t, MTy::Dec);
                    (self.assign_temp(MTy::Dec, Rvalue::Unary(UnOp::NegDec, v)), MTy::Dec)
                }
            },
            ExprKind::Not(x) => {
                let v = self.condition(x)?;
                (self.assign_temp(MTy::Bool, Rvalue::Unary(UnOp::Not, v)), MTy::Bool)
            }
            ExprKind::Binary { op: op @ (AstOp::And | AstOp::Or), left, right } => (self.short_circuit(*op, left, right)?, MTy::Bool),
            ExprKind::Binary { op: AstOp::Concat, left, right } => {
                let l = self.expr_as(left, MTy::Val)?;
                let r = self.expr_as(right, MTy::Val)?;
                (self.rt_value(Rt::Concat, vec![l, r], MTy::Val, span), MTy::Val)
            }
            ExprKind::Binary { op, left, right } => self.arithmetic(*op, left, right, e)?,
            ExprKind::Compare { op, left, right } => {
                let (l, lt) = self.value(left)?;
                let (r, rt) = self.value(right)?;
                (self.compare(cmp(*op), l, lt, r, rt, span), MTy::Bool)
            }
            ExprKind::IsType { value, ty, negated } => {
                let v = self.expr_as(value, MTy::Val)?;
                let id = self.lw.type_id(ty);
                let r = self.rt_value(Rt::IsType(id), vec![v], MTy::Bool, span);
                (self.negate_if(r, *negated), MTy::Bool)
            }
            ExprKind::IsNothing { value, negated } => {
                let r = match self.value(value)? {
                    (v, MTy::Val) => self.rt_value(Rt::IsNothing, vec![v], MTy::Bool, span),
                    _ => Operand::Bool(false),
                };
                (self.negate_if(r, *negated), MTy::Bool)
            }
            ExprKind::Contains { container, element, negated } => {
                let c = self.expr_as(container, MTy::Val)?;
                let x = self.expr_as(element, MTy::Val)?;
                let r = self.rt_value(Rt::Contains, vec![c, x], MTy::Bool, span);
                (self.negate_if(r, *negated), MTy::Bool)
            }
            ExprKind::As { value, ty } => self.convert(value, ty, span)?,
            ExprKind::OrElse { value, fallback } => self.or_else(value, fallback, e)?,
            _ => return unsupported("this expression", span),
        })
    }

    fn negate_if(&mut self, v: Operand, negated: bool) -> Operand {
        if negated { self.assign_temp(MTy::Bool, Rvalue::Unary(UnOp::Not, v)) } else { v }
    }

    fn name(&mut self, n: &str, span: Span) -> L<(Operand, MTy)> {
        if let Some((local, t)) = self.lookup(n) {
            return Ok((Operand::Local(local), t));
        }
        match self.lw.shape(n) {
            Some(shape) if self.lw.options.get(n).is_some_and(|o| o.fields.is_none()) => {
                Ok((self.rt_array_value(Rt::MakeRecord(shape), Vec::new(), Vec::new(), MTy::Val, span), MTy::Val))
            }
            _ => unsupported(format!("the name `{n}`"), span),
        }
    }

    fn collection(&mut self, rt: Rt, xs: &[Expr], span: Span) -> L<Operand> {
        let mut items = Vec::with_capacity(xs.len());
        for x in xs {
            items.push(self.expr_as(x, MTy::Val)?);
        }
        Ok(self.rt_array_value(rt, Vec::new(), items, MTy::Val, span))
    }

    /// Interpolated text: each piece in its text form, joined.
    pub(crate) fn text(&mut self, segs: &[TextSeg]) -> L<Operand> {
        let span = Span::default();
        let mut acc: Option<Operand> = None;
        for seg in segs {
            let (piece, is_text) = match seg {
                TextSeg::Lit(s) => {
                    let id = self.lw.text(s);
                    (self.rt_value(Rt::Text(id), Vec::new(), MTy::Val, span), true)
                }
                TextSeg::Expr(e) => (self.expr_as(e, MTy::Val)?, false),
            };
            acc = Some(match acc {
                None if is_text => piece,
                None => self.rt_value(Rt::ToText, vec![piece], MTy::Val, span),
                Some(a) => self.rt_value(Rt::Concat, vec![a, piece], MTy::Val, span),
            });
        }
        Ok(match acc {
            Some(v) => v,
            None => {
                let id = self.lw.text("");
                self.rt_value(Rt::Text(id), Vec::new(), MTy::Val, span)
            }
        })
    }

    /// `new T with field value …` for a record or a choice option with fields.
    fn construct(&mut self, ty: &Ident, given: &[(Ident, Expr)], span: Span) -> L<Operand> {
        let name = ty.name.as_str();
        let defs: Vec<(String, Type, Option<Expr>)> = if let Some(record) = self.lw.records.get(name) {
            record.fields.iter().map(|f| (f.name.name.clone(), f.ty.clone(), f.default.clone())).collect()
        } else if let Some(fields) = self.lw.options.get(name).and_then(|o| o.fields) {
            fields.iter().map(|(n, t)| (n.name.clone(), t.clone(), None)).collect()
        } else {
            return unsupported(format!("the type `{name}`"), ty.span);
        };
        let mut items = Vec::with_capacity(defs.len());
        let mut kinds = 0u64;
        for (field, field_ty, default) in &defs {
            let expr = match given.iter().find(|(f, _)| f.name == *field) {
                Some((_, e)) => e,
                None => match default {
                    Some(e) => e,
                    None => return unsupported(format!("a new {name} without its `{field}`"), span),
                },
            };
            let (v, t) = self.value(expr)?;
            let stored = type_mty(field_ty);
            // A Decimal field holds a raw Decimal; a Single field holds a boxed Single.
            let (v, vt) = match (stored, t) {
                (MTy::Dec, _) => (self.coerce(v, t, MTy::Dec), MTy::Dec),
                (_, MTy::Single) => (self.boxed(v, t), MTy::Val),
                _ => (v, t),
            };
            let kind = match vt {
                MTy::Val | MTy::Single => 0,
                MTy::Int => 1,
                MTy::Dec => 2,
                MTy::Bool => 3,
            };
            kinds |= kind << (2 * items.len().min(63));
            items.push((v, vt));
        }
        let Some(shape) = self.lw.shape(name) else { return unsupported(format!("the type `{name}`"), ty.span) };
        if items.len() <= MAX_RAW_FIELDS {
            let words = items.into_iter().map(|(v, _)| v).collect();
            return Ok(self.rt_array_value(Rt::MakeRecordRaw(shape, kinds), Vec::new(), words, MTy::Val, span));
        }
        let boxed = items.into_iter().map(|(v, vt)| self.boxed(v, vt)).collect();
        Ok(self.rt_array_value(Rt::MakeRecord(shape), Vec::new(), boxed, MTy::Val, span))
    }

    /// How many item and field steps lead from a variable to this expression (0 when
    /// it does not start from a variable). Longer paths are read in one step, without
    /// copying what is on the way; a single step has its own cheaper call.
    fn steps_from_variable(&self, e: &Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Name(n) => self.lookup(n).filter(|(_, t)| *t == MTy::Val).map(|_| 0),
            ExprKind::Item { of, .. } | ExprKind::Field { of, .. } | ExprKind::Possessive { of, .. } => {
                self.steps_from_variable(of).map(|n| n + 1)
            }
            _ => None,
        }
    }

    fn short_circuit(&mut self, op: AstOp, left: &Expr, right: &Expr) -> L<Operand> {
        let result = self.temp(MTy::Bool);
        let l = self.condition(left)?;
        self.emit(super::mir::Inst::Assign(result, Rvalue::Use(l)));
        let (more, end) = (self.new_block(), self.new_block());
        let term = if op == AstOp::And { Terminator::Branch(l, more, end) } else { Terminator::Branch(l, end, more) };
        self.terminate(term);
        self.switch_to(more);
        let r = self.condition(right)?;
        self.emit(super::mir::Inst::Assign(result, Rvalue::Use(r)));
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(Operand::Local(result))
    }

    fn arithmetic(&mut self, op: AstOp, left: &Expr, right: &Expr, e: &Expr) -> L<(Operand, MTy)> {
        let (l, lt) = self.value(left)?;
        let (r, rt) = self.value(right)?;
        let t = match (op, self.ety(e)) {
            _ if lt == MTy::Single || rt == MTy::Single => MTy::Single,
            (AstOp::Div, Some(MTy::Single)) => MTy::Single,
            (AstOp::Div, _) => MTy::Dec,
            (_, Some(t @ (MTy::Int | MTy::Dec | MTy::Single))) => t,
            _ if lt == MTy::Dec || rt == MTy::Dec => MTy::Dec,
            _ => MTy::Int,
        };
        if [lt, rt].iter().any(|x| !matches!(x, MTy::Int | MTy::Dec | MTy::Single)) {
            return unsupported("arithmetic on values that are not numbers", e.span);
        }
        let (l, r) = (self.coerce(l, lt, t), self.coerce(r, rt, t));
        let rv = self.arith(op, t, l, r, e.span);
        Ok((self.assign_temp(t, rv), t))
    }

    /// Compares two values: on the machine for numbers and Booleans, else in the runtime.
    pub(crate) fn compare(&mut self, op: Cmp, l: Operand, lt: MTy, r: Operand, rt: MTy, span: Span) -> Operand {
        let numbers = |t: MTy| matches!(t, MTy::Int | MTy::Dec);
        if lt == rt && lt != MTy::Val {
            return self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(op, lt), l, r));
        }
        if numbers(lt) && numbers(rt) {
            let (l, r) = (self.coerce(l, lt, MTy::Dec), self.coerce(r, rt, MTy::Dec));
            return self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(op, MTy::Dec), l, r));
        }
        let (l, r) = (self.boxed(l, lt), self.boxed(r, rt));
        match op {
            Cmp::Eq => self.rt_value(Rt::Equal, vec![l, r], MTy::Bool, span),
            Cmp::Ne => {
                let eq = self.rt_value(Rt::Equal, vec![l, r], MTy::Bool, span);
                self.negate_if(eq, true)
            }
            _ => self.rt_value(Rt::Compare(op), vec![l, r], MTy::Bool, span),
        }
    }

    /// `value as T`.
    fn convert(&mut self, value: &Expr, ty: &Type, span: Span) -> L<(Operand, MTy)> {
        let (v, vt) = self.value(value)?;
        let to = match ty {
            Type::Named { name, args } if args.is_empty() && matches!(name.as_str(), "Integer" | "Decimal" | "Single") => {
                type_mty(ty)
            }
            _ => MTy::Val,
        };
        Ok(match (vt, to) {
            (from, to) if from == to => (v, to),
            (MTy::Int, MTy::Dec) => (self.coerce(v, MTy::Int, MTy::Dec), MTy::Dec),
            (MTy::Dec, MTy::Int) => (self.rt_value(Rt::Trunc, vec![v], MTy::Int, span), MTy::Int),
            (MTy::Int | MTy::Dec, MTy::Single) | (MTy::Single, MTy::Dec) => (self.coerce(v, vt, to), to),
            (MTy::Single, MTy::Int) => {
                let d = self.coerce(v, MTy::Single, MTy::Dec);
                (self.rt_value(Rt::Trunc, vec![d], MTy::Int, span), MTy::Int)
            }
            _ => {
                let v = self.boxed(v, vt);
                let id = self.lw.type_id(ty);
                (self.rt_value(Rt::Convert(id), vec![v], MTy::Val, span), MTy::Val)
            }
        })
    }

    /// `E or else D`: D when E fails or is nothing.
    fn or_else(&mut self, value: &Expr, fallback: &Expr, e: &Expr) -> L<(Operand, MTy)> {
        let want = self.ety(e).unwrap_or(MTy::Val);
        let result = self.temp(want);
        let catch = self.new_block();
        self.begin_try(catch);
        let tried = self.value(value);
        self.end_try();
        let (v, vt) = tried?;
        let (use_fallback, done) = (self.new_block(), self.new_block());
        if vt == MTy::Val {
            let is_nothing = self.rt_value(Rt::IsNothing, vec![v], MTy::Bool, Span::default());
            let keep = self.new_block();
            self.terminate(Terminator::Branch(is_nothing, use_fallback, keep));
            self.switch_to(keep);
        }
        self.store(result, want, v, vt);
        self.terminate(Terminator::Jump(done));
        self.switch_to(catch);
        self.rt_value(Rt::TakeFailure, Vec::new(), MTy::Val, Span::default());
        self.terminate(Terminator::Jump(use_fallback));
        self.switch_to(use_fallback);
        let (f, ft) = self.value(fallback)?;
        self.store(result, want, f, ft);
        self.terminate(Terminator::Jump(done));
        self.switch_to(done);
        Ok((Operand::Local(result), want))
    }
}
