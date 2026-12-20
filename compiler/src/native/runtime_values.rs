//! Runtime values for native code: text, lists, sets, maps, records, choices
//! and `nothing`, with the interpreter's own operations on them.
//!
//! A value is a `Box<Value>` handed to compiled code as a raw pointer (an `i64`).
//! Each local that holds a value owns its box; the runtime only borrows the boxes
//! passed to it and gives back new ones. Inside, `Value` shares data with `Rc`
//! and copies on write, so copying a value is cheap.

use std::rc::Rc;

use super::runtime::{exit_program, fail, or_fail, tables, text, with};
use crate::ast::{BinOp, CmpOp};
use crate::interp::builtins::{run_builtin, BuiltinError};
use crate::interp::eval::{field_of, is_type, item_of};
use crate::interp::exec::{add_into, remove_at, remove_value, update_number};
use crate::interp::ops;
use crate::interp::place::{modify_value, write_slot, StepRef};
use crate::interp::value::{text_form, RecordValue, Value};
use crate::ast::Type;

pub(crate) fn new_val(v: Value) -> i64 {
    Box::into_raw(Box::new(v)) as i64
}

/// Borrows the value behind a pointer.
///
/// # Safety
/// `p` must be 0 or a pointer made by `new_val` that has not been dropped, and no
/// `&mut` to it may be live. Compiled code keeps both rules: each value is owned
/// by one local and passed to the runtime only for the length of one call.
pub(crate) unsafe fn val_ref<'a>(p: i64) -> &'a Value {
    if p == 0 {
        return Box::leak(Box::new(Value::Nothing));
    }
    // SAFETY: the caller guarantees `p` came from `new_val` and is live.
    unsafe { &*(p as *const Value) }
}

/// Borrows the value behind a pointer to change it in place.
///
/// # Safety
/// As `val_ref`, and `p` must not be 0.
unsafe fn val_mut<'a>(p: i64) -> &'a mut Value {
    // SAFETY: the caller guarantees `p` came from `new_val`, is live and unshared.
    unsafe { &mut *(p as *mut Value) }
}

/// The values in an array of pointers passed by compiled code.
///
/// # Safety
/// `ptr` must point to `len` live value pointers (or be null when `len` is 0).
unsafe fn array<'a>(ptr: i64, len: i64) -> &'a [i64] {
    if len <= 0 || ptr == 0 {
        return &[];
    }
    // SAFETY: compiled code passes a stack array of `len` i64s that outlives the call.
    unsafe { std::slice::from_raw_parts(ptr as *const i64, len as usize) }
}

/// Reads one argument. All functions below are called only by compiled code, which
/// passes live values it owns (see `val_ref`), so these reads are sound.
fn v<'a>(p: i64) -> &'a Value {
    // SAFETY: see the comment above.
    unsafe { val_ref(p) }
}

fn values(ptr: i64, len: i64) -> Vec<Value> {
    // SAFETY: see `array`; every element is a live value pointer.
    unsafe { array(ptr, len) }.iter().map(|&p| v(p).clone()).collect()
}

fn flag(b: bool) -> u8 {
    u8::from(b)
}

// ----- ownership -----

pub(crate) extern "C" fn rt_clone(p: i64) -> i64 {
    if p == 0 { 0 } else { new_val(v(p).clone()) }
}

pub(crate) extern "C" fn rt_drop(p: i64) {
    if p != 0 {
        // SAFETY: compiled code drops each value it owns exactly once, then forgets it.
        drop(unsafe { Box::from_raw(p as *mut Value) });
    }
}

// ----- making and unpacking values -----

pub(crate) extern "C" fn rt_text(id: i64) -> i64 {
    new_val(Value::text(text(id)))
}

fn type_of(id: i64) -> Option<&'static Type> {
    tables().zip(usize::try_from(id).ok()).and_then(|(t, i)| t.types.get(i))
}

pub(crate) extern "C" fn rt_box_int(i: i64) -> i64 {
    new_val(Value::Int(i))
}

pub(crate) extern "C" fn rt_box_dec(d: f64) -> i64 {
    new_val(Value::Dec(d))
}

pub(crate) extern "C" fn rt_box_bool(b: u8) -> i64 {
    new_val(Value::Bool(b != 0))
}

