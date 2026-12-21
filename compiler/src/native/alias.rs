//! When `let c be item j of bodies` can point into `bodies` instead of copying.
//!
//! `let` takes a copy, so a later change to `item j of bodies` must not show in
//! `c`. Copying costs an allocation, and when `bodies` is then changed the shared
//! record is copied again. Neither is needed when every use of `c` is a field read
//! that no statement in its scope can change: then native code keeps a pointer to
//! the record's fields, reads `x of c` with one load, and changes
//! `vx of item j of bodies` with a load and a store.
//!
//! The pointer stays valid because, when it is made, the list and the record are
//! made unshared (copied if they were shared), and nothing in the alias's scope
//! can share, replace or resize them again. The check is deliberately simple and
//! errs on the side of copying:
//! - the value is a record, reached from a variable through items at a whole-number
//!   variable or constant position, and fields;
//! - every use of the new name is `field of name`;
//! - no statement after the `let` (in the same block, nested blocks included)
//!   changes the variable at the root or a position variable, passes any of them
//!   to a phrase, or changes a place that could hold one of the fields read;
//! - nothing after it copies the record or anything holding it (`item j of bodies`
//!   or `bodies` used as a value), unless that is itself a `let` that points in;
//! - nothing after it runs in parallel, catches failures, matches cases or
//!   redefines any of these names.
//!
//! Phrases see only their own variables, so a call can change the root only
//! through an argument, which the check treats as a change of the whole root.

use crate::ast::{Call, Expr, ExprKind, Place, Stmt, StmtKind, TextSeg};

/// What the checker knows about expressions, as the check needs it.
pub(crate) trait Known {
    /// Whether the expression is a whole number.
    fn is_int(&self, e: &Expr) -> bool;
    /// Whether the expression is a record of a declared record type.
    fn is_record(&self, e: &Expr) -> bool;
    /// Whether a phrase call (or test) only reads its inputs: a built-in phrase
    /// with no `changing` input, giving back a number or Boolean, which cannot keep
    /// hold of the records it was given.
    fn reads_only(&self, _call: &Expr) -> bool {
        false
    }
}

/// A step of a path, as far as the check can tell where it goes.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Field(String),
    Item(Index),
}

#[derive(Clone, Debug, PartialEq)]
enum Index {
    Const(i64),
    Var(String),
    Unknown,
}

/// Where a path leads, as written: a root and steps, positions given by a constant
/// or a variable. Two equal keys lead to the same place while no position
/// variable changes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Key {
    root: String,
    steps: Vec<Step>,
}

/// The key of a place being changed, when every position in it is plain.
pub(crate) fn place_key(p: &Place) -> Option<Key> {
    let (root, steps) = place_path(p);
    plain(Key { root, steps })
}

fn plain(key: Key) -> Option<Key> {
    let unknown = key.steps.iter().any(|s| matches!(s, Step::Item(Index::Unknown)));
    (!unknown).then_some(key)
}

/// The variable a `let` points into, and whether anything in its scope changes it.
pub(crate) struct AliasPath {
    pub root: String,
    pub key: Key,
    pub changed: bool,
}

/// The variable `let name be value` can point into, if that is safe.
pub(crate) fn alias_for(name: &str, value: &Expr, rest: &[Stmt], known: &dyn Known) -> Option<AliasPath> {
    let (root, steps, indexes) = expr_path(value)?;
    let whole_numbers = indexes.iter().all(|i| matches!(i.kind, ExprKind::Integer(_)) || known.is_int(i));
    if steps.is_empty() || !whole_numbers || !known.is_record(value) {
        return None;
    }
    alias_at(name, Key { root, steps }, rest, known)
}

/// Whether `for each var in root, with position p` can point into the list at each
/// step instead of copying the item: the same check as for `let var be item p of
/// root` over the loop's body. The caller checks the items are records.
pub(crate) fn alias_for_loop(var: &str, root: &str, position: &str, body: &[Stmt], known: &dyn Known) -> Option<AliasPath> {
    let key = Key { root: root.to_string(), steps: vec![Step::Item(Index::Var(position.to_string()))] };
    alias_at(var, key, body, known)
}

