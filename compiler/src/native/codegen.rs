//! Code generation: MIR → Cranelift IR → machine code in memory (JIT).
//!
//! Each MIR local becomes a Cranelift variable. Boxed values (`Val`) follow one
//! ownership rule: every `Val` local owns the box it holds (or holds 0).
//! - Assigning a copy of another local clones its box; the old box is dropped.
//! - Runtime functions borrow their arguments and return new boxes.
//! - A phrase borrows its `Val` inputs; one that the phrase changes is copied on
//!   entry. `changing` inputs are passed by reference and written back when the
//!   phrase ends (even when it failed).
//! - Every phrase leaves through one exit block, which drops its boxes.
//!
//! A failure inside a `try` sets the runtime's `FAILING` flag. When the program
//! has a `try`, compiled code tests the flag after each call that can fail, and
//! goes to the handler (or leaves the phrase, so its caller can do the same).

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU8};

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{
    AbiParam, Block as ClBlock, BlockArg, FuncRef, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, TrapCode,
    Type, UserFuncName, Value,
};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{default_libcall_names, FuncId as ClFuncId, Linkage, Module as _};

use super::codegen_rt::{all, ownership, rt_fn, RtFn, F32, F64, I64, I8};
use super::mir::{Arg, BinOp, Block, CheckedOp, Cmp, FailKind, Function, Inst, Local, MTy, Module, Operand, Rt, Rvalue, Terminator, UnOp};
use super::runtime::{CALL_DEPTH, CALL_SITES, FAILING};
use crate::interp::value::{PAYLOAD_OFFSET, VALUE_SIZE};
use crate::interp::MAX_CALL_DEPTH;

fn cl_type(t: MTy) -> Type {
    match t {
        MTy::Int | MTy::Val => I64,
        MTy::Dec => F64,
        MTy::Single => F32,
        MTy::Bool => I8,
    }
}

/// Machine code for a whole program, kept alive while it runs.
pub struct Compiled {
    _jit: JITModule,
    main: *const u8,
}

impl Compiled {
    /// Runs the main program.
    pub fn run_main(&self) {
        // SAFETY: `main` is the finalized code of MIR function 0, compiled with the
        // signature `() -> ()` in the host calling convention; `_jit` keeps it mapped.
        let main = unsafe { std::mem::transmute::<*const u8, extern "C" fn()>(self.main) };
        main();
    }
}

/// The functions code can call: the program's phrases and the runtime.
struct Declarations {
    funcs: Vec<ClFuncId>,
    runtime: HashMap<&'static str, ClFuncId>,
}

/// Compiles a MIR module to machine code.
pub fn compile(m: &Module) -> Result<Compiled, String> {
    let mut flags = settings::builder();
    let set = |flags: &mut settings::Builder, k: &str, v: &str| flags.set(k, v).map_err(|e| e.to_string());
    set(&mut flags, "opt_level", "speed")?;
    set(&mut flags, "is_pic", "false")?;
    let isa = cranelift_native::builder().map_err(|e| format!("This computer's processor isn't supported: {e}"))?;
    let isa = isa.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
    let runtime: Vec<RtFn> = all().into_iter().chain(ownership()).collect();
    for f in &runtime {
        builder.symbol(f.name, f.addr);
    }
    let mut jit = JITModule::new(builder);
    let decls = declare(&mut jit, m, &runtime)?;
    let mut ctx = jit.make_context();
    let mut fctx = FunctionBuilderContext::new();
    for (i, func) in m.functions.iter().enumerate() {
        ctx.func.signature = signature(&jit, func);
        ctx.func.name = UserFuncName::user(0, decls.funcs[i].as_u32());
        FnGen::generate(&mut jit, &mut ctx.func, &mut fctx, &decls, m, func);
        jit.define_function(decls.funcs[i], &mut ctx).map_err(|e| format!("Code generation failed in `{}`: {e:?}", func.name))?;
        jit.clear_context(&mut ctx);
    }
    jit.finalize_definitions().map_err(|e| e.to_string())?;
    let main = jit.get_finalized_function(decls.funcs[0]);
    Ok(Compiled { _jit: jit, main })
}

