// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the facts of a body say of the tests written in it, for the lint
//! `known-condition` (`crate::tested`), and the facts only a test needs:
//! whether a local is null, and what a `Bool` local holds. Such a local is
//! a place that is 0 or 1. Its facts live and die as those of numbers do,
//! and never join them: a condition of a type is proved as without them.

use std::collections::{HashMap, HashSet};

use dovy_syntax::{TextRange, TextSize};
use smallvec::smallvec;

use super::near::{self, Near};
use super::parts::question;
use super::{BodyCk, Flow, Key, Linear, Place, Stamps, State, Test, Unnamed, inferred, is_temp, stated};
use crate::check::opaque::{is_opaque, shown_text};
use crate::check::prove::{BY_TYPE, Exact, Fact, Form, Ineq};
use crate::contracts::Asks;
use crate::facts_report;
use crate::tested::{Kind, Tested, Verdict};
use crate::{Arm, BinOp, Builtin, ExprId, ExprKind, FuncId, InterpPart, Lit, LocalId, PatId, PatKind, Ty, UnOp};

/// The tests of a body, as they are read.
#[derive(Default)]
pub(super) struct Tests {
    /// Whether they are noted.
    pub wanted: bool,
    /// They ask twice of a part of a value, or of what a `Bool` keeps: the
    /// whole body is followed, with what is known of these.
    pub parts: bool,
    /// Nothing else is asked of the body: what is learned beside the facts
    /// of 32.4 can settle a test, and proves nothing.
    alone: bool,
    found: Vec<Tested>,
    /// What each condition, and each pattern of an arm, was found to give
    /// wherever it was read.
    answers: HashMap<ExprId, Verdict>,
    arms: HashMap<PatId, Verdict>,
    /// The text of the test being read: its parts that stand for all of
    /// it, as the two comparisons of `x in 1..9`, are not tests.
    whole: Option<TextRange>,
    /// A part of it says nothing here, or not all it asks.
    vague: bool,
    kind: Kind,
    /// It says that a name is not null, which is known, but the code after
    /// it reads that name as a `T` thanks to it.
    needed: bool,
    /// What was known once the values of a comparison were computed, when a
    /// function called there says something of its result.
    pub told: Option<State>,
    /// The locals a test could be settled by, or none for all of them.
    pub near: Option<Near>,
    /// With `near`, the expressions that name one of them or end the code
    /// around them: the others change nothing.
    pub matters: Vec<bool>,
    /// Where a `let` was given a value written in the source.
    written: HashSet<u32>,
    /// The places of what was computed from such values: `price * count`.
    computed: HashSet<usize>,
}

/// What was found of the tests read since some point.
pub(super) struct Found {
    found: Vec<Tested>,
    answers: HashMap<ExprId, Verdict>,
    arms: HashMap<PatId, Verdict>,
}

/// What the tests of a body give: the conditions with one answer, and the
/// patterns that never match.
#[derive(Default)]
pub(super) struct Answers {
    pub found: Vec<Tested>,
    pub settled: Vec<(ExprId, bool)>,
    pub never_taken: Vec<PatId>,
}

impl Answers {
    /// Whether a test has one answer.
    pub fn any(&self) -> bool {
        self.found.iter().any(|t| t.verdict != Verdict::Open)
    }

    /// Of the answers told, keeps those that `other` gives too, a reading
    /// in which no `const` has a value. What this build proved is still
    /// settled.
    pub fn keep(&mut self, other: &Answers) {
        for t in self.found.iter_mut().filter(|t| t.verdict != Verdict::Open) {
            let mut same = other.found.iter().filter(|o| o.range == t.range);
            *t = match same.next() {
                Some(first) if first.verdict == t.verdict && same.all(|o| o.verdict == t.verdict) => first.clone(),
                _ => Tested { verdict: Verdict::Open, facts: Vec::new(), written: false, ..t.clone() },
            };
        }
    }

    /// Adds the answers of a second reading of the same body.
    pub fn join(&mut self, other: Answers) {
        for t in self.found.iter_mut().filter(|t| t.verdict == Verdict::Open) {
            let mut same = other.found.iter().filter(|o| o.range == t.range);
            if let Some(first) = same.next()
                && same.all(|o| o.verdict == first.verdict)
            {
                *t = first.clone();
            }
        }
        self.settled.extend(other.settled);
        self.settled.sort_unstable_by_key(|t| t.0.0);
        self.settled.dedup_by_key(|t| t.0);
        self.never_taken.extend(other.never_taken);
        self.never_taken.sort_unstable_by_key(|p| p.0);
        self.never_taken.dedup();
    }
}

