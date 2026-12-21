//! Translating a GPU loop to a WGSL compute kernel: the loop and its statements
//! (expressions are in `texpr`). Every refusal is an E0218 with the reason.
//!
//! Each iteration is one GPU thread. The thread works out its own position from
//! its index, runs the body, and may write only the item at that position of a
//! list made before the loop (and its own local variables), so iterations never
//! depend on each other. Integer arithmetic is checked as everywhere else; a
//! failure sets a flag, and the caller then runs the loop on the CPU, which
//! reports it exactly as it always would.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::{Elem, Input, InputKind, Kernel, Shape};
use crate::ast::{Block, Expr, ExprKind, Ident, Place, RecordDef, Stmt, StmtKind};
use crate::check::types::Ty;
use crate::check::TypeInfo;
use crate::diag::Diagnostic;
use crate::parser::Tables;
use crate::token::Span;

pub(super) type R<T> = Result<T, Diagnostic>;

/// The error for something that can't run on the graphics card.
pub(super) fn refuse<T>(message: impl Into<String>, span: crate::token::Span) -> R<T> {
    Err(Diagnostic::new("E0218", message, span).with_help("Keep this part outside the `on the graphics card` loop, or run the loop on the CPU."))
}

/// A variable of the kernel: its WGSL name and type.
#[derive(Clone)]
pub(super) struct Var {
    pub wgsl: String,
    pub elem: Elem,
    /// For the item of a loop through a list of records: that list's input, and
    /// whether the item is this iteration's own. `wgsl` is then its index (a `u32`).
    pub record: Option<(usize, bool)>,
}

pub(super) struct Tx<'a> {
    pub tables: &'a Tables,
    pub info: &'a TypeInfo,
    /// The types of the variables from outside the loop it mentions.
    pub outer: HashMap<&'a str, &'a Ty>,
    /// The program's record types, by name.
    pub records: &'a HashMap<&'a str, &'a RecordDef>,
    /// The record type of each list-of-records input.
    pub record_of: HashMap<usize, &'a RecordDef>,
    /// The reduction inputs already changed once (see `reduce`).
    pub reduced: Vec<usize>,
    pub inputs: Vec<Input>,
    /// Variables made inside the loop, innermost scope last.
    pub scopes: Vec<HashMap<String, Var>>,
    /// The name of this iteration's own position (`with position p`, or the
    /// counter of a range), which is where it may write.
    pub own: Option<String>,
    /// The list the loop goes through, and the name of each item.
    pub each: Option<(String, String)>,
    pub body: String,
    pub depth: usize,
    /// How many loops inside the body enclose the current statement.
    pub inner_loops: usize,
    pub next: usize,
    pub int64: bool,
    pub float64: bool,
    /// Whether Singles are used, so their helpers are needed.
    pub single: bool,
    /// Lists (and fields of lists of records) read at a position other than the
    /// iteration's own: such a list or field must not also be written, or
    /// iterations would see each other's work.
    pub shared_reads: Vec<(usize, Option<usize>, crate::token::Span)>,
}

