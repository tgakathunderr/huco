//! One MIR function as LLVM IR text. This follows `codegen.rs` rule for rule (the
//! ownership of boxes, failures, `changing` inputs, call depth), so a program
//! built with `huco build` behaves exactly like `huco run --native`.
//!
//! Every local lives in a stack slot; LLVM's optimizer turns them into registers.
//!
//! Unlike the JIT, a phrase here keeps its call bookkeeping in registers: it takes
//! its call depth and call site as two hidden first parameters, and in a program
//! that catches failures it gives back, beside its value, whether it failed. So a
//! phrase call touches no global memory, and LLVM can inline and specialize calls.

use std::collections::HashMap;
use std::fmt::Write as _;

use cranelift_codegen::ir::{types, Type};

use super::codegen::written_locals;
use super::codegen_rt::rt_fn;
use super::llvm::{dec, lt};
use super::mir::{Arg, Block, FailKind, Function, Inst, MTy, Module, Operand, Rt, Rvalue, Terminator};
use crate::interp::MAX_CALL_DEPTH;

/// Where the runtime's functions sit in the program's table (`@rt`).
pub(super) struct RtIndex {
    pub index: HashMap<&'static str, usize>,
    pub len: usize,
}

/// What every function of the program needs to know about the others.
pub(super) struct Shared {
    pub rt: RtIndex,
    /// For each phrase: can it run while a failure would be caught (`llvm_catch`)?
    pub catching: Vec<bool>,
}

/// What a phrase gives back: its value and, where failures can be caught, whether
/// it failed (`i1`).
pub(super) fn ret_type(catching: bool, func: &Function) -> String {
    match (func.ret, catching) {
        (Some(t), true) => format!("{{{}, i1}}", lt(t)),
        (None, true) => "i1".into(),
        (Some(t), false) => lt(t).into(),
        (None, false) => "void".into(),
    }
}

/// The LLVM type of a runtime parameter or result.
fn rt_type(t: Type) -> &'static str {
    match t {
        types::F64 => "double",
        types::F32 => "float",
        types::I8 => "i8",
        _ => "i64",
    }
}

/// Emits one function.
pub(super) struct FnEmit<'a> {
    pub(super) module: &'a Module,
    pub(super) func: &'a Function,
    shared: &'a Shared,
    /// Can this phrase run while a failure would be caught?
    catching: bool,
    /// Is the current block inside one of this phrase's own `try` regions?
    in_try: bool,
    /// Did the last phrase called give back whether it failed?
    callee_catching: bool,
    /// Stack slots, put at the start of the function.
    allocas: String,
    /// The body, block by block.
    pub(super) body: String,
    next: usize,
    /// For each `changing` input: its local and the parameter holding its address.
    by_ref: Vec<(usize, String)>,
    /// Boxed inputs the phrase only borrows (never changes), so never drops.
    borrowed: Vec<usize>,
    /// Where a failure in the current block goes.
    unwind: String,
    /// The size of the array runtime calls take their items in.
    array_len: usize,
    /// The site of the phrase call being made (from its `EnterCall`).
    call_site: u32,
}

impl<'a> FnEmit<'a> {
    /// The whole function as LLVM IR.
    pub(super) fn emit(module: &'a Module, func: &'a Function, index: usize, shared: &'a Shared) -> String {
        let mut e = FnEmit {
            module,
            func,
            shared,
            catching: shared.catching[index],
            in_try: false,
            callee_catching: false,
            allocas: String::new(),
            body: String::new(),
            next: 0,
            by_ref: Vec::new(),
            borrowed: Vec::new(),
            unwind: "propagate".into(),
            array_len: 0,
            call_site: 0,
        };
        let params = e.entry();
        for (i, block) in func.blocks.iter().enumerate() {
            e.label(&format!("b{i}"));
            e.unwind = block.on_fail.map_or_else(|| "propagate".into(), |h| format!("b{}", h.0));
            e.in_try = block.on_fail.is_some();
            e.block(block);
        }
        e.leave();
        if e.array_len > 0 {
            let _ = writeln!(e.allocas, "  %arr = alloca [{} x i64], align 8", e.array_len);
        }
        let ret = ret_type(e.catching, func);
        let params = if params.is_empty() { "i64 %depth, i64 %site".to_string() } else { format!("i64 %depth, i64 %site, {params}") };
        format!("define internal {ret} @huco_f{index}({params}) {{\nentry:\n{}{}}}\n", e.allocas, e.body)
    }

