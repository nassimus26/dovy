// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reflective members that a call finds through a trait or a class's
//! method table (chapter 13.5): a method that implements a trait's, one an
//! open class has, and the default of a trait.
//!
//! Such a call names the member, not the function that runs, and generic
//! code makes it for types known only where that code is used. So the call
//! keeps the member, and once every body is checked the program is gone
//! through as code generation will: from the functions without type
//! parameters, into each instance they call. Each type met gets the
//! expansions of its reflective members, kept in `Hir::late`, where code
//! generation and the compile-time interpreter find them.

use std::collections::{HashSet, VecDeque};

use super::ensure_body;
use super::reflect::specialize;
use crate::collect::{Cx, Source};
use crate::reflect::Site;
use crate::{AdtId, ExprKind, FuncId, FuncKind, ParamId, PatKind, Span, TableEntry, TraitId, TraitRef, Ty};

/// Types nested deeper than this are not gone into: an instance that calls
/// itself with ever larger types is reported by code generation (2.13).
const DEEP: u32 = 24;

/// Where the expansions of the late member `f` read members from: the
/// code it is written in, since a call through a trait has no one place.
fn site_of(cx: &Cx, f: FuncId) -> Site {
    let file = match &cx.sources[f.0 as usize] {
        Source::Fun { file, .. } | Source::Generated { file, .. } => *file,
        _ => cx.hir.funcs[f.0 as usize].span.file,
    };
    let adt = match cx.hir.funcs[f.0 as usize].kind {
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => Some(adt),
        _ => None,
    };
    Site { pkg: cx.pkgs.pkg_of(file), adt, test: cx.test_access(file) }
}

/// The function a call of `f` with `targs` runs, and its type arguments:
/// for a trait's member, that of the type given for `Self`. The same
/// choice as `resolve` of `dovy_mir`'s lowering.
pub(super) fn member_for(cx: &mut Cx, f: FuncId, targs: Vec<Ty>) -> (FuncId, Vec<Ty>) {
    let FuncKind::Trait { trait_, index } = cx.hir.funcs[f.0 as usize].kind else { return (f, targs) };
    let g = cx.hir.trait_def(trait_).generics.len();
    let Some(&on) = targs.get(g) else { return (f, targs) };
    if let Some(imp) = cx.hir.builtin_impl(on, trait_) {
        let target = imp.funcs[index];
        return if target == f { (f, targs) } else { (target, targs[g + 1..].to_vec()) };
    }
    let Some((adt, args)) = cx.hir.adt_of(on).map(|(a, x)| (a, x.to_vec())) else { return (f, targs) };
    if Some(trait_) == cx.hir.show_trait
        && let Some(m) = cx.hir.show_methods.get(&adt)
    {
        return (*m, args);
    }
    if Some(trait_) == cx.hir.ord_trait
        && let Some(m) = cx.hir.ord_methods.get(&adt)
    {
        return (*m, args);
    }
    let Some(target) =
        cx.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == trait_).and_then(|i| i.funcs.get(index)).copied()
    else {
        return (f, targs);
    };
    if target == f {
        return (f, targs);
    }
    let mut t = owner_args(cx, target, on).unwrap_or(args);
    t.extend_from_slice(&targs[g + 1..]);
    (target, t)
}

/// The type arguments that the class declaring the method `f` has in `on`,
/// which is that class or a subclass of it.
fn owner_args(cx: &mut Cx, f: FuncId, on: Ty) -> Option<Vec<Ty>> {
    let FuncKind::Method { adt: owner, .. } = cx.hir.funcs[f.0 as usize].kind else { return None };
    let up = cx.hir.ancestor(on, owner)?;
    cx.hir.adt_of(up).map(|(_, a)| a.to_vec())
}

/// The expansion of the late member `f` for `targs`, made now if it is
/// new, with whether it is; `None` when `f` is not one, or the types are
/// not all known.
pub(super) fn late_expansion(cx: &mut Cx, f: FuncId, targs: &[Ty]) -> Option<(FuncId, bool)> {
    if !cx.reflect.late.contains(&f)
        || targs.len() != cx.hir.funcs[f.0 as usize].generics.len()
        || targs.iter().any(|t| *t == Ty::Error || cx.hir.has_params(*t))
    {
        return None;
    }
    let key = (f, targs.to_vec());
    if let Some(x) = cx.hir.late.get(&key) {
        return Some((*x, false));
    }
    let site = site_of(cx, f);
    match specialize(cx, f, targs, site) {
        Ok((x, kept)) => {
            cx.hir.late.insert(key, x);
            cx.diags.extend(kept);
            Some((x, true))
        }
        Err((message, help)) => {
            let span = cx.hir.funcs[f.0 as usize].span;
            cx.error(span.file, span.range, message, Some(help));
            None
        }
    }
}

