//! Working out expressions (spec/02-grammar.md §2.3).

use std::rc::Rc;

use super::ops;
use super::place::{coerce, no_item_message, no_key_message};
use super::value::{text_form, Fields, RecordShape, RecordValue, Value};
use super::{at, failure, Interpreter, Interrupt, R};
use crate::ast::{BinOp, EmptyKind, Expr, ExprKind, Ident, TextSeg, Type};
use crate::token::Span;

/// A field to fill in: its name, its type and its default.
type FieldDef<'p> = (&'p str, &'p Type, Option<&'p Expr>);

/// `item N of X`.
pub(crate) fn item_of(container: &Value, index: &Value) -> Result<Value, String> {
    match container {
        Value::List(xs) => match index {
            Value::Int(i) if *i >= 1 && (*i as usize) <= xs.len() => Ok(xs[*i as usize - 1].clone()),
            _ => Err(no_item_message(index, xs.len())),
        },
        Value::Map(m) => m.iter().find(|(k, _)| k == index).map(|(_, v)| v.clone()).ok_or_else(|| no_key_message(index)),
        Value::Text(t) => {
            let len = t.chars().count();
            match index {
                Value::Int(i) if *i >= 1 && (*i as usize) <= len => {
                    Ok(Value::text(t.chars().nth(*i as usize - 1).map(String::from).unwrap_or_default()))
                }
                _ => Err(no_item_message(index, len).replace("the list has", "the text has").replace("items.", "characters.")),
            }
        }
        other => Err(format!("I can't take an item of {}.", other.describe())),
    }
}

/// `name of X` and `X's name`.
pub(crate) fn field_of(value: &Value, name: &str) -> Result<Value, String> {
    match value {
        Value::Record(r) => r.field(name).cloned().ok_or_else(|| format!("{} has no field `{name}`.", r.ty())),
        other => Err(format!("`{name} of …` needs a record, but this is {}.", other.describe())),
    }
}

/// `X is T` (a type test).
pub(crate) fn is_type(value: &Value, ty: &Type) -> bool {
    match (ty, value) {
        (Type::OrNothing(inner), _) => matches!(value, Value::Nothing) || is_type(value, inner),
        (Type::List(_), Value::List(_)) | (Type::Set(_), Value::Set(_)) | (Type::Map(..), Value::Map(_)) => true,
        (Type::Named { name, .. }, _) => match (name.as_str(), value) {
            ("Integer", Value::Int(_)) | ("Decimal", Value::Dec(_)) | ("Text", Value::Text(_)) => true,
            ("Boolean", Value::Bool(_)) | ("Nothing", Value::Nothing) => true,
            (_, Value::Record(r)) => r.ty() == *name || r.choice() == Some(name),
            _ => false,
        },
        _ => false,
    }
}

impl<'p> Interpreter<'p> {
    /// A number literal, as a Single where the checker made it one.
    fn literal(&self, v: Value, span: Span) -> Value {
        let at = (span.start, span.end);
        if self.literals.singles.contains(&at) {
            return Value::Single(v.as_f32().unwrap_or(f32::NAN));
        }
        if self.literals.decimals.contains(&at) {
            return Value::Dec(v.as_f64().unwrap_or(f64::NAN));
        }
        v
    }

