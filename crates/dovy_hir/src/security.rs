// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Who may call a controller's routes (chapter 24.12): the `@Auth`,
//! `@Allow` and `@Public` of the `security` package, read here and checked
//! by the code generated for each route (`web`). In a program that imports
//! `security`, a route that has none of them, on itself or on its class,
//! is an error: a new route is never open by accident.

use dovy_syntax::TextRange;

use crate::collect::{Cx, Item, Source};
use crate::{AdtId, Annotated, AnnotationUse, FuncId, FuncKind, Ty};

/// The annotations that say who may call a route.
const RULES: &str = "write `@Auth`, `@Allow(...)` or `@Public` on it, or `@Auth` or `@Public` on its class";

/// Who may call a route, as the generated code writes it.
#[derive(Clone)]
pub(crate) struct Guard {
    pub public: bool,
    /// An expression of type `security.Rule`.
    pub rule: String,
    pub allow: Option<AnnotationUse>,
}

/// The `security` package of the standard library, when the program
/// imports it.
fn package(cx: &Cx) -> Option<usize> {
    cx.pkgs.names.iter().position(|n| is_security(n))
}

fn is_security(name: &str) -> bool {
    name == "std.security" || name.ends_with(".std.security")
}

/// Whether a file of the program, not of the standard library, imports
/// `security` or a package under it.
pub(crate) fn secured(cx: &Cx) -> bool {
    let std = |name: &str| name.starts_with("std.") || name.contains(".std.");
    cx.pkgs.imports.iter().enumerate().any(|(file, imports)| {
        !std(&cx.pkgs.names[cx.pkgs.pkg_of(file)])
            && imports.iter().any(|i| {
                cx.pkgs
                    .names
                    .get(i.pkg)
                    .is_some_and(|n| is_security(n) || n.starts_with("std.security.") || n.contains(".std.security."))
            })
    })
}

/// The use of the `security` annotation `name` on `owner`.
fn used(cx: &Cx, owner: Annotated, name: &str) -> Option<AnnotationUse> {
    cx.hir.annotations_on(owner).find(|u| named(cx, u) == Some(name)).cloned()
}

/// The name of an annotation the `security` package declares.
fn named<'a>(cx: &'a Cx, u: &AnnotationUse) -> Option<&'a str> {
    let def = &cx.hir.annotation_defs[u.ann.0 as usize];
    is_security(&cx.pkgs.names[cx.pkgs.pkg_of(def.span.file)]).then_some(def.name.as_str())
}

/// Whether a method marked `@Public` opts out of its type's use `u`, which
/// is an `@Auth`.
pub(crate) fn opts_out(cx: &Cx, f: FuncId, u: &AnnotationUse) -> bool {
    named(cx, u) == Some("Auth") && used(cx, Annotated::Func(f), "Public").is_some()
}

/// `name` of the `security` package, under a name only generated code of
/// `file` uses.
pub(crate) fn call(cx: &mut Cx, file: usize, name: &str) -> String {
    let bound = format!("__dovy_security{name}");
    if let Some(item) = package(cx).and_then(|p| cx.pkgs.items[p].get(name).cloned()) {
        cx.insert_item(file, bound.clone(), item);
    }
    bound
}

fn auth_rule(cx: &mut Cx, file: usize, args: &[FuncId]) -> String {
    let args = crate::wrap::args_text(cx, file, args);
    format!("{}({})", call(cx, file, "__authRule"), args.strip_prefix(", ").unwrap_or(&args))
}

fn signed_in(cx: &mut Cx, file: usize) -> String {
    format!("{}(null, null, null)", call(cx, file, "__authRule"))
}

/// The rule of the controller itself, for its routes that say nothing and
/// for its OpenAPI document: null when the class says nothing.
pub(crate) fn of_class(cx: &mut Cx, id: AdtId, file: usize) -> Option<Guard> {
    let owner = Annotated::Adt(id);
    let (auth, public) = (used(cx, owner, "Auth"), used(cx, owner, "Public"));
    if let Some(a) = &auth {
        if public.is_some() {
            cx.error(a.span.file, a.span.range, "a controller cannot be both `@Auth` and `@Public`", None);
        }
        let choice = cx.type_wraps.get(&(Annotated::Adt(id), a.ann)).cloned().unwrap_or_default();
        if choice.only.is_some() || !choice.except.is_empty() {
            cx.error(
                a.span.file,
                a.span.range,
                "`only` and `except` do not choose the routes of a controller",
                Some("write `@Public`, or an `@Auth` of its own, on each route that differs".into()),
            );
        }
        return Some(Guard { public: false, rule: auth_rule(cx, file, &a.args), allow: None });
    }
    public?;
    Some(Guard { public: true, rule: format!("{}()", call(cx, file, "__publicRule")), allow: None })
}

