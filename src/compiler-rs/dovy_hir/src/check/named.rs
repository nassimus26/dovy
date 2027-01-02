// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Named facts along a body (chapter 13.6). The facts of an expression are
//! read from what it is made of when they are asked for: a call gives those
//! its result type names, and those its type parameters take from the
//! arguments. A `let`, a parameter and the names of a pattern keep them; a
//! `var` has none, since what it holds changes. Once the body is whole,
//! each argument and each result is held to the facts its type names.
//!
//! Loaded relations (24.6) are the fact `sql.Loaded`: reading a loaded one
//! gives the rows themselves, `c.orders` being a `List<Order>`, and reading
//! the rows of one known not to be loaded is an error. Of a value the
//! compiler does not follow, the relation stays a `Rel<T>`, read with
//! `.value`, which fails at run time when the rows were not read.

use dovy_syntax::TextRange;

use super::BodyCk;
use crate::named::{Depends, Known, Named, RECEIVER_FACTS, Tags, Value, loaded, on_rows, strings};
use crate::{
    AdtId, AdtKind, Annotated, ExprId, ExprKind, FuncId, FuncKind, Hir, Lit, LocalId, ParamId, PatId, PatKind, Stmt,
    TraitId, Ty,
};

/// Added to what gives a fact, where a `var` is asked for it.
const IN_VAR: &str = "; a `var` does not keep it, since it can change: keep the value in a `let`";

/// The facts found for the type parameters of a call.
#[derive(Default)]
struct Solved(Vec<(ParamId, Tags)>);

impl Solved {
    fn learn(&mut self, p: ParamId, t: Tags) {
        match self.0.iter_mut().find(|s| s.0 == p) {
            Some(s) => s.1 = std::mem::take(&mut s.1).join(t),
            None => self.0.push((p, t)),
        }
    }

    fn of(&self, p: ParamId) -> Tags {
        self.0.iter().find(|s| s.0 == p).map(|s| s.1.clone()).unwrap_or_default()
    }

    /// `pattern` is the type of a value that has the facts `t`.
    fn unify(&mut self, hir: &Hir, pattern: Ty, t: &Tags) {
        if let Some(inner) = hir.inner(pattern) {
            return self.unify(hir, inner, t);
        }
        if let Ty::Param(p) = pattern {
            return self.learn(p, t.clone());
        }
        if let Some((_, args)) = hir.adt_of(pattern) {
            for (i, a) in args.iter().enumerate() {
                self.unify(hir, *a, &t.arg(i));
            }
        }
    }

    /// The facts of a value of the type `ty`.
    fn apply(&self, hir: &Hir, ty: Ty) -> Tags {
        if let Some(inner) = hir.inner(ty) {
            return self.apply(hir, inner);
        }
        if let Ty::Param(p) = ty {
            return self.of(p);
        }
        match hir.adt_of(ty) {
            Some((adt, args)) if keeps(hir, adt) => {
                let args: Vec<Tags> = args.iter().map(|a| self.apply(hir, *a)).collect();
                let plain = args.iter().all(Tags::is_plain);
                Tags { args: if plain { Vec::new() } else { args }, ..Tags::default() }
            }
            _ => Tags::default(),
        }
    }
}

/// Whether a value of `adt` holds from then on what it was made with: a
/// value, an enum, a collection of the prelude, or a class that has only
/// `let` fields and no subclass.
fn keeps(hir: &Hir, adt: AdtId) -> bool {
    let def = hir.adt(adt);
    [hir.list, hir.map, hir.set, hir.array].contains(&Some(adt))
        || def.kind != AdtKind::Class
        || !(def.open || def.shared || def.parent.is_some() || def.fields.iter().any(|f| f.mutable))
}

/// The facts of a task or a function, whose result has the facts `t`.
fn holding(t: Tags) -> Tags {
    if t.is_plain() { t } else { Tags { args: vec![t], ..Tags::default() } }
}

fn mentions(hir: &Hir, ty: Ty, p: ParamId) -> bool {
    if let Some(inner) = hir.inner(ty) {
        return mentions(hir, inner, p);
    }
    if let Some((ps, r)) = hir.fn_of(ty) {
        return ps.iter().any(|t| mentions(hir, *t, p)) || mentions(hir, r, p);
    }
    if let Some(d) = hir.dyn_of(ty) {
        return d.args.iter().any(|t| mentions(hir, *t, p));
    }
    match hir.adt_of(ty) {
        Some((_, args)) => args.iter().any(|t| mentions(hir, *t, p)),
        None => ty == Ty::Param(p),
    }
}

/// Whether code that knows `p` only by its bounds can make another value of
/// it: a trait of its bounds has a member that gives a `Self`.
fn made_by_bounds(hir: &Hir, p: ParamId) -> bool {
    let mut todo: Vec<TraitId> = hir.params[p.0 as usize].bounds.iter().map(|b| b.trait_).collect();
    let mut at = 0;
    while at < todo.len() {
        let def = hir.trait_def(todo[at]);
        at += 1;
        if def.members.iter().any(|m| mentions(hir, hir.funcs[m.func.0 as usize].ret, def.self_param)) {
            return true;
        }
        for s in &def.supers {
            if !todo.contains(&s.trait_) {
                todo.push(s.trait_);
            }
        }
    }
    false
}

