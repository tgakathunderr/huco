//! What the language server knows about one open document: it is parsed and
//! checked together with the modules it uses, as `huco check` would.

use std::path::{Path, PathBuf};

use serde_json::{json, Value as Json};

use crate::ast::Item;
use crate::check::{check_program_typed, TypeInfo};
use crate::diag::{in_file, Diagnostic};
use crate::parser::{parse_source, ParseOutput};
use crate::token::Span;

pub struct Document {
    uri: String,
    /// The document's own text.
    text: String,
    /// The text joined with the modules it uses; the document is `joined[..split]`.
    joined: String,
    split: usize,
    parsed: ParseOutput,
    info: TypeInfo,
    problems: Vec<Diagnostic>,
}

impl Document {
    pub fn new(uri: &str, text: String) -> Self {
        let path = path_of(uri);
        let (joined, load_problem) = match path.as_deref().map(|p| crate::modules::load_with(p, text.clone())) {
            Some(Ok(joined)) => (joined, None),
            Some(Err(problem)) => (text.clone(), Some(problem)),
            None => (text.clone(), None),
        };
        let split = joined.find(&format!("\n{}", crate::modules::MARKER)).unwrap_or(joined.len());
        let parsed = parse_source(&joined);
        let mut problems = parsed.diagnostics.clone();
        let mut info = TypeInfo::default();
        if !problems.iter().any(|d| !d.is_warning()) {
            let (found, typed) = check_program_typed(&parsed.program, &parsed.tables, &joined);
            problems.extend(found);
            problems.extend(crate::modules::problems(&parsed.program, &parsed.tables, &typed, &joined));
            info = typed;
        }
        crate::advice::add(&mut problems, &joined);
        if let Some(problem) = load_problem {
            problems.push(Diagnostic::new("E0230", problem.lines().next().unwrap_or("").trim_start_matches("error[E0230]: ").to_string(), first_use(&text)));
        }
        Self { uri: uri.to_string(), text, joined, split, parsed, info, problems }
    }

    /// The problems, as LSP diagnostics; those in used modules are shown at the
    /// `use` line, as one.
    pub fn diagnostics(&self) -> Vec<Json> {
        let mut out = Vec::new();
        let mut in_modules = 0;
        for d in &self.problems {
            if d.span.start >= self.split {
                in_modules += usize::from(!d.is_warning());
                continue;
            }
            let mut message = d.message.clone();
            if let Some(help) = &d.help {
                message.push_str(&format!("\n{help}"));
            }
            let severity = if d.is_warning() { 2 } else { 1 };
            out.push(json!({ "range": self.range(d.span), "severity": severity, "code": d.code, "source": "huco", "message": message }));
        }
        if in_modules > 0 {
            let message = format!("The modules this file uses have {in_modules} problem(s); open them, or run `huco check`, to see them.");
            out.push(json!({ "range": self.range(first_use(&self.text)), "severity": 1, "source": "huco", "message": message }));
        }
        out
    }

    /// A byte offset from an LSP position (a line, and UTF-16 units along it).
    pub fn offset(&self, line: u64, character: u64) -> usize {
        let start: usize = self.text.split_inclusive('\n').take(usize::try_from(line).unwrap_or(usize::MAX)).map(str::len).sum();
        let mut units = 0u64;
        for (i, c) in self.text[start.min(self.text.len())..].char_indices() {
            if units >= character || c == '\n' {
                return start + i;
            }
            units += c.len_utf16() as u64;
        }
        self.text.len()
    }

    fn position(&self, offset: usize) -> Json {
        position_in(&self.text, offset)
    }

    fn range(&self, span: Span) -> Json {
        json!({ "start": self.position(span.start), "end": self.position(span.end.max(span.start)) })
    }

    /// The type of what is under the cursor, or the phrase it calls.
    pub fn hover(&self, at: usize) -> Option<Json> {
        let smallest = |spans: &mut dyn Iterator<Item = (usize, usize)>| spans.filter(|&(s, e)| s <= at && at < e.max(s + 1)).min_by_key(|&(s, e)| e - s);
        let text = if let Some(span) = smallest(&mut self.info.calls.keys().copied()) {
            let id = self.info.calls[&span];
            let sig = &self.parsed.tables.phrases[id];
            format!("{}{}", sig.display(), self.info.returns.get(&id).map(|t| format!("\ngives {t}")).unwrap_or_default())
        } else if let Some(span) = smallest(&mut self.info.vars.keys().copied()) {
            format!("{} ({})", self.source(span), self.info.vars[&span])
        } else {
            let span = smallest(&mut self.info.exprs.keys().copied())?;
            format!("{}: {}", self.source(span), self.info.exprs[&span])
        };
        Some(json!({ "contents": { "kind": "markdown", "value": format!("```huco\n{text}\n```") } }))
    }

