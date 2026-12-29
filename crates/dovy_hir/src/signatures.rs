// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Constraints on the parameters and the result of a function (chapter
//! 24.1). A function that has some gets a type nobody names, with a field
//! for each parameter and one for the result, and the constraints are
//! those of its fields: what is known of a field's constraints holds for
//! them. The checks are functions written here in Dovy, which the
//! function calls first, and a controller's route before it calls it.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use crate::check::enforce;
use crate::collect::{Cx, Item};
use crate::{AdtDef, AdtId, AdtKind, Annotated, FieldDef, FuncId, FuncKind};

/// The constraints of a function's signature.
#[derive(Debug, Clone)]
pub(crate) struct Signature {
    file: usize,
    /// The type whose fields are the parameters, then the result.
    pub adt: AdtId,
    /// Gives what the arguments break, from those of `params`.
    pub check: Option<FuncId>,
    /// The parameters with a constraint, in order.
    pub params: Vec<usize>,
    /// Makes the function's `Err` of what the arguments break, when its
    /// errors can hold it.
    pub refused: Option<FuncId>,
}

impl Signature {
    /// The field of the result.
    pub fn result(&self, cx: &Cx) -> usize {
        cx.hir.adts[self.adt.0 as usize].fields.len() - 1
    }
}

/// The function whose signature the type `adt` holds, if it holds one.
pub(crate) fn function(cx: &Cx, adt: AdtId) -> Option<FuncId> {
    cx.signatures.iter().find(|(_, s)| s.adt == adt).map(|(f, _)| *f)
}

/// The type that holds the constraints of the signature of `f`, made when
/// its first constraint is read.
pub(crate) fn of(cx: &mut Cx, file: usize, f: FuncId) -> AdtId {
    if let Some(s) = cx.signatures.get(&f) {
        return s.adt;
    }
    let def = &cx.hir.funcs[f.0 as usize];
    let field =
        |name: String, ty| FieldDef { name, ty, mutable: false, weak: false, cond: None, parts: Default::default() };
    let mut fields: Vec<FieldDef> = def.params.iter().map(|p| field(p.name.clone(), p.ty)).collect();
    fields.push(field("result".into(), def.ret));
    let made = AdtDef {
        name: def.name.clone(),
        kind: AdtKind::Value,
        fields,
        ctor: FuncId(u32::MAX),
        variants: Vec::new(),
        generics: def.generics.clone(),
        impls: Vec::new(),
        shared: false,
        trusted: false,
        confined: false,
        open: false,
        parent: None,
        inherited: 0,
    };
    let adt = AdtId(cx.hir.adts.len() as u32);
    cx.hir.adts.push(made);
    cx.members.push(Default::default());
    cx.member_vis.push(Default::default());
    cx.member_owner.push(Default::default());
    cx.adt_pkg.push(cx.pkgs.pkg_of(file));
    cx.signatures.insert(f, Signature { file, adt, check: None, params: Vec::new(), refused: None });
    adt
}

/// `name` of the `validation` package, under a name only generated code of
/// `file` uses.
pub(crate) fn validation_call(cx: &mut Cx, file: usize, name: &str) -> Option<String> {
    let bound = format!("__dovy_validation_{}", name.trim_start_matches('_'));
    let pkg = cx.pkgs.names.iter().position(|n| n == "std.validation")?;
    let item = cx.pkgs.items[pkg].get(name).cloned()?;
    cx.insert_item(file, bound.clone(), item);
    Some(bound)
}

/// The checks of every signature with constraints.
pub(crate) fn generate(cx: &mut Cx) {
    let all: Vec<FuncId> = cx.signatures.keys().copied().collect();
    for f in &all {
        checks(cx, *f);
    }
    // What a trait says of its method's parameters and result holds for
    // every implementation.
    let mut inherited = Vec::new();
    for (a, adt) in cx.hir.adts.iter().enumerate() {
        for imp in &adt.impls {
            let members = &cx.hir.trait_def(imp.trait_ref.trait_).members;
            for (m, f) in members.iter().zip(&imp.funcs) {
                let own =
                    matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { adt, .. } if adt.0 as usize == a);
                if own && m.func != *f && (cx.signatures.contains_key(&m.func) || cx.signatures.contains_key(f)) {
                    inherited.push((*f, m.func));
                }
            }
        }
    }
    for (f, from) in inherited {
        if cx.signatures.get(&f).is_some_and(|s| !s.params.is_empty()) {
            let span = cx.hir.funcs[f.0 as usize].span;
            let of = cx.hir.funcs[from.0 as usize].name.clone();
            cx.error(
                span.file,
                span.range,
                "an implementation cannot add constraints to its parameters",
                Some(format!("who calls it through the trait could not know them; write them on `{of}`")),
            );
        }
        if cx.signatures.contains_key(&from) {
            cx.inherited_signatures.entry(f).or_default().push(from);
        }
    }
}

