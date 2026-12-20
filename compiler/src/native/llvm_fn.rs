//! One MIR function as LLVM IR text. This follows `codegen.rs` rule for rule (the
//! ownership of boxes, failures, `changing` inputs, call depth), so a program
//! built with `huco build` behaves exactly like `huco run --native`.
//!
//! Every local lives in a stack slot; LLVM's optimizer turns them into registers.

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

/// The LLVM type of a runtime parameter or result.
fn rt_type(t: Type) -> &'static str {
    match t {
        types::F64 => "double",
        types::I8 => "i8",
        _ => "i64",
    }
}

/// Emits one function.
pub(super) struct FnEmit<'a> {
    pub(super) module: &'a Module,
    pub(super) func: &'a Function,
    pub(super) rt: &'a RtIndex,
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
}

impl<'a> FnEmit<'a> {
    /// The whole function as LLVM IR.
    pub(super) fn emit(module: &'a Module, func: &'a Function, index: usize, rt: &'a RtIndex) -> String {
        let mut e = FnEmit {
            module,
            func,
            rt,
            allocas: String::new(),
            body: String::new(),
            next: 0,
            by_ref: Vec::new(),
            borrowed: Vec::new(),
            unwind: "propagate".into(),
            array_len: 0,
        };
        let params = e.entry();
        for (i, block) in func.blocks.iter().enumerate() {
            e.label(&format!("b{i}"));
            e.unwind = block.on_fail.map_or_else(|| "propagate".into(), |h| format!("b{}", h.0));
            e.block(block);
        }
        e.leave();
        if e.array_len > 0 {
            let _ = writeln!(e.allocas, "  %arr = alloca [{} x i64], align 8", e.array_len);
        }
        let ret = func.ret.map_or("void", lt);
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
        if t == MTy::Dec {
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
        match self.func.ret {
            Some(t) => {
                let r = self.val(&format!("load {}, ptr %ret", lt(t)));
                self.line(&format!("ret {} {r}", lt(t)));
            }
            None => self.line("ret void"),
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
        let index = self.rt.index.get(name).copied().unwrap_or(0);
        let len = self.rt.len;
        let fp = self.val(&format!("load ptr, ptr getelementptr inbounds ([{len} x ptr], ptr @rt, i64 0, i64 {index})"));
        let args: Vec<String> = args.iter().map(|(t, v)| format!("{t} {v}")).collect();
        let args = args.join(", ");
        match ret {
            Some(t) => Some(self.val(&format!("call {t} {fp}({args})"))),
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

    /// Goes to the failure target if a failure is on its way to a `try` handler.
    fn check_failing(&mut self) {
        let f = self.val("load i8, ptr @huco_failing");
        let c = self.val(&format!("icmp ne i8 {f}, 0"));
        let cont = self.new_label();
        let unwind = self.unwind.clone();
        self.line(&format!("br i1 {c}, label %{unwind}, label %{cont}"));
        self.label(&cont);
    }

    /// Goes to the failure target after a failure was reported, or stops: without
    /// a `try` the runtime has already ended the program.
    fn after_failure(&mut self) {
        if self.module.catches {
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
        self.line(&format!("br i1 {cond}, label %{bad}, label %{ok}"));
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
                    if self.module.catches {
                        self.check_failing();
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
        if is_val {
            let old = self.load_local(l);
            self.drop_val(&old);
        }
        self.store_local(l, &new);
    }

    fn drop_local(&mut self, l: usize) {
        if self.func.locals[l] != MTy::Val {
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
        let args = vals.join(", ");
        let result = match callee.ret {
            Some(t) => Some(self.val(&format!("call {} @huco_f{id}({args})", lt(t)))),
            None => {
                self.line(&format!("call void @huco_f{id}({args})"));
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
            Rt::LeaveCall => {
                self.leave_call();
                return None;
            }
            _ => {}
        }
        let vals: Vec<String> = args.iter().map(|o| self.operand(*o)).collect();
        let (result, can_fail) = self.call_rt(r, vals, items, site);
        if can_fail && self.module.catches {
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

    /// Counts a phrase call and records its site, failing if calls go too deep.
    fn enter_call(&mut self, site: u32) {
        let depth = self.val("load i64, ptr @huco_call_depth");
        let deep = self.val(&format!("icmp sge i64 {depth}, {MAX_CALL_DEPTH}"));
        let (too_deep, ok) = (self.new_label(), self.new_label());
        self.line(&format!("br i1 {deep}, label %{too_deep}, label %{ok}"));
        self.label(&too_deep);
        self.call_rt(Rt::EnterCall, Vec::new(), &[], site);
        self.after_failure();
        self.label(&ok);
        let slot = self.val(&format!("getelementptr inbounds i64, ptr @huco_call_sites, i64 {depth}"));
        self.line(&format!("store i64 {site}, ptr {slot}"));
        let deeper = self.val(&format!("add i64 {depth}, 1"));
        self.line(&format!("store i64 {deeper}, ptr @huco_call_depth"));
    }

    fn leave_call(&mut self) {
        let depth = self.val("load i64, ptr @huco_call_depth");
        let shallower = self.val(&format!("sub i64 {depth}, 1"));
        self.line(&format!("store i64 {shallower}, ptr @huco_call_depth"));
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
