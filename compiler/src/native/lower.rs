//! Lowering checked HUCO to MIR: functions, blocks, variables and statements.
//!
//! Phase 3 starts with numbers, Booleans, printing, control flow and phrases.
//! Anything else is reported as `Unsupported`, so `huco run --native` says plainly
//! what it can't compile yet instead of guessing.

use std::collections::HashMap;

use super::mir::{BinOp, Block, BlockId, Cmp, FailKind, FuncId, Function, Inst, Local, MTy, Module, Operand, Rt, Rvalue, Site, Terminator};
use crate::ast::{Block as AstBlock, Branch, Expr, Ident, Item, PatPart, PhraseDef, PhraseKind, Place, Program, Stmt, StmtKind, Type};
use crate::check::types::Ty;
use crate::check::TypeInfo;
use crate::parser::Tables;
use crate::token::Span;

/// Something the native backend can't compile yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    pub what: String,
    pub span: Span,
}

pub(crate) type L<T> = Result<T, Unsupported>;

pub(crate) fn unsupported<T>(what: impl Into<String>, span: Span) -> L<T> {
    Err(Unsupported { what: what.into(), span })
}

/// The MIR type of a checked type, or what kind of value it is for a message.
pub(crate) fn mty(t: &Ty, span: Span) -> L<MTy> {
    let what = match t {
        Ty::Int => return Ok(MTy::Int),
        Ty::Dec => return Ok(MTy::Dec),
        Ty::Bool => return Ok(MTy::Bool),
        Ty::Text => "text values",
        Ty::List(_) => "lists",
        Ty::Set(_) => "sets",
        Ty::Map(..) => "maps",
        Ty::Named(..) => "records and choices",
        Ty::Opt(_) | Ty::Nothing => "values that may be nothing",
        Ty::Param(_) => "generic phrases",
        Ty::Var(_) | Ty::Error => "this expression",
    };
    unsupported(what, span)
}

fn type_mty(t: &Type, span: Span) -> L<MTy> {
    match t {
        Type::Named { name, args } if args.is_empty() => match name.as_str() {
            "Integer" => Ok(MTy::Int),
            "Decimal" => Ok(MTy::Dec),
            "Boolean" => Ok(MTy::Bool),
            "Text" => unsupported("text values", span),
            _ => unsupported("records, choices and generic phrases", span),
        },
        _ => unsupported("collections and values that may be nothing", span),
    }
}

/// Shared state while lowering a whole program.
pub(crate) struct Lowerer<'p> {
    pub tables: &'p Tables,
    pub info: &'p TypeInfo,
    pub src: &'p str,
    defs: HashMap<usize, &'p PhraseDef>,
    funcs: HashMap<usize, FuncId>,
    queue: Vec<usize>,
    pub module: Module,
    texts: HashMap<String, u32>,
}

/// Lowers a checked program to MIR. Function 0 is the main program.
pub fn lower_program(program: &Program, tables: &Tables, info: &TypeInfo, src: &str) -> L<Module> {
    let mut lw = Lowerer {
        tables,
        info,
        src,
        defs: HashMap::new(),
        funcs: HashMap::new(),
        queue: Vec::new(),
        module: Module::default(),
        texts: HashMap::new(),
    };
    for item in &program.items {
        if let Item::Phrase(def) = item {
            let id = (tables.prelude_count..tables.phrases.len()).find(|&i| tables.phrases[i] == def.sig);
            if let Some(id) = id {
                lw.defs.insert(id, def);
            }
        }
    }
    let main: Vec<&Stmt> = program.items.iter().filter_map(|i| if let Item::Stmt(s) = i { Some(s.as_ref()) } else { None }).collect();
    lw.module.functions.push(placeholder("main"));
    let mut f = FnLower::new(&mut lw, "main", None, None);
    for stmt in main {
        f.stmt(stmt)?;
    }
    f.terminate(Terminator::Return(None));
    let func = f.finish();
    lw.module.functions[0] = func;
    while let Some(id) = lw.queue.pop() {
        let def = lw.defs[&id];
        let fid = lw.funcs[&id];
        let func = lower_phrase(&mut lw, id, def)?;
        lw.module.functions[fid.0 as usize] = func;
    }
    Ok(lw.module)
}

fn placeholder(name: &str) -> Function {
    Function { name: name.into(), params: Vec::new(), locals: Vec::new(), ret: None, blocks: Vec::new() }
}