struct Walk {
    /// Instances to go through, each with where the program asks for it.
    queue: VecDeque<(FuncId, Vec<Ty>, Span)>,
    seen: HashSet<(FuncId, Vec<Ty>)>,
    types: HashSet<Ty>,
    /// The types of `types` that are declared, in the order they were met.
    met: Vec<Ty>,
    /// The traits that values are tested for, and those they extend: any
    /// type met that implements one may run its members through a table.
    tested: HashSet<TraitId>,
}

/// Make every expansion of a late member that the program may run.
pub(super) fn expand_late(cx: &mut Cx) {
    if cx.reflect.late.is_empty() {
        return;
    }
    let mut w = Walk {
        queue: VecDeque::new(),
        seen: HashSet::new(),
        types: HashSet::new(),
        met: Vec::new(),
        tested: HashSet::new(),
    };
    for i in 0..cx.hir.funcs.len() {
        let def = &cx.hir.funcs[i];
        if def.generics.is_empty() && def.body.as_ref().is_some_and(|b| b.root.is_some()) {
            let span = def.span;
            w.add(cx, FuncId(i as u32), Vec::new(), span);
        }
    }
    while let Some((f, targs, from)) = w.queue.pop_front() {
        w.instance(cx, f, &targs, from);
    }
}

impl Walk {
    fn add(&mut self, cx: &mut Cx, f: FuncId, targs: Vec<Ty>, from: Span) {
        if targs.iter().any(|t| *t == Ty::Error || cx.hir.has_params(*t) || cx.hir.tys.depth(*t) > DEEP) {
            return;
        }
        if cx.reflect.late.contains(&f) {
            return self.late(cx, f, &targs, from);
        }
        if self.seen.insert((f, targs.clone())) {
            self.queue.push_back((f, targs, from));
        }
    }

    fn late(&mut self, cx: &mut Cx, f: FuncId, targs: &[Ty], from: Span) {
        let Some((x, new)) = late_expansion(cx, f, targs) else { return };
        if new && cx.reflect.expansions.get(&x).is_some_and(|e| e.failed) {
            let name = cx.hir.funcs[f.0 as usize].name.clone();
            let shown = targs.iter().map(|t| format!("`{}`", cx.show(*t))).collect::<Vec<_>>().join(", ");
            cx.error(
                from.file,
                from.range,
                format!("`{name}` does not compile for {shown}"),
                Some("its body, expanded for these types, has the errors reported with it".into()),
            );
        }
        self.add(cx, x, Vec::new(), from);
    }

    /// Go through the body of `f` for `targs`.
    fn instance(&mut self, cx: &mut Cx, f: FuncId, targs: &[Ty], from: Span) {
        ensure_body(cx, f);
        let def = &cx.hir.funcs[f.0 as usize];
        let Some(body) = def.body.clone() else { return };
        // An instance is asked for by the program's code that led to it.
        let own = def.generics.is_empty() && !cx.reflect.is_expansion(f);
        let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        for e in &body.exprs {
            let at = if own { e.span } else { from };
            let ty = cx.hir.subst(e.ty, &subst);
            self.meet(cx, ty, at);
            match &e.kind {
                ExprKind::Call { func, targs, defaults, .. } => {
                    let targs: Vec<Ty> = targs.iter().map(|t| cx.hir.subst(*t, &subst)).collect();
                    for d in defaults {
                        if let Some(d) = cx.hir.funcs[func.0 as usize].params.get(*d).and_then(|p| p.default) {
                            let n = cx.hir.funcs[d.0 as usize].generics.len().min(targs.len());
                            self.add(cx, d, targs[..n].to_vec(), at);
                        }
                    }
                    let (g, t) = member_for(cx, *func, targs);
                    self.add(cx, g, t, at);
                }
                ExprKind::ToDyn(x) => {
                    let concrete = cx.hir.subst(body.expr(*x).ty, &subst);
                    if let Some(tr) = cx.hir.dyn_of(ty).cloned() {
                        self.table(cx, concrete, &tr, at);
                    }
                }
                ExprKind::CCallback(g) => self.add(cx, *g, Vec::new(), at),
                ExprKind::Cast { target, .. } | ExprKind::TypeTest { target, .. } => {
                    let to = cx.hir.subst(*target, &subst);
                    self.test(cx, to, at);
                }
                _ => {}
            }
        }
        for p in &body.pats {
            if let PatKind::Type { target, .. } = p.kind {
                let to = cx.hir.subst(target, &subst);
                self.test(cx, to, from);
            }
        }
        for l in &body.locals {
            let ty = cx.hir.subst(l.ty, &subst);
            self.meet(cx, ty, from);
        }
    }

    /// A value is tested for the type `to`: of a trait type, the types met so
    /// far that implement it.
    fn test(&mut self, cx: &mut Cx, to: Ty, from: Span) {
        let Some(tr) = cx.hir.dyn_of(to).cloned() else { return };
        for t in cx.hir.with_supers(&tr, None) {
            if !self.tested.insert(t.trait_) {
                continue;
            }
            for ty in self.met.clone() {
                self.implementations(cx, ty, Some(t.trait_), from);
            }
        }
    }

