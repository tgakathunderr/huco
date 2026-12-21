//! Operators and conversions (spec/02-grammar.md "Operator meaning", spec/04-types.md §4.5, §4.10).
//!
//! These are plain functions returning `Err(message)`; the caller adds the location.
//!
//! The spec decides flexible number literals during type inference. Until the type
//! checker exists, the interpreter approximates that at runtime: when an Integer meets
//! a Decimal in arithmetic, the Integer is treated as a Decimal.

use super::value::{compare, quote, text_form, Value};
use crate::ast::{BinOp, CmpOp, Type};

pub type OpResult = Result<Value, String>;

pub const TOO_BIG: &str = "This number got too big for an Integer.";
pub const DIVIDE_BY_ZERO: &str = "Cannot divide by zero.";

fn op_word(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "plus",
        BinOp::Sub => "minus",
        BinOp::Mul => "times",
        BinOp::Div => "divided by",
        BinOp::Concat => "followed by",
        BinOp::And => "and",
        BinOp::Or => "or",
    }
}

/// `plus`, `minus`, `times` and `divided by`.
pub fn arithmetic(op: BinOp, a: &Value, b: &Value) -> OpResult {
    if op == BinOp::Div {
        return divide(a, b);
    }
    if matches!(a, Value::Single(_)) || matches!(b, Value::Single(_)) {
        return single_arithmetic(op, a, b);
    }
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        let result = match op {
            BinOp::Add => x.checked_add(*y),
            BinOp::Sub => x.checked_sub(*y),
            _ => x.checked_mul(*y),
        };
        return result.map(Value::Int).ok_or_else(|| TOO_BIG.to_string());
    }
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => Ok(Value::Dec(match op {
            BinOp::Add => x + y,
            BinOp::Sub => x - y,
            _ => x * y,
        })),
        _ => Err(format!("`{}` needs two numbers, but got {} and {}.", op_word(op), a.describe(), b.describe())),
    }
}

/// Arithmetic with a Single: the other side (a literal) becomes a Single, and the
/// result is rounded to a Single. Each operation is done on 64-bit decimals and
/// then rounded, which gives exactly the 32-bit result (64 bits are more than
/// twice as precise), the same as native code and the graphics card.
fn single_arithmetic(op: BinOp, a: &Value, b: &Value) -> OpResult {
    let (Some(x), Some(y)) = (a.as_f32(), b.as_f32()) else {
        return Err(format!("`{}` needs two numbers, but got {} and {}.", op_word(op), a.describe(), b.describe()));
    };
    let (x, y) = (f64::from(x), f64::from(y));
    let result = match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        _ if y == 0.0 => return Err(DIVIDE_BY_ZERO.into()),
        _ => x / y,
    };
    Ok(Value::Single(result as f32))
}

/// Division gives a Decimal (spec §4.3), or a Single when a Single is divided.
pub fn divide(a: &Value, b: &Value) -> OpResult {
    if matches!(a, Value::Single(_)) || matches!(b, Value::Single(_)) {
        return single_arithmetic(BinOp::Div, a, b);
    }
    match (a.as_f64(), b.as_f64()) {
        (Some(_), Some(0.0)) => Err(DIVIDE_BY_ZERO.into()),
        (Some(x), Some(y)) => Ok(Value::Dec(x / y)),
        _ => Err(format!("`divided by` needs two numbers, but got {} and {}.", a.describe(), b.describe())),
    }
}

pub fn negate(v: &Value) -> OpResult {
    match v {
        Value::Int(i) => i.checked_neg().map(Value::Int).ok_or_else(|| TOO_BIG.to_string()),
        Value::Dec(d) => Ok(Value::Dec(-d)),
        Value::Single(s) => Ok(Value::Single(-s)),
        other => Err(format!("Only a number can be made negative, but this is {}.", other.describe())),
    }
}

pub fn concat(a: &Value, b: &Value) -> Value {
    Value::text(text_form(a) + &text_form(b))
}

pub fn comparison(op: CmpOp, a: &Value, b: &Value) -> OpResult {
    let result = match op {
        CmpOp::Eq => a == b,
        CmpOp::Ne => a != b,
        _ => {
            let Some(order) = compare(a, b) else {
                return Err(format!("I can't put {} and {} in order.", a.describe(), b.describe()));
            };
            match op {
                CmpOp::Lt => order.is_lt(),
                CmpOp::Gt => order.is_gt(),
                CmpOp::Le => order.is_le(),
                _ => order.is_ge(),
            }
        }
    };
    Ok(Value::Bool(result))
}

pub fn contains(container: &Value, element: &Value) -> Result<bool, String> {
    match (container, element) {
        (Value::List(xs) | Value::Set(xs), _) => Ok(xs.contains(element)),
        (Value::Map(m), _) => Ok(m.iter().any(|(k, _)| k == element)),
        (Value::Text(t), Value::Text(part)) => Ok(t.contains(&**part)),
        _ => Err(format!("I can't look for {} inside {}.", element.describe(), container.describe())),
    }
}