fn alias_at(name: &str, key: Key, rest: &[Stmt], known: &dyn Known) -> Option<AliasPath> {
    let Key { root, steps } = plain(key)?;
    let index_vars: Vec<String> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Item(Index::Var(v)) => Some(v.clone()),
            _ => None,
        })
        .collect();
    let mut scan = Scan {
        alias: name,
        root: &root,
        depth: steps.len(),
        guarded: guarded(&root, &index_vars, name),
        reads: Vec::new(),
        writes: Vec::new(),
        ok: true,
        known,
        order: 0,
        loops: 0,
    };
    scan.block(rest);
    let changed = scan.writes.iter().any(|w| w.root == root);
    // A change that replaces the record or anything holding it would leave the
    // pointer dangling, whatever is read.
    let reshaped = scan.writes.iter().any(|w| w.root == root && w.steps.len() <= steps.len());
    if !scan.ok || reshaped {
        return None;
    }
    let safe = scan.reads.iter().all(|read| {
        let mut path: Vec<Step> = steps.clone();
        path.push(Step::Field(read.field.clone()));
        scan.writes.iter().all(|w| w.root != root || apart(&w.steps, &path) || read.before(w))
    });
    let key = Key { root: root.clone(), steps };
    safe.then_some(AliasPath { root, key, changed })
}

/// A field read through the alias, and when it happens.
struct Read {
    field: String,
    order: usize,
}

/// A place changed, and when it happens.
struct Write {
    root: String,
    steps: Vec<Step>,
    order: usize,
    /// Inside a loop within the alias's scope, so it may come before any read.
    looped: bool,
}

impl Read {
    /// Whether the read surely happens before the write each time the scope runs,
    /// so it sees the old value either way.
    fn before(&self, w: &Write) -> bool {
        !w.looped && self.order < w.order
    }
}

fn guarded(root: &str, index_vars: &[String], alias: &str) -> Vec<String> {
    let mut names = vec![root.to_string(), alias.to_string()];
    names.extend(index_vars.iter().cloned());
    names
}

/// Whether two paths from the same root surely lead to different places: at some
/// step they take different fields, or items at different constant positions.
fn apart(a: &[Step], b: &[Step]) -> bool {
    a.iter().zip(b).any(|pair| match pair {
        (Step::Field(x), Step::Field(y)) => x != y,
        (Step::Item(Index::Const(x)), Step::Item(Index::Const(y))) => x != y,
        _ => false,
    })
}

fn index_of(e: &Expr) -> Index {
    match &e.kind {
        ExprKind::Integer(text) => text.replace('_', "").parse().map_or(Index::Unknown, Index::Const),
        ExprKind::Name(n) => Index::Var(n.clone()),
        _ => Index::Unknown,
    }
}

/// A path written as an expression (`x of item i of bodies`): its root, its steps
/// and its index expressions.
fn expr_path(e: &Expr) -> Option<(String, Vec<Step>, Vec<&Expr>)> {
    match &e.kind {
        ExprKind::Name(n) => Some((n.clone(), Vec::new(), Vec::new())),
        ExprKind::Item { index, of } => expr_path(of).map(|(root, mut steps, mut indexes)| {
            steps.push(Step::Item(index_of(index)));
            indexes.push(index);
            (root, steps, indexes)
        }),
        ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => {
            expr_path(of).map(|(root, mut steps, indexes)| {
                steps.push(Step::Field(name.name.clone()));
                (root, steps, indexes)
            })
        }
        _ => None,
    }
}

/// A place being changed: `vx of item i of bodies`.
fn place_path(p: &Place) -> (String, Vec<Step>) {
    match p {
        Place::Name(id) => (id.name.clone(), Vec::new()),
        Place::Item { index, of } => {
            let (root, mut steps) = place_path(of);
            steps.push(Step::Item(index_of(index)));
            (root, steps)
        }
        Place::Field { name, of } | Place::Possessive { of, name } => {
            let (root, mut steps) = place_path(of);
            steps.push(Step::Field(name.name.clone()));
            (root, steps)
        }
    }
}

/// What the statements after the `let` do with the names involved.
struct Scan<'a> {
    alias: &'a str,
    root: &'a str,
    /// How many steps lead from the root to the record.
    depth: usize,
    known: &'a dyn Known,
    /// The root, the position variables and the alias: none may be redefined.
    guarded: Vec<String>,
    /// Fields read through the alias.
    reads: Vec<Read>,
    /// Places changed.
    writes: Vec<Write>,
    ok: bool,
    /// Counts reads and writes in the order they happen.
    order: usize,
    /// How many loops inside the scope enclose the statement being looked at.
    loops: usize,
}

