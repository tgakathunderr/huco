//! Parser tests: every spec example, the tricky parses the spec calls out, and diagnostics.

use std::path::Path;

use huco::ast_print::Printer;
use huco::diag::render;
use huco::parser::parse_source;

/// Parses `src`, insists there are no problems, and returns the printed tree.
fn tree(src: &str) -> String {
    let out = parse_source(src);
    let problems: Vec<String> = out.diagnostics.iter().map(|d| render(d, "test.huco", src, true)).collect();
    assert!(problems.is_empty(), "unexpected problems in {src:?}:\n{}", problems.join("\n"));
    Printer::new(&out.tables).program(&out.program).trim_end().to_string()
}

/// The last line of the printed tree, which is the statement under test.
fn last(src: &str) -> String {
    tree(src).lines().last().unwrap_or_default().trim().to_string()
}

fn codes(src: &str) -> Vec<&'static str> {
    parse_source(src).diagnostics.iter().map(|d| d.code).collect()
}

fn first_help(src: &str) -> String {
    parse_source(src).diagnostics.first().and_then(|d| d.help.clone()).unwrap_or_default()
}

// ----- the spec examples -----

#[test]
fn every_spec_example_parses_without_problems() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/examples");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).expect("spec/examples exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|x| x == "huco") {
            let src = std::fs::read_to_string(&path).expect("readable example");
            let out = parse_source(&src);
            let name = path.display().to_string();
            let problems: Vec<String> = out.diagnostics.iter().map(|d| render(d, &name, &src, true)).collect();
            assert!(problems.is_empty(), "{}", problems.join("\n"));
            count += 1;
        }
    }
    assert_eq!(count, 30, "expected all 30 examples");
}

// ----- phrases -----

