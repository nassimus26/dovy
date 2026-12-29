// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Controllers (chapter 24.5): a class marked `@Controller` gets a
//! generated `router()` method, and a generated `__route_<name>` method
//! for each route, which reads the method's parameters from the request,
//! calls it, and turns its result into a response, through the `web`
//! package.

use dovy_syntax::TextRange;

use crate::collect::{Cx, Item, Member, Source};
use crate::{AdtId, Annotated, FieldDef, FuncId, Param, Ty};

const VERBS: [(&str, &str); 5] =
    [("Get", "GET"), ("Post", "POST"), ("Put", "PUT"), ("Patch", "PATCH"), ("Delete", "DELETE")];

/// The text of a string argument of an annotation, read from its source.
pub(crate) fn string_arg(cx: &Cx, owner: Annotated, name: &str) -> Option<String> {
    let u = cx.hir.builtin_on(owner, name)?;
    let f = *u.args.first()?;
    match &cx.sources[f.0 as usize] {
        Source::Default { expr, .. } => {
            let t = expr.text().to_string();
            Some(t.trim_matches('"').to_string())
        }
        _ => None,
    }
}

pub(crate) fn default_text(cx: &Cx, f: Option<FuncId>) -> Option<String> {
    match &cx.sources[f?.0 as usize] {
        Source::Default { expr, .. } => Some(expr.text().to_string()),
        _ => None,
    }
}

/// The verb of the route `f` is, as its annotation and in HTTP.
pub(crate) fn verb(cx: &Cx, f: FuncId) -> Option<(&'static str, &'static str)> {
    VERBS.iter().find(|(v, _)| cx.hir.has_builtin(Annotated::Func(f), v)).copied()
}

pub(crate) fn controllers(cx: &mut Cx) {
    crate::security::misplaced(cx);
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        if !cx.hir.has_builtin(Annotated::Adt(id), "Controller") {
            continue;
        }
        let ctor = cx.hir.adts[a].ctor;
        let span = cx.hir.funcs[ctor.0 as usize].span;
        let (file, at) = (span.file, span.range);
        if let Err(message) = controller(cx, id, file, at) {
            let name = cx.hir.adts[a].name.clone();
            cx.error(file, at, format!("the controller `{name}`: {message}"), None);
        }
    }
}

pub(crate) fn alias(cx: &Cx, file: usize, package: &str) -> Option<String> {
    let pkg = cx.pkgs.names.iter().position(|n| n == package || n.strip_prefix("std.") == Some(package))?;
    let bind = cx.pkgs.imports[file]
        .iter()
        .find(|i| i.kind == crate::packages::ImportKind::Package && i.pkg == pkg)
        .map(|i| i.bind.clone())?;
    cx.pkgs.alias(file, &bind);
    Some(bind)
}