impl Scan<'_> {
    fn block(&mut self, block: &[Stmt]) {
        for (k, stmt) in block.iter().enumerate() {
            match &stmt.kind {
                // Another `let` that points into the same root copies nothing.
                StmtKind::Let { name, value, .. } if self.points_in(&name.name, value, &block[k + 1..]) => {
                    if let Some((_, _, indexes)) = expr_path(value) {
                        indexes.into_iter().for_each(|i| self.expr(i));
                    }
                    self.defines(&name.name);
                }
                _ => self.stmt(stmt),
            }
        }
    }

    fn points_in(&self, name: &str, value: &Expr, rest: &[Stmt]) -> bool {
        expr_path(value).is_some_and(|(root, _, _)| root == self.root) && alias_for(name, value, rest, self.known).is_some()
    }

    fn defines(&mut self, name: &str) {
        if self.guarded.iter().any(|g| g == name) {
            self.ok = false;
        }
    }

    fn write(&mut self, place: &Place) {
        self.place_reads(place);
        let (root, steps) = place_path(place);
        if root == self.alias {
            self.ok = false;
        }
        self.push_write(root, steps);
    }

    fn push_write(&mut self, root: String, steps: Vec<Step>) {
        self.order += 1;
        self.writes.push(Write { root, steps, order: self.order, looped: self.loops > 0 });
    }

    /// A loop's parts, which may run again after anything in it.
    fn looped(&mut self, f: impl FnOnce(&mut Self)) {
        self.loops += 1;
        f(self);
        self.loops -= 1;
    }

    /// A whole variable is changed (or may be, by a phrase it is passed to).
    fn write_all(&mut self, name: &str) {
        self.push_write(name.to_string(), Vec::new());
        if self.guarded.iter().skip(2).any(|g| g == name) {
            self.ok = false; // a position variable changes
        }
    }

    fn place_reads(&mut self, place: &Place) {
        match place {
            Place::Name(id) => {
                if id.name == self.alias {
                    self.ok = false;
                }
            }
            Place::Item { index, of } => {
                self.expr(index);
                self.place_reads(of);
            }
            Place::Field { of, .. } | Place::Possessive { of, .. } => self.place_reads(of),
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Set { place, value, .. } => {
                self.expr(value);
                if let Place::Name(id) = place {
                    self.write_all(&id.name);
                }
                self.write(place);
            }
            StmtKind::Let { name, value, .. } => {
                self.expr(value);
                self.defines(&name.name);
            }
            StmtKind::Add { value, target } | StmtKind::Subtract { value, target } => {
                self.expr(value);
                self.write(target);
                self.write_name(target);
            }
            StmtKind::Multiply { target, by: value }
            | StmtKind::Divide { target, by: value }
            | StmtKind::RemoveItem { index: value, from: target }
            | StmtKind::Remove { value, from: target } => {
                self.expr(value);
                self.write(target);
                self.write_name(target);
            }
            StmtKind::Say(e) | StmtKind::Write(e) | StmtKind::Fail(e) | StmtKind::Check(e) => self.expr(e),
            StmtKind::Return(e) => e.iter().for_each(|e| self.expr(e)),
            StmtKind::Stop | StmtKind::Skip => {}
            StmtKind::Call(call) => self.call(call),
            StmtKind::Parallel(_) | StmtKind::OnGpu(_) => self.ok = false,
            _ => self.compound(stmt),
        }
    }

    /// `add 1 to i` changes a whole variable.
    fn write_name(&mut self, place: &Place) {
        if let Place::Name(id) = place {
            self.write_all(&id.name);
        }
    }

    fn compound(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::If { branches, otherwise } => {
                for b in branches {
                    self.expr(&b.cond);
                    self.block(&b.body);
                }
                otherwise.iter().for_each(|b| self.block(b));
            }
            StmtKind::While { cond, body } => self.looped(|s| {
                s.expr(cond);
                s.block(body);
            }),
            StmtKind::RepeatTimes { count, body } => {
                self.expr(count);
                self.looped(|s| s.block(body));
            }
            StmtKind::RepeatForever { body } => self.looped(|s| s.block(body)),
            StmtKind::ForEach { var, iter, position, body } => {
                self.expr(iter);
                self.defines(&var.name);
                position.iter().for_each(|p| self.defines(&p.name));
                self.looped(|s| s.block(body));
            }
            StmtKind::ForEachPair { key, value, iter, body } => {
                self.expr(iter);
                self.defines(&key.name);
                self.defines(&value.name);
                self.looped(|s| s.block(body));
            }
            StmtKind::ForRange { var, from, to, step, body } => {
                self.expr(from);
                self.expr(to);
                step.iter().for_each(|s| self.expr(s));
                self.defines(&var.name);
                self.looped(|s| s.block(body));
            }
            // Cases bind names, and `try` handlers can run part-way: copy instead.
            _ => self.ok = false,
        }
    }

    fn call(&mut self, call: &Call) {
        for arg in &call.args {
            if let Some((root, _, _)) = expr_path(arg) {
                self.write_all(&root);
            }
            self.expr(arg);
        }
    }

    /// An input to a phrase that only reads it: the root itself may be passed.
    fn read_only(&mut self, e: &Expr) {
        match expr_path(e) {
            Some((root, _, indexes)) if root == self.root => indexes.into_iter().for_each(|i| self.expr(i)),
            _ => self.expr(e),
        }
    }

    fn expr(&mut self, e: &Expr) {
        // A read from the root: copying the record (or what holds it) is not allowed.
        if let Some((root, steps, indexes)) = expr_path(e) {
            if root == self.root {
                if steps.len() <= self.depth {
                    self.ok = false;
                }
                indexes.into_iter().for_each(|i| self.expr(i));
                return;
            }
        }
        match &e.kind {
            ExprKind::Name(n) => {
                if n == self.alias {
                    self.ok = false; // a use other than a field read
                }
            }
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => match &of.kind {
                ExprKind::Name(n) if n == self.alias => {
                    self.order += 1;
                    self.reads.push(Read { field: name.name.clone(), order: self.order });
                }
                _ => self.expr(of),
            },
            ExprKind::Item { index, of } => {
                self.expr(index);
                self.expr(of);
            }
            ExprKind::Text(segs) => segs.iter().for_each(|s| {
                if let TextSeg::Expr(e) = s {
                    self.expr(e);
                }
            }),
            ExprKind::List(xs) | ExprKind::Set(xs) => xs.iter().for_each(|x| self.expr(x)),
            ExprKind::Map(pairs) => pairs.iter().for_each(|(k, v)| {
                self.expr(k);
                self.expr(v);
            }),
            ExprKind::New { fields, .. } => fields.iter().for_each(|(_, x)| self.expr(x)),
            ExprKind::Call(call) if self.known.reads_only(e) => call.args.iter().for_each(|a| self.read_only(a)),
            ExprKind::Predicate { subject, call, .. } if self.known.reads_only(e) => {
                self.read_only(subject);
                call.args.iter().for_each(|a| self.read_only(a));
            }
            ExprKind::Call(call) => self.call(call),
            ExprKind::Predicate { subject, call, .. } => {
                if let Some((root, _, _)) = expr_path(subject) {
                    self.write_all(&root);
                }
                self.expr(subject);
                self.call(call);
            }
            ExprKind::Neg(x) | ExprKind::Not(x) => self.expr(x),
            ExprKind::IsType { value: x, .. } | ExprKind::IsNothing { value: x, .. } | ExprKind::As { value: x, .. } => self.expr(x),
            ExprKind::Binary { left, right, .. } | ExprKind::Compare { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::Contains { container, element, .. } => {
                self.expr(container);
                self.expr(element);
            }
            ExprKind::OrElse { value, fallback } => {
                self.expr(value);
                self.expr(fallback);
            }
            ExprKind::Integer(_) | ExprKind::Decimal(_) | ExprKind::Bool(_) | ExprKind::Nothing | ExprKind::Empty(_) => {}
        }
    }
}

