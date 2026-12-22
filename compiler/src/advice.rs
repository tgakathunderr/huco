//! What to write instead, for sentences people new to HUCO often try: words from
//! other languages, or English that HUCO says another way (spec/06-errors.md §6.2).
//!
//! Advice is only added to an error that has none, by looking at the words of the
//! sentence the error is in. It never changes what is accepted.

use crate::diag::Diagnostic;
use crate::keywords::is_hard_reserved;
use crate::lexer;
use crate::token::{Token, Tok};

/// Sentences that start with a word (or two) from elsewhere.
const STARTS: &[(&[&str], &str)] = &[
    (&["else", "if"], "HUCO says `otherwise if …:`."),
    (&["elif"], "HUCO says `otherwise if …:`."),
    (&["elseif"], "HUCO says `otherwise if …:`."),
    (&["else"], "HUCO says `otherwise:`."),
    (&["print"], "To show something, write `say …`."),
    (&["show"], "To show something, write `say …`."),
    (&["display"], "To show something, write `say …`."),
    (&["output"], "To show something, write `say …`."),
    (&["echo"], "To show something, write `say …`."),
    (&["ask"], "To ask a question and keep the answer, write `set name to the answer to \"What is your name? \"`."),
    (&["input"], "To ask a question and keep the answer, write `set name to the answer to \"What is your name? \"`."),
    (&["increase"], "To make a number bigger, write `add 1 to score`."),
    (&["increment"], "To make a number bigger, write `add 1 to score`."),
    (&["decrease"], "To make a number smaller, write `subtract 1 from score`."),
    (&["decrement"], "To make a number smaller, write `subtract 1 from score`."),
    (&["change"], "To change a value, write `set score to 5`."),
    (&["make"], "To make a value, write `set score to 5`."),
    (&["create"], "To make a value, write `set score to 5`."),
    (&["var"], "To make a value, write `set score to 5`."),
    (&["const"], "To make a value that never changes, write `let score be 5`."),
    (&["count"], "To count, write `for each n from 1 to 10:` and put what to do on indented lines below."),
    (&["loop"], "To repeat, write `repeat 10 times:`, or `while true:` to go on until a `stop`."),
    (&["forever"], "To repeat until a `stop`, write `while true:`."),
    (&["do", "this"], "To repeat, write `repeat 3 times:`."),
    (&["for", "every"], "HUCO says `for each`, like `for each n from 1 to 10:`."),
    (&["for", "all"], "HUCO says `for each`, like `for each fruit in fruits:`."),
    (&["define"], "To teach HUCO a new phrase, write `to greet person (Text):` and put what it does on indented lines below."),
    (&["function"], "To teach HUCO a new phrase, write `to greet person (Text):` and put what it does on indented lines below."),
    (&["def"], "To teach HUCO a new phrase, write `to greet person (Text):` and put what it does on indented lines below."),
    (&["func"], "To teach HUCO a new phrase, write `to greet person (Text):` and put what it does on indented lines below."),
    (&["import"], "To use a module, write `use json`."),
    (&["include"], "To use a module, write `use json`."),
    (&["break"], "To leave a loop, write `stop`."),
    (&["continue"], "To go on with the next turn of a loop, write `skip`."),
    (&["end"], "A block ends where its lines stop being indented, so it needs no `end`."),
    (&["/", "/"], "A comment starts with two dashes: `-- like this`."),
];