fn lower_phrase(lw: &mut Lowerer, id: usize, def: &PhraseDef) -> L<Function> {
    let sig = &def.sig;
    let ret = match sig.kind {
        PhraseKind::Statement => None,
        PhraseKind::Predicate => Some(MTy::Bool),
        PhraseKind::Value => {
            let t = lw.info.returns.get(&id).cloned().unwrap_or(Ty::Error);
            Some(mty(&t, sig.span)?)
        }
    };
    let mut f = FnLower::new(lw, &sig.display(), Some(sig.kind), ret);
    for part in &sig.parts {
        let PatPart::Slot { name, ty, changing } = part else { continue };
        if *changing {
            return unsupported("`changing` inputs", name.span);
        }
        let t = type_mty(ty, name.span)?;
        let local = f.new_local(t);
        f.func.params.push(local);
        f.define(&name.name, local, t);
    }
    f.block(&def.body)?;
    match sig.kind {
        PhraseKind::Statement => f.terminate(Terminator::Return(None)),
        _ => {
            let message = format!("The phrase `{}` finished without giving back a value.", sig.display());
            let id = f.lw.text(&message);
            f.runtime(Rt::BeginFail, Vec::new(), sig.span);
            f.runtime(Rt::WriteText(id), Vec::new(), sig.span);
            f.runtime(Rt::EndFail, Vec::new(), sig.span);
            f.terminate(Terminator::Unreachable);
        }
    }
    Ok(f.finish())
}

impl Lowerer<'_> {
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

    /// The function for a user phrase, queued for lowering the first time.
    pub fn func_for(&mut self, id: usize, span: Span) -> L<FuncId> {
        if let Some(&f) = self.funcs.get(&id) {
            return Ok(f);
        }
        if !self.defs.contains_key(&id) {
            return unsupported("this phrase", span);
        }
        let fid = FuncId(self.module.functions.len() as u32);
        self.module.functions.push(placeholder(&self.tables.phrases[id].display()));
        self.funcs.insert(id, fid);
        self.queue.push(id);
        Ok(fid)
    }
}

/// Lowers one function body.
pub(crate) struct FnLower<'a, 'p> {
    pub lw: &'a mut Lowerer<'p>,
    pub func: Function,
    cur: BlockId,
    scopes: Vec<HashMap<String, (Local, MTy)>>,
    /// (where `stop` goes, where `skip` goes) for each enclosing loop.
    loops: Vec<(BlockId, BlockId)>,
    kind: Option<PhraseKind>,
}

impl<'a, 'p> FnLower<'a, 'p> {
    fn new(lw: &'a mut Lowerer<'p>, name: &str, kind: Option<PhraseKind>, ret: Option<MTy>) -> Self {
        let func = Function { name: name.into(), params: Vec::new(), locals: Vec::new(), ret, blocks: Vec::new() };
        let mut f = FnLower { lw, func, cur: BlockId(0), scopes: vec![HashMap::new()], loops: Vec::new(), kind };
        f.cur = f.new_block();
        f
    }

    fn finish(self) -> Function {
        self.func
    }

    // ----- building blocks -----