/// A name no program can use, for the view's stand-in alias.
const VIEW_ALIAS: &str = " view";
const VIEW_POSITION: &str = " view position";

/// Whether a loop can read the records of the list in `root` through a view made
/// before it (see `lower_alias`): a pointer to each record's fields, made once.
/// That is the check for a `let` pointing at one item, over the whole loop, for an
/// item no statement names: nothing in the loop may copy, replace or resize any
/// item or the list. Gives whether the loop changes the list's records.
pub(crate) fn view_for(root: &str, region: &[Stmt], known: &dyn Known) -> Option<bool> {
    let key = Key { root: root.to_string(), steps: vec![Step::Item(Index::Var(VIEW_POSITION.to_string()))] };
    alias_at(VIEW_ALIAS, key, region, known).map(|found| found.changed)
}

/// The lists `let name be item i of list` reads from, anywhere in `region`, with
/// one such `let`'s value for each.
pub(crate) fn item_lets(region: &[Stmt]) -> Vec<(String, &Expr)> {
    let mut found: Vec<(String, &Expr)> = Vec::new();
    for stmt in region {
        if let StmtKind::Let { value, .. } = &stmt.kind {
            if let ExprKind::Item { of, .. } = &value.kind {
                if let ExprKind::Name(root) = &of.kind {
                    if !found.iter().any(|(r, _)| r == root) {
                        found.push((root.clone(), value));
                    }
                }
            }
        }
        for block in nested_blocks(stmt) {
            for (root, value) in item_lets(block) {
                if !found.iter().any(|(r, _)| *r == root) {
                    found.push((root, value));
                }
            }
        }
    }
    found
}

