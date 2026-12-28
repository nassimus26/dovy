// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Which locals of a body have a test that could be settled, found in one
//! pass over it. The answer of a test is known when something else says
//! something of what it names: another test, a value given to it, a type.
//! Locals said something of together are of one group; a group with a test
//! and nothing more has none to settle. Following the facts of a body
//! costs far more than this look, and most bodies have no such group. The
//! compiler written in Dovy does the same (`compiler/src/check/near.dovy`).

use super::inferred::infers;
use super::stated::{Counted, counted_after, is_bound, is_counted, keeps_count};
use super::{BodyCk, field_of, is_list, keeps_floats};
use crate::check::opaque::written_at;
use crate::contracts::kinds::own_eq;
use crate::effects::children;
use crate::{AdtKind, Arm, BinOp, Builtin, ExprId, ExprKind, Lit, LocalId, PatKind, Stmt, Ty, UnOp};

pub(super) struct Near {
    /// The groups: a local leads to another one of its group, or is itself.
    leads: Vec<usize>,
    said: Vec<u32>,
    asked: Vec<bool>,
    /// A test names no local, and what a function says of its result could
    /// settle it.
    whole: bool,
    /// A local of each test of what a text or an enum is.
    same: Vec<LocalId>,
}

impl Near {
    fn head(&mut self, l: LocalId) -> usize {
        let mut at = l.0 as usize;
        while self.leads[at] != at {
            self.leads[at] = self.leads[self.leads[at]];
            at = self.leads[at];
        }
        at
    }

    /// `times` things are said of `locals` together, by a test or not.
    fn say(&mut self, locals: &[LocalId], test: bool, times: u32) {
        let Some(&first) = locals.first() else { return };
        let first = self.head(first);
        for &l in locals {
            let other = self.head(l);
            if other != first {
                self.leads[other] = first;
                self.said[first] += self.said[other];
                self.asked[first] |= self.asked[other];
            }
        }
        self.said[first] += times;
        self.asked[first] |= test;
    }

    pub fn has(&self, l: LocalId) -> bool {
        let mut at = l.0 as usize;
        while self.leads[at] != at {
            at = self.leads[at];
        }
        self.asked[at] && self.said[at] > 1
    }

    pub fn has_any(&self) -> bool {
        (0..self.leads.len()).any(|l| self.leads[l] == l && self.asked[l] && self.said[l] > 1)
    }

    /// Whether a test of what a text or an enum is could be settled.
    pub fn has_same(&self) -> bool {
        self.same.iter().any(|l| self.has(*l))
    }

    /// Something is asked of what `of` are.
    fn asks_what(&mut self, of: &[LocalId]) {
        self.same.extend(of.first());
        self.test(of, false, false);
    }

    /// The groups of the body, or none where a call says something of its
    /// result, which is then followed whole.
    pub fn of(ck: &BodyCk) -> Option<Near> {
        let count = ck.body.locals.len();
        let mut near = Near {
            leads: (0..count).collect(),
            said: vec![0; count],
            asked: vec![false; count],
            whole: false,
            same: Vec::new(),
        };
        for m in &ck.met {
            near.say(&[m.0], false, 1);
        }
        for (at, x) in ck.body.exprs.iter().enumerate() {
            match &x.kind {
                ExprKind::Block { stmts, .. } => stmts.iter().for_each(|s| near.stmt(ck, s)),
                ExprKind::Call { func, .. } if ck.has_clause(*func, true) => return None,
                // What a predicate says is of whole values, followed
                // wherever they go (32.7).
                ExprKind::Call { func, .. } if ck.cx.hir.predicates.contains(func) => return None,
                ExprKind::Call { func, receiver: Some(r), args, .. } if has_count(ck, ck.ty(*r)) => {
                    let mut of = Vec::new();
                    if !reads(ck, *r, &mut of) {
                        continue;
                    }
                    match (ck.cx.hir.func(*func).name.rsplit('.').next().unwrap_or_default(), args.first()) {
                        ("isEmpty", _) => near.test(&of, tells(ck, *r), false),
                        ("get" | "set", Some(i)) if is_list(ck, ck.ty(*r)) => near.say_of(ck, i.1, of),
                        (_, first) => match counted_after(ck, *func) {
                            None | Some(Counted::By(0)) => {}
                            Some(how) => {
                                let had = of.len();
                                if !matches!(how, Counted::Plus) || !first.is_some_and(|a| reads(ck, a.1, &mut of)) {
                                    of.truncate(had);
                                }
                                near.say(&of, false, 1);
                            }
                        },
                    }
                }
                ExprKind::Call { func, .. } if is_bound(ck, *func) => {
                    let mut of = Vec::new();
                    reads_call(ck, &x.kind, &mut of);
                    near.say(&of, false, 1);
                }
                ExprKind::Binary(op, a, b) if op.is_comparison() => near.compared(ck, *op, *a, *b),
                ExprKind::IsNull { value, .. } => {
                    if let ExprKind::Local(l) = *ck.kind(*value) {
                        near.say(&[l], true, 1);
                    }
                }
                ExprKind::Logic(_, a, b) => {
                    near.flag(ck, *a);
                    near.flag(ck, *b);
                }
                ExprKind::If { cond: a, .. } | ExprKind::While { cond: a, .. } | ExprKind::Unary(UnOp::Not, a) => {
                    near.flag(ck, *a);
                }
                ExprKind::Builtin(Builtin::Require | Builtin::Assert, args) if !args.is_empty() => {
                    near.flag(ck, args[0]);
                }
                ExprKind::Builtin(Builtin::Convert, args) if args.len() == 1 => {
                    near.say_of(ck, args[0], Vec::new());
                }
                ExprKind::ForRange { var, start, end, .. } => {
                    near.say(&[*var], false, 1);
                    near.say_of(ck, *start, vec![*var]);
                    near.say_of(ck, *end, vec![*var]);
                }
                // The type of a field can have a condition.
                ExprKind::Field { .. } if ck.cx.hir.field_conds => {
                    let e = ExprId(at as u32);
                    if ck.assigned_cond(e).is_some()
                        && let Some((l, _)) = field_of(ck, e)
                    {
                        near.say(&[l], false, 1);
                    }
                }
                ExprKind::Match { scrutinee, arms } => near.matched(ck, *scrutinee, arms),
                ExprKind::Matches { value, .. } if is_same_asked(ck, *value) => {
                    let mut of = Vec::new();
                    if holds(ck, *value, &mut of) {
                        near.asks_what(&of);
                    }
                }
                _ => {}
            }
        }
        (!near.whole).then_some(near)
    }

