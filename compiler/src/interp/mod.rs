//! A tree-walking interpreter for HUCO (Phase 1).
//!
//! It runs the syntax tree directly. Types are checked as the program runs, because the
//! static type checker (Phase 2) doesn't exist yet. Programs that the type checker will
//! accept behave as the spec says; some programs it will reject still run here.

pub(crate) mod builtins;
mod clock;
pub(crate) mod json;
#[cfg_attr(target_arch = "wasm32", path = "web_browser.rs")]
pub(crate) mod web;
mod call;
mod env;
pub(crate) mod eval;
pub(crate) mod exec;
pub mod ops;
pub(crate) mod place;
pub mod value;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::io::{BufRead, Write};

use crate::ast::{ChoiceOption, Ident, Item, PhraseDef, Program, RecordDef, Type};
use crate::parser::Tables;
use crate::token::Span;
use env::Env;
use value::Value;

/// How deep phrase calls may nest before the program is stopped.
pub(crate) const MAX_CALL_DEPTH: usize = 10_000;

/// Why evaluation stopped early.
#[derive(Debug)]
pub enum Interrupt {
    /// A failure (spec/06-errors.md §6.1). `try` and `or else` catch these.
    Fail(Failure),
    /// `end program with code N`. Nothing catches this.
    Exit(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    pub span: Span,
}

pub(crate) type R<T> = Result<T, Interrupt>;

pub(crate) fn failure(message: impl Into<String>, span: Span) -> Interrupt {
    Interrupt::Fail(Failure { message: message.into(), span })
}

/// Attaches a location to an operator's error message.
pub(crate) fn at<T>(result: Result<T, String>, span: Span) -> R<T> {
    result.map_err(|m| failure(m, span))
}

/// What a statement tells the block around it.
#[derive(Debug)]
pub(crate) enum Flow {
    Next,
    Stop,
    Skip,
    Return(Option<Value>),
}

/// How a program run ended.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Finished,
    Exit(i32),
    Failed(Failure),
}

#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    /// What `command-line arguments` gives.
    pub args: Vec<String>,
    /// Seed for `random number from … to …`; taken from the clock when absent.
    pub seed: Option<u64>,
}

/// A plain option like `red`, or one with fields like `Circle with radius (Decimal)`.
pub(crate) struct OptionInfo<'p> {
    pub choice: &'p str,
    pub fields: Option<&'p [(Ident, Type)]>,
}

pub struct Interpreter<'p> {
    pub(crate) tables: &'p Tables,
    pub(crate) src: &'p str,
    pub(crate) phrases: HashMap<usize, &'p PhraseDef>,
    pub(crate) records: HashMap<&'p str, &'p RecordDef>,
    pub(crate) options: HashMap<&'p str, OptionInfo<'p>>,
    /// One shared shape per record type and choice option, made on first use.
    pub(crate) shapes: HashMap<String, Rc<value::RecordShape>>,
    pub(crate) env: Env,
    pub(crate) out: &'p mut dyn Write,
    pub(crate) input: &'p mut dyn BufRead,
    pub(crate) rng: u64,
    pub(crate) args: Vec<String>,
    pub(crate) depth: usize,
    /// The kernel of each GPU loop (see `crate::gpu`).
    pub(crate) gpu: crate::gpu::Kernels,
    /// The number literals the checker made Singles (by span).
    pub(crate) literals: Literals,
}

/// What running needs from the type checker: the kernels of GPU loops, and the
/// number literals whose type isn't the one they are written as (`1` used as a
/// Decimal, `0.5` or `1` used as a Single), so values match the checked types.
fn checked_extras(program: &Program, tables: &Tables, src: &str) -> (crate::gpu::Kernels, Literals) {
    use crate::check::types::Ty;
    let (_, info) = crate::check::check_program_typed(program, tables, src);
    let mut literals = Literals::default();
    for (&span, ty) in &info.exprs {
        match ty {
            Ty::Single => {
                literals.singles.insert(span);
            }
            Ty::Dec => {
                literals.decimals.insert(span);
            }
            _ => {}
        }
    }
    let kernels = if crate::gpu::has_gpu_loops(program) { crate::gpu::kernels(program, tables, &info).0 } else { crate::gpu::Kernels::new() };
    (kernels, literals)
}