fn controller(cx: &mut Cx, id: AdtId, file: usize, at: TextRange) -> Result<(), String> {
    let web = alias(cx, file, "web").ok_or("import `web`, whose functions its generated code calls")?;
    if !cx.hir.adts[id.0 as usize].shared {
        return Err("a controller is a `shared class`, since every request's fiber uses it".into());
    }
    let prefix = string_arg(cx, Annotated::Adt(id), "Controller").unwrap_or_default();
    let mut methods: Vec<(String, FuncId)> = cx.members[id.0 as usize]
        .iter()
        .filter_map(|(n, m)| match m {
            Member::Method(f) => Some((n.clone(), *f)),
            _ => None,
        })
        .collect();
    methods.sort_by_key(|(_, f)| f.0);
    let checks = checks_of(cx, id, file, at, &methods)?;
    let secured = crate::security::secured(cx);
    let class_guard = if secured { crate::security::of_class(cx, id, file) } else { None };
    let mut routes: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut operations = Vec::new();
    for (name, f) in methods {
        let Some((verb, method)) = verb(cx, f) else { continue };
        let path = string_arg(cx, Annotated::Func(f), verb).unwrap_or_default();
        let mut pattern = format!("{}{}", prefix.trim_end_matches('/'), path);
        if pattern.is_empty() {
            pattern = "/".into();
        }
        if let Some((m, p, n, _)) = routes.iter().find(|(m, p, ..)| *m == method && *p == pattern) {
            return Err(format!("`{name}` and `{n}` both answer `{m} {p}`"));
        }
        // A route without a rule is reported, and left out.
        let guard = if secured {
            let Some(g) = crate::security::of_route(cx, &class_guard, file, &name, f) else { continue };
            Some(g)
        } else {
            None
        };
        let asks = crate::web_clauses::add(cx, id, file, at, &name, f);
        let text = match route(cx, &web, &name, f, &pattern, file, guard.as_ref(), (&checks, asks))? {
            Ok(text) => text,
            Err((range, message)) => {
                cx.error(file, range, message, None);
                continue;
            }
        };
        crate::derive::add_member(cx, id, file, at, &format!("__route_{name}"), &text, false);
        operations.push(operation(cx, &web, &name, f, &pattern, method, guard.as_ref()));
        let rules = if secured { crate::security::written(cx, id, Some(f)) } else { Vec::new() };
        let shown = cx.hir.funcs[f.0 as usize].name.clone();
        let (at, signed_in) = (pattern.clone(), false);
        cx.hir.ruled_routes.push(crate::RuledRoute {
            file,
            method: method.into(),
            pattern: at,
            name: shown,
            rules,
            signed_in,
        });
        routes.push((method.to_string(), pattern, name, guard.map(|g| g.rule)));
    }
    let class = cx.hir.adts[id.0 as usize].name.clone();
    let doc = format!(
        "/// The OpenAPI 3.1 document of this controller's routes (24.5).\npub fun openApi(): {web}.OpenApi {{\n    let doc = {web}.OpenApi(\"{class}\")\n{}    return doc\n}}\n",
        operations.concat()
    );
    crate::derive::add_member(cx, id, file, at, "openApi", &doc, false);
    // The same operations added to any document, for `dovy doc --openapi`,
    // which gathers every controller's into one.
    if cx.hir.adts[id.0 as usize].generics.is_empty() {
        let into = format!("pub fun __openApi(doc: {web}.OpenApi) {{\n{}}}\n", operations.concat());
        crate::derive::add_member(cx, id, file, at, "__openApi", &into, true);
    }
    let mut body = format!("pub fun router(): {web}.Router {{\n    return {web}.Router()");
    for (method, pattern, name, rule) in &routes {
        body.push_str(&match rule {
            Some(rule) => format!(
                "\n        .ruledRoute(\"{method}\", \"{pattern}\", {rule}.show()) {{ request -> __route_{name}(request) }}"
            ),
            None => {
                format!("\n        .route(\"{method}\", \"{pattern}\") {{ request -> __route_{name}(request) }}")
            }
        });
    }
    // The document is served too, unless a route of its own answers there.
    if !routes.iter().any(|(m, p, ..)| m == "GET" && p == "/openapi.json") {
        let answer = format!("{web}.openApiResponse(openApi())");
        let rules = if secured { crate::security::written(cx, id, None) } else { Vec::new() };
        cx.hir.ruled_routes.push(crate::RuledRoute {
            file,
            method: "GET".into(),
            pattern: "/openapi.json".into(),
            name: format!("{class}.openApi"),
            rules,
            signed_in: secured,
        });
        if secured {
            let rule = crate::security::of_document(cx, &class_guard, file).rule;
            let admit = crate::security::call(cx, file, "__admit");
            body.push_str(&format!(
                "\n        .ruledRoute(\"GET\", \"/openapi.json\", {rule}.show()) {{ request ->\n            match {admit}(request, {rule}) {{\n                Ok(_) -> {answer}\n                Err(r) -> r\n            }}\n        }}"
            ));
        } else {
            body.push_str(&format!("\n        .route(\"GET\", \"/openapi.json\") {{ request -> {answer} }}"));
        }
    }
    body.push_str("\n}\n");
    crate::derive::add_member(cx, id, file, at, "router", &body, false);
    Ok(())
}

/// The place in `Format` of what `@Produces` on the route `f` names.
fn produced(cx: &Cx, f: FuncId) -> Option<usize> {
    let written = string_arg(cx, Annotated::Func(f), "Produces")?;
    let name = crate::formats::last_name(&written);
    match cx.prelude_item("Format") {
        Some(Item::Adt(a)) => cx.hir.adts[a.0 as usize].variants.iter().position(|v| v.name == name),
        _ => None,
    }
}

/// What `@Produces` on the route `f` cannot be: a format that its result
/// does not derive.
fn unproduced(cx: &Cx, f: FuncId) -> Option<(TextRange, String)> {
    let used = cx.hir.builtin_on(Annotated::Func(f), "Produces")?;
    let format = crate::formats::last_name(&string_arg(cx, Annotated::Func(f), "Produces")?);
    let ret = cx.hir.funcs[f.0 as usize].ret;
    let mut ty = cx.hir.result_of(ret).map_or(ret, |(ok, _)| ok);
    loop {
        ty = match (cx.hir.inner(ty), cx.hir.adt_of(ty)) {
            (Some(inner), _) => inner,
            (None, Some((_, args))) if !args.is_empty() => args[args.len() - 1],
            _ => break,
        };
    }
    let shown = cx.hir.show(ty);
    if shown == "Response" || ty == Ty::Unit {
        return Some((
            used.span.range,
            "`@Produces` is for a route whose result is written for it, not a `Response` or nothing".into(),
        ));
    }
    let (adt, _) = cx.hir.adt_of(ty)?;
    let derived = cx.hir.derive_formats.iter().any(|(a, n)| *a == adt && *n == format);
    let written = format == "Json" || derived || cx.hir.text_forms.contains_key(&adt);
    let message = format!("the route answers in {format}, which `{shown}` does not name in its `@Derive`");
    (!written).then_some((used.span.range, message))
}

