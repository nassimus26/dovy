// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Opaque conditions (chapter 32.7): `requires isOrdered(xs)`. The compiler
//! carries what a predicate function said, and never reasons about it.
//!
//! Every value a local holds here has a number, which `let ys = xs` shares
//! and any change of `xs` replaces. A predicate called on such values is a
//! place of its own, numbered from `CALLED`, that is 1 where the predicate
//! held: so `and`, `or` and `not` need nothing new, and since a value never
//! changes, neither does what is known of it. The facts that name such a
//! place are a list of their own, which no proof about numbers reads.

use std::collections::BTreeMap;
// The editor checks on a thread of its own, which takes the facts with it.
use std::sync::Arc as Rc;

use dovy_syntax::TextRange;
use smallvec::smallvec;

use super::BodyCk;
use super::contract::Pledge;
use super::flow::{Flow, State};
use super::infer::Infer;
use super::known::Linear;
use super::prove::{Exact, Fact, Facts, Form, Ineq};
use super::typetest::a;
use crate::collect::{Cx, Item, RetState};
use crate::contracts::{Called, Clause, Given, Said};
use crate::{AdtId, AdtKind, Diagnostic, ExprId, ExprKind, FuncId, Hir, Lit, LocalId, Ty};

/// The first number of the places that stand for a call of a predicate.
pub(crate) const CALLED: usize = 1 << 32;

/// The local that stands for what an `if` or a `match` gives, where its
/// branches meet.
const GIVEN: LocalId = LocalId(u32::MAX);

/// That the call at `place` gave `true`.
pub(crate) fn said_true(place: usize) -> Form {
    Form::One(Ineq { terms: smallvec![(place, -1)], k: Exact::new(-1) })
}

/// The function that stands for `==`: its two arguments are the same text,
/// or the same variant of an enum.
const SAME: FuncId = FuncId(u32::MAX);

/// The text `s` as a message writes it. A long one, or one with an escape,
/// is not shown.
pub(super) fn shown_text(s: &str) -> String {
    if s.len() > 40 || s.chars().any(|c| c.is_control() || "\"\\$".contains(c)) {
        return "\u{1}".into();
    }
    format!("\"{s}\"")
}

/// Whether a part of `f` is a call of a predicate.
pub(super) fn is_opaque(f: &Form) -> bool {
    f.places().into_iter().any(|p| p >= CALLED)
}

/// What a predicate is called with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arg {
    /// A value, by its number.
    Value(u32),
    Number(i128),
}

/// How a value is named in the listing.
#[derive(Debug, Clone, Copy)]
pub(super) enum Name {
    Local(LocalId),
    At(ExprId),
    /// A text, or a variant without fields: its number among those written
    /// in the source.
    Written(u32),
}

/// The values and the calls of a body. Nothing is kept while no function
/// is called by a clause, and no test could be settled by another `==`.
#[derive(Default)]
pub(super) struct Opaque {
    pub on: bool,
    pub names: Vec<Name>,
    pub calls: Vec<(FuncId, Vec<Arg>)>,
    /// The value each expression gave when it was last read.
    pub given: std::collections::HashMap<ExprId, Arg>,
    /// The texts and the variants written in the source.
    pub written: std::collections::HashMap<Written, u32>,
    /// How each of these is written.
    pub texts: Vec<String>,
}

/// A value written in the source, which differs from every other one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Written {
    Text(String),
    Variant(AdtId, usize),
}

impl Opaque {
    fn fresh(&mut self, name: Name) -> u32 {
        self.names.push(name);
        self.names.len() as u32 - 1
    }

    /// The place of a call.
    fn call(&mut self, func: FuncId, args: Vec<Arg>) -> usize {
        let call = (func, args);
        CALLED
            + self.calls.iter().position(|c| *c == call).unwrap_or_else(|| {
                self.calls.push(call);
                self.calls.len() - 1
            })
    }
}

impl State {
    /// `f` is a fact from here on.
    pub(super) fn learn(&mut self, f: &Form) {
        match f {
            Form::All(parts) => parts.iter().for_each(|p| self.learn(p)),
            _ if is_opaque(f) => {
                self.said.now = self.facts.now;
                self.said.add(f);
            }
            _ => self.facts.add(f),
        }
    }

    /// Whether `goal`, which has an opaque part, is known: each part of an
    /// `and`, and of an `or` one part or the whole as it stands.
    pub(super) fn knows(&self, goal: &Form) -> bool {
        if !is_opaque(goal) {
            return self.facts.prove(goal).proved;
        }
        match goal.normal(false) {
            Form::All(parts) => parts.iter().all(|p| self.knows(p)),
            Form::Any(parts) => {
                parts.iter().any(|p| self.knows(p)) || self.said.list.iter().any(|f| f.form == Form::Any(parts.clone()))
            }
            one => self.said.list.iter().any(|f| f.form == one),
        }
    }

