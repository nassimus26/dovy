// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The checks of a private function that every call of it proves (chapter
//! 32.6): a condition that names only parameters, unchanged since entry, is
//! asked of what is known at each call once every body is checked, and
//! needs no check where all of them prove it.
//!
//! What is known at a call may rest on a check that is left out this way:
//! that check is of a call made earlier, which proved it.

use std::collections::{BTreeMap, HashMap, HashSet};

use dovy_syntax::TextRange;

use super::{Facts, Flow, Form, Key, Linear};
use crate::check::BodyCk;
use crate::check::contract::has_clause;
use crate::check::known::said_with;
use crate::collect::Cx;
use crate::facts_report::{self, Listed};
use crate::incremental::move_range;
use crate::{AdtKind, Builtin, ExprId, ExprKind, FuncId, FuncKind, Hir, LocalId, Span};

/// The checks of one function that its calls are asked to prove at most, in
/// the order of the body.
const MOST_ASKED: usize = 16;

/// A check that is left out where every call proves `goal`, in which the
/// place `i` is the parameter `i`, and for the rank from below of a float
/// (`measured.rs`) as many more as there are parameters.
#[derive(Debug, Clone)]
struct Open {
    check: ExprId,
    goal: Form,
    /// Where it stands in the listing of the conditions.
    listed: Listed,
}

/// What is known at a call, once its arguments are computed.
#[derive(Debug, Clone)]
struct Call {
    func: FuncId,
    at: Span,
    facts: Facts,
    /// By parameter, where it is given and known.
    args: Vec<Option<Linear>>,
}

/// What one body leaves to the calls of its function, and the calls it
/// makes. A body taken from the check before brings what it left then, and
/// not what that check found of it: a call elsewhere may have changed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Left {
    open: Vec<Open>,
    calls: Vec<Call>,
    later: Option<Later>,
}

/// The calls of a body that were not looked into: few functions leave a
/// check to their calls, and which ones is known when all are checked.
#[derive(Debug, Clone)]
struct Later {
    calls: Vec<FuncId>,
    file: usize,
    self_local: Option<LocalId>,
    met: Vec<(LocalId, u32)>,
    lazy: Vec<LocalId>,
}

impl Left {
    /// Moves the calls by `delta` bytes, with the body they stand in, for
    /// a check that does not list the conditions of that body again.
    pub fn shift(&mut self, delta: i64) {
        for o in &mut self.open {
            o.listed = Listed { body: o.listed.body, ..Listed::default() };
        }
        for c in &mut self.calls {
            c.at.range = move_range(c.at.range, delta);
        }
    }

    /// The check `from` of the body is now `to`, or is made whatever the
    /// calls prove when it is `kept`.
    pub fn moved(&mut self, from: ExprId, to: ExprId, kept: bool) {
        self.open.retain(|o| !kept || o.check != from);
        for o in self.open.iter_mut().filter(|o| o.check == from) {
            o.check = to;
        }
    }

    /// Gives the functions called the ids they have now; `None` when one
    /// is gone.
    pub fn remap(&mut self, new_of: &HashMap<FuncId, FuncId>) -> Option<()> {
        for c in &mut self.calls {
            c.func = *new_of.get(&c.func)?;
        }
        for f in self.later.iter_mut().flat_map(|l| &mut l.calls) {
            *f = *new_of.get(f)?;
        }
        Some(())
    }
}

/// The same of every body checked so far.
pub(crate) type Callers = BTreeMap<FuncId, Left>;

/// What a check still needs, or `None` when that is not said by the
/// parameters alone, and where it is listed.
pub(super) type Waiting = BTreeMap<u32, (Option<Vec<Form>>, Listed)>;

/// Whether the calls of `func` can prove its checks.
pub(super) fn asks_callers(cx: &Cx, func: FuncId) -> bool {
    (cx.unproved_lint.is_some() || facts_report::of_checks() || facts_report::keeps_known())
        && super::inferred::is_private(cx, func)
        && !has_clause(&cx.hir, func, false)
}

/// Whether `func` changes a value of its caller where it is: the `self` of
/// a `mut fun` of a value, or an `inout` parameter.
pub(super) fn changes_in_place(hir: &Hir, func: FuncId) -> bool {
    let def = hir.func(func);
    let on_self = match def.kind {
        FuncKind::Method { adt, mutates, .. } => mutates && hir.adt(adt).kind != AdtKind::Class,
        FuncKind::Trait { trait_, index } => hir.trait_def(trait_).members.get(index).is_some_and(|m| m.mutates),
        _ => false,
    };
    on_self || def.params.iter().any(|p| p.inout)
}

