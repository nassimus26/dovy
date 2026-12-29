// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compile-time reflection (chapter 13.5): which generic functions are
//! expanded for each type they are called with, and those expansions.
//!
//! A generic function that reflects on a type parameter (`T.fields`,
//! `comptime for`, `comptime if`) is not checked once for every `T`, like
//! other generic functions. Each call with known type arguments gets its own
//! copy, checked with `T` bound to those arguments, so `comptime for` is
//! unrolled over the real fields and `x.get(field)` has the field's type.
//! The copy is an ordinary function without type parameters: the code
//! generator sees straight-line code, and nothing of reflection is left at
//! run time.

use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use crate::collect::{Cx, RetState, Source, child};
use crate::{AdtId, FuncId, FuncKind, ParamId, Ty};

/// The most expansions of one function: past this, the function most
/// likely calls itself with ever larger types (`f<List<T>>` in `f<T>`).
pub(crate) const EXPANSION_LIMIT: usize = 1000;
/// The most expansions checked inside one another.
pub(crate) const NESTING_LIMIT: usize = 48;

/// Where an expansion is asked for. Reflection sees the members that
/// ordinary code there would see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Site {
    pub pkg: usize,
    /// The type whose members are in scope at the call.
    pub adt: Option<AdtId>,
    /// Test code sees every member of its project (chapter 19.2).
    pub test: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Expansion {
    pub template: FuncId,
    pub bindings: Vec<(ParamId, Ty)>,
    pub site: Site,
    /// Checking it reported errors.
    pub failed: bool,
    /// What the prelude's own function refuses these types with, and what
    /// to do about it: said at the call, which the program can read.
    pub refused: Option<(String, Option<String>)>,
}

#[derive(Debug, Default)]
pub(crate) struct Reflect {
    /// Generic functions expanded per type.
    pub reflective: HashSet<FuncId>,
    /// The methods made for a transaction, each with the one it runs: one is
    /// expanded per type when the other is.
    pub carried: Vec<(FuncId, FuncId)>,
    /// Those a call finds through a trait or a class's method table, by the
    /// type of a value: calls keep the member, and `Hir::late` gives the
    /// expansion (`check/late.rs`).
    pub late: HashSet<FuncId>,
    /// Each expansion, by what it was made for.
    pub made: HashMap<(FuncId, Vec<Ty>, Site), FuncId>,
    pub expansions: HashMap<FuncId, Expansion>,
    /// What the type parameters of the expansion being checked stand for.
    pub bindings: Vec<(ParamId, Ty)>,
    /// Expansions being checked, innermost last.
    pub nesting: usize,
}

impl Reflect {
    /// The function written that `f` runs in a transaction (24.6), whose
    /// annotations it has; `f` itself for any other.
    pub fn written(&self, f: FuncId) -> FuncId {
        self.carried.iter().find(|(made, _)| *made == f).map_or(f, |(_, body)| *body)
    }

    pub fn is_expansion(&self, f: FuncId) -> bool {
        self.expansions.contains_key(&f)
    }

    /// A function whose body is checked only in its expansions.
    pub fn is_template(&self, f: FuncId) -> bool {
        self.reflective.contains(&f)
    }
}

