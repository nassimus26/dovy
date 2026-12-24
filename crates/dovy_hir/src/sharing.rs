// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What generic code hands to other fibers (chapter 11.5). Inside a
//! generic function a `T` may be anything, so a task that captures one is
//! allowed there, and what is given for `T` is checked where it is known:
//! this pass finds the type parameters each function hands to another
//! fiber, through every call it makes, and reports the call that gives one
//! of them a type that is not safe to share.
//!
//! The compiler written in Dovy does the same in
//! `compiler/src/check/sharing.dovy`.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::effects::children;
use crate::{Body, Diagnostic, ExprId, ExprKind, FuncDef, FuncId, FuncKind, Hir, ParamId, TraitId, Ty};

/// The prelude's functions that run their function argument, or what
/// follows them, in other fibers, on elements the caller may still hold:
/// each hands its `T` over. Its other functions only hand over what a task
/// made and gave up.
const HANDS_T: [&str; 8] = [
    "List.parMap",
    "List<T>.tryParMap",
    "List<T>.parEach",
    "List<T>.tryParEach",
    "Seq.mapConcurrent",
    "Seq.mapUnordered",
    "Seq.buffer",
    "Seq.merge",
];

/// What `@Cached` keeps its results with, in `std/cache`: of a function
/// returning a `Result` only the `Ok`s are kept, and a fiber that waited
/// for a load that failed makes its own, so no error reaches another fiber.
const KEEPS_OK: (&str, &str) = ("std.cache", "keptCache");

/// The type parameters each function hands to another fiber.
type Needs = HashMap<FuncId, BTreeSet<ParamId>>;

/// One place where types are given to parameters: a call, or a value put
/// behind a trait.
struct Given {
    /// The function the place is in.
    func: FuncId,
    at: ExprId,
    /// The function called, with its type arguments.
    call: Option<(FuncId, Vec<Ty>)>,
    /// Types whose methods may be called through a trait from here on.
    behind: Vec<(Ty, TraitId)>,
}

pub(crate) fn check(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    let mut pass = Pass { hir, tys: hir.tys.clone(), needs: Needs::new(), given: Vec::new() };
    for (i, f) in hir.funcs.iter().enumerate() {
        let id = FuncId(i as u32);
        if f.span.file == hir.prelude_file {
            if HANDS_T.contains(&f.name.as_str()) {
                // `T` is the first type parameter of `List` and of `Seq`.
                pass.needs.entry(id).or_default().extend(f.generics.first());
            }
            continue;
        }
        if let Some(body) = &f.body
            && let Some(root) = body.root
        {
            pass.collect(id, body, root, false);
        }
    }
    pass.solve();
    pass.report(diags);
}

struct Pass<'a> {
    hir: &'a Hir,
    tys: crate::TyTable,
    needs: Needs,
    given: Vec<Given>,
}

