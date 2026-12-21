//! Lowering `on the graphics card` loops: ask the runtime to run the loop's
//! kernel on the GPU (`rt_gpu`), and run the loop as compiled code when it
//! didn't. The lists the kernel changes are passed as the variables' own boxes,
//! which the runtime changes in place, as a `changing` input of a phrase is.

use super::lower::{FnLower, L};
use super::mir::{Inst, MTy, Operand, Rt, Rvalue, Terminator};
use crate::ast::{Block as AstBlock, Expr, ExprKind, Stmt, StmtKind};
use crate::gpu::InputKind;

impl FnLower<'_, '_> {
    pub(crate) fn on_gpu(&mut self, stmt: &Stmt, block: &AstBlock) -> L<()> {
        let Some(inner) = block.first() else { return Ok(()) };
        let Some(kernel) = crate::gpu::kernel_for(&self.lw.gpu, stmt).cloned() else { return self.stmt(inner) };
        let mut items = Vec::with_capacity(kernel.inputs.len() + 3);
        let mut written = 0u32;
        let mut write_backs = Vec::new();
        for (i, input) in kernel.inputs.iter().enumerate() {
            let is_written = matches!(input.kind, InputKind::List { written: true, .. });
            if !is_written {
                let name = Expr { kind: ExprKind::Name(input.name.clone()), span: stmt.span };
                items.push(self.expr_as(&name, MTy::Val)?);
                continue;
            }
            written |= 1 << i;
            match self.lookup(&input.name) {
                Some((local, MTy::Val)) => items.push(Operand::Local(local)),
                _ => {
                    let name = Expr { kind: ExprKind::Name(input.name.clone()), span: stmt.span };
                    let v = self.expr_as(&name, MTy::Val)?;
                    let tmp = self.temp(MTy::Val);
                    self.emit(Inst::Assign(tmp, Rvalue::Use(v)));
                    items.push(Operand::Local(tmp));
                    write_backs.push((name, tmp));
                }
            }
        }
        if let StmtKind::ForRange { from, to, step, .. } = &inner.kind {
            items.push(self.expr_as(from, MTy::Val)?);
            items.push(self.expr_as(to, MTy::Val)?);
            let by = match step {
                Some(s) => self.expr_as(s, MTy::Val)?,
                None => self.coerce(Operand::Int(1), MTy::Int, MTy::Val),
            };
            items.push(by);
        }
        let id = u32::try_from(self.lw.module.kernels.len()).unwrap_or(u32::MAX);
        self.lw.module.kernels.push(kernel);
        let ran = self.rt_array_value(Rt::Gpu(id, written), Vec::new(), items, MTy::Val, stmt.span);
        for (e, tmp) in write_backs {
            self.write_back(&e, Operand::Local(tmp), MTy::Val, stmt.span)?;
        }
        let ran = self.coerce(ran, MTy::Val, MTy::Bool);
        let (on_cpu, after) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(ran, after, on_cpu));
        self.switch_to(on_cpu);
        self.stmt(inner)?;
        self.terminate(Terminator::Jump(after));
        self.switch_to(after);
        Ok(())
    }
}