/// The statement adding route `name` to an OpenAPI document `doc`: its
/// parameters and body as `route` reads them, its responses as `respond`
/// and `failure` write them.
fn operation(
    cx: &Cx,
    web: &str,
    name: &str,
    f: FuncId,
    pattern: &str,
    method: &str,
    guard: Option<&crate::security::Guard>,
) -> String {
    let def = cx.hir.funcs[f.0 as usize].clone();
    let mut params = Vec::new();
    let mut body = "null".to_string();
    for (i, p) in def.params.iter().enumerate() {
        if guard.is_some() && crate::security::principal(cx, p.ty).is_some() {
            continue;
        }
        let owner = Annotated::Param(f, i);
        let ty = cx.hir.show(p.ty);
        let nullable = cx.hir.inner(p.ty).is_some();
        if cx.hir.has_builtin(owner, "Body") {
            body = format!("{web}.openApiBody<{ty}>(doc)");
        } else if cx.hir.has_builtin(owner, "Query") || cx.hir.has_builtin(owner, "RequestHeader") {
            let (ann, at) =
                if cx.hir.has_builtin(owner, "Query") { ("Query", "query") } else { ("RequestHeader", "header") };
            let key = string_arg(cx, owner, ann).filter(|s| !s.is_empty()).unwrap_or(p.name.clone());
            let required = p.default.is_none() && !nullable;
            params.push(format!("{web}.openApiParameter<{ty}>(doc, \"{key}\", \"{at}\", {required})"));
        } else {
            params.push(format!("{web}.openApiParameter<{ty}>(doc, \"{}\", \"path\", true)", p.name));
        }
    }
    let (ok, fallible) = match cx.hir.result_of(def.ret) {
        Some((ok, _)) => (ok, true),
        None => (def.ret, false),
    };
    let answer = |ty: String, status: &str| match produced(cx, f) {
        Some(k) => format!("{web}.openApiResponseAs<{ty}, {k}>(doc, {status})"),
        None => format!("{web}.openApiResponseOf<{ty}>(doc, {status})"),
    };
    let mut responses = Vec::new();
    let created = cx.hir.adt_of(ok).filter(|(a, args)| cx.hir.adts[a.0 as usize].name == "Created" && args.len() == 1);
    if let Some((_, args)) = created {
        responses.push(answer(cx.hir.show(args[0]), "\"201\", \"Created\""));
    } else if ok == Ty::Unit {
        responses.push(format!("{web}.openApiEmpty(\"204\", \"No content\")"));
    } else if let Some(inner) = cx.hir.inner(ok) {
        responses.push(answer(cx.hir.show(inner), "\"200\", \"OK\""));
        responses.push(format!("{web}.openApiEmpty(\"404\", \"Not found\")"));
    } else if cx.hir.show(ok) == "Response" {
        responses.push(format!("{web}.openApiEmpty(\"200\", \"A response the route writes itself\")"));
    } else {
        responses.push(answer(cx.hir.show(ok), "\"200\", \"OK\""));
    }
    if !def.params.is_empty() {
        responses.push(format!(
            "{web}.openApiEmpty(\"400\", \"A parameter or the body cannot be read, or breaks a constraint\")"
        ));
    }
    if guard.is_some_and(|g| !g.public) {
        responses.push(format!("{web}.openApiEmpty(\"401\", \"The caller has not signed in\")"));
        responses.push(format!("{web}.openApiEmpty(\"403\", \"The caller may not do this\")"));
    }
    if fallible {
        responses.push(format!("{web}.openApiEmpty(\"default\", \"An error, with its status and message\")"));
    }
    format!(
        "    doc.operation(\"{method}\", \"{pattern}\", \"{name}\", [{}], {body}, [{}])\n",
        params.join(", "),
        responses.join(", ")
    )
}

/// What starts the names of the fields holding a controller's checks.
pub(crate) const CHECKS: &str = "__checks_";

/// The `Check` trait of the `validation` package, when the program has it.
pub(crate) fn check_trait(cx: &Cx) -> Option<crate::TraitId> {
    let pkg = cx.pkgs.names.iter().position(|n| n == "std.validation")?;
    match cx.pkgs.items[pkg].get("Check").cloned() {
        Some(Item::Trait(t)) => Some(t),
        _ => None,
    }
}

/// Whether the component `adt` is a `Check` of values of type `of`.
pub(crate) fn checks_a(cx: &Cx, adt: AdtId, of: Ty) -> bool {
    check_trait(cx).is_some_and(|t| {
        cx.hir.adts[adt.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == t && i.trait_ref.args == [of])
    })
}

