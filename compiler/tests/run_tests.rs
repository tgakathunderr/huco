//! Interpreter tests: every spec example against its checked output, then the runtime
//! rules from spec/02-grammar.md, 04-types.md, 05-vocabulary.md and 06-errors.md.

use std::path::Path;

use huco::interp::{Interpreter, Outcome, RunOptions};
use huco::parser::parse_source;

const SEED: u64 = 7;

/// Runs a program with the given input. Returns what it printed and how it ended.
fn run_with_input(src: &str, input: &str) -> (String, Outcome) {
    let parsed = parse_source(src);
    assert!(parsed.diagnostics.is_empty(), "parse problems in {src:?}: {:?}", parsed.diagnostics);
    let mut out: Vec<u8> = Vec::new();
    let mut input = input.as_bytes();
    let options = RunOptions { args: vec!["first".into(), "second".into()], seed: Some(SEED) };
    let outcome = Interpreter::new(&parsed.program, &parsed.tables, src, &mut out, &mut input, options).run(&parsed.program);
    (String::from_utf8(out).expect("output is UTF-8"), outcome)
}

/// Runs a program that must finish normally, and returns its output.
fn output(src: &str) -> String {
    let (out, outcome) = run_with_input(src, "");
    assert_eq!(outcome, Outcome::Finished, "program output so far:\n{out}");
    out
}

/// Runs a program that must fail, and returns the failure message.
fn failure(src: &str) -> String {
    match run_with_input(src, "") {
        (_, Outcome::Failed(f)) => f.message,
        (out, other) => panic!("expected a failure, got {other:?} after printing:\n{out}"),
    }
}

// ----- the spec examples -----

#[test]
fn every_spec_example_prints_its_checked_output() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = root.join("../spec/examples");
    let expected = root.join("tests/expected");
    let mut count = 0;
    let mut entries: Vec<_> = std::fs::read_dir(&examples).expect("examples").map(|e| e.expect("entry").path()).collect();
    entries.sort();
    for path in entries.into_iter().filter(|p| p.extension().is_some_and(|x| x == "huco")) {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name").to_string();
        let src = std::fs::read_to_string(&path).expect("example");
        let input = std::fs::read_to_string(expected.join(format!("{name}.in"))).unwrap_or_default();
        let want = std::fs::read_to_string(expected.join(format!("{name}.out"))).expect("expected output");
        let (got, outcome) = run_with_input(&src, &input);
        assert_eq!(outcome, Outcome::Finished, "{name} did not finish");
        assert_eq!(got.replace("\r\n", "\n"), want.replace("\r\n", "\n"), "{name} printed something else");
        count += 1;
    }
    assert_eq!(count, 30);
}

#[test]
fn test_blocks_run_and_report_failures() {
    let src = "to find double of n (Integer), giving Integer: return n times 2\n\
               test \"good\":\n    check that double of 4 is 8\n\
               test \"bad\":\n    check that double of 2 is 5\n";
    let parsed = parse_source(src);
    let (mut out, mut input) = (Vec::new(), "".as_bytes());
    let results = Interpreter::new(&parsed.program, &parsed.tables, src, &mut out, &mut input, RunOptions::default())
        .run_tests(&parsed.program);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0], ("good".to_string(), None));
    let message = results[1].1.as_ref().map(|f| f.message.clone()).unwrap_or_default();
    assert_eq!(message, "This check failed: double of 2 is 5\nThe left side is 4 and the right side is 5.");
}

// ----- comparisons -----

#[test]
fn greater_than_and_equal_to_are_other_ways_to_compare() {
    assert_eq!(output("say 5 is greater than 3\nsay 5 is more than 5\n"), "true\nfalse\n");
    assert_eq!(output("say 5 is equal to 5\nsay 5 is not equal to 5\n"), "true\nfalse\n");
    // A thing called `equal` still works, and `to` still ends the value of `add … to …`.
    assert_eq!(output("set equal to 5\nsay 5 is equal\nset xs to an empty list of Boolean\nadd 5 is equal to xs\nsay xs\n"), "true\nlist of true\n");
}

// ----- values -----

#[test]
fn copies_are_independent() {
    let src = "set first-list to list of 1, 2 and 3\nset copy to first-list\nadd 4 to copy\nsay first-list\nsay copy";
    assert_eq!(output(src), "list of 1, 2 and 3\nlist of 1, 2, 3 and 4\n");
}

