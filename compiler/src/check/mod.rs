//! The type checker (spec/04-types.md): finds type mistakes before a program runs.
//!
//! Each phrase body, the main program and each test are checked on their own
//! (spec §4.4: inference is local). A phrase without `giving` has its return type
//! inferred from its body, the first time a call needs it.

mod access;
mod body;
mod call;
mod expr;
mod stmt;
pub mod types;

use std::collections::HashMap;

use crate::ast::{ChoiceOption, Ident, Item, PhraseDef, PhraseKind, Program, Type};
use crate::diag::Diagnostic;
use crate::parser::Tables;
use crate::token::Span;
use body::{Body, Return};
use types::{Kind, Subst, Ty};

const BUILT_IN_TYPES: [&str; 5] = ["Integer", "Decimal", "Boolean", "Text", "Nothing"];

pub(crate) struct RecordInfo<'p> {
    params: &'p [String],
    /// Each field: its name, its type and whether it has a default.
    fields: Vec<(&'p str, &'p Type, bool)>,
}

pub(crate) struct ChoiceInfo<'p> {
    params: &'p [String],
    options: Vec<&'p str>,
}

pub(crate) struct OptionInfo<'p> {
    choice: &'p str,
    fields: Option<&'p [(Ident, Type)]>,
}

/// What the checker learned, for code generation. Keys are expression spans
/// (`start`, `end`); a phrase call statement uses the statement's span.
#[derive(Debug, Default)]
pub struct TypeInfo {
    /// The settled type of every expression.
    pub exprs: HashMap<(usize, usize), Ty>,
    /// The phrase each call resolved to (spec §3.6 overloads).
    pub calls: HashMap<(usize, usize), usize>,
    /// The return type of each user phrase, written or inferred.
    pub returns: HashMap<usize, Ty>,
    /// The type of each variable, by the span of the name that makes it.
    pub vars: HashMap<(usize, usize), Ty>,
    /// For each GPU loop (by statement span): the variables from outside it that
    /// it mentions, with their types.
    pub gpu_outer: HashMap<(usize, usize), Vec<(String, Ty)>>,
}

impl TypeInfo {
    pub fn var(&self, span: Span) -> Option<&Ty> {
        self.vars.get(&(span.start, span.end))
    }

    pub fn expr(&self, span: Span) -> Option<&Ty> {
        self.exprs.get(&(span.start, span.end))
    }

    pub fn call(&self, span: Span) -> Option<usize> {
        self.calls.get(&(span.start, span.end)).copied()
    }
}

enum ReturnState {
    InProgress,
    Done(Ty),
}

pub(crate) struct Checker<'p> {
    tables: &'p Tables,
    src: &'p str,
    records: HashMap<&'p str, RecordInfo<'p>>,
    choices: HashMap<&'p str, ChoiceInfo<'p>>,
    options: HashMap<&'p str, OptionInfo<'p>>,
    defs: HashMap<usize, &'p PhraseDef>,
    returns: HashMap<usize, ReturnState>,
    diags: Vec<Diagnostic>,
    info: TypeInfo,
}

/// Parses a program and, if it parsed cleanly, type-checks it. All problems found
/// are in `diagnostics`, in source order.
pub fn parse_and_check(src: &str) -> crate::parser::ParseOutput {
    let mut output = crate::parser::parse_source(src);
    if !output.diagnostics.iter().any(|d| !d.is_warning()) {
        let (found, info) = check_program_typed(&output.program, &output.tables, src);
        output.diagnostics.extend(found);
        output.diagnostics.extend(crate::modules::problems(&output.program, &output.tables, &info, src));
        output.diagnostics.sort_by_key(|d| d.span.start);
    }
    crate::advice::add(&mut output.diagnostics, src);
    output
}

/// Checks a parsed program. Returns the problems found, in source order.
pub fn check_program(program: &Program, tables: &Tables, src: &str) -> Vec<Diagnostic> {
    check_program_typed(program, tables, src).0
}

