// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a clause asks of the kind of a value (chapter 32.1): the variant of
//! an enum, `c == Color.Red` or `result is Ok`, the type of an object,
//! `s is Circle`, and the condition of a type, `xs is Sorted` (32.7).

use std::collections::HashMap;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use super::fields::Unread;
use super::{Given, Reached, Reader, Refused, Said, old_of};
use crate::check::typetest::a;
use crate::collect::{Cx, Item, Member, is_type_node};
use crate::conds::one_line;
use crate::within::Within;
use crate::{AdtId, AdtKind, Hir, Param, Ty};

/// What stands after `is`, or on the other side of `==`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A variant of an enum, by its number.
    Variant(AdtId, usize),
    Type(Ty),
    /// A type with a condition.
    Meets(Meets),
}

/// The condition of a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Meets {
    /// The type, as it is written after `is`.
    name: String,
    /// What the condition is made of, over `it`.
    parts: Vec<Part>,
}

/// One part of the condition of a type, and the file it is written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub file: usize,
    pub node: SyntaxNode,
    /// The types it names.
    pub types: Types,
}

/// What `it` stands for in the condition of a type that a clause asks for.
pub(super) struct Of {
    pub at: Reached,
    /// The part of the condition being read.
    pub part: Part,
    name: String,
}

/// Why a clause cannot ask it, and a help.
type Why = (String, String);

/// What `node` stands for, asked of a value of this type, in the clause or
/// in this part of the condition of a type it asks for.
pub(crate) type KindOf<'a> = &'a dyn Fn(Option<&Part>, Ty, &SyntaxNode) -> Result<Kind, Why>;

/// The numbers a type's condition is over have no kind to ask for.
pub(crate) fn no_kind(_: Option<&Part>, _: Ty, _: &SyntaxNode) -> Result<Kind, Why> {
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
    if let Some((first, rest)) = outer.split_first()
        && item_at(cx, u, first, rest) != Some(Item::Adt(adt))
    {
        let help = format!("write `{}.{name}`", def.name);
        return Err((format!("`{}` is not the enum `{}`", outer.join("."), def.name), help));
    }
    Ok(Kind::Variant(adt, *v))
}

/// The types that the `is` of a clause name, by where they are written.
pub(crate) type Types = HashMap<TextRange, Result<Kind, Why>>;

/// Reads those of `clause`, and whether a value there can be one.
pub(super) fn types_of(cx: &mut Cx, u: &Unread, clause: &SyntaxNode, params: &[Param]) -> Types {
    let mut out = Types::new();
    let counted = cx.counted();
    for node in clause.descendants().filter(|n| n.kind() == IS_EXPR) {
        let mut parts = node.children();
        let (Some(subject), Some(pattern)) = (parts.next(), parts.next()) else { continue };
        let from = {
            let field = |_: Option<&Part>, ty: Ty, name: &str| super::fields::field_of(cx, u, ty, name);
            Reader::new(&cx.hir, &field, &counted, params, u.ret, true).type_of(&subject)
        };
        let Some(from) = from.filter(|t| *t != Ty::Error) else { continue };
        let is_enum = enum_of(&cx.hir, from).is_some();
        // A type with a condition comes first, as in a body.
        let found = match type_named(cx, u, &pattern) {
            Some(Ok((to, Some(c)))) => meets(cx, from, to, c, &pattern),
            Some(Ok((to, None))) if !is_enum => can_be(cx, from, to).map(Kind::Type),
            Some(Err(why)) if !is_enum => Err(why),
            _ => continue,
        };
        out.insert(pattern.text_range(), found);
    }
    out
}

/// The condition `c` of the type `to`, asked of a value of the type `from`.
fn meets(cx: &mut Cx, from: Ty, to: Ty, c: u32, node: &SyntaxNode) -> Result<Kind, Why> {
    let name = one_line(&node.text().to_string());
    if from != to {
        let (from, to) = (cx.hir.show(from), cx.hir.show(to));
        let what = format!("`{name}` is a condition on `{to}`, and this is {} `{from}`", a(&from));
        return Err((what, format!("test a value of the type `{to}`")));
    }
    if cx.asking.contains(&c) {
        let help = "a condition is made of others that do not ask for it";
        return Err((format!("the condition of `{name}` asks for `{name}` itself"), help.into()));
    }
    cx.asking.push(c);
    let it = [Param { name: "it".into(), ty: to, default: None, inout: false, lazy: false, variadic: false }];
    let mut parts = Vec::new();
    for (file, node) in cx.cond_parts.get(&c).cloned().unwrap_or_default() {
        let types = types_of(cx, &Unread::of_part(file, &node), &node, &it);
        parts.push(Part { file, node, types });
    }
    cx.asking.pop();
    Ok(Kind::Meets(Meets { name, parts }))
}

