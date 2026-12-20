//! Native code tests (Phase 3). Each program runs as `huco run --native` in a child
//! process, because compiled programs end the process themselves on a failure.
//!
//! The rule under test: a program compiled to machine code prints exactly what the
//! interpreter prints, fails with exactly the same report, and exits with the same code.

use std::path::{Path, PathBuf};
use std::process::Command;

const SEED: &str = "7";

/// Spec examples the native backend compiles today.
const NATIVE_EXAMPLES: [&str; 11] = [
    "01-hello",
    "03-arithmetic",
    "04-if-otherwise",
    "05-repeat",
    "06-while",
    "08-counting-loop",
    "14-predicate-phrase",
    "15-fizzbuzz",
    "22-recursion",
    "25-tests",
    "28-parallel",
];

struct Run {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn huco(args: &[&str], dir: &Path) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_huco"))
        .args(args)
        .current_dir(dir)
        .env("HUCO_SEED", SEED)
        .output()
        .expect("the huco binary runs");
    Run {
        stdout: String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("stderr is UTF-8"),
        code: output.status.code(),
    }
}

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn native_examples_print_their_checked_output() {
    let examples = manifest().join("../spec/examples");
    for name in NATIVE_EXAMPLES {
        let run = huco(&["run", "--native", &format!("{name}.huco")], &examples);
        let expected = std::fs::read_to_string(manifest().join(format!("tests/expected/{name}.out")))
            .expect("expected output exists")
            .replace("\r\n", "\n");
        assert_eq!(run.code, Some(0), "{name} failed:\n{}", run.stderr);
        assert_eq!(run.stdout, expected, "{name} printed something different natively");
    }
}

/// Each program in tests/native/ runs both ways and must behave identically.
#[test]
fn native_code_matches_the_interpreter_on_edge_cases() {
    let dir = manifest().join("tests/native");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/native exists")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "huco"))
        .collect();
    files.sort();
    assert!(files.len() >= 8, "edge-case programs are missing");
    for path in files {
        let file = path.file_name().and_then(|f| f.to_str()).expect("file name");
        let interp = huco(&["run", file], &dir);
        let native = huco(&["run", "--native", file], &dir);
        assert_eq!(native.stdout, interp.stdout, "{file}: output differs");
        assert_eq!(native.stderr, interp.stderr, "{file}: failure report differs");
        assert_eq!(native.code, interp.code, "{file}: exit code differs");
    }
}

#[test]
fn failures_are_reported_at_the_right_line() {
    let dir = manifest().join("tests/native");
    let run = huco(&["run", "--native", "overflow.huco"], &dir);
    assert_eq!(run.code, Some(1));
    assert!(run.stderr.contains("line 3 of overflow.huco"), "{}", run.stderr);
    assert!(run.stderr.contains("This number got too big for an Integer."));

    let run = huco(&["run", "--native", "deep.huco"], &dir);
    assert!(run.stderr.contains("too deeply"), "{}", run.stderr);

    let run = huco(&["run", "--native", "exit-code.huco"], &dir);
    assert_eq!((run.code, run.stdout.as_str()), (Some(4), "bye\n"));
}

#[test]
fn unsupported_features_are_named_not_guessed() {
    let examples = manifest().join("../spec/examples");
    let run = huco(&["run", "--native", "07-for-each.huco"], &examples);
    assert_eq!(run.code, Some(3));
    assert!(run.stderr.contains("Native code can't compile this yet: lists"), "{}", run.stderr);
    assert!(run.stderr.contains("Run without --native"));
    assert!(run.stdout.is_empty(), "nothing runs when compiling fails");
}

#[test]
fn native_runs_refuse_program_arguments_for_now() {
    let examples = manifest().join("../spec/examples");
    let run = huco(&["run", "--native", "01-hello.huco", "extra"], &examples);
    assert_eq!(run.code, Some(2));
}
