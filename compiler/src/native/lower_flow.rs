//! Lowering statements with blocks: `if`, the loops, `depending on`, `try`,
//! `do these at the same time` and `check`.

use super::lower::{unsupported, FnLower, LoopTargets, L};
use super::mir::{BinOp, BlockId, Cmp, Inst, Local, MTy, Operand, Rt, Rvalue, Terminator, UnOp};
use crate::ast::{Block as AstBlock, Branch, Case, CasePattern, Expr, ExprKind, Ident, Stmt, StmtKind};
use crate::token::Span;

impl FnLower<'_, '_> {
    pub(crate) fn flow_stmt(&mut self, stmt: &Stmt) -> L<()> {
        match &stmt.kind {
            StmtKind::If { branches, otherwise } => self.if_stmt(branches, otherwise.as_ref()),
            StmtKind::While { cond, body } => self.while_loop(cond, body),
            StmtKind::RepeatTimes { count, body } => self.repeat_times(count, body),
            StmtKind::RepeatForever { body } => {
                let (head, exit) = (self.new_block(), self.new_block());
                self.terminate(Terminator::Jump(head));
                self.switch_to(head);
                self.loop_body(body, exit, head)?;
                self.terminate(Terminator::Jump(head));
                self.switch_to(exit);
                Ok(())
            }
            StmtKind::ForRange { var, from, to, step, body } => self.for_range(var, from, to, step.as_ref(), body),
            StmtKind::ForEach { var, iter, position, body } => self.for_each(var, iter, position.as_ref(), body),
            StmtKind::ForEachPair { key, value, iter, body } => self.for_pairs(key, value, iter, body),
            StmtKind::Depending { subject, cases, otherwise } => self.depending(subject, cases, otherwise.as_ref()),
            StmtKind::Try { body, problem, handler } => self.try_stmt(body, problem.as_ref(), handler),
            StmtKind::Parallel(block) => self.parallel(block),
            StmtKind::OnGpu(block) => self.on_gpu(stmt, block),
            StmtKind::Check(e) => self.check(e),
            _ => unsupported("this statement", stmt.span),
        }
    }

    pub(crate) fn condition(&mut self, e: &Expr) -> L<Operand> {
        self.expr_as(e, MTy::Bool)
    }

    fn if_stmt(&mut self, branches: &[Branch], otherwise: Option<&AstBlock>) -> L<()> {
        let end = self.new_block();
        for branch in branches {
            let cond = self.condition(&branch.cond)?;
            let (then, next) = (self.new_block(), self.new_block());
            self.terminate(Terminator::Branch(cond, then, next));
            self.switch_to(then);
            self.scoped(&branch.body)?;
            self.terminate(Terminator::Jump(end));
            self.switch_to(next);
        }
        if let Some(block) = otherwise {
            self.scoped(block)?;
        }
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(())
    }

    /// A loop body in its own scope, with `stop` and `skip` targets.
    fn loop_body(&mut self, body: &AstBlock, exit: BlockId, next: BlockId) -> L<()> {
        self.loops.push(LoopTargets { exit, next, tries: self.tries });
        let result = self.scoped(body);
        self.loops.pop();
        result
    }

