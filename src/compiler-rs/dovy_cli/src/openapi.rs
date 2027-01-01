// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import openapi "api.yaml" as api` (chapters 18.8 and 24.5): the
//! `dovy` command reads an OpenAPI 3.0 or 3.1 document, in JSON or YAML,
//! and writes a package of Dovy declarations, which the import binds:
//!
//! - each schema of `components.schemas` as a value (a class when it
//!   refers to itself), an enum, or a one-field value for other types,
//!   written as JSON reads and writes them;
//! - `Api`, an `@HttpClient` trait with one method per operation, so the
//!   package also has `ApiClient`, its generated client class;
//! - `ApiService`, a trait with the same operations as a server sees them,
//!   and `ApiController`, a `@Controller` serving the document's routes by
//!   calling an `ApiService`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// Adds a package for each OpenAPI document imported by the unit's files.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("openapi") {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            let scope = unit.file_scope.get(i).copied();
            if imp.lang == "openapi" && !wanted.iter().any(|(s, t, _)| *s == scope && *t == imp.target) {
                wanted.push((scope, imp.target, i));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let dir = unit.out_dir.join("openapi");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    for (scope, target, first) in wanted {
        let package = ForeignImport {
            lang: "openapi".into(),
            target: target.clone(),
            alias: None,
            target_range: Default::default(),
        }
        .package();
        let at = unit.files[first].path.parent().map(Path::to_path_buf);
        let path = find(&target, at.as_deref(), unit.root.as_deref());
        let text = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|doc| generate(&doc, &target))
            .map_err(|e| format!("{}: `import openapi \"{target}\"`: {e}", unit.files[first].display))?;
        let out = dir.join(format!("{package}.dovy"));
        let _ = std::fs::write(&out, &text);
        let full = match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        };
        unit.files.push(File {
            display: format!("<openapi \"{target}\">"),
            path: out,
            text,
            package: full,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(s);
        }
    }
    Ok(())
}

/// The document: next to the importing file, else under the project.
fn find(target: &str, at: Option<&Path>, root: Option<&Path>) -> PathBuf {
    let p = Path::new(target);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    for base in [at, root].into_iter().flatten() {
        let c = base.join(p);
        if c.exists() {
            return c;
        }
    }
    at.or(root).map(|b| b.join(p)).unwrap_or_else(|| p.to_path_buf())
}

// ---------------------------------------------------------------------
// Documents: JSON, and the YAML that OpenAPI documents are written in.

/// A document's tree, with mappings in their written order.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Node::Str(s) => Some(s),
            _ => None,
        }
    }
    fn truthy(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Node::Bool(true)))
    }
    fn entries(&self) -> &[(String, Node)] {
        match self {
            Node::Map(m) => m,
            _ => &[],
        }
    }
    fn items(&self) -> &[Node] {
        match self {
            Node::List(l) => l,
            _ => &[],
        }
    }
}

/// Reads a JSON or YAML document.
pub fn parse_document(text: &str) -> Result<Node, String> {
    let t = text.trim_start_matches('\u{feff}');
    let first = t.trim_start();
    if first.starts_with('{') || first.starts_with('[') {
        let mut f = Flow { s: t.as_bytes(), i: 0 };
        let n = f.value()?;
        f.ws();
        if f.i < f.s.len() {
            return Err(format!("unexpected text at line {}", f.line()));
        }
        return Ok(n);
    }
    Yaml::new(t).document()
}

fn scalar(text: &str) -> Node {
    match text {
        "" | "null" | "~" | "Null" | "NULL" => Node::Null,
        "true" | "True" | "TRUE" => Node::Bool(true),
        "false" | "False" | "FALSE" => Node::Bool(false),
        _ if text.parse::<f64>().is_ok() && !text.starts_with('+') && !text.ends_with('.') => {
            Node::Num(text.to_string())
        }
        _ => Node::Str(text.to_string()),
    }
}

/// JSON, and YAML's flow collections.
struct Flow<'a> {
    s: &'a [u8],
    i: usize,
}

