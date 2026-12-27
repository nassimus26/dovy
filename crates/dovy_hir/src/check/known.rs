// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What is known about numbers (chapter 32): the places of a body, the
//! facts its `if` conditions, types and `let`s give about them, and the
//! places where a value takes a type with a condition. There the condition
//! is proved by the procedure of 32.9 (`prove.rs`), refused when it cannot
//! hold, or checked as `require` would.

use dovy_syntax::TextRange;

use super::BodyCk;
use super::prove::{Exact, Form, Ineq};
use crate::conds::{LEAST, MOST, Set, Subject};
use crate::{BinOp, Builtin, ExprId, ExprKind, FuncId, InterpPart, Lit, LocalId, Logic, Stmt, Ty, UnOp};

/// What a place of the body is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Local(LocalId),
    /// The count of the list a local holds.
    Count(LocalId),
    /// The quotient, or the remainder, of a sum by a constant.
    Quotient(Linear, i64),
    Remainder(Linear, i64),
    /// A value written once that is none of these.
    Value,
}

/// The places of a body, numbered in the order they first appear (32.9,
/// 1). A `let` is numbered after its value, where its scope begins.
#[derive(Debug, Default)]
pub(super) struct Places(Vec<Key>);

/// A sum of places, each with its coefficient, and a constant: the places
/// in order, no coefficient zero.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Linear {
    terms: Vec<(usize, i64)>,
    k: i128,
}

impl Linear {
    fn constant(k: i128) -> Linear {
        Linear { terms: Vec::new(), k }
    }

    fn place(p: usize) -> Linear {
        Linear { terms: vec![(p, 1)], k: 0 }
    }

    /// `None` when a number passes what the procedure holds.
    fn times(&self, n: i128) -> Option<Linear> {
        if n == 0 {
            return Some(Linear::default());
        }
        let small = i64::try_from(n).ok()?;
        let terms = self.terms.iter().map(|&(p, c)| Some((p, c.checked_mul(small)?))).collect::<Option<_>>()?;
        Some(Linear { terms, k: self.k.checked_mul(n)? })
    }

    fn plus(&self, o: &Linear) -> Option<Linear> {
        let mut terms = self.terms.clone();
        for &(p, c) in &o.terms {
            match terms.binary_search_by_key(&p, |t| t.0) {
                Ok(i) => terms[i].1 = terms[i].1.checked_add(c)?,
                Err(i) => terms.insert(i, (p, c)),
            }
        }
        terms.retain(|t| t.1 != 0);
        Some(Linear { terms, k: self.k.checked_add(o.k)? })
    }

    fn minus(&self, o: &Linear) -> Option<Linear> {
        self.plus(&o.times(-1)?)
    }

    /// `self <= 0`.
    fn at_most_zero(self) -> Form {
        Form::One(Ineq { terms: self.terms, k: Exact::new(-self.k) })
    }

    /// `self <= o + n`.
    fn at_most(&self, o: &Linear, n: i128) -> Option<Form> {
        Some(self.minus(o)?.plus(&Linear::constant(-n))?.at_most_zero())
    }

    /// `self <= o` and then `self >= o`.
    fn equals(&self, o: &Linear) -> Option<Form> {
        Some(Form::All(vec![self.at_most(o, 0)?, o.at_most(self, 0)?]))
    }
}

/// `form`, a condition over place 0, said of `it`.
fn said_of(form: &Form, it: &Linear) -> Option<Form> {
    let all = |parts: &[Form]| parts.iter().map(|p| said_of(p, it)).collect::<Option<Vec<_>>>();
    Some(match form {
        Form::One(i) => {
            let c = i.terms.first().map_or(0, |t| t.1);
            it.times(c.into())?.at_most(&Linear::constant(i.k.number()?), 0)?
        }
        Form::All(parts) => Form::All(all(parts)?),
        Form::Any(parts) => Form::Any(all(parts)?),
    })
}

/// The numbers a fact about `place` alone leaves it.
fn span(f: &Form, place: usize) -> Option<Set> {
    match f {
        Form::One(i) => match (i.terms.as_slice(), i.k.number()?) {
            (&[(p, 1)], k) if p == place => Some(Set::between(LEAST, k)),
            (&[(p, -1)], k) if p == place => Some(Set::between(-k, MOST)),
            _ => None,
        },
        Form::All(parts) => parts.iter().try_fold(Set::all(), |s, p| Some(s.intersect(&span(p, place)?))),
        Form::Any(parts) => parts.iter().try_fold(Set::default(), |s, p| Some(s.union(&span(p, place)?))),
    }
}

