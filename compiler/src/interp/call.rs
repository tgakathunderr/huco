//! Calling phrases (spec/03-phrases.md §3.6, §3.7).

use super::place::Path;
use super::value::Value;
use super::{failure, Flow, Interpreter, MAX_CALL_DEPTH, R};
use crate::ast::{Call, PatPart, PhraseKind, PhraseSig, Type};
use crate::token::Span;

/// Whether a value fits a slot type. With `promote`, a whole number fits a Decimal slot.
fn accepts(value: &Value, ty: &Type, promote: bool, interp: &Interpreter) -> bool {
    let all = |xs: &[Value], t: &Type| xs.iter().all(|x| accepts(x, t, promote, interp));
    match (ty, value) {
        (Type::Any(_), _) => true,
        (Type::OrNothing(inner), _) => matches!(value, Value::Nothing) || accepts(value, inner, promote, interp),
        (Type::List(t), Value::List(xs)) | (Type::Set(t), Value::Set(xs)) => all(xs, t),
        (Type::Map(k, v), Value::Map(m)) => m.iter().all(|(key, val)| accepts(key, k, promote, interp) && accepts(val, v, promote, interp)),
        (Type::Named { name, .. }, _) => match (name.as_str(), value) {
            ("Integer", Value::Int(_)) | ("Decimal", Value::Dec(_)) | ("Text", Value::Text(_)) => true,
            ("Boolean", Value::Bool(_)) | ("Nothing", Value::Nothing) => true,
            ("Decimal", Value::Int(_)) => promote,
            ("Integer" | "Decimal" | "Text" | "Boolean" | "Nothing", _) => false,
            (_, Value::Record(r)) if interp.is_user_type(name) => r.ty == *name || r.choice.as_deref() == Some(name),
            // Anything else is a type variable such as `T`.
            _ => !interp.is_user_type(name),
        },
        _ => false,
    }
}

/// Turns whole numbers into Decimals where the slot type asks for Decimals.
fn promote(value: Value, ty: &Type) -> Value {
    match (ty, value) {
        (Type::Named { name, .. }, Value::Int(i)) if name == "Decimal" => Value::Dec(i as f64),
        (Type::OrNothing(inner), v) => promote(v, inner),
        (Type::List(t), Value::List(xs)) => Value::list(xs.iter().map(|x| promote(x.clone(), t)).collect()),
        (_, v) => v,
    }
}

fn slots(sig: &PhraseSig) -> Vec<(&str, &Type, bool)> {
    sig.parts
        .iter()
        .filter_map(|p| match p {
            PatPart::Slot { name, ty, changing } => Some((name.name.as_str(), ty, *changing)),
            PatPart::Word(_) => None,
        })
        .collect()
}

impl<'p> Interpreter<'p> {
    pub(crate) fn is_user_type(&self, name: &str) -> bool {
        self.records.contains_key(name) || self.options.values().any(|o| o.choice == name) || self.options.contains_key(name)
    }

    /// Calls a phrase. `subject` is the value before a suffix predicate (`n` in `n is even`).
    pub(crate) fn call(&mut self, call: &'p Call, subject: Option<Value>, span: Span) -> R<Value> {
        let tables = self.tables;
        let first = &tables.phrases[call.phrases[0]];
        let slot_list = slots(first);
        let offset = usize::from(subject.is_some());
        let mut args: Vec<Value> = subject.into_iter().collect();
        let mut places: Vec<(usize, Path)> = Vec::new();
        for (i, expr) in call.args.iter().enumerate() {
            let changing = slot_list.get(i + offset).is_some_and(|s| s.2);
            if !changing {
                args.push(self.eval(expr)?);
                continue;
            }
            let Some(path) = self.path_of_expr(expr) else {
                return Err(failure(
                    format!("`{}` changes this input, so give it a variable or an item of one, not a value.", first.display()),
                    expr.span,
                ));
            };
            let path = path?;
            args.push(self.read_path(&path, expr.span)?);
            places.push((i + offset, path));
        }
        let id = self.choose_overload(&call.phrases, &mut args, span)?;
        let result = if id < tables.prelude_count {
            super::builtins::call_builtin(self, &tables.phrases[id].call_text(), &mut args, span)
        } else {
            self.call_user(id, &mut args, span)
        };
        // A `changing` input passes its new value back, even when the phrase failed.
        for (i, path) in places {
            let value = std::mem::replace(&mut args[i], Value::Nothing);
            if let Err(e) = self.write_path(&path, value, span) {
                return Err(result.err().unwrap_or(e));
            }
        }
        result
    }