pub(crate) extern "C" fn rt_nothing() -> i64 {
    new_val(Value::Nothing)
}

pub(crate) extern "C" fn rt_unbox_int(p: i64) -> i64 {
    match v(p) {
        Value::Int(i) => *i,
        Value::Dec(d) => *d as i64,
        _ => 0,
    }
}

pub(crate) extern "C" fn rt_unbox_dec(p: i64) -> f64 {
    v(p).as_f64().unwrap_or(0.0)
}

pub(crate) extern "C" fn rt_unbox_bool(p: i64) -> u8 {
    flag(matches!(v(p), Value::Bool(true)))
}

pub(crate) extern "C" fn rt_to_text(p: i64) -> i64 {
    new_val(Value::text(text_form(v(p))))
}

pub(crate) extern "C" fn rt_concat(a: i64, b: i64) -> i64 {
    new_val(ops::concat(v(a), v(b)))
}

pub(crate) extern "C" fn rt_make_list(ptr: i64, len: i64) -> i64 {
    new_val(Value::list(values(ptr, len)))
}

pub(crate) extern "C" fn rt_make_set(ptr: i64, len: i64) -> i64 {
    let mut unique: Vec<Value> = Vec::new();
    for x in values(ptr, len) {
        if !unique.contains(&x) {
            unique.push(x);
        }
    }
    new_val(Value::Set(Rc::new(unique)))
}

pub(crate) extern "C" fn rt_make_map(ptr: i64, len: i64) -> i64 {
    let mut map: Vec<(Value, Value)> = Vec::new();
    let items = values(ptr, len);
    for pair in items.chunks(2) {
        let [key, value] = pair else { continue };
        match map.iter_mut().find(|(existing, _)| existing == key) {
            Some(entry) => entry.1 = value.clone(),
            None => map.push((key.clone(), value.clone())),
        }
    }
    new_val(Value::Map(Rc::new(map)))
}

pub(crate) extern "C" fn rt_make_record(shape: i64, ptr: i64, len: i64) -> i64 {
    let found = tables().zip(usize::try_from(shape).ok()).and_then(|(t, i)| t.shapes.get(i));
    let Some(shape) = found else { return new_val(Value::Nothing) };
    new_val(Value::Record(Rc::new(RecordValue { shape: Rc::clone(shape), values: values(ptr, len) })))
}

// ----- questions and operators -----

pub(crate) extern "C" fn rt_convert(ty: i64, p: i64, site: i64) -> i64 {
    let result = match type_of(ty) {
        Some(t) => ops::convert(v(p), t),
        None => Ok(Value::Nothing),
    };
    new_val(or_fail(result.map(Some), site).unwrap_or(Value::Nothing))
}

pub(crate) extern "C" fn rt_is_type(ty: i64, p: i64) -> u8 {
    flag(type_of(ty).is_some_and(|t| is_type(v(p), t)))
}

pub(crate) extern "C" fn rt_is_nothing(p: i64) -> u8 {
    flag(matches!(v(p), Value::Nothing))
}

pub(crate) extern "C" fn rt_equal(a: i64, b: i64) -> u8 {
    flag(v(a) == v(b))
}

pub(crate) extern "C" fn rt_compare(code: i64, a: i64, b: i64, site: i64) -> u8 {
    let op = [CmpOp::Eq, CmpOp::Ne, CmpOp::Lt, CmpOp::Gt, CmpOp::Le, CmpOp::Ge][code.clamp(0, 5) as usize];
    let result = ops::comparison(op, v(a), v(b)).map(|r| matches!(r, Value::Bool(true)));
    flag(or_fail(result, site))
}

pub(crate) extern "C" fn rt_contains(container: i64, element: i64, site: i64) -> u8 {
    flag(or_fail(ops::contains(v(container), v(element)), site))
}

pub(crate) extern "C" fn rt_item(container: i64, index: i64, site: i64) -> i64 {
    let result = item_of(v(container), v(index)).map(Some);
    new_val(or_fail(result, site).unwrap_or(Value::Nothing))
}

pub(crate) extern "C" fn rt_item_int(container: i64, index: i64, site: i64) -> i64 {
    if let Value::List(xs) = v(container) {
        if index >= 1 && (index as usize) <= xs.len() {
            return new_val(xs[index as usize - 1].clone());
        }
    }
    let result = item_of(v(container), &Value::Int(index)).map(Some);
    new_val(or_fail(result, site).unwrap_or(Value::Nothing))
}

