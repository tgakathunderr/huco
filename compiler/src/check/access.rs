//! Items, fields, new records and places that can be set.

use super::body::{Body, Origin};
use super::types::{a, Kind, Ty};
use super::Checker;
use crate::ast::{Expr, ExprKind, Ident, Place};
use crate::token::Span;

/// The variable at the root of a place written as an expression, if it is one:
/// `scores`, `item 2 of scores`, `the balance of account`.
pub(crate) fn place_root(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Item { of, .. } | ExprKind::Field { of, .. } | ExprKind::Possessive { of, .. } => place_root(of),
        _ => None,
    }
}

pub(crate) fn place_name(p: &Place) -> &Ident {
    match p {
        Place::Name(id) => id,
        Place::Item { of, .. } | Place::Field { of, .. } | Place::Possessive { of, .. } => place_name(of),
    }
}

/// A field: its name, its type and whether it has a default.
type FieldInfo<'a> = (&'a str, &'a crate::ast::Type, bool);

impl Body<'_, '_> {
    /// The type at `item index of container`.
    pub fn item_type(&mut self, container: &Ty, index: &Expr, of: &Expr) -> Ty {
        let it = self.check_expr(index);
        let open = self.is_open(container);
        match self.subst.resolve(container) {
            Ty::List(t) => {
                self.unify_at(&Ty::Int, &it, index);
                *t
            }
            Ty::Text => {
                self.unify_at(&Ty::Int, &it, index);
                Ty::Text
            }
            Ty::Map(k, v) => {
                self.expect(&k, &it, index);
                *v
            }
            Ty::Var(_) if open => {
                let elem = self.subst.fresh(Kind::Any);
                let guess = match (self.subst.kind(&it), self.subst.resolve(&it)) {
                    (Some(Kind::Number), _) | (_, Ty::Int) => Ty::list(elem.clone()),
                    _ => Ty::Map(Box::new(it), Box::new(elem.clone())),
                };
                self.unify_at(&guess, container, of);
                elem
            }
            Ty::Error => Ty::Error,
            Ty::Opt(_) => {
                let what = self.what(of);
                self.error_help("E0206", format!("{} might be nothing.", super::body::capital(&what)), of.span, "Check it with `is not nothing` first.");
                Ty::Error
            }
            other => {
                let message = format!("Only lists, maps and text have items, but this is {}.", a(&self.show(&other)));
                self.error("E0202", message, of.span);
                Ty::Error
            }
        }
    }

    /// The type of field `name` of a value of type `container`.
    pub fn field_type(&mut self, container: &Ty, name: &Ident, of: &Expr) -> Ty {
        self.field_of_type(container, name, of.span)
    }

    fn field_of_type(&mut self, container: &Ty, name: &Ident, span: Span) -> Ty {
        let open = self.is_open(container);
        match self.subst.resolve(container) {
            Ty::Named(record, args) if self.ck.records.contains_key(record.as_str()) => {
                let info = &self.ck.records[record.as_str()];
                let Some(&(_, field_ty, _)) = info.fields.iter().find(|f| f.0 == name.name) else {
                    let message = format!("A {record} has no field called `{}`.", name.name);
                    self.error("E0201", message, name.span);
                    return Ty::Error;
                };
                let mut map = Checker::param_map(info.params, &args);
                self.ck.lower(field_ty, &mut self.subst, &mut map, true, &mut Vec::new())
            }
            Ty::Var(_) if open => {
                // Not known yet: if exactly one record has this field, it must be that one.
                let owners: Vec<&str> =
                    self.ck.records.iter().filter(|(_, r)| r.fields.iter().any(|f| f.0 == name.name)).map(|(n, _)| *n).collect();
                let [owner] = owners.as_slice() else {
                    let message = format!("I can't tell what kind of value this is, so I can't find its `{}`.", name.name);
                    self.error("E0202", message, span);
                    return Ty::Error;
                };
                let count = self.ck.records[owner].params.len();
                let args = (0..count).map(|_| self.subst.fresh(Kind::Any)).collect();
                let t = Ty::Named(owner.to_string(), args);
                let _ = self.subst.unify(&t, container, span);
                self.field_of_type(&t, name, span)
            }
            Ty::Error => Ty::Error,
            Ty::Opt(_) => {
                self.error_help("E0206", "This might be nothing.", span, "Check it with `is not nothing` first.");
                Ty::Error
            }
            other => {
                let message = format!("{} has no fields, so it has no `{}`.", super::body::capital(&a(&self.show(&other))), name.name);
                let help = "Fields belong to records; data inside a choice option is read with `depending on`.";
                self.error_help("E0202", message, span, help);
                Ty::Error
            }
        }
    }

