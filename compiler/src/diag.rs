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

/// Formats a diagnostic. The default style quotes the source line; `terse` gives one line.
pub fn render(d: &Diagnostic, file: &str, src: &str, terse: bool) -> String {
    let loc = locate(src, d.span);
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
