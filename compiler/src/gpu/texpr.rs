//! Translating expressions inside a GPU loop, and putting the kernel together.
//!
//! Integer arithmetic goes through helper functions that check for overflow and
//! division by zero, as the interpreter does; a failed check calls `fail()`,
//! which sets the kernel's failure flag, and the loop then runs on the CPU.
//! Decimals are 64-bit as everywhere else, and Singles 32-bit.

use std::fmt::Write as _;

use super::translate::{refuse, suffix, Tx, R};
use super::{parts, Elem, InputKind, Part, Shape};
use crate::ast::{BinOp, Call, CmpOp, Expr, ExprKind};
use crate::check::types::Ty;

impl Tx<'_> {
    /// An expression as a value of type `want`.
    pub fn expr_as(&mut self, e: &Expr, want: Elem) -> R<String> {
        let (s, got) = self.expr(e)?;
        convert(s, got, want, e)
    }

    pub fn expr(&mut self, e: &Expr) -> R<(String, Elem)> {
        let (s, elem) = match &e.kind {
            ExprKind::Integer(t) | ExprKind::Decimal(t) if self.type_at(e).ok() == Some(Elem::Single) => {
                let x = t.parse::<f32>().ok().filter(|x| x.is_finite());
                let Some(x) = x else { return refuse("This number can't be a Single.", e.span) };
                (single_literal(x), Elem::Single)
            }
            ExprKind::Integer(t) => match t.parse::<i64>() {
                Ok(n) => (format!("{n}li"), Elem::Int),
                Err(_) => return refuse("This number is too big for an Integer.", e.span),
            },
            ExprKind::Decimal(t) => match t.parse::<f64>() {
                Ok(d) if d.is_finite() => (format!("{d:?}lf"), Elem::Dec),
                _ => return refuse("This number can't be a Decimal.", e.span),
            },
            ExprKind::Bool(b) => (b.to_string(), Elem::Bool),
            ExprKind::Name(n) => self.name(n, e)?,
            ExprKind::Neg(x) => match self.expr(x)? {
                (s, Elem::Int) => (format!("neg_i({s})"), Elem::Int),
                (s, elem @ (Elem::Dec | Elem::Single)) => (format!("(-{s})"), elem),
                _ => return refuse("Only a number can be made negative.", e.span),
            },
            ExprKind::Not(x) => (format!("(!{})", self.expr_as(x, Elem::Bool)?), Elem::Bool),
            ExprKind::Binary { op, left, right } => self.binary(*op, left, right, e)?,
            ExprKind::Compare { op, left, right } => self.compare(*op, left, right, e)?,
            ExprKind::Item { index, of } => self.item(index, of, e)?,
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => self.record_field(of, name, e)?,
            ExprKind::Call(call) => self.call(call, e)?,
            ExprKind::As { value, .. } => {
                let want = self.type_at(e)?;
                (self.expr_as(value, want)?, want)
            }
            ExprKind::Text(_) => return refuse("Text can't be used on the graphics card.", e.span),
            _ => return refuse("This can't be used on the graphics card.", e.span),
        };
        self.note(elem);
        Ok((s, elem))
    }

    /// The checked type of an expression, as kept on the GPU.
    fn type_at(&self, e: &Expr) -> R<Elem> {
        let ty = self.info.expr(e.span).cloned().unwrap_or(Ty::Error);
        self.elem_of(&ty, e.span)
    }

    fn name(&mut self, n: &str, e: &Expr) -> R<(String, Elem)> {
        if let Some(v) = self.local(n) {
            if v.record.is_some() {
                return refuse(format!("A whole record can't be used as a value on the graphics card; use the fields of `{n}`."), e.span);
            }
            return Ok((v.wgsl.clone(), v.elem));
        }
        if let Some(k) = self.inputs.iter().position(|i| i.name == n) {
            match self.inputs[k].kind {
                InputKind::Scalar(elem) => return Ok((scalar(k, elem), elem)),
                InputKind::Reduce { .. } => {
                    return refuse(format!("A loop on the graphics card can't both change `{n}` and read it: its iterations run at the same time."), e.span);
                }
                _ => {}
            }
        }
        let Some(&ty) = self.outer.get(n) else {
            return refuse(format!("`{n}` can't be used on the graphics card."), e.span);
        };
        let elem = self.elem_of(ty, e.span)?;
        self.inputs.push(super::Input { name: n.to_string(), kind: InputKind::Scalar(elem) });
        Ok((scalar(self.inputs.len() - 1, elem), elem))
    }

    fn binary(&mut self, op: BinOp, left: &Expr, right: &Expr, e: &Expr) -> R<(String, Elem)> {
        match op {
            BinOp::And | BinOp::Or => {
                let (l, r) = (self.expr_as(left, Elem::Bool)?, self.expr_as(right, Elem::Bool)?);
                let sym = if op == BinOp::And { "&&" } else { "||" };
                Ok((format!("({l} {sym} {r})"), Elem::Bool))
            }
            BinOp::Concat => refuse("Text can't be used on the graphics card.", e.span),
            BinOp::Div => {
                let elem = if self.type_at(e)? == Elem::Single { Elem::Single } else { Elem::Dec };
                let (l, r) = (self.expr_as(left, elem)?, self.expr_as(right, elem)?);
                Ok((format!("div_{}({l}, {r})", suffix(elem)), elem))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let elem = self.type_at(e)?;
                let (l, r) = (self.expr_as(left, elem)?, self.expr_as(right, elem)?);
                let name = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    _ => "mul",
                };
                match elem {
                    Elem::Bool => refuse("Only numbers can be added or multiplied.", e.span),
                    _ => Ok((format!("{name}_{}({l}, {r})", suffix(elem)), elem)),
                }
            }
        }
    }

    fn compare(&mut self, op: CmpOp, left: &Expr, right: &Expr, e: &Expr) -> R<(String, Elem)> {
        let ((l, le), (r, re)) = (self.expr(left)?, self.expr(right)?);
        let (l, r) = if le != re {
            let wide = if le == Elem::Single || re == Elem::Single { Elem::Single } else { Elem::Dec };
            (convert(l, le, wide, left)?, convert(r, re, wide, right)?)
        } else {
            (l, r)
        };
        let sym = match op {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Gt => ">",
            CmpOp::Le => "<=",
            CmpOp::Ge => ">=",
        };
        if le == Elem::Bool && !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            return refuse("Booleans can only be compared with `is` and `is not`.", e.span);
        }
        Ok((format!("({l} {sym} {r})"), Elem::Bool))
    }

    /// `item i of list`: read through the list's checked loader.
    fn item(&mut self, index: &Expr, of: &Expr, e: &Expr) -> R<(String, Elem)> {
        let ExprKind::Name(list) = &of.kind else {
            return refuse("Only items of list variables can be read on the graphics card.", e.span);
        };
        let (k, elem) = self.list_input(list, of.span)?;
        if !self.is_own(index) {
            self.shared_reads.push((k, None, e.span));
        }
        let at = self.expr_as(index, Elem::Int)?;
        Ok((format!("ld{k}({at})"), elem))
    }

    fn length(&mut self, x: &Expr, e: &Expr) -> R<(String, Elem)> {
        let ExprKind::Name(list) = &x.kind else {
            return refuse("Only the length of a list variable can be used on the graphics card.", e.span);
        };
        let k = match self.record_list(list, x.span)? {
            Some(k) => k,
            None => self.list_input(list, x.span)?.0,
        };
        Ok((format!("i64(params.len{k})"), Elem::Int))
    }

    /// `round`, `floor of` or `ceiling of` a Decimal or Single, giving an Integer.
    fn whole_number(&mut self, f: &str, x: &Expr) -> R<(String, Elem)> {
        let (x, elem) = match self.expr(x)? {
            (s, Elem::Single) => (s, Elem::Single),
            (s, got) => (convert(s, got, Elem::Dec, x)?, Elem::Dec),
        };
        self.int64 = true;
        self.note(elem);
        Ok((format!("{f}_{}({x})", suffix(elem)), Elem::Int))
    }

    fn call(&mut self, call: &Call, e: &Expr) -> R<(String, Elem)> {
        let id = self.info.call(e.span).or_else(|| call.phrases.first().copied());
        let Some(id) = id.filter(|&id| id < self.tables.prelude_count) else {
            return refuse("Phrases you write can't be called on the graphics card yet; write the steps out in the loop.", e.span);
        };
        let name = self.tables.phrases[id].call_text();
        let arg = |i: usize| call.args.get(i);
        match (name.as_str(), arg(0), arg(1)) {
            ("length of _", Some(x), None) => self.length(x, e),
            ("quotient of _ and _" | "remainder of _ and _", Some(a), Some(b)) => {
                let (a, b) = (self.expr_as(a, Elem::Int)?, self.expr_as(b, Elem::Int)?);
                let f = if name.starts_with("quotient") { "quot_i" } else { "rem_i" };
                Ok((format!("{f}({a}, {b})"), Elem::Int))
            }
            ("absolute value of _", Some(x), None) => match self.expr(x)? {
                (s, Elem::Int) => Ok((format!("abs_i({s})"), Elem::Int)),
                (s, elem @ (Elem::Dec | Elem::Single)) => Ok((format!("abs({s})"), elem)),
                _ => refuse("Only a number has an absolute value.", e.span),
            },
            ("square root of _", Some(x), None) => {
                let elem = if self.type_at(e)? == Elem::Single { Elem::Single } else { Elem::Dec };
                Ok((format!("sqrt_{}({})", suffix(elem), self.expr_as(x, elem)?), elem))
            }
            ("smaller of _ and _" | "larger of _ and _", Some(a), Some(b)) => {
                let elem = self.type_at(e)?;
                let (a, b) = (self.expr_as(a, elem)?, self.expr_as(b, elem)?);
                let f = if name.starts_with("smaller") { "min" } else { "max" };
                match elem {
                    Elem::Bool => refuse("Only numbers can be compared this way.", e.span),
                    _ => Ok((format!("{f}_{}({a}, {b})", suffix(elem)), elem)),
                }
            }
            ("power of _ and _", Some(a), Some(b)) if self.type_at(e)? == Elem::Int => {
                let (a, b) = (self.expr_as(a, Elem::Int)?, self.expr_as(b, Elem::Int)?);
                Ok((format!("pow_i({a}, {b})"), Elem::Int))
            }
            ("power of _ and _", _, _) => refuse("Powers of Decimals and Singles can't be worked out on the graphics card yet.", e.span),
            ("round _", Some(x), None) => self.whole_number("round", x),
            ("floor of _", Some(x), None) => self.whole_number("floor", x),
            ("ceiling of _", Some(x), None) => self.whole_number("ceil", x),
            _ => refuse(format!("`{}` can't be used on the graphics card.", name.replace('_', "…")), e.span),
        }
    }
}