fn signature(jit: &JITModule, func: &Function) -> cranelift_codegen::ir::Signature {
    let mut sig = jit.make_signature();
    for (i, p) in func.params.iter().enumerate() {
        let t = if func.changing.get(i).copied().unwrap_or(false) { I64 } else { cl_type(func.locals[p.0 as usize]) };
        sig.params.push(AbiParam::new(t));
    }
    if let Some(r) = func.ret {
        sig.returns.push(AbiParam::new(cl_type(r)));
    }
    sig
}

/// A runtime function's parameter or result. On Linux and macOS the caller widens
/// an 8-bit value to 32 bits, and the Rust runtime relies on it: a `false` with
/// stray upper bits would read as `true`.
fn rt_param(t: Type) -> AbiParam {
    if t == I8 { AbiParam::new(t).uext() } else { AbiParam::new(t) }
}

fn declare(jit: &mut JITModule, m: &Module, runtime: &[RtFn]) -> Result<Declarations, String> {
    let mut decls = Declarations { funcs: Vec::new(), runtime: HashMap::new() };
    for (i, func) in m.functions.iter().enumerate() {
        let sig = signature(jit, func);
        let id = jit.declare_function(&format!("huco_f{i}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
        decls.funcs.push(id);
    }
    for f in runtime {
        let mut sig = jit.make_signature();
        sig.params.extend(f.signature_params().into_iter().map(rt_param));
        sig.returns.extend(f.ret.map(rt_param));
        let id = jit.declare_function(f.name, Linkage::Import, &sig).map_err(|e| e.to_string())?;
        decls.runtime.insert(f.name, id);
    }
    Ok(decls)
}

/// Generates one function.
struct FnGen<'a, 'b> {
    b: FunctionBuilder<'b>,
    jit: &'a mut JITModule,
    decls: &'a Declarations,
    func: &'a Function,
    catches: bool,
    vars: Vec<Variable>,
    blocks: Vec<ClBlock>,
    refs: HashMap<ClFuncId, FuncRef>,
    /// For each `changing` input: its local and where the caller keeps it.
    by_ref: Vec<(usize, Value)>,
    /// Boxed inputs the phrase only borrows (never changes), so never drops.
    borrowed: Vec<usize>,
    exit: ClBlock,
    propagate: ClBlock,
    /// Where a failure in the current block goes.
    unwind: ClBlock,
}

impl<'a, 'b> FnGen<'a, 'b> {
    fn generate(
        jit: &'a mut JITModule,
        func_ir: &'b mut cranelift_codegen::ir::Function,
        fctx: &'b mut FunctionBuilderContext,
        decls: &'a Declarations,
        module: &'a Module,
        func: &'a Function,
    ) {
        let config = jit.target_config();
        let mut b = FunctionBuilder::new(func_ir, fctx);
        let (exit, propagate) = (b.create_block(), b.create_block());
        let mut g = FnGen {
            b,
            jit,
            decls,
            func,
            catches: module.catches,
            vars: Vec::new(),
            blocks: Vec::new(),
            refs: HashMap::new(),
            by_ref: Vec::new(),
            borrowed: Vec::new(),
            exit,
            propagate,
            unwind: propagate,
        };
        g.entry();
        for (i, block) in func.blocks.iter().enumerate() {
            g.b.switch_to_block(g.blocks[i]);
            g.unwind = block.on_fail.map_or(g.propagate, |h| g.blocks[h.0 as usize]);
            g.block(block);
        }
        g.leave();
        g.b.seal_all_blocks();
        g.b.finalize(config);
    }

    /// Declares the locals, takes in the inputs and jumps to the first block.
    fn entry(&mut self) {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        for &t in &self.func.locals {
            let var = self.b.declare_var(cl_type(t));
            let zero = self.zero(t);
            self.b.def_var(var, zero);
            self.vars.push(var);
        }
        let params: Vec<Value> = self.b.block_params(entry).to_vec();
        let written = written_locals(self.func);
        for (i, (p, v)) in self.func.params.iter().zip(params).enumerate() {
            let local = p.0 as usize;
            let value = if self.func.changing.get(i).copied().unwrap_or(false) {
                self.by_ref.push((local, v));
                self.b.ins().load(cl_type(self.func.locals[local]), MemFlagsData::trusted(), v, 0)
            } else if self.func.locals[local] != MTy::Val {
                v
            } else if written[local] {
                self.clone_val(v)
            } else {
                self.borrowed.push(local);
                v
            };
            self.b.def_var(self.vars[local], value);
        }
        self.borrowed.extend(self.func.borrows.iter().map(|l| l.0 as usize));
        if let Some(r) = self.func.ret {
            self.b.append_block_param(self.exit, cl_type(r));
        }
        self.blocks = self.func.blocks.iter().map(|_| self.b.create_block()).collect();
        self.b.ins().jump(self.blocks[0], &[]);
    }

    /// The exit block (writes back `changing` inputs, drops boxes, returns) and the
    /// block a failure leaves the phrase through.
    fn leave(&mut self) {
        self.b.switch_to_block(self.propagate);
        let zero = self.func.ret.map(|t| self.zero(t));
        let args: Vec<BlockArg> = zero.into_iter().map(BlockArg::Value).collect();
        self.b.ins().jump(self.exit, &args);
        self.b.switch_to_block(self.exit);
        let result: Vec<Value> = self.b.block_params(self.exit).to_vec();
        for (local, ptr) in self.by_ref.clone() {
            let v = self.b.use_var(self.vars[local]);
            self.b.ins().store(MemFlagsData::trusted(), v, ptr, 0);
            let zero = self.zero(self.func.locals[local]);
            self.b.def_var(self.vars[local], zero);
        }
        for (i, &t) in self.func.locals.iter().enumerate() {
            if t == MTy::Val && !self.borrowed.contains(&i) {
                let v = self.b.use_var(self.vars[i]);
                self.drop_val(v);
            }
        }
        self.b.ins().return_(&result);
    }

    fn zero(&mut self, t: MTy) -> Value {
        match t {
            MTy::Dec => self.b.ins().f64const(0.0),
            MTy::Single => self.b.ins().f32const(0.0),
            _ => self.b.ins().iconst(cl_type(t), 0),
        }
    }

    /// Whether the phrase owns the box in a local (it is not borrowed or a `changing` input).
    fn owns(&self, l: usize) -> bool {
        !self.borrowed.contains(&l) && !self.by_ref.iter().any(|(r, _)| *r == l)
    }

    fn is_val(&self, o: Operand) -> bool {
        matches!(o, Operand::Local(l) if self.func.locals[l.0 as usize] == MTy::Val)
    }

    fn func_ref(&mut self, id: ClFuncId) -> FuncRef {
        if let Some(r) = self.refs.get(&id) {
            return *r;
        }
        let r = self.jit.declare_func_in_func(id, self.b.func);
        self.refs.insert(id, r);
        r
    }

    /// Calls a runtime function by name with machine values; gives its result.
    fn call_named(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let id = *self.decls.runtime.get(name)?;
        let f = self.func_ref(id);
        let call = self.b.ins().call(f, args);
        self.b.inst_results(call).first().copied()
    }

    fn clone_val(&mut self, v: Value) -> Value {
        self.call_named("rt_clone", &[v]).unwrap_or(v)
    }

    /// Drops a box unless it is 0.
    fn drop_val(&mut self, v: Value) {
        let (drop_b, cont) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(v, drop_b, &[], cont, &[]);
        self.b.switch_to_block(drop_b);
        self.call_named("rt_drop", &[v]);
        self.b.ins().jump(cont, &[]);
        self.b.switch_to_block(cont);
    }

    /// Goes to the failure target if a failure is on its way to a `try` handler.
    fn check_failing(&mut self) {
        let addr = self.b.ins().iconst(I64, std::ptr::from_ref::<AtomicU8>(&FAILING) as i64);
        let failing = self.b.ins().load(I8, MemFlagsData::trusted(), addr, 0);
        let cont = self.b.create_block();
        self.b.ins().brif(failing, self.unwind, &[], cont, &[]);
        self.b.switch_to_block(cont);
    }

    fn operand(&mut self, o: Operand) -> Value {
        match o {
            Operand::Local(l) => self.b.use_var(self.vars[l.0 as usize]),
            Operand::Int(i) => self.b.ins().iconst(I64, i),
            Operand::Dec(d) => self.b.ins().f64const(d),
            Operand::Bool(v) => self.b.ins().iconst(I8, i64::from(v)),
        }
    }

    fn block(&mut self, block: &Block) {
        for inst in &block.insts {
            match inst {
                Inst::Assign(l, rv) => self.assign(l.0 as usize, rv),
                Inst::Do(rv) => {
                    self.rvalue(rv);
                }
                Inst::Drop(l) => self.drop_local(l.0 as usize),
                Inst::StoreField(fields, pos, _, value) => {
                    let (base, v) = (self.operand(*fields), self.operand(*value));
                    self.b.ins().store(MemFlagsData::trusted(), v, base, field_offset(*pos));
                }
                Inst::UnwindIfFailing => {
                    if self.catches {
                        self.check_failing();
                    }
                }
            }
        }
        self.terminator(&block.term);
    }

    fn assign(&mut self, l: usize, rv: &Rvalue) {
        let is_val = self.func.locals[l] == MTy::Val;
        let new = match rv {
            Rvalue::Use(o) if is_val && self.is_val(*o) => {
                let v = self.operand(*o);
                Some(self.clone_val(v))
            }
            _ => self.rvalue(rv),
        };
        let Some(new) = new else { return };
        if is_val && self.owns(l) {
            let old = self.b.use_var(self.vars[l]);
            self.drop_val(old);
        }
        self.b.def_var(self.vars[l], new);
    }

    fn drop_local(&mut self, l: usize) {
        if self.func.locals[l] != MTy::Val || !self.owns(l) {
            return;
        }
        let v = self.b.use_var(self.vars[l]);
        self.drop_val(v);
        let zero = self.b.ins().iconst(I64, 0);
        self.b.def_var(self.vars[l], zero);
    }

    fn terminator(&mut self, term: &Terminator) {
        match term {
            Terminator::Jump(t) => {
                self.b.ins().jump(self.blocks[t.0 as usize], &[]);
            }
            Terminator::Branch(c, yes, no) => {
                let c = self.operand(*c);
                self.b.ins().brif(c, self.blocks[yes.0 as usize], &[], self.blocks[no.0 as usize], &[]);
            }
            Terminator::Return(v) => self.return_(*v),
            Terminator::Unwind => {
                self.b.ins().jump(self.unwind, &[]);
            }
            Terminator::Unreachable => {
                self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
            }
        }
    }

    /// Returns through the exit block; the caller owns a returned box. A box the
    /// phrase owns is handed over; one it only borrows is copied.
    fn return_(&mut self, v: Option<Operand>) {
        let mut vals = Vec::new();
        if let Some(t) = self.func.ret {
            let value = match v {
                Some(Operand::Local(l)) if self.is_val(Operand::Local(l)) && self.owns(l.0 as usize) => {
                    let var = self.vars[l.0 as usize];
                    let x = self.b.use_var(var);
                    let zero = self.b.ins().iconst(I64, 0);
                    self.b.def_var(var, zero);
                    x
                }
                Some(o) if self.is_val(o) => {
                    let x = self.operand(o);
                    self.clone_val(x)
                }
                Some(o) => self.operand(o),
                None => self.zero(t),
            };
            vals.push(BlockArg::Value(value));
        }
        self.b.ins().jump(self.exit, &vals);
    }

    /// Calls `rt_fail`, then goes to the failure target.
    fn fail_here(&mut self, kind: FailKind, site: u32) {
        self.call_rt(Rt::Fail(kind), Vec::new(), &[], site);
        if self.catches {
            self.b.ins().jump(self.unwind, &[]);
        } else {
            self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
        }
    }

    /// Branches to a failure if `cond` is true, then carries on.
    fn fail_if(&mut self, cond: Value, kind: FailKind, site: u32) {
        let (bad, ok) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(cond, bad, &[], ok, &[]);
        self.b.switch_to_block(bad);
        self.fail_here(kind, site);
        self.b.switch_to_block(ok);
    }

    fn rvalue(&mut self, rv: &Rvalue) -> Option<Value> {
        Some(match rv {
            Rvalue::Use(o) => self.operand(*o),
            Rvalue::Binary(op, x, y) => {
                let (x, y) = (self.operand(*x), self.operand(*y));
                self.binary(*op, x, y)
            }
            Rvalue::Unary(op, x) => {
                let x = self.operand(*x);
                match op {
                    UnOp::NegDec | UnOp::NegSingle => self.b.ins().fneg(x),
                    UnOp::AbsDec | UnOp::AbsSingle => self.b.ins().fabs(x),
                    UnOp::Not => self.b.ins().bxor_imm_s(x, 1),
                    UnOp::IntToDec => self.b.ins().fcvt_from_sint(F64, x),
                    UnOp::IntToSingle => self.b.ins().fcvt_from_sint(F32, x),
                    UnOp::DecToSingle => self.b.ins().fdemote(F32, x),
                    UnOp::SingleToDec => self.b.ins().fpromote(F64, x),
                }
            }
            Rvalue::Checked(op, x, y, site) => {
                let (x, y) = (self.operand(*x), self.operand(*y));
                self.checked(*op, x, y, site.0)
            }
            Rvalue::Call(id, args) => return self.call(id.0 as usize, args),
            Rvalue::Runtime(r, args, site) => return self.runtime(*r, args, &[], site.0),
            Rvalue::RuntimeArray(r, args, items, site) => return self.runtime(*r, args, items, site.0),
            Rvalue::LoadField(fields, pos, t) => {
                let base = self.operand(*fields);
                self.b.ins().load(cl_type(*t), MemFlagsData::trusted(), base, field_offset(*pos))
            }
            Rvalue::StackBuffer(words) => {
                let slot = self.b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, words * 8, 3));
                self.b.ins().stack_addr(I64, slot, 0)
            }
            Rvalue::LoadWord(buffer, index) => {
                let (base, index) = (self.operand(*buffer), self.operand(*index));
                let offset = self.b.ins().ishl_imm_u(index, 3);
                let at = self.b.ins().iadd(base, offset);
                self.b.ins().load(I64, MemFlagsData::trusted(), at, 0)
            }
        })
    }

    /// Calls a phrase. `changing` inputs go through stack slots and are read back after.
    fn call(&mut self, id: usize, args: &[Arg]) -> Option<Value> {
        let mut vals = Vec::with_capacity(args.len());
        let mut slots = Vec::new();
        // A phrase borrows its boxed inputs. When a `changing` input could change the
        // same box during the call, it borrows a copy instead, released after.
        let any_by_ref = args.iter().any(|a| matches!(a, Arg::ByRef(_)));
        let mut copies = Vec::new();
        for arg in args {
            match *arg {
                Arg::Value(o) => {
                    let v = self.operand(o);
                    let v = if any_by_ref && self.is_val(o) { self.clone_val(v) } else { v };
                    if any_by_ref && self.is_val(o) {
                        copies.push(v);
                    }
                    vals.push(v);
                }
                Arg::ByRef(l) => {
                    let slot = self.b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 3));
                    let v = self.b.use_var(self.vars[l.0 as usize]);
                    self.b.ins().stack_store(I64, v, slot, 0);
                    vals.push(self.b.ins().stack_addr(I64, slot, 0));
                    slots.push((l.0 as usize, slot));
                }
            }
        }
        let f = self.func_ref(self.decls.funcs[id]);
        let call = self.b.ins().call(f, &vals);
        let result = self.b.inst_results(call).first().copied();
        for (l, slot) in slots {
            let t = cl_type(self.func.locals[l]);
            let v = self.b.ins().stack_load(I64, t, slot, 0);
            self.b.def_var(self.vars[l], v);
        }
        for copy in copies {
            self.drop_val(copy);
        }
        result
    }

    /// Calls a runtime function; afterwards, a failure it reported goes to its target.
    fn runtime(&mut self, r: Rt, args: &[Operand], items: &[Operand], site: u32) -> Option<Value> {
        match r {
            Rt::EnterCall => {
                self.enter_call(site);
                return None;
            }
            Rt::LeaveCall => {
                self.leave_call();
                return None;
            }
            _ => {}
        }
        let vals: Vec<Value> = args.iter().map(|o| self.operand(*o)).collect();
        let (result, can_fail) = self.call_rt(r, vals, items, site);
        if can_fail && self.catches {
            self.check_failing();
        }
        result
    }

    /// Calls a runtime function. Gives its result and whether it can fail.
    fn call_rt(&mut self, r: Rt, args: Vec<Value>, items: &[Operand], site: u32) -> (Option<Value>, bool) {
        let f = rt_fn(r);
        let mut vals: Vec<Value> = f.consts.iter().map(|c| self.b.ins().iconst(I64, *c)).collect();
        vals.extend(args);
        if f.array {
            let (ptr, len) = self.array(items);
            vals.extend([ptr, len]);
        }
        if f.site {
            vals.push(self.b.ins().iconst(I64, i64::from(site)));
        }
        (self.call_named(f.name, &vals), f.site)
    }

    /// Counts a phrase call and records its site, failing if calls go too deep.
    fn enter_call(&mut self, site: u32) {
        let depth_addr = self.b.ins().iconst(I64, std::ptr::from_ref::<AtomicI64>(&CALL_DEPTH) as i64);
        let depth = self.b.ins().load(I64, MemFlagsData::trusted(), depth_addr, 0);
        let too_deep = self.b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, depth, MAX_CALL_DEPTH as i64);
        let (deep, ok) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(too_deep, deep, &[], ok, &[]);
        self.b.switch_to_block(deep);
        self.call_rt(Rt::EnterCall, Vec::new(), &[], site);
        if self.catches {
            self.b.ins().jump(self.unwind, &[]);
        } else {
            self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
        }
        self.b.switch_to_block(ok);
        let sites = self.b.ins().iconst(I64, CALL_SITES.as_ptr() as i64);
        let offset = self.b.ins().ishl_imm_s(depth, 3);
        let slot = self.b.ins().iadd(sites, offset);
        let site = self.b.ins().iconst(I64, i64::from(site));
        self.b.ins().store(MemFlagsData::trusted(), site, slot, 0);
        let deeper = self.b.ins().iadd_imm_s(depth, 1);
        self.b.ins().store(MemFlagsData::trusted(), deeper, depth_addr, 0);
    }

    fn leave_call(&mut self) {
        let depth_addr = self.b.ins().iconst(I64, std::ptr::from_ref::<AtomicI64>(&CALL_DEPTH) as i64);
        let depth = self.b.ins().load(I64, MemFlagsData::trusted(), depth_addr, 0);
        let shallower = self.b.ins().iadd_imm_s(depth, -1);
        self.b.ins().store(MemFlagsData::trusted(), shallower, depth_addr, 0);
    }

    /// Puts values in a stack array for the runtime: (pointer, length).
    fn array(&mut self, items: &[Operand]) -> (Value, Value) {
        let len = self.b.ins().iconst(I64, items.len() as i64);
        if items.is_empty() {
            return (self.b.ins().iconst(I64, 0), len);
        }
        let size = u32::try_from(items.len() * 8).unwrap_or(u32::MAX);
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, size, 3));
        for (i, o) in items.iter().enumerate() {
            let v = self.operand(*o);
            self.b.ins().stack_store(I64, v, slot, (i * 8) as i32);
        }
        (self.b.ins().stack_addr(I64, slot, 0), len)
    }

    fn binary(&mut self, op: BinOp, x: Value, y: Value) -> Value {
        match op {
            BinOp::AddDec | BinOp::AddSingle => self.b.ins().fadd(x, y),
            BinOp::SubDec | BinOp::SubSingle => self.b.ins().fsub(x, y),
            BinOp::MulDec | BinOp::MulSingle => self.b.ins().fmul(x, y),
            BinOp::AddWrapInt => self.b.ins().iadd(x, y),
            BinOp::AddOverflowsInt => self.b.ins().sadd_overflow(x, y).1,
            BinOp::Cmp(c, MTy::Dec | MTy::Single) => self.b.ins().fcmp(float_cc(c), x, y),
            BinOp::Cmp(c, _) => self.b.ins().icmp(int_cc(c), x, y),
            // `smaller of x and y` gives `x` unless `y` is strictly smaller (and so on).
            BinOp::MinInt | BinOp::MaxInt => {
                let cc = if op == BinOp::MinInt { IntCC::SignedLessThan } else { IntCC::SignedGreaterThan };
                let pick_y = self.b.ins().icmp(cc, y, x);
                self.b.ins().select(pick_y, y, x)
            }
            BinOp::MinDec | BinOp::MaxDec | BinOp::MinSingle | BinOp::MaxSingle => {
                let smaller = matches!(op, BinOp::MinDec | BinOp::MinSingle);
                let cc = if smaller { FloatCC::LessThan } else { FloatCC::GreaterThan };
                let pick_y = self.b.ins().fcmp(cc, y, x);
                self.b.ins().select(pick_y, y, x)
            }
        }
    }

    fn checked(&mut self, op: CheckedOp, x: Value, y: Value, site: u32) -> Value {
        match op {
            CheckedOp::AddInt | CheckedOp::SubInt | CheckedOp::MulInt => {
                let (v, of) = match op {
                    CheckedOp::AddInt => self.b.ins().sadd_overflow(x, y),
                    CheckedOp::SubInt => self.b.ins().ssub_overflow(x, y),
                    _ => self.b.ins().smul_overflow(x, y),
                };
                self.fail_if(of, FailKind::TooBig, site);
                v
            }
            CheckedOp::NegInt => {
                let zero = self.b.ins().iconst(I64, 0);
                let (v, of) = self.b.ins().ssub_overflow(zero, x);
                self.fail_if(of, FailKind::TooBig, site);
                v
            }
            CheckedOp::AbsInt => {
                let is_min = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
                self.fail_if(is_min, FailKind::TooBig, site);
                let neg = self.b.ins().ineg(x);
                let negative = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, x, 0);
                self.b.ins().select(negative, neg, x)
            }
            CheckedOp::Quotient | CheckedOp::Remainder => self.divide(op, x, y, site),
            CheckedOp::DivDec | CheckedOp::DivSingle => {
                let zero = if op == CheckedOp::DivDec { self.b.ins().f64const(0.0) } else { self.b.ins().f32const(0.0) };
                let is_zero = self.b.ins().fcmp(FloatCC::Equal, y, zero);
                self.fail_if(is_zero, FailKind::DivideByZero, site);
                self.b.ins().fdiv(x, y)
            }
        }
    }

    fn divide(&mut self, op: CheckedOp, x: Value, y: Value, site: u32) -> Value {
        let zero = self.b.ins().icmp_imm_s(IntCC::Equal, y, 0);
        self.fail_if(zero, FailKind::DivideByZero, site);
        let is_min = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
        let minus_one = self.b.ins().icmp_imm_s(IntCC::Equal, y, -1);
        let overflow = self.b.ins().band(is_min, minus_one);
        self.fail_if(overflow, FailKind::TooBig, site);
        if op == CheckedOp::Quotient { self.b.ins().sdiv(x, y) } else { self.b.ins().srem(x, y) }
    }
}