/// `value as T` (spec §4.5).
pub fn convert(v: &Value, ty: &Type) -> OpResult {
    let name = match ty {
        Type::OrNothing(inner) => {
            return if matches!(v, Value::Nothing) { Ok(Value::Nothing) } else { convert(v, inner) };
        }
        Type::Named { name, .. } => name.as_str(),
        _ => return Err(format!("A value can't be turned into a {ty} with `as`.")),
    };
    match (name, v) {
        ("Text", _) => Ok(Value::text(text_form(v))),
        ("Integer", Value::Int(_)) | ("Decimal", Value::Dec(_)) | ("Boolean", Value::Bool(_)) | ("Single", Value::Single(_)) => {
            Ok(v.clone())
        }
        ("Integer", Value::Dec(d)) => decimal_to_integer(*d),
        ("Integer", Value::Single(s)) => decimal_to_integer(f64::from(*s)),
        ("Decimal", Value::Single(s)) => Ok(Value::Dec(f64::from(*s))),
        ("Single", Value::Int(_) | Value::Dec(_)) => Ok(Value::Single(v.as_f32().unwrap_or(f32::NAN))),
        ("Single", Value::Text(_)) => convert(v, &Type::Named { name: "Decimal".into(), args: vec![] })
            .map(|d| Value::Single(d.as_f32().unwrap_or(f32::NAN)))
            .map_err(|_| format!("{} is not a number, so it can't be turned into a Single.", quote(&text_form(v)))),
        ("Integer", Value::Text(t)) => t
            .trim()
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("{} is not a whole number, so it can't be turned into an Integer.", quote(t))),
        ("Decimal", Value::Int(i)) => Ok(Value::Dec(*i as f64)),
        ("Decimal", Value::Text(t)) => {
            let s = t.trim();
            match s.parse::<f64>() {
                Ok(d) if s.chars().any(|c| c.is_ascii_digit()) => Ok(Value::Dec(d)),
                _ => Err(format!("{} is not a number, so it can't be turned into a Decimal.", quote(t))),
            }
        }
        _ => Err(format!("{} can't be turned into {} with `as`.", v.describe(), article(name))),
    }
}

/// Truncates toward zero; fails when the result doesn't fit (spec §4.5).
pub fn decimal_to_integer(d: f64) -> OpResult {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
    let t = d.trunc();
    if t.is_finite() && (-LIMIT..LIMIT).contains(&t) {
        Ok(Value::Int(t as i64))
    } else {
        Err(format!("{} is too big (or not a number) to turn into an Integer.", super::value::format_decimal(d)))
    }
}

fn article(name: &str) -> String {
    let vowel = name.starts_with(['A', 'E', 'I', 'O', 'U']);
    format!("{} {name}", if vowel { "an" } else { "a" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &str) -> Type {
        Type::Named { name: n.into(), args: vec![] }
    }

    #[test]
    fn integer_overflow_fails() {
        assert_eq!(arithmetic(BinOp::Add, &Value::Int(i64::MAX), &Value::Int(1)), Err(TOO_BIG.into()));
    }

    #[test]
    fn division_gives_decimal_and_rejects_zero() {
        assert_eq!(divide(&Value::Int(7), &Value::Int(2)), Ok(Value::Dec(3.5)));
        assert_eq!(divide(&Value::Int(7), &Value::Int(0)), Err(DIVIDE_BY_ZERO.into()));
    }

    #[test]
    fn singles_round_every_operation_to_32_bits() {
        let tenth = convert(&Value::Dec(0.1), &named("Single")).unwrap_or(Value::Nothing);
        let three = arithmetic(BinOp::Mul, &tenth, &Value::Int(3));
        assert_eq!(three, Ok(Value::Single(0.1f32 * 3.0)));
        assert_eq!(divide(&Value::Single(1.0), &Value::Single(3.0)), Ok(Value::Single(1.0f32 / 3.0)));
        assert_eq!(divide(&Value::Single(1.0), &Value::Dec(0.0)), Err(DIVIDE_BY_ZERO.into()));
        assert_eq!(convert(&Value::Single(2.5), &named("Decimal")), Ok(Value::Dec(2.5)));
        assert_eq!(convert(&Value::text("0.5"), &named("Single")), Ok(Value::Single(0.5)));
    }

    #[test]
    fn conversions() {
        assert_eq!(convert(&Value::text(" 42 "), &named("Integer")), Ok(Value::Int(42)));
        assert_eq!(convert(&Value::Dec(-2.7), &named("Integer")), Ok(Value::Int(-2)));
        assert_eq!(convert(&Value::Int(3), &named("Text")), Ok(Value::text("3")));
        let err = convert(&Value::text("twelve"), &named("Integer")).unwrap_err();
        assert_eq!(err, "\"twelve\" is not a whole number, so it can't be turned into an Integer.");
        assert!(convert(&Value::text("nan"), &named("Decimal")).is_err());
        assert!(convert(&Value::Bool(true), &named("Integer")).is_err());
    }
}
