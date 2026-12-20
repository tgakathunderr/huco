//! Native code tests (Phase 3). Each program runs as `huco run --native` in a child
//! process, because compiled programs end the process themselves on a failure.
//!
//! The rule under test: a program compiled to machine code prints exactly what the
//! interpreter prints, fails with exactly the same report, and exits with the same code.

use std::path::{Path, PathBuf};
use std::io::Write;
use std::process::{Command, Stdio};

const SEED: &str = "7";

struct Run {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn huco(args: &[&str], dir: &Path) -> Run {
    huco_with_input(args, dir, "")
}

fn huco_with_input(args: &[&str], dir: &Path, input: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_huco"))
        .args(args)
        .current_dir(dir)
        .env("HUCO_SEED", SEED)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the huco binary runs");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).expect("input is written");
    }
    let output = child.wait_with_output().expect("the huco binary finishes");
    Run {
        stdout: String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("stderr is UTF-8"),
        code: output.status.code(),
    }
}

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every spec example, compiled to machine code, prints its checked output.
#[test]
fn native_examples_print_their_checked_output() {
    let examples = manifest().join("../spec/examples");
    let expected = manifest().join("tests/expected");
    let mut names: Vec<String> = std::fs::read_dir(&examples)
        .expect("examples exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "huco"))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(String::from))
        .collect();
    names.sort();
    assert_eq!(names.len(), 30);
    for name in names {
        let input = std::fs::read_to_string(expected.join(format!("{name}.in"))).unwrap_or_default();
        let want = std::fs::read_to_string(expected.join(format!("{name}.out")))
            .expect("expected output exists")
            .replace("\r\n", "\n");
        let run = huco_with_input(&["run", "--native", &format!("{name}.huco"), "first", "second"], &examples, &input);
        assert_eq!(run.code, Some(0), "{name} failed:\n{}", run.stderr);
        assert_eq!(run.stdout, want, "{name} printed something different natively");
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
    assert!(files.len() >= 13, "edge-case programs are missing");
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
fn native_runs_pass_program_arguments() {
    let dir = manifest().join("tests/native");
    let run = huco(&["run", "--native", "arguments.huco", "one", "two"], &dir);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let interp = huco(&["run", "arguments.huco", "one", "two"], &dir);
    assert_eq!(run.stdout, interp.stdout);
    assert!(run.stdout.contains("two"), "{}", run.stdout);
}