    /// The traits `ty` implements, or `only` that one.
    fn implementations(&mut self, cx: &mut Cx, ty: Ty, only: Option<TraitId>, from: Span) {
        let Some((adt, args)) = cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return };
        let subst: Vec<(ParamId, Ty)> = cx.hir.adt(adt).generics.iter().copied().zip(args).collect();
        for i in cx.hir.adt(adt).impls.clone() {
            if only.is_none_or(|t| t == i.trait_ref.trait_) {
                self.implementation(cx, ty, &i, &subst, from);
            }
        }
    }

    /// The method table of `concrete` for a trait type.
    fn table(&mut self, cx: &mut Cx, concrete: Ty, tr: &TraitRef, from: Span) {
        for t in cx.hir.with_supers(tr, None) {
            let members: Vec<FuncId> = cx.hir.trait_def(t.trait_).members.iter().map(|m| m.func).collect();
            for m in members {
                let mut targs = t.args.clone();
                targs.push(concrete);
                let (g, t) = member_for(cx, m, targs);
                self.add(cx, g, t, from);
            }
        }
    }

    /// A type the program has values of: its reflective members, and what
    /// runs on its values without being called by name.
    fn meet(&mut self, cx: &mut Cx, ty: Ty, from: Span) {
        if self.types.contains(&ty) || ty == Ty::Error || cx.hir.has_params(ty) || cx.hir.tys.depth(ty) > DEEP {
            return;
        }
        self.types.insert(ty);
        if let Some(inner) = cx.hir.inner(ty) {
            return self.meet(cx, inner, from);
        }
        let Some((adt, args)) = cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else {
            let impls: Vec<crate::Impl> =
                cx.hir.builtin_impls.iter().filter(|(t, _)| *t == ty).map(|(_, i)| i.clone()).collect();
            for i in impls {
                self.implementation(cx, ty, &i, &[], from);
            }
            return;
        };
        for a in &args {
            self.meet(cx, *a, from);
        }
        let subst: Vec<(ParamId, Ty)> = cx.hir.adt(adt).generics.iter().copied().zip(args.iter().copied()).collect();
        self.met.push(ty);
        self.implementations(cx, ty, None, from);
        self.own_table(cx, adt, ty, &subst, from);
        for f in [cx.hir.show_methods.get(&adt), cx.hir.ord_methods.get(&adt)]
            .into_iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
        {
            self.add(cx, f, args.clone(), from);
        }
    }

    /// The members of one trait on `ty`: the reflective ones, and all of a
    /// trait whose members run without a call (`close`, `equals`, `hash`).
    fn implementation(&mut self, cx: &mut Cx, ty: Ty, i: &crate::Impl, subst: &[(ParamId, Ty)], from: Span) {
        let tr = i.trait_ref.trait_;
        let silent = [cx.hir.closeable, cx.hir.eq_trait, cx.hir.hash_trait, cx.hir.ord_trait].contains(&Some(tr))
            || self.tested.contains(&tr);
        for (f, member) in i.funcs.iter().zip(cx.hir.trait_def(tr).members.clone()) {
            if !silent && !cx.reflect.late.contains(f) {
                continue;
            }
            // Its own type parameters are known at a call only.
            let outer = cx.hir.trait_def(tr).generics.len() + 1;
            if cx.hir.funcs[member.func.0 as usize].generics.len() > outer {
                continue;
            }
            let mut targs: Vec<Ty> = i.trait_ref.args.iter().map(|a| cx.hir.subst(*a, subst)).collect();
            targs.push(ty);
            let (g, t) = match *f == member.func {
                true => (*f, targs),
                false => (*f, owner_args(cx, *f, ty).unwrap_or_default()),
            };
            self.add(cx, g, t, from);
        }
    }

    /// The method table of a class in a hierarchy (chapter 5.6).
    fn own_table(&mut self, cx: &mut Cx, adt: AdtId, ty: Ty, subst: &[(ParamId, Ty)], from: Span) {
        for entry in cx.hir.method_tables.get(&adt).cloned().unwrap_or_default() {
            match entry {
                TableEntry::Func(g) => match cx.hir.funcs[g.0 as usize].kind {
                    FuncKind::Method { .. } => {
                        let args = owner_args(cx, g, ty).unwrap_or_default();
                        self.add(cx, g, args, from);
                    }
                    FuncKind::Trait { trait_, .. } => {
                        let imp = cx.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == trait_).cloned();
                        let mut targs: Vec<Ty> = imp
                            .map(|i| i.trait_ref.args.iter().map(|a| cx.hir.subst(*a, subst)).collect())
                            .unwrap_or_default();
                        targs.push(ty);
                        let (g, t) = member_for(cx, g, targs);
                        self.add(cx, g, t, from);
                    }
                    _ => self.add(cx, g, Vec::new(), from),
                },
                TableEntry::Trait(t) => {
                    let Some(i) = cx.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == t).cloned() else {
                        continue;
                    };
                    let args = i.trait_ref.args.iter().map(|a| cx.hir.subst(*a, subst)).collect();
                    self.table(cx, ty, &TraitRef { trait_: t, args }, from);
                }
            }
        }
    }
}