/// Which locals a function changes: assigned, released, passed as a `changing`
/// input, changed in place by a prelude phrase, or the root of a changed place.
pub(super) fn written_locals(func: &Function) -> Vec<bool> {
    let mut written = vec![false; func.locals.len()];
    for inst in func.blocks.iter().flat_map(|b| &b.insts) {
        inst_writes(inst, &mut |l| written[l.0 as usize] = true);
    }
    written
}

/// The locals one instruction changes (see `written_locals`).
pub(super) fn inst_writes(inst: &Inst, written: &mut dyn FnMut(Local)) {
    let mut mark = |o: &Operand| {
        if let Operand::Local(l) = o {
            written(*l);
        }
    };
    let rvalue = |rv: &Rvalue, mark: &mut dyn FnMut(&Operand)| match rv {
        Rvalue::Call(_, args) => args.iter().for_each(|a| {
            if let Arg::ByRef(l) = a {
                mark(&Operand::Local(*l));
            }
        }),
        Rvalue::RuntimeArray(Rt::Builtin(_, mask) | Rt::Gpu(_, mask), _, items, _) => {
            items.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).for_each(|(_, o)| mark(o));
        }
        Rvalue::RuntimeArray(Rt::Update(_) | Rt::UpdateAs(..), args, _, _) => args.iter().take(1).for_each(&mut *mark),
        _ => {}
    };
    match inst {
        Inst::Assign(l, rv) => {
            mark(&Operand::Local(*l));
            rvalue(rv, &mut mark);
        }
        Inst::Drop(l) => mark(&Operand::Local(*l)),
        Inst::Do(rv) => rvalue(rv, &mut mark),
        Inst::UnwindIfFailing | Inst::StoreField(..) => {}
    }
}

/// Where a field's number or Boolean sits, from the start of a record's fields.
pub(super) fn field_offset(pos: u32) -> i32 {
    i32::try_from(pos).unwrap_or(i32::MAX / VALUE_SIZE).saturating_mul(VALUE_SIZE).saturating_add(PAYLOAD_OFFSET)
}

fn int_cc(c: Cmp) -> IntCC {
    match c {
        Cmp::Eq => IntCC::Equal,
        Cmp::Ne => IntCC::NotEqual,
        Cmp::Lt => IntCC::SignedLessThan,
        Cmp::Gt => IntCC::SignedGreaterThan,
        Cmp::Le => IntCC::SignedLessThanOrEqual,
        Cmp::Ge => IntCC::SignedGreaterThanOrEqual,
    }
}

fn float_cc(c: Cmp) -> FloatCC {
    match c {
        Cmp::Eq => FloatCC::Equal,
        Cmp::Ne => FloatCC::NotEqual,
        Cmp::Lt => FloatCC::LessThan,
        Cmp::Gt => FloatCC::GreaterThan,
        Cmp::Le => FloatCC::LessThanOrEqual,
        Cmp::Ge => FloatCC::GreaterThanOrEqual,
    }
}