/// A Single constant, written so that it reads back exactly.
fn single_literal(x: f32) -> String {
    format!("{x:?}f")
}

/// A value of one type as another: an Integer can become a Decimal or a Single,
/// and a Decimal and a Single each other.
fn convert(s: String, got: Elem, want: Elem, e: &Expr) -> R<String> {
    match (got, want) {
        (g, w) if g == w => Ok(s),
        (Elem::Int, Elem::Single) => match s.strip_suffix("li").and_then(|n| n.parse::<i64>().ok()) {
            Some(n) => Ok(single_literal(n as f32)),
            None => Ok(format!("f32({s})")),
        },
        (Elem::Dec, Elem::Single) => Ok(format!("f32({s})")),
        (Elem::Single, Elem::Dec) => Ok(format!("f64({s})")),
        // naga can't convert a constant; write the literal as a Decimal instead.
        (Elem::Int, Elem::Dec) => match s.strip_suffix("li").and_then(|n| n.parse::<i64>().ok()) {
            Some(n) => Ok(format!("{:?}lf", n as f64)),
            None => Ok(format!("f64({s})")),
        },
        _ => refuse("This value has the wrong type for the graphics card here.", e.span),
    }
}

fn scalar(k: usize, elem: Elem) -> String {
    match elem {
        Elem::Bool => format!("(params.s{k} != 0u)"),
        Elem::Single => format!("params.s{k}"),
        _ => format!("params.s{k}"),
    }
}

