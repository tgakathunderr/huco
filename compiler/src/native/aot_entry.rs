//! Where programs made by `huco build` start. This is part of the runtime library
//! (`huco_rt.lib`) linked into each program; the program's own `main` calls
//! `huco_aot_main` with its source and its table of runtime functions.

use std::thread;

use super::codegen_rt::table;
use super::lower::lower_program;
use super::{install, runtime, RunInfo};

/// The runtime's global compiled programs read by name: whether a failure is on
/// its way to a `try` handler.
pub use super::runtime::FAILING;
use crate::check::check_program_typed;
use crate::parser::parse_source;

/// Phrase calls nest deeply in recursive programs, so the program gets a large
/// stack, as `huco run` gives the interpreter.
const STACK_BYTES: usize = 512 * 1024 * 1024;

/// The exit code when the program and this runtime don't belong together.
const MISMATCH: i32 = 70;

/// The exit code when the program's thread stopped without a HUCO failure.
const CRASHED: i32 = 101;

fn mismatch() -> i32 {
    eprintln!("This program was built by a different version of HUCO. Build it again with `huco build`.");
    MISMATCH
}

/// Fills the program's runtime table and runs its main program.
///
/// # Safety
///
/// `src` and `file` must point to `src_len` and `file_len` bytes, and `table` to
/// `table_len` writable function pointers, all valid for the whole run; `main` must
/// be the program's compiled main program. Programs `huco build` makes do this.
#[no_mangle]
pub unsafe extern "C" fn huco_aot_main(
    src: *const u8,
    src_len: usize,
    file: *const u8,
    file_len: usize,
    rt: *mut *const u8,
    rt_len: usize,
    main: extern "C" fn(),
) -> i32 {
    // SAFETY: the caller passes its own constants, of these lengths (see above).
    let (src, file) = unsafe { (std::slice::from_raw_parts(src, src_len), std::slice::from_raw_parts(file, file_len)) };
    let (Ok(src), Ok(file)) = (std::str::from_utf8(src), std::str::from_utf8(file)) else { return mismatch() };
    let fns = table();
    if fns.len() != rt_len {
        return mismatch();
    }
    for (i, f) in fns.iter().enumerate() {
        // SAFETY: `rt` has room for `rt_len` pointers, and `i` is below it.
        unsafe { rt.add(i).write(f.addr) };
    }
    let (src, file) = (src.to_string(), file.to_string());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let worker = thread::Builder::new().stack_size(STACK_BYTES).spawn(move || start(&src, &file, args, main));
    match worker.map(thread::JoinHandle::join) {
        Ok(Ok(code)) => code,
        _ => {
            eprintln!("The program stopped unexpectedly.");
            CRASHED
        }
    }
}

/// Rebuilds the runtime's tables from the source (lowering gives the same texts,
/// sites, types and shapes every time), then runs the program.
fn start(src: &str, file: &str, args: Vec<String>, main: extern "C" fn()) -> i32 {
    let parsed = parse_source(src);
    if parsed.diagnostics.iter().any(|d| !d.is_warning()) {
        return mismatch();
    }
    let (diagnostics, info) = check_program_typed(&parsed.program, &parsed.tables, src);
    if diagnostics.iter().any(|d| !d.is_warning()) {
        return mismatch();
    }
    let Ok(module) = lower_program(&parsed.program, &parsed.tables, &info, src) else { return mismatch() };
    let seed = std::env::var("HUCO_SEED").ok().and_then(|s| s.trim().parse().ok());
    install(module, RunInfo { src, file, args, seed });
    main();
    runtime::finish();
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(src: &str) -> super::super::mir::Module {
        let parsed = parse_source(src);
        let (_, info) = check_program_typed(&parsed.program, &parsed.tables, src);
        lower_program(&parsed.program, &parsed.tables, &info, src).expect("the program lowers")
    }

    /// A built program rebuilds its tables by lowering its source again as it starts,
    /// so lowering must give the same module every time.
    #[test]
    fn lowering_the_same_source_gives_the_same_module() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/examples");
        for name in ["16-records", "17-choices", "18-maps", "27-types-and-generics", "30-bank-account"] {
            let src = std::fs::read_to_string(examples.join(format!("{name}.huco"))).expect("the example exists");
            assert_eq!(lowered(&src), lowered(&src), "{name} lowers differently each time");
        }
    }
}