    /// Whether `goal` is known not to hold.
    pub(super) fn refutes(&self, goal: &Form) -> bool {
        if is_opaque(goal) { self.knows(&goal.contrary()) } else { self.facts.refutes(goal) }
    }
}

impl Flow<'_, '_> {
    /// `l`, or the field of it at `path`, was changed: it holds another
    /// value, and so do its parts and what it is a part of.
    pub(super) fn forget_said(&mut self, l: LocalId, path: &[usize]) {
        self.st.values.retain(|k, _| k.0 != l || !(k.1.starts_with(path) || path.starts_with(&k.1)));
    }

    /// `at` holds what `e` gave.
    pub(super) fn holds_value(&mut self, at: (LocalId, Vec<usize>), e: Option<ExprId>) {
        if let Some(&v) = e.and_then(|e| self.opaque.given.get(&e)) {
            // The listing names a value by the first variable that holds it.
            let named = |l: LocalId| l != GIVEN && self.ck.body.locals[l.0 as usize].name != "<temp>";
            if let Arg::Value(n) = v
                && at.1.is_empty()
                && named(at.0)
                && !matches!(self.opaque.names[n as usize], Name::Local(l) if named(l))
                && !self.is_of_source(v)
            {
                self.opaque.names[n as usize] = Name::Local(at.0);
            }
            self.st.values.insert(at, v);
        }
    }

    /// The value `at` holds. A new one of a variable that can change meets
    /// the condition of its type, as each of its values does.
    fn held(&mut self, at: (LocalId, Vec<usize>), name: Name) -> Arg {
        match self.st.values.get(&at) {
            Some(v) => *v,
            None => {
                let v = Arg::Value(self.opaque.fresh(name));
                let l = at.0;
                let whole = at.1.is_empty();
                self.st.values.insert(at, v);
                if whole
                    && let Some(c) = self.ck.kept_cond(l)
                    && !self.ck.cx.hir.conds[c as usize].opaque.is_empty()
                {
                    let what = self.read(l, self.ck.body.locals[l.0 as usize].ty);
                    self.meets_opaque(c, Some(v), what.as_ref());
                }
                v
            }
        }
    }

    /// Notes the value `e` was just computed to.
    pub(super) fn note_value(&mut self, e: ExprId) {
        if !self.opaque.on || self.opaque.given.contains_key(&e) {
            return;
        }
        let known = match *self.ck.kind(e) {
            ExprKind::Lit(Lit::Int(n)) => Some(Arg::Number(n)),
            ExprKind::Local(l) if self.is_place(l) => Some(self.held((l, Vec::new()), Name::Local(l))),
            ExprKind::Field { .. } | ExprKind::Call { .. } => self.field_path(e).map(|at| self.held(at, Name::At(e))),
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.opaque.given.get(&x).copied(),
            ExprKind::Block { tail: Some(x), .. } => self.opaque.given.get(&x).copied(),
            _ => None,
        };
        let v = known.unwrap_or_else(|| Arg::Value(self.opaque.fresh(Name::At(e))));
        self.opaque.given.insert(e, v);
    }

    /// The branch that ends here gives what `e` gave.
    pub(super) fn gives(&mut self, e: ExprId) {
        if self.st.live {
            self.holds_value((GIVEN, Vec::new()), Some(e));
        }
    }

    /// `e` gives what the branches that met here gave.
    pub(super) fn given_by_branches(&mut self, e: ExprId) {
        if let Some(v) = self.st.values.remove(&(GIVEN, Vec::new())) {
            self.opaque.given.insert(e, v);
        }
    }

    /// The call of a predicate `e`, just evaluated: what it says.
    pub(super) fn predicate(&mut self, e: ExprId) -> Option<Form> {
        let ExprKind::Call { func, receiver: None, ref args, .. } = *self.ck.kind(e) else { return None };
        if !self.ck.cx.hir.predicates.contains(&func) {
            return None;
        }
        let mut args = args.clone();
        args.sort_by_key(|a| a.0);
        if args.iter().any(|a| !self.lasts(a.1)) {
            return None;
        }
        let args = args.iter().map(|a| self.opaque.given.get(&a.1).copied()).collect::<Option<_>>()?;
        Some(said_true(self.opaque.call(func, args)))
    }

