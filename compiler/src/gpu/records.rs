//! Lists of records on the GPU.
//!
//! A list of records made before the loop is kept as one buffer per field the
//! loop uses (`l{k}_{f}`), so only numbers and Booleans travel to the GPU, and
//! a record type may have Text fields the loop leaves alone. Fields are read
//! as `x of item j of L` or, for the item of a loop through `L`, `x of b`.
//! A field the loop changes may be changed and read only at the iteration's own
//! item, as with plain lists; other fields may be read at any item.

use super::translate::{refuse, Tx, R};
use super::{Elem, Input, InputKind, RecordField};
use crate::ast::{Expr, ExprKind, Ident, Place, Stmt, Type};
use crate::check::types::Ty;
use crate::token::Span;

impl Tx<'_> {
    /// The input of an outside list of records (added on first use), or `None`
    /// when `name` is not a list of records.
    pub fn record_list(&mut self, name: &str, span: Span) -> R<Option<usize>> {
        if let Some(k) = self.inputs.iter().position(|i| i.name == name) {
            return Ok(matches!(self.inputs[k].kind, InputKind::Records { .. }).then_some(k));
        }
        let Some(&Ty::List(inner)) = self.outer.get(name) else { return Ok(None) };
        let Ty::Named(type_name, _) = inner.as_ref() else { return Ok(None) };
        let Some(&def) = self.records.get(type_name.as_str()) else {
            return refuse(format!("`{name}` holds {type_name} values, which can't be used on the graphics card: only records of numbers and Booleans can."), span);
        };
        self.inputs.push(Input { name: name.to_string(), kind: InputKind::Records { fields: Vec::new() } });
        let k = self.inputs.len() - 1;
        self.record_of.insert(k, def);
        Ok(Some(k))
    }

    /// The buffer of field `name` of list of records `k` (added on first use).
    fn field(&mut self, k: usize, name: &Ident) -> R<(usize, Elem)> {
        let InputKind::Records { fields } = &self.inputs[k].kind else {
            return refuse("This is not a list of records.", name.span);
        };
        if let Some(f) = fields.iter().position(|f| f.name == name.name) {
            return Ok((f, fields[f].elem));
        }
        let Some(&def) = self.record_of.get(&k) else { return refuse("This is not a list of records.", name.span) };
        let Some(position) = def.fields.iter().position(|f| f.name.name == name.name) else {
            return refuse(format!("A {} has no field `{}`.", def.name.name, name.name), name.span);
        };
        let Some(elem) = field_elem(&def.fields[position].ty) else {
            return refuse(format!("The `{}` of a {} is not a number or a Boolean, so it can't be used on the graphics card.", name.name, def.name.name), name.span);
        };
        self.note(elem);
        self.int64 = true; // fields are found by Integer positions
        if let InputKind::Records { fields } = &mut self.inputs[k].kind {
            fields.push(RecordField { name: name.name.clone(), position, elem, written: false });
            return Ok((fields.len() - 1, elem));
        }
        refuse("This is not a list of records.", name.span)
    }

    /// Reading `name of of`, where `of` is an item of a list of records.
    pub fn record_field(&mut self, of: &Expr, name: &Ident, e: &Expr) -> R<(String, Elem)> {
        match &of.kind {
            ExprKind::Name(n) => {
                let Some((k, own, at)) = self.local(n).and_then(|v| v.record.map(|(k, own)| (k, own, v.wgsl.clone()))) else {
                    return refuse(format!("`{n}` is not an item of a list of records, so its fields can't be read on the graphics card."), of.span);
                };
                let (f, elem) = self.field(k, name)?;
                if !own {
                    self.shared_reads.push((k, Some(f), e.span));
                }
                Ok((load(k, f, elem, &at), elem))
            }
            ExprKind::Item { index, of: list } => {
                let ExprKind::Name(list) = &list.kind else {
                    return refuse("Only items of list variables can be read on the graphics card.", e.span);
                };
                let Some(k) = self.record_list(list, of.span)? else {
                    return refuse(format!("`{list}` is not a list of records."), of.span);
                };
                let (f, elem) = self.field(k, name)?;
                if !self.is_own(index) {
                    self.shared_reads.push((k, Some(f), e.span));
                }
                let at = self.expr_as(index, Elem::Int)?;
                Ok((format!("ld{k}_{f}({at})"), elem))
            }
            _ => refuse("Only fields of the items of a list made before the loop can be read on the graphics card.", e.span),
        }
    }

    /// Changing `name of of`: a field of this iteration's own item.
    pub fn field_target(&mut self, of: &Place, name: &Ident, stmt: &Stmt) -> R<(String, Elem)> {
        // A loop's item is a copy that can't change (the checker says so), so
        // fields are changed through the list: `x of item p of L`.
        let (k, at) = match of {
            Place::Item { index, of: list } => {
                let Place::Name(list) = list.as_ref() else {
                    return refuse("Only an item of a list variable can be changed on the graphics card.", stmt.span);
                };
                let Some(k) = self.record_list(&list.name, stmt.span)? else {
                    return refuse(format!("`{}` is not a list of records.", list.name), stmt.span);
                };
                if !self.is_own(index) {
                    return refuse(format!("A loop on the graphics card can only change the fields of its own item of `{}`.", list.name), stmt.span);
                }
                let at = self.local(self.own.as_deref().unwrap_or_default()).map(|v| v.wgsl.clone()).unwrap_or_default();
                self.line(&format!("if ({at} < 1li || {at} > i64(params.len{k})) {{ fail(); }}"));
                (k, format!("u32(clamp({at}, 1li, max(i64(params.len{k}), 1li)) - 1li)"))
            }
            _ => return refuse("Only fields of the items of a list made before the loop can be changed on the graphics card.", stmt.span),
        };
        let (f, elem) = self.field(k, name)?;
        if let InputKind::Records { fields } = &mut self.inputs[k].kind {
            fields[f].written = true;
        }
        Ok((format!("l{k}_{f}[{at}]"), elem))
    }

    /// Whether `index` is this iteration's own position.
    pub fn is_own(&self, index: &Expr) -> bool {
        matches!(&index.kind, ExprKind::Name(n) if Some(n) == self.own.as_ref() && self.local(n).is_some())
    }
}

/// Reading field buffer `f` of list `k` at a `u32` index known to be in range.
fn load(k: usize, f: usize, elem: Elem, at: &str) -> String {
    match elem {
        Elem::Bool => format!("(l{k}_{f}[{at}] != 0u)"),
        _ => format!("l{k}_{f}[{at}]"),
    }
}

/// How a field of this declared type is kept on the GPU, if it can be.
fn field_elem(ty: &Type) -> Option<Elem> {
    match ty {
        Type::Named { name, args } if args.is_empty() => match name.as_str() {
            "Integer" => Some(Elem::Int),
            "Decimal" => Some(Elem::Dec),
            "Single" => Some(Elem::Single),
            "Boolean" => Some(Elem::Bool),
            _ => None,
        },
        _ => None,
    }
}