impl Flow<'_> {
    fn line(&self) -> usize {
        1 + self.s[..self.i.min(self.s.len())].iter().filter(|&&c| c == b'\n').count()
    }
    fn ws(&mut self) {
        while self.i < self.s.len() {
            match self.s[self.i] {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                b'#' if self.i == 0 || matches!(self.s[self.i - 1], b' ' | b'\t' | b'\n') => {
                    while self.i < self.s.len() && self.s[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
    }
    fn value(&mut self) -> Result<Node, String> {
        self.ws();
        match self.s.get(self.i) {
            None => Err("the document ends early".into()),
            Some(b'{') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(Node::Map(out));
                    }
                    let key = match self.value()? {
                        Node::Str(s) | Node::Num(s) => s,
                        Node::Bool(b) => b.to_string(),
                        Node::Null => "null".into(),
                        _ => return Err(format!("a key must be a string, at line {}", self.line())),
                    };
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return Err(format!("expected `:` at line {}", self.line()));
                    }
                    self.i += 1;
                    let v = self.value()?;
                    out.push((key, v));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {}
                        _ => return Err(format!("expected `,` or `}}` at line {}", self.line())),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(Node::List(out));
                    }
                    out.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {}
                        _ => return Err(format!("expected `,` or `]` at line {}", self.line())),
                    }
                }
            }
            Some(b'"') => Ok(Node::Str(self.double()?)),
            Some(b'\'') => Ok(Node::Str(self.single()?)),
            Some(_) => {
                let start = self.i;
                while self.i < self.s.len() {
                    let c = self.s[self.i];
                    if matches!(c, b',' | b']' | b'}' | b'\n')
                        || (c == b':'
                            && matches!(self.s.get(self.i + 1), None | Some(b' ' | b'\n' | b'\r' | b'\t' | b',')))
                    {
                        break;
                    }
                    self.i += 1;
                }
                let text = std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?;
                Ok(scalar(text.trim()))
            }
        }
    }
    fn double(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                b'\\' => {
                    let e = *self.s.get(self.i).ok_or("the document ends in a string")?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'0' => '\0',
                        b'u' => {
                            let hex = |f: &mut Self| -> Result<u32, String> {
                                let h = f.s.get(f.i..f.i + 4).ok_or("a short `\\u` escape")?;
                                f.i += 4;
                                u32::from_str_radix(std::str::from_utf8(h).unwrap_or(""), 16)
                                    .map_err(|_| "a bad `\\u` escape".to_string())
                            };
                            let mut u = hex(self)?;
                            if (0xd800..0xdc00).contains(&u) && self.s.get(self.i..self.i + 2) == Some(b"\\u") {
                                self.i += 2;
                                let lo = hex(self)?;
                                u = 0x10000 + ((u - 0xd800) << 10) + (lo.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            char::from_u32(u).unwrap_or('\u{fffd}')
                        }
                        other => other as char,
                    };
                    let mut b = [0; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                }
                _ => out.push(c),
            }
        }
        Err("the document ends in a string".into())
    }
    fn single(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            if c == b'\'' {
                if self.s.get(self.i) == Some(&b'\'') {
                    self.i += 1;
                    out.push(b'\'');
                    continue;
                }
                return String::from_utf8(out).map_err(|e| e.to_string());
            }
            out.push(c);
        }
        Err("the document ends in a string".into())
    }
}

/// Block YAML: mappings, sequences, scalars (plain, quoted, `|` and `>`)
/// and flow collections. Anchors, aliases and tags are not read.
struct Yaml<'a> {
    raw: Vec<&'a str>,
    /// (indent, text without its comment, raw line index)
    lines: Vec<(usize, String, usize)>,
    at: usize,
}

fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let (mut single, mut double) = (false, false);
    for i in 0..b.len() {
        match b[i] {
            b'\'' if !double => single = !single,
            b'"' if !single && (i == 0 || b[i - 1] != b'\\') => double = !double,
            b'#' if !single && !double && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') => return &s[..i],
            _ => {}
        }
    }
    s
}

impl<'a> Yaml<'a> {
    fn new(text: &'a str) -> Self {
        let raw: Vec<&str> = text.lines().collect();
        let mut lines = Vec::new();
        for (n, l) in raw.iter().enumerate() {
            let body = strip_comment(l).trim_end();
            let t = body.trim_start();
            if t.is_empty() || t == "---" || t.starts_with("%YAML") || t == "..." {
                continue;
            }
            lines.push((body.len() - t.len(), t.to_string(), n));
        }
        Yaml { raw, lines, at: 0 }
    }

    fn document(&mut self) -> Result<Node, String> {
        if self.lines.is_empty() {
            return Ok(Node::Null);
        }
        let indent = self.lines[0].0;
        let n = self.block(indent)?;
        if self.at < self.lines.len() {
            return Err(format!("unexpected indentation at line {}", self.lines[self.at].2 + 1));
        }
        Ok(n)
    }

    fn block(&mut self, indent: usize) -> Result<Node, String> {
        let (_, text, _) = &self.lines[self.at];
        if text == "-" || text.starts_with("- ") {
            self.sequence(indent)
        } else if key_of(text).is_some() {
            self.mapping(indent)
        } else {
            // A scalar or flow collection on lines of its own.
            let n = self.lines[self.at].2;
            self.at += 1;
            self.inline(text_clone(&self.lines, self.at - 1), n)
        }
    }

    fn sequence(&mut self, indent: usize) -> Result<Node, String> {
        let mut out = Vec::new();
        while self.at < self.lines.len() {
            let (ind, text, n) = self.lines[self.at].clone();
            if ind != indent || !(text == "-" || text.starts_with("- ")) {
                break;
            }
            let rest = text[1..].trim_start().to_string();
            if rest.is_empty() {
                self.at += 1;
                out.push(self.child(indent, false)?);
            } else {
                // The item's text continues as a block at its own column.
                let col = indent + (text.len() - rest.len());
                self.lines[self.at] = (col, rest, n);
                out.push(self.block(col)?);
            }
        }
        Ok(Node::List(out))
    }

