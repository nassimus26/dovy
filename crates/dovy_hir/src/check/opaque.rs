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
use std::rc::Rc;

use dovy_syntax::TextRange;

use super::BodyCk;
use super::contract::Pledge;
use super::flow::{Flow, State};
use super::infer::Infer;
use super::known::{Linear, said_with};
use super::prove::{Exact, Fact, Facts, Form, Ineq};
use crate::contracts::{Called, Clause, Given, Said};
use crate::{ExprId, ExprKind, FuncId, Lit, LocalId, Ty};

/// The first number of the places that stand for a call of a predicate.
pub(crate) const CALLED: usize = 1 << 32;

/// The local that stands for what an `if` or a `match` gives, where its
/// branches meet.
const GIVEN: LocalId = LocalId(u32::MAX);

/// That the call at `place` gave `true`.
pub(crate) fn said_true(place: usize) -> Form {
    Form::One(Ineq { terms: vec![(place, -1)], k: Exact::new(-1) })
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
enum Name {
    Local(LocalId),
    At(ExprId),
}

/// The values and the calls of a body. Nothing is kept while no function
/// is called by a clause.
#[derive(Default)]
pub(super) struct Opaque {
    pub on: bool,
    names: Vec<Name>,
    calls: Vec<(FuncId, Vec<Arg>)>,
    /// The value each expression gave when it was last read.
    pub given: std::collections::HashMap<ExprId, Arg>,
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
}

impl Flow<'_, '_> {
    /// `l` holds a value nothing is known of.
    pub(super) fn renew(&mut self, l: LocalId) {
        if self.opaque.on {
            let v = self.opaque.fresh(Name::Local(l));
            self.st.values.insert(l, Arg::Value(v));
        }
    }

    /// `l` holds what `e` gave.
    pub(super) fn holds_value(&mut self, l: LocalId, e: ExprId) {
        if let Some(&v) = self.opaque.given.get(&e).filter(|_| self.opaque.on) {
            self.st.values.insert(l, v);
        }
    }

    /// Notes the value `e` was just computed to.
    pub(super) fn note_value(&mut self, e: ExprId) {
        if !self.opaque.on || self.opaque.given.contains_key(&e) {
            return;
        }
        let known = match *self.ck.kind(e) {
            ExprKind::Lit(Lit::Int(n)) => Some(Arg::Number(n)),
            ExprKind::Local(l) if self.readable(l) => self.st.values.get(&l).copied(),
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.opaque.given.get(&x).copied(),
            ExprKind::Block { tail: Some(x), .. } => self.opaque.given.get(&x).copied(),
            _ => None,
        };
        let v = known.unwrap_or_else(|| Arg::Value(self.opaque.fresh(Name::At(e))));
        self.opaque.given.insert(e, v);
    }

    /// The branch that ends here gives what `e` gave.
    pub(super) fn gives(&mut self, e: ExprId) {
        self.holds_value(GIVEN, e);
    }

    /// `e` gives what the branches that met here gave.
    pub(super) fn given_by_branches(&mut self, e: ExprId) {
        if let Some(v) = self.st.values.remove(&GIVEN) {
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
        if args.iter().any(|a| !lasting(&self.ck.cx.hir, self.ck.ty(a.1))) {
            return None;
        }
        let args = args.iter().map(|a| self.opaque.given.get(&a.1).copied()).collect::<Option<_>>()?;
        Some(said_true(self.opaque.call(func, args)))
    }

    /// The places of the calls of `c`, where `value` gives what a
    /// parameter or the result (`None`) holds.
    pub(super) fn calls_of(&mut self, c: &Clause, value: impl Fn(&Self, Option<usize>) -> Option<Arg>) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for call in &c.calls {
            let of = |g: &Given| match *g {
                Given::Param(i) => value(self, Some(i)),
                Given::Result => value(self, None),
                Given::Number(n) => Some(Arg::Number(n)),
            };
            let args = call.args.iter().map(of).collect::<Option<_>>()?;
            out.push(self.opaque.call(call.func?, args));
        }
        Some(out)
    }

    /// What the parameters of the function hold in its body.
    pub(super) fn own_value(&self, i: usize) -> Option<Arg> {
        let l = self.ck.body.params[i];
        self.st.values.get(&l).copied().filter(|_| self.readable(l))
    }

    /// The clause `c` a call must meet, which has an opaque part: known
    /// here, or an error, since the compiler never runs a predicate the
    /// program did not write there.
    pub(super) fn pledged_opaque(&mut self, c: &Clause, pledge: &Pledge, each: Option<Vec<Linear>>) {
        let calls = self.calls_of(c, |f, i| f.st.values.get(&pledge.args[i?]?.0).copied());
        let goal = each.zip(calls).and_then(|(each, calls)| said_with(&c.form, &each, &calls));
        let known = !self.st.live || goal.as_ref().is_some_and(|g| self.st.knows(g));
        if self.trying > 0 {
            return;
        }
        if crate::facts_report::asked() {
            let facts = goal.as_ref().map_or(Vec::new(), |g| self.said_of(g));
            crate::facts_report::record(self.ck.entry(pledge.call, "", c.text.clone(), known, facts));
        }
        if !known {
            self.ck.not_known(c, pledge);
        }
    }

    /// The facts that name a call `goal` names, with where each was learned.
    pub(super) fn said_of(&self, goal: &Form) -> Vec<(String, u32)> {
        let named = goal.places();
        let about = |f: &&Rc<Fact>| f.places().iter().any(|p| named.contains(p));
        let said = self.st.said.list.iter().filter(about).map(|f| (self.shown(&f.form), f.at));
        said.chain(self.st.facts.list.iter().filter(about).filter(|f| f.at != super::prove::BY_TYPE).map(|f| (self.shown(&f.form), f.at)))
            .collect()
    }

    /// `isOrdered(xs)`, or `not isOrdered(xs)`.
    pub(super) fn shown_call(&self, i: &Ineq) -> String {
        let (func, args) = &self.opaque.calls[i.terms[0].0 - CALLED];
        let args: Vec<String> = args
            .iter()
            .map(|a| match *a {
                Arg::Number(n) => n.to_string(),
                Arg::Value(v) => match self.opaque.names[v as usize] {
                    Name::Local(GIVEN) => "...".into(),
                    Name::Local(l) if self.ck.body.locals[l.0 as usize].name == "<temp>" => "...".into(),
                    Name::Local(l) => self.ck.body.locals[l.0 as usize].name.clone(),
                    Name::At(e) => crate::facts_report::text_at(self.ck.range(e)),
                },
            })
            .collect();
        let not = if i.terms[0].1 > 0 { "not " } else { "" };
        format!("{not}{}({})", self.ck.short_name(*func), args.join(", "))
    }

    /// The values and the opaque facts where `a` and `b` meet: a local
    /// that holds two values holds a new one, of which is known what was
    /// known of both.
    pub(super) fn meet_opaque(&mut self, a: &State, b: &State, out: &mut State) {
        if !self.opaque.on {
            return;
        }
        let mut made: BTreeMap<(u32, u32), Arg> = BTreeMap::new();
        for (&l, &x) in &a.values {
            let Some(&y) = b.values.get(&l) else { continue };
            let v = match (x, y) {
                _ if x == y => x,
                (Arg::Value(x), Arg::Value(y)) => {
                    let opaque = &mut self.opaque;
                    *made.entry((x, y)).or_insert_with(|| Arg::Value(opaque.fresh(Name::Local(l))))
                }
                _ => Arg::Value(self.opaque.fresh(Name::Local(l))),
            };
            out.values.insert(l, v);
        }
        let mut said = Facts { list: Vec::new(), now: a.said.now };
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
        Some(Form::One(Ineq { terms: vec![(self.opaque.call(func, args), c)], k: i.k }))
    }
}

impl BodyCk<'_> {
    /// Reports a clause with an opaque part that is not a fact at a call.
    pub(super) fn not_known(&mut self, c: &Clause, pledge: &Pledge) {
        let name = self.short_name(pledge.func);
        // The test, with the caller's own names, where every argument has one.
        let named = |g: &Given| match *g {
            Given::Param(i) => match *self.kind(pledge.args[i]?.1) {
                ExprKind::Local(l) => {
                    Some(self.body.locals[l.0 as usize].name.clone()).filter(|n| n != "<temp>")
                }
                _ => None,
            },
            Given::Number(n) => Some(n.to_string()),
            Given::Result => None,
        };
        let test = match (&c.said, c.calls.as_slice()) {
            (Said::Call(_), [call]) => {
                let args = call.args.iter().map(named).collect::<Option<Vec<_>>>();
                args.map(|a| format!("{}({})", call.name, a.join(", ")))
            }
            _ => None,
        };
        let help = match test {
            Some(t) => format!("test it before the call: `if {t} {{ ... }}`, or `require({t})`"),
            None => format!("keep each argument in a `let`, and test `{}` on them before the call", c.text),
        };
        self.error_help(pledge.call, format!("`{name}` requires `{}`, which is not known here", c.text), help);
    }

    /// The call of a predicate that a clause makes, on these arguments.
    pub(super) fn call_predicate(&mut self, call: &Called, args: Vec<ExprId>, range: TextRange) -> ExprId {
        let Some(func) = call.func else { return self.error_expr(range) };
        let def = &self.cx.hir.funcs[func.0 as usize];
        let (generics, params) = (def.generics.clone(), def.params.clone());
        let mut inf = Infer::new(&generics);
        for (p, a) in params.iter().zip(&args) {
            inf.unify(&self.cx.hir, p.ty, self.ty(*a));
        }
        let targs = inf.solution();
        self.check_bounds(&call.name, &generics, &targs, range);
        let args = args.into_iter().enumerate().collect();
        self.alloc(ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs }, Ty::Bool, range)
    }
}