/// Checks a parsed program. Returns the problems found and the types learned.
pub fn check_program_typed(program: &Program, tables: &Tables, src: &str) -> (Vec<Diagnostic>, TypeInfo) {
    let mut ck = Checker::new(program, tables, src);
    ck.check_type_definitions(program);
    let mut ids: Vec<usize> = ck.defs.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        if !ck.returns.contains_key(&id) {
            ck.check_phrase(id);
        }
    }
    let main: Vec<_> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Stmt(s) => Some(s.as_ref()),
            _ => None,
        })
        .collect();
    Body::new(&mut ck, Return::Program).check_main(&main);
    for item in &program.items {
        if let Item::Test(test) = item {
            Body::new(&mut ck, Return::Program).check_block_top(&test.body);
        }
    }
    let mut info = ck.info;
    for (id, state) in ck.returns {
        if let ReturnState::Done(t) = state {
            info.returns.insert(id, t);
        }
    }
    let mut diags = ck.diags;
    // What can't run on the graphics card, once the types are right (E0218).
    if !diags.iter().any(|d| !d.is_warning()) && crate::gpu::has_gpu_loops(program) {
        diags.extend(crate::gpu::kernels(program, tables, &info).1);
    }
    diags.sort_by_key(|d| d.span.start);
    diags.dedup();
    (diags, info)
}

impl<'p> Checker<'p> {
    fn new(program: &'p Program, tables: &'p Tables, src: &'p str) -> Self {
        let mut ck = Checker {
            tables,
            src,
            records: HashMap::new(),
            choices: HashMap::new(),
            options: HashMap::new(),
            defs: HashMap::new(),
            returns: HashMap::new(),
            diags: Vec::new(),
            info: TypeInfo::default(),
        };
        for item in &program.items {
            ck.register(item);
        }
        ck
    }

