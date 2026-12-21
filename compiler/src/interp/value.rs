//! Runtime values and their text forms (spec/04-types.md §4.1, §4.7, §4.8).
//!
//! Lists, sets, maps, text and records sit behind `Rc`, and are changed with
//! `Rc::make_mut`. That gives HUCO's value semantics with copy on write: copying a
//! value is cheap, and a shared value is copied only when one sharer changes it.

use std::cmp::Ordering;
use std::rc::Rc;

/// A HUCO value. The layout is fixed (`repr(C, u8)`: a tag byte, then the payload
/// at `PAYLOAD_OFFSET`) because native code reads and writes the numbers and
/// Booleans held in record fields directly.
#[derive(Clone, Debug)]
#[repr(C, u8)]
pub enum Value {
    Int(i64),
    Dec(f64),
    Bool(bool),
    Text(Rc<str>),
    Nothing,
    List(Rc<Vec<Value>>),
    /// Unique values in insertion order.
    Set(Rc<Vec<Value>>),
    /// Keys and values in insertion order.
    Map(Rc<Vec<(Value, Value)>>),
    /// A record, or a choice option (plain or carrying fields).
    Record(Rc<RecordValue>),
    /// A 32-bit decimal (Layer 4). Last, so the other tags stay as native code expects.
    Single(f32),
}

/// Where a value's payload (the number or Boolean) starts, for native code.
pub const PAYLOAD_OFFSET: i32 = 8;

/// The size of one value, the step between record fields, for native code.
pub const VALUE_SIZE: i32 = std::mem::size_of::<Value>() as i32;

/// What every value of one record type (or choice option) shares: its names.
#[derive(Debug, PartialEq)]
pub struct RecordShape {
    /// The record type's name, or the option's name.
    pub ty: String,
    /// For a choice option: the choice type it belongs to.
    pub choice: Option<String>,
    /// The field names, in definition order.
    pub fields: Vec<String>,
}

/// A record or choice option: a shared shape and one value per field, in order.
#[derive(Clone, Debug)]
pub struct RecordValue {
    pub shape: Rc<RecordShape>,
    pub values: Fields,
}

/// How many fields a record keeps inside its own allocation; records with more
/// keep them in a second one. Most records are small (tree nodes, points, pairs).
pub const INLINE_FIELDS: usize = 3;

/// A record's field values, in the order its type declares them.
pub type Fields = smallvec::SmallVec<[Value; INLINE_FIELDS]>;

impl RecordValue {
    pub fn ty(&self) -> &str {
        &self.shape.ty
    }

    pub fn choice(&self) -> Option<&str> {
        self.shape.choice.as_deref()
    }

    pub fn position(&self, name: &str) -> Option<usize> {
        self.shape.fields.iter().position(|n| n == name)
    }

    pub fn field(&self, name: &str) -> Option<&Value> {
        self.position(name).and_then(|i| self.values.get(i))
    }

    pub fn field_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.position(name).and_then(|i| self.values.get_mut(i))
    }

    /// Each field's name and value, in definition order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.shape.fields.iter().map(String::as_str).zip(&self.values)
    }
}

impl Value {
    pub fn text(s: impl Into<Rc<str>>) -> Value {
        Value::Text(s.into())
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(items))
    }

    /// How this kind of value is named in messages.
    pub fn describe(&self) -> String {
        match self {
            Value::Int(_) => "an Integer".into(),
            Value::Dec(_) => "a Decimal".into(),
            Value::Single(_) => "a Single".into(),
            Value::Bool(_) => "a Boolean (true or false)".into(),
            Value::Text(_) => "some text".into(),
            Value::Nothing => "nothing".into(),
            Value::List(_) => "a list".into(),
            Value::Set(_) => "a set".into(),
            Value::Map(_) => "a map".into(),
            Value::Record(r) => match r.choice() {
                Some(choice) => format!("a {choice} (`{}`)", r.ty()),
                None => format!("a {}", r.ty()),
            },
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Dec(d) => Some(*d),
            Value::Single(s) => Some(f64::from(*s)),
            _ => None,
        }
    }

    /// A number as a Single: rounded to the nearest one (spec §4.10).
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Value::Int(i) => Some(*i as f32),
            Value::Dec(d) => Some(*d as f32),
            Value::Single(s) => Some(*s),
            _ => None,
        }
    }
}

impl PartialEq for Value {
    /// Structural equality (spec §4.7). An Integer equals a Decimal with the same value.
    fn eq(&self, other: &Value) -> bool {
        use Value::*;
        match (self, other) {
            (Int(a), Int(b)) => a == b,
            // A Single meets other numbers only as a literal, which is rounded to a Single.
            (Single(_), Int(_) | Dec(_) | Single(_)) | (Int(_) | Dec(_), Single(_)) => self.as_f32() == other.as_f32(),
            (Int(_) | Dec(_), Int(_) | Dec(_)) => self.as_f64() == other.as_f64(),
            (Bool(a), Bool(b)) => a == b,
            (Text(a), Text(b)) => a == b,
            (Nothing, Nothing) => true,
            (List(a), List(b)) => a == b,
            (Set(a), Set(b)) => a.len() == b.len() && a.iter().all(|x| b.contains(x)),
            (Map(a), Map(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| b.iter().any(|(k2, v2)| k == k2 && v == v2))
            }
            (Record(a), Record(b)) => (Rc::ptr_eq(&a.shape, &b.shape) || a.shape == b.shape) && a.values == b.values,
            _ => false,
        }
    }
}

