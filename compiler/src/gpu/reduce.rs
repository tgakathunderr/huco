//! Reductions: a GPU loop changing a variable made outside it, as
//! `add e to total`, `subtract e from total` or `set best to larger of best and e`
//! (or `smaller of`).
//!
//! The result is always exactly what the loop gives on the CPU, in order:
//!
//! - Integers: each thread keeps its sum with its largest and smallest running
//!   total; each workgroup combines its 64 threads in order; the host combines
//!   the workgroups in order from the variable's value, checking that no running
//!   total overflows (if one does, the loop runs on the CPU, which reports it).
//!   `larger of`/`smaller of` combine the same way.
//! - Decimals and Singles: rounding depends on order, so each iteration may change
//!   the variable at most once (not inside an inner loop); it records its value,
//!   and the host applies them in order.
//!
//! The loop can't read the variable: iterations run at the same time.

use std::cmp::Ordering;
use std::fmt::Write as _;

use super::translate::{refuse, Tx, R};
use super::{Elem, Input, InputKind, ReduceOp};
use crate::ast::{BinOp, Expr, ExprKind, Place, Stmt, StmtKind};
use crate::interp::value::Value;

impl Tx<'_> {
    /// Translates `stmt` if it is a reduction; gives whether it was.
    pub fn reduction(&mut self, stmt: &Stmt) -> R<bool> {
        let (id, value, op, sub) = match &stmt.kind {
            StmtKind::Add { value, target: Place::Name(id) } => (id, value, ReduceOp::Add, false),
            StmtKind::Subtract { value, target: Place::Name(id) } => (id, value, ReduceOp::Add, true),
            StmtKind::Set { place: Place::Name(id), value, .. } => match self.extreme_of(&id.name, value) {
                Some((op, e)) => (id, e, op, false),
                None => return Ok(false),
            },
            _ => return Ok(false),
        };
        if self.local(&id.name).is_some() {
            return Ok(false);
        }
        let Some(&ty) = self.outer.get(id.name.as_str()) else { return Ok(false) };
        let elem = self.elem_of(ty, id.span)?;
        if elem == Elem::Bool {
            return refuse("Only numbers can be added to on the graphics card.", stmt.span);
        }
        let k = self.reduce_input(&id.name, elem, op, stmt)?;
        if elem != Elem::Int {
            if self.inner_loops > 0 || self.reduced.contains(&k) {
                return refuse(
                    format!("On the graphics card, each iteration can change the {} `{}` only once, outside inner loops, so that it comes out exactly as on the CPU.", type_word(elem), id.name),
                    stmt.span,
                );
            }
            self.reduced.push(k);
        }
        let v = self.expr_as(value, elem)?;
        self.int64 = true;
        self.line(&format!("red{k}({v}, {sub});"));
        Ok(true)
    }

    /// `larger of name and e` (or `e and name`, or `smaller of`): the operation and `e`.
    fn extreme_of<'e>(&self, name: &str, value: &'e Expr) -> Option<(ReduceOp, &'e Expr)> {
        let ExprKind::Call(call) = &value.kind else { return None };
        let id = self.info.call(value.span).or_else(|| call.phrases.first().copied())?;
        if id >= self.tables.prelude_count {
            return None;
        }
        let larger = match self.tables.phrases[id].call_text().as_str() {
            "larger of _ and _" => true,
            "smaller of _ and _" => false,
            _ => return None,
        };
        let is_name = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n == name);
        let (old_first, e) = match call.args.as_slice() {
            [a, b] if is_name(a) && !is_name(b) => (true, b),
            [a, b] if is_name(b) && !is_name(a) => (false, a),
            _ => return None,
        };
        Some((if larger { ReduceOp::Larger { old_first } } else { ReduceOp::Smaller { old_first } }, e))
    }

    fn reduce_input(&mut self, name: &str, elem: Elem, op: ReduceOp, stmt: &Stmt) -> R<usize> {
        if let Some(k) = self.inputs.iter().position(|i| i.name == name) {
            return match self.inputs[k].kind {
                InputKind::Reduce { op: o, .. } if o == op => Ok(k),
                InputKind::Reduce { .. } => refuse(format!("A loop on the graphics card can change `{name}` in only one way."), stmt.span),
                _ => refuse(format!("A loop on the graphics card can't both read `{name}` and change it: its iterations run at the same time."), stmt.span),
            };
        }
        self.inputs.push(Input { name: name.to_string(), kind: InputKind::Reduce { elem, op } });
        Ok(self.inputs.len() - 1)
    }
}

fn type_word(elem: Elem) -> &'static str {
    match elem {
        Elem::Single => "Single",
        _ => "Decimal",
    }
}

/// Whether a reduction combines per workgroup (exact for Integers) rather than
/// keeping one value per iteration.
pub fn per_group(elem: Elem) -> bool {
    elem == Elem::Int
}

