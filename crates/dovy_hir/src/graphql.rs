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
    // A class with a `var` field holds its lock in every method. A
    // subscription only starts its sequence under it, and the router's
    // handlers run later, in fibers of their own: so these may park
    // holding the lock as far as the compiler sees (11.6).
    let def = &cx.hir.adts[id.0 as usize];
    let parks = if def.fields.iter().any(|f| f.mutable) { "@ParksLocked\n" } else { "" };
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
    let mut subscriptions = Vec::new();
    let mut subscribe = Vec::new();
    for (name, f) in methods {
        if cx.hir.has_builtin(Annotated::Func(f), "Field") {
            let (text, test, ext) = computed_field(cx, (id, file, at), &gql, &json, &name, f)?;
            computed.push(text);
            matches.push(test);
            extensions.push(ext);
            continue;
        }
        if cx.hir.has_builtin(Annotated::Func(f), "Subscription") {
            let (field, branch) = subscription(cx, id, file, at, &gql, &json, &name, f, parks)?;
            subscriptions.push(field);
            subscribe.push(branch);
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
        if let Some(asks) = crate::web_clauses::of_field(cx, id, file, at, &name, f, &gql) {
            lines.push(tested(&asks, &args));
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
    let event = format!(
        "pub fun __gql_event(s: {gql}.GField, first: ({gql}.Pending) -> Result<{json}.JsonValue, {gql}.GraphQLFailure>): {json}.JsonValue {{\n    var data = List<{json}.JsonMember>()\n    let pending = {gql}.Pending()\n    match first(pending) {{\n        Ok(v) -> data.add({json}.JsonMember(s.alias, v))\n        Err(e) -> {{\n            data.add({json}.JsonMember(s.alias, {json}.JsonValue.Null))\n            pending.errors.add(e)\n        }}\n    }}\n    var rounds = 0\n    while not pending.items.isEmpty and rounds < 32 {{\n        let level = pending.items\n        pending.items = List<{gql}.PendingField>()\n        data = __gql_computed(level, pending, data)\n        rounds += 1\n    }}\n    return {gql}.result(data, pending.errors)\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "__gql_event", &event, false);
    let text = format!(
        "{parks}pub fun __gql_subscription(s: {gql}.GField, path: String): Result<Seq<{json}.JsonValue>, {gql}.GraphQLFailure> {{\n{}    return Err({gql}.GraphQLFailure(\"`subscription` has no field `${{s.name}}`\", path))\n}}\n",
        subscribe.concat()
    );
    crate::derive::add_member(cx, id, file, at, "__gql_subscription", &text, false);
    let subscribe_text = format!(
        "/// Runs a GraphQL operation and gives its responses as they come: one per event of a subscription, the one response of a query or mutation (24.5).\n{parks}pub fun subscribe(query: String, variables: {json}.JsonValue = {json}.JsonValue.Null, operationName: String? = null, maxDepth: Int = 15, maxCost: Int = 1000): Seq<{json}.JsonValue> {{\n    let op = match {gql}.prepare(query, variables, operationName, maxDepth, maxCost) {{\n        Ok(o) -> o\n        Err(e) -> return Seq.of([{gql}.result(null, [e])])\n    }}\n    if op.kind != \"subscription\" {{\n        return Seq.of([execute(query, variables, operationName, maxDepth, maxCost)])\n    }}\n    match {gql}.validate(op, graphqlSchema()) {{\n        Ok(_) -> {{}}\n        Err(e) -> return Seq.of([{gql}.result(null, [e])])\n    }}\n    let s = op.fields[0]\n    return match __gql_subscription(s, s.alias) {{\n        Ok(events) -> events\n        Err(e) -> Seq.of([{gql}.result(null, [e])])\n    }}\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "subscribe", &subscribe_text, false);
    let sdl = format!(
        "/// The schema of this class's fields, in SDL (24.5).\npub fun graphqlSchema(): String {{\n    let b = {gql}.SchemaBuilder()\n{}    b.root(\"Query\", [{}])\n    b.root(\"Mutation\", [{}])\n    b.root(\"Subscription\", [{}])\n    return b.text()\n}}\n",
        extensions.concat(),
        queries.join(", "),
        mutations.join(", "),
        subscriptions.join(", ")
    );
    crate::derive::add_member(cx, id, file, at, "graphqlSchema", &sdl, true);
    let router = format!(
        "/// Serves GraphQL requests at `path`, by POST and GET, and subscriptions there over WebSocket (`graphql-transport-ws`) and at `path/stream` over server-sent events (24.5).\n{parks}pub fun graphqlRouter(path: String = \"/graphql\", maxDepth: Int = 15, maxCost: Int = 1000): {http}.Router {{\n    return {http}.Router()\n        .route(\"POST\", path) {{ request -> __gql_serve(request, maxDepth, maxCost) }}\n        .route(\"GET\", path) {{ request -> __gql_serve(request, maxDepth, maxCost) }}\n        .websocket(path, {{ socket -> {gql}.serveSocket(socket) {{ q -> subscribe(q.query, q.variables, q.operationName, maxDepth, maxCost) }} }}, [{gql}.TRANSPORT_WS])\n        .events(\"${{path}}/stream\") {{ sink -> {gql}.serveEvents(sink) {{ q -> subscribe(q.query, q.variables, q.operationName, maxDepth, maxCost) }} }}\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "graphqlRouter", &router, false);
    let serve = format!(
        "pub fun __gql_serve(request: {http}.Request, maxDepth: Int, maxCost: Int): {http}.Response {{\n    return match {gql}.requestOf(request) {{\n        Ok(q) -> {gql}.respond(execute(q.query, q.variables, q.operationName, maxDepth, maxCost))\n        Err(r) -> r\n    }}\n}}\n"
    );
    crate::derive::add_member(cx, id, file, at, "__gql_serve", &serve, false);
    Ok(())
}

/// The test of what the arguments of a field break, by its method `asks`.
fn tested(asks: &str, args: &[String]) -> String {
    let given: String = args.iter().map(|a| format!("{a}, ")).collect();
    format!("    let __asked = {asks}({given}path)\n    if __asked != null {{\n        return Err(__asked)\n    }}")
}

/// A subscription field `name` (`@Subscription`): the member that starts
/// it, giving its responses, and its line of the schema and branch of
/// `__gql_subscription`.
#[allow(clippy::too_many_arguments)]
fn subscription(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    at: TextRange,
    gql: &str,
    json: &str,
    name: &str,
    f: crate::FuncId,
    parks: &str,
) -> Result<(String, String), String> {
    if !parks.is_empty() && !cx.hir.parks_locked.contains(&f) {
        cx.hir.parks_locked.push(f);
    }
    let def = cx.hir.funcs[f.0 as usize].clone();
    let not_seq = || format!("the subscription `{name}` returns a `Seq` of its events");
    let (seq, targs) = cx.hir.adt_of(def.ret).ok_or_else(not_seq)?;
    if cx.hir.adts[seq.0 as usize].name != "Seq" || targs.len() != 2 {
        return Err(not_seq());
    }
    let (event, error) = (targs[0], targs[1]);
    let mut lines = vec!["    let args = s.args".to_string()];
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
    if let Some(asks) = crate::web_clauses::of_field(cx, id, file, at, name, f, gql) {
        lines.push(tested(&asks, &args));
    }
    lines.push(format!("    let events = {name}({})", args.join(", ")));
    let each = format!("{{ v -> __gql_event(s, {{ pending -> {gql}.select(v, s.fields, path, pending) }}) }}");
    if error == Ty::Never {
        lines.push(format!("    return Ok({gql}.responses(events, {each}))"));
    } else {
        lines.push(format!("    return Ok({gql}.responsesOr(events, {each}, {{ e -> {gql}.failureOf(e, path) }}))"));
    }
    let text = format!(
        "{parks}pub fun __gql_sub_{name}(s: {gql}.GField, path: String): Result<Seq<{json}.JsonValue>, {gql}.GraphQLFailure> {{\n{}\n}}\n",
        lines.join("\n")
    );
    crate::derive::add_member(cx, id, file, at, &format!("__gql_sub_{name}"), &text, false);
    let params = if sdl_args.is_empty() { String::new() } else { format!("({})", sdl_args.join(", ")) };
    let field = format!("\"{name}{params}: ${{{gql}.typeRef<{}>(b)}}\"", cx.hir.show(event));
    let branch = format!("    if s.name == \"{name}\" {{\n        return __gql_sub_{name}(s, path)\n    }}\n");
    Ok((field, branch))
}

/// The code that fills the computed field `name` (`@Field`) for every
/// parent of one level, the test that a pending field is it, and its line
/// of the schema.
fn computed_field(
    cx: &mut Cx,
    (id, file, at): (AdtId, usize, TextRange),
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
    let asks = crate::web_clauses::of_field(cx, id, file, at, name, f, gql);
    let body = match &key {
        Some(k) => {
            let test = asks.map_or(String::new(), |asks| format!(
                "        let __asked = {asks}(parents{extra}, \"\")\n        if __asked != null {{\n            for p in at {{\n                pending.errors.add({gql}.GraphQLFailure(__asked.text, p.path))\n            }}\n            return data\n        }}\n"
            ));
            let got = unwrap(
                format!("{name}(parents{extra})"),
                &format!(
                    "for p in at {{\n                    pending.errors.add({gql}.failureOf(e, p.path))\n                }}"
                ),
            );
            format!(
                "{test}        let found = {got}\n        for i in 0..<at.count {{\n            let v = found.get(parents[i].{k})\n            {}\n        }}\n",
                place("v", "at[i]")
            )
        }
        None => {
            let test = asks.map_or(String::new(), |asks| format!(
                "            let __asked = {asks}(parents[i]{extra}, at[i].path)\n            if __asked != null {{\n                pending.errors.add(__asked)\n                continue\n            }}\n"
            ));
            let got = if fallible {
                format!(
                    "match {name}(parents[i]{extra}) {{\n                Ok(v) -> v\n                Err(e) -> {{\n                    pending.errors.add({gql}.failureOf(e, at[i].path))\n                    continue\n                }}\n            }}"
                )
            } else {
                format!("{name}(parents[i]{extra})")
            };
            format!(
                "        for i in 0..<at.count {{\n{test}            let v = {got}\n            {}\n        }}\n",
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
