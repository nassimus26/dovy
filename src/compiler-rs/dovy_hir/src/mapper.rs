// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Mappers (chapter 24.11): a trait marked `@Mapper` gets a class
//! `<Trait>Impl()` written at the end of its file, whose methods copy one
//! type into another. Each field of the result is given, in this order, by
//! a rule of `@Map("field = path")` or `@Map("field = method()")`, by the
//! source's field of the same name, or by its default when `@Ignore` names
//! it; anything else is an error naming the field. A value whose type
//! differs is converted by the mapper's own method from the one type to
//! the other, element by element for lists and sets, through a null
//! check for nullables, and by variant name for enums.
//! `src/compiler/src/hir/mappers.dovy` is the same in Dovy.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::repo::{arg_strings_of, is_type, name_of, params_of};
use crate::web::annotation_named;

/// A field of a value or class, as written.
struct TField {
    name: String,
    ty: String,
    default: bool,
}

/// The fields of the value or class `name` of `files`, in order.
fn fields_of(files: &[Parse], name: &str) -> Option<Vec<TField>> {
    for parse in files {
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) || name_of(&decl).as_deref() != Some(name) {
                continue;
            }
            let header = decl.children().find(|n| n.kind() == HEADER)?;
            let mut out = Vec::new();
            for f in header.children().filter(|n| matches!(n.kind(), FIELD | PARAM)) {
                let Some(fname) = name_of(&f) else { continue };
                let ty = f.children().find(is_type).map(|t| plain(&t.text().to_string())).unwrap_or_default();
                let default = crate::collect::initializer(&f).is_some();
                out.push(TField { name: fname, ty, default });
            }
            return Some(out);
        }
    }
    None
}

/// The variants of the enum `name` of `files`, each with whether it has
/// fields, or `None` when `name` is not an enum.
fn variants_of(files: &[Parse], name: &str) -> Option<Vec<(String, bool)>> {
    for parse in files {
        for decl in parse.tree().decls() {
            if decl.kind() != ENUM_DECL || name_of(&decl).as_deref() != Some(name) {
                continue;
            }
            let mut out = Vec::new();
            let body = decl.children().find(|n| n.kind() == BODY);
            for list in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == VARIANT_LIST) {
                for v in list.children().filter(|n| n.kind() == VARIANT) {
                    let Some(vname) = name_of(&v) else { continue };
                    out.push((vname, v.children().any(|n| n.kind() == VARIANT_FIELD)));
                }
            }
            return Some(out);
        }
    }
    None
}

/// A type as written, without spaces.
fn plain(ty: &str) -> String {
    ty.chars().filter(|c| !c.is_whitespace()).collect()
}

/// A method of the mapper: its name, parameters and result.
struct Method {
    name: String,
    params: Vec<(String, String, bool)>,
    ret: String,
    body: bool,
    rules: Vec<(String, String)>,
    ignored: Vec<String>,
    ignored_sources: Vec<String>,
    inverse: Option<String>,
    at: TextRange,
}

fn methods_of(decl: &SyntaxNode) -> Vec<Method> {
    let mut out = Vec::new();
    let body = decl.children().find(|n| n.kind() == BODY);
    for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
        let Some(name) = name_of(&fun) else { continue };
        let at = fun.children().find(|n| n.kind() == NAME).map(|n| n.text_range()).unwrap_or(fun.text_range());
        let ret = fun.children().find(|n| n.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
        let ret = plain(ret.trim().trim_start_matches(':'));
        let list = fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children());
        let params = list
            .filter(|n| n.kind() == PARAM)
            .filter_map(|p| {
                let n = p.children().find(|n| n.kind() == NAME)?.text().to_string();
                let ty = p.children().find(is_type).map(|t| plain(&t.text().to_string())).unwrap_or_default();
                Some((n, ty, annotation_named(&p, "Target").is_some()))
            })
            .collect();
        let mut rules = Vec::new();
        if let Some(a) = annotation_named(&fun, "Map") {
            for r in arg_strings_of(&a) {
                if let Some((to, from)) = r.split_once('=') {
                    rules.push((to.trim().to_string(), from.trim().to_string()));
                } else {
                    rules.push((r.trim().to_string(), String::new()));
                }
            }
        }
        let strings = |n: &str| annotation_named(&fun, n).map(|a| arg_strings_of(&a)).unwrap_or_default();
        out.push(Method {
            name,
            params,
            ret,
            body: fun.children().any(|n| n.kind() == FUN_BODY),
            rules,
            ignored: strings("Ignore"),
            ignored_sources: strings("IgnoreSource"),
            inverse: strings("InverseOf").into_iter().next(),
            at,
        });
    }
    out
}