/// An item of a list by a whole-number position, without copying the list.
fn item_ref(container: i64, index: i64, site: i64) -> Option<Value> {
    if let Value::List(xs) = v(container) {
        if index >= 1 && (index as usize) <= xs.len() {
            return Some(xs[index as usize - 1].clone());
        }
    }
    or_fail(item_of(v(container), &Value::Int(index)).map(Some), site)
}

pub(crate) extern "C" fn rt_item_int_int(container: i64, index: i64, site: i64) -> i64 {
    item_ref(container, index, site).map_or(0, |x| as_int(&x))
}

pub(crate) extern "C" fn rt_item_int_dec(container: i64, index: i64, site: i64) -> f64 {
    item_ref(container, index, site).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

pub(crate) extern "C" fn rt_item_int_bool(container: i64, index: i64, site: i64) -> u8 {
    flag(matches!(item_ref(container, index, site), Some(Value::Bool(true))))
}

fn as_int(x: &Value) -> i64 {
    match x {
        Value::Int(i) => *i,
        Value::Dec(d) => *d as i64,
        _ => 0,
    }
}

/// A field of a record: at `position` (known from the record's checked type, or -1),
/// else found by name.
fn field_ref<'a>(name: i64, position: i64, record: i64, site: i64) -> Option<&'a Value> {
    if let Value::Record(r) = v(record) {
        if let Some(value) = usize::try_from(position).ok().and_then(|i| r.values.get(i)) {
            return Some(value);
        }
        if let Some(value) = r.field(text(name)) {
            return Some(value);
        }
    }
    or_fail(field_of(v(record), text(name)).map(|_| None), site)
}

pub(crate) extern "C" fn rt_field(name: i64, position: i64, record: i64, site: i64) -> i64 {
    new_val(field_ref(name, position, record, site).cloned().unwrap_or(Value::Nothing))
}

pub(crate) extern "C" fn rt_field_int(name: i64, position: i64, record: i64, site: i64) -> i64 {
    field_ref(name, position, record, site).map_or(0, as_int)
}

pub(crate) extern "C" fn rt_field_dec(name: i64, position: i64, record: i64, site: i64) -> f64 {
    field_ref(name, position, record, site).and_then(Value::as_f64).unwrap_or(0.0)
}

pub(crate) extern "C" fn rt_field_bool(name: i64, position: i64, record: i64, site: i64) -> u8 {
    flag(matches!(field_ref(name, position, record, site), Some(Value::Bool(true))))
}

pub(crate) extern "C" fn rt_record_is(name: i64, options_only: i64, p: i64) -> u8 {
    let name = text(name);
    flag(matches!(v(p), Value::Record(r) if r.ty() == name && (options_only == 0 || r.choice().is_some())))
}

// ----- `for each` -----

pub(crate) extern "C" fn rt_iter(p: i64, site: i64) -> i64 {
    let items = match v(p) {
        Value::List(xs) | Value::Set(xs) => Ok(xs.as_ref().clone()),
        Value::Map(m) => Ok(m.iter().map(|(k, _)| k.clone()).collect()),
        Value::Text(t) => Ok(t.chars().map(|c| Value::text(c.to_string())).collect()),
        other => Err(format!("`for each` needs a list, set, map or text, but this is {}.", other.describe())),
    };
    new_val(Value::list(or_fail(items, site)))
}

pub(crate) extern "C" fn rt_len(p: i64) -> i64 {
    match v(p) {
        Value::List(xs) | Value::Set(xs) => xs.len() as i64,
        Value::Map(m) => m.len() as i64,
        Value::Text(t) => t.chars().count() as i64,
        _ => 0,
    }
}

pub(crate) extern "C" fn rt_item_at(p: i64, i: i64) -> i64 {
    let item = match v(p) {
        Value::List(xs) | Value::Set(xs) => xs.get(i as usize).cloned(),
        _ => None,
    };
    new_val(item.unwrap_or(Value::Nothing))
}

fn pair(p: i64, i: i64) -> Option<(Value, Value)> {
    match v(p) {
        Value::Map(m) => m.get(i as usize).cloned(),
        _ => None,
    }
}

pub(crate) extern "C" fn rt_pair_key(p: i64, i: i64) -> i64 {
    new_val(pair(p, i).map_or(Value::Nothing, |(k, _)| k))
}

pub(crate) extern "C" fn rt_pair_value(p: i64, i: i64) -> i64 {
    new_val(pair(p, i).map_or(Value::Nothing, |(_, x)| x))
}

// ----- changing places -----

/// The steps of a path, as pairs: (0, index value), (1, field) or (2, whole-number
/// index). A field's payload is its name's text id plus (position + 1) << 32.
fn steps<'a>(ptr: i64, len: i64) -> impl ExactSizeIterator<Item = StepRef<'static>> + 'a {
    // SAFETY: see `array`; the steps are used only during the call that passed them.
    let raw: &'a [i64] = unsafe { array(ptr, len) };
    raw.chunks_exact(2).map(|pair| match pair[0] {
        0 => StepRef::Index(v(pair[1]).clone()),
        2 => StepRef::Index(Value::Int(pair[1])),
        _ => {
            let position = usize::try_from(pair[1] >> 32).ok().and_then(|p| p.checked_sub(1));
            StepRef::Field(text(pair[1] & 0xFFFF_FFFF), position)
        }
    })
}