/// The rule of a controller's OpenAPI document: its class's, or any caller
/// who has signed in.
pub(crate) fn of_document(cx: &mut Cx, class: &Option<Guard>, file: usize) -> Guard {
    match class {
        Some(g) => g.clone(),
        None => Guard { public: false, rule: signed_in(cx, file), allow: None },
    }
}

/// The rule of the route `f`, or None once the error is reported.
pub(crate) fn of_route(cx: &mut Cx, class: &Option<Guard>, file: usize, name: &str, f: FuncId) -> Option<Guard> {
    let owner = Annotated::Func(f);
    let (auth, public, allow) = (used(cx, owner, "Auth"), used(cx, owner, "Public"), used(cx, owner, "Allow"));
    if let Some(p) = public {
        if auth.is_some() || allow.is_some() {
            let other = if auth.is_some() { "Auth" } else { "Allow" };
            cx.error(p.span.file, p.span.range, format!("`{name}` cannot be both `@Public` and `@{other}`"), None);
            return None;
        }
        return Some(Guard { public: true, rule: format!("{}()", call(cx, file, "__publicRule")), allow: None });
    }
    let rule = match (&auth, class) {
        (Some(a), _) => auth_rule(cx, file, &a.args),
        (None, Some(g)) if !g.public || allow.is_none() => {
            return Some(Guard { allow, ..g.clone() });
        }
        (None, _) if allow.is_some() => signed_in(cx, file),
        (None, _) => {
            let span = cx.hir.funcs[f.0 as usize].span;
            cx.error(
                span.file,
                span.range,
                format!("the route `{name}` does not say who may call it, in a program that imports `security`"),
                Some(RULES.into()),
            );
            return None;
        }
    };
    Some(Guard { public: false, rule, allow })
}

/// Where the annotations are that say who may call the route `f` of the
/// class `id`, or its OpenAPI document when `f` is None, and whether each is
/// on the class: as `of_route` chooses them.
pub(crate) fn written(cx: &Cx, id: AdtId, f: Option<FuncId>) -> Vec<(crate::Span, bool)> {
    let class = |allowed: bool| {
        let owner = Annotated::Adt(id);
        used(cx, owner, "Auth")
            .or_else(|| used(cx, owner, "Public").filter(|_| !allowed))
            .map(|u| (u.span, true))
            .into_iter()
            .collect::<Vec<_>>()
    };
    let Some(f) = f else { return class(false) };
    let own = |name: &str| used(cx, Annotated::Func(f), name).map(|u| (u.span, false));
    let allow = own("Allow");
    let mut out = match own("Public").or_else(|| own("Auth")) {
        Some(u) => vec![u],
        None => class(allow.is_some()),
    };
    out.extend(allow);
    out
}

/// `@Allow` anywhere but on a controller's route would check nothing.
pub(crate) fn misplaced(cx: &mut Cx) {
    let mut wrong = Vec::new();
    for u in &cx.hir.annotations {
        if named(cx, u) != Some("Allow") {
            continue;
        }
        let route = match u.owner {
            Annotated::Func(f) => match cx.hir.funcs[f.0 as usize].kind {
                FuncKind::Method { adt, .. } => {
                    cx.hir.has_builtin(Annotated::Adt(adt), "Controller") && crate::web::verb(cx, f).is_some()
                }
                _ => false,
            },
            _ => false,
        };
        if !route {
            wrong.push(u.span);
        }
    }
    for span in wrong {
        cx.error(
            span.file,
            span.range,
            "`@Allow` is for the routes of a `@Controller`: nothing would check it here",
            Some("check it in the function, or put `@Auth` on it".into()),
        );
    }
}

