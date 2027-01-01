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
//! `src/compiler/src/check/sharing.dovy`.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::effects::children;
use crate::pulled;
use crate::{AdtId, Body, Diagnostic, ExprId, ExprKind, FuncDef, FuncId, FuncKind, Hir, ParamId, TraitId, Ty};

/// The prelude's functions that run their function argument, or what
/// follows them, in other fibers, on elements the caller may still hold:
/// each hands over its first type parameter, and so does each public one
/// that calls it, such as `List.parMap` and `Seq.buffer`. The prelude's
/// other functions only hand over what a task made and gave up.
const HANDS_T: [&str; 5] = ["__parMap", "__tryParMap", "pump", "mapInOrder", "mapAsReady"];

/// What `@Cached` keeps its results with, in `src/std/cache`: of a function
/// returning a `Result` only the `Ok`s are kept, and a fiber that waited
/// for a load that failed makes its own, so no error reaches another fiber.
pub(crate) const KEEPS_OK: (&str, &str) = ("std.cache", "keptCache");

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
    /// The methods that may run from here on without being named: those of a
    /// value put behind a trait, and those by which an object made here
    /// replaces its superclass's. Each with what its type is given.
    behind: Vec<(FuncId, Vec<(ParamId, Ty)>)>,
}

/// An object of a `shared class` that is not safe to share, made here,
/// while its superclass is.
struct Above {
    func: FuncId,
    at: ExprId,
    ty: Ty,
    superclass: Ty,
}

pub(crate) fn check(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    let mut replacing: HashMap<AdtId, Vec<FuncId>> = HashMap::new();
    for f in hir.overrides.keys() {
        if let FuncKind::Method { adt, .. } = hir.func(*f).kind {
            replacing.entry(adt).or_default().push(*f);
        }
    }
    replacing.values_mut().for_each(|all| all.sort());
    let mut pass = Pass {
        hir,
        tys: hir.tys.clone(),
        late: Vec::new(),
        only_late: false,
        needs: Needs::new(),
        given: Vec::new(),
        above: Vec::new(),
        replacing,
    };
    for (i, f) in hir.funcs.iter().enumerate() {
        let id = FuncId(i as u32);
        let prelude = f.span.file == hir.prelude_file;
        if prelude && f.kind == FuncKind::Free && HANDS_T.contains(&f.name.as_str()) {
            pass.needs.entry(id).or_default().extend(f.generics.first());
        }
        if let Some(body) = &f.body
            && let Some(root) = body.root
        {
            if prelude { pass.calls(id, body, root) } else { pass.collect(id, body, root, None) }
        }
    }
    pass.late(diags);
    let mut pulled = Vec::new();
    pulled::check(&mut pass, &mut pulled);
    pass.solve();
    let mut handed = Vec::new();
    pass.report(&mut handed);
    // Elements that are not safe to share are said once, not again as what
    // the functions of their sequence use.
    pulled.retain(|p| !handed.iter().any(|h| (h.file, h.range) == (p.file, p.range)));
    diags.append(&mut pulled);
    diags.append(&mut handed);
}

/// The part of [`check`] that a program with other errors still gets: what
/// its tasks and `shared` functions take and what its `lazy let`s hold,
/// where the type was found unsafe to share only once every body was
/// checked (a class with a field whose type is not written). Left out, the
/// errors of a program hid one another: `Channel<Tally>` was said only
/// once the last other error was repaired.
pub(crate) fn late(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    let mut pass = Pass {
        hir,
        tys: hir.tys.clone(),
        late: Vec::new(),
        only_late: true,
        needs: Needs::new(),
        given: Vec::new(),
        above: Vec::new(),
        replacing: HashMap::new(),
    };
    for (i, f) in hir.funcs.iter().enumerate() {
        if f.span.file != hir.prelude_file
            && let Some(body) = &f.body
            && let Some(root) = body.root
        {
            pass.collect(FuncId(i as u32), body, root, None);
        }
    }
    let mut found = Vec::new();
    pass.late(&mut found);
    // What the bodies said already is not said again.
    found.retain(|d| {
        !diags.iter().any(|o| (o.file, o.range.start(), &o.message) == (d.file, d.range.start(), &d.message))
    });
    diags.append(&mut found);
}

/// What a fiber takes, for the message of a type found out late.
#[derive(Clone, Copy, PartialEq)]
enum Taken {
    Async,
    Seq,
    Shared,
}