/// The types of the bodies of a controller's routes that a component of the
/// program checks (24.1). Each gives the class a hidden field and a last
/// parameter of its constructor, the checks to run: `wire` gives them
/// (`inject.rs`), and a controller made by hand has none.
fn checks_of(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    at: TextRange,
    methods: &[(String, FuncId)],
) -> Result<Vec<Ty>, String> {
    let mut out: Vec<Ty> = Vec::new();
    if check_trait(cx).is_none() {
        return Ok(out);
    }
    for (_, f) in methods {
        if verb(cx, *f).is_none() {
            continue;
        }
        for (i, p) in cx.hir.funcs[f.0 as usize].params.iter().enumerate() {
            let body = cx.hir.has_builtin(Annotated::Param(*f, i), "Body");
            let checked = (0..cx.hir.adts.len())
                .map(|a| AdtId(a as u32))
                .any(|a| cx.hir.has_builtin(Annotated::Adt(a), "Component") && checks_a(cx, a, p.ty));
            if body && checked && !out.contains(&p.ty) {
                out.push(p.ty);
            }
        }
    }
    if out.is_empty() {
        return Ok(out);
    }
    let extended = cx.hir.adts.iter().any(|d| d.parent.and_then(|p| cx.hir.adt_of(p)).is_some_and(|(p, _)| p == id));
    if extended {
        return Err(format!(
            "a class extends it, so it cannot run the `Check<{}>` components; put its routes in a class of their own",
            cx.hir.show(out[0])
        ));
    }
    let violation = crate::signatures::validation_call(cx, file, "Violation").unwrap_or_default();
    for (k, ty) in out.iter().enumerate() {
        let name = format!("__dovy_noChecks{}_{k}", id.0);
        let shown = cx.hir.show(*ty);
        let text = format!("pub fun {name}(): List<shared ({shown}) -> List<{violation}>> = []\n");
        let Some(none) = crate::wrap::generated_fun(cx, file, at, &name, &text) else { continue };
        cx.insert_item(file, name, Item::Func(none));
        let field = format!("{CHECKS}{k}");
        let ty = cx.hir.funcs[none.0 as usize].ret;
        let def = &mut cx.hir.adts[id.0 as usize];
        let ctor = def.ctor;
        let index = def.fields.len();
        def.fields.push(FieldDef {
            name: field.clone(),
            ty,
            mutable: false,
            weak: false,
            cond: None,
            parts: Default::default(),
        });
        cx.members[id.0 as usize].insert(field.clone(), Member::Field(index));
        cx.hir.funcs[ctor.0 as usize].params.push(Param {
            name: field,
            ty,
            default: Some(none),
            inout: false,
            lazy: false,
            variadic: false,
        });
    }
    Ok(out)
}