    fn stmt(&mut self, ck: &BodyCk, s: &Stmt) {
        match *s {
            Stmt::Let { local, init: Some(e) } => self.given(ck, local, e),
            Stmt::Assign { target, value } => match *ck.kind(target) {
                ExprKind::Local(l) => self.given(ck, l, value),
                _ => {
                    if let Some((l, _)) = field_of(ck, target) {
                        self.say_of(ck, value, vec![l]);
                    }
                }
            },
            Stmt::CompoundAssign { target, value, .. } => {
                let l = match *ck.kind(target) {
                    ExprKind::Local(l) => Some(l),
                    _ => field_of(ck, target).map(|f| f.0),
                };
                if let Some(l) = l {
                    self.say_of(ck, value, vec![l]);
                }
            }
            _ => {}
        }
    }

    /// Says something, which is no test, of `with` and the locals of `e`.
    fn say_of(&mut self, ck: &BodyCk, e: ExprId, mut with: Vec<LocalId>) {
        if reads(ck, e, &mut with) {
            self.say(&with, false, 1);
        }
    }

    /// `l` holds the value of `e`.
    fn given(&mut self, ck: &BodyCk, l: LocalId, e: ExprId) {
        if !matches!(ck.body.locals[l.0 as usize].ty, Ty::Bool | Ty::Nullable(_)) {
            return self.say_of(ck, e, vec![l]);
        }
        match *ck.kind(e) {
            ExprKind::Lift(_) | ExprKind::Lit(_) => self.say(&[l], false, 1),
            // Nothing new: they hold the same.
            ExprKind::Local(m) => self.say(&[l, m], false, 0),
            _ => {}
        }
    }

    /// A condition that is a `Bool` local.
    fn flag(&mut self, ck: &BodyCk, e: ExprId) {
        match *ck.kind(e) {
            ExprKind::Local(l) => self.say(&[l], true, 1),
            ExprKind::Block { tail: Some(tail), .. } => self.flag(ck, tail),
            _ => {}
        }
    }

    fn compared(&mut self, ck: &BodyCk, op: BinOp, a: ExprId, b: ExprId) {
        if is_same_asked(ck, a) {
            if matches!(op, BinOp::Eq | BinOp::Ne) {
                self.same(ck, a, b);
            }
            return;
        }
        let least = match ck.ty(a) {
            Ty::Int(t) => t.min(),
            Ty::Float(_) if keeps_floats(ck) => i64::MIN.into(),
            _ => return,
        };
        let mut of = Vec::new();
        if !reads(ck, a, &mut of) || !reads(ck, b, &mut of) {
            return;
        }
        // What the type says can be enough: `u >= 0`, `xs.count < 0`.
        let call = |e: ExprId| matches!(ck.kind(e), ExprKind::Call { .. } | ExprKind::Builtin(Builtin::ByteCount, _));
        let enough = least != i128::from(i64::MIN)
            || (matches!(op, BinOp::Lt | BinOp::Ge) && call(a))
            || (matches!(op, BinOp::Gt | BinOp::Le) && call(b));
        self.test(&of, tells(ck, a) || tells(ck, b), enough);
    }

