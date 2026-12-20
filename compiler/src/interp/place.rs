//! Places: things that can be changed, like `total`, `item 2 of xs` or `age of ada`.

use std::rc::Rc;

use super::value::{quote, text_form, Value};
use super::{failure, Interpreter, R};
use crate::ast::{Expr, ExprKind, Ident, Place};
use crate::token::Span;

/// One step from a variable into the value it holds.
pub(crate) enum Step {
    Index(Value),
    Field(String),
}

impl Step {
    pub(crate) fn as_ref(&self) -> StepRef<'_> {
        match self {
            Step::Index(v) => StepRef::Index(v.clone()),
            Step::Field(name) => StepRef::Field(name, None),
        }
    }
}

/// A step that borrows its field name; a field may also come with its position
/// (known when the record type is known), which saves looking it up.
pub(crate) enum StepRef<'s> {
    Index(Value),
    Field(&'s str, Option<usize>),
}

/// A variable and the steps into it, with every index already worked out.
pub(crate) struct Path {
    pub root: Ident,
    pub steps: Vec<Step>,
}

/// When a Decimal slot receives a whole number, it stays a Decimal (spec §4.3).
pub(crate) fn coerce(old: &Value, new: Value) -> Value {
    match (old, new) {
        (Value::Dec(_), Value::Int(i)) => Value::Dec(i as f64),
        (_, new) => new,
    }
}

pub(crate) fn no_item_message(index: &Value, len: usize) -> String {
    match index {
        Value::Int(i) => format!("There is no item {i}; the list has {len} item{}.", if len == 1 { "" } else { "s" }),
        other => format!("A list position must be a whole number, but this is {}.", other.describe()),
    }
}

pub(crate) fn no_key_message(key: &Value) -> String {
    let shown = match key {
        Value::Text(t) => quote(t),
        other => text_form(other),
    };
    format!("The map has no key {shown}.")
}

/// Takes one step into a value for changing it. `create` adds a missing map key.
pub(crate) fn step_mut<'v>(slot: &'v mut Value, step: StepRef, create: bool) -> Result<&'v mut Value, String> {
    match step {
        StepRef::Index(index) => match slot {
            Value::List(xs) => {
                let len = xs.len();
                match index {
                    Value::Int(i) if i >= 1 && (i as usize) <= len => Ok(&mut Rc::make_mut(xs)[i as usize - 1]),
                    _ => Err(no_item_message(&index, len)),
                }
            }
            Value::Map(m) => {
                let m = Rc::make_mut(m);
                match m.iter().position(|(k, _)| *k == index) {
                    Some(p) => Ok(&mut m[p].1),
                    None if create => {
                        m.push((index, Value::Nothing));
                        Ok(&mut m.last_mut().expect("just pushed").1)
                    }
                    None => Err(no_key_message(&index)),
                }
            }
            Value::Text(_) => Err("Text can't be changed one character at a time; build new text instead.".into()),
            other => Err(format!("I can't change an item of {}.", other.describe())),
        },
        StepRef::Field(name, position) => match slot {
            Value::Record(r) => {
                let at = position.filter(|&i| r.shape.fields.get(i).is_some_and(|n| n == name)).or_else(|| r.position(name));
                let Some(at) = at else { return Err(format!("{} has no field `{name}`.", r.ty())) };
                Ok(&mut Rc::make_mut(r).values[at])
            }
            other => Err(format!("`{name} of …` needs a record, but this is {}.", other.describe())),
        },
    }
}

/// Follows `steps` into `root` and changes what is there. `create` adds a missing
/// map key at the last step.
pub(crate) fn modify_value<'s, T>(
    root: &mut Value,
    steps: impl ExactSizeIterator<Item = StepRef<'s>>,
    create: bool,
    change: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<T, String> {
    let mut slot = root;
    let last = steps.len().saturating_sub(1);
    for (i, step) in steps.enumerate() {
        slot = step_mut(slot, step, create && i == last)?;
    }
    change(slot)
}

/// Writes a value into a slot, keeping a Decimal slot a Decimal.
pub(crate) fn write_slot(slot: &mut Value, value: Value) {
    let old = std::mem::replace(slot, Value::Nothing);
    *slot = coerce(&old, value);
}

impl<'p> Interpreter<'p> {
    pub(crate) fn path_of_place(&mut self, place: &'p Place) -> R<Path> {
        Ok(match place {
            Place::Name(id) => Path { root: id.clone(), steps: Vec::new() },
            Place::Item { index, of } => {
                let mut path = self.path_of_place(of)?;
                path.steps.push(Step::Index(self.eval(index)?));
                path
            }
            Place::Field { name, of } | Place::Possessive { of, name } => {
                let mut path = self.path_of_place(of)?;
                path.steps.push(Step::Field(name.name.clone()));
                path
            }
        })
    }

    /// The place an expression names, if it names one (for `changing` inputs).
    pub(crate) fn path_of_expr(&mut self, expr: &'p Expr) -> Option<R<Path>> {
        let path = match &expr.kind {
            ExprKind::Name(n) => Ok(Path { root: Ident { name: n.clone(), span: expr.span }, steps: Vec::new() }),
            ExprKind::Item { index, of } => self.path_of_expr(of)?.and_then(|mut path| {
                path.steps.push(Step::Index(self.eval(index)?));
                Ok(path)
            }),
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => self.path_of_expr(of)?.map(|mut path| {
                path.steps.push(Step::Field(name.name.clone()));
                path
            }),
            _ => return None,
        };
        Some(path)
    }

    /// Changes the value at a path. Fails if the variable is fixed or a step is missing.
    pub(crate) fn modify<T>(
        &mut self,
        path: &Path,
        span: Span,
        create: bool,
        change: impl FnOnce(&mut Value) -> Result<T, String>,
    ) -> R<T> {
        let name = &path.root.name;
        let Some(var) = self.env.get_mut(name) else {
            return Err(failure(format!("I don't know anything called `{name}`."), path.root.span));
        };
        if var.fixed {
            return Err(failure(
                format!("`{name}` can't be changed here: it was made with `let`, it is a loop variable, or it is a phrase input not marked `changing`."),
                span,
            ));
        }
        modify_value(&mut var.value, path.steps.iter().map(Step::as_ref), create, change).map_err(|m| failure(m, span))
    }

    /// `set place to value`: creates a plain variable if none is visible.
    pub(crate) fn assign(&mut self, place: &'p Place, value: Value, span: Span) -> R<()> {
        if let Place::Name(id) = place {
            if self.env.get(&id.name).is_none() {
                self.env.define(&id.name, value, false);
                return Ok(());
            }
        }
        let path = self.path_of_place(place)?;
        self.write_path(&path, value, span)
    }

    pub(crate) fn write_path(&mut self, path: &Path, value: Value, span: Span) -> R<()> {
        self.modify(path, span, true, |slot| {
            write_slot(slot, value);
            Ok(())
        })
    }

    /// The current value at a path.
    pub(crate) fn read_path(&self, path: &Path, span: Span) -> R<Value> {
        let name = &path.root.name;
        let Some(var) = self.env.get(name) else {
            return Err(failure(format!("I don't know anything called `{name}`."), path.root.span));
        };
        let mut value = var.value.clone();
        for step in &path.steps {
            value = match step {
                Step::Index(index) => super::eval::item_of(&value, index),
                Step::Field(field) => super::eval::field_of(&value, field),
            }
            .map_err(|m| failure(m, span))?;
        }
        Ok(value)
    }
}