/// Find the generic functions that reflect on their type parameters, and
/// those that pass their type parameters on to them.
pub(crate) fn detect(cx: &mut Cx) {
    let mut candidates: Vec<(FuncId, SyntaxNode, Vec<String>, usize)> = Vec::new();
    for (i, source) in cx.sources.iter().enumerate() {
        let f = FuncId(i as u32);
        // `__dynCall`, made for a type, calls the type's own methods.
        let (node, file) = match source {
            Source::Fun { node, file } => (node, file),
            Source::Generated { node, file, .. } if short(&cx.hir.funcs[i].name) == "__dynCall" => (node, file),
            _ => continue,
        };
        // An extension's type parameters may be its receiver's or its
        // block's, `extend<T> Box<T> { ... }`, and a method's its type's.
        if is_extension(cx, f) || of_generic_type(cx, f) {
            let names: Vec<String> = cx.hir.funcs[i]
                .generics
                .iter()
                .map(|p| &cx.hir.params[p.0 as usize])
                .filter(|p| !p.size)
                .map(|p| p.name.clone())
                .collect();
            // An operator's method is picked by the operator, not called.
            if !names.is_empty() && !cx.primitive_impls.iter().any(|(_, _, g, _)| *g == f) {
                candidates.push((f, node.clone(), names, *file));
            }
            continue;
        }
        // The default of a trait's member sees the trait's type parameters,
        // the type that has the member as `Self`, and its own.
        if let FuncKind::Trait { .. } = cx.hir.funcs[i].kind {
            if child(node, FUN_BODY).is_some() {
                let names = cx.hir.funcs[i]
                    .generics
                    .iter()
                    .map(|p| &cx.hir.params[p.0 as usize])
                    .filter(|p| !p.size)
                    .map(|p| p.name.clone())
                    .collect();
                candidates.push((f, node.clone(), names, *file));
            }
            continue;
        }
        let Some(list) = node.children().find(|n| n.kind() == TYPE_PARAMS) else { continue };
        let names: Vec<String> = list
            .children()
            .filter(|n| n.kind() == TYPE_PARAM)
            // A size parameter `N: Int` read as a value is a number, not
            // a reflection on a type.
            .filter(|tp| !tp.children().filter(|n| n.kind() == BOUND).any(|b| b.children().any(|t| t.text() == "Int")))
            .filter_map(|tp| tp.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()))
            .collect();
        if !names.is_empty() {
            candidates.push((f, node.clone(), names, *file));
        }
    }
    // The static properties of traits, which `T.name` may read (5.2).
    let props: HashSet<String> = cx
        .hir
        .traits
        .iter()
        .flat_map(|t| t.members.iter().filter(|m| m.getter && m.is_static).map(|m| m.name.clone()))
        .collect();
    // The generic functions around a wrap were found when it was made.
    let mut found: HashSet<FuncId> = cx
        .reflect
        .reflective
        .iter()
        .copied()
        .filter(|f| cx.hir.wrappers.iter().any(|(g, _)| g == f) && !cx.hir.switched_off.contains(f))
        .collect();
    // A generic function calling a reflective one is expanded too, so the
    // type it passes on is known. Its text has the other's name, or a type
    // `dyn`: only one that does is searched for the call.
    let scans: Vec<Scan> = candidates.iter().map(|(_, node, names, _)| scan(node, names)).collect();
    for ((f, node, names, _), _) in candidates.iter().zip(&scans).filter(|(_, s)| s.may_reflect) {
        let in_trait = matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Trait { .. });
        if reflects(node, names, &props, in_trait) {
            found.insert(*f);
        }
    }
    loop {
        // Each name with its package: a call matches a function of its own
        // package, of the prelude, or of a package it names.
        // An extension is called on a value, `x.name(...)`, or by its name
        // alone from another extension; a method, from what names its type.
        // One found as the program runs is called as it is, for any type.
        let (methods, others): (Vec<FuncId>, Vec<FuncId>) =
            found.iter().copied().filter(|f| !is_late(cx, *f)).partition(|f| owner_of(cx, *f).is_some());
        let methods: Vec<(crate::AdtId, String, String)> = methods
            .iter()
            .filter_map(|f| {
                let adt = owner_of(cx, *f)?;
                Some((adt, short(&cx.hir.adts[adt.0 as usize].name), short(&cx.hir.funcs[f.0 as usize].name)))
            })
            .collect();
        let (extensions, plain): (Vec<FuncId>, Vec<FuncId>) = others.into_iter().partition(|f| is_extension(cx, *f));
        let named = |list: &[FuncId]| -> HashSet<(usize, String)> {
            list.iter()
                .filter_map(|f| match &cx.sources[f.0 as usize] {
                    Source::Fun { file, .. } | Source::Generated { file, .. } => {
                        Some((cx.pkgs.pkg_of(*file), short(&cx.hir.funcs[f.0 as usize].name)))
                    }
                    _ => None,
                })
                .collect()
        };
        let (names, on_values) = (named(&plain), named(&extensions));
        let before = found.len();
        let called: HashSet<u64> = names
            .iter()
            .chain(&on_values)
            .map(|(_, n)| n.as_str())
            .chain(methods.iter().map(|(_, _, m)| m.as_str()))
            .chain(["dyn"])
            .map(word)
            .collect();
        for ((f, node, own, file), scan) in candidates.iter().zip(&scans) {
            if !scan.words.iter().any(|w| called.contains(w)) {
                continue;
            }
            // One the program finds as it runs is expanded for every type
            // that has it, not for its calls: without a written result type
            // it stays one function, as when it calls nothing reflective.
            let stays = is_late(cx, *f) && cx.ret_state[f.0 as usize] != RetState::Known;
            if !found.contains(f)
                && !stays
                && (calls_any(cx, *file, node, own, &names)
                    || calls_method(cx, *f, node, &methods)
                    || is_extension(cx, *f) && calls_any(cx, *file, node, own, &on_values)
                    || cx.ret_state[f.0 as usize] == RetState::Known && calls_on_value(cx, *file, node, &on_values))
            {
                found.insert(*f);
            }
        }
        for (made, body) in &cx.reflect.carried {
            if found.contains(body) {
                found.insert(*made);
            }
        }
        if found.len() == before {
            break;
        }
    }
    for f in found {
        let def = &cx.hir.funcs[f.0 as usize];
        let (file, range) = match &cx.sources[f.0 as usize] {
            Source::Fun { file, node } => {
                (*file, node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range()))
            }
            Source::Generated { file, .. } => (*file, def.span.range),
            _ => continue,
        };
        if cx.ret_state[f.0 as usize] == RetState::Infer {
            let name = def.name.clone();
            // A member is written by its own name.
            let member = name.contains('.');
            cx.error(
                file,
                range,
                format!("`{name}` reflects on its types, so its result type must be written"),
                Some(match member {
                    true => format!("write it after the parameters: `fun {}(...): Type = ...`", short(&name)),
                    false => format!("write it after the parameters: `fun {name}<...>(...): Type = ...`"),
                }),
            );
            cx.ret_state[f.0 as usize] = RetState::Known;
            cx.hir.funcs[f.0 as usize].ret = Ty::Error;
        }
        cx.reflect.reflective.insert(f);
        if is_late(cx, f) {
            cx.reflect.late.insert(f);
        }
    }
    crate::inherit::late_slots(cx);
}