    /// `new Person with name "Ada"`, or a choice option that carries data.
    pub fn check_new(&mut self, ty: &Ident, given: &[(Ident, Expr)], span: Span) -> Ty {
        let name = ty.name.as_str();
        let (result, params, fields): (String, &[String], Vec<FieldInfo>) =
            if let Some(r) = self.ck.records.get(name) {
                (name.to_string(), r.params, r.fields.clone())
            } else if let Some(o) = self.ck.options.get(name) {
                let params = self.ck.choices.get(o.choice).map_or(&[][..], |c| c.params);
                let fields = o.fields.unwrap_or(&[]).iter().map(|(n, t)| (n.name.as_str(), t, false)).collect();
                (o.choice.to_string(), params, fields)
            } else {
                for (_, value) in given {
                    self.check_expr(value);
                }
                self.error("E0201", format!("I don't know a type called `{name}`."), ty.span);
                return Ty::Error;
            };
        let args: Vec<Ty> = params.iter().map(|_| self.subst.fresh(Kind::Any)).collect();
        let mut map = Checker::param_map(params, &args);
        for (field, value) in given {
            let found = self.check_expr(value);
            match fields.iter().find(|f| f.0 == field.name) {
                Some(&(_, t, _)) => {
                    let want = self.ck.lower(t, &mut self.subst, &mut map, true, &mut Vec::new());
                    self.expect(&want, &found, value);
                }
                None => self.error("E0201", format!("A {name} has no field called `{}`.", field.name), field.span),
            }
        }
        for (field, _, has_default) in &fields {
            if !has_default && !given.iter().any(|(g, _)| g.name == *field) {
                self.error("E0209", format!("A new `{name}` needs a `{field}`."), span);
            }
        }
        Ty::Named(result, args)
    }

    /// The type of a place that is about to change. Reports a fixed variable (E0207).
    pub fn target(&mut self, place: &Place) -> Ty {
        match place {
            Place::Name(id) => {
                let Some(var) = self.lookup(&id.name).cloned() else {
                    self.unknown_name(&id.name, id.span);
                    return Ty::Error;
                };
                self.require_changeable(&id.name, var.origin, id.span);
                var.ty
            }
            Place::Item { index, of } => {
                let container = self.target(of);
                let of_expr = Expr::new(ExprKind::Name(place_name(of).name.clone()), place_name(of).span);
                self.item_type(&container, index, &of_expr)
            }
            Place::Field { name, of } | Place::Possessive { of, name } => {
                let container = self.target(of);
                self.field_of_type(&container, name, place_name(of).span)
            }
        }
    }

    pub fn require_changeable(&mut self, name: &str, origin: Origin, span: Span) -> bool {
        let (message, help) = match origin {
            Origin::Set | Origin::ChangingInput => return true,
            Origin::Let => (format!("`{name}` was made with `let` and can't change."), "Make it with `set` if it needs to change."),
            Origin::Loop => (format!("`{name}` is a loop variable and can't change."), "Copy it first: `set my-copy to …`."),
            Origin::Input => (
                format!("`{name}` is an input of this phrase and can't change."),
                "Mark the input `changing` to change the caller's value, or copy it first with `set`.",
            ),
        };
        self.error_help("E0207", message, span, help);
        false
    }
}
