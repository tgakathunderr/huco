//! Which phrases can run while a failure would be caught (`try`, `or else`,
//! parallel blocks), for `huco build`.
//!
//! A failure outside every `try` ends the program on the spot, inside the runtime.
//! So a phrase that never runs inside a `try` (no call to it, direct or through
//! other phrases, is made from a `try` region) never gives back a failure: it is
//! built without the failure bit and the checks after each call that go with it,
//! as fast as if the program caught nothing.

use super::mir::{Block, Inst, Module, Rvalue};

/// The phrases a block calls.
fn callees(block: &Block) -> impl Iterator<Item = usize> + '_ {
    block.insts.iter().filter_map(|inst| match inst {
        Inst::Assign(_, Rvalue::Call(id, _)) | Inst::Do(Rvalue::Call(id, _)) => Some(id.0 as usize),
        _ => None,
    })
}

/// For each phrase: can it run while a failure would be caught?
pub(super) fn catching_phrases(m: &Module) -> Vec<bool> {
    let mut catching = vec![false; m.functions.len()];
    if !m.catches {
        return catching;
    }
    let mut work: Vec<usize> = m
        .functions
        .iter()
        .flat_map(|f| f.blocks.iter().filter(|b| b.on_fail.is_some()).flat_map(callees))
        .collect();
    while let Some(id) = work.pop() {
        if !std::mem::replace(&mut catching[id], true) {
            work.extend(m.functions[id].blocks.iter().flat_map(callees));
        }
    }
    catching
}

#[cfg(test)]
mod tests {
    use super::catching_phrases;
    use crate::check::check_program_typed;
    use crate::native::lower_program;
    use crate::parser::parse_source;

    fn catching(src: &str) -> Vec<bool> {
        let parsed = parse_source(src);
        let (_, info) = check_program_typed(&parsed.program, &parsed.tables, src);
        catching_phrases(&lower_program(&parsed.program, &parsed.tables, &info, src).expect("the program lowers"))
    }

    const PHRASES: &str = "to find twice of n (Integer), giving Integer:\n    return n times 2\n\n\
        to find outer of n (Integer), giving Integer:\n    return twice of n\n\n";

    #[test]
    fn a_program_that_catches_nothing_has_no_catching_phrases() {
        let found = catching(&format!("{PHRASES}say outer of 3\n"));
        assert!(found.iter().all(|&c| !c));
    }

    #[test]
    fn phrases_called_outside_every_try_do_not_catch() {
        let found = catching(&format!("{PHRASES}set n to \"4\" as Integer or else 0\nsay outer of n\n"));
        assert_eq!(found, vec![false, false, false]);
    }

    #[test]
    fn a_phrase_called_in_a_try_catches_and_so_does_what_it_calls() {
        // Function 0 is the main program; then `twice` and `outer`, called through `outer`.
        let src = format!("{PHRASES}try:\n    say outer of 3\nif it fails:\n    say \"no\"\n");
        assert_eq!(catching(&src), vec![false, true, true]);
    }
}