    fn source(&self, (start, end): (usize, usize)) -> &str {
        self.joined.get(start..end).unwrap_or("").trim()
    }

    /// Statements, phrases (written with `…` for their inputs), types and variables.
    pub fn completions(&self) -> Json {
        let mut items: Vec<Json> = crate::keywords::STATEMENT_TEMPLATES.iter().map(|(word, template)| json!({ "label": word, "detail": template, "kind": 14 })).collect();
        let mut phrases: Vec<String> = self.parsed.tables.phrases.iter().map(|p| p.call_text().replace('_', "…")).collect();
        phrases.sort();
        phrases.dedup();
        items.extend(phrases.into_iter().map(|p| json!({ "label": p, "kind": 3 })));
        for item in &self.parsed.program.items {
            let name = match item {
                Item::Record(def) => &def.name.name,
                Item::Choice(def) => &def.name.name,
                _ => continue,
            };
            items.push(json!({ "label": name, "kind": 7 }));
        }
        let mut names: Vec<&str> = self.info.vars.keys().filter(|&&(s, _)| s < self.split).map(|&span| self.source(span)).collect();
        names.sort_unstable();
        names.dedup();
        items.extend(names.into_iter().map(|n| json!({ "label": n, "kind": 6 })));
        json!(items)
    }

    /// Where the phrase called, or the type named, under the cursor is defined.
    pub fn definition(&self, at: usize) -> Option<Json> {
        let call = self.info.calls.iter().filter(|(&(s, e), _)| s <= at && at < e).min_by_key(|(&(s, e), _)| e - s);
        let span = match call {
            Some((_, &id)) if id >= self.parsed.tables.prelude_count => self.parsed.tables.phrases[id].span,
            _ => {
                let word = word_at(&self.text, at)?;
                self.parsed.program.items.iter().find_map(|item| match item {
                    Item::Record(def) if def.name.name == word => Some(def.name.span),
                    Item::Choice(def) if def.name.name == word => Some(def.name.span),
                    _ => None,
                })?
            }
        };
        let (file, text, local) = in_file(&self.joined, "", span);
        let uri = if file.is_empty() { self.uri.clone() } else { uri_of(Path::new(&file))? };
        let range = json!({ "start": position_in(text, local.start), "end": position_in(text, local.end) });
        Some(json!({ "uri": uri, "range": range }))
    }

    /// The whole document laid out by `huco format`, as one edit.
    pub fn formatting(&self) -> Option<Json> {
        let formatted = crate::format::format_with(&self.text, &self.joined[self.split..]).ok()?;
        if formatted == self.text {
            return Some(json!([]));
        }
        Some(json!([{ "range": self.range(Span::new(0, self.text.len())), "newText": formatted }]))
    }
}

fn position_in(text: &str, offset: usize) -> Json {
    let offset = offset.min(text.len());
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character: usize = before[line_start..].chars().map(char::len_utf16).sum();
    json!({ "line": line, "character": character })
}

fn word_at(text: &str, at: usize) -> Option<&str> {
    let is_word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let start = text.get(..at)?.rfind(|c: char| !is_word(c)).map_or(0, |i| i + 1);
    let end = text.get(at..)?.find(|c: char| !is_word(c)).map_or(text.len(), |i| at + i);
    text.get(start..end).filter(|w| !w.is_empty())
}

/// The span of the first `use` line, where problems in modules are shown.
fn first_use(text: &str) -> Span {
    let start = text.lines().scan(0, |at, l| {
        let here = *at;
        *at += l.len() + 1;
        Some((here, l))
    });
    start.filter(|(_, l)| l.starts_with("use ")).map(|(at, l)| Span::new(at, at + l.len())).next().unwrap_or(Span::new(0, 0))
}

/// The file a `file://` URI names.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path` names a file on another computer.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        match (raw[i], raw.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())) {
            (b'%', Some(b)) => {
                bytes.push(b);
                i += 3;
            }
            (b, _) => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `/C:/Users/…` on Windows is `C:/Users/…`.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => path[1..].to_string(),
        _ => path,
    };
    Some(PathBuf::from(path))
}

/// A `file://` URI for a path.
pub fn uri_of(path: &Path) -> Option<String> {
    let path = path.to_str()?.replace('\\', "/");
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    let mut out = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(char::from(b)),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    Some(out)
}
