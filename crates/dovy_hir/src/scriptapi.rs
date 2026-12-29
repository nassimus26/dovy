// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@ScriptApi` (chapter 31.3): for each trait so marked, a function
//! `<name>ScriptApi(impl)` that gives the `script.ScriptApi` scripts see,
//! written as text at the end of the trait's file before the first pass,
//! as `@HttpClient` classes are. Its records and enums are the value and
//! enum types the trait's methods name, with the types their fields name,
//! declared in the same file; each method becomes a host function that
//! reads its arguments with `script.argument` and gives its result with
//! `ScriptApi.encode`. compiler/src/hir/scriptapi.dovy writes the same text.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

fn child(node: &SyntaxNode, kind: dovy_syntax::SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

fn name_of(node: &SyntaxNode) -> String {
    child(node, NAME).map(|n| n.text().to_string().trim().to_string()).unwrap_or_default()
}

/// The `///` lines of a declaration, as the text of a string literal;
/// "" without any.
fn docs_of(node: &SyntaxNode) -> String {
    let line = |t: &dovy_syntax::SyntaxToken| t.text().trim_start_matches('/').trim().to_string();
    // Inside the declaration, or before its first token.
    let mut lines: Vec<String> = node
        .children_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| t.kind() == DOC_COMMENT)
        .map(|t| line(&t))
        .collect();
    if lines.is_empty() {
        let mut before = node.first_token().and_then(|t| t.prev_token());
        while let Some(t) = before.filter(|t| [DOC_COMMENT, WHITESPACE, NEWLINE].contains(&t.kind())) {
            if t.kind() == DOC_COMMENT {
                lines.insert(0, line(&t));
            }
            before = t.prev_token();
        }
    }
    lines.join("\n").replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('\n', "\\n")
}

/// The type written in a parameter, field or result: its first child
/// whose kind is a type.
fn type_of(node: &SyntaxNode) -> Option<String> {
    const TYPES: [dovy_syntax::SyntaxKind; 8] =
        [PATH_TYPE, NULLABLE_TYPE, TUPLE_TYPE, FUN_TYPE, DYN_TYPE, ANY_TYPE, SOME_TYPE, SELF_TYPE];
    node.children().find(|n| TYPES.contains(&n.kind())).map(|n| n.text().to_string().trim().to_string())
}

/// The words of a type's text that start with a capital: the types it names.
fn type_words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
        .map(str::to_string)
        .collect()
}

/// `T` and `E` of `Result<T, E>` (`E` empty for `Result<T>`).
fn result_parts(text: &str) -> Option<(String, String)> {
    let inner = text.trim().strip_prefix("Result<")?.strip_suffix('>')?;
    let mut depth = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            ',' if depth == 0 => return Some((inner[..i].trim().to_string(), inner[i + 1..].trim().to_string())),
            _ => {}
        }
    }
    Some((inner.trim().to_string(), String::new()))
}

/// The argument `key = value` of an annotation, as written.
fn annotation_arg(a: &SyntaxNode, key: &str) -> Option<String> {
    let list = child(a, ARG_LIST)?;
    let arg = list.children().filter(|n| n.kind() == ARG).find(|arg| name_of(arg) == key)?;
    let value = arg.children().find(|n| n.kind() != NAME)?;
    Some(value.text().to_string().trim().to_string())
}

/// A method of an `@ScriptApi` trait: its name, its parameters as names and
/// types, its result, and what it is for.
struct Method {
    name: String,
    params: Vec<(String, String)>,
    ret: String,
    docs: String,
}