    pub(crate) fn eval(&mut self, e: &'p Expr) -> R<Value> {
        let span = e.span;
        Ok(match &e.kind {
            ExprKind::Integer(t) => self.literal(at(parse_integer(t), span)?, span),
            ExprKind::Decimal(t) => self.literal(Value::Dec(t.parse().unwrap_or(f64::NAN)), span),
            ExprKind::Text(segs) => self.eval_text(segs)?,
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Nothing => Value::Nothing,
            ExprKind::Name(n) => self.lookup(n, span)?,
            ExprKind::List(xs) => Value::list(self.eval_all(xs)?),
            ExprKind::Set(xs) => {
                let mut unique: Vec<Value> = Vec::new();
                for v in self.eval_all(xs)? {
                    if !unique.contains(&v) {
                        unique.push(v);
                    }
                }
                Value::Set(Rc::new(unique))
            }
            ExprKind::Map(entries) => self.eval_map(entries)?,
            ExprKind::Empty(kind) => match kind {
                EmptyKind::List(_) => Value::list(Vec::new()),
                EmptyKind::Set(_) => Value::Set(Rc::new(Vec::new())),
                EmptyKind::Map(_) => Value::Map(Rc::new(Vec::new())),
            },
            ExprKind::New { ty, fields } => self.construct(ty, fields, span)?,
            ExprKind::Item { index, of } => {
                let container = self.eval(of)?;
                let index = self.eval(index)?;
                at(item_of(&container, &index), span)?
            }
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => {
                let value = self.eval(of)?;
                at(field_of(&value, &name.name), span)?
            }
            ExprKind::Call(call) => self.call(call, None, span)?,
            ExprKind::Predicate { subject, call, negated } => {
                let subject = self.eval(subject)?;
                match self.call(call, Some(subject), span)? {
                    Value::Bool(b) => Value::Bool(b != *negated),
                    other => return Err(failure(format!("A predicate gave back {} instead of true or false.", other.describe()), span)),
                }
            }
            _ => return self.eval_operator(e),
        })
    }

    fn eval_operator(&mut self, e: &'p Expr) -> R<Value> {
        let span = e.span;
        Ok(match &e.kind {
            ExprKind::Neg(x) => at(ops::negate(&self.eval(x)?), span)?,
            ExprKind::Not(x) => Value::Bool(!self.condition(x)?),
            ExprKind::Binary { op: BinOp::And, left, right } => Value::Bool(self.condition(left)? && self.condition(right)?),
            ExprKind::Binary { op: BinOp::Or, left, right } => Value::Bool(self.condition(left)? || self.condition(right)?),
            ExprKind::Binary { op: BinOp::Concat, left, right } => {
                let l = self.eval(left)?;
                ops::concat(&l, &self.eval(right)?)
            }
            ExprKind::Binary { op, left, right } => {
                let l = self.eval(left)?;
                at(ops::arithmetic(*op, &l, &self.eval(right)?), span)?
            }
            ExprKind::Compare { op, left, right } => {
                let l = self.eval(left)?;
                at(ops::comparison(*op, &l, &self.eval(right)?), span)?
            }
            ExprKind::IsType { value, ty, negated } => Value::Bool(is_type(&self.eval(value)?, ty) != *negated),
            ExprKind::IsNothing { value, negated } => Value::Bool(matches!(self.eval(value)?, Value::Nothing) != *negated),
            ExprKind::Contains { container, element, negated } => {
                let c = self.eval(container)?;
                Value::Bool(at(ops::contains(&c, &self.eval(element)?), span)? != *negated)
            }
            ExprKind::As { value, ty } => at(ops::convert(&self.eval(value)?, ty), span)?,
            // `E or else D`: D when E fails or is nothing (spec/06-errors.md §6.1).
            ExprKind::OrElse { value, fallback } => match self.eval(value) {
                Ok(Value::Nothing) | Err(Interrupt::Fail(_)) => self.eval(fallback)?,
                other => other?,
            },
            _ => unreachable!("other expressions are handled by `eval`"),
        })
    }

    fn eval_all(&mut self, xs: &'p [Expr]) -> R<Vec<Value>> {
        xs.iter().map(|x| self.eval(x)).collect()
    }

    fn eval_text(&mut self, segs: &'p [TextSeg]) -> R<Value> {
        let mut text = String::new();
        for seg in segs {
            match seg {
                TextSeg::Lit(s) => text.push_str(s),
                TextSeg::Expr(e) => text.push_str(&text_form(&self.eval(e)?)),
            }
        }
        Ok(Value::text(text))
    }

