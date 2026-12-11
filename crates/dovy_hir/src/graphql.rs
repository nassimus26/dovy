// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! GraphQL (chapter 24.5): a `shared class` marked `@GraphQL` gets a
//! generated `__gql_<name>` member for each `@Query` and `@Mutation`
//! method, which reads the field's arguments, calls the method, and writes
//! the selected fields of its result; `execute(query, variables,
//! operationName)` running a request; `graphqlSchema()` giving the schema
//! in SDL; and `graphqlRouter(path)` serving it, through the `graphql`
//! package.

use dovy_syntax::TextRange;

use crate::collect::{Cx, Member};
use crate::web::{alias, default_text};
use crate::{AdtId, Annotated, Ty};

pub(crate) fn schemas(cx: &mut Cx) {
    for a in 0..cx.hir.adts.len() {
        let id = AdtId(a as u32);
        if !cx.hir.has_builtin(Annotated::Adt(id), "GraphQL") {
            continue;
        }
        let ctor = cx.hir.adts[a].ctor;
        let span = cx.hir.funcs[ctor.0 as usize].span;
        let (file, at) = (span.file, span.range);
        if let Err(message) = schema(cx, id, file, at) {
            let name = cx.hir.adts[a].name.clone();
            cx.error(file, at, format!("the GraphQL class `{name}`: {message}"), None);
        }
    }
}