#[test]
fn phrase_inputs_are_copies_unless_changing() {
    let src = "to try-change xs (list of Integer): set ys to xs\nto grow xs (changing list of Integer): add 9 to xs\n\
               set nums to list of 1\ntry-change nums\ngrow nums\nsay nums";
    assert_eq!(output(src), "list of 1 and 9\n");
}

#[test]
fn text_forms() {
    let src = "say 3.0\nsay 0.1 plus 0.2\nsay list of \"a\" and \"b\"\nsay empty list\n\
               say map of \"x\" to 1\nsay set of 1, 1 and 2\nsay nothing\nsay true";
    assert_eq!(output(src), "3.0\n0.30000000000000004\nlist of \"a\" and \"b\"\nempty list\nmap of \"x\" to 1\nset of 1 and 2\nnothing\ntrue\n");
}

#[test]
fn whole_numbers_become_decimals_where_decimals_are_expected() {
    assert_eq!(output("set total to 0\nadd 4.99 to total\nsay total"), "4.99\n");
    assert_eq!(output("set price to 2.5\nset price to 3\nsay price"), "3.0\n");
    let record = "Product has:\n    cost (Decimal)\nsay new Product with cost 3";
    assert_eq!(output(record), "Product with cost 3.0\n");
    assert_eq!(output("say square root of 16"), "4.0\n");
}

// ----- statements -----

#[test]
fn variables_made_in_a_block_end_with_it() {
    assert_eq!(failure("if true:\n    set inner to 1\nsay inner"), "I don't know anything called `inner`.");
    assert_eq!(output("set outer to 1\nif true:\n    set outer to 2\nsay outer"), "2\n");
}

#[test]
fn loops_stop_skip_and_snapshot() {
    let src = "set xs to list of 1, 2, 3, 4 and 5\nfor each x in xs:\n    add x to xs\n    if x is 2: skip\n    if x is 4: stop\n    write x\nsay \"\"\nsay length of xs";
    assert_eq!(output(src), "13\n9\n");
}

#[test]
fn counting_loops() {
    assert_eq!(output("for each i from 1 to 3: write i"), "123");
    assert_eq!(output("for each i from 3 to 1 by -1: write i"), "321");
    assert_eq!(output("for each x from 0.0 to 1.0 by 0.5: write \"{x} \""), "0.0 0.5 1.0 ");
    assert_eq!(failure("for each i from 1 to 3 by 0: say i"), "The step of a counting loop can't be 0.");
}

#[test]
fn collection_updates() {
    let src = "set xs to list of 1, 2, 3 and 2\nremove 2 from xs\nsay xs\nremove item 1 from xs\nsay xs\n\
               set m to map of \"a\" to 1\nset item \"b\" of m to 2\nadd 5 to item \"a\" of m\nremove \"b\" from m\nsay m\n\
               set s to set of 1\nadd 1 to s\nadd 2 to s\nsay s";
    assert_eq!(output(src), "list of 1, 3 and 2\nlist of 3 and 2\nmap of \"a\" to 6\nset of 1 and 2\n");
}

#[test]
fn depending_on_with_bindings() {
    let src = "Shape is one of:\n    Circle with radius (Decimal)\n    Square with side (Decimal)\n\
               set s to new Square with side 2.0\ndepending on s:\n    Circle with radius r: say r\n    Square with side x: say x times x";
    assert_eq!(output(src), "4.0\n");
    assert_eq!(output("set n to 3\ndepending on n:\n    1 or 2: say \"small\"\n    anything else: say \"big\""), "big\n");
}

#[test]
fn top_level_return_ends_the_program() {
    assert_eq!(output("say 1\nreturn\nsay 2"), "1\n");
}

#[test]
fn end_program_sets_the_exit_code() {
    let (out, outcome) = run_with_input("say \"bye\"\nend program with code 4\nsay \"no\"", "");
    assert_eq!((out.as_str(), outcome), ("bye\n", Outcome::Exit(4)));
}

// ----- failures -----

#[test]
fn try_catches_failures_and_names_the_problem() {
    let src = "try:\n    set inside to 1\n    fail with \"broken\"\nif it fails with problem:\n    say \"caught: {problem}\"\nsay \"after\"";
    assert_eq!(output(src), "caught: broken\nafter\n");
}