impl Tests {
    /// The body has nothing but its tests to be read for: only what one
    /// could be settled by is followed.
    pub fn alone(&mut self, ck: &BodyCk) {
        self.alone = true;
        self.parts = self.wanted && near::asks_parts(ck);
        if self.wanted && !self.parts {
            self.near = Near::of(ck);
            self.wanted = self.near.as_ref().is_none_or(Near::has_any);
        }
    }

    /// Whether what is learned beside the facts of 32.4 is of use.
    pub fn more(&self) -> bool {
        self.wanted && self.alone
    }

    /// Gives what was found so far, and starts again without it.
    pub fn set_aside(&mut self) -> Found {
        Found {
            found: std::mem::take(&mut self.found),
            answers: std::mem::take(&mut self.answers),
            arms: std::mem::take(&mut self.arms),
        }
    }

    pub fn take_back(&mut self, before: Found) {
        (self.found, self.answers, self.arms) = (before.found, before.answers, before.arms);
    }

    pub fn add(&mut self, since: Found) {
        self.found.extend(since.found);
        since.answers.into_iter().for_each(|(e, v)| answered(&mut self.answers, e, v));
        since.arms.into_iter().for_each(|(p, v)| answered(&mut self.arms, p, v));
    }

    /// Only the code of the project checked is read for its tests, as it
    /// was written: not what an annotation or a type made of it.
    pub fn of(ck: &BodyCk) -> Tests {
        let pkgs = &ck.cx.pkgs;
        let name = pkgs.names[pkgs.pkg_of(ck.file)].as_str();
        let own = pkgs.file_scope.get(ck.file).is_none_or(|s| *s == 0)
            && pkgs.pkg_of(ck.file) != pkgs.prelude
            && name != "std"
            && !name.starts_with("std.");
        let written = !ck.cx.in_generated_body && !ck.cx.in_generated_code && !ck.cx.reflect.is_expansion(ck.func);
        let tests = |kind: &ExprKind| {
            matches!(
                kind,
                ExprKind::If { .. }
                    | ExprKind::While { .. }
                    | ExprKind::Match { .. }
                    | ExprKind::Logic(..)
                    | ExprKind::Unary(UnOp::Not, _)
                    | ExprKind::Builtin(Builtin::Require, _)
            )
        };
        let wanted = own && written && ck.body.exprs.iter().any(|e| tests(&e.kind));
        Tests { wanted, ..Tests::default() }
    }

    /// What was found, once the body is read.
    pub fn tested(&mut self) -> Answers {
        let of = |(e, v): (&ExprId, &Verdict)| (*v != Verdict::Open).then_some((*e, *v == Verdict::Always));
        let mut tests: Vec<(ExprId, bool)> = self.answers.iter().filter_map(of).collect();
        tests.sort_unstable_by_key(|t| t.0.0);
        let mut arms: Vec<PatId> = self.arms.iter().filter(|a| *a.1 == Verdict::Never).map(|a| *a.0).collect();
        arms.sort_unstable_by_key(|p| p.0);
        Answers { found: std::mem::take(&mut self.found), settled: tests, never_taken: arms }
    }

    /// Whether what `l` holds is of use here.
    pub fn follows(&self, l: LocalId) -> bool {
        self.near.as_ref().is_none_or(|n| n.has(l))
    }
}

/// `of` was found to give `v`: code read twice must give it both times.
fn answered<T: Eq + std::hash::Hash>(all: &mut HashMap<T, Verdict>, of: T, v: Verdict) {
    all.entry(of).and_modify(|was| *was = if *was == v { v } else { Verdict::Open }).or_insert(v);
}

/// The text of a value without a name is not kept.
fn leave_nameless(facts: &mut [(String, u32)]) {
    let nameless =
        |f: &str| f.contains('\u{1}') || f.contains("the start") || f.contains("the end") || f.contains("old(");
    facts.iter_mut().filter(|f| nameless(&f.0)).for_each(|f| f.0.clear());
}

