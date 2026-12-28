// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Configuration metadata (chapter 24.3): every setting the program's
//! `@Derive(Config)` types read, with its type, default, documentation,
//! bounds, environment variable and option, read from the checked
//! program and its source. Spring Boot gets the same from an annotation
//! processor run on one module at a time; here the compiler sees the
//! whole program, its dependencies included.

use dovy_hir::{AdtId, AdtKind, Annotated, Hir, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxNode, TextRange};
use serde_json::{Value, json};

/// A source file as the metadata reads it.
pub struct Source {
    pub root: SyntaxNode,
    /// A file of the standard library.
    pub library: bool,
}

/// The type of a setting.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Str,
    Duration,
    /// A size in bytes with its unit, `memory.ByteSize`.
    ByteSize,
    /// `time.Date`, `time.Instant` and `http.Url`, each written as its text.
    Date,
    Instant,
    Url,
    /// An enum, by the names of its variants, then of those that hold
    /// values: each is written as a table of one key, its name.
    Enum(Vec<String>, Vec<String>),
    List(Box<Kind>),
    /// A table whose keys are the program's, not the type's.
    Map(Box<Kind>),
    Other,
}

impl Kind {
    pub fn describe(&self) -> String {
        match self {
            Kind::Bool => "a Bool (`true` or `false`)".into(),
            Kind::Int => "a whole number".into(),
            Kind::Float => "a number".into(),
            Kind::Str => "a string".into(),
            Kind::Duration => "a duration (`90s`, `5min`, `1h30min`, `250ms`)".into(),
            Kind::ByteSize => "a size in bytes (`512KB`, `10MiB`, `4096`)".into(),
            Kind::Date => "a date (`2026-12-09`)".into(),
            Kind::Instant => "an instant (`2026-12-09T10:15:30Z`)".into(),
            Kind::Url => "a URL (`https://host/path`)".into(),
            Kind::Enum(v, _) => format!("one of {}", v.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", ")),
            Kind::List(k) => format!("a list of {}", k.short()),
            Kind::Map(k) => format!("a table of {}", k.short()),
            Kind::Other => "a value".into(),
        }
    }

    fn short(&self) -> String {
        match self {
            Kind::Bool => "Bool".into(),
            Kind::Int => "whole numbers".into(),
            Kind::Float => "numbers".into(),
            Kind::Str => "strings".into(),
            Kind::Duration => "durations".into(),
            Kind::ByteSize => "sizes in bytes".into(),
            Kind::Date => "dates".into(),
            Kind::Instant => "instants".into(),
            Kind::Url => "URLs".into(),
            Kind::Enum(..) => "names".into(),
            Kind::List(_) => "lists".into(),
            Kind::Map(_) => "tables".into(),
            Kind::Other => "values".into(),
        }
    }
}

/// One setting.
#[derive(Debug, Clone)]
pub struct Prop {
    /// The keys from the top of the file: `pool.maxSize`.
    pub path: Vec<String>,
    pub kind: Kind,
    /// The type as Dovy writes it.
    pub ty: String,
    pub default: Option<String>,
    pub doc: Option<String>,
    pub hidden: bool,
    /// The hidden fields of the values it holds, by their paths, where `*`
    /// is the name of any entry: `pools.*.password`.
    pub hidden_in: Vec<Vec<String>>,
    pub required: bool,
    pub min: Option<i128>,
    pub max: Option<i128>,
    /// Old keys still read, with a warning (`@Renamed`).
    pub renamed: Vec<Vec<String>>,
    pub deprecated: Option<String>,
    /// Keeps its start-up value when the configuration is reloaded.
    pub fixed: bool,
    pub env: String,
    /// The type that declares it.
    pub owner: String,
    /// Where the field is declared: file and name.
    pub def: Option<(usize, TextRange)>,
    /// The field: its type and index.
    pub field: Option<(AdtId, usize)>,
    /// The key is the field's own name (no `@Name`, no `@Naming`).
    pub follows_name: bool,
    /// Declared by the standard library (`sql.DataSourceConfig`), which a
    /// program may import without reading its table.
    pub library: bool,
}