/// What the generated class of one mapper is written from.
struct Writer<'a> {
    files: &'a [Parse],
    methods: &'a [Method],
    /// Helpers for nullable conversions, written once each.
    helpers: Vec<String>,
    /// Conversions that cannot be written, as errors.
    problems: Vec<String>,
}

impl Writer<'_> {
    /// `expr`, of type `from`, as a `to`: copied, or converted by a method
    /// of the mapper, element by element for a list.
    fn convert(&mut self, expr: &str, from: &str, to: &str) -> Option<String> {
        if from == to || format!("{from}?") == to {
            return Some(expr.to_string());
        }
        if let Some(m) =
            self.methods.iter().find(|m| m.params.len() == 1 && m.params[0].1 == from && m.ret == to && !m.params[0].2)
        {
            return Some(format!("{}({expr})", m.name));
        }
        // `type Port = Int where ...` is an `Int`, and what a `Port` field
        // is given is checked there (32.2).
        let (a, b) = (crate::conds::unaliased(self.files, from), crate::conds::unaliased(self.files, to));
        if (a.as_str(), b.as_str()) != (from, to) {
            return self.convert(expr, &a, &b);
        }
        let inner = |t: &str, c: &str| t.strip_prefix(c).and_then(|t| t.strip_suffix('>')).map(str::to_string);
        for (fc, tc) in [("List<", "List<"), ("Set<", "Set<"), ("List<", "Set<"), ("Set<", "List<")] {
            if let (Some(a), Some(b)) = (inner(from, fc), inner(to, tc)) {
                let list = if fc == "Set<" { format!("{expr}.elements") } else { expr.to_string() };
                let mapped = if a == b { list } else { format!("{list}.map {{ {} }}", self.convert("it", &a, &b)?) };
                return Some(if tc == "Set<" { format!("Set.of({mapped})") } else { mapped });
            }
        }
        if let Some(vs) = variants_of(self.files, from) {
            if to == "String" {
                return Some(format!("\"${{{expr}}}\""));
            }
            let ws = variants_of(self.files, to)?;
            let mut arms = String::new();
            for (v, fields) in &vs {
                if *fields || ws.iter().all(|(w, wf)| w != v || *wf) {
                    self.problems
                        .push(format!("`{from}.{v}` has no variant without fields of the same name in `{to}`"));
                    return Some(expr.to_string());
                }
                arms.push_str(&format!("            {from}.{v} -> {to}.{v}\n"));
            }
            let name = format!("__map{}To{}", ident(from), ident(to));
            if !self.helpers.iter().any(|h| h.contains(&format!("fun {name}("))) {
                self.helpers.push(format!(
                    "    fun {name}(x: {from}): {to} {{\n        return match x {{\n{arms}        }}\n    }}\n"
                ));
            }
            return Some(format!("{name}({expr})"));
        }
        if let (Some(a), Some(b)) = (from.strip_suffix('?'), to.strip_suffix('?')) {
            let each = self.convert("x", a, b)?;
            let name = format!("__map{}To{}", ident(a), ident(b));
            if !self.helpers.iter().any(|h| h.contains(&format!("fun {name}("))) {
                self.helpers.push(format!(
                    "    fun {name}(x: {from}): {to} {{\n        if x == null {{\n            return null\n        }}\n        return {each}\n    }}\n"
                ));
            }
            return Some(format!("{name}({expr})"));
        }
        None
    }
}