/// The function answering the route `name`: its text, or an error at a
/// place in the class (the inner one) or about the controller (the outer).
fn route(
    cx: &mut Cx,
    web: &str,
    name: &str,
    f: FuncId,
    pattern: &str,
    file: usize,
    guard: Option<&crate::security::Guard>,
    (checks, asks): (&[Ty], Option<(String, String)>),
) -> Result<Result<String, (TextRange, String)>, String> {
    if let Some(e) = unproduced(cx, f) {
        return Ok(Err(e));
    }
    let def = cx.hir.funcs[f.0 as usize].clone();
    let mut lines = Vec::new();
    // Who is calling comes before anything else of the request is read.
    if let Some(g) = guard {
        let admit = crate::security::call(cx, file, "__admit");
        lines.push(format!(
            "    let __caller = match {admit}(request, {}) {{\n        Ok(c) -> c\n        Err(r) -> return r\n    }}",
            g.rule
        ));
    }
    let mut args = Vec::new();
    for (i, p) in def.params.iter().enumerate() {
        let owner = Annotated::Param(f, i);
        let ty = cx.hir.show(p.ty);
        let local = format!("a_{}", p.name);
        if let Some(g) = guard
            && let Some(nullable) = crate::security::principal(cx, p.ty)
        {
            if nullable {
                lines.push(format!("    let {local} = __caller.principal"));
            } else if g.public {
                return Err(format!(
                    "`{name}` is public, so `{}` is null for a caller who has not signed in: make it a `Principal?`",
                    p.name
                ));
            } else {
                let signed = crate::security::call(cx, file, "__signedIn");
                lines.push(format!("    let {local} = {signed}(__caller)"));
            }
            args.push(local);
            continue;
        }
        let read = |source: String| -> String {
            format!(
                "    let {local}: {ty} = match {web}.param<{ty}>({source}, \"{}\", request) {{\n        Ok(v) -> v\n        Err(r) -> return r\n    }}",
                p.name
            )
        };
        if cx.hir.has_builtin(owner, "Body") {
            let group = cx.hir.builtin_on(owner, "Validated").map(|u| u.args.clone()).unwrap_or_default();
            let group = crate::wrap::args_text(cx, file, &group);
            lines.push(format!(
                "    let {local}: {ty} = match {web}.body<{ty}>(request{group}) {{\n        Ok(v) -> v\n        Err(r) -> return r\n    }}"
            ));
        } else if cx.hir.has_builtin(owner, "Query") || cx.hir.has_builtin(owner, "RequestHeader") {
            let (ann, getter) =
                if cx.hir.has_builtin(owner, "Query") { ("Query", "queryParam") } else { ("RequestHeader", "header") };
            let key = string_arg(cx, owner, ann).filter(|s| !s.is_empty()).unwrap_or(p.name.clone());
            match default_text(cx, p.default) {
                Some(d) => {
                    lines.push(format!("    let t_{} = request.{getter}(\"{key}\")", p.name));
                    lines.push(format!(
                        "    let {local}: {ty} = if t_{0} == null {{ {d} }} else {{ match {web}.param<{ty}>(t_{0}, \"{key}\", request) {{\n        Ok(v) -> v\n        Err(r) -> return r\n    }} }}",
                        p.name
                    ));
                }
                None => lines.push(read(format!("request.{getter}(\"{key}\")"))),
            }
        } else if pattern.contains(&format!("{{{}}}", p.name)) {
            lines.push(read(format!("request.param(\"{}\")", p.name)));
        } else {
            return Err(format!(
                "the parameter `{}` of `{name}` is not in the path `{pattern}`; mark it `@Query`, `@RequestHeader` or `@Body`",
                p.name
            ));
        }
        args.push(local);
    }
    let given = given(cx, f, file);
    let read = args.clone();
    if let Some(g) = &given {
        for i in &g.params {
            args[*i] = format!("__given.{}", def.params[*i].name);
        }
    }
    let called = asks.as_ref().map_or(name, |(_, through)| through);
    let call = format!("{called}({})", args.join(", "));
    let shown = cx.hir.show(cx.hir.result_of(def.ret).map_or(def.ret, |(ok, _)| ok));
    let produced = produced(cx, f);
    // The result `x`, in the format of `@Produces` or the one asked for.
    let respond = |x: &str, nullable: bool| match produced {
        Some(k) => {
            let ty = if nullable { shown.as_str() } else { shown.trim_end_matches('?') };
            format!("{web}.respondAs<{ty}, {k}>({x}, request)")
        }
        None => format!("{web}.respond({x}, request)"),
    };
    // What the parameters break is the caller's error, told as that of a body.
    let signed = cx.signatures.get(&f).filter(|s| s.check.is_some()).map(|s| {
        let read: Vec<&str> = s.params.iter().map(|i| read[*i].as_str()).collect();
        let call = format!("__dovy_checks{}({})", f.0, read.join(", "));
        let text = format!(
            "    let __broken = {call}\n    if __broken.count > 0 {{\n        return {web}.invalid(__broken, request)\n    }}"
        );
        (call, text)
    });
    // What breaks the condition of its type is told first (32.2), and what
    // meets it goes on as a field of that type.
    let broken = signed.as_ref().map(|(call, _)| call.as_str());
    let mut checked: Vec<String> = given.iter().map(|g| g.line(web, &read, broken)).collect();
    checked.extend(signed.map(|s| s.1));
    // Then its `requires`, which count on both.
    if let Some((asks, _)) = &asks {
        checked.push(format!(
            "    let __asked = {asks}({})\n    if __asked.count > 0 {{\n        return {web}.invalid(__asked, request)\n    }}",
            args.join(", ")
        ));
    }
    // Then what the `Check` components say of the body.
    for (i, p) in def.params.iter().enumerate() {
        if cx.hir.has_builtin(Annotated::Param(f, i), "Body")
            && let Some(k) = checks.iter().position(|t| *t == p.ty)
            && let Some(run) = crate::signatures::validation_call(cx, file, "__checkedBy")
        {
            checked.push(format!(
                "    let __refused{i} = {run}({}, {CHECKS}{k})\n    if __refused{i}.count > 0 {{\n        return {web}.invalid(__refused{i}, request)\n    }}",
                args[i]
            ));
        }
    }
    if guard.is_none() {
        lines.append(&mut checked);
    }
    if let Some(g) = guard {
        let returned = cx.hir.result_of(def.ret).map(|(ok, _)| ok);
        let ok = returned.unwrap_or(def.ret);
        let is_get = cx.hir.has_builtin(Annotated::Func(f), "Get");
        let allowed = match crate::security::allowed(cx, file, g, name, f, ok, is_get) {
            Ok(a) => a,
            Err(e) => return Ok(Err(e)),
        };
        lines.extend(allowed.before);
        lines.extend(checked);
        if let Some((local, owner)) = allowed.result {
            let (owns, refuse) =
                (crate::security::call(cx, file, "__owns"), crate::security::call(cx, file, "__refuse"));
            lines.push(match returned {
                Some(_) => format!(
                    "    let __found = match {call} {{\n        Ok(v) -> v\n        Err(e) -> return {web}.failure(e)\n    }}"
                ),
                None => format!("    let __found = {call}"),
            });
            let given = if cx.hir.inner(ok).is_some() {
                format!("__found ?? return {web}.Response.notFound()")
            } else {
                "__found".into()
            };
            lines.push(format!("    let {local} = {given}"));
            lines.push(format!(
                "    if not {owns}(__caller, {owner}) {{\n        return {refuse}(__caller, \"owner {owner}\")\n    }}\n    return {}",
                respond(&local, false)
            ));
            return Ok(Ok(route_text(web, name, &lines)));
        }
    }
    let tail = match cx.hir.result_of(def.ret) {
        Some((ok, _)) => {
            let ok_arm = if ok == Ty::Unit {
                format!("Ok(_) -> {web}.Response.empty()")
            } else {
                format!("Ok(v) -> {}", respond("v", true))
            };
            format!("    return match {call} {{\n        {ok_arm}\n        Err(e) -> {web}.failure(e)\n    }}")
        }
        None if def.ret == Ty::Unit => format!("    {call}\n    return {web}.Response.empty()"),
        None => format!("    return {}", respond(&call, true)),
    };
    lines.push(tail);
    Ok(Ok(route_text(web, name, &lines)))
}