/// A table of settings: a nested configuration value.
#[derive(Debug, Clone)]
pub struct Group {
    pub path: Vec<String>,
    pub ty: String,
    pub doc: Option<String>,
    pub def: Option<(usize, TextRange)>,
    pub field: Option<(AdtId, usize)>,
    pub follows_name: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub props: Vec<Prop>,
    pub groups: Vec<Group>,
}

impl Prop {
    /// Whether what is at `path`, this setting or a part of it, is hidden.
    pub fn hides(&self, path: &[String]) -> bool {
        self.hidden || self.hidden_in.iter().any(|h| under(h, path))
    }
}

/// Whether `path` is what `pattern` names, or a part of it. A `*` stands
/// for one name or more: an entry's may hold dots.
fn under(pattern: &[String], path: &[String]) -> bool {
    match (pattern.split_first(), path.split_first()) {
        (None, _) => true,
        (_, None) => false,
        (Some((star, rest)), Some(_)) if star == "*" => (1..=path.len()).any(|k| under(rest, &path[k..])),
        (Some((a, rest)), Some((b, more))) => norm(a) == norm(b) && under(rest, more),
    }
}

/// `maxSize`, `max-size`, `max_size` and `MAX_SIZE` are the same key.
pub fn norm(key: &str) -> String {
    key.chars().filter(|c| *c != '-' && *c != '_').flat_map(char::to_lowercase).collect()
}

pub fn norm_path(path: &[String]) -> Vec<String> {
    path.iter().map(|k| norm(k)).collect()
}