fn wgsl_type(elem: Elem) -> &'static str {
    match elem {
        Elem::Int => "i64",
        Elem::Dec => "f64",
        Elem::Single => "f32",
        Elem::Bool => "u32",
    }
}

const INT_HELPERS: &str = "
fn add_i(a: i64, b: i64) -> i64 { let r = a + b; if (((a ^ r) & (b ^ r)) < 0li) { fail(); } return r; }
fn sub_i(a: i64, b: i64) -> i64 { let r = a - b; if (((a ^ b) & (a ^ r)) < 0li) { fail(); } return r; }
fn mul_i(a: i64, b: i64) -> i64 {
    if (a == 0li || b == 0li) { return 0li; }
    let r = a * b;
    if ((a == -1li && b < -9223372036854775807li) || (b == -1li && a < -9223372036854775807li) || r / b != a) { fail(); }
    return r;
}
fn neg_i(a: i64) -> i64 { if (a < -9223372036854775807li) { fail(); return 0li; } return -a; }
fn quot_i(a: i64, b: i64) -> i64 { if (b == 0li || (a < -9223372036854775807li && b == -1li)) { fail(); return 0li; } return a / b; }
fn rem_i(a: i64, b: i64) -> i64 { if (b == 0li || (a < -9223372036854775807li && b == -1li)) { fail(); return 0li; } return a % b; }
fn abs_i(a: i64) -> i64 { if (a < -9223372036854775807li) { fail(); return 0li; } return select(a, -a, a < 0li); }
fn min_i(a: i64, b: i64) -> i64 { return select(b, a, a < b); }
fn max_i(a: i64, b: i64) -> i64 { return select(b, a, a > b); }
fn pow_i(a: i64, b: i64) -> i64 {
    if (b < 0li) { fail(); return 0li; }
    var base = a; var e = b; var r = 1li;
    loop {
        if (e == 0li || atomicLoad(&failed) != 0u) { break; }
        if ((e & 1li) == 1li) { r = mul_i(r, base); }
        e = e >> 1u;
        if (e > 0li) { base = mul_i(base, base); }
    }
    return r;
}
";

