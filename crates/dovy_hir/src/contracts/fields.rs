// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The fields a clause reads (chapter 32.6): any field of a value, and a
//! `let` field of a class, which are places (32.1). A clause is read once
//! every type has its fields.

use dovy_syntax::SyntaxKind::{CONTRACT, ENSURES_KW};
use dovy_syntax::SyntaxNode;

use super::kinds::{enum_of, types_of, variant_of};
use super::state::state_of;
use super::{Clause, NO_SUCH, read};
use crate::collect::{Cx, Member, Vis};
use crate::conds::one_line;
use crate::named::annotation_name;
use crate::{AdtId, AdtKind, FuncId, FuncKind, Param, Ty};

/// The clauses of a function whose signature was read.
pub(crate) struct Unread {
    pub func: FuncId,
    pub file: usize,
    pub decl: SyntaxNode,
    /// Whether its calls are checked: a function with a body, or a member
    /// of a trait, and no annotation.
    pub checked: bool,
    /// Its result type, when written.
    pub ret: Option<Ty>,
    /// The type it is a member of.
    pub within: Option<AdtId>,
}

/// Reads the clauses that wait for the fields of the types.
pub(crate) fn read_all(cx: &mut Cx) {
    for u in std::mem::take(&mut cx.unread_clauses) {
        let mut params = cx.hir.funcs[u.func.0 as usize].params.clone();
        params.extend(object_of(cx, u.func));
        // A type a clause names sees the type parameters of the function.
        let own = cx.hir.funcs[u.func.0 as usize].generics.clone();
        let outer = std::mem::replace(&mut cx.scope, own);
        let clauses = clauses_of(cx, &u, &params);
        cx.scope = outer;
        if !clauses.is_empty() {
            cx.hir.contracts.insert(u.func, clauses);
        }
    }
}

/// The object of the method, which a clause names as a parameter: `self`.
pub(crate) fn object_of(cx: &mut Cx, func: FuncId) -> Option<Param> {
    let (ty, inout) = match cx.hir.funcs[func.0 as usize].kind {
        FuncKind::Method { adt, mutates } => (cx.hir.self_ty(adt), mutates),
        FuncKind::Extension { recv, .. } => (recv, false),
        FuncKind::Trait { trait_, index } => {
            let def = cx.hir.trait_def(trait_);
            let member = def.members.get(index).filter(|m| !m.is_static)?;
            (Ty::Param(def.self_param), member.mutates)
        }
        _ => return None,
    };
    Some(Param { name: "self".into(), ty, inout, default: None, lazy: false, variadic: false })
}

fn clauses_of(cx: &mut Cx, u: &Unread, params: &[Param]) -> Vec<Clause> {
    let mut out = Vec::new();
    let counted = cx.counted();
    for node in u.decl.children().filter(|n| n.kind() == CONTRACT) {
        let ensures = node.first_token().is_some_and(|t| t.kind() == ENSURES_KW);
        if !u.checked {
            let word = if ensures { "ensures" } else { "requires" };
            cx.error(
                u.file,
                node.text_range(),
                match crate::named::changes_calls(&u.decl) {
                    Some(a) => format!("`{word}` is not checked yet on a function with `@{}`", annotation_name(&a)),
                    None => {
                        format!("`{word}` is checked for now only on a function with a body that the program calls")
                    }
                },
                Some("write `require(...)` in the body (32.16)".into()),
            );
            return Vec::new();
        }
        if !ensures && shows_itself(cx, u) {
            cx.error(
                u.file,
                node.text_range(),
                "`show()` cannot have a `requires`: `print` and text call it with no test before",
                Some("give the method another name, or write what it needs in its body: `require(...)`".into()),
            );
            return Vec::new();
        }
        if ensures && let Some(p) = params.iter().find(|p| matches!(p.name.as_str(), "result" | "old")) {
            let what = format!("a function with an `ensures` has no parameter named `{}`", p.name);
            cx.error(u.file, node.text_range(), what, Some("give the parameter another name".into()));
            return Vec::new();
        }
        let types = types_of(cx, u, &node, params);
        let field = |ty: Ty, name: &str| field_of(cx, u, ty, name);
        let kind = |ty: Ty, node: &SyntaxNode| match (types.get(&node.text_range()), enum_of(&cx.hir, ty)) {
            (Some(found), _) => found.clone(),
            (None, Some(adt)) => variant_of(cx, u, adt, node),
            (None, None) => {
                let what = one_line(&node.text().to_string());
                Err((format!("`{what}` is not a type a clause can test for"), String::new()))
            }
        };
        match read(&cx.hir, (&field, &kind), &counted, &node, params, u.ret) {
            Ok(c) => out.push(c),
            Err((range, message, help)) => cx.error(u.file, range, message, Some(help)),
        }
    }
    out
}

