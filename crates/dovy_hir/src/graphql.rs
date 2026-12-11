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
    let mut computed = Vec::new();
    let mut matches = Vec::new();
    let mut extensions = Vec::new();
    let mut queries = Vec::new();
    let mut mutations = Vec::new();
    for (name, f) in methods {
        if cx.hir.has_builtin(Annotated::Func(f), "Field") {
            let (text, test, ext) = computed_field(cx, &gql, &json, &name, f)?;
            computed.push(text);
            matches.push(test);
            extensions.push(ext);
            continue;
        }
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
        lines.push(format!("    return {gql}.select(v, fields, path, pending)"));
        let text = format!(
            "pub fun __gql_{name}(args: List<{json}.JsonMember>, fields: List<{gql}.GField>, path: String, pending: {gql}.Pending): Result<{json}.JsonValue, {gql}.GraphQLFailure> {{\n{}\n}}\n",
            lines.join("\n")
        );
        crate::derive::add_member(cx, id, file, at, &format!("__gql_{name}"), &text, false);
        dispatch.push(format!(
            "    if kind == \"{kind}\" and s.name == \"{name}\" {{\n        return __gql_{name}(s.args, s.fields, path, pending)\n    }}\n"
        ));
        let params = if sdl_args.is_empty() { String::new() } else { format!("({})", sdl_args.join(", ")) };
        let field = format!("\"{name}{params}: ${{{gql}.typeRef<{}>(b)}}\"", cx.hir.show(ret));
        if kind == "query" { queries.push(field) } else { mutations.push(field) }
    }
    if queries.is_empty() {
        return Err("it has no `@Query` method; a schema has at least one query field".into());
    }
    let text = format!(
        "pub fun __gql_field(kind: String, s: {gql}.GField, path: String, pending: {gql}.Pending): Result<{json}.JsonValue, {gql}.GraphQLFailure> {{\n{}    if kind == \"query\" and (s.name == \"__schema\" or s.name == \"__type\") {{\n        return {gql}.introspect(graphqlSchema(), s, path)\n    }}\n    if s.name == \"__typename\" {{\n        return Ok({json}.JsonValue.Str(if kind == \"mutation\" {{ \"Mutation\" }} else {{ \"Query\" }}))\n    }}\n    return Err({gql}.GraphQLFailure(\"`${{kind}}` has no field `${{s.name}}`\", path))\n}}\n",
        dispatch.concat()
    );
    crate::derive::add_member(cx, id, file, at, "__gql_field", &text, false);
    let unknown = if matches.is_empty() { "true".to_string() } else { format!("not ({})", matches.join(" or ")) };
    let text = format!(
        "pub fun __gql_computed(level: List<{gql}.PendingField>, pending: {gql}.Pending, start: List<{json}.JsonMember>): List<{json}.JsonMember> {{\n    var data = start\n{}    for p in level {{\n        if {unknown} {{\n            pending.errors.add({gql}.GraphQLFailure(\"`${{p.on}}` has no field `${{p.field.name}}`\", p.path))\n        }}\n    }}\n    return data\n}}\n",
        computed.concat()
    );
    crate::derive::add_member(cx, id, file, at, "__gql_computed", &text, false);
    let execute = format!(
        "/// Runs a GraphQL request against this class's fields (24.5).\npub fun execute(query: String, variables: {json}.JsonValue = {json}.JsonValue.Null, operationName: String? = null, maxDepth: Int = 15, maxCost: Int = 1000): {json}.JsonValue {{\n    let op = match {gql}.prepare(query, variables, operationName, maxDepth, maxCost) {{\n        Ok(o) -> o\n        Err(e) -> return {gql}.result(null, [e])\n    }}\n    match {gql}.validate(op, graphqlSchema()) {{\n        Ok(_) -> {{}}\n        Err(e) -> return {gql}.result(null, [e])\n    }}\n    var data = List<{json}.JsonMember>()\n    let pending = {gql}.Pending()\n    for s in op.fields {{\n        match __gql_field(op.kind, s, s.alias, pending) {{\n            Ok(v) -> data.add({json}.JsonMember(s.alias, v))\n            Err(e) -> {{\n                data.add({json}.JsonMember(s.alias, {json}.JsonValue.Null))\n                pending.errors.add(e)\n            }}\n        }}\n    }}\n    var rounds = 0\n    while not pending.items.isEmpty and rounds < 32 {{\n        let level = pending.items\n        pending.items = List<{gql}.PendingField>()\n        data = __gql_computed(level, pending, data)\n        rounds += 1\n    }}\n    return {gql}.result(data, pending.errors)\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "execute", &execute, false);
    let sdl = format!(
        "/// The schema of this class's fields, in SDL (24.5).\npub fun graphqlSchema(): String {{\n    let b = {gql}.SchemaBuilder()\n{}    b.root(\"Query\", [{}])\n    b.root(\"Mutation\", [{}])\n    return b.text()\n}}\n",
        extensions.concat(),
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

/// The code that fills the computed field `name` (`@Field`) for every
/// parent of one level, the test that a pending field is it, and its line
/// of the schema.
fn computed_field(
    cx: &mut Cx,
    gql: &str,
    json: &str,
    name: &str,
    f: crate::FuncId,
) -> Result<(String, String, String), String> {
    let def = cx.hir.funcs[f.0 as usize].clone();
    let batch = cx.hir.has_builtin(Annotated::Func(f), "Batch");
    let first = def.params.first().ok_or(format!("the computed field `{name}` needs its parent as first parameter"))?;
    let parent_ty = if batch {
        match cx.hir.adt_of(first.ty) {
            Some((list, args)) if cx.hir.adts[list.0 as usize].name == "List" && args.len() == 1 => args[0],
            _ => return Err(format!("the batched field `{name}` takes a `List` of its parents first")),
        }
    } else {
        first.ty
    };
    let (parent_adt, _) =
        cx.hir.adt_of(parent_ty).ok_or(format!("`{name}` is a field of a value or class, its first parameter"))?;
    let parent = cx.hir.adts[parent_adt.0 as usize].clone();
    if !matches!(parent.kind, crate::AdtKind::Value | crate::AdtKind::Class) {
        return Err(format!("`{name}` is a field of a value or class, its first parameter"));
    }
    let on = parent.name.clone();
    let pty = cx.hir.show(parent_ty);
    // The other parameters are the field's arguments, read from the first
    // pending field (a batch shares them).
    let mut reads = Vec::new();
    let mut args = Vec::new();
    let mut sdl_args = Vec::new();
    for p in def.params.iter().skip(1) {
        let ty = cx.hir.show(p.ty);
        let local = format!("a_{}", p.name);
        let read = format!("{gql}.argument<{ty}>(level0.field.args, \"{}\", level0.path)", p.name);
        let default = default_text(cx, p.default);
        let value = match &default {
            Some(d) => format!("if {gql}.has(level0.field.args, \"{}\") {{ {read} }} else {{ Ok({d}) }}", p.name),
            None => read,
        };
        reads.push(format!(
            "        let {local}: {ty} = match {value} {{\n            Ok(v) -> v\n            Err(e) -> {{\n                pending.errors.add(e)\n                return data\n            }}\n        }}\n"
        ));
        let shown = default.as_ref().map(|d| format!(" = {}", d.replace('"', "\\\""))).unwrap_or_default();
        sdl_args.push(format!("{}: ${{{gql}.inputRef<{ty}>(b)}}{shown}", p.name));
        args.push(local);
    }
    let extra = if args.is_empty() { String::new() } else { format!(", {}", args.join(", ")) };
    let (ok, fallible) = match cx.hir.result_of(def.ret) {
        Some((ok, _)) => (ok, true),
        None => (def.ret, false),
    };
    let value_ty = if batch {
        match cx.hir.adt_of(ok) {
            Some((map, margs)) if cx.hir.adts[map.0 as usize].name == "Map" && margs.len() == 2 => margs[1],
            _ => return Err(format!("the batched field `{name}` returns a `Map` from its parents' keys")),
        }
    } else {
        ok
    };
    let key = if batch {
        let k = parent
            .fields
            .iter()
            .enumerate()
            .find(|(i, _)| cx.hir.has_builtin(Annotated::Field(parent_adt, *i), "Key"))
            .or_else(|| parent.fields.iter().enumerate().find(|(_, fd)| fd.name == "id"))
            .map(|(_, fd)| fd.name.clone())
            .ok_or(format!("`{on}` has no `@Key` field nor `id`, by which `{name}` gives its values"))?;
        Some(k)
    } else {
        None
    };
    let test = format!("(p.on == \"{on}\" and p.field.name == \"{name}\")");
    let place = |value: &str, at: &str| {
        format!(
            "match {gql}.select({value}, {at}.field.fields, {at}.path, pending) {{\n                Ok(j) -> {{\n                    data = {gql}.place(data, {at}.path, j)\n                }}\n                Err(e) -> {{\n                    pending.errors.add(e)\n                }}\n            }}"
        )
    };
    let unwrap = |call: String, on_err: &str| {
        if fallible {
            format!(
                "match {call} {{\n            Ok(v) -> v\n            Err(e) -> {{\n                {on_err}\n                return data\n            }}\n        }}"
            )
        } else {
            call
        }
    };
    let body = match &key {
        Some(k) => {
            let got = unwrap(
                format!("{name}(parents{extra})"),
                &format!(
                    "for p in at {{\n                    pending.errors.add({gql}.failureOf(e, p.path))\n                }}"
                ),
            );
            format!(
                "        let found = {got}\n        for i in 0..<at.count {{\n            let v = found.get(parents[i].{k})\n            {}\n        }}\n",
                place("v", "at[i]")
            )
        }
        None => {
            let got = if fallible {
                format!(
                    "match {name}(parents[i]{extra}) {{\n                Ok(v) -> v\n                Err(e) -> {{\n                    pending.errors.add({gql}.failureOf(e, at[i].path))\n                    continue\n                }}\n            }}"
                )
            } else {
                format!("{name}(parents[i]{extra})")
            };
            format!(
                "        for i in 0..<at.count {{\n            let v = {got}\n            {}\n        }}\n",
                place("v", "at[i]")
            )
        }
    };
    let text = format!(
        "    var parents_{name} = List<{pty}>()\n    var at_{name} = List<{gql}.PendingField>()\n    for p in level {{\n        if {test} {{\n            match {json}.fromJson<{pty}>(p.parent) {{\n                Ok(x) -> {{\n                    parents_{name}.add(x)\n                    at_{name}.add(p)\n                }}\n                Err(e) -> {{\n                    pending.errors.add({gql}.GraphQLFailure(\"internal error\", p.path))\n                }}\n            }}\n        }}\n    }}\n    if not at_{name}.isEmpty {{\n        let parents = parents_{name}\n        let at = at_{name}\n        let level0 = at[0]\n{}{body}    }}\n",
        reads.concat()
    );
    let params = if sdl_args.is_empty() { String::new() } else { format!("({})", sdl_args.join(", ")) };
    let vshow = cx.hir.show(value_ty);
    let vshow = if batch && !vshow.ends_with('?') { format!("{vshow}?") } else { vshow };
    let ext = format!("    b.computed(\"{on}\", \"{name}{params}: ${{{gql}.typeRef<{vshow}>(b)}}\")\n");
    Ok((text, test, ext))
}
