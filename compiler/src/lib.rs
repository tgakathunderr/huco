//! HUCO (Human-Code): lexer, parser and Phase 1 interpreter.
//!
//! The language is specified in `../spec/`. This crate implements Phase 1:
//! turning source text into a syntax tree, with plain-English diagnostics, and
//! running that tree with a simple interpreter.

pub mod ast;
pub mod ast_print;
pub mod check;
pub mod diag;
pub mod format;
pub mod gpu;
pub mod interp;
pub mod keywords;
pub mod lexer;
pub mod lsp;
pub mod modules;
pub mod native;
pub mod package;
pub mod parser;
pub mod token;
