// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The proof procedure of chapter 32.9: whether a condition on integers
//! follows from the facts in force. It knows nothing of the program: a
//! place is a number, given in the order places first appear, and a fact
//! is a `Form` over places. The steps, their order and their limits are
//! those of the chapter, and of `src/compiler/src/hir/prove.dovy`, so that
//! both compilers prove the same programs.

// The editor checks on a thread of its own, which takes the facts with it.
use std::sync::Arc as Rc;

use smallvec::SmallVec;

use super::opaque::CALLED;

/// The limits of a query (32.9, 9).
pub(crate) const MOST_PLACES: usize = 12;
pub(crate) const MOST_CASES: usize = 8;
pub(crate) const MOST_INEQS: usize = 64;
/// A coefficient is below 2^31 in size.
const COEFF_END: i64 = 1 << 31;

/// An exact integer, `hi * 2^32 + lo`. A constant is below 2^100 and a
/// coefficient below 2^31, so the sum of two products an elimination
/// makes is below 2^132: more than an `i128` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Exact {
    hi: i128,
    lo: u32,
}

impl Exact {
    pub(crate) fn new(n: i128) -> Exact {
        Exact { hi: n >> 32, lo: n as u32 }
    }

    fn plus(self, o: Exact) -> Exact {
        let lo = u64::from(self.lo) + u64::from(o.lo);
        Exact { hi: self.hi + o.hi + i128::from(lo >> 32), lo: lo as u32 }
    }

    /// By a number of 0..2^31.
    fn times(self, n: i64) -> Exact {
        let lo = u64::from(self.lo) * n as u64;
        Exact { hi: self.hi * i128::from(n) + i128::from(lo >> 32), lo: lo as u32 }
    }

    fn negated(self) -> Exact {
        // -(hi * 2^32 + lo) is (-hi - 1) * 2^32 + (2^32 - lo).
        match self.lo {
            0 => Exact { hi: -self.hi, lo: 0 },
            lo => Exact { hi: -self.hi - 1, lo: lo.wrapping_neg() },
        }
    }

    /// Divided by `n > 0`, rounded down.
    fn over(self, n: i64) -> Exact {
        let n = i128::from(n);
        let rest = (self.hi.rem_euclid(n) << 32) + i128::from(self.lo);
        // `rest` is below n * 2^32, so its quotient fits the low part.
        Exact { hi: self.hi.div_euclid(n), lo: (rest / n) as u32 }
    }

    /// The number itself, when it is one a fact holds.
    pub(crate) fn number(self) -> Option<i128> {
        self.in_bounds().then(|| (self.hi << 32) + i128::from(self.lo))
    }

    fn is_negative(self) -> bool {
        self.hi < 0
    }

    /// Below 2^100 in size.
    fn in_bounds(self) -> bool {
        let end = Exact { hi: 1 << 68, lo: 0 };
        self < end && self > end.negated()
    }
}

/// Places by their numbers, each with its coefficient. Nearly all sums have
/// one or two, held in place.
pub(crate) type Terms = SmallVec<[(usize, i64); 2]>;

/// The places a condition names, each once: a few, held in place.
pub(crate) type Places = SmallVec<[usize; 8]>;

/// Positions of facts: those of one query are few.
type Positions = SmallVec<[usize; 16]>;

/// `c1*p1 + ... + cn*pn <= k`, the places in order and no coefficient
/// zero. With no place left it says `0 <= k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ineq {
    pub terms: Terms,
    pub k: Exact,
}

impl Ineq {
    /// Whether it is `0 <= k` with a negative `k`: it never holds.
    fn is_false(&self) -> bool {
        self.terms.is_empty() && self.k.is_negative()
    }

    fn is_true(&self) -> bool {
        self.terms.is_empty() && !self.k.is_negative()
    }

    /// Divided by the greatest common divisor of the coefficients.
    fn normal(&self) -> Ineq {
        let g = self.terms.iter().fold(0, |g, &(_, c)| gcd(c.abs(), g));
        if g <= 1 {
            return self.clone();
        }
        Ineq { terms: self.terms.iter().map(|&(p, c)| (p, c / g)).collect(), k: self.k.over(g) }
    }

    /// Whether the numbers of a normal form are ones the procedure holds.
    fn in_bounds(&self) -> bool {
        self.terms.iter().all(|&(_, c)| -COEFF_END < c && c < COEFF_END) && self.k.in_bounds()
    }

    /// Its contrary: the sum is at least `k + 1`.
    fn contrary(&self) -> Ineq {
        Ineq { terms: self.terms.iter().map(|&(p, c)| (p, -c)).collect(), k: self.k.negated().plus(Exact::new(-1)) }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    x
}

/// A condition: inequalities joined by `and` and `or`. `x == y` is an
/// `All` of `<=` and then `>=`; `x != y` an `Any` of `<` and then `>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Form {
    One(Ineq),
    All(Vec<Form>),
    Any(Vec<Form>),
}

impl Form {
    pub(crate) fn contrary(&self) -> Form {
        match self {
            Form::One(i) => Form::One(i.contrary()),
            Form::All(parts) => Form::Any(parts.iter().map(Form::contrary).collect()),
            Form::Any(parts) => Form::All(parts.iter().map(Form::contrary).collect()),
        }
    }

    pub(crate) fn names(&self, place: usize) -> bool {
        match self {
            Form::One(i) => i.terms.iter().any(|t| t.0 == place),
            Form::All(parts) | Form::Any(parts) => parts.iter().any(|p| p.names(place)),
        }
    }

    /// The places it names, each once.
    pub(crate) fn places(&self) -> Places {
        let mut out = Places::new();
        self.places_into(&mut out);
        out
    }

