// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conditions inside a type (chapter 32.2): that of `List<Port>` is on
//! its element, that of `Port?` on what it holds, and those of
//! `(Port) -> Low` on what a function takes and gives. A type is the same
//! type with and without them, so they are kept beside it, in the order of
//! its parts.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, is_type_node, type_args};
use crate::{AdtKind, Hir, ParamId, Ty};

/// The condition of a type, among [`Hir::conds`], and those of its parts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Within {
    pub own: Option<u32>,
    /// One for each part of the type, or none where no part has one.
    pub parts: Vec<Within>,
    /// Nothing is asked or known here yet: a type parameter that the
    /// arguments of a call decide.
    pub open: bool,
}

/// What each type parameter stands for.
pub type Bindings = Vec<(ParamId, Within)>;

impl Within {
    pub fn is_none(&self) -> bool {
        self.own.is_none() && self.parts.is_empty() && !self.open
    }

    pub fn open() -> Within {
        Within { open: true, ..Within::default() }
    }

    pub fn of(own: Option<u32>, parts: Vec<Within>) -> Within {
        let parts = if parts.iter().all(Within::is_none) { Vec::new() } else { parts };
        Within { own, parts, open: false }
    }

    pub fn without_own(&self) -> Within {
        Within { own: None, ..self.clone() }
    }

    /// The part `i`.
    pub fn part(&self, i: usize) -> Within {
        if self.open { self.clone() } else { self.parts.get(i).cloned().unwrap_or_default() }
    }

    /// One of its conditions, the first written.
    pub fn any_cond(&self) -> Option<u32> {
        self.own.or_else(|| self.parts.iter().find_map(Within::any_cond))
    }

    pub fn has_open(&self) -> bool {
        self.open || self.parts.iter().any(Within::has_open)
    }

    /// The same, where nothing is known of what is open.
    pub fn closed(&self) -> Within {
        if self.open {
            return Within::default();
        }
        Within::of(self.own, self.parts.iter().map(Within::closed).collect())
    }

    /// What both say.
    pub fn common(&self, o: &Within) -> Within {
        match () {
            _ if self.open => o.clone(),
            _ if o.open => self.clone(),
            _ => Within::of(
                self.own.filter(|_| self.own == o.own),
                self.parts.iter().zip(&o.parts).map(|(a, b)| a.common(b)).collect(),
            ),
        }
    }
}

/// The parts of a type, in the order [`Within::parts`] has them.
pub fn parts_of(hir: &Hir, ty: Ty) -> Vec<Ty> {
    match ty {
        Ty::Nullable(_) => hir.inner(ty).into_iter().collect(),
        Ty::Fn(_) => hir.fn_of(ty).map(|(p, r)| p.iter().copied().chain([r]).collect()).unwrap_or_default(),
        Ty::Dyn(_) => hir.dyn_of(ty).map(|t| t.args.clone()).unwrap_or_default(),
        _ => hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default(),
    }
}

/// How a part of a type is used through a value of it.
#[derive(Clone, Copy, PartialEq)]
pub enum Use {
    /// It is only read: a `List<Port>` is read as a `List<Int>`.
    Read,
    /// It is only given: an `(Int) -> Int` is a `(Port) -> Int`.
    Given,
    /// Both, through an object that others hold too: a `Box<Port>` is not
    /// a `Box<Int>`.
    Both,
}

pub fn use_of(hir: &Hir, ty: Ty, i: usize) -> Use {
    match ty {
        Ty::Fn(_) if hir.fn_of(ty).is_some_and(|(p, _)| i < p.len()) => Use::Given,
        Ty::Dyn(_) => Use::Both,
        _ => match hir.adt_of(ty) {
            // The result of a task is written once, by its own fiber.
            Some((a, _)) if hir.adts[a.0 as usize].kind == AdtKind::Class => {
                if hir.task == Some(a) {
                    Use::Read
                } else {
                    Use::Both
                }
            }
            _ => Use::Read,
        },
    }
}

/// `w`, the conditions of `ty` as it is declared, with those of what each
/// type parameter stands for.
pub fn with(hir: &Hir, ty: Ty, w: &Within, bound: &Bindings) -> Within {
    if w.open {
        return w.clone();
    }
    if let Ty::Param(p) = ty {
        let b = bound.iter().find(|b| b.0 == p).map(|b| b.1.clone()).unwrap_or_default();
        return if w.own.is_some() { Within { own: w.own, ..b } } else { b };
    }
    let parts = parts_of(hir, ty).into_iter().enumerate().map(|(i, t)| with(hir, t, &w.part(i), bound)).collect();
    Within::of(w.own, parts)
}

