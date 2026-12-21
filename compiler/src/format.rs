//! `huco format`: one layout for every HUCO file.
//!
//! - Indentation is four spaces per block, worked out from the blocks the
//!   indentation already shows.
//! - A comment on a line of its own is indented like the code after it.
//! - Runs of spaces between words become one; text in quotes and the space
//!   before a comment at the end of a line (often lined up) are kept.
//! - Trailing spaces go; blank lines are at most one in a row, none at the start
//!   or end; the file ends with one newline; a file with `\r\n` line endings
//!   keeps them (as git gives files on Windows), others get `\n`.
//!
//! Formatting never changes what a program means: the result is parsed again and
//! must give the same syntax tree, or the file is left as it was.

use crate::ast_print::Printer;
use crate::parser::parse_source;

/// Formats the file at `path`: gives its text and the formatted text.
pub fn format_file(path: &std::path::Path) -> Result<(String, String), String> {
    let joined = crate::modules::load(path)?;
    let split = joined.find(&format!("\n{}", crate::modules::MARKER)).unwrap_or(joined.len());
    let original = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let formatted = format_with(&original, &joined[split..])?;
    Ok((original, formatted))
}

/// The formatted text, or why the file can't be formatted.
pub fn format(src: &str) -> Result<String, String> {
    format_with(src, "")
}

/// Formats a file whose used modules are `modules` (the part of its joined
/// source after it, see `modules::load`), which phrases may come from.
pub fn format_with(src: &str, modules: &str) -> Result<String, String> {
    let before = parse_source(&format!("{src}{modules}"));
    if before.diagnostics.iter().any(|d| !d.is_warning()) {
        return Err("it has problems; fix them first (`huco check` shows them)".into());
    }
    let formatted = layout(src);
    let after = parse_source(&format!("{formatted}{modules}"));
    let same = Printer::new(&before.tables).program(&before.program) == Printer::new(&after.tables).program(&after.program);
    if !same || after.diagnostics.iter().any(|d| !d.is_warning()) {
        return Err("formatting would change its meaning, so it was left as it was (please report this)".into());
    }
    Ok(if src.contains("\r\n") { formatted.replace('\n', "\r\n") } else { formatted })
}

/// One source line: its indentation width, and the rest.
struct Line<'s> {
    width: usize,
    text: &'s str,
}

fn layout(src: &str) -> String {
    let lines: Vec<Line> = src
        .lines()
        .map(|l| {
            let l = l.trim_end();
            let text = l.trim_start();
            let width = l[..l.len() - text.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
            Line { width, text }
        })
        .collect();
    let levels = levels(&lines);
    let mut out = String::with_capacity(src.len());
    let mut blank = false;
    for (line, level) in lines.iter().zip(levels) {
        if line.text.is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if blank {
            out.push('\n');
            blank = false;
        }
        out.push_str(&"    ".repeat(level));
        out.push_str(&tidy(line.text));
        out.push('\n');
    }
    out
}

/// The block depth of each line: from the stack of indentation widths of the
/// code lines; a comment line takes the depth of the code line after it.
fn levels(lines: &[Line]) -> Vec<usize> {
    let mut stack = vec![0usize];
    let mut levels: Vec<Option<usize>> = Vec::with_capacity(lines.len());
    for line in lines {
        if line.text.is_empty() || line.text.starts_with("--") {
            levels.push(None);
            continue;
        }
        while stack.len() > 1 && line.width < stack[stack.len() - 1] {
            stack.pop();
        }
        if line.width > stack[stack.len() - 1] {
            stack.push(line.width);
        }
        levels.push(Some(stack.len() - 1));
    }
    let mut next = 0;
    let mut out = vec![0; lines.len()];
    for i in (0..lines.len()).rev() {
        if let Some(level) = levels[i] {
            next = level;
        }
        out[i] = levels[i].unwrap_or(next);
    }
    out
}

/// One space between words outside quotes; the gap before a trailing comment kept.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    let mut in_text = false;
    while let Some((i, c)) = chars.next() {
        if in_text {
            out.push(c);
            match c {
                '\\' => {
                    if let Some((_, next)) = chars.next() {
                        out.push(next);
                    }
                }
                '"' => in_text = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_text = true;
                out.push(c);
            }
            '-' if text[i..].starts_with("--") => {
                out.push_str(&text[i..]);
                break;
            }
            ' ' | '\t' => {
                let start = i;
                while chars.peek().is_some_and(|&(_, c)| c == ' ' || c == '\t') {
                    chars.next();
                }
                let end = chars.peek().map_or(text.len(), |&(j, _)| j);
                if text[end..].starts_with("--") {
                    out.push_str(&text[start..end]);
                } else {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_by_blocks_and_tidies_spaces() {
        let src = "\n\nset  x   to 1\nif x is 1:\n  say   \"a  b\"   -- kept\n\n\n\n  if x > 0:\n     say x\n-- a note\n  say  2\nsay 3  \n";
        let want = "set x to 1\nif x is 1:\n    say \"a  b\"   -- kept\n\n    if x > 0:\n        say x\n    -- a note\n    say 2\nsay 3\n";
        assert_eq!(format(src).expect("formats"), want);
    }

    #[test]
    fn formatting_twice_changes_nothing() {
        for example in [include_str!("../../spec/examples/18-maps.huco"), include_str!("../../spec/examples/26-shapes.huco"), include_str!("stdlib/json.huco")] {
            let once = format(example).expect("formats");
            assert_eq!(format(&once).expect("formats again"), once);
        }
    }

    #[test]
    fn keeps_windows_line_endings() {
        assert_eq!(format("set  x to 1\r\nsay x\r\n").expect("formats"), "set x to 1\r\nsay x\r\n");
    }

    #[test]
    fn refuses_files_with_problems() {
        assert!(format("set to\n").is_err());
    }
}
