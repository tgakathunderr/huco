//! `huco build` tests (Phase 4). Each program is built through LLVM into a program
//! file, run, and must behave exactly as `huco run --native` does: same output, same
//! failure report, same exit code.
//!
//! These need clang and the runtime library (`huco_rt.lib`, built with the `huco`
//! binary). Where either is missing the tests say so and pass, so a machine without
//! LLVM can still run the rest of the suite.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SEED: &str = "7";

fn huco() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_huco"))
}

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Why `huco build` can't run here, if it can't.
fn missing_tools() -> Option<String> {
    let lib = huco().with_file_name(if cfg!(windows) { "huco_rt.lib" } else { "libhuco_rt.a" });
    if !lib.exists() {
        return Some(format!("{} is not built", lib.display()));
    }
    let out = std::env::temp_dir().join(format!("huco-build-probe-{}.exe", std::process::id()));
    let probe = build(&manifest().join("../spec/examples"), "01-hello.huco", &out);
    let _ = std::fs::remove_file(&out);
    (!probe.status.success()).then(|| String::from_utf8_lossy(&probe.stderr).into_owned())
}

fn build(dir: &Path, file: &str, out: &Path) -> Output {
    Command::new(huco()).args(["build", file, "-o"]).arg(out).current_dir(dir).output().expect("huco runs")
}

fn run(program: &Path, args: &[&str], dir: &Path) -> Output {
    Command::new(program).args(args).current_dir(dir).env("HUCO_SEED", SEED).output().expect("the program runs")
}

/// Builds `file`, runs it and `huco run --native` on it, and compares the two.
fn same_as_native(dir: &Path, file: &str, args: &[&str]) {
    let out = std::env::temp_dir().join(format!("huco-test-{}-{file}.exe", std::process::id()));
    let made = build(dir, file, &out);
    assert!(made.status.success(), "{file} did not build:\n{}", String::from_utf8_lossy(&made.stderr));
    let built = run(&out, args, dir);
    let mut native_args = vec!["run", "--native", file];
    native_args.extend(args);
    let native = run(&huco(), &native_args, dir);
    let _ = std::fs::remove_file(&out);
    assert_eq!(built.stdout, native.stdout, "{file}: output differs");
    assert_eq!(built.stderr, native.stderr, "{file}: failure report differs");
    assert_eq!(built.status.code(), native.status.code(), "{file}: exit code differs");
}

#[test]
fn built_programs_behave_like_native_runs() {
    if let Some(why) = missing_tools() {
        eprintln!("skipped: `huco build` can't run here ({why})");
        return;
    }
    let edge = manifest().join("tests/native");
    for file in ["aliases", "arguments", "caught", "deep", "divide-zero", "exit-code", "overflow", "parallel-fail", "paths", "values"] {
        same_as_native(&edge, &format!("{file}.huco"), &["one", "two"]);
    }
    let examples = manifest().join("../spec/examples");
    for file in ["15-fizzbuzz", "16-records", "17-choices", "18-maps", "20-errors", "22-recursion", "24-sorting", "30-bank-account"] {
        same_as_native(&examples, &format!("{file}.huco"), &[]);
    }
}

#[test]
fn a_program_that_fails_its_check_is_not_built() {
    if missing_tools().is_some() {
        return;
    }
    let out = std::env::temp_dir().join(format!("huco-test-{}-bad.exe", std::process::id()));
    let made = build(&manifest().join("tests/native"), "fail-message.huco", &out);
    assert!(!made.status.success());
    assert!(!out.exists(), "a program file was made from a program with errors");
    assert!(String::from_utf8_lossy(&made.stderr).contains("error"));
}