/// Each type parameter of `ty`, with the conditions `got` has where it is.
pub fn bind(hir: &Hir, ty: Ty, got: &Within, to: &mut Vec<(ParamId, Within, bool)>, whole: bool) {
    if let Ty::Param(p) = ty {
        to.push((p, got.clone(), whole));
        return;
    }
    for (i, t) in parts_of(hir, ty).into_iter().enumerate() {
        bind(hir, t, &got.part(i), to, false);
    }
}

/// Whether what has the conditions `got` can be used where those of `want`
/// are asked, both on the type `ty`. The condition of the type itself is
/// left out: it can be checked.
pub fn fits(hir: &Hir, ty: Ty, got: &Within, want: &Within) -> bool {
    if got.open || want.open || (got.parts.is_empty() && want.parts.is_empty()) {
        return true;
    }
    parts_of(hir, ty).into_iter().enumerate().all(|(i, t)| {
        let (g, w) = (got.part(i), want.part(i));
        match use_of(hir, ty, i) {
            Use::Read => fits_whole(hir, t, &g, &w),
            Use::Given => fits_whole(hir, t, &w, &g),
            Use::Both => fits_whole(hir, t, &g, &w) && fits_whole(hir, t, &w, &g),
        }
    })
}

/// The same, with the condition of the type itself.
pub fn fits_whole(hir: &Hir, ty: Ty, got: &Within, want: &Within) -> bool {
    let own = got.open
        || want.open
        || match (got.own, want.own) {
            (_, None) => true,
            (Some(a), Some(b)) => crate::conds::implied(hir, a, b),
            (None, Some(_)) => false,
        };
    own && fits(hir, ty, got, want)
}

/// The conditions of the type written at `node`, whose aliases are `noted`.
pub(crate) fn written(cx: &mut Cx, file: usize, node: &SyntaxNode, noted: &[(TextRange, usize)]) -> Within {
    let inner = |cx: &mut Cx, nodes: Vec<SyntaxNode>| {
        let parts = nodes.iter().map(|n| written(cx, file, n, noted)).collect();
        Within::of(None, parts)
    };
    let types = |n: &SyntaxNode| n.children().filter(|c| is_type_node(c.kind())).collect::<Vec<_>>();
    match node.kind() {
        PATH_TYPE => {
            let args = inner(cx, type_args(node).unwrap_or_default());
            let Some(&(_, id)) = noted.iter().find(|(r, _)| *r == node.text_range()) else {
                return args;
            };
            let alias = &cx.aliases[id];
            let bound: Bindings = alias.generics.iter().enumerate().map(|(i, p)| (*p, args.part(i))).collect();
            let whole = Within { own: alias.cond, ..alias.parts.clone() };
            with(&cx.hir, alias.ty.unwrap_or(Ty::Error), &whole, &bound)
        }
        // `((Int) -> Int)?`: parentheses around one type group it.
        TUPLE_TYPE if types(node).len() == 1 && !node.children_with_tokens().any(|t| t.kind() == COMMA) => {
            written(cx, file, &types(node)[0], noted)
        }
        NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE => inner(cx, types(node)),
        // `any Source<Port>` gives ports, as what implements it does.
        ANY_TYPE if types(node).len() == 1 => written(cx, file, &types(node)[0], noted),
        _ => {
            let inside = |r: &TextRange| node.text_range().contains_range(*r);
            let stray = noted
                .iter()
                .find(|(r, id)| inside(r) && (cx.aliases[*id].cond.is_some() || !cx.aliases[*id].parts.is_none()));
            if let Some(&(range, id)) = stray {
                unchecked(cx, file, range, id);
            }
            Within::default()
        }
    }
}

pub(crate) fn unchecked(cx: &mut Cx, file: usize, range: TextRange, id: usize) {
    let name = cx.aliases[id].name.clone();
    let what = format!("`{name}` has a condition, which is not checked here yet");
    cx.error(file, range, what, Some(crate::conds::UNCHECKED.into()));
}

/// Whether a type parameter has only bounds that read a value: another
/// one could make a value through it, which nothing would check, so
/// nothing is known of what it gives.
pub fn only_read(hir: &Hir, p: ParamId) -> bool {
    let reads = |t: &crate::TraitRef| {
        matches!(hir.traits[t.trait_.0 as usize].name.as_str(), "Eq" | "Hash" | "Show" | "Ord" | "Compare")
    };
    hir.params[p.0 as usize].bounds.iter().all(reads)
}

