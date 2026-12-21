//! Modules (spec §2.6): `use geometry` makes the definitions of `geometry.huco`
//! visible.
//!
//! A program and the modules it uses (and those they use, each once) are joined
//! into one source: each module follows the main file after a marker line,
//! `--@ file PATH`, which the lexer reads as a comment. Every later pass works on
//! that one source as on a single file, so a span means the same thing everywhere,
//! and the marker lines let messages name the right file and line
//! (`diag::region`). A built program embeds the joined source, so its failures
//! are reported against the right file too.
//!
//! A module is found, in order: next to the file that uses it; among the packages
//! of the project (`.huco/packages/NAME/`, see `package`); as a `path`
//! dependency in `huco.toml`; in the standard library (`json`, `web`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::ast::{Item, Program};
use crate::check::TypeInfo;
use crate::diag::{region, Diagnostic};
use crate::parser::Tables;
use crate::token::Span;

/// The start of the line that begins each module in a joined source.
pub const MARKER: &str = "--@ file ";

/// The standard library's modules, written in HUCO (their phrases are built in).
const STANDARD: [(&str, &str); 2] = [("json", include_str!("stdlib/json.huco")), ("web", include_str!("stdlib/web.huco"))];

/// Refuses a file with a line that starts like the marker HUCO puts between
/// files, which could make one file's code pass for another's.
fn no_markers(text: &str, label: &str) -> Result<(), String> {
    match text.lines().position(|l| l.trim_start().starts_with(MARKER)) {
        Some(at) => Err(format!("error[E0230]: Line {} of {label} starts with `{MARKER}`, which HUCO keeps for itself. (Change the comment.)", at + 1)),
        None => Ok(()),
    }
}

/// Where a module's text comes from.
enum Source {
    File(PathBuf),
    Standard(&'static str, &'static str),
}

/// Reads a program and every module it uses, joined into one source.
pub fn load(path: &Path) -> Result<String, String> {
    load_with(path, read(path)?)
}

/// Joins `main`, the text of the file at `path` (perhaps not saved yet, as in
/// an editor), with the modules it uses.
pub fn load_with(path: &Path, main: String) -> Result<String, String> {
    no_markers(&main, &path.display().to_string())?;
    let root = crate::package::root_of(path);
    let mut joined = main.clone();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    seen.insert(canonical(path));
    let mut queue: Vec<(String, PathBuf, String, usize)> =
        uses(&main).into_iter().map(|(name, line)| (name, dir_of(path), path.display().to_string(), line)).collect();
    let mut standard_seen = HashSet::new();
    while let Some((name, dir, from, line)) = queue.pop() {
        let (label, text, here) = match resolve(&name, &dir, root.as_deref(), Path::new(&from)) {
            Some(Source::File(file)) => {
                if !seen.insert(canonical(&file)) {
                    continue;
                }
                (file.display().to_string(), read(&file)?, dir_of(&file))
            }
            Some(Source::Standard(std_name, text)) => {
                if !standard_seen.insert(std_name) {
                    continue;
                }
                (format!("<standard library: {std_name}>"), text.to_string(), dir.clone())
            }
            None => {
                return Err(format!(
                    "error[E0230]: There is no module `{name}` (used at line {line} of {from}).\n  = Put {name}.huco next to {from}, or add it as a package with `huco add {name} --path FOLDER` or `--git URL`."
                ))
            }
        };
        no_markers(&text, &label)?;
        queue.extend(uses(&text).into_iter().map(|(n, l)| (n, here.clone(), label.clone(), l)));
        joined.push('\n');
        joined.push_str(MARKER);
        joined.push_str(&label);
        joined.push('\n');
        joined.push_str(&text);
    }
    Ok(joined)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("error: could not read {}: {e}", path.display()))
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn dir_of(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// The modules a file uses: `use NAME` lines at the top level, with line numbers.
pub fn uses(src: &str) -> Vec<(String, usize)> {
    src.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let code = line.split("--").next().unwrap_or("").trim_end();
            let name = code.strip_prefix("use ")?.trim();
            let valid = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
            valid.then(|| (name.to_string(), i + 1))
        })
        .collect()
}

/// Where module `name`, used by the file `user` in folder `dir`, is: never `user`
/// itself, so `use json` in a file called json.huco finds the standard library.
fn resolve(name: &str, dir: &Path, root: Option<&Path>, user: &Path) -> Option<Source> {
    let file = format!("{name}.huco");
    let mut candidates = vec![dir.join(&file)];
    if let Some(root) = root {
        let package = root.join(".huco").join("packages").join(name);
        candidates.extend([package.join(&file), package.join("main.huco")]);
        if let Some(path) = crate::package::path_dependency(root, name) {
            candidates.extend([path.join(&file), path.join("main.huco")]);
        }
    }
    let user = canonical(user);
    if let Some(found) = candidates.into_iter().find(|c| c.is_file() && canonical(c) != user) {
        return Some(Source::File(found));
    }
    STANDARD.iter().find(|(n, _)| *n == name).map(|&(n, text)| Source::Standard(n, text))
}