/// Whether the function is the `show()` of a type or of a trait, which
/// `print`, `"${x}"`, lists and formats call where nothing names it.
fn shows_itself(cx: &Cx, u: &Unread) -> bool {
    let def = &cx.hir.funcs[u.func.0 as usize];
    let is_member = match def.kind {
        FuncKind::Method { .. } => true,
        FuncKind::Trait { trait_, index } => {
            cx.hir.trait_def(trait_).members.get(index).is_some_and(|m| !m.is_static && !m.getter)
        }
        _ => false,
    };
    is_member && def.params.is_empty() && u.ret == Some(Ty::Str) && def.name.rsplit('.').next() == Some("show")
}

/// The field `name` of `ty`, or why a clause of `u` cannot read it.
pub(super) fn field_of(cx: &Cx, u: &Unread, ty: Ty, name: &str) -> Result<(usize, Ty), (String, String)> {
    let refuse = |why: &str, help: &str| Err((why.to_string(), help.to_string()));
    let Some((adt, _)) = cx.hir.adt_of(ty) else { return trait_field(cx, u, ty, name) };
    let def = cx.hir.adt(adt);
    let index = match cx.members[adt.0 as usize].get(name) {
        Some(Member::Field(i)) => *i,
        Some(Member::Getter(_)) => {
            return refuse("is computed at each read, and a clause reads a field", "name the fields it is made from");
        }
        Some(_) => return refuse("is not a field", ""),
        None => return refuse(&format!("{NO_SUCH}: `{}` has no field of that name", def.name), ""),
    };
    if !sees(cx, u, adt, name) {
        let help = format!("mark it `pub` or `internal` to use it outside `{}`", def.name);
        return refuse(&format!("is private to `{}`", def.name), &help);
    }
    let field = &def.fields[index];
    if def.kind != AdtKind::Value && field.mutable {
        return refuse(
            "is a `var` field of a class, which code out of sight can change",
            "a clause names a `let` field, or a field of a value (32.5)",
        );
    }
    typed(index, field.ty)
}

fn typed(index: usize, ty: Ty) -> Result<(usize, Ty), (String, String)> {
    let refuse = |why: &str, help: &str| Err((why.to_string(), help.to_string()));
    match ty {
        Ty::Error => refuse("has no written type", "write the type of the field"),
        Ty::Param(_) => refuse("has a type its value chooses, and a clause compares integers", ""),
        ty => Ok((index, ty)),
    }
}

/// The field `name` in the header of a trait of `ty`: a type parameter with
/// that bound, `Self`, or `any Entity`.
fn trait_field(cx: &Cx, u: &Unread, ty: Ty, name: &str) -> Result<(usize, Ty), (String, String)> {
    let refuse = |why: &str, help: &str| Err((why.to_string(), help.to_string()));
    if !matches!(ty, Ty::Param(_)) && cx.hir.dyn_of(ty).is_none() {
        return refuse("is not a sum a clause can state", "");
    }
    let none = |of: &str| Err((format!("{NO_SUCH}: `{of}` has no field of that name"), String::new()));
    let Some(of) = state_of(&cx.hir, ty) else { return none(&cx.hir.show(ty)) };
    let def = cx.hir.trait_def(of.trait_);
    let Some(index) = def.fields.iter().position(|f| f.name == name) else {
        if def.members.iter().any(|m| m.name == name && m.getter) {
            return refuse("is computed at each read, and a clause reads a field", "name the fields it is made from");
        }
        return none(&def.name);
    };
    let within = matches!(cx.hir.funcs[u.func.0 as usize].kind, FuncKind::Trait { trait_, .. } if trait_ == of.trait_);
    let vis = cx.trait_field_vis.get(&(of.trait_, name.to_string()));
    if !within && matches!(vis, Some(Vis::Private | Vis::Protected)) {
        let help = format!("mark it `pub` or `internal` to use it outside `{}`", def.name);
        return refuse(&format!("is private to `{}`", def.name), &help);
    }
    let field = &def.fields[index];
    if field.mutable {
        return refuse(
            "is a `var` field of a trait, which code out of sight can change",
            "a clause names a `let` field, or a field of a value (32.5)",
        );
    }
    let given = def.generics.iter().position(|p| Ty::Param(*p) == field.ty).map_or(field.ty, |i| of.args[i]);
    typed(index, given)
}

/// Whether the function sees the member `name` of `adt`, as its body does.
fn sees(cx: &Cx, u: &Unread, adt: AdtId, name: &str) -> bool {
    let owner = cx.member_owner[adt.0 as usize].get(name).copied().unwrap_or(adt);
    if u.within == Some(owner) {
        return true;
    }
    match cx.member_vis[adt.0 as usize].get(name) {
        Some(Vis::Private) => false,
        Some(Vis::Protected) => {
            // A superclass of the function's type.
            let mut at = u.within;
            while let Some(a) = at {
                if a == owner {
                    return true;
                }
                at = cx.hir.adt(a).parent.and_then(|p| cx.hir.adt_of(p)).map(|(a, _)| a);
            }
            false
        }
        Some(Vis::Internal) => cx.adt_pkg[adt.0 as usize] == cx.pkgs.pkg_of(u.file),
        _ => true,
    }
}