/// The blocks inside a statement.
fn nested_blocks(stmt: &Stmt) -> Vec<&[Stmt]> {
    match &stmt.kind {
        StmtKind::If { branches, otherwise } => {
            branches.iter().map(|b| b.body.as_slice()).chain(otherwise.iter().map(Vec::as_slice)).collect()
        }
        StmtKind::While { body, .. }
        | StmtKind::RepeatTimes { body, .. }
        | StmtKind::RepeatForever { body }
        | StmtKind::ForEach { body, .. }
        | StmtKind::ForEachPair { body, .. }
        | StmtKind::ForRange { body, .. } => vec![body.as_slice()],
        _ => Vec::new(),
    }
}

/// Whether a statement is a loop.
pub(crate) fn is_loop(stmt: &Stmt) -> bool {
    matches!(
        stmt.kind,
        StmtKind::While { .. }
            | StmtKind::RepeatTimes { .. }
            | StmtKind::RepeatForever { .. }
            | StmtKind::ForEach { .. }
            | StmtKind::ForEachPair { .. }
            | StmtKind::ForRange { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_source;

    /// The statements of a program, and whether `let c be …` (the first `let`) may alias.
    fn aliases(src: &str) -> bool {
        let parsed = parse_source(src);
        let Some(crate::ast::Item::Stmt(_)) = parsed.program.items.first() else { panic!("expected statements") };
        let stmts: Vec<Stmt> = parsed
            .program
            .items
            .iter()
            .filter_map(|i| match i {
                crate::ast::Item::Stmt(s) => Some((**s).clone()),
                _ => None,
            })
            .collect();
        let at = stmts.iter().position(|s| matches!(s.kind, StmtKind::Let { .. })).expect("a let");
        let StmtKind::Let { name, value, .. } = &stmts[at].kind else { unreachable!() };
        alias_for(&name.name, value, &stmts[at + 1..], &Everything).is_some()
    }

    /// Takes every position as a whole number and every value as a record.
    struct Everything;

    impl Known for Everything {
        fn is_int(&self, _: &Expr) -> bool {
            true
        }
        fn is_record(&self, _: &Expr) -> bool {
            true
        }
    }

    const SETUP: &str = "set j to 1\nset xs to a list of 1\n";

    /// The statements of a program after `SETUP`, and whether a view of `xs` is safe
    /// over them (and whether they change it).
    fn view(body: &str) -> Option<bool> {
        let parsed = parse_source(&format!("{SETUP}{body}"));
        let stmts: Vec<Stmt> = parsed
            .program
            .items
            .iter()
            .filter_map(|i| match i {
                crate::ast::Item::Stmt(s) => Some((**s).clone()),
                _ => None,
            })
            .skip(2)
            .collect();
        assert_eq!(item_lets(&stmts).first().map(|(root, _)| root.as_str()), Some("xs"));
        view_for("xs", &stmts, &Everything)
    }

    #[test]
    fn a_loop_that_changes_fields_of_items_can_use_a_view() {
        let pairs = "for each i from 1 to 2:\n    let b be item i of xs\n    for each k from i to 2:\n        let c be item k of xs\n        add x of c to vx of item i of xs\n        say x of b\n";
        assert_eq!(view(pairs), Some(true));
        assert_eq!(view("for each i from 1 to 2:\n    let b be item i of xs\n    say x of b\n"), Some(false));
    }

    #[test]
    fn a_loop_that_copies_replaces_or_resizes_items_has_no_view() {
        let lets = "for each i from 1 to 2:\n    let b be item i of xs\n    say x of b\n";
        assert_eq!(view(&format!("{lets}    say item 1 of xs\n")), None);
        assert_eq!(view(&format!("{lets}    set item 2 of xs to b\n")), None);
        assert_eq!(view(&format!("{lets}    remove item 1 from xs\n")), None);
        assert_eq!(view(&format!("{lets}    say xs\n")), None);
    }

    #[test]
    fn field_reads_with_unrelated_changes_alias() {
        assert!(aliases(&format!("{SETUP}let c be item j of xs\nsay x of c\nadd 1 to vx of item j of xs\nsay y of c\n")));
    }

    #[test]
    fn a_change_to_a_field_read_through_the_alias_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nadd 1 to x of item 2 of xs\nsay x of c\n")));
    }

    #[test]
    fn a_change_to_the_position_variable_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nadd 1 to j\nsay x of c\n")));
    }

    #[test]
    fn a_change_to_the_whole_root_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nremove item 1 from xs\nsay x of c\n")));
    }

    #[test]
    fn a_use_other_than_a_field_read_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nsay c\n")));
    }

    #[test]
    fn passing_the_root_to_a_phrase_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nsay length of xs\nsay x of c\n")));
    }

    #[test]
    fn copying_the_record_in_scope_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nset d to item j of xs\nsay x of c\n")));
    }

    #[test]
    fn using_the_whole_root_in_scope_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nfor each p in xs:\n    say x of c\n")));
    }

    #[test]
    fn a_nested_let_that_points_in_is_not_a_copy() {
        let src = format!("{SETUP}let c be item j of xs\nfor each k from 1 to 2:\n    let d be item k of xs\n    say x of d\n    say y of c\n");
        assert!(aliases(&src));
    }

    #[test]
    fn a_change_at_another_constant_position_aliases() {
        assert!(aliases(&format!("{SETUP}let c be item 1 of xs\nadd 1 to x of item 2 of xs\nsay x of c\n")));
    }

    #[test]
    fn a_read_before_a_change_of_the_same_field_aliases() {
        assert!(aliases(&format!("{SETUP}let c be item j of xs\nset x of item j of xs to x of c plus 1\n")));
    }

    #[test]
    fn a_read_after_a_change_of_the_same_field_copies() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nadd 1 to x of item j of xs\nsay x of c\n")));
    }

    #[test]
    fn a_change_in_a_loop_before_a_read_copies() {
        let src = format!("{SETUP}let c be item j of xs\nrepeat 2 times:\n    say x of c\n    add 1 to x of item j of xs\n");
        assert!(!aliases(&src));
    }

    #[test]
    fn replacing_the_record_copies_even_without_reads() {
        assert!(!aliases(&format!("{SETUP}let c be item j of xs\nset item j of xs to 2\nadd 1 to x of item j of xs\n")));
    }

    fn loop_aliases(body: &str) -> bool {
        let src = format!("{SETUP}repeat 1 times:\n{body}");
        let parsed = parse_source(&src);
        let stmts: Vec<Stmt> = parsed.program.items.iter().filter_map(|i| match i {
            crate::ast::Item::Stmt(s) => Some((**s).clone()),
            _ => None,
        }).collect();
        let Some(StmtKind::RepeatTimes { body, .. }) = stmts.last().map(|s| &s.kind) else { panic!("a loop") };
        alias_for_loop("b", "xs", "p", body, &Everything).is_some()
    }

    #[test]
    fn a_loop_that_updates_each_item_from_its_own_fields_aliases() {
        assert!(loop_aliases("    set x of item p of xs to x of b plus vx of b\n    set y of item p of xs to y of b\n"));
    }

    #[test]
    fn a_loop_that_adds_to_the_list_copies() {
        assert!(!loop_aliases("    say x of b\n    add 1 to xs\n"));
    }
}