    fn register(&mut self, item: &'p Item) {
        match item {
            Item::Record(r) => {
                let fields = r.fields.iter().map(|f| (f.name.name.as_str(), &f.ty, f.default.is_some())).collect();
                self.records.insert(&r.name.name, RecordInfo { params: &r.params, fields });
            }
            Item::Choice(c) => {
                let mut names = Vec::new();
                for option in &c.options {
                    let (name, fields) = match option {
                        ChoiceOption::Plain(n) => (n.name.as_str(), None),
                        ChoiceOption::Data { name, fields } => (name.name.as_str(), Some(fields.as_slice())),
                    };
                    names.push(name);
                    self.options.insert(name, OptionInfo { choice: &c.name.name, fields });
                }
                self.choices.insert(&c.name.name, ChoiceInfo { params: &c.params, options: names });
            }
            Item::Phrase(def) => {
                let found = (self.tables.prelude_count..self.tables.phrases.len()).find(|&i| self.tables.phrases[i] == def.sig);
                if let Some(id) = found {
                    self.defs.insert(id, def);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn line_of(&self, span: Span) -> usize {
        self.src[..span.start.min(self.src.len())].matches('\n').count() + 1
    }

    pub(crate) fn source(&self, span: Span) -> &'p str {
        self.src.get(span.start..span.end).unwrap_or("")
    }

    /// Turns a written type into a checking type.
    ///
    /// `map` holds type parameters. With `fresh`, a parameter not yet in `map` gets a
    /// new inference variable (a call); without it, it becomes a fixed `Param` (a
    /// definition), and unknown type names are collected in `unknown`.
    pub(crate) fn lower(
        &self,
        t: &Type,
        subst: &mut Subst,
        map: &mut HashMap<String, Ty>,
        fresh: bool,
        unknown: &mut Vec<String>,
    ) -> Ty {
        let mut go = |t: &Type, subst: &mut Subst, map: &mut HashMap<String, Ty>| {
            Box::new(self.lower(t, subst, map, fresh, unknown))
        };
        match t {
            Type::List(e) => Ty::List(go(e, subst, map)),
            Type::Set(e) => Ty::Set(go(e, subst, map)),
            Type::Map(k, v) => {
                let k = go(k, subst, map);
                Ty::Map(k, go(v, subst, map))
            }
            Type::OrNothing(e) => Ty::Opt(go(e, subst, map)),
            Type::Any(name) => {
                let param = if fresh { subst.fresh(Kind::Any) } else { Ty::Param(name.clone()) };
                map.entry(name.clone()).or_insert(param).clone()
            }
            Type::Named { name, args } => self.lower_named(name, args, subst, map, fresh, unknown),
        }
    }

    fn lower_named(
        &self,
        name: &str,
        args: &[Type],
        subst: &mut Subst,
        map: &mut HashMap<String, Ty>,
        fresh: bool,
        unknown: &mut Vec<String>,
    ) -> Ty {
        match name {
            "Integer" => return Ty::Int,
            "Decimal" => return Ty::Dec,
            "Single" => return Ty::Single,
            "Boolean" => return Ty::Bool,
            "Text" => return Ty::Text,
            "Nothing" => return Ty::Nothing,
            _ => {}
        }
        if let Some(t) = map.get(name) {
            return t.clone();
        }
        let user = self.options.get(name).map(|o| o.choice).unwrap_or(name);
        let params = match (self.records.get(user), self.choices.get(user)) {
            (Some(r), _) => Some(r.params.len()),
            (_, Some(c)) => Some(c.params.len()),
            _ => None,
        };
        let Some(count) = params else {
            if fresh {
                let t = subst.fresh(Kind::Any);
                map.insert(name.to_string(), t.clone());
                return t;
            }
            unknown.push(name.to_string());
            return Ty::Error;
        };
        let args = if args.len() == count {
            args.iter().map(|a| self.lower(a, subst, map, fresh, unknown)).collect()
        } else {
            (0..count).map(|_| subst.fresh(Kind::Any)).collect()
        };
        Ty::Named(user.to_string(), args)
    }

    /// The type a user type's parameters stand for in one use: `A` → `Text`.
    pub(crate) fn param_map(params: &[String], args: &[Ty]) -> HashMap<String, Ty> {
        params.iter().cloned().zip(args.iter().cloned()).collect()
    }

    /// Reports unknown type names in record and choice definitions.
    fn check_type_definitions(&mut self, program: &'p Program) {
        for item in &program.items {
            let (params, types, span): (&[String], Vec<&Type>, Span) = match item {
                Item::Record(r) => (&r.params, r.fields.iter().map(|f| &f.ty).collect(), r.name.span),
                Item::Choice(c) => {
                    let types = c
                        .options
                        .iter()
                        .flat_map(|o| match o {
                            ChoiceOption::Data { fields, .. } => fields.iter().map(|(_, t)| t).collect(),
                            ChoiceOption::Plain(_) => Vec::new(),
                        })
                        .collect();
                    (&c.params, types, c.name.span)
                }
                _ => continue,
            };
            let mut map: HashMap<String, Ty> = params.iter().map(|p| (p.clone(), Ty::Param(p.clone()))).collect();
            let mut unknown = Vec::new();
            for t in types {
                self.lower(t, &mut Subst::default(), &mut map, false, &mut unknown);
            }
            self.report_unknown_types(unknown, span);
        }
        let records: Vec<_> = program.items.iter().filter_map(|i| if let Item::Record(r) = i { Some(r) } else { None }).collect();
        for r in records {
            let mut body = Body::new(self, Return::Program);
            body.check_field_defaults(r);
        }
    }

    pub(crate) fn report_unknown_types(&mut self, unknown: Vec<String>, span: Span) {
        for name in unknown {
            let mut d = Diagnostic::new("E0201", format!("I don't know a type called `{name}`."), span);
            let close = self.type_names().into_iter().find(|t| crate::keywords::edit_distance(t, &name) <= 2);
            if let Some(t) = close {
                d = d.with_help(format!("Did you mean `{t}`?"));
            }
            self.diags.push(d);
        }
    }

    fn type_names(&self) -> Vec<&'p str> {
        let mut names: Vec<&str> = BUILT_IN_TYPES.to_vec();
        names.extend(self.records.keys().copied());
        names.extend(self.choices.keys().copied());
        names
    }

    /// The inferred return type of a phrase without `giving`. Checks its body if needed.
    pub(crate) fn inferred_return(&mut self, id: usize, at: Span) -> Ty {
        match self.returns.get(&id) {
            Some(ReturnState::Done(t)) => return t.clone(),
            Some(ReturnState::InProgress) => {
                let name = self.tables.phrases[id].display();
                self.diags.push(
                    Diagnostic::new("E0217", format!("`{name}` calls itself, so it needs a `giving` type."), at)
                        .with_help("Add `, giving …` to the end of the phrase's first line."),
                );
                return Ty::Error;
            }
            None => {}
        }
        self.check_phrase(id)
    }

    /// Checks one phrase body. Returns its return type.
    fn check_phrase(&mut self, id: usize) -> Ty {
        let Some(&def) = self.defs.get(&id) else { return Ty::Error };
        self.returns.insert(id, ReturnState::InProgress);
        let ret = Body::new(self, Return::Program).check_phrase(def);
        self.returns.insert(id, ReturnState::Done(ret.clone()));
        ret
    }

    pub(crate) fn kind_of(&self, id: usize) -> PhraseKind {
        self.tables.phrases[id].kind
    }
}


