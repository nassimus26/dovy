// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conditions inside a type that is not written (chapter 32.2): that of
//! the result of `fun queue() = Channel<Port>(1)`, of a `lazy let` and of a
//! field is the type of its value, what is inside it included.

use super::BodyCk;
use crate::collect::{Cx, Progress, Source};
use crate::within::{Within, bindings, with};
use crate::{AdtId, ExprId, ExprKind, FuncId, LocalId, Ty};

/// The result of `func`, whose type is not written, has the conditions `w`
/// inside it. False where it takes the place of another function, or
/// another may take its place: a call of either does not know them.
pub(super) fn keep_result(cx: &mut Cx, func: FuncId, w: &Within) -> bool {
    let w = w.without_own();
    if w.is_none() {
        return true;
    }
    let stands_for = |(f, of): (FuncId, Vec<FuncId>)| f == func && !of.is_empty() || of.contains(&func);
    if crate::contracts::stated(cx).into_iter().any(stands_for) {
        return false;
    }
    cx.hir.parts = true;
    cx.hir.ret_parts.insert(func, w);
    true
}

/// The getter of a `lazy let` gives what computes its value gives.
pub(super) fn keep_as(cx: &mut Cx, getter: FuncId, init: FuncId) {
    if let Some(w) = cx.hir.ret_parts.get(&init).cloned() {
        cx.hir.ret_parts.insert(getter, w);
    }
}

/// The field `i` of `adt`, whose type is not written, has the conditions
/// `w` inside it, unless a body has read the field without them.
fn keep_field(cx: &mut Cx, adt: AdtId, i: usize, w: &Within) {
    if w.parts.is_empty() || cx.incr.read_early.contains(&(adt, i)) {
        return;
    }
    set_field(cx, adt, i, w.without_own());
}

/// The field `i` of `adt` has the conditions `w` inside its type, and so it
/// has where the fields of a superclass are kept until a subclass is made.
pub(super) fn set_field(cx: &mut Cx, adt: AdtId, i: usize, w: Within) {
    cx.hir.parts |= !w.is_none();
    let f = &mut cx.hir.adts[adt.0 as usize].fields[i];
    f.parts = w;
    let f = f.clone();
    if let Some(&(_, state)) = cx.hir.parent_inits.get(&adt) {
        cx.hir.adts[state.0 as usize].fields[i] = f;
    }
}

/// The field `i` that `adt` has from its superclass `parent`, which infers
/// its type, has the conditions it has there.
pub(super) fn inherit_field(cx: &mut Cx, adt: AdtId, parent: Ty, i: usize) {
    let hir = &cx.hir;
    let Some((padt, _)) = hir.adt_of(parent) else { return };
    let f = &hir.adts[padt.0 as usize].fields[i];
    let w = with(hir, f.ty, &f.parts, &bindings(hir, parent, &Within::default()));
    set_field(cx, adt, i, w.without_own());
}

/// Notes that a body reads the field `i` of `adt` while the constructor
/// that infers its type is still checked.
pub(super) fn note_early(cx: &mut Cx, reader: FuncId, adt: AdtId, i: usize) {
    let ctor = cx.hir.adts[adt.0 as usize].ctor;
    if cx.incr.inferred_fields.contains(&(adt.0 as usize))
        && ctor != reader
        && cx.checked[ctor.0 as usize] == Progress::Running
    {
        cx.incr.read_early.insert((adt, i));
    }
}

impl BodyCk<'_> {
    /// Whether the type of what the body gives is not written, and nothing
    /// says yet what is inside it.
    pub(super) fn gives_unwritten(&self) -> bool {
        self.ret.is_none() && !self.cx.hir.ret_parts.contains_key(&self.func)
    }

    /// The variable `l` of a constructor becomes a field whose type is not
    /// written, with the conditions `w`.
    pub(super) fn keep_unwritten(&mut self, l: LocalId, w: &Within) {
        if let Some(&(_, adt, i)) = self.unwritten.iter().find(|u| u.0 == l) {
            keep_field(self.cx, adt, i, w);
        }
    }

    /// Whether `target` is where the getter of a `lazy` field without a
    /// written type keeps its value.
    pub(super) fn is_unwritten_slot(&self, target: ExprId) -> bool {
        let Source::LazyField { field, .. } = self.cx.sources[self.func.0 as usize] else { return false };
        self.gives_unwritten()
            && matches!(*self.kind(target), ExprKind::Field { base, index } if index == field
                && matches!(*self.kind(base), ExprKind::Local(l) if Some(l) == self.self_local))
    }

    /// That place holds a value with the conditions `w`.
    pub(super) fn keep_slot(&mut self, w: &Within) {
        if let (Source::LazyField { field, .. }, Some(adt)) = (&self.cx.sources[self.func.0 as usize], self.self_adt) {
            let field = *field;
            keep_field(self.cx, adt, field, w);
        }
    }
}