/// Translates the loop inside an `on the graphics card` statement.
pub(super) fn translate<'a>(stmt: &Stmt, tables: &'a Tables, info: &'a TypeInfo, outer: &'a [(String, Ty)], records: &'a HashMap<&'a str, &'a RecordDef>) -> R<Kernel> {
    let mut tx = Tx {
        tables,
        info,
        outer: outer.iter().map(|(n, t)| (n.as_str(), t)).collect(),
        records,
        record_of: HashMap::new(),
        reduced: Vec::new(),
        inputs: Vec::new(),
        scopes: vec![HashMap::new()],
        own: None,
        each: None,
        body: String::new(),
        depth: 1,
        inner_loops: 0,
        next: 0,
        int64: false,
        float64: false,
        single: false,
        shared_reads: Vec::new(),
    };
    let (shape, body) = match &stmt.kind {
        StmtKind::ForEach { var, iter, position, body } => {
            let ExprKind::Name(list) = &iter.kind else {
                return refuse("A loop on the graphics card goes through a list variable made before it.", iter.span);
            };
            let k = match tx.record_list(list, iter.span)? {
                Some(k) => {
                    tx.declare_record(&var.name, k, "index", true);
                    k
                }
                None => {
                    let (k, elem) = tx.list_input(list, iter.span)?;
                    let item = tx.declare(&var.name, elem);
                    let load = tx.load_item(k, elem, "index");
                    tx.line(&format!("let {item} = {load};"));
                    k
                }
            };
            if let Some(p) = position {
                let pos = tx.declare(&p.name, Elem::Int);
                tx.line(&format!("let {pos} = i64(index) + 1li;"));
                tx.own = Some(p.name.clone());
            }
            tx.each = Some((list.clone(), var.name.clone()));
            (Shape::Each { list: k }, body)
        }
        StmtKind::ForRange { var, from, to, step, body } => {
            for e in [Some(from), Some(to), step.as_ref()].into_iter().flatten() {
                tx.expr(e)?; // the caller works the bounds out, but they must be numbers it can
            }
            let counter = tx.declare(&var.name, Elem::Int);
            tx.line(&format!("let {counter} = params.first + i64(index) * params.step;"));
            tx.own = Some(var.name.clone());
            (Shape::Range, body)
        }
        _ => return refuse("Only a `for each` loop can run on the graphics card.", stmt.span),
    };
    tx.int64 |= shape == Shape::Range || tx.own.is_some();
    tx.block(body)?;
    for &(k, field, span) in &tx.shared_reads {
        let name = &tx.inputs[k].name;
        match (&tx.inputs[k].kind, field) {
            (InputKind::List { written: true, .. }, _) => {
                return refuse(format!("This loop changes `{name}`, so it can only read its own item of it: other iterations change the rest at the same time."), span);
            }
            (InputKind::Records { fields }, Some(f)) if fields[f].written => {
                let field = &fields[f].name;
                return refuse(format!("This loop changes `{field}` of the items of `{name}`, so it can only read the `{field}` of its own item: other iterations change the rest at the same time."), span);
            }
            _ => {}
        }
    }
    let wgsl = super::texpr::kernel_source(&tx, &shape);
    Ok(Kernel { wgsl, inputs: tx.inputs, shape, int64: tx.int64, float64: tx.float64 })
}

impl<'a> Tx<'a> {
    pub fn line(&mut self, text: &str) {
        let _ = writeln!(self.body, "{}{text}", "    ".repeat(self.depth));
    }

    pub fn fresh(&mut self) -> String {
        self.next += 1;
        format!("v{}", self.next)
    }