/// The functions that run other than by a call written in a body: what
/// implements a trait, a remote method and the functions of an annotation.
fn called_otherwise(hir: &Hir) -> HashSet<FuncId> {
    let impls = hir.adts.iter().flat_map(|a| &a.impls).chain(hir.builtin_impls.iter().map(|b| &b.1));
    let mut out: HashSet<FuncId> = impls.flat_map(|i| i.funcs.iter().copied()).collect();
    out.extend(hir.remote_classes.iter().flat_map(|c| c.1.iter().map(|m| m.1)));
    for a in &hir.annotation_defs {
        out.extend([a.include, a.message, a.field, a.apply].into_iter().flatten());
        out.extend(a.rules.iter().map(|r| r.is_valid));
        out.extend(a.codec.iter().flat_map(|c| [Some(c.encode), Some(c.decode), c.shape]).flatten());
    }
    out
}

/// Leaves out the checks that every call proves, once every body is
/// checked.
pub(in crate::check) fn settle_callers(cx: &mut Cx) {
    let asking: HashSet<FuncId> = cx.callers.iter().filter(|l| !l.1.open.is_empty()).map(|l| *l.0).collect();
    let mut left = std::mem::take(&mut cx.callers);
    for (func, l) in &mut left {
        if let Some(later) = l.later.take_if(|l| l.calls.iter().any(|f| asking.contains(f))) {
            l.calls = read_calls(cx, *func, later, &asking);
        }
    }
    let open: Vec<(FuncId, &Open)> = left.iter().flat_map(|(f, l)| l.open.iter().map(|o| (*f, o))).collect();
    if open.is_empty() {
        return;
    }
    let mut calls: HashMap<FuncId, Vec<(FuncId, &Call)>> = HashMap::new();
    for (from, l) in &left {
        for c in &l.calls {
            calls.entry(c.func).or_default().push((*from, c));
        }
    }
    let mut kept = called_otherwise(&cx.hir);
    let mut written: HashMap<FuncId, usize> = open.iter().map(|o| (o.0, 0)).collect();
    for e in cx.hir.funcs.iter().filter_map(|f| f.body.as_ref()).flat_map(|b| &b.exprs) {
        match e.kind {
            ExprKind::Call { func, .. } => {
                if let Some(n) = written.get_mut(&func) {
                    *n += 1;
                }
            }
            ExprKind::CCallback(func) => {
                kept.insert(func);
            }
            _ => {}
        }
    }
    // A call that was not read, such as one no path reaches, says nothing.
    for (f, n) in &written {
        let read: HashSet<(FuncId, TextRange)> =
            calls.get(f).into_iter().flatten().map(|c| (c.0, c.1.at.range)).collect();
        if *n == 0 || read.len() != *n {
            kept.insert(*f);
        }
    }
    for (func, o) in open.into_iter().filter(|o| !kept.contains(&o.0)) {
        let calls = &calls[&func];
        // What is known of a value changed in place may be so no more.
        let sure = !calls.iter().any(|(from, _)| changes_in_place(&cx.hir, *from));
        let proves = |(_, c): &(FuncId, &Call)| {
            let n = c.args.len();
            let given = |p: &usize| *p < 2 * n && c.args[p % n].is_some();
            let mut each: Vec<Linear> = c.args.iter().map(|a| a.clone().unwrap_or_default()).collect();
            each.extend_from_within(..);
            for low in &mut each[n..] {
                *low = Flow::low(low);
            }
            o.goal.places().iter().all(given) && said_with(&o.goal, &each).is_some_and(|g| c.facts.prove(&g).proved)
        };
        if !calls.iter().all(proves) {
            continue;
        }
        if let Some(body) = &mut cx.hir.funcs[func.0 as usize].body
            && sure
            && let Err(at) = body.proved.binary_search_by_key(&o.check.0, |e| e.0)
        {
            body.proved.insert(at, o.check);
        }
        if let Some(at) = o.listed.unproved {
            cx.unproved[at].1.proved = true;
        }
        if let Some(at) = o.listed.report {
            facts_report::proved_by_calls(at, calls.iter().map(|(_, c)| (c.at.file, c.at.range.start().into())));
        }
        if let Some(at) = o.listed.body
            && let Some(e) = cx.hir.funcs[func.0 as usize].body.as_mut().and_then(|b| b.conditions.0.get_mut(at))
        {
            facts_report::by_calls(e, calls.iter().map(|(_, c)| (c.at.file, c.at.range.start().into())));
        }
    }
}

/// What is known at the calls of `func` to those that ask, read now.
fn read_calls(cx: &mut Cx, func: FuncId, later: Later, asking: &HashSet<FuncId>) -> Vec<Call> {
    let Some(body) = cx.hir.funcs[func.0 as usize].body.take() else { return Vec::new() };
    cx.incr.running.push((func, Vec::new()));
    let mut ck = BodyCk::new(cx, later.file, func);
    (ck.body, ck.self_local, ck.met, ck.lazy_locals) = (body, later.self_local, later.met, later.lazy);
    super::read_calls(&mut ck, asking);
    let body = std::mem::take(&mut ck.body);
    cx.incr.running.pop();
    cx.hir.funcs[func.0 as usize].body = Some(body);
    cx.callers.remove(&func).unwrap_or_default().calls
}

