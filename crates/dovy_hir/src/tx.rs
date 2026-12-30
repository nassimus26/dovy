// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Transactional` (chapter 24.6): the method marked keeps its body under
//! the name `__tx_<name>`, and its name gets a generated method that runs
//! that body through `Database.run`, on the class's `sql.Database` field.
//! Every call goes through the wrapper, from inside the class too, so
//! there is no self-call trap.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use crate::collect::{AdtSyntax, Cx, Member, Source, Vis, child, is_type_node, name_of, token};
use crate::{AdtId, Annotated, FuncId, FuncKind};

/// The text of an annotation argument as written, or its default.
fn arg_text(cx: &Cx, f: Option<FuncId>) -> Option<String> {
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

pub(crate) fn transactional(cx: &mut Cx, adts: &[AdtSyntax]) {
    let mut any = false;
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        let mut marked: Vec<(String, FuncId)> = cx.members[a]
            .iter()
            .filter_map(|(n, m)| match m {
                // One it has from its superclass is made there.
                Member::Method(f)
                    if matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { .. })
                        && cx.hir.has_builtin(Annotated::Func(*f), "Transactional")
                        && !from_superclass(cx, id, n, *f) =>
                {
                    Some((n.clone(), *f))
                }
                _ => None,
            })
            .collect();
        marked.sort_by_key(|(_, f)| f.0);
        for (name, f) in marked {
            any = true;
            let span = cx.hir.funcs[f.0 as usize].span;
            if let Err(message) = wrap(cx, id, &name, f) {
                cx.error(span.file, span.range, format!("`@Transactional` on `{name}`: {message}"), None);
            }
        }
    }
    // The method tables of the classes, with the methods made.
    if any {
        crate::inherit::tables(cx, adts);
        unmarked_overrides(cx);
    }
    // Those of the type parameters of the methods made: the others are done.
    crate::collect::resolve_bounds(cx);
    // A function that is not a method has no database to run on.
    let free: Vec<FuncId> = (0..cx.hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .filter(|f| !matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { .. }))
        .filter(|f| cx.hir.has_builtin(Annotated::Func(*f), "Transactional"))
        .collect();
    for f in free {
        let span = cx.hir.funcs[f.0 as usize].span;
        // Its default runs on whatever the class has, which it cannot name.
        let of_trait = matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Trait { .. });
        cx.error(
            span.file,
            span.range,
            "`@Transactional` is for a method of a class with a `sql.Database` field, the database it runs on",
            of_trait.then(|| "write it on the method of the class that implements the trait".into()),
        );
    }
}