/// Words in a row, anywhere in the sentence. `#` is any number.
const INSIDE: &[(&[&str], &str)] = &[
    (&["is", "between"], "Write both ends: `age is at least 10 and age is at most 20`."),
    (&["is", "in"], "Turn it round: `fruits contains \"pear\"`."),
    (&["is", "not", "in"], "Turn it round: `fruits does not contain \"pear\"`."),
    (&["or", "more"], "HUCO says `is at least 18`."),
    (&["or", "less"], "HUCO says `is at most 18`."),
    (&["or", "fewer"], "HUCO says `is at most 18`."),
    (&["to", "power"], "HUCO says `power of 2 and 3`."),
    (&["how", "many"], "HUCO says `length of …`."),
    (&["number", "of"], "To count what is in a list, write `length of …`."),
    (&["size", "of"], "HUCO says `length of …`."),
    (&["random", "number", "between"], "HUCO says `random number from 1 to 10`."),
    (&["to", "ask"], "To ask a question, write `set name to the answer to \"What is your name? \"`."),
    (&["to", "input"], "To ask a question, write `set name to the answer to \"What is your name? \"`."),
    (&["as", "number"], "Say which kind of number: `as Integer` for a whole one, `as Decimal` for one like 2.5."),
    (&["#", "times"], "To do something several times, write `repeat 3 times:` and put it on an indented line below."),
    (&["is", "even"], "Teach HUCO the word: `to decide if n (Integer) is even:`, then an indented `return remainder of n and 2 is 0`."),
    (&["is", "odd"], "Teach HUCO the word: `to decide if n (Integer) is odd:`, then an indented `return remainder of n and 2 is not 0`."),
];

/// Words people compare with.
const MORE: &[&str] = &["over", "above", "bigger", "larger", "higher", "older", "longer", "taller"];
const LESS: &[&str] = &["under", "below", "smaller", "fewer", "lower", "younger", "shorter"];

/// Adds advice to the errors of a program that have none.
pub fn add(diagnostics: &mut [Diagnostic], src: &str) {
    if !diagnostics.iter().any(|d| !d.is_warning()) {
        return;
    }
    let (tokens, _) = lexer::lex(src);
    for d in diagnostics.iter_mut().filter(|d| !d.is_warning()) {
        let (before, after) = sentence(&tokens, d.span.start);
        if let Some(advice) = for_error(d, before, after) {
            d.help = Some(advice);
        }
    }
}

/// The tokens of the sentence at `at`, split there.
fn sentence(tokens: &[Token], at: usize) -> (&[Token], &[Token]) {
    let ends = |t: &Token| matches!(t.tok, Tok::End | Tok::Indent | Tok::Dedent | Tok::Eof);
    let first = tokens.partition_point(|t| t.span.start < at);
    // The end of a block has the same place as the word after it.
    let same_place = tokens[first..].iter().take_while(|t| matches!(t.tok, Tok::Indent | Tok::Dedent) && t.span.start == at).count();
    let split = first + same_place;
    let start = tokens[..split].iter().rposition(ends).map_or(0, |i| i + 1);
    let end = tokens[split..].iter().position(ends).map_or(tokens.len(), |i| split + i);
    (&tokens[start..split], &tokens[split..end])
}

/// A token as the tables above write it.
fn word(token: &Token) -> String {
    match &token.tok {
        Tok::Word(w) => w.clone(),
        Tok::TypeName(n) => n.to_lowercase(),
        Tok::Number { .. } => "#".into(),
        Tok::Text(_) => "\"".into(),
        Tok::Sym(s) => s.as_str().into(),
        _ => String::new(),
    }
}

fn for_error(d: &Diagnostic, before: &[Token], after: &[Token]) -> Option<String> {
    if let Some(help) = &d.help {
        return better_help(d, help, before, after);
    }
    match d.code {
        "E0007" => return Some("Text goes in double quotes: `\"Hello\"`.".into()),
        "E0008" if d.message.contains("`#`") => return Some("A comment starts with two dashes: `-- like this`.".into()),
        "E0101" | "E0201" | "E0202" | "E0205" => {}
        _ => return None,
    }
    let words: Vec<String> = before.iter().chain(after).map(word).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    by_type(d, &words).or_else(|| by_words(&words, before.len())).or_else(|| by_shape(d, &words, before.len()))
}