    /// Adds to `out` the places it names that are not there.
    fn places_into(&self, out: &mut Places) {
        match self {
            Form::One(i) => {
                for &(p, _) in &i.terms {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
            Form::All(parts) | Form::Any(parts) => parts.iter().for_each(|p| p.places_into(out)),
        }
    }

    /// What it says once `place` holds its old value plus `by`, when the
    /// numbers stay ones a fact holds.
    fn shifted(&self, place: usize, by: i128) -> Option<Form> {
        let all = |parts: &[Form]| parts.iter().map(|p| p.shifted(place, by)).collect::<Option<Vec<_>>>();
        Some(match self {
            Form::One(i) => {
                let c = i.terms.iter().find(|t| t.0 == place).map_or(0, |t| t.1);
                let k = i.k.plus(Exact::new(by.checked_mul(c.into())?));
                k.in_bounds().then(|| Form::One(Ineq { terms: i.terms.clone(), k }))?
            }
            Form::All(parts) => Form::All(all(parts)?),
            Form::Any(parts) => Form::Any(all(parts)?),
        })
    }

    /// In normal form: what always holds is an `All` of nothing, and with
    /// `drop`, so is an inequality whose numbers pass the bounds. An `or`
    /// loses the cases that never hold with `drop`, and says nothing when
    /// one always does.
    pub(crate) fn normal(&self, drop: bool) -> Form {
        let one = |mut out: Vec<Form>, join: fn(Vec<Form>) -> Form| {
            if out.len() == 1 { out.remove(0) } else { join(out) }
        };
        match self {
            Form::One(i) => {
                let n = i.normal();
                if n.is_true() || (drop && !n.in_bounds()) { Form::All(Vec::new()) } else { Form::One(n) }
            }
            Form::All(parts) => {
                let mut out = Vec::new();
                for p in parts {
                    match p.normal(drop) {
                        Form::All(inner) => out.extend(inner),
                        other => out.push(other),
                    }
                }
                one(out, Form::All)
            }
            Form::Any(parts) => {
                let mut out = Vec::new();
                for p in parts {
                    match p.normal(drop) {
                        Form::Any(inner) => out.extend(inner),
                        Form::All(all) if drop && all.is_empty() && p.always() => return Form::All(all),
                        other => out.push(other),
                    }
                }
                let never = |f: &Form| matches!(f, Form::One(i) if i.is_false());
                if drop && !out.iter().all(never) {
                    out.retain(|f| !never(f));
                }
                one(out, Form::Any)
            }
        }
    }

    /// Whether it holds whatever the places are.
    fn always(&self) -> bool {
        match self {
            Form::One(i) => i.is_true(),
            Form::All(parts) => parts.iter().all(Form::always),
            Form::Any(parts) => parts.iter().any(Form::always),
        }
    }

    /// The cases it splits into, counted up to one past `MOST_CASES`.
    fn cases(&self) -> usize {
        match self {
            Form::One(_) => 1,
            Form::All(parts) => parts.iter().fold(1, |n, p| (n * p.cases()).min(MOST_CASES + 1)),
            Form::Any(parts) => parts.iter().fold(0, |n, p| (n + p.cases()).min(MOST_CASES + 1)),
        }
    }

    /// How many inequalities it has, whatever joins them.
    fn size(&self) -> usize {
        match self {
            Form::One(_) => 1,
            Form::All(parts) | Form::Any(parts) => parts.iter().map(Form::size).sum(),
        }
    }

    /// The first of them.
    fn first_line(&self) -> Option<&Ineq> {
        match self {
            Form::One(i) => Some(i),
            Form::All(parts) | Form::Any(parts) => parts.iter().find_map(Form::first_line),
        }
    }

    fn in_bounds(&self) -> bool {
        match self {
            Form::One(i) => i.in_bounds(),
            Form::All(parts) | Form::Any(parts) => parts.iter().all(Form::in_bounds),
        }
    }
}

/// What a query answers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Proof {
    pub proved: bool,
    /// Empty, or the limit that stopped it: `cases`, `places`,
    /// `inequalities`, `numbers`.
    pub limit: &'static str,
    /// The positions of the facts a proof leaned on, in order.
    pub used: Vec<usize>,
}

impl Proof {
    fn stopped(limit: &'static str) -> Proof {
        Proof { limit, ..Proof::default() }
    }

    fn by(used: Vec<usize>) -> Proof {
        Proof { proved: true, limit: "", used }
    }
}

/// An inequality held by a query, with the facts it comes from: bit `i`
/// for the `i`th fact collected.
#[derive(Clone)]
struct Held {
    ineq: Ineq,
    from: u64,
}

/// Adds `ineq` in normal form: dropped when it always holds or passes the
/// number bounds, and one with the same left side keeps the smaller `k`.
fn hold(ineq: &Ineq, from: u64, held: &mut Vec<Held>) {
    let n = ineq.normal();
    if n.is_true() || !n.in_bounds() {
        return;
    }
    match held.iter_mut().find(|h| h.ineq.terms == n.terms) {
        Some(h) if n.k < h.ineq.k => *h = Held { ineq: n, from },
        Some(_) => {}
        None => held.push(Held { ineq: n, from }),
    }
}

/// The facts a contradiction in `held` comes from.
fn contradiction(held: &[Held]) -> Option<u64> {
    held.iter().find(|h| h.ineq.is_false()).map(|h| h.from)
}

/// `a` and `b` joined so that a place, with the coefficients `p` in `a`
/// and `q` in `b`, of opposite signs, is gone.
fn joined(a: &Ineq, b: &Ineq, p: i64, q: i64) -> Ineq {
    let g = gcd(p.abs(), q.abs());
    let (ta, tb) = (q.abs() / g, p.abs() / g);
    let mut terms = Terms::new();
    let (mut x, mut y) = (0, 0);
    while x < a.terms.len() || y < b.terms.len() {
        match (a.terms.get(x), b.terms.get(y)) {
            (Some(&(p, c)), Some(&(q, d))) if p == q => {
                let sum = c * ta + d * tb;
                if sum != 0 {
                    terms.push((p, sum));
                }
                x += 1;
                y += 1;
            }
            (Some(&(p, c)), other) if other.is_none_or(|&(q, _)| p < q) => {
                terms.push((p, c * ta));
                x += 1;
            }
            (_, Some(&(q, d))) => {
                terms.push((q, d * tb));
                y += 1;
            }
            _ => break,
        }
    }
    Ineq { terms, k: a.k.times(ta).plus(b.k.times(tb)) }
}

/// `held` without `place` (Fourier and Motzkin).
fn without(held: &[Held], place: usize) -> Vec<Held> {
    let at = |h: &Held| h.ineq.terms.iter().find(|t| t.0 == place).map_or(0, |t| t.1);
    let mut out: Vec<Held> = Vec::with_capacity(held.len());
    out.extend(held.iter().filter(|h| at(h) == 0).cloned());
    for a in held.iter().filter(|h| at(h) > 0) {
        for b in held.iter().filter(|h| at(h) < 0) {
            hold(&joined(&a.ineq, &b.ineq, at(a), at(b)), a.from | b.from, &mut out);
        }
    }
    out
}

/// The search of one query.
#[derive(Default)]
struct Search {
    limit: &'static str,
    used: u64,
}

impl Search {
    /// Whether every case of the forms still to split, the last taken
    /// first, ends in a contradiction; `held` is what the choices so far
    /// hold.
    fn closed(&mut self, mut todo: Vec<(&Form, u64)>, mut held: Vec<Held>) -> bool {
        while let Some((f, mark)) = todo.pop() {
            match f {
                Form::One(i) => hold(i, mark, &mut held),
                Form::All(parts) => todo.extend(parts.iter().rev().map(|p| (p, mark))),
                Form::Any(parts) => {
                    for p in parts {
                        let mut inner = todo.clone();
                        inner.push((p, mark));
                        if !self.closed(inner, held.clone()) {
                            return false;
                        }
                    }
                    // The choice itself was needed.
                    self.used |= mark;
                    return true;
                }
            }
        }
        self.leaf(held)
    }