    /// Picks the overload whose slot types fit the arguments (spec §3.6).
    fn choose_overload(&self, candidates: &[usize], args: &mut [Value], span: Span) -> R<usize> {
        let tables = self.tables;
        let fits = |id: usize, promote: bool| {
            let s = slots(&tables.phrases[id]);
            s.len() == args.len() && s.iter().zip(args.iter()).all(|((_, ty, _), v)| accepts(v, ty, promote, self))
        };
        let chosen = candidates.iter().copied().find(|&id| fits(id, false)).or_else(|| candidates.iter().copied().find(|&id| fits(id, true)));
        let Some(id) = chosen else {
            let given: Vec<String> = args.iter().map(Value::describe).collect();
            let forms: Vec<String> = candidates.iter().map(|&i| format!("`{}`", tables.phrases[i].display())).collect();
            return Err(failure(
                format!("This phrase was given {}, but it is written {}.", given.join(" and "), forms.join(" or ")),
                span,
            ));
        };
        for ((_, ty, _), arg) in slots(&tables.phrases[id]).iter().zip(args.iter_mut()) {
            *arg = promote(std::mem::replace(arg, Value::Nothing), ty);
        }
        Ok(id)
    }

    fn call_user(&mut self, id: usize, args: &mut [Value], span: Span) -> R<Value> {
        let Some(&def) = self.phrases.get(&id) else {
            return Err(failure("This phrase has no definition.", span));
        };
        if self.depth >= MAX_CALL_DEPTH {
            return Err(failure(format!("Phrases called each other too deeply (more than {MAX_CALL_DEPTH} calls at once)."), span));
        }
        let sig = &def.sig;
        let slot_list = slots(sig);
        let saved = self.env.enter_frame();
        for ((name, _, changing), value) in slot_list.iter().zip(args.iter()) {
            self.env.define(name, value.clone(), !changing);
        }
        self.depth += 1;
        let result = self.exec_stmts(&def.body);
        self.depth -= 1;
        for ((name, _, changing), arg) in slot_list.iter().zip(args.iter_mut()) {
            if *changing {
                if let Some(var) = self.env.get(name) {
                    *arg = var.value.clone();
                }
            }
        }
        self.env.leave_frame(saved);
        self.phrase_result(sig, result?, span)
    }

    fn phrase_result(&self, sig: &PhraseSig, flow: Flow, span: Span) -> R<Value> {
        let name = sig.display();
        match (sig.kind, flow) {
            (_, Flow::Stop | Flow::Skip) => Err(failure("`stop` and `skip` only work inside a loop.", span)),
            (PhraseKind::Statement, _) => Ok(Value::Nothing),
            (_, Flow::Next | Flow::Return(None)) => {
                Err(failure(format!("The phrase `{name}` finished without giving back a value."), span))
            }
            (PhraseKind::Value, Flow::Return(Some(v))) => Ok(match &sig.giving {
                Some(ty) => promote(v, ty),
                None => v,
            }),
            (PhraseKind::Predicate, Flow::Return(Some(v @ Value::Bool(_)))) => Ok(v),
            (PhraseKind::Predicate, Flow::Return(Some(v))) => Err(failure(
                format!("The predicate `{name}` must give back true or false, but gave back {}.", v.describe()),
                span,
            )),
        }
    }
}