/// An `override` of a method that runs in a transaction, with no
/// `@Transactional` of its own: it has none, which a reader of the
/// superclass would not expect.
fn unmarked_overrides(cx: &mut Cx) {
    let mut found: Vec<(FuncId, FuncId)> = Vec::new();
    for (made, body) in &cx.reflect.carried {
        let starts = cx.hir.builtin_on(Annotated::Func(*body), "Transactional").is_some_and(|u| has_transaction(cx, u));
        if starts {
            found.extend(cx.hir.overrides.iter().filter(|(_, of)| *of == made).map(|(g, _)| (*g, *made)));
        }
    }
    found.retain(|(g, _)| {
        !cx.reflect.carried.iter().any(|(made, _)| made == g)
            && !cx.hir.has_builtin(Annotated::Func(*g), "Transactional")
    });
    found.sort_by_key(|(g, _)| g.0);
    for (g, of) in found {
        let span = cx.hir.funcs[g.0 as usize].span;
        let (name, theirs) = (&cx.hir.funcs[g.0 as usize].name, &cx.hir.funcs[of.0 as usize].name);
        cx.hir.warnings.push(crate::Diagnostic {
            file: span.file,
            range: span.range,
            message: format!("`{name}` has no transaction, and `{theirs}`, which it replaces, has one"),
            help: Some(
                "mark it `@Transactional`, or `@Transactional(propagation = Propagation.Supports)` to start none"
                    .into(),
            ),
        });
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

fn parent_of(cx: &Cx, id: AdtId) -> Option<AdtId> {
    cx.hir.adts[id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0)
}

/// Whether the member `name` of `id`, the method `f`, is its superclass's.
fn from_superclass(cx: &Cx, id: AdtId, name: &str, f: FuncId) -> bool {
    parent_of(cx, id).is_some_and(|p| matches!(cx.members[p.0 as usize].get(name), Some(Member::Method(g)) if *g == f))
}

/// Whether `f` is the method made to run a `@Transactional` body of `id`: it
/// reads the class's database also when a superclass keeps it private.
pub(crate) fn runs_transaction(cx: &Cx, id: AdtId, f: FuncId) -> bool {
    let name = cx.hir.funcs[f.0 as usize].name.rsplit('.').next().unwrap_or_default();
    matches!(cx.sources[f.0 as usize], Source::Generated { .. })
        && cx.members[id.0 as usize].contains_key(&format!("__tx_{name}"))
}

/// The method `made` takes the place of the body `f` of `id` wherever a call
/// finds a method by more than its name: in the traits the class implements,
/// in its subclasses, and among what a subclass may replace. The body stays
/// out of the last: a subclass's method runs in its own transaction.
fn stand_in(cx: &mut Cx, id: AdtId, name: &str, f: FuncId, made: FuncId) {
    let below: Vec<bool> = (0..cx.hir.adts.len())
        .map(|a| {
            let mut at = Some(AdtId(a as u32));
            while let Some(x) = at.filter(|x| *x != id) {
                at = parent_of(cx, x);
            }
            at.is_some()
        })
        .collect();
    for a in (0..cx.hir.adts.len()).filter(|a| below[*a]) {
        for g in cx.hir.adts[a].impls.iter_mut().flat_map(|i| &mut i.funcs) {
            if *g == f {
                *g = made;
            }
        }
        if let Some(Member::Method(g)) = cx.members[a].get_mut(name)
            && *g == f
        {
            *g = made;
        }
    }
    let theirs: Vec<FuncId> = cx.hir.overrides.iter().filter(|(_, of)| **of == f).map(|(g, _)| *g).collect();
    for g in theirs {
        cx.hir.overrides.insert(g, made);
    }
    if let Some(of) = cx.hir.overrides.remove(&f) {
        cx.hir.overrides.insert(made, of);
    }
    if cx.hir.virtuals.remove(&f) {
        cx.hir.virtuals.insert(made);
    }
}

fn wrap(cx: &mut Cx, id: AdtId, name: &str, f: FuncId) -> Result<(), String> {
    let def = cx.hir.adts[id.0 as usize].clone();
    let databases = || {
        def.fields.iter().filter(|fl| {
            let shown = cx.hir.show(fl.ty);
            shown == "Database" || shown.ends_with(".Database")
        })
    };
    // One that a superclass keeps to itself comes last: its methods run on
    // it, but the class would not know it.
    let hidden = |name: &str| {
        cx.member_vis[id.0 as usize].get(name) == Some(&Vis::Private)
            && cx.member_owner[id.0 as usize].get(name).is_some_and(|o| *o != id)
    };
    let db = databases()
        .find(|fl| !hidden(&fl.name))
        .or_else(|| databases().next())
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
    // `isolation`, `timeout` and `delivery` go to the runner only when given,
    // so that the text made names nothing the file may have hidden.
    let mut asked = String::new();
    if let Some(level) = arg("isolation").filter(|t| t.rsplit('.').next() != Some("Default")) {
        asked.push_str(&format!(", isolation = {level}"));
    }
    if let Some(limit) = arg("timeout").filter(|t| t != "null") {
        asked.push_str(&format!(", timeout = {limit}"));
    }
    let delivery = arg("delivery").filter(|t| t.rsplit('.').next() != Some("Default"));
    if (!asked.is_empty() || delivery.is_some())
        && let Some(p) = ["Supports", "NotSupported", "Never"].iter().find(|p| propagation.ends_with(*p))
    {
        return Err(format!(
            "`isolation`, `timeout` and `delivery` are for a transaction, and `{p}` starts none; use `Required`, `Nested` or `Mandatory`"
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
    let runner = match (&retrying, &delivery) {
        (r, Some(when)) => {
            let r = r.as_deref().unwrap_or("1, 0ms, 1.0, []");
            format!("runDelivering({propagation}, {read_only}, {when}, {r}{asked})")
        }
        (Some(r), None) => format!("runRetrying({propagation}, {read_only}, {r}{asked})"),
        (None, None) => format!("run({propagation}, {read_only}{asked})"),
    };
    let text = format!(
        "fun {name}{}({}): {}{} {{\n    return self.{db}.{runner} {{ {inner}{}({}) }}\n}}\n",
        written.generics, written.params, written.ret, written.bounds, written.given, written.args,
    );
    let span = func.span;
    if let Some(made) = crate::derive::add_member(cx, id, span.file, span.range, name, &text, false) {
        cx.reflect.carried.push((made, f));
        // What its callers meet and are given (32.6): a broken `requires`
        // is found before the transaction begins, and a broken `ensures` in
        // the body, where it undoes it.
        if let Some(all) = cx.hir.contracts.get(&f).cloned() {
            cx.hir.contracts.insert(made, all);
        }
        stand_in(cx, id, name, f, made);
    }
    Ok(())
}