/// A capture whose type was not known to be unsafe to share when the body
/// was checked: it has a field without a written type.
struct Late {
    func: FuncId,
    at: ExprId,
    taken: Taken,
    name: String,
    ty: Ty,
}

pub(crate) struct Pass<'a> {
    pub hir: &'a Hir,
    pub tys: crate::TyTable,
    late: Vec<Late>,
    /// Only the captures are asked for ([`late`]): the program has errors,
    /// and what its generic code hands over waits until they are gone.
    only_late: bool,
    needs: Needs,
    given: Vec<Given>,
    above: Vec<Above>,
    /// The methods of each class that replace one of its superclass's.
    replacing: HashMap<AdtId, Vec<FuncId>>,
}

impl Pass<'_> {
    /// The parameters captured by the tasks and `shared` functions of a
    /// body, and the places in it that give types to parameters. `runs`:
    /// `e` is a lambda that another fiber runs, for the block written there.
    fn collect(&mut self, func: FuncId, body: &Body, e: ExprId, runs: Option<(Taken, ExprId)>) {
        let expr = body.expr(e);
        match &expr.kind {
            ExprKind::Lambda { captures, .. } if runs.is_some() || self.hir.fn_is_shared(expr.ty) => {
                for c in captures {
                    let mut found = BTreeSet::new();
                    let local = body.local(*c);
                    if !self.holds(local.ty, &mut found, &mut Vec::new()) && !self.moves(func, local.ty) {
                        let (taken, at) = runs.unwrap_or((Taken::Shared, e));
                        self.late.push(Late { func, at, taken, name: local.name.clone(), ty: local.ty });
                    }
                    if !found.is_empty() {
                        self.needs.entry(func).or_default().extend(found);
                    }
                }
            }
            ExprKind::Async(f) => {
                self.collect(func, body, *f, Some((Taken::Async, e)));
                return;
            }
            ExprKind::Call { func: g, receiver, args, targs, .. } => {
                let def = self.hir.func(*g);
                if !targs.is_empty() && !self.only_late {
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
                    self.collect(func, body, *r, None);
                }
                for (_, a) in args {
                    self.collect(func, body, *a, seq.then_some((Taken::Seq, e)));
                }
                return;
            }
            ExprKind::ToDyn(x) if !self.only_late => {
                let mut behind = Vec::new();
                if let Some(tr) = self.hir.dyn_of(expr.ty) {
                    self.behind(body.expr(*x).ty, tr.trait_, &mut behind);
                }
                if !behind.is_empty() {
                    self.given.push(Given { func, at: e, call: None, behind });
                }
            }
            ExprKind::New { .. } if !self.only_late => self.made(func, e, expr.ty),
            _ => {}
        }
        for c in children(body, e) {
            self.collect(func, body, c, None);
        }
    }

    /// The calls of a body of the prelude, whose tasks take only what they
    /// may, so that what its functions hand over is known of their callers.
    fn calls(&mut self, func: FuncId, body: &Body, e: ExprId) {
        if let ExprKind::Call { func: g, targs, .. } = &body.expr(e).kind
            && !targs.is_empty()
        {
            self.given.push(Given { func, at: e, call: Some((*g, targs.clone())), behind: Vec::new() });
        }
        for c in children(body, e) {
            self.calls(func, body, c);
        }
    }

    /// Whether the end of a Go channel goes with what takes it.
    fn moves(&self, func: FuncId, ty: Ty) -> bool {
        let file = self.hir.func(func).span.file;
        self.hir.file_packages.get(file).is_some_and(|p| crate::gohandles::moves(self.hir, p, ty))
    }

    /// Whether `ty` is safe to share, or `None` where that depends on type
    /// parameters.
    pub fn decided(&mut self, ty: Ty) -> Option<bool> {
        if self.hir.shareable_at_sight(ty) == Some(true) && !self.tys.has_params(ty) {
            return Some(true);
        }
        let mut found = BTreeSet::new();
        let safe = self.holds(ty, &mut found, &mut Vec::new());
        if !safe { Some(false) } else { found.is_empty().then_some(true) }
    }

    /// Whether a value of `ty` may go from `func` to another fiber: what it
    /// depends on is asked of the callers.
    pub fn safe(&mut self, func: FuncId, ty: Ty) -> bool {
        let mut found = BTreeSet::new();
        let safe = self.holds(ty, &mut found, &mut Vec::new());
        if safe && !found.is_empty() {
            self.needs.entry(func).or_default().extend(found);
        }
        safe || self.moves(func, ty)
    }

    /// The types found out only now that every body is checked, where a
    /// class has a field without a written type.
    fn late(&mut self, diags: &mut Vec<Diagnostic>) {
        for l in std::mem::take(&mut self.late) {
            // In a program with errors, what is refused at sight was the
            // bodies' to say, here or in other words where it came from.
            if self.only_late && self.hir.shareable_at_sight(l.ty) == Some(false) {
                continue;
            }
            let shown = self.hir.show_with(&self.tys, l.ty);
            let (what, plain) = match l.taken {
                Taken::Async => (
                    "an `async` block can use",
                    "make the class a `shared class`, or give the task a value with what it needs",
                ),
                Taken::Seq => (
                    "a `seq` block can use",
                    "make the class a `shared class`, or pass the block a value with what it needs",
                ),
                Taken::Shared => (
                    "a `shared` function can capture",
                    "make the class a `shared class`, or pass what it needs as a parameter",
                ),
            };
            let (file, range) = self.place(l.func, l.at);
            diags.push(Diagnostic {
                file,
                range,
                message: format!("{what} only what is safe to share between fibers, and `{}` is a `{shown}`", l.name),
                help: Some(self.hir.share_help(l.ty, plain).into()),
            });
        }
        let mut lazies: Vec<(FuncId, FuncId)> = self.hir.lazy_lets.iter().map(|(f, init)| (*f, *init)).collect();
        lazies.sort();
        for (f, init) in lazies {
            let def = self.hir.func(f);
            // What `@Cached` keeps is asked where it is made.
            if self.holds(def.ret, &mut BTreeSet::new(), &mut Vec::new()) || self.made_to_keep_ok(init) {
                continue;
            }
            if self.only_late && self.hir.shareable_at_sight(def.ret) == Some(false) {
                continue;
            }
            diags.push(Diagnostic {
                file: def.span.file,
                range: def.span.range,
                message: format!(
                    "`{}` is read from any fiber, so its type must be safe to share, and `{}` is not",
                    def.name,
                    self.hir.show(def.ret)
                ),
                help: Some(self.hir.share_help(def.ret, "use a value type or a `shared class`").into()),
            });
        }
    }

    /// Whether the value of the initializer `init` is the cache of a
    /// `@Cached` function, made by the functions generated for it.
    fn made_to_keep_ok(&self, init: FuncId) -> bool {
        let mut f = init;
        for _ in 0..4 {
            let Some(body) = &self.hir.func(f).body else { return false };
            let mut at = body.root;
            while let Some(ExprKind::Block { tail, .. } | ExprKind::Return(tail)) = at.map(|e| &body.expr(e).kind) {
                at = *tail;
            }
            let Some(ExprKind::Call { func, .. }) = at.map(|e| &body.expr(e).kind) else { return false };
            if self.keeps_ok(*func) {
                return true;
            }
            f = *func;
        }
        false
    }

    fn keeps_ok(&self, f: FuncId) -> bool {
        let def = self.hir.func(f);
        def.name == KEEPS_OK.1 && self.hir.file_packages.get(def.span.file).is_some_and(|p| p == KEEPS_OK.0)
    }

    /// `ty` and the classes it extends, each with the types it is given.
    fn line(&mut self, ty: Ty) -> Vec<Ty> {
        let mut out = vec![ty];
        while let Some((adt, _)) = self.tys.adt_of(*out.last().unwrap())
            && let Some(up) = self.hir.adt(adt).parent
            && let Some((above, _)) = self.tys.adt_of(up)
            && let Some(up) = crate::ancestor(&self.hir.adts, &mut self.tys, *out.last().unwrap(), above)
        {
            out.push(up);
        }
        out
    }

    /// An object of the class `ty`, made at `at`. It may be used as one of
    /// its superclasses, whose type does not say what `ty` holds, nor what
    /// its methods hand over (chapter 11.6): both are asked here, once.
    fn made(&mut self, func: FuncId, at: ExprId, ty: Ty) {
        let line = self.line(ty);
        if line.len() < 2 {
            return;
        }
        let mut behind = Vec::new();
        for t in &line {
            let Some((adt, args)) = self.tys.adt_of(*t) else { continue };
            if args.is_empty() {
                continue;
            }
            let binds: Vec<(ParamId, Ty)> =
                self.hir.adt(adt).generics.iter().copied().zip(args.iter().copied()).collect();
            for f in self.replacing.get(&adt).into_iter().flatten() {
                behind.push((*f, binds.clone()));
            }
        }
        if !behind.is_empty() {
            self.given.push(Given { func, at, call: None, behind });
        }
        if !self.tys.adt_of(ty).is_some_and(|(adt, _)| self.hir.adt(adt).shared) {
            return;
        }
        let mut held = BTreeSet::new();
        let safe = self.holds(ty, &mut held, &mut Vec::new());
        for superclass in line.into_iter().skip(1) {
            let mut known = BTreeSet::new();
            let above = self.holds(superclass, &mut known, &mut Vec::new());
            let unseen: Vec<ParamId> = held.difference(&known).copied().collect();
            if !unseen.is_empty() {
                self.needs.entry(func).or_default().extend(unseen);
            }
            if above && !safe {
                self.above.push(Above { func, at, ty, superclass });
                break;
            }
        }
    }

    /// Adds the methods that run for `ty` seen as a `trait_`, its own or
    /// those of a class it extends, where their type is given any.
    fn behind(&mut self, ty: Ty, trait_: TraitId, out: &mut Vec<(FuncId, Vec<(ParamId, Ty)>)>) {
        if self.tys.adt_of(ty).is_none() {
            return;
        }
        let line = self.line(ty);
        for t in &line {
            let Some((adt, _)) = self.tys.adt_of(*t) else { continue };
            for imp in self.hir.adt(adt).impls.iter().filter(|i| self.reaches(trait_, i.trait_ref.trait_)) {
                for f in &imp.funcs {
                    let FuncKind::Method { adt: owner, .. } = self.hir.func(*f).kind else { continue };
                    let given = line.iter().filter_map(|t| self.tys.adt_of(*t)).find(|(a, _)| *a == owner);
                    let Some((_, args)) = given.filter(|(_, args)| !args.is_empty()) else { continue };
                    if out.iter().all(|(g, _)| g != f) {
                        let binds = self.hir.adt(owner).generics.iter().copied().zip(args.iter().copied());
                        out.push((*f, binds.collect()));
                    }
                }
            }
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
            let oks = self.keeps_ok(*f);
            let kept = |t: Ty| match self.hir.result_of(t) {
                Some((ok, _)) if oks => ok,
                _ => t,
            };
            out.extend(generics.iter().zip(targs).filter(|(p, _)| needs.contains(p)).map(|(p, t)| (*f, *p, kept(*t))));
        }
        for (f, binds) in &g.behind {
            let Some(needs) = self.needs.get(f) else { continue };
            out.extend(binds.iter().filter(|(p, _)| needs.contains(p)).map(|(p, t)| (*f, *p, *t)));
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

    /// Where the expression `at` of `func` is written.
    fn place(&self, func: FuncId, at: ExprId) -> (usize, dovy_syntax::TextRange) {
        let def = self.hir.func(func);
        let range = def.body.as_ref().map_or(def.span.range, |b| b.expr(at).span.range);
        (def.span.file, range)
    }

    /// An error for each place that gives a needed parameter a type that
    /// is not safe to share.
    fn report(&mut self, diags: &mut Vec<Diagnostic>) {
        for a in std::mem::take(&mut self.above) {
            let (file, range) = self.place(a.func, a.at);
            let (ty, superclass) = (self.hir.show_with(&self.tys, a.ty), self.hir.show_with(&self.tys, a.superclass));
            diags.push(Diagnostic {
                file,
                range,
                message: format!(
                    "a `{superclass}` may be used from any fiber, so the `{ty}` that extends it must be safe to share, and it is not"
                ),
                help: Some("give the classes it extends values or `shared class` instances".into()),
            });
        }
        let given = std::mem::take(&mut self.given);
        for g in &given {
            let mut said = HashSet::new();
            for (f, p, t) in self.asked(g) {
                if self.holds(t, &mut BTreeSet::new(), &mut Vec::new()) || !said.insert((f, t)) {
                    continue;
                }
                let (file, range) = self.place(g.func, g.at);
                if file == self.hir.prelude_file {
                    continue;
                }
                let name = &self.hir.func(f).name;
                let param = &self.hir.params[p.0 as usize].name;
                diags.push(Diagnostic {
                    file,
                    range,
                    message: format!(
                        "`{name}` hands its `{param}` to other fibers, so it must be safe to share, and `{}` is not",
                        self.hir.show_with(&self.tys, t)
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
