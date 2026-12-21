//! Lowering checked HUCO to MIR: the program, its phrases, blocks, variables and
//! how values move between machine form and boxed (`Val`) form.
//!
//! Statements are in lower_stmt.rs and lower_flow.rs, expressions in
//! lower_expr.rs, and calls and printing in lower_call.rs.

use std::collections::HashMap;

use super::mir::{Block, BlockId, FuncId, Function, Inst, Local, MTy, Module, Operand, Rt, Rvalue, Shape, Site, Terminator, UnOp};
use super::lower_alias::RecordAlias;
use super::lower_view::View;
use crate::ast::{Block as AstBlock, ChoiceOption, Ident, Item, PatPart, PhraseDef, PhraseKind, Program, RecordDef, Stmt, StmtKind, Type};
use crate::check::types::Ty;
use crate::check::TypeInfo;
use crate::parser::Tables;
use crate::token::Span;

/// Something the native backend can't compile.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    pub what: String,
    pub span: Span,
}

pub(crate) type L<T> = Result<T, Unsupported>;

pub(crate) fn unsupported<T>(what: impl Into<String>, span: Span) -> L<T> {
    Err(Unsupported { what: what.into(), span })
}

/// How a value of a checked type is stored: numbers and Booleans as machine
/// values, everything else boxed.
pub(crate) fn mty(t: &Ty) -> MTy {
    match t {
        Ty::Int => MTy::Int,
        Ty::Dec => MTy::Dec,
        Ty::Single => MTy::Single,
        Ty::Bool => MTy::Bool,
        _ => MTy::Val,
    }
}

/// How a value of a written type is stored.
pub(crate) fn type_mty(t: &Type) -> MTy {
    match t {
        Type::Named { name, args } if args.is_empty() => match name.as_str() {
            "Integer" => MTy::Int,
            "Decimal" => MTy::Dec,
            "Single" => MTy::Single,
            "Boolean" => MTy::Bool,
            _ => MTy::Val,
        },
        _ => MTy::Val,
    }
}

/// A choice option: its choice type and, for an option with data, its fields.
pub(crate) struct OptionDef<'p> {
    pub choice: String,
    pub fields: Option<&'p [(Ident, Type)]>,
}

/// Shared state while lowering a whole program.
pub(crate) struct Lowerer<'p> {
    pub tables: &'p Tables,
    pub info: &'p TypeInfo,
    pub src: &'p str,
    defs: HashMap<usize, &'p PhraseDef>,
    pub records: HashMap<String, &'p RecordDef>,
    pub options: HashMap<String, OptionDef<'p>>,
    funcs: HashMap<usize, FuncId>,
    queue: Vec<usize>,
    pub module: Module,
    texts: HashMap<String, u32>,
    shapes: HashMap<String, u32>,
    /// The kernel of each GPU loop.
    pub gpu: crate::gpu::Kernels,
}

/// Lowers a checked program to MIR. Function 0 is the main program.
pub fn lower_program(program: &Program, tables: &Tables, info: &TypeInfo, src: &str) -> L<Module> {
    let mut lw = Lowerer {
        tables,
        info,
        src,
        defs: HashMap::new(),
        records: HashMap::new(),
        options: HashMap::new(),
        funcs: HashMap::new(),
        queue: Vec::new(),
        module: Module::default(),
        texts: HashMap::new(),
        shapes: HashMap::new(),
        gpu: crate::gpu::kernels(program, tables, info).0,
    };
    lw.register(program);
    let main: Vec<&Stmt> = program.items.iter().filter_map(|i| if let Item::Stmt(s) = i { Some(s.as_ref()) } else { None }).collect();
    lw.module.functions.push(placeholder("main"));
    let mut f = FnLower::new(&mut lw, "main", None, None);
    for stmt in main {
        f.stmt(stmt)?;
    }
    f.terminate(Terminator::Return(None));
    lw.module.functions[0] = f.func;
    while let Some(id) = lw.queue.pop() {
        let def = lw.defs[&id];
        let fid = lw.funcs[&id];
        let mut func = lower_phrase(&mut lw, id, def)?;
        super::borrow::borrow_fields(&mut func);
        lw.module.functions[fid.0 as usize] = func;
    }
    Ok(lw.module)
}

