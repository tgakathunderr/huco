//! The syntax tree produced by the parser (spec/02-grammar.md).

use std::fmt;

use crate::token::Span;

/// A name written in the source, with where it was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

// ----- types -----

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    /// `Integer`, `Person`, `Pair of Text and Integer`, or a type variable `T`.
    Named { name: String, args: Vec<Type> },
    List(Box<Type>),
    Set(Box<Type>),
    Map(Box<Type>, Box<Type>),
    /// `any T`: introduces a type variable in a generic phrase.
    Any(String),
    OrNothing(Box<Type>),
}

/// Writes a type that sits inside another, adding parentheses where `or nothing` would be misread.
fn nested(t: &Type) -> String {
    match t {
        Type::OrNothing(_) => format!("({t})"),
        _ => t.to_string(),
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Named { name, args } => {
                write!(f, "{name}")?;
                for (i, arg) in args.iter().enumerate() {
                    write!(f, " {} {}", if i == 0 { "of" } else { "and" }, nested(arg))?;
                }
                Ok(())
            }
            Type::List(t) => write!(f, "list of {}", nested(t)),
            Type::Set(t) => write!(f, "set of {}", nested(t)),
            Type::Map(k, v) => write!(f, "map from {} to {}", nested(k), nested(v)),
            Type::Any(name) => write!(f, "any {name}"),
            Type::OrNothing(t) => write!(f, "{t} or nothing"),
        }
    }
}

// ----- phrases -----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhraseKind {
    /// `to greet someone (Text):`, called as a statement.
    Statement,
    /// `to find average of xs (…), giving Decimal:`, called as a value.
    Value,
    /// `to decide if n (Integer) is even:`, called as a condition.
    Predicate,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PatPart {
    Word(String),
    Slot { name: Ident, ty: Type, changing: bool },
}

/// The first line of a phrase definition: its kind and call pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct PhraseSig {
    pub kind: PhraseKind,
    pub parts: Vec<PatPart>,
    pub giving: Option<Type>,
    pub private: bool,
    pub span: Span,
}

impl PhraseSig {
    /// A suffix predicate starts with a slot: `n (Integer) is even`.
    pub fn is_suffix(&self) -> bool {
        matches!(self.parts.first(), Some(PatPart::Slot { .. }))
    }

    /// The word a call starts with (for suffix predicates, the word after the subject).
    pub fn index_word(&self) -> Option<&str> {
        match self.parts.get(usize::from(self.is_suffix())) {
            Some(PatPart::Word(w)) => Some(w),
            _ => None,
        }
    }

    /// The pattern with slots shown as `_`, e.g. `average of _`.
    pub fn call_text(&self) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                PatPart::Word(w) => w.as_str(),
                PatPart::Slot { .. } => "_",
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Phrases with the same skeleton are overloads of each other.
    pub fn skeleton(&self) -> String {
        format!("{:?}:{}", self.kind, self.call_text())
    }