    /// The value of `w`, written in the source.
    pub(super) fn written(&mut self, w: Written) -> Arg {
        if let Some(&n) = self.opaque.written.get(&w) {
            return Arg::Value(n);
        }
        let text = match &w {
            Written::Text(s) => shown_text(s),
            Written::Variant(a, v) => {
                let def = self.ck.cx.hir.adt(*a);
                format!("{}.{}", def.name, def.variants[*v].name)
            }
        };
        self.opaque.texts.push(text);
        let n = self.opaque.fresh(Name::Written(self.opaque.texts.len() as u32 - 1));
        self.opaque.written.insert(w, n);
        Arg::Value(n)
    }

    /// That `v` is `w`, a value written in the source: it is then none of
    /// the others, which is said of the one it is known to be.
    pub(super) fn is_written_as(&mut self, v: Arg, w: Arg) -> Form {
        let is = said_true(self.opaque.call(SAME, vec![v, w]));
        let known = |f: &Rc<Fact>| {
            let Form::One(i) = &f.form else { return None };
            let (func, args) = self.opaque.calls.get(i.terms[0].0.checked_sub(CALLED)?)?;
            let other = *func == SAME && i.terms[0].1 < 0 && args[0] == v && args[1] != w;
            (other && self.is_of_source(args[1])).then(|| f.form.contrary())
        };
        match self.st.said.list.iter().find_map(known) {
            Some(not) => Form::All(vec![is, not]),
            None => is,
        }
    }

    fn is_of_source(&self, v: Arg) -> bool {
        matches!(v, Arg::Value(n) if matches!(self.opaque.names[n as usize], Name::Written(_)))
    }

    /// What `a == b` says when it compares two texts or two enums: what is
    /// known where it holds, and that they are the same, alone, when this
    /// is kept. `counts` are the lengths of two texts.
    pub(super) fn same(
        &mut self,
        a: ExprId,
        b: ExprId,
        counts: Option<(Linear, Linear)>,
    ) -> Option<(Form, Option<Form>)> {
        let lengths = counts.and_then(|(a, b)| a.equals(&b));
        if [a, b].iter().any(|e| matches!(self.ck.kind(*e), ExprKind::Lit(Lit::Str(s)) if s.is_empty())) {
            return lengths.map(|f| (f.clone(), Some(f)));
        }
        if !self.opaque.on {
            return lengths.map(|f| (f, None));
        }
        let source = [a, b].map(|e| written_at(self.ck, e).map(|w| self.written(w)));
        let is = match source {
            [Some(_), Some(_)] => return None,
            [None, Some(w)] => self.is_written_as(*self.opaque.given.get(&a)?, w),
            [Some(w), None] => self.is_written_as(*self.opaque.given.get(&b)?, w),
            [None, None] => {
                let ty = self.ck.ty(a);
                let (Arg::Value(x), Arg::Value(y)) = (*self.opaque.given.get(&a)?, *self.opaque.given.get(&b)?) else {
                    return None;
                };
                if x == y || ty != Ty::Str && !self.ck.cx.hir.adt_of(ty).is_some_and(|(a, _)| is_plain(self.ck, a)) {
                    return None;
                }
                said_true(self.opaque.call(SAME, vec![Arg::Value(x.min(y)), Arg::Value(x.max(y))]))
            }
        };
        let whole = match lengths {
            // Where they are the same, so are their lengths.
            Some(f) if !self.st.knows(&is) => Form::All(vec![is.clone(), f]),
            _ => is.clone(),
        };
        Some((whole, Some(is)))
    }

    fn lasts(&mut self, e: ExprId) -> bool {
        let ty = self.ck.ty(e);
        let hir = &mut self.ck.cx.hir;
        let plain: Vec<AdtId> = [hir.list, hir.map, hir.set, hir.array].into_iter().flatten().collect();
        lasting(hir, &plain, ty)
    }

