// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Locals that only read what is already kept alive (spec chapter 10.15).
//!
//! A parameter that nothing reassigns is kept alive by the caller until the
//! function returns, and a `let` field never changes once its object is
//! built. So everything reached from such a parameter through `let` fields
//! lives as long as the call, and a local that is only ever given such
//! references borrows them: it counts none, and there is nothing to release
//! when it ends or takes another. That holds for a `let` as for the `var`
//! that walks a list or a tree. A `var` field is as good as a `let` one
//! where neither the function nor any it calls assigns it, except in a
//! `shared class`, whose fields other fibers assign too. An assignment
//! after which nothing reads the local, nor what is read through it, takes
//! nothing from it: `insert` in a tree walks down counting no node, though
//! it hangs the new one at the end ([`Last`]). Nor does one that is made
//! before the local has a value.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::{FnLower, Lower, Val};
use crate::effects::Kept;
use crate::{Base, MTy, Operand, Place, Terminator};

/// The `var` fields a function may assign, each by the topmost class of its
/// line and its index; `None` when it may be any.
pub(super) type Written = Option<Rc<HashSet<(hir::AdtId, usize)>>>;

/// An assignment of a field, as a statement of its own, and the locals
/// that may have a value before it and that code which may run after it
/// names.
pub(super) struct Last {
    target: ExprId,
    fields: HashSet<(hir::AdtId, usize)>,
    after: HashSet<hir::LocalId>,
}

/// Above this many functions reached, a function may assign any field.
const REACHED: usize = 256;

/// What the body of a function assigns and calls itself.
#[derive(Default)]
pub(super) struct Changes {
    fields: HashSet<(hir::AdtId, usize)>,
    calls: Vec<(hir::FuncId, Vec<Ty>)>,
    /// It runs code that is not known here.
    unknown: bool,
    /// What letting go of its locals, and of what its calls give, may run.
    gone: Ends,
}

/// What letting go of a value may run: the `close()` of what goes with it.
#[derive(Clone, Default)]
pub(super) struct Ends {
    pub(super) calls: Vec<(hir::FuncId, Vec<Ty>)>,
    /// Not all of them are known here.
    pub(super) unknown: bool,
}

impl Changes {
    fn end(&mut self, ends: &Ends) {
        self.calls.extend(ends.calls.iter().cloned());
        self.unknown |= ends.unknown;
    }
}

impl Ends {
    fn end(&mut self, ends: &Ends) {
        for call in &ends.calls {
            if !self.calls.contains(call) {
                self.calls.push(call.clone());
            }
        }
        self.unknown |= ends.unknown;
    }
}