/// The parameters of a route whose types have a condition: the item of
/// the type that holds them, whose constructor tests them.
struct Given {
    item: String,
    params: Vec<usize>,
}

impl Given {
    /// Reads them from `args`, or answers what they break, with what the
    /// constraints of the signature say, `signed`.
    fn line(&self, web: &str, args: &[String], signed: Option<&str>) -> String {
        let read: Vec<&str> = self.params.iter().map(|i| args[*i].as_str()).collect();
        let all = signed.map(|s| format!("            all.addAll({s})\n")).unwrap_or_default();
        format!(
            "    let __given = match {}.checked({}) {{\n        Ok(v) -> v\n        Err(e) -> {{\n            var all = e.violations\n{all}            return {web}.invalid(all, request)\n        }}\n    }}",
            self.item,
            read.join(", ")
        )
    }
}

/// The type with a field for each parameter of the route `f` whose type
/// has a condition.
fn given(cx: &mut Cx, f: FuncId, file: usize) -> Option<Given> {
    let def = cx.hir.funcs[f.0 as usize].clone();
    let params: Vec<usize> = (0..def.params.len()).filter(|i| !cx.hir.param_whole(f, *i).is_none()).collect();
    if params.is_empty() {
        return None;
    }
    let name = format!("{}.given", def.name);
    let item = format!("__dovy_given{}", f.0);
    let written: Vec<String> =
        params.iter().map(|i| format!("pub {}: {}", def.params[*i].name, cx.hir.show(def.params[*i].ty))).collect();
    let parse = dovy_syntax::parse(&format!("value {item}({})\n", written.join(", ")));
    let node = parse.tree().decls().next()?;
    let id = AdtId(cx.hir.adts.len() as u32);
    let mut fields = Vec::new();
    let mut members = std::collections::HashMap::new();
    for i in &params {
        let (p, whole) = (&def.params[*i], cx.hir.param_whole(f, *i));
        members.insert(p.name.clone(), Member::Field(fields.len()));
        fields.push(FieldDef {
            name: p.name.clone(),
            ty: p.ty,
            mutable: true,
            weak: false,
            cond: whole.own,
            parts: whole.without_own(),
        });
    }
    cx.hir.adts.push(crate::AdtDef {
        name: name.clone(),
        kind: crate::AdtKind::Value,
        fields,
        ctor: FuncId(u32::MAX),
        variants: Vec::new(),
        generics: Vec::new(),
        impls: Vec::new(),
        shared: false,
        trusted: false,
        confined: false,
        open: false,
        parent: None,
        inherited: 0,
    });
    cx.members.push(members);
    cx.member_vis.push(Default::default());
    cx.member_owner.push(Default::default());
    cx.adt_pkg.push(cx.pkgs.pkg_of(file));
    let ret = cx.hir.self_ty(id);
    let ctor = crate::FuncDef {
        name,
        kind: crate::FuncKind::Ctor { adt: id },
        params: params.iter().map(|i| Param { default: None, ..def.params[*i].clone() }).collect(),
        ret,
        body: None,
        span: def.span,
        generics: Vec::new(),
    };
    let ctor = cx.add_func(ctor, crate::collect::Source::Ctor { file, node }, crate::collect::RetState::Known);
    for (k, i) in params.iter().enumerate() {
        let whole = cx.hir.param_whole(f, *i);
        crate::collect::keep_param(cx, ctor, k, &whole);
    }
    cx.hir.adts[id.0 as usize].ctor = ctor;
    cx.hir.field_conds = true;
    cx.insert_item(file, item.clone(), Item::Adt(id));
    Some(Given { item, params })
}

fn route_text(web: &str, name: &str, lines: &[String]) -> String {
    format!("pub fun __route_{name}(request: {web}.Request): {web}.Response {{\n{}\n}}\n", lines.join("\n"))
}

// ------------------------------------------------------------- clients

/// The annotation `name` on `node`, written there or brought by a composed
/// one.
pub(crate) fn annotation_named(node: &dovy_syntax::SyntaxNode, name: &str) -> Option<dovy_syntax::SyntaxNode> {
    written_annotation(node, name).or_else(|| crate::brought::annotation(node, name).map(|(a, _)| a))
}

pub(crate) fn written_annotation(node: &dovy_syntax::SyntaxNode, name: &str) -> Option<dovy_syntax::SyntaxNode> {
    use dovy_syntax::SyntaxKind::*;
    node.children()
        .filter(|n| n.kind() == ANNOTATION)
        .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == name))
}

/// The string argument of an annotation node, if it has one.
pub(crate) fn annotation_string(a: &dovy_syntax::SyntaxNode) -> Option<String> {
    use dovy_syntax::SyntaxKind::*;
    let list = a.children().find(|n| n.kind() == ARG_LIST)?;
    let lit = list.descendants().find(|n| n.kind() == STRING_LIT)?;
    Some(lit.text().to_string().trim_matches('"').to_string())
}

