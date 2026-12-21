//! Diagnostics and how they are printed (spec/06-errors.md §6.2).

use crate::token::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    /// `E…` for errors, `W…` for warnings.
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    /// A short note printed next to the `^^^` marker.
    pub label: Option<String>,
    /// A suggestion printed under the source line.
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Self { code, message: message.into(), span, label: None, help: None }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn is_warning(&self) -> bool {
        self.code.starts_with('W')
    }
}

struct Location {
    line: usize,
    col: usize,
    line_text: String,
    caret_len: usize,
}

fn locate(src: &str, span: Span) -> Location {
    let start = floor_char_boundary(src, span.start.min(src.len()));
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[start..].find('\n').map_or(src.len(), |i| start + i);
    let end = floor_char_boundary(src, span.end.clamp(start, line_end));
    Location {
        line: src[..start].matches('\n').count() + 1,
        col: src[line_start..start].chars().count() + 1,
        line_text: src[line_start..line_end].trim_end_matches('\r').to_string(),
        caret_len: src[start..end].chars().count().max(1),
    }
}

fn floor_char_boundary(src: &str, mut i: usize) -> usize {
    while !src.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// For a source joined from several files (see `modules`): the file `at` is in
/// (`main` before the first marker), and where that file's text starts and ends.
pub fn region(src: &str, main: &str, at: usize) -> (String, usize, usize) {
    let marker = format!("\n{}", crate::modules::MARKER);
    let at = floor_char_boundary(src, at.min(src.len()));
    let Some(i) = src[..at].rfind(&marker) else {
        return (main.to_string(), 0, src.find(&marker).unwrap_or(src.len()));
    };
    let label_start = i + marker.len();
    let label_end = src[label_start..].find('\n').map_or(src.len(), |j| label_start + j);
    let start = (label_end + 1).min(src.len());
    let end = src[start..].find(&marker).map_or(src.len(), |j| start + j);
    (src[label_start..label_end].trim_end_matches('\r').to_string(), start, end)
}

/// A span of a joined source as the file it is in, that file's text, and the span within it.
pub fn in_file<'s>(src: &'s str, main: &str, span: Span) -> (String, &'s str, Span) {
    let (file, start, end) = region(src, main, span.start);
    let local = Span::new(span.start.saturating_sub(start), span.end.saturating_sub(start).min(end - start));
    (file, &src[start..end], local)
}

/// Formats a diagnostic. The default style quotes the source line; `terse` gives one line.
pub fn render(d: &Diagnostic, file: &str, src: &str, terse: bool) -> String {
    let (file, src, span) = in_file(src, file, d.span);
    let file = file.as_str();
    let loc = locate(src, span);
    let kind = if d.is_warning() { "warning" } else { "error" };
    if terse {
        let mut s = format!("{file}:{}:{}: {kind}[{}]: {}", loc.line, loc.col, d.code, d.message);
        if let Some(h) = &d.help {
            s.push_str(&format!(" ({h})"));
        }
        return s;
    }
    let pad = " ".repeat(loc.line.to_string().len());
    let mut s = format!(
        "{kind}[{code}]: {msg}\n{pad}--> {file}:{line}:{col}\n{pad} |\n{line} | {text}\n{pad} | {space}{carets}",
        code = d.code,
        msg = d.message,
        line = loc.line,
        col = loc.col,
        text = loc.line_text,
        space = " ".repeat(loc.col - 1),
        carets = "^".repeat(loc.caret_len),
    );
    if let Some(label) = &d.label {
        s.push(' ');
        s.push_str(label);
    }
    s.push('\n');
    if let Some(help) = &d.help {
        s.push_str(&format!("{pad} = {help}\n"));
    }
    s
}
