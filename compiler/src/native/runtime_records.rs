//! Pointers to a record's fields, for `let` names that point into a variable
//! (see `alias`): native code reads and changes numbers and Booleans held in the
//! fields with plain loads and stores.

use std::rc::Rc;

use super::runtime::fail;
use super::runtime_paths::{read_slowly, step, walk_mut};
use super::runtime_values::{array, new_val, v, val_mut};
use crate::interp::value::Value;

/// What a field holds, two bits a field: 0 anything, 1 Integer, 2 Decimal, 3 Boolean.
const KIND_BITS: u32 = 2;
const KIND_MASK: u64 = 3;

/// Whether every field holds the kind of value native code will read or write
/// there. Loads and stores go straight to a value's payload, so a mismatch must
/// never reach them.
fn kinds_match(fields: &[Value], kinds: u64) -> bool {
    // Kinds 1, 2 and 3 are Integer, Decimal and Boolean: the first three variants
    // of `Value`, so tags 0, 1 and 2 (a test checks this).
    let mut rest = kinds;
    let mut ok = true;
    for field in fields {
        if rest == 0 {
            break; // the remaining fields may hold anything
        }
        let kind = (rest & KIND_MASK) as usize;
        ok &= kind == 0 || usize::from(tag(field)) + 1 == kind;
        rest >>= KIND_BITS;
    }
    ok
}

/// Which kind of value this is: its first byte, as `Value` is `repr(C, u8)`.
fn tag(value: &Value) -> u8 {
    // SAFETY: a `repr(C, u8)` enum starts with its tag, one initialized byte.
    unsafe { *std::ptr::from_ref(value).cast::<u8>() }
}

/// The record at the end of a path, read without changing anything; `None` after
/// reporting a failure.
fn find<'a>(root: i64, raw: &[i64], site: i64) -> Option<&'a Value> {
    let mut at = v(root);
    let mut pairs = raw.as_chunks::<2>().0.iter();
    while let Some(pair) = pairs.next() {
        match step(at, pair) {
            Some(next) => at = next,
            None => {
                // The slow way reports what is missing; anything else it finds is
                // not a record this code can point into.
                if read_slowly(at.clone(), pair, pairs.map(|p| p.as_slice()), site).is_some() {
                    fail("This path needs a record held in a list or a record.".into(), site);
                }
                return None;
            }
        }
    }
    Some(at)
}

/// A pointer to the fields of the record at the end of a path, or 0 after
/// reporting a failure.
///
/// When the `let`'s scope changes the variable (`changed` is not 0), the record
/// and everything on the way to it are first made unshared, so changes through
/// the pointer are seen by that variable alone. The pointer stays valid because
/// nothing in the scope can share, replace or resize them (`alias` checks that).
pub(crate) extern "C" fn rt_path_record(kinds: i64, changed: i64, root: i64, ptr: i64, len: i64, site: i64) -> i64 {
    if root == 0 {
        return 0;
    }
    // SAFETY: see `array`; the steps are used only during this call.
    let raw = unsafe { array(ptr, len) };
    let fields = if changed == 0 {
        match find(root, raw, site) {
            Some(Value::Record(r)) => r.values.as_ptr().cast_mut(),
            Some(other) => return not_a_record(other, site),
            None => return 0,
        }
    } else {
        // SAFETY: `root` is the live box of a variable, used only for this call.
        let root = unsafe { val_mut(root) };
        match walk_mut(root, raw, false) {
            Ok(Value::Record(r)) => Rc::make_mut(r).values.as_mut_ptr(),
            Ok(other) => return not_a_record(other, site),
            Err(message) => {
                fail(message, site);
                return 0;
            }
        }
    };
    check_kinds(fields, kinds, site)
}

fn check_kinds(fields: *mut Value, kinds: i64, site: i64) -> i64 {
    let count = (u64::BITS - (kinds as u64).leading_zeros()).div_ceil(KIND_BITS) as usize;
    // SAFETY: `fields` points to a live record's fields; the record's type has at
    // least as many fields as `kinds` describes, so `count` of them are there.
    let slice = unsafe { std::slice::from_raw_parts(fields, count) };
    if kinds_match(slice, kinds as u64) {
        fields as i64
    } else {
        fail("A record holds a value of the wrong kind in a field.".into(), site);
        0
    }
}