fn placeholder(name: &str) -> Function {
    Function { name: name.into(), params: Vec::new(), changing: Vec::new(), locals: Vec::new(), ret: None, blocks: Vec::new(), borrows: Vec::new() }
}

fn lower_phrase(lw: &mut Lowerer, id: usize, def: &PhraseDef) -> L<Function> {
    let sig = &def.sig;
    let ret = match sig.kind {
        PhraseKind::Statement => None,
        PhraseKind::Predicate => Some(MTy::Bool),
        PhraseKind::Value => Some(lw.info.returns.get(&id).map_or(MTy::Val, mty)),
    };
    let mut f = FnLower::new(lw, &sig.display(), Some(sig.kind), ret);
    for part in &sig.parts {
        let PatPart::Slot { name, ty, changing } = part else { continue };
        let t = f.lw.info.var(name.span).map_or_else(|| type_mty(ty), mty);
        let local = f.new_local(t);
        if let Some(ty) = f.lw.info.var(name.span) {
            f.var_types.insert(local, ty.clone());
        }
        f.func.params.push(local);
        f.func.changing.push(*changing);
        f.define(&name.name, local, t);
    }
    f.block(&def.body)?;
    match sig.kind {
        PhraseKind::Statement => f.terminate(Terminator::Return(None)),
        _ => {
            let message = format!("The phrase `{}` finished without giving back a value.", sig.display());
            let id = f.lw.text(&message);
            f.rt_do(Rt::FailNoValue(id), Vec::new(), sig.span);
            f.terminate(Terminator::Unwind);
        }
    }
    Ok(f.func)
}

impl<'p> Lowerer<'p> {
    fn register(&mut self, program: &'p Program) {
        let tables = self.tables;
        for item in &program.items {
            match item {
                Item::Phrase(def) => {
                    if let Some(id) = (tables.prelude_count..tables.phrases.len()).find(|&i| tables.phrases[i] == def.sig) {
                        self.defs.insert(id, def);
                    }
                }
                Item::Record(def) => {
                    self.records.insert(def.name.name.clone(), def);
                }
                Item::Choice(def) => {
                    for option in &def.options {
                        let (name, fields) = match option {
                            ChoiceOption::Plain(n) => (n, None),
                            ChoiceOption::Data { name, fields } => (name, Some(fields.as_slice())),
                        };
                        self.options.insert(name.name.clone(), OptionDef { choice: def.name.name.clone(), fields });
                    }
                }
                Item::Stmt(_) | Item::Test(_) | Item::Use(_) => {}
            }
        }
    }

    pub fn site(&mut self, span: Span) -> Site {
        self.module.sites.push((span.start, span.end));
        Site(self.module.sites.len() as u32 - 1)
    }

    pub fn text(&mut self, s: &str) -> u32 {
        if let Some(&id) = self.texts.get(s) {
            return id;
        }
        self.module.texts.push(s.to_string());
        let id = self.module.texts.len() as u32 - 1;
        self.texts.insert(s.to_string(), id);
        id
    }

    pub fn type_id(&mut self, t: &Type) -> u32 {
        self.module.types.push(t.clone());
        self.module.types.len() as u32 - 1
    }

    /// The shape of a record type or choice option, registered once.
    pub fn shape(&mut self, name: &str) -> Option<u32> {
        if let Some(&id) = self.shapes.get(name) {
            return Some(id);
        }
        let shape = if let Some(record) = self.records.get(name) {
            Shape { name: name.into(), choice: None, fields: record.fields.iter().map(|f| f.name.name.clone()).collect() }
        } else {
            let option = self.options.get(name)?;
            let fields = option.fields.unwrap_or(&[]).iter().map(|(f, _)| f.name.clone()).collect();
            Shape { name: name.into(), choice: Some(option.choice.clone()), fields }
        };
        self.module.shapes.push(shape);
        let id = self.module.shapes.len() as u32 - 1;
        self.shapes.insert(name.to_string(), id);
        Some(id)
    }

    /// The function for a user phrase, queued for lowering the first time.
    pub fn func_for(&mut self, id: usize, span: Span) -> L<FuncId> {
        if let Some(&f) = self.funcs.get(&id) {
            return Ok(f);
        }
        if !self.defs.contains_key(&id) {
            return unsupported("a phrase with no definition", span);
        }
        let fid = FuncId(self.module.functions.len() as u32);
        self.module.functions.push(placeholder(&self.tables.phrases[id].display()));
        self.funcs.insert(id, fid);
        self.queue.push(id);
        Ok(fid)
    }
}