/// Whether what a predicate said of a value of the type `ty` stays true:
/// it is made, at every depth, of numbers, strings, enums, plain
/// collections, value types and classes that are not `open` and have only
/// `let` fields (32.5).
pub(crate) fn lasting(hir: &crate::Hir, ty: Ty) -> bool {
    fn walk(hir: &crate::Hir, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        if seen.contains(&ty) {
            return true;
        }
        seen.push(ty);
        if let Some(inner) = hir.inner(ty) {
            return walk(hir, inner, seen);
        }
        let Some((adt, args)) = hir.adt_of(ty) else {
            return matches!(
                ty,
                Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str | Ty::Unit | Ty::Never | Ty::Null | Ty::Error
            );
        };
        let def = &hir.adts[adt.0 as usize];
        let args: Vec<Ty> = args.to_vec();
        if hir.adt_packages.get(adt.0 as usize).is_some_and(|p| p == "std") || in_prelude(hir, adt) {
            // The storage of a plain collection is its own.
            let plain = ["List", "Map", "Set", "Array"].contains(&def.name.as_str());
            return if plain || def.kind == crate::AdtKind::Enum || def.kind == crate::AdtKind::Value && def.generics.is_empty() {
                args.iter().all(|a| walk(hir, *a, seen))
            } else {
                false
            };
        }
        let class = def.kind == crate::AdtKind::Class;
        if def.shared || def.open || def.parent.is_some() {
            return false;
        }
        let known: Vec<_> = def.generics.iter().copied().zip(args).collect();
        let fields = def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields));
        let mut tys = Vec::new();
        for f in fields {
            if f.weak || class && f.mutable {
                return false;
            }
            tys.push(f.ty);
        }
        tys.into_iter().all(|t| match t {
            Ty::Param(p) => known.iter().find(|k| k.0 == p).is_some_and(|k| walk(hir, k.1, seen)),
            t => walk_with(hir, t, &known, seen),
        })
    }
    /// A field's type that may name the parameters of its owner: each
    /// argument is judged where it stands.
    fn walk_with(hir: &crate::Hir, ty: Ty, known: &[(crate::ParamId, Ty)], seen: &mut Vec<Ty>) -> bool {
        if !hir.has_params(ty) {
            return walk(hir, ty, seen);
        }
        if let Ty::Param(p) = ty {
            return known.iter().find(|k| k.0 == p).is_some_and(|k| walk(hir, k.1, seen));
        }
        if let Some(inner) = hir.inner(ty) {
            return walk_with(hir, inner, known, seen);
        }
        match hir.adt_of(ty) {
            Some((adt, args)) => {
                let plain = ["List", "Map", "Set", "Array"].contains(&hir.adts[adt.0 as usize].name.as_str());
                plain && in_prelude(hir, adt) && args.to_vec().iter().all(|a| walk_with(hir, *a, known, seen))
            }
            None => false,
        }
    }
    fn in_prelude(hir: &crate::Hir, adt: crate::AdtId) -> bool {
        hir.funcs.get(hir.adts[adt.0 as usize].ctor.0 as usize).is_some_and(|f| f.span.file == hir.prelude_file)
    }
    walk(hir, ty, &mut Vec::new())
}