/// Whether a call of the generic member `f` may find another function when
/// the program runs, or finds it by a type known only then: a trait's
/// default, or a method that implements a trait's or that an open class
/// has.
fn is_late(cx: &Cx, f: FuncId) -> bool {
    match cx.hir.funcs[f.0 as usize].kind {
        FuncKind::Trait { .. } => true,
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => dispatched(cx, adt, f),
        _ => false,
    }
}

/// Whether `f` is an extension function, whose expansion is one of the
/// receiver's type with its parameters filled in.
fn is_extension(cx: &Cx, f: FuncId) -> bool {
    matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Extension { getter: false, .. })
}

/// Whether `f` is a method or a static function of a type with type
/// parameters.
fn of_generic_type(cx: &Cx, f: FuncId) -> bool {
    match cx.hir.funcs[f.0 as usize].kind {
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => !cx.hir.adts[adt.0 as usize].generics.is_empty(),
        _ => false,
    }
}

/// The type whose method or static function `f` is.
fn owner_of(cx: &Cx, f: FuncId) -> Option<crate::AdtId> {
    match cx.hir.funcs[f.0 as usize].kind {
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => Some(adt),
        _ => None,
    }
}

/// What one walk through a declaration tells of it, to leave the closer
/// looks for the few that need them.
struct Scan {
    /// Whether it has a `comptime`, or a type parameter where a value is.
    may_reflect: bool,
    /// The names and the keywords in its text, each as a [`word`].
    words: Vec<u64>,
}

