//! Running, checking and formatting a program given as text.

use std::io::{BufRead, Write};
use std::path::Path;

use huco::check::parse_and_check;
use huco::diag::{in_file, render, Diagnostic};
use huco::interp::{render_failure, Interpreter, Outcome, RunOptions};
use serde_json::{json, Value as Json};

/// What messages call the program.
const NAME: &str = "your program";

/// How a run ended.
#[derive(Debug, PartialEq)]
pub enum End {
    Finished,
    /// Not run, or stopped: why, as `huco run` would say it.
    Problem(String),
}

/// The program joined with the standard library modules it uses.
fn joined(text: &str) -> Result<String, String> {
    huco::modules::load_with(Path::new(NAME), text.to_string())
}

/// Checks and runs a program, then its `test` blocks if it has any.
pub fn run(text: &str, seed: u64, out: &mut dyn Write, input: &mut dyn BufRead) -> End {
    let src = match joined(text) {
        Ok(src) => src,
        Err(problem) => return End::Problem(problem),
    };
    let parsed = parse_and_check(&src);
    let errors: Vec<String> = parsed.diagnostics.iter().filter(|d| !d.is_warning()).map(|d| render(d, NAME, &src, false)).collect();
    if !errors.is_empty() {
        return End::Problem(errors.join("\n"));
    }
    let options = RunOptions { args: Vec::new(), seed: Some(seed) };
    let (outcome, tests) = {
        let mut interp = Interpreter::new(&parsed.program, &parsed.tables, &src, out, input, options);
        let outcome = interp.run(&parsed.program);
        let tests = if outcome == Outcome::Finished { interp.run_tests(&parsed.program) } else { Vec::new() };
        (outcome, tests)
    };
    if let Outcome::Failed(failure) = outcome {
        return End::Problem(render_failure(&failure, NAME, &src));
    }
    let mut failed = Vec::new();
    for (name, failure) in tests {
        match failure {
            None => {
                let _ = writeln!(out, "PASS  {name}");
            }
            Some(f) => failed.push(format!("FAIL  {name}\n{}", render_failure(&f, NAME, &src))),
        }
    }
    if failed.is_empty() { End::Finished } else { End::Problem(failed.join("\n")) }
}

/// The program's problems, for the editor: a list of `{line, column, length,
/// message, help, warning}`, counted from 1, lengths in characters.
pub fn check(text: &str) -> Json {
    let src = match joined(text) {
        Ok(src) => src,
        Err(problem) => {
            let message = problem.lines().next().unwrap_or("").trim_start_matches("error[E0230]: ");
            return json!([{ "line": 1, "column": 1, "length": 1, "message": message, "help": null, "warning": false }]);
        }
    };
    Json::Array(parse_and_check(&src).diagnostics.iter().filter_map(|d| describe(d, &src)).collect())
}

fn describe(d: &Diagnostic, src: &str) -> Option<Json> {
    let (file, text, span) = in_file(src, NAME, d.span);
    if file != NAME {
        return None;
    }
    let before = text.get(..span.start)?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let marked = text.get(span.start..span.end)?.lines().next().unwrap_or("");
    Some(json!({
        "line": before.matches('\n').count() + 1,
        "column": before[line_start..].chars().count() + 1,
        "length": marked.chars().count().max(1),
        "message": d.message,
        "help": d.help,
        "warning": d.is_warning(),
    }))
}

/// The program laid out the standard way, or why it can't be.
pub fn format(text: &str) -> Result<String, String> {
    let src = joined(text)?;
    huco::format::format_with(text, src.get(text.len()..).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(text: &str, input: &str) -> (String, End) {
        let mut out = Vec::new();
        let end = run(text, 7, &mut out, &mut input.as_bytes());
        (String::from_utf8(out).expect("HUCO writes UTF-8"), end)
    }

    #[test]
    fn runs_a_program_with_input() {
        let (out, end) = output("set name to the answer to \"Name? \"\nsay \"Hi, {name}!\"\n", "Ada\n");
        assert_eq!((out.as_str(), end), ("Name? Hi, Ada!\n", End::Finished));
    }

    #[test]
    fn says_what_is_wrong_instead_of_running() {
        let (out, end) = output("say \"no\"\nset price to 10\nsay prise\n", "");
        assert_eq!(out, "");
        assert!(matches!(end, End::Problem(p) if p.contains("Did you mean `price`?") && p.contains("your program:3:5")));
    }

    #[test]
    fn keeps_the_output_made_before_a_failure() {
        let (out, end) = output("say 1\nset n to 0\nsay 5 divided by n\n", "");
        assert_eq!(out, "1\n");
        assert!(matches!(end, End::Problem(p) if p.contains("line 3")));
    }

    #[test]
    fn runs_tests_after_the_program() {
        let (out, end) = output("test \"sums\":\n    check that 1 + 1 is 2\n", "");
        assert_eq!((out.as_str(), end), ("PASS  sums\n", End::Finished));
    }

    #[test]
    fn uses_the_standard_library() {
        let (out, end) = output("use json\nsay json text of (list of 1 and 2)\n", "");
        assert_eq!((out.as_str(), end), ("[1,2]\n", End::Finished));
    }

    #[test]
    fn check_points_at_the_problem() {
        let problems = check("set price to 10\nsay prise\n");
        assert_eq!(problems[0]["line"], 2);
        assert_eq!(problems[0]["column"], 5);
        assert_eq!(problems[0]["length"], 5);
        assert_eq!(check("say 1\n"), json!([]));
        assert!(check("use nowhere\n")[0]["message"].as_str().is_some_and(|m| m.contains("nowhere")));
    }

    #[test]
    fn formats_and_refuses_what_has_problems() {
        assert_eq!(format("if 1 is 1:\n  say   \"a  b\"\n").as_deref(), Ok("if 1 is 1:\n    say \"a  b\"\n"));
        assert!(format("say prise\n").is_ok() || format("say (\n").is_err());
    }
}
