//! MIR: HUCO's mid-level IR (research §6). Typed three-address code over
//! numbered locals, with explicit control flow and explicit failure checks.
//!
//! Every HUCO rule that needs a decision (flexible literals, loops, checked
//! arithmetic, which overload, how a value is stored) is settled when lowering
//! to MIR, so code generation is a direct translation.
//!
//! Integers, Decimals and Booleans are machine values. Everything else (text,
//! lists, sets, maps, records, choices, `T or nothing`, generic values) is a
//! `Val`: a pointer to a reference-counted runtime value that its local owns.

use std::fmt;

use crate::ast::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MTy {
    Int,
    Dec,
    /// A 32-bit decimal (`float`).
    Single,
    Bool,
    Val,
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

/// Operations on machine values that cannot fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    AddDec,
    SubDec,
    MulDec,
    AddSingle,
    SubSingle,
    MulSingle,
    /// Compare two machine values of the given type.
    Cmp(Cmp, MTy),
    MinInt,
    MaxInt,
    MinDec,
    MaxDec,
    MinSingle,
    MaxSingle,
    /// Integer addition known not to overflow (or whose overflow is tested separately).
    AddWrapInt,
    /// Whether an Integer addition would overflow.
    AddOverflowsInt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum Cmp {
    Eq = 0,
    Ne = 1,
    Lt = 2,
    Gt = 3,
    Le = 4,
    Ge = 5,
}

/// Operations on machine values that fail with a HUCO failure message (spec §4.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckedOp {
    AddInt,
    SubInt,
    MulInt,
    NegInt,
    AbsInt,
    Quotient,
    Remainder,
    DivDec,
    DivSingle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    NegDec,
    AbsDec,
    Not,
    IntToDec,
    NegSingle,
    AbsSingle,
    IntToSingle,
    /// Rounds a Decimal to the nearest Single.
    DecToSingle,
    /// Widens a Single to a Decimal, exactly.
    SingleToDec,
}

/// Fixed failure messages known to the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum FailKind {
    TooBig = 0,
    DivideByZero = 1,
    ZeroStep = 2,
    CallDepth = 3,
}

/// How a place is changed (`set`, `add`, `remove` …), for `Rt::Update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum UpdateOp {
    Set = 0,
    Add = 1,
    Subtract = 2,
    Multiply = 3,
    Divide = 4,
    RemoveItem = 5,
    Remove = 6,
}

/// Runtime functions (src/native/runtime*.rs). Numbers inside a variant are
/// passed to the function as constants: text ids, type ids, shape ids and codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rt {
    // ----- output -----
    WriteText(u32),
    WriteInt,
    WriteDec,
    WriteBool,
    WriteVal,
    Newline,
    // ----- failures -----
    Fail(FailKind),
    /// "The phrase … finished without giving back a value", reported at the call.
    FailNoValue(u32),
    /// `fail E`: the message is the text form of a value.
    FailValue,
    /// `check that …` failed; the text id is the condition's source.
    CheckFailed(u32),
    /// As `CheckFailed`, showing both sides of a comparison.
    CheckFailedSides(u32),
    /// `depending on` found no case for a value.
    NoCaseMatches,
    // ----- numbers -----
    PowInt,
    PowDec,
    Round,
    Floor,
    Ceiling,
    Trunc,
    RandomInt,
    RandomDec,
    SqrtChecked,
    // ----- phrase calls and `try` -----
    EnterCall,
    LeaveCall,
    TryBegin,
    TryEnd,
    /// The message of the failure just caught (a Text value); leaves the `try`.
    TakeFailure,
    /// The site of the failure just caught.
    TakeFailureSite,
    /// Fails again with a message and a site (both operands).
    Raise,
    // ----- values -----
    Text(u32),
    BoxInt,
    BoxDec,
    BoxSingle,
    BoxBool,
    NothingVal,
    UnboxInt,
    UnboxDec,
    UnboxSingle,
    UnboxBool,
    ToText,
    Concat,
    Convert(u32),
    IsType(u32),
    IsNothing,
    Equal,
    Compare(Cmp),
    Contains,
    MakeList,
    MakeSet,
    MakeMap,
    MakeRecord(u32),
    /// A record built from machine values: its shape, and two bits per field for the
    /// kind of each value (0 boxed, 1 Int, 2 Dec, 3 Bool).
    MakeRecordRaw(u32, u64),
    /// The value at the end of a path from a variable, as a machine value of this type.
    PathAs(MTy),
    /// Makes the record at the end of a path from a variable (and everything on the
    /// way) unshared when the flag says the scope changes it, checks the fields hold
    /// the kinds given (2 bits a field), and gives a pointer to them (see `alias`).
    PathRecord(u64, bool),
    /// A copy of the field at this position, from a pointer to a record's fields.
    FieldAt(u32),
    /// A view of a list of records for a loop: writes a pointer to each item's
    /// fields (0 where the kinds given don't match) into a buffer, making them
    /// unshared first when the flag says the loop changes them, and gives how many
    /// it wrote (see `alias::view_for`). Takes the list, the buffer and its size.
    RecordsView(u64, bool),
    Item,
    ItemInt,
    /// An item at a whole-number position, given as a machine value of this type.
    ItemIntAs(MTy),
    /// A field: its name's text id, and its position when the record type is known.
    Field(u32, Option<u32>),
    /// The same, pointing at the field in the record instead of copying it (see
    /// `borrow`).
    FieldRef(u32, Option<u32>),
    /// A field given as a machine value of this type (Int, Dec or Bool).
    FieldAs(u32, Option<u32>, MTy),
    /// Is this a record or option with the given name (text id)? `true`: options only.
    RecordIs(u32, bool),
    /// Changes the value in a variable along a path of steps.
    Update(UpdateOp),
    /// As `Update`, with an amount that is a machine value of this type.
    UpdateAs(UpdateOp, MTy),
    /// A prelude phrase (text id of its call pattern, mask of `changing` inputs).
    Builtin(u32, u32),
    /// Runs a GPU loop's kernel (its index in `Module::kernels`, mask of the
    /// inputs it changes); gives whether it ran.
    Gpu(u32, u32),
    /// What `for each` goes through: a list of items, keys or characters.
    Iter,
    Len,
    ItemAt,
    PairKey,
    PairValue,
}

