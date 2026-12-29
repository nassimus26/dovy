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

/// The function of each `@ScriptApi` trait of `parse`, as text.
pub(crate) fn script_api_functions(parse: &dovy_syntax::Parse) -> String {
    let decls: Vec<SyntaxNode> = parse.tree().decls().collect();
    let mut out = String::new();
    for decl in decls.iter().filter(|d| d.kind() == TRAIT_DECL) {
        let Some(ann) = crate::web::annotation_named(decl, "ScriptApi") else { continue };
        let trait_name = name_of(decl);
        let mut lower = trait_name.clone();
        if let Some(c) = lower.get(0..1) {
            lower.replace_range(0..1, &c.to_lowercase());
        }
        let api = annotation_arg(&ann, "name").map(|s| s.trim_matches('"').to_string()).unwrap_or(lower);
        let version = annotation_arg(&ann, "version").unwrap_or_else(|| "1".to_string());
        let vis = child(decl, VISIBILITY).map(|v| format!("{} ", v.text().to_string().trim())).unwrap_or_default();

        // The methods: name, parameters as `name: Type`, result.
        let mut methods: Vec<(String, Vec<(String, String)>, String)> = Vec::new();
        let mut docs: Vec<(String, String)> = vec![(String::new(), docs_of(decl))];
        for fun in child(decl, BODY).iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
            let statik = child(&fun, MODIFIERS).is_some_and(|m| m.text().to_string().contains("static"));
            if statik || child(&fun, RECEIVER).is_some() || child(&fun, TYPE_PARAMS).is_some() {
                continue;
            }
            let params: Vec<(String, String)> = child(&fun, PARAM_LIST)
                .iter()
                .flat_map(|l| l.children())
                .filter(|n| n.kind() == PARAM)
                .map(|p| (name_of(&p), type_of(&p).unwrap_or_default()))
                .collect();
            let ret = child(&fun, RET_TYPE).and_then(|r| type_of(&r)).unwrap_or_else(|| "Unit".to_string());
            docs.push((name_of(&fun), docs_of(&fun)));
            methods.push((name_of(&fun), params, ret));
        }

        // The value and enum types they name, with those their fields name.
        let mut needed: Vec<String> = Vec::new();
        for (_, params, ret) in &methods {
            for (_, t) in params {
                needed.extend(type_words(t));
            }
            needed.extend(type_words(ret));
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
        if methods.iter().any(|(_, _, r)| r != "Unit") {
            lines.push("    let types = api".to_string());
        }
        for (name, params, ret) in &methods {
            let list: Vec<String> = params.iter().map(|(n, t)| format!("\"{n}: {t}\"")).collect();
            let result = if ret == "Unit" { String::new() } else { format!(", result = \"{ret}\"") };
            lines.push(format!("    api = api.function(\"{name}\", [{}]{result}) {{ call ->", list.join(", ")));
            let mut args = Vec::new();
            for (i, (_, t)) in params.iter().enumerate() {
                lines.push(format!("        let a{i} = script.argument<{t}>(call, {i})?"));
                args.push(format!("a{i}"));
            }
            let call = format!("impl.{name}({})", args.join(", "));
            if ret == "Unit" {
                lines.push(format!("        {call}"));
                lines.push("        Ok(script.ScriptValue.Null)".to_string());
            } else if let Some((ok, _)) = result_parts(ret) {
                let okv = if ok == "Unit" {
                    "script.ScriptValue.Null".to_string()
                } else {
                    format!("types.encode(v, \"{ok}\")")
                };
                let bind = if ok == "Unit" { "_" } else { "v" };
                lines.push(format!("        match {call} {{"));
                lines.push(format!("            Ok({bind}) -> Ok(script.ScriptValue.ok({okv}))"));
                lines.push(
                    "            Err(e) -> Ok(script.ScriptValue.err(script.ScriptValue.text(\"$e\")))".to_string(),
                );
                lines.push("        }".to_string());
            } else {
                lines.push(format!("        Ok(types.encode({call}, \"{ret}\"))"));
            }
            lines.push("    }".to_string());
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
