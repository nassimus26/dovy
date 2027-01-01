// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the proofs of [`crate::effects`] need from lowering (chapters 11.6
//! and 34): the marks a function is held to and the lock it holds, what is
//! let go of where, and, for the calls through function values and method
//! tables, what their types say.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FnMarks, Ty};

use super::closure::Slot;
use super::{FnLower, Lower};
use crate::effects::{Held, Known, ListOp, Lock, Marks, What};
use crate::lockorder::{INSTANCE, LAZY};
use crate::{FuncId, Function, LocalId, MTy, Operand, Place, TypeInfoId};

/// What a reference let go of was to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum LetGo {
    /// The block of a value of this type.
    Value(Ty),
    /// The cell of a captured `var` of this type.
    Cell(Ty),
}

impl Lower<'_> {
    /// The marks of the function `f`.
    pub(super) fn marks_of(&self, f: hir::FuncId) -> Marks {
        let held = |by: Option<&hir::FuncId>| {
            by.map(|by| if *by == f { Held::Own } else { Held::As(self.hir.func(*by).name.clone()) })
        };
        let def = self.hir.func(f);
        let parks = def.span.file == self.hir.prelude_file && hir::effects::PARKS.contains(&def.name.as_str());
        // The classes of the prelude, and the generic ones of the standard
        // library, hold what the program gives them under locks of their
        // own: a channel, a `ConcurrentMap`.
        let own = |a: &hir::AdtId| {
            let file = self.hir.func(self.hir.adt(*a).ctor).span.file;
            let std = self.hir.file_packages.get(file).is_some_and(|p| p.starts_with("std."));
            file != self.hir.prelude_file && !(std && !self.hir.adt(*a).generics.is_empty())
        };
        let lock = hir::effects::lock_of(self.hir, f)
            .filter(own)
            .map(|a| Lock { class: self.hir.adt(a).name.clone(), parks: self.hir.parks_locked.contains(&f) });
        // A `lazy let` is computed by the first fiber that reads it, while the
        // others wait: a lock held while that is done. Those of the prelude
        // are computed from nothing of the program's.
        let lazy = self.hir.lazy_lets.contains_key(&f) && def.span.file != self.hir.prelude_file;
        let lock = if lazy { Some(Lock { class: def.name.clone(), parks: true }) } else { lock };
        Marks {
            no_alloc: held(self.no_alloc.get(&f)),
            no_fail: held(self.no_fail.get(&f)),
            no_suspend: held(self.no_suspend.get(&f)),
            no_count: self.hir.has_builtin(hir::Annotated::Func(f), "NoCount").then_some(Held::Own),
            no_copy: self.hir.no_copy.contains(&f),
            of: Some(f.0),
            parks: parks.then(|| def.name.clone()),
            lock,
            object: if lazy { Some(LAZY + f.0) } else { self.object_of(f) },
            list: self.list_op(f),
            ..Marks::default()
        }
    }

    /// What `f` does with the elements, when it is an operation of `List`.
    fn list_op(&self, f: hir::FuncId) -> Option<ListOp> {
        let def = self.hir.func(f);
        if def.span.file != self.hir.prelude_file {
            return None;
        }
        if matches!(def.name.as_str(), "List<T>.sorted" | "List<T>.sortedDescending") {
            return Some(ListOp::Part);
        }
        let hir::FuncKind::Method { adt, .. } = def.kind else { return None };
        match self.hir.adt(adt).name.as_str() {
            "List" => {}
            "Map" if def.name.ends_with(".values") || def.name.ends_with(".keys") => return Some(ListOp::Part),
            _ => return None,
        }
        Some(match def.name.rsplit('.').next()? {
            "get" | "getUnchecked" | "__getAlone" => ListOp::Get,
            "set" | "__setUnchecked" | "__setAlone" | "__setAloneUnchecked" => ListOp::Set,
            "add" | "__addAlone" | "insert" => ListOp::Adds,
            "addAll" => ListOp::AddsAll,
            "reserve" => ListOp::Moves,
            "removeAt" => ListOp::Takes,
            "take" | "drop" | "filter" | "reversed" | "sortedBy" | "sortedWith" | "copy" => ListOp::Part,
            "swap" | "sort" | "sortBy" | "sortDescending" | "sortWith" => ListOp::Sorts,
            _ => return None,
        })
    }

    /// For a function of the prelude that puts the elements of a list in
    /// another order or another place: what it lets go of for good all the
    /// same, by the numbers of [`crate::Program::let_go`]. `None` when that
    /// is not known here.
    ///
    /// A sort writes each element over another, but the list and its sorted
    /// copy hold all of them. With a `key`, the keys are its own. A `Map`
    /// that closes its gaps has given back the values of the entries it
    /// drops when they were removed, but still holds their keys.
    pub(super) fn moves_of(&mut self, f: hir::FuncId, subst: &[(hir::ParamId, Ty)]) -> Option<Vec<u32>> {
        let def = self.hir.func(f);
        if def.span.file != self.hir.prelude_file {
            return None;
        }
        let owner = match def.kind {
            hir::FuncKind::Method { adt, .. } => Some(self.hir.adt(adt)),
            _ => None,
        };
        let key = match (owner.map(|a| a.name.as_str()), def.name.rsplit('.').next()?) {
            (
                None,
                "__mergeSort" | "__mergeSortOrd" | "__mergeSortCompare" | "__mergePass" | "__mergePassOrd"
                | "__radixBy" | "__radixPacked" | "__radixPlace" | "__radixPlacePacked" | "__gather",
            )
            | (
                Some("List"),
                "insert" | "removeAt" | "__sortedInto" | "__sortNumbers" | "sort" | "sortWith" | "sortDescending"
                | "sortBy",
            ) => {
                return Some(Vec::new());
            }
            (None, "min" | "max") if def.name.starts_with("List<T>.") => return Some(Vec::new()),
            (Some("List"), "sortedBy" | "minBy" | "maxBy") => *def.generics.first()?,
            (Some("Map"), "compact") => *owner?.generics.first()?,
            _ => return None,
        };
        let ty = subst.iter().find(|(p, _)| *p == key).map(|(_, t)| *t)?;
        match ty {
            Ty::Bool | Ty::Char | Ty::Str | Ty::Int(_) | Ty::Float(_) => return Some(Vec::new()),
            Ty::Dyn(_) => {}
            _ => {
                let (adt, _) = self.tys.adt_of(ty)?;
                if self.hir.adt(adt).kind != hir::AdtKind::Class {
                    return None;
                }
            }
        }
        let mut ends = vec![self.let_go_id(LetGo::Value(ty))];
        // The list of the keys.
        if let hir::FuncKind::Method { adt, .. } = def.kind
            && self.hir.adt(adt).name == "List"
        {
            let keys = self.tys.app(adt, vec![ty]);
            ends.push(self.let_go_id(LetGo::Value(keys)));
        }
        Some(ends)
    }

    /// The number of `what` in [`crate::Program::let_go`].
    fn let_go_id(&mut self, what: LetGo) -> u32 {
        let next = self.let_go.len() as u32;
        let id = *self.let_go_ids.entry(what).or_insert(next);
        if id == next {
            self.let_go.push(what);
        }
        id
    }

    /// The classes of the objects whose locks `locked` takes, and what it
    /// calls for that, in the
    /// instance `f` with the types `subst`.
    pub(super) fn both_of(&mut self, f: hir::FuncId, subst: &[(hir::ParamId, Ty)]) -> Vec<Option<u32>> {
        let def = self.hir.func(f);
        if !matches!(def.name.as_str(), "locked" | "lockBoth" | "unlockBoth") || def.span.file != self.hir.prelude_file
        {
            return Vec::new();
        }
        let mut of = |p: &hir::Param| {
            let ty = self.tys.subst(p.ty, subst);
            let (a, args) = self.tys.adt_of(ty)?;
            let args = args.to_vec();
            Some(self.lock_class(a, args))
        };
        def.params.iter().take(2).map(&mut of).collect()
    }

    /// The number of a class with a lock, for the order of the locks: one
    /// for each set of type arguments, as a `Store<Int>` is no
    /// `Store<String>`. One with subclasses or a superclass has one for all.
    fn lock_class(&mut self, adt: hir::AdtId, args: Vec<Ty>) -> u32 {
        if args.is_empty() || self.hir.locks.kin.contains_key(&adt.0) {
            return adt.0;
        }
        let ty = self.tys.app(adt, args);
        let next = INSTANCE + self.lock_classes.len() as u32;
        *self.lock_classes.entry(ty).or_insert(next)
    }

    /// The class whose lock the instance `f` with the types `subst` takes,
    /// as [`Lower::lock_class`] has it.
    pub(super) fn locked_of(&mut self, f: hir::FuncId, subst: &[(hir::ParamId, Ty)]) -> Option<u32> {
        let a = hir::effects::lock_of(self.hir, f)?;
        let given = |p: &hir::ParamId| subst.iter().find(|(q, _)| q == p).map(|(_, t)| *t);
        let args: Option<Vec<Ty>> = self.hir.adt(a).generics.iter().map(given).collect();
        Some(args.map_or(a.0, |args| self.lock_class(a, args)))
    }

    /// The class with a lock whose method `f` is.
    fn object_of(&self, f: hir::FuncId) -> Option<u32> {
        hir::effects::lock_of(self.hir, f).map(|a| a.0)
    }

    /// The marks of a lambda of type `ty`, written in `owner`.
    pub(super) fn lambda_marks(&mut self, owner: hir::FuncId, ty: Ty) -> Marks {
        let marks = self.tys.fn_marks(ty);
        let held = |on: bool| on.then(|| Held::Type(self.show(ty)));
        let (no_alloc, no_fail, no_suspend) = (held(marks.no_alloc), held(marks.no_fail), held(marks.no_suspend));
        let object = self.object_of(owner);
        Marks { no_alloc, no_fail, no_suspend, object, lambda: self.fn_key(ty), ..Marks::default() }
    }

    /// The number of a function type, whatever is written before it.
    pub(super) fn fn_key(&mut self, ty: Ty) -> Option<u32> {
        match self.tys.fn_with_marks(ty, FnMarks::default()) {
            Ty::Fn(id) => Some(id.0),
            _ => None,
        }
    }

    /// In `func`, the reference `o` is let go of.
    pub(super) fn know_release(&mut self, func: &mut Function, o: Operand, what: LetGo) {
        let Operand::Copy(p) = o else { return };
        // What a `with` sets is its caller's still when its frame ends.
        let (LetGo::Value(ty) | LetGo::Cell(ty)) = what;
        let adt = self.tys.adt_of(self.tys.inner(ty).unwrap_or(ty)).map(|(a, _)| self.hir.adt(a).name.as_str());
        if matches!(adt, Some("ContextHeldValue" | "ContextCell")) || func.name.starts_with("ContextCell.") {
            return;
        }
        if matches!(self.tys.inner(ty).unwrap_or(ty), Ty::Fn(_)) && matches!(what, LetGo::Value(_)) {
            func.marks.values.push((p.base, p.offset));
            return;
        }
        let id = self.let_go_id(what);
        let one = (p.base, p.offset, id);
        if !func.marks.releases.contains(&one) {
            func.marks.releases.push(one);
        }
    }

    /// Once every type is known: what letting go of each kind of value may
    /// run. An `any Trait` may be whatever the program puts in one, and an
    /// instance of an `open` class one of a subclass. What a lambda holds is
    /// not known from its type.
    pub(super) fn find_let_go(&mut self) {
        let infos: Vec<(Ty, TypeInfoId)> = self.infos.iter().filter_map(|(t, i)| Some((*t, (*i)?))).collect();
        for what in self.let_go.clone() {
            let blocks: Vec<TypeInfoId> = match what {
                LetGo::Cell(ty) => self.envs.get(&vec![Slot::Val(ty)]).copied().flatten().into_iter().collect(),
                LetGo::Value(ty) => {
                    let ty = self.tys.inner(ty).unwrap_or(ty);
                    match ty {
                        Ty::Fn(_) => Vec::new(),
                        Ty::Dyn(_) => {
                            let held = self.vtables.keys().filter(|(_, t)| *t == ty).map(|(c, _)| *c);
                            held.filter_map(|c| self.infos.get(&c).copied().flatten()).collect()
                        }
                        _ => {
                            let own = self.infos.get(&ty).copied().flatten();
                            let below = |i: TypeInfoId| {
                                let mut at = Some(i);
                                while let Some(k) = at {
                                    if Some(k) == own {
                                        return true;
                                    }
                                    at = self.program.type_infos[k.0 as usize].parent;
                                }
                                false
                            };
                            infos.iter().map(|(_, i)| *i).filter(|i| own.is_some() && below(*i)).collect()
                        }
                    }
                }
            };
            let several = blocks.len() > 1;
            let mut runs: Vec<FuncId> = Vec::new();
            for i in blocks {
                let info = &self.program.type_infos[i.0 as usize];
                runs.extend(info.close.into_iter().chain(info.drop));
            }
            runs.sort_by_key(|f| f.0);
            runs.dedup();
            if several {
                self.program.let_go_several.extend(&runs);
            }
            self.program.let_go.push(runs);
        }
    }

    /// `f` and the methods that replace it.
    pub(super) fn replaced_by(&self, f: hir::FuncId) -> Vec<u32> {
        let mut out = vec![f.0];
        for g in self.hir.overrides.keys() {
            let mut at = *g;
            while let Some(up) = self.hir.overrides.get(&at) {
                at = *up;
                if at == f {
                    out.push(g.0);
                    break;
                }
            }
        }
        out
    }
}