/// Leaves the calls of the body for later.
pub(super) fn leave_calls(ck: &mut BodyCk) {
    let mut calls: Vec<FuncId> = Vec::new();
    for e in &ck.body.exprs {
        if let ExprKind::Call { func, .. } = e.kind
            && !calls.contains(&func)
            && asks_callers(ck.cx, func)
        {
            calls.push(func);
        }
    }
    if !calls.is_empty() {
        let (met, lazy) = (ck.met.clone(), ck.lazy_locals.clone());
        let later = Later { calls, file: ck.file, self_local: ck.self_local, met, lazy };
        ck.cx.callers.entry(ck.func).or_default().later = Some(later);
    }
}

impl Flow<'_, '_> {
    /// The call `e` of `func`, whose arguments were computed and are `v`.
    pub(super) fn called(&mut self, e: ExprId, func: FuncId, args: &[(usize, ExprId)], v: &[Option<Linear>]) {
        if self.trying > 0 || !self.st.live || !self.reads_calls || !asks_callers(self.ck.cx, func) {
            return;
        }
        let mut each = vec![None; self.ck.cx.hir.funcs[func.0 as usize].params.len()];
        for (&(i, _), v) in args.iter().zip(v) {
            each[i] = v.clone();
        }
        let call = Call { func, at: self.ck.body.expr(e).span, facts: self.st.facts.clone(), args: each };
        self.ck.cx.callers.entry(self.ck.func).or_default().calls.push(call);
    }

    /// What is not proved here of `goal`, said of the parameters: `None`
    /// when it names anything else.
    pub(super) fn left_to_callers(&self, goal: Option<&Form>) -> Option<Vec<Form>> {
        let goal = goal.filter(|_| self.asks_callers && self.trying == 0 && self.st.live)?;
        let params = self.ck.own_params();
        let locals = &self.ck.body.locals;
        let given = |p: usize| match self.places[p].key {
            Key::Local(l) | Key::Count(l) if !locals[l.0 as usize].mutable => params.iter().position(|q| *q == l),
            Key::Low(l, ref path) if path.is_empty() && !locals[l.0 as usize].mutable => {
                params.iter().position(|q| *q == l).map(|i| params.len() + i)
            }
            _ => None,
        };
        let each: Vec<Linear> =
            (0..self.places.len()).map(|p| given(p).map(Linear::place).unwrap_or_default()).collect();
        let parts = match goal {
            Form::All(parts) => parts.as_slice(),
            one => std::slice::from_ref(one),
        };
        let left = parts.iter().filter(|p| !self.st.facts.prove(p).proved);
        left.map(|p| said_with(p, &each).filter(|_| p.places().into_iter().all(|p| given(p).is_some()))).collect()
    }

    /// The check `e` is made unless every call proves what is `left`.
    pub(super) fn wait(&mut self, e: ExprId, left: Option<Vec<Form>>, listed: Listed) {
        if !self.asks_callers || self.trying > 0 {
            return;
        }
        let at = self.waiting.entry(e.0).or_insert_with(|| (Some(Vec::new()), listed));
        at.0 = at.0.take().zip(left).map(|(mut all, left)| {
            all.extend(left);
            all
        });
    }

    /// The same of the checks that were just written after the expression
    /// `from`, one for each of `left`.
    pub(super) fn wait_all(&mut self, from: usize, left: Vec<(Option<Vec<Form>>, Listed)>) {
        let made = |e: &usize| matches!(self.ck.body.exprs[*e].kind, ExprKind::Builtin(Builtin::Require, _));
        let made: Vec<usize> = (from..self.ck.body.exprs.len()).filter(made).collect();
        if made.len() == left.len() {
            for (e, (left, listed)) in made.into_iter().zip(left) {
                self.wait(ExprId(e as u32), left, listed);
            }
        }
    }

    /// The checks written after the expression `from` are of what is proved.
    pub(super) fn proved_from(&mut self, from: usize) {
        for e in from..self.ck.body.exprs.len() {
            if matches!(self.ck.body.exprs[e].kind, ExprKind::Builtin(Builtin::Require, _)) {
                self.proofs.insert(ExprId(e as u32), true);
            }
        }
    }

    /// Leaves the checks of the body that only wait for its calls to them.
    pub(super) fn ask_callers(&mut self) {
        let waiting = std::mem::take(&mut self.waiting).into_iter();
        let left = waiting.filter_map(|(e, (left, listed))| Some((ExprId(e), Form::All(left?), listed)));
        let open: Vec<Open> = left.take(MOST_ASKED).map(|(check, goal, listed)| Open { check, goal, listed }).collect();
        if !open.is_empty() {
            self.ck.cx.callers.entry(self.ck.func).or_default().open.extend(open);
        }
    }
}
