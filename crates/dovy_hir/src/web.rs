// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Controllers (chapter 24.5): a class marked `@Controller` gets a
//! generated `router()` method, and a generated `__route_<name>` method
//! for each route, which reads the method's parameters from the request,
//! calls it, and turns its result into a response, through the `web`
//! package.

use dovy_syntax::TextRange;

use crate::collect::{Cx, Member, Source};
use crate::{AdtId, Annotated, FuncId, Ty};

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
        let text = match route(cx, &web, &name, f, &pattern, file, guard.as_ref())? {
            Ok(text) => text,
            Err((range, message)) => {
                cx.error(file, range, message, None);
                continue;
            }
        };
        crate::derive::add_member(cx, id, file, at, &format!("__route_{name}"), &text, false);
        operations.push(operation(cx, &web, &name, f, &pattern, method, guard.as_ref()));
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
    let mut responses = Vec::new();
    let created = cx.hir.adt_of(ok).filter(|(a, args)| cx.hir.adts[a.0 as usize].name == "Created" && args.len() == 1);
    if let Some((_, args)) = created {
        responses.push(format!("{web}.openApiResponseOf<{}>(doc, \"201\", \"Created\")", cx.hir.show(args[0])));
    } else if ok == Ty::Unit {
        responses.push(format!("{web}.openApiEmpty(\"204\", \"No content\")"));
    } else if let Some(inner) = cx.hir.inner(ok) {
        responses.push(format!("{web}.openApiResponseOf<{}>(doc, \"200\", \"OK\")", cx.hir.show(inner)));
        responses.push(format!("{web}.openApiEmpty(\"404\", \"Not found\")"));
    } else if cx.hir.show(ok) == "Response" {
        responses.push(format!("{web}.openApiEmpty(\"200\", \"A response the route writes itself\")"));
    } else {
        responses.push(format!("{web}.openApiResponseOf<{}>(doc, \"200\", \"OK\")", cx.hir.show(ok)));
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
) -> Result<Result<String, (TextRange, String)>, String> {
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
    let call = format!("{name}({})", args.join(", "));
    if let Some(g) = guard {
        let returned = cx.hir.result_of(def.ret).map(|(ok, _)| ok);
        let ok = returned.unwrap_or(def.ret);
        let is_get = cx.hir.has_builtin(Annotated::Func(f), "Get");
        let allowed = match crate::security::allowed(cx, file, g, name, f, ok, is_get) {
            Ok(a) => a,
            Err(e) => return Ok(Err(e)),
        };
        lines.extend(allowed.before);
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
                "    if not {owns}(__caller, {owner}) {{\n        return {refuse}(__caller, \"owner {owner}\")\n    }}\n    return {web}.respond({local})"
            ));
            return Ok(Ok(route_text(web, name, &lines)));
        }
    }
    let tail = match cx.hir.result_of(def.ret) {
        Some((ok, _)) => {
            let ok_arm = if ok == Ty::Unit {
                format!("Ok(_) -> {web}.Response.empty()")
            } else {
                format!("Ok(v) -> {web}.respond(v)")
            };
            format!("    return match {call} {{\n        {ok_arm}\n        Err(e) -> {web}.failure(e)\n    }}")
        }
        None if def.ret == Ty::Unit => format!("    {call}\n    return {web}.Response.empty()"),
        None => format!("    return {web}.respond({call})"),
    };
    lines.push(tail);
    Ok(Ok(route_text(web, name, &lines)))
}

fn route_text(web: &str, name: &str, lines: &[String]) -> String {
    format!("pub fun __route_{name}(request: {web}.Request): {web}.Response {{\n{}\n}}\n", lines.join("\n"))
}

// ------------------------------------------------------------- clients

pub(crate) fn annotation_named(node: &dovy_syntax::SyntaxNode, name: &str) -> Option<dovy_syntax::SyntaxNode> {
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

/// The class implementing each `@HttpClient` trait of `parse`, as text.
fn client_classes(parse: &dovy_syntax::Parse) -> String {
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
            methods.push(format!(
                "    pub fun {fname}({}): {ret} {{\n        var query: List<String> = []\n{queries}        return Ok(web.call<{ok}>(\"{method}\", {url}, query, {body_arg}, headers)?)\n    }}\n",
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
            let extra = client_classes(p)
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
