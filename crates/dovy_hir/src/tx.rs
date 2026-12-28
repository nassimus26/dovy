// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Transactional` (chapter 24.6): the method marked keeps its body under
//! the name `__tx_<name>`, and its name gets a generated method that runs
//! that body through `Database.run`, on the class's `sql.Database` field.
//! Every call goes through the wrapper, from inside the class too, so
//! there is no self-call trap.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use crate::collect::{Cx, Member, Source, Vis, child, is_type_node, name_of, token};
use crate::{AdtId, Annotated};

/// The text of an annotation argument as written, or its default.
fn arg_text(cx: &Cx, f: Option<crate::FuncId>) -> Option<String> {
    match &cx.sources[f?.0 as usize] {
        Source::Default { expr, .. } => Some(expr.text().to_string()),
        _ => None,
    }
}

/// Whether a use of `@Transactional` runs its method in a transaction
/// whatever its caller does: `Supports`, `NotSupported` and `Never` do not.
pub(crate) fn has_transaction(cx: &Cx, u: &crate::AnnotationUse) -> bool {
    let ann = &cx.hir.annotation_defs[u.ann.0 as usize];
    let given =
        ann.params.iter().position(|p| p.name == "propagation").and_then(|k| arg_text(cx, u.args.get(k).copied()));
    !given.is_some_and(|p| ["Supports", "NotSupported", "Never"].contains(&p.trim().rsplit('.').next().unwrap_or("")))
}

pub(crate) fn transactional(cx: &mut Cx) {
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        let mut marked: Vec<(String, crate::FuncId)> = cx.members[a]
            .iter()
            .filter_map(|(n, m)| match m {
                Member::Method(f) if cx.hir.has_builtin(Annotated::Func(*f), "Transactional") => Some((n.clone(), *f)),
                _ => None,
            })
            .collect();
        marked.sort_by_key(|(_, f)| f.0);
        for (name, f) in marked {
            let span = cx.hir.funcs[f.0 as usize].span;
            if let Err(message) = wrap(cx, id, &name, f) {
                cx.error(span.file, span.range, format!("`@Transactional` on `{name}`: {message}"), None);
            }
        }
    }
    // Those of the type parameters of the methods made: the others are done.
    crate::collect::resolve_bounds(cx);
    // A function that is not a method has no database to run on.
    let free: Vec<crate::FuncId> = (0..cx.hir.funcs.len())
        .map(|i| crate::FuncId(i as u32))
        .filter(|f| matches!(cx.hir.funcs[f.0 as usize].kind, crate::FuncKind::Free))
        .filter(|f| cx.hir.has_builtin(Annotated::Func(*f), "Transactional"))
        .collect();
    for f in free {
        let span = cx.hir.funcs[f.0 as usize].span;
        cx.error(
            span.file,
            span.range,
            "`@Transactional` is for a method of a class with a `sql.Database` field, the database it runs on",
            None,
        );
    }
}

/// A method's signature as its file writes it, for the method made beside it
/// under the same name: the package of a type, the values given when an
/// argument is left out, `...` and the type parameters stay.
struct Signature {
    generics: String,
    params: String,
    ret: String,
    bounds: String,
    /// The type arguments and the arguments that give them on.
    given: String,
    args: String,
}

impl Signature {
    fn of(node: &SyntaxNode, inferred: impl FnOnce() -> String) -> Signature {
        let mut params = Vec::new();
        let mut args = Vec::new();
        let mut opaque = false;
        let list = child(node, PARAM_LIST);
        for p in list.iter().flat_map(|l| l.children()).filter(|n| n.kind() == PARAM) {
            // The annotations stay on the function that has the body.
            let from = p.children().filter(|n| n.kind() == ANNOTATION).map(|n| n.text_range().end()).max();
            let skip = from.map_or(0, |e| usize::from(e - p.text_range().start()));
            params.push(p.text().to_string()[skip..].trim().to_string());
            opaque |= p.descendants().any(|n| n.kind() == SOME_TYPE);
            let Some((name, _)) = name_of(&p) else { continue };
            args.push(if token(&p, DOT3).is_some() { format!("...{name}") } else { name });
        }
        let names: Vec<String> = child(node, TYPE_PARAMS)
            .iter()
            .flat_map(|l| l.children())
            .filter(|n| n.kind() == TYPE_PARAM)
            .filter_map(|n| name_of(&n).map(|n| n.0))
            .collect();
        // One on a type parameter of the class is in force already.
        let bounds: Vec<String> = child(node, WHERE_CLAUSE)
            .iter()
            .flat_map(|w| w.children())
            .filter(|p| p.kind() == WHERE_PRED && name_of(p).is_some_and(|(n, _)| names.contains(&n)))
            .map(|p| p.text().to_string().trim().to_string())
            .collect();
        Signature {
            generics: child(node, TYPE_PARAMS).map(|n| n.text().to_string()).unwrap_or_default(),
            params: params.join(", "),
            ret: child(node, RET_TYPE)
                .and_then(|r| r.children().find(|n| is_type_node(n.kind())))
                .map_or_else(inferred, |t| t.text().to_string()),
            bounds: if bounds.is_empty() { String::new() } else { format!(" where {}", bounds.join(", ")) },
            given: if names.is_empty() || opaque { String::new() } else { format!("<{}>", names.join(", ")) },
            args: args.join(", "),
        }
    }
}

