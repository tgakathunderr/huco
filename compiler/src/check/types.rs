//! Types during checking, and unification (spec/04-types.md §4.4).
//!
//! Inference variables are kept in a [`Subst`]. A variable has a kind: `Any`;
//! `Number` for a flexible whole-number literal (spec §4.3), which may only become an
//! Integer, a Decimal or a Single, and becomes an Integer if nothing decides; or
//! `Fraction` for a literal with a decimal point, which may only become a Decimal or
//! a Single, and becomes a Decimal if nothing decides.

use std::fmt;

use crate::token::Span;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int,
    Dec,
    /// A 32-bit decimal (Layer 4), for speed, above all on the graphics card.
    Single,
    Bool,
    Text,
    Nothing,
    List(Box<Ty>),
    Set(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    /// A record or choice type, with its type arguments.
    Named(String, Vec<Ty>),
    /// `T or nothing`.
    Opt(Box<Ty>),
    /// An inference variable.
    Var(u32),
    /// A type parameter such as `T` inside a generic phrase: fixed there, but unknown.
    Param(String),
    /// The type of something already reported as wrong; it fits everywhere, so one
    /// mistake gives one message.
    Error,
}

impl Ty {
    pub fn list(t: Ty) -> Ty {
        Ty::List(Box::new(t))
    }

    pub fn opt(t: Ty) -> Ty {
        Ty::Opt(Box::new(t))
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Ty::Int | Ty::Dec | Ty::Single)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let nested = |t: &Ty| match t {
            Ty::Opt(_) => format!("({t})"),
            _ => t.to_string(),
        };
        match self {
            Ty::Int => write!(f, "Integer"),
            Ty::Dec => write!(f, "Decimal"),
            Ty::Single => write!(f, "Single"),
            Ty::Bool => write!(f, "Boolean"),
            Ty::Text => write!(f, "Text"),
            Ty::Nothing => write!(f, "Nothing"),
            Ty::List(t) => write!(f, "list of {}", nested(t)),
            Ty::Set(t) => write!(f, "set of {}", nested(t)),
            Ty::Map(k, v) => write!(f, "map from {} to {}", nested(k), nested(v)),
            Ty::Named(name, args) => {
                write!(f, "{name}")?;
                for (i, a) in args.iter().enumerate() {
                    write!(f, " {} {}", if i == 0 { "of" } else { "and" }, nested(a))?;
                }
                Ok(())
            }
            Ty::Opt(t) => write!(f, "{t} or nothing"),
            Ty::Var(_) => write!(f, "something not yet known"),
            Ty::Param(p) => write!(f, "{p}"),
            Ty::Error => write!(f, "something wrong"),
        }
    }
}

