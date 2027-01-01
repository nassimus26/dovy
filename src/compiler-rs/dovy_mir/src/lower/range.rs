// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The range of the `Int` elements of a local list (chapter 27.4).
//!
//! `xs.add(x % 100000)` in a loop gives a list whose elements are all in
//! 0 to 99999. A loop over it that multiplies each by a small number
//! cannot overflow, and saying so lets the optimizer drop the check, and
//! with it whatever the check alone kept alive. The range is stated on
//! the reads of the elements (`Function::elem_ranges`).
//!
//! A list qualifies when the function sees everything that is ever put in
//! it: a local that starts as a list literal, that only `add`, `set` and
//! a literal assigned whole change, and that is otherwise only read by
//! methods that cannot change it and by `for`. A value's range comes from
//! intervals over the function's own `Int` locals: one interval a local,
//! covering every value it is ever given, whatever the path. Checked
//! arithmetic keeps this simple: a sum that would leave `Int` fails, so
//! its interval is cut at the ends of `Int` and never wraps.
//!
//! The same intervals say which arithmetic of a function cannot fail
//! ([`Analysis::stays`]), for loops that only fill lists (`filled.rs`).

use std::collections::{HashMap, HashSet};

use dovy_hir as hir;
use dovy_hir::{BinOp, ExprId, ExprKind, FuncKind, Hir, LocalId, Stmt, Ty, UnOp};

/// An interval of `Int`, both ends included.
pub(super) type Range = (i64, i64);

pub(super) const ALL: Range = (i64::MIN, i64::MAX);

/// No list has more elements: what the release backend says of a count too.
const MOST_ELEMENTS: i64 = (1 << 56) - 1;

fn cut(lo: i128, hi: i128) -> Range {
    let c = |v: i128| v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    (c(lo), c(hi))
}

pub(super) fn join(a: Option<Range>, b: Option<Range>) -> Option<Range> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (a, None) => a,
        (None, b) => b,
    }
}

/// The interval of `a op b` when it does not fail.
pub(super) fn binary(op: BinOp, a: Range, b: Range) -> Range {
    let w = |r: Range| (i128::from(r.0), i128::from(r.1));
    let ((al, ah), (bl, bh)) = (w(a), w(b));
    match op {
        BinOp::Add => cut(al + bl, ah + bh),
        BinOp::Sub => cut(al - bh, ah - bl),
        BinOp::Mul => {
            let p = [al * bl, al * bh, ah * bl, ah * bh];
            cut(*p.iter().min().unwrap(), *p.iter().max().unwrap())
        }
        // Rounded toward zero by a divisor that is not zero: no further
        // from zero than the dividend, and, by a positive divisor, in order.
        BinOp::Div if bl > 0 => cut((al / bl).min(al / bh), (ah / bl).max(ah / bh)),
        BinOp::Div => {
            let m = al.abs().max(ah.abs());
            cut(-m, m)
        }
        // The remainder has the dividend's sign and is nearer to zero than
        // both the dividend and the divisor.
        BinOp::Rem => {
            let m = (bl.abs().max(bh.abs()) - 1).max(0);
            let lo = if al >= 0 { 0 } else { al.max(-m) };
            let hi = if ah <= 0 { 0 } else { ah.min(m) };
            cut(lo, hi)
        }
        _ => ALL,
    }
}

pub(super) struct Analysis<'a> {
    hir: &'a Hir,
    body: &'a hir::Body,
    /// The `Int` locals whose every value the function's statements give.
    ints: HashSet<LocalId>,
    /// The lists whose every element the function's statements give.
    lists: HashSet<LocalId>,
    int_range: HashMap<LocalId, Range>,
    elem_range: HashMap<LocalId, Range>,
}

/// The method of the prelude's `List` that `e` calls on the local list
/// `xs`, with its arguments in order.
fn list_method<'a>(hir: &'a Hir, body: &hir::Body, e: ExprId) -> Option<(LocalId, &'a str, bool, Vec<ExprId>)> {
    let ExprKind::Call { func, receiver: Some(r), args, defaults, .. } = &body.expr(e).kind else { return None };
    let ExprKind::Local(xs) = body.expr(*r).kind else { return None };
    let def = hir.func(*func);
    let FuncKind::Method { adt, mutates } = def.kind else { return None };
    if Some(adt) != hir.list {
        return None;
    }
    let name = def.name.rsplit('.').next().unwrap_or(&def.name);
    let mut args = args.clone();
    args.sort_by_key(|(i, _)| *i);
    if !defaults.is_empty() && mutates {
        return None;
    }
    Some((xs, name, mutates, args.into_iter().map(|(_, a)| a).collect()))
}