impl Lower<'_> {
    /// Each `close()` that letting go of a `ty` may run, for the last
    /// reference to it or to something it holds. That of a `shared` class
    /// is left out: it reaches no field that a loan could rest on.
    pub(super) fn ends_of(&mut self, ty: Ty) -> Rc<Ends> {
        if let Some(known) = self.ends.get(&ty) {
            return known.clone();
        }
        let mut out = Ends::default();
        self.add_ends(ty, &mut Vec::new(), &mut out);
        let out = Rc::new(out);
        self.ends.insert(ty, out.clone());
        out
    }

    fn add_ends(&mut self, ty: Ty, seen: &mut Vec<Ty>, out: &mut Ends) {
        if out.unknown || seen.contains(&ty) {
            return;
        }
        seen.push(ty);
        let hir = self.hir;
        let parts: Vec<Ty> = match ty {
            Ty::Nullable(_) => vec![self.tys.inner(ty).unwrap()],
            // Whatever the program puts in one, or a lambda captured.
            Ty::Dyn(_) | Ty::Fn(_) => {
                for (i, def) in hir.adts.iter().enumerate() {
                    let id = hir::AdtId(i as u32);
                    if !self.closes(id) || def.shared || hir.func(def.ctor).span.file == hir.prelude_file {
                        continue;
                    }
                    if def.generics.is_empty() {
                        self.add_close(Ty::Adt(id), out);
                    } else {
                        out.unknown = true;
                    }
                }
                return;
            }
            _ if self.is_task(ty) => vec![self.task_result(ty)],
            _ if self.list_elem(ty).is_some() => self.list_elem(ty).into_iter().collect(),
            Ty::Adt(_) | Ty::App(_) => {
                // The elements of an `Array` are in no field.
                let (id, mut parts) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())).unwrap();
                let def = hir.adt(id);
                if def.shared {
                    return;
                }
                self.add_close(ty, out);
                for (i, field) in def.fields.iter().enumerate() {
                    if !field.weak {
                        parts.push(self.field_ty(ty, i));
                    }
                }
                for (v, variant) in def.variants.iter().enumerate() {
                    for i in 0..variant.fields.len() {
                        parts.push(self.variant_value_ty(ty, v, i));
                    }
                }
                // An instance of a class below it may be there.
                for (i, below) in hir.adts.iter().enumerate().filter(|(_, d)| def.open && d.parent.is_some()) {
                    let below_id = hir::AdtId(i as u32);
                    if below_id == id || self.top_of(below_id) != self.top_of(id) {
                        continue;
                    }
                    if below.generics.is_empty() {
                        parts.push(Ty::Adt(below_id));
                    } else {
                        out.unknown = true;
                    }
                }
                parts
            }
            _ => return,
        };
        for p in parts {
            self.add_ends(p, seen, out);
        }
    }

    /// The `close()` of the class type `ty`, when it has one.
    fn add_close(&mut self, ty: Ty, out: &mut Ends) {
        if let Some(m) = self.close_method(ty) {
            let call = self.instance_for(m, ty);
            if !out.calls.contains(&call) {
                out.calls.push(call);
            }
        }
    }

    /// Whether `f`, which the compiler writes, may let go of elements of
    /// the collection it changes.
    pub(super) fn drops_elements(&self, f: hir::FuncId) -> bool {
        let def = self.hir.func(f);
        matches!(def.kind, hir::FuncKind::Method { mutates: true, .. })
            && !matches!(def.name.as_str(), "List.add" | "List.reserveExtra" | "List.appendCopies" | "List.appendUnset")
    }

    /// The topmost class of the line of `adt`: a field has the same index
    /// in all of them.
    pub(super) fn top_of(&self, mut adt: hir::AdtId) -> hir::AdtId {
        while let Some((up, _)) = self.hir.adt(adt).parent.and_then(|p| self.tys.adt_of(p)) {
            adt = up;
        }
        adt
    }

    /// What `body`, with the type arguments `subst`, assigns and calls.
    fn changes_in(&mut self, body: &hir::Body, subst: &[(hir::ParamId, Ty)]) -> Changes {
        self.changes_but(body, subst, &[])
    }

    /// [`Self::changes_in`] without the fields that the assignments `but`
    /// change themselves. What letting go of the old value runs is in it.
    fn changes_but(&mut self, body: &hir::Body, subst: &[(hir::ParamId, Ty)], but: &[Last]) -> Changes {
        let mut out = Changes::default();
        let mut targets: Vec<ExprId> = Vec::new();
        let numbers = self.given_numbers(body);
        for x in &body.exprs {
            match &x.kind {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        match s {
                            hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => {
                                if !but.iter().any(|l| l.target == *target) {
                                    targets.push(*target);
                                }
                                // What was there may end.
                                let ty = self.tys.subst(body.expr(*target).ty, subst);
                                out.end(&self.ends_of(ty));
                            }
                            // It runs a `close()`.
                            hir::Stmt::Use { .. } => out.unknown = true,
                            hir::Stmt::Let { local, .. } => {
                                let ty = self.tys.subst(body.local(*local).ty, subst);
                                out.gone.end(&self.ends_of(ty));
                            }
                            _ => {}
                        }
                    }
                }
                ExprKind::Call { func, receiver, args, defaults, targs } => {
                    let def = self.hir.func(*func);
                    let mutates = match def.kind {
                        hir::FuncKind::Method { mutates, .. } => mutates,
                        hir::FuncKind::Trait { trait_, index } => {
                            self.hir.trait_def(trait_).members.get(index).is_some_and(|m| m.mutates)
                        }
                        _ => false,
                    };
                    if let Some(r) = receiver
                        && mutates
                    {
                        targets.push(*r);
                    }
                    let inout = |i: usize| def.params.get(i).is_none_or(|p| p.inout);
                    targets.extend(args.iter().filter(|(i, _)| inout(*i)).map(|(_, a)| *a));
                    let defaults = defaults.iter().filter_map(|i| def.params.get(*i)?.default);
                    out.calls.extend(defaults.map(|f| (f, Vec::new())));
                    let targs = targs.iter().map(|t| self.tys.subst(*t, subst)).collect();
                    out.calls.push((*func, targs));
                    let ty = self.tys.subst(x.ty, subst);
                    out.gone.end(&self.ends_of(ty));
                }
                // It only computes with numbers: nothing else runs.
                ExprKind::CallValue { .. } if numbers => {}
                // Another fiber may run meanwhile.
                ExprKind::CallValue { .. } | ExprKind::CallC { .. } | ExprKind::Async(_) | ExprKind::Await(_) => {
                    out.unknown = true;
                }
                ExprKind::New { adt, .. } => out.unknown |= self.closes(*adt),
                ExprKind::Interp(_) | ExprKind::Builtin(hir::Builtin::Print, _) => {
                    for e in super::shown_by(&x.kind) {
                        let ty = self.tys.subst(body.expr(e).ty, subst);
                        out.unknown |= !self.shows(ty, &mut out.calls);
                    }
                }
                _ => {}
            }
        }
        self.assigned_fields(body, subst, targets, &mut out);
        out
    }

    /// The fields that an assignment of each of `targets` changes.
    fn assigned_fields(
        &mut self,
        body: &hir::Body,
        subst: &[(hir::ParamId, Ty)],
        mut targets: Vec<ExprId>,
        out: &mut Changes,
    ) {
        while let Some(t) = targets.pop() {
            match body.expr(t).kind {
                ExprKind::Field { base, index } => {
                    let ty = self.tys.subst(body.expr(base).ty, subst);
                    match self.tys.adt_of(ty) {
                        Some((adt, _)) => {
                            out.fields.insert((self.top_of(adt), index));
                            // What refers to an object stays as it is.
                            if self.hir.adt(adt).kind == hir::AdtKind::Class {
                                continue;
                            }
                        }
                        None => out.unknown = true,
                    }
                    targets.push(base);
                }
                ExprKind::NonNull(x) | ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::Lift(x) => {
                    targets.push(x);
                }
                // `rows[i][j] = x` changes what holds `rows`.
                ExprKind::Call { receiver: Some(r), .. } => targets.push(r),
                ExprKind::SafeAccess { base, access, .. } => targets.extend([base, access]),
                _ => {}
            }
        }
    }

    /// Whether `body` is that of `Map.__updateAlone`: both compilers call it
    /// only with a function that computes with numbers (`update_alone`),
    /// so the function value it calls runs no other code.
    fn given_numbers(&mut self, body: &hir::Body) -> bool {
        let hir = self.hir;
        let alone = |f: &hir::FuncDef| f.name == "Map.__updateAlone" && f.span.file == hir.prelude_file;
        let found = *self.update_alone.get_or_insert_with(|| hir.funcs.iter().position(alone));
        found.is_some_and(|f| hir.funcs[f].body.as_ref().is_some_and(|b| std::ptr::eq(b, body)))
    }

    /// What the instance of `f` with `targs` assigns and calls itself.
    fn changes_of(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> Rc<Changes> {
        let (member, targs) = self.resolve(f, targs);
        let (f, targs) = self.expanded(member, targs);
        let key = (f, targs);
        if let Some(c) = self.changes.get(&key) {
            return c.clone();
        }
        let hir = self.hir;
        let def = hir.func(f);
        let mut out = match &def.body {
            Some(body) if body.root.is_some_and(|r| super::is_intrinsic(body, r)) => {
                // Written by the compiler: it runs only what it is given.
                let mut out = Changes {
                    unknown: def.params.iter().any(|p| matches!(p.ty, Ty::Fn(_) | Ty::Dyn(_))),
                    ..Changes::default()
                };
                // The `show()` of a collection runs that of its elements.
                if def.name.ends_with(".show") {
                    for t in &key.1 {
                        out.unknown |= !self.shows(*t, &mut out.calls);
                    }
                }
                if self.drops_elements(f) {
                    for t in &key.1 {
                        out.end(&self.ends_of(*t));
                    }
                }
                out
            }
            Some(body) => {
                let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(key.1.iter().copied()).collect();
                self.changes_in(body, &subst)
            }
            // A built-in operator has no body, nor has foreign code.
            None => Changes { unknown: !self.closed(f, &key.1), ..Changes::default() },
        };
        // Reached through a method table or `any Trait`: whatever is there.
        if self.through_table(member, &key.1) {
            match self.implementers(member, &key.1) {
                Some(calls) => out = Changes { calls, ..Changes::default() },
                None => out.unknown = true,
            }
        } else if hir.dispatch.keys().any(|(_, g)| *g == member) {
            match self.replacements(member) {
                Some(calls) => out.calls.extend(calls),
                None => out.unknown = true,
            }
        }
        let out = Rc::new(out);
        self.changes.insert(key, out.clone());
        out
    }

    /// The calls that one of the trait member `member` on an `any Trait`,
    /// `targs` with that type for `Self`, may stand for: one per type of
    /// the program that implements the trait. `None` when some are not
    /// known here: a generic type's, those of a trait the compiler itself
    /// implements for types, and what other cells of a live session have.
    pub(super) fn implementers(&mut self, member: hir::FuncId, targs: &[Ty]) -> Option<Vec<(hir::FuncId, Vec<Ty>)>> {
        let hir = self.hir;
        let def = hir.func(member);
        let hir::FuncKind::Trait { trait_, .. } = def.kind else { return None };
        if self.session.is_some() || def.span.file == hir.prelude_file {
            return None;
        }
        let own = hir.trait_def(trait_).generics.len();
        let mut out = Vec::new();
        let mut add = |ty: Ty, imp: &hir::Impl| {
            if imp.trait_ref.args == targs[..own] {
                let mut of = targs.to_vec();
                of[own] = ty;
                out.push((member, of));
            }
        };
        for (i, adt) in hir.adts.iter().enumerate() {
            let id = hir::AdtId(i as u32);
            if let Some(imp) = adt.impls.iter().find(|i| i.trait_ref.trait_ == trait_)
                && !hir.lambda_classes_unused.contains(&id)
            {
                if !adt.generics.is_empty() {
                    return None;
                }
                add(Ty::Adt(id), imp);
            }
        }
        for (ty, imp) in hir.builtin_impls.iter().filter(|(_, i)| i.trait_ref.trait_ == trait_) {
            add(*ty, imp);
        }
        Some(out)
    }

    /// The methods that replace `member` in classes below its own; `None`
    /// when one is of a generic class, or a trait's default.
    fn replacements(&self, member: hir::FuncId) -> Option<Vec<(hir::FuncId, Vec<Ty>)>> {
        if self.session.is_some() {
            return None;
        }
        let of = |g: u32| {
            let g = hir::FuncId(g);
            let def = self.hir.func(g);
            (matches!(def.kind, hir::FuncKind::Method { .. }) && def.generics.is_empty()).then(|| (g, Vec::new()))
        };
        self.replaced_by(member).into_iter().map(of).collect()
    }

    /// The `var` fields that code which does `first`, and all it calls,
    /// may assign; with `gone`, also by a `close()` of what it lets go of
    /// without a write.
    fn written_by(&mut self, first: Changes, gone: bool) -> Written {
        let mut fields = HashSet::new();
        let mut seen = HashSet::new();
        let mut queue = vec![Rc::new(first)];
        while let Some(c) = queue.pop() {
            if c.unknown || (gone && c.gone.unknown) || seen.len() > REACHED {
                return None;
            }
            fields.extend(c.fields.iter().copied());
            let ends = if gone { &c.gone.calls[..] } else { &[] };
            for call in c.calls.iter().chain(ends) {
                if seen.insert(call.clone()) {
                    queue.push(self.changes_of(call.0, call.1.clone()));
                }
            }
        }
        Some(Rc::new(fields))
    }

    /// The `var` fields that a call of `f` with `targs` may assign, with all
    /// it runs and every `close()` of what that lets go of; `None` when it
    /// may be any.
    pub(super) fn written_in_call(&mut self, f: hir::FuncId, targs: &[Ty]) -> Written {
        let key = (f, targs.to_vec());
        if let Some(known) = self.written_calls.get(&key) {
            return known.clone();
        }
        let first = Changes { calls: vec![key.clone()], ..Changes::default() };
        let written = self.written_by(first, true);
        self.written_calls.insert(key, written.clone());
        written
    }

    /// The `var` fields that `body` and all it calls may assign, also by a
    /// `close()` of what it lets go of.
    pub(super) fn written_here(&mut self, body: &hir::Body, subst: &[(hir::ParamId, Ty)]) -> Written {
        let own = self.changes_in(body, subst);
        self.written_by(own, true)
    }

    /// Whether `field` of a class may hold a value with parts, whose own
    /// methods change it where it is.
    fn holds_value(&self, (adt, index): (hir::AdtId, usize)) -> bool {
        let def = self.hir.adt(adt);
        let simple = |t: Ty| matches!(t, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str) || self.is_class(t);
        let plain = |t: Ty| simple(t) || self.tys.inner(t).is_some_and(simple);
        def.kind == hir::AdtKind::Class && !def.fields.get(index).is_some_and(|f| plain(f.ty))
    }
}

