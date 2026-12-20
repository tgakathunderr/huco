//! Type checker tests: the rules of spec/04-types.md and the E02xx messages of
//! spec/06-errors.md.

use std::path::Path;

use huco::check::parse_and_check;

/// The problems found in a program, as (code, message).
fn problems(src: &str) -> Vec<(&'static str, String)> {
    parse_and_check(src).diagnostics.into_iter().map(|d| (d.code, d.message)).collect()
}

/// Asserts that a program has no problems.
fn clean(src: &str) {
    assert_eq!(problems(src), Vec::new(), "in:\n{src}");
}

/// Asserts that a program has exactly one problem, and returns its message.
fn one(src: &str, code: &str) -> String {
    let found = problems(src);
    assert_eq!(found.len(), 1, "expected one {code} in:\n{src}\ngot {found:?}");
    assert_eq!(found[0].0, code, "in:\n{src}\ngot {found:?}");
    found[0].1.clone()
}

#[test]
fn every_spec_example_type_checks() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/examples");
    let mut count = 0;
    for entry in std::fs::read_dir(examples).expect("examples") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|x| x == "huco") {
            let src = std::fs::read_to_string(&path).expect("example");
            assert_eq!(problems(&src), Vec::new(), "{}", path.display());
            count += 1;
        }
    }
    assert_eq!(count, 30);
}

// ----- what is accepted -----

#[test]
fn flexible_literals_follow_their_use() {
    clean("set total to 0\nadd 4.99 to total\nsay total");
    clean("set count to 0\nrepeat count times: say 1");
    clean("set prices to list of 4.99, 12.50 and 3\nsay sum of prices");
    clean("to find half of x (Decimal), giving Decimal: return x divided by 2\nsay half of 3");
}

#[test]
fn narrowing_after_checks() {
    let phrase = "to find first neg in xs (list of Integer), giving Integer or nothing:\n    return nothing\n";
    clean(&format!("{phrase}set f to first neg in list of 1\nif f is not nothing: say f plus 1"));
    clean(&format!("{phrase}set f to first neg in list of 1\nif f is nothing: say 0\notherwise: say f plus 1"));
    clean(&format!("{phrase}set f to first neg in list of 1\nif f is nothing: return\nsay f plus 1"));
    clean(&format!("{phrase}set f to first neg in list of 1\nif f is not nothing and f is more than 2: say f"));
    clean(&format!("{phrase}set f to first neg in list of 1\nsay (f or else 0) plus 1"));
}

#[test]
fn generic_phrases_and_overloads() {
    clean("say smaller of 3 and 4\nsay smaller of \"a\" and \"b\"");
    clean("say absolute value of -2.5 plus 1.0\nsay absolute value of -2 plus 1");
    clean("set xs to list of \"b\" and \"a\"\nsort xs\nsay first item of xs followed by \"!\"");
    clean("to find pick of xs (list of any T), giving T: return item 1 of xs\nsay pick of (list of 1) plus 1");
}

#[test]
fn return_types_are_inferred_without_giving() {
    clean("to find twice of n (Integer): return n times 2\nsay twice of 4 plus 1");
    let message = one("to find twice of n (Integer): return n times 2\nsay twice of 4 followed by 1\nsay (twice of 4) and true", "E0205");
    assert_eq!(message, "A condition must be true or false, but this is an Integer.");
}

#[test]
fn records_choices_and_maps() {
    clean("Person has:\n    name (Text)\n    age (Integer), default 0\nset p to new Person with name \"A\"\nadd 1 to age of p\nsay p's name");
    clean("Shape is one of:\n    Circle with radius (Decimal)\n    dot\nset s to new Circle with radius 1.0\nset t to dot\nset all to list of s and t");
    clean("set m to empty map from Text to Integer\nset item \"a\" of m to 1\nfor each k and v in m: say v plus 1");
}

// ----- the diagnostics -----

#[test]
fn e0201_unknown_name_suggests_a_close_one() {
    let found = parse_and_check("set total to 1\nsay totl").diagnostics;
    assert_eq!(found[0].code, "E0201");
    assert_eq!(found[0].message, "I don't know anything called `totl`.");
    assert_eq!(found[0].help.as_deref(), Some("Did you mean `total`?"));
    assert_eq!(one("Person has:\n    name (Text)\nset p to new Person with name \"A\"\nsay age of p", "E0201"), "A Person has no field called `age`.");
    assert_eq!(one("to greet who (Persn): say 1", "E0201"), "I don't know a type called `Persn`.");
}

