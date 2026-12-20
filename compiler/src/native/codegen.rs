//! Code generation: MIR → Cranelift IR → machine code in memory (JIT).
//!
//! Each MIR local becomes a Cranelift variable (cranelift-frontend builds the
//! SSA form). Checked Integer arithmetic uses Cranelift's overflow flags and
//! branches to a block that reports the failure through the runtime.

use std::collections::HashMap;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{types, AbiParam, Block as ClBlock, FuncRef, InstBuilder, TrapCode, Type, UserFuncName, Value};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{default_libcall_names, FuncId as ClFuncId, Linkage, Module as _};

use super::mir::{BinOp, Block, CheckedOp, Cmp, FailKind, Function, Inst, MTy, Module, Operand, Rt, Rvalue, Terminator, UnOp};
use super::runtime as rt;

const I64: Type = types::I64;
const F64: Type = types::F64;
const I8: Type = types::I8;

fn cl_type(t: MTy) -> Type {
    match t {
        MTy::Int => I64,
        MTy::Dec => F64,
        MTy::Bool => I8,
    }
}

/// A runtime function: its symbol, parameters (without the site), result,
/// whether it takes the failure site as a last argument, and its address.
struct RtFn {
    name: &'static str,
    params: &'static [Type],
    ret: Option<Type>,
    site: bool,
    addr: *const u8,
}

fn rt_fn(r: Rt) -> RtFn {
    let f = |name, params, ret, site, addr: *const u8| RtFn { name, params, ret, site, addr };
    match r {
        Rt::WriteText(_) => f("rt_write_text", &[I64, I64], None, false, rt::rt_write_text as *const u8),
        Rt::WriteInt => f("rt_write_int", &[I64], None, false, rt::rt_write_int as *const u8),
        Rt::WriteDec => f("rt_write_dec", &[F64], None, false, rt::rt_write_dec as *const u8),
        Rt::WriteBool => f("rt_write_bool", &[I8], None, false, rt::rt_write_bool as *const u8),
        Rt::Newline => f("rt_newline", &[], None, false, rt::rt_newline as *const u8),
        Rt::BeginFail => f("rt_begin_fail", &[], None, false, rt::rt_begin_fail as *const u8),
        Rt::EndFail => f("rt_end_fail", &[], None, true, rt::rt_end_fail as *const u8),
        Rt::Exit => f("rt_exit", &[I64], None, false, rt::rt_exit as *const u8),
        Rt::PowInt => f("rt_pow_int", &[I64, I64], Some(I64), true, rt::rt_pow_int as *const u8),
        Rt::PowDec => f("rt_pow_dec", &[F64, F64], Some(F64), false, rt::rt_pow_dec as *const u8),
        Rt::Round => f("rt_round", &[F64], Some(I64), true, rt::rt_round as *const u8),
        Rt::Floor => f("rt_floor", &[F64], Some(I64), true, rt::rt_floor as *const u8),
        Rt::Ceiling => f("rt_ceiling", &[F64], Some(I64), true, rt::rt_ceiling as *const u8),
        Rt::Trunc => f("rt_trunc", &[F64], Some(I64), true, rt::rt_trunc as *const u8),
        Rt::RandomInt => f("rt_random_int", &[I64, I64], Some(I64), true, rt::rt_random_int as *const u8),
        Rt::RandomDec => f("rt_random_dec", &[], Some(F64), false, rt::rt_random_dec as *const u8),
        Rt::Time => f("rt_time", &[], Some(F64), false, rt::rt_time as *const u8),
        Rt::Wait => f("rt_wait", &[F64], None, true, rt::rt_wait as *const u8),
        Rt::SqrtChecked => f("rt_sqrt", &[F64], Some(F64), true, rt::rt_sqrt as *const u8),
        Rt::EnterCall => f("rt_enter_call", &[], None, true, rt::rt_enter_call as *const u8),
        Rt::LeaveCall => f("rt_leave_call", &[], None, false, rt::rt_leave_call as *const u8),
    }
}

const ALL_RT: [Rt; 21] = [
    Rt::WriteText(0),
    Rt::WriteInt,
    Rt::WriteDec,
    Rt::WriteBool,
    Rt::Newline,
    Rt::BeginFail,
    Rt::EndFail,
    Rt::Exit,
    Rt::PowInt,
    Rt::PowDec,
    Rt::Round,
    Rt::Floor,
    Rt::Ceiling,
    Rt::Trunc,
    Rt::RandomInt,
    Rt::RandomDec,
    Rt::Time,
    Rt::Wait,
    Rt::SqrtChecked,
    Rt::EnterCall,
    Rt::LeaveCall,
];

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

