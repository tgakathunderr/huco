//! Arithmetic and comparisons on machine values, as LLVM IR (see `llvm_fn`).
//! Booleans are `i8` 0 or 1, as in the runtime and `codegen.rs`.

use super::llvm_fn::FnEmit;
use super::mir::{BinOp, CheckedOp, Cmp, FailKind, MTy, UnOp};

fn int_pred(c: Cmp) -> &'static str {
    match c {
        Cmp::Eq => "eq",
        Cmp::Ne => "ne",
        Cmp::Lt => "slt",
        Cmp::Gt => "sgt",
        Cmp::Le => "sle",
        Cmp::Ge => "sge",
    }
}

/// Ordered comparisons, except "not equal", which is true for NaN: as Cranelift's.
fn float_pred(c: Cmp) -> &'static str {
    match c {
        Cmp::Eq => "oeq",
        Cmp::Ne => "une",
        Cmp::Lt => "olt",
        Cmp::Gt => "ogt",
        Cmp::Le => "ole",
        Cmp::Ge => "oge",
    }
}

impl FnEmit<'_> {
    /// An `i1` as a Boolean.
    fn flag(&mut self, bit: &str) -> String {
        self.val(&format!("zext i1 {bit} to i8"))
    }

    pub(super) fn binary(&mut self, op: BinOp, x: &str, y: &str) -> String {
        match op {
            BinOp::AddDec => self.val(&format!("fadd double {x}, {y}")),
            BinOp::SubDec => self.val(&format!("fsub double {x}, {y}")),
            BinOp::MulDec => self.val(&format!("fmul double {x}, {y}")),
            BinOp::AddSingle => self.val(&format!("fadd float {x}, {y}")),
            BinOp::SubSingle => self.val(&format!("fsub float {x}, {y}")),
            BinOp::MulSingle => self.val(&format!("fmul float {x}, {y}")),
            BinOp::AddWrapInt => self.val(&format!("add i64 {x}, {y}")),
            BinOp::AddOverflowsInt => {
                let (_, of) = self.with_overflow("sadd", x, y);
                self.flag(&of)
            }
            BinOp::Cmp(c, t @ (MTy::Dec | MTy::Single)) => {
                let ty = super::llvm::lt(t);
                let bit = self.val(&format!("fcmp {} {ty} {x}, {y}", float_pred(c)));
                self.flag(&bit)
            }
            BinOp::Cmp(c, t) => {
                let ty = super::llvm::lt(t);
                let bit = self.val(&format!("icmp {} {ty} {x}, {y}", int_pred(c)));
                self.flag(&bit)
            }
            // `smaller of x and y` gives `x` unless `y` is strictly smaller (and so on).
            BinOp::MinInt | BinOp::MaxInt => {
                let pred = if op == BinOp::MinInt { "slt" } else { "sgt" };
                let pick_y = self.val(&format!("icmp {pred} i64 {y}, {x}"));
                self.val(&format!("select i1 {pick_y}, i64 {y}, i64 {x}"))
            }
            BinOp::MinDec | BinOp::MaxDec | BinOp::MinSingle | BinOp::MaxSingle => {
                let pred = if matches!(op, BinOp::MinDec | BinOp::MinSingle) { "olt" } else { "ogt" };
                let ty = if matches!(op, BinOp::MinDec | BinOp::MaxDec) { "double" } else { "float" };
                let pick_y = self.val(&format!("fcmp {pred} {ty} {y}, {x}"));
                self.val(&format!("select i1 {pick_y}, {ty} {y}, {ty} {x}"))
            }
        }
    }

    pub(super) fn unary(&mut self, op: UnOp, x: &str) -> String {
        match op {
            UnOp::NegDec => self.val(&format!("fneg double {x}")),
            UnOp::AbsDec => self.val(&format!("call double @llvm.fabs.f64(double {x})")),
            UnOp::Not => self.val(&format!("xor i8 {x}, 1")),
            UnOp::IntToDec => self.val(&format!("sitofp i64 {x} to double")),
            UnOp::NegSingle => self.val(&format!("fneg float {x}")),
            UnOp::AbsSingle => self.val(&format!("call float @llvm.fabs.f32(float {x})")),
            UnOp::IntToSingle => self.val(&format!("sitofp i64 {x} to float")),
            UnOp::DecToSingle => self.val(&format!("fptrunc double {x} to float")),
            UnOp::SingleToDec => self.val(&format!("fpext float {x} to double")),
        }
    }

    /// `llvm.<op>.with.overflow.i64`: the result and whether it overflowed (`i1`).
    fn with_overflow(&mut self, op: &str, x: &str, y: &str) -> (String, String) {
        let pair = self.val(&format!("call {{i64, i1}} @llvm.{op}.with.overflow.i64(i64 {x}, i64 {y})"));
        let v = self.val(&format!("extractvalue {{i64, i1}} {pair}, 0"));
        let of = self.val(&format!("extractvalue {{i64, i1}} {pair}, 1"));
        (v, of)
    }

    pub(super) fn checked(&mut self, op: CheckedOp, x: &str, y: &str, site: u32) -> String {
        match op {
            CheckedOp::AddInt | CheckedOp::SubInt | CheckedOp::MulInt => {
                let name = match op {
                    CheckedOp::AddInt => "sadd",
                    CheckedOp::SubInt => "ssub",
                    _ => "smul",
                };
                let (v, of) = self.with_overflow(name, x, y);
                self.fail_if(&of, FailKind::TooBig, site);
                v
            }
            CheckedOp::NegInt => {
                let (v, of) = self.with_overflow("ssub", "0", x);
                self.fail_if(&of, FailKind::TooBig, site);
                v
            }
            CheckedOp::AbsInt => {
                let is_min = self.val(&format!("icmp eq i64 {x}, {}", i64::MIN));
                self.fail_if(&is_min, FailKind::TooBig, site);
                let neg = self.val(&format!("sub i64 0, {x}"));
                let negative = self.val(&format!("icmp slt i64 {x}, 0"));
                self.val(&format!("select i1 {negative}, i64 {neg}, i64 {x}"))
            }
            CheckedOp::Quotient | CheckedOp::Remainder => {
                let zero = self.val(&format!("icmp eq i64 {y}, 0"));
                self.fail_if(&zero, FailKind::DivideByZero, site);
                let is_min = self.val(&format!("icmp eq i64 {x}, {}", i64::MIN));
                let minus_one = self.val(&format!("icmp eq i64 {y}, -1"));
                let overflow = self.val(&format!("and i1 {is_min}, {minus_one}"));
                self.fail_if(&overflow, FailKind::TooBig, site);
                let inst = if op == CheckedOp::Quotient { "sdiv" } else { "srem" };
                self.val(&format!("{inst} i64 {x}, {y}"))
            }
            CheckedOp::DivDec | CheckedOp::DivSingle => {
                let ty = if op == CheckedOp::DivDec { "double" } else { "float" };
                let zero = self.val(&format!("fcmp oeq {ty} {y}, 0.0"));
                self.fail_if(&zero, FailKind::DivideByZero, site);
                self.val(&format!("fdiv {ty} {x}, {y}"))
            }
        }
    }
}