/// Adds the locals that `e` names to `out`.
fn names(body: &hir::Body, e: ExprId, out: &mut HashSet<hir::LocalId>) {
    if let ExprKind::Local(l) = body.expr(e).kind {
        out.insert(l);
    }
    for x in hir::expr_children(body, e) {
        names(body, x, out);
    }
}

/// Adds the locals that a statement in `e` gives a value to `out`.
fn gives(body: &hir::Body, e: ExprId, out: &mut HashSet<hir::LocalId>) {
    if let ExprKind::Block { stmts, .. } = &body.expr(e).kind {
        for s in stmts {
            match s {
                hir::Stmt::Let { local, .. } | hir::Stmt::Use { local, .. } => {
                    out.insert(*local);
                }
                hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => {
                    if let ExprKind::Local(l) = body.expr(*target).kind {
                        out.insert(l);
                    }
                }
                hir::Stmt::Expr(_) => {}
            }
        }
    }
    for x in hir::expr_children(body, e) {
        gives(body, x, out);
    }
}

impl FnLower<'_, '_> {
    /// Finds the locals that borrow: those of which every value does, the
    /// largest such set.
    pub(super) fn find_borrowers(&mut self) {
        let mut given: Vec<Vec<ExprId>> = vec![Vec::new(); self.body.locals.len()];
        let mut out: Vec<bool> = vec![false; self.body.locals.len()];
        let mut lost: Vec<hir::LocalId> = Vec::new();
        let body = self.body;
        for x in &body.exprs {
            match &x.kind {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        match s {
                            hir::Stmt::Let { local, init } => {
                                out[local.0 as usize] = true;
                                given[local.0 as usize].extend(init.iter().copied());
                            }
                            hir::Stmt::Assign { target, value } => {
                                if let ExprKind::Local(l) = body.expr(*target).kind {
                                    given[l.0 as usize].push(*value);
                                }
                            }
                            hir::Stmt::CompoundAssign { target, .. } => {
                                if let ExprKind::Local(l) = body.expr(*target).kind {
                                    lost.push(l);
                                }
                            }
                            hir::Stmt::Use { local, .. } => lost.push(*local),
                            hir::Stmt::Expr(_) => {}
                        }
                    }
                }
                ExprKind::Call { func, args, .. } => {
                    let params = &self.l.hir.func(*func).params;
                    for (i, a) in args {
                        if let ExprKind::Local(l) = body.expr(*a).kind
                            && params.get(*i).is_none_or(|p| p.inout)
                        {
                            lost.push(l);
                        }
                    }
                }
                _ => {}
            }
        }
        for l in lost {
            out[l.0 as usize] = false;
        }
        for (i, ok) in out.iter_mut().enumerate() {
            let def = &body.locals[i];
            let ty = self.local_tys[i];
            // A `var` of another type could be changed in place.
            *ok = *ok
                && !def.boxed
                && !def.inout
                && !self.cells[i]
                && !self.params.contains(&hir::LocalId(i as u32))
                && self.l.managed(ty)
                && (!def.mutable || self.l.instance(ty));
        }
        let lasts = if out.contains(&true) { self.last_writes(&given) } else { Vec::new() };
        let less = !lasts.is_empty();
        if less {
            let subst = self.subst.clone();
            let own = self.l.changes_but(self.body, &subst, &lasts);
            self.written = Some(self.l.written_by(own, false));
        }
        self.last_writes = lasts;
        loop {
            let mut changed = false;
            for i in 0..out.len() {
                if !out[i] {
                    continue;
                }
                self.deciding = Some(hir::LocalId(i as u32));
                let element = matches!(given[i][..], [e] if !body.locals[i].mutable && self.element(e, &out));
                let null = self.l.instance(self.local_tys[i]);
                if !element && !given[i].iter().all(|e| self.lends(*e, null, &out)) {
                    out[i] = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.deciding = None;
        self.last_writes = Vec::new();
        if less {
            self.written = None;
        }
        self.borrowed = (0..out.len()).filter(|i| out[*i]).map(|i| hir::LocalId(i as u32)).collect();
    }

    /// Whether `e` gives a reference that lives until the function returns,
    /// when the locals of `ok` hold such ones; `null` when it may be null.
    fn lends(&mut self, e: ExprId, null: bool, ok: &[bool]) -> bool {
        let body = self.body;
        match body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Null) => null,
            ExprKind::Lift(x) => self.l.niche(self.ty(e)) && self.lends(x, null, ok),
            ExprKind::Elvis { value, default } => {
                let ty = self.ty(value);
                self.ty(default) == Ty::Never
                    && self.l.niche(ty)
                    && self.l.tys.inner(ty) == Some(self.ty(e))
                    && self.lends(value, null, ok)
            }
            ExprKind::If { then, els: Some(els), .. } => {
                self.l.instance(self.ty(e)) && self.lends(then, null, ok) && self.lends(els, null, ok)
            }
            ExprKind::Block { ref stmts, tail: Some(x) } => stmts.is_empty() && self.lends(x, null, ok),
            ExprKind::Call { .. } => {
                let Some(kept) = self.lent_parts(e) else { return self.path(e, ok) };
                kept.from.into_iter().all(|x| self.path(x, ok))
                    && kept.through.into_iter().all(|(adt, index)| self.keeps_field(adt, index))
            }
            _ => self.path(e, ok),
        }
    }

    /// Whether `e` is `xs[i]` with `xs` such a list, which keeps its
    /// elements: no one changes in place what it does not hold alone.
    fn element(&mut self, e: ExprId, ok: &[bool]) -> bool {
        let Some((r, _)) = self.list_get(e) else { return false };
        match self.body.expr(r).kind {
            ExprKind::Local(l) => self.unassigned(l) && self.lasts(l, ok),
            _ => self.path(r, ok),
        }
    }

    /// Whether `e` reads a local that holds such a reference, `let` fields
    /// from one, or elements of a list found so.
    fn path(&mut self, e: ExprId, ok: &[bool]) -> bool {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => self.lasts(l, ok),
            ExprKind::NonNull(x) | ExprKind::Upcast(x) => self.l.instance(self.ty(x)) && self.path(x, ok),
            ExprKind::Field { base, index } => {
                let ty = self.ty(base);
                let Some((adt, _)) = self.l.tys.adt_of(ty) else { return false };
                // A field of a value is a part of what holds the value.
                let part = self.l.hir.adt(adt).kind == hir::AdtKind::Value;
                (part || self.l.is_class(ty)) && self.path(base, ok) && (part || self.keeps_field(adt, index))
            }
            ExprKind::Call { .. } => self.element(e, ok),
            _ => false,
        }
    }

    /// Whether field `index` of the class `adt` holds the same reference
    /// until the function returns.
    fn keeps_field(&mut self, adt: hir::AdtId, index: usize) -> bool {
        let def = self.l.hir.adt(adt);
        let Some(field) = def.fields.get(index) else { return false };
        if field.weak || (field.mutable && def.shared) {
            return false;
        }
        if !field.mutable {
            return true;
        }
        if self.written.is_none() {
            let subst = self.subst.clone();
            let own = self.l.changes_in(self.body, &subst);
            self.written = Some(self.l.written_by(own, false));
        }
        let key = (self.l.top_of(adt), index);
        self.written.iter().flatten().any(|w| !w.contains(&key))
            && !self
                .last_writes
                .iter()
                .any(|l| l.fields.contains(&key) && self.deciding.is_none_or(|x| l.after.contains(&x)))
    }

    /// The assignments of a field after which some locals are not read
    /// again. `given`: the values each local is given. A local is read as
    /// long as one that a value of it was read through.
    fn last_writes(&mut self, given: &[Vec<ExprId>]) -> Vec<Last> {
        let body = self.body;
        let Some(root) = body.root else { return Vec::new() };
        let mut assigns = false;
        let mut lets: HashSet<hir::LocalId> = self.params.iter().copied().collect();
        for x in &body.exprs {
            let ExprKind::Block { stmts, .. } = &x.kind else { continue };
            for s in stmts {
                match s {
                    hir::Stmt::Let { local, .. } => {
                        lets.insert(*local);
                    }
                    hir::Stmt::Assign { target, .. } => {
                        assigns |= matches!(body.expr(*target).kind, ExprKind::Field { .. });
                    }
                    _ => {}
                }
            }
        }
        if !assigns {
            return Vec::new();
        }
        let mut found = Vec::new();
        self.find_last(root, &HashSet::new(), true, &mut found);
        let mut before = HashMap::new();
        self.find_given(root, &mut HashSet::new(), &mut before);
        let mut out = Vec::new();
        for (target, mut after) in found {
            let mut queue: Vec<hir::LocalId> = after.iter().copied().collect();
            let mut all = true;
            while let Some(l) = queue.pop() {
                // A name that a pattern or a loop gives holds a part of
                // something else: what that is, is not followed.
                all &= lets.contains(&l);
                for e in &given[l.0 as usize] {
                    let mut read = HashSet::new();
                    names(body, *e, &mut read);
                    queue.extend(read.into_iter().filter(|x| after.insert(*x)));
                }
            }
            if all {
                let mut changes = Changes::default();
                let subst = self.subst.clone();
                self.l.assigned_fields(body, &subst, vec![target], &mut changes);
                if !changes.unknown {
                    if let Some(given) = before.get(&target) {
                        after.retain(|l| given.contains(l));
                    }
                    out.push(Last { target, fields: changes.fields, after });
                }
            }
        }
        out
    }

    /// Collects the assignments of a field in `e` with the locals named by
    /// what may run after each. `after`: those named after `e`; `alone`:
    /// `e` is a statement, not a part of an expression that holds other
    /// values meanwhile. A block that ends with `return` is one wherever it
    /// is: what waits outside it is not used any more.
    fn find_last(
        &self,
        e: ExprId,
        after: &HashSet<hir::LocalId>,
        alone: bool,
        found: &mut Vec<(ExprId, HashSet<hir::LocalId>)>,
    ) {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::Lambda { .. } | ExprKind::Async(_) => {}
            ExprKind::Block { stmts, tail } => {
                let end = tail.or(match stmts.last() {
                    Some(hir::Stmt::Expr(x)) => Some(*x),
                    _ => None,
                });
                let leaves = end.is_some_and(|x| matches!(body.expr(x).kind, ExprKind::Return(_)));
                let alone = alone || leaves;
                let mut after = if leaves { HashSet::new() } else { after.clone() };
                if let Some(t) = tail {
                    self.find_last(*t, &after, alone, found);
                    names(body, *t, &mut after);
                }
                for s in stmts.iter().rev() {
                    match s {
                        hir::Stmt::Assign { target, value } => {
                            if alone && matches!(body.expr(*target).kind, ExprKind::Field { .. }) {
                                found.push((*target, after.clone()));
                            }
                            self.find_last(*value, &after, false, found);
                            names(body, *target, &mut after);
                            names(body, *value, &mut after);
                        }
                        hir::Stmt::CompoundAssign { target, value, .. } => {
                            self.find_last(*value, &after, false, found);
                            names(body, *target, &mut after);
                            names(body, *value, &mut after);
                        }
                        hir::Stmt::Let { init, .. } => {
                            if let Some(x) = init {
                                self.find_last(*x, &after, false, found);
                                names(body, *x, &mut after);
                            }
                        }
                        hir::Stmt::Use { init, .. } => names(body, *init, &mut after),
                        hir::Stmt::Expr(x) => {
                            self.find_last(*x, &after, alone, found);
                            names(body, *x, &mut after);
                        }
                    }
                }
            }
            ExprKind::If { cond, then, els } => {
                self.find_last(*cond, after, false, found);
                self.find_last(*then, after, alone, found);
                if let Some(x) = els {
                    self.find_last(*x, after, alone, found);
                }
            }
            // The next turn runs after this one.
            ExprKind::While { .. } | ExprKind::ForRange { .. } => {
                let mut after = after.clone();
                names(body, e, &mut after);
                let inner = match body.expr(e).kind {
                    ExprKind::While { body, .. } | ExprKind::ForRange { body, .. } => body,
                    _ => unreachable!(),
                };
                for x in hir::expr_children(body, e) {
                    self.find_last(x, &after, alone && x == inner, found);
                }
            }
            _ => {
                for x in hir::expr_children(body, e) {
                    self.find_last(x, after, false, found);
                }
            }
        }
    }

    /// Goes through `e` as it runs: `given` are the locals that may have a
    /// value when it starts, and get those it gives one. `before` takes
    /// them for each assignment of a field.
    fn find_given(
        &self,
        e: ExprId,
        given: &mut HashSet<hir::LocalId>,
        before: &mut HashMap<ExprId, HashSet<hir::LocalId>>,
    ) {
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::Lambda { .. } | ExprKind::Async(_) => {}
            ExprKind::Block { stmts, tail } => {
                for s in stmts {
                    match s {
                        hir::Stmt::Let { local, init } => {
                            if let Some(x) = init {
                                self.find_given(*x, given, before);
                            }
                            given.insert(*local);
                        }
                        hir::Stmt::Assign { target, value } | hir::Stmt::CompoundAssign { target, value, .. } => {
                            self.find_given(*value, given, before);
                            self.find_given(*target, given, before);
                            match body.expr(*target).kind {
                                ExprKind::Local(l) => {
                                    given.insert(l);
                                }
                                ExprKind::Field { .. } => {
                                    before.insert(*target, given.clone());
                                }
                                _ => {}
                            }
                        }
                        hir::Stmt::Use { local, init, .. } => {
                            self.find_given(*init, given, before);
                            given.insert(*local);
                        }
                        hir::Stmt::Expr(x) => self.find_given(*x, given, before),
                    }
                }
                if let Some(x) = tail {
                    self.find_given(*x, given, before);
                }
            }
            ExprKind::If { cond, then, els } => {
                self.find_given(*cond, given, before);
                let mut other = given.clone();
                self.find_given(*then, given, before);
                if let Some(x) = els {
                    self.find_given(*x, &mut other, before);
                    given.extend(other);
                }
            }
            // The next turn of a loop runs after this one; for the rest,
            // the order of the parts does not matter.
            _ => {
                gives(body, e, given);
                for x in hir::expr_children(body, e) {
                    self.find_given(x, given, before);
                }
            }
        }
    }

    /// Whether the value that this function changes in place, its `self` or
    /// an `inout` parameter, may be changed by other code meanwhile: a
    /// function it calls or a `close()` it runs may reach the class that
    /// holds the value, and change it there. The checker counts on what
    /// this body does itself, so nothing it proved is taken then (32.10).
    pub(super) fn others_change(&mut self) -> bool {
        let none = self.body.proved.is_empty() && self.body.settled.is_empty() && self.body.never_taken.is_empty();
        if none || !self.params.iter().any(|l| self.by_ref(*l)) {
            return false;
        }
        let subst = self.subst.clone();
        match self.l.written_here(self.body, &subst) {
            Some(fields) => fields.iter().any(|f| self.l.holds_value(*f)),
            None => true,
        }
    }

    /// Whether `e` is a local that nothing reassigns, or an `inout` one, or
    /// a `let` field of a class or a field of a value reached from one: the
    /// same storage whenever it is found.
    pub(super) fn stays(&mut self, e: ExprId) -> bool {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => self.by_ref(l) || self.unassigned(l),
            ExprKind::Field { base, index } => {
                let def = self.l.tys.adt_of(self.ty(base)).map(|(a, _)| self.l.hir.adt(a));
                let kept = |d: &hir::AdtDef| match d.kind {
                    hir::AdtKind::Value => true,
                    hir::AdtKind::Class => d.fields.get(index).is_some_and(|f| !f.mutable && !f.weak),
                    _ => false,
                };
                def.is_some_and(kept) && self.stays(base)
            }
            // A null test changes nothing of a reference.
            ExprKind::NonNull(x) => self.l.instance(self.ty(x)) && self.stays(x),
            _ => false,
        }
    }

    fn lasts(&self, l: hir::LocalId, ok: &[bool]) -> bool {
        ok[l.0 as usize] || (self.unassigned(l) && self.params.contains(&l) && !self.by_ref(l))
    }

    /// Whether nothing reassigns `l` while it is in scope.
    fn unassigned(&self, l: hir::LocalId) -> bool {
        let d = self.body.local(l);
        !d.mutable && !d.boxed && !d.inout && !self.cells[l.0 as usize]
    }

    /// Whether `e`, an argument, needs no reference of its own for the
    /// call: what it reads lives until this function returns.
    pub(super) fn lent_path(&mut self, e: ExprId) -> bool {
        let mut ok = vec![false; self.body.locals.len()];
        for l in &self.borrowed {
            ok[l.0 as usize] = true;
        }
        let e = match self.body.expr(e).kind {
            ExprKind::Lift(x) if self.l.niche(self.ty(e)) => x,
            _ => e,
        };
        self.path(e, &ok)
    }

    /// The value `e` of a local that borrows it ([`Self::lends`]).
    pub(super) fn borrow_value(&mut self, e: ExprId) -> Val {
        match self.body.expr(e).kind {
            ExprKind::Lift(x) => self.borrow_value(x),
            ExprKind::Lit(_) => Val::Op(self.int(0, MTy::Ptr)),
            ExprKind::Elvis { value, default } => {
                let ty = self.ty(value);
                let v = self.borrow_value(value);
                let some = self.some_flag(v, ty);
                let (yes, no) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, no);
                self.open_temps();
                self.expr(default);
                self.close_temps();
                self.term_to(Terminator::Goto(yes), yes);
                self.payload(v, ty)
            }
            ExprKind::If { cond, then, els: Some(els) } => {
                if let Some(known) = self.decided(cond) {
                    return self.borrow_value(if known { then } else { els });
                }
                let c = self.condition(cond);
                let out = self.temp(MTy::Ptr);
                let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: c, then: yes, els: no }, yes);
                for (x, next) in [(then, no), (els, join)] {
                    let v = self.borrow_value(x);
                    self.store(out, v);
                    self.term_to(Terminator::Goto(join), next);
                }
                Val::Op(Operand::Copy(out))
            }
            ExprKind::Block { ref stmts, tail: Some(x) } if stmts.is_empty() => self.borrow_value(x),
            _ if self.glances(e) => self.glance(e).expect("elements take space"),
            ExprKind::Call { .. } if self.lent_parts(e).is_some() => self.lent_call(e),
            _ => self.expr(e),
        }
    }

    /// Whether `v` is a string literal or a list of numbers written in the
    /// program, which are never counted.
    pub(super) fn literal(&self, v: Val) -> bool {
        let (Val::Mem(p) | Val::Op(Operand::Copy(p))) = v else { return false };
        matches!(p, Place { base: Base::Local(l), offset: 0, .. } if self.literals.contains(&l))
    }

    /// Remember that `v` is the value of `e`.
    pub(super) fn note_origin(&mut self, v: Val, e: ExprId) {
        if self.l.names_kept
            && let Val::Mem(p) | Val::Op(Operand::Copy(p)) = v
        {
            self.origins.push((p, e));
        }
    }

    /// Name what `v`, about to be counted, is in the source.
    pub(super) fn name_kept(&mut self, v: Val) {
        let (Val::Mem(p) | Val::Op(Operand::Copy(p))) = v else { return };
        let base = match p.base {
            Base::Local(l) | Base::Deref(l) => l,
        };
        if let Some(&(_, e)) = self.origins.iter().rev().find(|(q, _)| q.base == p.base && q.offset <= p.offset) {
            let text = self.written_as(e);
            self.func.marks.kept.insert(base, Kept { text, again: None });
        }
    }

    /// `e` as the source writes it, near enough to be known there.
    fn written_as(&self, e: ExprId) -> String {
        let of = |x: ExprId| self.written_as(x);
        match &self.body.expr(e).kind {
            ExprKind::Local(l) if self.body.local(*l).name.starts_with('<') => "this value".to_string(),
            ExprKind::Local(l) => self.body.local(*l).name.clone(),
            ExprKind::Lit(hir::Lit::Int(n)) => n.to_string(),
            ExprKind::NonNull(x) | ExprKind::Upcast(x) | ExprKind::Downcast(x) | ExprKind::Lift(x) => of(*x),
            ExprKind::ToDyn(x) => of(*x),
            ExprKind::Field { base, index } => {
                let field = self.l.tys.adt_of(self.ty(*base)).and_then(|(a, _)| self.l.hir.adt(a).fields.get(*index));
                format!("{}.{}", of(*base), field.map_or("?", |f| f.name.as_str()))
            }
            ExprKind::Call { func, receiver, args, .. } => {
                if let Some((r, i)) = self.list_get(e) {
                    return format!("{}[{}]", of(r), of(i));
                }
                let name = self.l.hir.func(*func).name.rsplit('.').next().unwrap_or("?").to_string();
                let on = receiver.map_or(String::new(), |r| format!("{}.", of(r)));
                format!("{on}{name}({})", if args.is_empty() { "" } else { "…" })
            }
            ExprKind::Binary(..) => "an index".to_string(),
            _ => "this value".to_string(),
        }
    }
}