/// An argument to a user phrase: a value, or a variable a `changing` input changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg {
    Value(Operand),
    ByRef(Local),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    Binary(BinOp, Operand, Operand),
    Unary(UnOp, Operand),
    Checked(CheckedOp, Operand, Operand, Site),
    Call(FuncId, Vec<Arg>),
    /// A runtime function; `Site` is where its failures are reported.
    Runtime(Rt, Vec<Operand>, Site),
    /// A runtime function that also takes an array of values (items, steps, arguments).
    RuntimeArray(Rt, Vec<Operand>, Vec<Operand>, Site),
    /// A number or Boolean field read straight from a pointer to a record's fields.
    LoadField(Operand, u32, MTy),
    /// The address of a buffer of this many words on the stack, one per place it
    /// is written (so one per loop that opens a view).
    StackBuffer(u32),
    /// The word at a position (from 0) of a buffer.
    LoadWord(Operand, Operand),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    Assign(Local, Rvalue),
    /// A computation whose result is not used.
    Do(Rvalue),
    /// Releases a value early (a temporary at the end of its statement).
    Drop(Local),
    /// After a phrase call: if it failed inside a `try`, go to the handler.
    UnwindIfFailing,
    /// Writes a number or Boolean field through a pointer to a record's fields.
    StoreField(Operand, u32, MTy, Operand),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    Jump(BlockId),
    Branch(Operand, BlockId, BlockId),
    Return(Option<Operand>),
    /// After a failure: go to the `try` handler, or leave the phrase.
    Unwind,
    /// Control never gets here.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Terminator,
    /// The `try` handler for failures in this block; `None` leaves the phrase.
    pub on_fail: Option<BlockId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub params: Vec<Local>,
    /// For each parameter: is it a `changing` input (passed by reference)?
    pub changing: Vec<bool>,
    pub locals: Vec<MTy>,
    pub ret: Option<MTy>,
    pub blocks: Vec<Block>,
    /// Locals that point into a value the phrase was given instead of owning a
    /// box: never released or changed (see `borrow`).
    pub borrows: Vec<Local>,
}

/// The shape of a record type or choice option, for building values.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub name: String,
    pub choice: Option<String>,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    /// Function 0 is the main program.
    pub functions: Vec<Function>,
    pub texts: Vec<String>,
    /// Source spans (start, end) of each failure site.
    pub sites: Vec<(usize, usize)>,
    /// Types used by `as` and `is` tests.
    pub types: Vec<Type>,
    pub shapes: Vec<Shape>,
    /// Whether the program catches failures (`try`, `or else`, parallel blocks).
    pub catches: bool,
    /// The kernels of the program's GPU loops, in the order `Rt::Gpu` names them.
    pub kernels: Vec<crate::gpu::Kernel>,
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
            Rvalue::Call(id, args) => write!(f, "call f{}({args:?})", id.0),
            Rvalue::Runtime(rt, args, s) => write!(f, "rt {rt:?}({}) @{}", operands(args), s.0),
            Rvalue::LoadField(p, pos, t) => write!(f, "load {t:?} field {pos} of {p}"),
            Rvalue::StackBuffer(n) => write!(f, "stack buffer of {n} words"),
            Rvalue::LoadWord(p, i) => write!(f, "load word {i} of {p}"),
            Rvalue::RuntimeArray(rt, args, items, s) => {
                write!(f, "rt {rt:?}({}; [{}]) @{}", operands(args), operands(items), s.0)
            }
        }
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, func) in self.functions.iter().enumerate() {
            let params: Vec<String> =
                func.params.iter().map(|p| format!("_{}: {:?}", p.0, func.locals[p.0 as usize])).collect();
            writeln!(f, "f{i} {}({}) -> {:?}", func.name, params.join(", "), func.ret)?;
            for (b, block) in func.blocks.iter().enumerate() {
                writeln!(f, "  b{b} (on fail {:?}):", block.on_fail)?;
                for inst in &block.insts {
                    match inst {
                        Inst::Assign(l, rv) => writeln!(f, "    _{} = {rv}", l.0)?,
                        Inst::Do(rv) => writeln!(f, "    {rv}")?,
                        other => writeln!(f, "    {other:?}")?,
                    }
                }
                writeln!(f, "    {:?}", block.term)?;
            }
        }
        Ok(())
    }
}
