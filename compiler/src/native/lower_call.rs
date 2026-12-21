//! Lowering phrase calls (user phrases and the prelude) and `say`/`write`.

use super::lower::{mty, type_mty, unsupported, FnLower, L};
use super::mir::{Arg, BinOp, CheckedOp, Inst, MTy, Operand, Rt, Rvalue, UnOp};
use crate::ast::{BinOp as AstOp, Call, Expr, ExprKind, Ident, PatPart, PhraseKind, TextSeg, Type};
use crate::token::Span;

/// A phrase input: its name, written type and whether it is `changing`.
type Slot<'s> = (&'s Ident, &'s Type, bool);

impl FnLower<'_, '_> {
    /// Calls a phrase. Gives back its value and how it is stored, or `None` for a
    /// statement phrase.
    pub(crate) fn call(&mut self, call: &Call, subject: Option<&Expr>, span: Span) -> L<Option<(Operand, MTy)>> {
        let tables = self.lw.tables;
        let Some(id) = self.lw.info.call(span).or_else(|| call.phrases.first().copied()) else {
            return unsupported("this phrase", span);
        };
        let sig = &tables.phrases[id];
        let slots: Vec<Slot> = sig
            .parts
            .iter()
            .filter_map(|p| match p {
                PatPart::Slot { name, ty, changing } => Some((name, ty, *changing)),
                PatPart::Word(_) => None,
            })
            .collect();
        let exprs: Vec<&Expr> = subject.into_iter().chain(call.args.iter()).collect();
        if exprs.len() != slots.len() {
            return unsupported("this phrase call", span);
        }
        if id < tables.prelude_count {
            let returns = sig.kind != PhraseKind::Statement;
            return self.builtin(&sig.call_text(), &slots, &exprs, returns, span);
        }
        self.user_call(id, &slots, &exprs, span)
    }

    fn user_call(&mut self, id: usize, slots: &[Slot], exprs: &[&Expr], span: Span) -> L<Option<(Operand, MTy)>> {
        let fid = self.lw.func_for(id, span)?;
        let mut args = Vec::with_capacity(exprs.len());
        let mut write_backs = Vec::new();
        for (&(name, ty, changing), &e) in slots.iter().zip(exprs) {
            let pt = self.lw.info.var(name.span).map_or_else(|| type_mty(ty), mty);
            if !changing {
                args.push(Arg::Value(self.expr_as(e, pt)?));
                continue;
            }
            if let ExprKind::Name(n) = &e.kind {
                if let Some((local, t)) = self.lookup(n).filter(|&(_, t)| t == pt) {
                    let _ = t;
                    args.push(Arg::ByRef(local));
                    continue;
                }
            }
            let (v, t) = self.value(e)?;
            let tmp = self.temp(pt);
            self.store(tmp, pt, v, t);
            args.push(Arg::ByRef(tmp));
            write_backs.push((e, tmp, pt));
        }
        let ret = match self.lw.tables.phrases[id].kind {
            PhraseKind::Statement => None,
            PhraseKind::Predicate => Some(MTy::Bool),
            PhraseKind::Value => Some(self.lw.info.returns.get(&id).map_or(MTy::Val, mty)),
        };
        self.rt_do(Rt::EnterCall, Vec::new(), span);
        let result = match ret {
            Some(t) => Some((self.assign_temp(t, Rvalue::Call(fid, args)), t)),
            None => {
                self.emit(Inst::Do(Rvalue::Call(fid, args)));
                None
            }
        };
        self.rt_do(Rt::LeaveCall, Vec::new(), span);
        // A `changing` input passes its new value back, even when the phrase failed.
        for (e, tmp, t) in write_backs {
            self.write_back(e, Operand::Local(tmp), t, span)?;
        }
        self.emit(Inst::UnwindIfFailing);
        Ok(result)
    }

