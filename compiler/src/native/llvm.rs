//! Phase 4: a MIR module as LLVM IR text, for `huco build`. clang optimizes it and
//! links it with HUCO's runtime library into a standalone program.
//!
//! The program calls the runtime through a table (`@rt`) that the runtime fills
//! when the program starts, in the order `codegen_rt::table` gives; so the names of
//! the runtime's Rust functions never need to match symbols here.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::codegen_rt::table;
use super::llvm_catch::catching_phrases;
use super::llvm_fn::{FnEmit, RtIndex, Shared};
use super::mir::{MTy, Module};

/// The LLVM type a machine value of this type is kept in.
pub(super) fn lt(t: MTy) -> &'static str {
    match t {
        MTy::Int | MTy::Val => "i64",
        MTy::Dec => "double",
        MTy::Single => "float",
        MTy::Bool => "i8",
    }
}

/// A Decimal constant, exactly (LLVM reads doubles in hexadecimal bit form).
pub(super) fn dec(d: f64) -> String {
    format!("0x{:016X}", d.to_bits())
}

/// Bytes as an LLVM string constant body (`c"..."`).
fn bytes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_graphic() && b != b'"' && b != b'\\' || b == b' ' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "\\{b:02X}");
        }
    }
    out
}

/// The whole program as LLVM IR. `src` and `file` are kept in the program, so the
/// runtime can rebuild its tables and report failures as `huco run` does.
pub(super) fn emit(m: &Module, src: &str, file: &str) -> String {
    let fns = table();
    let rt = RtIndex { index: fns.iter().enumerate().map(|(i, f)| (f.name, i)).collect::<HashMap<_, _>>(), len: fns.len() };
    let shared = Shared { rt, catching: catching_phrases(m) };
    let mut ir = String::new();
    let _ = writeln!(ir, "; HUCO program {file}, made by `huco build`\n");
    let _ = writeln!(ir, "@rt = internal global [{} x ptr] zeroinitializer, align 8", shared.rt.len);
    let _ = writeln!(ir, "@src = private constant [{} x i8] c\"{}\"", src.len(), bytes(src));
    let _ = writeln!(ir, "@file = private constant [{} x i8] c\"{}\"", file.len(), bytes(file));
    let _ = writeln!(ir, "@huco_failing = external global i8\n");
    for (i, func) in m.functions.iter().enumerate() {
        let _ = writeln!(ir, "; {}", func.name.replace('\n', " "));
        ir.push_str(&FnEmit::emit(m, func, i, &shared));
        ir.push('\n');
    }
    let _ = writeln!(
        ir,
        "define internal void @huco_main() {{\n  call {} @huco_f0(i64 0, i64 -1)\n  ret void\n}}\n\n\
         define i32 @main() {{\n  %code = call i32 @huco_aot_main(ptr @src, i64 {}, ptr @file, i64 {}, ptr @rt, i64 {}, ptr @huco_main)\n  ret i32 %code\n}}\n",
        super::llvm_fn::ret_type(shared.catching[0], &m.functions[0]),
        src.len(),
        file.len(),
        shared.rt.len
    );
    ir.push_str("declare i32 @huco_aot_main(ptr, i64, ptr, i64, ptr, i64, ptr)\n");
    ir.push_str("declare void @llvm.trap() cold noreturn nounwind\n");
    ir.push_str("declare double @llvm.fabs.f64(double)\ndeclare double @llvm.sqrt.f64(double)\ndeclare float @llvm.fabs.f32(float)\n");
    // Branch weights: a failure check almost never fails.
    ir.push_str("!0 = !{!\"branch_weights\", i32 1, i32 2000}\n");
    for op in ["sadd", "ssub", "smul"] {
        let _ = writeln!(ir, "declare {{i64, i1}} @llvm.{op}.with.overflow.i64(i64, i64)");
    }
    ir
}

#[cfg(test)]
mod tests {
    use super::{bytes, dec};

    #[test]
    fn strings_and_decimals_are_written_exactly() {
        assert_eq!(bytes("say \"hi\"\n"), "say \\22hi\\22\\0A");
        assert_eq!(dec(1.5), "0x3FF8000000000000");
    }
}