    /// The places of the calls of `c`, where `value` gives what a
    /// parameter or the result (`None`) holds.
    pub(super) fn calls_of(
        &mut self,
        c: &Clause,
        value: impl Fn(&mut Self, Option<usize>) -> Option<Arg>,
    ) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for call in &c.calls {
            let mut args = Vec::new();
            for g in &call.args {
                args.push(match *g {
                    Given::Param(i) => value(self, Some(i))?,
                    Given::Result => value(self, None)?,
                    Given::Number(n) => Arg::Number(n),
                });
            }
            out.push(self.opaque.call(call.func?, args));
        }
        Some(out)
    }

    /// What the parameters of the function hold in its body.
    pub(super) fn own_value(&mut self, i: usize) -> Option<Arg> {
        let l = self.ck.named_params()[i];
        self.local_value(l)
    }

    fn local_value(&mut self, l: LocalId) -> Option<Arg> {
        self.is_place(l).then(|| self.held((l, Vec::new()), Name::Local(l)))
    }

    /// What the variable or the field `e` holds now.
    pub(super) fn value_at(&mut self, e: ExprId) -> Option<Arg> {
        if let ExprKind::Local(l) = *self.ck.kind(e) {
            return self.local_value(l);
        }
        let at = self.field_path(e)?;
        Some(self.held(at, Name::At(e)))
    }

    /// What the call of `pledge` gives its parameter `i`: an `inout` one
    /// begins with what its place holds. With no `i`, its result.
    pub(super) fn pledged_value(&mut self, pledge: &Pledge, i: Option<usize>) -> Option<Arg> {
        let Some(i) = i else { return self.local_value(pledge.gave.flatten()?) };
        let Some((l, _)) = pledge.args[i] else { return self.value_at(pledge.places[i]?) };
        self.st.values.get(&(l, Vec::new())).copied().or_else(|| self.local_value(l))
    }

    /// The clause `c` a call must meet, which has an opaque part: known
    /// here, or an error, since the compiler never runs a predicate the
    /// program did not write there.
    pub(super) fn pledged_opaque(&mut self, c: &Clause, pledge: &Pledge, each: Option<Vec<Linear>>) {
        let calls = self.calls_of(c, |f, i| f.pledged_value(pledge, i));
        let goal = each.zip(calls).and_then(|(each, calls)| self.said_of_all(c, &each, &calls));
        let known = !self.st.live || goal.as_ref().is_some_and(|g| self.st.knows(g));
        if self.trying > 0 {
            return;
        }
        if self.ck.reports() {
            let facts = goal.as_ref().map_or(Vec::new(), |g| self.said_of(g));
            self.ck.tell(self.ck.entry("requires", pledge.call, "", c.text.clone(), known, facts));
        }
        // A predicate that was not found is reported where it is written.
        if !known && c.calls.iter().all(|c| c.func.is_some()) {
            self.ck.not_known(c, pledge);
        }
    }

    /// What the predicates of the condition `c` say of `v`, whose number or
    /// count is `what`: one for each of its clauses, where it can be said.
    pub(super) fn opaque_asked(&mut self, c: u32, v: Option<Arg>, what: Option<&Linear>) -> Vec<Option<Form>> {
        let clauses = self.ck.cx.hir.conds[c as usize].opaque.clone();
        let mut out = Vec::new();
        for c in &clauses {
            let each = c.named.iter().map(|_| what.cloned()).collect::<Option<Vec<_>>>();
            let each = each.and_then(|each| self.parted(c, each));
            let calls = self.calls_of(c, |_, _| v);
            let each = each.and_then(|each| self.parted(c, each));
            out.push(each.zip(calls).and_then(|(each, calls)| self.said_of_all(c, &each, &calls)));
        }
        out
    }

    /// `v` meets the condition `c`: what its predicates say is a fact.
    pub(super) fn meets_opaque(&mut self, c: u32, v: Option<Arg>, what: Option<&Linear>) {
        for f in self.opaque_asked(c, v, what).into_iter().flatten() {
            self.st.learn(&f);
        }
    }

    /// The local `l` has begun, and holds its value: what the predicates of
    /// its type say of it.
    pub(super) fn begun(&mut self, l: LocalId) {
        for (_, c) in self.ck.met.clone().into_iter().filter(|m| m.0 == l) {
            if self.ck.cx.hir.conds[c as usize].opaque.is_empty() || !self.is_place(l) {
                continue;
            }
            let what = self.read(l, self.ck.body.locals[l.0 as usize].ty);
            let v = self.held((l, Vec::new()), Name::Local(l));
            self.meets_opaque(c, Some(v), what.as_ref());
        }
    }

    /// The facts that name a call `goal` names, with where each was learned.
    pub(super) fn said_of(&self, goal: &Form) -> Vec<(String, u32)> {
        let named = goal.places();
        let about = |f: &&Rc<Fact>| f.places().iter().any(|p| named.contains(p));
        let said = self.st.said.list.iter().filter(about).map(|f| (self.shown(&f.form), f.at));
        said.chain(
            self.st
                .facts
                .list
                .iter()
                .filter(about)
                .filter(|f| f.at != super::prove::BY_TYPE)
                .map(|f| (self.shown(&f.form), f.at)),
        )
        .collect()
    }

    /// `isOrdered(xs)`, or `not isOrdered(xs)`.
    pub(super) fn shown_call(&self, i: &Ineq) -> String {
        let (func, args) = &self.opaque.calls[i.terms[0].0 - CALLED];
        let shown: Vec<String> = args
            .iter()
            .map(|a| match *a {
                Arg::Number(n) => n.to_string(),
                Arg::Value(v) => match self.opaque.names[v as usize] {
                    Name::Local(GIVEN) => "...".into(),
                    Name::Local(l) if self.ck.body.locals[l.0 as usize].name == "<temp>" => "...".into(),
                    Name::Local(l) => self.ck.body.locals[l.0 as usize].name.clone(),
                    Name::At(e) => crate::facts_report::text_at(self.ck.range(e)),
                    Name::Written(n) => self.opaque.texts[n as usize].clone(),
                },
            })
            .collect();
        let no = i.terms[0].1 > 0;
        if *func == SAME {
            return shown.join(if no { " != " } else { " == " });
        }
        format!("{}{}({})", if no { "not " } else { "" }, self.ck.short_name(*func), shown.join(", "))
    }

    /// The values and the opaque facts where `a` and `b` meet: a local
    /// that holds two values holds a new one, of which is known what was
    /// known of both.
    pub(super) fn meet_opaque(&mut self, a: &State, b: &State, out: &mut State) {
        if !self.opaque.on {
            return;
        }
        let mut made: BTreeMap<(u32, u32), Arg> = BTreeMap::new();
        for (at, &x) in &a.values {
            let l = at.0;
            let Some(&y) = b.values.get(at) else { continue };
            let v = match (x, y) {
                _ if x == y => x,
                (Arg::Value(x), Arg::Value(y)) => {
                    let opaque = &mut self.opaque;
                    *made.entry((x, y)).or_insert_with(|| Arg::Value(opaque.fresh(Name::Local(l))))
                }
                _ => Arg::Value(self.opaque.fresh(Name::Local(l))),
            };
            out.values.insert(at.clone(), v);
        }
        let mut said = Facts { now: a.said.now, ..Facts::default() };
        for (mine, theirs) in [(a, b), (b, a)] {
            for f in &mine.said.list {
                if theirs.knows(&f.form) {
                    said.add_one(f.clone());
                }
            }
        }
        for (&(x, y), &v) in &made {
            for f in &a.said.list {
                if let (Some(moved), Some(other)) = (self.about(&f.form, x, v), self.about(&f.form, x, Arg::Value(y)))
                    && b.knows(&other)
                {
                    said.add_one(Rc::new(Fact { form: moved, at: f.at }));
                }
            }
        }
        out.said = said;
    }

    /// `f`, one call that names the value `old`, said of `new` instead.
    fn about(&mut self, f: &Form, old: u32, new: Arg) -> Option<Form> {
        let Form::One(i) = f else { return None };
        let &[(place, c)] = i.terms.as_slice() else { return None };
        let (func, mut args) = self.opaque.calls[place.checked_sub(CALLED)?].clone();
        if !args.contains(&Arg::Value(old)) {
            return None;
        }
        for a in &mut args {
            if *a == Arg::Value(old) {
                *a = new;
            }
        }
        Some(Form::One(Ineq { terms: smallvec![(self.opaque.call(func, args), c)], k: i.k }))
    }
}