impl Lower<'_> {
    /// In `func`, `l` points to an object of the class `ty`, whose field
    /// `index` is read or written at `offset`.
    pub(super) fn know_field(&mut self, func: &mut Function, l: LocalId, offset: u32, ty: Ty, index: usize) {
        let fty = self.field_ty(ty, index);
        let Some((adt, _)) = self.tys.adt_of(ty) else { return };
        if self.keeps_fn(fty) {
            func.marks.objects.push((l, offset, self.hir.declaring(adt, index).0));
        }
    }

    /// Whether a value of `ty` is a function, or has one in it that is not
    /// in an object: in a collection, an optional or a value.
    fn keeps_fn(&mut self, ty: Ty) -> bool {
        if let Some(known) = self.fns_kept.get(&ty) {
            return *known;
        }
        // For a type that holds itself.
        self.fns_kept.insert(ty, false);
        let parts: Vec<Ty> = match ty {
            Ty::Fn(_) => {
                self.fns_kept.insert(ty, true);
                return true;
            }
            Ty::Nullable(_) => self.tys.inner(ty).into_iter().collect(),
            _ if self.is_class(ty) => return false,
            _ if self.list_elem(ty).is_some() => self.list_elem(ty).into_iter().collect(),
            Ty::Adt(_) | Ty::App(_) => {
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                let own = def.fields.len();
                let variants: Vec<usize> = def.variants.iter().map(|v| v.fields.len()).collect();
                let mut parts: Vec<Ty> = (0..own).map(|i| self.field_ty(ty, i)).collect();
                for (v, n) in variants.into_iter().enumerate() {
                    parts.extend((0..n).map(|i| self.variant_value_ty(ty, v, i)));
                }
                parts
            }
            _ => return false,
        };
        let keeps = parts.into_iter().any(|p| self.keeps_fn(p));
        self.fns_kept.insert(ty, keeps);
        keeps
    }
}