/// The values of the temporaries a block of the compiler's own names.
type Temps = Vec<(LocalId, Option<Linear>)>;

/// What a condition says when it holds, or when it does not.
#[derive(Debug, Default, Clone)]
pub(super) struct Known {
    /// Locals that are not null, or of a narrower type.
    pub types: Vec<(LocalId, Ty)>,
    /// What it says about numbers.
    pub form: Option<Form>,
}

impl BodyCk<'_> {
    /// The number of the place `key`, a new one with what its type `ty`
    /// says when it was not seen before.
    fn numbered(&mut self, key: Key, ty: Ty) -> usize {
        if key != Key::Value
            && let Some(at) = self.places.0.iter().position(|k| *k == key)
        {
            return at;
        }
        let counts = matches!(key, Key::Count(_));
        let at = self.places.0.len();
        self.places.0.push(key);
        let it = Linear::place(at);
        let (least, most) = match ty {
            Ty::Int(t) if !counts => (Some(t.min()), Some(t.max())),
            _ => (Some(0), None),
        };
        for f in [
            least.and_then(|n| Linear::constant(n).at_most(&it, 0)),
            most.and_then(|n| it.at_most(&Linear::constant(n), 0)),
        ] {
            f.iter().for_each(|f| self.facts.add_lasting(f));
        }
        at
    }

    pub(super) fn place_of_local(&mut self, local: LocalId, ty: Ty) -> usize {
        self.numbered(Key::Local(local), ty)
    }

    /// The local `e` reads, when nothing can change it.
    fn fixed_local(&self, e: ExprId) -> Option<LocalId> {
        match *self.kind(e) {
            ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable && !self.lazy_locals.contains(&l) => Some(l),
            ExprKind::NonNull(inner) => self.fixed_local(inner),
            _ => None,
        }
    }

    /// `e` was just checked: numbers the places it is the first to name,
    /// and records what a division says (32.9, 4).
    pub(super) fn note(&mut self, e: ExprId) {
        match self.kind(e) {
            ExprKind::Call { .. } => {
                self.counted(e);
            }
            ExprKind::Binary(BinOp::Div | BinOp::Rem, ..) => {
                self.linear(e);
            }
            _ => {}
        }
    }

    /// The list whose count, or emptiness, `e` reads, and which of
    /// `count`, `isEmpty` and `isNotEmpty` it is.
    fn counted(&mut self, e: ExprId) -> Option<(Linear, &'static str)> {
        let ExprKind::Call { func, receiver: Some(r), args, .. } = self.kind(e) else { return None };
        let (func, r) = (*func, *r);
        if !args.is_empty() || !self.is_list(self.ty(r)) {
            return None;
        }
        let name = self.cx.hir.funcs[func.0 as usize].name.rsplit('.').next()?;
        let which = ["count", "isEmpty", "isNotEmpty"].into_iter().find(|n| *n == name)?;
        self.fixed_local(r)?;
        Some((self.count_of(r)?, which))
    }

    /// The count of the list `e`.
    pub(super) fn count_of(&mut self, e: ExprId) -> Option<Linear> {
        if !self.is_list(self.ty(e)) {
            return None;
        }
        if let ExprKind::ListLit(items) = self.kind(e) {
            return Some(Linear::constant(items.len() as i128));
        }
        let l = self.fixed_local(e)?;
        Some(Linear::place(self.numbered(Key::Count(l), Ty::INT)))
    }

    fn is_list(&self, ty: Ty) -> bool {
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.cx.hir.list)
    }

    /// The sum of places the integer `e` is, when it is one.
    pub(super) fn linear(&mut self, e: ExprId) -> Option<Linear> {
        self.linear_in(e, &Vec::new())
    }

    fn linear_in(&mut self, e: ExprId, temps: &Temps) -> Option<Linear> {
        let ty = self.ty(e);
        if !matches!(ty, Ty::Int(_)) {
            return None;
        }
        match *self.kind(e) {
            ExprKind::Lit(Lit::Int(n)) => Some(Linear::constant(n)),
            ExprKind::Local(l) if let Some((_, known)) = temps.iter().find(|t| t.0 == l) => known.clone(),
            ExprKind::Local(_) | ExprKind::NonNull(_) => {
                let l = self.fixed_local(e)?;
                Some(Linear::place(self.place_of_local(l, ty)))
            }
            ExprKind::Call { .. } => match self.counted(e)? {
                (count, "count") => Some(count),
                _ => None,
            },
            ExprKind::Unary(UnOp::Neg, a) => self.linear_in(a, temps)?.times(-1),
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.linear_in(a, temps), self.linear_in(b, temps));
                let (a, b) = (a?, b?);
                match op {
                    BinOp::Add => a.plus(&b),
                    BinOp::Sub => a.minus(&b),
                    BinOp::Mul if b.terms.is_empty() => a.times(b.k),
                    BinOp::Mul if a.terms.is_empty() => b.times(a.k),
                    BinOp::Div | BinOp::Rem if b.terms.is_empty() && b.k > 0 => self.divided(a, b.k, op, ty),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `a / k` or `a % k`, with what the division says recorded where it
    /// is written.
    fn divided(&mut self, a: Linear, k: i128, op: BinOp, ty: Ty) -> Option<Linear> {
        if a.terms.is_empty() {
            return Some(Linear::constant(if op == BinOp::Div { a.k / k } else { a.k % k }));
        }
        let by = i64::try_from(k).ok()?;
        let q = Linear::place(self.numbered(Key::Quotient(a.clone(), by), ty));
        let r = Linear::place(self.numbered(Key::Remainder(a.clone(), by), ty));
        let zero = Linear::default();
        if k < 1 << 31
            && let Some(whole) = q.times(k).and_then(|q| q.plus(&r))
            && let Some(same) = a.equals(&whole)
            && let (Some(positive), Some(negative)) = (zero.at_most(&a, 0), a.at_most(&zero, -1))
            && let (Some(up), Some(up_end)) = (zero.at_most(&r, 0), r.at_most(&zero, k - 1))
            && let (Some(down), Some(down_end)) = (Linear::constant(1 - k).at_most(&r, 0), r.at_most(&zero, 0))
        {
            self.facts.add(&same);
            let unsigned = matches!(ty, Ty::Int(t) if t.min() == 0);
            let f = if unsigned || self.facts.states(&positive) {
                Form::All(vec![positive, up, up_end])
            } else if self.facts.states(&negative) {
                Form::All(vec![negative, down, down_end])
            } else {
                Form::Any(vec![Form::All(vec![positive, up, up_end]), Form::All(vec![negative, down, down_end])])
            };
            self.facts.add(&f);
        }
        Some(if op == BinOp::Div { q } else { r })
    }

    /// What is known about numbers when `cond` is `positive`.
    pub(super) fn form_of(&mut self, cond: ExprId, positive: bool) -> Option<Form> {
        self.form_in(cond, positive, &Vec::new())
    }

    fn form_in(&mut self, cond: ExprId, positive: bool, temps: &Temps) -> Option<Form> {
        match self.kind(cond).clone() {
            ExprKind::Logic(logic, a, b) => {
                let (a, b) = (self.form_in(a, positive, temps), self.form_in(b, positive, temps));
                match (a, b) {
                    (Some(a), Some(b)) if (logic == Logic::And) == positive => Some(Form::All(vec![a, b])),
                    (Some(a), Some(b)) => Some(Form::Any(vec![a, b])),
                    (a, b) if (logic == Logic::And) == positive => a.or(b),
                    _ => None,
                }
            }
            ExprKind::Unary(UnOp::Not, a) => self.form_in(a, !positive, temps),
            // `x in a..b`: the value and the ends, then the test.
            ExprKind::Block { stmts, tail: Some(tail) } => {
                let mut inner = temps.clone();
                for s in &stmts {
                    let Stmt::Let { local, init: Some(init) } = *s else { return None };
                    let value = self.linear_in(init, &inner);
                    inner.push((local, value));
                }
                self.form_in(tail, positive, &inner)
            }
            ExprKind::Call { .. } => {
                let (count, which) = self.counted(cond)?;
                let empty = match which {
                    "isEmpty" => positive,
                    "isNotEmpty" => !positive,
                    _ => return None,
                };
                if empty { count.equals(&Linear::default()) } else { Linear::constant(1).at_most(&count, 0) }
            }
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.linear_in(a, temps), self.linear_in(b, temps));
                let (a, b) = (a?, b?);
                let form = match op {
                    BinOp::Lt => a.at_most(&b, -1)?,
                    BinOp::Le => a.at_most(&b, 0)?,
                    BinOp::Gt => b.at_most(&a, -1)?,
                    BinOp::Ge => b.at_most(&a, 0)?,
                    BinOp::Eq => a.equals(&b)?,
                    BinOp::Ne => Form::Any(vec![a.at_most(&b, -1)?, b.at_most(&a, -1)?]),
                    _ => return None,
                };
                Some(if positive { form } else { form.contrary() })
            }
            _ => None,
        }
    }

    /// Every number that `subject` of the value `e` can be, as far as a
    /// message says it.
    fn known_of(&self, ty: Ty, what: &Linear) -> Set {
        let all = match ty {
            Ty::Int(t) => Set::between(t.min(), t.max()),
            _ => Set::between(0, MOST),
        };
        match (what.terms.as_slice(), what.k) {
            ([], n) => Set::between(n, n),
            (&[(p, 1)], 0) => self.facts.list.iter().filter_map(|f| span(f, p)).fold(all, |s, f| s.intersect(&f)),
            _ => all,
        }
    }

    /// The condition `c` said of `what`.
    fn asked(&self, c: u32, what: &Linear) -> Option<Form> {
        said_of(&self.cx.hir.conds[c as usize].form, what)
    }

    /// From here to the end of the block, `local` meets the condition `c`.
    pub(super) fn meets(&mut self, local: LocalId, c: u32) {
        let ty = self.body.locals[local.0 as usize].ty;
        let place = match self.cx.hir.conds[c as usize].subject {
            Subject::It => self.numbered(Key::Local(local), ty),
            Subject::Count => self.numbered(Key::Count(local), Ty::INT),
        };
        if let Some(f) = self.asked(c, &Linear::place(place)) {
            self.facts.add(&f);
        }
    }

    /// The `let` `local` holds the value whose sum, and whose count, are
    /// `same`.
    pub(super) fn is_same(&mut self, local: LocalId, ty: Ty, same: (Option<Linear>, Option<Linear>)) {
        let (place, value) = match same {
            (Some(value), _) if matches!(ty, Ty::Int(_)) => (self.numbered(Key::Local(local), ty), value),
            (_, Some(count)) if self.is_list(ty) => (self.numbered(Key::Count(local), Ty::INT), count),
            _ => return,
        };
        if let Some(f) = Linear::place(place).equals(&value) {
            self.facts.add(&f);
        }
    }

    /// What the condition's `subject` of `value` is: a new place when it
    /// is no sum of places, with what a call's result type says.
    fn subject_of(&mut self, value: ExprId, subject: Subject) -> Linear {
        let known = match subject {
            Subject::It => self.linear(value),
            Subject::Count => self.count_of(value),
        };
        if let Some(known) = known {
            return known;
        }
        let ty = if subject == Subject::It { self.ty(value) } else { Ty::Unit };
        let it = Linear::place(self.numbered(Key::Value, ty));
        if let ExprKind::Call { func, .. } = self.kind(value)
            && let Some(&c) = self.cx.hir.ret_conds.get(func)
            && self.cx.hir.conds[c as usize].subject == subject
            && let Some(f) = self.asked(c, &it)
        {
            self.facts.add(&f);
        }
        it
    }

    /// `value` where the condition `c` must hold: itself when the
    /// condition is proved, an error when it cannot hold, and otherwise
    /// the value once checked.
    pub(super) fn hold(&mut self, value: ExprId, c: u32) -> ExprId {
        let ty = self.ty(value);
        if matches!(ty, Ty::Error | Ty::Never) {
            return value;
        }
        let cond = self.cx.hir.conds[c as usize].clone();
        let range = self.range(value);
        let subject = self.subject_of(value, cond.subject);
        let goal = said_of(&cond.form, &subject);
        if goal.as_ref().is_some_and(|g| self.facts.prove(g).proved) {
            return value;
        }
        let what = match cond.subject {
            Subject::It => "it",
            Subject::Count => "its count",
        };
        if goal.is_some_and(|g| self.facts.prove(&g.contrary()).proved) {
            // Each interval the value can lie in: `0`, `from 1 to 9`, `at least 3`.
            let known = self.known_of(if cond.subject == Subject::It { ty } else { Ty::Unit }, &subject);
            let why = if known.intersect(&cond.set).is_empty() {
                let spans: Vec<String> = known.0.iter().map(|&(lo, hi)| span_text(lo, hi)).collect();
                format!("{what} is {}", spans.join(" or "))
            } else {
                format!("what is known here about {what} rules it out")
            };
            let a = article(&cond.name);
            self.error_help(
                range,
                format!("this is never {a} `{}`: {why}", cond.name),
                format!("{a} `{}` meets `{}`", cond.name, cond.text),
            );
            return value;
        }
        // let tmp = value; require(test, "..."); tmp
        let tmp = self.temp(ty);
        let test = self.test_of(tmp, ty, &cond.set, cond.subject, range);
        let read = self.read_subject(tmp, ty, cond.subject, range);
        let text =
            format!("this is not {} `{}`, which meets `{}`: {what} is ", article(&cond.name), cond.name, cond.text);
        let message =
            self.alloc(ExprKind::Interp(vec![InterpPart::Text(text), InterpPart::Expr(read)]), Ty::Str, range);
        let check = self.alloc(ExprKind::Builtin(Builtin::Require, vec![test, message]), Ty::Unit, range);
        let tail = self.alloc(ExprKind::Local(tmp), ty, range);
        let stmts = vec![Stmt::Let { local: tmp, init: Some(value) }, Stmt::Expr(check)];
        self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty, range)
    }

    /// `tmp`, or its count.
    fn read_subject(&mut self, tmp: LocalId, ty: Ty, subject: Subject, range: TextRange) -> ExprId {
        let read = self.alloc(ExprKind::Local(tmp), ty, range);
        match subject {
            Subject::It => read,
            Subject::Count => self.member_of(read, "count", range, range),
        }
    }

    /// Whether the subject of `tmp` is in `set`: an `or` of its intervals,
    /// each written with the ends its type does not already give.
    fn test_of(&mut self, tmp: LocalId, ty: Ty, set: &Set, subject: Subject, range: TextRange) -> ExprId {
        let (least, most, number) = match (subject, ty) {
            (Subject::It, Ty::Int(t)) => (t.min().max(LEAST), t.max().min(MOST), ty),
            _ => (0, MOST, Ty::INT),
        };
        let mut test: Option<ExprId> = None;
        for &(lo, hi) in &set.0 {
            let mut part: Option<ExprId> = None;
            let ends: &[(BinOp, i128)] = match () {
                _ if lo == hi => &[(BinOp::Eq, lo)],
                _ if lo <= least && hi >= most => &[],
                _ if lo <= least => &[(BinOp::Le, hi)],
                _ if hi >= most => &[(BinOp::Ge, lo)],
                _ => &[(BinOp::Ge, lo), (BinOp::Le, hi)],
            };
            for &(op, n) in ends {
                let read = self.read_subject(tmp, ty, subject, range);
                let lit = self.alloc(ExprKind::Lit(Lit::Int(n)), number, range);
                let one = self.alloc(ExprKind::Binary(op, read, lit), Ty::Bool, range);
                part = Some(match part {
                    Some(p) => self.alloc(ExprKind::Logic(Logic::And, p, one), Ty::Bool, range),
                    None => one,
                });
            }
            let part = part.unwrap_or_else(|| self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range));
            test = Some(match test {
                Some(t) => self.alloc(ExprKind::Logic(Logic::Or, t, part), Ty::Bool, range),
                None => part,
            });
        }
        test.unwrap_or_else(|| self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range))
    }

    /// The arguments written in a call of `func` meet the conditions of
    /// its parameters.
    pub(super) fn hold_arguments(&mut self, func: FuncId, written: &mut [(usize, ExprId)]) {
        if self.cx.hir.param_conds.is_empty() {
            return;
        }
        for (i, arg) in written.iter_mut() {
            if let Some(&c) = self.cx.hir.param_conds.get(&(func, *i)) {
                *arg = self.hold(*arg, c);
            }
        }
    }

    /// What the function gives meets the condition of its result type:
    /// each branch of an `if` and the last value of a block on their own,
    /// so a constant is proved where another branch is checked.
    pub(super) fn hold_result(&mut self, e: ExprId) -> ExprId {
        let Some(&c) = self.cx.hir.ret_conds.get(&self.func) else { return e };
        if self.ty(e) == Ty::Never {
            return e;
        }
        match self.kind(e).clone() {
            ExprKind::If { cond, then, els: Some(els) } => {
                let (then, els) = (self.hold_result(then), self.hold_result(els));
                self.body.exprs[e.0 as usize].kind = ExprKind::If { cond, then, els: Some(els) };
                e
            }
            ExprKind::Block { stmts, tail: Some(tail) } => {
                let tail = self.hold_result(tail);
                self.body.exprs[e.0 as usize].kind = ExprKind::Block { stmts, tail: Some(tail) };
                e
            }
            _ => self.hold(e, c),
        }
    }
}

/// `a` or `an`, before the name of a type.
pub(super) fn article(name: &str) -> &'static str {
    if name.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

/// `5`, `from 1 to 9`, `at most 9`, `at least 1`.
fn span_text(lo: i128, hi: i128) -> String {
    match (lo <= LEAST, hi >= MOST) {
        _ if lo == hi => lo.to_string(),
        (true, true) => "any number".to_string(),
        (true, false) => format!("at most {hi}"),
        (false, true) => format!("at least {lo}"),
        (false, false) => format!("from {lo} to {hi}"),
    }
}