/// The methods of a trait that scripts can call.
fn methods_of(decl: &SyntaxNode) -> Vec<Method> {
    let mut out = Vec::new();
    for fun in child(decl, BODY).iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
        let statik = child(&fun, MODIFIERS).is_some_and(|m| m.text().to_string().contains("static"));
        if statik || child(&fun, RECEIVER).is_some() || child(&fun, TYPE_PARAMS).is_some() {
            continue;
        }
        let params = child(&fun, PARAM_LIST)
            .iter()
            .flat_map(|l| l.children())
            .filter(|n| n.kind() == PARAM)
            .map(|p| (name_of(&p), type_of(&p).unwrap_or_default()))
            .collect();
        let ret = child(&fun, RET_TYPE).and_then(|r| type_of(&r)).unwrap_or_else(|| "Unit".to_string());
        out.push(Method { name: name_of(&fun), params, ret, docs: docs_of(&fun) });
    }
    out
}

/// `Folder` as the names of its functions begin: `folder`.
fn lower_first(name: &str) -> String {
    let mut out = name.to_string();
    if let Some(c) = out.get(0..1) {
        let c = c.to_lowercase();
        out.replace_range(0..1, &c);
    }
    out
}

/// The trait of `handles` a type names, as `any Folder`, `any Folder?` or
/// `List<any Folder>`.
fn handle_in<'a>(ty: &str, handles: &'a [String]) -> Option<&'a String> {
    handles.iter().find(|h| ty == format!("any {h}") || ty == format!("any {h}?") || ty == format!("List<any {h}>"))
}

/// A type as scripts write it: `Folder` for `any Folder`.
fn script_type(ty: &str, handles: &[String]) -> String {
    let inner = result_parts(ty).map_or(ty.to_string(), |(ok, _)| ok);
    if handle_in(&inner, handles).is_some() { ty.replace("any ", "") } else { ty.to_string() }
}

/// `x`, a value of the type `ty`, as a value of the script.
fn given(x: &str, ty: &str, handles: &[String]) -> String {
    match handle_in(ty, handles) {
        Some(h) if ty.starts_with("List<") => {
            format!("script.ScriptValue.list(({x}).map {{ {}Handle(call.run, it) }})", lower_first(h))
        }
        Some(h) => format!("{}Handle(call.run, {x})", lower_first(h)),
        None => format!("types.encode({x}, \"{ty}\")"),
    }
}

/// The lines that read the argument `i` of the type `ty` into `name`.
fn taken(name: &str, i: usize, ty: &str, handles: &[String]) -> Vec<String> {
    let Some(h) = handle_in(ty, handles) else {
        return vec![format!("        let {name} = script.argument<{ty}>(call, {i})?")];
    };
    let held = format!("__{}Held", lower_first(h));
    if ty.starts_with("List<") {
        vec![
            format!("        var {name}: {ty} = []"),
            format!("        for x in call.args[{i}].asList() ?? [] {{"),
            format!("            {name}.add({held}(call.run, x)?)"),
            "        }".to_string(),
        ]
    } else if ty.ends_with('?') {
        vec![format!(
            "        let {name}: {ty} = if call.args[{i}].isNull {{ null }} else {{ {held}(call.run, call.args[{i}])? }}"
        )]
    } else {
        vec![format!("        let {name} = {held}(call.run, call.args[{i}])?")]
    }
}

/// What a script holds of the trait `name`: the class that keeps the object
/// for the run, the function that gives a handle on one and the one that
/// finds it again.
fn handle_text(name: &str, vis: &str) -> String {
    let lower = lower_first(name);
    format!(
        "\n// Generated from `@ScriptApi` on `{name}` (chapter 31.3): what a script holds of it.\nclass __{name}Held(pub let it: any {name}) : script.ScriptHandle {{}}\n{vis}fun {lower}Handle(run: script.RunState, it: any {name}?): script.ScriptValue =\n    if it == null {{ script.ScriptValue.Null }} else {{ run.hold(\"{name}\", __{name}Held(it)) }}\nfun __{lower}Held(run: script.RunState, handle: script.ScriptValue): Result<any {name}, String> {{\n    let held = run.held(handle)? as? __{name}Held\n    return if held == null {{ Err(\"expected a `{name}`\") }} else {{ Ok(held.it) }}\n}}\n"
    )
}