    /// Prelude phrases: number phrases on machine values directly, the rest in the runtime.
    fn builtin(&mut self, name: &str, slots: &[Slot], exprs: &[&Expr], returns: bool, span: Span) -> L<Option<(Operand, MTy)>> {
        let changing = slots.iter().any(|s| s.2);
        if !changing && is_number_phrase(name) {
            let mut values = Vec::with_capacity(exprs.len());
            for &e in exprs {
                values.push(self.value(e)?);
            }
            if values.iter().all(|(_, t)| matches!(t, MTy::Int | MTy::Dec | MTy::Single)) {
                if let Some(result) = self.number_phrase(name, &values, span) {
                    return Ok(Some(result));
                }
            }
            let items: Vec<Operand> = values.into_iter().map(|(v, t)| self.boxed(v, t)).collect();
            return Ok(self.runtime_builtin(name, items, 0, returns, span));
        }
        let mut items = Vec::with_capacity(exprs.len());
        let mut mask = 0u32;
        let mut write_backs = Vec::new();
        for (i, (&(_, _, is_changing), &e)) in slots.iter().zip(exprs).enumerate() {
            if !is_changing {
                items.push(self.expr_as(e, MTy::Val)?);
                continue;
            }
            mask |= 1 << i;
            if let ExprKind::Name(n) = &e.kind {
                if let Some((local, MTy::Val)) = self.lookup(n) {
                    items.push(Operand::Local(local));
                    continue;
                }
            }
            let v = self.expr_as(e, MTy::Val)?;
            let tmp = self.temp(MTy::Val);
            self.emit(Inst::Assign(tmp, Rvalue::Use(v)));
            items.push(Operand::Local(tmp));
            write_backs.push((e, tmp));
        }
        let result = self.runtime_builtin(name, items, mask, returns, span);
        for (e, tmp) in write_backs {
            self.write_back(e, Operand::Local(tmp), MTy::Val, span)?;
        }
        Ok(result)
    }

    fn runtime_builtin(&mut self, name: &str, items: Vec<Operand>, mask: u32, returns: bool, span: Span) -> Option<(Operand, MTy)> {
        let id = self.lw.text(name);
        let v = self.rt_array_value(Rt::Builtin(id, mask), Vec::new(), items, MTy::Val, span);
        returns.then_some((v, MTy::Val))
    }

    /// Number phrases on Singles: worked out on Decimals and rounded, which gives
    /// the exact Single result, as in the interpreter.
    fn single_phrase(&mut self, name: &str, a: &[(Operand, MTy)], span: Span) -> Option<(Operand, MTy)> {
        if a.iter().any(|(_, t)| *t != MTy::Single) {
            return None;
        }
        let x = a[0].0;
        Some(match name {
            "absolute value of _" => (self.assign_temp(MTy::Single, Rvalue::Unary(UnOp::AbsSingle, x)), MTy::Single),
            "smaller of _ and _" | "larger of _ and _" => {
                let op = if name.starts_with("smaller") { BinOp::MinSingle } else { BinOp::MaxSingle };
                (self.assign_temp(MTy::Single, Rvalue::Binary(op, x, a[1].0)), MTy::Single)
            }
            "square root of _" | "power of _ and _" => {
                let wide: Vec<(Operand, MTy)> = a.iter().map(|&(v, t)| (self.coerce(v, t, MTy::Dec), MTy::Dec)).collect();
                let (d, _) = self.number_phrase(name, &wide, span)?;
                (self.coerce(d, MTy::Dec, MTy::Single), MTy::Single)
            }
            _ => return None,
        })
    }

