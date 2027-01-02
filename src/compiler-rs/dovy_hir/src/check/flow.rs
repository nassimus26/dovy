// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Facts about numbers along a body (chapter 32.3 to 32.5). Once a body is
//! checked, it is read in the order it runs. A state holds the facts in
//! force: `if`, `match`, loops, `require` and `assert` add to it, an
//! assignment rewrites or drops what names its variable, and branches that
//! meet keep what both prove. Each value that must meet a type's condition
//! is settled on the way (`known.rs`).

pub(crate) mod callers;
mod elements;
pub(super) mod inferred;
mod kinds;
mod parts;
mod ranges;
mod stated;

use stated::Counted;

use std::collections::{BTreeMap, HashMap, HashSet};
// The editor checks on a thread of its own, which takes the facts with it.
use std::sync::Arc as Rc;

use smallvec::{SmallVec, smallvec};

mod measured;

use super::BodyCk;
use super::contract::Pledge;
use super::known::{Ask, Linear, compared, span, span_text};
use super::opaque::{Arg, CALLED, Opaque, is_opaque};
use super::prove::{BY_TYPE, Fact, Facts, Form, Ineq};
use crate::conds::{Cond, MOST, Set, Subject};
use crate::contracts::sums::first_sum;
use crate::contracts::{Asks, Clause, Named};
use crate::facts_report::{self, Held, Listed};
use crate::{
    AdtId, AdtKind, BinOp, Builtin, ExprId, ExprKind, FloatTy, FuncId, FuncKind, IntTy, Lit, LocalId, Logic, PatId,
    PatKind, Stmt, Ty, UnOp,
};

mod near;
mod tested;

/// The candidates a loop keeps at most, the rounds that strike them, and
/// how deep a loop is that still has any (32.4).
const MOST_CANDIDATES: usize = 32;
const MOST_ROUNDS: usize = 4;
const MOST_DEPTH: usize = 3;

/// What a place of the body is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Local(LocalId),
    /// The count of the list a local holds, or the `byteCount` of its
    /// string.
    Count(LocalId),
    /// 1 where what a local holds is null, and 1 where it is `true`, else 0
    /// (`tested.rs`): of a field of it too, in a program with a clause that
    /// asks such a thing.
    Null(LocalId, Vec<usize>),
    Flag(LocalId, Vec<usize>),
    /// The number of the variant of an enum it is, and whether it is of a
    /// type (`kinds.rs`).
    Variant(LocalId, Vec<usize>),
    Is(LocalId, Vec<usize>, Ty),
    /// Whether a member of what a local holds said yes of an argument that
    /// does not change, as `near::Held` writes it: `m.containsKey(k)`.
    Said(LocalId, FuncId, String),
    /// A field of a local, or of a field of it, by the numbers of the
    /// fields; or the count of the list it holds.
    Field(LocalId, Vec<usize>),
    FieldCount(LocalId, Vec<usize>),
    /// The count of an element of the list that a local or a field of it
    /// holds (`elements.rs`).
    Element(LocalId, Vec<usize>, elements::Index),
    /// The rank from below of a float, which follows the place that is its
    /// rank from above: `Local` or `Field`.
    Low(LocalId, Vec<usize>),
    /// The quotient, or the remainder, of a sum by a constant: the sum,
    /// with the stamps its places had.
    Quotient(Linear, Stamps, i64),
    Remainder(Linear, Stamps, i64),
    /// What a variable, or its count, held before a call that was given it
    /// `inout`, or on entry for an `inout` parameter.
    Old(LocalId, bool),
    /// A value written once that is none of these: the end of a `for`, or
    /// what stands at this place of the text.
    Value(Unnamed),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unnamed {
    Start,
    End,
    At(ExprId),
}

/// A place, by its number: the order in which they first appear (32.9, 1).
/// A `let` or a `var` is numbered after its value, where its scope begins.
struct Place {
    key: Key,
    /// What its type says of it.
    by_type: Vec<Rc<Fact>>,
    /// Nothing changes it once it has its value: a lambda keeps its facts.
    fixed: bool,
    /// The type of the float it is a rank of.
    float: Option<FloatTy>,
    /// What it says: a yes or a no is 1 or 0.
    asks: Asks,
    /// The enum it is the number of a variant of.
    variants: Option<AdtId>,
    /// Where a field was first read, as the listing writes it.
    seen: Option<ExprId>,
    /// What the listing calls it, when only a clause names it: a field of
    /// it, or the count of one.
    named: String,
}

impl Key {
    /// The local a place is, or is a part of, and the fields that lead to
    /// it.
    fn path(&self) -> Option<(LocalId, &[usize])> {
        match self {
            Key::Local(l) | Key::Count(l) | Key::Said(l, ..) => Some((*l, &[])),
            Key::Field(l, path)
            | Key::FieldCount(l, path)
            | Key::Low(l, path)
            | Key::Null(l, path)
            | Key::Flag(l, path)
            | Key::Variant(l, path)
            | Key::Is(l, path, _) => Some((*l, path)),
            _ => None,
        }
    }
}

/// The stamps of the places of a sum.
type Stamps = SmallVec<[u32; 2]>;

/// The values of a few expressions, where they are known.
type Values = SmallVec<[Option<Linear>; 3]>;

/// What is known at a point of the body.
#[derive(Clone, Default)]
pub(super) struct State {
    /// The point can be reached.
    pub live: bool,
    /// It can only be reached by a test that never gives this answer:
    /// that was said there, and nothing is said here.
    idle: bool,
    pub facts: Facts,
    /// The facts with an opaque part (`opaque.rs`), and the values that
    /// locals and their fields hold, where one was read.
    pub said: Facts,
    pub values: BTreeMap<(LocalId, Vec<usize>), Arg>,
    /// For each place, a number that is new each time the place changes.
    stamps: Option<Rc<Vec<u32>>>,
    /// The places whose type's facts are recorded.
    known: usize,
}

impl State {
    fn stamp(&self, place: usize) -> u32 {
        self.stamps.as_ref().and_then(|s| s.get(place)).copied().unwrap_or(0)
    }

    /// Whether no place of `f` differs between the two states.
    fn agrees(&self, o: &State, f: &Form) -> bool {
        f.places().into_iter().all(|p| self.stamp(p) == o.stamp(p))
    }

    fn with(mut self, f: &Option<Form>) -> State {
        if let Some(f) = f {
            self.learn(f);
        }
        self
    }
}

/// A condition that was evaluated: the state where it holds and the one
/// where it does not, and what it says itself, where it says something.
struct Test {
    yes: State,
    no: State,
    holds: Option<Form>,
    fails: Option<Form>,
}

/// An open loop: the candidates it keeps so far, and the states at its
/// `break`s and at its `continue`s.
#[derive(Default)]
struct Frame {
    candidates: Vec<Rc<Fact>>,
    breaks: Vec<State>,
    continues: Vec<State>,
}

/// What a reading found of the operations and the tests.
struct Noted {
    proofs: HashMap<ExprId, bool>,
    tests: tested::Found,
    waiting: callers::Waiting,
}

pub(super) struct Flow<'c, 'a> {
    pub ck: &'c mut BodyCk<'a>,
    pub st: State,
    places: Vec<Place>,
    /// Where the place of each local was found last.
    found: Vec<u32>,
    /// The locals that something is said of together, where a loop is read
    /// to try what holds of them.
    groups: Option<near::Near>,
    /// Whether only the groups with something to prove are followed.
    narrow: bool,
    /// Whether the program has a condition on a float: what is known of
    /// floats serves nothing else.
    floats: bool,
    /// Whether a clause of the program asks about a `Bool` or null: what is
    /// known of them then joins what is known of numbers.
    flags: bool,
    /// Whether a type has a condition on its fields.
    by_fields: bool,
    /// The types those clauses test for.
    kinds: Vec<Ty>,
    /// The last stamp given.
    stamp: u32,
    /// The values of the compiler's own temporaries, with the stamps
    /// their places had.
    temps: HashMap<LocalId, (Linear, Stamps)>,
    /// What each value must still meet: `n as Low` given to a parameter
    /// of another type is asked twice.
    asks: HashMap<ExprId, Vec<Ask>>,
    /// The variables a lambda changes, and the compiler's temporaries that
    /// are written more than once, such as the one that says which arm a
    /// `select` took: never a place (32.5).
    shared: Vec<LocalId>,
    /// The first local of the innermost lambda: a variable declared
    /// before it can change while the lambda does not run.
    lambda: u32,
    loops: Vec<Frame>,
    /// What the `ensures` name of `inout` parameters on entry.
    olds: Vec<(Named, Linear)>,
    /// What is known of the fields of values.
    parts: parts::Parts,
    /// What the ends read so far all say of the result, when that is
    /// inferred.
    results: Option<Facts>,
    /// Nothing but operations and tests is settled: a reading leaves what
    /// [`Noted`] holds, and changes nothing else.
    plain: bool,
    /// The value of a `const` is not known, since another build may change
    /// it: the body is read a second time, for the answers of its tests
    /// alone, and nothing is listed.
    any_build: bool,
    /// How many loops are being read for their candidates only, when
    /// nothing is reported or changed.
    pub trying: usize,
    /// An error was found in a value that is known never to meet what it is
    /// for: facts that contradict each other after it may come from it.
    refused: bool,
    pub opaque: Opaque,
    /// The tests of the body are noted, with what is known of them.
    tests: tested::Tests,
    /// The operations that can fail, and whether each is proved not to:
    /// `x += 1` by `x`.
    proofs: HashMap<ExprId, bool>,
    /// The calls of a list's own operations that change a variable whose
    /// type has a condition, each to be proved to keep it.
    /// Whether the count of an element of a list is a place.
    elements: bool,
    turns: HashMap<ExprId, u32>,
    /// Whether the calls of the function may prove its checks, and the
    /// checks that wait for that.
    asks_callers: bool,
    /// The function changes a value where it is: other code that runs
    /// meanwhile may change it too, which only lowering can tell
    /// (`others_change`). What is proved gets its check then, marked as
    /// proved, and `sure` says that the clause just settled was.
    in_place: bool,
    sure: bool,
    /// Whether the calls of such functions are noted.
    reads_calls: bool,
    waiting: callers::Waiting,
    /// Where the last clause stands in the listing.
    listed: Listed,
    /// What is known of each variable and field read, for an editor.
    known: Option<Vec<crate::Known>>,
}

/// Settles every value of the body that must meet a condition.
pub(super) fn settle(ck: &mut BodyCk) {
    ck.unpledged();
    ck.moves.clear();
    super::inside::follow(ck);
    let turns = changes_in_place(ck);
    let contracts = !ck.pledges.is_empty() || !ck.ends.is_empty() || !ck.tries.is_empty() || !ck.gives.is_empty();
    let mut tests = tested::Tests::of(ck);
    let only_operations = ck.asks.is_empty() && !contracts && turns.is_empty();
    let asked = !ck.asks.is_empty()
        || contracts
        || ck.reports()
        || !turns.is_empty()
        || (facts_report::of_checks() && can_fail(ck));
    let clauses = ck.has_clause(ck.func, false) || ck.has_clause(ck.func, true);
    // What a function says of its result is made of the facts of 32.4 alone:
    // its tests are read once more, with all that settles one.
    let again = tests.wanted
        && !ck.gives.is_empty()
        && ck.asks.is_empty()
        && ck.pledges.is_empty()
        && ck.ends.is_empty()
        && ck.tries.is_empty()
        && turns.is_empty()
        && !ck.reports()
        && !facts_report::of_checks()
        && !clauses
        && near::asks_more(ck);
    if !asked && !clauses {
        tests.alone(ck);
    }
    let quiet = !ck.reports() && !facts_report::keeps_known();
    // The groups also tell what a loop that is tried has to read. Every
    // value to hold to a condition says something of what it names, and
    // they say nothing of what is kept of a `Bool` or of null.
    let grouped =
        tests.near.is_none() && only_operations && !tests.parts && !keeps_flags(&ck.cx.hir) && (quiet || has_loop(ck));
    let near = if grouped && !near::steps_by_branches(ck) { near::Near::of(ck) } else { None };
    let plain = quiet && only_operations && !ck.has_clause(ck.func, false) && !ck.has_clause(ck.func, true);
    // A loop finds the bounds of its variables itself: all of it is read.
    let narrow = plain && near.is_some() && !has_loop(ck);
    let groups = near.map(|mut n| {
        if narrow {
            if !tests.wanted {
                n.leave_tests();
            }
            n.ask_operations(ck);
        }
        n
    });
    if narrow {
        callers::leave_calls(ck);
        if !groups.as_ref().is_some_and(near::Near::has_work) {
            return;
        }
    }
    let needed = asked || tests.wanted;
    let Some(root) = ck.body.root.filter(|_| needed) else { return };
    let mut order = Vec::new();
    let mut flow = begin(ck, root, tests, groups, narrow, turns);
    flow.plain = plain;
    // What each of them reads was looked at first.
    for a in std::mem::take(&mut flow.ck.asks) {
        flow.asks.entry(a.value).or_default().push(a);
        order.push(a.value);
    }
    flow.whole(root);
    flow.keep_word();
    let mut tested = flow.tests.tested();
    flow.ask_callers();
    let mut proofs = std::mem::take(&mut flow.proofs);
    let known = flow.known.take().unwrap_or_default();
    let mut unread: Vec<(ExprId, u32)> = flow.turns.into_iter().collect();
    unread.sort_unstable_by_key(|t| t.0.0);
    let mut left = flow.asks;
    if again {
        tested.join(read_tests(ck, root, true, false));
    }
    if tested.any() && inferred::reads_const(ck.cx) {
        let alone = again || !asked && !clauses;
        tested.keep(&read_tests(ck, root, alone, true));
    }
    // Code kept beside the body, which was not read, is checked as it runs.
    for value in order {
        for a in left.remove(&value).unwrap_or_default() {
            if ck.reports() {
                let cond = &ck.cx.hir.conds[a.cond as usize];
                ck.tell(ck.entry("type", ck.range(a.value), &cond.name, cond.text.clone(), false, Vec::new()));
            }
            if !a.written && !ck.cx.hir.conds[a.cond as usize].opaque.is_empty() {
                ck.not_met(a.value, a.cond);
            } else {
                ck.check_here(a);
            }
        }
    }
    // So is a change in place, which cannot be checked once it is made.
    for (e, c) in unread {
        if let Some((r, func)) = receiver_of(ck, e) {
            ck.may_break(e, func, r, c, true);
        }
    }
    ck.check_the_rest();
    // A value that is checked was given another number, in this order.
    for (from, to) in std::mem::take(&mut ck.moves) {
        // So is one that only waits for the calls of the function.
        if let Some(left) = ck.cx.callers.get_mut(&ck.func) {
            left.moved(from, to, proofs.get(&to) == Some(&false));
        }
        if let Some(proved) = proofs.remove(&from) {
            *proofs.entry(to).or_insert(true) &= proved;
        }
    }
    let mut proved: Vec<ExprId> = proofs.into_iter().filter(|i| i.1).map(|i| i.0).collect();
    proved.sort_unstable_by_key(|e| e.0);
    ck.body.proved = proved;
    ck.body.tested = tested.found;
    ck.body.settled = tested.settled;
    ck.body.never_taken = tested.never_taken;
    ck.body.known = known;
}

/// Reads the body `root`, which has nothing left to prove, for its tests
/// alone: nothing else is kept of this reading. With `alone`, all that
/// settles one is followed, and with `any_build`, no value of a `const`.
fn read_tests(ck: &mut BodyCk, root: ExprId, alone: bool, any_build: bool) -> tested::Answers {
    let gives = std::mem::take(&mut ck.gives);
    let (pledges, ends) = (std::mem::take(&mut ck.pledges), std::mem::take(&mut ck.ends));
    let tries = std::mem::take(&mut ck.tries);
    let mut tests = tested::Tests::of(ck);
    if alone {
        tests.alone(ck);
    }
    let mut found = tested::Answers::default();
    if tests.wanted {
        let mut flow = begin(ck, root, tests, None, false, HashMap::new());
        flow.plain = !facts_report::keeps_known();
        flow.reads_calls = false;
        flow.known = None;
        flow.any_build = any_build;
        flow.whole(root);
        found = flow.tests.tested();
    }
    (ck.gives, ck.pledges, ck.ends, ck.tries) = (gives, pledges, ends, tries);
    found
}

/// Reads what is known at the calls of the functions `asking`, and nothing
/// else.
fn read_calls(ck: &mut BodyCk, asking: &HashSet<FuncId>) {
    let Some(root) = ck.body.root else { return };
    let mut groups = if keeps_flags(&ck.cx.hir) { None } else { near::Near::of(ck) };
    if let Some(groups) = &mut groups {
        groups.leave_tests();
        groups.ask_calls(ck, asking);
    }
    let narrow = groups.is_some();
    let mut flow = begin(ck, root, tested::Tests::default(), groups, narrow, HashMap::new());
    flow.reads_calls = true;
    flow.whole(root);
}

