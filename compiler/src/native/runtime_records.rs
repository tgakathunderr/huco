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

/// Whether every field holds the kind of value native code will read or write
/// there. Loads and stores go straight to a value's payload, so a mismatch must
/// never reach them.
fn kinds_match(fields: &[Value], kinds: u64) -> bool {
    fields.iter().enumerate().all(|(i, f)| {
        let kind = u32::try_from(i).ok().and_then(|i| kinds.checked_shr(i * KIND_BITS)).unwrap_or(0) & 3;
        matches!((kind, f), (0, _) | (1, Value::Int(_)) | (2, Value::Dec(_)) | (3, Value::Bool(_)))
    })
}

/// The record at the end of a path, read without changing anything; `None` after
/// reporting a failure.
fn find<'a>(root: i64, raw: &[i64], site: i64) -> Option<&'a Value> {
    let mut at = v(root);
    let mut pairs = raw.chunks_exact(2);
    while let Some(pair) = pairs.next() {
        match step(at, pair) {
            Some(next) => at = next,
            None => {
                // The slow way reports what is missing; anything else it finds is
                // not a record this code can point into.
                if read_slowly(at.clone(), pair, pairs, site).is_some() {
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

#[cfg(test)]
mod tests {
    use super::kinds_match;
    use crate::interp::value::Value;

    #[test]
    fn kinds_must_match_the_fields() {
        let fields = [Value::Dec(1.0), Value::Int(2), Value::Bool(true), Value::Nothing];
        assert!(kinds_match(&fields, 2 | 1 << 2 | 3 << 4));
        assert!(!kinds_match(&fields, 1));
        assert!(!kinds_match(&fields, 2 << 6));
    }
}
