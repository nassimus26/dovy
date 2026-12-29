// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The check of a script (chapter 31.10) looks only into the functions of
//! the standard library that the script may run: its own functions are all
//! checked, then what they call, and so on. A library function that nothing
//! reaches has no error to tell, since the library is checked whole when
//! `dovy` is built.
//!
//! What a body may run is taken widely: every implementation of a trait's
//! member it calls, every replacement of a method, and for each type it
//! names, what runs on its values without a call (`show`, `==`, `close`).
//! Should something still ask for a function left out, `left_out_asked`
//! says so, and the script is checked again whole.

use std::collections::{HashMap, HashSet};

use super::ensure_body;
use crate::collect::{Cx, Progress};
use crate::{AdtId, Annotated, ExprKind, FuncId, FuncKind, TableEntry, TraitId, TraitRef, Ty};

/// The functions of the prelude that lowering puts in a program by itself.
const BY_LOWERING: [&str; 4] = ["List.getUnchecked", "List.__setUnchecked", "Map.find", "__byteEditDistance"];

/// What `comptime.rs` runs on a pattern or a time zone written out in the
/// program, given to a function with a parameter of these names.
const OF_LITERALS: [&str; 3] = ["Regex.problem", "TimeZone.problem", "patternProblem"];
const GIVEN: [&str; 2] = ["pattern", "zoneId"];

/// What `constraints.rs` reads to try a rule on a constant, where one of
/// the functions with these names, made for a constraint, is called.
const OF_RULES: &str = "__ruleBroken";
const RULED: [&str; 2] = ["__ruled<", "__kept<"];

#[derive(Default)]
pub(super) struct Reach {
    /// Functions to look into, and all that ever were.
    queue: Vec<FuncId>,
    seen: HashSet<FuncId>,
    types: HashSet<Ty>,
    adts: HashSet<AdtId>,
    /// The traits of the `any Trait` types met: the table of such a value
    /// has all their members.
    boxed: Vec<TraitRef>,
    traits: HashSet<TraitId>,
    /// By trait and member, the functions that implement it.
    impls: HashMap<(TraitId, usize), Vec<FuncId>>,
    /// Those of `OF_LITERALS`, and `OF_RULES`.
    of_literals: Vec<FuncId>,
    of_rules: Option<FuncId>,
    /// The functions of the annotations on a function and on a type, which
    /// their checks and codecs call.
    on_funcs: HashMap<FuncId, Vec<FuncId>>,
    on_adts: HashMap<AdtId, Vec<FuncId>>,
    /// By method, what replaces it in the classes right below.
    replaced: HashMap<FuncId, Vec<FuncId>>,
}

/// Checks the bodies the program may run.
pub(super) fn check(cx: &mut Cx) -> Reach {
    let mut r = Reach::default();
    let of_types = cx.hir.adts.iter().flat_map(|a| &a.impls).chain(cx.hir.builtin_impls.iter().map(|b| &b.1));
    for i in of_types {
        for (at, f) in i.funcs.iter().enumerate() {
            r.impls.entry((i.trait_ref.trait_, at)).or_default().push(*f);
        }
    }
    for (by, of) in &cx.hir.overrides {
        r.replaced.entry(*of).or_default().push(*by);
    }
    // The order of the check numbers what it makes: the same each time.
    for by in r.replaced.values_mut() {
        by.sort();
    }
    for u in &cx.hir.annotations {
        // The compiler reads the arguments wherever they are written.
        for f in &u.args {
            r.add(*f);
        }
        let def = &cx.hir.annotation_defs[u.ann.0 as usize];
        let codec = def.codec.iter().flat_map(|c| [Some(c.encode), Some(c.decode), c.shape]);
        let funcs = [def.include, def.message, def.field, def.apply].into_iter().chain(codec).flatten();
        let funcs: Vec<FuncId> = funcs.chain(def.rules.iter().map(|rule| rule.is_valid)).collect();
        if funcs.is_empty() {
            continue;
        }
        match u.owner {
            Annotated::Func(f) | Annotated::Param(f, _) => r.on_funcs.entry(f).or_default().extend(funcs),
            Annotated::Adt(a) | Annotated::Field(a, _) | Annotated::Place(a, ..) | Annotated::Variant(a, _) => {
                r.on_adts.entry(a).or_default().extend(funcs)
            }
            Annotated::Trait(_) | Annotated::Extend(..) => funcs.into_iter().for_each(|f| r.add(f)),
        }
    }
    let library: HashSet<usize> = cx.hir.std_files.iter().copied().chain([cx.hir.prelude_file]).collect();
    for i in 0..cx.hir.funcs.len() {
        let def = &cx.hir.funcs[i];
        if OF_LITERALS.contains(&def.name.as_str()) && library.contains(&def.span.file) {
            r.of_literals.push(FuncId(i as u32));
        }
        if def.name == OF_RULES && def.span.file == cx.hir.prelude_file {
            r.of_rules = Some(FuncId(i as u32));
        }
        if !library.contains(&def.span.file)
            || def.span.file == cx.hir.prelude_file && BY_LOWERING.contains(&def.name.as_str())
        {
            r.add(FuncId(i as u32));
        }
    }
    for a in 0..cx.hir.adts.len() {
        let ctor = cx.hir.adts[a].ctor;
        if cx.hir.funcs.get(ctor.0 as usize).is_some_and(|c| !library.contains(&c.span.file)) {
            r.adt(cx, AdtId(a as u32));
        }
    }
    // Every type is laid out, so its fields' types are known: one with a
    // field whose type is not written learns it from its constructor.
    for a in cx.incr.inferred_fields.clone() {
        let ctor = cx.hir.adts[a].ctor;
        r.add(ctor);
    }
    // What the compiler itself puts in a program.
    r.queue.extend([cx.hir.concat_lists, cx.hir.sublist].into_iter().flatten());
    r.follow(cx);
    r
}