// GPU compilers may fuse `a * b + c` into one step that rounds once, which gives
// different results from the CPU's. So each product's bits pass through an `|`
// with `params.zero`: it is always 0, but the compiler can't know that, so the
// product must be rounded first, as on the CPU.
const DEC_HELPERS: &str = "
fn add_d(a: f64, b: f64) -> f64 { return a + b; }
fn sub_d(a: f64, b: f64) -> f64 { return a - b; }
fn mul_d(a: f64, b: f64) -> f64 { return bitcast<f64>(bitcast<u64>(a * b) | u64(params.zero)); }
fn div_d(a: f64, b: f64) -> f64 { if (b == 0.0lf) { fail(); return 0.0lf; } return a / b; }
fn sqrt_d(a: f64) -> f64 { if (a < 0.0lf) { fail(); return 0.0lf; } return sqrt(a); }
fn min_d(a: f64, b: f64) -> f64 { return select(b, a, a < b); }
fn max_d(a: f64, b: f64) -> f64 { return select(b, a, a > b); }
";

const SINGLE_HELPERS: &str = "
fn add_s(a: f32, b: f32) -> f32 { return a + b; }
fn sub_s(a: f32, b: f32) -> f32 { return a - b; }
fn mul_s(a: f32, b: f32) -> f32 { return bitcast<f32>(bitcast<u32>(a * b) | params.zero); }
fn div_s(a: f32, b: f32) -> f32 { if (b == 0.0f) { fail(); return 0.0f; } return a / b; }
fn sqrt_s(a: f32) -> f32 { if (a < 0.0f) { fail(); return 0.0f; } return sqrt(a); }
fn min_s(a: f32, b: f32) -> f32 { return select(b, a, a < b); }
fn max_s(a: f32, b: f32) -> f32 { return select(b, a, a > b); }
";