    fn leaf(&mut self, mut held: Vec<Held>) -> bool {
        if let Some(from) = contradiction(&held) {
            self.used |= from;
            return true;
        }
        while let Some(last) = held.iter().filter_map(|h| h.ineq.terms.last()).map(|t| t.0).max() {
            held = without(&held, last);
            if let Some(from) = contradiction(&held) {
                self.used |= from;
                return true;
            }
            if held.len() > MOST_INEQS {
                self.limit = "inequalities";
                return false;
            }
        }
        false
    }
}

/// The place that stands for the sum whose range is asked, a number no other
/// place has.
pub(crate) const ASKED: usize = CALLED - 1;

/// The least and the greatest of the numbers found so far, each `None` when
/// there is no end.
type Ends = Option<(Option<i128>, Option<i128>)>;

/// Adds to `found` the ends of [`ASKED`] in every case of the forms still
/// to split, the last taken first, as [`Search::closed`] reads them. False
/// when a limit is passed.
fn ends(mut todo: Vec<&Form>, mut held: Vec<Held>, found: &mut Ends) -> bool {
    while let Some(f) = todo.pop() {
        match f {
            Form::One(i) => hold(i, 0, &mut held),
            Form::All(parts) => todo.extend(parts.iter().rev()),
            Form::Any(parts) => {
                return parts.iter().all(|p| {
                    let mut inner = todo.clone();
                    inner.push(p);
                    ends(inner, held.clone(), found)
                });
            }
        }
    }
    let other = |h: &Held| h.ineq.terms.iter().rev().map(|t| t.0).find(|&p| p != ASKED);
    loop {
        // A case that cannot be has no numbers.
        if contradiction(&held).is_some() {
            return true;
        }
        if held.len() > MOST_INEQS {
            return false;
        }
        let Some(last) = held.iter().filter_map(other).max() else { break };
        held = without(&held, last);
    }
    // In normal form the coefficient of a place alone is 1 or -1.
    let end = |sign: i64| {
        let of = held.iter().find(|h| h.ineq.terms.as_slice() == [(ASKED, sign)]);
        of.and_then(|h| h.ineq.k.number()).map(|k| k * i128::from(sign))
    };
    let (least, most) = (end(-1), end(1));
    *found = Some(match *found {
        None => (least, most),
        Some((l, m)) => (l.zip(least).map(|(a, b)| a.min(b)), m.zip(most).map(|(a, b)| a.max(b))),
    });
    true
}

/// How often the numbers of an example are looked at again.
const MOST_TRIES: usize = 6;

/// Whether numbers are found at once for `places` that meet `against` and
/// `facts`: from 0, each inequality that does not hold moves one place just
/// enough. That none are found says nothing.
fn has_example<'a>(against: &'a Form, places: &[usize], facts: impl Iterator<Item = &'a Form>) -> bool {
    let mut at: SmallVec<[i128; 8]> = SmallVec::from_elem(0, places.len());
    let mut all: SmallVec<[&Form; 16]> = smallvec::smallvec![against];
    all.extend(facts);
    for round in 0..MOST_TRIES {
        let mut moved = false;
        for f in &all {
            match meets(f, places, &mut at, round) {
                Some(now) => moved |= now,
                None => return false,
            }
        }
        if !moved {
            return true;
        }
    }
    false
}

/// Moves a place of `at` when `f` does not hold there, and says whether it
/// did; `None` when no place can, or the numbers grow too large.
fn meets(f: &Form, places: &[usize], at: &mut [i128], round: usize) -> Option<bool> {
    match f {
        Form::One(i) => {
            let place = |p: usize| places.iter().position(|q| *q == p);
            let mut sum = 0i128;
            for &(p, c) in &i.terms {
                sum = sum.checked_add(at[place(p)?].checked_mul(c.into())?)?;
            }
            let over = sum.checked_sub(i.k.number()?)?;
            if over <= 0 {
                return Some(false);
            }
            let (p, c) = *i.terms.get(round % i.terms.len().max(1))?;
            let by = i128::from(c.abs());
            let by = over / by + i128::from(over % by != 0);
            let x = &mut at[place(p)?];
            *x = if c > 0 { x.checked_sub(by)? } else { x.checked_add(by)? };
            Some(true)
        }
        Form::All(parts) => parts.iter().try_fold(false, |moved, p| Some(meets(p, places, at, round)? | moved)),
        Form::Any(parts) => {
            // One of them is enough.
            for p in parts {
                let mut same: SmallVec<[i128; 8]> = SmallVec::from_slice(at);
                if meets(p, places, &mut same, round) == Some(false) {
                    return Some(false);
                }
            }
            meets(parts.get(round % parts.len().max(1))?, places, at, round)
        }
    }
}

