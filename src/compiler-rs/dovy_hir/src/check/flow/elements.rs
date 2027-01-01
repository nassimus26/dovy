// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The elements of a list whose type has a condition (chapter 32.2): after
//! `if rows[0].count < 3`, `rows[0].add(2)` leaves in the `List<Few>` rows
//! a row of at most three. The count of `rows[0]` or of `rows[i]` is a
//! place, until something may change that element or put another there.

use super::*;

/// Which element: the one at a number, or at what a local that never
/// changes holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Index {
    At(u64),
    Of(LocalId),
}

impl Index {
    fn may_be(self, other: Index) -> bool {
        !matches!((self, other), (Index::At(a), Index::At(b)) if a != b)
    }
}

/// The list and the index of `xs[i]`.
fn read_at(ck: &BodyCk, e: ExprId) -> Option<(ExprId, ExprId)> {
    let ExprKind::Call { func, receiver: Some(list), args, .. } = ck.kind(e) else { return None };
    let [(_, at)] = args.as_slice() else { return None };
    (ck.cx.hir.funcs[func.0 as usize].name == "List.get" && is_list(ck, ck.ty(*list))).then_some((*list, *at))
}

/// The list that `e` is an element of, or a part of one.
pub(super) fn list_around(ck: &BodyCk, e: ExprId) -> Option<ExprId> {
    let mut at = e;
    let mut found = None;
    loop {
        at = match *ck.kind(at) {
            ExprKind::Field { base: x, .. } | ExprKind::NonNull(x) | ExprKind::Downcast(x) | ExprKind::Upcast(x) => x,
            _ => match read_at(ck, at) {
                Some((list, _)) => *found.insert(list),
                None => return found,
            },
        }
    }
}

impl Flow<'_, '_> {
    /// The place that is the count of `e`, an element whose type has a
    /// condition.
    pub(super) fn read_element(&mut self, e: ExprId, ty: Ty) -> Option<Linear> {
        let cond = *self.ck.known_of.get(&e)?;
        let (list, at) = read_at(self.ck, e)?;
        if !self.has_count(ty) {
            return None;
        }
        let (l, path) = match *self.ck.kind(list) {
            ExprKind::Local(l) => (l, Vec::new()),
            _ => field_of(self.ck, list)?,
        };
        let index = match *self.ck.kind(at) {
            ExprKind::Lit(Lit::Int(n)) => Index::At(u64::try_from(n).ok()?),
            ExprKind::Local(i) if !self.ck.body.locals[i.0 as usize].mutable && self.is_place(i) => Index::Of(i),
            _ => return None,
        };
        if !self.is_followed(l) || !self.is_place(l) {
            return None;
        }
        let p = self.place_held(Key::Element(l, path, index), ty, Some(cond));
        self.places[p].seen.get_or_insert(e);
        self.elements = true;
        Some(Linear::place(p))
    }

    /// An element of the list `path` of `l`, or a part of one, was changed:
    /// the list has as many. The place `of` is the one it was, whose count
    /// moved by `by`.
    pub(super) fn changed_inside(&mut self, (l, path): (LocalId, &[usize]), of: Option<usize>, by: Option<i128>) {
        let index = of.and_then(|p| match self.places[p].key {
            Key::Element(_, _, i) => Some(i),
            _ => None,
        });
        self.forget_said(l, path);
        self.forget_elements(
            |m, own, i| m == l && (own.starts_with(path) || path.starts_with(own)) && index.is_none_or(|k| k.may_be(i)),
            of,
        );
        if let Some(p) = of {
            self.change(p, by);
        }
    }

    /// Forgets the counts of the elements that `which` names, but for that
    /// of the place `but`.
    pub(super) fn forget_elements(&mut self, which: impl Fn(LocalId, &[usize], Index) -> bool, but: Option<usize>) {
        if !self.elements {
            return;
        }
        for p in 0..self.places.len() {
            if let Key::Element(l, path, i) = &self.places[p].key
                && Some(p) != but
                && which(*l, path, *i)
            {
                self.change(p, None);
            }
        }
    }

    /// What is known of the elements of the list `path` of `l`, and of the
    /// one a new `l` is the index of, is forgotten.
    pub(super) fn forget_values(&mut self, l: LocalId, path: &[usize]) {
        self.forget_said(l, path);
        self.forget_elements(
            |m, own, i| i == Index::Of(l) || m == l && (own.starts_with(path) || path.starts_with(own)),
            None,
        );
    }
}