/// Single to Integer, which needs both.
const SINGLE_INT_HELPERS: &str = "
fn to_int_s(t: f32) -> i64 {
    if (!(t >= -9223372036854775808.0f && t < 9223372036854775808.0f)) { fail(); return 0li; }
    return i64(t);
}
fn floor_s(a: f32) -> i64 { return to_int_s(floor(a)); }
fn ceil_s(a: f32) -> i64 { return to_int_s(ceil(a)); }
fn round_s(a: f32) -> i64 {
    let f = floor(abs(a));
    let r = select(f, f + 1.0f, abs(a) - f >= 0.5f);
    return to_int_s(select(r, -r, a < 0.0f));
}
";

/// Decimal to Integer, which needs both.
const MIXED_HELPERS: &str = "
fn to_int_d(t: f64) -> i64 {
    if (!(t >= -9223372036854775808.0lf && t < 9223372036854775808.0lf)) { fail(); return 0li; }
    return i64(t);
}
fn floor_d(a: f64) -> i64 { return to_int_d(floor(a)); }
fn ceil_d(a: f64) -> i64 { return to_int_d(ceil(a)); }
fn round_d(a: f64) -> i64 {
    let f = floor(abs(a));
    let r = select(f, f + 1.0lf, abs(a) - f >= 0.5lf);
    return to_int_d(select(r, -r, a < 0.0lf));
}
";

/// The whole kernel: parameters, buffers, helpers and the entry point.
pub(super) fn kernel_source(tx: &Tx, shape: &Shape) -> String {
    let mut src = String::new();
    if tx.float64 {
        src.push_str("enable wgpu_f64;\n\n");
    }
    params_struct(&mut src, tx, shape);
    src.push_str("@group(0) @binding(0) var<storage, read> params: Params;\n");
    src.push_str("@group(0) @binding(1) var<storage, read_write> failed: atomic<u32>;\n");
    bindings(&mut src, tx);
    src.push_str("var<private> index: u32;\nvar<private> lid: u32;\n");
    src.push_str("\nfn fail() { atomicStore(&failed, 1u); }\n");
    if tx.int64 {
        src.push_str(INT_HELPERS);
        loaders(&mut src, tx);
    }
    if tx.float64 {
        src.push_str(DEC_HELPERS);
    }
    if tx.int64 && tx.float64 {
        src.push_str(MIXED_HELPERS);
    }
    if tx.single {
        src.push_str(SINGLE_HELPERS);
    }
    if tx.int64 && tx.single {
        src.push_str(SINGLE_INT_HELPERS);
    }
    entry(&mut src, tx);
    src
}

/// The parameters: every field takes 8 bytes, so the layout is the order written (see `device`).
fn params_struct(src: &mut String, tx: &Tx, shape: &Shape) {
    src.push_str("struct Params {\n    count: u32,\n    zero: u32,\n");
    if *shape == Shape::Range {
        src.push_str("    first: i64,\n    step: i64,\n");
    }
    for (k, input) in tx.inputs.iter().enumerate() {
        let _ = match input.kind {
            InputKind::Scalar(Elem::Bool) => writeln!(src, "    s{k}: u32,\n    sp{k}: u32,"),
            InputKind::Scalar(Elem::Single) => writeln!(src, "    s{k}: f32,\n    sp{k}: u32,"),
            InputKind::Scalar(elem) => writeln!(src, "    s{k}: {},", wgsl_type(elem)),
            InputKind::List { .. } | InputKind::Records { .. } => writeln!(src, "    len{k}: u32,\n    lp{k}: u32,"),
            InputKind::Reduce { .. } => Ok(()),
        };
    }
    src.push_str("}\n\n");
}

