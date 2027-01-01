// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conditions inside the types of a body (chapter 32.2): an element of
//! a `List<Port>` is a `Port`, what an `(Int) -> Port` gives is one, and
//! what is added to the first or given to a `(Port) -> Int` must be one.
//!
//! A type is the same with and without them, so they are followed once the
//! body is checked, from each value to where it goes: [`Walk::visit`] is
//! told the conditions that are asked of an expression, and gives those it
//! has. A condition of the value itself is asked where it is missing
//! (`Ask`), to be proved, refused or checked like every other. One inside
//! it would need a pass over the value, which the program writes.

use std::collections::HashMap;

use super::BodyCk;
use super::known::{Ask, article};
use crate::collect::Source;
use crate::conds::{RECEIVER, Subject};
use crate::within::{self, Bindings, Within, fits, fits_whole, only_read, parts_of, with};
use crate::{
    AdtKind, Builtin, ExprId, ExprKind, FuncDef, FuncId, FuncKind, InterpPart, Lit, LocalId, ParamId, PatId, PatKind,
    Stmt, Ty,
};

/// The members of collections that compare what they are given with what
/// they hold, and keep none of it. One that keeps it, a channel's `send`,
/// asks for what the collection holds.
const LOOKS: [&str; 11] = [
    "contains",
    "indexOf",
    "lastIndexOf",
    "lowerBound",
    "binarySearch",
    "containsKey",
    "containsValue",
    "get",
    "peek",
    "remove",
    "invalidate",
];

struct Walk<'c, 'a> {
    ck: &'c mut BodyCk<'a>,
    locals: HashMap<LocalId, Within>,
    /// The lambdas around, innermost last, with what each must give.
    around: Vec<(ExprId, Within)>,
    /// What the function must give.
    ret: Within,
    /// The copies of an element that the compiler makes to change it and
    /// store it back, with the condition of the element.
    copies: HashMap<LocalId, u32>,
}

/// Whether the body is the one around a wrapped function, or makes what the
/// annotation keeps for it. It names the types of the function for what
/// wraps it, which gives and takes values whole: those are tested where the
/// function is called and where the body ends (`conds::wrappable`).
pub(super) fn around_wrapped(ck: &BodyCk) -> bool {
    let template = ck.cx.reflect.expansions.get(&ck.func).map_or(ck.func, |x| x.template);
    ck.cx.wrap_bodies.contains(&template) || ck.cx.hir.funcs[template.0 as usize].name.contains("__dovy_wstate")
}

/// Follows the conditions inside the types of the body, where the program
/// writes some.
pub(super) fn follow(ck: &mut BodyCk) {
    let written = ck.written.iter().any(|(_, w)| !w.is_none());
    if !(ck.cx.hir.parts || written || !ck.gives_written.is_empty() || !ck.targs_written.is_empty()) {
        return;
    }
    let source = ck.cx.sources[ck.func.0 as usize].clone();
    // The value of a `lazy let` was checked where it was computed.
    if matches!(source, Source::LazyGetter { .. }) || ck.cx.hir.std_files.contains(&ck.file) {
        return;
    }
    // What is inside its arguments is tested there (`test_parts_of`).
    if around_wrapped(ck) || ck.calls_by_name() {
        return;
    }
    let Some(root) = ck.body.root else { return };
    let def = ck.cx.hir.funcs[ck.func.0 as usize].clone();
    let mut locals: HashMap<LocalId, Within> = ck.written.iter().cloned().collect();
    let before = ck.body.params.len().saturating_sub(def.params.len());
    for i in 0..def.params.len() {
        if let (Some(&l), Some(w)) = (ck.body.params.get(before + i), ck.cx.hir.param_parts.get(&(ck.func, i))) {
            locals.insert(l, w.clone());
        }
    }
    if let (Some(l), Some(w)) = (ck.self_local, ck.cx.hir.param_parts.get(&(ck.func, RECEIVER))) {
        locals.insert(l, w.clone());
    }
    let ret = ck.cx.hir.ret_parts.get(&ck.func).cloned().unwrap_or_default();
    let mut walk = Walk { ck, locals, around: Vec::new(), ret: ret.clone(), copies: HashMap::new() };
    let want = if walk.ck.ty(root) == def.ret { ret } else { Within::open() };
    if walk.ck.gives_unwritten() {
        let got = walk.infer(root).closed();
        let ty = walk.ty(root);
        let func = walk.ck.func;
        if !super::unwritten::keep_result(walk.ck.cx, func, &got) && !fits(&walk.ck.cx.hir, ty, &got, &want) {
            walk.mismatch(root, ty, &got, &want);
        }
        return;
    }
    walk.visit(root, &want);
}

impl Walk<'_, '_> {
    fn ty(&self, e: ExprId) -> Ty {
        self.ck.ty(e)
    }

    /// The conditions `e` has, where nothing is asked of it.
    fn infer(&mut self, e: ExprId) -> Within {
        self.visit(e, &Within::open())
    }

    /// `e` goes where its conditions are not known: it cannot have one that
    /// is written through it.
    fn plain(&mut self, e: ExprId) {
        self.visit(e, &Within::default());
    }