/// A camel-case name in another style, as the `json` package's `rename`.
pub fn rename(name: &str, style: &str) -> String {
    if style == "Camel" {
        return name.to_string();
    }
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if style == "Pascal" {
            if i == 0 {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
            continue;
        }
        let sep = if style == "Kebab" { '-' } else { '_' };
        if c.is_ascii_uppercase() && i > 0 {
            out.push(sep);
        }
        if style == "ScreamingSnake" {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// A kebab-case key back in camel case: `max-size` is `maxSize`.
pub fn rename_back(key: &str) -> String {
    let lower;
    let key = if key.chars().any(|c| c.is_ascii_lowercase()) {
        key
    } else {
        lower = key.to_ascii_lowercase();
        &lower
    };
    let mut out = String::new();
    let mut up = false;
    for c in key.chars() {
        if c == '-' || c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

impl Prop {
    /// The key as files are recommended to write it: `pool.max-size`.
    pub fn kebab(&self) -> String {
        self.path.iter().map(|k| rename(k, "Kebab")).collect::<Vec<_>>().join(".")
    }
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        self.props.is_empty()
    }

    /// The setting at `path`, however its keys are spelled.
    pub fn prop(&self, path: &[String]) -> Option<&Prop> {
        let n = norm_path(path);
        self.props.iter().find(|p| norm_path(&p.path) == n)
    }

    /// The setting an old key names (`@Renamed`).
    pub fn renamed(&self, path: &[String]) -> Option<&Prop> {
        let n = norm_path(path);
        self.props.iter().find(|p| p.renamed.iter().any(|r| norm_path(r) == n))
    }

    /// The keys a field is read under (one for each place its type is
    /// used), and whether each follows the field's name.
    pub fn keys_of_field(&self, adt: AdtId, index: usize) -> Vec<(Vec<String>, bool)> {
        let id = Some((adt, index));
        self.props
            .iter()
            .filter(|p| p.field == id)
            .map(|p| (p.path.clone(), p.follows_name))
            .chain(self.groups.iter().filter(|g| g.field == id).map(|g| (g.path.clone(), g.follows_name)))
            .collect()
    }

    pub fn group(&self, path: &[String]) -> Option<&Group> {
        let n = norm_path(path);
        self.groups.iter().find(|g| norm_path(&g.path) == n)
    }

    /// The setting that `path` goes inside: an entry of a map, a part of a
    /// list's items or of a variant.
    pub fn above(&self, path: &[String]) -> Option<&Prop> {
        let n = norm_path(path);
        self.props.iter().find(|p| n.len() > p.path.len() && n[..p.path.len()] == norm_path(&p.path)[..])
    }

    /// The keys right under `table`: settings and tables, each once.
    pub fn children(&self, table: &[String]) -> Vec<(String, Option<&Prop>, Option<&Group>)> {
        let t = norm_path(table);
        let mut out: Vec<(String, Option<&Prop>, Option<&Group>)> = Vec::new();
        for p in &self.props {
            if p.path.len() > t.len() && norm_path(&p.path[..t.len()]) == t {
                let name = p.path[t.len()].clone();
                if out.iter().any(|(n, _, _)| norm(n) == norm(&name)) {
                    continue;
                }
                if p.path.len() == t.len() + 1 {
                    out.push((name, Some(p), None));
                } else {
                    let g = self.group(&p.path[..t.len() + 1]);
                    out.push((name, None, g));
                }
            }
        }
        out
    }

    /// The JSON the `dovy config metadata` command writes.
    pub fn to_json(&self, files: &[String]) -> Value {
        let place = |d: &Option<(usize, TextRange)>| {
            d.map(|(f, r)| json!({ "file": files.get(f).cloned().unwrap_or_default(), "offset": u32::from(r.start()) }))
        };
        json!({
            "groups": self.groups.iter().map(|g| json!({
                "name": g.path.join("."),
                "type": g.ty,
                "description": g.doc,
                "source": place(&g.def),
            })).collect::<Vec<_>>(),
            "properties": self.props.iter().map(|p| {
                let mut v = json!({
                    "name": p.path.join("."),
                    "key": p.kebab(),
                    "type": p.ty,
                    "description": p.doc,
                    "defaultValue": p.default,
                    "required": p.required,
                    "hidden": p.hidden,
                    "env": p.env,
                    "option": format!("--{}", p.kebab()),
                    "sourceType": p.owner,
                    "source": place(&p.def),
                });
                if let Kind::Enum(vs, _) = &p.kind {
                    v["values"] = json!(vs);
                }
                if p.min.is_some() || p.max.is_some() {
                    v["min"] = json!(p.min.map(|x| x as i64));
                    v["max"] = json!(p.max.map(|x| x as i64));
                }
                if !p.renamed.is_empty() {
                    v["renamedFrom"] = json!(p.renamed.iter().map(|r| r.join(".")).collect::<Vec<_>>());
                }
                if let Some(d) = &p.deprecated {
                    v["deprecation"] = json!({ "reason": d });
                }
                if p.fixed {
                    v["fixed"] = json!(true);
                }
                v
            }).collect::<Vec<_>>(),
        })
    }

    /// A JSON Schema (draft 2020-12) for one configuration file.
    pub fn schema(&self) -> Value {
        fn kind_schema(k: &Kind) -> Value {
            match k {
                Kind::Bool => json!({ "type": "boolean" }),
                Kind::Int => json!({ "type": "integer" }),
                Kind::Float => json!({ "type": "number" }),
                Kind::Str => json!({ "type": "string" }),
                Kind::Other => json!({}),
                Kind::Duration => {
                    json!({ "type": ["string", "integer"], "pattern": "^\\s*(\\d+(\\.\\d+)?\\s*(ns|us|µs|ms|s|min|h|d))+\\s*$" })
                }
                Kind::ByteSize => {
                    json!({ "type": ["string", "integer"], "pattern": "^\\s*[0-9_]+(\\.[0-9]+)?\\s*([kKmMgGtTpP][iI]?)?[bB]?\\s*$" })
                }
                Kind::Date => json!({ "type": "string", "format": "date" }),
                Kind::Instant => json!({ "type": "string", "format": "date-time" }),
                Kind::Url => json!({ "type": "string", "format": "uri" }),
                Kind::Enum(v, holding) if holding.is_empty() => json!({ "enum": v }),
                Kind::Enum(v, holding) => {
                    let plain: Vec<&String> = v.iter().filter(|n| !holding.contains(n)).collect();
                    let held: serde_json::Map<String, Value> =
                        holding.iter().map(|n| (n.clone(), json!({ "type": "object" }))).collect();
                    json!({ "anyOf": [
                        { "enum": plain },
                        { "type": "object", "properties": held, "additionalProperties": false,
                          "minProperties": 1, "maxProperties": 1 },
                    ] })
                }
                Kind::List(e) => json!({ "type": "array", "items": kind_schema(e) }),
                Kind::Map(e) => json!({ "type": "object", "additionalProperties": kind_schema(e) }),
            }
        }
        let mut root = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": { "dovy": { "type": "object" } },
            "additionalProperties": false,
        });
        for p in &self.props {
            let mut at = &mut root;
            for (i, k) in p.path.iter().enumerate() {
                let key = rename(k, "Kebab");
                let props = at["properties"].as_object_mut().map(|_| ()).is_some();
                if !props {
                    at["type"] = json!("object");
                    at["properties"] = json!({});
                    at["additionalProperties"] = json!(false);
                }
                if i + 1 == p.path.len() {
                    let mut s = kind_schema(&p.kind);
                    if let Some(d) = &p.doc {
                        s["description"] = json!(d);
                    }
                    if let Some(min) = p.min {
                        s["minimum"] = json!(min as i64);
                    }
                    if let Some(max) = p.max {
                        s["maximum"] = json!(max as i64);
                    }
                    if p.deprecated.is_some() {
                        s["deprecated"] = json!(true);
                    }
                    at["properties"][key.as_str()] = s;
                } else {
                    if at["properties"].get(key.as_str()).is_none() {
                        let mut g = json!({ "type": "object", "properties": {}, "additionalProperties": false });
                        if let Some(doc) = self.group(&p.path[..=i]).and_then(|g| g.doc.clone()) {
                            g["description"] = json!(doc);
                        }
                        at["properties"][key.as_str()] = g;
                    }
                    at = &mut at["properties"][key.as_str()];
                }
            }
        }
        root
    }
}

// ------------------------------------------------------------- collecting

/// An annotation as written: its name and its arguments' text, each with
/// its name when given as `name = value`.
struct Ann {
    name: String,
    args: Vec<(Option<String>, SyntaxNode)>,
}

fn annotations(node: &SyntaxNode) -> Vec<Ann> {
    node.children()
        .filter(|n| n.kind() == ANNOTATION)
        .map(|a| {
            let name = a.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string()).unwrap_or_default();
            let args = a
                .children()
                .find(|n| n.kind() == ARG_LIST)
                .map(|l| {
                    l.children()
                        .filter(|n| n.kind() == ARG)
                        .filter_map(|arg| {
                            let named = arg.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string());
                            let expr = arg.children().filter(|n| n.kind() != NAME).last()?;
                            Some((named, expr))
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ann { name: short_name(&name).to_string(), args }
        })
        .collect()
}

/// The style of the keys of a type's fields (`@Naming`).
fn naming_of(anns: &[Ann]) -> String {
    anns.iter()
        .find(|a| a.name == "Naming")
        .and_then(|a| a.args.first())
        .map(|(_, n)| n.text().to_string().rsplit('.').next().unwrap_or("Camel").to_string())
        .unwrap_or_else(|| "Camel".into())
}

fn short_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The text of a string literal.
fn string_of(n: &SyntaxNode) -> Option<String> {
    (n.kind() == STRING_LIT).then(|| {
        n.children_with_tokens()
            .filter_map(NodeOrToken::into_token)
            .filter(|t| t.kind() == STR_TEXT)
            .map(|t| t.text().to_string())
            .collect()
    })
}

fn int_of(n: &SyntaxNode) -> Option<i128> {
    let t: String = n.text().to_string().chars().filter(|c| *c != '_' && !c.is_whitespace()).collect();
    t.parse().ok()
}

fn first_string(a: &Ann) -> Option<String> {
    a.args.first().and_then(|(_, n)| string_of(n))
}

/// The `///` comment right before `node`.
fn doc_before(node: &SyntaxNode) -> Option<String> {
    let mut lines = Vec::new();
    let mut el = node.prev_sibling_or_token();
    while let Some(e) = el {
        match e.kind() {
            DOC_COMMENT => {
                let t = e.as_token().map(|t| t.text().to_string()).unwrap_or_default();
                lines.push(t.trim_start_matches('/').trim().to_string());
            }
            NEWLINE | WHITESPACE => {}
            _ => break,
        }
        el = e.prev_sibling_or_token();
    }
    lines.reverse();
    let doc = lines.join(" ").trim().to_string();
    (!doc.is_empty()).then_some(doc)
}

struct Collect<'a> {
    hir: &'a Hir,
    files: &'a [Source],
    meta: Meta,
}

impl Collect<'_> {
    /// The declaration of `adt`: its file and node.
    fn decl(&self, adt: AdtId) -> Option<(usize, SyntaxNode)> {
        let def = self.hir.adt(adt);
        let name = crate::lsp::short_type_name(&def.name);
        let near =
            (def.kind != AdtKind::Enum).then(|| self.hir.funcs.get(def.ctor.0 as usize).map(|f| f.span)).flatten();
        let kinds = if def.kind == AdtKind::Enum { &[ENUM_DECL][..] } else { &[VALUE_DECL, CLASS_DECL][..] };
        let mut found = Vec::new();
        for (fi, f) in self.files.iter().enumerate() {
            for n in f.root.descendants().filter(|n| kinds.contains(&n.kind())) {
                if n.children().find(|c| c.kind() == NAME).is_some_and(|c| c.text() == name) {
                    found.push((fi, n));
                }
            }
        }
        if found.len() > 1
            && let Some(span) = near
            && let Some(hit) = found.iter().find(|(f, n)| *f == span.file && n.text_range().contains_range(span.range))
        {
            return Some(hit.clone());
        }
        found.into_iter().next()
    }

    fn kind_of(&self, ty: Ty) -> (Kind, bool) {
        let hir = self.hir;
        if let Some(inner) = hir.inner(ty) {
            return (self.kind_of(inner).0, true);
        }
        let k = match ty {
            Ty::Bool => Kind::Bool,
            Ty::Str | Ty::Char => Kind::Str,
            Ty::Int(_) => Kind::Int,
            Ty::Float(_) => Kind::Float,
            _ => match hir.adt_of(ty) {
                Some((adt, args)) => {
                    let def = hir.adt(adt);
                    let name = crate::lsp::short_type_name(&def.name);
                    match (name, args) {
                        ("Duration", _) => Kind::Duration,
                        // Whatever a file holds.
                        ("JsonValue", _) => Kind::Other,
                        // The standard types written as text, whose values a
                        // file is checked for; another such type is a string.
                        _ if hir.text_forms.contains_key(&adt) => match name {
                            "ByteSize" => Kind::ByteSize,
                            "Date" => Kind::Date,
                            "Instant" => Kind::Instant,
                            "Url" => Kind::Url,
                            _ => Kind::Str,
                        },
                        ("List" | "Set", [t]) => Kind::List(Box::new(self.kind_of(*t).0)),
                        ("Map", [_, t]) => Kind::Map(Box::new(self.kind_of(*t).0)),
                        _ if def.kind == AdtKind::Enum => {
                            let holding = def.variants.iter().filter(|v| !v.fields.is_empty());
                            Kind::Enum(
                                def.variants.iter().map(|v| v.name.clone()).collect(),
                                holding.map(|v| v.name.clone()).collect(),
                            )
                        }
                        _ if def.kind == AdtKind::Value && def.fields.len() == 1 && !self.is_config(adt) => {
                            self.kind_of(def.fields[0].ty).0
                        }
                        _ => Kind::Other,
                    }
                }
                None => Kind::Other,
            },
        };
        (k, false)
    }

    fn is_config(&self, adt: AdtId) -> bool {
        self.hir.derive_formats.iter().any(|(a, n)| *a == adt && n == "Config")
    }

    /// A type whose fields are tables of settings.
    fn nested(&self, ty: Ty) -> Option<AdtId> {
        let ty = self.hir.inner(ty).unwrap_or(ty);
        let (adt, args) = self.hir.adt_of(ty)?;
        let def = self.hir.adt(adt);
        let name = crate::lsp::short_type_name(&def.name);
        if !args.is_empty() || name == "Duration" || def.kind == AdtKind::Enum || self.hir.text_forms.contains_key(&adt)
        {
            return None;
        }
        let plain = def.kind == AdtKind::Value && def.fields.len() == 1 && !self.is_config(adt);
        (!plain && matches!(def.kind, AdtKind::Value | AdtKind::Class)).then_some(adt)
    }

    /// The paths of the hidden fields of the values that a `ty` at `path`
    /// holds, in `found`; those not looked into, `depth` levels down, in
    /// `deep`.
    fn hiding(
        &self,
        ty: Ty,
        path: Vec<String>,
        depth: usize,
        found: &mut Vec<Vec<String>>,
        deep: &mut Vec<Vec<String>>,
    ) {
        if let Some(inner) = self.hir.inner(ty) {
            return self.hiding(inner, path, depth, found, deep);
        }
        let Some((adt, args)) = self.hir.adt_of(ty) else { return };
        let def = self.hir.adt(adt);
        let name = crate::lsp::short_type_name(&def.name);
        if matches!(name, "Duration" | "JsonValue") || self.hir.text_forms.contains_key(&adt) {
            return;
        }
        if depth == 0 {
            deep.push(path);
            return;
        }
        let under = |name: &str| {
            let mut p = path.clone();
            p.push(name.to_string());
            p
        };
        match (name, args) {
            ("List" | "Set", [t]) => return self.hiding(*t, path, depth - 1, found, deep),
            ("Map", [_, t]) => return self.hiding(*t, under("*"), depth - 1, found, deep),
            _ => {}
        }
        if def.kind == AdtKind::Enum {
            for v in &def.variants {
                for f in &v.fields {
                    let mut p = under(&v.name);
                    p.push(f.name.clone());
                    self.hiding(f.ty, p, depth - 1, found, deep);
                }
            }
            return;
        }
        let Some((_, node)) = self.decl(adt) else { return };
        let Some(header) = node.children().find(|n| n.kind() == HEADER) else { return };
        let naming = naming_of(&annotations(&node));
        // A value of one field is written as that field.
        let one = def.kind == AdtKind::Value && def.fields.len() == 1;
        for field in header.children().filter(|n| n.kind() == FIELD) {
            let Some(name_node) = field.children().find(|n| n.kind() == NAME) else { continue };
            let fname = name_node.text().to_string();
            let Some(fdef) = def.fields.iter().find(|f| f.name == fname) else { continue };
            let anns = annotations(&field);
            if anns.iter().any(|a| a.name == "Skip") {
                continue;
            }
            let given = anns.iter().find(|a| a.name == "Name").and_then(first_string).unwrap_or(fname);
            let at = if one { path.clone() } else { under(&rename(&given, &naming)) };
            if anns.iter().any(|a| a.name == "Hidden") {
                found.push(at);
            } else {
                self.hiding(fdef.ty, at, depth - 1, found, deep);
            }
        }
    }

    /// `hidden` and `fixed` when the settings are those of such a group.
    fn walk(&mut self, adt: AdtId, prefix: Vec<String>, env: &str, depth: usize, hidden: bool, fixed: bool) {
        if depth > 8 {
            return;
        }
        let Some((fi, node)) = self.decl(adt) else { return };
        let owner = crate::lsp::short_type_name(&self.hir.adt(adt).name).to_string();
        let type_anns = annotations(&node);
        let naming = naming_of(&type_anns);
        let Some(header) = node.children().find(|n| n.kind() == HEADER) else { return };
        let def = self.hir.adt(adt).clone();
        for field in header.children().filter(|n| n.kind() == FIELD) {
            let Some(name_node) = field.children().find(|n| n.kind() == NAME) else { continue };
            let fname = name_node.text().to_string();
            let Some(fdef) = def.fields.iter().find(|f| f.name == fname) else { continue };
            let anns = annotations(&field);
            if anns.iter().any(|a| a.name == "Skip") {
                continue;
            }
            let named = anns.iter().find(|a| a.name == "Name").and_then(first_string);
            let follows_name = named.is_none() && naming == "Camel";
            let given = named.unwrap_or(fname.clone());
            let field_id = def.fields.iter().position(|f| f.name == fname).map(|i| (adt, i));
            let key = rename(&given, &naming);
            let mut path = prefix.clone();
            path.push(key);
            let hidden = hidden || anns.iter().any(|a| a.name == "Hidden");
            let fixed = fixed || anns.iter().any(|a| a.name == "Fixed");
            let default = field
                .children_with_tokens()
                .skip_while(|e| e.kind() != EQ)
                .skip(1)
                .find_map(NodeOrToken::into_node)
                .map(|n| n.text().to_string());
            let doc = doc_before(&field);
            let place = Some((fi, name_node.text_range()));
            if let Some(inner) = self.nested(fdef.ty) {
                if self.meta.group(&path).is_none() {
                    let gdoc = doc.clone().or_else(|| self.decl(inner).and_then(|(_, n)| doc_before(&n)));
                    self.meta.groups.push(Group {
                        path: path.clone(),
                        ty: self.hir.show(fdef.ty),
                        doc: gdoc,
                        def: place,
                        field: field_id,
                        follows_name,
                    });
                }
                self.walk(inner, path, env, depth + 1, hidden, fixed);
                continue;
            }
            let (kind, nullable) = self.kind_of(fdef.ty);
            let (mut hidden_in, mut deep) = (Vec::new(), Vec::new());
            self.hiding(fdef.ty, path.clone(), 6, &mut hidden_in, &mut deep);
            if !hidden_in.is_empty() {
                hidden_in.append(&mut deep);
            }
            let (mut min, mut max) = (None, None);
            if let Some(r) = anns.iter().find(|a| a.name == "Range") {
                for (named, n) in &r.args {
                    match named.as_deref() {
                        Some("min") => min = int_of(n),
                        Some("max") => max = int_of(n),
                        _ if n.kind() == RANGE_EXPR => {
                            let ends: Vec<SyntaxNode> = n.children().collect();
                            let exclusive = n.text().to_string().contains("..<");
                            min = ends.first().and_then(int_of);
                            max = ends.get(1).and_then(int_of).map(|m| if exclusive { m - 1 } else { m });
                        }
                        _ => {}
                    }
                }
            }
            let renamed = anns
                .iter()
                .filter(|a| a.name == "Renamed")
                .filter_map(first_string)
                .map(|s| s.split('.').map(str::to_string).collect())
                .collect();
            let deprecated = anns.iter().find(|a| a.name == "Deprecated").map(|a| first_string(a).unwrap_or_default());
            let env_name = format!(
                "{env}_{}",
                path.iter().map(|k| rename(k, "ScreamingSnake").replace('-', "_")).collect::<Vec<_>>().join("_")
            );
            if self.meta.prop(&path).is_some() {
                continue;
            }
            self.meta.props.push(Prop {
                path,
                kind,
                ty: self.hir.show(fdef.ty),
                required: default.is_none() && !nullable,
                default,
                doc,
                hidden,
                hidden_in,
                min,
                max,
                renamed,
                deprecated,
                fixed,
                env: env_name,
                owner: owner.clone(),
                def: place,
                field: field_id,
                follows_name,
                library: self.files[fi].library,
            });
        }
    }
}

/// The metadata of every configuration type of `hir`.
pub fn collect(hir: &Hir, files: &[Source]) -> Meta {
    let mut c = Collect { hir, files, meta: Meta::default() };
    let configs: Vec<AdtId> = hir.derive_formats.iter().filter(|(_, n)| n == "Config").map(|(a, _)| *a).collect();
    // A configuration type held in a field of another is read there, unless
    // it names its own root.
    let mut held = std::collections::HashSet::new();
    for &a in &configs {
        for f in &hir.adt(a).fields {
            if let Some(inner) = c.nested(f.ty) {
                held.insert(inner);
            }
        }
    }
    for &a in &configs {
        let Some((_, node)) = c.decl(a) else { continue };
        let anns = annotations(&node);
        let root = anns.iter().find(|x| x.name == "ConfigRoot").and_then(first_string);
        if root.is_none() && held.contains(&a) {
            continue;
        }
        let env = anns.iter().find(|x| x.name == "Prefix").and_then(first_string).unwrap_or_else(|| "APP".into());
        let prefix: Vec<String> =
            root.map(|r| r.split('.').filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default();
        if !prefix.is_empty() && c.meta.group(&prefix).is_none() {
            let ty = crate::lsp::short_type_name(&hir.adt(a).name).to_string();
            c.meta.groups.push(Group {
                path: prefix.clone(),
                ty,
                doc: doc_before(&node),
                def: None,
                field: None,
                follows_name: false,
            });
        }
        c.walk(a, prefix, &env, 0, false, false);
    }
    // `@Component(whenConfig = "search.enabled")`: an on/off setting the
    // wiring reads, which no configuration type declares.
    for a in 0..hir.adts.len() {
        let adt = AdtId(a as u32);
        if hir.builtin_on(Annotated::Adt(adt), "Component").is_none() {
            continue;
        }
        let Some((_, node)) = c.decl(adt) else { continue };
        let anns = annotations(&node);
        let Some(component) = anns.iter().find(|x| x.name == "Component") else { continue };
        let named = component.args.iter().find(|(n, _)| n.as_deref() == Some("whenConfig"));
        let fourth = component.args.get(3).filter(|(n, _)| n.is_none());
        let Some(key) = named.or(fourth).and_then(|(_, n)| string_of(n)) else { continue };
        let path: Vec<String> = key.split('.').filter(|s| !s.is_empty()).map(str::to_string).collect();
        if path.is_empty() || c.meta.prop(&path).is_some() {
            continue;
        }
        let owner = crate::lsp::short_type_name(&hir.adt(adt).name).to_string();
        let env = format!(
            "APP_{}",
            path.iter().map(|k| rename(k, "ScreamingSnake").replace('-', "_")).collect::<Vec<_>>().join("_")
        );
        c.meta.props.push(Prop {
            path,
            kind: Kind::Bool,
            ty: "Bool".into(),
            default: Some("false".into()),
            doc: Some(format!("Whether the component `{owner}` exists.")),
            hidden: false,
            hidden_in: Vec::new(),
            required: false,
            min: None,
            max: None,
            renamed: Vec::new(),
            deprecated: None,
            fixed: false,
            env,
            owner,
            def: None,
            field: None,
            follows_name: false,
            library: false,
        });
    }
    c.meta
}
