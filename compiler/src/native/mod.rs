//! Phase 3: native code (research §6). Checked HUCO is lowered to MIR, compiled
//! to machine code with Cranelift and run in memory.

mod codegen;
mod lower;
mod lower_expr;
pub mod mir;
mod runtime;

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

/// Compiles a checked program to machine code and runs it.
///
/// On success the program has finished normally. A failure or `end program`
/// inside the program ends the process with the right exit code, the same way
/// the interpreter's `huco run` does.
pub fn run(parsed: &ParseOutput, info: &TypeInfo, src: &str, file: &str, seed: Option<u64>) -> Result<(), NativeError> {
    let module = lower_program(&parsed.program, &parsed.tables, info, src).map_err(NativeError::Unsupported)?;
    let compiled = codegen::compile(&module).map_err(NativeError::Codegen)?;
    runtime::install(file, src, module.sites.clone(), seed);
    compiled.run_main();
    runtime::finish();
    Ok(())
}