    /// Number phrases on machine values, with the interpreter's rules.
    fn number_phrase(&mut self, name: &str, a: &[(Operand, MTy)], span: Span) -> Option<(Operand, MTy)> {
        if a.iter().any(|(_, t)| *t == MTy::Single) {
            return self.single_phrase(name, a, span).or_else(|| {
                let wide: Vec<(Operand, MTy)> = a.iter().map(|&(v, t)| (self.coerce(v, t, MTy::Dec), MTy::Dec)).collect();
                // Only round, floor and ceiling remain: they give Integers either way.
                matches!(name, "round _" | "floor of _" | "ceiling of _").then(|| self.number_phrase(name, &wide, span)).flatten()
            });
        }
        let types: Vec<MTy> = a.iter().map(|(_, t)| *t).collect();
        let all_int = types.iter().all(|t| *t == MTy::Int);
        let dec = |f: &mut Self, i: usize| f.coerce(a[i].0, a[i].1, MTy::Dec);
        let site = self.lw.site(span);
        Some(match name {
            "quotient of _ and _" | "remainder of _ and _" if all_int => {
                let op = if name.starts_with("quotient") { CheckedOp::Quotient } else { CheckedOp::Remainder };
                (self.assign_temp(MTy::Int, Rvalue::Checked(op, a[0].0, a[1].0, site)), MTy::Int)
            }
            "absolute value of _" if all_int => {
                (self.assign_temp(MTy::Int, Rvalue::Checked(CheckedOp::AbsInt, a[0].0, Operand::Int(0), site)), MTy::Int)
            }
            "absolute value of _" => {
                let x = dec(self, 0);
                (self.assign_temp(MTy::Dec, Rvalue::Unary(UnOp::AbsDec, x)), MTy::Dec)
            }
            "square root of _" => {
                let x = dec(self, 0);
                (self.rt_value(Rt::SqrtChecked, vec![x], MTy::Dec, span), MTy::Dec)
            }
            "power of _ and _" if all_int => (self.rt_value(Rt::PowInt, vec![a[0].0, a[1].0], MTy::Int, span), MTy::Int),
            "power of _ and _" => {
                let (x, y) = (dec(self, 0), dec(self, 1));
                (self.rt_value(Rt::PowDec, vec![x, y], MTy::Dec, span), MTy::Dec)
            }
            "round _" | "floor of _" | "ceiling of _" => {
                let rt = match name {
                    "round _" => Rt::Round,
                    "floor of _" => Rt::Floor,
                    _ => Rt::Ceiling,
                };
                let x = dec(self, 0);
                (self.rt_value(rt, vec![x], MTy::Int, span), MTy::Int)
            }
            "smaller of _ and _" | "larger of _ and _" if types[0] == types[1] => {
                let smaller = name.starts_with("smaller");
                let op = match (smaller, types[0]) {
                    (true, MTy::Int) => BinOp::MinInt,
                    (true, _) => BinOp::MinDec,
                    (false, MTy::Int) => BinOp::MaxInt,
                    (false, _) => BinOp::MaxDec,
                };
                (self.assign_temp(types[0], Rvalue::Binary(op, a[0].0, a[1].0)), types[0])
            }
            "random number from _ to _" if all_int => {
                (self.rt_value(Rt::RandomInt, vec![a[0].0, a[1].0], MTy::Int, span), MTy::Int)
            }
            "random decimal" => (self.rt_value(Rt::RandomDec, Vec::new(), MTy::Dec, span), MTy::Dec),
            _ => return None,
        })
    }

    // ----- printing -----

    /// `say` and `write`. Text that can't fail is written piece by piece; anything
    /// else is built first, so a failure part-way prints nothing, as in the interpreter.
    pub(crate) fn print(&mut self, e: &Expr, newline: bool) -> L<()> {
        if cannot_fail(e) {
            self.print_parts(e)?;
        } else {
            let (v, t) = self.value(e)?;
            self.write_value(v, t, e.span);
        }
        if newline {
            self.rt_do(Rt::Newline, Vec::new(), e.span);
        }
        Ok(())
    }

    fn print_parts(&mut self, e: &Expr) -> L<()> {
        match &e.kind {
            ExprKind::Text(segs) => {
                for seg in segs {
                    match seg {
                        TextSeg::Lit(s) => {
                            let id = self.lw.text(s);
                            self.rt_do(Rt::WriteText(id), Vec::new(), e.span);
                        }
                        TextSeg::Expr(inner) => self.print_parts(inner)?,
                    }
                }
                Ok(())
            }
            ExprKind::Binary { op: AstOp::Concat, left, right } => {
                self.print_parts(left)?;
                self.print_parts(right)
            }
            _ => {
                let (v, t) = self.value(e)?;
                self.write_value(v, t, e.span);
                Ok(())
            }
        }
    }

    fn write_value(&mut self, v: Operand, t: MTy, span: Span) {
        let rt = match t {
            MTy::Int => Rt::WriteInt,
            MTy::Dec => Rt::WriteDec,
            MTy::Bool => Rt::WriteBool,
            MTy::Val => Rt::WriteVal,
            MTy::Single => {
                let boxed = self.boxed(v, t);
                return self.rt_do(Rt::WriteVal, vec![boxed], span);
            }
        };
        self.rt_do(rt, vec![v], span);
    }
}

fn is_number_phrase(name: &str) -> bool {
    matches!(
        name,
        "quotient of _ and _"
            | "remainder of _ and _"
            | "absolute value of _"
            | "square root of _"
            | "power of _ and _"
            | "round _"
            | "floor of _"
            | "ceiling of _"
            | "smaller of _ and _"
            | "larger of _ and _"
            | "random number from _ to _"
            | "random decimal"
    )
}

/// Whether working out an expression can't fail (so it may be printed piece by piece).
fn cannot_fail(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Integer(_) | ExprKind::Decimal(_) | ExprKind::Bool(_) | ExprKind::Nothing | ExprKind::Name(_) => true,
        ExprKind::Text(segs) => segs.iter().all(|s| match s {
            TextSeg::Lit(_) => true,
            TextSeg::Expr(x) => cannot_fail(x),
        }),
        ExprKind::Binary { op: AstOp::Concat, left, right } => cannot_fail(left) && cannot_fail(right),
        _ => false,
    }
}
