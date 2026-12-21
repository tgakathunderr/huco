//! Reading and changing values along a path of steps (`x of item i of bodies`).
//!
//! Compiled code passes a path as pairs of i64s: (0, index value), (1, field) or
//! (2, whole-number index). A field's payload is its name's text id plus
//! (position + 1) << 32 when the record type is known. The common steps (an item of
//! a list by position, a field by position) are taken here directly; any other step,
//! and every failure message, goes through the interpreter's own code.

use std::rc::Rc;

use super::runtime::{fail, or_fail, text};
use super::runtime_values::{array, flag, new_val, v, val_mut};
use crate::ast::BinOp;
use crate::interp::eval::{field_of, item_of};
use crate::interp::exec::{add_into, remove_at, remove_value, update_number};
use crate::interp::place::{step_mut, write_slot, StepRef};
use crate::interp::value::Value;

const FIELD_ID_MASK: i64 = 0xFFFF_FFFF;

/// A step as the interpreter's own code takes it.
fn decode(pair: &[i64]) -> StepRef<'static> {
    match pair[0] {
        0 => StepRef::Index(v(pair[1]).clone()),
        2 => StepRef::Index(Value::Int(pair[1])),
        _ => StepRef::Field(text(pair[1] & FIELD_ID_MASK), field_position(pair[1])),
    }
}

fn field_position(payload: i64) -> Option<usize> {
    usize::try_from(payload >> 32)
        .ok()
        .and_then(|p| p.checked_sub(1))
}

/// A list position (1-based) as an index into the list, if it is in range.
fn list_index(position: i64, len: usize) -> Option<usize> {
    usize::try_from(position)
        .ok()
        .and_then(|p| p.checked_sub(1))
        .filter(|&i| i < len)
}

/// One step for reading, when it is a common one; `None` means "take the slow way".
pub(super) fn step<'a>(at: &'a Value, pair: &[i64]) -> Option<&'a Value> {
    match (pair[0], at) {
        (2, Value::List(xs)) => list_index(pair[1], xs.len()).map(|i| &xs[i]),
        (0, Value::List(xs)) => match v(pair[1]) {
            Value::Int(p) => list_index(*p, xs.len()).map(|i| &xs[i]),
            _ => None,
        },
        (1, Value::Record(r)) => match field_position(pair[1]) {
            Some(p) => r.values.get(p),
            None => r.field(text(pair[1] & FIELD_ID_MASK)),
        },
        _ => None,
    }
}

/// The value at the end of a path, or the failure that stops the way there.
fn read(root: i64, ptr: i64, len: i64, site: i64) -> Option<Value> {
    // SAFETY: see `array`; the steps are used only during this call.
    let raw = unsafe { array(ptr, len) };
    let mut at = v(root);
    let mut pairs = raw.as_chunks::<2>().0.iter();
    while let Some(pair) = pairs.next() {
        match step(at, pair) {
            Some(next) => at = next,
            None => return read_slowly(at.clone(), pair, pairs.map(|p| p.as_slice()), site),
        }
    }
    Some(at.clone())
}

/// The rest of a path, taken with the interpreter's code (text, maps, failures).
pub(super) fn read_slowly<'s>(
    mut at: Value,
    first: &'s [i64],
    rest: impl Iterator<Item = &'s [i64]>,
    site: i64,
) -> Option<Value> {
    for pair in std::iter::once(first).chain(rest) {
        let next = match decode(pair) {
            StepRef::Index(index) => item_of(&at, &index),
            StepRef::Field(name, _) => field_of(&at, name),
        };
        at = or_fail(next.map(Some), site)?;
    }
    Some(at)
}

pub(crate) extern "C" fn rt_path(root: i64, ptr: i64, len: i64, site: i64) -> i64 {
    new_val(read(root, ptr, len, site).unwrap_or(Value::Nothing))
}

pub(crate) extern "C" fn rt_path_int(root: i64, ptr: i64, len: i64, site: i64) -> i64 {
    match read(root, ptr, len, site) {
        Some(Value::Int(i)) => i,
        Some(Value::Dec(d)) => d as i64,
        _ => 0,
    }
}