#[test]
fn value_phrase_trailing_slot_stops_before_operators() {
    let src = "to find average of xs (list of Decimal), giving Decimal: return 1.0\nsay average of prices plus 1";
    assert_eq!(last(src), r#"(say (+ (call "average of _" prices) 1))"#);
}

#[test]
fn trailing_slot_accepts_a_negative_number() {
    let src = "to find double of n (Integer), giving Integer: return n times 2\nsay double of -3";
    assert_eq!(last(src), r#"(say (call "double of _" (neg 3)))"#);
}

#[test]
fn more_fixed_words_beat_a_slot_that_would_swallow_them() {
    let src = "to greet x (Text): say x\nto greet x (Text) times n (Integer): say x\ngreet \"HUCO\" times 3";
    assert_eq!(last(src), r#"(call "greet _ times _" "HUCO" 3)"#);
}

#[test]
fn longest_match_wins_between_prelude_phrases() {
    assert_eq!(last(r#"say lines of file "a.txt""#), r#"(say (call "lines of file _" "a.txt"))"#);
    assert_eq!(last("say lines of story"), r#"(say (call "lines of _" story))"#);
}

#[test]
fn middle_slot_ends_at_the_next_fixed_word() {
    assert_eq!(last("say remainder of n plus 1 and 2"), r#"(say (call "remainder of _ and _" (+ n 1) 2))"#);
}

#[test]
fn phrases_may_be_used_before_they_are_defined() {
    let src = "say triple of 2\nto find triple of n (Integer), giving Integer: return n times 3";
    assert!(tree(src).starts_with(r#"(say (call "triple of _" 2))"#));
}

#[test]
fn capitalised_phrase_at_sentence_start() {
    let src = "to greet x (Text): say x\nGreet \"Ada\".";
    assert_eq!(last(src), r#"(call "greet _" "Ada")"#);
}

#[test]
fn suffix_predicates_and_their_negation() {
    let src = "to decide if n (Integer) is even: return true\nsay n is even\nsay n is not even";
    let t = tree(src);
    assert!(t.contains(r#"(say (call "_ is even" n))"#), "{t}");
    assert!(t.ends_with(r#"(say (not (call "_ is even" n)))"#), "{t}");
}

#[test]
fn word_of_is_field_access_unless_a_phrase_starts_that_way() {
    assert_eq!(last("say name of owner of pet"), "(say (field name (field owner pet)))");
    assert_eq!(last("say length of xs"), r#"(say (call "length of _" xs))"#);
    assert_eq!(last("say ada's age"), "(say (field age ada))");
}

#[test]
fn a_variable_may_share_a_phrase_s_first_word() {
    assert_eq!(last("set total to 0\nsay total plus 1"), "(say (+ total 1))");
}

// ----- operators and stop words -----

#[test]
fn or_else_binds_looser_than_or() {
    assert_eq!(last("say a-flag or b-flag or else c-flag"), "(say (or-else (or a-flag b-flag) c-flag))");
}

#[test]
fn collection_literals_are_greedy() {
    assert_eq!(last("set x to list of 1 and 2 or else 0"), "(set x (list 1 (or-else 2 0)))");
    assert_eq!(last("set x to (list of 1 and 2) or else 0"), "(set x (or-else (list 1 2) 0))");
    assert_eq!(last("set x to list of 1, 2, and 3"), "(set x (list 1 2 3))");
}

#[test]
fn stop_words_end_expressions_in_statements() {
    assert_eq!(last("add 1 to item 2 of xs"), "(add 1 (item 2 xs))");
    assert_eq!(tree("repeat n plus 1 times: say n").lines().next(), Some("(repeat (+ n 1))"));
    assert_eq!(last("subtract 2 times 3 from total"), "(subtract (* 2 3) total)");
}

#[test]
fn counting_loop_with_negative_step() {
    assert_eq!(tree("for each n from 10 to 0 by -2: say n").lines().next(), Some("(for n from 10 to 0 by (neg 2))"));
}

#[test]
fn comparisons_in_words_and_symbols() {
    assert_eq!(last("say x is less than 3"), "(say (< x 3))");
    assert_eq!(last("say x is at least 3"), "(say (>= x 3))");
    assert_eq!(last("say x is not 3"), "(say (!= x 3))");
    assert_eq!(last("say x != 3"), "(say (!= x 3))");
    assert_eq!(last("say found is not nothing"), "(say (is-something found))");
    assert_eq!(last("say shape is Circle"), "(say (is shape Circle))");
    assert_eq!(last("say xs does not contain 3"), "(say (lacks xs 3))");
}

#[test]
fn arithmetic_precedence() {
    assert_eq!(last("say 1 plus 2 times 3"), "(say (+ 1 (* 2 3)))");
    assert_eq!(last("say 6 divided by 2 minus 1"), "(say (- (/ 6 2) 1))");
    assert_eq!(last(r#"say "a" followed by 1 plus 2"#), r#"(say (followed-by "a" (+ 1 2)))"#);
    assert_eq!(last("say answer as Integer or else 0"), "(say (or-else (as answer Integer) 0))");
}

#[test]
fn articles_are_ignored() {
    assert_eq!(tree("set the total to a price"), tree("set total to price"));
}

#[test]
fn records_maps_and_new() {
    let src = "Person has:\n    name (Text)\n    age (Integer), default 0\nsay new Person with name \"Ada\" and age 36";
    assert_eq!(last(src), r#"(say (new Person (name "Ada") (age 36)))"#);
    assert_eq!(last(r#"set m to map of "a" to 1 and "b" to 2"#), r#"(set m (map ("a" 1) ("b" 2)))"#);
}

#[test]
fn text_interpolation_holds_expressions() {
    assert_eq!(last(r#"say "Total: {price times 2}!""#), r#"(say "Total: {(* price 2)}!")"#);
}

// ----- diagnostics -----

#[test]
fn misspelt_statement_suggests_the_right_one() {
    let src = "sya \"hi\"";
    assert_eq!(codes(src), vec!["E0101"]);
    assert_eq!(first_help(src), "Did you mean `say …`?");
}

#[test]
fn unused_value_is_reported() {
    assert_eq!(codes("1 plus 2"), vec!["E0107"]);
}

#[test]
fn reserved_word_as_a_name() {
    assert_eq!(codes("set list to 1"), vec!["E0105"]);
    assert_eq!(first_help("set list to 1"), "Try a name like `items`.");
}

#[test]
fn article_as_a_name_is_explained() {
    assert_eq!(codes("set a to 1"), vec!["E0105"]);
    assert!(first_help("set a to 1").contains("skipped"));
}

#[test]
fn equally_good_phrase_matches_are_ambiguous() {
    let src = "to show x (Text) twice: say x\nto show twice x (Text): say x\nshow twice twice";
    assert_eq!(codes(src), vec!["E0211"]);
}

#[test]
fn bad_phrase_definitions() {
    assert_eq!(codes("to join x (Text) y (Text): say x"), vec!["E0106"]);
    assert_eq!(codes("to say-it x (Text): say x\nto say-it y (Text): say y"), vec!["E0216"]);
    assert_eq!(codes("to add x (Integer): say x"), vec!["E0105"]);
}

#[test]
fn block_structure_errors() {
    assert_eq!(codes("otherwise: say 1"), vec!["E0103"]);
    assert_eq!(codes("try: say 1\nsay 2"), vec!["E0104"]);
    assert_eq!(codes("if x:\n    to f: say 1\n"), vec!["E0108"]);
    assert_eq!(codes("if x:\n\tsay 1\n"), vec!["E0001"]);
}

#[test]
fn comparisons_do_not_chain() {
    assert_eq!(codes("say 1 < 2 < 3"), vec!["E0101"]);
}

#[test]
fn parsing_recovers_and_reports_every_broken_sentence() {
    let out = parse_source("set list to 1\nsay 2\nsya 3\nsay 4\n");
    let found: Vec<&str> = out.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(found, vec!["E0105", "E0101"]);
    assert_eq!(out.program.items.len(), 2, "the two good sentences are kept");
}

#[test]
fn terse_and_default_rendering() {
    let src = "say 1\nsya 2";
    let d = &parse_source(src).diagnostics[0];
    assert_eq!(
        render(d, "f.huco", src, true),
        "f.huco:2:1: error[E0101]: I don't understand this sentence. (Did you mean `say …`?)"
    );
    let full = render(d, "f.huco", src, false);
    assert!(full.contains("--> f.huco:2:1") && full.contains("2 | sya 2") && full.contains("^^^"), "{full}");
}