/// What the reading of the body `root` starts with.
fn begin<'c, 'a>(
    ck: &'c mut BodyCk<'a>,
    root: ExprId,
    mut tests: tested::Tests,
    groups: Option<near::Near>,
    narrow: bool,
    turns: HashMap<ExprId, u32>,
) -> Flow<'c, 'a> {
    let mut shared = Vec::new();
    if ck.body.exprs.iter().any(|e| matches!(e.kind, ExprKind::Lambda { .. })) {
        changed_by_lambdas(ck, root, &mut shared);
    }
    // Few bodies change one, and to look at every expression is fast.
    let mut temps = Vec::new();
    (0..ck.body.exprs.len()).for_each(|e| changed_here(ck, ExprId(e as u32), &mut temps));
    if temps.iter().any(|&(l, _)| is_temp(ck, l)) {
        temps.clear();
        changed_by(ck, root, &[], &mut temps);
        shared.extend(temps.iter().map(|t| t.0).filter(|&l| is_temp(ck, l)));
    }
    let same = match tests.near.as_ref().or(groups.as_ref()) {
        Some(near) => near.has_same(),
        None => near::asks_same(ck),
    };
    let opaque = Opaque { on: !ck.cx.hir.predicates.is_empty() || tests.wanted && same, ..Opaque::default() };
    if let Some(near) = &tests.near {
        tests.matters = near.matters(ck, root);
    }
    if let Some(groups) = groups.as_ref().filter(|_| narrow) {
        tests.matters = groups.matters(ck, root);
    }
    let floats = keeps_floats(&ck.cx.hir);
    let flags = tests.near.is_none() && (tests.parts || keeps_flags(&ck.cx.hir));
    let in_place = callers::changes_in_place(&ck.cx.hir, ck.func);
    let asks_callers = !in_place && callers::asks_callers(ck.cx, ck.func);
    let kinds = if flags { kinds::tested_for(&ck.cx.hir) } else { Vec::new() };
    let parts = parts::Parts::of(ck, flags);
    let known = (facts_report::keeps_known() && !ck.cx.hir.std_files.contains(&ck.file)).then(Vec::new);
    let by_fields = ck.cx.hir.conds.iter().any(|c| c.subject == Subject::Fields);
    Flow {
        ck,
        floats,
        flags,
        by_fields,
        kinds,
        st: State { live: true, ..State::default() },
        places: Vec::new(),
        found: Vec::new(),
        groups,
        narrow,
        stamp: 0,
        temps: HashMap::new(),
        asks: HashMap::new(),
        shared,
        lambda: 0,
        loops: Vec::new(),
        olds: Vec::new(),
        parts,
        results: None,
        plain: false,
        any_build: false,
        trying: 0,
        refused: false,
        opaque,
        tests,
        proofs: HashMap::new(),
        elements: false,
        turns,
        asks_callers,
        in_place,
        sure: false,
        reads_calls: !narrow,
        waiting: callers::Waiting::new(),
        listed: Listed::default(),
        known,
    }
}

/// Whether `b` is `a` the other way round: together they say `==`.
fn opposite(a: &Ineq, b: &Ineq) -> bool {
    a.terms.len() == b.terms.len()
        && a.terms.iter().zip(&b.terms).all(|(x, y)| x.0 == y.0 && x.1 == -y.1)
        && a.k.number().zip(b.k.number()).is_some_and(|(x, y)| x == -y)
}

/// What a call is made on, and the function called.
fn receiver_of(ck: &BodyCk, e: ExprId) -> Option<(ExprId, FuncId)> {
    match *ck.kind(e) {
        ExprKind::Call { func, receiver: Some(r), .. } => Some((r, func)),
        _ => None,
    }
}

/// The changes in place of the variables and fields whose types have a condition
/// (32.2). An `inout` parameter of the same type checks each write itself.
/// An operation that says what the count is after it is to be proved, and is
/// given back. Every other one is an error.
fn changes_in_place(ck: &mut BodyCk) -> HashMap<ExprId, u32> {
    let mut turns = HashMap::new();
    let none = ck.cx.hir.param_conds.is_empty() && !ck.cx.hir.field_conds && ck.known_of.is_empty();
    if none && !ck.met.iter().any(|m| ck.body.locals[m.0.0 as usize].mutable) {
        return turns;
    }
    let (mut broken, mut unasked) = (Vec::new(), Vec::new());
    for at in 0..ck.body.exprs.len() {
        let e = ExprId(at as u32);
        match ck.kind(e) {
            ExprKind::Call { func, receiver, args, .. } => {
                let func = *func;
                for &(i, a) in args {
                    if !ck.cx.hir.funcs[func.0 as usize].params.get(i).is_some_and(|p| p.inout) {
                        continue;
                    }
                    let asked = ck.cx.hir.param_conds.get(&(func, i)).copied();
                    // `b.v` of a `Box<Port>` has the condition by its type.
                    let held = ck.assigned_cond(a).or_else(|| ck.known_of.get(&a).copied());
                    if asked != held {
                        broken.push((e, func, a, held, asked));
                    } else if let Some((_, c)) = ck.whole_held(a) {
                        broken.push((e, func, a, Some(c), None));
                    }
                }
                if let &Some(r) = receiver
                    && let Some((_, c)) = ck.whole_held(r)
                    && changes_receiver(ck, func)
                {
                    broken.push((e, func, r, Some(c), None));
                } else if let &Some(r) = receiver
                    && changes_receiver(ck, func)
                    // So does an element of a `List<Few>`.
                    && let Some(c) = ck.held_cond(r)
                {
                    if ck.cx.hir.conds[c as usize].opaque.is_empty() && stated::counted_after(ck, func).is_some() {
                        turns.insert(e, c);
                    } else {
                        broken.push((e, func, r, Some(c), None));
                    }
                }
            }
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    let (target, value) = match s {
                        Stmt::Assign { target, value } => (*target, Some(*value)),
                        Stmt::CompoundAssign { target, .. } => (*target, None),
                        _ => continue,
                    };
                    // What a constraint of the field gives back is its
                    // argument (24.1).
                    let value = value.map(|v| ck.constrained(v).unwrap_or(v));
                    // A change of a part is one of the whole (`assign_held`).
                    if let Some((_, c)) = ck.whole_held(target) {
                        unasked.push((target, c));
                    }
                    if let Some(c) = ck.assigned_cond(target) {
                        let held = |a: &super::known::Ask| Some(a.value) == value && a.cond == c;
                        let never = value.is_some_and(|v| matches!(ck.ty(v), Ty::Error | Ty::Never));
                        let never = never || value.is_some_and(|v| ck.meets_already(v, c));
                        if !never && !ck.asks.iter().any(held) {
                            unasked.push((target, c));
                        }
                    }
                }
            }
            _ => {}
        }
        for (part, c) in ck.asked_parts(ck.kind(e)) {
            let never = matches!(ck.ty(part), Ty::Error | Ty::Never);
            if !never && !ck.asks.iter().any(|a| a.value == part && a.cond == c) {
                unasked.push((part, c));
            }
        }
    }
    for (target, c) in unasked {
        ck.not_checked(target, c);
    }
    for (e, func, a, held, asked) in broken {
        match (held, asked) {
            (Some(c), _) => ck.may_break(e, func, a, c, false),
            (_, Some(c)) => ck.not_declared(a, c),
            _ => {}
        }
    }
    turns
}

/// The variable a place expression is part of, and whether only as an
/// element of a list, or a part of one, whose count stays as it is.
fn root_of(ck: &BodyCk, e: ExprId) -> Option<(LocalId, bool)> {
    match elements::list_around(ck, e) {
        Some(list) => root_with_no_element(ck, list).map(|l| (l, true)),
        None => root_with_no_element(ck, e).map(|l| (l, false)),
    }
}

fn root_with_no_element(ck: &BodyCk, e: ExprId) -> Option<LocalId> {
    match *ck.kind(e) {
        ExprKind::Local(l) => Some(l),
        ExprKind::Field { base: x, .. } | ExprKind::NonNull(x) | ExprKind::Downcast(x) | ExprKind::Upcast(x) => {
            root_with_no_element(ck, x)
        }
        _ => None,
    }
}

/// The variable a place expression is part of, and the fields that lead to
/// it: as far as they are known, where a value may be null or of another
/// type on the way.
fn part_of(ck: &BodyCk, e: ExprId) -> Option<(LocalId, Vec<usize>)> {
    fn walk(ck: &BodyCk, e: ExprId, path: &mut Vec<usize>) -> Option<(LocalId, bool)> {
        match *ck.kind(e) {
            ExprKind::Local(l) => Some((l, true)),
            ExprKind::Field { base, index } => {
                let (l, exact) = walk(ck, base, path)?;
                if exact {
                    path.push(index);
                }
                Some((l, exact))
            }
            ExprKind::NonNull(x) | ExprKind::Downcast(x) | ExprKind::Upcast(x) => {
                walk(ck, x, path).map(|(l, _)| (l, false))
            }
            _ => None,
        }
    }
    let mut path = Vec::new();
    let (l, _) = walk(ck, e, &mut path)?;
    Some((l, path))
}

/// The variable that the field `e` is a part of, and the fields that lead
/// to it, when it can be a place: a field of a value, a `let` field of a
/// class.
fn field_of(ck: &BodyCk, e: ExprId) -> Option<(LocalId, Vec<usize>)> {
    let mut path = Vec::new();
    let mut at = e;
    loop {
        match *ck.kind(at) {
            ExprKind::Local(l) if !is_temp(ck, l) => {
                path.reverse();
                return Some((l, path));
            }
            _ => {
                let (base, index) = ck.field_read(at)?;
                path.push(index);
                at = base;
            }
        }
    }
}

/// Whether a call of `func` changes its receiver in place.
fn changes_receiver(ck: &BodyCk, func: FuncId) -> bool {
    matches!(ck.cx.hir.funcs[func.0 as usize].kind, FuncKind::Method { mutates: true, .. })
        || ck.trait_member_mutates(func)
}

/// The variables `e` itself changes, those of its parts left aside.
fn changed_here(ck: &BodyCk, e: ExprId, out: &mut Vec<(LocalId, bool)>) {
    out.extend(changed_places(ck, e).into_iter().filter_map(|x| root_of(ck, x)));
}

/// The places `e` itself changes, as they are written.
fn changed_places(ck: &BodyCk, e: ExprId) -> Vec<ExprId> {
    match ck.kind(e) {
        ExprKind::Call { func, receiver, args, .. } => {
            let params = &ck.cx.hir.funcs[func.0 as usize].params;
            let passed = args.iter().filter(|(i, _)| params.get(*i).is_some_and(|p| p.inout)).map(|(_, a)| *a);
            let receiver = receiver.filter(|_| changes_receiver(ck, *func));
            passed.chain(receiver).collect()
        }
        ExprKind::Block { stmts, .. } => {
            let target = |s: &Stmt| match s {
                Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } => Some(*target),
                _ => None,
            };
            stmts.iter().filter_map(target).collect()
        }
        _ => Vec::new(),
    }
}

/// The variables `e` changes, each once, or once more where one of its
/// elements is changed.
/// With `matters`, only the expressions it holds are looked into.
fn changed_by(ck: &BodyCk, e: ExprId, matters: &[bool], out: &mut Vec<(LocalId, bool)>) {
    let mut todo = vec![e];
    while let Some(e) = todo.pop() {
        if matters.get(e.0 as usize) == Some(&false) {
            continue;
        }
        changed_here(ck, e, out);
        todo.extend(crate::effects::children(&ck.body, e));
    }
    out.sort_by_key(|l| (l.0.0, l.1));
    out.dedup();
}

fn is_list(ck: &BodyCk, ty: Ty) -> bool {
    ck.cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == ck.cx.hir.list)
}

/// How many elements an `Array<T, N>` has, where that is a number.
fn array_len(ck: &BodyCk, ty: Ty) -> Option<u32> {
    match ck.cx.hir.adt_of(ty)? {
        (a, &[_, Ty::Size(n)]) if Some(a) == ck.cx.hir.array => Some(n),
        _ => None,
    }
}

/// Whether `func` reads or writes one element: `xs[i]`.
fn is_indexed(ck: &BodyCk, func: FuncId) -> bool {
    matches!(ck.cx.hir.funcs[func.0 as usize].name.as_str(), "List.get" | "List.set" | "Array.get" | "Array.set")
}

/// Whether the body has an operation that a proof can keep from being
/// checked: an element of a list, arithmetic, a conversion. So can what is
/// known at the call of a private function.
fn can_fail(ck: &BodyCk) -> bool {
    ck.body.exprs.iter().any(|e| match e.kind {
        ExprKind::Call { func, receiver, .. } => {
            receiver.is_some_and(|r| is_list(ck, ck.ty(r)) || array_len(ck, ck.ty(r)).is_some()) && is_indexed(ck, func)
                || is_vector(ck, func)
                || callers::asks_callers(ck.cx, func)
        }
        ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem, ..)
        | ExprKind::Unary(UnOp::Neg, _)
        | ExprKind::Builtin(Builtin::Convert, _) => matches!(e.ty, Ty::Int(_)),
        ExprKind::Block { ref stmts, .. } => stmts.iter().any(|s| matches!(s, Stmt::CompoundAssign { .. })),
        _ => false,
    })
}

/// Whether `func` reads or writes a whole vector of a list's elements:
/// `Simd.load(xs, i)`, `xs.store(i, v)`.
fn is_vector(ck: &BodyCk, func: FuncId) -> bool {
    let f = &ck.cx.hir.funcs[func.0 as usize];
    f.name == "List.store" || f.name == "Simd.load"
}

fn has_loop(ck: &BodyCk) -> bool {
    let is = |e: &ExprKind| matches!(e, ExprKind::While { .. } | ExprKind::ForEach { .. } | ExprKind::ForRange { .. });
    ck.body.exprs.iter().any(|e| is(&e.kind))
}

/// Whether facts are kept of floats: without a condition on one, what is
/// known of floats serves nothing else.
fn keeps_floats(hir: &crate::Hir) -> bool {
    let of_types = hir.conds.iter().flat_map(|c| &c.sums);
    hir.conds.iter().any(|c| c.subject == Subject::Float)
        || hir.contracts.values().flatten().chain(of_types).any(|c| c.named.iter().any(|n| n.float().is_some()))
}

/// Whether a clause of the program asks whether a `Bool` is true, or a name
/// null, or of what kind a value is.
fn keeps_flags(hir: &crate::Hir) -> bool {
    let of_types = hir.conds.iter().flat_map(|c| &c.sums);
    hir.contracts.values().flatten().chain(of_types).any(|c| c.named.iter().any(|n| n.asks.of_kind()))
}

/// What the clauses and the conditions of a program make the reading of
/// every body follow, those that name none of them too: a body kept from a
/// check where this was the same was read as it would be now.
pub(crate) fn follows(hir: &crate::Hir) -> Vec<String> {
    // They are read by number. What one says can change with its text the
    // same: a field it names may be gone.
    let of = |c: &Cond| format!("{} {} {:?} {} {}", c.name, c.text, c.subject, c.sums.len(), c.opaque.len());
    let mut out: Vec<String> = hir.conds.iter().map(of).collect();
    let mut predicates: Vec<&str> = hir.predicates.iter().map(|f| hir.func(*f).name.as_str()).collect();
    predicates.sort_unstable();
    out.extend(predicates.into_iter().map(str::to_string));
    let kinds = kinds::tested_for(hir);
    out.push(format!("{} {} {} {kinds:?}", keeps_floats(hir), keeps_flags(hir), hir.param_conds.is_empty()));
    out
}

/// Whether `l` is a temporary of the compiler.
fn is_temp(ck: &BodyCk, l: LocalId) -> bool {
    let local = &ck.body.locals[l.0 as usize];
    !local.mutable && local.name == "<temp>"
}

/// The variables that a lambda inside `e` changes and does not declare.
fn changed_by_lambdas(ck: &BodyCk, e: ExprId, out: &mut Vec<LocalId>) {
    let mut todo = vec![e];
    while let Some(e) = todo.pop() {
        if let ExprKind::Lambda { body, locals, .. } = *ck.kind(e) {
            let mut inside = Vec::new();
            changed_by(ck, body, &[], &mut inside);
            out.extend(inside.into_iter().map(|l| l.0).filter(|l| l.0 < locals.0 || l.0 >= locals.1));
        }
        todo.extend(crate::effects::children(&ck.body, e));
    }
}

impl Flow<'_, '_> {
    /// Whether what is proved is listed, and what is not.
    fn reports(&self) -> bool {
        !self.any_build && self.ck.reports()
    }

    /// Reads the whole body `root`.
    fn whole(&mut self, root: ExprId) {
        // What the parameters' types say is said at the signature.
        self.here(self.ck.cx.hir.funcs[self.ck.func.0 as usize].span);
        for p in self.ck.body.params.clone() {
            self.declare(p, None);
            self.begun(p);
        }
        self.required();
        self.on_entry();
        self.value(root);
    }

    /// Starts a reading that may be taken back.
    fn set_aside(&mut self) -> Noted {
        Noted {
            proofs: std::mem::take(&mut self.proofs),
            tests: self.tests.set_aside(),
            waiting: std::mem::take(&mut self.waiting),
        }
    }

    /// Forgets what was noted since `before` was set aside.
    fn take_back(&mut self, before: Noted) {
        self.proofs = before.proofs;
        self.tests.take_back(before.tests);
        self.waiting = before.waiting;
    }

    /// Adds what was noted since `before` was set aside to it.
    fn join_with(&mut self, before: Noted) {
        let since = self.set_aside();
        self.take_back(before);
        for (e, proved) in since.proofs {
            *self.proofs.entry(e).or_insert(true) &= proved;
        }
        self.tests.add(since.tests);
        for (e, (left, listed)) in since.waiting {
            self.wait(ExprId(e), left, listed);
        }
    }

