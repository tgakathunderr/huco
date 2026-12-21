//! Prints the syntax tree as compact S-expressions, for `huco parse` and for tests.

use crate::ast::*;
use crate::parser::Tables;

pub struct Printer<'t> {
    tables: &'t Tables,
}

impl<'t> Printer<'t> {
    pub fn new(tables: &'t Tables) -> Self {
        Self { tables }
    }

    pub fn program(&self, program: &Program) -> String {
        let mut out = String::new();
        for item in &program.items {
            self.item(item, &mut out);
        }
        out
    }

    fn item(&self, item: &Item, out: &mut String) {
        match item {
            Item::Stmt(s) => self.stmt(s, 0, out),
            Item::Phrase(p) => {
                let giving = p.sig.giving.as_ref().map(|t| format!(" giving {t}")).unwrap_or_default();
                out.push_str(&format!("(phrase {:?} \"{}\"{giving})\n", p.sig.kind, p.sig.display()));
                self.block(&p.body, 1, out);
            }
            Item::Record(r) => {
                let fields: Vec<String> = r.fields.iter().map(|f| format!("({} {})", f.name.name, f.ty)).collect();
                out.push_str(&format!("(record {} {})\n", r.name.name, fields.join(" ")));
            }
            Item::Choice(c) => {
                let options: Vec<String> = c
                    .options
                    .iter()
                    .map(|o| match o {
                        ChoiceOption::Plain(n) => n.name.clone(),
                        ChoiceOption::Data { name, fields } => {
                            let fs: Vec<String> = fields.iter().map(|(f, t)| format!("({} {t})", f.name)).collect();
                            format!("({} {})", name.name, fs.join(" "))
                        }
                    })
                    .collect();
                out.push_str(&format!("(choice {} {})\n", c.name.name, options.join(" ")));
            }
            Item::Test(t) => {
                out.push_str(&format!("(test {:?})\n", t.name));
                self.block(&t.body, 1, out);
            }
            Item::Use(m) => out.push_str(&format!("(use {})\n", m.name)),
        }
    }

    fn block(&self, block: &Block, depth: usize, out: &mut String) {
        for s in block {
            self.stmt(s, depth, out);
        }
    }

    fn line(&self, depth: usize, text: String, out: &mut String) {
        out.push_str(&"  ".repeat(depth));
        out.push_str(&text);
        out.push('\n');
    }

    /// One statement; nested blocks are printed indented below it.
    pub fn stmt(&self, s: &Stmt, depth: usize, out: &mut String) {
        let e = |x: &Expr| self.expr(x);
        let p = |x: &Place| self.place(x);
        let ty = |t: &Option<Type>| t.as_ref().map(|t| format!(" ({t})")).unwrap_or_default();
        let text = match &s.kind {
            StmtKind::Set { place, ty: t, value } => format!("(set {}{} {})", p(place), ty(t), e(value)),
            StmtKind::Let { name, ty: t, value } => format!("(let {}{} {})", name.name, ty(t), e(value)),
            StmtKind::Add { value, target } => format!("(add {} {})", e(value), p(target)),
            StmtKind::Subtract { value, target } => format!("(subtract {} {})", e(value), p(target)),
            StmtKind::Multiply { target, by } => format!("(multiply {} {})", p(target), e(by)),
            StmtKind::Divide { target, by } => format!("(divide {} {})", p(target), e(by)),
            StmtKind::RemoveItem { index, from } => format!("(remove-item {} {})", e(index), p(from)),
            StmtKind::Remove { value, from } => format!("(remove {} {})", e(value), p(from)),
            StmtKind::Say(x) => format!("(say {})", e(x)),
            StmtKind::Write(x) => format!("(write {})", e(x)),
            StmtKind::Fail(x) => format!("(fail {})", e(x)),
            StmtKind::Return(x) => format!("(return{})", x.as_ref().map(|x| format!(" {}", e(x))).unwrap_or_default()),
            StmtKind::Stop => "(stop)".into(),
            StmtKind::Skip => "(skip)".into(),
            StmtKind::Check(x) => format!("(check {})", e(x)),
            StmtKind::Call(c) => self.call(c, None),
            _ => return self.compound(s, depth, out),
        };
        self.line(depth, text, out);
    }