    fn while_loop(&mut self, cond: &Expr, body: &AstBlock) -> L<()> {
        let (head, inside, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.terminate(Terminator::Jump(head));
        self.switch_to(head);
        let c = self.condition(cond)?;
        self.terminate(Terminator::Branch(c, inside, exit));
        self.switch_to(inside);
        self.loop_body(body, exit, head)?;
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    /// A counter from 0 below `n`; `each` runs at the start of every iteration.
    pub(crate) fn counted(&mut self, n: Operand, body: &AstBlock, each: impl FnOnce(&mut Self, Local) -> L<()>) -> L<()> {
        let i = self.new_local(MTy::Int);
        self.emit(Inst::Assign(i, Rvalue::Use(Operand::Int(0))));
        let (head, inside, next, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.terminate(Terminator::Jump(head));
        self.switch_to(head);
        let more = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Lt, MTy::Int), Operand::Local(i), n));
        self.terminate(Terminator::Branch(more, inside, exit));
        self.switch_to(inside);
        self.push_scope();
        let result = each(self, i).and_then(|()| self.loop_body(body, exit, next));
        self.pop_scope();
        result?;
        self.terminate(Terminator::Jump(next));
        self.switch_to(next);
        // `i` is below `n`, so this can't overflow.
        self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), Operand::Int(1))));
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    fn repeat_times(&mut self, count: &Expr, body: &AstBlock) -> L<()> {
        let n = self.expr_as(count, MTy::Int)?;
        self.counted(n, body, |_, _| Ok(()))
    }

    /// `for each x in xs` goes through a copy of the items as they were at the start.
    fn for_each(&mut self, var: &Ident, iter: &Expr, position: Option<&Ident>, body: &AstBlock) -> L<()> {
        if self.alias_loop(var, iter, position, body)? {
            return Ok(());
        }
        let c = self.expr_as(iter, MTy::Val)?;
        let items = self.rt_value(Rt::Iter, vec![c], MTy::Val, iter.span);
        let n = self.rt_value(Rt::Len, vec![items], MTy::Int, iter.span);
        self.counted(n, body, |f, i| {
            let item = f.rt_value(Rt::ItemAt, vec![items, Operand::Local(i)], MTy::Val, iter.span);
            let (local, t) = f.new_var(var, MTy::Val);
            f.store(local, t, item, MTy::Val);
            if let Some(p) = position {
                let n = f.assign_temp(MTy::Int, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), Operand::Int(1)));
                let (local, t) = f.new_var(p, MTy::Int);
                f.store(local, t, n, MTy::Int);
            }
            Ok(())
        })
    }

    fn for_pairs(&mut self, key: &Ident, value: &Ident, iter: &Expr, body: &AstBlock) -> L<()> {
        let m = self.expr_as(iter, MTy::Val)?;
        // A copy, so changing the map in the loop doesn't change what the loop goes through.
        let map = self.assign_temp(MTy::Val, Rvalue::Use(m));
        let n = self.rt_value(Rt::Len, vec![map], MTy::Int, iter.span);
        self.counted(n, body, |f, i| {
            let k = f.rt_value(Rt::PairKey, vec![map, Operand::Local(i)], MTy::Val, iter.span);
            let (local, t) = f.new_var(key, MTy::Val);
            f.store(local, t, k, MTy::Val);
            let v = f.rt_value(Rt::PairValue, vec![map, Operand::Local(i)], MTy::Val, iter.span);
            let (local, t) = f.new_var(value, MTy::Val);
            f.store(local, t, v, MTy::Val);
            Ok(())
        })
    }

    fn for_range(&mut self, var: &Ident, from: &Expr, to: &Expr, step: Option<&Expr>, body: &AstBlock) -> L<()> {
        let (start, st) = self.value(from)?;
        let t = self.lw.info.var(var.span).map_or(st, super::lower::mty);
        if t == MTy::Val || t == MTy::Bool {
            return unsupported("a counting loop over values that are not numbers", from.span);
        }
        let start = self.coerce(start, st, t);
        let end = self.expr_as(to, t)?;
        let step = match step {
            Some(s) => self.expr_as(s, t)?,
            None => self.number_const(t, 1),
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
        let (v, vt) = self.new_var(var, t);
        self.store(v, vt, Operand::Local(i), t);
        let result = self.loop_body(body, exit, next);
        self.pop_scope();
        result?;
        self.terminate(Terminator::Jump(next));
        self.switch_to(next);
        if t == MTy::Int {
            // The interpreter stops when the next number would overflow; so does this.
            let over = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::AddOverflowsInt, Operand::Local(i), step));
            let bump = self.new_block();
            self.terminate(Terminator::Branch(over, exit, bump));
            self.switch_to(bump);
            self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), step)));
        } else if t == MTy::Single {
            self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddSingle, Operand::Local(i), step)));
        } else {
            self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddDec, Operand::Local(i), step)));
        }
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    fn zero_step_check(&mut self, step: Operand, t: MTy, span: Span) {
        let zero = self.number_const(t, 0);
        let is_zero = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Eq, t), step, zero));
        let (bad, ok) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(is_zero, bad, ok));
        self.switch_to(bad);
        self.rt_do(Rt::Fail(super::mir::FailKind::ZeroStep), Vec::new(), span);
        self.terminate(Terminator::Unwind);
        self.switch_to(ok);
    }

    /// Whether a counting loop goes on: `i <= end` counting up, `i >= end` counting down.
    fn range_test(&mut self, i: Local, end: Operand, step: Operand, t: MTy, inside: BlockId, exit: BlockId) {
        let i = Operand::Local(i);
        let up = match step {
            Operand::Int(s) => Some(s > 0),
            Operand::Dec(s) => Some(s > 0.0),
            _ => None,
        };
        let test = |f: &mut Self, c: Cmp| f.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(c, t), i, end));
        if let Some(up) = up {
            let c = test(self, if up { Cmp::Le } else { Cmp::Ge });
            self.terminate(Terminator::Branch(c, inside, exit));
            return;
        }
        let zero = self.number_const(t, 0);
        let positive = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Gt, t), step, zero));
        let (up_b, down_b) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(positive, up_b, down_b));
        self.switch_to(up_b);
        let c = test(self, Cmp::Le);
        self.terminate(Terminator::Branch(c, inside, exit));
        self.switch_to(down_b);
        let c = test(self, Cmp::Ge);
        self.terminate(Terminator::Branch(c, inside, exit));
    }

    // ----- `depending on` -----

    fn depending(&mut self, subject: &Expr, cases: &[Case], otherwise: Option<&AstBlock>) -> L<()> {
        let (s, t) = self.value(subject)?;
        let end = self.new_block();
        for case in cases {
            let body = self.new_block();
            self.push_scope();
            for pattern in &case.patterns {
                let hit = self.pattern_test(s, t, pattern)?;
                let (bind, next) = (self.new_block(), self.new_block());
                self.terminate(Terminator::Branch(hit, bind, next));
                self.switch_to(bind);
                if let CasePattern::Data { ty, bindings } = pattern {
                    self.bind_fields(s, &ty.name, bindings, subject.span);
                }
                self.terminate(Terminator::Jump(body));
                self.switch_to(next);
            }
            let after = self.new_block();
            self.terminate(Terminator::Jump(after));
            self.switch_to(body);
            let result = self.scoped(&case.body);
            self.pop_scope();
            result?;
            self.terminate(Terminator::Jump(end));
            self.switch_to(after);
        }
        match otherwise {
            Some(block) => self.scoped(block)?,
            None => {
                let v = self.boxed(s, t);
                self.rt_do(Rt::NoCaseMatches, vec![v], subject.span);
                self.terminate(Terminator::Unwind);
            }
        }
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(())
    }

    /// Binds the fields of a matched choice option to variables.
    fn bind_fields(&mut self, subject: Operand, option: &str, bindings: &[(Ident, Ident)], span: Span) {
        for (field, var) in bindings {
            let id = self.lw.text(&field.name);
            let fields = self.lw.options.get(option).and_then(|o| o.fields).unwrap_or(&[]);
            let position = fields.iter().position(|(f, _)| f.name == field.name).and_then(|p| u32::try_from(p).ok());
            let (local, lt) = self.case_var(var);
            let site = self.lw.site(span);
            let rt = match lt {
                MTy::Val | MTy::Single => Rt::Field(id, position),
                t => Rt::FieldAs(id, position, t),
            };
            if lt == MTy::Single {
                // A Single is read boxed, then unboxed.
                let boxed = self.temp(MTy::Val);
                self.emit(Inst::Assign(boxed, Rvalue::Runtime(rt, vec![subject], site)));
                let v = self.coerce(Operand::Local(boxed), MTy::Val, MTy::Single);
                self.emit(Inst::Assign(local, Rvalue::Use(v)));
                continue;
            }
            self.emit(Inst::Assign(local, Rvalue::Runtime(rt, vec![subject], site)));
        }
    }

    /// A variable a case pattern binds; several patterns of one case share it.
    fn case_var(&mut self, var: &Ident) -> (Local, MTy) {
        match self.lookup_here(&var.name) {
            Some(found) => found,
            None => self.new_var(var, MTy::Val),
        }
    }

    /// Whether the subject matches one pattern, as the interpreter's `match_case` decides.
    fn pattern_test(&mut self, s: Operand, t: MTy, pattern: &CasePattern) -> L<Operand> {
        Ok(match pattern {
            CasePattern::Number { text, decimal } => {
                let n = if *decimal { text.parse::<f64>().ok().map(Operand::Dec) } else { text.parse::<i64>().ok().map(Operand::Int) };
                let Some(n) = n else { return Ok(Operand::Bool(false)) };
                let nt = if *decimal { MTy::Dec } else { MTy::Int };
                self.equal(s, t, n, nt)
            }
            CasePattern::Bool(b) => self.equal(s, t, Operand::Bool(*b), MTy::Bool),
            CasePattern::Text(text) if t == MTy::Val => {
                let id = self.lw.text(text);
                let v = self.rt_value(Rt::Text(id), Vec::new(), MTy::Val, Span::default());
                self.rt_value(Rt::Equal, vec![s, v], MTy::Bool, Span::default())
            }
            CasePattern::Nothing if t == MTy::Val => self.rt_value(Rt::IsNothing, vec![s], MTy::Bool, Span::default()),
            CasePattern::Option(name) if t == MTy::Val => {
                let id = self.lw.text(&name.name);
                self.rt_value(Rt::RecordIs(id, true), vec![s], MTy::Bool, Span::default())
            }
            CasePattern::Data { ty, .. } if t == MTy::Val => {
                let id = self.lw.text(&ty.name);
                self.rt_value(Rt::RecordIs(id, false), vec![s], MTy::Bool, Span::default())
            }
            _ => Operand::Bool(false),
        })
    }

    /// Structural equality of two values (an Integer equals a Decimal of the same value).
    pub(crate) fn equal(&mut self, a: Operand, at: MTy, b: Operand, bt: MTy) -> Operand {
        self.compare(Cmp::Eq, a, at, b, bt, Span::default())
    }

    // ----- `try`, parallel blocks and `check` -----

    /// Starts a region whose failures go to `handler`.
    pub(crate) fn begin_try(&mut self, handler: BlockId) {
        self.lw.module.catches = true;
        self.rt_do(Rt::TryBegin, Vec::new(), Span::default());
        self.handlers.push(handler);
        self.tries += 1;
        self.continue_in_new_block();
    }

    /// Ends the region started by `begin_try` (when it finished without failing).
    pub(crate) fn end_try(&mut self) {
        self.rt_do(Rt::TryEnd, Vec::new(), Span::default());
        self.handlers.pop();
        self.tries -= 1;
    }

    fn try_stmt(&mut self, body: &AstBlock, problem: Option<&Ident>, handler: &AstBlock) -> L<()> {
        let catch = self.new_block();
        self.begin_try(catch);
        let result = self.scoped(body);
        self.end_try();
        result?;
        let after = self.new_block();
        self.terminate(Terminator::Jump(after));
        self.switch_to(catch);
        let message = self.rt_value(Rt::TakeFailure, Vec::new(), MTy::Val, Span::default());
        self.push_scope();
        if let Some(p) = problem {
            let (local, t) = self.new_var(p, MTy::Val);
            self.store(local, t, message, MTy::Val);
        }
        let result = self.block(handler);
        self.pop_scope();
        result?;
        self.terminate(Terminator::Jump(after));
        self.switch_to(after);
        Ok(())
    }

    /// Runs every statement; the first failure (in source order) is raised after all ran.
    fn parallel(&mut self, block: &AstBlock) -> L<()> {
        let first = self.new_local(MTy::Val);
        let first_site = self.new_local(MTy::Int);
        let failed = self.new_local(MTy::Bool);
        self.emit(Inst::Assign(failed, Rvalue::Use(Operand::Bool(false))));
        for stmt in block {
            let catch = self.new_block();
            self.begin_try(catch);
            let result = self.stmt(stmt);
            self.end_try();
            result?;
            let next = self.new_block();
            self.terminate(Terminator::Jump(next));
            self.switch_to(catch);
            let message = self.rt_value(Rt::TakeFailure, Vec::new(), MTy::Val, Span::default());
            let site = self.rt_value(Rt::TakeFailureSite, Vec::new(), MTy::Int, Span::default());
            let keep = self.new_block();
            let not_yet = self.assign_temp(MTy::Bool, Rvalue::Unary(UnOp::Not, Operand::Local(failed)));
            self.terminate(Terminator::Branch(not_yet, keep, next));
            self.switch_to(keep);
            self.emit(Inst::Assign(first, Rvalue::Use(message)));
            self.emit(Inst::Assign(first_site, Rvalue::Use(site)));
            self.emit(Inst::Assign(failed, Rvalue::Use(Operand::Bool(true))));
            self.terminate(Terminator::Jump(next));
            self.switch_to(next);
        }
        let (raise, done) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(Operand::Local(failed), raise, done));
        self.switch_to(raise);
        self.rt_do(Rt::Raise, vec![Operand::Local(first), Operand::Local(first_site)], Span::default());
        self.terminate(Terminator::Unwind);
        self.switch_to(done);
        Ok(())
    }

    /// `check that …`: fails with the source text, and both sides of a comparison.
    fn check(&mut self, e: &Expr) -> L<()> {
        let source = self.source(e.span);
        let id = self.lw.text(&source);
        let (cond, sides) = match &e.kind {
            ExprKind::Compare { op, left, right } => {
                let (l, lt) = self.value(left)?;
                let (r, rt) = self.value(right)?;
                let c = self.compare(super::lower_expr::cmp(*op), l, lt, r, rt, e.span);
                (c, Some((l, lt, r, rt)))
            }
            _ => (self.condition(e)?, None),
        };
        let (ok, bad) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(cond, ok, bad));
        self.switch_to(bad);
        match sides {
            Some((l, lt, r, rt)) => {
                let (l, r) = (self.boxed(l, lt), self.boxed(r, rt));
                self.rt_do(Rt::CheckFailedSides(id), vec![l, r], e.span);
            }
            None => self.rt_do(Rt::CheckFailed(id), Vec::new(), e.span),
        }
        self.terminate(Terminator::Unwind);
        self.switch_to(ok);
        Ok(())
    }
}
