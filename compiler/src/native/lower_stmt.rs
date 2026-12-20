//! Lowering simple statements and places: `set`, `let`, `add`, `subtract`,
//! `multiply`, `divide`, `remove`, `fail`, `return`, `stop` and `skip`.

use super::lower::{unsupported, FnLower, L};
use super::mir::{CheckedOp, Inst, Local, MTy, Operand, Rt, Rvalue, Terminator, UpdateOp};
use crate::ast::{BinOp as AstOp, Expr, ExprKind, Ident, Place, Stmt, StmtKind};
use crate::token::Span;

/// A variable and the steps into it: pairs of (0, index value) or (1, field name id).
pub(crate) struct Path {
    pub root: Local,
    pub root_ty: MTy,
    pub steps: Vec<Operand>,
}

impl FnLower<'_, '_> {
    pub(crate) fn stmt_kind(&mut self, stmt: &Stmt) -> L<()> {
        let span = stmt.span;
        match &stmt.kind {
            StmtKind::Set { place, value, .. } => self.set(place, value, span),
            StmtKind::Let { name, value, .. } => {
                let (v, t) = self.value(value)?;
                let (local, lt) = self.new_var(name, t);
                self.store(local, lt, v, t);
                Ok(())
            }
            StmtKind::Add { value, target } => self.change(target, value, UpdateOp::Add, span),
            StmtKind::Subtract { value, target } => self.change(target, value, UpdateOp::Subtract, span),
            StmtKind::Multiply { target, by } => self.change(target, by, UpdateOp::Multiply, span),
            StmtKind::Divide { target, by } => self.change(target, by, UpdateOp::Divide, span),
            StmtKind::RemoveItem { index, from } => self.change(from, index, UpdateOp::RemoveItem, span),
            StmtKind::Remove { value, from } => self.change(from, value, UpdateOp::Remove, span),
            StmtKind::Say(e) => self.print(e, true),
            StmtKind::Write(e) => self.print(e, false),
            StmtKind::Fail(e) => {
                let v = self.expr_as(e, MTy::Val)?;
                self.rt_do(Rt::FailValue, vec![v], span);
                self.terminate(Terminator::Unwind);
                Ok(())
            }
            StmtKind::Return(value) => self.return_stmt(value.as_ref(), span),
            StmtKind::Stop | StmtKind::Skip => {
                let Some(&target) = self.loops.last() else { return unsupported("`stop` or `skip` outside a loop", span) };
                self.leave_tries(target.tries);
                let to = if matches!(stmt.kind, StmtKind::Stop) { target.exit } else { target.next };
                self.terminate(Terminator::Jump(to));
                Ok(())
            }
            StmtKind::Call(call) => self.call(call, None, span).map(|_| ()),
            _ => self.flow_stmt(stmt),
        }
    }

    fn set(&mut self, place: &Place, value: &Expr, span: Span) -> L<()> {
        let (v, t) = self.value(value)?;
        if let Place::Name(id) = place {
            let (local, lt) = match self.lookup(&id.name) {
                Some(found) => found,
                None => self.new_var(id, t),
            };
            self.store(local, lt, v, t);
            return Ok(());
        }
        let v = self.boxed(v, t);
        let path = self.place_path(place)?;
        self.update(UpdateOp::Set, &path, v, span)
    }

    /// `add`, `subtract`, `multiply`, `divide` and `remove`.
    fn change(&mut self, target: &Place, amount: &Expr, op: UpdateOp, span: Span) -> L<()> {
        let (v, t) = self.value(amount)?;
        if let Place::Name(id) = target {
            if let Some((local, lt @ (MTy::Int | MTy::Dec))) = self.lookup(&id.name) {
                return self.change_number(local, lt, v, t, op, span, id);
            }
        }
        let v = self.boxed(v, t);
        let path = self.place_path(target)?;
        self.update(op, &path, v, span)
    }

