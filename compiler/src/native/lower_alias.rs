//! Lowering `let` names that point into a variable (see `alias`): the `let` gets a
//! pointer to the record's fields; `x of c` becomes a load, and a change to a field
//! of the same place (`add 1.0 to vx of item i of bodies`) a load and a store.

use super::alias::{alias_for, alias_for_loop, place_key, Key, Known};
use super::lower::{mty, FnLower, Lowerer, L};
use super::mir::{BinOp, Inst, Local, MTy, Operand, Rt, Rvalue, Terminator, UpdateOp};
use crate::ast::{BinOp as AstOp, Expr, ExprKind, Ident, PatPart, Place, Stmt};
use crate::check::types::Ty;
use crate::token::Span;

/// The most fields a record can have for a `let` to point into it (2 bits each).
const MAX_FIELDS: usize = 32;

/// A path step to an item at a whole-number position (see `runtime_paths::step`).
const ITEM_AT_INT: i64 = 2;

/// A `let` name that points to a record's fields.
#[derive(Clone)]
pub(crate) struct RecordAlias {
    /// Holds the pointer to the fields.
    fields: Local,
    /// The record's type.
    record: Ty,
    /// The place it points to, as written.
    key: Key,
}

impl Known for Lowerer<'_> {
    fn is_int(&self, e: &Expr) -> bool {
        matches!(self.info.expr(e.span), Some(Ty::Int))
    }

    fn is_record(&self, e: &Expr) -> bool {
        matches!(self.info.expr(e.span), Some(Ty::Named(n, args)) if args.is_empty() && self.records.contains_key(n.as_str()))
    }

    fn reads_only(&self, e: &Expr) -> bool {
        let (ExprKind::Call(call) | ExprKind::Predicate { call, .. }) = &e.kind else { return false };
        let Some(id) = self.info.call(e.span).or_else(|| call.phrases.first().copied()) else { return false };
        if id >= self.tables.prelude_count {
            return false;
        }
        let changing = self.tables.phrases[id].parts.iter().any(|p| matches!(p, PatPart::Slot { changing: true, .. }));
        !changing && matches!(self.info.expr(e.span), Some(Ty::Int | Ty::Dec | Ty::Bool))
    }
}

/// How native code can reach a field directly: its position and machine type.
struct Slot {
    position: u32,
    ty: MTy,
}

impl FnLower<'_, '_> {
    /// `let name be <path>` as a pointer into the variable, when `alias_for` finds
    /// that safe. The path is still followed here, so a missing item fails at this
    /// line as a copy would.
    pub(crate) fn alias_let(&mut self, name: &Ident, value: &Expr, rest: &[Stmt], span: Span) -> L<bool> {
        let Some(found) = alias_for(&name.name, value, rest, &*self.lw) else { return Ok(false) };
        let root_ok = self.lookup(&found.root).is_some_and(|(_, t)| t == MTy::Val);
        if !root_ok || self.lookup(&name.name).is_some() || self.alias(&name.name).is_some() {
            return Ok(false);
        }
        let Some(record) = self.lw.info.expr(value.span).cloned() else { return Ok(false) };
        let Some(kinds) = self.field_kinds(&record) else { return Ok(false) };
        let Some(path) = self.expr_path(value)? else { return Ok(false) };
        let fields = self.new_local(MTy::Int);
        let site = self.lw.site(span);
        let rt = Rt::PathRecord(kinds, found.changed);
        // `item j of a list`, with a view of the list open: through the view.
        let through = match path.steps.as_slice() {
            [Operand::Int(ITEM_AT_INT), at] => self.view_of(&found.root, path.root, found.changed).map(|view| (view, *at)),
            _ => None,
        };
        let slow = Inst::Assign(fields, Rvalue::RuntimeArray(rt, vec![Operand::Local(path.root)], path.steps, site));
        match through {
            Some((view, at)) => self.item_through_view(view, at, fields, slow),
            None => self.emit(slow),
        }
        self.define_alias(&name.name, RecordAlias { fields, record, key: found.key });
        Ok(true)
    }