/// The declaration that `first` and the names after it reach, from a type in
/// scope or from a package.
fn item_at<S: AsRef<str>>(cx: &Cx, u: &Unread, first: &S, rest: &[S]) -> Option<Item> {
    let mut rest = rest.iter().map(AsRef::as_ref);
    let mut at = match cx.lookup_scoped(u.file, first.as_ref(), u.within) {
        Some(at) => at,
        None => cx.pkgs.exported(cx.pkgs.alias(u.file, first.as_ref())?, rest.next()?)?,
    };
    for n in rest {
        at = cx.nested_of(at, n)?;
    }
    Some(at)
}

/// The type `node` names, if it does, and its condition.
fn type_named(cx: &mut Cx, u: &Unread, node: &SyntaxNode) -> Option<Result<(Ty, Option<u32>), Why>> {
    let whole = |(ty, within): (Ty, Within)| {
        if within.parts.is_empty() {
            return Ok((ty, within.own));
        }
        let name = one_line(&node.text().to_string());
        let what = format!("whether each part of `{name}` meets its condition takes a pass over the value");
        Err((what, "a clause makes no pass of its own: ask it of a predicate, `allPorts(xs)` (32.8)".into()))
    };
    if let Some(t) = node.children().find(|n| is_type_node(n.kind())) {
        return Some(whole(cx.resolve_whole(u.file, &t, u.within)));
    }
    let words = names(node)?;
    let (first, rest) = words.split_first()?;
    let written = words.join(".");
    Some(match item_at(cx, u, first, rest) {
        Some(Item::Adt(id)) if cx.hir.adt(id).generics.is_empty() => Ok((cx.hir.app(id, Vec::new()), None)),
        Some(Item::Adt(_)) => Err((
            format!("`{written}` takes type arguments, so the test names them"),
            format!("write `x is {written}<...>`"),
        )),
        Some(Item::Alias(id)) if cx.aliases[id].generics.is_empty() => {
            let ty = cx.alias_type(id);
            whole((ty, Within { own: cx.aliases[id].cond, ..cx.aliases[id].parts.clone() }))
        }
        Some(Item::Alias(_)) => Err((
            format!("`{written}` takes type arguments, so the test names them"),
            format!("write `x is {written}<...>`"),
        )),
        Some(_) => Err((format!("`{written}` is not a type a value can be tested for"), String::new())),
        None => Ok((Ty::primitive(first).filter(|_| rest.is_empty())?, None)),
    })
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

impl Reader<'_> {
    /// Whether `node`, which `what` asks about, meets a condition.
    pub(super) fn meets(&mut self, node: &SyntaxNode, what: &SyntaxNode, of: &Meets) -> Result<Said, Refused> {
        match (node.kind(), node.children().next(), old_of(node)) {
            (PAREN_EXPR, Some(inner), _) => return self.meets(&inner, what, of),
            (CALL_EXPR, _, Some(inner)) => return self.on_entry(node, &inner, |r, n| r.meets(n, what, of)),
            _ => {}
        }
        let at = self.reached(node, node)?;
        // The condition was refused where it is written, which is said once.
        if of.parts.is_empty() {
            return Err((what.text_range(), String::new(), String::new()));
        }
        let mut said = Vec::new();
        for part in &of.parts {
            let outer = self.it.replace(Of { at: at.clone(), part: part.clone(), name: of.name.clone() });
            let one = self.condition(&part.node);
            self.it = outer;
            // The condition itself was read where it is written.
            said.push(one.map_err(|(_, why, help)| (what.text_range(), why, help))?);
        }
        Ok(if said.len() == 1 { said.remove(0) } else { Said::All(said) })
    }

    /// What `it` is, given to a predicate of the condition of a type.
    pub(super) fn given_it(&self, of: &Of, node: &SyntaxNode) -> Result<Given, Refused> {
        let refuse = |what: String, help: &str| Err((node.text_range(), what, help.to_string()));
        let name = &of.name;
        if self.old {
            let what = format!("`{name}` calls a predicate, which is not asked of a value on entry");
            return refuse(what, "ask it of the value the function leaves, without `old`");
        }
        if !of.at.path.is_empty() {
            let what = format!("`{name}` calls a predicate, and `{}` is not a parameter", of.at.name);
            return refuse(what, "ask it of a parameter, of the object or of `result`");
        }
        Ok(of.at.param.map_or(Given::Result, Given::Param))
    }

    /// The part of the condition of a type being read.
    pub(super) fn part(&self) -> Option<&Part> {
        self.it.as_ref().map(|of| &of.part)
    }

    /// The file and the name of the type whose condition is being read.
    pub(super) fn asked_by(&self) -> (Option<usize>, Option<String>) {
        self.it.as_ref().map_or((None, None), |of| (Some(of.part.file), Some(of.name.clone())))
    }
}