    /// Asks `want` of `e`, and gives the conditions it has.
    fn visit(&mut self, e: ExprId, want: &Within) -> Within {
        // Tested one by one where a decoder makes the value.
        if self.ck.trusted.contains(&e) {
            return want.clone();
        }
        let ty = self.ty(e);
        let kind = self.ck.kind(e).clone();
        // The value of these is that of a part, which is asked instead.
        match &kind {
            ExprKind::If { cond, then, els } => {
                self.infer(*cond);
                let (then, els) = (*then, *els);
                let a = self.visit(then, want);
                let Some(els) = els else { return Within::default() };
                let b = self.visit(els, want);
                return self.joined(e, &[a, b]);
            }
            ExprKind::Match { scrutinee, arms } => {
                let on = scrutinee.map(|s| (self.infer(s), self.ty(s)));
                let mut gives = Vec::new();
                for a in arms {
                    if let (Some(p), Some((w, t))) = (a.pat, &on) {
                        self.pattern(p, *t, w);
                    }
                    if let Some(g) = a.guard {
                        self.infer(g);
                    }
                    gives.push(self.visit(a.body, want));
                }
                return self.joined(e, &gives);
            }
            ExprKind::Block { stmts, tail } => {
                let made = tail.and_then(|t| self.built(stmts, t));
                if let Some(l) = made.filter(|_| want.has_open())
                    && let Some(got) = self.entries(stmts, l, ty, want)
                {
                    return self.settle(e, ty, got, want);
                }
                if let Some(l) = made.filter(|_| !want.open) {
                    self.locals.insert(l, want.without_own());
                }
                for (k, s) in stmts.iter().enumerate() {
                    let mut s = s.clone();
                    while let Some(whole) = self.of_whole(&s) {
                        s = whole;
                        if let ExprKind::Block { stmts, .. } = &mut self.ck.body.exprs[e.0 as usize].kind {
                            stmts[k] = s.clone();
                        }
                    }
                    self.statement(&s, made);
                }
                return match tail {
                    Some(t) => self.visit(*t, want),
                    None if ty == Ty::Never => Within::open(),
                    None => Within::default(),
                };
            }
            _ => {}
        }
        let got = self.computed(e, ty, &kind, want);
        self.settle(e, ty, got, want)
    }

    /// `let map = Map(); map.set(k, v); map`, which a literal is made with:
    /// the variable.
    fn built(&self, stmts: &[Stmt], tail: ExprId) -> Option<LocalId> {
        let ExprKind::Local(l) = *self.ck.kind(tail) else { return None };
        let first = matches!(stmts.first(), Some(Stmt::Let { local, init: Some(_) }) if *local == l);
        let named = self.ck.body.locals[l.0 as usize].name.starts_with('<');
        let calls = stmts.iter().skip(1).all(|s| matches!(s, Stmt::Expr(_)));
        (first && named && calls).then_some(l)
    }

    /// What the map that the literal `stmts` makes in `l` has, where all of
    /// it is not asked yet: what is common to its keys, and to its values.
    fn entries(&mut self, stmts: &[Stmt], l: LocalId, ty: Ty, want: &Within) -> Option<Within> {
        let hir = &self.ck.cx.hir;
        let generics = &hir.adts[hir.adt_of(ty)?.0.0 as usize].generics;
        let mut each: Vec<Vec<ExprId>> = vec![Vec::new(); generics.len()];
        for s in &stmts[1..] {
            let Stmt::Expr(call) = s else { return None };
            let ExprKind::Call { func, receiver: Some(on), args, .. } = self.ck.kind(*call) else { return None };
            if !matches!(self.ck.kind(*on), ExprKind::Local(o) if *o == l) {
                return None;
            }
            for (i, a) in args {
                let Ty::Param(p) = hir.funcs[func.0 as usize].params.get(*i)?.ty else { return None };
                each[generics.iter().position(|g| *g == p)?].push(*a);
            }
        }
        if let Stmt::Let { init: Some(init), .. } = &stmts[0] {
            self.infer(*init);
        }
        self.locals.insert(l, Within::default());
        let parts = each.iter().enumerate().map(|(i, all)| self.alike(all, &want.part(i))).collect();
        Some(filled(&want.without_own(), &Within::of(None, parts)))
    }

    /// What is common to `items`, the elements of a literal, of which `ask`
    /// is asked.
    fn alike(&mut self, items: &[ExprId], ask: &Within) -> Within {
        let gives: Vec<Within> = items.iter().map(|x| self.visit(*x, ask)).collect();
        let Some(first) = items.first() else { return Within::open() };
        let elem = self.ty(*first);
        let all = gives.iter().fold(Within::open(), |a, g| a.common(g)).closed();
        for (x, g) in items.iter().zip(&gives) {
            if !fits(&self.ck.cx.hir, elem, g, &all) {
                self.mismatch(*x, elem, g, &all);
            }
        }
        all.without_own()
    }

    /// What `e` has, where `want` is asked: it is, or it is an error.
    fn settle(&mut self, e: ExprId, ty: Ty, got: Within, want: &Within) -> Within {
        if let Some(c) = got.own
            && !matches!(self.ck.kind(e), ExprKind::Local(_))
        {
            self.ck.known_of.insert(e, c);
        }
        if want.open || got.open || matches!(ty, Ty::Error | Ty::Never) {
            return if got.open { want.clone() } else { got };
        }
        if let Some(c) = want.own
            && !got.own.is_some_and(|g| self.implied(g, c))
        {
            self.ask(e, c);
        }
        let got = self.or_null(e, ty, got, want);
        if !fits(&self.ck.cx.hir, ty, &got, want) {
            self.mismatch(e, ty, &got, want);
        }
        Within { own: want.own.or(got.own), ..filled(want, &got) }
    }

