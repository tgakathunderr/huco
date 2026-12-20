//! Pass 1: build the phrase table and record field lists before parsing statements
//! (spec/03-phrases.md §3.3).

use super::defs::TypeDefKind;
use super::{Parser, Tables};
use crate::ast::ChoiceOption;
use crate::diag::Diagnostic;
use crate::lexer::lex;
use crate::token::{Tok, Token};

/// Headers of the core prelude (spec/05-vocabulary.md §5.4).
const PRELUDE: &str = include_str!("../prelude.huco");

pub(crate) fn load_prelude(tables: &mut Tables) {
    let (tokens, lex_diags) = lex(PRELUDE);
    let mut diags = Vec::new();
    collect(&tokens, tables, &mut diags);
    debug_assert!(lex_diags.is_empty() && diags.is_empty(), "prelude is invalid: {lex_diags:?} {diags:?}");
}

/// Scans the top-level sentences of a file for phrase headers and type definitions.
/// Header syntax errors are left for pass 2 to report, so they appear only once.
pub(crate) fn collect(toks: &[Token], tables: &mut Tables, diags: &mut Vec<Diagnostic>) {
    let empty = Tables::default();
    let mut depth = 0usize;
    let mut at_start = true;
    for i in 0..toks.len() {
        if depth == 0 && at_start {
            let mut p = Parser::new(toks, &empty);
            p.pos = i;
            let private = usize::from(p.is_word("private"));
            if p.is_word_at(private, "to") {
                if let Ok(sig) = p.parse_phrase_header() {
                    let span = sig.span;
                    if let Err(existing) = tables.add_phrase(sig) {
                        let other = tables.phrases[existing].display();
                        diags.push(
                            Diagnostic::new("E0216", "This phrase is defined twice.", span)
                                .with_help(format!("`{other}` already exists with the same input types.")),
                        );
                    }
                }
            } else {
                match p.type_def_kind(private) {
                    Some(TypeDefKind::Record) => {
                        if let Tok::TypeName(name) = &toks[i + private].tok {
                            tables.records.insert(name.clone(), record_fields(toks, i));
                        }
                    }
                    Some(TypeDefKind::Choice) => {
                        if let Ok(choice) = p.parse_choice_def() {
                            for option in choice.options {
                                if let ChoiceOption::Data { name, fields } = option {
                                    let names = fields.into_iter().map(|(f, _)| f.name).collect();
                                    tables.records.insert(name.name, names);
                                }
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        match toks[i].tok {
            Tok::Indent => {
                depth += 1;
                at_start = true;
            }
            Tok::Dedent => {
                depth = depth.saturating_sub(1);
                at_start = true;
            }
            Tok::End => at_start = true,
            _ => at_start = false,
        }
    }
}

/// The field names of a record: the first word of each line in its block.
fn record_fields(toks: &[Token], from: usize) -> Vec<String> {
    let Some(open) = toks[from..].iter().position(|t| matches!(t.tok, Tok::Indent | Tok::End | Tok::Eof)) else {
        return Vec::new();
    };
    let open = from + open;
    if !matches!(toks[open].tok, Tok::Indent) {
        return Vec::new();
    }
    let mut fields = Vec::new();
    let mut depth = 0usize;
    let mut at_start = true;
    for t in &toks[open..] {
        match &t.tok {
            Tok::Indent => {
                depth += 1;
                at_start = true;
            }
            Tok::Dedent => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                at_start = true;
            }
            Tok::End => at_start = true,
            Tok::Word(w) if depth == 1 && at_start => {
                fields.push(w.clone());
                at_start = false;
            }
            _ => at_start = false,
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every prelude header must register: a broken one would otherwise fail silently.
    #[test]
    fn prelude_parses_cleanly_and_registers_every_phrase() {
        let (tokens, lex_diags) = lex(PRELUDE);
        assert!(lex_diags.is_empty(), "{lex_diags:?}");
        let mut tables = Tables::default();
        let mut diags = Vec::new();
        collect(&tokens, &mut tables, &mut diags);
        assert!(diags.is_empty(), "{diags:?}");
        let mut parser = Parser::new(&tokens, &tables);
        parser.parse_program();
        assert!(parser.diags.is_empty(), "{:?}", parser.diags);
        let headers = PRELUDE.lines().filter(|l| l.starts_with("to ")).count();
        assert_eq!(tables.phrases.len(), headers);
    }
}
