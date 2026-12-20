//! Borrowed fields. A phrase that takes a choice apart (`depending on tree:` with
//! `Node with left l and right r:`) gets each field as a new box holding a copy:
//! an allocation and a reference count per field, freed again at the end. Where
//! the phrase cannot change the value it took apart, the local can point at the
//! field inside it instead, as a phrase's inputs point at its caller's values.
//!
//! A local borrows its field when:
//! - it is set in one place only, from a field of the value in another local;
//! - that local is an input the phrase never changes (not `changing`, never set,
//!   released or changed in place), or itself borrows a field, so the value, and
//!   with it the field, outlives every use of the local;
//! - nothing else ever sets, releases or changes the local.
//!
//! Such a local is then treated as an input is: read in place, copied when it is
//! given back or stored, never released.

use super::codegen::{inst_writes, written_locals};
use super::mir::{Function, Inst, Local, MTy, Operand, Rt, Rvalue};

/// Turns the field locals of `func` that can borrow into borrowed ones.
pub(crate) fn borrow_fields(func: &mut Function) {
    let written = written_locals(func);
    let mut stable: Vec<bool> = vec![false; func.locals.len()];
    for (i, p) in func.params.iter().enumerate() {
        let l = p.0 as usize;
        let changing = func.changing.get(i).copied().unwrap_or(true);
        stable[l] = func.locals[l] == MTy::Val && !changing && !written[l];
    }
    let sets = set_counts(func);
    // A borrowed local can be the value a further field is borrowed from.
    loop {
        let found: Vec<Local> = func
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter_map(|inst| match inst {
                Inst::Assign(l, Rvalue::Runtime(Rt::Field(..), args, _)) => match args.as_slice() {
                    [Operand::Local(from)] if stable[from.0 as usize] && !stable[l.0 as usize] && sets[l.0 as usize] == 1 => {
                        Some(*l)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if found.is_empty() {
            break;
        }
        for l in found {
            stable[l.0 as usize] = true;
            func.borrows.push(l);
        }
    }
    for inst in func.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if let Inst::Assign(l, Rvalue::Runtime(rt @ Rt::Field(..), _, _)) = inst {
            if func.borrows.contains(l) {
                if let Rt::Field(id, pos) = *rt {
                    *rt = Rt::FieldRef(id, pos);
                }
            }
        }
    }
}

/// How many places change each local: sets, releases, and the changes
/// `written_locals` counts, each place once.
fn set_counts(func: &Function) -> Vec<usize> {
    let mut counts = vec![0; func.locals.len()];
    for inst in func.blocks.iter().flat_map(|b| &b.insts) {
        inst_writes(inst, &mut |l| counts[l.0 as usize] += 1);
    }
    counts
}

#[cfg(test)]
mod tests {
    use crate::check::check_program_typed;
    use crate::native::lower_program;
    use crate::native::mir::{Inst, Rt, Rvalue};
    use crate::parser::parse_source;

    const TREE: &str = "a Tree is one of:\n    a Leaf with size (Integer)\n    a Node with left (Tree) and right (Tree)\n\n";

    /// For each phrase, how many fields it copies and how many it borrows.
    fn fields(src: &str) -> Vec<(usize, usize)> {
        let parsed = parse_source(src);
        let (_, info) = check_program_typed(&parsed.program, &parsed.tables, src);
        let module = lower_program(&parsed.program, &parsed.tables, &info, src).expect("the program lowers");
        let count = |f: &crate::native::mir::Function, want: fn(&Rt) -> bool| {
            f.blocks.iter().flat_map(|b| &b.insts).filter(|i| matches!(i, Inst::Assign(_, Rvalue::Runtime(rt, _, _)) if want(rt))).count()
        };
        module.functions[1..]
            .iter()
            .map(|f| (count(f, |rt| matches!(rt, Rt::Field(..))), count(f, |rt| matches!(rt, Rt::FieldRef(..)))))
            .collect()
    }

    #[test]
    fn a_phrase_that_only_reads_what_it_takes_apart_borrows_the_fields() {
        let src = format!(
            "{TREE}to find nodes in tree (Tree), giving Integer:\n    depending on tree:\n        Leaf with size s:\n            return s\n        Node with left l and right r:\n            return 1 plus (nodes in l) plus (nodes in r)\n\nsay nodes in (a new Leaf with size 1)\n"
        );
        assert_eq!(fields(&src), vec![(0, 2)]);
    }

    #[test]
    fn a_phrase_that_changes_what_it_takes_apart_copies_the_fields() {
        let src = format!(
            "{TREE}to find left of tree (Tree), giving Tree:\n    depending on tree:\n        Leaf with size s:\n            return tree\n        Node with left l and right r:\n            set tree to r\n            return l\n\nsay left of (a new Leaf with size 1)\n"
        );
        assert_eq!(fields(&src), vec![(2, 0)]);
    }

    #[test]
    fn a_field_bound_by_two_patterns_is_copied() {
        let src = format!(
            "{TREE}to find first of tree (Tree), giving Tree:\n    depending on tree:\n        Node with left t or Node with right t:\n            return t\n        Leaf with size s:\n            return tree\n\nsay first of (a new Leaf with size 1)\n"
        );
        assert_eq!(fields(&src), vec![(2, 0)]);
    }
}
