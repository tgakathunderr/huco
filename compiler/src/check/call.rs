//! Phrase calls: argument types, overloads and generic phrases (spec/03-phrases.md §3.6).

use std::collections::HashMap;

use super::access::place_root;
use super::body::Body;
use super::types::{a, Kind, Subst, Ty};
use crate::ast::{Call, Expr, PatPart, PhraseKind, PhraseSig};
use crate::token::Span;

fn slots(sig: &PhraseSig) -> impl Iterator<Item = (&crate::ast::Type, bool)> {
    sig.parts.iter().filter_map(|p| match p {
        PatPart::Slot { ty, changing, .. } => Some((ty, *changing)),
        PatPart::Word(_) => None,
    })
}

/// Replaces a phrase's type parameters (in an inferred return type) for one call.
fn replace_params(t: &Ty, map: &mut HashMap<String, Ty>, subst: &mut Subst) -> Ty {
    let mut go = |t: &Ty, map: &mut HashMap<String, Ty>| Box::new(replace_params(t, map, subst));
    match t {
        Ty::Param(n) => map.entry(n.clone()).or_insert_with(|| subst.fresh(Kind::Any)).clone(),
        Ty::List(e) => Ty::List(go(e, map)),
        Ty::Set(e) => Ty::Set(go(e, map)),
        Ty::Opt(e) => Ty::Opt(go(e, map)),
        Ty::Map(k, v) => {
            let k = go(k, map);
            Ty::Map(k, go(v, map))
        }
        Ty::Named(n, args) => Ty::Named(n.clone(), args.iter().map(|x| replace_params(x, map, subst)).collect()),
        other => other.clone(),
    }
}

/// A phrase's slot types for one call, with fresh variables for its type parameters.
struct Instance {
    slots: Vec<(Ty, bool)>,
    map: HashMap<String, Ty>,
}

impl Body<'_, '_> {
    pub fn check_call(&mut self, call: &Call, subject: Option<&Expr>, span: Span) -> Ty {
        let args: Vec<&Expr> = subject.into_iter().chain(call.args.iter()).collect();
        let types: Vec<Ty> = args.iter().map(|e| self.check_expr(e)).collect();
        let Some(&first) = call.phrases.first() else { return Ty::Error };
        self.check_changing_args(first, &args);
        let chosen = if call.phrases.len() == 1 {
            self.apply_single(first, &args, &types)
        } else {
            self.choose_overload(&call.phrases, &args, &types, span)
        };
        match chosen {
            Some((id, map)) => {
                self.ck.info.calls.insert((span.start, span.end), id);
                self.return_type(id, map, span)
            }
            None => Ty::Error,
        }
    }

    fn instantiate(&self, id: usize, subst: &mut Subst) -> Instance {
        let sig = &self.ck.tables.phrases[id];
        let mut map = HashMap::new();
        let slots = slots(sig).map(|(t, changing)| (self.ck.lower(t, subst, &mut map, true, &mut Vec::new()), changing)).collect();
        Instance { slots, map }
    }

    /// `changing` inputs need a variable that can change (E0212, E0207).
    fn check_changing_args(&mut self, id: usize, args: &[&Expr]) {
        let sig = &self.ck.tables.phrases[id];
        let name = sig.display();
        for ((_, changing), arg) in slots(sig).zip(args) {
            if !changing {
                continue;
            }
            match place_root(arg) {
                None => {
                    let message = format!("`{name}` changes this input, so give it a variable, not a value.");
                    self.error_help("E0212", message, arg.span, "Store the value in a variable first with `set`.");
                }
                Some(root) => {
                    if let Some(var) = self.lookup(root).cloned() {
                        self.require_changeable(root, var.origin, arg.span);
                    }
                }
            }
        }
    }

    fn apply_single(&mut self, id: usize, args: &[&Expr], types: &[Ty]) -> Option<(usize, HashMap<String, Ty>)> {
        let mut subst = std::mem::take(&mut self.subst);
        let inst = self.instantiate(id, &mut subst);
        self.subst = subst;
        for (((slot, changing), arg), found) in inst.slots.iter().zip(args).zip(types) {
            if *changing {
                self.unify_at(slot, found, arg);
            } else {
                self.expect(slot, found, arg);
            }
        }
        Some((id, inst.map))
    }

    /// Picks the first overload whose slot types fit the arguments.
    fn choose_overload(&mut self, ids: &[usize], args: &[&Expr], types: &[Ty], span: Span) -> Option<(usize, HashMap<String, Ty>)> {
        for &id in ids {
            let mut trial = self.subst.clone();
            let inst = self.instantiate(id, &mut trial);
            let fits = inst.slots.iter().zip(args).zip(types).all(|(((slot, changing), arg), found)| {
                if *changing { trial.unify(slot, found, arg.span).is_ok() } else { trial.expect(slot, found, arg.span).is_ok() }
            });
            if fits && inst.slots.len() == args.len() {
                self.subst = trial;
                return Some((id, inst.map));
            }
        }
        let given: Vec<String> = types.iter().map(|t| a(&self.show(t))).collect();
        let forms: Vec<String> = ids.iter().map(|&i| format!("`{}`", self.ck.tables.phrases[i].display())).collect();
        let message = format!("This phrase was given {}, but it is written {}.", given.join(" and "), forms.join(" or "));
        self.error("E0202", message, span);
        None
    }

    fn return_type(&mut self, id: usize, mut map: HashMap<String, Ty>, span: Span) -> Ty {
        let sig = &self.ck.tables.phrases[id];
        match (self.ck.kind_of(id), &sig.giving) {
            (PhraseKind::Statement, _) => Ty::Nothing,
            (PhraseKind::Predicate, _) => Ty::Bool,
            (PhraseKind::Value, Some(g)) => self.ck.lower(g, &mut self.subst, &mut map, true, &mut Vec::new()),
            (PhraseKind::Value, None) => {
                let inferred = self.ck.inferred_return(id, span);
                replace_params(&inferred, &mut map, &mut self.subst)
            }
        }
    }
}