/// Where `stop` and `skip` go inside a loop, and how many `try`s were open at its start.
#[derive(Clone, Copy)]
pub(crate) struct LoopTargets {
    pub exit: BlockId,
    pub next: BlockId,
    pub tries: usize,
}

/// Lowers one function body.
pub(crate) struct FnLower<'a, 'p> {
    pub lw: &'a mut Lowerer<'p>,
    pub func: Function,
    cur: BlockId,
    scopes: Vec<HashMap<String, (Local, MTy)>>,
    /// Names made by `let` that read a path in place (see `alias`), per scope.
    aliases: Vec<HashMap<String, RecordAlias>>,
    pub loops: Vec<LoopTargets>,
    pub kind: Option<PhraseKind>,
    /// The handler blocks of the `try`s open here, innermost last.
    pub handlers: Vec<BlockId>,
    /// How many `try`s are open in this function (for leaving them early).
    pub tries: usize,
    /// Temporaries made by the statement being lowered, released at its end.
    temps: Vec<Local>,
    /// The checked type of each variable, where the checker settled it.
    pub var_types: HashMap<Local, Ty>,
    /// Views of lists of records open for the loop being lowered, by variable.
    pub(crate) views: HashMap<String, View>,
}

impl<'a, 'p> FnLower<'a, 'p> {
    fn new(lw: &'a mut Lowerer<'p>, name: &str, kind: Option<PhraseKind>, ret: Option<MTy>) -> Self {
        let func = Function { name: name.into(), params: Vec::new(), changing: Vec::new(), locals: Vec::new(), ret, blocks: Vec::new(), borrows: Vec::new() };
        let mut f = FnLower {
            lw,
            func,
            cur: BlockId(0),
            scopes: vec![HashMap::new()],
            aliases: vec![HashMap::new()],
            loops: Vec::new(),
            kind,
            handlers: Vec::new(),
            tries: 0,
            temps: Vec::new(),
            var_types: HashMap::new(),
            views: HashMap::new(),
        };
        f.cur = f.new_block();
        f
    }

    // ----- blocks -----

    /// A new block; failures in it go to the innermost open `try`.
    pub fn new_block(&mut self) -> BlockId {
        let on_fail = self.handlers.last().copied();
        self.func.blocks.push(Block { insts: Vec::new(), term: Terminator::Unreachable, on_fail });
        BlockId(self.func.blocks.len() as u32 - 1)
    }

    pub fn switch_to(&mut self, b: BlockId) {
        self.cur = b;
    }

    /// Ends the current block. Code after this lands in a fresh, unreachable block.
    pub fn terminate(&mut self, term: Terminator) {
        self.func.blocks[self.cur.0 as usize].term = term;
        self.cur = self.new_block();
    }

    /// Ends the current block with a jump to a new one, and carries on there.
    pub fn continue_in_new_block(&mut self) {
        let next = self.new_block();
        self.terminate(Terminator::Jump(next));
        self.switch_to(next);
    }

    pub fn emit(&mut self, inst: Inst) {
        self.func.blocks[self.cur.0 as usize].insts.push(inst);
    }

    // ----- locals -----

    pub fn new_local(&mut self, t: MTy) -> Local {
        self.func.locals.push(t);
        Local(self.func.locals.len() as u32 - 1)
    }

    /// A temporary, released at the end of the statement that makes it.
    pub fn temp(&mut self, t: MTy) -> Local {
        let l = self.new_local(t);
        self.temps.push(l);
        l
    }

    /// Computes a value into a new temporary.
    pub fn assign_temp(&mut self, t: MTy, rv: Rvalue) -> Operand {
        let l = self.temp(t);
        self.emit(Inst::Assign(l, rv));
        Operand::Local(l)
    }

    pub fn rt_value(&mut self, rt: Rt, args: Vec<Operand>, t: MTy, span: Span) -> Operand {
        let site = self.lw.site(span);
        self.assign_temp(t, Rvalue::Runtime(rt, args, site))
    }

    pub fn rt_do(&mut self, rt: Rt, args: Vec<Operand>, span: Span) {
        let site = self.lw.site(span);
        self.emit(Inst::Do(Rvalue::Runtime(rt, args, site)));
    }

