//! Running statements (spec/02-grammar.md §2.4).

use std::rc::Rc;

use super::ops::{arithmetic, divide};
use super::place::no_item_message;
use super::value::{text_form, Value};
use super::{at, failure, Flow, Interpreter, Interrupt, R};
use crate::ast::{BinOp, Block, Case, CasePattern, Expr, ExprKind, Ident, Place, Stmt, StmtKind};
use crate::token::Span;

/// Leaving one loop iteration: carry on, or leave the loop with this flow.
type Iteration = Option<Flow>;

impl<'p> Interpreter<'p> {
    /// Runs statements in the current block, stopping at `return`, `stop` or `skip`.
    pub(crate) fn exec_stmts(&mut self, block: &'p Block) -> R<Flow> {
        for stmt in block {
            match self.exec_stmt(stmt)? {
                Flow::Next => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Next)
    }

    /// Runs a block in a new scope that starts with the given fixed variables.
    pub(crate) fn scoped(&mut self, block: &'p Block, vars: Vec<(&str, Value)>) -> R<Flow> {
        self.env.push_scope();
        for (name, value) in vars {
            self.env.define(name, value, true);
        }
        let result = self.exec_stmts(block);
        self.env.pop_scope();
        result
    }

    fn iteration(&mut self, body: &'p Block, vars: Vec<(&str, Value)>) -> R<Iteration> {
        Ok(match self.scoped(body, vars)? {
            Flow::Next | Flow::Skip => None,
            Flow::Stop => Some(Flow::Next),
            ret @ Flow::Return(_) => Some(ret),
        })
    }

    pub(crate) fn exec_stmt(&mut self, stmt: &'p Stmt) -> R<Flow> {
        let span = stmt.span;
        match &stmt.kind {
            StmtKind::Set { place, value, .. } => {
                let value = self.eval(value)?;
                self.assign(place, value, span)?;
            }
            StmtKind::Let { name, value, .. } => self.exec_let(name, value)?,
            StmtKind::Add { value, target } => {
                let value = self.eval(value)?;
                self.update(target, span, |slot| add_into(slot, value))?;
            }
            StmtKind::Subtract { value, target } => self.update_number(target, BinOp::Sub, value, span)?,
            StmtKind::Multiply { target, by } => self.update_number(target, BinOp::Mul, by, span)?,
            StmtKind::Divide { target, by } => self.update_number(target, BinOp::Div, by, span)?,
            StmtKind::RemoveItem { index, from } => {
                let index = self.eval(index)?;
                self.update(from, span, |slot| remove_at(slot, &index))?;
            }
            StmtKind::Remove { value, from } => {
                let value = self.eval(value)?;
                self.update(from, span, |slot| remove_value(slot, &value))?;
            }
            StmtKind::Say(e) => self.print(e, true)?,
            StmtKind::Write(e) => self.print(e, false)?,
            StmtKind::Fail(e) => {
                let message = text_form(&self.eval(e)?);
                return Err(failure(message, span));
            }
            StmtKind::Return(e) => {
                let value = e.as_ref().map(|e| self.eval(e)).transpose()?;
                return Ok(Flow::Return(value));
            }
            StmtKind::Stop => return Ok(Flow::Stop),
            StmtKind::Skip => return Ok(Flow::Skip),
            StmtKind::Check(e) => self.exec_check(e)?,
            StmtKind::Call(call) => {
                self.call(call, None, span)?;
            }
            _ => return self.exec_compound(stmt),
        }
        Ok(Flow::Next)
    }

    /// Statements that contain blocks.
    fn exec_compound(&mut self, stmt: &'p Stmt) -> R<Flow> {
        match &stmt.kind {
            StmtKind::If { branches, otherwise } => {
                for branch in branches {
                    if self.condition(&branch.cond)? {
                        return self.scoped(&branch.body, Vec::new());
                    }
                }
                match otherwise {
                    Some(block) => self.scoped(block, Vec::new()),
                    None => Ok(Flow::Next),
                }
            }
            StmtKind::While { cond, body } => {
                while self.condition(cond)? {
                    if let Some(flow) = self.iteration(body, Vec::new())? {
                        return Ok(flow);
                    }
                }
                Ok(Flow::Next)
            }
            StmtKind::RepeatTimes { count, body } => self.exec_repeat(count, body),
            StmtKind::RepeatForever { body } => loop {
                if let Some(flow) = self.iteration(body, Vec::new())? {
                    return Ok(flow);
                }
            },
            StmtKind::ForEach { var, iter, position, body } => self.exec_for_each(var, iter, position.as_ref(), body),
            StmtKind::ForEachPair { key, value, iter, body } => self.exec_for_pairs(key, value, iter, body),
            StmtKind::ForRange { var, from, to, step, body } => self.exec_for_range(var, from, to, step.as_ref(), body),
            StmtKind::Depending { subject, cases, otherwise } => self.exec_depending(subject, cases, otherwise.as_ref()),
            StmtKind::Try { body, problem, handler } => match self.scoped(body, Vec::new()) {
                Err(Interrupt::Fail(f)) => {
                    let vars = problem.iter().map(|p| (p.name.as_str(), Value::text(f.message.as_str()))).collect();
                    self.scoped(handler, vars)
                }
                other => other,
            },
            StmtKind::Parallel(block) => self.exec_parallel(block),
            StmtKind::OnGpu(block) => self.exec_on_gpu(stmt, block),
            _ => unreachable!("simple statements are run by `exec_stmt`"),
        }
    }

    pub(crate) fn condition(&mut self, e: &'p Expr) -> R<bool> {
        match self.eval(e)? {
            Value::Bool(b) => Ok(b),
            other => Err(failure(format!("A condition must be true or false, but this is {}.", other.describe()), e.span)),
        }
    }

    fn exec_let(&mut self, name: &'p Ident, value: &'p Expr) -> R<()> {
        if self.env.get(&name.name).is_some() {
            return Err(failure(format!("`{}` already exists, so `let` can't make it again.", name.name), name.span));
        }
        let value = self.eval(value)?;
        self.env.define(&name.name, value, true);
        Ok(())
    }

    fn print(&mut self, e: &'p Expr, newline: bool) -> R<()> {
        let text = text_form(&self.eval(e)?);
        let written = if newline { writeln!(self.out, "{text}") } else { write!(self.out, "{text}") };
        written.map_err(|err| failure(format!("Could not write the output: {err}"), e.span))
    }

    /// Changes an existing place with `change`.
    fn update(&mut self, place: &'p Place, span: Span, change: impl FnOnce(&mut Value) -> Result<(), String>) -> R<()> {
        let path = self.path_of_place(place)?;
        self.modify(&path, span, false, change)
    }

    /// `subtract`, `multiply` and `divide`: numbers only.
    fn update_number(&mut self, place: &'p Place, op: BinOp, amount: &'p Expr, span: Span) -> R<()> {
        let amount = self.eval(amount)?;
        self.update(place, span, |slot| update_number(slot, op, &amount))
    }

    fn exec_check(&mut self, e: &'p Expr) -> R<()> {
        let source = self.source_of(e.span).to_string();
        if let ExprKind::Compare { op, left, right } = &e.kind {
            let (l, r) = (self.eval(left)?, self.eval(right)?);
            if at(super::ops::comparison(*op, &l, &r), e.span)? == Value::Bool(true) {
                return Ok(());
            }
            let details = format!("The left side is {} and the right side is {}.", show(&l), show(&r));
            return Err(failure(format!("This check failed: {source}\n{details}"), e.span));
        }
        if self.condition(e)? {
            return Ok(());
        }
        Err(failure(format!("This check failed: {source}"), e.span))
    }

    fn exec_repeat(&mut self, count: &'p Expr, body: &'p Block) -> R<Flow> {
        let times = match self.eval(count)? {
            Value::Int(n) => n,
            other => return Err(failure(format!("`repeat` needs a whole number, but this is {}.", other.describe()), count.span)),
        };
        for _ in 0..times.max(0) {
            if let Some(flow) = self.iteration(body, Vec::new())? {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn exec_for_each(&mut self, var: &'p Ident, iter: &'p Expr, position: Option<&'p Ident>, body: &'p Block) -> R<Flow> {
        // The loop runs over the value as it was when the loop started (spec §2.4).
        let items: Vec<Value> = match self.eval(iter)? {
            Value::List(xs) | Value::Set(xs) => xs.as_ref().clone(),
            Value::Map(m) => m.iter().map(|(k, _)| k.clone()).collect(),
            Value::Text(t) => t.chars().map(|c| Value::text(c.to_string())).collect(),
            other => return Err(failure(format!("`for each` needs a list, set, map or text, but this is {}.", other.describe()), iter.span)),
        };
        for (i, item) in items.into_iter().enumerate() {
            let mut vars = vec![(var.name.as_str(), item)];
            if let Some(p) = position {
                vars.push((p.name.as_str(), Value::Int(i as i64 + 1)));
            }
            if let Some(flow) = self.iteration(body, vars)? {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn exec_for_pairs(&mut self, key: &'p Ident, value: &'p Ident, iter: &'p Expr, body: &'p Block) -> R<Flow> {
        let Value::Map(map) = self.eval(iter)? else {
            return Err(failure("`for each … and … in` needs a map.", iter.span));
        };
        for (k, v) in map.iter() {
            let vars = vec![(key.name.as_str(), k.clone()), (value.name.as_str(), v.clone())];
            if let Some(flow) = self.iteration(body, vars)? {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn exec_for_range(&mut self, var: &'p Ident, from: &'p Expr, to: &'p Expr, step: Option<&'p Expr>, body: &'p Block) -> R<Flow> {
        let start = self.eval(from)?;
        let end = self.eval(to)?;
        let step = match step {
            Some(s) => self.eval(s)?,
            None => Value::Int(1),
        };
        let span = from.span.to(to.span);
        if step.as_f64() == Some(0.0) {
            return Err(failure("The step of a counting loop can't be 0.", span));
        }
        if let (Value::Int(mut i), Value::Int(end), Value::Int(step)) = (&start, &end, &step) {
            while if *step > 0 { i <= *end } else { i >= *end } {
                if let Some(flow) = self.iteration(body, vec![(var.name.as_str(), Value::Int(i))])? {
                    return Ok(flow);
                }
                let Some(next) = i.checked_add(*step) else { break };
                i = next;
            }
            return Ok(Flow::Next);
        }
        let single = [&start, &end, &step].iter().any(|v| matches!(v, Value::Single(_)));
        let (Some(mut x), Some(end), Some(step)) = (start.as_f64(), end.as_f64(), step.as_f64()) else {
            return Err(failure("A counting loop needs numbers.", span));
        };
        // A Single counter is rounded to a Single after each step, like `add` would.
        let make = |x: f64| if single { Value::Single(x as f32) } else { Value::Dec(x) };
        while if step > 0.0 { x <= end } else { x >= end } {
            if let Some(flow) = self.iteration(body, vec![(var.name.as_str(), make(x))])? {
                return Ok(flow);
            }
            x += step;
            if single {
                x = f64::from(x as f32);
            }
        }
        Ok(Flow::Next)
    }

    fn exec_depending(&mut self, subject: &'p Expr, cases: &'p [Case], otherwise: Option<&'p Block>) -> R<Flow> {
        let value = self.eval(subject)?;
        for case in cases {
            for pattern in &case.patterns {
                if let Some(vars) = match_case(&value, pattern) {
                    return self.scoped(&case.body, vars);
                }
            }
        }
        match otherwise {
            Some(block) => self.scoped(block, Vec::new()),
            None => Err(failure(format!("No case matches {}.", show(&value)), subject.span)),
        }
    }

    /// Runs each statement; the first failure (in source order) is raised after all have run.
    /// Phase 1 runs them one after another; the results are the same because the
    /// statements may not share variables (spec §2.4).
    /// `on the graphics card, for each …`: runs the loop on the GPU when it can,
    /// and otherwise as an ordinary loop (which also reports any failure).
    fn exec_on_gpu(&mut self, stmt: &'p Stmt, block: &'p Block) -> R<Flow> {
        if let Some(kernel) = crate::gpu::kernel_for(&self.gpu, stmt).cloned() {
            if self.run_on_gpu(&kernel, block)? {
                return Ok(Flow::Next);
            }
        }
        self.exec_stmts(block)
    }

    /// Gives whether the loop ran on the GPU; if it did, its lists are changed.
    fn run_on_gpu(&mut self, kernel: &crate::gpu::Kernel, block: &'p Block) -> R<bool> {
        let range = match block.first().map(|s| &s.kind) {
            Some(StmtKind::ForRange { from, to, step, .. }) => {
                let bound = |interp: &mut Self, e: &'p Expr| -> R<Option<i64>> {
                    Ok(match interp.eval(e)? {
                        Value::Int(i) => Some(i),
                        _ => None,
                    })
                };
                let first = bound(self, from)?;
                let last = bound(self, to)?;
                let by = match step {
                    Some(s) => bound(self, s)?,
                    None => Some(1),
                };
                match (first, last, by) {
                    (Some(a), Some(b), Some(s)) => Some((a, b, s)),
                    _ => return Ok(false), // Decimal bounds: the CPU loop counts them
                }
            }
            _ => None,
        };
        let mut values = Vec::with_capacity(kernel.inputs.len());
        for input in &kernel.inputs {
            match self.env.get(&input.name) {
                Some(var) => values.push(var.value.clone()),
                None => return Ok(false),
            }
        }
        if !crate::gpu::run(kernel, &mut values, range) {
            return Ok(false);
        }
        for (input, value) in kernel.inputs.iter().zip(values) {
            if matches!(input.kind, crate::gpu::InputKind::List { written: true, .. }) {
                if let Some(var) = self.env.get_mut(&input.name) {
                    var.value = value;
                }
            }
        }
        Ok(true)
    }

    fn exec_parallel(&mut self, block: &'p Block) -> R<Flow> {
        let mut first_failure = None;
        let mut flow = Flow::Next;
        for stmt in block {
            match self.exec_stmt(stmt) {
                Ok(Flow::Next) => {}
                Ok(other) => flow = other,
                Err(Interrupt::Fail(f)) => {
                    first_failure.get_or_insert(f);
                }
                Err(exit) => return Err(exit),
            }
        }
        match first_failure {
            Some(f) => Err(Interrupt::Fail(f)),
            None => Ok(flow),
        }
    }
}

/// `subtract`, `multiply` and `divide` on a slot holding a number.
pub(crate) fn update_number(slot: &mut Value, op: BinOp, amount: &Value) -> Result<(), String> {
    if slot.as_f64().is_none() {
        return Err(format!("Only a number can be changed this way, but this is {}.", slot.describe()));
    }
    let result = if op == BinOp::Div { divide(slot, amount)? } else { arithmetic(op, slot, amount)? };
    *slot = result;
    Ok(())
}

/// A value as shown in a message: text in quotes.
pub(crate) fn show(v: &Value) -> String {
    match v {
        Value::Text(t) => super::value::quote(t),
        other => text_form(other),
    }
}

/// `add E to P`: appends to a list, inserts into a set, or adds to a number.
pub(crate) fn add_into(slot: &mut Value, value: Value) -> Result<(), String> {
    match slot {
        Value::List(xs) => Rc::make_mut(xs).push(value),
        Value::Set(xs) => {
            if !xs.contains(&value) {
                Rc::make_mut(xs).push(value);
            }
        }
        Value::Int(_) | Value::Dec(_) | Value::Single(_) => *slot = arithmetic(BinOp::Add, slot, &value)?,
        Value::Text(_) => return Err("You can't add to text; use `set t to t followed by …`.".into()),
        other => return Err(format!("I can't add to {}.", other.describe())),
    }
    Ok(())
}

/// `remove item N from L`, or a key from a map.
pub(crate) fn remove_at(slot: &mut Value, index: &Value) -> Result<(), String> {
    match slot {
        Value::List(xs) => match index {
            Value::Int(i) if *i >= 1 && (*i as usize) <= xs.len() => {
                Rc::make_mut(xs).remove(*i as usize - 1);
                Ok(())
            }
            _ => Err(no_item_message(index, xs.len())),
        },
        Value::Map(_) => remove_value(slot, index),
        other => Err(format!("I can't remove an item from {}.", other.describe())),
    }
}

/// `remove E from …`: the first equal list element, a set member, or a map key.
pub(crate) fn remove_value(slot: &mut Value, value: &Value) -> Result<(), String> {
    match slot {
        Value::List(xs) | Value::Set(xs) => {
            if let Some(p) = xs.iter().position(|x| x == value) {
                Rc::make_mut(xs).remove(p);
            }
        }
        Value::Map(m) => {
            if let Some(p) = m.iter().position(|(k, _)| k == value) {
                Rc::make_mut(m).remove(p);
            }
        }
        other => return Err(format!("I can't remove something from {}.", other.describe())),
    }
    Ok(())
}

/// The variables a case creates, if the value matches it.
fn match_case<'c>(value: &Value, pattern: &'c CasePattern) -> Option<Vec<(&'c str, Value)>> {
    let matches = match pattern {
        CasePattern::Number { text, decimal } => {
            let n = if *decimal { text.parse::<f64>().ok().map(Value::Dec) } else { text.parse::<i64>().ok().map(Value::Int) };
            n.as_ref() == Some(value)
        }
        CasePattern::Text(t) => matches!(value, Value::Text(v) if **v == **t),
        CasePattern::Bool(b) => matches!(value, Value::Bool(v) if v == b),
        CasePattern::Nothing => matches!(value, Value::Nothing),
        CasePattern::Option(name) => matches!(value, Value::Record(r) if r.choice().is_some() && r.ty() == name.name),
        CasePattern::Data { ty, bindings } => {
            let Value::Record(r) = value else { return None };
            if r.ty() != ty.name {
                return None;
            }
            return bindings
                .iter()
                .map(|(field, var)| r.field(&field.name).map(|v| (var.name.as_str(), v.clone())))
                .collect();
        }
    };
    matches.then(Vec::new)
}