fn wrap(cx: &mut Cx, id: AdtId, name: &str, f: crate::FuncId) -> Result<(), String> {
    let def = cx.hir.adts[id.0 as usize].clone();
    let db = def
        .fields
        .iter()
        .find(|fl| {
            let shown = cx.hir.show(fl.ty);
            shown == "Database" || shown.ends_with(".Database")
        })
        .map(|fl| fl.name.clone())
        .ok_or_else(|| format!("`{}` has no `sql.Database` field to run the transaction on", def.name))?;
    let func = cx.hir.funcs[f.0 as usize].clone();
    match cx.hir.result_of(func.ret) {
        Some((_, e)) if cx.hir.show(e) == "any Error" => {}
        Some(_) => return Err("a transaction's method returns `Result<T>`, whose errors include the database's".into()),
        None => return Err("a transaction's method returns a `Result`, which says whether to commit".into()),
    }
    let u = cx.hir.builtin_on(Annotated::Func(f), "Transactional").ok_or("no annotation")?;
    let ann = cx.hir.annotation_defs[u.ann.0 as usize].clone();
    let arg = |p: &str| ann.params.iter().position(|x| x.name == p).and_then(|k| arg_text(cx, u.args.get(k).copied()));
    let propagation = arg("propagation").unwrap_or_else(|| "Propagation.Required".into());
    let read_only = arg("readOnly").unwrap_or_else(|| "false".into());
    // `isolation` and `timeout` go to the runner only when they are given,
    // so that the text made names nothing the file may have hidden.
    let mut asked = String::new();
    if let Some(level) = arg("isolation").filter(|t| t.rsplit('.').next() != Some("Default")) {
        asked.push_str(&format!(", isolation = {level}"));
    }
    if let Some(limit) = arg("timeout").filter(|t| t != "null") {
        asked.push_str(&format!(", timeout = {limit}"));
    }
    if !asked.is_empty()
        && let Some(p) = ["Supports", "NotSupported", "Never"].iter().find(|p| propagation.ends_with(*p))
    {
        return Err(format!(
            "`isolation` and `timeout` are for a transaction, and `{p}` starts none; use `Required`, `Nested` or `Mandatory`"
        ));
    }
    // `@Retry` with it retries the whole transaction, a new one each time,
    // rather than the body again inside the failed one: the method runs
    // through `runRetrying`, and the annotation's own wrapping is dropped.
    let retry = cx
        .hir
        .annotations
        .iter()
        .position(|u| u.owner == Annotated::Func(f) && cx.hir.annotation_defs[u.ann.0 as usize].name == "Retry");
    let mut retrying = None;
    if let Some(k) = retry {
        let u = cx.hir.annotations[k].clone();
        let d = cx.hir.annotation_defs[u.ann.0 as usize].clone();
        let get = |p: &str, or: &str| {
            d.params
                .iter()
                .position(|x| x.name == p)
                .and_then(|i| arg_text(cx, u.args.get(i).copied()))
                .unwrap_or_else(|| or.into())
        };
        retrying = Some(format!(
            "{}, {}, {}, {}",
            get("times", "3"),
            get("delay", "200ms"),
            get("backoff", "2.0"),
            get("on", "[]")
        ));
        cx.hir.annotations.remove(k);
    }
    let Source::Fun { node, .. } = cx.sources[f.0 as usize].clone() else { return Err("not a method".into()) };
    if let Some(p) = func.params.iter().find(|p| p.inout) {
        return Err(format!(
            "`{}` is `inout`, and a rollback does not undo a change of the caller's variable; give the new value back in the result",
            p.name
        ));
    }
    let written = Signature::of(&node, || cx.hir.show(func.ret));
    // The body keeps its function under a name of its own.
    let inner = format!("__tx_{name}");
    let Some(m) = cx.members[id.0 as usize].remove(name) else { return Err("not a member".into()) };
    cx.members[id.0 as usize].insert(inner.clone(), m);
    cx.member_vis[id.0 as usize].insert(inner.clone(), Vis::Private);
    let runner = match &retrying {
        Some(r) => format!("runRetrying({propagation}, {read_only}, {r}{asked})"),
        None => format!("run({propagation}, {read_only}{asked})"),
    };
    let text = format!(
        "fun {name}{}({}): {}{} {{\n    return self.{db}.{runner} {{ {inner}{}({}) }}\n}}\n",
        written.generics, written.params, written.ret, written.bounds, written.given, written.args,
    );
    let span = func.span;
    if let Some(made) = crate::derive::add_member(cx, id, span.file, span.range, name, &text, false) {
        cx.reflect.carried.push((made, f));
    }
    Ok(())
}