/// The positions of the facts a query takes, outward from the contrary of
/// its goal: those that name a place of it, then those that name a place
/// of these, and so on. The first that passes a limit is left out with all
/// after it. An error is the limit the contrary passes on its own.
fn collect(against: &Form, facts: &Facts) -> Result<(Positions, Places), &'static str> {
    let mut cases = against.cases();
    let mut places = against.places();
    let mut size = against.size();
    if cases > MOST_CASES {
        return Err("cases");
    }
    if places.len() > MOST_PLACES {
        return Err("places");
    }
    if size > MOST_INEQS {
        return Err("inequalities");
    }
    let mut taken = Positions::new();
    // The facts of the places reached before were all taken.
    let mut reached = 0;
    loop {
        let next = facts.list.naming(&places[reached..]);
        reached = places.len();
        let before = taken.len();
        for k in next {
            if taken.contains(&k) {
                continue;
            }
            let f = &facts.list[k];
            let own = f.size();
            let before = places.len();
            f.places_into(&mut places);
            let split = cases * f.cases();
            if places.len() > MOST_PLACES || size + own > MOST_INEQS || split > MOST_CASES {
                places.truncate(before);
                return Ok((taken, places));
            }
            size += own;
            cases = split;
            taken.push(k);
        }
        if taken.len() == before {
            return Ok((taken, places));
        }
    }
}

/// A fact, and where in the file it was established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fact {
    pub form: Form,
    pub at: u32,
}

impl Form {
    /// A place it names, if it names any.
    fn a_place(&self) -> Option<usize> {
        match self {
            Form::One(i) => i.terms.last().map(|t| t.0),
            Form::All(parts) | Form::Any(parts) => parts.iter().find_map(Form::a_place),
        }
    }

    /// The same said of `to` where this names `from`.
    pub(crate) fn renamed(&self, from: usize, to: usize) -> Form {
        let all = |parts: &[Form]| parts.iter().map(|p| p.renamed(from, to)).collect();
        match self {
            Form::One(i) => {
                let mut terms: Terms = i.terms.iter().map(|&(p, c)| (if p == from { to } else { p }, c)).collect();
                terms.sort_unstable_by_key(|t| t.0);
                Form::One(Ineq { terms, k: i.k })
            }
            Form::All(parts) => Form::All(all(parts)),
            Form::Any(parts) => Form::Any(all(parts)),
        }
    }
}

/// Where a fact stands that a place's integer type gives.
pub(crate) const BY_TYPE: u32 = u32::MAX;

impl std::ops::Deref for Fact {
    type Target = Form;

    fn deref(&self) -> &Form {
        &self.form
    }
}

/// The integer facts in force, in the order they were established. An
/// inequality with the left side of an earlier one takes its position,
/// with the smaller constant.
#[derive(Debug, Clone, Default)]
pub(crate) struct Facts {
    pub list: FactList,
    /// Where the facts recorded next are established.
    pub now: u32,
}

/// Facts, and those that name each place, so that a query reads those
/// alone. Every branch copies it, so that a copy shares it until one of
/// them changes. A call of a predicate,
/// numbered from [`CALLED`], has no entry: what looks for one reads all.
#[derive(Debug, Clone, Default)]
pub(crate) struct FactList(Option<Rc<Indexed>>);

#[derive(Debug, Clone, Default)]
struct Indexed {
    all: Vec<Rc<Fact>>,
    /// The last entry of each place, counted from 1, or 0.
    last: Vec<u32>,
    /// A place, the position of a fact that names it, and the entry before
    /// it of the same place. They are in the order of the facts.
    entries: Vec<(u32, u32, u32)>,
}

impl std::ops::Deref for FactList {
    type Target = [Rc<Fact>];

    fn deref(&self) -> &[Rc<Fact>] {
        self.0.as_ref().map_or(&[], |x| &x.all)
    }
}

impl FromIterator<Rc<Fact>> for FactList {
    fn from_iter<I: IntoIterator<Item = Rc<Fact>>>(facts: I) -> FactList {
        let mut out = Indexed::default();
        facts.into_iter().for_each(|f| out.push(f));
        FactList(Some(Rc::new(out)))
    }
}

impl IntoIterator for FactList {
    type Item = Rc<Fact>;
    type IntoIter = std::vec::IntoIter<Rc<Fact>>;

    fn into_iter(self) -> Self::IntoIter {
        let all = self.0.map(|x| Rc::try_unwrap(x).map_or_else(|shared| shared.all.clone(), |own| own.all));
        all.unwrap_or_default().into_iter()
    }
}

impl<'a> IntoIterator for &'a FactList {
    type Item = &'a Rc<Fact>;
    type IntoIter = std::slice::Iter<'a, Rc<Fact>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// A copy of `from` with room for a few more: what is copied is changed.
fn with_room<T: Clone>(from: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(from.len() + 8);
    out.extend_from_slice(from);
    out
}

impl Indexed {
    fn roomy(&self) -> Indexed {
        Indexed { all: with_room(&self.all), last: with_room(&self.last), entries: with_room(&self.entries) }
    }

    fn push(&mut self, f: Rc<Fact>) {
        for p in f.places().into_iter().filter(|&p| p < CALLED) {
            if self.last.len() <= p {
                self.last.resize(p + 1, 0);
            }
            self.entries.push((p as u32, self.all.len() as u32, self.last[p]));
            self.last[p] = self.entries.len() as u32;
        }
        self.all.push(f);
    }

    /// Drops the facts at `gone`, which is in order. Those before the first
    /// keep their entries.
    fn drop_at(&mut self, gone: &[usize]) {
        let Some(&first) = gone.first() else { return };
        while let Some(&(p, fact, before)) = self.entries.last()
            && fact as usize >= first
        {
            self.last[p as usize] = before;
            self.entries.pop();
        }
        for (n, f) in self.all.split_off(first).into_iter().enumerate() {
            if gone.binary_search(&(first + n)).is_err() {
                self.push(f);
            }
        }
    }

    /// The positions of the facts that name `place`, the last one first.
    fn of(&self, place: usize) -> impl Iterator<Item = usize> {
        let mut at = self.last.get(place).copied().unwrap_or(0);
        std::iter::from_fn(move || {
            let (_, fact, before) = *self.entries.get((at as usize).checked_sub(1)?)?;
            at = before;
            Some(fact as usize)
        })
    }