/// A type with an article, for messages: "an Integer", "a list of Text".
pub fn a(t: &Ty) -> String {
    match t {
        Ty::Text => "text".into(),
        Ty::Nothing => "nothing".into(),
        Ty::Var(_) => "something not yet known".into(),
        Ty::Opt(inner) => format!("{} or nothing", a(inner)),
        other => {
            let s = other.to_string();
            let vowel = s.starts_with(['A', 'E', 'I', 'O', 'U', 'a', 'e', 'i', 'o', 'u']);
            format!("{} {s}", if vowel { "an" } else { "a" })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Any,
    Number,
    /// A number with a decimal point: a Decimal or a Single.
    Fraction,
}

impl Kind {
    /// The narrower of two kinds, for two variables made the same.
    fn meet(self, other: Kind) -> Kind {
        match (self, other) {
            (Kind::Fraction, _) | (_, Kind::Fraction) => Kind::Fraction,
            (Kind::Number, _) | (_, Kind::Number) => Kind::Number,
            _ => Kind::Any,
        }
    }

    /// Whether a variable of this kind may become this type.
    fn allows(self, t: &Ty) -> bool {
        match self {
            Kind::Any => true,
            Kind::Number => matches!(t, Ty::Int | Ty::Dec | Ty::Single | Ty::Error),
            Kind::Fraction => matches!(t, Ty::Dec | Ty::Single | Ty::Error),
        }
    }
}

#[derive(Clone, Debug)]
struct VarInfo {
    ty: Option<Ty>,
    kind: Kind,
    /// Came from a flexible literal (for error E0203).
    flexible: bool,
    /// Where it was first settled.
    settled_at: Option<Span>,
}

/// Two types that should have been the same.
#[derive(Debug)]
pub struct Mismatch {
    pub expected: Ty,
    pub found: Ty,
    /// If a flexible literal's variable is involved: where it was first settled.
    pub flexible_settled_at: Option<Span>,
}

#[derive(Clone, Debug, Default)]
pub struct Subst {
    vars: Vec<VarInfo>,
}

impl Subst {
    pub fn fresh(&mut self, kind: Kind) -> Ty {
        self.vars.push(VarInfo { ty: None, kind, flexible: false, settled_at: None });
        Ty::Var(self.vars.len() as u32 - 1)
    }

    /// The type of a literal with a decimal point: a Decimal unless a Single is needed.
    pub fn fraction(&mut self) -> Ty {
        self.vars.push(VarInfo { ty: None, kind: Kind::Fraction, flexible: true, settled_at: None });
        Ty::Var(self.vars.len() as u32 - 1)
    }

    /// The type of a whole-number literal.
    pub fn flexible(&mut self) -> Ty {
        self.vars.push(VarInfo { ty: None, kind: Kind::Number, flexible: true, settled_at: None });
        Ty::Var(self.vars.len() as u32 - 1)
    }

    pub fn kind(&self, t: &Ty) -> Option<Kind> {
        match self.resolve(t) {
            Ty::Var(v) => Some(self.vars[v as usize].kind),
            _ => None,
        }
    }

    /// Follows variables until a type or an unsettled variable.
    pub fn resolve(&self, t: &Ty) -> Ty {
        let mut t = t.clone();
        while let Ty::Var(v) = t {
            match &self.vars[v as usize].ty {
                Some(next) => t = next.clone(),
                None => return t,
            }
        }
        t
    }

    /// Resolves a type all the way down.
    pub fn zonk(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::List(e) => Ty::List(Box::new(self.zonk(&e))),
            Ty::Set(e) => Ty::Set(Box::new(self.zonk(&e))),
            Ty::Map(k, v) => Ty::Map(Box::new(self.zonk(&k)), Box::new(self.zonk(&v))),
            Ty::Named(n, args) => Ty::Named(n, args.iter().map(|x| self.zonk(x)).collect()),
            Ty::Opt(e) => Ty::Opt(Box::new(self.zonk(&e))),
            other => other,
        }
    }

    /// Whether an unsettled variable is left anywhere in the type.
    pub fn has_unknowns(&self, t: &Ty) -> bool {
        match self.zonk(t) {
            Ty::Var(_) => true,
            Ty::List(e) | Ty::Set(e) | Ty::Opt(e) => self.has_unknowns(&e),
            Ty::Map(k, v) => self.has_unknowns(&k) || self.has_unknowns(&v),
            Ty::Named(_, args) => args.iter().any(|x| self.has_unknowns(x)),
            _ => false,
        }
    }

    /// Settles every flexible number nobody decided: a whole number as an Integer,
    /// one with a decimal point as a Decimal (spec §4.3).
    pub fn default_numbers(&mut self) {
        for info in &mut self.vars {
            if info.ty.is_none() {
                match info.kind {
                    Kind::Number => info.ty = Some(Ty::Int),
                    Kind::Fraction => info.ty = Some(Ty::Dec),
                    Kind::Any => {}
                }
            }
        }
    }

    fn occurs(&self, v: u32, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Var(w) => v == w,
            Ty::List(e) | Ty::Set(e) | Ty::Opt(e) => self.occurs(v, &e),
            Ty::Map(k, val) => self.occurs(v, &k) || self.occurs(v, &val),
            Ty::Named(_, args) => args.iter().any(|x| self.occurs(v, x)),
            _ => false,
        }
    }

    /// Where a flexible literal in this type's variable chain was settled, if any.
    fn flexible_origin(&self, t: &Ty) -> Option<Span> {
        let mut t = t.clone();
        while let Ty::Var(v) = t {
            let info = &self.vars[v as usize];
            if info.flexible && info.settled_at.is_some() {
                return info.settled_at;
            }
            match &info.ty {
                Some(next) => t = next.clone(),
                None => return None,
            }
        }
        None
    }

    fn mismatch(&self, expected: &Ty, found: &Ty) -> Mismatch {
        let mut settled = self.clone();
        settled.default_numbers();
        Mismatch {
            expected: settled.zonk(expected),
            found: settled.zonk(found),
            flexible_settled_at: self.flexible_origin(found).or_else(|| self.flexible_origin(expected)),
        }
    }

    fn bind(&mut self, v: u32, t: Ty, at: Span) -> bool {
        let kind = self.vars[v as usize].kind;
        if let Ty::Var(w) = t {
            let (flexible, w_kind) = (self.vars[v as usize].flexible, self.vars[w as usize].kind);
            let w_info = &mut self.vars[w as usize];
            w_info.flexible |= flexible;
            w_info.kind = kind.meet(w_kind);
        } else if !kind.allows(&t) || self.occurs(v, &t) {
            return false;
        }
        let info = &mut self.vars[v as usize];
        info.ty = Some(t);
        info.settled_at.get_or_insert(at);
        true
    }

    /// Makes two types the same, settling variables as needed.
    pub fn unify(&mut self, expected: &Ty, found: &Ty, at: Span) -> Result<(), Mismatch> {
        let (e, f) = (self.resolve(expected), self.resolve(found));
        let ok = match (&e, &f) {
            (Ty::Error, _) | (_, Ty::Error) => true,
            (Ty::Var(x), Ty::Var(y)) if x == y => true,
            (Ty::Var(x), _) => self.bind(*x, f.clone(), at),
            (_, Ty::Var(y)) => self.bind(*y, e.clone(), at),
            (Ty::List(a), Ty::List(b)) | (Ty::Set(a), Ty::Set(b)) | (Ty::Opt(a), Ty::Opt(b)) => {
                return self.unify(a, b, at).map_err(|_| self.mismatch(expected, found));
            }
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => {
                return self
                    .unify(k1, k2, at)
                    .and_then(|_| self.unify(v1, v2, at))
                    .map_err(|_| self.mismatch(expected, found));
            }
            (Ty::Named(n1, a1), Ty::Named(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
                for (x, y) in a1.iter().zip(a2) {
                    if self.unify(x, y, at).is_err() {
                        return Err(self.mismatch(expected, found));
                    }
                }
                true
            }
            _ => e == f && !matches!(e, Ty::Var(_)),
        };
        if ok { Ok(()) } else { Err(self.mismatch(expected, found)) }
    }

    /// Requires a number: true for Integer, Decimal and anything still open (which
    /// may then only become a number).
    pub fn require_number(&mut self, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Int | Ty::Dec | Ty::Single | Ty::Error => true,
            Ty::Var(v) => {
                let info = &mut self.vars[v as usize];
                info.kind = info.kind.meet(Kind::Number);
                true
            }
            _ => false,
        }
    }

    /// Like `unify`, but a `T` is accepted where `T or nothing` is expected (spec §4.6).
    pub fn expect(&mut self, expected: &Ty, found: &Ty, at: Span) -> Result<(), Mismatch> {
        match (self.resolve(expected), self.resolve(found)) {
            (Ty::Opt(_), Ty::Nothing) => Ok(()),
            (Ty::Opt(inner), f) if !matches!(f, Ty::Opt(_) | Ty::Var(_)) => {
                self.unify(&inner, &f, at).map_err(|_| self.mismatch(expected, found))
            }
            _ => self.unify(expected, found, at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Span = Span { start: 0, end: 0 };

    #[test]
    fn flexible_numbers_become_integer_or_decimal_only() {
        let mut s = Subst::default();
        let n = s.flexible();
        assert!(s.unify(&n, &Ty::Text, AT).is_err());
        assert!(s.unify(&n, &Ty::Dec, AT).is_ok());
        assert_eq!(s.zonk(&n), Ty::Dec);
        let m = s.flexible();
        s.default_numbers();
        assert_eq!(s.zonk(&m), Ty::Int);
    }

    #[test]
    fn decimal_literals_become_decimal_or_single_only() {
        let mut s = Subst::default();
        let d = s.fraction();
        assert!(s.unify(&d, &Ty::Int, AT).is_err());
        assert!(s.unify(&Ty::Single, &d, AT).is_ok());
        assert_eq!(s.zonk(&d), Ty::Single);
        let (whole, frac) = (s.flexible(), s.fraction());
        assert!(s.unify(&whole, &frac, AT).is_ok());
        s.default_numbers();
        assert_eq!(s.zonk(&whole), Ty::Dec);
    }

    #[test]
    fn mismatch_remembers_where_a_flexible_literal_was_settled() {
        let mut s = Subst::default();
        let n = s.flexible();
        s.unify(&Ty::Int, &n, Span::new(5, 6)).expect("settles");
        let m = s.unify(&Ty::Dec, &n, Span::new(9, 9)).unwrap_err();
        assert_eq!(m.flexible_settled_at, Some(Span::new(5, 6)));
    }

    #[test]
    fn plain_values_fit_where_nothing_is_allowed() {
        let mut s = Subst::default();
        assert!(s.expect(&Ty::opt(Ty::Int), &Ty::Int, AT).is_ok());
        assert!(s.unify(&Ty::Int, &Ty::opt(Ty::Int), AT).is_err());
    }

    #[test]
    fn structures_unify_deeply() {
        let mut s = Subst::default();
        let v = s.fresh(Kind::Any);
        assert!(s.unify(&Ty::list(v.clone()), &Ty::list(Ty::Text), AT).is_ok());
        assert_eq!(s.zonk(&v), Ty::Text);
        assert!(s.unify(&Ty::list(Ty::Int), &Ty::Set(Box::new(Ty::Int)), AT).is_err());
        assert_eq!(a(&Ty::list(Ty::Text)), "a list of Text");
        assert_eq!(a(&Ty::Int), "an Integer");
    }
}