fn scan(decl: &SyntaxNode, params: &[String]) -> Scan {
    let mut out = Scan { may_reflect: false, words: Vec::new() };
    let mut in_path = false;
    dovy_syntax::walk(decl, &mut |kind, text| match text {
        None => {
            in_path |= kind == PATH_EXPR;
            out.may_reflect |= kind == COMPTIME_EXPR;
        }
        Some(t) if t.starts_with(|c: char| c == '_' || c.is_alphabetic()) => {
            out.may_reflect |= std::mem::take(&mut in_path) && params.iter().any(|p| p == t);
            out.words.push(word(t));
        }
        Some(_) => {}
    });
    out
}

/// A number for a word. Two words with the same one only make a
/// declaration searched that need not be.
fn word(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Whether `f`, declared by `decl`, calls one of `methods` (its type, the
/// type's name and its own): by its name alone from the same type, or after
/// a point where the type is named.
fn calls_method(cx: &Cx, f: FuncId, decl: &SyntaxNode, methods: &[(crate::AdtId, String, String)]) -> bool {
    let own = owner_of(cx, f);
    let near: Vec<&(crate::AdtId, String, String)> = methods
        .iter()
        .filter(|(adt, tname, _)| {
            own == Some(*adt)
                || cx.ret_state[f.0 as usize] == RetState::Known
                    && decl.descendants().any(|n| n.kind() == NAME_REF && n.text() == tname.as_str())
        })
        .collect();
    !near.is_empty()
        && decl.descendants().filter(|n| n.kind() == CALL_EXPR).any(|c| {
            c.children().next().is_some_and(|callee| match callee.kind() {
                PATH_EXPR => near.iter().any(|(adt, _, m)| own == Some(*adt) && callee.text() == m.as_str()),
                FIELD_EXPR => {
                    child(&callee, NAME_REF).is_some_and(|n| near.iter().any(|(_, _, m)| n.text() == m.as_str()))
                }
                _ => false,
            })
        })
}

/// Whether a call of the method `f` of `adt` may find its function when the
/// program runs: it implements a trait's member, or an open class has it,
/// or it is the `show()` of its type, which implements `Show` unsaid.
fn dispatched(cx: &Cx, adt: crate::AdtId, f: FuncId) -> bool {
    cx.hir.adts[adt.0 as usize].impls.iter().any(|i| i.funcs.contains(&f))
        || cx.hir.show_methods.get(&adt) == Some(&f)
        || cx.hir.virtuals.contains(&f)
        || cx.hir.overrides.contains_key(&f)
}

/// Whether `decl` calls one of `names`, extensions of its own package or
/// the prelude, on a value: `x.name(...)`.
fn calls_on_value(cx: &Cx, file: usize, decl: &SyntaxNode, names: &HashSet<(usize, String)>) -> bool {
    let (own, prelude) = (cx.pkgs.pkg_of(file), cx.pkgs.prelude);
    !names.is_empty()
        && decl.descendants().filter(|n| n.kind() == CALL_EXPR).any(|c| {
            c.children().next().filter(|callee| callee.kind() == FIELD_EXPR).is_some_and(|callee| {
                child(&callee, NAME_REF).is_some_and(|n| {
                    let name = n.text().to_string();
                    names.contains(&(own, name.clone())) || names.contains(&(prelude, name))
                })
            })
        })
}

fn short(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_string()
}

/// `comptime for`, `comptime if`, or a type parameter used as a value
/// (`T.fields`, `T.name`).
/// In a trait, whose `Self.NAME` may also be one of its static values, only
/// what reflection reads counts.
fn reflects(decl: &SyntaxNode, params: &[String], props: &HashSet<String>, in_trait: bool) -> bool {
    decl.descendants().any(|n| match n.kind() {
        COMPTIME_EXPR => n.children().any(|c| matches!(c.kind(), FOR_STMT | IF_EXPR)),
        PATH_EXPR => {
            params.contains(&n.text().to_string())
                && !static_call_base(&n)
                && !static_property_base(&n, props)
                && (!in_trait || reads_meta(&n))
        }
        _ => false,
    })
}

/// Whether `n` is `T` in `T.name` or `T.implements<A>()`, a name reflection
/// gives.
fn reads_meta(n: &SyntaxNode) -> bool {
    n.parent().filter(|f| f.kind() == FIELD_EXPR).and_then(|f| child(&f, NAME_REF)).is_some_and(|r| {
        let name = r.text().to_string();
        let name = name.as_str();
        META_PROPS.contains(&name)
            || META_CALLS.contains(&name)
            || matches!(name, "annotations" | "isNullable" | "isResult" | "layers")
    })
}

/// What reflection reads on a type, `T.name` (13.4).
pub(crate) const META_PROPS: [&str; 19] = [
    "name",
    "qualifiedName",
    "kind",
    "inner",
    "constructor",
    "fields",
    "places",
    "constraints",
    "methods",
    "variants",
    "traits",
    "supertype",
    "hasSupertype",
    "hasChecks",
    "hasConditions",
    "asText",
    "typeArgs",
    "implementations",
    "isReflected",
];

/// Whether `n` is `T` in `T.name` where `name` is a static property of a
/// trait, which reflection does not read (chapter 5.2).
fn static_property_base(n: &SyntaxNode, props: &HashSet<String>) -> bool {
    let Some(field) = n.parent().filter(|f| f.kind() == FIELD_EXPR) else { return false };
    if field.parent().is_some_and(|c| c.kind() == CALL_EXPR && c.children().next().as_ref() == Some(&field)) {
        return false;
    }
    field.children().next().as_ref() == Some(n)
        && child(&field, NAME_REF).is_some_and(|r| props.contains(&r.text().to_string()))
}

/// The calls reflection answers on a type, `T.annotation<A>()`, and
/// `T.construct(...)`, a call of its constructor.
const META_CALLS: [&str; 9] =
    ["annotation", "implements", "construct", "fromText", "derives", "hasCodec", "writeWith", "readWith", "codecShape"];

/// Whether `n` is `T` in a call `T.name(...)` other than a reflection
/// call: a static function of a bound of `T` (chapter 5.2).
fn static_call_base(n: &SyntaxNode) -> bool {
    let Some(field) = n.parent().filter(|f| f.kind() == FIELD_EXPR) else { return false };
    let Some(call) = field.parent().filter(|c| c.kind() == CALL_EXPR) else { return false };
    call.children().next().as_ref() == Some(&field)
        && field.children().next().as_ref() == Some(n)
        && child(&field, NAME_REF).is_some_and(|r| !META_CALLS.contains(&r.text().to_string().as_str()))
}

/// Whether a call writes type arguments that name none of `params`, as
/// `kindOf<f32>()`: what it calls is expanded for types known here.
fn concrete(call: &SyntaxNode, params: &[String]) -> bool {
    child(call, TYPE_ARGS).is_some_and(|args| {
        !args.descendants().any(|n| n.kind() == NAME_REF && params.iter().any(|p| n.text() == p.as_str()))
    })
}

fn calls_any(cx: &Cx, file: usize, decl: &SyntaxNode, params: &[String], names: &HashSet<(usize, String)>) -> bool {
    let (own, prelude) = (cx.pkgs.pkg_of(file), cx.pkgs.prelude);
    // A value converted to `dyn` goes through the prelude's `__toDyn`.
    if names.contains(&(prelude, "__toDyn".to_string())) && decl.descendants().any(|n| n.kind() == DYN_TYPE) {
        return true;
    }
    decl.descendants().filter(|n| n.kind() == CALL_EXPR && !concrete(n, params)).any(|c| {
        c.children().next().is_some_and(|callee| match callee.kind() {
            PATH_EXPR => {
                let text = callee.text().to_string();
                names.contains(&(own, text.clone())) || names.contains(&(prelude, text))
            }
            // `json.fromJson<T>(v)`: a function of another package.
            FIELD_EXPR => {
                let name = callee.children().find(|n| n.kind() == NAME_REF).map(|n| n.text().to_string());
                let base = callee.children().next().filter(|b| b.kind() == PATH_EXPR).map(|b| b.text().to_string());
                match (name, base) {
                    (Some(n), Some(b)) => cx.pkgs.alias(file, &b).is_some_and(|pkg| names.contains(&(pkg, n))),
                    _ => false,
                }
            }
            _ => false,
        })
    })
}