/// The text, or the variant without fields, that `e` writes.
pub(super) fn written_at(ck: &BodyCk, e: ExprId) -> Option<Written> {
    match ck.kind(e) {
        ExprKind::Lit(Lit::Str(s)) => Some(Written::Text(s.to_string())),
        ExprKind::Variant { adt, variant, fields } if fields.is_empty() => Some(Written::Variant(*adt, *variant)),
        _ => None,
    }
}

/// Whether no variant of the enum `a` has a field.
fn is_plain(ck: &BodyCk, a: AdtId) -> bool {
    let def = ck.cx.hir.adt(a);
    def.kind == AdtKind::Enum && def.variants.iter().all(|v| v.fields.is_empty())
}

impl BodyCk<'_> {
    /// The call `call` of a clause, where `local` holds what it names.
    pub(super) fn clause_call(
        &mut self,
        call: &Called,
        local: impl Fn(Option<usize>) -> Option<LocalId>,
        range: TextRange,
    ) -> Option<ExprId> {
        let Some(func) = call.func else { return Some(self.error_expr(range)) };
        let def = &self.cx.hir.funcs[func.0 as usize];
        let (generics, params) = (def.generics.clone(), def.params.clone());
        let mut inf = Infer::new(&generics);
        let mut args = Vec::new();
        for (i, (g, p)) in call.args.iter().zip(&params).enumerate() {
            let read = |ck: &mut Self, l: LocalId| {
                let ty = ck.body.locals[l.0 as usize].ty;
                ck.alloc(ExprKind::Local(l), ty, range)
            };
            let arg = match *g {
                Given::Param(i) => read(self, local(Some(i))?),
                Given::Result => read(self, local(None)?),
                Given::Number(n) => self.alloc(ExprKind::Lit(Lit::Int(n)), p.ty, range),
            };
            inf.unify(&self.cx.hir, p.ty, self.ty(arg));
            args.push((i, arg));
        }
        let targs = inf.solution();
        self.check_bounds(&call.name, &generics, &targs, call.range);
        let kind = ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs };
        Some(self.alloc(kind, Ty::Bool, range))
    }

    /// Reports a value that is not known to meet the condition `c`, which
    /// only a test the program writes shows.
    pub(super) fn not_met(&mut self, value: ExprId, c: u32) {
        let cond = self.cx.hir.conds[c as usize].clone();
        if self.repeats_default() || cond.opaque.iter().flat_map(|c| &c.calls).any(|c| c.func.is_none()) {
            return;
        }
        let (name, a) = (&cond.name, super::known::article(&cond.name));
        let own = match *self.kind(value) {
            ExprKind::Local(l) => Some(self.body.locals[l.0 as usize].name.clone()).filter(|n| n != "<temp>"),
            _ => None,
        };
        let help = match own {
            Some(x) => {
                format!("test it: `if {x} is {name} {{ ... }}`, or `{name}({x})`, which fails where it is not one")
            }
            None => format!("test it: `{name}(...)` runs the test, and fails where it is not one"),
        };
        let what = format!("this is not known to be {a} `{name}`, which meets `{}`", cond.text);
        self.error_help(self.range(value), what, help);
    }

    /// Reports a clause with an opaque part that is not a fact at a call.
    pub(super) fn not_known(&mut self, c: &Clause, pledge: &Pledge) {
        let name = self.short_name(pledge.func);
        // The test, with the caller's own names, where every argument has one.
        let named = |g: &Given| match *g {
            Given::Param(i) => match *self.kind(pledge.args[i].map(|a| a.1).or(pledge.places[i])?) {
                ExprKind::Local(l) => Some(self.body.locals[l.0 as usize].name.clone()).filter(|n| n != "<temp>"),
                _ => None,
            },
            Given::Number(n) => Some(n.to_string()),
            Given::Result => None,
        };
        let test = match (&c.said, c.calls.as_slice()) {
            (Said::Call(_), [call]) => {
                let args = call.args.iter().map(named).collect::<Option<Vec<_>>>();
                let it = call.args.iter().find(|a| !matches!(a, Given::Number(_)));
                match &call.of {
                    Some(of) => it.and_then(named).map(|it| format!("{it} is {of}")),
                    None => args.map(|a| format!("{}({})", call.name, a.join(", "))),
                }
            }
            _ => None,
        };
        let help = match test {
            Some(t) => format!("test it before the call: `if {t} {{ ... }}`, or `require({t})`"),
            None => format!("keep each argument in a variable, and test `{}` on them before the call", c.text),
        };
        self.error_help(pledge.call, format!("`{name}` requires `{}`, which is not known here", c.text), help);
    }
}