    /// `for each var in xs` over a list of records held in a variable, pointing into
    /// the list at each step instead of copying the item, when `alias_for_loop`
    /// finds that safe. Nothing in the body can change the list's length, so going
    /// through the live list sees the same items as going through a copy.
    #[allow(clippy::ptr_arg)] // `counted` takes the block as the parser keeps it
    pub(crate) fn alias_loop(&mut self, var: &Ident, iter: &Expr, position: Option<&Ident>, body: &Vec<Stmt>) -> L<bool> {
        let ExprKind::Name(root) = &iter.kind else { return Ok(false) };
        let Some((root_local, MTy::Val)) = self.lookup(root) else { return Ok(false) };
        let Some(Ty::List(item)) = self.lw.info.expr(iter.span).cloned() else { return Ok(false) };
        let record = *item;
        let is_record = matches!(&record, Ty::Named(n, a) if a.is_empty() && self.lw.records.contains_key(n.as_str()));
        if !is_record || self.lookup(&var.name).is_some() || self.alias(&var.name).is_some() {
            return Ok(false);
        }
        // Without a position variable the body cannot name the item's place: a name
        // no program can use stands in for it.
        let position_name = position.map_or(" position", |p| p.name.as_str());
        let Some(found) = alias_for_loop(&var.name, root, position_name, body, &*self.lw) else { return Ok(false) };
        let Some(kinds) = self.field_kinds(&record) else { return Ok(false) };
        let n = self.rt_value(Rt::Len, vec![Operand::Local(root_local)], MTy::Int, iter.span);
        let site = self.lw.site(iter.span);
        // The body cannot resize the list, so a view made now has every item.
        let view = match self.view_of(root, root_local, found.changed) {
            Some(view) => view,
            None => self.make_view(root_local, kinds, found.changed, iter.span),
        };
        self.counted(n, body, |f, i| {
            let at = f.assign_temp(MTy::Int, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), Operand::Int(1)));
            let fields = f.new_local(MTy::Int);
            let rt = Rt::PathRecord(kinds, found.changed);
            let steps = vec![Operand::Int(ITEM_AT_INT), at];
            let (slow_way, done) = (f.new_block(), f.new_block());
            f.load_from_view(view, Operand::Local(i), fields, slow_way, done);
            f.switch_to(slow_way);
            f.emit(Inst::Assign(fields, Rvalue::RuntimeArray(rt, vec![Operand::Local(root_local)], steps, site)));
            f.terminate(Terminator::Jump(done));
            f.switch_to(done);
            f.define_alias(&var.name, RecordAlias { fields, record, key: found.key });
            if let Some(p) = position {
                let (local, t) = f.new_var(p, MTy::Int);
                f.store(local, t, at, MTy::Int);
            }
            Ok(())
        })?;
        Ok(true)
    }

    /// What each field of a record type holds, 2 bits a field (see `rt_path_record`).
    pub(crate) fn field_kinds(&self, record: &Ty) -> Option<u64> {
        let Ty::Named(name, _) = record else { return None };
        let def = self.lw.records.get(name.as_str())?;
        if def.fields.len() > MAX_FIELDS {
            return None;
        }
        let kinds = def.fields.iter().enumerate().fold(0u64, |acc, (i, f)| {
            let kind = match self.field_type(Some(record), &f.name.name).as_ref().map(mty) {
                Some(MTy::Int) => 1,
                Some(MTy::Dec) => 2,
                Some(MTy::Bool) => 3,
                _ => 0,
            };
            acc | kind << (2 * i)
        });
        Some(kinds)
    }

    fn slot(&self, record: &Ty, field: &str) -> Option<Slot> {
        let position = self.field_position(Some(record), field)?;
        let ty = self.field_type(Some(record), field).as_ref().map_or(MTy::Val, mty);
        Some(Slot { position, ty })
    }

    /// `x of c`, where `c` points to a record's fields.
    pub(crate) fn alias_read(&mut self, e: &Expr, span: Span) -> Option<(Operand, MTy)> {
        let (ExprKind::Field { name, of } | ExprKind::Possessive { of, name }) = &e.kind else { return None };
        let ExprKind::Name(n) = &of.kind else { return None };
        let alias = self.alias(n)?.clone();
        let slot = self.slot(&alias.record, &name.name)?;
        let fields = Operand::Local(alias.fields);
        Some(match slot.ty {
            t @ (MTy::Int | MTy::Dec | MTy::Bool) => (self.assign_temp(t, Rvalue::LoadField(fields, slot.position, t)), t),
            MTy::Val => (self.rt_value(Rt::FieldAt(slot.position), vec![fields], MTy::Val, span), MTy::Val),
            // A Single field is kept boxed.
            MTy::Single => {
                let boxed = self.rt_value(Rt::FieldAt(slot.position), vec![fields], MTy::Val, span);
                (self.coerce(boxed, MTy::Val, MTy::Single), MTy::Single)
            }
        })
    }

    /// A change to a number or Boolean field of a place a `let` points to, made
    /// through the pointer. False when the place is not one.
    pub(crate) fn alias_change(&mut self, place: &Place, op: UpdateOp, v: Operand, t: MTy, span: Span) -> bool {
        let (Place::Field { name, of } | Place::Possessive { of, name }) = place else { return false };
        let Some(key) = place_key(of) else { return false };
        let Some(alias) = self.alias_at(&key) else { return false };
        let Some(slot) = self.slot(&alias.record, &name.name) else { return false };
        let arith = match (op, slot.ty) {
            (_, MTy::Val | MTy::Single) | (UpdateOp::Remove, _) => return false,
            (_, _) if t == MTy::Val => return false,
            (UpdateOp::Set, _) => None,
            (UpdateOp::Add, MTy::Int | MTy::Dec) => Some(AstOp::Add),
            (UpdateOp::Subtract, MTy::Int | MTy::Dec) => Some(AstOp::Sub),
            (UpdateOp::Multiply, MTy::Int | MTy::Dec) => Some(AstOp::Mul),
            (UpdateOp::Divide, MTy::Dec) => Some(AstOp::Div),
            _ => return false,
        };
        let fields = Operand::Local(alias.fields);
        let v = self.coerce(v, t, slot.ty);
        let new = match arith {
            None => v,
            Some(op) => {
                let old = self.assign_temp(slot.ty, Rvalue::LoadField(fields, slot.position, slot.ty));
                let rv = self.arith(op, slot.ty, old, v, span);
                self.assign_temp(slot.ty, rv)
            }
        };
        self.emit(Inst::StoreField(fields, slot.position, slot.ty, new));
        true
    }

    /// The `let` name that points to the place a key names, if there is one.
    fn alias_at(&self, key: &Key) -> Option<RecordAlias> {
        self.aliases_in_scope().find(|a| a.key == *key).cloned()
    }
}
