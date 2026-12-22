//! GPU loops (Phase 5): `on the graphics card, for each …:`.
//!
//! After type checking, each GPU loop is translated to a WGSL compute kernel
//! (`translate`), one GPU thread per iteration. The translator is also the
//! checker: what it can't translate is reported in English (E0218), so a
//! program that checks has a kernel for every GPU loop.
//!
//! At run time (`device`), the interpreter, the JIT and built programs all hand
//! the loop's inputs to [`run`]. It runs the kernel through `wgpu` (Vulkan,
//! DirectX 12 or Metal, where `wgpu` compiles the WGSL to SPIR-V or the native
//! shader language) and gives back whether it did. When it didn't (no GPU, a GPU
//! without the 64-bit numbers the loop uses, or an iteration that failed) the
//! caller runs the loop on the CPU as an ordinary loop. A failure is therefore
//! reported exactly as it always is, and results never depend on the GPU.

mod buffers;
#[cfg_attr(target_arch = "wasm32", path = "device_browser.rs")]
mod device;
mod names;
mod records;
mod reduce;
mod texpr;
mod translate;

use std::collections::HashMap;

use crate::ast::{Item, Program, RecordDef, Stmt, StmtKind};
use crate::check::TypeInfo;
use crate::diag::Diagnostic;
use crate::parser::Tables;

pub use device::run;
pub use names::each_stmt;
pub(crate) use names::mentioned;

/// How a value is kept on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elem {
    /// Integer: `i64` (needs 64-bit integer support).
    Int,
    /// Decimal: `f64` (needs 64-bit float support).
    Dec,
    /// Single: `f32`, which every GPU has.
    Single,
    /// Boolean: `u32` in buffers, `bool` in code.
    Bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputKind {
    /// A number or Boolean made outside the loop, read by it.
    Scalar(Elem),
    /// A list made outside the loop; `written` when the loop sets its items.
    List { elem: Elem, written: bool },
    /// A list of records made outside the loop: one buffer for each field the
    /// loop uses.
    Records { fields: Vec<RecordField> },
    /// A variable made outside the loop that its iterations add to, or keep the
    /// larger or smaller of (see `reduce`).
    Reduce { elem: Elem, op: ReduceOp },
}

impl InputKind {
    /// Whether running the loop changes the variable.
    pub fn is_written(&self) -> bool {
        match self {
            InputKind::Scalar(_) => false,
            InputKind::List { written, .. } => *written,
            InputKind::Records { fields } => fields.iter().any(|f| f.written),
            InputKind::Reduce { .. } => true,
        }
    }
}

/// A field of the records of a list, as the GPU keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordField {
    pub name: String,
    /// Its position among the record type's fields.
    pub position: usize,
    pub elem: Elem,
    pub written: bool,
}

/// How the iterations of a loop change a variable made outside it. Each is worked
/// out so the result is exactly what the loop gives on the CPU, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReduceOp {
    /// `add … to v` and `subtract … from v`, on an Integer.
    Add,
    /// `set v to larger of v and …` (`old_first`) or `larger of … and v`.
    Larger { old_first: bool },
    /// `set v to smaller of v and …` (`old_first`) or `smaller of … and v`.
    Smaller { old_first: bool },
}

/// One buffer of a kernel, after the parameters and the failure flag, in binding
/// order: the host and the kernel source both follow this list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// A list's items.
    List,
    /// One field of a list of records (index into its `fields`).
    Field(usize),
    /// Per workgroup: an Integer sum, its largest and its smallest running total.
    Sums,
    /// Per workgroup (Integers) or per iteration: the value it gave.
    Values,
    /// Per workgroup or per iteration: whether it gave a value.
    Flags,
}

/// The buffers of a kernel's inputs, in binding order: (input index, part).
pub fn parts(inputs: &[Input]) -> Vec<(usize, Part)> {
    let mut out = Vec::new();
    for (k, input) in inputs.iter().enumerate() {
        match &input.kind {
            InputKind::Scalar(_) => {}
            InputKind::List { .. } => out.push((k, Part::List)),
            InputKind::Records { fields } => out.extend((0..fields.len()).map(|f| (k, Part::Field(f)))),
            InputKind::Reduce { elem, op } if *op == ReduceOp::Add && reduce::per_group(*elem) => out.push((k, Part::Sums)),
            InputKind::Reduce { .. } => out.extend([(k, Part::Values), (k, Part::Flags)]),
        }
    }
    out
}

/// A variable from outside the loop that the kernel uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: String,
    pub kind: InputKind,
}

/// What the loop counts over.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// `for each x in list`: one iteration per item of the input at this index.
    Each { list: usize },
    /// `for each i from a to b by s`: the caller works out `a`, `b` and `s`.
    Range,
}

/// A GPU loop translated to a compute kernel.
#[derive(Clone, Debug, PartialEq)]
pub struct Kernel {
    pub wgsl: String,
    pub inputs: Vec<Input>,
    pub shape: Shape,
    /// Whether the kernel uses Integers (64-bit integers on the GPU).
    pub int64: bool,
    /// Whether the kernel uses Decimals (64-bit floats on the GPU).
    pub float64: bool,
}

/// The kernel of each GPU loop, by the span of its `on the graphics card` statement.
pub type Kernels = HashMap<(usize, usize), Kernel>;

/// The kernel for a GPU loop statement, if there is one.
pub fn kernel_for<'k>(kernels: &'k Kernels, stmt: &Stmt) -> Option<&'k Kernel> {
    kernels.get(&(stmt.span.start, stmt.span.end))
}

/// Translates every GPU loop of a checked program. Gives the kernels, and the
/// reasons for any loop that can't run on the graphics card.
pub fn kernels(program: &Program, tables: &Tables, info: &TypeInfo) -> (Kernels, Vec<Diagnostic>) {
    let records: HashMap<&str, &RecordDef> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Record(def) => Some((def.name.name.as_str(), def)),
            _ => None,
        })
        .collect();
    let mut kernels = Kernels::new();
    let mut problems = Vec::new();
    let mut visit = |stmt: &Stmt| {
        let StmtKind::OnGpu(block) = &stmt.kind else { return };
        let Some(inner) = block.first() else { return };
        let outer = info.gpu_outer.get(&(stmt.span.start, stmt.span.end));
        match translate::translate(inner, tables, info, outer.map_or(&[][..], Vec::as_slice), &records) {
            Ok(kernel) => {
                kernels.insert((stmt.span.start, stmt.span.end), kernel);
            }
            Err(problem) => problems.push(problem),
        }
    };
    for item in &program.items {
        match item {
            Item::Stmt(s) => each_stmt(std::slice::from_ref(s.as_ref()), &mut visit),
            Item::Phrase(def) => each_stmt(&def.body, &mut visit),
            Item::Test(test) => each_stmt(&test.body, &mut visit),
            Item::Record(_) | Item::Choice(_) | Item::Use(_) => {}
        }
    }
    (kernels, problems)
}

/// Whether a program has any GPU loop (so the work of translating can be skipped).
pub fn has_gpu_loops(program: &Program) -> bool {
    let mut found = false;
    let mut visit = |stmt: &Stmt| found |= matches!(stmt.kind, StmtKind::OnGpu(_));
    for item in &program.items {
        match item {
            Item::Stmt(s) => each_stmt(std::slice::from_ref(s.as_ref()), &mut visit),
            Item::Phrase(def) => each_stmt(&def.body, &mut visit),
            Item::Test(test) => each_stmt(&test.body, &mut visit),
            Item::Record(_) | Item::Choice(_) | Item::Use(_) => {}
        }
    }
    found
}

#[cfg(test)]
mod tests;