/// Whether what a predicate said of a value of the type `ty` stays true:
/// it is made, at every depth, of numbers, strings, enums, plain
/// collections, value types and classes that are not `open` and have only
/// `let` fields (32.5). `plain` are the prelude's collections.
pub(crate) fn lasting(hir: &mut Hir, plain: &[AdtId], ty: Ty) -> bool {
    let (mut seen, mut todo) = (Vec::new(), vec![ty]);
    while let Some(ty) = todo.pop() {
        if seen.contains(&ty) {
            continue;
        }
        seen.push(ty);
        if let Some(inner) = hir.inner(ty) {
            todo.push(inner);
            continue;
        }
        let Some((adt, args)) = hir.adt_of(ty) else {
            match ty {
                Ty::Int(_)
                | Ty::Float(_)
                | Ty::Bool
                | Ty::Char
                | Ty::Str
                | Ty::Unit
                | Ty::Never
                | Ty::Null
                | Ty::Error => continue,
                _ => return false,
            }
        };
        let args = args.to_vec();
        let def = hir.adt(adt);
        // The storage of a plain collection is its own.
        if plain.contains(&adt) {
            todo.extend(args);
            continue;
        }
        if def.shared || def.open || def.parent.is_some() {
            return false;
        }
        let known: Vec<_> = def.generics.iter().copied().zip(args).collect();
        let mut fields = Vec::new();
        for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields)) {
            if f.weak || (def.kind == AdtKind::Class && f.mutable) {
                return false;
            }
            fields.push(f.ty);
        }
        for f in fields {
            let ty = hir.subst(f, &known);
            todo.push(ty);
        }
    }
    true
}

