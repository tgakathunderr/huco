//! The built-in phrases of the `json` module (`src/stdlib/json.huco`): reading
//! JSON into `Json` values, and writing any value as JSON.

use std::fmt::Write as _;
use std::rc::Rc;

use super::value::{RecordShape, RecordValue, Value};

/// The JSON phrases; `None` for any other.
pub(crate) fn phrases(name: &str, a: &[Value]) -> Option<Result<Value, String>> {
    match (name, a.first()) {
        ("json from _", Some(Value::Text(t))) => Some(parse(t)),
        ("json text of _", Some(v)) => Some(Ok(Value::text(encode(v)))),
        _ => None,
    }
}

/// The longest JSON text `json from` reads. Each JSON value becomes a record,
/// many times the size of its text, so a limit keeps a request from using up memory.
const MAX_JSON: usize = 4 * 1024 * 1024;

/// Reads JSON text as a `Json` value.
pub fn parse(text: &str) -> Result<Value, String> {
    if text.len() > MAX_JSON {
        return Err(format!("This JSON text is {} bytes long; `json from` reads at most {MAX_JSON}.", text.len()));
    }
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("This is not valid JSON: {e}."))?;
    Ok(convert(parsed))
}

fn option(name: &str, field: Option<(&str, Value)>) -> Value {
    let (fields, values) = match field {
        Some((f, v)) => (vec![f.to_string()], std::iter::once(v).collect()),
        None => (Vec::new(), Default::default()),
    };
    let shape = Rc::new(RecordShape { ty: name.to_string(), choice: Some("Json".to_string()), fields });
    Value::Record(Rc::new(RecordValue { shape, values }))
}

fn convert(v: serde_json::Value) -> Value {
    use serde_json::Value as J;
    match v {
        J::Null => option("JsonNull", None),
        J::Bool(b) => option("JsonBoolean", Some(("truth", Value::Bool(b)))),
        J::Number(n) => option("JsonNumber", Some(("amount", Value::Dec(n.as_f64().unwrap_or(f64::NAN))))),
        J::String(s) => option("JsonText", Some(("words", Value::text(s)))),
        J::Array(xs) => option("JsonList", Some(("entries", Value::List(Rc::new(xs.into_iter().map(convert).collect()))))),
        J::Object(m) => {
            let members = m.into_iter().map(|(k, v)| (Value::text(k), convert(v))).collect();
            option("JsonObject", Some(("members", Value::Map(Rc::new(members)))))
        }
    }
}

/// Any value as JSON text: a `Json` value as itself, a record as an object of its
/// fields (a choice option with `"kind"`, its name, first), lists and sets as
/// arrays, maps as objects (keys as text), nothing as null.
pub fn encode(v: &Value) -> String {
    let mut out = String::new();
    write(v, &mut out);
    out
}

fn write(v: &Value, out: &mut String) {
    match v {
        Value::Nothing => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Dec(d) => number(f64::to_string(d), d.is_finite(), out),
        Value::Single(s) => number(f32::to_string(s), s.is_finite(), out),
        Value::Text(t) => string(t, out),
        Value::List(xs) | Value::Set(xs) => array(xs.iter(), out),
        Value::Map(pairs) => object(pairs.iter().map(|(k, v)| (key(k), v)), out),
        Value::Record(r) if r.choice() == Some("Json") => match (r.ty(), r.values.first()) {
            ("JsonNull", _) | (_, None) => out.push_str("null"),
            (_, Some(inner)) => write(inner, out),
        },
        Value::Record(r) => {
            let kind = r.choice().map(|_| Value::text(r.ty()));
            let fields = r.shape.fields.iter().map(String::as_str).zip(r.values.iter());
            object(kind.iter().map(|k| ("kind".to_string(), k)).chain(fields.map(|(n, v)| (n.to_string(), v))), out);
        }
    }
}

fn number(text: String, finite: bool, out: &mut String) {
    out.push_str(if finite { &text } else { "null" });
}

fn key(k: &Value) -> String {
    match k {
        Value::Text(t) => t.to_string(),
        other => super::value::text_form(other),
    }
}

fn array<'v>(items: impl Iterator<Item = &'v Value>, out: &mut String) {
    out.push('[');
    for (i, x) in items.enumerate() {
        if i > 0 {
            out.push(',');
        }
        write(x, out);
    }
    out.push(']');
}

fn object<'v>(members: impl Iterator<Item = (String, &'v Value)>, out: &mut String) {
    out.push('{');
    for (i, (k, v)) in members.enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(&k, out);
        out.push(':');
        write(v, out);
    }
    out.push('}');
}

fn string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_through_json_values() {
        let text = r#"{"name":"Ann \"A\"","age":36,"tags":["x",true,null],"nested":{"ok":false},"ratio":0.5}"#;
        let v = parse(text).expect("valid");
        assert_eq!(encode(&v), text);
    }

    #[test]
    fn records_lists_and_maps_become_json() {
        let shape = Rc::new(RecordShape { ty: "Point".into(), choice: None, fields: vec!["x".into(), "label".into()] });
        let point = Value::Record(Rc::new(RecordValue { shape, values: [Value::Int(1), Value::text("a\nb")].into_iter().collect() }));
        let map = Value::Map(Rc::new(vec![(Value::Int(1), Value::Dec(2.5)), (Value::text("k"), Value::Nothing)]));
        let list = Value::List(Rc::new(vec![point, map, Value::Single(0.1), Value::Dec(f64::NAN)]));
        assert_eq!(encode(&list), r#"[{"x":1,"label":"a\nb"},{"1":2.5,"k":null},0.1,null]"#);
    }

    #[test]
    fn invalid_json_is_a_failure() {
        let message = parse("{oops").expect_err("invalid");
        assert!(message.starts_with("This is not valid JSON"), "{message}");
    }
}