impl Pass<'_> {
    /// The parameters captured by the tasks and `shared` functions of a
    /// body, and the places in it that give types to parameters. `runs`:
    /// `e` is a lambda that another fiber runs.
    fn collect(&mut self, func: FuncId, body: &Body, e: ExprId, runs: bool) {
        let expr = body.expr(e);
        match &expr.kind {
            ExprKind::Lambda { captures, .. } if runs || self.hir.fn_is_shared(expr.ty) => {
                for c in captures {
                    let mut found = BTreeSet::new();
                    self.holds(body.local(*c).ty, &mut found, &mut Vec::new());
                    if !found.is_empty() {
                        self.needs.entry(func).or_default().extend(found);
                    }
                }
            }
            ExprKind::Async(f) => {
                self.collect(func, body, *f, true);
                return;
            }
            ExprKind::Call { func: g, receiver, args, targs, .. } => {
                let def = self.hir.func(*g);
                if !targs.is_empty() {
                    let mut behind = Vec::new();
                    for (p, t) in def.generics.iter().zip(targs) {
                        for b in &self.hir.params[p.0 as usize].bounds {
                            self.behind(*t, b.trait_, &mut behind);
                        }
                    }
                    self.given.push(Given { func, at: e, call: Some((*g, targs.clone())), behind });
                }
                // A `seq` block runs in a task of its own (chapter 8.6).
                let seq = def.span.file == self.hir.prelude_file
                    && matches!(def.name.as_str(), "__seqBlock" | "__trySeqBlock");
                if let Some(r) = receiver {
                    self.collect(func, body, *r, false);
                }
                for (_, a) in args {
                    self.collect(func, body, *a, seq);
                }
                return;
            }
            ExprKind::ToDyn(x) => {
                let mut behind = Vec::new();
                if let Some(tr) = self.hir.dyn_of(expr.ty) {
                    self.behind(body.expr(*x).ty, tr.trait_, &mut behind);
                }
                if !behind.is_empty() {
                    self.given.push(Given { func, at: e, call: None, behind });
                }
            }
            _ => {}
        }
        for c in children(body, e) {
            self.collect(func, body, c, false);
        }
    }

    /// Adds `ty` seen as a `trait_`, when it is a generic type: the methods
    /// of others hand over no type parameter of theirs.
    fn behind(&self, ty: Ty, trait_: TraitId, out: &mut Vec<(Ty, TraitId)>) {
        if self.hir.adt_of(ty).is_some_and(|(_, args)| !args.is_empty()) {
            out.push((ty, trait_));
        }
    }

    /// Whether `ty` is safe to share, taking its type parameters to be:
    /// those it depends on go to `out`. As `Hir::shareable_with`.
    fn holds(&mut self, ty: Ty, out: &mut BTreeSet<ParamId>, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Param(p) => {
                out.insert(p);
                true
            }
            Ty::Nullable(_) => match self.tys.inner(ty) {
                Some(t) => self.holds(t, out, seen),
                None => true,
            },
            Ty::Adt(_) | Ty::App(_) => {
                let Some((_, args)) = self.tys.adt_of(ty) else { return true };
                if args.is_empty() || seen.contains(&ty) {
                    return seen.contains(&ty) || self.hir.shareable_with(&mut self.tys, ty);
                }
                seen.push(ty);
                let Some(parts) = self.hir.shared_parts(&mut self.tys, ty) else {
                    return self.hir.shareable_with(&mut self.tys, ty);
                };
                // Every part, so that each parameter is found: `all` would stop at the first that fails.
                #[allow(clippy::unnecessary_fold)]
                let held = parts.into_iter().fold(true, |ok, t| self.holds(t, out, seen) && ok);
                held
            }
            _ => self.hir.shareable_with(&mut self.tys, ty),
        }
    }

    /// The type each needed parameter of a place is given, with the
    /// function that needs it.
    fn asked(&self, g: &Given) -> Vec<(FuncId, ParamId, Ty)> {
        let mut out = Vec::new();
        if let Some((f, targs)) = &g.call
            && let Some(needs) = self.needs.get(f)
        {
            let generics = &self.hir.func(*f).generics;
            let def = self.hir.func(*f);
            let oks =
                def.name == KEEPS_OK.1 && self.hir.file_packages.get(def.span.file).is_some_and(|p| p == KEEPS_OK.0);
            let kept = |t: Ty| match self.hir.result_of(t) {
                Some((ok, _)) if oks => ok,
                _ => t,
            };
            out.extend(generics.iter().zip(targs).filter(|(p, _)| needs.contains(p)).map(|(p, t)| (*f, *p, kept(*t))));
        }
        for (ty, trait_) in &g.behind {
            let Some((adt, args)) = self.hir.adt_of(*ty) else { continue };
            let def = self.hir.adt(adt);
            for imp in def.impls.iter().filter(|i| self.reaches(*trait_, i.trait_ref.trait_)) {
                for f in &imp.funcs {
                    let Some(needs) = self.needs.get(f) else { continue };
                    let given = def.generics.iter().zip(args);
                    out.extend(given.filter(|(p, _)| needs.contains(p)).map(|(p, t)| (*f, *p, *t)));
                }
            }
        }
        out
    }

    /// Whether `to` is `from` or a trait it extends.
    fn reaches(&self, from: TraitId, to: TraitId) -> bool {
        let mut todo = vec![from];
        let mut seen = HashSet::new();
        while let Some(t) = todo.pop() {
            if t == to {
                return true;
            }
            if seen.insert(t) {
                todo.extend(self.hir.trait_def(t).supers.iter().map(|s| s.trait_));
            }
        }
        false
    }

    /// The needs of every function, to a fixed point: a function that
    /// gives its own parameter where one is needed needs it too.
    fn solve(&mut self) {
        let given = std::mem::take(&mut self.given);
        loop {
            let mut changed = self.members();
            for g in &given {
                for (_, _, t) in self.asked(g) {
                    let mut found = BTreeSet::new();
                    self.holds(t, &mut found, &mut Vec::new());
                    for p in found {
                        changed |= self.needs.entry(g.func).or_default().insert(p);
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.given = given;
    }

    /// A trait's member needs what any implementation of it needs of the
    /// member's own type parameters.
    fn members(&mut self) -> bool {
        let mut changed = false;
        for a in &self.hir.adts {
            for imp in &a.impls {
                let t = self.hir.trait_def(imp.trait_ref.trait_);
                for (m, f) in t.members.iter().zip(&imp.funcs) {
                    if m.func == *f {
                        continue;
                    }
                    let Some(needs) = self.needs.get(f) else { continue };
                    let own = own_generics(self.hir, self.hir.func(*f));
                    let theirs = &self.hir.func(m.func).generics[t.generics.len() + 1..];
                    let found: Vec<ParamId> =
                        theirs.iter().zip(own).filter(|(_, p)| needs.contains(p)).map(|(q, _)| *q).collect();
                    for p in found {
                        changed |= self.needs.entry(m.func).or_default().insert(p);
                    }
                }
            }
        }
        changed
    }

    /// An error for each place that gives a needed parameter a type that
    /// is not safe to share.
    fn report(&mut self, diags: &mut Vec<Diagnostic>) {
        let given = std::mem::take(&mut self.given);
        for g in &given {
            let mut said = HashSet::new();
            for (f, p, t) in self.asked(g) {
                if self.holds(t, &mut BTreeSet::new(), &mut Vec::new()) || !said.insert((f, t)) {
                    continue;
                }
                let caller = self.hir.func(g.func);
                let range = caller.body.as_ref().map(|b| b.expr(g.at).span.range).unwrap_or(caller.span.range);
                let name = &self.hir.func(f).name;
                let param = &self.hir.params[p.0 as usize].name;
                diags.push(Diagnostic {
                    file: caller.span.file,
                    range,
                    message: format!(
                        "`{name}` hands its `{param}` to other fibers, so it must be safe to share, and `{}` is not",
                        self.hir.show(t)
                    ),
                    help: Some(
                        self.hir
                            .share_help(t, "make the class a `shared class`, or give a value with what is needed")
                            .into(),
                    ),
                });
            }
        }
    }
}

/// The type parameters a function declares itself, after its type's.
fn own_generics<'a>(hir: &Hir, f: &'a FuncDef) -> &'a [ParamId] {
    let outer = match f.kind {
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => hir.adt(adt).generics.len(),
        _ => 0,
    };
    f.generics.get(outer..).unwrap_or(&[])
}
