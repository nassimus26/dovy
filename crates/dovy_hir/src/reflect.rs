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
}

#[derive(Debug, Default)]
pub(crate) struct Reflect {
    /// Generic functions expanded per type.
    pub reflective: HashSet<FuncId>,
    /// Each expansion, by what it was made for.
    pub made: HashMap<(FuncId, Vec<Ty>, Site), FuncId>,
    pub expansions: HashMap<FuncId, Expansion>,
    /// What the type parameters of the expansion being checked stand for.
    pub bindings: Vec<(ParamId, Ty)>,
    /// Expansions being checked, innermost last.
    pub nesting: usize,
}

impl Reflect {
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
        let Source::Fun { node, file } = source else { continue };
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
            candidates.push((FuncId(i as u32), node.clone(), names, *file));
        }
    }
    // The static properties of traits, which `T.name` may read (5.2).
    let props: HashSet<String> = cx
        .hir
        .traits
        .iter()
        .flat_map(|t| t.members.iter().filter(|m| m.getter && m.is_static).map(|m| m.name.clone()))
        .collect();
    let mut found: HashSet<FuncId> = HashSet::new();
    for (f, node, names, _) in &candidates {
        if reflects(node, names, &props) {
            found.insert(*f);
        }
    }
    // A generic function calling a reflective one is expanded too, so the
    // type it passes on is known.
    loop {
        // Each name with its package: a call matches a function of its own
        // package, of the prelude, or of a package it names.
        let names: HashSet<(usize, String)> = found
            .iter()
            .filter_map(|f| match &cx.sources[f.0 as usize] {
                Source::Fun { file, .. } => Some((cx.pkgs.pkg_of(*file), short(&cx.hir.funcs[f.0 as usize].name))),
                _ => None,
            })
            .collect();
        let before = found.len();
        for (f, node, _, file) in &candidates {
            if !found.contains(f) && calls_any(cx, *file, node, &names) {
                found.insert(*f);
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
            _ => continue,
        };
        // A method or static function of a type that has no type
        // parameters of its own is expanded like a free function: the
        // only types to fill in are the function's.
        let plain_owner = |adt: crate::AdtId| cx.hir.adts[adt.0 as usize].generics.is_empty();
        let expandable = match def.kind {
            FuncKind::Free => true,
            FuncKind::Method { adt, .. } | FuncKind::Static { adt } => plain_owner(adt),
            _ => false,
        };
        match expandable {
            true => {
                if cx.ret_state[f.0 as usize] == RetState::Infer {
                    let name = def.name.clone();
                    cx.error(
                        file,
                        range,
                        format!("`{name}` reflects on its types, so its result type must be written"),
                        Some(format!("write it after the parameters: `fun {name}<...>(...): Type = ...`")),
                    );
                    cx.ret_state[f.0 as usize] = RetState::Known;
                    cx.hir.funcs[f.0 as usize].ret = Ty::Error;
                }
                cx.reflect.reflective.insert(f);
            }
            false => cx.not_yet(
                file,
                range,
                "compile-time reflection in an extension, a trait member or a method of a generic type",
            ),
        }
    }
}

fn short(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_string()
}

/// `comptime for`, `comptime if`, or a type parameter used as a value
/// (`T.fields`, `T.name`).
fn reflects(decl: &SyntaxNode, params: &[String], props: &HashSet<String>) -> bool {
    decl.descendants().any(|n| match n.kind() {
        COMPTIME_EXPR => n.children().any(|c| matches!(c.kind(), FOR_STMT | IF_EXPR)),
        PATH_EXPR => {
            params.contains(&n.text().to_string()) && !static_call_base(&n) && !static_property_base(&n, props)
        }
        _ => false,
    })
}

/// What reflection reads on a type, `T.name` (13.4).
pub(crate) const META_PROPS: [&str; 17] = [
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
    "asText",
    "typeArgs",
    "implementations",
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

fn calls_any(cx: &Cx, file: usize, decl: &SyntaxNode, names: &HashSet<(usize, String)>) -> bool {
    let (own, prelude) = (cx.pkgs.pkg_of(file), cx.pkgs.prelude);
    // A value converted to `dyn` goes through the prelude's `__toDyn`.
    if names.contains(&(prelude, "__toDyn".to_string())) && decl.descendants().any(|n| n.kind() == DYN_TYPE) {
        return true;
    }
    decl.descendants().filter(|n| n.kind() == CALL_EXPR).any(|c| {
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