/// Compiles a MIR module to machine code.
pub fn compile(m: &Module) -> Result<Compiled, String> {
    let mut flags = settings::builder();
    let set = |flags: &mut settings::Builder, k: &str, v: &str| flags.set(k, v).map_err(|e| e.to_string());
    set(&mut flags, "opt_level", "speed")?;
    set(&mut flags, "is_pic", "false")?;
    let isa = cranelift_native::builder().map_err(|e| format!("This computer's processor isn't supported: {e}"))?;
    let isa = isa.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
    builder.symbol("rt_fail", rt::rt_fail as *const u8);
    for r in ALL_RT {
        let f = rt_fn(r);
        builder.symbol(f.name, f.addr);
    }
    let mut jit = JITModule::new(builder);
    let mut decls = Declarations { funcs: Vec::new(), runtime: HashMap::new(), fail: None };
    decls.declare(&mut jit, m)?;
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
    for p in &func.params {
        sig.params.push(AbiParam::new(cl_type(func.locals[p.0 as usize])));
    }
    if let Some(r) = func.ret {
        sig.returns.push(AbiParam::new(cl_type(r)));
    }
    sig
}

struct Declarations {
    funcs: Vec<ClFuncId>,
    runtime: HashMap<&'static str, ClFuncId>,
    fail: Option<ClFuncId>,
}

