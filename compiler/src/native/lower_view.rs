//! Views of lists of records (see `alias::view_for`). A loop that reads records of
//! a list through `let c be item j of bodies` gets, once before it starts, a list
//! of pointers to each record's fields. Then each `let` costs a range check and a
//! load instead of a runtime call that follows the path and checks the fields.
//!
//! The view is made where it is safe for the whole loop, so for nested loops it is
//! made once, before the outermost. It lives in a buffer on the stack, so making it
//! allocates nothing. Where the view has no pointer (the position is out of range
//! or past the buffer, or the record holds the wrong kinds) the `let` takes the
//! slow way, which reports the failure exactly as before.

use super::alias::{is_loop, item_lets, view_for, Known};
use super::lower::FnLower;
use super::mir::{BinOp, BlockId, Cmp, Inst, Local, MTy, Operand, Rt, Rvalue, Terminator};
use crate::ast::Stmt;

/// How many items a view holds; items past them take the slow way.
const VIEW_CAPACITY: u32 = 64;

/// A view open for the loop being lowered.
#[derive(Clone, Copy)]
pub(crate) struct View {
    /// The variable holding the list.
    root: Local,
    /// The buffer of pointers, and how many it holds.
    buffer: Operand,
    len: Operand,
    /// Whether the list's records were made unshared, so they may be changed.
    changed: bool,
}

impl FnLower<'_, '_> {
    /// Makes the views a loop can use; gives the variables they are for.
    pub(crate) fn open_views(&mut self, stmt: &Stmt) -> Vec<String> {
        if !is_loop(stmt) {
            return Vec::new();
        }
        let region = std::slice::from_ref(stmt);
        let mut opened = Vec::new();
        for (root, value) in item_lets(region) {
            if self.views.contains_key(&root) {
                continue;
            }
            let Some((root_local, MTy::Val)) = self.lookup(&root) else { continue };
            let Some(record) = self.lw.info.expr(value.span).cloned() else { continue };
            if !self.lw.is_record(value) {
                continue;
            }
            let Some(kinds) = self.field_kinds(&record) else { continue };
            let Some(changed) = view_for(&root, region, &*self.lw) else { continue };
            let view = self.make_view(root_local, kinds, changed, stmt.span);
            self.views.insert(root.clone(), view);
            opened.push(root);
        }
        opened
    }

    /// Makes a view of the list in `root`.
    pub(crate) fn make_view(&mut self, root: Local, kinds: u64, changed: bool, span: crate::token::Span) -> View {
        let buffer = self.assign_temp(MTy::Int, Rvalue::StackBuffer(VIEW_CAPACITY));
        let args = vec![Operand::Local(root), buffer, Operand::Int(i64::from(VIEW_CAPACITY))];
        let len = self.rt_value(Rt::RecordsView(kinds, changed), args, MTy::Int, span);
        View { root, buffer, len, changed }
    }

    pub(crate) fn close_views(&mut self, opened: &[String]) {
        for root in opened {
            self.views.remove(root);
        }
    }

    /// The view open for `root`, if it can stand in for following a path from it:
    /// made from the same variable, with its records unshared if they will change.
    pub(crate) fn view_of(&self, name: &str, root: Local, changed: bool) -> Option<View> {
        self.views.get(name).copied().filter(|v| v.root == root && (v.changed || !changed))
    }

    /// Sets `fields` to the pointer for item `at` (from 1) through the view, or by
    /// `slow` where the view has none.
    pub(crate) fn item_through_view(&mut self, view: View, at: Operand, fields: Local, slow: Inst) {
        let (load, slow_way, done) = (self.new_block(), self.new_block(), self.new_block());
        let above = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Ge, MTy::Int), at, Operand::Int(1)));
        self.terminate(Terminator::Branch(above, load, slow_way));
        self.switch_to(load);
        let index = self.assign_temp(MTy::Int, Rvalue::Binary(BinOp::AddWrapInt, at, Operand::Int(-1)));
        self.load_from_view(view, index, fields, slow_way, done);
        self.switch_to(slow_way);
        self.emit(slow);
        self.terminate(Terminator::Jump(done));
        self.switch_to(done);
    }

    /// Sets `fields` to the view's pointer at `index` (from 0, not negative), then
    /// goes to `done`; or goes to `slow_way` where the view has no pointer there.
    pub(crate) fn load_from_view(&mut self, view: View, index: Operand, fields: Local, slow_way: BlockId, done: BlockId) {
        let load = self.new_block();
        let held = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Lt, MTy::Int), index, view.len));
        self.terminate(Terminator::Branch(held, load, slow_way));
        self.switch_to(load);
        self.emit(Inst::Assign(fields, Rvalue::LoadWord(view.buffer, index)));
        let found = self.assign_temp(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Ne, MTy::Int), Operand::Local(fields), Operand::Int(0)));
        self.terminate(Terminator::Branch(found, done, slow_way));
    }
}
