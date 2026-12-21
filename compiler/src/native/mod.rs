//! Phase 3: native code (research §6). Checked HUCO is lowered to MIR, compiled
//! to machine code with Cranelift and run in memory.

mod aot;
pub mod aot_entry;
mod alias;
mod borrow;
mod codegen;
mod codegen_rt;
mod llvm;
mod llvm_catch;
mod llvm_fn;
mod llvm_ops;
mod lower;
mod lower_alias;
mod lower_view;
mod lower_call;
mod lower_expr;
mod lower_flow;
mod lower_gpu;
mod lower_stmt;
pub mod mir;
mod runtime;
mod runtime_gpu;
mod runtime_paths;
mod runtime_records;
mod runtime_values;

pub use lower::{lower_program, Unsupported};

use std::rc::Rc;

use crate::check::TypeInfo;
use crate::interp::value::RecordShape;
use crate::parser::ParseOutput;
use mir::Module;

/// Why a program could not be run or built as native code.
#[derive(Debug)]
pub enum NativeError {
    /// The program uses something the native backend can't compile yet.
    Unsupported(Unsupported),
    /// Cranelift could not compile the program (a bug in HUCO, not in the program).
    Codegen(String),
    /// `huco build` could not make the program file (a missing tool, or a bug in HUCO).
    Build(String),
}

/// What a native run needs besides the checked program.
pub struct RunInfo<'a> {
    pub src: &'a str,
    pub file: &'a str,
    pub args: Vec<String>,
    pub seed: Option<u64>,
}

/// Compiles a checked program to machine code and runs it.
///
/// On success the program has finished normally. A failure or `end program`
/// inside the program ends the process with the right exit code, the same way
/// the interpreter's `huco run` does.
pub fn run(parsed: &ParseOutput, info: &TypeInfo, run: RunInfo) -> Result<(), NativeError> {
    let module = lower_program(&parsed.program, &parsed.tables, info, run.src).map_err(NativeError::Unsupported)?;
    let compiled = codegen::compile(&module).map_err(NativeError::Codegen)?;
    install(module, run);
    compiled.run_main();
    runtime::finish();
    Ok(())
}

/// Compiles a checked program to a standalone program file at `out`, through LLVM
/// (`huco build`). The file carries the program's source, which the runtime reads
/// again when it starts to rebuild its tables.
pub fn build(parsed: &ParseOutput, info: &TypeInfo, src: &str, file: &str, out: &std::path::Path) -> Result<(), NativeError> {
    let module = lower_program(&parsed.program, &parsed.tables, info, src).map_err(NativeError::Unsupported)?;
    let ir = llvm::emit(&module, src, file);
    aot::link(&ir, out).map_err(NativeError::Build)
}

/// Gives the runtime the program's tables and what it needs to report failures.
fn install(module: Module, run: RunInfo) {
    let shapes = module.shapes.into_iter().map(|s| Rc::new(RecordShape { ty: s.name, choice: s.choice, fields: s.fields }));
    let tables = runtime::Tables { texts: module.texts, types: module.types, shapes: shapes.collect(), kernels: module.kernels };
    let program = runtime::Program {
        file: run.file.to_string(),
        src: run.src.to_string(),
        sites: module.sites,
        args: run.args,
        seed: run.seed,
    };
    runtime::install(program, tables);
}