/// The WGSL of reduction `k`: its workgroup memory and its `red{k}` (one
/// iteration's change) and `fold{k}` (the workgroup's result) functions.
pub fn helpers(src: &mut String, k: usize, elem: Elem, op: ReduceOp) {
    let ty = match elem {
        Elem::Int => "i64",
        Elem::Dec => "f64",
        _ => "f32",
    };
    let _ = match (op, per_group(elem)) {
        (ReduceOp::Add, true) => write!(
            src,
            "var<workgroup> ws{k}: array<i64, 192>;
fn red{k}(x: i64, sub: bool) {{ let b = 3u * lid; var s = ws{k}[b]; if (sub) {{ s = sub_i(s, x); }} else {{ s = add_i(s, x); }} ws{k}[b] = s; ws{k}[b + 1u] = max_i(ws{k}[b + 1u], s); ws{k}[b + 2u] = min_i(ws{k}[b + 2u], s); }}
fn fold{k}(g: u32) {{
    var s = 0li; var hi = 0li; var lo = 0li;
    for (var t = 0u; t < 64u; t = t + 1u) {{ let b = 3u * t; hi = max_i(hi, add_i(s, ws{k}[b + 1u])); lo = min_i(lo, add_i(s, ws{k}[b + 2u])); s = add_i(s, ws{k}[b]); }}
    rs{k}[3u * g] = s; rs{k}[3u * g + 1u] = hi; rs{k}[3u * g + 2u] = lo;
}}
"
        ),
        (_, true) => {
            let f = if matches!(op, ReduceOp::Larger { .. }) { "max_i" } else { "min_i" };
            write!(
                src,
                "var<workgroup> wv{k}: array<i64, 64>;
var<workgroup> wf{k}: array<u32, 64>;
fn red{k}(x: i64, sub: bool) {{ if (wf{k}[lid] == 0u) {{ wv{k}[lid] = x; wf{k}[lid] = 1u; }} else {{ wv{k}[lid] = {f}(wv{k}[lid], x); }} }}
fn fold{k}(g: u32) {{
    var f = 0u; var v = 0li;
    for (var t = 0u; t < 64u; t = t + 1u) {{ if (wf{k}[t] != 0u) {{ if (f == 0u) {{ v = wv{k}[t]; f = 1u; }} else {{ v = {f}(v, wv{k}[t]); }} }} }}
    rv{k}[g] = v; rf{k}[g] = f;
}}
"
            )
        }
        (_, false) => writeln!(src, "fn red{k}(x: {ty}, sub: bool) {{ rv{k}[index] = select(x, -x, sub); rf{k}[index] = 1u; }}"),
    };
}

/// The lines of the entry point that clear reduction `k`'s workgroup memory.
pub fn clear(k: usize, elem: Elem, op: ReduceOp) -> String {
    match (op, per_group(elem)) {
        (_, false) => String::new(),
        (ReduceOp::Add, true) => format!("    ws{k}[3u * lid] = 0li; ws{k}[3u * lid + 1u] = 0li; ws{k}[3u * lid + 2u] = 0li;\n"),
        (_, true) => format!("    wf{k}[lid] = 0u;\n"),
    }
}

/// What a reduction's result buffers give: the variable's new value, or `Err`
/// when a running Integer total overflowed (the CPU then runs the loop).
pub fn fold(op: ReduceOp, elem: Elem, start: &Value, bufs: &[Vec<u8>]) -> Option<Result<Value, ()>> {
    if op == ReduceOp::Add && per_group(elem) {
        let Value::Int(start) = start else { return None };
        let mut running = i128::from(*start);
        for c in bufs.first()?.as_chunks::<24>().0 {
            let at = |i: usize| c.get(i * 8..i * 8 + 8).and_then(|b| b.try_into().ok()).map(i64::from_le_bytes).map(i128::from);
            let (s, hi, lo) = (at(0)?, at(1)?, at(2)?);
            if running + hi > i128::from(i64::MAX) || running + lo < i128::from(i64::MIN) {
                return Some(Err(()));
            }
            running += s;
        }
        return Some(Ok(Value::Int(i64::try_from(running).ok()?)));
    }
    let (values, flags) = (bufs.first()?, bufs.get(1)?);
    let values = super::buffers::decode(elem, values, flags.len() / 4);
    let mut current = start.clone();
    for (x, flag) in values.into_iter().zip(flags.as_chunks::<4>().0) {
        if flag.iter().all(|&b| b == 0) {
            continue;
        }
        current = match op {
            ReduceOp::Add => crate::interp::ops::arithmetic(BinOp::Add, &current, &x).ok()?,
            ReduceOp::Larger { old_first } => extreme(current, x, old_first, Ordering::Greater)?,
            ReduceOp::Smaller { old_first } => extreme(current, x, old_first, Ordering::Less)?,
        };
    }
    Some(Ok(current))
}

/// `larger of`/`smaller of` the old value and `x`, as the interpreter picks.
fn extreme(old: Value, x: Value, old_first: bool, want: Ordering) -> Option<Value> {
    let args = if old_first { [old, x] } else { [x, old] };
    crate::interp::builtins::extreme(&args, want).ok()
}