#[test]
fn e0202_type_mismatch() {
    let message = one("set price to 2.5\nset count to length of \"abc\"\nsay price plus count", "E0202");
    assert_eq!(message, "`price` is a Decimal but `count` is an Integer, and they can't be mixed.");
    assert_eq!(one("set xs to list of 1 and 2\nadd \"x\" to xs", "E0202"), "This is text, but an Integer is needed here.");
    assert_eq!(one("say \"a\" times 2", "E0202"), "`times` works on numbers, but this is text.");
    assert_eq!(one("say item 1 of 5", "E0202"), "Only lists, maps and text have items, but this is an Integer.");
    assert_eq!(one("say true as Integer", "E0202"), "A Boolean can't be turned into an Integer.");
    assert!(one("say length of 5", "E0202").starts_with("This phrase was given an Integer, but it is written"));
}

#[test]
fn e0203_flexible_literal_used_two_ways() {
    let message = one("set count to 0\nrepeat count times: say 1\nadd 0.5 to count", "E0203");
    assert_eq!(message, "`count` is used as a whole number and as a decimal (it was settled on line 2).");
}

#[test]
fn e0204_bare_alternative() {
    let found = parse_and_check("set x to 3\nif x is 5 or 6: say x").diagnostics;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, "E0204");
    assert_eq!(found[0].help.as_deref(), Some("Did you mean `x is 5 or x is 6`?"));
}

#[test]
fn e0205_condition_not_boolean() {
    assert_eq!(one("if 3: say 1", "E0205"), "A condition must be true or false, but this is an Integer.");
    assert_eq!(one("while list of 1: say 1", "E0205"), "A condition must be true or false, but this is a list of Integer.");
}

#[test]
fn e0206_maybe_nothing_used_unchecked() {
    let phrase = "to find first neg in xs (list of Integer), giving Integer or nothing:\n    return nothing\n";
    assert_eq!(one(&format!("{phrase}set f to first neg in list of 1\nsay f plus 1"), "E0206"), "`f` might be nothing.");
    // Setting a narrowed variable can make it nothing again.
    let src = format!("{phrase}set f to first neg in list of 1\nif f is not nothing:\n    set f to nothing\n    say f plus 1");
    assert_eq!(one(&src, "E0206"), "`f` might be nothing.");
}

#[test]
fn e0207_fixed_variables() {
    assert_eq!(one("let y be 1\nset y to 2", "E0207"), "`y` was made with `let` and can't change.");
    assert_eq!(one("for each n in list of 1: set n to 2", "E0207"), "`n` is a loop variable and can't change.");
    assert_eq!(one("to bump n (Integer): add 1 to n", "E0207"), "`n` is an input of this phrase and can't change.");
    clean("to bump n (changing Integer): add 1 to n\nset x to 1\nbump x");
}

#[test]
fn e0208_missing_cases() {
    let src = "Color is one of: red, amber and green.\nset c to red\ndepending on c:\n    red: say 1\n    green: say 2";
    assert_eq!(one(src, "E0208"), "This `depending on` doesn't handle `amber`.");
    clean(&format!("{src}\n    anything else: say 3"));
}

#[test]
fn e0209_missing_field() {
    assert_eq!(one("Person has:\n    name (Text)\nset p to new Person", "E0209"), "A new `Person` needs a `name`.");
}

#[test]
fn e0210_empty_collection_never_typed() {
    assert_eq!(one("set names to empty list\nsay names", "E0210"), "I can't tell what goes in this empty list.");
    clean("set names to empty list\nadd \"Ada\" to names");
}

#[test]
fn e0212_changing_argument_not_a_place() {
    assert!(one("sort list of 3 and 1", "E0212").starts_with("`sort items (changing list of any T)` changes this input"));
}

#[test]
fn e0213_stop_outside_a_loop() {
    assert_eq!(one("stop", "E0213"), "`stop` only works inside a loop.");
    assert_eq!(one("to f: skip\nrepeat 2 times: f", "E0213"), "`skip` only works inside a loop.");
}

#[test]
fn e0214_divide_an_integer() {
    assert_eq!(one("set n to length of \"ab\"\ndivide n by 2", "E0214"), "Dividing makes a decimal, but this is an Integer.");
    clean("set n to 10\ndivide n by 4");
}

#[test]
fn e0215_parallel_statements_share_a_variable() {
    let message = one("do these at the same time:\n    set total to 1\n    set total to 2", "E0215");
    assert_eq!(message, "Two statements in `do these at the same time` both change `total`.");
}

#[test]
fn e0217_recursive_phrase_needs_giving() {
    assert_eq!(one("to find f of n (Integer):\n    return f of n\nsay f of 1", "E0217"), "`f of n (Integer)` calls itself, so it needs a `giving` type.");
}

#[test]
fn returns_must_match_the_phrase() {
    assert_eq!(one("to find half of n (Integer), giving Integer: return n divided by 2", "E0202"), "This is a Decimal, but an Integer is needed here.");
    assert_eq!(one("to greet: return 1", "E0202"), "This phrase does something; it doesn't give back a value.");
    assert_eq!(one("say 1\nreturn 2", "E0202"), "The main program can't give back a value.");
}