    // ----- text -----

    pub(super) fn fresh(&mut self) -> String {
        self.next += 1;
        format!("%t{}", self.next)
    }

    pub(super) fn line(&mut self, text: &str) {
        let _ = writeln!(self.body, "  {text}");
    }

    /// A new value: `%tN = <expr>`.
    pub(super) fn val(&mut self, expr: &str) -> String {
        let v = self.fresh();
        self.line(&format!("{v} = {expr}"));
        v
    }

    pub(super) fn label(&mut self, name: &str) {
        let _ = writeln!(self.body, "{name}:");
    }

    pub(super) fn new_label(&mut self) -> String {
        self.next += 1;
        format!("h{}", self.next)
    }

    fn local_ty(&self, l: usize) -> &'static str {
        lt(self.func.locals[l])
    }

    fn load_local(&mut self, l: usize) -> String {
        let t = self.local_ty(l);
        self.val(&format!("load {t}, ptr %l{l}"))
    }

    fn store_local(&mut self, l: usize, v: &str) {
        let t = self.local_ty(l);
        self.line(&format!("store {t} {v}, ptr %l{l}"));
    }

    fn zero(t: MTy) -> &'static str {
        if matches!(t, MTy::Dec | MTy::Single) {
            "0.0"
        } else {
            "0"
        }
    }

    // ----- entry and exit -----

    /// Declares the locals, takes in the inputs and jumps to the first block. Gives
    /// the parameter list.
    fn entry(&mut self) -> String {
        for (i, &t) in self.func.locals.iter().enumerate() {
            let _ = writeln!(self.allocas, "  %l{i} = alloca {}, align 8", lt(t));
            let _ = writeln!(self.allocas, "  store {} {}, ptr %l{i}", lt(t), Self::zero(t));
        }
        if let Some(r) = self.func.ret {
            let _ = writeln!(self.allocas, "  %ret = alloca {}, align 8", lt(r));
        }
        if self.module.catches {
            // Whether this phrase is failing, and whether the last phrase it called failed.
            self.allocas.push_str("  %failed = alloca i1\n  store i1 false, ptr %failed\n");
            self.allocas.push_str("  %called_failed = alloca i1\n  store i1 false, ptr %called_failed\n");
        }
        let written = written_locals(self.func);
        let mut params = Vec::new();
        for (i, p) in self.func.params.iter().enumerate() {
            let local = p.0 as usize;
            let t = self.func.locals[local];
            let name = format!("%p{i}");
            if self.func.changing.get(i).copied().unwrap_or(false) {
                params.push(format!("ptr {name}"));
                let v = self.val(&format!("load {}, ptr {name}", lt(t)));
                self.store_local(local, &v);
                self.by_ref.push((local, name));
                continue;
            }
            params.push(format!("{} {name}", lt(t)));
            if t == MTy::Val && written[local] {
                let v = self.clone_val(&name);
                self.store_local(local, &v);
            } else {
                if t == MTy::Val {
                    self.borrowed.push(local);
                }
                self.store_local(local, &name);
            }
        }
        self.borrowed.extend(self.func.borrows.iter().map(|l| l.0 as usize));
        self.line("br label %b0");
        params.join(", ")
    }

    /// The block a failure leaves the phrase through, and the exit block (writes
    /// back `changing` inputs, drops boxes, returns).
    fn leave(&mut self) {
        self.label("propagate");
        if let Some(t) = self.func.ret {
            self.line(&format!("store {} {}, ptr %ret", lt(t), Self::zero(t)));
        }
        if self.catching {
            self.line("store i1 true, ptr %failed");
        }
        self.line("br label %exit");
        self.label("exit");
        for (local, ptr) in self.by_ref.clone() {
            let v = self.load_local(local);
            let t = self.local_ty(local);
            self.line(&format!("store {t} {v}, ptr {ptr}"));
            self.store_local(local, Self::zero(self.func.locals[local]));
        }
        for (i, &t) in self.func.locals.iter().enumerate() {
            if t == MTy::Val && !self.borrowed.contains(&i) {
                let v = self.load_local(i);
                self.drop_val(&v);
            }
        }
        let value = self.func.ret.map(|t| self.val(&format!("load {}, ptr %ret", lt(t))));
        if !self.catching {
            match (value, self.func.ret) {
                (Some(r), Some(t)) => self.line(&format!("ret {} {r}", lt(t))),
                _ => self.line("ret void"),
            }
            return;
        }
        let failed = self.val("load i1, ptr %failed");
        match (value, self.func.ret) {
            (Some(r), Some(t)) => {
                let ty = ret_type(true, self.func);
                let pair = self.val(&format!("insertvalue {ty} poison, {} {r}, 0", lt(t)));
                let pair = self.val(&format!("insertvalue {ty} {pair}, i1 {failed}, 1"));
                self.line(&format!("ret {ty} {pair}"));
            }
            _ => self.line(&format!("ret i1 {failed}")),
        }
    }

    fn owns(&self, l: usize) -> bool {
        !self.borrowed.contains(&l) && !self.by_ref.iter().any(|(r, _)| *r == l)
    }

    fn is_val(&self, o: Operand) -> bool {
        matches!(o, Operand::Local(l) if self.func.locals[l.0 as usize] == MTy::Val)
    }

    // ----- the runtime -----

    /// Calls a runtime function by name through the table; gives its result.
    pub(super) fn call_named(&mut self, name: &str, args: &[(&str, String)], ret: Option<&str>) -> Option<String> {
        let index = self.shared.rt.index.get(name).copied().unwrap_or(0);
        let len = self.shared.rt.len;
        let fp = self.val(&format!("load ptr, ptr getelementptr inbounds ([{len} x ptr], ptr @rt, i64 0, i64 {index})"));
        // 8-bit values are widened by the caller, as the platforms' C ABIs ask
        // (see `rt_param` in codegen.rs).
        let args: Vec<String> = args.iter().map(|(t, v)| if *t == "i8" { format!("i8 zeroext {v}") } else { format!("{t} {v}") }).collect();
        let args = args.join(", ");
        match ret {
            Some(t) => Some(self.val(&format!("call {} {fp}({args})", if t == "i8" { "zeroext i8" } else { t }))),
            None => {
                self.line(&format!("call void {fp}({args})"));
                None
            }
        }
    }

    pub(super) fn clone_val(&mut self, v: &str) -> String {
        self.call_named("rt_clone", &[("i64", v.to_string())], Some("i64")).unwrap_or_else(|| v.to_string())
    }

    /// Drops a box unless it is 0.
    pub(super) fn drop_val(&mut self, v: &str) {
        let (drop, cont) = (self.new_label(), self.new_label());
        let c = self.val(&format!("icmp ne i64 {v}, 0"));
        self.line(&format!("br i1 {c}, label %{drop}, label %{cont}"));
        self.label(&drop);
        self.call_named("rt_drop", &[("i64", v.to_string())], None);
        self.line(&format!("br label %{cont}"));
        self.label(&cont);
    }

    /// Can a failure here be caught? If not, the runtime ends the program when it
    /// reports one, and the code after it is never reached.
    fn catches_here(&self) -> bool {
        self.catching || self.in_try
    }

    /// Goes to the failure target if a failure is on its way to a `try` handler.
    fn check_failing(&mut self) {
        let f = self.val("load i8, ptr @huco_failing");
        let c = self.val(&format!("icmp ne i8 {f}, 0"));
        let cont = self.new_label();
        let unwind = self.unwind.clone();
        self.line(&format!("br i1 {c}, label %{unwind}, label %{cont}, !prof !0"));
        self.label(&cont);
    }

    /// Goes to the failure target after a failure was reported, or stops: without
    /// a `try` the runtime has already ended the program.
    fn after_failure(&mut self) {
        if self.catches_here() {
            let unwind = self.unwind.clone();
            self.line(&format!("br label %{unwind}"));
        } else {
            self.line("call void @llvm.trap()");
            self.line("unreachable");
        }
    }

    /// Calls `rt_fail`, then goes to the failure target.
    pub(super) fn fail_here(&mut self, kind: FailKind, site: u32) {
        self.call_rt(Rt::Fail(kind), Vec::new(), &[], site);
        self.after_failure();
    }

    /// Fails if the `i1` value `cond` is true, then carries on.
    pub(super) fn fail_if(&mut self, cond: &str, kind: FailKind, site: u32) {
        let (bad, ok) = (self.new_label(), self.new_label());
        self.line(&format!("br i1 {cond}, label %{bad}, label %{ok}, !prof !0"));
        self.label(&bad);
        self.fail_here(kind, site);
        self.label(&ok);
    }

    pub(super) fn operand(&mut self, o: Operand) -> String {
        match o {
            Operand::Local(l) => self.load_local(l.0 as usize),
            Operand::Int(i) => i.to_string(),
            Operand::Dec(d) => dec(d),
            Operand::Bool(v) => u8::from(v).to_string(),
        }
    }

    pub(super) fn operand_ty(&self, o: Operand) -> &'static str {
        match o {
            Operand::Local(l) => self.local_ty(l.0 as usize),
            Operand::Int(_) => "i64",
            Operand::Dec(_) => "double",
            Operand::Bool(_) => "i8",
        }
    }

    // ----- instructions -----

    fn block(&mut self, block: &Block) {
        for inst in &block.insts {
            match inst {
                Inst::Assign(l, rv) => self.assign(l.0 as usize, rv),
                Inst::Do(rv) => {
                    self.rvalue(rv);
                }
                Inst::Drop(l) => self.drop_local(l.0 as usize),
                Inst::StoreField(fields, pos, t, value) => {
                    let at = self.field_address(*fields, *pos);
                    let v = self.operand(*value);
                    self.line(&format!("store {} {v}, ptr {at}", lt(*t)));
                }
                Inst::UnwindIfFailing => {
                    if self.callee_catching {
                        let failed = self.val("load i1, ptr %called_failed");
                        let cont = self.new_label();
                        let unwind = self.unwind.clone();
                        self.line(&format!("br i1 {failed}, label %{unwind}, label %{cont}, !prof !0"));
                        self.label(&cont);
                    }
                }
            }
        }
        self.terminator(&block.term);
    }

    /// The address of a field's payload, from a pointer to a record's fields.
    pub(super) fn field_address(&mut self, fields: Operand, pos: u32) -> String {
        let base = self.operand(fields);
        let p = self.val(&format!("inttoptr i64 {base} to ptr"));
        let offset = super::codegen::field_offset(pos);
        self.val(&format!("getelementptr inbounds i8, ptr {p}, i64 {offset}"))
    }

    fn assign(&mut self, l: usize, rv: &Rvalue) {
        let is_val = self.func.locals[l] == MTy::Val;
        let new = match rv {
            Rvalue::Use(o) if is_val && self.is_val(*o) => {
                let v = self.operand(*o);
                Some(self.clone_val(&v))
            }
            _ => self.rvalue(rv),
        };
        let Some(new) = new else { return };
        if is_val && self.owns(l) {
            let old = self.load_local(l);
            self.drop_val(&old);
        }
        self.store_local(l, &new);
    }

    fn drop_local(&mut self, l: usize) {
        if self.func.locals[l] != MTy::Val || !self.owns(l) {
            return;
        }
        let v = self.load_local(l);
        self.drop_val(&v);
        self.store_local(l, "0");
    }

    fn terminator(&mut self, term: &Terminator) {
        match term {
            Terminator::Jump(t) => self.line(&format!("br label %b{}", t.0)),
            Terminator::Branch(c, yes, no) => {
                let c = self.operand(*c);
                let c = self.val(&format!("icmp ne i8 {c}, 0"));
                self.line(&format!("br i1 {c}, label %b{}, label %b{}", yes.0, no.0));
            }
            Terminator::Return(v) => self.return_(*v),
            Terminator::Unwind => {
                let unwind = self.unwind.clone();
                self.line(&format!("br label %{unwind}"));
            }
            Terminator::Unreachable => {
                self.line("call void @llvm.trap()");
                self.line("unreachable");
            }
        }
    }

    /// Returns through the exit block; the caller owns a returned box. A box the
    /// phrase owns is handed over; one it only borrows is copied.
    fn return_(&mut self, v: Option<Operand>) {
        if let Some(t) = self.func.ret {
            let value = match v {
                Some(Operand::Local(l)) if self.is_val(Operand::Local(l)) && self.owns(l.0 as usize) => {
                    let x = self.load_local(l.0 as usize);
                    self.store_local(l.0 as usize, "0");
                    x
                }
                Some(o) if self.is_val(o) => {
                    let x = self.operand(o);
                    self.clone_val(&x)
                }
                Some(o) => self.operand(o),
                None => Self::zero(t).to_string(),
            };
            self.line(&format!("store {} {value}, ptr %ret", lt(t)));
        }
        self.line("br label %exit");
    }

    fn rvalue(&mut self, rv: &Rvalue) -> Option<String> {
        Some(match rv {
            Rvalue::Use(o) => self.operand(*o),
            Rvalue::Binary(op, x, y) => {
                let (x, y) = (self.operand(*x), self.operand(*y));
                self.binary(*op, &x, &y)
            }
            Rvalue::Unary(op, x) => {
                let x = self.operand(*x);
                self.unary(*op, &x)
            }
            Rvalue::Checked(op, x, y, site) => {
                let (x, y) = (self.operand(*x), self.operand(*y));
                self.checked(*op, &x, &y, site.0)
            }
            Rvalue::Call(id, args) => return self.call(id.0 as usize, args),
            Rvalue::Runtime(r, args, site) => return self.runtime(*r, args, &[], site.0),
            Rvalue::RuntimeArray(r, args, items, site) => return self.runtime(*r, args, items, site.0),
            Rvalue::StackBuffer(words) => {
                self.next += 1;
                let buffer = format!("%buf{}", self.next);
                let _ = writeln!(self.allocas, "  {buffer} = alloca [{words} x i64], align 8");
                self.val(&format!("ptrtoint ptr {buffer} to i64"))
            }
            Rvalue::LoadWord(buffer, index) => {
                let (base, index) = (self.operand(*buffer), self.operand(*index));
                let p = self.val(&format!("inttoptr i64 {base} to ptr"));
                let at = self.val(&format!("getelementptr inbounds i64, ptr {p}, i64 {index}"));
                self.val(&format!("load i64, ptr {at}"))
            }
            Rvalue::LoadField(fields, pos, t) => {
                let at = self.field_address(*fields, *pos);
                self.val(&format!("load {}, ptr {at}", lt(*t)))
            }
        })
    }

    /// Calls a phrase. `changing` inputs go through stack slots and are read back after.
    fn call(&mut self, id: usize, args: &[Arg]) -> Option<String> {
        let mut vals = Vec::with_capacity(args.len());
        let mut slots = Vec::new();
        // A phrase borrows its boxed inputs. When a `changing` input could change the
        // same box during the call, it borrows a copy instead, released after.
        let any_by_ref = args.iter().any(|a| matches!(a, Arg::ByRef(_)));
        let mut copies = Vec::new();
        for arg in args {
            match *arg {
                Arg::Value(o) => {
                    let t = self.operand_ty(o);
                    let mut v = self.operand(o);
                    if any_by_ref && self.is_val(o) {
                        v = self.clone_val(&v);
                        copies.push(v.clone());
                    }
                    vals.push(format!("{t} {v}"));
                }
                Arg::ByRef(l) => {
                    let l = l.0 as usize;
                    let slot = format!("%s{}", self.next + 1);
                    self.next += 1;
                    let _ = writeln!(self.allocas, "  {slot} = alloca i64, align 8");
                    let v = self.load_local(l);
                    let t = self.local_ty(l);
                    self.line(&format!("store {t} {v}, ptr {slot}"));
                    vals.push(format!("ptr {slot}"));
                    slots.push((l, slot));
                }
            }
        }
        let callee = &self.module.functions[id];
        let callee_catching = self.shared.catching[id];
        self.callee_catching = callee_catching;
        let ret = ret_type(callee_catching, callee);
        let deeper = self.val("add i64 %depth, 1");
        let mut all = vec![format!("i64 {deeper}"), format!("i64 {}", self.call_site)];
        all.extend(vals);
        let args = all.join(", ");
        let result = match (callee.ret, callee_catching) {
            (_, false) if ret == "void" => {
                self.line(&format!("call void @huco_f{id}({args})"));
                None
            }
            (_, false) => Some(self.val(&format!("call {ret} @huco_f{id}({args})"))),
            (Some(_), true) => {
                let pair = self.val(&format!("call {ret} @huco_f{id}({args})"));
                let failed = self.val(&format!("extractvalue {ret} {pair}, 1"));
                self.line(&format!("store i1 {failed}, ptr %called_failed"));
                Some(self.val(&format!("extractvalue {ret} {pair}, 0")))
            }
            (None, true) => {
                let failed = self.val(&format!("call i1 @huco_f{id}({args})"));
                self.line(&format!("store i1 {failed}, ptr %called_failed"));
                None
            }
        };
        for (l, slot) in slots {
            let t = self.local_ty(l);
            let v = self.val(&format!("load {t}, ptr {slot}"));
            self.store_local(l, &v);
        }
        for copy in copies {
            self.drop_val(&copy);
        }
        result
    }

    /// Calls a runtime function; afterwards, a failure it reported goes to its target.
    fn runtime(&mut self, r: Rt, args: &[Operand], items: &[Operand], site: u32) -> Option<String> {
        match r {
            Rt::EnterCall => {
                self.enter_call(site);
                return None;
            }
            Rt::LeaveCall => return None,
            Rt::SqrtChecked => {
                let x = self.operand(args[0]);
                return Some(self.sqrt(&x, site));
            }
            Rt::FailNoValue(id) => {
                // Reported at this phrase's call site, which it was given.
                self.call_named("rt_fail_text", &[("i64", id.to_string()), ("i64", "%site".into())], None);
                if self.catches_here() {
                    self.check_failing();
                }
                return None;
            }
            _ => {}
        }
        let vals: Vec<String> = args.iter().map(|o| self.operand(*o)).collect();
        let (result, can_fail) = self.call_rt(r, vals, items, site);
        if can_fail && self.catches_here() {
            self.check_failing();
        }
        result
    }

    /// Calls a runtime function. Gives its result and whether it can fail.
    fn call_rt(&mut self, r: Rt, args: Vec<String>, items: &[Operand], site: u32) -> (Option<String>, bool) {
        let f = rt_fn(r);
        let mut vals: Vec<(&str, String)> = f.consts.iter().map(|c| ("i64", c.to_string())).collect();
        vals.extend(f.params.iter().zip(args).map(|(&t, v)| (rt_type(t), v)));
        if f.array {
            let (ptr, len) = self.array(items);
            vals.extend([("i64", ptr), ("i64", len)]);
        }
        if f.site {
            vals.push(("i64", site.to_string()));
        }
        (self.call_named(f.name, &vals, f.ret.map(rt_type)), f.site)
    }

    /// Fails if a phrase call would go deeper than allowed, and remembers the call's
    /// site for the call that follows.
    fn enter_call(&mut self, site: u32) {
        self.call_site = site;
        let deep = self.val(&format!("icmp sge i64 %depth, {MAX_CALL_DEPTH}"));
        let (too_deep, ok) = (self.new_label(), self.new_label());
        self.line(&format!("br i1 {deep}, label %{too_deep}, label %{ok}, !prof !0"));
        self.label(&too_deep);
        self.call_rt(Rt::EnterCall, Vec::new(), &[], site);
        self.after_failure();
        self.label(&ok);
    }

    /// `square root of x`: the runtime only reports a negative number. (NaN is not
    /// less than 0, so it gives NaN, as the runtime's `sqrt` does.)
    fn sqrt(&mut self, x: &str, site: u32) -> String {
        let negative = self.val(&format!("fcmp olt double {x}, 0.0"));
        let (bad, ok) = (self.new_label(), self.new_label());
        self.line(&format!("br i1 {negative}, label %{bad}, label %{ok}, !prof !0"));
        self.label(&bad);
        self.call_rt(Rt::SqrtChecked, vec![x.to_string()], &[], site);
        self.after_failure();
        self.label(&ok);
        self.val(&format!("call double @llvm.sqrt.f64(double {x})"))
    }

    /// Puts values in the function's array for the runtime: (address, length).
    fn array(&mut self, items: &[Operand]) -> (String, String) {
        if items.is_empty() {
            return ("0".into(), "0".into());
        }
        self.array_len = self.array_len.max(items.len());
        for (i, o) in items.iter().enumerate() {
            let t = self.operand_ty(*o);
            let mut v = self.operand(*o);
            if t == "i8" {
                v = self.val(&format!("zext i8 {v} to i64"));
            }
            let t = if t == "i8" { "i64" } else { t };
            let at = self.val(&format!("getelementptr inbounds i64, ptr %arr, i64 {i}"));
            self.line(&format!("store {t} {v}, ptr {at}"));
        }
        let ptr = self.val("ptrtoint ptr %arr to i64");
        (ptr, items.len().to_string())
    }
}