/// Replaces a suggestion that misses the likely mistake.
fn better_help(d: &Diagnostic, help: &str, before: &[Token], after: &[Token]) -> Option<String> {
    let words: Vec<String> = before.iter().chain(after).map(word).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if d.message.starts_with("I don't understand this sentence") {
        return starts(&words);
    }
    // `greet "Ada"` where the phrase was written `to greet name:`.
    let given_a_value = matches!(after.first().map(|t| &t.tok), Some(Tok::Text(_) | Tok::Number { .. }));
    if given_a_value && help.starts_with("This phrase is written: ") && d.message.starts_with("I expected `") {
        let slot = d.message.split('`').nth(1)?;
        return Some(format!("{help}. If `{slot}` stands for a value, say what kind where you write the phrase: `{slot} (Text)`."));
    }
    if d.code == "E0107" {
        return assignment(&words);
    }
    if help.starts_with("Fields belong to records") {
        return by_words(&words, before.len());
    }
    None
}

/// `x = 5` and `name is "Ada"`, as sentences.
fn assignment(words: &[&str]) -> Option<String> {
    match words {
        [name, "=" | "is", _, ..] if is_name(name) => Some(format!("To give `{name}` a value, write `set {name} to …`.")),
        _ => None,
    }
}

fn is_name(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_alphabetic) && !is_hard_reserved(word)
}

fn starts(words: &[&str]) -> Option<String> {
    STARTS.iter().find(|(start, _)| words.starts_with(start)).map(|(_, advice)| advice.to_string())
}

/// Text where a number, or a true or false, should be.
fn by_type(d: &Diagnostic, words: &[&str]) -> Option<String> {
    let advice = match d.code {
        "E0202" if d.message.starts_with("`plus`") && words.contains(&"\"") => {
            "To join text, put the value inside it: `\"You are {age}\"`. Or write `followed by`."
        }
        "E0202" if d.message.contains("text") && (d.message.starts_with('`') || d.message.contains("can't be compared")) => {
            "If the text holds a number, make it one: `set age to the answer to \"How old? \" as Integer`."
        }
        "E0205" if words.first() == Some(&"say") => "To show several things together, put them in one text: `say \"You are {age}\"`.",
        _ => return None,
    };
    Some(advice.into())
}

fn by_words(words: &[&str], at: usize) -> Option<String> {
    if let Some(advice) = starts(words) {
        return Some(advice);
    }
    let comparison = |list: &[&str]| words.windows(2).any(|w| w[0] == "is" && list.contains(&w[1]));
    if comparison(MORE) {
        return Some("HUCO says `is more than`.".into());
    }
    if comparison(LESS) {
        return Some("HUCO says `is less than`.".into());
    }
    let found = INSIDE.iter().find(|(inside, _)| {
        // Only where the sentence went wrong, so correct parts are left alone.
        let near = at.saturating_sub(inside.len())..=at;
        let is_repeat = inside[0] == "#" && words[0] == "repeat";
        !is_repeat && words.windows(inside.len()).enumerate().any(|(i, w)| w == *inside && near.contains(&i))
    });
    found.map(|(_, advice)| advice.to_string())
}