    fn compound(&self, s: &Stmt, depth: usize, out: &mut String) {
        let e = |x: &Expr| self.expr(x);
        let (head, blocks): (String, Vec<(Option<String>, &Block)>) = match &s.kind {
            StmtKind::If { branches, otherwise } => {
                let mut blocks: Vec<(Option<String>, &Block)> =
                    branches.iter().map(|b| (Some(format!("when {}", e(&b.cond))), &b.body)).collect();
                if let Some(o) = otherwise {
                    blocks.push((Some("otherwise".into()), o));
                }
                ("(if)".into(), blocks)
            }
            StmtKind::While { cond, body } => (format!("(while {})", e(cond)), vec![(None, body)]),
            StmtKind::RepeatTimes { count, body } => (format!("(repeat {})", e(count)), vec![(None, body)]),
            StmtKind::RepeatForever { body } => ("(repeat forever)".into(), vec![(None, body)]),
            StmtKind::ForEach { var, iter, position, body } => {
                let pos = position.as_ref().map(|p| format!(" position {}", p.name)).unwrap_or_default();
                (format!("(for-each {} {}{pos})", var.name, e(iter)), vec![(None, body)])
            }
            StmtKind::ForEachPair { key, value, iter, body } => {
                (format!("(for-each {} {} {})", key.name, value.name, e(iter)), vec![(None, body)])
            }
            StmtKind::ForRange { var, from, to, step, body } => {
                let by = step.as_ref().map(|s| format!(" by {}", e(s))).unwrap_or_default();
                (format!("(for {} from {} to {}{by})", var.name, e(from), e(to)), vec![(None, body)])
            }
            StmtKind::Depending { subject, cases, otherwise } => {
                let mut blocks: Vec<(Option<String>, &Block)> =
                    cases.iter().map(|c| (Some(format!("case {}", case_patterns(&c.patterns))), &c.body)).collect();
                if let Some(o) = otherwise {
                    blocks.push((Some("anything else".into()), o));
                }
                (format!("(depending {})", e(subject)), blocks)
            }
            StmtKind::Try { body, problem, handler } => {
                let with = problem.as_ref().map(|p| format!(" with {}", p.name)).unwrap_or_default();
                ("(try)".into(), vec![(None, body), (Some(format!("if it fails{with}")), handler)])
            }
            StmtKind::Parallel(body) => ("(at the same time)".into(), vec![(None, body)]),
            StmtKind::OnGpu(body) => ("(on the graphics card)".into(), vec![(None, body)]),
            _ => unreachable!("simple statements are printed by `stmt`"),
        };
        self.line(depth, head, out);
        for (label, block) in blocks {
            let inner = match label {
                Some(label) => {
                    self.line(depth + 1, format!("{label}:"), out);
                    depth + 2
                }
                None => depth + 1,
            };
            self.block(block, inner, out);
        }
    }

    pub fn place(&self, place: &Place) -> String {
        match place {
            Place::Name(n) => n.name.clone(),
            Place::Item { index, of } => format!("(item {} {})", self.expr(index), self.place(of)),
            Place::Field { name, of } | Place::Possessive { of, name } => format!("(field {} {})", name.name, self.place(of)),
        }
    }

    fn call(&self, call: &Call, subject: Option<String>) -> String {
        let pattern = self.tables.phrases[call.phrases[0]].call_text();
        let mut args: Vec<String> = subject.into_iter().collect();
        args.extend(call.args.iter().map(|a| self.expr(a)));
        let args: String = args.iter().map(|a| format!(" {a}")).collect();
        format!("(call \"{pattern}\"{args})")
    }