/// The function of each `@ScriptApi` trait of `parse`, as text.
pub(crate) fn script_api_functions(parse: &dovy_syntax::Parse) -> String {
    let decls: Vec<SyntaxNode> = parse.tree().decls().collect();
    let mut out = String::new();
    // The traits scripts may hold by a handle, and those a method names.
    let marked: Vec<String> = decls
        .iter()
        .filter(|d| d.kind() == TRAIT_DECL && crate::web::annotation_named(d, "ScriptApi").is_some())
        .map(name_of)
        .collect();
    let mut held: Vec<String> = Vec::new();
    for decl in decls.iter().filter(|d| d.kind() == TRAIT_DECL) {
        let Some(ann) = crate::web::annotation_named(decl, "ScriptApi") else { continue };
        let trait_name = name_of(decl);
        let lower = lower_first(&trait_name);
        let api = annotation_arg(&ann, "name").map(|s| s.trim_matches('"').to_string()).unwrap_or(lower);
        let version = annotation_arg(&ann, "version").unwrap_or_else(|| "1".to_string());
        let vis = child(decl, VISIBILITY).map(|v| format!("{} ", v.text().to_string().trim())).unwrap_or_default();

        let methods = methods_of(decl);
        let mut docs: Vec<(String, String)> = vec![(String::new(), docs_of(decl))];
        docs.extend(methods.iter().map(|m| (m.name.clone(), m.docs.clone())));

        // The types they name, with those their fields and the methods of
        // their handles name.
        let mut needed: Vec<String> = Vec::new();
        for m in &methods {
            for (_, t) in &m.params {
                needed.extend(type_words(t));
            }
            needed.extend(type_words(&m.ret));
        }
        loop {
            let before = needed.len();
            let mut more = Vec::new();
            for d in decls.iter().filter(|d| needed.contains(&name_of(d))) {
                if d.kind() == VALUE_DECL {
                    for f in child(d, HEADER).iter().flat_map(|h| h.children()).filter(|n| n.kind() == FIELD) {
                        more.extend(type_words(&type_of(&f).unwrap_or_default()));
                    }
                } else if d.kind() == ENUM_DECL {
                    for f in d.descendants().filter(|n| n.kind() == VARIANT_FIELD) {
                        more.extend(type_words(&type_of(&f).unwrap_or_default()));
                    }
                } else if d.kind() == TRAIT_DECL && marked.contains(&name_of(d)) {
                    for m in methods_of(d) {
                        more.extend(m.params.iter().flat_map(|(_, t)| type_words(t)));
                        more.extend(type_words(&m.ret));
                    }
                }
            }
            for w in more {
                if !needed.contains(&w) {
                    needed.push(w);
                }
            }
            if needed.len() == before {
                break;
            }
        }
        let mut lines = vec![format!("    var api = script.ScriptApi(\"{api}\", version = {version})")];
        for d in &decls {
            let n = name_of(d);
            if !needed.contains(&n) {
                continue;
            }
            docs.push((n.clone(), docs_of(d)));
            if d.kind() == VALUE_DECL {
                let fields: Vec<String> = child(d, HEADER)
                    .iter()
                    .flat_map(|h| h.children())
                    .filter(|f| f.kind() == FIELD)
                    .map(|f| format!("\"{}: {}\"", name_of(&f), type_of(&f).unwrap_or_default()))
                    .collect();
                lines.push(format!("    api = api.record(\"{n}\", [{}])", fields.join(", ")));
            } else if d.kind() == ENUM_DECL {
                let variants: Vec<SyntaxNode> = d.descendants().filter(|v| v.kind() == VARIANT).collect();
                let cases: Vec<String> = variants
                    .iter()
                    .map(|v| {
                        let fields: Vec<String> = v
                            .children()
                            .filter(|f| f.kind() == VARIANT_FIELD)
                            .map(|f| format!("{}: {}", name_of(&f), type_of(&f).unwrap_or_default()))
                            .collect();
                        if fields.is_empty() {
                            format!("\"{}\"", name_of(v))
                        } else {
                            format!("\"{}({})\"", name_of(v), fields.join(", "))
                        }
                    })
                    .collect();
                lines.push(format!("    api = api.enumType(\"{n}\", [{}])", cases.join(", ")));
            }
        }
        // The API's own functions, then those of each handle.
        let handles: Vec<String> = marked.iter().filter(|h| needed.contains(h)).cloned().collect();
        let mut groups: Vec<(String, Vec<Method>)> = vec![(String::new(), methods)];
        for d in decls.iter().filter(|d| d.kind() == TRAIT_DECL && handles.contains(&name_of(d))) {
            let name = name_of(d);
            lines.push(format!("    api = api.handle(\"{name}\")"));
            let own = methods_of(d);
            docs.extend(own.iter().map(|m| (format!("{name}.{}", m.name), m.docs.clone())));
            if !held.contains(&name) {
                held.push(name.clone());
                let vis = child(d, VISIBILITY).map(|v| format!("{} ", v.text().to_string().trim())).unwrap_or_default();
                out.push_str(&handle_text(&name, &vis));
            }
            groups.push((name, own));
        }
        if groups.iter().any(|(_, ms)| ms.iter().any(|m| m.ret != "Unit")) {
            lines.push("    let types = api".to_string());
        }
        for (owner, methods) in &groups {
            for Method { name, params, ret, .. } in methods {
                let list: Vec<String> =
                    params.iter().map(|(n, t)| format!("\"{n}: {}\"", script_type(t, &handles))).collect();
                let result = if ret == "Unit" {
                    String::new()
                } else {
                    format!(", result = \"{}\"", script_type(ret, &handles))
                };
                // The argument 0 of a handle's function is the handle.
                let (head, first, on) = if owner.is_empty() {
                    (format!("function(\"{name}\""), 0, "impl")
                } else {
                    (format!("method(\"{owner}\", \"{name}\""), 1, "its")
                };
                lines.push(format!("    api = api.{head}, [{}]{result}) {{ call ->", list.join(", ")));
                if first == 1 {
                    lines.push(format!("        let its = __{}Held(call.run, call.args[0])?", lower_first(owner)));
                }
                let mut args = Vec::new();
                for (i, (_, t)) in params.iter().enumerate() {
                    lines.extend(taken(&format!("a{i}"), i + first, t, &handles));
                    args.push(format!("a{i}"));
                }
                let call = format!("{on}.{name}({})", args.join(", "));
                if ret == "Unit" {
                    lines.push(format!("        {call}"));
                    lines.push("        Ok(script.ScriptValue.Null)".to_string());
                } else if let Some((ok, _)) = result_parts(ret) {
                    let okv =
                        if ok == "Unit" { "script.ScriptValue.Null".to_string() } else { given("v", &ok, &handles) };
                    let bind = if ok == "Unit" { "_" } else { "v" };
                    lines.push(format!("        match {call} {{"));
                    lines.push(format!("            Ok({bind}) -> Ok(script.ScriptValue.ok({okv}))"));
                    lines.push(
                        "            Err(e) -> Ok(script.ScriptValue.err(script.ScriptValue.text(\"$e\")))".to_string(),
                    );
                    lines.push("        }".to_string());
                } else {
                    lines.push(format!("        Ok({})", given(&call, ret, &handles)));
                }
                lines.push("    }".to_string());
            }
        }
        for (name, text) in docs.iter().filter(|(_, text)| !text.is_empty()) {
            lines.push(format!("    api = api.documented(\"{name}\", \"{text}\")"));
        }
        lines.push("    return api".to_string());
        out.push_str(&format!(
            "\n// Generated from `@ScriptApi` on `{trait_name}` (chapter 31.3).\n{vis}fun {api}ScriptApi<T: {trait_name}>(impl: T): script.ScriptApi {{\n{}\n}}\n",
            lines.join("\n")
        ));
    }
    out
}