    // ------------------------------------------------------------ places

    /// The number of the place `key`, a new one with what its type says
    /// when it was not seen before.
    fn place(&mut self, key: Key, least: i128, most: i128) -> usize {
        self.place_with(key, least, most, None)
    }

    /// The place `key`; `cond` is the condition of the type of a field.
    fn place_with(&mut self, key: Key, least: i128, most: i128, cond: Option<u32>) -> usize {
        if !matches!(key, Key::Value(_) | Key::Old(..))
            && let Some(at) = self.place_of(&key)
        {
            return at;
        }
        // For the tests alone, the ends of a whole `Int` settle nothing.
        let settles = self.tests.near.is_none() || least != i128::from(i64::MIN);
        self.add_place(key, None, cond, |at| {
            if !settles {
                return Vec::new();
            }
            [Linear::constant(least).at_most(at, 0), at.at_most(&Linear::constant(most), 0)]
                .into_iter()
                .flatten()
                .collect()
        })
    }

    /// The place `key`, when it was seen before. Where each local was found
    /// last is tried first.
    fn place_of(&mut self, key: &Key) -> Option<usize> {
        let (Key::Local(l) | Key::Count(l)) = key else {
            return self.places.iter().position(|p| p.key == *key);
        };
        let l = l.0 as usize;
        if self.found.len() <= l {
            self.found.resize(self.ck.body.locals.len().max(l + 1), 0);
        }
        let last = self.found[l] as usize;
        if self.places.get(last).is_some_and(|p| p.key == *key) {
            return Some(last);
        }
        let at = self.places.iter().position(|p| p.key == *key);
        // A new one is the next.
        self.found[l] = at.unwrap_or(self.places.len()) as u32;
        at
    }

    /// A new place, with what its type says of it.
    fn add_place(
        &mut self,
        key: Key,
        float: Option<FloatTy>,
        cond: Option<u32>,
        by_type: impl Fn(&Linear) -> Vec<Form>,
    ) -> usize {
        let mutable = |l: &LocalId| self.ck.body.locals[l.0 as usize].mutable;
        let fixed = match &key {
            Key::Null(l, _) | Key::Flag(l, _) | Key::Variant(l, _) | Key::Is(l, ..) => !mutable(l),
            Key::Local(l) | Key::Count(l) | Key::Field(l, _) | Key::FieldCount(l, _) | Key::Low(l, _) => !mutable(l),
            Key::Element(l, ..) | Key::Said(l, ..) => !mutable(l),
            Key::Quotient(a, ..) | Key::Remainder(a, ..) => a.terms.iter().all(|t| self.places[t.0].fixed),
            Key::Value(_) | Key::Old(..) => true,
        };
        self.catch_up();
        let at = Linear::place(self.places.len());
        let mut by_type: Vec<_> =
            by_type(&at).iter().map(|f| Rc::new(Fact { form: f.normal(true), at: BY_TYPE })).collect();
        // A variable that can change meets its type's condition throughout.
        // Of a float, that is said once both of its places are there.
        let held = match &key {
            Key::Local(l) => self.ck.kept_cond(*l).map(|c| (c, [Subject::It; 2], at.clone())),
            Key::Count(l) => self.ck.kept_cond(*l).map(|c| (c, [Subject::Count, Subject::Bytes], at.clone())),
            Key::Field(..) => cond.map(|c| (c, [Subject::It; 2], at.clone())),
            Key::FieldCount(..) | Key::Element(..) => cond.map(|c| (c, [Subject::Count, Subject::Bytes], at.clone())),
            Key::Low(l, path) => {
                let c = if path.is_empty() { self.ck.kept_cond(*l) } else { cond };
                c.map(|c| (c, [Subject::Float; 2], Linear::place(self.places.len() - 1)))
            }
            _ => None,
        };
        if let Some((c, subjects, at)) = held
            && subjects.contains(&self.ck.cx.hir.conds[c as usize].subject)
            && let Some(f) = self.asked_set(c, &at)
        {
            let parts = match f.normal(true) {
                Form::All(parts) => parts,
                one => vec![one],
            };
            by_type.extend(parts.into_iter().map(|form| Rc::new(Fact { form, at: BY_TYPE })));
        }
        let asks = match key {
            Key::Null(..) => Asks::Null,
            Key::Flag(..) | Key::Said(..) => Asks::Flag,
            Key::Variant(..) => Asks::Variant,
            Key::Is(_, _, t) => Asks::Is(t),
            _ => Asks::Itself,
        };
        self.places.push(Place { key, by_type, fixed, float, asks, variants: None, seen: None, named: String::new() });
        self.catch_up();
        self.places.len() - 1
    }

    fn place_typed(&mut self, key: Key, ty: Ty) -> usize {
        self.place_held(key, ty, None)
    }

    /// The same of a field whose type has the condition `cond`, if it has
    /// one.
    fn place_held(&mut self, key: Key, ty: Ty, cond: Option<u32>) -> usize {
        if let Some(t) = self.float(ty) {
            return self.float_place(key, t, cond).terms[0].0;
        }
        match ty {
            Ty::Int(t) => self.place_with(key, t.min(), t.max(), cond),
            Ty::Bool => self.place_with(key, 0, 1, None),
            _ if let Some((adt, count)) = self.variants(ty) => {
                let p = self.place_with(key, 0, count.max(1) as i128 - 1, None);
                self.places[p].variants = Some(adt);
                p
            }
            // A count is an `Int`.
            _ => self.place_with(key, 0, i64::MAX.into(), cond),
        }
    }

    /// Records what the type of `place` says of it.
    fn say_type(&mut self, place: usize) {
        for f in &self.places[place].by_type {
            self.st.facts.add_one(f.clone());
        }
    }

    /// The places numbered in another branch are places here too.
    fn catch_up(&mut self) {
        for p in self.st.known..self.places.len() {
            self.say_type(p);
        }
        self.st.known = self.places.len();
    }

    /// What is learned from here on is learned at `span`.
    fn here(&mut self, span: crate::Span) {
        self.st.facts.now = span.range.start().into();
    }

    fn go_to(&mut self, st: State) {
        self.st = st;
        self.catch_up();
    }

    /// The local `l`, read as a `ty`, when it is a place here.
    pub(super) fn read(&mut self, l: LocalId, ty: Ty) -> Option<Linear> {
        if let Some((v, stamps)) = self.temps.get(&l) {
            return self.still(v, stamps).then(|| v.clone());
        }
        if !self.is_followed(l) || !self.is_place(l) {
            return None;
        }
        match ty {
            _ if matches!(ty, Ty::Int(_)) || self.float(ty).is_some() => {
                Some(Linear::place(self.place_typed(Key::Local(l), ty)))
            }
            _ if self.has_count(ty) => Some(Linear::place(self.place(Key::Count(l), 0, i64::MAX.into()))),
            _ => None,
        }
    }

    /// Whether what `l` holds is of use here.
    pub(super) fn is_followed(&self, l: LocalId) -> bool {
        self.tests.follows(l) && (!self.narrow || self.groups.as_ref().is_none_or(|n| n.has(l)))
    }

    /// Whether only the code in sight changes `l` (32.1).
    pub(super) fn is_place(&self, l: LocalId) -> bool {
        let mutable = self.ck.body.locals[l.0 as usize].mutable;
        !(self.ck.lazy_locals.contains(&l) || self.shared.contains(&l) || (mutable && l.0 < self.lambda))
    }

    /// The field `e`, when it is a place here: any field of a value, a
    /// `let` field of a class.
    fn read_field(&mut self, e: ExprId, ty: Ty) -> Option<Linear> {
        let count = self.has_count(ty);
        if !self.measured(ty) {
            return None;
        }
        let (l, path) = field_of(self.ck, e)?;
        if !self.is_followed(l) || !self.is_place(l) {
            return None;
        }
        let cond = match self.ck.kind(e) {
            ExprKind::Call { func, .. } => self.ck.cx.hir.ret_conds.get(func).copied(),
            // `b.v` of a `Box<Few>` has the condition by its type.
            _ => self.ck.assigned_cond(e).or_else(|| self.ck.known_of.get(&e).copied()),
        };
        let key = if count { Key::FieldCount(l, path) } else { Key::Field(l, path) };
        let p = self.place_held(key, ty, cond);
        // What the compiler reads again is written nowhere.
        if !self.ck.range(e).is_empty() {
            self.places[p].seen.get_or_insert(e);
        } else if self.places[p].seen.is_none() && self.places[p].named.is_empty() {
            let (l, path) = field_of(self.ck, e)?;
            let local = &self.ck.body.locals[l.0 as usize];
            let asks = if count { Asks::Count } else { Asks::Itself };
            self.places[p].named = self.part_text(local.name.to_string(), local.ty, &path, asks);
        }
        Some(Linear::place(p))
    }

    /// The local and the fields `e` reads, when it is a place here.
    pub(super) fn field_path(&self, e: ExprId) -> Option<(LocalId, Vec<usize>)> {
        field_of(self.ck, e).filter(|(l, _)| self.is_place(*l))
    }

    fn is_list(&self, ty: Ty) -> bool {
        is_list(self.ck, ty)
    }

    fn stamps_of(&self, v: &Linear) -> Stamps {
        v.terms.iter().map(|t| self.st.stamp(t.0)).collect()
    }

    /// Whether the places of `v` still hold what they did.
    fn still(&self, v: &Linear, stamps: &[u32]) -> bool {
        v.terms.iter().zip(stamps).all(|(t, s)| self.st.stamp(t.0) == *s)
    }

    /// The values of `parts`, computed in this order. One whose places a
    /// later part changes is known no more.
    fn values(&mut self, parts: &[ExprId]) -> Values {
        if let [e] = parts {
            return smallvec![self.value(*e)];
        }
        let mut out: SmallVec<[Option<(Linear, Stamps)>; 3]> = SmallVec::new();
        for &e in parts {
            let v = self.value(e).map(|v| {
                let stamps = self.stamps_of(&v);
                (v, stamps)
            });
            out.push(v);
        }
        out.into_iter().map(|v| v.filter(|(v, s)| self.still(v, s)).map(|(v, _)| v)).collect()
    }

    /// `l` begins, holding `v` where that is known.
    fn declare(&mut self, l: LocalId, v: Option<Linear>) {
        self.forget_values(l, &[]);
        self.forget(l);
        let ty = self.ck.body.locals[l.0 as usize].ty;
        if is_temp(self.ck, l) {
            if let Some(v) = v.filter(|_| !self.shared.contains(&l)) {
                let stamps = self.stamps_of(&v);
                self.temps.insert(l, (v, stamps));
            }
            return;
        }
        if matches!(ty, Ty::Int(_)) || v.is_some() {
            self.assign(l, v);
        }
        self.of_its_type(l);
    }

    /// `l` meets the condition of its type.
    fn of_its_type(&mut self, l: LocalId) {
        let ty = self.ck.body.locals[l.0 as usize].ty;
        for (_, c) in self.ck.met.clone().into_iter().filter(|m| m.0 == l) {
            if self.ck.cx.hir.conds[c as usize].subject == Subject::Fields {
                let said = self.fields_asked(c, |f, n| f.part(l, &[], n));
                said.iter().for_each(|f| self.st.facts.add(f));
            } else if let Some(at) = self.read(l, ty)
                && let Some(f) = self.asked(c, &at)
            {
                self.st.facts.add(&f);
            }
        }
    }

    /// `l` now holds `v`, where that is known (32.5).
    fn assign(&mut self, l: LocalId, v: Option<Linear>) {
        self.forget_values(l, &[]);
        let ty = self.ck.body.locals[l.0 as usize].ty;
        match self.read(l, ty) {
            Some(at) => self.assign_place(at, v),
            // Another value, with other fields.
            None => self.changed((l, &[]), None),
        }
    }

    /// The place `at` now holds `v`.
    fn assign_place(&mut self, at: Linear, v: Option<Linear>) {
        let place = at.terms[0].0;
        if self.places[place].float.is_some() {
            return self.assign_float(place, v);
        }
        // `i += 1` keeps `i < n`, as `i <= n`.
        let by = v.as_ref().and_then(|v| v.minus(&at)).filter(|d| d.terms.is_empty()).map(|d| d.k);
        let kept = match (&v, by) {
            (Some(v), None) => self.kept(place, v),
            _ => Vec::new(),
        };
        self.change(place, by);
        for f in kept {
            self.st.facts.add_one(f);
        }
        if let Some(v) = v.filter(|v| v.terms.iter().all(|t| t.0 != place))
            && let Some(f) = at.equals(&v)
        {
            self.st.facts.add(&f);
        }
    }

    /// The candidates of the open loops that still hold once `place` holds
    /// `v`: each is proved of the new value, before the old one is lost.
    fn kept(&self, place: usize, v: &Linear) -> Vec<Rc<Fact>> {
        let after = |f: &Form| {
            let Form::One(i) = f else { return None };
            let mut sum = Linear::default();
            for &(p, c) in &i.terms {
                let part = if p == place { v.clone() } else { Linear::place(p) };
                sum = sum.plus(&part.times(c.into())?)?;
            }
            sum.at_most(&Linear::constant(i.k.number()?), 0)
        };
        let named = self.loops.iter().flat_map(|l| &l.candidates).filter(|f| f.names(place));
        let mut out: Vec<Rc<Fact>> =
            named.filter(|f| after(f).is_some_and(|g| self.st.facts.prove(&g).proved)).cloned().collect();
        // A new value made of the old one, as `i = 2 * i + 1` and
        // `i = (i - 1) / 2`: what was known of the old one and holds of the
        // new one too is kept in the same way, in a loop or not.
        let of_old = |p: usize| match &self.places[p].key {
            Key::Quotient(sum, ..) | Key::Remainder(sum, ..) => sum.terms.iter().any(|t| t.0 == place),
            _ => p == place,
        };
        if v.terms.iter().any(|t| of_old(t.0)) {
            let mut left = MOST_CANDIDATES;
            for f in self.st.facts.list.iter().filter(|f| f.at != BY_TYPE && f.names(place)) {
                if left == 0 {
                    break;
                }
                if matches!(f.form, Form::One(_)) && !self.is_yes_or_no(f) && !out.iter().any(|g| g.form == f.form) {
                    left -= 1;
                    if after(f).is_some_and(|g| self.st.facts.prove(&g).proved) {
                        out.push(f.clone());
                    }
                }
            }
        }
        out
    }

    fn change(&mut self, place: usize, by: Option<i128>) {
        self.st.facts.change(place, by);
        self.st.said.change(place, None);
        self.new_stamp(place);
        self.say_type(place);
    }

    fn new_stamp(&mut self, place: usize) {
        self.stamp += 1;
        let stamps = Rc::make_mut(self.st.stamps.get_or_insert_default());
        if stamps.len() <= place {
            stamps.resize(place + 1, 0);
        }
        stamps[place] = self.stamp;
    }

    /// The variable, or the field of it, `(l, path)` was changed in place:
    /// nothing is known of it, of its parts and of what it is a part of, but
    /// for its count when a built-in operation says how that moved.
    fn changed(&mut self, (l, path): (LocalId, &[usize]), count: Option<i128>) {
        self.forget_values(l, path);
        for p in 0..self.places.len() {
            let Some((of, own)) = self.places[p].key.path() else { continue };
            if of == l && (own.starts_with(path) || path.starts_with(own)) {
                let by = count.filter(|_| own.len() == path.len() && !self.places[p].asks.of_kind());
                self.change(p, by);
            }
        }
    }

    // ------------------------------------------------------------ branches

    /// Where the branches that end in `a` and `b` meet.
    fn meet(&mut self, a: State, b: State) -> State {
        self.go_to(a);
        let a = std::mem::take(&mut self.st);
        self.go_to(b);
        let b = std::mem::take(&mut self.st);
        if !a.live || !b.live {
            return if a.live || !b.live { a } else { b };
        }
        let mut out = State {
            live: true,
            idle: a.idle && b.idle,
            facts: a.facts.meet(&b.facts, self.tests.near.is_some()),
            stamps: a.stamps.clone(),
            known: a.known,
            ..State::default()
        };
        self.meet_opaque(&a, &b, &mut out);
        if a.stamps != b.stamps {
            let count = |s: &State| s.stamps.as_ref().map_or(0, |s| s.len());
            let stamps = Rc::make_mut(out.stamps.get_or_insert_default());
            stamps.resize(count(&a).max(count(&b)), 0);
            for (p, stamp) in stamps.iter_mut().enumerate() {
                if a.stamp(p) != b.stamp(p) {
                    self.stamp += 1;
                    *stamp = self.stamp;
                }
            }
        }
        out
    }

    /// Where one of two conditions decided: what both prove, and that one
    /// of them says what it says.
    fn either(&mut self, a: (State, Option<Form>), b: (State, Option<Form>)) -> (State, Option<Form>) {
        let ((a, f), (b, g)) = (a, b);
        let one = match self.of_one_kind(f, g) {
            (Some(f), Some(g)) if a.live && b.live && a.agrees(&b, &f) && a.agrees(&b, &g) => {
                Some(Form::Any(vec![f, g]))
            }
            _ => None,
        };
        let st = self.meet(a, b).with(&one);
        (st, one)
    }