impl Reach {
    /// Checks what the bodies checked so far call, and what that calls.
    pub(super) fn follow(&mut self, cx: &mut Cx) {
        loop {
            // A body checked for the result type it infers is read as well.
            for (i, _) in cx.checked.iter().enumerate().filter(|(_, c)| **c != Progress::NotStarted) {
                self.add(FuncId(i as u32));
            }
            if self.queue.is_empty() {
                break;
            }
            while let Some(f) = self.queue.pop() {
                ensure_body(cx, f);
                self.body(cx, f);
            }
        }
    }

    fn add(&mut self, f: FuncId) {
        if self.seen.insert(f) {
            self.queue.push(f);
        }
    }

    /// A call of `f`, or a use of it as a value.
    fn called(&mut self, cx: &Cx, f: FuncId) {
        if self.seen.contains(&f) {
            return;
        }
        self.add(f);
        let def = &cx.hir.funcs[f.0 as usize];
        if def.params.iter().any(|p| GIVEN.contains(&p.name.as_str())) || def.name == "TimeZone" {
            for g in self.of_literals.clone() {
                self.add(g);
            }
        }
        if RULED.iter().any(|r| def.name.starts_with(r)) {
            self.of_rules.into_iter().for_each(|g| self.add(g));
        }
        if let FuncKind::Trait { trait_, index } = cx.hir.funcs[f.0 as usize].kind {
            for g in self.impls.get(&(trait_, index)).cloned().unwrap_or_default() {
                self.called(cx, g);
            }
        }
        for g in self.on_funcs.remove(&f).unwrap_or_default() {
            self.called(cx, g);
        }
        // The value of a `lazy let`, and a `@Kernel` function's kernel.
        for g in [cx.hir.lazy_lets.get(&f), cx.hir.kernels.get(&f)].into_iter().flatten() {
            self.called(cx, *g);
        }
        for g in self.replaced.get(&f).cloned().unwrap_or_default() {
            self.called(cx, g);
        }
    }

    fn member(&mut self, cx: &Cx, t: TraitId) {
        if self.traits.insert(t) {
            for m in &cx.hir.traits[t.0 as usize].members {
                self.called(cx, m.func);
            }
        }
    }

    fn body(&mut self, cx: &mut Cx, f: FuncId) {
        for p in &cx.hir.funcs[f.0 as usize].params {
            self.ty(cx, p.ty);
        }
        self.ty(cx, cx.hir.funcs[f.0 as usize].ret);
        let Some(body) = &cx.hir.funcs[f.0 as usize].body else { return };
        for e in &body.exprs {
            self.ty(cx, e.ty);
            match &e.kind {
                ExprKind::Call { func, defaults, targs, .. } => {
                    self.called(cx, *func);
                    for d in defaults {
                        if let Some(d) = cx.hir.funcs[func.0 as usize].params.get(*d).and_then(|p| p.default) {
                            self.called(cx, d);
                        }
                    }
                    for t in targs {
                        self.ty(cx, *t);
                    }
                }
                ExprKind::CCallback(g) => self.called(cx, *g),
                _ => {}
            }
        }
        for l in &body.locals {
            self.ty(cx, l.ty);
        }
        for tr in std::mem::take(&mut self.boxed) {
            for t in cx.hir.with_supers(&tr, None) {
                self.member(cx, t.trait_);
            }
        }
    }

    fn ty(&mut self, cx: &Cx, ty: Ty) {
        if !self.types.insert(ty) {
            return;
        }
        if let Some(inner) = cx.hir.inner(ty) {
            return self.ty(cx, inner);
        }
        self.boxed.extend(cx.hir.dyn_of(ty).cloned());
        if let Some((params, ret)) = cx.hir.fn_of(ty).map(|(p, r)| (p.to_vec(), r)) {
            for p in params {
                self.ty(cx, p);
            }
            return self.ty(cx, ret);
        }
        if let Some((adt, args)) = cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec())) {
            for a in args {
                self.ty(cx, a);
            }
            self.adt(cx, adt);
        }
    }

    /// A type the program may have values of: what runs on them without
    /// being called by name.
    fn adt(&mut self, cx: &Cx, adt: AdtId) {
        if !self.adts.insert(adt) {
            return;
        }
        for g in self.on_adts.remove(&adt).unwrap_or_default() {
            self.called(cx, g);
        }
        let hir = &cx.hir;
        let def = &hir.adts[adt.0 as usize];
        for f in &def.fields {
            self.ty(cx, f.ty);
        }
        for v in &def.variants {
            for f in &v.fields {
                self.ty(cx, f.ty);
            }
        }
        if let Some(p) = def.parent {
            self.ty(cx, p);
        }
        for i in &def.impls {
            let t = i.trait_ref.trait_;
            if [hir.closeable, hir.eq_trait, hir.hash_trait, hir.ord_trait].contains(&Some(t)) {
                for f in &i.funcs {
                    self.called(cx, *f);
                }
            }
        }
        let eq = hir.eq_methods.get(&adt).map(|e| [e.0, e.1]);
        for f in
            [hir.show_methods.get(&adt), hir.ord_methods.get(&adt)].into_iter().flatten().chain(eq.iter().flatten())
        {
            self.called(cx, *f);
        }
        for entry in hir.method_tables.get(&adt).into_iter().flatten() {
            match entry {
                TableEntry::Func(g) => self.called(cx, *g),
                TableEntry::Trait(t) => self.member(cx, *t),
            }
        }
    }
}