/// A type as part of a name: `List<Line>?` is `ListLineOrNull`.
fn ident(t: &str) -> String {
    t.replace('?', "OrNull").chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The type a path reads in `source` (a type name), or why it cannot.
fn path_type(files: &[Parse], start: &str, path: &[&str]) -> Result<String, String> {
    let mut ty = start.to_string();
    for (i, seg) in path.iter().enumerate() {
        let base = ty.trim_end_matches('?').to_string();
        let fields = fields_of(files, &base)
            .ok_or_else(|| format!("`{}` is a `{ty}`, whose fields a mapper cannot read", path[..i].join(".")))?;
        let f = fields.iter().find(|f| f.name == *seg).ok_or_else(|| {
            let names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
            match crate::repo::closest_field_name(seg, &names) {
                Some(c) => format!("`{base}` has no field `{seg}`; did you mean `{c}`?"),
                None => format!("`{base}` has no field `{seg}`"),
            }
        })?;
        ty = f.ty.clone();
    }
    Ok(ty)
}

/// The body of one mapping method, or the error found.
fn body(w: &mut Writer, mapper: &str, m: &Method, strict: bool) -> Result<String, String> {
    let fname = &m.name;
    let target_param = m.params.iter().find(|p| p.2);
    let sources: Vec<&(String, String, bool)> = m.params.iter().filter(|p| !p.2).collect();
    if sources.is_empty() {
        return Err(format!("`{fname}` maps from its parameters, and has none to map from"));
    }
    let target = m.ret.clone();
    let tfields = fields_of(w.files, &target)
        .ok_or_else(|| format!("`{fname}` returns `{target}`, which is not a value or class of this program"))?;
    if let Some(t) = target_param
        && t.1 != target
    {
        return Err(format!(
            "`{fname}`: its `@Target` parameter `{}` is a `{}`, and it returns a `{target}`",
            t.0, t.1
        ));
    }
    let mut source_fields = Vec::new();
    for s in &sources {
        let fs = fields_of(w.files, &s.1).ok_or_else(|| {
            format!("`{fname}`: its parameter `{}` is a `{}`, which is not a value or class of this program", s.0, s.1)
        })?;
        source_fields.push(fs);
    }
    // The rules, with those of the inverse method turned around.
    let mut rules = m.rules.clone();
    if let Some(inv) = &m.inverse {
        let other = w
            .methods
            .iter()
            .find(|o| &o.name == inv)
            .ok_or_else(|| format!("`{fname}` is the inverse of `{inv}`, which `{mapper}` has not"))?;
        for (to, from) in &other.rules {
            let head = from.split('.').next().unwrap_or_default();
            if from.ends_with("()") || !tfields.iter().any(|f| f.name == head) {
                continue;
            }
            if from.contains('.') || to.contains('.') {
                return Err(format!(
                    "`{fname}` cannot turn `{to} = {from}` of `{inv}` around: give the field its own rule in `@Map`"
                ));
            }
            if !rules.iter().any(|(t, _)| t == from) {
                rules.push((from.clone(), to.clone()));
            }
        }
    }
    for (to, _) in &rules {
        if !tfields.iter().any(|f| &f.name == to) {
            return Err(format!("`{fname}`: `@Map` names `{to}`, which `{target}` has not"));
        }
    }
    for i in &m.ignored {
        let Some(f) = tfields.iter().find(|f| &f.name == i) else {
            return Err(format!("`{fname}`: `@Ignore` names `{i}`, which `{target}` has not"));
        };
        if !f.default && target_param.is_none() {
            return Err(format!("`{fname}`: `@Ignore` leaves `{i}` to its default, and `{target}` gives it none"));
        }
    }
    let mut used: Vec<(usize, String)> = Vec::new();
    let mut args = Vec::new();
    for f in &tfields {
        if m.ignored.contains(&f.name) {
            continue;
        }
        // What gives the field: an expression and its type.
        let given: Option<(String, String)> = if let Some((_, from)) = rules.iter().find(|(t, _)| t == &f.name) {
            if let Some(method) = from.strip_suffix("()") {
                let Some(called) = w.methods.iter().find(|o| o.name == method) else {
                    return Err(format!("`{fname}`: `@Map` calls `{method}`, which `{mapper}` has not"));
                };
                let names: Vec<String> = sources.iter().map(|s| s.0.clone()).collect();
                Some((format!("{method}({})", names.join(", ")), called.ret.clone()))
            } else {
                let segs: Vec<&str> = from.split('.').collect();
                let (k, rest) = match sources.iter().position(|s| s.0 == segs[0]) {
                    Some(k) if segs.len() > 1 => (k, &segs[1..]),
                    _ => (0, &segs[..]),
                };
                if sources.len() > 1 && rest.len() == segs.len() {
                    return Err(format!(
                        "`{fname}`: `@Map` reads `{from}`, and with several sources a path starts with the parameter's name"
                    ));
                }
                let ty = path_type(w.files, &sources[k].1, rest).map_err(|e| format!("`{fname}`: {e}"))?;
                used.push((k, rest[0].to_string()));
                Some((format!("{}.{}", sources[k].0, rest.join(".")), ty))
            }
        } else {
            let found: Vec<usize> =
                (0..sources.len()).filter(|k| source_fields[*k].iter().any(|s| s.name == f.name)).collect();
            if found.len() > 1 {
                return Err(format!(
                    "`{fname}`: `{}` is a field of `{}` and of `{}`: say which with `@Map(\"{} = {}.{}\")`",
                    f.name, sources[found[0]].0, sources[found[1]].0, f.name, sources[found[0]].0, f.name
                ));
            }
            found.first().map(|k| {
                used.push((*k, f.name.clone()));
                let s = source_fields[*k].iter().find(|s| s.name == f.name).unwrap();
                (format!("{}.{}", sources[*k].0, f.name), s.ty.clone())
            })
        };
        match given {
            Some((expr, ty)) => {
                let value = w.convert(&expr, &ty, &f.ty);
                if let Some(p) = w.problems.pop() {
                    return Err(format!("`{fname}`: {p}"));
                }
                let Some(value) = value else {
                    return Err(format!(
                        "`{fname}`: `{}` of `{target}` is a `{}`, and `{expr}` a `{ty}`: add a method to `{mapper}` from `{ty}` to `{}`",
                        f.name, f.ty, f.ty
                    ));
                };
                args.push(format!("{} = {value}", f.name));
            }
            None if target_param.is_some() => {}
            None => {
                let mut names = Vec::new();
                for fs in &source_fields {
                    names.extend(fs.iter().map(|s| s.name.clone()));
                }
                let near = crate::repo::closest_field_name(&f.name, &names);
                return Err(match near {
                    Some(n) => format!(
                        "`{fname}`: nothing gives `{}` of `{target}`; did you mean `@Map(\"{} = {n}\")`? Or leave it to its default with `@Ignore(\"{}\")`",
                        f.name, f.name, f.name
                    ),
                    None => format!(
                        "`{fname}`: nothing gives `{}` of `{target}`: map it with `@Map(\"{} = ...\")`, or leave it to its default with `@Ignore(\"{}\")`",
                        f.name, f.name, f.name
                    ),
                });
            }
        }
    }
    if strict {
        for (k, fs) in source_fields.iter().enumerate() {
            for s in fs {
                let named = format!("{}.{}", sources[k].0, s.name);
                if !used.iter().any(|(j, n)| *j == k && n == &s.name)
                    && !m.ignored_sources.iter().any(|i| i == &s.name || i == &named)
                {
                    return Err(format!(
                        "`{fname}`: `{mapper}` is strict, and no field of `{target}` takes `{}` of `{}`: map it, or name it in `@IgnoreSource(\"{}\")`",
                        s.name, sources[k].1, s.name
                    ));
                }
            }
        }
    }
    Ok(match target_param {
        Some(t) if args.is_empty() => format!("return {}", t.0),
        Some(t) => format!("return {}.copy({})", t.0, args.join(", ")),
        None => format!("return {target}({})", args.join(", ")),
    })
}

/// The class of each `@Mapper` trait of `parse`, and the errors found.
pub(crate) fn mapper_classes(parse: &Parse, files: &[Parse], errors: &mut Vec<(TextRange, String)>) -> String {
    let mut out = String::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
        let Some(a) = annotation_named(&decl, "Mapper") else { continue };
        let Some(name) = name_of(&decl) else { continue };
        let strict = a.text().to_string().replace(' ', "").contains("strict=true");
        let methods = methods_of(&decl);
        let mut w = Writer { files, methods: &methods, helpers: Vec::new(), problems: Vec::new() };
        let mut written = Vec::new();
        for m in methods.iter().filter(|m| !m.body) {
            let sig = format!("    pub fun {}({}): {}", m.name, params_of_method(&decl, &m.name).join(", "), m.ret);
            match body(&mut w, &name, m, strict) {
                Ok(b) => written.push(format!("{sig} {{\n        {b}\n    }}\n")),
                Err(message) => {
                    errors.push((m.at, message));
                    written.push(format!("{sig} {{\n        fail(\"not generated\")\n    }}\n"));
                }
            }
        }
        written.extend(w.helpers);
        out.push_str(&format!(
            "\n// Generated for `@Mapper` on `{name}` (chapter 24.11), a component of `wire` (24.4).\n@Component\npub class {name}Impl() : {name} {{\n{}}}\n",
            written.join("\n")
        ));
    }
    out
}

/// The parameters of the method `name` of a trait, as written, without
/// their annotations.
fn params_of_method(decl: &SyntaxNode, name: &str) -> Vec<String> {
    let body = decl.children().find(|n| n.kind() == BODY);
    for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
        if name_of(&fun).as_deref() == Some(name) {
            return params_of(&fun).into_iter().map(|p| p.text).collect();
        }
    }
    Vec::new()
}
