// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a clause asks of the kind of a value (chapter 32.1): the variant of
//! an enum, `c == Color.Red` or `result is Ok`, and the type of an object,
//! `s is Circle`.

use std::collections::HashMap;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use super::Reader;
use super::fields::Unread;
use crate::check::typetest::a;
use crate::collect::{Cx, Item, Member, is_type_node};
use crate::{AdtId, AdtKind, Hir, Param, Ty};

/// What stands after `is`, or on the other side of `==`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A variant of an enum, by its number.
    Variant(AdtId, usize),
    Type(Ty),
}

/// Why a clause cannot ask it, and a help.
type Why = (String, String);

/// What `node` stands for, asked of a value of this type.
pub(crate) type KindOf<'a> = &'a dyn Fn(Ty, &SyntaxNode) -> Result<Kind, Why>;

/// The numbers a type's condition is over have no kind to ask for.
pub(crate) fn no_kind(_: Ty, _: &SyntaxNode) -> Result<Kind, Why> {
    Err(("a clause cannot ask this here".into(), String::new()))
}

/// The enum `ty` is.
pub(crate) fn enum_of(hir: &Hir, ty: Ty) -> Option<AdtId> {
    hir.adt_of(ty).map(|(a, _)| a).filter(|a| hir.adt(*a).kind == AdtKind::Enum)
}

/// Whether the enum says itself when two of its values are equal.
pub(crate) fn own_eq(hir: &Hir, adt: AdtId) -> bool {
    hir.adt(adt).impls.iter().any(|i| Some(i.trait_ref.trait_) == hir.eq_trait)
}

/// The names of `node`, `Color.Red`, when it is only names.
fn names(node: &SyntaxNode) -> Option<Vec<String>> {
    let text = node.text().to_string();
    let plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    let words: Vec<String> = text.split('.').map(|w| w.trim().to_string()).collect();
    words.iter().all(|w| plain(w)).then_some(words)
}

/// The variant of `adt` that `node` names in the clause of `u`.
pub(super) fn variant_of(cx: &Cx, u: &Unread, adt: AdtId, node: &SyntaxNode) -> Result<Kind, Why> {
    let def = cx.hir.adt(adt);
    let Some(words) = names(node) else {
        return Err((
            format!("a clause asks which variant of `{}` a value is, not what its fields hold", def.name),
            format!("name the variant alone: `x is {}`", def.variants.first().map_or("", |v| &v.name)),
        ));
    };
    let (name, outer) = words.split_last().expect("a text has a first word");
    let Some(Member::Variant(v)) = cx.members[adt.0 as usize].get(name) else {
        return Err((format!("`{name}` is not a variant of `{}`", def.name), String::new()));
    };
    if let Some((first, rest)) = outer.split_first() {
        let mut rest = rest.iter();
        let mut at = cx.lookup_scoped(u.file, first, u.within);
        if at.is_none()
            && let Some(pkg) = cx.pkgs.alias(u.file, first)
        {
            at = rest.next().and_then(|n| cx.pkgs.exported(pkg, n));
        }
        for n in rest {
            at = at.and_then(|a| cx.nested_of(a, n));
        }
        if at != Some(Item::Adt(adt)) {
            let help = format!("write `{}.{name}`", def.name);
            return Err((format!("`{}` is not the enum `{}`", outer.join("."), def.name), help));
        }
    }
    Ok(Kind::Variant(adt, *v))
}

/// The types that the `is` of a clause name, by where they are written.
pub(super) type Types = HashMap<TextRange, Result<Ty, Why>>;

/// Reads those of `clause`, and whether a value there can be one.
pub(super) fn types_of(cx: &mut Cx, u: &Unread, clause: &SyntaxNode, params: &[Param]) -> Types {
    let mut out = Types::new();
    let counted = cx.counted();
    for node in clause.descendants().filter(|n| n.kind() == IS_EXPR) {
        let mut parts = node.children();
        let (Some(subject), Some(pattern)) = (parts.next(), parts.next()) else { continue };
        let from = {
            let field = |ty: Ty, name: &str| super::fields::field_of(cx, u, ty, name);
            Reader::new(&cx.hir, &field, &counted, params, u.ret, true).type_of(&subject)
        };
        let Some(from) = from.filter(|t| *t != Ty::Error && enum_of(&cx.hir, *t).is_none()) else { continue };
        if let Some(to) = type_named(cx, u, &pattern) {
            out.insert(pattern.text_range(), to.and_then(|to| can_be(cx, from, to)));
        }
    }
    out
}

/// The type `node` names, if it does.
fn type_named(cx: &mut Cx, u: &Unread, node: &SyntaxNode) -> Option<Result<Ty, Why>> {
    if let Some(t) = node.children().find(|n| is_type_node(n.kind())) {
        let (ty, cond) = cx.resolve_with_cond(u.file, &t, u.within);
        return Some(if cond.is_some() { Err(conditional(&t.text().to_string())) } else { Ok(ty) });
    }
    let words = names(node)?;
    let (first, rest) = words.split_first()?;
    let mut at = cx.lookup_scoped(u.file, first, u.within);
    for n in rest {
        at = at.and_then(|a| cx.nested_of(a, n));
    }
    Some(match at {
        Some(Item::Adt(id)) if cx.hir.adt(id).generics.is_empty() => Ok(cx.hir.app(id, Vec::new())),
        Some(Item::Adt(_)) => Err((
            format!("`{first}` takes type arguments, so the test names them"),
            format!("write `x is {first}<...>`"),
        )),
        Some(Item::Alias(_)) => Err(conditional(first)),
        Some(_) => Err((format!("`{first}` is not a type a value can be tested for"), String::new())),
        None => Ok(Ty::primitive(first).filter(|_| rest.is_empty())?),
    })
}

fn conditional(name: &str) -> Why {
    (format!("a clause does not test for `{name}`, a type with a condition or another name of one, yet"), String::new())
}

/// `to`, when a value of the type `from` can be one.
fn can_be(cx: &mut Cx, from: Ty, to: Ty) -> Result<Ty, Why> {
    if to == Ty::Error || from == Ty::Error {
        return Ok(to);
    }
    let hir = &mut cx.hir;
    let inner = hir.inner(from).unwrap_or(from);
    let show = |hir: &Hir, t: Ty| hir.show(t);
    if hir.has_params(to) {
        let help = "test for a type the program names";
        return Err((
            format!("`{}` names a type parameter, which is not known at run time", show(hir, to)),
            help.into(),
        ));
    }
    if from == to {
        let t = show(hir, to);
        return Err((format!("this is always {} `{t}`, so the test says nothing", a(&t)), "leave it out".into()));
    }
    let class = |hir: &Hir, t: Ty| hir.adt_of(t).map(|(a, _)| a).filter(|a| hir.adt(*a).kind == AdtKind::Class);
    let known = match (class(hir, inner), class(hir, to)) {
        // The body says whether the type implements the trait.
        _ if inner == to || hir.is_dyn(inner) || hir.dyn_of(inner).is_some() => true,
        (Some(base), Some(_)) => hir.ancestor(to, base) == Some(inner),
        _ => false,
    };
    if known {
        return Ok(to);
    }
    let (f, t) = (show(hir, inner), show(hir, to));
    let what = format!("{} `{f}` is never {} `{t}`", a(&f), a(&t));
    Err((what, "types are tested on classes that have subclasses and on `any` values".into()))
}