    /// Evaluates the parts of the condition `e`; `test` does it all.
    fn split(&mut self, e: ExprId) -> Test {
        match *self.ck.kind(e) {
            ExprKind::Lit(Lit::Bool(b)) => {
                let st = std::mem::take(&mut self.st);
                let never = State { live: false, ..st.clone() };
                let (yes, no) = if b { (st, never) } else { (never, st) };
                Test { yes, no, holds: None, fails: None }
            }
            ExprKind::Unary(UnOp::Not, a) => {
                let t = self.test(a);
                Test { yes: t.no, no: t.yes, holds: t.fails, fails: t.holds }
            }
            ExprKind::Logic(logic, a, b) => {
                // `a or b` is `not (not a and not b)`.
                let turned = |t: Test| match logic {
                    Logic::And => t,
                    Logic::Or => Test { yes: t.no, no: t.yes, holds: t.fails, fails: t.holds },
                };
                let first = self.test(a);
                let first = turned(first);
                self.go_to(first.yes.clone());
                let second = self.test(b);
                let second = turned(second);
                let holds = match (first.holds, second.holds) {
                    (Some(f), g) if first.yes.agrees(&second.yes, &f) => {
                        Some(g.map_or(f.clone(), |g| Form::All(vec![f, g])))
                    }
                    (_, g) => g,
                };
                let (no, fails) = self.either((first.no, first.fails), (second.no, second.fails));
                turned(Test { yes: second.yes, no, holds, fails })
            }
            // `x in a..b`: the value and the ends, then the test.
            ExprKind::Block { ref stmts, tail: Some(tail) } => {
                for s in stmts.clone() {
                    self.stmt(&s);
                }
                self.test(tail)
            }
            ExprKind::Matches { value, pat } => {
                let v = self.value(value);
                let v = self.subject(value, &[pat], v);
                let (says, whole) = self.pattern(pat, &v);
                let fails = says.as_ref().filter(|_| whole).map(Form::contrary);
                let st = std::mem::take(&mut self.st);
                Test { yes: st.clone().with(&says), no: st.with(&fails), holds: says, fails }
            }
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) if self.asks_same(a) => {
                let mut v = self.values(&[a, b]);
                self.tests.told = (self.tests.wanted && near::tells(self.ck, e)).then(|| self.st.clone());
                self.here(self.ck.body.expr(e).span);
                let counts = v.pop().flatten().and_then(|b| Some((v.pop()??, b)));
                let (whole, is) = self.same(a, b, counts).unzip();
                let is = is.flatten();
                let st = std::mem::take(&mut self.st);
                // That they differ says nothing of how long they are.
                let no = st.clone().with(&is.as_ref().map(Form::contrary));
                let t = Test {
                    yes: st.with(&whole),
                    no,
                    fails: whole.as_ref().filter(|_| is.is_some()).map(Form::contrary),
                    holds: whole,
                };
                if op == BinOp::Eq { t } else { Test { yes: t.no, no: t.yes, holds: t.fails, fails: t.holds } }
            }
            _ if self.tests.more()
                && let Some(held) = near::held(self.ck, e) =>
            {
                self.held_test(e, held)
            }
            _ => {
                let holds = self.comparison(e);
                self.tests.told = (self.tests.wanted && near::tells(self.ck, e)).then(|| self.st.clone());
                self.here(self.ck.body.expr(e).span);
                let fails = holds.as_ref().filter(|_| !self.is_float_test(e)).map(Form::contrary);
                let st = std::mem::take(&mut self.st);
                Test { yes: st.clone().with(&holds), no: st.with(&fails), holds, fails }
            }
        }
    }

    /// Evaluates `e`, a condition of one part: what it says of numbers.
    fn comparison(&mut self, e: ExprId) -> Option<Form> {
        match *self.ck.kind(e) {
            ExprKind::Binary(op, a, b) if op.is_comparison() => {
                let mut v = self.values(&[a, b]);
                let ty = self.ck.ty(a);
                if !matches!(ty, Ty::Int(_)) && self.float(ty).is_none() {
                    return self.variant_test(op, a, b);
                }
                let (b, a) = (v.pop()??, v.pop()??);
                if matches!(ty, Ty::Int(_)) { compared(op, &a, &b) } else { Self::float_compared(op, &a, &b) }
            }
            ExprKind::Call { func, receiver: Some(r), ref args, .. }
                if args.is_empty() && !self.ck.has_clause(func, true) =>
            {
                let counted = self.is_counted(self.ck.ty(r)) || self.is_empty_text(func, r);
                let count = self.values(&[r]).pop()?;
                if !counted {
                    self.after_call(e, &[]);
                    return None;
                }
                let count = count?;
                match self.member(func) {
                    "isEmpty" => count.equals(&Linear::default()),
                    _ => {
                        self.after_call(e, &[]);
                        None
                    }
                }
            }
            _ => {
                self.value(e);
                self.predicate(e).or_else(|| self.yes_or_no(e))
            }
        }
    }

    fn member(&self, func: FuncId) -> &str {
        let name = &self.ck.cx.hir.funcs[func.0 as usize].name;
        name.rsplit('.').next().unwrap_or(name)
    }

    // ------------------------------------------------------------- reading

    /// Evaluates `e`: the integer it gives, or the count of the list, as a
    /// sum of places, where it is one.
    fn value(&mut self, e: ExprId) -> Option<Linear> {
        if self.tests.matters.get(e.0 as usize) == Some(&false) && !self.may_be_number(e) {
            return None;
        }
        self.here(self.ck.body.expr(e).span);
        if self.opaque.on {
            self.opaque.given.remove(&e);
        }
        let mut v = self.computed(e);
        self.note_value(e);
        if self.known.is_some() && self.trying == 0 {
            self.note_known(e, v.as_ref());
        }
        if self.flags {
            self.note_asked(e);
        }
        let held = match self.ck.kind(e) {
            _ if self.ck.known_of.contains_key(&e) => self.ck.known_of.get(&e).copied(),
            ExprKind::Call { func, .. } => self.ck.cx.hir.ret_conds.get(func).copied(),
            ExprKind::Field { .. } => self.ck.assigned_cond(e),
            _ => None,
        };
        if let Some(c) = held
            && !self.ck.cx.hir.conds[c as usize].opaque.is_empty()
        {
            let ty = self.ck.ty(e);
            if v.is_none() && self.measured(ty) {
                v = Some(self.unnamed(e, ty));
            }
            let given = self.opaque.given.get(&e).copied();
            self.meets_opaque(c, given, v.as_ref());
        }
        // A `var` field or an element is no place: each time it is read, it
        // has the condition of its type (32.5).
        if let Some(c) = held
            && matches!(self.ck.ty(e), Ty::Int(_))
        {
            match &v {
                None => v = Some(self.unnamed(e, self.ck.ty(e))),
                // What was in a `Port?` is a `Port`, and so is what `??` gives
                // of two.
                Some(v) if matches!(self.ck.kind(e), ExprKind::NonNull(_) | ExprKind::Elvis { .. }) => {
                    if let Some(f) = self.asked(c, v) {
                        self.st.facts.add(&f);
                    }
                }
                _ => {}
            }
        }
        // A remainder is one of what the variable holds now.
        let kept = if let ExprKind::Local(l) = *self.ck.kind(e) { self.ck.kept_cond(l) } else { held };
        if let Some(v) = &v
            && let Some(c) = kept
            && let Some(sums) = self.sums_asked(c, v)
        {
            sums.iter().for_each(|f| self.st.facts.add(f));
        }
        self.whole_says(e);
        self.here(self.ck.body.expr(e).span);
        // While a loop is read for its candidates nothing is settled.
        let asks = if self.trying == 0 { self.asks.remove(&e) } else { self.asks.get(&e).cloned() };
        for ask in asks.unwrap_or_default() {
            let (now, met) = self.settle(ask, v);
            v = now;
            // It cannot meet this one: that is said once.
            if !met {
                break;
            }
        }
        if let Some(&tmp) = self.ck.ends.get(&e) {
            v = self.ensured(e, tmp, v);
        }
        if self.ck.gives.contains(&e) {
            self.given(e, v.as_ref());
        }
        if self.ck.tries.contains(&e) {
            self.early(e);
        }
        if self.ck.ty(e) == Ty::Never {
            self.st.live = false;
        }
        v
    }

    fn computed(&mut self, e: ExprId) -> Option<Linear> {
        let ty = self.ck.ty(e);
        if let Some(pledge) = self.ck.pledges.get(&e).cloned() {
            self.pledged(e, &pledge);
            return None;
        }
        if let Some(text) = self.counted_text(self.ck.kind(e)) {
            return self.value(text);
        }
        if self.flags && ty == Ty::Bool && self.decides(e) {
            self.decided(e);
            return None;
        }
        // The most frequent, without a copy of what they do not need.
        match self.ck.kind(e) {
            ExprKind::Call { func, receiver, args, .. } => {
                let (func, receiver) = (*func, *receiver);
                let args: SmallVec<[(usize, ExprId); 4]> = SmallVec::from_slice(args);
                // A field in the header of a trait is read by its property.
                if self.ck.field_read(e).is_some()
                    && let Some(v) = self.read_field(e, ty)
                {
                    return Some(v);
                }
                return self.call(e, func, receiver, &args);
            }
            ExprKind::Block { stmts, tail } => {
                let (count, tail) = (stmts.len(), *tail);
                for i in 0..count {
                    let ExprKind::Block { stmts, .. } = self.ck.kind(e) else { break };
                    let s = stmts[i].clone();
                    self.stmt(&s);
                }
                return self.value(tail?);
            }
            _ => {}
        }
        match self.ck.kind(e).clone() {
            ExprKind::Lit(Lit::Int(n)) if matches!(ty, Ty::Int(_)) => Some(Linear::constant(n)),
            ExprKind::Lit(Lit::Float(x)) => Self::float_constant(x, self.float(ty)?),
            ExprKind::Lit(Lit::Str(s)) if ty == Ty::Str => Some(Linear::constant(s.len() as i128)),
            ExprKind::Local(l) => self.read(l, ty),
            ExprKind::Field { base, .. } => match self.read_field(e, ty) {
                Some(v) => Some(v),
                None => {
                    self.value(base);
                    None
                }
            },
            ExprKind::NonNull(x) => match *self.ck.kind(x) {
                ExprKind::Local(l) => self.read(l, ty),
                _ => {
                    self.value(x);
                    None
                }
            },
            ExprKind::Unary(UnOp::Neg, a) => {
                let v = self.value(a);
                // A float with a sign is a constant, or nothing is known.
                let v = v.filter(|v| matches!(ty, Ty::Int(_)) || v.terms.is_empty()).and_then(|v| v.times(-1));
                if let Ty::Int(t) = ty {
                    self.fits(e, v.as_ref(), t);
                }
                v
            }
            ExprKind::Unary(UnOp::Not, _) | ExprKind::Logic(..) => {
                let t = self.test(e);
                self.st = self.meet(t.yes, t.no);
                None
            }
            ExprKind::Binary(op, x, y) => {
                let mut v = self.values(&[x, y]);
                let (b, a) = (v.pop()?, v.pop()?);
                if ty == Ty::Str {
                    return Self::joined(op, a, b);
                }
                if !matches!(ty, Ty::Int(_)) {
                    return None;
                }
                self.arithmetic(e, op, (a, x), (b, y), ty)
            }
            ExprKind::Interp(parts) if self.tests.more() => self.interpolated(e, &parts),
            ExprKind::ListLit(items) => {
                self.values(&items);
                self.is_list(ty).then(|| Linear::constant(items.len() as i128))
            }
            ExprKind::If { cond, then, els } => {
                let t = self.test(cond);
                let mut of = ranges::Branches::of(ty);
                self.go_to(t.yes);
                let v = self.value(then);
                self.one_of(&mut of, then, v);
                self.gives(then);
                let end = std::mem::take(&mut self.st);
                self.go_to(t.no);
                if let Some(els) = els {
                    let v = self.value(els);
                    self.one_of(&mut of, els, v);
                    self.gives(els);
                }
                let other = std::mem::take(&mut self.st);
                self.st = self.meet(end, other);
                self.given_by_branches(e);
                self.of_branches(e, of)
            }
            ExprKind::Match { scrutinee, arms } => {
                let mut of = ranges::Branches::of(ty);
                self.matched(scrutinee, &arms, &mut of);
                self.given_by_branches(e);
                self.of_branches(e, of)
            }
            ExprKind::Elvis { value: a, default: b } | ExprKind::SafeAccess { base: a, access: b, .. } => {
                let elvis = matches!(self.ck.kind(e), ExprKind::Elvis { .. });
                let mut of = ranges::Branches::of(ty);
                self.value(a);
                if elvis {
                    self.one_inside(&mut of, a);
                }
                let mut without = self.st.clone();
                // The other value of `n ?? other` is computed for a null `n`.
                if let ExprKind::Local(l) = *self.ck.kind(a)
                    && self.tests.more()
                    && elvis
                    && let Some(at) = self.yes_or_no_of(l, Key::Null(l, Vec::new()))
                {
                    self.here(self.ck.body.expr(e).span);
                    without = self.st.clone().with(&at.at_most(&Linear::default(), 0));
                    self.st = std::mem::take(&mut self.st).with(&Linear::constant(1).at_most(&at, 0));
                }
                let v = self.value(b);
                if elvis {
                    self.one_of(&mut of, b, v);
                }
                let with = std::mem::take(&mut self.st);
                self.st = self.meet(without, with);
                if elvis { self.of_branches(e, of) } else { None }
            }
            ExprKind::Lambda { ref params, body, locals, .. } => {
                let params = params.clone();
                self.lambda(&params, body, locals.0);
                None
            }
            ExprKind::While { cond, body } => {
                let exit = self.turns(&[cond, body], |f| {
                    let t = f.test(cond);
                    f.go_to(t.yes);
                    f.value(body);
                    t.no
                });
                self.go_to(exit);
                None
            }
            ExprKind::ForEach { var, list, body } => {
                let over = self.value(list).filter(|_| self.tests.more());
                let stamps = over.as_ref().map(|v| self.stamps_of(v));
                let from = self.ck.body.expr(list).span;
                let exit = self.turns(&[body], |f| {
                    let none = f.st.clone();
                    // Its body runs for an element that the list has.
                    if let Some(v) = over.as_ref().filter(|v| f.still(v, stamps.as_ref().unwrap())) {
                        f.here(from);
                        if let Some(some) = Linear::constant(1).at_most(v, 0) {
                            f.st.facts.add(&some);
                        }
                    }
                    f.declare(var, None);
                    // An element of a list of a type is one of that type.
                    f.begun(var);
                    f.value(body);
                    none
                });
                self.go_to(exit);
                None
            }
            ExprKind::ForRange { var, start, end, inclusive, body } => {
                let ends = self.values(&[start, end]);
                // The ends are places of their own: the body may change
                // what they were computed from.
                let ty = self.ck.body.locals[var.0 as usize].ty;
                let [lo, hi] =
                    [Unnamed::Start, Unnamed::End].map(|n| Linear::place(self.place_typed(Key::Value(n), ty)));
                for (at, v) in [&lo, &hi].into_iter().zip(ends) {
                    if let Some(f) = v.and_then(|v| at.equals(&v)) {
                        self.st.facts.add(&f);
                    }
                }
                let exit = self.turns(&[body], |f| {
                    let none = f.st.clone();
                    f.declare(var, None);
                    if let Some(i) = f.read(var, ty) {
                        let last = if inclusive { 0 } else { -1 };
                        for known in [lo.at_most(&i, 0), i.at_most(&hi, last)].iter().flatten() {
                            f.st.facts.add(known);
                        }
                    }
                    f.value(body);
                    none
                });
                self.go_to(exit);
                None
            }
            ExprKind::Break(depth) | ExprKind::Continue(depth) => {
                let is_break = matches!(self.ck.kind(e), ExprKind::Break(_));
                if self.st.live
                    && let Some(at) = self.loops.len().checked_sub(1 + depth as usize)
                {
                    let st = self.st.clone();
                    let frame = &mut self.loops[at];
                    if is_break { &mut frame.breaks } else { &mut frame.continues }.push(st);
                }
                None
            }
            ExprKind::Builtin(Builtin::Require | Builtin::Assert, args) if !args.is_empty() => {
                let t = self.test_required(args[0], matches!(self.ck.kind(e), ExprKind::Builtin(Builtin::Require, _)));
                // The message is made only when the condition fails.
                self.go_to(t.no);
                self.values(&args[1..]);
                self.go_to(t.yes);
                None
            }
            ExprKind::Builtin(Builtin::Convert, args) if args.len() == 1 => {
                let v = self.value(args[0]);
                let (Ty::Int(to), Ty::Int(from)) = (ty, self.ck.ty(args[0])) else { return None };
                // Whatever it is, it is a number of its type.
                let v = v.or_else(|| ranges::is_narrow(from).then(|| self.unnamed(args[0], Ty::Int(from))));
                // It fails unless the number fits.
                if from.min() < to.min() || to.max() < from.max() {
                    let goal = v.as_ref().and_then(|v| self.between(v, to.min(), to.max()));
                    self.needed(e, "conversion", goal.clone(), "a number that fits the type");
                    if let Some(f) = goal {
                        self.st.facts.add(&f);
                    }
                }
                v
            }
            // An assignment to a field, as one of the whole value.
            ExprKind::New { adt, fields } if self.ck.cx.hir.adt(adt).kind == AdtKind::Value => {
                let v = self.values(&fields);
                let fields: Vec<_> = fields.into_iter().zip(v).enumerate().map(|(i, (a, v))| (i, a, v)).collect();
                self.fields_are(e, &fields);
                None
            }
            _ => {
                let parts = crate::effects::children(&self.ck.body, e);
                self.values(&parts);
                None
            }
        }
    }

    /// The call `e` of `func`.
    fn call(&mut self, e: ExprId, func: FuncId, receiver: Option<ExprId>, args: &[(usize, ExprId)]) -> Option<Linear> {
        let ty = self.ck.ty(e);
        let parts: SmallVec<[ExprId; 4]> = receiver.into_iter().chain(args.iter().map(|a| a.1)).collect();
        let on_list = receiver.is_some_and(|r| self.is_list(self.ck.ty(r)));
        let ensures = self.ck.has_clause(func, true) && !self.ck.ensured_by_caller(func);
        // A clause names the object after the parameters.
        let on = self.ck.cx.hir.funcs[func.0 as usize].params.len();
        let all: SmallVec<[(usize, ExprId); 4]> = if ensures {
            receiver.into_iter().map(|r| (on, self.ck.object_of(r))).chain(args.iter().copied()).collect()
        } else {
            SmallVec::new()
        };
        let given = if ensures { self.fields_given(func, &all) } else { Vec::new() };
        let mut v = self.values(&parts);
        if on_list && v[0].is_none() && matches!(self.member(func), "get" | "set" | "count") {
            v[0] = self.count_at(parts[0]);
        }
        self.constructed(e, func, args, &v[parts.len() - args.len()..]);
        if on_list && matches!(self.member(func), "get" | "set") && parts.len() > 1 {
            self.index(e, v[0].clone(), v[1].clone(), 1);
        }
        // An array has as many elements as its type says.
        if let Some(n) = receiver.and_then(|r| array_len(self.ck, self.ck.ty(r)))
            && parts.len() > 1
            && is_indexed(self.ck, func)
        {
            self.index(e, Some(Linear::constant(n.into())), v[1].clone(), 1);
        }
        if parts.len() == 3 - usize::from(!on_list) && is_vector(self.ck, func) {
            let vector = if on_list { self.ck.ty(parts[2]) } else { ty };
            let list = if on_list { parts[0] } else { self.arg(args, 0) };
            let at = if on_list { v[1].clone() } else { args.iter().position(|a| a.0 == 1).and_then(|i| v[i].clone()) };
            let count = self.count_at(list);
            match self.ck.cx.hir.lanes(vector) {
                Some(n) => self.index(e, count, at, n),
                None => self.index(e, None, None, 1),
            }
        }
        self.called(e, func, args, &v[parts.len() - args.len()..]);
        let olds = if ensures { self.before(func, &all, &mut v) } else { Vec::new() };
        let stamps: Vec<_> = v.iter().map(|v| v.as_ref().map(|v| self.stamps_of(v))).collect();
        let first = usize::from(receiver.is_some());
        self.after_call(e, &v[first..]);
        if ensures {
            // An argument is the value it had: one whose place the
            // call changed is known no more.
            let same = |(v, s): (Option<Linear>, Option<Stamps>)| v.zip(s).filter(|(v, s)| self.still(v, s));
            let v: Vec<_> = v.into_iter().zip(stamps).map(|p| same(p).map(|p| p.0)).collect();
            return self.promised(e, func, &all, &v, &olds, &given);
        }
        let had = v.iter().zip(&stamps).map(|(v, s)| v.clone().filter(|v| self.still(v, s.as_ref().unwrap())));
        let had: Vec<_> = had.skip(first).collect();
        if let Some(result) = self.told(e, func, args, &had) {
            return Some(result);
        }
        if matches!(ty, Ty::Int(_)) && stated::is_bound(self.ck, func) {
            let mut given = vec![None; args.len()];
            for (&(i, _), v) in args.iter().zip(v) {
                given[i] = v;
            }
            let result = self.unnamed(e, ty);
            self.bounded(func, &result, &given);
            return Some(result);
        }
        if on_list && stated::keeps_count(self.ck, func) {
            let at = stamps[0].as_ref();
            return v.swap_remove(0).filter(|v| at.is_some_and(|s| self.still(v, s)));
        }
        if on_list && self.tests.more() && stated::keeps_some(self.ck, func) {
            return self.kept_some(e, func, &v, &stamps);
        }
        let counted = receiver.is_some_and(|r| self.is_counted(self.ck.ty(r)));
        if counted && args.is_empty() && self.member(func) == "count" {
            return v.swap_remove(0).or_else(|| Some(self.some_count(e)));
        }
        // An array has as many as its type says.
        let name = &self.ck.cx.hir.funcs[func.0 as usize].name;
        if name == "Array.count"
            && let Some(n) = receiver.and_then(|r| array_len(self.ck, self.ck.ty(r)))
        {
            return Some(Linear::constant(n.into()));
        }
        if name == "Bytes.count" && self.is_of_prelude(func) {
            return Some(self.some_count(e));
        }
        // The condition of its result type is known of what it gives (32.3).
        let held = matches!(ty, Ty::Int(_)) && self.ck.cx.hir.ret_conds.contains_key(&func);
        held.then(|| self.unnamed(e, ty))
    }

    /// The count `e` of a collection that is no place, or of a `Bytes`: all
    /// that is known is that it is one.
    fn some_count(&mut self, e: ExprId) -> Linear {
        Linear::place(self.place(Key::Value(Unnamed::At(e)), 0, i64::MAX.into()))
    }

    fn is_of_prelude(&self, func: FuncId) -> bool {
        self.ck.cx.hir.funcs[func.0 as usize].span.file == self.ck.cx.hir.prelude_file
    }

    /// The argument given to the parameter `at`.
    fn arg(&self, args: &[(usize, ExprId)], at: usize) -> ExprId {
        args.iter().find(|a| a.0 == at).map_or(args[0].1, |a| a.1)
    }

    /// What `a op b` gives, written at `e`, and whether it is proved not
    /// to fail.
    fn arithmetic(
        &mut self,
        e: ExprId,
        op: BinOp,
        (a, x): (Option<Linear>, ExprId),
        (b, y): (Option<Linear>, ExprId),
        ty: Ty,
    ) -> Option<Linear> {
        let Ty::Int(t) = ty else { return None };
        let adds = matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul);
        if matches!(op, BinOp::Div | BinOp::Rem) {
            self.divides(e, op, a.as_ref(), b.as_ref(), t);
        }
        let mut v = a.clone().zip(b.clone()).and_then(|(a, b)| self.sum(op, a, b, ty));
        if v.is_none() {
            v = self.ranged(e, op, (a.as_ref(), x), (b.as_ref(), y), t);
        }
        if adds {
            self.fits(e, v.as_ref(), t);
        }
        v
    }

    /// The result `v` of the operation `e` fits its type `t`.
    fn fits(&mut self, e: ExprId, v: Option<&Linear>, t: IntTy) {
        // The compiler counts the elements it tests (`each.rs`).
        if let ExprKind::Local(l) = *self.ck.kind(e)
            && self.ck.body.locals[l.0 as usize].name.starts_with('<')
        {
            return;
        }
        let goal = v.and_then(|v| self.between(v, t.min(), t.max()));
        self.needed(e, "overflow", goal, "a result that fits the type");
    }

    fn between(&self, v: &Linear, lo: i128, hi: i128) -> Option<Form> {
        Some(Form::All(vec![Linear::constant(lo).at_most(v, 0)?, v.at_most(&Linear::constant(hi), 0)?]))
    }

    /// `a / b` or `a % b` at `e`: `b` is not 0, and the quotient of the
    /// least number by -1 is not asked for.
    fn divides(&mut self, e: ExprId, op: BinOp, a: Option<&Linear>, b: Option<&Linear>, t: IntTy) {
        let goal = b.and_then(|b| {
            let above = |n: i128| Linear::constant(n).at_most(b, 0);
            let below = |n: i128| b.at_most(&Linear::constant(n), 0);
            if t.min() == 0 {
                return above(1);
            }
            let mut all = vec![Form::Any(vec![above(1)?, below(-1)?])];
            if op == BinOp::Div {
                let mut any = vec![above(0)?, below(-2)?];
                any.extend(a.and_then(|a| Linear::constant(t.min() + 1).at_most(a, 0)));
                all.push(Form::Any(any));
            }
            Some(Form::All(all))
        });
        self.needed(e, "division", goal, "a divisor that is not 0");
    }

    fn sum(&mut self, op: BinOp, a: Linear, b: Linear, ty: Ty) -> Option<Linear> {
        match op {
            BinOp::Add => a.plus(&b),
            BinOp::Sub => a.minus(&b),
            BinOp::Mul if b.terms.is_empty() => a.times(b.k),
            BinOp::Mul if a.terms.is_empty() => b.times(a.k),
            BinOp::Div | BinOp::Rem if b.terms.is_empty() && b.k > 0 => self.divided(a, b.k, op, ty),
            _ => None,
        }
    }

    /// `a / k` or `a % k`, with what the division says recorded where it
    /// is written (32.9, 4).
    fn divided(&mut self, a: Linear, k: i128, op: BinOp, ty: Ty) -> Option<Linear> {
        if a.terms.is_empty() {
            return Some(Linear::constant(if op == BinOp::Div { a.k / k } else { a.k % k }));
        }
        let by = i64::try_from(k).ok()?;
        let mut stamps = self.stamps_of(&a);
        // In a clause a sum is as large as it is, and its parts are not kept
        // within the type a body adds in: they are other places.
        if ty != Ty::INT && !matches!((a.terms.as_slice(), a.k), (&[(_, 1)], 0)) {
            stamps.push(u32::MAX);
        }
        let q = Linear::place(self.place_typed(Key::Quotient(a.clone(), stamps.clone(), by), ty));
        let r = Linear::place(self.place_typed(Key::Remainder(a.clone(), stamps, by), ty));
        let zero = Linear::default();
        if k < 1 << 31
            && let Some(whole) = q.times(k).and_then(|q| q.plus(&r))
            && let Some(same) = a.equals(&whole)
            && let (Some(positive), Some(negative)) = (zero.at_most(&a, 0), a.at_most(&zero, -1))
            && let (Some(up), Some(up_end)) = (zero.at_most(&r, 0), r.at_most(&zero, k - 1))
            && let (Some(down), Some(down_end)) = (Linear::constant(1 - k).at_most(&r, 0), r.at_most(&zero, 0))
        {
            let facts = &mut self.st.facts;
            facts.add(&same);
            let unsigned = matches!(ty, Ty::Int(t) if t.min() == 0);
            let f = if unsigned || facts.states(&positive) {
                Form::All(vec![positive, up, up_end])
            } else if facts.states(&negative) {
                Form::All(vec![negative, down, down_end])
            } else {
                Form::Any(vec![Form::All(vec![positive, up, up_end]), Form::All(vec![negative, down, down_end])])
            };
            facts.add(&f);
        }
        Some(if op == BinOp::Div { q } else { r })
    }

    /// `xs[i]`, read or written: once it ran, `i` is an index of the list.
    /// So are the `n` from `i` on of a vector read or written there.
    fn index(&mut self, e: ExprId, count: Option<Linear>, at: Option<Linear>, n: u32) {
        let within = count.zip(at).and_then(|(c, i)| {
            Some(Form::All(vec![Linear::default().at_most(&i, 0)?, i.at_most(&c, -i128::from(n))?]))
        });
        self.here(self.ck.body.expr(e).span);
        self.needed(e, "index", within.clone(), "an index of the list");
        if let Some(f) = within {
            self.st.facts.add(&f);
        }
    }

    /// What the operation `e` needs so as not to fail, `goal`, or in words
    /// where it is not a condition on places: proved, it is not checked
    /// (32.10).
    fn needed(&mut self, e: ExprId, kind: &'static str, goal: Option<Form>, words: &str) {
        if self.trying > 0 {
            return;
        }
        let proof = goal.as_ref().map(|g| self.st.facts.prove(g)).filter(|p| p.proved);
        let proved = proof.is_some();
        // Read more than once, it is proved where every reading is.
        *self.proofs.entry(e).or_insert(true) &= proved;
        // What needs no fact, as `n / 2`, is not listed.
        if self.reports() && proof.is_none_or(|p| !p.used.is_empty()) {
            let (_, facts, limit) = self.reasons(goal.as_ref());
            let needs = match &goal {
                None => words.into(),
                // The half that is missing, not both ends of a type.
                Some(Form::All(parts)) if !proved && !matches!(self.ck.kind(e), ExprKind::Call { .. }) => {
                    let missing = parts.iter().filter(|p| !self.st.facts.prove(p).proved);
                    missing.map(|p| self.shown(p)).collect::<Vec<_>>().join(" and ")
                }
                Some(f) => self.shown(f),
            };
            let entry = self.ck.entry(kind, self.ck.range(e), "", needs, proved, facts);
            self.listed = self.ck.tell(facts_report::Entry { limit, ..entry });
        }
        if !proved {
            let left = self.left_to_callers(goal.as_ref());
            self.wait(e, left, self.listed);
        }
    }

    /// What the call `e`, given the arguments `v`, changed in place.
    fn after_call(&mut self, e: ExprId, v: &[Option<Linear>]) {
        let changed = changed_places(self.ck, e);
        if changed.is_empty() {
            return;
        }
        let ExprKind::Call { func, receiver, .. } = *self.ck.kind(e) else { return };
        // The operations of a collection say what its count is after them.
        let how = match stated::counted_after(self.ck, func) {
            // It leaves an empty list as it is.
            Some(Counted::LastGone) if receiver.is_some_and(|r| self.has_one(r)) => Some(Counted::By(-1)),
            how => how,
        };
        let turn = if self.trying == 0 { self.turns.remove(&e) } else { None };
        if let Some(c) = turn {
            self.keeps(e, c, how.as_ref(), v.first().and_then(Option::as_ref));
        }
        for x in changed {
            if let Some(list) = elements::list_around(self.ck, x) {
                let Some((l, path)) = part_of(self.ck, list) else { continue };
                let how = how.as_ref().filter(|_| Some(x) == receiver);
                let at = self.count_of(x).filter(|_| how.is_some()).map(|v| v.terms[0].0);
                match how {
                    Some(how) if at.is_some() => {
                        self.recount(x, (l, &path), at, how, v.first().and_then(Option::as_ref));
                    }
                    _ => self.changed_inside((l, &path), None, None),
                }
                continue;
            }
            let Some((l, path)) = part_of(self.ck, x) else { continue };
            match &how {
                Some(how) if Some(x) == receiver => {
                    self.recount(x, (l, &path), None, how, v.first().and_then(Option::as_ref));
                }
                _ => self.changed((l, &path), None),
            }
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match *s {
            Stmt::Let { local, init } => {
                let v = init.and_then(|i| self.value(i));
                self.declare(local, v);
                self.holds_value((local, Vec::new()), init);
                self.begun(local);
                if let Some(init) = init {
                    self.began(local, init);
                }
                self.begins(local, init);
            }
            Stmt::Expr(e) => {
                self.value(e);
            }
            Stmt::Use { init, close, .. } => {
                self.value(init);
                self.value(close);
            }
            Stmt::Assign { target, value } => {
                let v = self.value(value);
                self.stored(target, v);
                if let Some(at) = self.path_at(target) {
                    self.keep_parts(at.0, &at.1, value);
                }
                let at = match *self.ck.kind(target) {
                    ExprKind::Local(l) => Some((l, Vec::new())),
                    _ => self.field_path(target),
                };
                if let Some(at) = at {
                    self.holds_value(at, Some(value));
                }
                self.assigned(target, value);
            }
            Stmt::CompoundAssign { target, op, value } => {
                let ty = self.ck.ty(target);
                let mut v = self.values(&[target, value]);
                let (b, a) = (v.pop().flatten(), v.pop().flatten());
                let v = match ty {
                    Ty::Int(_) => self.arithmetic(target, op, (a, target), (b, value), ty),
                    Ty::Str => Self::joined(op, a, b),
                    _ => None,
                };
                self.stored(target, v);
            }
        }
    }

    /// The bytes of two strings put together are those of both.
    fn joined(op: BinOp, a: Option<Linear>, b: Option<Linear>) -> Option<Linear> {
        if op == BinOp::Add { a?.plus(&b?) } else { None }
    }

    fn stored(&mut self, target: ExprId, v: Option<Linear>) {
        match *self.ck.kind(target) {
            ExprKind::Local(l) => self.assign(l, v),
            _ => {
                let parts = crate::effects::children(&self.ck.body, target);
                self.values(&parts);
                let ty = self.ck.ty(target);
                if let Some(at) = self.read_field(target, ty) {
                    if let Some((l, path)) = self.field_path(target) {
                        self.forget_values(l, &path);
                    }
                    self.assign_place(at, v);
                } else if let Some((l, path)) = part_of(self.ck, target) {
                    self.changed((l, &path), None);
                } else if let Some((l, path)) =
                    elements::list_around(self.ck, target).and_then(|list| part_of(self.ck, list))
                {
                    self.changed_inside((l, &path), None, None);
                }
            }
        }
    }

    /// A lambda's body runs later, or never: it knows what names nothing
    /// that changes, and what it learns ends with it (32.5).
    fn lambda(&mut self, params: &[LocalId], body: ExprId, first: u32) {
        let outside = self.st.clone();
        let places = &self.places;
        self.st.facts.list.retain(|f| f.places().into_iter().all(|p| places[p].fixed));
        self.st.said.list.retain(|f| f.places().into_iter().all(|p| p >= CALLED || places[p].fixed));
        let locals = &self.ck.body.locals;
        self.st.values.retain(|k, _| !locals[k.0.0 as usize].mutable);
        self.st.known = 0;
        self.catch_up();
        self.st.live = true;
        let loops = std::mem::take(&mut self.loops);
        let lambda = std::mem::replace(&mut self.lambda, first);
        // A parameter of a type with a condition is one of that type.
        for &p in params {
            self.of_its_type(p);
            self.begun(p);
        }
        self.value(body);
        self.lambda = lambda;
        self.loops = loops;
        self.go_to(outside);
    }

    fn matched(&mut self, scrutinee: Option<ExprId>, arms: &[crate::Arm], of: &mut ranges::Branches) {
        let v = scrutinee.and_then(|s| self.value(s)).map(|v| (self.stamps_of(&v), v));
        let pats: Vec<PatId> = arms.iter().filter_map(|a| a.pat).collect();
        let subject = scrutinee.map(|s| self.subject(s, &pats, v.as_ref().map(|v| v.1.clone()))).unwrap_or_default();
        let mut rest = std::mem::take(&mut self.st);
        let mut ends = Vec::new();
        for (n, a) in arms.iter().enumerate() {
            self.go_to(rest);
            let v = v.as_ref().filter(|(s, v)| self.still(v, s)).map(|(_, v)| v.clone());
            if let Some(p) = a.pat {
                self.here(self.ck.body.pat(p).span);
            }
            let (says, whole) = match a.pat {
                Some(p) => self.pattern(p, &subject),
                None => (Some(Form::All(Vec::new())), true),
            };
            self.arm(a, says.as_ref(), &arms[n + 1..]);
            let fails = says.as_ref().filter(|_| whole).map(Form::contrary);
            let mut other = self.st.clone().with(&fails);
            // A pattern that says nothing and says it all always matches.
            if whole && matches!(&says, Some(Form::All(parts)) if parts.is_empty()) {
                other.live = false;
            }
            let here = std::mem::take(&mut self.st);
            self.st = here.with(&says);
            if let Some(p) = a.pat {
                self.bind(p, v);
                // A name for the whole subject holds the subject's value:
                // what the predicates of its type say is said of both.
                if let (Some(s), PatKind::Bind(l) | PatKind::Type { bind: Some(l), .. }) =
                    (scrutinee, self.ck.body.pats[p.0 as usize].kind.clone())
                {
                    self.holds_value((l, Vec::new()), Some(s));
                    self.begun(l);
                }
            }
            if let Some(g) = a.guard {
                let t = self.test(g);
                other = self.meet(other, t.no);
                self.go_to(t.yes);
            }
            let v = self.value(a.body);
            self.one_of(of, a.body, v);
            self.gives(a.body);
            ends.push(std::mem::take(&mut self.st));
            rest = other;
        }
        // A `match` with a subject always takes an arm.
        if scrutinee.is_some() && !arms.is_empty() {
            rest.live = false;
        }
        let mut out = ends.into_iter();
        let Some(first) = out.next() else {
            self.go_to(rest);
            return;
        };
        let end = out.fold(first, |a, b| self.meet(a, b));
        let end = self.meet(end, rest);
        self.go_to(end);
    }

    /// The names `p` binds begin; one that is the whole value is `v`.
    fn bind(&mut self, p: PatId, v: Option<Linear>) {
        match self.ck.body.pats[p.0 as usize].kind.clone() {
            PatKind::Bind(l) => self.declare(l, v),
            PatKind::List { before, after, whole, .. } => {
                for p in before.into_iter().chain(after) {
                    self.bind(p, None);
                }
                if let Some(l) = whole {
                    self.declare(l, v);
                }
            }
            PatKind::Variant { fields, .. } | PatKind::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.bind(p, None);
                }
            }
            // Its alternatives bind the same names.
            PatKind::Or(parts) => {
                for p in parts.into_iter().take(1) {
                    self.bind(p, None);
                }
            }
            PatKind::Some(p) => self.bind(p, None),
            PatKind::Type { bind: Some(l), .. } => self.declare(l, None),
            _ => {}
        }
    }

    // --------------------------------------------------------------- loops

    /// Whether a change of `roots` may change the place `p`, of `l`.
    fn moves_with(&self, p: usize, l: LocalId, roots: &[(LocalId, bool)]) -> bool {
        let element = matches!(self.places[p].key, Key::Element(..));
        roots.iter().any(|r| r.0 == l && (element || !r.1))
    }

    /// Reads a loop whose `parts` run at each turn (32.4). `turn` reads one
    /// from its head and gives the state in which the loop ends by itself.
    /// The result is the state after the loop.
    fn turns(&mut self, parts: &[ExprId], turn: impl Fn(&mut Self) -> State) -> State {
        let mut roots = Vec::new();
        for &p in parts {
            changed_by(self.ck, p, &self.tests.matters, &mut roots);
        }
        let (entry, first) = (std::mem::take(&mut self.st), self.places.len());
        let (temps, made) = (self.temps.clone(), self.parts.made.clone());
        let changed: Vec<usize> =
            (0..first).filter(|&p| self.local_of(p).is_some_and(|l| self.moves_with(p, l, &roots))).collect();
        let of_type: Vec<Form> =
            changed.iter().flat_map(|&p| self.places[p].by_type.iter().map(|f| f.form.clone())).collect();
        let moves = |f: &Form| changed.iter().any(|&p| f.names(p));
        // A fact the loop does not touch is kept; an inequality it could
        // break is a candidate, struck unless every turn leaves it true.
        let mut left = MOST_CANDIDATES;
        let mut standing: Vec<(Rc<Fact>, bool)> = Vec::new();
        for f in &entry.facts.list {
            if !moves(f) {
                standing.push((f.clone(), false));
            } else if matches!(f.form, Form::One(_)) && !self.is_yes_or_no(f) && left > 0 && !of_type.contains(&f.form)
            {
                left -= 1;
                standing.push((f.clone(), true));
            }
        }
        // A bound of a number the loop changes that the entry proves
        // without stating it: not negative, and an index of a list whose
        // count the loop leaves.
        {
            let numbers: Vec<usize> =
                changed.iter().copied().filter(|&p| matches!(self.places[p].key, Key::Local(_))).collect();
            let counts: Vec<usize> =
                (0..first).filter(|p| matches!(self.places[*p].key, Key::Count(_) | Key::FieldCount(..))).collect();
            for &p in &numbers {
                let i = Linear::place(p);
                let mut offers = vec![Linear::default().at_most(&i, 0)];
                offers.extend(counts.iter().map(|&c| i.at_most(&Linear::place(c), -1)));
                for f in offers.into_iter().flatten() {
                    if left == 0 {
                        break;
                    }
                    if standing.iter().any(|s| s.0.form == f) || of_type.contains(&f) {
                        continue;
                    }
                    if entry.facts.prove(&f).proved {
                        left -= 1;
                        standing.push((Rc::new(Fact { form: f, at: entry.facts.now }), true));
                    }
                }
            }
        }
        let head = |flow: &mut Self, standing: &[(Rc<Fact>, bool)]| {
            // The numbers of the places are given again, so a temporary of
            // the reading before is known by none.
            flow.places.truncate(first);
            flow.temps.clone_from(&temps);
            flow.parts.made.clone_from(&made);
            flow.st = State {
                live: entry.live,
                idle: entry.idle,
                facts: Facts { list: standing.iter().map(|s| s.0.clone()).collect(), now: entry.facts.now },
                stamps: entry.stamps.clone(),
                known: first,
                // What a predicate said is of a value, which no turn changes.
                said: Facts {
                    list: entry.said.list.iter().filter(|f| !moves(f)).cloned().collect(),
                    now: entry.said.now,
                },
                values: entry
                    .values
                    .iter()
                    .filter(|(k, _)| !roots.iter().any(|r| r.0 == k.0))
                    .map(|(k, v)| (k.clone(), *v))
                    .collect(),
            };
            for &p in &changed {
                flow.new_stamp(p);
                flow.say_type(p);
            }
        };
        let frame = |standing: &[(Rc<Fact>, bool)]| Frame {
            candidates: standing.iter().filter(|s| s.1).map(|s| s.0.clone()).collect(),
            ..Frame::default()
        };
        let drop_all = |standing: &mut Vec<(Rc<Fact>, bool)>| standing.retain(|s| !s.1);
        // For the tests alone, only the loop looked into looks for its own.
        if self.trying >= if self.tests.near.is_some() { 1 } else { MOST_DEPTH } {
            drop_all(&mut standing);
        }
        let mut round = 0;
        while standing.iter().any(|s| s.1) {
            if round == MOST_ROUNDS {
                drop_all(&mut standing);
                break;
            }
            round += 1;
            head(self, &standing);
            // The candidates that a first trial left nearly always stand, so
            // the next one is made as the reading that counts, and taken
            // back if one of them falls.
            let counts = self.trying == 0 && self.plain && round > 1;
            let kept = counts.then(|| self.set_aside());
            self.trying += usize::from(!counts);
            self.loops.push(frame(&standing));
            // A loop inside one that is tried is read as that one is, so that
            // its last trial serves for the reading that counts.
            let inside = counts || self.trying > 1;
            let tried = if inside { None } else { self.matters_to(&standing, parts) };
            let all = tried.map(|t| std::mem::replace(&mut self.tests.matters, t));
            let end = turn(self);
            if let Some(all) = all {
                self.tests.matters = all;
            }
            self.trying -= usize::from(!counts);
            let Frame { continues: mut backs, breaks, .. } = self.loops.pop().unwrap_or_default();
            backs.push(std::mem::take(&mut self.st));
            let before = standing.len();
            for back in backs.into_iter().filter(|b| b.live) {
                self.go_to(back);
                standing.retain(|(f, candidate)| !candidate || self.st.facts.prove(f).proved);
            }
            if standing.len() == before {
                if inside {
                    if let Some(kept) = kept {
                        self.join_with(kept);
                    }
                    self.st = State::default();
                    return breaks.into_iter().fold(end, |a, b| self.meet(a, b));
                }
                break;
            }
            if let Some(kept) = kept {
                self.take_back(kept);
            }
        }
        head(self, &standing);
        self.loops.push(frame(&standing));
        let end = turn(self);
        let frame = self.loops.pop().unwrap_or_default();
        self.st = State::default();
        frame.breaks.into_iter().fold(end, |a, b| self.meet(a, b))
    }

    /// What a reading that only tries the candidates of `standing` looks
    /// into, of the `parts` of a loop: what names a local of the group of a
    /// place they name. Nothing else is ever said of them.
    fn matters_to(&self, standing: &[(Rc<Fact>, bool)], parts: &[ExprId]) -> Option<Vec<bool>> {
        let near = self.groups.as_ref()?;
        let mut groups: SmallVec<[usize; 8]> = SmallVec::new();
        for (f, _) in standing.iter().filter(|s| s.1) {
            for p in f.places() {
                let g = near.group(self.local_of(p)?);
                if !groups.contains(&g) {
                    groups.push(g);
                }
            }
        }
        let mut found = vec![false; self.ck.body.exprs.len()];
        for &p in parts {
            near.name(self.ck, p, &|l| groups.contains(&near.group(l)), &mut found);
        }
        Some(found)
    }

    // ---------------------------------------------------------- conditions

    /// The condition `c` said of `what`.
    fn asked(&mut self, c: u32, what: &Linear) -> Option<Form> {
        let form = self.asked_set(c, what)?;
        let sums = self.sums_asked(c, what)?;
        if sums.is_empty() {
            return Some(form);
        }
        let set = self.ck.cx.hir.conds[c as usize].has_set().then_some(form);
        Some(Form::All(set.into_iter().chain(sums).collect()))
    }

    /// The condition `c`, on the fields of a value, said of the parts that
    /// `part` gives.
    fn fields_asked(&mut self, c: u32, part: impl Fn(&mut Self, &Named) -> Option<Linear>) -> Option<Form> {
        let sums = self.ck.cx.hir.conds[c as usize].sums.clone();
        let mut all = Vec::new();
        for c in &sums {
            let each = c.named.iter().map(|n| part(self, n)).collect::<Option<Vec<_>>>()?;
            let each = self.parted(c, each)?;
            all.push(self.said_of_all(c, &each, &[])?);
        }
        Some(Form::All(all))
    }

    /// What is known of the fields of the value of `e`, just computed, and of
    /// the value it is a part of, by the condition of the type of each.
    fn whole_says(&mut self, e: ExprId) {
        if !self.by_fields {
            return;
        }
        let own = self.ck.known_of.get(&e).copied().or_else(|| match self.ck.kind(e) {
            ExprKind::Call { func, .. } => self.ck.cx.hir.ret_conds.get(func).copied(),
            _ => self.ck.assigned_cond(e),
        });
        let own = own.filter(|c| self.ck.cx.hir.conds[*c as usize].subject == Subject::Fields);
        for (whole, c) in [own.map(|c| (e, c)), self.ck.whole_held(e)].into_iter().flatten() {
            if let Some(f) = self.fields_asked(c, |f, n| Some(f.part_or_new(whole, n))) {
                self.st.facts.add(&f);
            }
        }
    }

    /// What of it is a set of numbers.
    fn asked_set(&self, c: u32, what: &Linear) -> Option<Form> {
        let cond = &self.ck.cx.hir.conds[c as usize];
        self.said(&cond.form, cond.subject, what)
    }

    /// The other parts of it: `it % 2 == 0`.
    fn sums_asked(&mut self, c: u32, what: &Linear) -> Option<Vec<Form>> {
        let sums = self.ck.cx.hir.conds[c as usize].sums.clone();
        let mut said = |c: &Clause| {
            let each = self.parted(c, vec![what.clone(); c.named.len()])?;
            self.said_of_all(c, &each, &[])
        };
        sums.iter().map(&mut said).collect()
    }

    /// The value of `ask` was just computed; `v` is its number or count,
    /// where it is known. Gives the sum it is known by from here on, and
    /// whether it can meet the condition.
    fn settle(&mut self, ask: Ask, v: Option<Linear>) -> (Option<Linear>, bool) {
        let cond = &self.ck.cx.hir.conds[ask.cond as usize];
        let (subject, numeric, opaque) = (cond.subject, cond.numeric(), !cond.opaque.is_empty());
        let whole = self.ck.ty(ask.value);
        let ty = if matches!(subject, Subject::It | Subject::Float) { whole } else { Ty::Unit };
        // A value that is no sum of places is one of its own, with what a
        // call's result type says.
        let number = self.measured(whole);
        let what = v.or_else(|| number.then(|| self.unnamed(ask.value, ty)));
        let goal = match &what {
            _ if subject == Subject::Fields => self.fields_asked(ask.cond, |f, n| Some(f.part_or_new(ask.value, n))),
            Some(w) => self.asked(ask.cond, w),
            None => None,
        };
        // Code that no path reaches breaks nothing.
        let decided = !numeric || !self.st.live || goal.as_ref().is_some_and(|g| self.st.facts.prove(g).proved);
        let given = self.opaque.given.get(&ask.value).copied();
        let said = if opaque { self.opaque_asked(ask.cond, given, what.as_ref()) } else { Vec::new() };
        let known = !self.st.live || said.iter().all(|g| g.as_ref().is_some_and(|g| self.st.knows(g)));
        let proved = decided && known;
        if self.trying == 0 && self.reports() {
            self.listed = self.list(ask, goal.as_ref().filter(|_| numeric && self.st.live), &said, proved);
        }
        let never = !decided && goal.as_ref().is_some_and(|g| self.st.facts.refutes(g)) && self.may_run();
        if self.trying == 0 {
            self.refused |= never;
            if never {
                let rules = || "what is known here about its fields rules it out".to_string();
                let why = what.as_ref().map_or_else(rules, |what| self.known_of(ty, what, ask.cond));
                self.ck.never_meets(ask.value, ask.cond, &why);
            } else if !proved && opaque && !ask.written {
                self.ck.not_met(ask.value, ask.cond);
            } else if !proved {
                // Its check runs the predicates too, of which a call proves nothing.
                let left = self.left_to_callers(goal.as_ref().filter(|_| !opaque));
                let from = self.ck.body.exprs.len();
                self.ck.check_here(ask);
                self.wait_all(from, vec![(left, self.listed)]);
            } else if self.in_place && self.st.live {
                let from = self.ck.body.exprs.len();
                self.ck.check_here(ask);
                self.proved_from(from);
            }
        }
        // Checked once, it holds from here on.
        if !proved && !never {
            for g in goal.iter().filter(|_| !decided).chain(said.iter().flatten()) {
                self.st.learn(g);
            }
        }
        (what.filter(|_| !never), !never)
    }

    /// The count of the list `e` as it is now, or a place of its own for a
    /// `var` field of a class: what its type says, and nothing more.
    fn count_at(&mut self, e: ExprId) -> Option<Linear> {
        let at = self.count_of(e);
        let held = self.ck.held_cond(e).or_else(|| match self.ck.kind(e) {
            // So does what a call or a constant gives.
            ExprKind::Call { func, .. } => self.ck.cx.hir.ret_conds.get(func).copied(),
            _ => None,
        });
        at.or_else(|| held.map(|_| self.unnamed(e, self.ck.ty(e))))
    }

    /// Whether the list `e` is known to have an element.
    fn has_one(&mut self, e: ExprId) -> bool {
        let at = self.count_at(e);
        at.and_then(|at| Linear::constant(1).at_most(&at, 0)).is_some_and(|f| self.st.facts.prove(&f).proved)
    }

    /// The count of the collection `e`, a variable or a field, as it is now.
    fn count_of(&mut self, e: ExprId) -> Option<Linear> {
        let ty = self.ck.ty(e);
        match *self.ck.kind(e) {
            ExprKind::Local(l) => self.read(l, ty),
            ExprKind::Field { .. } | ExprKind::Call { .. } => {
                self.read_field(e, ty).or_else(|| self.read_element(e, ty))
            }
            _ => None,
        }
    }

    /// The call `e` changes a collection whose type has the condition `c`,
    /// and whose count moves as `how` says, `more` being the count of the
    /// argument: it still meets it, or this is an error, since a check
    /// would come after the change.
    fn keeps(&mut self, e: ExprId, c: u32, how: Option<&Counted>, more: Option<&Linear>) {
        let Some((r, func)) = receiver_of(self.ck, e) else { return };
        let before = matches!(how, Some(Counted::NoMore)).then(|| self.st.clone());
        let goal = how.and_then(|how| self.kept_after(r, c, how, more));
        let proved = !self.st.live || goal.as_ref().is_some_and(|g| self.st.facts.prove(g).proved);
        if self.reports() {
            let (_, facts, limit) = self.reasons(goal.as_ref());
            let cond = &self.ck.cx.hir.conds[c as usize];
            let entry = self.ck.entry("type", self.ck.range(e), &cond.name, cond.text.clone(), proved, facts);
            self.ck.tell(facts_report::Entry { limit, ..entry });
        }
        if let Some(before) = before {
            self.st = before;
        }
        if !proved {
            self.ck.may_break(e, func, r, c, true);
        }
    }

    /// What is to prove for the collection `r` to meet `c` after an
    /// operation that moves its count as `how` says.
    fn kept_after(&mut self, r: ExprId, c: u32, how: &Counted, more: Option<&Linear>) -> Option<Form> {
        let none = Linear::default();
        if let Counted::Zero = how {
            return self.asked(c, &none);
        }
        let at = self.count_at(r)?;
        let moved = |n: i128| at.plus(&Linear::constant(n));
        match how {
            Counted::By(n) => self.asked(c, &moved(*n)?),
            Counted::Within(lo, hi) => {
                let each: Option<Vec<_>> = (*lo..=*hi).map(|n| self.asked(c, &moved(n)?)).collect();
                each.map(Form::All)
            }
            // An empty list stays as it is.
            Counted::LastGone => Some(Form::Any(vec![at.at_most(&none, 0)?, self.asked(c, &moved(-1)?)?])),
            Counted::Plus => {
                // At least none are added.
                let more = more
                    .cloned()
                    .unwrap_or_else(|| Linear::place(self.place_typed(Key::Value(Unnamed::At(r)), self.ck.ty(r))));
                self.asked(c, &at.plus(&more)?)
            }
            Counted::NoMore => {
                let new = self.place_typed(Key::Value(Unnamed::At(r)), self.ck.ty(r));
                self.places[new].named = "the new count".into();
                let new = Linear::place(new);
                self.st.facts.add(&new.at_most(&at, 0)?);
                self.asked(c, &new)
            }
            Counted::Zero => None,
        }
    }

    /// The value of `e`, of the number type `ty` or the count of what it
    /// holds, as a place of its own.
    fn unnamed(&mut self, e: ExprId, ty: Ty) -> Linear {
        let count = !matches!(ty, Ty::Int(_)) && self.float(ty).is_none();
        let at = Linear::place(self.place_typed(Key::Value(Unnamed::At(e)), ty));
        let held = match self.ck.kind(e) {
            _ if self.ck.known_of.contains_key(&e) => self.ck.known_of.get(&e).copied(),
            ExprKind::Call { func, .. } => self.ck.cx.hir.ret_conds.get(func).copied(),
            _ => self.ck.assigned_cond(e),
        };
        if let Some(c) = held
            && matches!(self.ck.cx.hir.conds[c as usize].subject, Subject::Count | Subject::Bytes) == count
            && let Some(f) = self.asked(c, &at)
        {
            self.st.facts.add(&f);
        }
        at
    }

    // ----------------------------------------------------------- contracts

    /// What the function requires is a fact in its body.
    fn required(&mut self) {
        for c in self.ck.clauses(self.ck.func, false) {
            self.st.facts.now = c.range.start().into();
            if let Some(each) = self.parameters(&c, None, None)
                && let Some(calls) = self.calls_of(&c, |f, i| f.own_value(i?))
                && let Some(f) = self.said_of_all(&c, &each, &calls)
            {
                self.st.learn(&f);
            }
        }
    }

    /// What the `ensures` name with `old(...)` is a place of its own.
    fn on_entry(&mut self) {
        for c in self.ck.clauses(self.ck.func, true) {
            for n in c.named.iter().filter(|n| n.old) {
                let Some(i) = n.param.filter(|_| !self.olds.iter().any(|o| o.0.same(n))) else { continue };
                let l = self.ck.named_params()[i];
                let now = self.part(l, &[], n);
                let old = self.kept_as_old(l, n, now.as_ref());
                self.here(self.ck.cx.hir.funcs[self.ck.func.0 as usize].span);
                if let Some(f) = now.and_then(|now| old.equals(&now)) {
                    self.st.facts.add(&f);
                }
                self.olds.push((n.clone(), old));
            }
        }
    }

    /// A new place for what `l`, read as `now`, holds here, with what is
    /// known of it (32.5).
    fn kept_as_old(&mut self, l: LocalId, n: &Named, now: Option<&Linear>) -> Linear {
        let ty = parts::held_type(n);
        let float = self.float(ty).is_some();
        let count = !matches!(ty, Ty::Int(_)) && !n.asks.of_kind() && !float;
        let new = self.place_typed(Key::Old(l, count), ty);
        self.places[new].asks = n.asks;
        if let Some(now) = now {
            let place = now.terms[0].0;
            let part = self.places[place].key.path().is_some_and(|(_, path)| !path.is_empty());
            if part || matches!(self.places[place].key, Key::Element(..)) {
                self.places[new].named = self.shown_place(place);
            }
            let at = self.st.facts.now;
            for f in self.st.facts.list.clone() {
                if f.names(place) || float && f.names(place + 1) {
                    self.st.facts.now = f.at;
                    let kept = f.renamed(place, new);
                    self.st.facts.add(&if float { kept.renamed(place + 1, new + 1) } else { kept });
                }
            }
            self.st.facts.now = at;
        }
        Linear::place(new)
    }

    /// Before a call of `func`, which has an `ensures`: what each place
    /// given `inout` holds is kept, where a clause or another argument
    /// names it, and the arguments `v` are said of what is kept.
    fn before(&mut self, func: FuncId, args: &[(usize, ExprId)], v: &mut [Option<Linear>]) -> Vec<(Named, Linear)> {
        let clauses = self.ck.clauses(func, true);
        let mut out = Vec::new();
        for (k, &(i, a)) in args.iter().enumerate() {
            if !self.ck.takes_inout(func, i) {
                continue;
            }
            let Some((l, _)) = self.path_at(a) else { continue };
            let mut said: Vec<Named> = Vec::new();
            for n in clauses.iter().flat_map(|c| &c.named).filter(|n| n.old && n.param == Some(i)) {
                if !said.iter().any(|s| s.same(n)) {
                    said.push(n.clone());
                }
            }
            let ty = self.ck.ty(a);
            let count = self.has_count(ty);
            let whole = Named {
                param: Some(i),
                path: Vec::new(),
                asks: if count { Asks::Count } else { Asks::Itself },
                old: true,
                part: None,
                ty: if count { Ty::INT } else { ty },
                name: String::new(),
            };
            if self.measured(ty) && !said.iter().any(|s| s.same(&whole)) {
                said.push(whole.clone());
            }
            for n in said {
                let Some(now) = self.part_in(a, &n) else { continue };
                let place = now.terms[0].0;
                let given = |(j, v): (usize, &Option<Linear>)| {
                    j != k && v.as_ref().is_some_and(|v| v.terms.iter().any(|t| t.0 == place))
                };
                // Unless a clause names it, only for another argument.
                if n == whole && !v.iter().enumerate().any(given) {
                    continue;
                }
                let old = self.kept_as_old(l, &n, Some(&now));
                for v in v.iter_mut().flatten() {
                    let by = v.terms.iter().find(|t| t.0 == place).map(|t| t.1);
                    let moved = by.and_then(|c| v.plus(&old.minus(&now)?.times(c.into())?));
                    *v = moved.unwrap_or_else(|| v.clone());
                }
                out.push((n, old));
            }
        }
        out
    }

    /// What the clause `c` of `func` names, given what each name holds
    /// before it is divided.
    pub(super) fn parted(&mut self, c: &Clause, each: Vec<Linear>) -> Option<Vec<Linear>> {
        if each.len() != c.named.len() {
            return None;
        }
        let mut out = Vec::new();
        for (v, n) in each.into_iter().zip(&c.named) {
            out.push(match n.part {
                None => v,
                Some((op, by)) => self.divided(v, by.into(), op, n.ty)?,
            });
        }
        for s in &c.sums {
            let first = first_sum(c.named.len());
            let mut sum = Linear::constant(s.sum.k);
            for &(p, by) in &s.sum.terms {
                let at = if p < first { p } else { p - first + c.named.len() };
                sum = sum.plus(&out[at].times(by.into())?)?;
            }
            out.push(self.divided(sum, s.by.into(), s.op, Ty::INT)?);
        }
        Some(out)
    }

    /// What a clause of the function names, read in its body, which gives
    /// `result`, the value of `e`.
    fn parameters(&mut self, c: &Clause, result: Option<&Linear>, e: Option<ExprId>) -> Option<Vec<Linear>> {
        let mut each = Vec::new();
        for n in &c.named {
            each.push(match n.param {
                None if n.path.is_empty() && !n.asks.of_kind() => result?.clone(),
                None => self.part_or_new(e?, n),
                Some(_) if n.old => self.olds.iter().find(|o| o.0.same(n))?.1.clone(),
                Some(i) => self.part(self.ck.named_params()[i], &[], n)?,
            });
        }
        self.parted(c, each)
    }

    /// The statement `at`, before a call whose arguments are computed: the
    /// clauses the callee requires are proved, refused or checked here.
    fn pledged(&mut self, at: ExprId, pledge: &Pledge) {
        let (mut unproved, mut left, mut sure) = (Vec::new(), Vec::new(), true);
        for c in self.ck.clauses(pledge.func, pledge.ensures()) {
            let mut each = Vec::new();
            for n in &c.named {
                let Some(i) = n.param else {
                    let Some(l) = pledge.gave.flatten() else { return };
                    each.extend(self.part(l, &[], n));
                    continue;
                };
                if let Some(at) = pledge.places[i] {
                    each.push(self.part_or_new(at, n));
                    continue;
                }
                let Some((l, value)) = pledge.args[i] else { return };
                if !n.path.is_empty() || n.asks.of_kind() {
                    each.extend(self.part(l, &[], n));
                    continue;
                }
                let ty = self.ck.body.locals[l.0 as usize].ty;
                if self.measured(ty) && is_temp(self.ck, l) && !self.temps.contains_key(&l) {
                    let v = self.unnamed(value, ty);
                    let stamps = self.stamps_of(&v);
                    self.temps.insert(l, (v, stamps));
                }
                each.extend(self.read(l, ty));
            }
            let each = self.parted(&c, each);
            if !c.calls.is_empty() && !c.ensures {
                self.pledged_opaque(&c, pledge, each);
                continue;
            }
            let calls = self.calls_of(&c, |f, i| f.pledged_value(pledge, i));
            let goal = each.as_ref().zip(calls).and_then(|(each, calls)| self.said_of_all(&c, each, &calls));
            let label = if c.ensures { format!("ensures {}", c.text) } else { String::new() };
            let open = self.left_to_callers(goal.as_ref());
            if !self.settled(&c, pledge.func, goal, &each.unwrap_or_default(), pledge.call, &label) {
                unproved.push(c);
                left.push((open, self.listed));
                sure &= self.sure;
            }
        }
        if self.trying == 0 && !unproved.is_empty() {
            let from = self.ck.body.exprs.len();
            self.ck.check_pledge(at, &unproved, pledge);
            self.wait_all(from, left);
            if sure {
                self.proved_from(from);
            }
        }
        if self.trying == 0 {
            self.ck.pledges.remove(&at);
        }
    }

    /// `e` was computed and is what the function gives: it meets what the
    /// function ensures.
    fn ensured(&mut self, e: ExprId, tmp: Option<LocalId>, v: Option<Linear>) -> Option<Linear> {
        let ty = self.ck.ty(e);
        let numeric = self.measured(ty);
        let what = if numeric { Some(v.unwrap_or_else(|| self.unnamed(e, ty))) } else { None };
        // The end of a body that no path reaches keeps every word.
        let reached = self.st.live || tmp.is_some();
        let unproved = if reached { self.unproved(what.as_ref(), Some(e), self.ck.end_range(e)) } else { Vec::new() };
        if self.trying == 0 && !unproved.is_empty() {
            let from = self.ck.body.exprs.len();
            self.ck.check_ensured(e, tmp, &unproved);
            if self.sure {
                self.proved_from(from);
            }
        }
        if self.trying == 0 {
            self.ck.ends.remove(&e);
        }
        what
    }

    /// The clauses the function ensures that need a check where it ends at
    /// `range`, giving `result`, the value of `e`; `sure` when all of them
    /// are proved.
    fn unproved(&mut self, result: Option<&Linear>, e: Option<ExprId>, range: dovy_syntax::TextRange) -> Vec<Clause> {
        let given = e.and_then(|e| self.opaque.given.get(&e).copied());
        let (mut out, mut sure) = (Vec::new(), true);
        for c in self.ck.clauses(self.ck.func, true) {
            let each = self.parameters(&c, result, e);
            let calls = self.calls_of(&c, |f, i| i.map_or(given, |i| f.own_value(i)));
            let goal = each.as_ref().zip(calls).and_then(|(each, calls)| self.said_of_all(&c, each, &calls));
            let label = format!("ensures {}", c.text);
            if !self.settled(&c, self.ck.func, goal, &each.unwrap_or_default(), range, &label) {
                out.push(c);
                sure &= self.sure;
            }
        }
        self.sure = sure;
        out
    }

    /// The `?` at `e` may end the function, which keeps its word there.
    /// What is learned of that end is not known after it.
    fn early(&mut self, e: ExprId) {
        let after = self.st.clone();
        let unproved = if self.st.live { self.unproved(None, None, self.ck.range(e)) } else { Vec::new() };
        self.go_to(after);
        if self.trying == 0 {
            if !unproved.is_empty() {
                let from = self.ck.body.exprs.len();
                self.ck.check_early(e, &unproved);
                if self.sure {
                    self.proved_from(from);
                }
            }
            self.ck.tries.remove(&e);
        }
    }

    /// Whether the code here may run, for all that is known: nothing is
    /// disproved where facts contradict each other, also those that say
    /// nothing of it (32.8).
    fn may_run(&self) -> bool {
        self.refused || !self.st.facts.contradict()
    }

    /// Whether the clause `c`, which says `goal` here, needs no check: it
    /// is proved, or it cannot hold and that is said. It is a fact after.
    /// One proved of a value changed in place gets a check (`in_place`).
    fn settled(
        &mut self,
        c: &Clause,
        func: FuncId,
        goal: Option<Form>,
        each: &[Linear],
        range: dovy_syntax::TextRange,
        label: &str,
    ) -> bool {
        let opaque = goal.as_ref().filter(|g| is_opaque(g));
        // Code that no path reaches breaks nothing.
        let dead = !self.st.live;
        let proved = dead || goal.as_ref().is_some_and(|g| self.st.knows(g));
        if self.trying == 0 && self.reports() {
            let (proved, facts, limit) = match opaque {
                _ if dead => (true, Vec::new(), ""),
                Some(g) => (proved, self.said_of(g), ""),
                None => self.reasons(goal.as_ref()),
            };
            let kind = if label.is_empty() { "requires" } else { "ensures" };
            let entry = self.ck.entry(kind, range, "", c.text.clone(), proved, facts);
            self.listed = self.ck.tell(facts_report::Entry { label: label.to_string(), limit, ..entry });
        }
        self.sure = proved;
        if proved {
            return dead || !self.in_place;
        }
        if goal.as_ref().is_some_and(|g| self.st.refutes(g)) && self.may_run() {
            if self.trying == 0 {
                self.refused = true;
                self.never_holds(c, func, each, range);
            }
            return true;
        }
        if let Some(g) = goal {
            self.st.learn(&g);
        }
        false
    }

    /// Reports a clause that cannot hold, with what is known of its places.
    fn never_holds(&mut self, c: &Clause, func: FuncId, each: &[Linear], range: dovy_syntax::TextRange) {
        let known = |(n, v): (&Named, &Linear)| {
            if let Some(t) = n.float() {
                return Self::shown_float(v, t).map(|x| format!("`{}` is {x}", n.name));
            }
            if n.asks.yes_or_no() {
                let set = self.known_set(Set::between(0, 1), v);
                let (lo, hi) = set.ends()?;
                let word = &self.ck.words_of(n.asks)[usize::from(lo == 0)];
                return (lo == hi).then(|| format!("`{}` is {word}", n.name));
            }
            if let Some((adt, count)) = self.variants(n.ty).filter(|_| n.asks == Asks::Variant) {
                let (lo, hi) = self.known_set(Set::between(0, count as i128 - 1), v).ends()?;
                let name = &self.ck.cx.hir.adt(adt).variants.get(usize::try_from(lo).ok()?)?.name;
                return (lo == hi).then(|| format!("`{}` is `{name}`", n.name));
            }
            let set = self.known_set(Set::all(), v);
            let (lo, hi) = set.ends()?;
            (set.0.len() == 1 && set != Set::all()).then(|| format!("`{}` is {}", n.name, span_text(lo, hi)))
        };
        let known: Vec<String> = c.named.iter().zip(each).filter_map(known).collect();
        let why = if known.is_empty() { "what is known here rules it out".into() } else { known.join(", ") };
        let (word, help) = if c.ensures {
            let gives = c.named.iter().any(|n| n.param.is_none());
            let help = "give a result that meets the clause, or change the clause";
            ("ensures", if gives { help } else { "meet the clause before the function ends here, or change it" })
        } else {
            ("requires", "test the values before the call, or pass others")
        };
        let name = self.ck.short_name(func);
        let what = format!("`{name}` {word} `{}`, which never holds here: {why}", c.text);
        self.ck.error_help(range, what, help);
    }

    /// The result of the call `e`, with what the callee ensures of it.
    fn promised(
        &mut self,
        e: ExprId,
        func: FuncId,
        args: &[(usize, ExprId)],
        v: &[Option<Linear>],
        olds: &[(Named, Linear)],
        given: &[(Named, Linear, Stamps)],
    ) -> Option<Linear> {
        let ty = self.ck.ty(e);
        let numeric = self.measured(ty);
        let result = numeric.then(|| self.unnamed(e, ty));
        self.note_value(e);
        let gave = self.opaque.given.get(&e).copied();
        for c in self.ck.clauses(func, true) {
            let mut each = Vec::new();
            for n in &c.named {
                let found = match n.param {
                    None if n.path.is_empty() && !n.asks.of_kind() => result.clone(),
                    None => Some(self.part_or_new(e, n)),
                    Some(_) if n.old => olds.iter().find(|o| o.0.same(n)).map(|o| o.1.clone()),
                    // An `inout` parameter is what its place holds now.
                    Some(i) => args.iter().position(|a| a.0 == i).and_then(|k| {
                        let inout = self.ck.takes_inout(func, i);
                        if inout || !n.path.is_empty() || n.asks.of_kind() {
                            return self.field_after(args[k].1, n, inout, given);
                        }
                        v[k].clone()
                    }),
                };
                // An argument that is no place: a place no fact names.
                let blank = |f: &mut Self| {
                    let p = f.place_typed(Key::Value(Unnamed::At(e)), parts::held_type(n));
                    f.places[p].asks = n.asks;
                    Linear::place(p)
                };
                each.push(match found {
                    Some(v) => v,
                    None => blank(self),
                });
            }
            let value = |f: &mut Self, i: Option<usize>| match i {
                Some(i) => {
                    let a = args.iter().find(|a| a.0 == i)?.1;
                    // An `inout` parameter is what its place holds now.
                    if f.ck.takes_inout(func, i) { f.value_at(a) } else { f.opaque.given.get(&a).copied() }
                }
                None => gave,
            };
            if let Some(calls) = self.calls_of(&c, value)
                && let Some(f) = self.parted(&c, each).and_then(|each| self.said_of_all(&c, &each, &calls))
            {
                self.st.learn(&f);
            }
        }
        result
    }

    // ------------------------------------------------------------- listing

    /// The entry of `ask` in `dovy check --facts` (32.12).
    fn list(&mut self, ask: Ask, goal: Option<&Form>, said: &[Option<Form>], proved: bool) -> Listed {
        let (_, mut facts, limit) = self.reasons(goal);
        facts.extend(said.iter().flatten().flat_map(|g| self.said_of(g)));
        let cond = &self.ck.cx.hir.conds[ask.cond as usize];
        let entry = self.ck.entry("type", self.ck.range(ask.value), &cond.name, cond.text.clone(), proved, facts);
        // A test names the arguments of a type that has some.
        let held = if proved || self.ck.cx.hir.has_params(cond.ty) { Held::Unknown } else { self.held_as(ask.value) };
        self.ck.tell(facts_report::Entry { limit, held, ..entry })
    }

    /// How a test of the value `e` is remembered.
    fn held_as(&self, e: ExprId) -> Held {
        let Some((l, path)) = field_of(self.ck, e).filter(|f| self.is_place(f.0)) else { return Held::Loose };
        let body = &self.ck.body;
        if !path.is_empty() || body.locals[l.0 as usize].mutable {
            return Held::Place;
        }
        if body.params.contains(&l) {
            let is_free = matches!(self.ck.cx.hir.funcs[self.ck.func.0 as usize].kind, crate::FuncKind::Free);
            return if is_free { Held::Parameter } else { Held::Place };
        }
        let given = body.exprs.iter().find_map(|x| match &x.kind {
            ExprKind::Block { stmts, .. } => stmts.iter().find_map(|s| match s {
                Stmt::Let { local, init: Some(v) } if *local == l => Some(*v),
                _ => None,
            }),
            _ => None,
        });
        given.map_or(Held::Place, |v| Held::Let(self.ck.range(v).start().into()))
    }

    /// Whether `goal` is proved, with the facts of the proof, or those
    /// that are known where there is none, and where each was learned; then
    /// the limit that stopped the proof, empty when none did.
    fn reasons(&self, goal: Option<&Form>) -> (bool, Vec<(String, u32)>, &'static str) {
        let facts = &self.st.facts;
        let proof = goal.map(|g| facts.prove_or_limit(g));
        let limit = proof.as_ref().map_or("", |p| p.limit);
        let proof = proof.filter(|p| p.proved);
        let shown: Vec<&Rc<Fact>> = match (&proof, goal) {
            (Some(p), _) => p.used.iter().map(|&n| &facts.list[n]).collect(),
            (None, Some(g)) => {
                let named = g.places();
                facts.list.iter().filter(|f| f.places().iter().any(|p| named.contains(p))).collect()
            }
            (None, None) => Vec::new(),
        };
        (proof.is_some(), self.in_words(shown), limit)
    }

    /// Keeps what is known of the variable or the field `e` where it is
    /// read, its value being `v`. Code read twice keeps what holds both
    /// times.
    fn note_known(&mut self, e: ExprId, v: Option<&Linear>) {
        if !matches!(self.ck.kind(e), ExprKind::Local(_) | ExprKind::Field { .. }) {
            return;
        }
        let Some(&[(p, 1)]) = v.map(|v| v.terms.as_slice()) else { return };
        // A float is a rank from above and one from below.
        let is_float = self.float(self.ck.ty(e)).is_some();
        let named = |q: &usize| *q == p || is_float && *q == p + 1;
        let shown = self.st.facts.list.iter().filter(|f| f.places().iter().any(named)).collect();
        let mut facts = self.in_words(shown);
        // What has no name is text of the program, which may move.
        facts.retain(|f| !f.0.contains('\u{1}'));
        let range = self.ck.range(e);
        let known = self.known.as_mut().unwrap();
        match known.iter_mut().find(|k| k.range == range) {
            Some(k) => k.facts.retain(|f| facts.contains(f)),
            None => known.push(crate::Known { range, facts }),
        }
    }

    /// `shown` in words, each with where it was learned.
    fn in_words(&self, shown: Vec<&Rc<Fact>>) -> Vec<(String, u32)> {
        let mut said: Vec<(String, u32)> = Vec::new();
        let mut from = shown.into_iter().filter(|f| f.at != BY_TYPE && !self.is_decided(&f.form)).peekable();
        while let Some(f) = from.next() {
            // `a <= b` and `b <= a`, learned together, are `a == b`.
            let same = match (&f.form, from.peek().map(|g| &g.form)) {
                (Form::One(a), Some(Form::One(b)))
                    if from.peek().is_some_and(|g| g.at == f.at)
                        && opposite(a, b)
                        && (a.terms.len() > 1 || !self.is_yes_or_no(&f.form)) =>
                {
                    Some(self.shown_line(a, "==", 0))
                }
                _ => None,
            };
            if same.is_some() {
                from.next();
            }
            let line = (same.unwrap_or_else(|| self.shown(&f.form)), f.at);
            // Two floats that are equal are so from above and from below.
            if !said.contains(&line) {
                said.push(line);
            }
        }
        said
    }

    pub(super) fn shown(&self, f: &Form) -> String {
        let part = |p: &Form, inside_and: bool| match p {
            Form::Any(parts) if inside_and && parts.len() > 1 && !leaves_one(parts) => format!("({})", self.shown(p)),
            _ => self.shown(p),
        };
        // `c <= 1 and 1 <= c` of the number of a variant is `c is Green`.
        if let Form::All(parts) = f
            && let [Form::One(i), Form::One(j), rest @ ..] = parts.as_slice()
            && self.is_of_variant(i)
            && opposite(i, j)
        {
            let first = self.shown_line(i, "==", 0);
            return match rest {
                [] => first,
                [one] => format!("{first} and {}", part(one, true)),
                _ => format!("{first} and {}", self.shown(&Form::All(rest.to_vec()))),
            };
        }
        let all = |parts: &[Form], by: &str| parts.iter().map(|p| part(p, by == " and ")).collect::<Vec<_>>().join(by);
        match f {
            Form::One(i) if i.terms.iter().any(|t| t.0 >= CALLED) => self.shown_call(i),
            Form::One(i) if self.is_yes_or_no(f) && (i.terms.len() == 1 || self.follows(i).is_some()) => {
                self.shown_yes_or_no(i)
            }
            Form::One(i) if i.k.number() == Some(-1) && i.terms.iter().any(|t| t.1 > 0) && i.terms.len() > 1 => {
                self.shown_line(i, "<", 1)
            }
            Form::One(i) => self.shown_line(i, "<=", 0),
            Form::All(parts) => all(parts, " and "),
            Form::Any(parts) => match parts.as_slice() {
                [Form::One(i), Form::One(j)] if leaves_one(parts) => {
                    self.shown_line(if i.terms.first().is_some_and(|t| t.1 > 0) { i } else { j }, "!=", 1)
                }
                // The number below that of every variant is none.
                _ if parts.iter().any(|p| self.is_no_variant(p)) => {
                    let rest: Vec<Form> = parts.iter().filter(|p| !self.is_no_variant(p)).cloned().collect();
                    all(&rest, " or ")
                }
                _ => all(parts, " or "),
            },
        }
    }

    /// `i` as it would be written: what is added on the left, what is
    /// taken away on the right, and the number, `more` added, where it is
    /// not negative.
    fn shown_line(&self, i: &Ineq, op: &str, more: i128) -> String {
        if let Some(text) = self.shown_bound(i).or_else(|| self.shown_variant(i, op)) {
            return text;
        }
        let k = i.k.number().unwrap_or(0) + more;
        let side = |sign: i64| -> Vec<(usize, i64)> {
            i.terms.iter().filter(|t| t.1.signum() == sign).map(|t| (t.0, t.1.abs())).collect()
        };
        let (mut left, mut right) = ((side(1), 0), (side(-1), 0));
        if left.0.is_empty() || (k < 0 && !right.0.is_empty()) {
            left.1 = -k;
        } else {
            right.1 = k;
        }
        if left.0.is_empty() && op != "<" && op != "<=" {
            std::mem::swap(&mut left, &mut right);
        }
        format!("{} {op} {}", self.shown_sum(&left.0, left.1), self.shown_sum(&right.0, right.1))
    }

    fn shown_sum(&self, terms: &[(usize, i64)], k: i128) -> String {
        let mut out = String::new();
        // What is added first: `hi - lo`.
        for &(p, c) in terms.iter().filter(|t| t.1 > 0).chain(terms.iter().filter(|t| t.1 < 0)) {
            let name = self.shown_place(p);
            out += match (out.is_empty(), c < 0) {
                (true, false) => "",
                (true, true) => "-",
                (false, false) => " + ",
                (false, true) => " - ",
            };
            out += &if c.abs() == 1 {
                name
            } else if name.contains(' ') {
                format!("{} * ({name})", c.abs())
            } else {
                format!("{} * {name}", c.abs())
            };
        }
        match k {
            _ if out.is_empty() => k.to_string(),
            0 => out,
            _ if k < 0 => format!("{out} - {}", -k),
            _ => format!("{out} + {k}"),
        }
    }

    /// A field, as it was first written.
    fn field_text(&self, p: usize) -> String {
        self.places[p].seen.map_or_else(String::new, |e| facts_report::text_at(self.ck.range(e)))
    }

    /// The member that is the count of a value of the type `ty`.
    fn count_name(&self, ty: Ty) -> &'static str {
        let ty = self.ck.cx.hir.inner(ty).unwrap_or(ty);
        if ty == Ty::Str { "byteCount" } else { "count" }
    }

    fn shown_place(&self, p: usize) -> String {
        let of = |a: &Linear, op: &str, k: i64| {
            let a = match a.terms.as_slice() {
                [(_, 1)] if a.k == 0 => self.shown_sum(&a.terms, 0),
                _ => format!("({})", self.shown_sum(&a.terms, a.k)),
            };
            format!("{a} {op} {k}")
        };
        match &self.places[p].key {
            Key::Local(l) => self.ck.body.locals[l.0 as usize].name.clone(),
            Key::Null(l, path) | Key::Flag(l, path) | Key::Variant(l, path) | Key::Is(l, path, _)
                if path.is_empty() =>
            {
                self.ck.body.locals[l.0 as usize].name.clone()
            }
            Key::Null(..) | Key::Flag(..) | Key::Variant(..) | Key::Is(..) | Key::Said(..) => {
                self.places[p].named.clone()
            }
            Key::Low(..) => self.shown_place(p - 1),
            Key::Count(l) => {
                let local = &self.ck.body.locals[l.0 as usize];
                format!("{}.{}", local.name, self.count_name(local.ty))
            }
            Key::Field(..) | Key::FieldCount(..) if self.places[p].seen.is_none() => self.places[p].named.clone(),
            Key::Field(..) => self.field_text(p),
            Key::FieldCount(..) => {
                let ty = self.places[p].seen.map_or(Ty::Unit, |e| self.ck.ty(e));
                format!("{}.{}", self.field_text(p), self.count_name(ty))
            }
            Key::Element(..) => format!("{}.count", self.field_text(p)),
            Key::Quotient(a, _, k) => of(a, "/", *k),
            Key::Remainder(a, _, k) => of(a, "%", *k),
            Key::Old(l, count) => {
                let local = &self.ck.body.locals[l.0 as usize];
                match self.places[p].named.as_str() {
                    "" if *count => format!("old({}.{})", local.name, self.count_name(local.ty)),
                    "" => format!("old({})", local.name),
                    field => format!("old({field})"),
                }
            }
            Key::Value(Unnamed::Start) => "the start".into(),
            Key::Value(Unnamed::End) => "the end".into(),
            Key::Value(Unnamed::At(_)) if !self.places[p].named.is_empty() => self.places[p].named.clone(),
            Key::Value(Unnamed::At(e)) => {
                let text = facts_report::text_at(self.ck.range(*e));
                if self.is_list(self.ck.ty(*e)) { format!("{text}.count") } else { text }
            }
        }
    }

    /// The numbers of `all` that the facts about `what` alone leave it.
    fn known_set(&self, all: Set, what: &Linear) -> Set {
        match (what.terms.as_slice(), what.k) {
            ([], n) => Set::between(n, n),
            (&[(p, 1)], 0) => self.st.facts.list.iter().filter_map(|f| span(f, p)).fold(all, |s, f| s.intersect(&f)),
            _ => all,
        }
    }

    /// What a message says is known of `what`, which cannot meet `c`.
    fn known_of(&self, ty: Ty, what: &Linear, c: u32) -> String {
        let cond = &self.ck.cx.hir.conds[c as usize];
        if let Some(t) = self.float(ty) {
            return match Self::shown_float(what, t) {
                Some(x) => format!("it is {x}"),
                None => "what is known here about it rules it out".into(),
            };
        }
        let all = match ty {
            Ty::Int(t) => Set::between(t.min(), t.max()),
            _ => Set::between(0, MOST),
        };
        let known = self.known_set(all, what);
        let name = match cond.subject {
            Subject::It | Subject::Float | Subject::Fields => "it",
            Subject::Count => "its count",
            Subject::Bytes => "its byteCount",
        };
        let is_one = matches!(known.0.as_slice(), [(a, b)] if a == b);
        if !known.intersect(&cond.set).is_empty() && !is_one {
            return format!("what is known here about {name} rules it out");
        }
        // Each interval the value can lie in: `0`, `from 1 to 9`, `at least 3`.
        let spans: Vec<String> = known.0.iter().map(|&(lo, hi)| span_text(lo, hi)).collect();
        format!("{name} is {}", spans.join(" or "))
    }
}

/// Whether one or the other of `parts` is every number but one:
/// `x <= 2 or 4 <= x`.
fn leaves_one(parts: &[Form]) -> bool {
    let [Form::One(i), Form::One(j)] = parts else { return false };
    i.k.number().zip(j.k.number()).is_some_and(|(a, b)| a.checked_add(b) == Some(-2))
        && i.terms.len() == j.terms.len()
        && i.terms.iter().zip(&j.terms).all(|(a, b)| a.0 == b.0 && a.1.checked_neg() == Some(b.1))
}