    /// `let p: Port? = "80".toInt()`: a value that may be null is tested
    /// where it is one, as any other is, `{ let v = e; if v != null { v };
    /// v }`. What `e` has then.
    fn or_null(&mut self, e: ExprId, ty: Ty, got: Within, want: &Within) -> Within {
        let Some(inner) = self.ck.cx.hir.inner(ty) else { return got };
        let (had, asked) = (got.part(0), want.part(0));
        let Some(c) = asked.own.filter(|c| !had.own.is_some_and(|g| self.implied(g, *c))) else { return got };
        let tested = Within::of(None, vec![Within { own: Some(c), ..had }]);
        if !fits(&self.ck.cx.hir, ty, &tested, want) {
            return got;
        }
        let (range, v) = (self.ck.range(e), self.ck.temp(ty));
        if let Some((lambda, _)) = self.around.last() {
            self.ck.body.late_locals.push((v, *lambda));
        }
        let read = self.ck.alloc(ExprKind::Local(v), ty, range);
        let held = self.ck.alloc(ExprKind::NonNull(read), inner, range);
        let read = self.ck.alloc(ExprKind::Local(v), ty, range);
        let some = self.ck.alloc(ExprKind::IsNull { value: read, negated: true }, Ty::Bool, range);
        let then = self.ck.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(held)], tail: None }, Ty::Unit, range);
        let test = self.ck.alloc(ExprKind::If { cond: some, then, els: None }, Ty::Unit, range);
        let tail = self.ck.alloc(ExprKind::Local(v), ty, range);
        let old = self.ck.body.exprs[e.0 as usize].clone();
        let moved = ExprId(self.ck.body.exprs.len() as u32);
        self.ck.body.exprs.push(old);
        let stmts = vec![Stmt::Let { local: v, init: Some(moved) }, Stmt::Expr(test)];
        self.ck.body.exprs[e.0 as usize].kind = ExprKind::Block { stmts, tail: Some(tail) };
        self.ck.moved(e, moved);
        self.ask(held, c);
        tested
    }

    /// The trait of `x`, an `any Trait` that is seen as the `any` type `to`.
    fn trait_seen(&self, x: ExprId, to: Ty) -> Option<crate::TraitId> {
        let hir = &self.ck.cx.hir;
        hir.dyn_of(to)?;
        hir.dyn_of(self.ty(x)).map(|t| t.trait_)
    }

    fn implied(&self, a: u32, b: u32) -> bool {
        crate::conds::implied(&self.ck.cx.hir, a, b)
    }

    fn ask(&mut self, e: ExprId, c: u32) {
        let ty = self.ty(e);
        if self.ck.asks.iter().any(|a| a.value == e && a.cond == c) || self.ck.meets_already(e, c) {
            return;
        }
        let tmp = self.ck.temp(ty);
        if let Some((lambda, _)) = self.around.last() {
            self.ck.body.late_locals.push((tmp, *lambda));
        }
        self.ck.asks.push(Ask { value: e, cond: c, tmp, written: false });
    }

    fn mismatch(&mut self, e: ExprId, ty: Ty, got: &Within, want: &Within) {
        let cx = &self.ck.cx;
        let (w, g) = (within::show(cx, ty, &want.closed().without_own()), within::show(cx, ty, &got.without_own()));
        // Of a function's parameter, it is what the function asks.
        let asks = |c: u32| self.asked_by(ty, got, want, c);
        let missing = missing(&cx.hir, ty, got, want);
        let list = cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == cx.hir.list);
        let help = match missing {
            Some(c) if list && want.part(0).own == Some(c) => {
                let name = &cx.hir.conds[c as usize].name;
                format!(
                    "the elements are not checked one by one for you: `xs.map {{ {name}(it) }}` does, and gives a `{w}`"
                )
            }
            Some(c) if asks(c) => {
                let name = &cx.hir.conds[c as usize].name;
                format!(
                    "this function takes only {} `{name}`: write `{g}` here too, or give a lambda that checks",
                    article(name)
                )
            }
            Some(c) => {
                let name = &cx.hir.conds[c as usize].name;
                format!(
                    "a condition inside a type is not checked for you: write `{w}` where the value is made, from what is {} `{name}`",
                    article(name)
                )
            }
            None => format!("what is written or given through a `{w}` would not be checked: write `{g}` here too"),
        };
        self.ck.error_help(self.ck.range(e), format!("expected `{w}`, found `{g}`"), help);
    }

    /// Whether `c`, which is missing between `got` and `want`, is what a
    /// parameter of the function `got` asks.
    fn asked_by(&self, ty: Ty, got: &Within, want: &Within, c: u32) -> bool {
        let hir = &self.ck.cx.hir;
        let count = hir.fn_of(ty).map_or(0, |(p, _)| p.len());
        (0..count).any(|i| got.part(i).own == Some(c) && want.part(i).own != Some(c))
    }

    /// What the branches of `e` have in common.
    fn joined(&mut self, e: ExprId, gives: &[Within]) -> Within {
        let ty = self.ty(e);
        let mut all = Within::open();
        for g in gives {
            all = all.common(g);
        }
        if let Some(g) = gives.iter().find(|g| !fits(&self.ck.cx.hir, ty, g, &all)) {
            self.mismatch(e, ty, &g.clone(), &all);
        }
        all
    }

    fn statement(&mut self, s: &Stmt, made: Option<LocalId>) {
        match *s {
            Stmt::Let { local, init: Some(init) } => {
                // A local function may call itself.
                let typed = self.ck.written.iter().any(|(l, _)| *l == local);
                if let Some(w) = self.signature(init).filter(|_| !typed) {
                    self.locals.insert(local, w);
                }
                let written = self.locals.get(&local).cloned();
                let written =
                    written.filter(|_| !matches!(self.ck.kind(init), ExprKind::Lambda { .. }) || made.is_none());
                let known = typed || made == Some(local);
                let want = written.filter(|_| known).unwrap_or_else(Within::open);
                let got = self.visit(init, &want.without_own()).closed();
                if known {
                    return;
                }
                let def = &self.ck.body.locals[local.0 as usize];
                let (mutable, ty) = (def.mutable, def.ty);
                // `xs[i].v = e` and `f(&xs[i])` change a copy, which goes
                // back where it came from.
                if mutable && def.name.starts_with('<') {
                    if let Some(c) = got.own {
                        self.copies.insert(local, c);
                    }
                    self.locals.insert(local, got.without_own());
                    return;
                }
                // A `var` without a type is of the base type, where it is
                // a value of its own.
                let plain = Within::default();
                if mutable && fits(&self.ck.cx.hir, ty, &got, &plain) {
                    self.locals.insert(local, plain);
                    return;
                }
                self.ck.keep_unwritten(local, &got);
                if let Some(c) = got.own.filter(|_| !mutable) {
                    self.holds(local, c);
                }
                self.locals.insert(local, got.without_own());
            }
            Stmt::Let { init: None, .. } => {}
            Stmt::Expr(e) => {
                self.infer(e);
            }
            Stmt::Use { local, init, close } => {
                let got = self.infer(init).closed();
                self.locals.insert(local, got.without_own());
                self.infer(close);
            }
            Stmt::Assign { target, value } if self.ck.is_unwritten_slot(target) => {
                let got = self.infer(value).closed();
                self.ck.keep_slot(&got);
            }
            Stmt::Assign { target, value } => {
                self.changes_part(target);
                let to = self.infer(target).closed();
                // That of a variable or a field was asked already.
                let declared = self.ck.assigned_cond(target).is_some();
                self.visit(value, &if declared { to.without_own() } else { to });
            }
            Stmt::CompoundAssign { target, value, .. } => {
                self.changes_part(target);
                let to = self.infer(target);
                if let Some(c) = to.own.filter(|_| self.ck.assigned_cond(target).is_none()) {
                    self.ck.not_checked(target, c);
                }
                self.infer(value);
            }
        }
    }

    /// `box.v.lo = 9` on a `Box<Ordered>`, as `box.v = Span(9, box.v.hi)`,
    /// which is proved or checked before the write (32.2).
    fn of_whole(&mut self, s: &Stmt) -> Option<Stmt> {
        let (Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. }) = *s else { return None };
        let (base, _) = self.whole_part(target)?;
        let mut stmts = Vec::new();
        if !self.ck.settle_instance(target, &mut stmts) {
            return None;
        }
        let range = self.ck.range(target).cover(self.ck.range(value));
        let value = match *s {
            Stmt::CompoundAssign { op, .. } => {
                let read = self.ck.reread(target)?;
                self.ck.alloc(ExprKind::Binary(op, read, value), self.ty(target), range)
            }
            _ => value,
        };
        let whole = self.ck.with_part(target, value, base);
        // Their variables are of the lambda they are in.
        if let Some((lambda, _)) = self.around.last() {
            let made = match self.ck.kind(whole) {
                ExprKind::Block { stmts, .. } => stmts.first(),
                _ => None,
            };
            let made: Vec<LocalId> = made
                .into_iter()
                .chain(&stmts)
                .filter_map(|s| match s {
                    Stmt::Let { local, .. } => Some(*local),
                    _ => None,
                })
                .collect();
            self.ck.body.late_locals.extend(made.into_iter().map(|l| (l, *lambda)));
        }
        Some(self.ck.after(stmts, Stmt::Assign { target: base, value: whole }, range))
    }

    /// `place` is about to be changed: not where it is a part of a value
    /// that a call gives, whose type has a condition on its fields.
    fn changes_part(&mut self, place: ExprId) {
        if let Some((_, c)) = self.whole_part(place) {
            self.ck.not_checked(place, c);
        }
    }

    /// The value that `place` is a part of and its condition on its fields,
    /// which a type argument gives it.
    fn whole_part(&mut self, place: ExprId) -> Option<(ExprId, u32)> {
        if !self.ck.cx.hir.conds.iter().any(|c| c.subject == Subject::Fields) {
            return None;
        }
        let mut at = place;
        while let ExprKind::Field { base, .. } = *self.ck.kind(at) {
            let (adt, _) = self.ck.cx.hir.adt_of(self.ty(base))?;
            if self.ck.cx.hir.adt(adt).kind != AdtKind::Value {
                return None;
            }
            if self.ck.assigned_cond(base).is_none()
                && let Some(c) = self.infer(base).closed().own
                && self.ck.cx.hir.conds[c as usize].subject == Subject::Fields
            {
                return Some((base, c));
            }
            at = base;
        }
        None
    }

    /// `local` meets `c` for as long as it is in scope.
    fn holds(&mut self, local: LocalId, c: u32) {
        if !self.ck.met.contains(&(local, c)) {
            self.ck.meets(local, c);
        }
    }

    /// What a lambda's parameters and result are written to be, where one
    /// is.
    fn signature(&self, e: ExprId) -> Option<Within> {
        let ExprKind::Lambda { params, .. } = self.ck.kind(e) else { return None };
        let find = |l: &LocalId| self.ck.written.iter().find(|(k, _)| k == l).map(|(_, w)| w.clone());
        let mut parts: Vec<Within> = params.iter().map(|l| find(l).unwrap_or_default()).collect();
        parts.push(self.ck.gives_written.get(&e).cloned().unwrap_or_default());
        Some(Within::of(None, parts)).filter(|w| !w.is_none())
    }

    fn computed(&mut self, e: ExprId, ty: Ty, kind: &ExprKind, want: &Within) -> Within {
        match kind {
            ExprKind::Lit(Lit::Null) | ExprKind::Error => Within::open(),
            ExprKind::Local(l) => {
                let own = self.ck.met.iter().find(|m| m.0 == *l).map(|m| m.1);
                Within { own, ..self.locals.get(l).cloned().unwrap_or_default() }
            }
            ExprKind::Lambda { params, body, .. } => self.lambda(e, ty, params, *body, want),
            ExprKind::Async(f) => {
                let ft = self.ty(*f);
                let n = parts_of(&self.ck.cx.hir, ft).len();
                let ask = match want.open {
                    true => Within::open(),
                    false => Within::of(None, vec![want.part(0); n.min(1)]),
                };
                let got = self.visit(*f, &ask);
                Within::of(None, vec![got.part(n.saturating_sub(1))])
            }
            ExprKind::Await(x) => {
                let ask = part_asked(want);
                self.visit(*x, &ask).part(0).closed()
            }
            ExprKind::Lift(x) => {
                let got = self.visit(*x, &want.part(0));
                if got.open { got } else { Within::of(None, vec![got]) }
            }
            ExprKind::NonNull(x) => {
                let got = self.infer(*x);
                // A variable known to hold a value.
                if self.ty(*x) == ty { got } else { got.part(0) }
            }
            ExprKind::Try(x) => {
                let (got, t) = (self.infer(*x), self.ty(*x));
                // The error it may give back is the function's result.
                let must = self.around.last().map_or(&self.ret, |a| &a.1).clone();
                if self.ck.cx.hir.inner(t).is_none() && !must.open {
                    let back = parts_of(&self.ck.cx.hir, t).get(1).copied();
                    let (g, w) = (got.part(1), must.part(1));
                    if let Some(back) = back.filter(|b| !fits_whole(&self.ck.cx.hir, *b, &g, &w)) {
                        let shown = within::show(self.ck.cx, back, &w);
                        self.ck.error_help(
                            self.ck.range(*x),
                            format!("the error that `?` gives back here is not known to be a `{shown}`"),
                            "take the result apart with `match`, and give back an error that is one",
                        );
                    }
                }
                got.part(0)
            }
            ExprKind::Elvis { value, default } => {
                let got = self.infer(*value);
                let got = if self.ty(*value) == ty { got } else { got.part(0) };
                if let Some(c) = got.own {
                    self.ck.known_in.insert(*value, c);
                }
                let other = self.visit(*default, want);
                got.common(&other)
            }
            ExprKind::SafeAccess { base, tmp, access } => {
                let got = self.infer(*base).part(0).closed();
                if let Some(c) = got.own {
                    self.holds(*tmp, c);
                }
                self.locals.insert(*tmp, got.without_own());
                let got = self.infer(*access);
                if self.ty(*access) == ty { got } else { Within::of(None, vec![got.closed()]) }
            }
            ExprKind::Field { base, index } => {
                let (got, t) = (self.infer(*base).closed(), self.ty(*base));
                let hir = &self.ck.cx.hir;
                let Some((adt, _)) = hir.adt_of(t) else { return Within::default() };
                let Some(f) = hir.adts[adt.0 as usize].fields.get(*index) else { return Within::default() };
                with(hir, f.ty, &f.whole(), &within::bindings(hir, t, &got))
            }
            ExprKind::ForEach { var, list, body } => {
                let got = self.infer(*list).part(0).closed();
                if let Some(c) = got.own {
                    self.holds(*var, c);
                }
                self.locals.insert(*var, got.without_own());
                self.infer(*body);
                Within::default()
            }
            ExprKind::ListLit(items) => {
                // Its elements can be anything, and its count is known.
                if items.is_empty() {
                    return Within { own: None, parts: vec![Within::open()], open: false };
                }
                if !want.has_open() {
                    let ask = want.part(0);
                    items.iter().for_each(|x| {
                        self.visit(*x, &ask);
                    });
                    return want.without_own();
                }
                let all = self.alike(items, &want.part(0));
                filled(&want.without_own(), &Within::of(None, vec![all]))
            }
            ExprKind::CallValue { callee, args } => {
                let got = self.infer(*callee).closed();
                for (i, a) in args.iter().enumerate() {
                    self.visit(*a, &got.part(i));
                }
                got.part(args.len())
            }
            ExprKind::New { adt, fields } => {
                let def = &self.ck.cx.hir.adts[adt.0 as usize];
                let to = def.fields.iter().map(|f| (f.ty, f.parts.clone())).collect::<Vec<_>>();
                let generics = def.generics.clone();
                let args: Vec<(usize, ExprId)> = fields.iter().copied().enumerate().collect();
                let bound = generics.iter().enumerate().map(|(i, p)| (*p, want.part(i))).collect();
                let bound = self.arguments(&to, &args, bound, &generics, &[]);
                Within::of(None, generics.iter().map(|p| of(&bound, *p)).collect())
            }
            ExprKind::Variant { adt, variant, fields } => {
                let def = &self.ck.cx.hir.adts[adt.0 as usize];
                let to = def.variants[*variant].fields.iter().map(|f| (f.ty, f.parts.clone())).collect::<Vec<_>>();
                let generics = def.generics.clone();
                let bound = generics.iter().enumerate().map(|(i, p)| (*p, want.part(i))).collect();
                let bound = self.arguments(&to, fields, bound, &generics, &[]);
                let part = |p: &ParamId| bound.iter().find(|b| b.0 == *p).map(|b| b.1.clone()).unwrap_or_default();
                // What the variant does not hold can be anything.
                Within { own: None, parts: generics.iter().map(part).collect(), open: false }
            }
            ExprKind::Call { func, receiver, args, .. } => self.call(e, *func, *receiver, args, want),
            ExprKind::Return(value) => {
                let must = self.around.last().map_or(&self.ret, |a| &a.1).clone();
                if let Some(v) = value {
                    self.visit(*v, &must);
                }
                Within::open()
            }
            ExprKind::Break(_) | ExprKind::Continue(_) => Within::open(),
            ExprKind::Matches { value, pat } => {
                let (got, t) = (self.infer(*value), self.ty(*value));
                self.pattern(*pat, t, &got);
                Within::default()
            }
            // The value is only read.
            ExprKind::Builtin(b, args) => {
                args.iter().for_each(|a| {
                    self.infer(*a);
                });
                if *b == Builtin::Fail { Within::open() } else { Within::default() }
            }
            ExprKind::Unary(_, a) | ExprKind::IsNull { value: a, .. } | ExprKind::TypeTest { value: a, .. } => {
                self.infer(*a);
                Within::default()
            }
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) | ExprKind::While { cond: a, body: b } => {
                self.infer(*a);
                self.infer(*b);
                Within::default()
            }
            ExprKind::ForRange { start, end, body, .. } => {
                [*start, *end, *body].into_iter().for_each(|x| {
                    self.infer(x);
                });
                Within::default()
            }
            ExprKind::Interp(parts) => {
                for p in parts {
                    if let InterpPart::Expr(x) = p {
                        self.infer(*x);
                    }
                }
                Within::default()
            }
            // An `any Def<Port>` seen as its parent, an `any Source<Port>`.
            ExprKind::ToDyn(x) | ExprKind::Upcast(x) if let Some(from) = self.trait_seen(*x, ty) => {
                let got = self.infer(*x);
                let hir = &self.ck.cx.hir;
                let Some(to) = hir.dyn_of(ty).map(|t| t.trait_) else { return Within::default() };
                let args = parts_of(hir, self.ty(*x)).len();
                let conds: Vec<Within> = (0..args).map(|i| got.part(i)).collect();
                Within::of(None, within::above(hir, from, &conds, to))
            }
            // Found to be a class with no type of its own to say, whose
            // members ask and give what the class does: `if s is Ports`.
            ExprKind::Downcast(x)
                if self.ck.cx.hir.dyn_of(self.ty(*x)).is_some() && parts_of(&self.ck.cx.hir, ty).is_empty() =>
            {
                self.infer(*x);
                Within::default()
            }
            // `Ports : Source<Port>` seen as the trait gives ports.
            ExprKind::ToDyn(x) => {
                self.plain(*x);
                let of = self.ck.cx.hir.dyn_of(ty).map(|t| t.trait_);
                let from = self.ty(*x);
                let conds = of.map(|t| within::implemented(&self.ck.cx.hir, from, t)).unwrap_or_default();
                let got = Within::of(None, conds);
                if want.open || fits(&self.ck.cx.hir, ty, &got, want) { got } else { Within::default() }
            }
            // Seen as another type, it could be changed through it.
            ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::Cast { value: x, .. } => {
                self.plain(*x);
                Within::default()
            }
            ExprKind::CallC { callee, args } => {
                self.plain(*callee);
                args.iter().for_each(|a| self.plain(*a));
                Within::default()
            }
            ExprKind::Lit(_) | ExprKind::SizeParam(_) | ExprKind::CCallback(_) => Within::default(),
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block { .. } => Within::default(),
        }
    }

    fn lambda(&mut self, e: ExprId, ty: Ty, params: &[LocalId], body: ExprId, want: &Within) -> Within {
        let mut parts = Vec::new();
        for (i, l) in params.iter().enumerate() {
            let written = self.ck.written.iter().find(|(k, _)| k == l).map(|(_, w)| w.clone());
            let w = written.unwrap_or_else(|| want.part(i).closed());
            if let Some(c) = w.own {
                self.holds(*l, c);
            }
            self.locals.insert(*l, w.without_own());
            parts.push(w);
        }
        let ret = parts_of(&self.ck.cx.hir, ty).last().copied();
        let must = match self.ck.gives_written.get(&e) {
            Some(w) => w.clone(),
            None if ret == Some(Ty::Unit) => Within::open(),
            None => want.part(params.len()),
        };
        self.around.push((e, must.clone()));
        let got = self.visit(body, &must);
        self.around.pop();
        parts.push(if must.open { got.closed() } else { filled(&must, &got) });
        if ret == Some(Ty::Unit) {
            parts.pop();
        }
        Within::of(None, parts)
    }

    fn call(
        &mut self,
        e: ExprId,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        want: &Within,
    ) -> Within {
        let written = self.ck.targs_written.get(&(self.ck.range(e), func)).cloned();
        let expanded = self.ck.cx.reflect.reflective.contains(&func) || self.ck.cx.reflect.is_expansion(func);
        // The expansion for the types written is held to what its template
        // says of them.
        let func = match self.ck.cx.reflect.expansions.get(&func).filter(|_| written.is_some()) {
            Some(x) => x.template,
            None => func,
        };
        let def = self.ck.cx.hir.funcs[func.0 as usize].clone();
        let mut bound: Bindings = Vec::new();
        if let Some(r) = receiver {
            if self.ck.changes_receiver(func) {
                self.changes_part(r);
            }
            // `extend List<Port>` asks what its parameters would.
            let asked = self.ck.cx.hir.param_parts.get(&(func, RECEIVER)).cloned();
            let (got, t) = (self.visit(r, &asked.unwrap_or_else(Within::open)).closed(), self.ty(r));
            if let Some(c) = got.own
                && self.ck.changes_receiver(func)
                && self.ck.assigned_cond(r).is_none()
                // Any other place is known by its type, and is followed.
                && matches!(self.ck.kind(r), ExprKind::Local(_))
            {
                self.ck.not_checked(r, c);
            }
            bound = self.received(def.kind, t, &got);
        }
        // A body expanded for each type could make a value of it.
        let free: Vec<ParamId> = def.generics.iter().copied().filter(|p| !bound.iter().any(|b| b.0 == *p)).collect();
        let ctor = matches!(def.kind, FuncKind::Ctor { .. });
        let fixed: Vec<ParamId> =
            free.iter().copied().filter(|p| expanded || !(ctor || only_read(&self.ck.cx.hir, *p))).collect();
        bound.extend(fixed.iter().map(|p| (*p, Within::default())));
        // What is asked of the result says what the others stand for.
        let mut asked = Vec::new();
        within::bind(&self.ck.cx.hir, def.ret, want, &mut asked, true);
        for p in free.iter().filter(|p| !fixed.contains(p)) {
            let of = asked.iter().find(|a| a.0 == *p && !a.1.has_open()).map(|a| a.1.clone());
            bound.push((*p, of.filter(|w| !w.is_none()).unwrap_or_else(Within::open)));
        }
        // `emit<Port>(n)`: what it stands for is written.
        let mut told = false;
        if let Some((tys, written)) = written {
            for ((p, w), ty) in def.generics.iter().zip(written).zip(tys) {
                if fixed.contains(p) && !w.is_none() && !within::only_taken(&self.ck.cx.hir, &def, *p) {
                    self.ck.makes_unchecked(e, &def, ty, &w);
                } else if let Some(b) = bound.iter_mut().find(|b| b.0 == *p) {
                    told |= !w.is_none();
                    b.1 = w;
                }
            }
        }
        let parts = |i: usize| self.ck.cx.hir.param_parts.get(&(func, i)).cloned().unwrap_or_default();
        let mut to: Vec<(Ty, Within)> = def.params.iter().enumerate().map(|(i, p)| (p.ty, parts(i))).collect();
        for (p, t) in def.params.iter().zip(&mut to) {
            // `print(box)`: the prelude only reads what it is given whole.
            let shown =
                expanded && !told && matches!(p.ty, Ty::Param(_)) && self.ck.cx.hir.std_files.contains(&def.span.file);
            if !shown && !self.only_looks(&def, p.ty) {
                continue;
            }
            // Any value can be looked for in a list of ports.
            *t = (p.ty, Within::open());
        }
        let inout: Vec<usize> = (0..def.params.len()).filter(|i| def.params[*i].inout).collect();
        for (i, a) in args.iter().filter(|(i, _)| inout.contains(i)) {
            // The copy of an element that the function keeps to the
            // element's condition has it at every moment.
            if let ExprKind::Local(l) = *self.ck.kind(*a)
                && let Some(c) = self.copies.get(&l).copied()
                && self.ck.cx.hir.param_conds.get(&(func, *i)) == Some(&c)
            {
                self.holds(l, c);
            }
            self.changes_part(*a);
        }
        let bound = self.arguments(&to, args, bound, &free, &inout);
        let hir = &self.ck.cx.hir;
        let whole = hir.ret_parts.get(&func).cloned().unwrap_or_default();
        let got = with(hir, def.ret, &whole, &bound);
        let own = hir.ret_conds.get(&func).copied().or(got.own);
        Within { own, ..got.closed() }
    }

    /// Whether the member `def` of the prelude compares what it is given
    /// for a parameter of the type `ty` and keeps none of it:
    /// `ports.contains(n)`.
    fn only_looks(&self, def: &FuncDef, ty: Ty) -> bool {
        let hir = &self.ck.cx.hir;
        let Ty::Param(p) = ty else { return false };
        let names = |t: Ty| {
            let mut all = Vec::new();
            within::bind(hir, t, &Within::default(), &mut all, false);
            all.iter().any(|a| a.0 == p)
        };
        hir.std_files.contains(&def.span.file)
            && matches!(def.kind, FuncKind::Method { .. } | FuncKind::Extension { .. })
            && LOOKS.contains(&def.name.rsplit('.').next().unwrap_or_default())
            && !names(def.ret)
            && !def.params.iter().any(|q| q.ty != ty && names(q.ty))
    }

    /// What the type parameters in scope stand for in a member called on a
    /// value of the type `t`.
    fn received(&self, kind: FuncKind, t: Ty, got: &Within) -> Bindings {
        let hir = &self.ck.cx.hir;
        match kind {
            FuncKind::Extension { recv, .. } => {
                let mut to = Vec::new();
                within::bind(hir, recv, &got.without_own(), &mut to, true);
                let known =
                    |(p, w, _): (ParamId, Within, bool)| (p, if only_read(hir, p) { w } else { Within::default() });
                to.into_iter().map(known).collect()
            }
            FuncKind::Method { adt, .. } => {
                let (mut t, mut got) = (t, got.without_own());
                // A method of a superclass, by what the class gives it.
                while let Some((a, _)) = hir.adt_of(t).filter(|(a, _)| *a != adt) {
                    let Some(up) = hir.adts[a.0 as usize].parent else { return Vec::new() };
                    got = with(hir, up, &Within::default(), &within::bindings(hir, t, &got));
                    t = up;
                }
                within::bindings(hir, t, &got)
            }
            FuncKind::Trait { trait_, .. } => {
                let mut bound = within::bindings(hir, t, got);
                if let Some((a, _)) = hir.adt_of(t) {
                    let impls = &hir.adts[a.0 as usize].impls;
                    let of = impls.iter().find(|i| i.trait_ref.trait_ == trait_);
                    let generics = &hir.traits[trait_.0 as usize].generics;
                    let args = of.map(|i| i.trait_ref.args.as_slice()).unwrap_or_default();
                    let conds = within::implemented(hir, t, trait_);
                    let all: Bindings = generics
                        .iter()
                        .zip(args)
                        .enumerate()
                        .map(|(k, (p, x))| {
                            let w = conds.get(k).filter(|_| only_read(hir, *p)).cloned().unwrap_or_default();
                            (*p, with(hir, *x, &w, &bound))
                        })
                        .collect();
                    bound = all;
                }
                bound.push((hir.traits[trait_.0 as usize].self_param, got.without_own()));
                bound
            }
            _ => Vec::new(),
        }
    }

    /// Asks of the arguments what the parameters `to` say, and gives what
    /// each type parameter stands for: what is open in `bound` is decided
    /// by the arguments, the lambdas last.
    fn arguments(
        &mut self,
        to: &[(Ty, Within)],
        args: &[(usize, ExprId)],
        mut bound: Bindings,
        free: &[ParamId],
        inout: &[usize],
    ) -> Bindings {
        let lambda = |w: &Self, e: ExprId| matches!(w.ck.kind(e), ExprKind::Lambda { .. });
        for last in [false, true] {
            let mut found: Vec<(ParamId, Within, bool)> = Vec::new();
            let mut later = Vec::new();
            let these: Vec<(usize, ExprId)> = args.iter().copied().filter(|(_, a)| lambda(self, *a) == last).collect();
            for (i, a) in these {
                // C functions take more than they list.
                let Some((ty, w)) = to.get(i) else {
                    self.plain(a);
                    continue;
                };
                let ask = with(&self.ck.cx.hir, *ty, w, &bound);
                // What it holds is given back too.
                let back = inout.contains(&i);
                let got = if back { self.infer(a).closed() } else { self.visit(a, &ask) };
                let t = self.ty(a);
                let same = fits(&self.ck.cx.hir, t, &got, &ask) && fits(&self.ck.cx.hir, t, &ask, &got);
                if back && !ask.has_open() && !same {
                    self.mismatch(a, t, &got, &ask);
                }
                if ask.has_open() {
                    within::bind(&self.ck.cx.hir, *ty, &got, &mut found, true);
                    later.push((i, a, got));
                }
            }
            for b in bound.iter_mut().filter(|b| b.1.open && free.contains(&b.0)) {
                let of: Vec<_> = found.iter().filter(|f| f.0 == b.0 && !f.1.open).collect();
                // A list of ports asks a port beside it, and a port alone
                // asks nothing of the others.
                let inner: Vec<Within> = of.iter().filter(|f| !f.2).map(|f| f.1.clone()).collect();
                let of = if inner.is_empty() { of.iter().map(|f| f.1.without_own()).collect() } else { inner };
                if let Some(all) = of.into_iter().reduce(|a, w| a.common(&w)) {
                    b.1 = all;
                }
            }
            for (i, a, got) in later {
                let ask = with(&self.ck.cx.hir, to[i].0, &to[i].1, &bound);
                let t = self.ty(a);
                if let Some(c) = ask.own.filter(|c| !got.open && !got.own.is_some_and(|g| self.implied(g, *c))) {
                    self.ask(a, c);
                }
                if !fits(&self.ck.cx.hir, t, &got, &ask)
                    || (inout.contains(&i) && !fits(&self.ck.cx.hir, t, &ask, &got))
                {
                    self.mismatch(a, t, &got, &ask);
                }
            }
        }
        bound
    }

    /// Binds what the pattern `p` takes out of a value of the type `ty`.
    fn pattern(&mut self, p: PatId, ty: Ty, got: &Within) {
        let got = got.closed();
        match self.ck.body.pat(p).kind.clone() {
            PatKind::Bind(l) => self.bound(l, &got),
            PatKind::List { before, after, rest: _, whole } => {
                let elem = parts_of(&self.ck.cx.hir, ty).first().copied().unwrap_or(Ty::Error);
                for q in before.into_iter().chain(after) {
                    self.pattern(q, elem, &got.part(0));
                }
                if let Some(l) = whole {
                    self.bound(l, &got);
                }
            }
            PatKind::Variant { adt, variant, fields } => {
                let bound = within::bindings(&self.ck.cx.hir, ty, &got);
                for (i, q) in fields {
                    let f = self.ck.cx.hir.adts[adt.0 as usize].variants[variant].fields[i].clone();
                    let w = with(&self.ck.cx.hir, f.ty, &f.whole(), &bound);
                    self.pattern(q, self.ck.body.pat(q).ty, &w);
                }
            }
            PatKind::Fields { adt, fields } => {
                let bound = within::bindings(&self.ck.cx.hir, ty, &got);
                for (i, q) in fields {
                    let f = self.ck.cx.hir.adts[adt.0 as usize].fields[i].clone();
                    let w = with(&self.ck.cx.hir, f.ty, &f.whole(), &bound);
                    self.pattern(q, self.ck.body.pat(q).ty, &w);
                }
            }
            // Each alternative binds the same names, and holds what all do.
            PatKind::Or(all) => {
                let (met, mut held) = (self.ck.met.len(), Vec::new());
                for q in all {
                    self.pattern(q, ty, &got);
                    held.push((self.ck.met.split_off(met), self.locals.clone()));
                }
                let Some((first, _)) = held.first().cloned() else { return };
                self.ck.met.extend(first.into_iter().filter(|m| held.iter().all(|(h, _)| h.contains(m))));
                for (l, w) in self.locals.clone() {
                    let all = held.iter().filter_map(|(_, h)| h.get(&l)).fold(w, |a, b| a.common(b));
                    self.locals.insert(l, all);
                }
            }
            PatKind::Some(q) => {
                let inner = self.ck.cx.hir.inner(ty).unwrap_or(ty);
                self.pattern(q, inner, &got.part(0));
            }
            PatKind::Type { target, bind: Some(l) } => {
                let w = match () {
                    _ if target == ty => got,
                    _ if self.ck.cx.hir.inner(ty) == Some(target) => got.part(0),
                    _ => Within::default(),
                };
                self.bound(l, &w);
            }
            PatKind::Type { bind: None, .. } | PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } => {}
            PatKind::Null => {}
        }
    }

    fn bound(&mut self, l: LocalId, w: &Within) {
        if let Some(c) = w.own {
            self.holds(l, c);
        }
        self.locals.insert(l, w.without_own());
    }
}