    pub fn expr(&self, x: &Expr) -> String {
        let e = |x: &Expr| self.expr(x);
        let list = |xs: &[Expr]| xs.iter().map(|x| format!(" {}", self.expr(x))).collect::<String>();
        match &x.kind {
            ExprKind::Integer(t) | ExprKind::Decimal(t) => t.clone(),
            ExprKind::Text(segs) => text(segs, self),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Nothing => "nothing".into(),
            ExprKind::Name(n) => n.clone(),
            ExprKind::List(xs) => format!("(list{})", list(xs)),
            ExprKind::Set(xs) => format!("(set{})", list(xs)),
            ExprKind::Map(kvs) => {
                let entries: String = kvs.iter().map(|(k, v)| format!(" ({} {})", e(k), e(v))).collect();
                format!("(map{entries})")
            }
            ExprKind::Empty(kind) => match kind {
                EmptyKind::List(t) => format!("(empty-list{})", t.as_ref().map(|t| format!(" {t}")).unwrap_or_default()),
                EmptyKind::Set(t) => format!("(empty-set{})", t.as_ref().map(|t| format!(" {t}")).unwrap_or_default()),
                EmptyKind::Map(t) => format!("(empty-map{})", t.as_ref().map(|(k, v)| format!(" {k} {v}")).unwrap_or_default()),
            },
            ExprKind::New { ty, fields } => {
                let fs: String = fields.iter().map(|(f, v)| format!(" ({} {})", f.name, e(v))).collect();
                format!("(new {}{fs})", ty.name)
            }
            ExprKind::Item { index, of } => format!("(item {} {})", e(index), e(of)),
            ExprKind::Field { name, of } | ExprKind::Possessive { of, name } => format!("(field {} {})", name.name, e(of)),
            ExprKind::Call(c) => self.call(c, None),
            ExprKind::Predicate { subject, call, negated } => {
                let c = self.call(call, Some(e(subject)));
                if *negated { format!("(not {c})") } else { c }
            }
            ExprKind::Neg(x) => format!("(neg {})", e(x)),
            ExprKind::Not(x) => format!("(not {})", e(x)),
            ExprKind::Binary { op, left, right } => format!("({} {} {})", bin_op(*op), e(left), e(right)),
            ExprKind::Compare { op, left, right } => format!("({} {} {})", cmp_op(*op), e(left), e(right)),
            ExprKind::IsType { value, ty, negated } => format!("({} {} {ty})", if *negated { "is-not" } else { "is" }, e(value)),
            ExprKind::IsNothing { value, negated } => format!("({} {})", if *negated { "is-something" } else { "is-nothing" }, e(value)),
            ExprKind::Contains { container, element, negated } => {
                format!("({} {} {})", if *negated { "lacks" } else { "contains" }, e(container), e(element))
            }
            ExprKind::As { value, ty } => format!("(as {} {ty})", e(value)),
            ExprKind::OrElse { value, fallback } => format!("(or-else {} {})", e(value), e(fallback)),
        }
    }
}

fn text(segs: &[TextSeg], printer: &Printer) -> String {
    let body: String = segs
        .iter()
        .map(|s| match s {
            TextSeg::Lit(l) => l.escape_debug().to_string(),
            TextSeg::Expr(x) => format!("{{{}}}", printer.expr(x)),
        })
        .collect();
    format!("\"{body}\"")
}

fn case_patterns(patterns: &[CasePattern]) -> String {
    patterns
        .iter()
        .map(|p| match p {
            CasePattern::Number { text, .. } => text.clone(),
            CasePattern::Text(t) => format!("{t:?}"),
            CasePattern::Bool(b) => b.to_string(),
            CasePattern::Nothing => "nothing".into(),
            CasePattern::Option(n) => n.name.clone(),
            CasePattern::Data { ty, bindings } => {
                let bs: String = bindings.iter().map(|(f, v)| format!(" {}={}", f.name, v.name)).collect();
                format!("({}{bs})", ty.name)
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn bin_op(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Concat => "followed-by",
        BinOp::And => "and",
        BinOp::Or => "or",
    }
}

fn cmp_op(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "=",
        CmpOp::Ne => "!=",
        CmpOp::Lt => "<",
        CmpOp::Gt => ">",
        CmpOp::Le => "<=",
        CmpOp::Ge => ">=",
    }
}
