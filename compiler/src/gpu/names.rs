//! Walking statements: every statement in a block, and the variable names a
//! block mentions.

use crate::ast::{Expr, ExprKind, Place, Stmt, StmtKind, TextSeg};

/// Calls `f` on every statement in `block`, nested ones included.
pub fn each_stmt(block: &[Stmt], f: &mut dyn FnMut(&Stmt)) {
    for stmt in block {
        f(stmt);
        for inner in blocks_of(stmt) {
            each_stmt(inner, f);
        }
    }
}

/// The blocks directly inside a statement.
fn blocks_of(stmt: &Stmt) -> Vec<&[Stmt]> {
    match &stmt.kind {
        StmtKind::If { branches, otherwise } => {
            branches.iter().map(|b| b.body.as_slice()).chain(otherwise.iter().map(Vec::as_slice)).collect()
        }
        StmtKind::While { body, .. }
        | StmtKind::RepeatTimes { body, .. }
        | StmtKind::RepeatForever { body }
        | StmtKind::ForEach { body, .. }
        | StmtKind::ForEachPair { body, .. }
        | StmtKind::ForRange { body, .. }
        | StmtKind::Parallel(body)
        | StmtKind::OnGpu(body) => vec![body.as_slice()],
        StmtKind::Depending { cases, otherwise, .. } => {
            cases.iter().map(|c| c.body.as_slice()).chain(otherwise.iter().map(Vec::as_slice)).collect()
        }
        StmtKind::Try { body, handler, .. } => vec![body.as_slice(), handler.as_slice()],
        _ => Vec::new(),
    }
}

/// Every variable name a statement mentions, in expressions and as the root of
/// a place it changes, each once.
pub fn mentioned(stmt: &Stmt) -> Vec<String> {
    let mut names = Vec::new();
    let mut add = |n: &str| {
        if !names.iter().any(|m| m == n) {
            names.push(n.to_string());
        }
    };
    each_stmt(std::slice::from_ref(stmt), &mut |s| {
        for e in exprs_of(s) {
            expr_names(e, &mut add);
        }
        for p in places_of(s) {
            place_names(p, &mut add);
        }
    });
    names
}

fn exprs_of(stmt: &Stmt) -> Vec<&Expr> {
    match &stmt.kind {
        StmtKind::Set { value, .. } | StmtKind::Let { value, .. } => vec![value],
        StmtKind::Add { value, .. } | StmtKind::Subtract { value, .. } | StmtKind::Remove { value, .. } => vec![value],
        StmtKind::Multiply { by, .. } | StmtKind::Divide { by, .. } => vec![by],
        StmtKind::RemoveItem { index, .. } => vec![index],
        StmtKind::Say(e) | StmtKind::Write(e) | StmtKind::Fail(e) | StmtKind::Check(e) => vec![e],
        StmtKind::Return(e) => e.iter().collect(),
        StmtKind::If { branches, .. } => branches.iter().map(|b| &b.cond).collect(),
        StmtKind::While { cond, .. } => vec![cond],
        StmtKind::RepeatTimes { count, .. } => vec![count],
        StmtKind::ForEach { iter, .. } | StmtKind::ForEachPair { iter, .. } => vec![iter],
        StmtKind::ForRange { from, to, step, .. } => [from, to].into_iter().chain(step.iter()).collect(),
        StmtKind::Depending { subject, .. } => vec![subject],
        StmtKind::Call(call) => call.args.iter().collect(),
        _ => Vec::new(),
    }
}

fn places_of(stmt: &Stmt) -> Vec<&Place> {
    match &stmt.kind {
        StmtKind::Set { place, .. } => vec![place],
        StmtKind::Add { target, .. }
        | StmtKind::Subtract { target, .. }
        | StmtKind::Multiply { target, .. }
        | StmtKind::Divide { target, .. } => vec![target],
        StmtKind::RemoveItem { from, .. } | StmtKind::Remove { from, .. } => vec![from],
        _ => Vec::new(),
    }
}

fn place_names(place: &Place, add: &mut dyn FnMut(&str)) {
    match place {
        Place::Name(id) => add(&id.name),
        Place::Item { index, of } => {
            expr_names(index, add);
            place_names(of, add);
        }
        Place::Field { of, .. } | Place::Possessive { of, .. } => place_names(of, add),
    }
}

fn expr_names(e: &Expr, add: &mut dyn FnMut(&str)) {
    match &e.kind {
        ExprKind::Name(n) => add(n),
        ExprKind::Text(segs) => segs.iter().for_each(|s| {
            if let TextSeg::Expr(x) = s {
                expr_names(x, add);
            }
        }),
        ExprKind::List(xs) | ExprKind::Set(xs) => xs.iter().for_each(|x| expr_names(x, add)),
        ExprKind::Map(pairs) => pairs.iter().for_each(|(k, v)| {
            expr_names(k, add);
            expr_names(v, add);
        }),
        ExprKind::New { fields, .. } => fields.iter().for_each(|(_, x)| expr_names(x, add)),
        ExprKind::Item { index, of } => {
            expr_names(index, add);
            expr_names(of, add);
        }
        ExprKind::Field { of, .. } | ExprKind::Possessive { of, .. } => expr_names(of, add),
        ExprKind::Call(call) => call.args.iter().for_each(|x| expr_names(x, add)),
        ExprKind::Predicate { subject, call, .. } => {
            expr_names(subject, add);
            call.args.iter().for_each(|x| expr_names(x, add));
        }
        ExprKind::Neg(x) | ExprKind::Not(x) => expr_names(x, add),
        ExprKind::Binary { left, right, .. } | ExprKind::Compare { left, right, .. } => {
            expr_names(left, add);
            expr_names(right, add);
        }
        ExprKind::IsType { value, .. } | ExprKind::IsNothing { value, .. } | ExprKind::As { value, .. } => expr_names(value, add),
        ExprKind::Contains { container, element, .. } => {
            expr_names(container, add);
            expr_names(element, add);
        }
        ExprKind::OrElse { value, fallback } => {
            expr_names(value, add);
            expr_names(fallback, add);
        }
        ExprKind::Integer(_) | ExprKind::Decimal(_) | ExprKind::Bool(_) | ExprKind::Nothing | ExprKind::Empty(_) => {}
    }
}