impl Analysis<'_> {
    /// The interval of the local `l`, when it has one.
    pub(super) fn int(&self, l: LocalId) -> Option<Range> {
        self.ints.contains(&l).then(|| self.int_range.get(&l).copied()).flatten()
    }

    /// The intervals of the variables with one, for what holds them while
    /// the function runs: the variable of a `for` ends at the end of its
    /// range, and starts at its start when it has no turn. One that goes by
    /// steps may go past both, and is left out.
    pub(super) fn held(&self) -> Vec<(LocalId, Range)> {
        let mut out: HashMap<LocalId, Range> =
            self.ints.iter().filter_map(|l| Some((*l, *self.int_range.get(l)?))).collect();
        for expr in &self.body.exprs {
            match &expr.kind {
                ExprKind::ForRange { var, start, end, .. } if self.ints.contains(var) => {
                    match (self.eval(*start), self.eval(*end)) {
                        (Some(a), Some(b)) => out.insert(*var, (a.0.min(b.0), a.1.max(b.1))),
                        _ => out.remove(var),
                    };
                }
                ExprKind::Block { stmts, tail } => {
                    if let Some(s) = super::stepped::parts(self.hir, self.body, stmts, *tail) {
                        out.remove(&s.var);
                    }
                }
                _ => {}
            }
        }
        out.into_iter().collect()
    }

    /// The interval of the `Int` expression `e`.
    pub(super) fn of(&self, e: ExprId) -> Option<Range> {
        self.eval(e)
    }

    fn eval(&self, e: ExprId) -> Option<Range> {
        let expr = self.body.expr(e);
        if expr.ty != Ty::INT {
            return Some(ALL);
        }
        let int = |x: ExprId| self.body.expr(x).ty == Ty::INT;
        match &expr.kind {
            ExprKind::Lit(hir::Lit::Int(v)) => Some(i64::try_from(*v).map_or(ALL, |v| (v, v))),
            ExprKind::Local(l) if self.ints.contains(l) => self.int_range.get(l).copied(),
            ExprKind::Unary(UnOp::Neg, a) if int(*a) => {
                let (lo, hi) = self.eval(*a)?;
                Some(cut(-i128::from(hi), -i128::from(lo)))
            }
            ExprKind::Binary(op, a, b) if int(*a) && int(*b) => {
                let (a, b) = (self.eval(*a)?, self.eval(*b)?);
                Some(binary(*op, a, b))
            }
            ExprKind::If { then, els: Some(els), .. } => join(self.eval(*then), self.eval(*els)),
            ExprKind::Block { tail: Some(t), .. } => self.eval(*t),
            ExprKind::Call { .. } => match list_method(self.hir, self.body, e) {
                Some((xs, "get", _, _)) if self.lists.contains(&xs) => self.elem_range.get(&xs).copied(),
                Some((_, "count", false, _)) => Some((0, MOST_ELEMENTS)),
                _ => Some(self.constant(e).map_or(ALL, |v| (v, v))),
            },
            _ => Some(ALL),
        }
    }

    /// The value of the `Int` constant that `e` names: the compiler worked
    /// it out, and a literal is what its body is.
    fn constant(&self, e: ExprId) -> Option<i64> {
        let ExprKind::Call { func, receiver: None, args, targs, .. } = &self.body.expr(e).kind else { return None };
        if !args.is_empty() || !targs.is_empty() {
            return None;
        }
        let body = self.hir.func(*func).body.as_ref()?;
        match body.expr(body.root?).kind {
            ExprKind::Lit(hir::Lit::Int(v)) => i64::try_from(v).ok(),
            _ => None,
        }
    }

    /// Whether computing the `Int` expression `e`, made of literals,
    /// constants, variables and arithmetic, can neither leave `Int` nor
    /// divide by zero.
    pub(super) fn stays(&self, e: ExprId) -> bool {
        // An interval cut at an end of `Int` may have gone past it.
        let inside = |r: Option<Range>| r.is_some_and(|r| r.0 > i64::MIN && r.1 < i64::MAX);
        let expr = self.body.expr(e);
        if expr.ty != Ty::INT {
            return false;
        }
        match expr.kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Call { .. } => self.constant(e).is_some(),
            ExprKind::Unary(UnOp::Neg, a) => self.stays(a) && inside(self.eval(e)),
            ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul, a, b) => {
                self.stays(a) && self.stays(b) && inside(self.eval(e))
            }
            ExprKind::Binary(BinOp::Div | BinOp::Rem, a, b) => {
                self.stays(a) && self.stays(b) && self.eval(b).is_some_and(|r| r.0 > 0)
            }
            _ => false,
        }
    }

    /// Whether `l op= e` can neither leave `Int` nor divide by zero.
    pub(super) fn stays_with(&self, l: LocalId, op: BinOp, e: ExprId) -> bool {
        let (Some(a), Some(b)) = (self.int(l), self.eval(e)) else { return false };
        self.stays(e)
            && match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    let (lo, hi) = binary(op, a, b);
                    lo > i64::MIN && hi < i64::MAX
                }
                BinOp::Div | BinOp::Rem => b.0 > 0,
                _ => false,
            }
    }

    /// One round: every local's and list's interval from the values the
    /// statements give it, read with the intervals of the round before.
    fn round(&self) -> (HashMap<LocalId, Range>, HashMap<LocalId, Range>) {
        let mut ints: HashMap<LocalId, Option<Range>> = HashMap::new();
        let mut elems: HashMap<LocalId, Option<Range>> = HashMap::new();
        let stepped: Vec<LocalId> = self
            .body
            .exprs
            .iter()
            .filter_map(|x| match &x.kind {
                ExprKind::Block { stmts, tail } => {
                    super::stepped::parts(self.hir, self.body, stmts, *tail).map(|s| s.var)
                }
                _ => None,
            })
            .collect();
        let local = |e: ExprId| match self.body.expr(e).kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        };
        for (i, expr) in self.body.exprs.iter().enumerate() {
            let e = ExprId(i as u32);
            match &expr.kind {
                ExprKind::Block { stmts, tail } => {
                    // `for x in (a..<b).step(k)`: `x` goes from `a` up to `b`.
                    if let Some(s) = super::stepped::parts(self.hir, self.body, stmts, *tail)
                        && self.ints.contains(&s.var)
                    {
                        let r = match (self.eval(s.start), self.eval(s.end)) {
                            (Some(a), Some(b)) => Some((a.0, b.1.max(a.0))),
                            _ => None,
                        };
                        let slot = ints.entry(s.var).or_default();
                        *slot = join(*slot, r);
                    }
                    for s in stmts {
                        let (target, value) = match s {
                            Stmt::Let { local, .. } if stepped.contains(local) => continue,
                            Stmt::Let { local, init: Some(init) } => (Some(*local), self.eval_any(*init)),
                            Stmt::Assign { target, value } => (local(*target), self.eval_any(*value)),
                            Stmt::CompoundAssign { target, op, value } => {
                                let now = local(*target).filter(|l| self.ints.contains(l));
                                let r = match (now.and_then(|l| self.int_range.get(&l).copied()), self.eval(*value)) {
                                    (Some(a), Some(b)) => Some(binary(*op, a, b)),
                                    _ => None,
                                };
                                (now, Value::Int(r))
                            }
                            _ => (None, Value::Int(None)),
                        };
                        let Some(l) = target else { continue };
                        match value {
                            Value::Int(r) if self.ints.contains(&l) => {
                                let slot = ints.entry(l).or_default();
                                *slot = join(*slot, r);
                            }
                            Value::Elems(r) if self.lists.contains(&l) => {
                                let slot = elems.entry(l).or_default();
                                *slot = join(*slot, r);
                            }
                            _ => {}
                        }
                    }
                }
                ExprKind::ForRange { var, start, end, inclusive, .. } if self.ints.contains(var) => {
                    let r = match (self.eval(*start), self.eval(*end)) {
                        (Some(s), Some(e)) => {
                            let hi = if *inclusive { e.1 } else { e.1.saturating_sub(1) };
                            Some((s.0, hi.max(s.0)))
                        }
                        _ => None,
                    };
                    let slot = ints.entry(*var).or_default();
                    *slot = join(*slot, r);
                }
                ExprKind::ForEach { var, list, .. } if self.ints.contains(var) => {
                    let r = match local(*list) {
                        Some(xs) if self.lists.contains(&xs) => self.elem_range.get(&xs).copied(),
                        _ => Some(ALL),
                    };
                    let slot = ints.entry(*var).or_default();
                    *slot = join(*slot, r);
                }
                ExprKind::Call { .. } => {
                    if let Some((xs, name, true, args)) = list_method(self.hir, self.body, e)
                        && self.lists.contains(&xs)
                    {
                        let value = match (name, args.as_slice()) {
                            ("add", [v]) | ("set", [_, v]) => self.eval(*v),
                            _ => Some(ALL),
                        };
                        let slot = elems.entry(xs).or_default();
                        *slot = join(*slot, value);
                    }
                }
                _ => {}
            }
        }
        let known = |m: HashMap<LocalId, Option<Range>>| m.into_iter().filter_map(|(l, r)| Some((l, r?))).collect();
        (known(ints), known(elems))
    }

    /// What a statement gives a local: an `Int`, or a list's elements.
    fn eval_any(&self, e: ExprId) -> Value {
        match &self.body.expr(e).kind {
            ExprKind::ListLit(items) => {
                let mut all = None;
                for &x in items {
                    match self.eval(x) {
                        Some(r) => all = join(all, Some(r)),
                        // Not known yet: nor is the list.
                        None => return Value::Elems(None),
                    }
                }
                Value::Elems(all)
            }
            _ => Value::Int(self.eval(e)),
        }
    }
}

