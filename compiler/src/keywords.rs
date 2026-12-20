//! Reserved words (spec/05-vocabulary.md §5.1).

/// Words that can never be names, nor the first word of a phrase.
pub const HARD_RESERVED: &[&str] = &[
    // statements
    "set", "let", "add", "subtract", "multiply", "divide", "remove", "say", "write", "if",
    "otherwise", "while", "repeat", "for", "each", "depending", "try", "fail", "return", "stop",
    "skip", "check", "do", "test", "use", "private", "to",
    // expressions
    "and", "or", "not", "is", "plus", "minus", "times", "divided", "followed", "by", "as", "of",
    "in", "item", "new", "list", "map", "empty", "true", "false", "nothing", "it",
];

/// A line ending with one of these words continues on the next line (spec §1.8).
pub const CONTINUATION_WORDS: &[&str] = &["and", "or", "with", "by", "plus", "minus", "times"];

/// The shape of each built-in statement, used for "did you mean" suggestions.
pub const STATEMENT_TEMPLATES: &[(&str, &str)] = &[
    ("set", "set … to …"),
    ("let", "let … be …"),
    ("add", "add … to …"),
    ("subtract", "subtract … from …"),
    ("multiply", "multiply … by …"),
    ("divide", "divide … by …"),
    ("remove", "remove … from …"),
    ("say", "say …"),
    ("write", "write …"),
    ("if", "if …:"),
    ("while", "while …:"),
    ("repeat", "repeat … times:"),
    ("for", "for each … in …:"),
    ("depending", "depending on …:"),
    ("try", "try:"),
    ("fail", "fail with …"),
    ("return", "return …"),
    ("stop", "stop"),
    ("skip", "skip"),
    ("check", "check that …"),
    ("do", "do these at the same time:"),
];

pub fn is_hard_reserved(word: &str) -> bool {
    HARD_RESERVED.contains(&word)
}

pub fn is_article(word: &str) -> bool {
    matches!(word, "a" | "an" | "the")
}

/// A replacement idea for a reserved word someone tried to use as a name.
pub fn name_suggestion(word: &str) -> String {
    let idea = match word {
        "list" => "items",
        "map" => "table",
        "set" => "group",
        "item" => "entry",
        "it" => "this-one",
        "times" => "count",
        _ => return "Choose a different name.".into(),
    };
    format!("Try a name like `{idea}`.")
}

/// Levenshtein distance between two words, counted in characters.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_distance_counts_single_changes() {
        assert_eq!(edit_distance("say", "say"), 0);
        assert_eq!(edit_distance("sya", "say"), 2);
        assert_eq!(edit_distance("sy", "say"), 1);
        assert_eq!(edit_distance("", "add"), 3);
    }
}