/// Mistakes seen from how the sentence is built.
fn by_shape(d: &Diagnostic, words: &[&str], at: usize) -> Option<String> {
    let found = words.get(at).copied().unwrap_or("");
    let expected_to = d.message.starts_with("I expected `to`");
    match words {
        ["set", name, "=", ..] if expected_to => return Some(format!("Write `set {name} to …`.")),
        ["set", first, second, ..] if expected_to && at == 2 && is_name(first) && is_name(second) => {
            return Some(format!("A name is one word. Join the words with a dash: `{first}-{second}`."));
        }
        ["for", name, "from" | "in", ..] if is_name(name) => return Some(format!("HUCO says `for each {name} {} …:`.", words[2])),
        ["set", name, "to", _, ","] | ["set", name, "to", _, ",", ..] if found == "," => {
            return Some(format!("To keep several values, make a list: `set {name} to a list of …`."));
        }
        _ => {}
    }
    if d.message.starts_with("I expected `:`") {
        return Some(if found == "then" {
            "Write `:` instead of `then`, and put what to do on indented lines below.".into()
        } else {
            "A line like this ends with `:`, and what it does goes on indented lines below.".into()
        });
    }
    let plain_words = words.len() > 1 && words[1..].iter().all(|w| w.chars().all(char::is_alphanumeric));
    if words.first() == Some(&"say") && plain_words && (d.code == "E0201" || at > 1) {
        return Some(format!("To say the words themselves, put them in quotes: `say \"{}\"`.", words[1..].join(" ")));
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::check::parse_and_check;

    /// The advice the first error of a program gives.
    fn advice(src: &str) -> String {
        let errors: Vec<_> = parse_and_check(src).diagnostics.into_iter().filter(|d| !d.is_warning()).collect();
        assert!(!errors.is_empty(), "no error in: {src}");
        errors[0].help.clone().unwrap_or_default()
    }

    #[test]
    fn every_common_mistake_gets_advice() {
        let cases = [
            ("print \"hi\"", "say …"),
            ("say 'Hello'", "double quotes"),
            ("name is \"Ada\"", "set name to …"),
            ("x = 5", "set x to …"),
            ("set x = 5", "set x to …"),
            ("set first name to \"Ada\"", "`first-name`"),
            ("set fruits to \"apple\", \"pear\"", "set fruits to a list of"),
            ("set age to 5\nincrease age by 1", "add 1 to score"),
            ("set age to 5\nsay \"You are \" + age", "{age}"),
            ("set age to 5\nsay \"You are \" and age", "one text"),
            ("ask \"Name?\"", "the answer to"),
            ("set name to ask \"Name?\"", "the answer to"),
            ("set age to 5\nif age is over 18:\n    say 1", "is more than"),
            ("set age to 5\nif age is younger than 18:\n    say 1", "is less than"),
            ("set age to 5\nif age is between 1 and 9:\n    say 1", "is at least"),
            ("set age to 5\nif age is 18 or more:\n    say 1", "is at least 18"),
            ("if 1 is 1 then say 1", "instead of `then`"),
            ("if 1 is 1\n    say 1", "ends with `:`"),
            ("repeat 3 times\n    say 1", "ends with `:`"),
            ("if 1 is 1:\n    say 1\nelse:\n    say 2", "otherwise:"),
            ("if 1 is 2:\n    say 1\nelse if 1 is 1:\n    say 2", "otherwise if"),
            ("for i from 1 to 3:\n    say i", "for each i from"),
            ("for every i from 1 to 3:\n    say i", "for each"),
            ("say 2 to the power of 3", "power of 2 and 3"),
            ("set n to a random number between 1 and 10", "from 1 to 10"),
            ("set xs to a list of 1, 2\nsay how many xs", "length of"),
            ("set xs to a list of 1, 2\nsay number of xs", "length of"),
            ("set xs to a list of 1, 2\nif 1 is in xs:\n    say 1", "contains"),
            ("say hello", "say \"hello\""),
            ("say hello world", "say \"hello world\""),
            ("say \"Hello\" 3 times", "repeat 3 times:"),
            ("set x to 3\nif x is even:\n    say 1", "to decide if n (Integer) is even:"),
            ("set age to the answer to \"?\" as a number", "as Integer"),
            ("set age to the answer to \"?\"\nif age is more than 3:\n    say 1", "as Integer"),
            ("set age to the answer to \"?\"\nsay age plus 1", "as Integer"),
            ("to greet name:\n    say 1\ngreet \"Ada\"", "`name (Text)`"),
            ("define greet:\n    say 1", "to greet person (Text):"),
            ("# note", "two dashes"),
            ("// note", "two dashes"),
        ];
        let missed: Vec<String> = cases
            .iter()
            .map(|(src, wanted)| (src, wanted, advice(src)))
            .filter(|(_, wanted, got)| !got.contains(*wanted))
            .map(|(src, wanted, got)| format!("{src:?}\n    wanted {wanted:?}, got {got:?}"))
            .collect();
        assert!(missed.is_empty(), "{}", missed.join("\n"));
    }

    #[test]
    fn suggestions_the_checker_made_are_kept() {
        assert_eq!(advice("set price to 1\nsay prise"), "Did you mean `price`?");
    }
}