impl FnLower<'_, '_> {
    pub(super) fn know(&mut self, at: Place, marks: FnMarks, what: What) {
        self.func.marks.known.push(Known { base: at.base, offset: at.offset, marks, what });
    }

    /// The method `f` is called through `at`.
    pub(super) fn know_method(&mut self, at: Place, f: hir::FuncId, what: What) {
        let marks = FnMarks {
            no_alloc: self.l.no_alloc.contains_key(&f),
            no_fail: self.l.no_fail.contains_key(&f),
            no_suspend: self.l.no_suspend.contains_key(&f),
            ..FnMarks::default()
        };
        self.know(at, marks, what);
    }

    /// The value at `at` has this type: worth knowing for a function type
    /// with a mark.
    pub(super) fn know_value(&mut self, at: Place, ty: Ty) {
        let marks = self.l.tys.fn_marks(self.l.tys.inner(ty).unwrap_or(ty));
        if (marks.no_alloc || marks.no_fail || marks.no_suspend)
            && !self.func.marks.known.iter().any(|k| k.base == at.base && k.offset == at.offset)
        {
            let key = self.l.fn_key(self.l.tys.inner(ty).unwrap_or(ty));
            self.know(at, marks, What::Value(None, key));
        }
    }

    /// The function value `callee`, held at `at`, is called.
    pub(super) fn know_callee(&mut self, at: Place, callee: ExprId) {
        let name = match &self.body.expr(callee).kind {
            ExprKind::Local(l) => Some(self.body.local(*l).name.clone()).filter(|n| !n.starts_with(['<', '_'])),
            ExprKind::Field { base, index } => {
                let adt = self.l.tys.adt_of(self.ty(*base)).map(|(a, _)| a);
                adt.and_then(|a| Some(self.l.hir.adts[a.0 as usize].fields.get(*index)?.name.clone()))
            }
            _ => None,
        };
        let ty = self.ty(callee);
        let marks = self.l.tys.fn_marks(ty);
        let known = &mut self.func.marks.known;
        known.retain(|k| k.base != at.base || k.offset != at.offset);
        let key = self.l.fn_key(ty);
        self.know(at, marks, What::Value(name, key));
    }

    /// The variables of a function type: those with a mark, and those that
    /// may be assigned again.
    pub(super) fn know_locals(&mut self) {
        for i in 0..self.locals.len() {
            let ty = self.local_tys[i];
            let Some(l) = self.locals[i] else { continue };
            if self.cells[i] || !matches!(self.l.tys.inner(ty).unwrap_or(ty), Ty::Fn(_)) {
                continue;
            }
            self.know_value(Place::local(l, MTy::Ptr), ty);
            if self.body.locals[i].mutable {
                self.func.marks.vars.push(l);
            }
        }
    }
}