enum Value {
    Int(Option<Range>),
    Elems(Option<Range>),
}

/// The range of the elements of each local `List<Int>` of `body` that has
/// one narrower than `Int`.
pub(super) fn elem_ranges(hir: &Hir, body: &hir::Body) -> HashMap<LocalId, (i64, i64)> {
    analysis(hir, body, false).map_or_else(HashMap::new, |a| a.elem_range)
}

/// The intervals of the `Int` locals of `body` and of the elements of its
/// lists. `None` when they are not found, and, without `numbers`, when it
/// has no list to say something of.
pub(super) fn analysis<'a>(hir: &'a Hir, body: &'a hir::Body, numbers: bool) -> Option<Analysis<'a>> {
    let list = hir.list?;
    let is_int_list =
        |t: Ty| matches!(hir.adt_of(t), Some((a, args)) if a == list && args.len() == 1 && args[0] == Ty::INT);
    // Locals a `let`, a `for` or a `var` statement makes: a parameter, a
    // pattern's name and a lambda's own locals get values from elsewhere.
    let mut made: HashSet<LocalId> = HashSet::new();
    let mut lambda_locals: Vec<(u32, u32)> = Vec::new();
    for expr in &body.exprs {
        match &expr.kind {
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    if let Stmt::Let { local, .. } = s {
                        made.insert(*local);
                    }
                }
            }
            ExprKind::ForRange { var, .. } | ExprKind::ForEach { var, .. } => {
                made.insert(*var);
            }
            ExprKind::Lambda { locals, .. } => lambda_locals.push(*locals),
            _ => {}
        }
    }
    let plain = |l: LocalId| {
        let def = body.local(l);
        made.contains(&l)
            && !def.boxed
            && !def.inout
            && !def.is_self
            && !body.params.contains(&l)
            && !lambda_locals.iter().any(|(a, b)| (*a..*b).contains(&l.0))
    };
    let mut ints: HashSet<LocalId> = HashSet::new();
    let mut lists: HashSet<LocalId> = HashSet::new();
    for i in 0..body.locals.len() {
        let l = LocalId(i as u32);
        if !plain(l) {
            continue;
        }
        if body.local(l).ty == Ty::INT {
            ints.insert(l);
        } else if is_int_list(body.local(l).ty) {
            lists.insert(l);
        }
    }
    if lists.is_empty() && !numbers {
        return None;
    }
    // Every place a local is named must be one that is understood: the
    // others may change it or keep a way to.
    let mut named: HashMap<LocalId, Vec<ExprId>> = HashMap::new();
    let mut understood: HashSet<ExprId> = HashSet::new();
    let local = |e: ExprId| match body.expr(e).kind {
        ExprKind::Local(l) => Some(l),
        _ => None,
    };
    for (i, expr) in body.exprs.iter().enumerate() {
        let e = ExprId(i as u32);
        match &expr.kind {
            ExprKind::Local(l) => named.entry(*l).or_default().push(e),
            // A list: read by a method that cannot change it, or changed
            // by `add` and `set`, whose values are followed.
            ExprKind::Call { receiver: Some(r), .. } => {
                if let Some((_, name, mutates, _)) = list_method(hir, body, e)
                    && (!mutates || matches!(name, "add" | "set"))
                {
                    understood.insert(*r);
                }
            }
            ExprKind::ForEach { list, .. } => {
                understood.insert(*list);
            }
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    match s {
                        // A list given a literal whole; an `Int` given anything.
                        Stmt::Assign { target, value } => {
                            if let Some(l) = local(*target)
                                && (ints.contains(&l) || matches!(body.expr(*value).kind, ExprKind::ListLit(_)))
                            {
                                understood.insert(*target);
                            }
                        }
                        Stmt::CompoundAssign { target, op, .. } => {
                            if local(*target).is_some_and(|l| ints.contains(&l))
                                && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem)
                            {
                                understood.insert(*target);
                            }
                        }
                        // A list must start as a literal.
                        Stmt::Let { local, init }
                            if lists.contains(local)
                                && !init.is_some_and(|i| matches!(body.expr(i).kind, ExprKind::ListLit(_))) =>
                        {
                            lists.remove(local);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    // An `Int` is read wherever it is named, except where its storage is
    // handed over: an argument of a call that may take it `inout`, or the
    // target of an assignment that is not understood.
    let mut handed: HashSet<ExprId> = HashSet::new();
    for expr in &body.exprs {
        match &expr.kind {
            ExprKind::Call { func, receiver, args, .. } => {
                let def = hir.func(*func);
                for (i, a) in args {
                    if def.params.get(*i).is_none_or(|p| p.inout) {
                        handed.insert(*a);
                    }
                }
                if let Some(r) = receiver
                    && !matches!(def.kind, FuncKind::Method { mutates: false, .. } | FuncKind::Extension { .. })
                {
                    handed.insert(*r);
                }
            }
            ExprKind::CallValue { args, .. } | ExprKind::CallC { args, .. } => handed.extend(args.iter().copied()),
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    if let Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } = s
                        && !understood.contains(target)
                    {
                        handed.insert(*target);
                    }
                }
            }
            _ => {}
        }
    }
    ints.retain(|l| named.get(l).is_none_or(|at| at.iter().all(|e| !handed.contains(e))));
    lists.retain(|l| named.get(l).is_none_or(|at| at.iter().all(|e| understood.contains(e))));
    if lists.is_empty() && !numbers {
        return None;
    }
    let mut a = Analysis { hir, body, ints, lists, int_range: HashMap::new(), elem_range: HashMap::new() };
    // Upward until nothing changes; an end still moving after a few rounds
    // goes to the end of `Int` (or to zero, for a lower end that is not
    // negative). Then downward, each round reading the last: every round
    // from intervals that hold gives intervals that hold.
    for round in 0..40 {
        let (ints, elems) = a.round();
        let widen = round >= 4;
        let mut changed = false;
        let mut grow = |old: &mut HashMap<LocalId, Range>, new: HashMap<LocalId, Range>| {
            for (l, r) in new {
                let now = match old.get(&l) {
                    None => r,
                    Some(&o) => {
                        let lo = if r.0 >= o.0 {
                            o.0
                        } else if !widen {
                            r.0
                        } else if r.0 >= 0 {
                            0
                        } else {
                            i64::MIN
                        };
                        let hi = if r.1 <= o.1 {
                            o.1
                        } else if widen {
                            i64::MAX
                        } else {
                            r.1
                        };
                        (lo, hi)
                    }
                };
                if old.get(&l) != Some(&now) {
                    old.insert(l, now);
                    changed = true;
                }
            }
        };
        grow(&mut a.int_range, ints);
        grow(&mut a.elem_range, elems);
        if !changed {
            break;
        }
        if round == 39 {
            return None;
        }
    }
    for _ in 0..3 {
        let (ints, elems) = a.round();
        // A local or list no statement gives a value keeps none.
        a.int_range = ints;
        a.elem_range = elems;
    }
    a.elem_range.retain(|l, r| a.lists.contains(l) && *r != ALL);
    Some(a)
}