    /// A new variable of the loop's own; gives its WGSL name.
    pub fn declare(&mut self, name: &str, elem: Elem) -> String {
        let wgsl = self.fresh();
        self.note(elem);
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Var { wgsl: wgsl.clone(), elem, record: None });
        }
        wgsl
    }

    pub fn note(&mut self, elem: Elem) {
        match elem {
            Elem::Int => self.int64 = true,
            Elem::Dec => self.float64 = true,
            Elem::Single => self.single = true,
            Elem::Bool => {}
        }
    }

    /// The item of a loop through list of records `k`, at WGSL index `at`.
    pub fn declare_record(&mut self, name: &str, k: usize, at: &str, own: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Var { wgsl: at.to_string(), elem: Elem::Int, record: Some((k, own)) });
        }
    }

    pub fn local(&self, name: &str) -> Option<&Var> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// How a type is kept on the GPU, or why it can't be.
    pub fn elem_of(&self, ty: &Ty, span: crate::token::Span) -> R<Elem> {
        match ty {
            Ty::Int => Ok(Elem::Int),
            Ty::Dec => Ok(Elem::Dec),
            Ty::Single => Ok(Elem::Single),
            Ty::Bool => Ok(Elem::Bool),
            Ty::Text => refuse("Text can't be used on the graphics card.", span),
            Ty::List(_) => refuse("A whole list can't be used as a value on the graphics card; use `item … of` it.", span),
            _ => refuse("Only numbers and Booleans can be used on the graphics card.", span),
        }
    }

    /// The index of an outside list among the inputs (added on first use).
    pub fn list_input(&mut self, name: &str, span: crate::token::Span) -> R<(usize, Elem)> {
        if let Some(k) = self.inputs.iter().position(|i| i.name == name) {
            return match self.inputs[k].kind {
                InputKind::List { elem, .. } => Ok((k, elem)),
                InputKind::Records { .. } => refuse(format!("`{name}` is a list of records: use the fields of its items."), span),
                InputKind::Scalar(_) | InputKind::Reduce { .. } => refuse(format!("`{name}` is not a list."), span),
            };
        }
        let Some(&ty) = self.outer.get(name) else {
            return refuse(format!("`{name}` must be a list made before the loop."), span);
        };
        let Ty::List(inner) = ty else {
            return refuse(format!("`{name}` is not a list."), span);
        };
        let elem = self.elem_of(inner, span)?;
        self.note(elem);
        self.inputs.push(Input { name: name.to_string(), kind: InputKind::List { elem, written: false } });
        Ok((self.inputs.len() - 1, elem))
    }

    /// Reading item `at` (a `u32` index from 0, in range) of list input `k`.
    pub fn load_item(&self, k: usize, elem: Elem, at: &str) -> String {
        match elem {
            Elem::Bool => format!("(l{k}[{at}] != 0u)"),
            _ => format!("l{k}[{at}]"),
        }
    }

    pub fn block(&mut self, block: &Block) -> R<()> {
        self.scopes.push(HashMap::new());
        let result = block.iter().try_for_each(|s| self.stmt(s));
        self.scopes.pop();
        result
    }

    fn indented(&mut self, f: impl FnOnce(&mut Self) -> R<()>) -> R<()> {
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// `let` (always typed by the checker) or a `set` that makes a variable.
    fn new_variable(&mut self, name: &str, span: Span, value: &Expr, typed: bool) -> R<()> {
        let ty = self.info.var(span).cloned().or_else(|| typed.then_some(Ty::Error));
        let (v, elem) = match ty {
            Some(ty) => {
                let elem = self.elem_of(&ty, span)?;
                (self.expr_as(value, elem)?, elem)
            }
            None => self.expr(value)?,
        };
        let w = self.declare(name, elem);
        self.line(&format!("var {w} = {v};"));
        Ok(())
    }

    fn while_(&mut self, cond: &Expr, body: &Block) -> R<()> {
        let c = self.expr_as(cond, Elem::Bool)?;
        self.line(&format!("loop {{\n{}    if (!({c}) || atomicLoad(&failed) != 0u) {{ break; }}", "    ".repeat(self.depth)));
        self.loop_body(body)
    }

    fn repeat(&mut self, count: &Expr, body: &Block) -> R<()> {
        let n = self.expr_as(count, Elem::Int)?;
        let c = self.fresh();
        self.line(&format!("for (var {c} = 0li; {c} < {n} && atomicLoad(&failed) == 0u; {c} = {c} + 1li) {{"));
        self.loop_body(body)
    }

    fn stmt(&mut self, stmt: &Stmt) -> R<()> {
        if self.reduction(stmt)? {
            return Ok(());
        }
        match &stmt.kind {
            StmtKind::Let { name, value, .. } => self.new_variable(&name.name, name.span, value, true),
            StmtKind::Set { place: Place::Name(id), value, .. } if self.local(&id.name).is_none() && !self.outer.contains_key(id.name.as_str()) => {
                // `set` makes a new variable of this iteration's own.
                self.new_variable(&id.name, id.span, value, false)
            }
            StmtKind::Set { place, value, .. } => {
                let (target, elem) = self.target(place, stmt)?;
                let v = self.expr_as(value, elem)?;
                self.assign(&target, elem, &v);
                Ok(())
            }
            StmtKind::Add { value, target } => self.update(target, value, "add", stmt),
            StmtKind::Subtract { value, target } => self.update(target, value, "sub", stmt),
            StmtKind::Multiply { target, by } => self.update(target, by, "mul", stmt),
            StmtKind::Divide { target, by } => self.update(target, by, "div", stmt),
            StmtKind::If { branches, otherwise } => self.if_(branches, otherwise.as_ref()),
            StmtKind::While { cond, body } => self.while_(cond, body),
            StmtKind::RepeatTimes { count, body } => self.repeat(count, body),
            StmtKind::ForRange { var, from, to, step, body } => self.inner_range(var, from, to, step.as_ref(), body),
            StmtKind::ForEach { var, iter, position, body } => self.inner_each(var, iter, position.as_ref(), body),
            StmtKind::Skip => {
                self.line(if self.inner_loops > 0 { "continue;" } else { "return;" });
                Ok(())
            }
            StmtKind::Stop if self.inner_loops > 0 => {
                self.line("break;");
                Ok(())
            }
            StmtKind::Stop => refuse("`stop` can't end a loop on the graphics card: its iterations don't run in order.", stmt.span),
            StmtKind::Say(_) | StmtKind::Write(_) => refuse("A loop on the graphics card can't `say` or `write` anything.", stmt.span),
            StmtKind::Return(_) => refuse("`return` can't be used inside a loop on the graphics card.", stmt.span),
            StmtKind::OnGpu(_) => refuse("A loop on the graphics card can't contain another one.", stmt.span),
            _ => refuse("This statement can't be used in a loop on the graphics card.", stmt.span),
        }
    }

    fn loop_body(&mut self, body: &Block) -> R<()> {
        self.inner_loops += 1;
        let result = self.indented(|t| t.block(body));
        self.inner_loops -= 1;
        self.line("}");
        result
    }

    fn if_(&mut self, branches: &[crate::ast::Branch], otherwise: Option<&Block>) -> R<()> {
        for (i, b) in branches.iter().enumerate() {
            let c = self.expr_as(&b.cond, Elem::Bool)?;
            // Each condition is worked out only if the ones before it were false.
            self.line(&format!("{}if ({c}) {{", if i == 0 { "" } else { "} else { " }));
            self.indented(|t| t.block(&b.body))?;
        }
        if let Some(block) = otherwise {
            self.line("} else {");
            self.indented(|t| t.block(block))?;
        }
        let closing = "}".repeat(branches.len());
        self.line(&closing);
        Ok(())
    }

    /// `for each j from a to b by s` inside the body: a loop of the thread's own.
    /// It counts its steps first, so `skip` (`continue`) can't miss the increment;
    /// a range too wide to count fails, and the CPU then runs the loop as usual.
    fn inner_range(&mut self, var: &crate::ast::Ident, from: &Expr, to: &Expr, step: Option<&Expr>, body: &Block) -> R<()> {
        let bound = |t: &mut Self, e: &Expr| match t.expr(e)? {
            (s, Elem::Int) => Ok(s),
            _ => refuse("A counting loop on the graphics card counts in Integers, but this is not an Integer here.", e.span),
        };
        let a = bound(self, from)?;
        let b = bound(self, to)?;
        let s = match step {
            Some(e) => bound(self, e)?,
            None => "1li".to_string(),
        };
        let (first, last, by, steps, c) = (self.fresh(), self.fresh(), self.fresh(), self.fresh(), self.fresh());
        self.line(&format!("let {first} = {a};"));
        self.line(&format!("let {last} = {b};"));
        self.line(&format!("let {by} = {s};"));
        self.line(&format!("var {steps} = 0li;"));
        self.line(&format!("if ({by} == 0li) {{ fail(); }}"));
        self.line(&format!("if ({by} > 0li && {first} <= {last}) {{ {steps} = quot_i(sub_i({last}, {first}), {by}) + 1li; }}"));
        self.line(&format!("if ({by} < 0li && {first} >= {last}) {{ {steps} = quot_i(sub_i({first}, {last}), sub_i(0li, {by})) + 1li; }}"));
        self.line(&format!("for (var {c} = 0li; {c} < {steps} && atomicLoad(&failed) == 0u; {c} = {c} + 1li) {{"));
        self.scopes.push(HashMap::new());
        let j = self.declare(&var.name, Elem::Int);
        self.inner_loops += 1;
        let result = self.indented(|t| {
            t.line(&format!("let {j} = {first} + {c} * {by};"));
            t.block(body)
        });
        self.inner_loops -= 1;
        self.scopes.pop();
        self.line("}");
        result
    }

    /// `for each x in list` inside the body: a loop of the thread's own through
    /// a whole list, which is read at positions other than its own.
    fn inner_each(&mut self, var: &Ident, iter: &Expr, position: Option<&Ident>, body: &Block) -> R<()> {
        let ExprKind::Name(list) = &iter.kind else {
            return refuse("A loop on the graphics card can only go through a list variable made before it.", iter.span);
        };
        let c = self.fresh();
        let records = self.record_list(list, iter.span)?;
        let k = match records {
            Some(k) => k,
            None => self.list_input(list, iter.span)?.0,
        };
        self.line(&format!("for (var {c} = 0u; {c} < params.len{k} && atomicLoad(&failed) == 0u; {c} = {c} + 1u) {{"));
        self.scopes.push(HashMap::new());
        self.inner_loops += 1;
        let result = self.indented(|t| {
            match t.inputs[k].kind {
                InputKind::List { elem, .. } => {
                    t.shared_reads.push((k, None, iter.span));
                    let item = t.declare(&var.name, elem);
                    let load = t.load_item(k, elem, &c);
                    t.line(&format!("let {item} = {load};"));
                }
                _ => t.declare_record(&var.name, k, &c, false),
            }
            if let Some(p) = position {
                let pos = t.declare(&p.name, Elem::Int);
                t.line(&format!("let {pos} = i64({c}) + 1li;"));
            }
            t.block(body)
        });
        self.inner_loops -= 1;
        self.scopes.pop();
        self.line("}");
        result
    }

    /// Where a `set`, `add` … writes: a variable made in the loop, or this
    /// iteration's own item of an outside list.
    fn target(&mut self, place: &Place, stmt: &Stmt) -> R<(String, Elem)> {
        match place {
            Place::Name(id) => match self.local(&id.name) {
                Some(v) if v.record.is_some() => refuse("A whole record can't be changed on the graphics card; change its fields.", stmt.span),
                Some(v) => Ok((v.wgsl.clone(), v.elem)),
                None => refuse(
                    format!("A loop on the graphics card can't change `{}`, which was made outside it: its iterations run at the same time. Give each iteration its own item of a list instead.", id.name),
                    stmt.span,
                ),
            },
            Place::Item { index, of } => {
                let Place::Name(list) = of.as_ref() else {
                    return refuse("Only an item of a list variable can be changed on the graphics card.", stmt.span);
                };
                let own = matches!(&index.kind, ExprKind::Name(n) if Some(n) == self.own.as_ref() && self.local(n).is_some());
                if !own {
                    let message = match &self.own {
                        Some(p) => format!("A loop on the graphics card can only change its own item of `{}`: `item {p} of {}`.", list.name, list.name),
                        None => "A loop on the graphics card can only change its own item of a list; add `, with position p` to the loop to name it.".into(),
                    };
                    return refuse(message, stmt.span);
                }
                let (k, elem) = self.list_input(&list.name, stmt.span)?;
                if let InputKind::List { written, .. } = &mut self.inputs[k].kind {
                    *written = true;
                }
                let at = self.local(self.own.as_deref().unwrap_or_default()).map(|v| v.wgsl.clone()).unwrap_or_default();
                // Out of range fails (the CPU then reports it); the write stays in bounds.
                self.line(&format!("if ({at} < 1li || {at} > i64(params.len{k})) {{ fail(); }}"));
                Ok((format!("l{k}[u32(clamp({at}, 1li, max(i64(params.len{k}), 1li)) - 1li)]"), elem))
            }
            Place::Field { name, of } | Place::Possessive { of, name } => self.field_target(of, name, stmt),
        }
    }

    fn assign(&mut self, target: &str, elem: Elem, value: &str) {
        let stored = if elem == Elem::Bool && target.starts_with('l') { format!("select(0u, 1u, {value})") } else { value.to_string() };
        self.line(&format!("{target} = {stored};"));
    }

    /// `add`, `subtract`, `multiply` and `divide`.
    fn update(&mut self, place: &Place, value: &Expr, op: &str, stmt: &Stmt) -> R<()> {
        let (target, elem) = self.target(place, stmt)?;
        if elem == Elem::Bool {
            return refuse("Only numbers can be added to, multiplied or divided.", stmt.span);
        }
        if op == "div" && elem == Elem::Int {
            return refuse("Dividing an Integer variable gives a Decimal; keep the result in a Decimal variable.", stmt.span);
        }
        let v = self.expr_as(value, elem)?;
        let current = target.clone();
        let suffix = suffix(elem);
        self.assign(&target, elem, &format!("{op}_{suffix}({current}, {v})"));
        Ok(())
    }
}

/// The ending of the helper functions for a type of number (`add_i`, `add_d`, `add_s`).
pub fn suffix(elem: Elem) -> &'static str {
    match elem {
        Elem::Int => "i",
        Elem::Single => "s",
        Elem::Dec | Elem::Bool => "d",
    }
}