/// The class that lets a script implement each `@PluginInterface` trait of
/// `parse` (31.4): `<Trait>FromScript(source)`, marked `@ScriptAdapter` so
/// `ScriptHost.loadAs<any Trait>` finds it. Each method without a body
/// calls the script's function of its name; `problems` lists the methods
/// the script lacks or declares otherwise. compiler/src/hir/scriptapi.dovy
/// writes the same text.
pub(crate) fn script_adapters(parse: &dovy_syntax::Parse) -> String {
    let mut out = String::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
        if crate::web::annotation_named(&decl, "PluginInterface").is_none() {
            continue;
        }
        let trait_name = name_of(&decl);
        let vis = child(&decl, VISIBILITY).map(|v| format!("{} ", v.text().to_string().trim())).unwrap_or_default();
        let mut sigs = Vec::new();
        let mut methods = Vec::new();
        for fun in child(&decl, BODY).iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
            let statik = child(&fun, MODIFIERS).is_some_and(|m| m.text().to_string().contains("static"));
            if statik
                || child(&fun, RECEIVER).is_some()
                || child(&fun, TYPE_PARAMS).is_some()
                || child(&fun, FUN_BODY).is_some()
            {
                continue;
            }
            let name = name_of(&fun);
            let params: Vec<(String, String)> = child(&fun, PARAM_LIST)
                .iter()
                .flat_map(|l| l.children())
                .filter(|n| n.kind() == PARAM)
                .map(|p| (name_of(&p), type_of(&p).unwrap_or_default()))
                .collect();
            let ret = child(&fun, RET_TYPE).and_then(|r| type_of(&r)).unwrap_or_else(|| "Unit".to_string());
            let types: Vec<String> = params.iter().map(|(_, t)| t.clone()).collect();
            sigs.push(format!("\"{name}\", \"({}) -> {ret}\"", types.join(", ")));
            let list: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
            let args: Vec<String> =
                params.iter().map(|(n, t)| format!("script.adapterArgument(source, {n}, \"{t}\")")).collect();
            let head = if ret == "Unit" {
                format!("    fun {name}({}) {{", list.join(", "))
            } else {
                format!("    fun {name}({}): {ret} {{", list.join(", "))
            };
            let mut lines = vec![
                head,
                format!(
                    "        let r: Result<{ret}, script.ScriptFailure> = script.adapterResult(source.call(\"{name}\", [{}]), \"{name}\")",
                    args.join(", ")
                ),
            ];
            if ret == "Unit" {
                lines.push("        match r {".to_string());
                lines.push("            Ok(_) -> {}".to_string());
            } else {
                lines.push("        return match r {".to_string());
                lines.push("            Ok(v) -> v".to_string());
            }
            lines.push(format!(
                "            Err(e) -> fail(\"the script `${{source.name}}` failed in `{name}`: ${{e.text}}\")"
            ));
            lines.push("        }".to_string());
            lines.push("    }".to_string());
            methods.push(lines.join("\n"));
        }
        out.push_str(&format!(
            "\n// Generated from `@PluginInterface` on `{trait_name}` (chapter 31.4): a script that implements it.\n@ScriptAdapter\n{vis}class {trait_name}FromScript(pub source: script.Script) : {trait_name} {{\n    pub get problems: List<String> = script.adapterProblems(source, [{}])\n{}\n}}\n",
            sigs.join(", "),
            methods.join("\n")
        ));
    }
    out
}

/// What `@ScriptApi` and `@PluginInterface` add to a file, with
/// `import script` when the file does not import it.
pub(crate) fn script_generated(parse: &dovy_syntax::Parse) -> String {
    let mut out = script_api_functions(parse) + &script_adapters(parse);
    let imported = parse.text().lines().any(|l| l.trim() == "import script");
    if !out.is_empty() && !imported {
        out.push_str("import script\n");
    }
    out
}