/// Whether `func` only takes what is of the type `p`, `encode<Port>(x)`:
/// what its body makes of it reaches nobody.
pub fn only_taken(hir: &Hir, func: &crate::FuncDef, p: ParamId) -> bool {
    fn read(hir: &Hir, ty: Ty, p: ParamId) -> bool {
        let of = parts_of(hir, ty);
        of.into_iter()
            .enumerate()
            .all(|(i, t)| if use_of(hir, ty, i) == Use::Read { read(hir, t, p) } else { !names(hir, t, p) })
    }
    let taken = func.params.iter().any(|q| names(hir, q.ty, p));
    taken
        && !names(hir, func.ret, p)
        && func.params.iter().all(|q| if q.inout { !names(hir, q.ty, p) } else { read(hir, q.ty, p) })
}

/// Whether `p` is in the type `ty`.
fn names(hir: &Hir, ty: Ty, p: ParamId) -> bool {
    ty == Ty::Param(p) || parts_of(hir, ty).into_iter().any(|t| names(hir, t, p))
}

/// What the type parameters of the type `ty` stand for, by its conditions.
pub fn bindings(hir: &Hir, ty: Ty, got: &Within) -> Bindings {
    let Some((adt, _)) = hir.adt_of(ty) else {
        let Some(t) = hir.dyn_of(ty) else { return Vec::new() };
        let generics = &hir.traits[t.trait_.0 as usize].generics;
        return generics.iter().enumerate().map(|(i, p)| (*p, got.part(i))).collect();
    };
    let generics = &hir.adts[adt.0 as usize].generics;
    let part = |(i, p): (usize, &ParamId)| (*p, if only_read(hir, *p) { got.part(i) } else { Within::default() });
    generics.iter().enumerate().map(part).collect()
}

/// What the type arguments of the trait `trait_` meet where the type `ty`
/// implements it: `Port` in `class Ports : Source<Port>`. Nothing where it
/// has none, or implements the trait more than once.
pub fn implemented(hir: &Hir, ty: Ty, trait_: crate::TraitId) -> Vec<Within> {
    let Some((adt, _)) = hir.adt_of(ty) else {
        return hir.builtin_impl(ty, trait_).map(|i| i.conds.clone()).unwrap_or_default();
    };
    let mut of = hir.adts[adt.0 as usize].impls.iter().filter(|i| i.trait_ref.trait_ == trait_);
    match (of.next(), of.next()) {
        (Some(i), None) => i.conds.clone(),
        _ => Vec::new(),
    }
}

/// The conditions of the type arguments of `above`, a trait that `trait_`
/// extends, where those of `trait_` are `conds`: `Port` for `Source` in
/// `trait Ports : Source<Port>`, whatever `conds` are.
pub(crate) fn above(hir: &Hir, trait_: crate::TraitId, conds: &[Within], above: crate::TraitId) -> Vec<Within> {
    if trait_ == above {
        return conds.to_vec();
    }
    let def = &hir.traits[trait_.0 as usize];
    let bound: Bindings = def.generics.iter().copied().zip(conds.iter().cloned()).collect();
    def.supers
        .iter()
        .zip(&def.super_conds)
        .map(|(s, written)| {
            let own = |i: usize| written.get(i).cloned().unwrap_or_default();
            let of: Vec<Within> = s.args.iter().enumerate().map(|(i, a)| with(hir, *a, &own(i), &bound)).collect();
            self::above(hir, s.trait_, if of.iter().all(Within::is_none) { &[] } else { &of }, above)
        })
        .find(|of| !of.is_empty())
        .unwrap_or_default()
}

/// `ty` as it is shown, with the names of its conditions.
pub(crate) fn show(cx: &Cx, ty: Ty, w: &Within) -> String {
    if let Some(c) = w.own {
        return cx.hir.conds[c as usize].name.clone();
    }
    if w.parts.is_empty() {
        return cx.show(ty);
    }
    let parts: Vec<String> =
        parts_of(&cx.hir, ty).into_iter().enumerate().map(|(i, t)| show(cx, t, &w.part(i))).collect();
    match ty {
        Ty::Nullable(_) if matches!(cx.hir.inner(ty), Some(Ty::Fn(_))) => format!("({})?", parts[0]),
        Ty::Nullable(_) => format!("{}?", parts[0]),
        Ty::Fn(_) => {
            let marks = cx.hir.fn_marks(ty).text();
            let (ret, params) = parts.split_last().expect("a function type has a result");
            format!("{marks}({}) -> {ret}", params.join(", "))
        }
        _ => {
            let whole = cx.show(ty);
            match whole.split_once('<').filter(|_| !whole.starts_with('(')) {
                Some((name, _)) => format!("{name}<{}>", parts.join(", ")),
                None => format!("({})", parts.join(", ")),
            }
        }
    }
}
