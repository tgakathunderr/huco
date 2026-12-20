//! Lowering expressions, phrase calls, printing, counting loops and `depending on`.

use super::lower::{cmp, mty, unsupported, FnLower, L};
use super::mir::{BinOp, CheckedOp, Cmp, Inst, MTy, Operand, Rt, Rvalue, Terminator, UnOp};
use crate::ast::{BinOp as AstOp, Block as AstBlock, Call, Case, CasePattern, Expr, ExprKind, Ident, PatPart, TextSeg, Type};
use crate::token::Span;

/// A whole-number literal as written (`12`, `0xFF`, `1_000`).
fn parse_int(text: &str) -> Option<i64> {
    let clean = text.replace('_', "").to_ascii_lowercase();
    if let Some(hex) = clean.strip_prefix("0x") {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = clean.strip_prefix("0b") {
        i64::from_str_radix(bin, 2).ok()
    } else {
        clean.parse().ok()
    }
}

impl FnLower<'_, '_> {
    pub fn expr(&mut self, e: &Expr) -> L<Operand> {
        match &e.kind {
            ExprKind::Integer(text) => {
                let Some(i) = parse_int(text) else { return unsupported("a number this big", e.span) };
                Ok(if self.expr_ty(e)? == MTy::Dec { Operand::Dec(i as f64) } else { Operand::Int(i) })
            }
            ExprKind::Decimal(text) => match text.replace('_', "").parse() {
                Ok(d) => Ok(Operand::Dec(d)),
                Err(_) => unsupported("this decimal", e.span),
            },
            ExprKind::Bool(b) => Ok(Operand::Bool(*b)),
            ExprKind::Name(n) => match self.lookup(n) {
                Some((local, _)) => Ok(Operand::Local(local)),
                None => unsupported("choice options", e.span),
            },
            ExprKind::Neg(inner) => {
                let (v, t) = (self.expr(inner)?, self.expr_ty(inner)?);
                Ok(match t {
                    MTy::Int => self.checked(CheckedOp::NegInt, v, Operand::Int(0), MTy::Int, e.span),
                    _ => self.assign_new(MTy::Dec, Rvalue::Unary(UnOp::NegDec, v)),
                })
            }
            ExprKind::Not(inner) => {
                let v = self.expr(inner)?;
                Ok(self.assign_new(MTy::Bool, Rvalue::Unary(UnOp::Not, v)))
            }
            ExprKind::Binary { op: op @ (AstOp::And | AstOp::Or), left, right } => self.short_circuit(*op, left, right),
            ExprKind::Binary { op: AstOp::Concat, .. } => unsupported("text values", e.span),
            ExprKind::Binary { op, left, right } => {
                let (lt, rt) = (self.expr_ty(left)?, self.expr_ty(right)?);
                let (l, r) = (self.expr(left)?, self.expr(right)?);
                let (l, r, t) = if *op == AstOp::Div { (self.widen_to_decimal(l, lt), self.widen_to_decimal(r, rt), MTy::Dec) } else { (l, r, lt) };
                let rv = self.arith(*op, t, l, r, e.span);
                Ok(self.assign_new(t, rv))
            }
            ExprKind::Compare { op, left, right } => {
                let t = self.expr_ty(left)?;
                let (l, r) = (self.expr(left)?, self.expr(right)?);
                Ok(self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(cmp(*op), t), l, r)))
            }
            ExprKind::As { value, ty } => self.convert(value, ty, e.span),
            ExprKind::Call(call) => self.value_call(call, None, e.span),
            ExprKind::Predicate { subject, call, negated } => {
                let v = self.value_call(call, Some(subject), e.span)?;
                Ok(if *negated { self.assign_new(MTy::Bool, Rvalue::Unary(UnOp::Not, v)) } else { v })
            }
            ExprKind::Text(_) => unsupported("text values", e.span),
            ExprKind::OrElse { .. } => unsupported("`or else`", e.span),
            _ => {
                let t = self.lw.info.expr(e.span).cloned().unwrap_or(crate::check::types::Ty::Error);
                mty(&t, e.span).and_then(|_| unsupported("this expression", e.span))
            }
        }
    }

    /// `+ - * /` on numbers of type `t`: checked for Integers, plain for Decimals.
    pub fn arith(&mut self, op: AstOp, t: MTy, l: Operand, r: Operand, span: Span) -> Rvalue {
        let site = self.lw.site(span);
        match (op, t) {
            (AstOp::Add, MTy::Int) => Rvalue::Checked(CheckedOp::AddInt, l, r, site),
            (AstOp::Sub, MTy::Int) => Rvalue::Checked(CheckedOp::SubInt, l, r, site),
            (AstOp::Mul, MTy::Int) => Rvalue::Checked(CheckedOp::MulInt, l, r, site),
            (AstOp::Add, _) => Rvalue::Binary(BinOp::AddDec, l, r),
            (AstOp::Sub, _) => Rvalue::Binary(BinOp::SubDec, l, r),
            (AstOp::Mul, _) => Rvalue::Binary(BinOp::MulDec, l, r),
            _ => Rvalue::Checked(CheckedOp::DivDec, l, r, site),
        }
    }

    fn checked(&mut self, op: CheckedOp, l: Operand, r: Operand, t: MTy, span: Span) -> Operand {
        let site = self.lw.site(span);
        self.assign_new(t, Rvalue::Checked(op, l, r, site))
    }

    pub fn widen_to_decimal(&mut self, v: Operand, t: MTy) -> Operand {
        match (t, v) {
            (MTy::Int, Operand::Int(i)) => Operand::Dec(i as f64),
            (MTy::Int, v) => self.assign_new(MTy::Dec, Rvalue::Unary(UnOp::IntToDec, v)),
            (_, v) => v,
        }
    }

    fn short_circuit(&mut self, op: AstOp, left: &Expr, right: &Expr) -> L<Operand> {
        let result = self.new_local(MTy::Bool);
        let l = self.expr(left)?;
        self.emit(Inst::Assign(result, Rvalue::Use(l)));
        let (more, end) = (self.new_block(), self.new_block());
        let term = if op == AstOp::And { Terminator::Branch(l, more, end) } else { Terminator::Branch(l, end, more) };
        self.terminate(term);
        self.switch_to(more);
        let r = self.expr(right)?;
        self.emit(Inst::Assign(result, Rvalue::Use(r)));
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(Operand::Local(result))
    }

    fn convert(&mut self, value: &Expr, ty: &Type, span: Span) -> L<Operand> {
        let from = self.expr_ty(value)?;
        let v = self.expr(value)?;
        let to = match ty {
            Type::Named { name, .. } if name == "Integer" => MTy::Int,
            Type::Named { name, .. } if name == "Decimal" => MTy::Dec,
            _ => return unsupported("text values", span),
        };
        Ok(match (from, to) {
            (MTy::Int, MTy::Dec) => self.widen_to_decimal(v, from),
            (MTy::Dec, MTy::Int) => self.runtime_value(Rt::Trunc, vec![v], MTy::Int, span),
            _ => v,
        })
    }

    pub fn runtime_value(&mut self, rt: Rt, args: Vec<Operand>, t: MTy, span: Span) -> Operand {
        let site = self.lw.site(span);
        self.assign_new(t, Rvalue::Runtime(rt, args, site))
    }

    fn value_call(&mut self, call: &Call, subject: Option<&Expr>, span: Span) -> L<Operand> {
        match self.call(call, subject, span)? {
            Some(v) => Ok(v),
            None => unsupported("this phrase as a value", span),
        }
    }

    /// Calls a phrase. Gives back its value, or `None` for a statement phrase.
    pub fn call(&mut self, call: &Call, subject: Option<&Expr>, span: Span) -> L<Option<Operand>> {
        let id = self.lw.info.call(span).or_else(|| call.phrases.first().copied());
        let Some(id) = id else { return unsupported("this phrase", span) };
        let exprs: Vec<&Expr> = subject.into_iter().chain(call.args.iter()).collect();
        let mut args = Vec::new();
        let mut types = Vec::new();
        for e in &exprs {
            types.push(self.expr_ty(e)?);
            args.push(self.expr(e)?);
        }
        let tables = self.lw.tables;
        if id < tables.prelude_count {
            return self.builtin(&tables.phrases[id].call_text(), args, &types, span);
        }
        let sig = &tables.phrases[id];
        if sig.parts.iter().any(|p| matches!(p, PatPart::Slot { changing: true, .. })) {
            return unsupported("`changing` inputs", span);
        }
        let fid = self.lw.func_for(id, span)?;
        let ret = match sig.kind {
            crate::ast::PhraseKind::Statement => None,
            crate::ast::PhraseKind::Predicate => Some(MTy::Bool),
            crate::ast::PhraseKind::Value => Some(mty(self.lw.info.returns.get(&id).unwrap_or(&crate::check::types::Ty::Error), span)?),
        };
        self.runtime(Rt::EnterCall, Vec::new(), span);
        let result = match ret {
            Some(t) => Some(self.assign_new(t, Rvalue::Call(fid, args))),
            None => {
                self.emit(Inst::Do(Rvalue::Call(fid, args)));
                None
            }
        };
        self.runtime(Rt::LeaveCall, Vec::new(), span);
        Ok(result)
    }

    /// Prelude phrases (spec/05-vocabulary.md) on numbers.
    fn builtin(&mut self, name: &str, a: Vec<Operand>, types: &[MTy], span: Span) -> L<Option<Operand>> {
        let first = types.first().copied().unwrap_or(MTy::Int);
        let value = match name {
            "quotient of _ and _" => self.checked(CheckedOp::Quotient, a[0], a[1], MTy::Int, span),
            "remainder of _ and _" => self.checked(CheckedOp::Remainder, a[0], a[1], MTy::Int, span),
            "absolute value of _" if first == MTy::Int => self.checked(CheckedOp::AbsInt, a[0], Operand::Int(0), MTy::Int, span),
            "absolute value of _" => self.assign_new(MTy::Dec, Rvalue::Unary(UnOp::AbsDec, a[0])),
            "square root of _" => self.runtime_value(Rt::SqrtChecked, a, MTy::Dec, span),
            "power of _ and _" if first == MTy::Int => self.runtime_value(Rt::PowInt, a, MTy::Int, span),
            "power of _ and _" => self.runtime_value(Rt::PowDec, a, MTy::Dec, span),
            "round _" => self.runtime_value(Rt::Round, a, MTy::Int, span),
            "floor of _" => self.runtime_value(Rt::Floor, a, MTy::Int, span),
            "ceiling of _" => self.runtime_value(Rt::Ceiling, a, MTy::Int, span),
            "smaller of _ and _" | "larger of _ and _" if first != MTy::Bool => {
                let op = match (name.starts_with("smaller"), first) {
                    (true, MTy::Int) => BinOp::MinInt,
                    (true, _) => BinOp::MinDec,
                    (false, MTy::Int) => BinOp::MaxInt,
                    (false, _) => BinOp::MaxDec,
                };
                self.assign_new(first, Rvalue::Binary(op, a[0], a[1]))
            }
            "random number from _ to _" => self.runtime_value(Rt::RandomInt, a, MTy::Int, span),
            "random decimal" => self.runtime_value(Rt::RandomDec, a, MTy::Dec, span),
            "current time" => self.runtime_value(Rt::Time, a, MTy::Dec, span),
            "wait _ seconds" => {
                self.runtime(Rt::Wait, a, span);
                return Ok(None);
            }
            "end program with code _" => {
                self.runtime(Rt::Exit, a, span);
                self.terminate(Terminator::Unreachable);
                return Ok(None);
            }
            other => return unsupported(format!("the phrase `{other}`"), span),
        };
        Ok(Some(value))
    }

    // ----- printing -----

    /// `say` and `write`. Text pieces are written one by one, so no text value is built.
    pub fn print(&mut self, e: &Expr, newline: bool) -> L<()> {
        self.print_parts(e)?;
        if newline {
            self.runtime(Rt::Newline, Vec::new(), e.span);
        }
        Ok(())
    }

    pub fn print_parts(&mut self, e: &Expr) -> L<()> {
        match &e.kind {
            ExprKind::Text(segs) => {
                for seg in segs {
                    match seg {
                        TextSeg::Lit(s) => {
                            let id = self.lw.text(s);
                            self.runtime(Rt::WriteText(id), Vec::new(), e.span);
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
                let t = self.expr_ty(e)?;
                let v = self.expr(e)?;
                self.write_value(v, t, e.span);
                Ok(())
            }
        }
    }

    pub fn write_value(&mut self, v: Operand, t: MTy, span: Span) {
        let rt = match t {
            MTy::Int => Rt::WriteInt,
            MTy::Dec => Rt::WriteDec,
            MTy::Bool => Rt::WriteBool,
        };
        self.runtime(rt, vec![v], span);
    }

    // ----- counting loops and `depending on` -----

    pub fn for_range(&mut self, var: &Ident, from: &Expr, to: &Expr, step: Option<&Expr>, body: &AstBlock) -> L<()> {
        let t = self.expr_ty(from)?;
        let start = self.expr(from)?;
        let end = self.expr(to)?;
        let step = match step {
            Some(s) => self.expr(s)?,
            None if t == MTy::Int => Operand::Int(1),
            None => Operand::Dec(1.0),
        };
        let span = from.span.to(to.span);
        if matches!(step, Operand::Local(_)) || step == Operand::Int(0) || step == Operand::Dec(0.0) {
            self.zero_step_check(step, t, span);
        }
        let i = self.new_local(t);
        self.emit(Inst::Assign(i, Rvalue::Use(start)));
        let (head, inside, next, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.terminate(Terminator::Jump(head));
        self.switch_to(head);
        self.range_test(i, end, step, t, inside, exit);
        self.switch_to(inside);
        // The loop variable is a copy, so the body can't disturb the counter.
        self.push_scope();
        let v = self.ident_local(var, t);
        self.emit(Inst::Assign(v, Rvalue::Use(Operand::Local(i))));
        let result = self.loop_body(body, exit, next);
        self.pop_scope();
        result?;
        self.terminate(Terminator::Jump(next));
        self.switch_to(next);
        if t == MTy::Int {
            // The interpreter stops when the next number would overflow; so does this.
            let over = self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::AddOverflowsInt, Operand::Local(i), step));
            let bump = self.new_block();
            self.terminate(Terminator::Branch(over, exit, bump));
            self.switch_to(bump);
            self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), step)));
        } else {
            self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddDec, Operand::Local(i), step)));
        }
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    /// Whether the loop goes on: `i <= end` counting up, `i >= end` counting down.
    fn range_test(&mut self, i: super::mir::Local, end: Operand, step: Operand, t: MTy, inside: super::mir::BlockId, exit: super::mir::BlockId) {
        let i = Operand::Local(i);
        let up = match step {
            Operand::Int(s) => Some(s > 0),
            Operand::Dec(s) => Some(s > 0.0),
            _ => None,
        };
        let test = |f: &mut Self, c: Cmp| f.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(c, t), i, end));
        match up {
            Some(true) => {
                let c = test(self, Cmp::Le);
                self.terminate(Terminator::Branch(c, inside, exit));
            }
            Some(false) => {
                let c = test(self, Cmp::Ge);
                self.terminate(Terminator::Branch(c, inside, exit));
            }
            None => {
                let zero = if t == MTy::Int { Operand::Int(0) } else { Operand::Dec(0.0) };
                let positive = self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Gt, t), step, zero));
                let (up_b, down_b) = (self.new_block(), self.new_block());
                self.terminate(Terminator::Branch(positive, up_b, down_b));
                self.switch_to(up_b);
                let c = test(self, Cmp::Le);
                self.terminate(Terminator::Branch(c, inside, exit));
                self.switch_to(down_b);
                let c = test(self, Cmp::Ge);
                self.terminate(Terminator::Branch(c, inside, exit));
            }
        }
    }

    pub fn depending(&mut self, subject: &Expr, cases: &[Case], otherwise: Option<&AstBlock>) -> L<()> {
        let t = self.expr_ty(subject)?;
        let s = self.expr(subject)?;
        let end = self.new_block();
        for case in cases {
            let body = self.new_block();
            for pattern in &case.patterns {
                let value = match pattern {
                    CasePattern::Number { text, decimal } => match (t, *decimal) {
                        (MTy::Int, false) => parse_int(text).map(Operand::Int),
                        (MTy::Dec, _) => text.replace('_', "").parse().ok().or_else(|| parse_int(text).map(|i| i as f64)).map(Operand::Dec),
                        _ => None,
                    },
                    CasePattern::Bool(b) => Some(Operand::Bool(*b)),
                    _ => None,
                };
                let Some(value) = value else { return unsupported("this kind of case", subject.span) };
                let hit = self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Eq, t), s, value));
                let next = self.new_block();
                self.terminate(Terminator::Branch(hit, body, next));
                self.switch_to(next);
            }
            let after = self.new_block();
            self.terminate(Terminator::Jump(after));
            self.switch_to(body);
            self.scoped(&case.body)?;
            self.terminate(Terminator::Jump(end));
            self.switch_to(after);
        }
        if let Some(block) = otherwise {
            self.scoped(block)?;
        }
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(())
    }
}