/// Ordering for `is less than`, sorting, `largest in` and so on: numbers and texts only.
pub fn compare(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Text(x), Value::Text(y)) => Some(x.cmp(y)),
        (Value::Single(_), _) | (_, Value::Single(_)) => a.as_f32()?.partial_cmp(&b.as_f32()?),
        _ => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

/// The shortest text that reads back as the same Decimal, always with `.` or an exponent.
pub fn format_decimal(x: f64) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "infinity".into() } else { "-infinity".into() };
    }
    format!("{x:?}")
}

/// The shortest text that reads back as the same Single.
pub fn format_single(x: f32) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "infinity".into() } else { "-infinity".into() };
    }
    format!("{x:?}")
}

/// Text quoted the way HUCO source writes it.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '{' => out.push_str("{{"),
            '}' => out.push_str("}}"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `a`, `a and b`, `a, b and c`.
fn join_english(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The text form used by `say`, `followed by`, interpolation and `as Text` (spec §4.8).
pub fn text_form(v: &Value) -> String {
    match v {
        Value::Text(s) => s.to_string(),
        other => nested_form(other),
    }
}

/// The text form of a value inside a collection or record: text is quoted, and
/// collections and records with fields are put in parentheses so they read back.
fn nested_form(v: &Value) -> String {
    let inner = |v: &Value| match v {
        Value::List(xs) | Value::Set(xs) if !xs.is_empty() => format!("({})", nested_form(v)),
        Value::Map(m) if !m.is_empty() => format!("({})", nested_form(v)),
        Value::Record(r) if !r.values.is_empty() => format!("({})", nested_form(v)),
        _ => nested_form(v),
    };
    match v {
        Value::Int(i) => i.to_string(),
        Value::Dec(d) => format_decimal(*d),
        Value::Single(s) => format_single(*s),
        Value::Bool(b) => b.to_string(),
        Value::Text(s) => quote(s),
        Value::Nothing => "nothing".into(),
        Value::List(xs) | Value::Set(xs) => {
            let kind = if matches!(v, Value::List(_)) { "list" } else { "set" };
            if xs.is_empty() {
                return format!("empty {kind}");
            }
            let items: Vec<String> = xs.iter().map(inner).collect();
            format!("{kind} of {}", join_english(&items))
        }
        Value::Map(m) => {
            if m.is_empty() {
                return "empty map".into();
            }
            let items: Vec<String> = m.iter().map(|(k, v)| format!("{} to {}", inner(k), inner(v))).collect();
            format!("map of {}", join_english(&items))
        }
        Value::Record(r) => {
            if r.values.is_empty() {
                return r.ty().to_string();
            }
            let items: Vec<String> = r.fields().map(|(n, v)| format!("{n} {}", inner(v))).collect();
            format!("{} with {}", r.ty(), join_english(&items))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(xs: &[i64]) -> Value {
        Value::list(xs.iter().map(|&i| Value::Int(i)).collect())
    }

    #[test]
    fn text_forms_follow_the_spec() {
        assert_eq!(text_form(&Value::Dec(3.0)), "3.0");
        assert_eq!(text_form(&Value::Dec(0.1 + 0.2)), "0.30000000000000004");
        assert_eq!(text_form(&Value::Dec(1e21)), "1e21");
        assert_eq!(text_form(&Value::Single(0.1)), "0.1");
        assert_eq!(text_form(&Value::Single(0.1 * 3.0)), "0.3");
        assert_eq!(text_form(&Value::Single(f32::INFINITY)), "infinity");
        assert_eq!(text_form(&ints(&[1, 2, 3])), "list of 1, 2 and 3");
        assert_eq!(text_form(&ints(&[])), "empty list");
        assert_eq!(text_form(&Value::list(vec![Value::text("Ada")])), "list of \"Ada\"");
        assert_eq!(text_form(&Value::list(vec![ints(&[1, 2]), ints(&[3])])), "list of (list of 1 and 2) and (list of 3)");
    }

    #[test]
    fn equality_is_structural() {
        assert_eq!(ints(&[1, 2]), ints(&[1, 2]));
        assert_ne!(ints(&[1, 2]), ints(&[2, 1]));
        assert_eq!(Value::Int(2), Value::Dec(2.0));
        let set = |xs: &[i64]| Value::Set(Rc::new(xs.iter().map(|&i| Value::Int(i)).collect()));
        assert_eq!(set(&[1, 2]), set(&[2, 1]));
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{Value, PAYLOAD_OFFSET, VALUE_SIZE};

    fn payload<T: Copy>(v: &Value) -> T {
        let base = std::ptr::from_ref(v).cast::<u8>();
        // SAFETY: `Value` is `repr(C, u8)`, so every variant's payload starts at
        // PAYLOAD_OFFSET; the caller reads the type the variant holds.
        unsafe { base.add(PAYLOAD_OFFSET as usize).cast::<T>().read() }
    }

    #[test]
    fn numbers_and_booleans_sit_at_the_payload_offset() {
        assert_eq!(payload::<f64>(&Value::Dec(1.5)), 1.5);
        assert_eq!(payload::<i64>(&Value::Int(-7)), -7);
        assert_eq!(payload::<u8>(&Value::Bool(true)), 1);
        assert_eq!(VALUE_SIZE, 24);
    }
}