/// Changes the value in a variable (`root`) at the end of a path.
fn update(op: i64, root: i64, arg: Value, ptr: i64, len: i64, site: i64) {
    if root == 0 {
        return;
    }
    // SAFETY: `root` is the live, unshared box of a variable, passed only for this call.
    let root = unsafe { val_mut(root) };
    let path = steps(ptr, len);
    let result = match op {
        0 => modify_value(root, path, true, |slot| {
            write_slot(slot, arg);
            Ok(())
        }),
        1 => modify_value(root, path, false, |slot| add_into(slot, arg)),
        2 => modify_value(root, path, false, |slot| update_number(slot, BinOp::Sub, &arg)),
        3 => modify_value(root, path, false, |slot| update_number(slot, BinOp::Mul, &arg)),
        4 => modify_value(root, path, false, |slot| update_number(slot, BinOp::Div, &arg)),
        5 => modify_value(root, path, false, |slot| remove_at(slot, &arg)),
        _ => modify_value(root, path, false, |slot| remove_value(slot, &arg)),
    };
    or_fail(result, site);
}

pub(crate) extern "C" fn rt_update(op: i64, root: i64, arg: i64, ptr: i64, len: i64, site: i64) {
    update(op, root, v(arg).clone(), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_int(op: i64, root: i64, arg: i64, ptr: i64, len: i64, site: i64) {
    update(op, root, Value::Int(arg), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_dec(op: i64, root: i64, arg: f64, ptr: i64, len: i64, site: i64) {
    update(op, root, Value::Dec(arg), ptr, len, site);
}

pub(crate) extern "C" fn rt_update_bool(op: i64, root: i64, arg: u8, ptr: i64, len: i64, site: i64) {
    update(op, root, Value::Bool(arg != 0), ptr, len, site);
}

// ----- prelude phrases -----

/// Runs a prelude phrase. Inputs marked in `changing` are written back in place.
pub(crate) extern "C" fn rt_builtin(name: i64, changing: i64, ptr: i64, len: i64, site: i64) -> i64 {
    let name = text(name);
    // SAFETY: see `array`.
    let pointers = unsafe { array(ptr, len) }.to_vec();
    let mut args = values(ptr, len);
    let result = with(|ctx| run_builtin(ctx, name, &mut args)).unwrap_or(Err(BuiltinError::Missing));
    for (i, (&p, arg)) in pointers.iter().zip(args).enumerate() {
        if changing & (1 << i) != 0 && p != 0 {
            // SAFETY: a `changing` input is the live, unshared box of a variable or temporary.
            unsafe { *val_mut(p) = arg };
        }
    }
    match result {
        Ok(value) => new_val(value),
        Err(BuiltinError::Exit(code)) => exit_program(code),
        Err(BuiltinError::Fail(message)) => {
            fail(message, site);
            new_val(Value::Nothing)
        }
        Err(BuiltinError::Missing) => {
            fail(format!("The built-in phrase `{name}` is not available yet."), site);
            new_val(Value::Nothing)
        }
    }
}