    /// The slot types, used to tell overloads apart.
    pub fn slot_types(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                PatPart::Slot { ty, changing, .. } => {
                    Some(format!("{}{ty}", if *changing { "changing " } else { "" }))
                }
                PatPart::Word(_) => None,
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The pattern as written, e.g. `average of numbers (list of Decimal)`.
    pub fn display(&self) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                PatPart::Word(w) => w.clone(),
                PatPart::Slot { name, ty, changing } => format!(
                    "{} ({}{ty})",
                    name.name,
                    if *changing { "changing " } else { "" }
                ),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// ----- program -----

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Stmt(Box<Stmt>),
    Phrase(PhraseDef),
    Record(RecordDef),
    Choice(ChoiceDef),
    Test(TestDef),
    Use(Ident),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhraseDef {
    pub sig: PhraseSig,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordDef {
    pub name: Ident,
    pub params: Vec<String>,
    pub fields: Vec<Field>,
    pub private: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: Ident,
    pub ty: Type,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceDef {
    pub name: Ident,
    pub params: Vec<String>,
    pub options: Vec<ChoiceOption>,
    pub private: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChoiceOption {
    /// `red`
    Plain(Ident),
    /// `Circle with radius (Decimal)`
    Data { name: Ident, fields: Vec<(Ident, Type)> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TestDef {
    pub name: String,
    pub body: Block,
}

// ----- statements -----

pub type Block = Vec<Stmt>;

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub cond: Expr,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Set { place: Place, ty: Option<Type>, value: Expr },
    Let { name: Ident, ty: Option<Type>, value: Expr },
    Add { value: Expr, target: Place },
    Subtract { value: Expr, target: Place },
    Multiply { target: Place, by: Expr },
    Divide { target: Place, by: Expr },
    RemoveItem { index: Expr, from: Place },
    Remove { value: Expr, from: Place },
    Say(Expr),
    Write(Expr),
    If { branches: Vec<Branch>, otherwise: Option<Block> },
    While { cond: Expr, body: Block },
    RepeatTimes { count: Expr, body: Block },
    RepeatForever { body: Block },
    ForEach { var: Ident, iter: Expr, position: Option<Ident>, body: Block },
    ForEachPair { key: Ident, value: Ident, iter: Expr, body: Block },
    ForRange { var: Ident, from: Expr, to: Expr, step: Option<Expr>, body: Block },
    Depending { subject: Expr, cases: Vec<Case>, otherwise: Option<Block> },
    Try { body: Block, problem: Option<Ident>, handler: Block },
    Fail(Expr),
    Return(Option<Expr>),
    Stop,
    Skip,
    Check(Expr),
    Parallel(Block),
    /// `on the graphics card, for each …:`: one `for each` loop (over a list or a
    /// range) whose iterations may run as a GPU kernel (spec §4, research §5.1).
    OnGpu(Block),
    Call(Call),
}

/// Something that can be set: a variable, a list item, or a field.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Name(Ident),
    Item { index: Box<Expr>, of: Box<Place> },
    Field { name: Ident, of: Box<Place> },
    Possessive { of: Box<Place>, name: Ident },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub patterns: Vec<CasePattern>,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CasePattern {
    Number { text: String, decimal: bool },
    Text(String),
    Bool(bool),
    Nothing,
    /// A plain choice option, like `red`.
    Option(Ident),
    /// `Circle with radius r`: binds field `radius` to the new name `r`.
    Data { ty: Ident, bindings: Vec<(Ident, Ident)> },
}

// ----- expressions -----

/// A call to a phrase. `phrases` lists every overload with this pattern; the type
/// checker picks one.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub phrases: Vec<usize>,
    pub args: Vec<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextSeg {
    Lit(String),
    Expr(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum EmptyKind {
    List(Option<Type>),
    Set(Option<Type>),
    Map(Option<(Type, Type)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Concat,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Integer(String),
    Decimal(String),
    Text(Vec<TextSeg>),
    Bool(bool),
    Nothing,
    Name(String),
    List(Vec<Expr>),
    Set(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    Empty(EmptyKind),
    New { ty: Ident, fields: Vec<(Ident, Expr)> },
    Item { index: Box<Expr>, of: Box<Expr> },
    Field { name: Ident, of: Box<Expr> },
    Possessive { of: Box<Expr>, name: Ident },
    Call(Call),
    /// A suffix predicate call such as `n is even`.
    Predicate { subject: Box<Expr>, call: Call, negated: bool },
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr> },
    Compare { op: CmpOp, left: Box<Expr>, right: Box<Expr> },
    IsType { value: Box<Expr>, ty: Type, negated: bool },
    IsNothing { value: Box<Expr>, negated: bool },
    Contains { container: Box<Expr>, element: Box<Expr>, negated: bool },
    As { value: Box<Expr>, ty: Type },
    OrElse { value: Box<Expr>, fallback: Box<Expr> },
}