fn not_a_record(found: &Value, site: i64) -> i64 {
    fail(format!("This needs a record, but it is {}.", found.describe()), site);
    0
}

/// A copy of the field at `position`, from a pointer to a record's fields.
pub(crate) extern "C" fn rt_field_at(position: i64, fields: i64) -> i64 {
    let at = usize::try_from(position).unwrap_or_default();
    // SAFETY: `fields` comes from `rt_path_record` and is still valid (see there),
    // and `position` is a field of the record's type.
    let field = unsafe { &*(fields as *const Value).add(at) };
    new_val(field.clone())
}

/// A view of a list of records, for a loop that reads items through it (see
/// `lower_view`): writes into `buffer`, for each item, a pointer to its fields, or
/// 0 where the item is not a record whose fields hold `kinds`; through the 0s the
/// loop takes the slow way, which reports the failure where it happens. Writes at
/// most `capacity` pointers, and gives how many it wrote; items past them also go
/// the slow way.
///
/// When the loop changes the list's records (`changed` is not 0), the list and
/// every record in it are first made unshared, as `rt_path_record` does for one;
/// nothing in the loop can share, replace or resize them again (`alias::view_for`).
pub(crate) extern "C" fn rt_records_view(kinds: i64, changed: i64, root: i64, buffer: i64, capacity: i64) -> i64 {
    if root == 0 {
        return 0;
    }
    let capacity = usize::try_from(capacity).unwrap_or(0);
    // SAFETY: compiled code passes a buffer of `capacity` words on its stack.
    let out = unsafe { std::slice::from_raw_parts_mut(buffer as *mut i64, capacity) };
    let kinds = kinds as u64;
    let mut written = 0;
    if changed != 0 {
        // SAFETY: `root` is the live box of a variable, used only for this call.
        let Value::List(xs) = (unsafe { val_mut(root) }) else { return 0 };
        for (slot, item) in out.iter_mut().zip(Rc::make_mut(xs).iter_mut()) {
            *slot = match item {
                Value::Record(r) => {
                    let fields = &mut Rc::make_mut(r).values;
                    if kinds_match(fields, kinds) { fields.as_mut_ptr() as i64 } else { 0 }
                }
                _ => 0,
            };
            written += 1;
        }
    } else {
        let Value::List(xs) = v(root) else { return 0 };
        for (slot, item) in out.iter_mut().zip(xs.iter()) {
            *slot = match item {
                Value::Record(r) if kinds_match(&r.values, kinds) => r.values.as_ptr() as i64,
                _ => 0,
            };
            written += 1;
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::{kinds_match, rt_records_view};
    use crate::native::runtime_values::{new_val, rt_drop, v};
    use crate::interp::value::Value;

    #[test]
    fn kinds_one_to_three_are_the_first_three_tags() {
        assert_eq!([super::tag(&Value::Int(0)), super::tag(&Value::Dec(0.0)), super::tag(&Value::Bool(false))], [0, 1, 2]);
    }

    #[test]
    fn kinds_must_match_the_fields() {
        let fields = [Value::Dec(1.0), Value::Int(2), Value::Bool(true), Value::Nothing];
        assert!(kinds_match(&fields, 2 | 1 << 2 | 3 << 4));
        assert!(!kinds_match(&fields, 1));
        assert!(!kinds_match(&fields, 2 << 6));
    }

    #[test]
    fn a_view_points_at_each_records_fields_and_marks_the_wrong_kinds() {
        let shape = std::rc::Rc::new(crate::interp::value::RecordShape { ty: "P".into(), choice: None, fields: vec!["x".into()] });
        let record = |x: Value| Value::Record(std::rc::Rc::new(crate::interp::value::RecordValue { shape: shape.clone(), values: smallvec::smallvec![x] }));
        let list = new_val(Value::list(vec![record(Value::Dec(1.5)), record(Value::Int(3)), Value::Nothing]));
        let mut buffer = [7i64; 4];
        let written = rt_records_view(2, 1, list, buffer.as_mut_ptr() as i64, 2);
        let Value::List(xs) = v(list) else { panic!("still a list") };
        let Value::Record(first) = &xs[0] else { panic!("a record") };
        assert_eq!(written, 2, "no more than the buffer holds");
        assert_eq!(buffer, [first.values.as_ptr() as i64, 0, 7, 7]);
        rt_drop(list);
    }
}
