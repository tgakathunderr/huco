//! Variables and the blocks that own them (spec/02-grammar.md §2.4).
//!
//! A variable lives from its creation to the end of its block. A phrase call starts a
//! new frame: the phrase sees only its own inputs and variables, not the caller's.

use super::value::Value;

pub struct Var {
    pub name: String,
    pub value: Value,
    /// Made with `let`, a loop variable, or a phrase input not marked `changing`.
    pub fixed: bool,
}

pub struct Env {
    scopes: Vec<Vec<Var>>,
    /// The first scope of the current phrase call.
    base: usize,
}

impl Default for Env {
    fn default() -> Self {
        Self { scopes: vec![Vec::new()], base: 0 }
    }
}

impl Env {
    pub fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// Starts a phrase call; returns what `leave_frame` needs to restore the caller.
    pub fn enter_frame(&mut self) -> usize {
        let saved = self.base;
        self.base = self.scopes.len();
        self.scopes.push(Vec::new());
        saved
    }

    pub fn leave_frame(&mut self, saved: usize) {
        self.scopes.truncate(self.base);
        self.base = saved;
    }

    pub fn get(&self, name: &str) -> Option<&Var> {
        self.scopes[self.base..].iter().rev().flat_map(|s| s.iter().rev()).find(|v| v.name == name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Var> {
        self.scopes[self.base..].iter_mut().rev().flat_map(|s| s.iter_mut().rev()).find(|v| v.name == name)
    }

    /// Creates a variable in the innermost block.
    pub fn define(&mut self, name: &str, value: Value, fixed: bool) {
        let scope = self.scopes.last_mut().expect("there is always a scope");
        scope.retain(|v| v.name != name);
        scope.push(Var { name: name.to_string(), value, fixed });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_blocks_see_outer_variables_but_frames_do_not() {
        let mut env = Env::default();
        env.define("x", Value::Int(1), false);
        env.push_scope();
        assert!(env.get("x").is_some());
        env.define("y", Value::Int(2), false);
        let saved = env.enter_frame();
        assert!(env.get("x").is_none());
        env.leave_frame(saved);
        env.pop_scope();
        assert!(env.get("y").is_none());
        assert!(env.get("x").is_some());
    }
}