pub(crate) extern "C" fn rt_path_dec(root: i64, ptr: i64, len: i64, site: i64) -> f64 {
    read(root, ptr, len, site)
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0)
}

pub(crate) extern "C" fn rt_path_bool(root: i64, ptr: i64, len: i64, site: i64) -> u8 {
    flag(matches!(
        read(root, ptr, len, site),
        Some(Value::Bool(true))
    ))
}

/// A step `walk_mut` can take directly: a list index or a record field position.
enum Fast {
    Item(usize),
    Field(usize),
}

fn fast_step(at: &Value, pair: &[i64]) -> Option<Fast> {
    match (pair[0], at) {
        (2, Value::List(xs)) => list_index(pair[1], xs.len()).map(Fast::Item),
        (1, Value::Record(r)) => field_position(pair[1])
            .filter(|&p| p < r.values.len())
            .map(Fast::Field),
        _ => None,
    }
}

/// Follows a path for changing what is at its end; `create` adds a missing map key
/// at the last step. Values shared with another variable are copied on the way.
pub(super) fn walk_mut<'a>(root: &'a mut Value, raw: &[i64], create: bool) -> Result<&'a mut Value, String> {
    let mut slot = root;
    let last = (raw.len() / 2).saturating_sub(1);
    for (i, pair) in raw.as_chunks::<2>().0.iter().enumerate() {
        slot = match fast_step(slot, pair) {
            Some(Fast::Item(index)) => match slot {
                Value::List(xs) => &mut Rc::make_mut(xs)[index],
                other => step_mut(other, decode(pair), create && i == last)?,
            },
            Some(Fast::Field(position)) => match slot {
                Value::Record(r) => &mut Rc::make_mut(r).values[position],
                other => step_mut(other, decode(pair), create && i == last)?,
            },
            None => step_mut(slot, decode(pair), create && i == last)?,
        };
    }
    Ok(slot)
}

/// `set`, `add`, `subtract` or `multiply` on a Decimal by a Decimal, done directly.
/// Returns false (changing nothing) for any other values.
fn change_decimal(slot: &mut Value, op: i64, amount: &Value) -> bool {
    let (Value::Dec(x), Value::Dec(a)) = (slot, amount) else {
        return false;
    };
    *x = match op {
        0 => *a,
        1 => *x + a,
        2 => *x - a,
        _ => *x * a,
    };
    true
}

/// Changes the value in a variable (`root`) at the end of a path.
fn update(op: i64, root: i64, arg: Value, ptr: i64, len: i64, site: i64) {
    if root == 0 {
        return;
    }
    // SAFETY: `root` is the live, unshared box of a variable, passed only for this call.
    let root = unsafe { val_mut(root) };
    // SAFETY: see `array`; the steps are used only during this call.
    let raw = unsafe { array(ptr, len) };
    let result = walk_mut(root, raw, op == 0).and_then(|slot| match op {
        0..=3 if change_decimal(slot, op, &arg) => Ok(()),
        0 => {
            write_slot(slot, arg);
            Ok(())
        }
        1 => add_into(slot, arg),
        2 => update_number(slot, BinOp::Sub, &arg),
        3 => update_number(slot, BinOp::Mul, &arg),
        4 => update_number(slot, BinOp::Div, &arg),
        5 => remove_at(slot, &arg),
        _ => remove_value(slot, &arg),
    });
    if let Err(message) = result {
        fail(message, site);
    }
}

pub(crate) extern "C" fn rt_update(op: i64, root: i64, arg: i64, ptr: i64, len: i64, site: i64) {
    update(op, root, v(arg).clone(), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_int(
    op: i64,
    root: i64,
    arg: i64,
    ptr: i64,
    len: i64,
    site: i64,
) {
    update(op, root, Value::Int(arg), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_dec(
    op: i64,
    root: i64,
    arg: f64,
    ptr: i64,
    len: i64,
    site: i64,
) {
    update(op, root, Value::Dec(arg), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_bool(
    op: i64,
    root: i64,
    arg: u8,
    ptr: i64,
    len: i64,
    site: i64,
) {
    update(op, root, Value::Bool(arg != 0), ptr, len, site);
}