fn of(bound: &Bindings, p: ParamId) -> Within {
    bound.iter().find(|b| b.0 == p).map(|b| b.1.closed()).unwrap_or_default()
}

/// What is asked of a value whose first part must be `want`.
fn part_asked(want: &Within) -> Within {
    if want.open || want.is_none() { Within::open() } else { Within::of(None, vec![want.clone()]) }
}

/// `want`, with what `got` has where it asks nothing yet.
fn filled(want: &Within, got: &Within) -> Within {
    if want.open {
        return got.clone();
    }
    if !want.has_open() {
        return want.clone();
    }
    Within::of(want.own, want.parts.iter().enumerate().map(|(i, w)| filled(w, &got.part(i))).collect())
}

/// The first condition that `want` has and `got` does not.
fn missing(hir: &crate::Hir, ty: Ty, got: &Within, want: &Within) -> Option<u32> {
    parts_of(hir, ty).into_iter().enumerate().find_map(|(i, t)| {
        let (g, w) = match within::use_of(hir, ty, i) {
            within::Use::Given => (want.part(i), got.part(i)),
            _ => (got.part(i), want.part(i)),
        };
        if g.open || w.open {
            return None;
        }
        let own = w.own.filter(|c| !g.own.is_some_and(|a| crate::conds::implied(hir, a, *c)));
        own.or_else(|| missing(hir, t, &g, &w))
    })
}