/// Finds the functions the clauses call, once every declaration is known,
/// and refuses a call that could never be a fact.
pub(crate) fn resolve(cx: &mut Cx) {
    for i in 0..cx.hir.conds.len() {
        let mut clauses = std::mem::take(&mut cx.hir.conds[i].opaque);
        let whole = Named { func: None, params: vec![("it".into(), cx.hir.conds[i].ty)], ret: Ty::Unit };
        // Those of the alias this one names were found with it.
        for call in clauses.iter_mut().flat_map(|c| &mut c.calls) {
            let before = cx.hir.conds[..i].iter().flat_map(|c| &c.opaque).flat_map(|c| &c.calls);
            let same = before.into_iter().find(|c| (c.file, c.range) == (call.file, call.range)).map(|c| c.func);
            call.func = same.unwrap_or_else(|| predicate_of(cx, &whole, call));
            cx.hir.predicates.extend(call.func);
        }
        cx.hir.conds[i].opaque = clauses;
    }
    let mut funcs: Vec<FuncId> = cx.hir.contracts.keys().copied().collect();
    funcs.sort_by_key(|f| f.0);
    for f in funcs {
        let mut clauses = cx.hir.contracts.remove(&f).unwrap_or_default();
        let def = &cx.hir.funcs[f.0 as usize];
        let (file, ret) = (def.span.file, def.ret);
        let mut own: Vec<(String, Ty)> = def.params.iter().map(|p| (p.name.clone(), p.ty)).collect();
        own.extend(crate::contracts::fields::object_of(cx, f).map(|p| (p.name, p.ty)));
        let whole = Named { func: Some(f), params: own, ret };
        for call in clauses.iter_mut().flat_map(|c| &mut c.calls) {
            // One of the condition of a type was found with it.
            let of = |c: &&Called| call.of.is_some() && (c.file, c.range) == (call.file, call.range);
            let known = cx.hir.conds.iter().flat_map(|c| &c.opaque).flat_map(|c| &c.calls).find(of).map(|c| c.func);
            call.file.get_or_insert(file);
            call.func = known.unwrap_or_else(|| predicate_of(cx, &whole, call));
            cx.hir.predicates.extend(call.func);
        }
        cx.hir.contracts.insert(f, clauses);
    }
}

/// What the arguments of a call in a clause name.
struct Named {
    /// The function the clause is of.
    func: Option<FuncId>,
    params: Vec<(String, Ty)>,
    ret: Ty,
}

fn predicate_of(cx: &mut Cx, whole: &Named, call: &Called) -> Option<FuncId> {
    let file = call.file?;
    let name = &call.name;
    let found = match name.split_once('.') {
        None => cx.lookup(file, name),
        Some((pkg, name)) => match cx.pkgs.alias(file, pkg) {
            Some(pkg) => Some(cx.qualified_item(file, pkg, name, call.range)?),
            None => None,
        },
    };
    let refuse = |cx: &mut Cx, what: String, help: &str| {
        cx.error(file, call.range, what, Some(help.to_string()));
        None
    };
    let func = match found {
        Some(Item::Func(func)) => func,
        Some(_) => return refuse(cx, format!("`{name}` is not a function"), PURE),
        None => return refuse(cx, format!("cannot find the function `{name}`"), PURE),
    };
    let def = cx.hir.funcs[func.0 as usize].clone();
    if def.params.iter().any(|p| p.inout || p.lazy || p.variadic) {
        return refuse(
            cx,
            format!("`{name}` has an `inout`, `lazy` or variadic parameter, so a clause cannot call it"),
            PURE,
        );
    }
    if Some(func) == whole.func
        || cx.hir.contracts.contains_key(&func)
        || cx.hir.param_conds.contains_key(&(func, crate::conds::RECEIVER))
        || (0..def.params.len()).any(|i| cx.hir.param_conds.contains_key(&(func, i)))
    {
        let what = format!("`{name}` asks something of its arguments, so a clause cannot call it yet");
        return refuse(cx, what, "write a predicate that takes any value, and gives `false` where it does not hold");
    }
    if def.params.len() != call.args.len() {
        let (n, m) = (def.params.len(), call.args.len());
        let s = if n == 1 { "" } else { "s" };
        return refuse(
            cx,
            format!("`{name}` takes {n} argument{s}, and this gives {m}"),
            "a clause gives every argument",
        );
    }
    if cx.ret_state[func.0 as usize] == RetState::Known && !matches!(def.ret, Ty::Bool | Ty::Error) {
        let shown = cx.show(def.ret);
        return refuse(cx, format!("`{name}` returns `{shown}`, and a predicate returns a `Bool`"), PURE);
    }
    let plain: Vec<AdtId> = ["List", "Map", "Set", "Array"]
        .iter()
        .filter_map(|name| match cx.prelude_item(name) {
            Some(Item::Adt(id)) => Some(id),
            _ => None,
        })
        .collect();
    let mut inf = Infer::new(&def.generics);
    for (p, given) in def.params.iter().zip(&call.args) {
        let (ty, word) = match *given {
            Given::Param(i) => (whole.params[i].1, format!("`{}`", whole.params[i].0)),
            Given::Result => (whole.ret, "`result`".to_string()),
            Given::Number(n) => {
                let want = inf.apply(&mut cx.hir, p.ty);
                if !matches!(want, Ty::Int(t) if t.min() <= n && n <= t.max()) {
                    let shown = cx.show(want);
                    return refuse(cx, format!("`{name}` takes {} `{shown}` here, and this is {n}", a(&shown)), PURE);
                }
                continue;
            }
        };
        inf.unify(&cx.hir, p.ty, ty);
        let want = inf.apply(&mut cx.hir, p.ty);
        if want != ty && ty != Ty::Error && want != Ty::Error {
            let (want, ty) = (cx.show(want), cx.show(ty));
            return refuse(cx, format!("`{name}` takes {} `{want}`, and {word} is {} `{ty}`", a(&want), a(&ty)), PURE);
        }
        if !lasting(&mut cx.hir, &plain, ty) {
            let shown = cx.show(ty);
            let what = format!(
                "{word} is {} `{shown}`, whose content can change, so what `{name}` says of it is not kept",
                a(&shown)
            );
            return refuse(cx, what, LASTS);
        }
    }
    Some(func)
}