    fn mapping(&mut self, indent: usize) -> Result<Node, String> {
        let mut out: Vec<(String, Node)> = Vec::new();
        while self.at < self.lines.len() {
            let (ind, text, n) = self.lines[self.at].clone();
            if ind != indent {
                if ind > indent {
                    return Err(format!("unexpected indentation at line {}", n + 1));
                }
                break;
            }
            let Some((key, rest)) = key_of(&text) else {
                return Err(format!("expected `key: value` at line {}", n + 1));
            };
            self.at += 1;
            let rest = rest.trim();
            let value = if rest.is_empty() {
                self.child(indent, true)?
            } else if rest.starts_with('|') || rest.starts_with('>') {
                self.literal(indent, rest, n)?
            } else if rest.starts_with('&') || rest.starts_with('*') || rest.starts_with('!') {
                return Err(format!("anchors, aliases and tags are not read, at line {}", n + 1));
            } else {
                self.inline(rest.to_string(), n)?
            };
            if out.iter().any(|(k, _)| *k == key) {
                return Err(format!("the key `{key}` is written twice, at line {}", n + 1));
            }
            out.push((key, value));
        }
        Ok(Node::Map(out))
    }

    /// The value on the lines after a key or a `-`: deeper, or a sequence
    /// at the key's own indentation.
    fn child(&mut self, indent: usize, key: bool) -> Result<Node, String> {
        let Some((ind, text, _)) = self.lines.get(self.at) else { return Ok(Node::Null) };
        if *ind > indent || (key && *ind == indent && (text == "-" || text.starts_with("- "))) {
            let ind = *ind;
            return self.block(ind);
        }
        Ok(Node::Null)
    }

    /// A scalar or flow collection that starts at line `n`, joined with the
    /// lines after while its brackets are open.
    fn inline(&mut self, mut text: String, n: usize) -> Result<Node, String> {
        if text.starts_with('[') || text.starts_with('{') {
            let open = |t: &str| {
                t.chars().filter(|c| matches!(c, '[' | '{')).count()
                    > t.chars().filter(|c| matches!(c, ']' | '}')).count()
            };
            while open(&text) && self.at < self.lines.len() {
                text.push('\n');
                text.push_str(&self.lines[self.at].1);
                self.at += 1;
            }
            let mut f = Flow { s: text.as_bytes(), i: 0 };
            return f.value().map_err(|e| format!("{e} (in the value at line {})", n + 1));
        }
        if text.starts_with('"') {
            return Flow { s: text.as_bytes(), i: 0 }.double().map(Node::Str);
        }
        if text.starts_with('\'') {
            return Flow { s: text.as_bytes(), i: 0 }.single().map(Node::Str);
        }
        // A plain scalar may continue on deeper lines, folded with spaces.
        let indent = self.raw[n].len() - self.raw[n].trim_start().len();
        while let Some((ind, more, _)) = self.lines.get(self.at) {
            if *ind <= indent || key_of(more).is_some() || more.starts_with("- ") {
                break;
            }
            text.push(' ');
            text.push_str(more);
            self.at += 1;
        }
        Ok(scalar(&text))
    }

    /// `|` and `>` block scalars, read from the raw lines.
    fn literal(&mut self, indent: usize, head: &str, n: usize) -> Result<Node, String> {
        let folded = head.starts_with('>');
        let keep = head.contains('+');
        let strip = head.contains('-');
        let mut body: Vec<&str> = Vec::new();
        let mut col = None;
        let mut last = n;
        for (i, l) in self.raw.iter().enumerate().skip(n + 1) {
            let t = l.trim_start();
            if t.is_empty() {
                body.push("");
                continue;
            }
            let ind = l.len() - t.len();
            if ind <= indent {
                break;
            }
            let c = *col.get_or_insert(ind);
            body.push(if l.len() >= c { &l[c.min(ind)..] } else { t });
            last = i;
        }
        while self.at < self.lines.len() && self.lines[self.at].2 <= last {
            self.at += 1;
        }
        while body.last() == Some(&"") {
            body.pop();
        }
        let mut text = if folded {
            let mut out = String::new();
            for (i, l) in body.iter().enumerate() {
                if i > 0 {
                    out.push(if l.is_empty() || body[i - 1].is_empty() || l.starts_with(' ') { '\n' } else { ' ' });
                }
                out.push_str(l);
            }
            out
        } else {
            body.join("\n")
        };
        if !strip || keep {
            text.push('\n');
        }
        Ok(Node::Str(text))
    }
}