/// The storage buffers, in the order of `parts`.
fn bindings(src: &mut String, tx: &Tx) {
    for (i, (k, part)) in parts(&tx.inputs).into_iter().enumerate() {
        let binding = i + 2;
        let (name, access, ty) = match (&tx.inputs[k].kind, part) {
            (InputKind::List { elem, written }, _) => (format!("l{k}"), *written, wgsl_type(*elem)),
            (InputKind::Records { fields }, Part::Field(f)) => (format!("l{k}_{f}"), fields[f].written, wgsl_type(fields[f].elem)),
            (_, Part::Sums) => (format!("rs{k}"), true, "i64"),
            (InputKind::Reduce { elem, .. }, Part::Values) => (format!("rv{k}"), true, wgsl_type(*elem)),
            (_, _) => (format!("rf{k}"), true, "u32"),
        };
        let access = if access { "read_write" } else { "read" };
        let _ = writeln!(src, "@group(0) @binding({binding}) var<storage, {access}> {name}: array<{ty}>;");
    }
}

/// `ld{k}(i)` for each list (and `ld{k}_{f}(i)` for each field of a list of
/// records): the item at Integer position `i`, failing outside the list.
fn loaders(src: &mut String, tx: &Tx) {
    let one = |src: &mut String, k: usize, name: &str, elem: Elem| {
        let (ty, zero) = match elem {
            Elem::Int => ("i64", "0li"),
            Elem::Dec => ("f64", "0.0lf"),
            Elem::Single => ("f32", "0.0f"),
            Elem::Bool => ("bool", "false"),
        };
        let read = match elem {
            Elem::Bool => format!("(l{name}[u32(i - 1li)] != 0u)"),
            _ => format!("l{name}[u32(i - 1li)]"),
        };
        let _ = writeln!(src, "fn ld{name}(i: i64) -> {ty} {{ if (i < 1li || i > i64(params.len{k})) {{ fail(); return {zero}; }} return {read}; }}");
    };
    for (k, input) in tx.inputs.iter().enumerate() {
        match &input.kind {
            InputKind::List { elem, .. } => one(src, k, &k.to_string(), *elem),
            InputKind::Records { fields } => {
                for (f, field) in fields.iter().enumerate() {
                    one(src, k, &format!("{k}_{f}"), field.elem);
                }
            }
            _ => {}
        }
    }
}

/// The loop body as `run()`, and the entry point: one thread per iteration,
/// then each workgroup's reductions.
fn entry(src: &mut String, tx: &Tx) {
    let reductions: Vec<_> = tx
        .inputs
        .iter()
        .enumerate()
        .filter_map(|(k, i)| match i.kind {
            InputKind::Reduce { elem, op } => Some((k, elem, op)),
            _ => None,
        })
        .collect();
    for &(k, elem, op) in &reductions {
        super::reduce::helpers(src, k, elem, op);
    }
    src.push_str("\nfn run() {\n");
    src.push_str(&tx.body);
    src.push_str("}\n\n@compute @workgroup_size(64)\n");
    src.push_str("fn main(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local: u32, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {\n");
    src.push_str("    index = gid.x + gid.y * groups.x * 64u;\n    lid = local;\n");
    for &(k, elem, op) in &reductions {
        src.push_str(&super::reduce::clear(k, elem, op));
    }
    src.push_str("    if (index < params.count && atomicLoad(&failed) == 0u) { run(); }\n");
    let grouped: Vec<_> = reductions.iter().filter(|r| super::reduce::per_group(r.1)).collect();
    if !grouped.is_empty() {
        src.push_str("    workgroupBarrier();\n    if (lid == 0u) {\n        let g = wid.x + wid.y * groups.x;\n");
        for (k, _, _) in grouped {
            let _ = writeln!(src, "        fold{k}(g);");
        }
        src.push_str("    }\n");
    }
    src.push_str("}\n");
}