    /// The position of the first fact that `is` accepts, which names the
    /// places that `g` does.
    fn first(&self, g: &Form, is: impl Fn(&Form) -> bool) -> Option<usize> {
        match g.a_place().filter(|&p| p < CALLED) {
            Some(p) => self.of(p).filter(|&k| is(&self.all[k].form)).min(),
            None => self.all.iter().position(|f| is(&f.form)),
        }
    }

    /// The positions of the facts that name one of `places`, in order.
    fn naming(&self, places: &[usize]) -> Positions {
        let mut out: Positions = places.iter().flat_map(|&p| self.of(p)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl FactList {
    /// The first `n` facts, with their entries.
    fn head(&self, n: usize) -> FactList {
        if n == self.len() {
            return self.clone();
        }
        let Some(from) = self.0.as_ref().filter(|_| n > 0) else { return FactList::default() };
        let kept = from.entries.partition_point(|e| (e.1 as usize) < n);
        let mut last = from.last.clone();
        for &(p, _, before) in from.entries[kept..].iter().rev() {
            last[p as usize] = before;
        }
        let (all, entries) = (with_room(&from.all[..n]), with_room(&from.entries[..kept]));
        FactList(Some(Rc::new(Indexed { all, last, entries })))
    }

    pub(crate) fn retain(&mut self, kept: impl FnMut(&Rc<Fact>) -> bool) {
        let mut all = std::mem::take(self).into_iter().collect::<Vec<_>>();
        all.retain(kept);
        *self = all.into_iter().collect();
    }

    /// The facts, no longer shared with a copy.
    fn own(&mut self) -> &mut Indexed {
        let own = self.0.get_or_insert_default();
        if Rc::get_mut(own).is_none() {
            *own = Rc::new(own.roomy());
        }
        Rc::make_mut(own)
    }

    /// The position of the first fact that `is` accepts, which names the
    /// places that `g` does.
    fn first(&self, g: &Form, is: impl Fn(&Form) -> bool) -> Option<usize> {
        self.0.as_ref()?.first(g, is)
    }

    /// The positions of the facts that name one of `places`, in order.
    fn naming(&self, places: &[usize]) -> Positions {
        self.0.as_ref().map_or_else(Positions::new, |x| x.naming(places))
    }
}

impl Facts {
    /// Records `f`; each part of an `and` is a fact of its own.
    pub(crate) fn add(&mut self, f: &Form) {
        let at = self.now;
        match f {
            Form::All(parts) => parts.iter().for_each(|p| self.add(p)),
            _ => match f.normal(true) {
                Form::All(parts) => parts.into_iter().for_each(|form| self.add_one(Rc::new(Fact { form, at }))),
                form => self.add_one(Rc::new(Fact { form, at })),
            },
        }
    }

    /// Records `f`, one inequality or one choice in normal form.
    pub(crate) fn add_one(&mut self, f: Rc<Fact>) {
        let old = self.list.first(&f.form, |old| match (&f.form, old) {
            (Form::One(i), Form::One(o)) => o.terms == i.terms,
            // The same choice twice would only double the cases.
            (Form::Any(_), Form::Any(_)) => *old == f.form,
            _ => false,
        });
        match old {
            Some(k) => {
                if let (Form::One(i), Form::One(o)) = (&f.form, &self.list[k].form)
                    && i.k < o.k
                {
                    self.list.own().all[k] = f;
                }
            }
            None => self.list.own().push(f),
        }
    }

    /// `place` now holds its old value plus `by`, or with `None` another
    /// value: each fact that names it is rewritten where it stands, or
    /// dropped.
    pub(crate) fn change(&mut self, place: usize, by: Option<i128>) {
        let at = self.now;
        let mut gone = Vec::new();
        for k in self.list.naming(&[place]) {
            match by.and_then(|by| self.list[k].shifted(place, by)) {
                // It names the same places.
                Some(form) => self.list.own().all[k] = Rc::new(Fact { form, at }),
                None => gone.push(k),
            }
        }
        if !gone.is_empty() {
            self.list.own().drop_at(&gone);
        }
    }

    /// The facts of two branches that meet (32.5): those of each that the
    /// other proves, the first's and then the second's.
    /// With `lookup`, those that the other states.
    pub(crate) fn meet(&self, other: &Facts, lookup: bool) -> Facts {
        let same = self.list.iter().zip(&other.list).take_while(|(a, b)| Rc::ptr_eq(a, b)).count();
        let mut out = Facts { list: self.list.head(same), now: self.now };
        for (mine, theirs) in [(self, other), (other, self)] {
            for f in &mine.list[same..] {
                // A fact is in normal form, and no `and`.
                let given =
                    |f: &Form| if lookup { theirs.stated(f).is_some() } else { theirs.prove_part(f, true).proved };
                if theirs.list.iter().any(|g| Rc::ptr_eq(f, g)) || given(&f.form) {
                    out.add_one(f.clone());
                }
            }
        }
        out
    }

    /// Whether `goal`, one inequality or one choice in normal form, is
    /// recorded, or a smaller bound of the same sum: the position.
    fn stated(&self, g: &Form) -> Option<usize> {
        self.list.first(g, |f| match (f, g) {
            (Form::One(f), Form::One(g)) => f.terms == g.terms && f.k <= g.k,
            (f, _) => f == g,
        })
    }

    /// Whether `goal` is settled by lookup alone.
    pub(crate) fn states(&self, goal: &Form) -> bool {
        self.stated(&goal.normal(false)).is_some()
    }

    /// Whether `goal` holds wherever the facts do: each part of an `and`
    /// is a query of its own, and all must be proved.
    pub(crate) fn prove(&self, goal: &Form) -> Proof {
        self.prove_goal(goal, true)
    }

    /// The same, and the limit that stopped it, if one did.
    pub(crate) fn prove_or_limit(&self, goal: &Form) -> Proof {
        self.prove_goal(goal, false)
    }

    /// The least and the greatest of [`ASKED`], which `same` says is a sum of
    /// places, where the facts hold (32.9, 12): each `None` when nothing
    /// bounds it.
    pub(crate) fn range(&self, same: &Form) -> (Option<i128>, Option<i128>) {
        let Ok((taken, _)) = collect(same, self) else { return (None, None) };
        let mut todo: Vec<&Form> = taken.iter().rev().map(|&k| &self.list[k].form).collect();
        todo.push(same);
        let mut found = None;
        if ends(todo, Vec::new(), &mut found) { found.unwrap_or_default() } else { (None, None) }
    }

    fn prove_goal(&self, goal: &Form, quick: bool) -> Proof {
        let mut used = Vec::new();
        if let Some(stopped) = self.prove_parts(goal, quick, &mut used) {
            return stopped;
        }
        used.sort_unstable();
        used.dedup();
        Proof::by(used)
    }

    /// The first part of `goal` that is not proved, as its query ended; adds
    /// what the proofs of the others leaned on to `used`.
    fn prove_parts(&self, goal: &Form, quick: bool, used: &mut Vec<usize>) -> Option<Proof> {
        let mut part = |p: &Form| {
            let r = self.prove_part(p, quick);
            if !r.proved {
                return Some(r);
            }
            used.extend(r.used);
            None
        };
        match goal {
            Form::All(parts) => parts.iter().find_map(|p| self.prove_parts(p, quick, used)),
            _ => match goal.normal(false) {
                Form::All(parts) => parts.iter().find_map(part),
                one => part(&one),
            },
        }
    }

    /// Whether `goal` can hold nowhere the facts do. Facts that contradict
    /// each other prove any contrary, and refute nothing: the code that has
    /// them does not run (32.8).
    pub(crate) fn refutes(&self, goal: &Form) -> bool {
        if !self.prove(&goal.contrary()).proved {
            return false;
        }
        let Some(line) = goal.first_line() else { return true };
        let one = Form::One(line.clone());
        !(self.prove(&one).proved && self.prove(&one.contrary()).proved)
    }

    /// Whether the facts contradict each other: one of them can hold nowhere
    /// the others do.
    pub(crate) fn contradict(&self) -> bool {
        self.list.iter().any(|f| self.prove(&f.form.contrary()).proved)
    }

    /// With `quick`, one that is not proved does not say which limit
    /// stopped it.
    fn prove_part(&self, g: &Form, quick: bool) -> Proof {
        if !g.in_bounds() {
            return Proof::stopped("numbers");
        }
        // Lookup first: the same condition, or a smaller bound of the same sum.
        if let Some(at) = self.stated(g) {
            return Proof::by(vec![at]);
        }
        let against = g.contrary().normal(false);
        if !against.in_bounds() {
            return Proof::stopped("numbers");
        }
        let (taken, places) = match collect(&against, self) {
            Ok(taken) => taken,
            Err(limit) => return Proof::stopped(limit),
        };
        // One inequality that no fact is about can hold.
        if taken.is_empty() && matches!(&against, Form::One(i) if !i.terms.is_empty()) {
            return Proof::default();
        }
        // Most queries end here: numbers that meet the facts and the contrary
        // are a case where the goal does not hold.
        if quick && has_example(&against, &places, taken.iter().map(|&k| &self.list[k].form)) {
            return Proof::default();
        }
        // The last is taken first: the contrary, then the facts in the
        // order they were collected.
        let mut todo: Vec<(&Form, u64)> = Vec::with_capacity(taken.len() + 4);
        todo.extend(taken.iter().enumerate().map(|(n, &k)| (&self.list[k].form, 1 << n)).rev());
        todo.push((&against, 0));
        let mut search = Search::default();
        if !search.closed(todo, Vec::with_capacity(taken.len() + 4)) {
            return Proof::stopped(search.limit);
        }
        let mut used: Vec<usize> =
            taken.iter().enumerate().filter(|(n, _)| search.used >> n & 1 == 1).map(|(_, &k)| k).collect();
        used.sort_unstable();
        Proof::by(used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST_INT: i128 = i64::MAX as i128;

    /// c1*p1 + ... <= k.
    fn le(terms: &[(usize, i64)], k: i128) -> Form {
        Form::One(Ineq { terms: Terms::from_slice(terms), k: Exact::new(k) })
    }

    /// The calls of predicates are too many to have entries of their own,
    /// and are found all the same.
    #[test]
    fn calls_of_predicates_have_no_entry() {
        let mut facts = Facts::default();
        let (called, mixed) = (at_least(CALLED + 1, 1), Form::Any(vec![at_least(CALLED, 1), at_least(2, 5)]));
        for f in [&called, &mixed, &called, &mixed] {
            facts.add(f);
        }
        assert_eq!(facts.list.len(), 2);
        assert!(facts.list.0.as_ref().unwrap().last.len() <= 3);
        assert!(facts.states(&called) && facts.states(&mixed));
        assert!(!facts.states(&at_least(CALLED + 2, 1)));
        facts.change(2, None);
        assert_eq!(facts.list.len(), 1);
        assert!(facts.states(&called));
    }

    fn at_least(p: usize, n: i128) -> Form {
        le(&[(p, -1)], -n)
    }

    fn at_most(p: usize, n: i128) -> Form {
        le(&[(p, 1)], n)
    }

    fn less(p: usize, q: usize) -> Form {
        if p < q { le(&[(p, 1), (q, -1)], -1) } else { le(&[(q, -1), (p, 1)], -1) }
    }

    fn other(p: usize, n: i128) -> Form {
        Form::Any(vec![at_most(p, n - 1), at_least(p, n + 1)])
    }

    fn knowing(facts: &[Form]) -> Facts {
        let mut k = Facts::default();
        facts.iter().for_each(|f| k.add(f));
        k
    }

    #[test]
    fn a_chain_of_comparisons_is_proved_and_names_its_facts() {
        let k = knowing(&[at_most(3, 4), less(0, 1), le(&[(1, 1), (2, -1)], 0)]);
        assert_eq!(k.prove(&less(0, 2)), Proof::by(vec![1, 2]));
        assert!(!k.prove(&less(2, 0)).proved);
        assert!(!k.prove(&at_least(0, 0)).proved);
    }

    #[test]
    fn a_constant_is_rounded_down_with_its_sum() {
        assert!(knowing(&[le(&[(0, 2)], 7)]).prove(&at_most(0, 3)).proved);
        assert!(knowing(&[le(&[(0, -2)], -7)]).prove(&at_least(0, 4)).proved);
        assert!(!knowing(&[le(&[(0, 2)], 7)]).prove(&at_most(0, 2)).proved);
    }

    /// lo 0, hi 1, count 2, q = (hi - lo) / 2 is 3, r is 4, mid = lo + q is 5.
    #[test]
    fn the_midpoint_of_a_binary_search_is_in_range() {
        let mut facts = Vec::new();
        for p in 0..3 {
            facts.extend([at_least(p, -MOST_INT - 1), at_most(p, MOST_INT)]);
        }
        facts.extend([
            at_least(2, 0),
            at_least(0, 0),
            le(&[(1, 1), (2, -1)], 0),
            less(0, 1),
            le(&[(0, -1), (1, 1), (3, -2), (4, -1)], 0),
            le(&[(0, 1), (1, -1), (3, 2), (4, 1)], 0),
            Form::Any(vec![
                Form::All(vec![le(&[(0, 1), (1, -1)], 0), at_least(4, 0), at_most(4, 1)]),
                Form::All(vec![le(&[(0, -1), (1, 1)], -1), at_least(4, -1), at_most(4, 0)]),
            ]),
            le(&[(0, -1), (3, -1), (5, 1)], 0),
            le(&[(0, 1), (3, 1), (5, -1)], 0),
        ]);
        let k = knowing(&facts);
        assert!(k.prove(&le(&[(0, 1), (5, -1)], 0)).proved);
        assert!(k.prove(&less(5, 1)).proved);
        assert!(k.prove(&Form::All(vec![at_least(5, 0), less(5, 2)])).proved);
        assert!(!k.prove(&less(0, 5)).proved);
        assert!(k.prove(&le(&[(0, -1), (1, 1)], MOST_INT)).proved);
        assert!(k.prove(&le(&[(0, 1), (3, 1)], MOST_INT)).proved);
        assert!(!k.prove(&le(&[(0, 1), (1, 1)], MOST_INT)).proved);
    }

    #[test]
    fn each_limit_from_both_sides() {
        // Places.
        for n in 11..=13 {
            let chain: Vec<Form> = (1..n).map(|p| le(&[(p - 1, 1), (p, -1)], 0)).collect();
            assert_eq!(knowing(&chain).prove(&le(&[(0, 1), (n - 1, -1)], 0)).proved, n <= 12);
        }
        let wide: Vec<(usize, i64)> = (0..13).map(|p| (p, 1)).collect();
        assert_eq!(Facts::default().prove_or_limit(&le(&wide, 0)).limit, "places");
        // Cases.
        let three = [at_least(0, 0), at_most(0, 3), other(0, 1), other(0, 2), other(0, 0)];
        assert!(knowing(&three).prove(&at_least(0, 3)).proved);
        let four = [at_least(0, 0), at_most(0, 4), other(0, 1), other(0, 2), other(0, 0), other(0, 3)];
        assert!(!knowing(&four).prove(&at_least(0, 4)).proved);
        let nine: Vec<Form> = (0..9).map(|i| at_most(i % 3, i as i128)).collect();
        let either = |parts: &[Form]| Form::Any(vec![at_least(3, 0), Form::All(parts.to_vec())]);
        assert_eq!(Facts::default().prove_or_limit(&either(&nine)).limit, "cases");
        assert_eq!(Facts::default().prove_or_limit(&either(&nine[..8])).limit, "");
        // Inequalities collected.
        for n in 60..=62 {
            let mut facts: Vec<Form> =
                (0..n).map(|i| le(&[(0, i / 10 + 1), (i as usize % 10 + 2, 11)], 1000)).collect();
            facts.extend([at_most(0, 0), at_least(1, 0)]);
            assert_eq!(knowing(&facts).prove(&le(&[(0, 1), (1, -1)], 0)).proved, n <= 61);
        }
        // Inequalities left by an elimination.
        for n in 7..=8 {
            let mut facts: Vec<Form> = (1..=8).map(|i| le(&[(0, i), (2, 1), (3, 1)], 0)).collect();
            facts.extend((1..=n).map(|j| le(&[(1, 10 * j), (3, -1)], 0)));
            let r = knowing(&facts).prove_or_limit(&at_least(0, 0));
            assert_eq!((r.proved, r.limit), (false, if n == 7 { "" } else { "inequalities" }));
        }
        // Numbers, tested on the normal form.
        assert!(knowing(&[le(&[(0, 1 << 31), (1, -1)], 0)]).list.is_empty());
        let k = knowing(&[le(&[(0, (1 << 31) - 1), (1, -1)], 0)]);
        assert_eq!(k.list.len(), 1);
        assert_eq!(k.prove_or_limit(&le(&[(0, 1 << 31), (1, -1)], 0)).limit, "numbers");
        assert!(k.prove(&le(&[(0, (1 << 32) - 2), (1, -2)], 1)).proved);
        assert!(Exact::new((1 << 100) - 1).in_bounds() && !Exact::new(1 << 100).in_bounds());
        assert!(Exact::new(1 - (1 << 100)).in_bounds() && !Exact::new(-(1 << 100)).in_bounds());
    }

    #[test]
    fn exact_numbers_agree_with_128_bits_and_go_past_them() {
        for a in [0, 1, -1, 7, -7, 1 << 32, -(1 << 32) - 1, (1 << 99) + 5, -(1 << 99) - 5] {
            assert_eq!(Exact::new(a).negated(), Exact::new(-a));
            assert_eq!(Exact::new(a).plus(Exact::new(-3)), Exact::new(a - 3));
            for n in [1, 2, 3, (1 << 31) - 1, 1 << 31, i64::MAX] {
                assert_eq!(Exact::new(a).over(n), Exact::new(a.div_euclid(i128::from(n))));
            }
            for n in [1, 5, (1 << 31) - 1] {
                let big = Exact::new(a).times(n);
                assert_eq!(big.plus(big).over(2 * n), Exact::new(a));
            }
        }
    }

    #[test]
    fn a_disjunction_recorded_is_proved_and_positions_are_kept() {
        let either = Form::Any(vec![at_most(0, 1), at_most(1, 2)]);
        let k = knowing(&[at_least(0, 5), either.clone()]);
        assert_eq!(k.prove(&either), Proof::by(vec![1]));
        assert_eq!(k.prove(&at_most(1, 2)), Proof::by(vec![0, 1]));
        let k = knowing(&[at_most(0, 9), at_least(0, 0), at_most(0, 5), at_most(0, 7)]);
        assert_eq!(k.list.len(), 2);
        assert_eq!(k.prove(&at_most(0, 5)), Proof::by(vec![0]));
    }

    #[test]
    fn a_changed_place_keeps_what_a_sum_says_of_it() {
        let mut k = knowing(&[less(0, 1), at_least(0, 0), other(0, 4), at_most(1, 9)]);
        // i += 1: i <= n, i >= 1, i != 5.
        k.change(0, Some(1));
        assert_eq!(k.list.len(), 4);
        assert!(k.prove(&le(&[(0, 1), (1, -1)], 0)).proved && !k.prove(&less(0, 1)).proved);
        assert!(k.prove(&at_least(0, 1)).proved && k.prove(&other(0, 5)).proved);
        k.change(0, None);
        assert_eq!(k.list.len(), 1);
    }

    #[test]
    fn branches_that_meet_keep_what_both_prove() {
        let base = knowing(&[at_least(1, 0)]);
        let (mut a, mut b) = (base.clone(), base.clone());
        a.add(&Form::All(vec![at_most(0, 1), at_least(0, 1)]));
        b.add(&Form::All(vec![at_most(0, 2), at_least(0, 2)]));
        let both = a.meet(&b, false);
        assert_eq!(both.list.len(), 3);
        assert!(both.prove(&Form::All(vec![at_least(0, 1), at_most(0, 2), at_least(1, 0)])).proved);
        assert!(!both.prove(&at_most(0, 1)).proved && !both.prove(&at_least(0, 2)).proved);
    }

    fn holds(f: &Form, at: &[i64]) -> bool {
        match f {
            Form::One(i) => Exact::new(i.terms.iter().map(|&(p, c)| i128::from(c * at[p])).sum()) <= i.k,
            Form::All(parts) => parts.iter().all(|p| holds(p, at)),
            Form::Any(parts) => parts.iter().any(|p| holds(p, at)),
        }
    }

    struct Dice(i64);

    impl Dice {
        fn roll(&mut self, n: i64) -> i64 {
            self.0 = (self.0 * 1_103_515_245 + 12345) % (1 << 31);
            self.0 / 65536 % n
        }

        fn line(&mut self) -> Form {
            let terms: Terms = (0..3).map(|p| (p, self.roll(7) - 3)).filter(|t| t.1 != 0).collect();
            le(&terms, i128::from(self.roll(15) - 7))
        }

        fn form(&mut self, depth: usize) -> Form {
            let kind = if depth == 0 { 0 } else { self.roll(4) };
            if kind < 2 {
                return self.line();
            }
            let parts = vec![self.form(depth - 1), self.form(depth - 1)];
            if kind == 2 { Form::All(parts) } else { Form::Any(parts) }
        }
    }

    #[test]
    fn nothing_false_is_proved_over_every_value_in_a_box() {
        let mut dice = Dice(7);
        let mut proved = 0;
        for _ in 0..400 {
            let mut facts: Vec<Form> = (0..3).flat_map(|p| [at_least(p, -4), at_most(p, 4)]).collect();
            facts.extend((0..3).map(|_| dice.form(1)));
            let goal = dice.form(2);
            let k = knowing(&facts);
            assert_eq!(k.prove(&goal).proved, k.prove_or_limit(&goal).proved);
            if knowing(&facts).prove(&goal).proved {
                proved += 1;
                for n in 0..729 {
                    let at = [n / 81 - 4, n / 9 % 9 - 4, n % 9 - 4];
                    assert!(
                        !facts.iter().all(|f| holds(f, &at)) || holds(&goal, &at),
                        "{facts:?} do not give {goal:?} at {at:?}"
                    );
                }
            }
        }
        assert!(proved > 40, "only {proved} goals were proved");
    }

    /// A form of `tests/facts/prove.txt`: `(<= K place:coeff ...)`,
    /// `(and ...)` or `(or ...)`.
    fn form(words: &mut std::iter::Peekable<std::vec::IntoIter<String>>) -> Form {
        assert_eq!(words.next().as_deref(), Some("("));
        let head = words.next().unwrap();
        let mut rest = Vec::new();
        let mut parts = Vec::new();
        while let Some(w) = words.peek().cloned() {
            match w.as_str() {
                ")" => break,
                "(" => parts.push(form(words)),
                _ => rest.extend(words.next()),
            }
        }
        words.next();
        match head.as_str() {
            "and" => Form::All(parts),
            "or" => Form::Any(parts),
            _ => {
                let term = |t: &String| {
                    let (p, c) = t.split_once(':').unwrap();
                    (p.parse().unwrap(), c.parse().unwrap())
                };
                Form::One(Ineq { terms: rest[1..].iter().map(term).collect(), k: Exact::new(rest[0].parse().unwrap()) })
            }
        }
    }

    /// The queries both compilers answer, with the answers of a third
    /// implementation (`tests/facts/prove.py`).
    #[test]
    fn the_shared_queries_have_their_answers() {
        let path = std::env::var("DOVY_PROVE_QUERIES")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/facts/prove.txt").to_string());
        let text = std::fs::read_to_string(path).unwrap();
        let read = |t: &str| {
            let words: Vec<String> =
                t.replace('(', " ( ").replace(')', " ) ").split_whitespace().map(str::to_string).collect();
            form(&mut words.into_iter().peekable())
        };
        let mut facts = Facts::default();
        let mut asked = 0;
        for (n, line) in text.lines().enumerate() {
            if line.is_empty() {
                facts = Facts::default();
            } else if let Some(f) = line.strip_prefix("fact ") {
                facts.add(&read(f));
            } else if let Some(g) = line.strip_prefix("goal ") {
                let (g, want) = g.split_once(" => ").unwrap();
                let r = facts.prove(&read(g));
                let got = if r.proved {
                    r.used.iter().fold("proved".to_string(), |s, u| format!("{s} {u}"))
                } else {
                    format!("not {}", r.limit).trim_end().to_string()
                };
                assert_eq!(got, want.trim_end(), "line {}", n + 1);
                asked += 1;
            }
        }
        assert!(asked > 500, "only {asked} queries");
    }
}