#[test]
fn or_else_covers_failures_and_nothing() {
    assert_eq!(output("say \"x\" as Integer or else 0"), "0\n");
    assert_eq!(output("say item \"k\" of (map of \"a\" to 1) or else 7"), "7\n");
    // The list literal is greedy, so it needs parentheses here (spec/02-grammar.md rule 4).
    assert_eq!(output("say position of 9 in (list of 1) or else -1"), "-1\n");
}

#[test]
fn runtime_failure_messages() {
    assert_eq!(failure("say 1 divided by 0"), "Cannot divide by zero.");
    assert_eq!(failure("say 9223372036854775807 plus 1"), "This number got too big for an Integer.");
    assert_eq!(failure("say item 3 of list of 1"), "There is no item 3; the list has 1 item.");
    assert_eq!(failure("say item \"z\" of map of \"a\" to 1"), "The map has no key \"z\".");
    assert_eq!(failure("say largest in empty list"), "The list is empty.");
    assert_eq!(failure("say \"twelve\" as Integer"), "\"twelve\" is not a whole number, so it can't be turned into an Integer.");
    assert_eq!(failure("if 1: say 2"), "A condition must be true or false, but this is an Integer.");
    assert_eq!(failure("say answer to \"? \""), "There is no more input.");
    assert_eq!(failure("Person has:\n    name (Text)\nsay new Person"), "A new Person needs a `name`.");
}

#[test]
fn and_short_circuits() {
    assert_eq!(output("set j to 0\nset xs to list of 5\nsay j is at least 1 and item j of xs is more than 0"), "false\n");
}

#[test]
fn changing_input_keeps_changes_made_before_a_failure() {
    let src = "to spend amount (Integer) from purse (changing Integer):\n    subtract amount from purse\n    fail with \"stop\"\n\
               set money to 10\ntry: spend 3 from money\nif it fails: say money";
    assert_eq!(output(src), "7\n");
}

#[test]
fn runaway_recursion_is_stopped() {
    let src = "to find forever of n (Integer), giving Integer: return forever of n\nsay forever of 1";
    let message = std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(move || failure(src))
        .expect("thread")
        .join()
        .expect("no crash");
    assert!(message.starts_with("Phrases called each other too deeply"), "{message}");
}

// ----- prelude -----

#[test]
fn overloads_are_chosen_by_value_type() {
    assert_eq!(output("say absolute value of -3\nsay absolute value of -2.5"), "3\n2.5\n");
    assert_eq!(output("say length of \"héllo\"\nsay length of list of 1 and 2"), "5\n2\n");
}

#[test]
fn list_phrases() {
    let src = "set xs to list of 3, 1 and 2\nsort xs\nsay xs\ninsert 9 at position 2 in xs\nsay xs\n\
               say items from 2 to 3 of xs\nsay sum of xs\nsay sum of empty list\nsay reversed copy of xs\nsay xs is empty";
    assert_eq!(output(src), "list of 1, 2 and 3\nlist of 1, 9, 2 and 3\nlist of 9 and 2\n15\n0\nlist of 3, 2, 9 and 1\nfalse\n");
}

#[test]
fn text_phrases() {
    let src = "set t to \"a-b-c\"\nsay parts of t split by \"-\"\nsay join words of \"x y\" with \"+\"\n\
               replace every \"-\" with \"\" in t\nsay t\nsay trimmed \"  hi  \"\nsay \"HUCO\" starts with \"HU\"";
    assert_eq!(output(src), "list of \"a\", \"b\" and \"c\"\nx+y\nabc\nhi\ntrue\n");
}

#[test]
fn input_arguments_and_randomness() {
    let (out, _) = run_with_input("set name to answer to \"Name? \"\nsay \"Hi {name}\"", "Ada\r\n");
    assert_eq!(out, "Name? Hi Ada\n");
    assert_eq!(output("say command-line arguments"), "list of \"first\" and \"second\"\n");
    let rolls = output("repeat 200 times: write random number from 1 to 6");
    assert!(rolls.chars().all(|c| ('1'..='6').contains(&c)) && rolls.len() == 200);
    assert_eq!(rolls, output("repeat 200 times: write random number from 1 to 6"), "same seed, same numbers");
}