impl Declarations {
    fn declare(&mut self, jit: &mut JITModule, m: &Module) -> Result<(), String> {
        for (i, func) in m.functions.iter().enumerate() {
            let sig = signature(jit, func);
            let id = jit.declare_function(&format!("huco_f{i}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
            self.funcs.push(id);
        }
        for r in ALL_RT {
            let f = rt_fn(r);
            let mut sig = jit.make_signature();
            sig.params.extend(f.params.iter().map(|t| AbiParam::new(*t)));
            if f.site {
                sig.params.push(AbiParam::new(I64));
            }
            sig.returns.extend(f.ret.map(AbiParam::new));
            let id = jit.declare_function(f.name, Linkage::Import, &sig).map_err(|e| e.to_string())?;
            self.runtime.insert(f.name, id);
        }
        let mut sig = jit.make_signature();
        sig.params.extend([AbiParam::new(I64), AbiParam::new(I64)]);
        self.fail = Some(jit.declare_function("rt_fail", Linkage::Import, &sig).map_err(|e| e.to_string())?);
        Ok(())
    }
}

/// Generates one function.
struct FnGen<'a, 'b> {
    b: FunctionBuilder<'b>,
    jit: &'a mut JITModule,
    decls: &'a Declarations,
    module: &'a Module,
    vars: Vec<Variable>,
    blocks: Vec<ClBlock>,
    refs: HashMap<ClFuncId, FuncRef>,
}

impl<'a, 'b> FnGen<'a, 'b> {
    fn generate(
        jit: &'a mut JITModule,
        func_ir: &'b mut cranelift_codegen::ir::Function,
        fctx: &'b mut FunctionBuilderContext,
        decls: &'a Declarations,
        module: &'a Module,
        func: &Function,
    ) {
        let config = jit.target_config();
        let b = FunctionBuilder::new(func_ir, fctx);
        let mut g = FnGen { b, jit, decls, module, vars: Vec::new(), blocks: Vec::new(), refs: HashMap::new() };
        let entry = g.b.create_block();
        g.b.append_block_params_for_function_params(entry);
        g.b.switch_to_block(entry);
        for &t in &func.locals {
            let var = g.b.declare_var(cl_type(t));
            let zero = match t {
                MTy::Dec => g.b.ins().f64const(0.0),
                _ => g.b.ins().iconst(cl_type(t), 0),
            };
            g.b.def_var(var, zero);
            g.vars.push(var);
        }
        let params: Vec<Value> = g.b.block_params(entry).to_vec();
        for (p, v) in func.params.iter().zip(params) {
            g.b.def_var(g.vars[p.0 as usize], v);
        }
        g.blocks = func.blocks.iter().map(|_| g.b.create_block()).collect();
        g.b.ins().jump(g.blocks[0], &[]);
        for (i, block) in func.blocks.iter().enumerate() {
            g.b.switch_to_block(g.blocks[i]);
            g.block(block);
        }
        g.b.seal_all_blocks();
        g.b.finalize(config);
    }

    fn func_ref(&mut self, id: ClFuncId) -> FuncRef {
        if let Some(r) = self.refs.get(&id) {
            return *r;
        }
        let r = self.jit.declare_func_in_func(id, self.b.func);
        self.refs.insert(id, r);
        r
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
                Inst::Assign(l, rv) => {
                    if let Some(v) = self.rvalue(rv) {
                        self.b.def_var(self.vars[l.0 as usize], v);
                    }
                }
                Inst::Do(rv) => {
                    self.rvalue(rv);
                }
            }
        }
        self.terminator(&block.term);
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
            Terminator::Return(v) => {
                let vals: Vec<Value> = v.iter().map(|o| self.operand(*o)).collect();
                self.b.ins().return_(&vals);
            }
            Terminator::Fail(kind, site) => self.fail_here(*kind, site.0),
            Terminator::Unreachable => {
                self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
            }
        }
    }

    /// Calls `rt_fail`, which never returns.
    fn fail_here(&mut self, kind: FailKind, site: u32) {
        let Some(fail) = self.decls.fail else { return };
        let f = self.func_ref(fail);
        let (k, s) = (self.b.ins().iconst(I64, kind as i64), self.b.ins().iconst(I64, i64::from(site)));
        self.b.ins().call(f, &[k, s]);
        self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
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
                    UnOp::NegDec => self.b.ins().fneg(x),
                    UnOp::AbsDec => self.b.ins().fabs(x),
                    UnOp::SqrtDec => self.b.ins().sqrt(x),
                    UnOp::Not => self.b.ins().bxor_imm_s(x, 1),
                    UnOp::IntToDec => self.b.ins().fcvt_from_sint(F64, x),
                }
            }
            Rvalue::Checked(op, x, y, site) => {
                let (x, y) = (self.operand(*x), self.operand(*y));
                self.checked(*op, x, y, site.0)
            }
            Rvalue::Call(id, args) => {
                let vals: Vec<Value> = args.iter().map(|o| self.operand(*o)).collect();
                let f = self.func_ref(self.decls.funcs[id.0 as usize]);
                let call = self.b.ins().call(f, &vals);
                return self.b.inst_results(call).first().copied();
            }
            Rvalue::Runtime(r, args, site) => return self.runtime(*r, args, site.0),
        })
    }

    fn runtime(&mut self, r: Rt, args: &[Operand], site: u32) -> Option<Value> {
        let f = rt_fn(r);
        let mut vals: Vec<Value> = match r {
            Rt::WriteText(id) => {
                let text = &self.module.texts[id as usize];
                vec![self.b.ins().iconst(I64, text.as_ptr() as i64), self.b.ins().iconst(I64, text.len() as i64)]
            }
            _ => args.iter().map(|o| self.operand(*o)).collect(),
        };
        if f.site {
            vals.push(self.b.ins().iconst(I64, i64::from(site)));
        }
        let fref = self.func_ref(self.decls.runtime[f.name]);
        let call = self.b.ins().call(fref, &vals);
        self.b.inst_results(call).first().copied()
    }

    fn binary(&mut self, op: BinOp, x: Value, y: Value) -> Value {
        match op {
            BinOp::AddDec => self.b.ins().fadd(x, y),
            BinOp::SubDec => self.b.ins().fsub(x, y),
            BinOp::MulDec => self.b.ins().fmul(x, y),
            BinOp::AddWrapInt => self.b.ins().iadd(x, y),
            BinOp::AddOverflowsInt => self.b.ins().sadd_overflow(x, y).1,
            BinOp::Cmp(c, MTy::Dec) => self.b.ins().fcmp(float_cc(c), x, y),
            BinOp::Cmp(c, _) => self.b.ins().icmp(int_cc(c), x, y),
            // `smaller of x and y` gives `x` unless `y` is strictly smaller (and so on).
            BinOp::MinInt | BinOp::MaxInt => {
                let cc = if op == BinOp::MinInt { IntCC::SignedLessThan } else { IntCC::SignedGreaterThan };
                let pick_y = self.b.ins().icmp(cc, y, x);
                self.b.ins().select(pick_y, y, x)
            }
            BinOp::MinDec | BinOp::MaxDec => {
                let cc = if op == BinOp::MinDec { FloatCC::LessThan } else { FloatCC::GreaterThan };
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
            CheckedOp::Quotient | CheckedOp::Remainder => {
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, y, 0);
                self.fail_if(zero, FailKind::DivideByZero, site);
                let is_min = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
                let minus_one = self.b.ins().icmp_imm_s(IntCC::Equal, y, -1);
                let overflow = self.b.ins().band(is_min, minus_one);
                self.fail_if(overflow, FailKind::TooBig, site);
                if op == CheckedOp::Quotient { self.b.ins().sdiv(x, y) } else { self.b.ins().srem(x, y) }
            }
            CheckedOp::DivDec => {
                let zero = self.b.ins().f64const(0.0);
                let is_zero = self.b.ins().fcmp(FloatCC::Equal, y, zero);
                self.fail_if(is_zero, FailKind::DivideByZero, site);
                self.b.ins().fdiv(x, y)
            }
        }
    }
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