const PURE: &str = "a predicate is a function that returns a `Bool`, and depends on its arguments only (32.7)";

const LASTS: &str = "a predicate is called on numbers, strings, enums, plain collections, value types and classes with only \
                     `let` fields, and not on a type parameter (32.5)";

/// A predicate depends on its arguments only: what it does besides, itself
/// or through a call, is an error at each clause that calls it.
pub(crate) fn check_pure(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    let mut funcs: Vec<FuncId> = hir.contracts.keys().copied().collect();
    funcs.sort_by_key(|f| f.0);
    // A clause is written once, and may be taken by other functions.
    let mut seen = std::collections::HashSet::new();
    let clauses = funcs.iter().map(|f| &hir.contracts[f]).chain(hir.conds.iter().map(|c| &c.opaque));
    for all in clauses {
        for call in all.iter().flat_map(|c| &c.calls) {
            let Some(func) = call.func.filter(|_| seen.insert((call.file, call.range))) else { continue };
            let mut error = |message: String| {
                let file = call.file.unwrap_or_default();
                diags.push(Diagnostic { file, range: call.range, message, help: Some(PURE.into()) });
            };
            let ret = hir.funcs[func.0 as usize].ret;
            if ret == Ty::Error {
                continue;
            }
            if ret != Ty::Bool {
                error(format!("`{}` returns `{}`, and a predicate returns a `Bool`", call.name, hir.show(ret)));
            } else if let Some(what) = impurity(hir, func) {
                error(format!("`{}` is not a predicate: it {what}", call.name));
            }
        }
    }
}

/// What `func` does that a predicate may not, the nearest call first.
fn impurity(hir: &Hir, func: FuncId) -> Option<&'static str> {
    let (mut seen, mut at) = (vec![func], 0);
    let mut known = std::collections::HashSet::from([func]);
    while at < seen.len() {
        let def = &hir.funcs[seen[at].0 as usize];
        at += 1;
        let Some(body) = &def.body else { continue };
        let own = def.span.file != hir.prelude_file;
        // A function it was given: the call that gave it was followed.
        let given = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(l) if body.params.contains(&l));
        for e in &body.exprs {
            if let Some(what) = crate::constraints::impure(hir, &e.kind) {
                return Some(what);
            }
            match &e.kind {
                ExprKind::CallValue { callee, .. } if own && !given(*callee) => return Some("calls a function value"),
                ExprKind::Call { func, receiver, args, .. } => {
                    let of = |e: ExprId| hir.inner(body.expr(e).ty).unwrap_or(body.expr(e).ty);
                    if own && receiver.is_some_and(|r| hir.dyn_of(of(r)).is_some() || hir.is_dyn(of(r))) {
                        return Some("calls a method of an `any` value");
                    }
                    let passed = |a: ExprId| {
                        hir.fn_of(of(a)).is_some() && !given(a) && !matches!(body.expr(a).kind, ExprKind::Lambda { .. })
                    };
                    if own && args.iter().any(|a| passed(a.1)) {
                        return Some("passes on a function value");
                    }
                    if known.insert(*func) {
                        seen.push(*func);
                    }
                }
                _ => {}
            }
        }
    }
    None
}
