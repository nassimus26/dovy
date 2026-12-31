// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Which locals of a body have a test that could be settled, found in one
//! pass over it. The answer of a test is known when something else says
//! something of what it names: another test, a value given to it, a type.
//! Locals said something of together are of one group; a group with a test
//! and nothing more has none to settle. Following the facts of a body
//! costs far more than this look, and most bodies have no such group. The
//! compiler written in Dovy does the same (`compiler/src/check/near.dovy`).

use std::collections::HashSet;

use super::inferred::infers;
use super::stated::{Counted, counted_after, is_bound, is_counted, keeps_count, keeps_some};
use super::{BodyCk, field_of, is_list, keeps_floats};
use crate::check::opaque::written_at;
use crate::contracts::kinds::{enum_of, own_eq};
use crate::effects::children;
use crate::{
    AdtKind, Arm, BinOp, Builtin, ExprId, ExprKind, FuncId, InterpPart, Lit, LocalId, PatKind, Stmt, Ty, UnOp,
};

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
    /// With the operations, those that are read whatever they name.
    read: Vec<ExprId>,
    /// The parts of their sums, read where they are: `[1, 2].count` names
    /// no local, and is known.
    sums: Vec<ExprId>,
    /// The values given to locals, read where the local is followed.
    gives: Vec<(LocalId, ExprId)>,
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
            read: Vec::new(),
            sums: Vec::new(),
            gives: Vec::new(),
        };
        // What a type says of sums is followed wherever it goes.
        if ck.cx.hir.conds.iter().any(|c| !c.sums.is_empty()) {
            return None;
        }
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
                        _ if held(ck, ExprId(at as u32)).is_some() => near.test(&of, false, false),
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
                ExprKind::Elvis { value, .. } => {
                    if let ExprKind::Local(l) = *ck.kind(*value) {
                        near.say(&[l], false, 1);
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
                // Its body runs for an element that the list has.
                ExprKind::ForEach { list, .. } => near.say_of(ck, *list, Vec::new()),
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
            Ty::Float(_) if keeps_floats(&ck.cx.hir) => i64::MIN.into(),
            _ => return,
        };
        let mut of = Vec::new();
        if !reads(ck, a, &mut of) || !reads(ck, b, &mut of) {
            // One side is no sum, and something is known of it.
            let mut of = Vec::new();
            if is_bounded(ck, &[a, b], &mut of) {
                self.sums.extend([a, b]);
                of.iter().for_each(|l| self.say(&[*l], true, 1));
            }
            return;
        }
        // What names no variable is read for this alone.
        self.sums.extend([a, b].into_iter().filter(|e| is_count(ck, *e)));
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
        for e in &self.read {
            found[e.0 as usize] = true;
        }
        self.name(ck, root, &|l| self.has(l), &mut found);
        let mut todo = self.sums.clone();
        todo.extend(self.gives.iter().filter(|g| self.has(g.0)).map(|g| g.1));
        while let Some(e) = todo.pop() {
            if !matches!(ck.kind(e), ExprKind::Lit(_) | ExprKind::Local(_))
                && !std::mem::replace(&mut found[e.0 as usize], true)
            {
                todo.extend(children(&ck.body, e));
            }
        }
        found
    }

    /// Whether an operation could be proved not to fail, or a test settled.
    pub fn has_work(&self) -> bool {
        !self.read.is_empty() || self.has_any()
    }

    /// The tests are not to be settled, and only say what they say.
    pub fn leave_tests(&mut self) {
        self.asked.fill(false);
    }

    /// Notes the values the locals of the body are given, and puts what the
    /// parts of a condition name in one group.
    fn note_given(&mut self, ck: &BodyCk) {
        for x in &ck.body.exprs {
            match &x.kind {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        let (l, value) = match *s {
                            Stmt::Let { local, init: Some(e) } => (Some(local), e),
                            Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                                let l = match *ck.kind(target) {
                                    ExprKind::Local(l) => Some(l),
                                    _ => field_of(ck, target).map(|f| f.0),
                                };
                                (l, value)
                            }
                            _ => continue,
                        };
                        self.gives.extend(l.map(|l| (l, value)));
                    }
                }
                // `a > 0 and n != m` that is false says one thing of all.
                ExprKind::Logic(_, a, b) => {
                    let mut of = Vec::new();
                    asks(ck, *a, &mut of);
                    asks(ck, *b, &mut of);
                    self.say(&of, false, 0);
                }
                ExprKind::ForRange { var, start, end, .. } => self.gives.extend([(*var, *start), (*var, *end)]),
                ExprKind::ForEach { var, list, .. } => self.gives.push((*var, *list)),
                ExprKind::Match { scrutinee: Some(s), arms } => {
                    let bound = arms.iter().filter_map(|a| match ck.body.pat(a.pat?).kind {
                        PatKind::Bind(l) => Some((l, *s)),
                        _ => None,
                    });
                    self.gives.extend(bound);
                }
                _ => {}
            }
        }
    }

    /// Asks the same of the calls of `asking`.
    pub fn ask_calls(&mut self, ck: &BodyCk, asking: &HashSet<FuncId>) {
        self.note_given(ck);
        for (at, x) in ck.body.exprs.iter().enumerate() {
            let ExprKind::Call { func, args, .. } = &x.kind else { continue };
            if asking.contains(func) {
                self.read.push(ExprId(at as u32));
                for a in args {
                    let mut of = Vec::new();
                    if reads(ck, a.1, &mut of) {
                        self.sums.push(a.1);
                        self.say(&of, true, 2);
                    } else {
                        self.held(ck, ExprId(at as u32), &[a.1]);
                    }
                }
            }
        }
    }

    /// Asks the same of the operations of the body that can fail: one is
    /// proved by its own numbers, by the type of what it names, or by what
    /// else is said of that.
    pub fn ask_operations(&mut self, ck: &BodyCk) {
        self.note_given(ck);
        // So is a variable given a value of which something is known.
        for (l, value) in self.gives.clone() {
            if matches!(ck.ty(value), Ty::Int(_)) && !reads(ck, value, &mut Vec::new()) {
                // Each by itself: what a loop is tried with follows the
                // groups, which the other compiler has without this.
                let mut of = vec![l];
                if is_bounded(ck, &[value], &mut of) {
                    of.iter().for_each(|l| self.say(&[*l], true, 2));
                }
            }
        }
        let own = super::callers::asks_callers(ck.cx, ck.func);
        for (at, x) in ck.body.exprs.iter().enumerate() {
            let e = ExprId(at as u32);
            let int = matches!(x.ty, Ty::Int(_));
            match &x.kind {
                ExprKind::Call { func, receiver: Some(r), args, .. }
                    if matches!(ck.cx.hir.func(*func).name.as_str(), "List.get" | "List.set") && !args.is_empty() =>
                {
                    // It says one thing itself, once it is done.
                    self.operation(ck, e, &[*r, args[0].1], (0, matches!(ck.kind(*r), ExprKind::ListLit(_))), own);
                }
                // How many an array has is said by its type.
                ExprKind::Call { func, receiver: Some(r), args, .. }
                    if super::is_indexed(ck, *func)
                        && super::array_len(ck, ck.ty(*r)).is_some()
                        && !args.is_empty() =>
                {
                    self.operation(ck, e, &[args[0].1], (0, true), own);
                }
                ExprKind::Call { func, receiver, args, .. } if super::is_vector(ck, *func) && args.len() == 2 => {
                    let at = usize::from(receiver.is_none());
                    let list = receiver.unwrap_or(args.iter().find(|a| a.0 == 0).map_or(args[0].1, |a| a.1));
                    let at = args.iter().find(|a| a.0 == at).map_or(args[0].1, |a| a.1);
                    self.operation(ck, e, &[list, at], (0, false), own);
                }
                ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul, a, b) if int => {
                    self.operation(ck, e, &[*a, *b], (1, small(ck, *a) || small(ck, *b)), own);
                }
                ExprKind::Binary(BinOp::Div | BinOp::Rem, a, b) if int => self.division(ck, e, *a, *b, own),
                ExprKind::Unary(UnOp::Neg, a) if int => self.operation(ck, e, &[*a], (1, small(ck, *a)), own),
                ExprKind::Builtin(Builtin::Convert, args) if int && args.len() == 1 => {
                    self.operation(ck, e, &[args[0]], (0, small(ck, args[0])), own);
                }
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        let Stmt::CompoundAssign { target, op, value } = *s else { continue };
                        if !matches!(ck.ty(target), Ty::Int(_)) {
                            continue;
                        }
                        match op {
                            BinOp::Div | BinOp::Rem => self.division(ck, e, target, value, own),
                            _ => self.operation(ck, e, &[target, value], (1, small(ck, value)), own),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The operation `e` on `parts` can be proved when each is a sum: with
    /// something else said of what they name, or by the types when that can
    /// be `enough`. It says nothing itself but `times` things.
    fn operation(&mut self, ck: &BodyCk, e: ExprId, parts: &[ExprId], (times, enough): (u32, bool), own: bool) {
        let mut of = Vec::new();
        if !parts.iter().all(|p| reads(ck, *p, &mut of)) {
            return self.held(ck, e, parts);
        }
        self.sums.extend(parts);
        let twice = (1..of.len()).any(|i| of[..i].contains(&of[i]));
        let by_type = |l: &LocalId| match ck.body.locals[l.0 as usize].ty {
            Ty::Int(t) => i128::from(i64::MIN) != t.min() || own && ck.body.params.contains(l),
            _ => true,
        };
        let enough = enough || twice || of.iter().any(by_type) || parts.iter().any(|p| tells(ck, *p));
        if of.is_empty() || enough {
            self.read.push(e);
        }
        self.say(&of, true, if enough { 2 } else { times });
    }

    /// `parts` are no sums. The operation `e` is read all the same when
    /// something is known of what one gives (`is_bounded`).
    fn held(&mut self, ck: &BodyCk, e: ExprId, parts: &[ExprId]) {
        let mut of = Vec::new();
        if is_bounded(ck, parts, &mut of) {
            self.read.push(e);
            self.sums.extend(parts);
            of.iter().for_each(|l| self.say(&[*l], true, 2));
        }
    }

    /// The same of a division of `a` by `b`, which only `b` can make fail,
    /// but for the least number by `-1`.
    fn division(&mut self, ck: &BodyCk, e: ExprId, a: ExprId, b: ExprId, own: bool) {
        let mut of = Vec::new();
        if reads(ck, b, &mut of) {
            if reads(ck, a, &mut of) {
                self.sums.push(a);
            }
            self.sums.push(b);
            let enough = of.is_empty() || matches!(ck.kind(b), ExprKind::Lit(_)) || own || tells(ck, b);
            if enough {
                self.read.push(e);
            }
            self.say(&of, true, if enough { 2 } else { 1 });
        } else {
            self.held(ck, e, &[a, b]);
        }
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
                found[e.0 as usize] |= own || ck.ty(e) == Ty::Never;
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

/// Whether a test of the body may be settled by what is known of a field
/// that can be null, of a comparison that a `Bool` keeps, or of the variant
/// of an enum with fields, which the groups say nothing of: two things are
/// asked or said of the same.
pub(super) fn asks_parts(ck: &BodyCk) -> bool {
    let mut nulls = Vec::new();
    let mut given = Vec::new();
    let mut kinds = Vec::new();
    // How many tests ask something of each local.
    let mut asked = vec![0u32; ck.body.locals.len()];
    let mut equal = Vec::new();
    let mut flags = Vec::new();
    let mut stored = Vec::new();
    for (at, x) in ck.body.exprs.iter().enumerate() {
        let mut conds: [Option<ExprId>; 2] = [None, None];
        let mut of = Vec::new();
        match &x.kind {
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    let (l, value) = match *s {
                        Stmt::Let { local, init: Some(e) } => (local, e),
                        Stmt::Assign { target, value } => match *ck.kind(target) {
                            ExprKind::Local(l) => (l, value),
                            _ => {
                                given.extend(field_of(ck, target).filter(|_| matches!(ck.ty(target), Ty::Nullable(_))));
                                continue;
                            }
                        },
                        _ => continue,
                    };
                    let decides = match ck.kind(value) {
                        ExprKind::Unary(UnOp::Not, _) | ExprKind::Logic(..) => true,
                        ExprKind::Binary(op, ..) => op.is_comparison(),
                        _ => false,
                    };
                    if decides {
                        stored.push((l, value));
                    }
                }
            }
            ExprKind::IsNull { value, .. } => match *ck.kind(*value) {
                ExprKind::Local(l) => of.push(l),
                _ => {
                    let Some(f) = field_of(ck, *value) else { continue };
                    if nulls.contains(&f) {
                        return true;
                    }
                    nulls.push(f);
                }
            },
            ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b) if ck.ty(*a) == Ty::Bool => {
                for e in [*a, *b] {
                    if let ExprKind::Local(l) = *ck.kind(e) {
                        equal.push(l);
                    }
                }
            }
            ExprKind::Binary(op, ..) if op.is_comparison() => asks(ck, ExprId(at as u32), &mut of),
            ExprKind::Call { receiver: Some(_), .. } if x.ty == Ty::Bool => asks(ck, ExprId(at as u32), &mut of),
            ExprKind::Matches { value: s, .. } | ExprKind::Match { scrutinee: Some(s), .. } => {
                let has_fields = |a| ck.cx.hir.adt(a).variants.iter().any(|v| !v.fields.is_empty());
                if enum_of(&ck.cx.hir, ck.ty(*s)).is_some_and(has_fields)
                    && let Some(f) = field_of(ck, *s)
                {
                    if kinds.contains(&f) {
                        return true;
                    }
                    kinds.push(f);
                }
            }
            ExprKind::Logic(_, a, b) => conds = [Some(*a), Some(*b)],
            ExprKind::If { cond: a, .. } | ExprKind::While { cond: a, .. } | ExprKind::Unary(UnOp::Not, a) => {
                conds[0] = Some(*a);
            }
            _ => {}
        }
        for c in conds.into_iter().flatten() {
            if let ExprKind::Local(l) = *ck.kind(c) {
                of.push(l);
                flags.push(l);
            }
        }
        of.iter().for_each(|l| asked[l.0 as usize] += 1);
    }
    equal.iter().for_each(|l| asked[l.0 as usize] += 1);
    given.iter().any(|f| nulls.contains(f))
        || equal.iter().any(|l| asked[l.0 as usize] > 1)
        || stored.iter().any(|(l, value)| {
            let mut own = Vec::new();
            asks(ck, *value, &mut own);
            let times = |m: &LocalId| own.iter().filter(|o| *o == m).count() as u32;
            flags.contains(l) && own.iter().any(|m| asked[m.0 as usize] > times(m))
        })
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

/// Whether `e` asks how many a collection has.
fn is_count(ck: &BodyCk, e: ExprId) -> bool {
    matches!(ck.ty(e), Ty::Int(_))
        && matches!(ck.kind(e), ExprKind::Call { func, args, .. }
            if args.is_empty() && ck.cx.hir.func(*func).name.ends_with(".count"))
}

/// Whether something is known of what `parts` give, that are no sums: a
/// field, an element or a call whose type has a condition, a number of a
/// smaller type, a part of a number, or one that branches give. The locals
/// they name are added.
fn is_bounded(ck: &BodyCk, parts: &[ExprId], of: &mut Vec<LocalId>) -> bool {
    let (mut todo, mut found) = (parts.to_vec(), false);
    while let Some(p) = todo.pop() {
        let int = matches!(ck.ty(p), Ty::Int(_));
        found |= ck.known_of.contains_key(&p)
            || match ck.kind(p) {
                ExprKind::Local(l) => {
                    of.push(*l);
                    false
                }
                ExprKind::Field { .. } => ck.assigned_cond(p).is_some(),
                ExprKind::Call { func, .. } => ck.cx.hir.ret_conds.contains_key(func) || is_count(ck, p),
                ExprKind::Builtin(Builtin::Convert, args) if args.len() == 1 => {
                    int && matches!(ck.ty(args[0]), Ty::Int(t) if super::ranges::is_narrow(t))
                }
                ExprKind::Binary(op, ..) => {
                    int && matches!(op, BinOp::Div | BinOp::Rem | BinOp::BitAnd | BinOp::Shr)
                }
                ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Elvis { .. } => int,
                _ => false,
            };
        todo.extend(children(&ck.body, p));
    }
    found
}

/// Whether the sum `e` may be a small number by itself: a literal that
/// changes nothing, a sum of its own, or the result of an operation that
/// says something of it.
fn small(ck: &BodyCk, e: ExprId) -> bool {
    match ck.kind(e) {
        ExprKind::Lit(Lit::Int(n)) => (-1..=0).contains(n),
        ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::NonNull(_) => false,
        ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) => small(ck, *a) || small(ck, *b),
        _ => true,
    }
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

/// Adds the locals that the condition `e` asks something of.
fn asks(ck: &BodyCk, e: ExprId, out: &mut Vec<LocalId>) {
    match ck.kind(e) {
        ExprKind::Local(l) => out.push(*l),
        ExprKind::Unary(UnOp::Not, a) | ExprKind::Block { tail: Some(a), .. } | ExprKind::IsNull { value: a, .. } => {
            asks(ck, *a, out);
        }
        ExprKind::Logic(_, a, b) => {
            asks(ck, *a, out);
            asks(ck, *b, out);
        }
        ExprKind::Binary(op, a, b) if op.is_comparison() => {
            let had = out.len();
            if !reads(ck, *a, out) || !reads(ck, *b, out) {
                out.truncate(had);
            }
        }
        ExprKind::Call { receiver: Some(r), .. } if has_count(ck, ck.ty(*r)) => {
            reads(ck, *r, out);
        }
        _ => {}
    }
}

/// A test whose answer stays the same while the local it asks does:
/// `m.containsKey(k)`, `s.startsWith("ab")`.
pub(super) struct Held {
    pub of: LocalId,
    pub receiver: ExprId,
    pub func: FuncId,
    /// The argument: a value written there, or a local nothing changes.
    /// None for a function, which can answer otherwise each time.
    pub arg: Option<String>,
    /// The count that a yes says `of` has at least.
    pub least: i128,
}

/// Whether a variable is moved by what branches give, `i += if c then 2 else
/// 1`. What a loop keeps of it can hang on all that the body says: a reading
/// of its group alone could prove less, or more.
pub(super) fn steps_by_branches(ck: &BodyCk) -> bool {
    let by_branches = |s: &Stmt| match *s {
        Stmt::CompoundAssign { value, .. } => {
            matches!(ck.ty(value), Ty::Int(_)) && matches!(ck.kind(value), ExprKind::If { .. } | ExprKind::Match { .. })
        }
        _ => false,
    };
    ck.body.exprs.iter().any(|e| matches!(&e.kind, ExprKind::Block { stmts, .. } if stmts.iter().any(by_branches)))
}

/// Whether something of the body is learned for its tests alone.
pub(super) fn asks_more(ck: &BodyCk) -> bool {
    let some = |i: usize| match &ck.body.exprs[i].kind {
        ExprKind::ForEach { .. } | ExprKind::Interp(_) => true,
        ExprKind::Elvis { value, .. } => matches!(ck.kind(*value), ExprKind::Local(_)),
        ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, _) => ck.ty(*a) == Ty::Bool,
        ExprKind::Call { func, .. } => keeps_some(ck, *func) || held(ck, ExprId(i as u32)).is_some(),
        _ => false,
    };
    (0..ck.body.exprs.len()).any(some) || asks_parts(ck)
}

pub(super) fn held(ck: &BodyCk, e: ExprId) -> Option<Held> {
    let ExprKind::Call { func, receiver: Some(receiver), args, .. } = ck.kind(e) else { return None };
    let (&ExprKind::Local(of), [(_, arg)]) = (ck.kind(*receiver), args.as_slice()) else { return None };
    let def = ck.cx.hir.func(*func);
    let member = def.name.rsplit('.').next().unwrap_or_default();
    // Its function can change a variable.
    if member == "any" && def.span.file == ck.cx.hir.prelude_file && is_list(ck, ck.ty(*receiver)) {
        let held = Held { of, receiver: *receiver, func: *func, arg: None, least: 1 };
        return (!ck.body.locals[of.0 as usize].mutable).then_some(held);
    }
    // Of these types two equal values are the same.
    if def.span.file != ck.cx.hir.prelude_file || !matches!(ck.ty(*arg), Ty::Int(_) | Ty::Str | Ty::Char | Ty::Bool) {
        return None;
    }
    let text = ck.ty(*receiver) == Ty::Str;
    match member {
        "contains" | "startsWith" | "endsWith" if text && ck.ty(*arg) == Ty::Str => {}
        "contains" | "containsKey" if is_counted(ck, ck.ty(*receiver)) => {}
        _ => return None,
    }
    let (arg, least) = match ck.kind(*arg) {
        ExprKind::Lit(Lit::Str(s)) if text => (format!("{s:?}"), s.len() as i128),
        ExprKind::Lit(x) => (format!("{x:?}"), 1),
        ExprKind::Local(l) if !ck.body.locals[l.0 as usize].mutable => (format!("local {}", l.0), i128::from(!text)),
        _ => return None,
    };
    Some(Held { of, receiver: *receiver, func: *func, arg: Some(arg), least })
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
        ExprKind::Binary(_, a, b) => (int || ty == Ty::Str) && reads(ck, *a, out) && reads(ck, *b, out),
        ExprKind::Interp(parts) => {
            for p in parts {
                if let InterpPart::Expr(x) = p
                    && ck.ty(*x) == Ty::Str
                {
                    reads(ck, *x, out);
                }
            }
            true
        }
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
        ExprKind::Call { func, receiver: Some(r), args, .. } if is_list(ck, ck.ty(*r)) && keeps_some(ck, *func) => {
            // Of `xs.take(n)` the number says something too.
            for (_, a) in args.iter().filter(|a| matches!(ck.ty(a.1), Ty::Int(_))) {
                reads(ck, *a, out);
            }
            reads(ck, *r, out);
            true
        }
        // Of what is no variable, that it is a count.
        ExprKind::Call { receiver: Some(r), .. } => {
            if !is_count(ck, e) {
                return false;
            }
            let had = out.len();
            if !is_counted(ck, ck.ty(*r)) || !reads(ck, *r, out) {
                out.truncate(had);
            }
            true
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