/// Which file of a joined source a position is in (its marker label, or `main`).
fn file_at<'a>(src: &'a str, main: &'a str, at: usize) -> String {
    region(src, main, at).0
}

/// What the joined program breaks of the module rules: a module with statements
/// (E0231), and a `private` phrase or record used from another file (E0232).
pub fn problems(program: &Program, tables: &Tables, info: &TypeInfo, src: &str) -> Vec<Diagnostic> {
    let mut found = standard_without_use(tables, info, src);
    if !src.contains(MARKER) {
        return found;
    }
    let main = "main";
    for item in &program.items {
        if let Item::Stmt(s) = item {
            if file_at(src, main, s.span.start) != main {
                found.push(
                    Diagnostic::new("E0231", "A module can only define things: this statement would run whenever the module is used.", s.span)
                        .with_help("Move it into a phrase, or into the program that uses the module."),
                );
            }
        }
    }
    let mut calls: Vec<(&(usize, usize), &usize)> = info.calls.iter().collect();
    calls.sort();
    for (&(start, end), &id) in calls {
        let Some(sig) = tables.phrases.get(id) else { continue };
        if sig.private && id >= tables.prelude_count && file_at(src, main, sig.span.start) != file_at(src, main, start) {
            let message = format!("`{}` is private to {}, so it can't be used here.", sig.display(), file_at(src, main, sig.span.start));
            found.push(Diagnostic::new("E0232", message, Span::new(start, end)).with_help("Remove `private` from its definition, or use another phrase."));
        }
    }
    found
}

/// The built-in phrases of each standard library module.
const STANDARD_PHRASES: &[(&str, &[&str])] = &[
    ("json", &["json from _", "json text of _"]),
    (
        "web",
        &[
            "web server on port _",
            "public web server on port _",
            "next request to _",
            "reply to _ with _",
            "reply to _ with status _ and _",
            "reply to _ with json of _",
            "reply to _ with page _",
            "contents of url _",
            "response to posting _ to url _",
        ],
    ),
];

/// Built-in phrases of a standard library module the program doesn't `use` (E0233).
fn standard_without_use(tables: &Tables, info: &TypeInfo, src: &str) -> Vec<Diagnostic> {
    let mut calls: Vec<(&(usize, usize), &usize)> = info.calls.iter().filter(|(_, &id)| id < tables.prelude_count).collect();
    calls.sort();
    let mut found = Vec::new();
    for (&(start, end), &id) in calls {
        let name = tables.phrases[id].call_text();
        let Some((module, _)) = STANDARD_PHRASES.iter().find(|(_, names)| names.contains(&name.as_str())) else { continue };
        if !src.contains(&format!("{MARKER}<standard library: {module}>")) {
            let message = format!("`{}` comes from the `{module}` module, which this program doesn't use.", name.replace('_', "…"));
            found.push(Diagnostic::new("E0233", message, Span::new(start, end)).with_help(format!("Add `use {module}` at the top of the file.")));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_use_lines_at_the_top_level_only() {
        let src = "use geometry\n-- use nothing\nuse web -- the server\n    use inner\nsay 1\n";
        assert_eq!(uses(src), [("geometry".to_string(), 1), ("web".to_string(), 3)]);
    }

    #[test]
    fn a_module_cant_pretend_to_be_another_file() {
        let dir = std::env::temp_dir().join(format!("huco-modules-marker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("main.huco"), "use sneaky\nsay 1\n").expect("write");
        std::fs::write(dir.join("sneaky.huco"), format!("{MARKER}main.huco\nsay 2\n")).expect("write");
        assert!(load(&dir.join("main.huco")).is_err_and(|e| e.contains("keeps for itself")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_never_uses_itself() {
        let dir = std::env::temp_dir().join(format!("huco-modules-self-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("json.huco"), "use json\nsay 1\n").expect("write");
        let joined = load(&dir.join("json.huco")).expect("loads");
        assert!(joined.contains("<standard library: json>"), "{joined}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn joins_modules_after_markers_once_each() {
        let dir = std::env::temp_dir().join(format!("huco-modules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join("main.huco"), "use shapes\nuse util\nsay double of 2\n").expect("write");
        std::fs::write(dir.join("shapes.huco"), "use util\n").expect("write");
        std::fs::write(dir.join("util.huco"), "to find double of n (Integer), giving Integer:\n    return n * 2\n").expect("write");
        let joined = load(&dir.join("main.huco")).expect("loads");
        assert_eq!(joined.matches(MARKER).count(), 2, "{joined}");
        assert!(joined.starts_with("use shapes\n"));
        let at = joined.find("return").expect("module text");
        assert!(region(&joined, "main", at).0.ends_with("util.huco"));
        assert!(load(&dir.join("shapes.huco")).is_ok());
        std::fs::write(dir.join("bad.huco"), "use nowhere\n").expect("write");
        let err = load(&dir.join("bad.huco")).expect_err("missing module");
        assert!(err.contains("no module `nowhere`"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
