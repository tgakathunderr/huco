//! MIR: HUCO's mid-level IR (research §6). Typed three-address code over
//! numbered locals, with explicit control flow and explicit failure checks.
//!
//! Every HUCO rule that needs a decision (flexible literals, loops, checked
//! arithmetic, which overload) is settled when lowering to MIR, so code
//! generation is a direct translation.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MTy {
    Int,
    Dec,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Local(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncId(pub u32);

/// A place in the source, for failure messages: an index into `Module::sites`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site(pub u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operand {
    Local(Local),
    Int(i64),
    Dec(f64),
    Bool(bool),
}

/// Operations that cannot fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    AddDec,
    SubDec,
    MulDec,
    /// Compare with the given predicate; both operands have the given type.
    Cmp(Cmp, MTy),
    MinInt,
    MaxInt,
    /// Integer addition known not to overflow (or whose overflow is tested separately).
    AddWrapInt,
    /// Whether an Integer addition would overflow.
    AddOverflowsInt,
    MinDec,
    MaxDec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

/// Operations that fail with a HUCO failure message (spec §4.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckedOp {
    /// Fails with "This number got too big for an Integer."
    AddInt,
    SubInt,
    MulInt,
    NegInt,
    AbsInt,
    /// Fail on a zero divisor, then on overflow.
    Quotient,
    Remainder,
    /// Decimal division: fails on a zero divisor.
    DivDec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    NegDec,
    AbsDec,
    SqrtDec,
    Not,
    IntToDec,
}

/// Runtime functions (src/native/runtime.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rt {
    WriteText(u32),
    WriteInt,
    WriteDec,
    WriteBool,
    Newline,
    /// Starts collecting a failure message; the writes that follow go into it.
    BeginFail,
    /// Ends the program with the collected failure message.
    EndFail,
    /// `end program with code n`.
    Exit,
    PowInt,
    PowDec,
    Round,
    Floor,
    /// `as Integer` on a Decimal: truncates; fails if out of range.
    Trunc,
    Ceiling,
    RandomInt,
    RandomDec,
    Time,
    Wait,
    SqrtChecked,
    /// Enters a phrase call; fails past the call depth limit.
    EnterCall,
    LeaveCall,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    Binary(BinOp, Operand, Operand),
    Unary(UnOp, Operand),
    Checked(CheckedOp, Operand, Operand, Site),
    Call(FuncId, Vec<Operand>),
    /// A runtime function that gives back a value; `Site` is for its failures.
    Runtime(Rt, Vec<Operand>, Site),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    Assign(Local, Rvalue),
    /// A call whose result is not used.
    Do(Rvalue),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    Jump(BlockId),
    Branch(Operand, BlockId, BlockId),
    Return(Option<Operand>),
    /// Fails with a fixed message (e.g. a counting loop's step of 0).
    Fail(FailKind, Site),
    /// After `end program` or `EndFail`: control never gets here.
    Unreachable,
}

/// Fixed failure messages known to the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum FailKind {
    TooBig = 0,
    DivideByZero = 1,
    ZeroStep = 2,
    NoReturnValue = 3,
    CallDepth = 4,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Terminator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub params: Vec<Local>,
    pub locals: Vec<MTy>,
    pub ret: Option<MTy>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub functions: Vec<Function>,
    /// Function 0 is the main program.
    pub texts: Vec<String>,
    /// Source spans (start, end) of each failure site.
    pub sites: Vec<(usize, usize)>,
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Local(l) => write!(f, "_{}", l.0),
            Operand::Int(i) => write!(f, "{i}"),
            Operand::Dec(d) => write!(f, "{d:?}"),
            Operand::Bool(b) => write!(f, "{b}"),
        }
    }
}

fn operands(xs: &[Operand]) -> String {
    xs.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

impl fmt::Display for Rvalue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rvalue::Use(o) => write!(f, "{o}"),
            Rvalue::Binary(op, a, b) => write!(f, "{op:?}({a}, {b})"),
            Rvalue::Unary(op, a) => write!(f, "{op:?}({a})"),
            Rvalue::Checked(op, a, b, s) => write!(f, "{op:?}({a}, {b}) @{}", s.0),
            Rvalue::Call(id, args) => write!(f, "call f{}({})", id.0, operands(args)),
            Rvalue::Runtime(rt, args, s) => write!(f, "rt {rt:?}({}) @{}", operands(args), s.0),
        }
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, func) in self.functions.iter().enumerate() {
            let params: Vec<String> = func.params.iter().map(|p| format!("_{}: {:?}", p.0, func.locals[p.0 as usize])).collect();
            writeln!(f, "f{i} {}({}) -> {:?}", func.name, params.join(", "), func.ret)?;
            for (b, block) in func.blocks.iter().enumerate() {
                writeln!(f, "  b{b}:")?;
                for inst in &block.insts {
                    match inst {
                        Inst::Assign(l, rv) => writeln!(f, "    _{} = {rv}", l.0)?,
                        Inst::Do(rv) => writeln!(f, "    {rv}")?,
                    }
                }
                writeln!(f, "    {:?}", block.term)?;
            }
        }
        Ok(())
    }
}