fn checks(cx: &mut Cx, f: FuncId) {
    let s = cx.signatures[&f].clone();
    let def = cx.hir.funcs[f.0 as usize].clone();
    let refuse = |cx: &mut Cx, message: String, help: &str| {
        cx.error(s.file, def.span.range, message, Some(help.into()));
    };
    let mut params = Vec::new();
    for i in 0..=def.params.len() {
        if !enforce::constrained(cx, s.adt, i) {
            continue;
        }
        let (what, ty) = match def.params.get(i) {
            Some(p) => (format!("the parameter `{}`", p.name), p.ty),
            None => ("the result".to_string(), def.ret),
        };
        if cx.hir.show(ty).contains("{error}") {
            continue; // Reported where the type is written.
        }
        if cx.hir.has_params(ty) {
            let message = format!(
                "the constraint on {what} of `{}` cannot be checked: its type names a type parameter",
                def.name
            );
            refuse(cx, message, "check it in the body, with `require`, or give it a type that is known here");
            continue;
        }
        if cx.hir.has_builtin(Annotated::Func(f), "Foreign") {
            refuse(cx, format!("`{}` is a C function, which checks no constraint", def.name), "wrap it in a function");
            continue;
        }
        if i < def.params.len() {
            params.push(i);
        }
    }
    if params.is_empty() {
        return;
    }
    let names = ["__ruled", "__none", "Violation", "ValidationErrors"];
    let Some([ruled, none, violation, errors]) = names
        .iter()
        .map(|n| validation_call(cx, s.file, n))
        .collect::<Option<Vec<_>>>()
        .and_then(|v| <[String; 4]>::try_from(v).ok())
    else {
        return;
    };
    let of = format!("__dovy_signature{}", f.0);
    cx.insert_item(s.file, of.clone(), Item::Adt(s.adt));
    let units: Vec<&str> = def.generics.iter().map(|_| "Unit").collect();
    let of = if units.is_empty() { of } else { format!("{of}<{}>", units.join(", ")) };
    let mut value = format!("{none}()");
    let mut header = Vec::new();
    for i in &params {
        let ty = cx.hir.show(def.params[*i].ty);
        value = format!("{ruled}<{of}, {ty}, {i}>(a{i}, {value})");
        header.push(format!("a{i}: {ty}"));
    }
    let name = format!("__dovy_checks{}", f.0);
    let text = format!("pub fun {name}({}): List<{violation}> = {value}\n", header.join(", "));
    let check = crate::wrap::generated_fun(cx, s.file, def.span.range, &name, &text);
    if let Some(check) = check {
        cx.insert_item(s.file, name, Item::Func(check));
    }
    let refused = answers(cx, &def).then(|| {
        let ret = cx.hir.show(def.ret);
        let name = format!("__dovy_refused{}", f.0);
        let text = format!(
            "pub fun {name}(found: List<{violation}>): {ret} {{\n    let broken: Result<Unit, {errors}> = Err({errors}(found))\n    broken?\n    fail(\"\")\n}}\n"
        );
        let made = crate::wrap::generated_fun(cx, s.file, def.span.range, &name, &text)?;
        cx.insert_item(s.file, name, Item::Func(made));
        Some(made)
    });
    let made = cx.signatures.get_mut(&f).expect("read above");
    made.check = check;
    made.params = params;
    made.refused = refused.flatten();
}

/// Whether the errors of `def` are `ValidationErrors`, or made from them.
fn answers(cx: &mut Cx, def: &crate::FuncDef) -> bool {
    let Some((_, err)) = cx.hir.result_of(def.ret) else { return false };
    let Some(pkg) = cx.pkgs.names.iter().position(|n| n == "std.validation") else { return false };
    let Some(Item::Adt(errors)) = cx.pkgs.items[pkg].get("ValidationErrors").cloned() else { return false };
    let errors = cx.hir.self_ty(errors);
    if err == errors {
        return true;
    }
    let Some(Item::Trait(from)) = cx.prelude_item("From") else { return false };
    cx.hir.impl_of(err, from).is_some_and(|(_, args)| args == [errors])
}

/// The annotations of the parameter or result type written in `node`, and
/// those of the type arguments inside it, by place.
pub(crate) fn written(node: &SyntaxNode) -> Vec<(u32, Vec<SyntaxNode>)> {
    let own: Vec<SyntaxNode> = node.children().filter(|n| n.kind() == ANNOTATION).collect();
    let mut out = if own.is_empty() { Vec::new() } else { vec![(0, own)] };
    if let Some(ty) = crate::collect::written_type(node) {
        crate::annotations::places(&ty, 0, &mut out);
    }
    out
}