impl Flow<'_, '_> {
    /// Evaluates the condition `e`, and notes what was known of it.
    pub(super) fn test(&mut self, e: ExprId) -> Test {
        let range = self.ck.range(e);
        let part = self.tests.whole == Some(range);
        let joins = match *self.ck.kind(e) {
            ExprKind::Unary(UnOp::Not, a) | ExprKind::Logic(_, a, _) => self.ck.range(a) != range,
            ExprKind::Lit(_) => true,
            _ => false,
        };
        let noted = self.tests.wanted && self.trying == 0 && self.st.live && !self.st.idle;
        if !noted || part || joins || self.ck.body.comptime_conds.contains(&e) {
            let t = self.split(e);
            self.tests.vague |= part && (t.holds.is_none() || t.fails.is_none());
            return t;
        }
        let mut before = self.st.clone();
        let outer = (self.tests.whole.replace(range), std::mem::take(&mut self.tests.vague));
        let needed = std::mem::take(&mut self.tests.needed);
        // What a comparison left while a loop was tried is not of this test.
        self.tests.told = None;
        let mut t = self.split(e);
        let vague = std::mem::replace(&mut self.tests.vague, outer.1);
        self.tests.whole = outer.0;
        if std::mem::replace(&mut self.tests.needed, needed) {
            self.tests.needed = outer.0.is_some();
            self.tests.found.push(Tested::open(range));
            answered(&mut self.tests.answers, e, Verdict::Open);
            return t;
        }
        let plain = matches!(self.ck.kind(e), ExprKind::Binary(..) | ExprKind::Call { .. });
        if let Some(told) = self.tests.told.take().filter(|_| plain) {
            before = told;
        }
        // What the test says is read where its values were computed.
        let holds = t.holds.as_ref().filter(|f| t.yes.agrees(&before, f));
        // Of a float that may be NaN, only what holds is concluded.
        let exact = !vague && (t.fails.is_some() || self.is_float_test(e));
        let verdict = self.note(range, self.tests.kind, before, holds, exact);
        answered(&mut self.tests.answers, e, verdict);
        match verdict {
            Verdict::Always => t.no.idle = true,
            Verdict::Never => t.yes.idle = true,
            Verdict::Open => {}
        }
        t
    }

    /// The condition of a `require`, or of an `assert`: that one states a
    /// step on purpose, so nothing is said of it.
    pub(super) fn test_required(&mut self, e: ExprId, require: bool) -> Test {
        let kind = std::mem::replace(&mut self.tests.kind, Kind::Require);
        let wanted = self.tests.wanted;
        self.tests.wanted &= require;
        let t = self.test(e);
        self.tests.wanted = wanted;
        self.tests.kind = kind;
        t
    }

    /// The arm `a` of a `match`, whose pattern says `says`, before `later`.
    /// One that nothing reaches can go only where another takes the rest.
    pub(super) fn arm(&mut self, a: &Arm, says: Option<&Form>, later: &[Arm]) {
        let Some(p) = a.pat.filter(|_| self.tests.wanted && self.trying == 0 && self.st.live && !self.st.idle) else {
            return;
        };
        let takes_all = |a: &Arm| {
            a.guard.is_none()
                && a.pat.is_none_or(|p| matches!(self.ck.body.pat(p).kind, PatKind::Wild | PatKind::Bind(_)))
        };
        if later.iter().any(takes_all) {
            let range = self.ck.body.pat(p).span.range;
            let verdict = self.note(range, Kind::Arm, self.st.clone(), says, false);
            answered(&mut self.tests.arms, p, verdict);
        }
    }