    fn eval_map(&mut self, entries: &'p [(Expr, Expr)]) -> R<Value> {
        let mut map: Vec<(Value, Value)> = Vec::new();
        for (k, v) in entries {
            let (key, value) = (self.eval(k)?, self.eval(v)?);
            match map.iter_mut().find(|(existing, _)| *existing == key) {
                Some(entry) => entry.1 = value,
                None => map.push((key, value)),
            }
        }
        Ok(Value::Map(Rc::new(map)))
    }

    /// A variable, or a plain choice option such as `red`.
    fn lookup(&self, name: &str, span: Span) -> R<Value> {
        if let Some(var) = self.env.get(name) {
            return Ok(var.value.clone());
        }
        match self.options.get(name) {
            Some(info) if info.fields.is_none() => {
                let shape = RecordShape { ty: name.to_string(), choice: Some(info.choice.to_string()), fields: Vec::new() };
                Ok(Value::Record(Rc::new(RecordValue { shape: Rc::new(shape), values: Fields::new() })))
            }
            _ => Err(failure(format!("I don't know anything called `{name}`."), span)),
        }
    }

    /// The shared shape of a record type or choice option.
    fn shape_of(&mut self, name: &str, choice: Option<String>, fields: Vec<String>) -> Rc<RecordShape> {
        let shape = self.shapes.entry(name.to_string()).or_insert_with(|| Rc::new(RecordShape { ty: name.to_string(), choice, fields }));
        Rc::clone(shape)
    }

    /// `new T with field value …` for a record or a choice option with fields (spec §4.9).
    fn construct(&mut self, ty: &'p Ident, given: &'p [(Ident, Expr)], span: Span) -> R<Value> {
        let name = ty.name.as_str();
        let (choice, defs): (Option<String>, Vec<FieldDef<'p>>) =
            if let Some(record) = self.records.get(name) {
                (None, record.fields.iter().map(|f| (f.name.name.as_str(), &f.ty, f.default.as_ref())).collect())
            } else if let Some(fields) = self.options.get(name).and_then(|o| o.fields.map(|f| (o.choice, f))) {
                (Some(fields.0.to_string()), fields.1.iter().map(|(n, t)| (n.name.as_str(), t, None)).collect())
            } else {
                return Err(failure(format!("I don't know a type called `{name}` that has fields."), ty.span));
            };
        for (i, (field, _)) in given.iter().enumerate() {
            if !defs.iter().any(|(n, _, _)| *n == field.name) {
                return Err(failure(format!("A {name} has no field `{}`.", field.name), field.span));
            }
            if given[..i].iter().any(|(f, _)| f.name == field.name) {
                return Err(failure(format!("The field `{}` is given twice.", field.name), field.span));
            }
        }
        let mut values = Vec::with_capacity(defs.len());
        let names: Vec<String> = defs.iter().map(|(n, _, _)| n.to_string()).collect();
        for (field, field_ty, default) in defs {
            let expr = match given.iter().find(|(f, _)| f.name == field) {
                Some((_, e)) => e,
                None => default.ok_or_else(|| failure(format!("A new {name} needs a `{field}`."), span))?,
            };
            let value = self.eval(expr)?;
            let value = if matches!(field_ty, Type::Named { name, .. } if name == "Decimal") {
                coerce(&Value::Dec(0.0), value)
            } else {
                value
            };
            values.push(value);
        }
        let shape = self.shape_of(name, choice, names);
        Ok(Value::Record(Rc::new(RecordValue { shape, values: Fields::from_vec(values) })))
    }
}

fn parse_integer(text: &str) -> Result<Value, String> {
    let lower = text.to_ascii_lowercase();
    let parsed = if let Some(hex) = lower.strip_prefix("0x") {
        i64::from_str_radix(hex, 16)
    } else if let Some(bin) = lower.strip_prefix("0b") {
        i64::from_str_radix(bin, 2)
    } else {
        lower.parse()
    };
    parsed.map(Value::Int).map_err(|_| format!("{text} is too big for an Integer."))
}