    /// `a == b`, of texts or of enums. Whether a text is `""` is asked of
    /// its length.
    fn same(&mut self, ck: &BodyCk, a: ExprId, b: ExprId) {
        let mut of = Vec::new();
        let is_empty = |e: ExprId| matches!(ck.kind(e), ExprKind::Lit(Lit::Str(s)) if s.is_empty());
        if is_empty(a) || is_empty(b) {
            if reads(ck, a, &mut of) && reads(ck, b, &mut of) {
                self.test(&of, false, false);
            }
        } else if holds(ck, a, &mut of) && holds(ck, b, &mut of) {
            self.asks_what(&of);
        }
    }

    /// A test of `of`. What a function `told` of its result, or `enough`
    /// that a type says, can settle it alone.
    fn test(&mut self, of: &[LocalId], told: bool, enough: bool) {
        self.whole |= told && of.is_empty();
        self.say(of, true, if told || enough { 2 } else { 1 });
    }

    fn matched(&mut self, ck: &BodyCk, subject: Option<ExprId>, arms: &[Arm]) {
        for g in arms.iter().filter_map(|a| a.guard) {
            self.flag(ck, g);
        }
        let mut of = Vec::new();
        if let Some(s) = subject.filter(|s| is_same_asked(ck, *s)) {
            if holds(ck, s, &mut of) {
                self.asks_what(&of);
            }
            return;
        }
        let Some(s) = subject.filter(|s| ck.ty(*s) != Ty::Str && reads(ck, *s, &mut of)) else { return };
        of.extend(arms.iter().filter_map(|a| match ck.body.pat(a.pat?).kind {
            PatKind::Bind(l) => Some(l),
            _ => None,
        }));
        self.test(&of, tells(ck, s), true);
    }

    /// The group of `l`, by a number.
    pub fn group(&self, l: LocalId) -> usize {
        let mut at = l.0 as usize;
        while self.leads[at] != at {
            at = self.leads[at];
        }
        at
    }

    /// The expressions of `root` that name a local of a group with a test
    /// to settle, or end the code around them: the others change nothing.
    pub fn matters(&self, ck: &BodyCk, root: ExprId) -> Vec<bool> {
        let mut found = vec![false; ck.body.exprs.len()];
        self.name(ck, root, &|l| self.has(l), &mut found);
        found
    }

    /// Notes in `found` the expressions of `root` that name a local `is`
    /// accepts, or end the code around them.
    pub fn name(&self, ck: &BodyCk, root: ExprId, is: &dyn Fn(LocalId) -> bool, found: &mut [bool]) {
        // Each expression, then what holds it, once its parts are read.
        let mut todo = vec![(root, None, false)];
        while let Some((e, parent, read)) = todo.pop() {
            if !read {
                let own = match ck.kind(e) {
                    ExprKind::Break(_) | ExprKind::Continue(_) => true,
                    ExprKind::Local(l) | ExprKind::ForRange { var: l, .. } => is(*l),
                    ExprKind::Block { stmts, .. } => {
                        stmts.iter().any(|s| matches!(s, Stmt::Let { local, .. } if is(*local)))
                    }
                    _ => false,
                };
                found[e.0 as usize] = own || ck.ty(e) == Ty::Never;
                todo.push((e, parent, true));
                todo.extend(children(&ck.body, e).into_iter().map(|c| (c, Some(e), false)));
            } else if let Some(p) = parent.filter(|_| found[e.0 as usize]) {
                found[p.0 as usize] = true;
            }
        }
    }
}

/// Whether `==` of `a` and another value is one the facts keep: of two
/// texts, or of two enums without an `==` of their own.
pub(super) fn is_same_asked(ck: &BodyCk, a: ExprId) -> bool {
    let ty = ck.ty(a);
    let is_enum = |a| ck.cx.hir.adt(a).kind == AdtKind::Enum && !own_eq(&ck.cx.hir, a);
    ty == Ty::Str || ck.cx.hir.adt_of(ty).is_some_and(|(a, _)| is_enum(a))
}