fn text_clone(lines: &[(usize, String, usize)], i: usize) -> String {
    lines[i].1.clone()
}

/// `key: rest` when `text` starts a mapping entry.
fn key_of(text: &str) -> Option<(String, String)> {
    if text.starts_with('"') || text.starts_with('\'') {
        let mut f = Flow { s: text.as_bytes(), i: 0 };
        let key = if text.starts_with('"') { f.double().ok()? } else { f.single().ok()? };
        let rest = &text[f.i..];
        let rest = rest.trim_start().strip_prefix(':')?;
        if !(rest.is_empty() || rest.starts_with(' ')) {
            return None;
        }
        return Some((key, rest.to_string()));
    }
    if text.starts_with('[') || text.starts_with('{') || text.starts_with("- ") {
        return None;
    }
    let b = text.as_bytes();
    for i in 0..b.len() {
        if b[i] == b':' && (i + 1 == b.len() || b[i + 1] == b' ' || b[i + 1] == b'\t') {
            return Some((text[..i].trim_end().to_string(), text[i + 1..].to_string()));
        }
    }
    None
}

// ---------------------------------------------------------------------
// The generated package.

/// The Dovy package for the OpenAPI document `doc`, read from `file`.
pub fn generate(doc: &str, file: &str) -> Result<String, String> {
    let root = parse_document(doc)?;
    let version = root.str("openapi").unwrap_or("");
    if !version.starts_with("3.") {
        let what = if root.get("swagger").is_some() {
            "Swagger 2.0 documents are not read"
        } else {
            "this is not an OpenAPI document"
        };
        return Err(format!("{what}; Dovy reads OpenAPI 3.0 and 3.1"));
    }
    let mut g = Gen::new(&root);
    g.declare_components();
    let ops = g.operations()?;
    g.emit_components();
    let mut out = String::new();
    let title = root.get("info").and_then(|i| i.str("title")).unwrap_or("");
    out.push_str(&format!(
        "// Generated from the OpenAPI {version} document \"{file}\"{} (chapter 18.8).\n// Edit the document, not this file.\n\n",
        if title.is_empty() { String::new() } else { format!(", {}", one_line(title)) }
    ));
    if !ops.is_empty() {
        out.push_str("import web\n");
    }
    if g.json {
        out.push_str("import json\n");
    }
    out.push('\n');
    for t in &g.decls {
        out.push_str(t);
        out.push('\n');
    }
    if ops.is_empty() {
        return Ok(out);
    }
    let mut client = String::from(
        "// The document's operations, as a client calls them: `ApiClient(base)` implements it.\n@HttpClient\npub trait Api {\n",
    );
    let mut service = String::from(
        "// The document's operations, as a server answers them: serve an implementation with `ApiController(it).router()`.\npub trait ApiService {\n",
    );
    let mut controller = String::from(
        "// Serves the document's routes by calling `service`.\n@Controller\npub shared class ApiController<S: ApiService>(service: S) {\n",
    );
    for (i, op) in ops.iter().enumerate() {
        if i > 0 {
            client.push('\n');
            service.push('\n');
            controller.push('\n');
        }
        let doc = op.doc.iter().map(|l| format!("    // {l}\n")).collect::<String>();
        client.push_str(&format!(
            "{doc}    @{}(\"{}\")\n    fun {}({}): {}\n",
            op.verb,
            op.path,
            op.name,
            op.params.iter().filter_map(|p| p.client()).collect::<Vec<_>>().join(", "),
            op.client_ret
        ));
        service.push_str(&format!(
            "{doc}    fun {}({}): {}\n",
            op.name,
            op.params.iter().map(|p| p.plain()).collect::<Vec<_>>().join(", "),
            op.server_ret
        ));
        controller.push_str(&format!(
            "    @{}(\"{}\")\n    fun {}({}): {} = service.{}({})\n",
            op.verb,
            op.path,
            op.name,
            op.params.iter().map(|p| p.served()).collect::<Vec<_>>().join(", "),
            op.server_ret,
            op.name,
            op.params.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", ")
        ));
    }
    for s in [&mut client, &mut service, &mut controller] {
        s.push_str("}\n");
    }
    out.push_str(&client);
    out.push('\n');
    out.push_str(&service);
    out.push('\n');
    out.push_str(&controller);
    Ok(out)
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn doc_lines(n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["summary", "description"] {
        if let Some(t) = n.str(key) {
            for l in t.lines() {
                let l = l.trim_end();
                if !(l.is_empty() && out.last().is_none_or(|x: &String| x.is_empty())) {
                    out.push(l.to_string());
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum At {
    Path,
    Query,
    Header,
    Body,
}

struct Param {
    name: String,
    original: String,
    ty: String,
    at: At,
    optional: bool,
}

impl Param {
    fn decl(&self) -> String {
        if self.optional {
            format!("{}: {}? = null", self.name, self.ty.trim_end_matches('?'))
        } else {
            format!("{}: {}", self.name, self.ty)
        }
    }
    fn named(&self, ann: &str) -> String {
        if self.original == self.name { format!("@{ann} ") } else { format!("@{ann}(\"{}\") ", self.original) }
    }
    fn client(&self) -> Option<String> {
        match self.at {
            At::Path => Some(self.decl()),
            At::Query => Some(format!("{}{}", self.named("Query"), self.decl())),
            At::Body => Some(format!("@Body {}", self.decl())),
            // Generated clients send no headers of their own; the client's
            // `headers` carry them.
            At::Header => None,
        }
    }
    fn plain(&self) -> String {
        self.decl()
    }
    fn served(&self) -> String {
        match self.at {
            At::Path => self.decl(),
            At::Query => format!("{}{}", self.named("Query"), self.decl()),
            At::Header => format!("@RequestHeader(\"{}\") {}", self.original, self.decl()),
            At::Body => format!("@Body {}", self.decl()),
        }
    }
}

struct Op {
    verb: &'static str,
    path: String,
    name: String,
    doc: Vec<String>,
    params: Vec<Param>,
    client_ret: String,
    server_ret: String,
}

struct Gen<'a> {
    root: &'a Node,
    /// Component schema name -> Dovy type name.
    names: HashMap<String, String>,
    taken: HashSet<String>,
    /// Components and inline objects still to write: (Dovy name, schema).
    pending: Vec<(String, &'a Node)>,
    decls: Vec<String>,
    json: bool,
}

const SCHEMAS: &str = "#/components/schemas/";

impl<'a> Gen<'a> {
    fn new(root: &'a Node) -> Self {
        let mut taken: HashSet<String> =
            ["Api", "ApiClient", "ApiService", "ApiController"].iter().map(|s| s.to_string()).collect();
        // Prelude types that a component must not hide.
        for p in
            ["String", "Int", "Bool", "List", "Map", "Set", "Result", "Option", "Error", "Bytes", "Duration", "Unit"]
        {
            taken.insert(p.into());
        }
        Gen { root, names: HashMap::new(), taken, pending: Vec::new(), decls: Vec::new(), json: false }
    }

    fn schemas(&self) -> &'a [(String, Node)] {
        self.root.get("components").and_then(|c| c.get("schemas")).map(|s| s.entries()).unwrap_or(&[])
    }

    fn fresh(&mut self, wanted: &str) -> String {
        let base = type_name(wanted);
        let mut name = base.clone();
        let mut n = 2;
        while self.taken.contains(&name) {
            name = format!("{base}{n}");
            n += 1;
        }
        self.taken.insert(name.clone());
        name
    }

    fn declare_components(&mut self) {
        for (k, _) in self.schemas() {
            let name = self.fresh(k);
            self.names.insert(k.clone(), name);
        }
    }

    fn resolve(&self, n: &'a Node) -> &'a Node {
        let mut n = n;
        for _ in 0..16 {
            let Some(r) = n.str("$ref") else { return n };
            let Some(path) = r.strip_prefix("#/") else { return n };
            let mut at = self.root;
            for part in path.split('/') {
                let part = part.replace("~1", "/").replace("~0", "~");
                match at.get(&part) {
                    Some(next) => at = next,
                    None => return n,
                }
            }
            n = at;
        }
        n
    }

    fn json_value(&mut self) -> String {
        self.json = true;
        "json.JsonValue".into()
    }

    /// The Dovy type of schema `s`; `hint` names an inline object.
    fn ty(&mut self, s: &'a Node, hint: &str) -> String {
        if let Some(r) = s.str("$ref") {
            if let Some(name) = r.strip_prefix(SCHEMAS).and_then(|k| self.names.get(k)) {
                return name.clone();
            }
            let target = self.resolve(s);
            if !std::ptr::eq(target, s) {
                return self.ty(target, hint);
            }
            return self.json_value();
        }
        let nullable = |t: String| if t.ends_with('?') { t } else { format!("{t}?") };
        if s.truthy("nullable") {
            let mut copy = s.clone();
            if let Node::Map(m) = &mut copy {
                m.retain(|(k, _)| k != "nullable");
            }
            // The copy lives as long as the generator: leak it, as schemas
            // are few and the process is short.
            let copy: &'a Node = Box::leak(Box::new(copy));
            let t = self.ty(copy, hint);
            return nullable(t);
        }
        if let Some(Node::List(types)) = s.get("type") {
            let rest: Vec<&Node> = types.iter().filter(|t| **t != Node::Str("null".into())).collect();
            let had_null = rest.len() < types.len();
            if rest.len() == 1 {
                let mut copy = s.clone();
                if let Node::Map(m) = &mut copy {
                    for (k, v) in m.iter_mut() {
                        if k == "type" {
                            *v = rest[0].clone();
                        }
                    }
                }
                let copy: &'a Node = Box::leak(Box::new(copy));
                let t = self.ty(copy, hint);
                return if had_null { nullable(t) } else { t };
            }
            return self.json_value();
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(Node::List(choices)) = s.get(key) {
                let is_null = |c: &Node| c.str("type") == Some("null");
                let rest: Vec<&'a Node> = choices.iter().filter(|c| !is_null(c)).collect();
                if rest.len() == 1 {
                    let t = self.ty(rest[0], hint);
                    return if rest.len() < choices.len() { nullable(t) } else { t };
                }
                return self.json_value();
            }
        }
        if let Some(Node::List(all)) = s.get("allOf") {
            if all.len() == 1 {
                return self.ty(&all[0], hint);
            }
            return self.json_value();
        }
        match s.str("type") {
            Some("string") => "String".into(),
            Some("integer") => "Int".into(),
            Some("number") => "f64".into(),
            Some("boolean") => "Bool".into(),
            Some("array") => {
                let item = match s.get("items") {
                    Some(i) => self.ty(i, &format!("{hint}Item")),
                    None => self.json_value(),
                };
                let plain = matches!(item.as_str(), "String" | "Int" | "Bool");
                if s.truthy("uniqueItems") && plain { format!("Set<{item}>") } else { format!("List<{item}>") }
            }
            Some("null") => self.json_value(),
            Some("object") | None if s.get("properties").is_some_and(|p| !p.entries().is_empty()) => {
                let name = self.fresh(hint);
                self.pending.push((name.clone(), s));
                name
            }
            Some("object") | None => match s.get("additionalProperties") {
                Some(Node::Map(m)) if !m.is_empty() => {
                    let v = self.ty(s.get("additionalProperties").unwrap(), &format!("{hint}Value"));
                    format!("Map<String, {v}>")
                }
                _ => self.json_value(),
            },
            Some(_) => self.json_value(),
        }
    }

    /// The component names that `s` refers to.
    fn refs(&self, s: &Node, out: &mut Vec<String>) {
        match s {
            Node::Map(m) => {
                for (k, v) in m {
                    if k == "$ref"
                        && let Node::Str(r) = v
                        && let Some(name) = r.strip_prefix(SCHEMAS)
                    {
                        out.push(name.to_string());
                    } else {
                        self.refs(v, out);
                    }
                }
            }
            Node::List(l) => l.iter().for_each(|v| self.refs(v, out)),
            _ => {}
        }
    }

    /// Whether component `name` reaches itself through its references.
    fn cyclic(&self, name: &str) -> bool {
        let schemas: HashMap<&str, &Node> = self.schemas().iter().map(|(k, v)| (k.as_str(), v)).collect();
        let mut seen = HashSet::new();
        let mut todo = Vec::new();
        if let Some(s) = schemas.get(name) {
            self.refs(s, &mut todo);
        }
        while let Some(n) = todo.pop() {
            if n == name {
                return true;
            }
            if seen.insert(n.clone())
                && let Some(s) = schemas.get(n.as_str())
            {
                self.refs(s, &mut todo);
            }
        }
        false
    }

    fn emit_components(&mut self) {
        let mut order: Vec<(String, &'a Node, bool)> = Vec::new();
        for (k, s) in self.schemas() {
            order.push((self.names[k].clone(), s, self.cyclic(k)));
        }
        for (name, s, cyclic) in order {
            self.emit(&name, s, true, cyclic);
            self.drain();
        }
        self.drain();
    }

    fn drain(&mut self) {
        while let Some((name, s)) = self.pending.pop() {
            self.emit(&name, s, false, false);
        }
    }

    fn emit(&mut self, name: &str, s: &'a Node, component: bool, cyclic: bool) {
        let mut text = String::new();
        for l in doc_lines(s) {
            text.push_str(&format!("// {l}\n"));
        }
        let s = self.resolve(s);
        let props = s.get("properties").map(|p| p.entries()).unwrap_or(&[]);
        let is_object =
            !props.is_empty() || (s.str("type") == Some("object") && s.get("additionalProperties").is_none());
        if is_object && s.get("allOf").is_none() && s.get("anyOf").is_none() && s.get("oneOf").is_none() {
            let required: Vec<&str> = s
                .get("required")
                .map(|r| {
                    r.items()
                        .iter()
                        .filter_map(|n| if let Node::Str(s) = n { Some(s.as_str()) } else { None })
                        .collect()
                })
                .unwrap_or_default();
            let mut fields = Vec::new();
            let mut used = HashSet::new();
            for (key, p) in props {
                let mut field = field_name(key);
                while !used.insert(field.clone()) {
                    field.push('_');
                }
                let t = self.ty(p, &format!("{name}{}", type_name(key)));
                let rename = if field != *key { format!("@Name(\"{}\") ", escape(key)) } else { String::new() };
                let doc = doc_lines(p);
                let doc = if doc.is_empty() { String::new() } else { format!("    // {}\n", doc.join(" ")) };
                let decl = if required.contains(&key.as_str()) {
                    format!("{field}: {t}")
                } else {
                    format!("{field}: {}? = null", t.trim_end_matches('?'))
                };
                let modifier = if cyclic { "pub let" } else { "pub" };
                fields.push(format!("{doc}    {rename}{modifier} {decl}"));
            }
            let kind = if cyclic { "class" } else { "value" };
            if fields.len() == 1 && !cyclic {
                // JSON writes other one-field values as their field.
                text.push_str("@AsObject\n");
            }
            if fields.is_empty() {
                text.push_str(&format!("pub {kind} {name}()\n"));
            } else {
                text.push_str(&format!("pub {kind} {name}(\n{}\n)\n", fields.join(",\n")));
            }
        } else if component
            && s.str("type") == Some("string")
            && let Some(Node::List(values)) = s.get("enum")
            && !values.is_empty()
            && values.iter().all(|v| matches!(v, Node::Str(t) if variant_like(t)))
        {
            let names: Vec<String> = values
                .iter()
                .map(|v| if let Node::Str(t) = v { format!("    {t}\n") } else { String::new() })
                .collect();
            text.push_str(&format!("pub enum {name} {{\n{}}}\n", names.concat()));
        } else {
            // Any other type: a one-field value, which JSON writes as its
            // field.
            let copy: &'a Node = s;
            let t = self.ty(copy, &format!("{name}Value"));
            text.push_str(&format!("pub value {name}(pub value: {t})\n"));
        }
        self.decls.push(text);
    }

    fn operations(&mut self) -> Result<Vec<Op>, String> {
        let mut ops = Vec::new();
        let mut names = HashSet::new();
        let paths = self.root.get("paths").map(|p| p.entries()).unwrap_or(&[]);
        for (path, item) in paths {
            let item = self.resolve(item);
            let shared: &'a [Node] = item.get("parameters").map(|p| p.items()).unwrap_or(&[]);
            for (key, verb) in
                [("get", "Get"), ("post", "Post"), ("put", "Put"), ("patch", "Patch"), ("delete", "Delete")]
            {
                let Some(op) = item.get(key) else { continue };
                let wanted = match op.str("operationId") {
                    Some(id) => field_name(id),
                    None => field_name(&format!("{key}_{}", path.replace(['{', '}'], ""))),
                };
                let mut name = wanted.clone();
                let mut n = 2;
                while !names.insert(name.clone()) {
                    name = format!("{wanted}{n}");
                    n += 1;
                }
                let hint = type_name(&name);
                // Parameters: the operation's replace the path's of the
                // same name and place.
                let mut list: Vec<&'a Node> = Vec::new();
                for p in shared.iter().chain(op.get("parameters").map(|p| p.items()).unwrap_or(&[])) {
                    let p = self.resolve(p);
                    let key = (p.str("name"), p.str("in"));
                    list.retain(|q| (q.str("name"), q.str("in")) != key);
                    list.push(p);
                }
                let mut params = Vec::new();
                let mut used = HashSet::new();
                let mut dovy_path = path.clone();
                for p in list {
                    let original = p.str("name").unwrap_or("").to_string();
                    let at = match p.str("in") {
                        Some("path") => At::Path,
                        Some("query") => At::Query,
                        Some("header") => At::Header,
                        _ => continue,
                    };
                    let mut pname = field_name(&original);
                    while !used.insert(pname.clone()) {
                        pname.push('_');
                    }
                    let ty = match p.get("schema") {
                        Some(s) => self.ty(s, &format!("{hint}{}", type_name(&original))),
                        None => "String".into(),
                    };
                    if at == At::Path {
                        dovy_path = dovy_path.replace(&format!("{{{original}}}"), &format!("{{{pname}}}"));
                    }
                    let optional = at != At::Path && !p.truthy("required");
                    params.push(Param { name: pname, original, ty, at, optional });
                }
                if let Some(body) = op.get("requestBody") {
                    let body = self.resolve(body);
                    if let Some(schema) = content_schema(body) {
                        let ty = self.ty(schema, &format!("{hint}Body"));
                        let mut pname = "body".to_string();
                        while !used.insert(pname.clone()) {
                            pname.push('_');
                        }
                        params.push(Param { name: pname.clone(), original: pname, ty, at: At::Body, optional: false });
                    }
                }
                let (client_ret, server_ret) = self.returns(op, &hint);
                ops.push(Op { verb, path: dovy_path, name, doc: doc_lines(op), params, client_ret, server_ret });
            }
        }
        Ok(ops)
    }

    /// What an operation returns to a client and from a server.
    fn returns(&mut self, op: &'a Node, hint: &str) -> (String, String) {
        let responses = op.get("responses").map(|r| r.entries()).unwrap_or(&[]);
        let success = responses.iter().filter(|(k, _)| k.starts_with('2')).min_by_key(|(k, _)| k.clone());
        let has = |code: &str| responses.iter().any(|(k, _)| k == code);
        let errors = responses
            .iter()
            .any(|(k, _)| k == "default" || ((k.starts_with('4') || k.starts_with('5')) && k != "400" && k != "404"));
        let (ok_client, ok_server) = match success {
            None => ("Unit".to_string(), "Unit".to_string()),
            Some((code, r)) => {
                let r = self.resolve(r);
                match content_schema(r) {
                    None => ("Unit".into(), "Unit".into()),
                    Some(_) if code == "204" => ("Unit".into(), "Unit".into()),
                    Some(s) => {
                        let t = self.ty(s, &format!("{hint}Response"));
                        if code == "201" {
                            (t.clone(), format!("web.Created<{t}>"))
                        } else if has("404") && !t.ends_with('?') {
                            (format!("{t}?"), format!("{t}?"))
                        } else {
                            (t.clone(), t)
                        }
                    }
                }
            }
        };
        let server = if errors { format!("Result<{ok_server}, web.HttpStatus>") } else { ok_server };
        (format!("Result<{ok_client}>"), server)
    }
}

/// The schema of a body or response: JSON's, else the first.
fn content_schema(n: &Node) -> Option<&Node> {
    let content = n.get("content")?.entries();
    content
        .iter()
        .find(|(k, _)| k == "application/json" || k.ends_with("+json"))
        .or_else(|| content.first())
        .and_then(|(_, v)| v.get("schema"))
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            c => out.push(c),
        }
    }
    out
}

fn words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let boundary = c.is_ascii_uppercase()
            && !cur.is_empty()
            && (chars[i - 1].is_ascii_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase()));
        if boundary {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn capital(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + &c.as_str().to_ascii_lowercase(),
        None => String::new(),
    }
}

/// `created_at` and `Created-At` as `createdAt`.
fn field_name(s: &str) -> String {
    let w = words(s);
    let mut out = String::new();
    for (i, w) in w.iter().enumerate() {
        if i == 0 {
            out.push_str(&w.to_ascii_lowercase());
        } else {
            out.push_str(&capital(w));
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("n{out}");
    }
    if dovy_syntax::SyntaxKind::from_keyword(&out).is_some() {
        out.push('_');
    }
    out
}

/// `todo_item` and `todo-item` as `TodoItem`; names already in upper camel
/// case stay as written.
fn type_name(s: &str) -> String {
    let mut out: String = words(s)
        .iter()
        .map(|w| if w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) { w.clone() } else { capital(w) })
        .collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("T{out}");
    }
    out
}

fn variant_like(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_uppercase())
        && c.all(|c| c.is_ascii_alphanumeric())
        && dovy_syntax::SyntaxKind::from_keyword(s).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_and_json_read_the_same_tree() {
        let yaml = "openapi: 3.1.0\ninfo:\n  title: Todos # a comment\n  description: |\n    Line one\n    Line two\npaths:\n  /todos:\n    get:\n      tags: [a, \"b c\"]\n      parameters:\n        - name: q\n          in: query\n          required: true\n        - {name: limit, in: query}\n";
        let json = r#"{"openapi": "3.1.0", "info": {"title": "Todos", "description": "Line one\nLine two\n"}, "paths": {"/todos": {"get": {"tags": ["a", "b c"], "parameters": [{"name": "q", "in": "query", "required": true}, {"name": "limit", "in": "query"}]}}}}"#;
        assert_eq!(parse_document(yaml).unwrap(), parse_document(json).unwrap());
    }

    #[test]
    fn names_follow_dovy_style() {
        assert_eq!(field_name("created_at"), "createdAt");
        assert_eq!(field_name("X-Request-Id"), "xRequestId");
        assert_eq!(field_name("match"), "match_");
        assert_eq!(field_name("HTTPStatus"), "httpStatus");
        assert_eq!(type_name("todo_item"), "TodoItem");
        assert_eq!(type_name("NewTodo"), "NewTodo");
    }

    #[test]
    fn a_document_becomes_types_and_traits() {
        let doc = r##"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"},
          "paths": {"/todos/{todo_id}": {"get": {"operationId": "findTodo",
            "parameters": [{"name": "todo_id", "in": "path", "required": true, "schema": {"type": "integer"}}],
            "responses": {"200": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Todo"}}}}, "404": {"description": "none"}}}}},
          "components": {"schemas": {"Todo": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}, "due_at": {"type": "string"}}}}}}"##;
        let out = generate(doc, "t.json").unwrap();
        assert!(out.contains("@Name(\"due_at\") pub dueAt: String? = null"), "{out}");
        assert!(out.contains("@Get(\"/todos/{todoId}\")\n    fun findTodo(todoId: Int): Result<Todo?>"), "{out}");
        assert!(out.contains("fun findTodo(todoId: Int): Todo? = service.findTodo(todoId)"), "{out}");
    }
}