    pub fn rt_array_value(&mut self, rt: Rt, args: Vec<Operand>, items: Vec<Operand>, t: MTy, span: Span) -> Operand {
        let site = self.lw.site(span);
        self.assign_temp(t, Rvalue::RuntimeArray(rt, args, items, site))
    }

    pub fn rt_array_do(&mut self, rt: Rt, args: Vec<Operand>, items: Vec<Operand>, span: Span) {
        let site = self.lw.site(span);
        self.emit(Inst::Do(Rvalue::RuntimeArray(rt, args, items, site)));
    }

    /// A Single constant. There is no Single operand: the exact Decimal is rounded,
    /// which both backends fold away.
    pub fn single_const(&mut self, x: f32) -> Operand {
        self.assign_temp(MTy::Single, Rvalue::Unary(UnOp::DecToSingle, Operand::Dec(f64::from(x))))
    }

    /// A number constant of a machine number type.
    pub fn number_const(&mut self, t: MTy, x: i32) -> Operand {
        match t {
            MTy::Int => Operand::Int(x.into()),
            MTy::Single => self.single_const(x as f32),
            _ => Operand::Dec(x.into()),
        }
    }

    /// A value in another form: widened, boxed or unboxed.
    pub fn coerce(&mut self, v: Operand, from: MTy, to: MTy) -> Operand {
        let span = Span::default();
        match (from, to) {
            _ if from == to => v,
            (MTy::Int, MTy::Dec) => match v {
                Operand::Int(i) => Operand::Dec(i as f64),
                _ => self.assign_temp(MTy::Dec, Rvalue::Unary(UnOp::IntToDec, v)),
            },
            (MTy::Int, MTy::Single) => match v {
                Operand::Int(i) => self.single_const(i as f32),
                _ => self.assign_temp(MTy::Single, Rvalue::Unary(UnOp::IntToSingle, v)),
            },
            (MTy::Dec, MTy::Single) => match v {
                Operand::Dec(d) => self.single_const(d as f32),
                _ => self.assign_temp(MTy::Single, Rvalue::Unary(UnOp::DecToSingle, v)),
            },
            (MTy::Single, MTy::Dec) => self.assign_temp(MTy::Dec, Rvalue::Unary(UnOp::SingleToDec, v)),
            (MTy::Single, MTy::Val) => self.rt_value(Rt::BoxSingle, vec![v], MTy::Val, span),
            (MTy::Val, MTy::Single) => self.rt_value(Rt::UnboxSingle, vec![v], MTy::Single, span),
            (MTy::Int, MTy::Val) => self.rt_value(Rt::BoxInt, vec![v], MTy::Val, span),
            (MTy::Dec, MTy::Val) => self.rt_value(Rt::BoxDec, vec![v], MTy::Val, span),
            (MTy::Bool, MTy::Val) => self.rt_value(Rt::BoxBool, vec![v], MTy::Val, span),
            (MTy::Val, MTy::Int) => self.rt_value(Rt::UnboxInt, vec![v], MTy::Int, span),
            (MTy::Val, MTy::Dec) => self.rt_value(Rt::UnboxDec, vec![v], MTy::Dec, span),
            (MTy::Val, MTy::Bool) => self.rt_value(Rt::UnboxBool, vec![v], MTy::Bool, span),
            (from, to) => {
                let boxed = self.coerce(v, from, MTy::Val);
                self.coerce(boxed, MTy::Val, to)
            }
        }
    }

    pub fn boxed(&mut self, v: Operand, t: MTy) -> Operand {
        self.coerce(v, t, MTy::Val)
    }

    // ----- variables and scopes -----