impl BodyCk<'_> {
    /// Whether a value can have a fact here at all.
    fn facts_on(&self) -> bool {
        !self.cx.hir.named_facts.is_empty()
    }

    /// `l` holds a value with the facts `t`, for as long as it is in scope.
    pub(super) fn tag(&mut self, l: LocalId, t: Tags) {
        if !t.is_plain() && !self.body.locals[l.0 as usize].mutable {
            self.tagged.insert(l, t);
        }
    }

    /// `let l: T`, which is given its value further on.
    pub(super) fn tag_later(&mut self, l: LocalId) {
        if self.facts_on() {
            self.tagged.insert(l, Tags::never());
        }
    }

    /// One of the places that give `l` its value: it has the facts that all
    /// those read so far give.
    pub(super) fn tag_given(&mut self, l: LocalId, e: ExprId) {
        if !self.facts_on() {
            return;
        }
        let t = self.tags_of(e);
        let all = self.tagged.remove(&l).unwrap_or_default().join(t);
        self.tag(l, all);
    }

    /// `l` is given what `e` gives.
    pub(super) fn tag_from(&mut self, l: LocalId, e: ExprId) {
        if self.facts_on() {
            let t = self.tags_of(e);
            self.tag(l, t);
        }
    }

    /// The facts of what `e` gives.
    pub(super) fn tags_of(&mut self, e: ExprId) -> Tags {
        if !self.facts_on() {
            return Tags::default();
        }
        if let Some(t) = self.expr_tags.get(&e) {
            return t.clone();
        }
        if matches!(self.ty(e), Ty::Never | Ty::Null) {
            return Tags::never();
        }
        let of = |ck: &mut Self, e: Option<ExprId>| e.map_or(Tags::default(), |e| ck.tags_of(e));
        match self.kind(e).clone() {
            ExprKind::Local(l) => self.tagged.get(&l).cloned().unwrap_or_default(),
            ExprKind::Lit(Lit::Null) => Tags::never(),
            ExprKind::Try(x) => self.inside(x),
            ExprKind::Elvis { value, default } => {
                // `value` whole, when the `??` may still be null.
                let v = if self.ty(value) == self.ty(e) { self.tags_of(value) } else { self.inside(value) };
                let d = self.tags_of(default);
                v.join(d)
            }
            ExprKind::Await(x) => self.tags_of(x).arg(0),
            // What a task gives, and what a lambda kept in a variable does.
            ExprKind::Async(x) => holding(self.lambda_gives(x)),
            ExprKind::Lambda { .. } => holding(self.lambda_gives(e)),
            ExprKind::CallValue { callee, .. } => self.lambda_gives(callee),
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.tags_of(x),
            ExprKind::Block { tail, .. } => of(self, tail),
            ExprKind::SafeAccess { access, .. } => self.tags_of(access),
            ExprKind::If { then, els: Some(els), .. } => {
                let (a, b) = (self.tags_of(then), self.tags_of(els));
                a.join(b)
            }
            ExprKind::Match { arms, .. } => {
                let mut all = Tags::never();
                for a in arms {
                    all = all.join(self.tags_of(a.body));
                }
                all
            }
            ExprKind::ListLit(xs) => {
                let mut all = Tags::never();
                for x in xs {
                    all = all.join(self.tags_of(x));
                }
                Tags { args: vec![all], ..Tags::default() }
            }
            ExprKind::Field { base, index } => {
                let Some((adt, _)) = self.cx.hir.adt_of(self.ty(base)) else { return Tags::default() };
                let def = self.cx.hir.adt(adt);
                let Some(ty) = def.fields.get(index).map(|f| f.ty) else { return Tags::default() };
                let (generics, t) = (def.generics.clone(), self.tags_of(base));
                let solved = Solved(generics.into_iter().enumerate().map(|(i, p)| (p, t.arg(i))).collect());
                solved.apply(&self.cx.hir, ty)
            }
            ExprKind::New { adt, fields } => {
                let def = self.cx.hir.adt(adt).clone();
                let mut solved = Solved(def.generics.iter().map(|p| (*p, Tags::never())).collect());
                for (f, x) in def.fields.iter().zip(fields) {
                    let t = self.tags_of(x);
                    solved.unify(&self.cx.hir, f.ty, &t);
                }
                Tags { args: def.generics.iter().map(|p| solved.of(*p)).collect(), ..Tags::default() }
            }
            ExprKind::Variant { adt, variant, fields } => {
                let def = self.cx.hir.adt(adt).clone();
                let mut solved = Solved(def.generics.iter().map(|p| (*p, Tags::never())).collect());
                for (i, x) in fields {
                    let t = self.tags_of(x);
                    solved.unify(&self.cx.hir, def.variants[variant].fields[i].ty, &t);
                }
                let args = def.generics.iter().map(|p| solved.of(*p)).collect();
                Tags { args, ..Tags::default() }
            }
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                let t = self.call_tags(func, receiver, &args, &defaults);
                self.expr_tags.insert(e, t.clone());
                t
            }
            _ => Tags::default(),
        }
    }

    /// The facts of the `T` in the `T?` or the `Result<T, E>` that `e` gives.
    fn inside(&mut self, e: ExprId) -> Tags {
        let t = self.tags_of(e);
        if self.cx.hir.inner(self.ty(e)).is_some() { t } else { t.arg(0) }
    }

    /// What a call gives, with what it was given.
    fn call_tags(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
    ) -> Tags {
        let def = self.cx.hir.funcs[func.0 as usize].clone();
        if let Some(t) = self.repository_loads(func, args) {
            return on_rows(&self.cx.hir, def.ret, &t);
        }
        if let Some(t) = self.query_loads(&def, receiver, args) {
            return on_rows(&self.cx.hir, def.ret, &t);
        }
        let mut solved = self.receiver_facts(func, receiver);
        for (i, a) in args {
            let Some(p) = def.params.get(*i) else { continue };
            // A type parameter that only appears elsewhere takes nothing.
            if !def.generics.iter().any(|g| mentions(&self.cx.hir, p.ty, *g)) {
                continue;
            }
            // A condition on the rows of a query is not a row.
            let of = self.cx.hir.adt_of(p.ty).map(|(a, _)| a);
            if of.is_some_and(|a| self.is_sql_type(a, "Where") || self.is_sql_type(a, "Column")) {
                continue;
            }
            match self.cx.hir.fn_of(p.ty).map(|(_, r)| r) {
                Some(r) => {
                    let t = self.lambda_gives(*a);
                    solved.unify(&self.cx.hir, r, &t);
                }
                None => {
                    let t = self.tags_of(*a);
                    solved.unify(&self.cx.hir, p.ty, &t);
                }
            }
        }
        for i in defaults {
            solved.unify(&self.cx.hir, def.params[*i].ty, &Tags::default());
        }
        for g in &def.generics {
            if made_by_bounds(&self.cx.hir, *g) {
                solved.learn(*g, Tags::default());
            }
        }
        let out = solved.apply(&self.cx.hir, def.ret);
        let out = match self.cx.hir.ret_facts.get(&func).cloned() {
            Some(said) => out.also(&self.put(&said, args)),
            None => out,
        };
        match def.kind {
            FuncKind::Ctor { adt } => {
                // A relation that is not given is not loaded.
                let fields: Vec<Ty> = self.cx.hir.adt(adt).fields.iter().map(|f| f.ty).collect();
                let known = if fields.iter().any(|t| self.is_relation(*t)) { Known::Here } else { Known::No };
                self.made_with(adt, args, Tags { known, ..Tags::default() }, out)
            }
            _ => out,
        }
    }

    /// What the type parameters of `func` take from its receiver: those of
    /// the receiver's type, and those of a trait it implements. A parameter
    /// of its own is left out, and is found from the arguments.
    fn receiver_facts(&mut self, func: FuncId, receiver: Option<ExprId>) -> Solved {
        let mut solved = Solved::default();
        let def = &self.cx.hir.funcs[func.0 as usize];
        let kind = def.kind;
        let Some(r) = receiver else { return solved };
        let (rt, t) = (self.ty(r), self.tags_of(r));
        let hir = &self.cx.hir;
        let whole: Vec<(ParamId, Tags)> = match hir.adt_of(rt) {
            Some((adt, _)) => hir.adt(adt).generics.iter().enumerate().map(|(i, p)| (*p, t.arg(i))).collect(),
            None => Vec::new(),
        };
        match kind {
            FuncKind::Extension { recv, .. } => solved.unify(hir, recv, &t),
            FuncKind::Trait { trait_, .. } => {
                let tr = hir.trait_def(trait_);
                let (generics, itself) = (tr.generics.clone(), tr.self_param);
                // The trait's arguments, in terms of the receiver's own.
                let args = hir
                    .adt_of(rt)
                    .and_then(|(adt, _)| hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == trait_))
                    .map(|i| i.trait_ref.args.clone())
                    .unwrap_or_default();
                let of = Solved(whole);
                for (i, p) in generics.into_iter().enumerate() {
                    solved.learn(p, args.get(i).map_or(Tags::default(), |a| of.apply(hir, *a)));
                }
                solved.learn(itself, Tags::default());
            }
            _ => solved.0 = whole,
        }
        solved
    }

    /// The facts of what the lambda `e` gives, when it is written there or
    /// in the `let` that `e` names.
    fn lambda_gives(&mut self, e: ExprId) -> Tags {
        match *self.kind(e) {
            ExprKind::Lambda { body, locals, .. } if !self.left_early.contains(&locals.0) => self.tags_of(body),
            ExprKind::Lambda { .. } => Tags::default(),
            _ if self.cx.hir.fn_of(self.ty(e)).is_some() => self.tags_of(e).arg(0),
            _ => Tags::default(),
        }
    }

    /// The facts of the parameters of a lambda that is about to be checked
    /// as the argument `index` of `func`: those a type parameter has from
    /// the receiver and the arguments before it. One that a lambda also
    /// gives back, as the sum of a `fold`, or that an argument not checked
    /// yet holds, has none.
    pub(super) fn facts_for_lambda(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        index: usize,
        given: &[Option<ExprId>],
    ) -> Vec<Tags> {
        if !self.facts_on() {
            return Vec::new();
        }
        let def = self.cx.hir.funcs[func.0 as usize].clone();
        let Some((takes, _)) = def.params.get(index).and_then(|p| self.cx.hir.fn_of(p.ty)) else { return Vec::new() };
        let takes = takes.to_vec();
        let mut solved = self.receiver_facts(func, receiver);
        for (i, p) in def.params.iter().enumerate() {
            let told = match self.cx.hir.fn_of(p.ty) {
                Some((_, r)) => {
                    solved.unify(&self.cx.hir, r, &Tags::default());
                    continue;
                }
                None => given.get(i).copied().flatten().map_or(Tags::default(), |e| self.tags_of(e)),
            };
            solved.unify(&self.cx.hir, p.ty, &told);
        }
        takes.iter().map(|t| solved.apply(&self.cx.hir, *t)).collect()
    }

    /// `said`, the facts a signature names, with what the call gave for the
    /// parameters they name. A fact given something only known at run time
    /// is left out.
    fn put(&self, said: &Tags, args: &[(usize, ExprId)]) -> Tags {
        let out = said.map(&|f| {
            let args = f
                .args
                .iter()
                .map(|a| match a {
                    Value::Param(i) => self.constant(args.iter().find(|x| x.0 == *i)?.1),
                    a => Some(a.clone()),
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Named { fact: f.fact, args })
        });
        // `T[Loaded(path)]`: the path is only known now.
        let Some(fact) = self.cx.hir.loaded_fact else { return out };
        fn whole(fact: u32, t: &Tags) -> Tags {
            let mut out = t.clone();
            for f in t.own.iter().filter(|f| f.fact == fact) {
                if let [Value::Text(p)] = f.args.as_slice() {
                    out = out.also(&loaded(fact, std::slice::from_ref(p), Known::Here));
                }
            }
            out.args = t.args.iter().map(|a| whole(fact, a)).collect();
            out
        }
        whole(fact, &out)
    }

    /// What `e` gives when it is written there, or is a parameter.
    fn constant(&self, e: ExprId) -> Option<Value> {
        match self.kind(e) {
            ExprKind::Lit(Lit::Str(s)) => Some(Value::Text(s.clone())),
            ExprKind::Lit(Lit::Int(n)) => Some(Value::Number(*n)),
            ExprKind::Lit(Lit::Bool(b)) => Some(Value::Flag(*b)),
            ExprKind::Local(l) => self.own_params().iter().position(|p| p == l).map(Value::Param),
            _ => None,
        }
    }

    /// `out`, for an `adt` made with `args` from a value that had `had`:
    /// it keeps the facts that speak of nothing that was given anew, and a
    /// relation given with `sql.loaded(rows)` is loaded.
    fn made_with(&mut self, adt: AdtId, args: &[(usize, ExprId)], had: Tags, mut out: Tags) -> Tags {
        let names: Vec<String> = self.cx.hir.adt(adt).fields.iter().map(|f| f.name.clone()).collect();
        let new: Vec<(String, ExprId)> = args.iter().filter_map(|(i, e)| Some((names.get(*i)?.clone(), *e))).collect();
        let changed = |name: &str| new.iter().any(|(n, _)| n == name);
        let loads = self.cx.hir.loaded_fact;
        out.known = out.known.max(had.known);
        for f in had.own {
            let depends = &self.cx.hir.named_facts[f.fact as usize].depends;
            let whole = depends.is_empty() && !new.is_empty();
            let touched = depends.iter().any(|d| match d {
                Depends::Field(n) => changed(n),
                Depends::Path(i) => match f.args.get(*i) {
                    Some(Value::Text(p)) => changed(p.split('.').next().unwrap_or_default()),
                    _ => true,
                },
            });
            if !whole && !touched {
                out.add(f);
            }
        }
        let Some(fact) = loads else { return out };
        for (name, e) in new {
            if !self.is_relation(self.ty(e)) {
                continue;
            }
            // `Rel<List<Order>>`, made by `sql.loaded(rows)`.
            let rows = match *self.kind(e) {
                ExprKind::Call { func, ref args, .. } if self.is_sql(func, "loaded") => args.first().map(|a| a.1),
                _ => None,
            };
            let Some(rows) = rows else {
                out.known = Known::No;
                continue;
            };
            let t = self.tags_of(rows);
            let row = innermost(&self.cx.hir, self.ty(rows), &t);
            let mut paths = vec![name.clone()];
            for f in row.own.iter().filter(|f| f.fact == fact) {
                if let [Value::Text(p)] = f.args.as_slice() {
                    paths.push(format!("{name}.{p}"));
                }
            }
            out = out.also(&loaded(fact, &paths, Known::No));
        }
        out
    }

    /// The facts of a map literal: those that every key has, and those that
    /// every value has.
    pub(super) fn map_facts(&mut self, pairs: &[(ExprId, ExprId)]) -> Tags {
        if !self.facts_on() {
            return Tags::default();
        }
        let (mut keys, mut values) = (Tags::never(), Tags::never());
        for (k, v) in pairs {
            keys = keys.join(self.tags_of(*k));
            values = values.join(self.tags_of(*v));
        }
        Tags { args: vec![keys, values], ..Tags::default() }
    }

    /// `call` is `recv.copy(...)`, with the fields in `given` made anew.
    pub(super) fn tag_copy(&mut self, call: ExprId, recv: ExprId, adt: AdtId, given: &[(usize, ExprId)]) {
        if self.facts_on() {
            let had = self.tags_of(recv);
            let args = had.args.clone();
            let mut out = self.made_with(adt, given, had, Tags::default());
            if given.is_empty() {
                out.args = args;
            }
            self.expr_tags.insert(call, out);
        }
    }

    /// The names the pattern `p` binds have the facts of the parts of a
    /// value that has `t`.
    pub(super) fn tag_pattern(&mut self, p: PatId, t: &Tags) {
        if t.is_plain() {
            return;
        }
        let pat = self.body.pat(p).clone();
        match pat.kind {
            PatKind::Bind(l) => self.tag(l, t.clone()),
            PatKind::Some(x) => self.tag_pattern(x, t),
            PatKind::Or(all) => all.into_iter().for_each(|x| self.tag_pattern(x, t)),
            PatKind::List { before, after, whole, .. } => {
                before.into_iter().chain(after).for_each(|x| self.tag_pattern(x, &t.arg(0)));
                if let Some(w) = whole {
                    self.tag(w, t.clone());
                    let rests: Vec<LocalId> = self.arm_rests.iter().filter(|r| r.1 == w).map(|r| r.0).collect();
                    rests.into_iter().for_each(|r| self.tag(r, t.clone()));
                }
            }
            PatKind::Variant { adt, variant, fields } => {
                let def = self.cx.hir.adt(adt);
                let types: Vec<Ty> = def.variants[variant].fields.iter().map(|f| f.ty).collect();
                self.tag_fields(adt, &types, &fields, t);
            }
            PatKind::Fields { adt, fields } => {
                let types: Vec<Ty> = self.cx.hir.adt(adt).fields.iter().map(|f| f.ty).collect();
                self.tag_fields(adt, &types, &fields, t);
            }
            _ => {}
        }
    }

    fn tag_fields(&mut self, adt: AdtId, types: &[Ty], fields: &[(usize, PatId)], t: &Tags) {
        let generics = self.cx.hir.adt(adt).generics.clone();
        let solved = Solved(generics.into_iter().enumerate().map(|(i, p)| (p, t.arg(i))).collect());
        for (i, p) in fields {
            if let Some(ty) = types.get(*i) {
                let t = solved.apply(&self.cx.hir, *ty);
                self.tag_pattern(*p, &t);
            }
        }
    }

    /// The names a `let` takes a value apart into.
    pub(super) fn tag_lets(&mut self, lets: &[Stmt]) {
        for s in lets {
            if let Stmt::Let { local, init: Some(e) } = s {
                self.tag_from(*local, *e);
            }
        }
    }

    /// What a `for` over `list` gives its variable at each step.
    pub(super) fn element_facts(&mut self, list: ExprId) -> Tags {
        let t = self.tags_of(list);
        // An iterator with several arguments gives an entry of a map, or
        // something else that is not followed.
        match self.cx.hir.adt_of(self.ty(list)) {
            Some((adt, _)) if Some(adt) == self.cx.hir.map => Tags { args: t.args, ..Tags::default() },
            Some((adt, _)) if keeps(&self.cx.hir, adt) && t.args.len() == 1 => t.arg(0),
            _ => Tags::default(),
        }
    }

    /// The parameters whose types name facts begin with them.
    pub(super) fn own_facts(&mut self) {
        for (i, l) in self.own_params().into_iter().enumerate() {
            if let Some(t) = self.cx.hir.param_facts.get(&(self.func, i)).cloned() {
                self.tag(l, t);
            }
        }
        if let (Some(s), Some(t)) = (self.self_local, self.cx.hir.param_facts.get(&(self.func, RECEIVER_FACTS))) {
            let t = t.clone();
            self.tag(s, t);
        }
    }

    /// The first fact the function `f` needs, as messages name it.
    pub(super) fn asks_facts(&self, f: FuncId) -> Option<String> {
        let def = &self.cx.hir.funcs[f.0 as usize];
        let names: Vec<String> = def.params.iter().map(|p| p.name.clone()).collect();
        let all = (0..names.len()).chain([RECEIVER_FACTS]).filter_map(|i| self.cx.hir.param_facts.get(&(f, i)));
        all.flat_map(Tags::all).next().map(|x| self.cx.hir.show_fact(&x, &names))
    }

    /// Holds every argument and every result of the body to the facts its
    /// type names.
    pub(super) fn settle_facts(&mut self) {
        let mut said: Vec<_> = self.tagged.iter().map(|(l, t)| (*l, t.clone())).collect();
        said.sort_by_key(|(l, _)| l.0);
        self.body.facts = said;
        if !self.cx.hir.param_facts.is_empty() {
            for i in 0..self.body.exprs.len() {
                if let ExprKind::Call { func, receiver, args, .. } = self.kind(ExprId(i as u32)).clone() {
                    self.hold_facts(func, receiver, &args);
                }
            }
        }
        self.settle_replaced();
        let Some(need) = self.cx.hir.ret_facts.get(&self.func).cloned() else { return };
        // The package that declares a fact answers for what it gives.
        let need = if self.cx.hir.givers.contains(&self.func) {
            let pkg = self.cx.pkgs.pkg_of(self.file);
            let facts = &self.cx.hir.named_facts;
            need.map(&|f| (facts[f.fact as usize].pkg != pkg).then(|| f.clone()))
        } else {
            need
        };
        let vouched = self.cx.hir.vouched.get(&self.func).cloned().unwrap_or_default();
        let need = need.map(&|f| (!vouched.iter().any(|v| v.0 == f.fact)).then(|| f.clone()));
        for e in self.ends_of_body() {
            self.hold_given(e, &need);
        }
    }

    /// What the body gives: its last expression, and what each `return`
    /// gives.
    fn ends_of_body(&self) -> Vec<ExprId> {
        let mut ends: Vec<ExprId> = self.body.root.into_iter().collect();
        for r in &self.returns {
            if let ExprKind::Return(Some(v)) = *self.kind(*r) {
                ends.push(v);
            }
        }
        ends
    }

    fn hold_facts(&mut self, func: FuncId, receiver: Option<ExprId>, args: &[(usize, ExprId)]) {
        let on = receiver.map(|r| (RECEIVER_FACTS, r)).into_iter().chain(args.iter().copied());
        for (i, e) in on {
            let Some(need) = self.cx.hir.param_facts.get(&(func, i)).cloned() else { continue };
            if self.ty(e) == Ty::Error {
                continue;
            }
            let (need, has) = (self.put_needed(&need, args), self.tags_of(e));
            let Some((fact, within)) = has.missing(&need) else {
                self.list_given(e, &need);
                continue;
            };
            let def = &self.cx.hir.funcs[func.0 as usize];
            let names: Vec<String> = def.params.iter().map(|p| p.name.clone()).collect();
            let place = match (names.get(i), within) {
                (None, _) => "what it is called on".to_string(),
                (Some(p), false) => format!("`{p}`"),
                (Some(p), true) => format!("what `{p}` holds"),
            };
            let name = self.short_name(func);
            let own: Vec<String> = self.own_names();
            let shown = self.cx.hir.show_fact(&fact, &own);
            let what = format!("`{name}` needs `{shown}` on {place}, which is not known here");
            let mut help = self.how_to_have(&fact);
            if self.in_var(e) {
                help.push_str(IN_VAR);
            }
            self.error_once(e, what, help);
        }
    }

    /// The lines of `dovy check --facts` (32.12) for the facts `need`, that
    /// `e` has.
    fn list_given(&mut self, e: ExprId, need: &Tags) {
        if !self.keeps_conditions() && !crate::facts_report::asked() {
            return;
        }
        let own = self.own_names();
        for f in need.all() {
            let shown = self.cx.hir.show_fact(&f, &own);
            let package = self.cx.pkgs.names[self.cx.hir.named_facts[f.fact as usize].pkg].clone();
            let at = self.given_at(e, &f);
            let facts = at.map(|at| (crate::facts_report::given_by(&package), at)).into_iter().collect();
            let mut entry = self.entry("requires", self.range(e), "", shown.clone(), true, facts);
            entry.label = format!("requires {shown}");
            entry.given = Some(package);
            self.tell(entry);
        }
    }

    /// Where the call stands that gave `e` the fact `f`, when it is in this
    /// body.
    fn given_at(&mut self, e: ExprId, f: &Named) -> Option<u32> {
        match self.kind(e).clone() {
            ExprKind::Local(l) => {
                let is = |s: &Stmt| match s {
                    Stmt::Let { local, init } if *local == l => *init,
                    _ => None,
                };
                let init = self.body.exprs.iter().find_map(|x| match &x.kind {
                    ExprKind::Block { stmts, .. } => stmts.iter().find_map(is),
                    _ => None,
                })?;
                self.given_at(init, f)
            }
            ExprKind::Try(x) | ExprKind::Await(x) | ExprKind::NonNull(x) | ExprKind::Lift(x) => self.given_at(x, f),
            ExprKind::Elvis { value, .. } => self.given_at(value, f),
            ExprKind::Async(x) | ExprKind::Lambda { body: x, .. } | ExprKind::CallValue { callee: x, .. } => {
                self.given_at(x, f)
            }
            ExprKind::Field { base, .. } => self.given_at(base, f),
            ExprKind::Block { tail: Some(t), .. } => self.given_at(t, f),
            ExprKind::Call { receiver, args, .. } => {
                for x in receiver.into_iter().chain(args.iter().map(|a| a.1)) {
                    if self.tags_of(x).all().contains(f) {
                        return self.given_at(x, f);
                    }
                }
                Some(self.range(e).start().into())
            }
            _ => None,
        }
    }

    /// The facts an argument needs: one that names a value only known at
    /// run time stays, and nothing meets it.
    fn put_needed(&self, need: &Tags, args: &[(usize, ExprId)]) -> Tags {
        let kept = self.put(need, args);
        let lost = need.map(&|f| self.put_one(f, args).is_none().then(|| f.clone()));
        if lost.all().is_empty() { kept } else { kept.also(&lost) }
    }

    fn put_one(&self, f: &Named, args: &[(usize, ExprId)]) -> Option<()> {
        for a in &f.args {
            if let Value::Param(i) = a {
                self.constant(args.iter().find(|x| x.0 == *i)?.1)?;
            }
        }
        Some(())
    }

    /// `e`, a result of this function, has the facts `need`: each branch on
    /// its own, so that the message is at the one that does not.
    fn hold_given(&mut self, e: ExprId, need: &Tags) {
        match self.kind(e).clone() {
            ExprKind::If { then, els: Some(els), .. } => {
                self.hold_given(then, need);
                self.hold_given(els, need);
            }
            ExprKind::Match { arms, .. } => arms.iter().for_each(|a| self.hold_given(a.body, need)),
            ExprKind::Block { tail: Some(tail), .. } if !self.expr_tags.contains_key(&e) => self.hold_given(tail, need),
            _ if matches!(self.ty(e), Ty::Error | Ty::Unit) => {}
            _ => {
                let has = self.tags_of(e);
                let Some((fact, _)) = has.missing(need) else { return };
                let (name, own) = (self.short_name(self.func), self.own_names());
                let shown = self.cx.hir.show_fact(&fact, &own);
                let ours = self.cx.hir.named_facts[fact.fact as usize].pkg == self.cx.pkgs.pkg_of(self.file);
                let help = if ours {
                    format!(
                        "write `@Gives` on `{name}` if it is where `{}` is established: this package then answers for it",
                        self.cx.hir.named_facts[fact.fact as usize].name
                    )
                } else {
                    self.how_to_have(&fact)
                };
                self.error_once(e, format!("`{name}` gives `{shown}`, which is not known of this value"), help);
            }
        }
    }

    fn own_names(&self) -> Vec<String> {
        self.cx.hir.funcs[self.func.0 as usize].params.iter().map(|p| p.name.clone()).collect()
    }

    /// What gives the fact `f`.
    fn how_to_have(&self, f: &Named) -> String {
        // Its package may say it better.
        let def = &self.cx.hir.named_facts[f.fact as usize];
        if let Some(mut help) = def.help.clone() {
            for ((name, _), v) in def.params.iter().zip(&f.args) {
                let shown = match v {
                    Value::Text(t) => format!("\"{t}\""),
                    Value::Number(n) => n.to_string(),
                    Value::Flag(b) => b.to_string(),
                    Value::Param(_) => "...".into(),
                };
                help = help.replace(&format!("{{{name}}}"), &shown);
            }
            return help;
        }
        let mut names: Vec<String> = self
            .cx
            .hir
            .givers
            .iter()
            .chain(self.cx.hir.vouched.keys())
            .filter(|g| self.cx.hir.ret_facts.get(g).is_some_and(|t| t.all().iter().any(|x| x.fact == f.fact)))
            .map(|g| format!("`{}`", self.cx.hir.funcs[g.0 as usize].name))
            .collect();
        names.sort();
        names.dedup();
        names.truncate(3);
        let def = &self.cx.hir.named_facts[f.fact as usize];
        match names.len() {
            0 => format!(
                "no function gives `{}` yet: write one in the package that declares it, marked `@Gives`",
                def.name
            ),
            1 => format!("{} gives it", names[0]),
            _ => format!("{} give it", names.join(", ")),
        }
    }

    /// Whether `e` is a `var`, which has no fact.
    fn in_var(&self, e: ExprId) -> bool {
        matches!(*self.kind(e), ExprKind::Local(l) if self.body.locals[l.0 as usize].mutable)
    }

    /// Reports at `e`, once for code that is checked twice.
    fn error_once(&mut self, e: ExprId, what: String, help: String) {
        let (range, file) = (self.range(e), self.file);
        if !self.cx.diags.iter().any(|d| d.file == file && d.range == range && d.message == what) {
            self.error_help(range, what, help);
        }
    }

    // ---------------------------------------------------- loaded relations

    fn is_sql(&self, func: FuncId, name: &str) -> bool {
        let def = &self.cx.hir.funcs[func.0 as usize];
        def.name == name && self.cx.pkgs.name_of(def.span.file) == "std.sql"
    }

    /// Whether `t` is the `sql` package's `Rel<T>`.
    fn is_relation(&self, t: Ty) -> bool {
        self.cx.hir.adt_of(t).is_some_and(|(adt, _)| self.is_sql_type(adt, "Rel"))
    }

    fn is_loaded(&self, t: &Tags, path: &str) -> bool {
        let Some(fact) = self.cx.hir.loaded_fact else { return false };
        t.own.contains(&Named { fact, args: vec![Value::Text(path.to_string())] })
    }

    /// `base.name` read as `field`: when it is a relation loaded on
    /// `base`, its rows, which carry the paths loaded below it.
    pub(super) fn relation_read(&mut self, base: ExprId, field: ExprId, name: &str, range: TextRange) -> ExprId {
        if !self.is_relation(self.ty(field)) {
            return field;
        }
        // A typed query asks the database, which has them all.
        if self.query_rows.is_some_and(|first| self.reads_row(base, first)) {
            let rows = self.member_of(field, "value", range, range);
            self.unwrapped.insert(rows, name.to_string());
            return rows;
        }
        if !self.facts_on() {
            return field;
        }
        let t = self.tags_of(base);
        if !self.is_loaded(&t, name) {
            return field;
        }
        let rows = self.member_of(field, "value", range, range);
        let prefix = format!("{name}.");
        let below: Vec<String> = t
            .own
            .iter()
            .filter(|f| Some(f.fact) == self.cx.hir.loaded_fact)
            .filter_map(|f| match f.args.as_slice() {
                [Value::Text(p)] => p.strip_prefix(&prefix).map(str::to_string),
                _ => None,
            })
            .collect();
        let known = if t.known == Known::Whole { Known::Whole } else { Known::No };
        let row = loaded(self.cx.hir.loaded_fact.unwrap_or_default(), &below, known);
        let of_rows = on_rows(&self.cx.hir, self.ty(rows), &row);
        self.expr_tags.insert(rows, of_rows);
        self.unwrapped.insert(rows, name.to_string());
        rows
    }

    /// In a typed query, the relation whose rows `e` reads, or `e`: only
    /// the relation knows whether it is loaded, which no query can ask.
    pub(super) fn relation_of(&self, e: ExprId) -> ExprId {
        match *self.kind(e) {
            _ if self.query_rows.is_none() || !self.unwrapped.contains_key(&e) => e,
            ExprKind::Field { base, .. } | ExprKind::Call { receiver: Some(base), .. } => base,
            _ => e,
        }
    }

    /// Whether `base`, read as `base.value` at `range`, already is the rows
    /// of a loaded relation. `.value` is of no use there, which is a warning
    /// on it.
    pub(super) fn already_rows(&mut self, base: ExprId, range: TextRange) -> bool {
        let Some(name) = self.unwrapped.get(&base).cloned() else { return false };
        let (file, range) = (self.file, TextRange::new(self.range(base).end(), range.end()));
        if !self.cx.hir.warnings.iter().any(|w| w.file == file && w.range == range) {
            self.cx.hir.warnings.push(crate::Diagnostic {
                file,
                range,
                message: format!("`{name}` is loaded here, so this already is its rows"),
                help: Some("drop `.value`".into()),
            });
        }
        true
    }

    /// `x.rel.value` where the compiler knows `rel` is not loaded on `x`:
    /// reported.
    pub(super) fn unloaded_relation(&mut self, base: ExprId) -> bool {
        let ExprKind::Field { base: owner, index } = self.body.exprs[base.0 as usize].kind else { return false };
        if !self.is_relation(self.ty(base)) {
            return false;
        }
        let t = self.tags_of(owner);
        let Some((adt, _)) = self.cx.hir.adt_of(self.ty(owner)) else { return false };
        let name = self.cx.hir.adt(adt).fields[index].name.clone();
        if t.known == Known::No || self.is_loaded(&t, &name) {
            return false;
        }
        self.error_help(
            self.range(base),
            format!("`{name}` is not loaded here"),
            format!(
                "add `@Load(\"{name}\")` to the repository method that read it, call `repo.load(x, \"{name}\")`, or mark the parameter `@Loaded(\"{name}\")`"
            ),
        );
        true
    }

    /// A member of the rows read on `base`, a relation that is not known to
    /// be loaded: reported.
    pub(super) fn unread_rows(&mut self, base: ExprId) -> bool {
        let ExprKind::Field { base: owner, index } = *self.kind(base) else { return false };
        if !self.is_relation(self.ty(base)) || self.query_rows.is_some() {
            return false;
        }
        if self.unloaded_relation(base) {
            return true;
        }
        let Some((adt, _)) = self.cx.hir.adt_of(self.ty(owner)) else { return false };
        let name = self.cx.hir.adt(adt).fields[index].name.clone();
        let mut help = format!(
            "add `@Load(\"{name}\")` to the repository method that read it, call `repo.load(x, \"{name}\")`, or mark the parameter `@Loaded(\"{name}\")`; `.value` reads the rows, and fails where they are not loaded"
        );
        if self.in_var(owner) {
            help.push_str(IN_VAR);
        }
        self.error_help(self.range(base), format!("`{name}` is not known to be loaded here"), help);
        true
    }

    /// What `query.load(path)` loads on the rows of the query, beside what
    /// it loaded before. `None` for any other call.
    fn query_loads(
        &mut self,
        def: &crate::FuncDef,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
    ) -> Option<Tags> {
        let fact = self.cx.hir.loaded_fact?;
        let FuncKind::Method { adt, .. } = def.kind else { return None };
        if def.name.rsplit('.').next() != Some("load") || !self.is_sql_type(adt, "Query") {
            return None;
        }
        let had = self.tags_of(receiver?).arg(0);
        match args.first().map(|(_, e)| self.kind(*e)) {
            Some(ExprKind::Lit(Lit::Str(path))) => Some(loaded_too(fact, had, path.clone())),
            // Which relation it loads is not known.
            _ => Some(Tags::default()),
        }
    }

    /// Whether `adt` is the type `name` of the package `sql`.
    fn is_sql_type(&self, adt: AdtId, name: &str) -> bool {
        let Some(pkg) = self.cx.pkgs.names.iter().position(|n| n == "std.sql") else { return false };
        self.cx.hir.adt(adt).name == name && self.cx.adt_pkg.get(adt.0 as usize) == Some(&pkg)
    }

    /// What a call of a `@Repository` trait's method loads on its rows:
    /// the paths of its `@Load`; for `load(x, path)`, `path` and those of
    /// `x` that it does not read again; for `insert(x)` and `save(x)`, those of `x`. `None` for any other call.
    fn repository_loads(&mut self, func: FuncId, args: &[(usize, ExprId)]) -> Option<Tags> {
        let fact = self.cx.hir.loaded_fact?;
        let def = &self.cx.hir.funcs[func.0 as usize];
        let FuncKind::Trait { trait_, .. } = def.kind else { return None };
        let last = def.name.rsplit('.').next().unwrap_or_default().to_string();
        if !self.is_repository(trait_) {
            return None;
        }
        if last == "load" {
            let arg = |i: usize| args.iter().find(|(w, _)| *w == i).map(|(_, e)| *e);
            let had = arg(0).map(|x| (self.ty(x), self.tags_of(x)));
            let path = match arg(1).map(|e| self.kind(e)) {
                Some(ExprKind::Lit(Lit::Str(p))) => p.clone(),
                _ => return Some(Tags::default()),
            };
            let had = had.map(|(ty, t)| innermost(&self.cx.hir, ty, &t)).unwrap_or_default();
            return Some(loaded_too(fact, had, path));
        }
        // The row given back has the relations of the one given.
        if matches!(last.as_str(), "insert" | "save" | "insertAll") && args.len() == 1 {
            let x = args[0].1;
            let t = self.tags_of(x);
            return Some(innermost(&self.cx.hir, self.ty(x), &t));
        }
        Some(loaded(fact, &self.load_paths(func), Known::Whole))
    }

    /// The paths of the `@Load` of a method.
    fn load_paths(&self, func: FuncId) -> Vec<String> {
        let node = match self.cx.sources.get(func.0 as usize) {
            Some(crate::collect::Source::Fun { node, .. }) => Some(node.clone()),
            _ => None,
        };
        node.and_then(|n| crate::web::annotation_named(&n, "Load")).map(|a| strings(&a)).unwrap_or_default()
    }

    /// The method of a `@Repository` trait that this function, written by
    /// hand, is called for.
    fn replaced(&self) -> Option<FuncId> {
        let FuncKind::Method { mut adt, .. } = self.cx.hir.funcs[self.func.0 as usize].kind else { return None };
        if self.cx.in_generated_code
            || !matches!(self.cx.sources[self.func.0 as usize], crate::collect::Source::Fun { .. })
        {
            return None;
        }
        // The method of the class that names the trait, or one that
        // replaces it in a class made from that one.
        let mut mine = self.func;
        loop {
            for i in &self.cx.hir.adt(adt).impls {
                let t = &self.cx.hir.traits[i.trait_ref.trait_.0 as usize];
                let member = i.funcs.iter().zip(&t.members).find(|(f, m)| **f == mine && m.func != mine);
                if let Some((_, m)) = member
                    && self.is_repository(i.trait_ref.trait_)
                {
                    return Some(m.func);
                }
            }
            mine = *self.cx.hir.overrides.get(&mine)?;
            let FuncKind::Method { adt: above, .. } = self.cx.hir.funcs[mine.0 as usize].kind else { return None };
            adt = above;
        }
    }

    fn is_repository(&self, t: crate::TraitId) -> bool {
        self.cx.hir.annotations.iter().any(|u| {
            u.owner == Annotated::Trait(t) && self.cx.hir.annotation_defs[u.ann.0 as usize].name == "Repository"
        })
    }

    /// A method written by hand in place of one of a `@Repository` trait
    /// gives the relations that one does (24.6): callers know the trait.
    /// Where it is not known here, it is tested as the method returns.
    fn settle_replaced(&mut self) {
        let Some(fact) = self.cx.hir.loaded_fact else { return };
        let Some(of) = self.replaced() else { return };
        let def = self.cx.hir.funcs[of.0 as usize].clone();
        let last = def.name.rsplit('.').next().unwrap_or_default().to_string();
        let ret = self.cx.hir.funcs[self.func.0 as usize].ret;
        let params: Vec<LocalId> = self.own_params();
        let row = innermost_type(&self.cx.hir, ret);
        let kept = matches!(last.as_str(), "insert" | "save" | "insertAll") && params.len() == 1;
        let load = last == "load" && params.len() == 2;
        if kept || load {
            let given = self.body.locals[params[0].0 as usize].ty;
            if innermost_type(&self.cx.hir, given) != row {
                return;
            }
            for e in self.ends_of_body() {
                if self.ty(e) != ret {
                    continue;
                }
                let range = self.range(e);
                let x = self.alloc(ExprKind::Local(params[0]), given, range);
                let path = if load { ExprKind::Local(params[1]) } else { ExprKind::Lit(Lit::Str(String::new())) };
                let path = self.alloc(path, Ty::Str, range);
                self.hold_replaced(e, "withRelations", vec![ret, given, row], vec![x, path]);
            }
            return;
        }
        let paths = self.load_paths(of);
        if paths.is_empty() {
            return;
        }
        let need = on_rows(&self.cx.hir, ret, &loaded(fact, &paths, Known::No));
        for e in self.ends_of_body() {
            if self.ty(e) != ret || self.tags_of(e).missing(&need).is_none() {
                continue;
            }
            if !self.rows_in_reach(ret) {
                self.hold_given(e, &need);
                continue;
            }
            let range = self.range(e);
            let items = paths.iter().map(|p| self.alloc(ExprKind::Lit(Lit::Str(p.clone())), Ty::Str, range)).collect();
            let Some(list) = self.cx.hir.list else { return };
            let list = self.cx.hir.app(list, vec![Ty::Str]);
            let paths = self.alloc(ExprKind::ListLit(items), list, range);
            self.hold_replaced(e, "withLoaded", vec![ret], vec![paths]);
        }
    }

    /// Whether a test can go to the rows that a `ty` holds: not to those
    /// read one by one later.
    fn rows_in_reach(&self, ty: Ty) -> bool {
        if let Some(inner) = self.cx.hir.inner(ty) {
            return self.rows_in_reach(inner);
        }
        match self.cx.hir.adt_of(ty) {
            Some((adt, args)) if !args.is_empty() => {
                let def = self.cx.hir.adt(adt);
                (Some(adt) == self.cx.hir.list || Some(adt) == self.cx.hir.result || def.kind == AdtKind::Value)
                    && self.rows_in_reach(args[0])
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Puts the function `name` of the package `sql` around `e`, whose type
    /// it keeps: `name(e, ...more, "Method.name")`.
    fn hold_replaced(&mut self, e: ExprId, name: &str, targs: Vec<Ty>, more: Vec<ExprId>) {
        let Some(pkg) = self.cx.pkgs.names.iter().position(|n| n == "std.sql") else { return };
        let Some(crate::collect::Item::Func(f)) = self.cx.pkgs.items[pkg].get(name).copied() else { return };
        let range = self.range(e);
        let Some(Some(x)) = self.expand(f, &targs, range) else { return };
        let method = self.cx.hir.funcs[self.func.0 as usize].name.clone();
        let method = self.alloc(ExprKind::Lit(Lit::Str(method)), Ty::Str, range);
        let old = self.body.exprs[e.0 as usize].clone();
        let (ty, span) = (old.ty, old.span);
        let moved = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(old);
        let args = std::iter::once(moved).chain(more).chain([method]).enumerate().collect();
        let call = ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() };
        self.body.exprs[e.0 as usize] = crate::Expr { kind: call, ty, span };
    }
}

/// The facts of a row that has those of `had`, once `path` is loaded: the
/// rows of its first relation are read again, without what was loaded below
/// them.
fn loaded_too(fact: u32, mut had: Tags, path: String) -> Tags {
    let below = format!("{}.", path.split('.').next().unwrap_or_default());
    had.own.retain(|f| f.fact != fact || !matches!(f.args.as_slice(), [Value::Text(p)] if p.starts_with(&below)));
    had.also(&loaded(fact, &[path], Known::Whole))
}

/// The type of the rows a `ty` holds.
fn innermost_type(hir: &Hir, ty: Ty) -> Ty {
    if let Some(inner) = hir.inner(ty) {
        return innermost_type(hir, inner);
    }
    match hir.adt_of(ty) {
        Some((_, args)) if !args.is_empty() => innermost_type(hir, args[0]),
        _ => ty,
    }
}

/// The facts of the rows a `ty` holds, from those of the whole.
fn innermost(hir: &Hir, ty: Ty, t: &Tags) -> Tags {
    if let Some(inner) = hir.inner(ty) {
        return innermost(hir, inner, t);
    }
    match hir.adt_of(ty) {
        Some((_, args)) if !args.is_empty() => innermost(hir, args[0], &t.arg(0)),
        _ => t.clone(),
    }
}