/// Whether `ty` is `security.Principal`, and whether it may be null.
pub(crate) fn principal(cx: &Cx, ty: Ty) -> Option<bool> {
    let Some(Item::Adt(id)) = package(cx).and_then(|p| cx.pkgs.items[p].get("Principal")) else { return None };
    let (ty, nullable) = match cx.hir.inner(ty) {
        Some(t) => (t, true),
        None => (ty, false),
    };
    cx.hir.adt_of(ty).is_some_and(|(a, _)| a == *id).then_some(nullable)
}

/// What `@Allow` adds to a route: the checks made before the method runs,
/// and the one made on what it returns.
#[derive(Default)]
pub(crate) struct Allowed {
    pub before: Vec<String>,
    /// The name the result gets, and the owner's id in it.
    pub result: Option<(String, String)>,
}

/// The text of a string argument written as a plain literal.
fn literal(cx: &Cx, f: FuncId) -> Option<String> {
    let Source::Default { expr, .. } = &cx.sources[f.0 as usize] else { return None };
    let text = expr.text().to_string();
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains(['"', '$', '\\'])).then(|| inner.to_string())
}

/// Read `@Allow` on the route `name`, whose parameters are bound to
/// `a_<parameter>`.
pub(crate) fn allowed(
    cx: &mut Cx,
    file: usize,
    guard: &Guard,
    name: &str,
    f: FuncId,
    ok: Ty,
    is_get: bool,
) -> Result<Allowed, (TextRange, String)> {
    let mut out = Allowed::default();
    let Some(u) = &guard.allow else { return Ok(out) };
    let at = u.span.range;
    let err = |m: String| Err((at, m));
    let (Some(owner), Some(rule)) = (literal(cx, u.args[0]), literal(cx, u.args[1])) else {
        return err("the arguments of `@Allow` are plain string literals".into());
    };
    if owner.is_empty() && rule.is_empty() {
        return err("`@Allow` needs `owner = \"...\"` or `rule = \"...\"`".into());
    }
    let params = cx.hir.funcs[f.0 as usize].params.clone();
    let refuse = call(cx, file, "__refuse");
    if !owner.is_empty() {
        let word = |s: &str| {
            s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
                && s.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        let segments: Vec<&str> = owner.split('.').collect();
        if !segments.iter().all(|s| word(s.strip_suffix('?').unwrap_or(s))) {
            return err(format!("`{owner}` is not a name and its fields, such as `order.customerId`"));
        }
        let first = segments[0].strip_suffix('?').unwrap_or(segments[0]);
        let owns = call(cx, file, "__owns");
        if params.iter().any(|p| p.name == first) {
            out.before.push(format!(
                "    if not {owns}(__caller, a_{owner}) {{\n        return {refuse}(__caller, \"owner {owner}\")\n    }}"
            ));
        } else {
            let shown = cx.hir.show(cx.hir.inner(ok).unwrap_or(ok));
            let mut letters = shown.chars();
            let result: String = letters.next().map(|c| c.to_lowercase().chain(letters).collect()).unwrap_or_default();
            if result != first {
                let returned = if word(&result) { format!(", nor `{result}`, what it returns") } else { String::new() };
                return err(format!("`{first}` is not a parameter of `{name}`{returned}"));
            }
            if !is_get {
                return err(format!(
                    "`{name}` would have run before the owner of what it returns is known: name one of its parameters, or check it with `rule`"
                ));
            }
            out.result = Some((first.to_string(), owner.clone()));
        }
    }
    if !rule.is_empty() {
        let Some(Item::Func(r)) = cx.item(file, &rule, at) else {
            return err(format!("there is no function `{rule}` here"));
        };
        let mut args = Vec::new();
        for (i, p) in cx.hir.funcs[r.0 as usize].params.clone().iter().enumerate() {
            if principal(cx, p.ty) == Some(false) {
                args.push(format!("{}(__caller)", call(cx, file, "__signedIn")));
            } else if params.iter().any(|q| q.name == p.name) {
                args.push(format!("a_{}", p.name));
            } else {
                return err(format!(
                    "parameter {} of `{rule}`, `{}`, is neither a `Principal` nor a parameter of `{name}`",
                    i + 1,
                    p.name
                ));
            }
        }
        out.before.push(format!(
            "    if not {rule}({}) {{\n        return {refuse}(__caller, \"rule {rule}\")\n    }}",
            args.join(", ")
        ));
    }
    Ok(out)
}