    pub fn define(&mut self, name: &str, local: Local, t: MTy) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), (local, t));
        }
    }

    pub fn lookup(&self, name: &str) -> Option<(Local, MTy)> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    pub fn define_alias(&mut self, name: &str, alias: RecordAlias) {
        if let Some(scope) = self.aliases.last_mut() {
            scope.insert(name.to_string(), alias);
        }
    }

    /// The record a `let` name points to, if it is one (see `alias`).
    pub fn alias(&self, name: &str) -> Option<&RecordAlias> {
        self.aliases.iter().rev().find_map(|s| s.get(name))
    }

    /// Every `let` name that points into a record, innermost first.
    pub fn aliases_in_scope(&self) -> impl Iterator<Item = &RecordAlias> {
        self.aliases.iter().rev().flat_map(HashMap::values)
    }

    /// A variable in the innermost scope only.
    pub fn lookup_here(&self, name: &str) -> Option<(Local, MTy)> {
        self.scopes.last().and_then(|s| s.get(name).copied())
    }

    /// A new variable made by a name, stored as the checker settled its type.
    pub fn new_var(&mut self, id: &Ident, fallback: MTy) -> (Local, MTy) {
        let checked = self.lw.info.var(id.span);
        let t = checked.map_or(fallback, mty);
        let local = self.new_local(t);
        if let Some(ty) = checked {
            self.var_types.insert(local, ty.clone());
        }
        self.define(&id.name, local, t);
        (local, t)
    }

    /// Sets a variable to a value, converting it to how the variable is stored.
    pub fn store(&mut self, local: Local, t: MTy, v: Operand, vt: MTy) {
        let v = self.coerce(v, vt, t);
        self.emit(Inst::Assign(local, Rvalue::Use(v)));
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.aliases.push(HashMap::new());
    }

    pub fn pop_scope(&mut self) {
        self.scopes.pop();
        self.aliases.pop();
    }

    pub fn scoped(&mut self, block: &AstBlock) -> L<()> {
        self.push_scope();
        let result = self.block(block);
        self.pop_scope();
        result
    }

    pub fn block(&mut self, block: &AstBlock) -> L<()> {
        for (i, s) in block.iter().enumerate() {
            if let StmtKind::Let { name, value, .. } = &s.kind {
                if self.alias_let(name, value, &block[i + 1..], s.span)? {
                    continue;
                }
            }
            self.stmt(s)?;
        }
        Ok(())
    }

    /// Lowers one statement, then releases the temporaries it made.
    pub fn stmt(&mut self, stmt: &Stmt) -> L<()> {
        let mark = self.temps.len();
        // A view is a temporary of its loop, so it is released when the loop ends.
        let views = self.open_views(stmt);
        let result = self.stmt_kind(stmt);
        self.close_views(&views);
        result?;
        let made: Vec<Local> = self.temps.drain(mark..).collect();
        for l in made {
            if self.func.locals[l.0 as usize] == MTy::Val {
                self.emit(Inst::Drop(l));
            }
        }
        Ok(())
    }

    /// Ends the `try`s opened since a loop (or the function) started, before leaving them.
    pub fn leave_tries(&mut self, down_to: usize) {
        for _ in down_to..self.tries {
            self.rt_do(Rt::TryEnd, Vec::new(), Span::default());
        }
    }

    /// A field's position in a value of a known record type.
    pub fn field_position(&self, record: Option<&Ty>, field: &str) -> Option<u32> {
        let Some(Ty::Named(name, _)) = record else { return None };
        let def = self.lw.records.get(name.as_str())?;
        def.fields.iter().position(|f| f.name.name == field).and_then(|p| u32::try_from(p).ok())
    }

    /// The type of a field of a known record type, as far as it is plain to see.
    pub fn field_type(&self, record: Option<&Ty>, field: &str) -> Option<Ty> {
        let Some(Ty::Named(name, _)) = record else { return None };
        let def = self.lw.records.get(name.as_str())?;
        def.fields.iter().find(|f| f.name.name == field).and_then(|f| self.plain_type(&f.ty))
    }

    /// A written type as a checked type, when it has no type variables.
    pub fn plain_type(&self, t: &Type) -> Option<Ty> {
        Some(match t {
            Type::Named { name, args } if args.is_empty() => match name.as_str() {
                "Integer" => Ty::Int,
                "Decimal" => Ty::Dec,
                "Boolean" => Ty::Bool,
                "Text" => Ty::Text,
                n if self.lw.records.contains_key(n) => Ty::Named(n.to_string(), Vec::new()),
                _ => return None,
            },
            Type::List(x) => Ty::List(Box::new(self.plain_type(x)?)),
            Type::Map(k, v) => Ty::Map(Box::new(self.plain_type(k)?), Box::new(self.plain_type(v)?)),
            _ => return None,
        })
    }

    /// The source text of a piece of the program.
    pub fn source(&self, span: Span) -> String {
        self.lw.src.get(span.start..span.end).unwrap_or("").trim().to_string()
    }
}