fn schema(cx: &mut Cx, id: AdtId, file: usize, at: TextRange) -> Result<(), String> {
    let need = "import `graphql`, `json` and `http`, whose functions its generated code calls";
    let gql = alias(cx, file, "graphql").ok_or(need)?;
    let json = alias(cx, file, "json").ok_or(need)?;
    let http = alias(cx, file, "http").ok_or(need)?;
    if !cx.hir.adts[id.0 as usize].shared {
        return Err("a GraphQL class is a `shared class`, since every request's fiber uses it".into());
    }
    let mut methods: Vec<(String, crate::FuncId)> = cx.members[id.0 as usize]
        .iter()
        .filter_map(|(n, m)| match m {
            Member::Method(f) => Some((n.clone(), *f)),
            _ => None,
        })
        .collect();
    methods.sort_by_key(|(_, f)| f.0);
    let mut dispatch = Vec::new();
    let mut queries = Vec::new();
    let mut mutations = Vec::new();
    for (name, f) in methods {
        let kind = if cx.hir.has_builtin(Annotated::Func(f), "Mutation") {
            "mutation"
        } else if cx.hir.has_builtin(Annotated::Func(f), "Query") {
            "query"
        } else {
            continue;
        };
        let def = cx.hir.funcs[f.0 as usize].clone();
        let mut lines = Vec::new();
        let mut args = Vec::new();
        let mut sdl_args = Vec::new();
        for p in &def.params {
            let ty = cx.hir.show(p.ty);
            let local = format!("a_{}", p.name);
            let read = format!("{gql}.argument<{ty}>(args, \"{}\", path)?", p.name);
            let default = default_text(cx, p.default);
            match &default {
                Some(d) => lines.push(format!(
                    "    let {local}: {ty} = if {gql}.has(args, \"{}\") {{ {read} }} else {{ {d} }}",
                    p.name
                )),
                None => lines.push(format!("    let {local}: {ty} = {read}")),
            }
            let shown_default = default.map(|d| format!(" = {}", d.replace('"', "\\\""))).unwrap_or_default();
            sdl_args.push(format!("{}: ${{{gql}.inputRef<{ty}>(b)}}{shown_default}", p.name));
            args.push(local);
        }
        let call = format!("{name}({})", args.join(", "));
        let (value, ret) = match cx.hir.result_of(def.ret) {
            Some((ok, _)) => (
                format!(
                    "    let v = match {call} {{\n        Ok(v) -> v\n        Err(e) -> return Err({gql}.failureOf(e, path))\n    }}"
                ),
                ok,
            ),
            None => (format!("    let v = {call}"), def.ret),
        };
        if ret == Ty::Unit {
            return Err(format!("`{name}` gives no value; a GraphQL field gives one"));
        }
        lines.push(value);
        lines.push(format!("    return {gql}.select(v, fields, path)"));
        let text = format!(
            "pub fun __gql_{name}(args: List<{json}.JsonMember>, fields: List<{gql}.GField>, path: String): Result<{json}.JsonValue, {gql}.GraphQLFailure> {{\n{}\n}}\n",
            lines.join("\n")
        );
        crate::derive::add_member(cx, id, file, at, &format!("__gql_{name}"), &text, false);
        dispatch.push(format!(
            "    if kind == \"{kind}\" and s.name == \"{name}\" {{\n        return __gql_{name}(s.args, s.fields, path)\n    }}\n"
        ));
        let params = if sdl_args.is_empty() { String::new() } else { format!("({})", sdl_args.join(", ")) };
        let field = format!("\"{name}{params}: ${{{gql}.typeRef<{}>(b)}}\"", cx.hir.show(ret));
        if kind == "query" { queries.push(field) } else { mutations.push(field) }
    }
    if queries.is_empty() {
        return Err("it has no `@Query` method; a schema has at least one query field".into());
    }
    let text = format!(
        "pub fun __gql_field(kind: String, s: {gql}.GField, path: String): Result<{json}.JsonValue, {gql}.GraphQLFailure> {{\n{}    if s.name == \"__typename\" {{\n        return Ok({json}.JsonValue.Str(if kind == \"mutation\" {{ \"Mutation\" }} else {{ \"Query\" }}))\n    }}\n    return Err({gql}.GraphQLFailure(\"`${{kind}}` has no field `${{s.name}}`\", path))\n}}\n",
        dispatch.concat()
    );
    crate::derive::add_member(cx, id, file, at, "__gql_field", &text, false);
    let execute = format!(
        "/// Runs a GraphQL request against this class's fields (24.5).\npub fun execute(query: String, variables: {json}.JsonValue = {json}.JsonValue.Null, operationName: String? = null, maxDepth: Int = 15, maxCost: Int = 1000): {json}.JsonValue {{\n    let op = match {gql}.prepare(query, variables, operationName, maxDepth, maxCost) {{\n        Ok(o) -> o\n        Err(e) -> return {gql}.result(null, [e])\n    }}\n    var data = List<{json}.JsonMember>()\n    var errors = List<{gql}.GraphQLFailure>()\n    for s in op.fields {{\n        match __gql_field(op.kind, s, s.alias) {{\n            Ok(v) -> data.add({json}.JsonMember(s.alias, v))\n            Err(e) -> {{\n                data.add({json}.JsonMember(s.alias, {json}.JsonValue.Null))\n                errors.add(e)\n            }}\n        }}\n    }}\n    return {gql}.result(data, errors)\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "execute", &execute, false);
    let sdl = format!(
        "/// The schema of this class's fields, in SDL (24.5).\npub fun graphqlSchema(): String {{\n    let b = {gql}.SchemaBuilder()\n    b.root(\"Query\", [{}])\n    b.root(\"Mutation\", [{}])\n    return b.text()\n}}\n",
        queries.join(", "),
        mutations.join(", ")
    );
    crate::derive::add_member(cx, id, file, at, "graphqlSchema", &sdl, true);
    let router = format!(
        "/// Serves GraphQL requests at `path`, by POST and GET (24.5).\npub fun graphqlRouter(path: String = \"/graphql\", maxDepth: Int = 15, maxCost: Int = 1000): {http}.Router {{\n    return {http}.Router()\n        .route(\"POST\", path) {{ request -> __gql_serve(request, maxDepth, maxCost) }}\n        .route(\"GET\", path) {{ request -> __gql_serve(request, maxDepth, maxCost) }}\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "graphqlRouter", &router, false);
    let serve = format!(
        "pub fun __gql_serve(request: {http}.Request, maxDepth: Int, maxCost: Int): {http}.Response {{\n    return match {gql}.requestOf(request) {{\n        Ok(q) -> {gql}.respond(execute(q.query, q.variables, q.operationName, maxDepth, maxCost))\n        Err(r) -> r\n    }}\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "__gql_serve", &serve, false);
    Ok(())
}