/// The spans of expressions typed Single, and of those typed Decimal.
#[derive(Default)]
pub(crate) struct Literals {
    pub singles: HashSet<(usize, usize)>,
    pub decimals: HashSet<(usize, usize)>,
}

impl<'p> Interpreter<'p> {
    pub fn new(
        program: &'p Program,
        tables: &'p Tables,
        src: &'p str,
        out: &'p mut dyn Write,
        input: &'p mut dyn BufRead,
        options: RunOptions,
    ) -> Self {
        let (gpu, literals) = checked_extras(program, tables, src);
        let mut interp = Self {
            tables,
            src,
            phrases: HashMap::new(),
            records: HashMap::new(),
            options: HashMap::new(),
            shapes: HashMap::new(),
            env: Env::default(),
            out,
            input,
            rng: builtins::seed(options.seed),
            args: options.args,
            depth: 0,
            gpu,
            literals,
        };
        interp.register(program);
        interp
    }

    /// Links each phrase definition to its id in the phrase table, and records the
    /// shape of every record and choice.
    fn register(&mut self, program: &'p Program) {
        let tables = self.tables;
        for item in &program.items {
            match item {
                Item::Phrase(def) => {
                    let id = (tables.prelude_count..tables.phrases.len()).find(|&i| tables.phrases[i] == def.sig);
                    if let Some(id) = id {
                        self.phrases.insert(id, def);
                    }
                }
                Item::Record(def) => {
                    self.records.insert(&def.name.name, def);
                }
                Item::Choice(def) => {
                    for option in &def.options {
                        let (name, fields) = match option {
                            ChoiceOption::Plain(n) => (n, None),
                            ChoiceOption::Data { name, fields } => (name, Some(fields.as_slice())),
                        };
                        self.options.insert(&name.name, OptionInfo { choice: &def.name.name, fields });
                    }
                }
                Item::Stmt(_) | Item::Test(_) | Item::Use(_) => {}
            }
        }
    }

    /// Runs the program's top-level statements, in order.
    pub fn run(&mut self, program: &'p Program) -> Outcome {
        let mut outcome = Outcome::Finished;
        for item in &program.items {
            let Item::Stmt(stmt) = item else { continue };
            match self.exec_stmt(stmt) {
                Ok(Flow::Next) => {}
                Ok(Flow::Return(_)) => break,
                Ok(Flow::Stop | Flow::Skip) => {
                    outcome = Outcome::Failed(Failure {
                        message: "`stop` and `skip` only work inside a loop.".into(),
                        span: stmt.span,
                    });
                    break;
                }
                Err(Interrupt::Fail(f)) => {
                    outcome = Outcome::Failed(f);
                    break;
                }
                Err(Interrupt::Exit(code)) => {
                    outcome = Outcome::Exit(code);
                    break;
                }
            }
        }
        let _ = self.out.flush();
        outcome
    }

    /// Runs every `test` block, each with fresh variables. Returns each test's name and
    /// its failure, if any.
    pub fn run_tests(&mut self, program: &'p Program) -> Vec<(String, Option<Failure>)> {
        let mut results = Vec::new();
        for item in &program.items {
            let Item::Test(test) = item else { continue };
            self.env = Env::default();
            let failure = match self.exec_stmts(&test.body) {
                Ok(_) => None,
                Err(Interrupt::Fail(f)) => Some(f),
                Err(Interrupt::Exit(code)) => Some(Failure {
                    message: format!("The test ended the program with code {code}."),
                    span: Span::default(),
                }),
            };
            results.push((test.name.clone(), failure));
        }
        let _ = self.out.flush();
        results
    }

    /// The source text of a piece of the program, for messages.
    pub(crate) fn source_of(&self, span: Span) -> &str {
        self.src.get(span.start..span.end).unwrap_or("").trim()
    }
}

/// Formats an uncaught failure (spec/06-errors.md §6.1).
pub fn render_failure(f: &Failure, file: &str, src: &str) -> String {
    let (file, src, span) = crate::diag::in_file(src, file, f.span);
    let start = span.start.min(src.len());
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[start..].find('\n').map_or(src.len(), |i| start + i);
    let line = src[..start].matches('\n').count() + 1;
    let text = src[line_start..line_end].trim();
    format!("The program stopped at line {line} of {file}:\n    {text}\n{}", f.message)
}