    pub fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block { insts: Vec::new(), term: Terminator::Unreachable });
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

    pub fn emit(&mut self, inst: Inst) {
        self.func.blocks[self.cur.0 as usize].insts.push(inst);
    }

    pub fn new_local(&mut self, t: MTy) -> Local {
        self.func.locals.push(t);
        Local(self.func.locals.len() as u32 - 1)
    }

    /// Computes a value into a new local.
    pub fn assign_new(&mut self, t: MTy, rv: Rvalue) -> Operand {
        let l = self.new_local(t);
        self.emit(Inst::Assign(l, rv));
        Operand::Local(l)
    }

    pub fn runtime(&mut self, rt: Rt, args: Vec<Operand>, span: Span) {
        let site = self.lw.site(span);
        self.emit(Inst::Do(Rvalue::Runtime(rt, args, site)));
    }

    // ----- variables -----

    pub fn define(&mut self, name: &str, local: Local, t: MTy) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), (local, t));
        }
    }

    pub fn lookup(&self, name: &str) -> Option<(Local, MTy)> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    pub fn scoped(&mut self, block: &AstBlock) -> L<()> {
        self.scopes.push(HashMap::new());
        let result = self.block(block);
        self.scopes.pop();
        result
    }

    fn block(&mut self, block: &AstBlock) -> L<()> {
        block.iter().try_for_each(|s| self.stmt(s))
    }

    pub fn expr_ty(&self, e: &Expr) -> L<MTy> {
        match self.lw.info.expr(e.span) {
            Some(t) => mty(t, e.span),
            None => unsupported("this expression", e.span),
        }
    }

    // ----- statements -----

    fn stmt(&mut self, stmt: &Stmt) -> L<()> {
        match &stmt.kind {
            StmtKind::Set { place, value, .. } => self.set(place, value, false),
            StmtKind::Let { name, value, .. } => self.set(&Place::Name(name.clone()), value, true),
            StmtKind::Add { value, target } => self.update(target, value, Update::Add),
            StmtKind::Subtract { value, target } => self.update(target, value, Update::Subtract),
            StmtKind::Multiply { target, by } => self.update(target, by, Update::Multiply),
            StmtKind::Divide { target, by } => self.update(target, by, Update::Divide),
            StmtKind::Say(e) => self.print(e, true),
            StmtKind::Write(e) => self.print(e, false),
            StmtKind::If { branches, otherwise } => self.if_stmt(branches, otherwise.as_ref()),
            StmtKind::While { cond, body } => self.while_loop(cond, body),
            StmtKind::RepeatTimes { count, body } => self.repeat_times(count, body),
            StmtKind::RepeatForever { body } => {
                let (head, exit) = (self.new_block(), self.new_block());
                self.terminate(Terminator::Jump(head));
                self.switch_to(head);
                self.loop_body(body, exit, head)?;
                self.terminate(Terminator::Jump(head));
                self.switch_to(exit);
                Ok(())
            }
            StmtKind::ForRange { var, from, to, step, body } => self.for_range(var, from, to, step.as_ref(), body),
            StmtKind::Depending { subject, cases, otherwise } => self.depending(subject, cases, otherwise.as_ref()),
            StmtKind::Fail(e) => {
                self.runtime(Rt::BeginFail, Vec::new(), stmt.span);
                self.print_parts(e)?;
                self.runtime(Rt::EndFail, Vec::new(), stmt.span);
                self.terminate(Terminator::Unreachable);
                Ok(())
            }
            StmtKind::Return(value) => self.return_stmt(value.as_ref()),
            StmtKind::Stop | StmtKind::Skip => {
                let Some(&(exit, next)) = self.loops.last() else { return unsupported("`stop` outside a loop", stmt.span) };
                let target = if matches!(stmt.kind, StmtKind::Stop) { exit } else { next };
                self.terminate(Terminator::Jump(target));
                Ok(())
            }
            StmtKind::Check(e) => self.check(e, stmt.span),
            // Statements in `do these at the same time` are independent (E0215), so
            // running them in order gives the same results.
            StmtKind::Parallel(block) => self.block(block),
            StmtKind::Call(call) => self.call(call, None, stmt.span).map(|_| ()),
            StmtKind::Try { .. } => unsupported("`try` blocks", stmt.span),
            StmtKind::ForEach { .. } | StmtKind::ForEachPair { .. } => unsupported("`for each` over collections", stmt.span),
            StmtKind::RemoveItem { .. } | StmtKind::Remove { .. } => unsupported("collections", stmt.span),
        }
    }

    fn set(&mut self, place: &Place, value: &Expr, fixed: bool) -> L<()> {
        let Place::Name(id) = place else { return unsupported("setting items and fields", value.span) };
        let v = self.expr(value)?;
        let existing = if fixed { None } else { self.lookup(&id.name) };
        let local = match existing {
            Some((local, _)) => local,
            None => {
                let t = self.expr_ty(value)?;
                let local = self.new_local(t);
                self.define(&id.name, local, t);
                local
            }
        };
        self.emit(Inst::Assign(local, Rvalue::Use(v)));
        Ok(())
    }

    fn update(&mut self, target: &Place, value: &Expr, how: Update) -> L<()> {
        let Place::Name(id) = target else { return unsupported("changing items and fields", value.span) };
        let Some((local, t)) = self.lookup(&id.name) else { return unsupported("this variable", id.span) };
        let v = self.expr(value)?;
        let v = if how == Update::Divide { self.widen_to_decimal(v, self.expr_ty(value)?) } else { v };
        let rv = self.arith(how.op(), t, Operand::Local(local), v, value.span);
        self.emit(Inst::Assign(local, rv));
        Ok(())
    }

    fn if_stmt(&mut self, branches: &[Branch], otherwise: Option<&AstBlock>) -> L<()> {
        let end = self.new_block();
        for branch in branches {
            let cond = self.expr(&branch.cond)?;
            let (then, next) = (self.new_block(), self.new_block());
            self.terminate(Terminator::Branch(cond, then, next));
            self.switch_to(then);
            self.scoped(&branch.body)?;
            self.terminate(Terminator::Jump(end));
            self.switch_to(next);
        }
        if let Some(block) = otherwise {
            self.scoped(block)?;
        }
        self.terminate(Terminator::Jump(end));
        self.switch_to(end);
        Ok(())
    }

    fn while_loop(&mut self, cond: &Expr, body: &AstBlock) -> L<()> {
        let (head, inside, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.terminate(Terminator::Jump(head));
        self.switch_to(head);
        let c = self.expr(cond)?;
        self.terminate(Terminator::Branch(c, inside, exit));
        self.switch_to(inside);
        self.loop_body(body, exit, head)?;
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    /// A loop body in its own scope, with `stop` and `skip` targets.
    pub fn loop_body(&mut self, body: &AstBlock, exit: BlockId, next: BlockId) -> L<()> {
        self.loops.push((exit, next));
        let result = self.scoped(body);
        self.loops.pop();
        result
    }

    fn repeat_times(&mut self, count: &Expr, body: &AstBlock) -> L<()> {
        let n = self.expr(count)?;
        let i = self.new_local(MTy::Int);
        self.emit(Inst::Assign(i, Rvalue::Use(Operand::Int(0))));
        let (head, inside, next, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.terminate(Terminator::Jump(head));
        self.switch_to(head);
        let more = self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Lt, MTy::Int), Operand::Local(i), n));
        self.terminate(Terminator::Branch(more, inside, exit));
        self.switch_to(inside);
        self.loop_body(body, exit, next)?;
        self.terminate(Terminator::Jump(next));
        self.switch_to(next);
        // `i` is below `n`, so this can't overflow.
        self.emit(Inst::Assign(i, Rvalue::Binary(BinOp::AddWrapInt, Operand::Local(i), Operand::Int(1))));
        self.terminate(Terminator::Jump(head));
        self.switch_to(exit);
        Ok(())
    }

    fn return_stmt(&mut self, value: Option<&Expr>) -> L<()> {
        let operand = match value {
            Some(e) if self.kind.is_some() => Some(self.expr(e)?),
            Some(e) => return unsupported("a value given back by the main program", e.span),
            None => None,
        };
        self.terminate(Terminator::Return(operand));
        Ok(())
    }

    /// `check that …`: fails with the source text, and both sides of a comparison.
    fn check(&mut self, e: &Expr, span: Span) -> L<()> {
        let sides = match &e.kind {
            crate::ast::ExprKind::Compare { left, right, .. } => {
                let (l, r) = (self.expr(left)?, self.expr(right)?);
                Some((l, self.expr_ty(left)?, r, self.expr_ty(right)?))
            }
            _ => None,
        };
        let cond = match (&e.kind, sides) {
            (crate::ast::ExprKind::Compare { op, .. }, Some((l, lt, r, _))) => {
                self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(cmp(*op), lt), l, r))
            }
            _ => self.expr(e)?,
        };
        let (ok, bad) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(cond, ok, bad));
        self.switch_to(bad);
        self.runtime(Rt::BeginFail, Vec::new(), span);
        let text = format!("This check failed: {}", self.lw.src.get(e.span.start..e.span.end).unwrap_or(""));
        let id = self.lw.text(&text);
        self.runtime(Rt::WriteText(id), Vec::new(), span);
        if let Some((l, lt, r, rt)) = sides {
            let left = self.lw.text("\nThe left side is ");
            self.runtime(Rt::WriteText(left), Vec::new(), span);
            self.write_value(l, lt, span);
            let right = self.lw.text(" and the right side is ");
            self.runtime(Rt::WriteText(right), Vec::new(), span);
            self.write_value(r, rt, span);
            let dot = self.lw.text(".");
            self.runtime(Rt::WriteText(dot), Vec::new(), span);
        }
        self.runtime(Rt::EndFail, Vec::new(), span);
        self.terminate(Terminator::Unreachable);
        self.switch_to(ok);
        Ok(())
    }

    pub fn zero_step_check(&mut self, step: Operand, t: MTy, span: Span) {
        let zero = if t == MTy::Int { Operand::Int(0) } else { Operand::Dec(0.0) };
        let is_zero = self.assign_new(MTy::Bool, Rvalue::Binary(BinOp::Cmp(Cmp::Eq, t), step, zero));
        let (bad, ok) = (self.new_block(), self.new_block());
        self.terminate(Terminator::Branch(is_zero, bad, ok));
        self.switch_to(bad);
        let site = self.lw.site(span);
        self.terminate(Terminator::Fail(FailKind::ZeroStep, site));
        self.switch_to(ok);
    }

    pub fn ident_local(&mut self, var: &Ident, t: MTy) -> Local {
        let local = self.new_local(t);
        self.define(&var.name, local, t);
        local
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Update {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Update {
    fn op(self) -> crate::ast::BinOp {
        match self {
            Update::Add => crate::ast::BinOp::Add,
            Update::Subtract => crate::ast::BinOp::Sub,
            Update::Multiply => crate::ast::BinOp::Mul,
            Update::Divide => crate::ast::BinOp::Div,
        }
    }
}

pub(crate) fn cmp(op: crate::ast::CmpOp) -> Cmp {
    use crate::ast::CmpOp as C;
    match op {
        C::Eq => Cmp::Eq,
        C::Ne => Cmp::Ne,
        C::Lt => Cmp::Lt,
        C::Gt => Cmp::Gt,
        C::Le => Cmp::Le,
        C::Ge => Cmp::Ge,
    }
}
