//! Phase 3: native code (research §6). Checked HUCO is lowered to MIR, compiled
//! to machine code with Cranelift and run in memory.

mod codegen;
mod codegen_rt;
mod lower;
mod lower_call;
mod lower_expr;
mod lower_flow;
mod lower_stmt;
pub mod mir;
mod runtime;
mod runtime_values;

pub use lower::{lower_program, Unsupported};

use crate::check::TypeInfo;
use crate::parser::ParseOutput;

/// Why a program could not be run as native code.
#[derive(Debug)]
pub enum NativeError {
    /// The program uses something the native backend can't compile yet.
    Unsupported(Unsupported),
    /// Cranelift could not compile the program (a bug in HUCO, not in the program).
    Codegen(String),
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
    runtime::install(runtime::Program {
        file: run.file.to_string(),
        src: run.src.to_string(),
        sites: module.sites,
        texts: module.texts,
        types: module.types,
        shapes: module.shapes,
        args: run.args,
        seed: run.seed,
    });
    compiled.run_main();
    runtime::finish();
    Ok(())
}