    /// Notes what the facts of `st` say of a test that asks `holds`, and
    /// with `exact`, no more than that. Gives that answer.
    fn note(&mut self, range: TextRange, kind: Kind, st: State, holds: Option<&Form>, exact: bool) -> Verdict {
        let here = std::mem::take(&mut self.st);
        self.go_to(st);
        let (mut verdict, mut facts, mut written) = (Verdict::Open, Vec::new(), false);
        // A comparison of constants is a switch: `if LEVEL > 2`.
        if let Some(f) = holds.filter(|f| !f.places().is_empty()) {
            let not = f.contrary();
            if is_opaque(f) {
                (verdict, facts) = self.said_before(f, &not, exact);
                written = facts.iter().any(|f| self.tests.written.contains(&f.1));
                facts = self.as_written(facts);
                leave_nameless(&mut facts);
                self.st = here;
                self.tests.found.push(Tested { range, kind, verdict, facts, written });
                return verdict;
            }
            let (yes, no) = (self.st.facts.prove(f), self.st.facts.prove(&not));
            if yes.proved && no.proved {
                // What is known contradicts itself: nothing comes here.
                self.st = here;
                return Verdict::Open;
            }
            let known = if yes.proved && exact { Some((Verdict::Always, yes, f)) } else { None };
            if let Some((v, proof, goal)) = known.or_else(|| no.proved.then_some((Verdict::Never, no, &not))) {
                verdict = v;
                written = proof.used.iter().any(|&n| self.is_from_written(&self.st.facts.list[n]));
                facts = self.as_written(self.reasons(Some(goal)).1);
                leave_nameless(&mut facts);
            }
        }
        self.st = here;
        // Another build may give a constant another value.
        let told = if verdict != Verdict::Open && self.names_const(range) {
            Tested::open(range)
        } else {
            Tested { range, kind, verdict, facts, written }
        };
        self.tests.found.push(told);
        verdict
    }

    /// Whether the code at `range` names a `const`.
    fn names_const(&self, range: TextRange) -> bool {
        self.ck.body.exprs.iter().any(|x| {
            matches!(x.kind, ExprKind::Call { func, .. } if inferred::is_const(self.ck.cx, func))
                && range.contains_range(x.span.range)
        })
    }

    /// `facts` without a `byteCount` that the program did not write: a
    /// comparison of texts, or a text given to a variable, says how long it
    /// is, and is itself what a reader looks for.
    fn as_written(&self, facts: Vec<(String, u32)>) -> Vec<(String, u32)> {
        let mut out = Vec::new();
        for (text, at) in facts {
            let one = if text.contains(".byteCount") { (self.text_of(&text, at), at) } else { (text, at) };
            if !out.contains(&one) {
                out.push(one);
            }
        }
        out
    }