/// Whether two tests of the body or more ask what a text or an enum is, so
/// that one may settle another.
pub(super) fn asks_same(ck: &BodyCk) -> bool {
    let asks = |x: &&crate::Expr| match x.kind {
        ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, _) => is_same_asked(ck, a),
        ExprKind::Match { scrutinee: Some(s), .. } | ExprKind::Matches { value: s, .. } => is_same_asked(ck, s),
        _ => false,
    };
    ck.body.exprs.iter().filter(asks).nth(1).is_some()
}

/// Whether `e` is a variable, or a field of one, which is added, or a value
/// written in the source.
fn holds(ck: &BodyCk, e: ExprId, out: &mut Vec<LocalId>) -> bool {
    match *ck.kind(e) {
        ExprKind::Local(l) => out.push(l),
        ExprKind::Field { .. } => match field_of(ck, e) {
            Some((l, _)) => out.push(l),
            None => return false,
        },
        _ => return written_at(ck, e).is_some(),
    }
    true
}

/// Whether a function called in the sum `e` may say something of its
/// result: `min`, `max` and `clamp`, and the private ones.
pub(super) fn tells(ck: &BodyCk, e: ExprId) -> bool {
    match ck.kind(e) {
        ExprKind::Unary(_, a) => tells(ck, *a),
        ExprKind::Binary(_, a, b) => tells(ck, *a) || tells(ck, *b),
        ExprKind::Block { tail: Some(tail), .. } => tells(ck, *tail),
        ExprKind::Builtin(Builtin::Convert, args) => args.iter().any(|a| tells(ck, *a)),
        ExprKind::Call { func, receiver, .. } => {
            is_bound(ck, *func) || infers(ck.cx, *func) || receiver.is_some_and(|r| tells(ck, r))
        }
        _ => false,
    }
}

/// Adds the locals of the arguments of a call that are sums: what is said
/// of its result is said by those that are.
fn reads_call(ck: &BodyCk, call: &ExprKind, out: &mut Vec<LocalId>) {
    let ExprKind::Call { args, .. } = call else { return };
    for a in args {
        let had = out.len();
        if !reads(ck, a.1, out) {
            out.truncate(had);
        }
    }
}

/// Whether what is known of a value of this type is its count.
fn has_count(ck: &BodyCk, ty: Ty) -> bool {
    ty == Ty::Str || is_counted(ck, ty)
}

/// Whether `e` is a sum the facts can name; its locals are added.
fn reads(ck: &BodyCk, e: ExprId, out: &mut Vec<LocalId>) -> bool {
    let ty = ck.ty(e);
    let int = matches!(ty, Ty::Int(_));
    let measured = int || has_count(ck, ty) || matches!(ty, Ty::Float(_));
    match ck.kind(e) {
        ExprKind::Local(l) if measured => {
            out.push(*l);
            true
        }
        ExprKind::Field { .. } if measured => match field_of(ck, e) {
            Some((l, _)) => {
                out.push(l);
                true
            }
            None => false,
        },
        ExprKind::Lit(Lit::Int(_) | Lit::Float(_) | Lit::Str(_)) => measured,
        ExprKind::NonNull(x) => match *ck.kind(*x) {
            ExprKind::Local(l) => {
                out.push(l);
                true
            }
            _ => false,
        },
        ExprKind::Call { .. } if measured && ck.field_read(e).is_some() => match field_of(ck, e) {
            Some((l, _)) => {
                out.push(l);
                true
            }
            None => false,
        },
        ExprKind::Unary(UnOp::Neg, a) => reads(ck, *a, out),
        ExprKind::Binary(_, a, b) => int && reads(ck, *a, out) && reads(ck, *b, out),
        ExprKind::Call { func, .. } if is_bound(ck, *func) => {
            reads_call(ck, ck.kind(e), out);
            int
        }
        ExprKind::Call { func, .. } if (int || is_counted(ck, ty)) && infers(ck.cx, *func) => {
            reads_call(ck, ck.kind(e), out);
            true
        }
        ExprKind::Call { func, receiver: Some(r), .. } if is_list(ck, ck.ty(*r)) && keeps_count(ck, *func) => {
            reads(ck, *r, out)
        }
        ExprKind::Call { func, receiver: Some(r), args, .. } => {
            args.is_empty()
                && is_counted(ck, ck.ty(*r))
                && ck.cx.hir.func(*func).name.ends_with(".count")
                && reads(ck, *r, out)
        }
        ExprKind::ListLit(_) => is_list(ck, ty),
        ExprKind::Builtin(Builtin::ByteCount, args) => {
            args.first().is_some_and(|a| ck.ty(*a) == Ty::Str && reads(ck, *a, out))
        }
        ExprKind::Builtin(Builtin::Convert, args) => args.len() == 1 && reads(ck, args[0], out),
        ExprKind::Block { tail: Some(tail), .. } => reads(ck, *tail, out),
        _ => false,
    }
}