    #[allow(clippy::too_many_arguments)]
    fn change_number(&mut self, local: Local, lt: MTy, v: Operand, t: MTy, op: UpdateOp, span: Span, id: &Ident) -> L<()> {
        let ast_op = match op {
            UpdateOp::Add => AstOp::Add,
            UpdateOp::Subtract => AstOp::Sub,
            UpdateOp::Multiply => AstOp::Mul,
            UpdateOp::Divide if lt == MTy::Dec => AstOp::Div,
            UpdateOp::Divide => return unsupported("dividing an Integer variable", id.span),
            _ => return unsupported("removing from a number", id.span),
        };
        let v = self.coerce(v, t, lt);
        let rv = self.arith(ast_op, lt, Operand::Local(local), v, span);
        self.emit(Inst::Assign(local, rv));
        Ok(())
    }

    /// Changes the value at the end of a path through the runtime.
    pub(crate) fn update(&mut self, op: UpdateOp, path: &Path, v: Operand, span: Span) -> L<()> {
        if path.root_ty != MTy::Val {
            return unsupported("changing part of a number", span);
        }
        self.rt_array_do(Rt::Update(op), vec![Operand::Local(path.root), v], path.steps.clone(), span);
        Ok(())
    }

    fn return_stmt(&mut self, value: Option<&Expr>, span: Span) -> L<()> {
        let operand = match (value, self.func.ret) {
            (Some(e), Some(t)) => Some(self.expr_as(e, t)?),
            (Some(e), None) if self.kind.is_none() => return unsupported("a value given back by the main program", e.span),
            (Some(e), None) => {
                self.value(e)?;
                None
            }
            (None, _) => None,
        };
        let _ = span;
        self.leave_tries(0);
        self.terminate(Terminator::Return(operand));
        Ok(())
    }

    // ----- places -----

    pub(crate) fn place_path(&mut self, place: &Place) -> L<Path> {
        match place {
            Place::Name(id) => match self.lookup(&id.name) {
                Some((root, root_ty)) => Ok(Path { root, root_ty, steps: Vec::new() }),
                None => unsupported("an unknown variable", id.span),
            },
            Place::Item { index, of } => {
                let mut path = self.place_path(of)?;
                let i = self.expr_as(index, MTy::Val)?;
                path.steps.extend([Operand::Int(0), i]);
                Ok(path)
            }
            Place::Field { name, of } | Place::Possessive { of, name } => {
                let mut path = self.place_path(of)?;
                let id = self.lw.text(&name.name);
                path.steps.extend([Operand::Int(1), Operand::Int(i64::from(id))]);
                Ok(path)
            }
        }
    }

    /// The place an expression names, for `changing` inputs.
    pub(crate) fn expr_path(&mut self, e: &Expr) -> L<Option<Path>> {
        Ok(Some(match &e.kind {
            ExprKind::Name(n) => match self.lookup(n) {
                Some((root, root_ty)) => Path { root, root_ty, steps: Vec::new() },
                None => return Ok(None),
            },
            ExprKind::Item { index, of } => {
                let Some(mut path) = self.expr_path(of)? else { return Ok(None) };
                let i = self.expr_as(index, MTy::Val)?;
                path.steps.extend([Operand::Int(0), i]);
                path
            }
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => {
                let Some(mut path) = self.expr_path(of)? else { return Ok(None) };
                let id = self.lw.text(&name.name);
                path.steps.extend([Operand::Int(1), Operand::Int(i64::from(id))]);
                path
            }
            _ => return Ok(None),
        }))
    }

    /// Writes a value back to the place an expression names (after a `changing` input).
    pub(crate) fn write_back(&mut self, e: &Expr, v: Operand, t: MTy, span: Span) -> L<()> {
        let Some(path) = self.expr_path(e)? else { return unsupported("a `changing` input that is not a variable", e.span) };
        if path.steps.is_empty() {
            self.store(path.root, path.root_ty, v, t);
            return Ok(());
        }
        let v = self.boxed(v, t);
        self.update(UpdateOp::Set, &path, v, span)
    }

    /// `+ - * /` on numbers of type `t`: checked for Integers, plain for Decimals.
    pub(crate) fn arith(&mut self, op: AstOp, t: MTy, l: Operand, r: Operand, span: Span) -> Rvalue {
        use super::mir::BinOp;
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
}