    /// `fact`, about how long a text is, as the code at `at` says it; empty
    /// where that has no short form.
    fn text_of(&self, fact: &str, at: u32) -> String {
        let at_least = fact.ends_with(" != 0") || fact.starts_with("1 <= ");
        let name = |e: ExprId| match self.ck.kind(e) {
            ExprKind::Local(l) if !is_temp(self.ck, *l) => Some(self.ck.body.locals[l.0 as usize].name.clone()),
            ExprKind::Lit(Lit::Str(s)) => Some(shown_text(s)),
            _ => None,
        };
        let empty = |e: ExprId| matches!(self.ck.kind(e), ExprKind::Lit(Lit::Str(s)) if s.is_empty());
        let mut whole: Option<&crate::Expr> = None;
        for x in self.ck.body.exprs.iter().filter(|x| u32::from(x.span.range.start()) == at) {
            match x.kind {
                ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b) if self.ck.ty(a) == Ty::Str => {
                    let sign = if at_least && (empty(a) || empty(b)) { "!=" } else { "==" };
                    return name(a).zip(name(b)).map_or_else(String::new, |(a, b)| format!("{a} {sign} {b}"));
                }
                ExprKind::Call { func, receiver: Some(r), .. } if self.is_empty_text(func, r) => {
                    let no = if at_least { "not " } else { "" };
                    return name(r).map_or_else(String::new, |r| format!("{no}{r}.isEmpty"));
                }
                _ => {}
            }
            if whole.is_none_or(|w| w.span.range.end() < x.span.range.end()) {
                whole = Some(x);
            }
        }
        let Some(whole) = whole else { return String::new() };
        if let ExprKind::Lit(Lit::Str(s)) = &whole.kind {
            let of = fact.split(".byteCount").next().unwrap_or_default();
            let of = of.rsplit(' ').next().unwrap_or_default();
            return format!("{of} == {}", shown_text(s));
        }
        let counts = |x: &crate::Expr| {
            matches!(x.kind, ExprKind::Builtin(Builtin::ByteCount, _)) && whole.span.range.contains_range(x.span.range)
        };
        if self.ck.body.exprs.iter().any(counts) { fact.into() } else { String::new() }
    }

    /// The same of a test `f` that calls a predicate (32.7), whose contrary
    /// is `not`: known where the predicate said it of the same values.
    fn said_before(&self, f: &Form, not: &Form, exact: bool) -> (Verdict, Vec<(String, u32)>) {
        match (self.st.knows(f), self.st.knows(not)) {
            (true, false) if exact => (Verdict::Always, self.said_of(f)),
            (false, true) => (Verdict::Never, self.said_of(not)),
            _ => (Verdict::Open, Vec::new()),
        }
    }

    /// Whether `e` can be a number that names no local, such as `-1`, or
    /// the count of a list written there.
    pub(super) fn may_be_number(&self, e: ExprId) -> bool {
        match self.ck.kind(e) {
            ExprKind::Block { stmts, .. } => stmts.is_empty(),
            // How many a list or a map holds is a number of its own,
            // whatever it is the count of.
            ExprKind::Call { func, receiver, args, .. } => {
                stated::is_bound(self.ck, *func)
                    || inferred::infers(self.ck.cx, *func)
                    || (args.is_empty()
                        && receiver.is_some_and(|r| self.is_counted(self.ck.ty(r)))
                        && self.member(*func) == "count")
            }
            ExprKind::Lit(_)
            | ExprKind::Unary(..)
            | ExprKind::Binary(..)
            | ExprKind::ListLit(_)
            | ExprKind::Interp(_)
            | ExprKind::Builtin(Builtin::Convert | Builtin::ByteCount, _) => true,
            _ => false,
        }
    }

    // ------------------------------------------------------- null and Bool

    /// The place that says whether `key`'s local is null, or true.
    pub(super) fn yes_or_no_of(&mut self, l: LocalId, key: Key) -> Option<Linear> {
        let mutable = self.ck.body.locals[l.0 as usize].mutable;
        if !self.is_followed(l)
            || is_temp(self.ck, l)
            || self.ck.lazy_locals.contains(&l)
            || self.shared.contains(&l)
            || (mutable && l.0 < self.lambda)
        {
            return None;
        }
        Some(Linear::place(self.place(key, 0, 1)))
    }

    /// What the condition `e` says when it is a null test of a local, or
    /// a `Bool` local.
    pub(super) fn yes_or_no(&mut self, e: ExprId) -> Option<Form> {
        if self.flags && !matches!(*self.ck.kind(self.asked_of(e)), ExprKind::Local(l) if !is_temp(self.ck, l)) {
            let (of, asks, negated) = question(self.ck, e)?;
            let at = self.asked_part(of, asks)?;
            return if negated { at.at_most(&Linear::default(), 0) } else { Linear::constant(1).at_most(&at, 0) };
        }
        let (l, key, yes) = match *self.ck.kind(e) {
            ExprKind::IsNull { value, negated } => match *self.ck.kind(value) {
                ExprKind::Local(l) => (l, Key::Null(l, Vec::new()), !negated),
                _ => return None,
            },
            ExprKind::Local(l) if self.ck.ty(e) == Ty::Bool => (l, Key::Flag(l, Vec::new()), true),
            _ => return None,
        };
        let at = self.yes_or_no_of(l, key)?;
        if let ExprKind::IsNull { value, .. } = *self.ck.kind(e)
            && self.tests.wanted
            && !self.ck.tested_again.contains(&value)
            && at.at_most(&Linear::default(), 0).is_some_and(|f| self.st.facts.prove(&f).proved)
        {
            self.tests.needed |= self.narrows(l, self.ck.range(e).start());
        }
        if yes { Linear::constant(1).at_most(&at, 0) } else { at.at_most(&Linear::default(), 0) }
    }

    /// Evaluates `e`, a test like `m.containsKey(k)`: its answer stays the
    /// same while `m` does, and a yes says that `m` is not empty. Only
    /// where the facts are read for the tests alone.
    pub(super) fn held_test(&mut self, e: ExprId, held: near::Held) -> Test {
        self.value(e);
        let count = self.computed(held.receiver);
        let filled = count.filter(|_| held.least > 0).and_then(|c| Linear::constant(held.least).at_most(&c, 0));
        let Some(arg) = held.arg else {
            self.here(self.ck.body.expr(e).span);
            let st = std::mem::take(&mut self.st);
            return Test { yes: st.clone().with(&filled), no: st, holds: None, fails: None };
        };
        let at = self.yes_or_no_of(held.of, Key::Said(held.of, held.func, arg));
        if let Some([(p, _)]) = at.as_ref().map(|at| at.terms.as_slice())
            && self.places[*p].named.is_empty()
        {
            self.places[*p].named = facts_report::text_at(self.ck.range(e));
        }
        self.here(self.ck.body.expr(e).span);
        let yes = at.and_then(|at| Linear::constant(1).at_most(&at, 0));
        let holds = yes.clone().map(|yes| match filled {
            Some(f) => Form::All(vec![yes, f]),
            None => yes,
        });
        let fails = yes.as_ref().map(Form::contrary);
        let st = std::mem::take(&mut self.st);
        Test { yes: st.clone().with(&holds), no: st.with(&fails), holds, fails }
    }

    /// The list that `func` gives at `e`, of some of the elements of
    /// another: no more than it had, and no more than `take` asks for.
    pub(super) fn kept_some(
        &mut self,
        e: ExprId,
        func: FuncId,
        v: &[Option<Linear>],
        stamps: &[Option<Stamps>],
    ) -> Option<Linear> {
        let still = |f: &Self, i: usize| -> Option<Linear> {
            v[i].clone().filter(|v| stamps[i].as_ref().is_some_and(|s| f.still(v, s)))
        };
        let had = still(self, 0);
        let most = if self.member(func) == "take" { still(self, 1) } else { None };
        if had.is_none() && most.is_none() {
            return None;
        }
        let result = self.unnamed(e, self.ck.ty(e));
        self.here(self.ck.body.expr(e).span);
        if let Some(f) = had.and_then(|had| result.at_most(&had, 0)) {
            self.st.facts.add(&f);
        }
        if let Some(n) = most
            && let Some((within, none)) = result.at_most(&n, 0).zip(result.at_most(&Linear::default(), 0))
        {
            // Of a number below 0 it takes none.
            let f = if n.terms.is_empty() && n.k >= 0 { within } else { Form::Any(vec![within, none]) };
            self.st.facts.add(&f);
        }
        Some(result)
    }

    /// `"a$b"`, written at `e`: as long as its texts together, or longer
    /// where another value is written in it.
    pub(super) fn interpolated(&mut self, e: ExprId, parts: &[InterpPart]) -> Option<Linear> {
        let mut said = 0;
        let mut each = Vec::new();
        for p in parts {
            match p {
                InterpPart::Text(s) => said += s.len() as i128,
                InterpPart::Expr(x) => each.push(*x),
            }
        }
        let v = self.values(&each);
        let mut least = Linear::constant(said);
        let mut whole = true;
        for (x, v) in each.iter().zip(v) {
            match v.filter(|_| self.ck.ty(*x) == Ty::Str) {
                Some(v) => least = least.plus(&v)?,
                None => whole = false,
            }
        }
        if whole {
            return Some(least);
        }
        if said == 0 && least.terms.is_empty() {
            return None;
        }
        let result = self.unnamed(e, Ty::Str);
        self.here(self.ck.body.expr(e).span);
        if let Some(f) = least.at_most(&result, 0) {
            self.st.facts.add(&f);
        }
        Some(result)
    }

    /// Whether `e` is made of comparisons.
    pub(super) fn decides(&self, e: ExprId) -> bool {
        match self.ck.kind(e) {
            ExprKind::Unary(UnOp::Not, _) | ExprKind::Logic(..) => true,
            ExprKind::Binary(op, ..) => op.is_comparison(),
            _ => false,
        }
    }

    /// Evaluates `e`, made of comparisons, for its value: it is true where
    /// they hold.
    pub(super) fn decided(&mut self, e: ExprId) {
        let t = self.test(e);
        self.go_to(t.yes);
        let at = self.new_flag(e);
        let mut yes = std::mem::take(&mut self.st);
        self.go_to(t.no);
        let mut no = std::mem::take(&mut self.st);
        let says = |f: Option<Form>, more: Option<Form>| match (f, more) {
            (Some(f), Some(g)) => Some(Form::All(vec![f, g])),
            (f, g) => f.or(g),
        };
        let (is, not) = (Linear::constant(1).at_most(&at, 0), at.at_most(&Linear::default(), 0));
        yes = yes.with(&is);
        no = no.with(&not);
        let (st, _) = self.either((yes, says(is, t.holds)), (no, says(not, t.fails)));
        self.st = st;
        self.learn_part(e, Vec::new(), Asks::Flag, at);
    }

    /// What a null test is about, or `e` itself.
    fn asked_of(&self, e: ExprId) -> ExprId {
        if let ExprKind::IsNull { value, .. } = *self.ck.kind(e) { value } else { e }
    }

    /// Whether the code from `start` on reads `l`, a `T?`, as a `T`.
    fn narrows(&self, l: LocalId, start: TextSize) -> bool {
        self.ck.body.exprs.iter().any(|x| match x.kind {
            ExprKind::NonNull(v) => {
                x.span.range.start() >= start && matches!(*self.ck.kind(v), ExprKind::Local(m) if m == l)
            }
            _ => false,
        })
    }

    /// `l` is declared with `init`.
    pub(super) fn begins(&mut self, l: LocalId, init: Option<ExprId>) {
        let Some(init) = init else { return };
        let mutable = self.ck.body.locals[l.0 as usize].mutable;
        if self.tests.wanted && !mutable && self.is_written(init) {
            self.tests.written.insert(self.ck.range(init).start().into());
        }
        self.holds(l, init);
    }

    /// `target` was given `value`.
    pub(super) fn assigned(&mut self, target: ExprId, value: ExprId) {
        if let ExprKind::Local(l) = *self.ck.kind(target) {
            // With `flags`, what was known went when it was stored, and
            // what the value has was kept then.
            if !self.flags {
                self.forget(l);
            }
            self.holds(l, value);
        }
    }

    /// Whether `f` says what a value written in the source is, or what one
    /// computed from such values lies between.
    fn is_from_written(&self, f: &Fact) -> bool {
        if f.at == BY_TYPE {
            f.form.places().iter().any(|p| self.tests.computed.contains(p))
        } else {
            self.tests.written.contains(&f.at)
        }
    }

    /// `v` was computed from `from`: what a test says of it rests on the
    /// values written in the source that these are known by, if any is.
    pub(super) fn computes(&mut self, v: &Linear, from: [Option<&Linear>; 2]) {
        if !self.tests.wanted || (self.tests.written.is_empty() && self.tests.computed.is_empty()) {
            return;
        }
        let mut of: Vec<usize> = from.into_iter().flatten().flat_map(|l| l.terms.iter().map(|t| t.0)).collect();
        let mut next = 0;
        while let Some(&p) = of.get(next) {
            next += 1;
            for f in self.st.facts.list.iter() {
                let places = f.form.places();
                if !places.contains(&p) {
                    continue;
                }
                if self.is_from_written(f) {
                    self.tests.computed.extend(v.terms.iter().map(|t| t.0));
                    return;
                }
                of.extend(places.iter().filter(|q| !of.contains(q)).copied().collect::<Vec<_>>());
            }
        }
    }

    /// Whether `e` is a value written in the source: `20`, `[1, 2]`.
    fn is_written(&self, e: ExprId) -> bool {
        match self.ck.kind(e) {
            ExprKind::Lit(_) | ExprKind::ListLit(_) => true,
            ExprKind::Lift(x) | ExprKind::Unary(_, x) => self.is_written(*x),
            ExprKind::Binary(_, x, y) => self.is_written(*x) && self.is_written(*y),
            _ => false,
        }
    }

    /// `l` holds what `e` gave: null, not null, `true` or `false`, or what
    /// another local holds.
    fn holds(&mut self, l: LocalId, e: ExprId) {
        if !self.tests.wanted && !self.flags {
            return;
        }
        let ty = self.ck.body.locals[l.0 as usize].ty;
        let nullable = matches!(ty, Ty::Nullable(_));
        if !nullable && ty != Ty::Bool {
            return;
        }
        let key = |l| if nullable { Key::Null(l, Vec::new()) } else { Key::Flag(l, Vec::new()) };
        let value = match *self.ck.kind(e) {
            ExprKind::Lit(Lit::Null) => Some(Linear::constant(1)),
            ExprKind::Lift(_) => Some(Linear::default()),
            ExprKind::Lit(Lit::Bool(b)) => Some(Linear::constant(b.into())),
            // `keep_parts` said it.
            ExprKind::Local(_) if self.flags => None,
            ExprKind::Local(m) if m != l && self.ck.ty(e) == ty => self.yes_or_no_of(m, key(m)),
            _ => None,
        };
        if let Some(v) = value
            && let Some(at) = self.yes_or_no_of(l, key(l))
            && let Some(f) = at.equals(&v)
        {
            self.st.facts.add(&f);
        }
    }

    /// `l` holds another value: what a test said of it is gone.
    pub(super) fn forget(&mut self, l: LocalId) {
        for p in 0..self.places.len() {
            let of = match self.places[p].key {
                Key::Null(x, _) | Key::Flag(x, _) | Key::Variant(x, _) | Key::Is(x, ..) | Key::Said(x, ..) => Some(x),
                _ => None,
            };
            if of == Some(l) {
                self.change(p, None);
            }
        }
    }

    /// The local that the place `p` is about.
    pub(super) fn local_of(&self, p: usize) -> Option<LocalId> {
        if let Key::Element(l, ..) = self.places[p].key {
            return Some(l);
        }
        self.places[p].key.path().map(|(l, _)| l)
    }

    /// Whether `f` is about null or a `Bool`, not about numbers.
    pub(super) fn is_yes_or_no(&self, f: &Form) -> bool {
        f.places().iter().any(|&p| self.says_yes_or_no(p))
    }

    /// The call of a predicate is a place that is not one of these.
    fn says_yes_or_no(&self, p: usize) -> bool {
        self.places.get(p).is_some_and(|p| p.asks.yes_or_no())
    }

    /// Two conditions one of which decided, to be joined by `or`: both
    /// about numbers, with what else they say left out, or neither.
    pub(super) fn of_one_kind(&self, a: Option<Form>, b: Option<Form>) -> (Option<Form>, Option<Form>) {
        let (Some(a), Some(b)) = (a, b) else { return (None, None) };
        if self.flags {
            return (Some(a), Some(b));
        }
        let only = |f: &Form| f.places().iter().all(|&p| self.says_yes_or_no(p));
        if only(&a) && only(&b) && !a.places().is_empty() && !b.places().is_empty() {
            return (Some(a), Some(b));
        }
        (self.of_numbers(a), self.of_numbers(b))
    }

    fn of_numbers(&self, f: Form) -> Option<Form> {
        if !self.is_yes_or_no(&f) {
            return Some(f);
        }
        let Form::All(parts) = f else { return None };
        let mut kept: Vec<Form> = parts.into_iter().filter_map(|p| self.of_numbers(p)).collect();
        match kept.len() {
            0 => None,
            1 => kept.pop(),
            _ => Some(Form::All(kept)),
        }
    }

    /// `a` and `b`, two answers, where `i` says that `b` is yes when `a` is.
    pub(super) fn follows(&self, i: &Ineq) -> Option<(usize, usize)> {
        let &[(p, c), (q, d)] = i.terms.as_slice() else { return None };
        let both = self.says_yes_or_no(p) && self.says_yes_or_no(q);
        match (c, d) {
            _ if !both || i.k.number() != Some(0) => None,
            (1, -1) => Some((p, q)),
            (-1, 1) => Some((q, p)),
            _ => None,
        }
    }

    /// Whether `f` is what `decided` said: a comparison is true where it
    /// holds, which no listing needs to say.
    pub(super) fn is_decided(&self, f: &Form) -> bool {
        let Form::Any(parts) = f else { return false };
        parts.iter().all(|p| matches!(p, Form::All(_)))
            && f.places().iter().any(|&p| match self.places.get(p) {
                Some(Place { key: Key::Value(Unnamed::At(e)), asks: Asks::Flag, .. }) => {
                    self.decides(*e) && parts.iter().all(|f| f.places().contains(&p))
                }
                _ => false,
            })
    }

    /// A fact about null or a `Bool`, as the program would say it.
    pub(super) fn shown_yes_or_no(&self, i: &Ineq) -> String {
        if let Some((a, b)) = self.follows(i) {
            let one = |p: usize| Ineq { terms: smallvec![(p, -1)], k: Exact::new(-1) };
            let not = Ineq { terms: smallvec![(a, 1)], k: Exact::new(0) };
            return format!("{} or {}", self.shown_yes_or_no(&not), self.shown_yes_or_no(&one(b)));
        }
        let &[(p, c)] = i.terms.as_slice() else { return String::new() };
        let name = self.shown_place(p);
        match (self.places[p].asks, c < 0) {
            (Asks::Null, true) => format!("{name} == null"),
            (Asks::Null, false) => format!("{name} != null"),
            (Asks::Is(t), yes) => format!("{name} is {}{}", if yes { "" } else { "not " }, self.ck.show(t)),
            (_, true) => name,
            (_, false) => format!("not {name}"),
        }
    }
}