/// `T` of a result type written `Result<T>` or `Result<T, E>`.
fn result_ok(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix("Result<")?.strip_suffix('>')?;
    let mut depth = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            ',' if depth == 0 => return Some(inner[..i].trim().to_string()),
            _ => {}
        }
    }
    Some(inner.trim().to_string())
}

/// The names in the text of a type.
fn names_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

/// The names of `files` that stand for a type with a condition (32.2): an
/// alias with a `where`, one of a type that names such an alias, and what an
/// import calls it.
fn conditional_names(files: &[dovy_syntax::Parse]) -> std::collections::HashSet<String> {
    use dovy_syntax::SyntaxKind::*;
    let mut found = std::collections::HashSet::new();
    // What each other name is made from.
    let mut others: Vec<(String, String)> = Vec::new();
    for decl in files.iter().flat_map(|p| p.tree().decls().collect::<Vec<_>>()) {
        if decl.kind() == TYPE_ALIAS {
            let Some(name) = decl.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
            if decl.children().any(|n| n.kind() == WHERE_CLAUSE) {
                found.insert(name);
            } else {
                others.push((name, decl.text().to_string()));
            }
        } else if decl.kind() == IMPORT {
            let text = decl.text().to_string();
            let words: Vec<&str> = names_in(&text).collect();
            let renamed = words.windows(3).filter(|w| w[1] == "as");
            others.extend(renamed.map(|w| (w[2].to_string(), w[0].to_string())));
        }
    }
    loop {
        let before = found.len();
        for (name, from) in &others {
            if names_in(from).any(|w| w != name && found.contains(w)) {
                found.insert(name.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// The class implementing each `@HttpClient` trait of `parse`, as text. An
/// answer whose type is one of `conditional`, or names one, is read as the
/// field of a value, since the decoder of a value tests its fields.
fn client_classes(parse: &dovy_syntax::Parse, conditional: &std::collections::HashSet<String>) -> String {
    use dovy_syntax::SyntaxKind::*;
    let mut out = String::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
        if annotation_named(&decl, "HttpClient").is_none() {
            continue;
        }
        let Some(name) = decl.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
        let mut methods = Vec::new();
        let body = decl.children().find(|n| n.kind() == BODY);
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
            let Some((ann, method)) = VERBS.iter().find_map(|(v, m)| annotation_named(&fun, v).map(|a| (a, *m))) else {
                continue;
            };
            let path = annotation_string(&ann).unwrap_or_default();
            let Some(fname) = fun.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
            let ret = fun.children().find(|n| n.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
            let ret = ret.trim().trim_start_matches(':').trim().to_string();
            let Some(ok) = result_ok(&ret) else { continue };
            let mut params = Vec::new();
            let mut query = Vec::new();
            let mut body_arg = "Bytes.empty()".to_string();
            let mut url = format!("\"${{base}}{path}\"");
            let list = fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children());
            for p in list.filter(|n| n.kind() == PARAM) {
                let Some(pname) = p.children().find(|n| n.kind() == NAME) else { continue };
                let start = usize::from(pname.text_range().start() - p.text_range().start());
                let ptext = p.text().to_string()[start..].to_string();
                let pname = pname.text().to_string();
                let nullable = ptext.split('=').next().unwrap_or("").trim_end().ends_with('?');
                params.push(ptext);
                if let Some(q) = annotation_named(&p, "Query") {
                    let key = annotation_string(&q).filter(|k| !k.is_empty()).unwrap_or(pname.clone());
                    let add = format!("query.add(\"{key}=\" + web.segment(\"${{{pname}}}\"))");
                    query.push(if nullable { format!("if {pname} != null {{ {add} }}") } else { add });
                } else if annotation_named(&p, "Body").is_some() {
                    body_arg = format!("web.jsonBody({pname})");
                } else {
                    url = url.replace(&format!("{{{pname}}}"), &format!("${{web.segment(\"${{{pname}}}\")}}"));
                }
            }
            let queries: String = query.iter().map(|q| format!("        {q}\n")).collect();
            let sent = format!("(\"{method}\", {url}, query, {body_arg}, headers)?");
            let given = if names_in(&ok).any(|w| conditional.contains(w)) {
                let answer = format!("__Answer_{name}_{fname}");
                out.push_str(&format!("\nvalue {answer}(pub __answer: {ok})\n"));
                format!("(web.answered<{answer}>{sent}).__answer")
            } else {
                format!("web.call<{ok}>{sent}")
            };
            methods.push(format!(
                "    pub fun {fname}({}): {ret} {{\n        var query: List<String> = []\n{queries}        return Ok({given})\n    }}\n",
                params.join(", ")
            ));
        }
        out.push_str(&format!(
            "\n// Generated for `@HttpClient` on `{name}` (chapter 24.5).\npub class {name}Client(pub base: String, pub headers: web.Headers = web.Headers()) : {name} {{\n{}}}\n",
            methods.join("\n")
        ));
    }
    out
}

/// The literal string argument of an annotation node, as written, quotes
/// and raw marker included.
fn annotation_literal(a: &dovy_syntax::SyntaxNode) -> Option<String> {
    use dovy_syntax::SyntaxKind::*;
    let list = a.children().find(|n| n.kind() == ARG_LIST)?;
    let lit = list.descendants().find(|n| n.kind() == STRING_LIT)?;
    Some(lit.text().to_string())
}

/// The class implementing each `@GraphQLClient` trait of `parse`, and the
/// constants that check its operations against the schema while the
/// program is compiled (24.5), as text.
fn graphql_client_classes(parse: &dovy_syntax::Parse) -> String {
    use dovy_syntax::SyntaxKind::*;
    let mut out = String::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
        let Some(client) = annotation_named(&decl, "GraphQLClient") else { continue };
        let schema = annotation_string(&client).unwrap_or_default();
        let Some(name) = decl.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
        let mut methods = Vec::new();
        let mut checks = String::new();
        let body = decl.children().find(|n| n.kind() == BODY);
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
            let Some(query) = annotation_named(&fun, "Operation").and_then(|a| annotation_literal(&a)) else {
                continue;
            };
            let Some(fname) = fun.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
            let ret = fun.children().find(|n| n.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
            let ret = ret.trim().trim_start_matches(':').trim().to_string();
            let Some(ok) = result_ok(&ret) else { continue };
            let mut params = Vec::new();
            let mut names = Vec::new();
            let mut vars = Vec::new();
            let list = fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children());
            for p in list.filter(|n| n.kind() == PARAM) {
                let Some(pname) = p.children().find(|n| n.kind() == NAME) else { continue };
                let start = usize::from(pname.text_range().start() - p.text_range().start());
                params.push(p.text().to_string()[start..].to_string());
                let pname = pname.text().to_string();
                vars.push(format!("graphql.variable(\"{pname}\", {pname})"));
                names.push(format!("\"{pname}\""));
            }
            methods.push(format!(
                "    pub fun {fname}({}): {ret} {{\n        return Ok(graphql.call<{ok}>(url, {query}, [{}], headers)?)\n    }}\n",
                params.join(", "),
                vars.join(", ")
            ));
            checks.push_str(&format!(
                "\nconst __gql_{name}_{fname}: Bool = graphql.checkOperation<{ok}>(embed(\"{schema}\"), {query}, [{}])\n",
                names.join(", ")
            ));
        }
        out.push_str(&format!(
            "\n// Generated for `@GraphQLClient` on `{name}` (chapter 24.5).\npub class {name}Client(pub url: String, pub headers: Map<String, String> = [:]) : {name} {{\n{}}}\n{checks}",
            methods.join("\n")
        ));
    }
    out
}

/// The errors found while generating classes: the file, where, and what.
pub(crate) type GenErrors = Vec<(usize, TextRange, String)>;

/// The members a trait gets from its parent, by file and trait name, as a
/// parsed trait.
pub(crate) type Inherited = std::collections::HashMap<(usize, String), dovy_syntax::Parse>;

/// The files with the classes generated for `@HttpClient` and
/// `@Repository` traits (24.6) added at their end, or None when no file
/// has one, and the errors found in those traits.
pub(crate) fn with_generated(files: &[dovy_syntax::Parse]) -> (Option<Vec<dovy_syntax::Parse>>, GenErrors, Inherited) {
    let mut errors = Vec::new();
    let mut inherited = Inherited::new();
    let wanted = |p: &dovy_syntax::Parse| {
        let t = p.text();
        t.contains("@HttpClient")
            || t.contains("@Repository")
            || t.contains("@GraphQLClient")
            || t.contains("@Replicated")
            || t.contains("@Published")
            || t.contains("@Mapper")
            || t.contains("@ScriptApi")
            || t.contains("@PluginInterface")
    };
    if !files.iter().any(wanted) {
        return (None, errors, inherited);
    }
    if files.iter().any(|p| p.text().contains("@Repository")) {
        errors.extend(crate::repo::loaded_checks(files));
    }
    let clients = files.iter().any(|p| p.text().contains("@HttpClient"));
    let conditional = if clients { conditional_names(files) } else { Default::default() };
    let out = files
        .iter()
        .enumerate()
        .map(|(file, p)| {
            if !wanted(p) {
                return p.clone();
            }
            let mut found = Vec::new();
            let repos = crate::repo::repository_classes(p, files, &mut found);
            for (name, text) in repos.inherited {
                inherited.insert((file, name), dovy_syntax::parse(&text));
            }
            let replicated = crate::replicated::replication_functions(p, files, &mut found);
            let mappers = crate::mapper::mapper_classes(p, files, &mut found);
            let extra = client_classes(p, &conditional)
                + &graphql_client_classes(p)
                + &repos.classes
                + &replicated
                + &mappers
                + &crate::scriptapi::script_generated(p);
            errors.extend(found.into_iter().map(|(r, m)| (file, r, m)));
            if extra.is_empty() {
                return p.clone();
            }
            p.edited(&[], &extra)
        })
        .collect();
    (Some(out), errors, inherited)
}
