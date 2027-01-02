// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The packages a file can import and what they declare: the names its
//! imports bring, those an import would bring, and the imports themselves,
//! written and put in order (chapters 12.2 and 17.2).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxNode, TextRange, TextSize};

use super::actions::{Edit, Problem};
use super::analysis::{Analysis, Member};

/// A declaration another package can import, as its text says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Exported {
    pub name: String,
    pub kind: Member,
    pub annotation: bool,
    /// What is written after its name starts with: `()` for a function
    /// without parameters, `(` for one with some, nothing for the rest.
    pub call: &'static str,
    /// Its documentation.
    pub docs: String,
}

/// A name that an import would bring: the path of the import, and what it
/// names, none for a package.
pub struct Found {
    pub path: String,
    pub what: Option<Exported>,
}

/// How a file names packages: what Dovy publishes by its official name,
/// under the root `dovy`, unless a package of the project takes its place.
pub struct Packages<'a> {
    a: &'a Analysis,
    /// The project's own packages and its dependencies.
    others: BTreeSet<String>,
}

fn first(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

/// How the program names a package: `time` for `std.time`.
fn own_name(package: &str) -> &str {
    package.strip_prefix("std.").unwrap_or(package)
}

impl<'a> Packages<'a> {
    pub fn of(a: &'a Analysis) -> Packages<'a> {
        let named = a.hir.file_packages.iter().filter(|p| !p.is_empty() && !p.starts_with("std."));
        let others = named.map(|p| first(p).to_string()).chain(a.deps.iter().cloned()).collect();
        Packages { a, others }
    }

    /// The packages of the program, the library's under `std`.
    pub fn loaded(&self) -> BTreeSet<&'a str> {
        self.a.hir.file_packages.iter().filter(|p| !p.is_empty()).map(String::as_str).collect()
    }

    /// The name `package` is imported by.
    pub fn official(&self, package: &str) -> String {
        let own = own_name(package);
        if self.others.contains("dovy") {
            return own.to_string();
        }
        if !package.starts_with("std.") {
            let published = self.a.deps.iter().any(|d| d == first(package));
            return published.then(|| dovy_hir::official_package(package)).flatten().unwrap_or(own.to_string());
        }
        let name = dovy_hir::official_name(own);
        let under = first(name.strip_prefix("dovy.").unwrap_or(&name));
        if self.others.contains(dovy_hir::root_name(under)) { own.to_string() } else { name }
    }

    /// Whether `path`, as an import writes it, is `package`.
    pub fn is(&self, package: &str, path: &str) -> bool {
        !package.is_empty() && (own_name(package) == path || self.official(package) == path)
    }

    /// What a file of `from` could import that starts as `wanted` says: each
    /// with its path, the project's own before the library's.
    fn importable(&self, from: &str, wanted: &dyn Fn(&str) -> bool) -> Vec<Found> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut add = |package: &str, found: Vec<&Exported>| {
            for e in found {
                let path = format!("{}.{}", self.official(package), e.name);
                if seen.insert(path.clone()) {
                    out.push(Found { path, what: Some(e.clone()) });
                }
            }
        };
        for (i, f) in self.a.files.iter().enumerate() {
            let Some(package) = self.a.hir.file_packages.get(i) else { continue };
            if package.is_empty() || package == from || package.starts_with("std.") || i == self.a.hir.prelude_file {
                continue;
            }
            let all = exported(&f.text);
            add(package, all.iter().filter(|e| wanted(&e.name)).collect());
        }
        // One named as a package of the library's comes before it.
        for (package, all) in library() {
            if format!("std.{package}") != from && !self.others.contains(first(package)) {
                add(&format!("std.{package}"), all.iter().filter(|e| wanted(&e.name)).collect());
            }
        }
        out
    }

    /// Every package that `file` can import, by the name it is imported by.
    fn all(&self) -> BTreeSet<String> {
        let loaded = self.loaded().into_iter().map(|p| self.official(p));
        let library = library().keys().filter(|p| !self.others.contains(first(p)));
        loaded.chain(library.map(|p| self.official(&format!("std.{p}")))).collect()
    }
}

/// What the packages of the library declare, read once.
fn library() -> &'static BTreeMap<&'static str, Vec<Exported>> {
    static READ: OnceLock<BTreeMap<&'static str, Vec<Exported>>> = OnceLock::new();
    READ.get_or_init(|| {
        let mut out: BTreeMap<&'static str, Vec<Exported>> = BTreeMap::new();
        for (package, text) in crate::stdlib::texts() {
            out.entry(package).or_default().extend(exported(text));
        }
        out
    })
}

const MODIFIERS: &[&str] = &["open ", "static ", "unsafe ", "comptime ", "lazy ", "shared "];
const HEADS: &[(&str, Member)] = &[
    ("fun ", Member::Function),
    ("value ", Member::Type),
    ("class ", Member::Type),
    ("enum ", Member::Type),
    ("trait ", Member::Trait),
    ("type ", Member::Type),
    ("annotation ", Member::Type),
    ("const ", Member::Local),
    ("let ", Member::Local),
];

/// The declarations of `text` that are `pub`: those at the start of a line,
/// without parsing the rest.
fn exported(text: &str) -> Vec<Exported> {
    let mut out = Vec::new();
    let mut docs: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some(d) = line.strip_prefix("///") {
            docs.push(d.strip_prefix(' ').unwrap_or(d).trim_end());
            continue;
        }
        // An annotation stands between a declaration and what is said of it.
        if line.starts_with(['@', ' ', ')']) && !docs.is_empty() {
            continue;
        }
        let said = std::mem::take(&mut docs);
        let Some(mut rest) = line.strip_prefix("pub ") else {
            continue;
        };
        while let Some(after) = MODIFIERS.iter().find_map(|m| rest.strip_prefix(m)) {
            rest = after;
        }
        let Some((head, kind, rest)) = HEADS.iter().find_map(|(h, k)| rest.strip_prefix(h).map(|r| (*h, *k, r))) else {
            continue;
        };
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        // A function of a type is not imported by its name.
        let header = after.split('(').next().unwrap_or(after);
        if name.is_empty() || name.starts_with("__") || head == "fun " && header.contains('.') {
            continue;
        }
        let call = match (kind, after.find('(').map(|i| &after[i..])) {
            (Member::Function, Some(p)) if p.starts_with("()") => "()",
            (Member::Function, _) => "(",
            _ => "",
        };
        out.push(Exported {
            name: name.to_string(),
            kind,
            annotation: head == "annotation ",
            call,
            docs: said.join("\n"),
        });
    }
    out
}

/// An import of a file.
struct Import {
    node: SyntaxNode,
    /// Its parts before the names between braces.
    path: Vec<String>,
    /// The names between braces; `*` for all.
    names: Vec<String>,
    alias: Option<String>,
}

fn named_in(node: &SyntaxNode) -> Vec<String> {
    node.descendants().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect()
}

fn imports_of(root: &SyntaxNode) -> Vec<Import> {
    let mut out = Vec::new();
    for node in root.children().filter(|n| n.kind() == IMPORT) {
        let of = |k| node.children().find(|n| n.kind() == k);
        // `import c "zlib.h"` has no path.
        let Some(path) = of(PATH) else { continue };
        let mut names = of(IMPORT_NAMES).map(|n| named_in(&n)).unwrap_or_default();
        if node.children_with_tokens().any(|e| e.kind() == STAR) {
            names.push("*".into());
        }
        let alias =
            of(IMPORT_ALIAS).and_then(|n| n.children().find(|c| c.kind() == NAME)).map(|n| n.text().to_string());
        out.push(Import { path: named_in(&path), names, alias, node });
    }
    out
}

/// The names a file can write without an import, or brings with one.
pub struct Scope {
    /// For each file of the program, which of its names.
    files: Vec<Reach>,
}

enum Reach {
    Nothing,
    All,
    /// `pub` ones only.
    Public,
    /// These, each by the name it is given.
    Names(HashMap<String, String>),
}

impl Scope {
    /// How `name`, declared at `at` of `file`, is written here; none when it
    /// is not in scope. The names of the prelude are not asked for.
    pub fn label(&self, a: &Analysis, file: usize, at: TextRange, name: &str) -> Option<String> {
        match self.files.get(file)? {
            Reach::Nothing => None,
            Reach::All => Some(name.to_string()),
            Reach::Public => a.is_pub(file, at).then(|| name.to_string()),
            Reach::Names(names) => names.get(name).cloned(),
        }
    }
}

impl Analysis {
    /// The names that `file` can write.
    pub fn scope_of(&self, file: usize) -> Scope {
        let packages = Packages::of(self);
        let none = String::new();
        let own = self.hir.file_packages.get(file).unwrap_or(&none);
        let imports = imports_of(&self.files[file].parse.syntax());
        let mut by_package: HashMap<&str, Option<HashMap<String, String>>> = HashMap::new();
        for p in packages.loaded() {
            for i in &imports {
                let whole = i.path.join(".");
                if i.names.is_empty() {
                    let (name, path) = (i.path.last(), i.path[..i.path.len().saturating_sub(1)].join("."));
                    if let Some(name) = name.filter(|_| packages.is(p, &path)) {
                        let label = i.alias.as_ref().unwrap_or(name).clone();
                        if let Some(m) = by_package.entry(p).or_insert_with(|| Some(HashMap::new())) {
                            m.insert(name.clone(), label);
                        }
                    }
                } else if packages.is(p, &whole) {
                    if i.names[0] == "*" {
                        by_package.insert(p, None);
                    } else if let Some(m) = by_package.entry(p).or_insert_with(|| Some(HashMap::new())) {
                        m.extend(i.names.iter().map(|n| (n.clone(), n.clone())));
                    }
                }
            }
        }
        let reach = |(f, p): (usize, &String)| {
            if f == self.hir.prelude_file {
                return Reach::Nothing;
            }
            if p == own {
                return Reach::All;
            }
            match by_package.get(p.as_str()) {
                None => Reach::Nothing,
                Some(None) => Reach::Public,
                Some(Some(names)) => Reach::Names(names.clone()),
            }
        };
        Scope { files: self.hir.file_packages.iter().enumerate().map(reach).collect() }
    }

    /// The packages `file` imports whole, each by the name it is given and
    /// by its files: `json` after `import dovy.format.json`.
    pub fn packages_named(&self, file: usize) -> Vec<(String, String, Vec<usize>)> {
        let packages = Packages::of(self);
        let mut out = Vec::new();
        for i in imports_of(&self.files[file].parse.syntax()).iter().filter(|i| i.names.is_empty()) {
            let path = i.path.join(".");
            let of = self.hir.file_packages.iter().enumerate().filter(|(_, p)| packages.is(p, &path));
            let files: Vec<usize> = of.map(|(f, _)| f).collect();
            if let Some(label) = i.alias.as_ref().or(i.path.last()).filter(|_| !files.is_empty()) {
                out.push((label.clone(), path, files));
            }
        }
        out
    }

    /// What `file` could import whose name `wanted` takes.
    pub fn importable(&self, file: usize, wanted: &dyn Fn(&str) -> bool) -> Vec<Found> {
        let none = String::new();
        let own = self.hir.file_packages.get(file).unwrap_or(&none);
        Packages::of(self).importable(own, wanted)
    }

    /// The imports that give a meaning to `name`, which has none in `file`:
    /// of what a package declares, and of a package where `name` is followed
    /// by a dot.
    pub fn imports_for(&self, file: usize, name: &str, dotted: bool, annotation: bool) -> Vec<String> {
        let found = self.importable(file, &|n| n == name);
        let fits = |f: &Found| f.what.as_ref().is_some_and(|w| w.annotation == annotation);
        let mut out: Vec<String> = found.into_iter().filter(fits).map(|f| f.path).collect();
        if dotted && !annotation {
            let all = Packages::of(self).all();
            out.extend(all.into_iter().filter(|p| p.rsplit('.').next() == Some(name)));
        }
        out
    }

    /// The edit that imports `path` in `file`: into the braces of an import
    /// of the same package, or on a line of its own, in order.
    pub fn add_import(&self, file: usize, path: &str) -> Edit {
        let f = &self.files[file];
        let root = f.parse.syntax();
        let imports = imports_of(&root);
        let (package, name) = path.rsplit_once('.').unwrap_or(("", path));
        let empty = |at: TextSize| TextRange::empty(at);
        let same = |i: &&Import| !i.names.is_empty() && i.names[0] != "*" && i.path.join(".") == package;
        if let Some(i) = imports.iter().find(same)
            && let Some(names) = i.node.children().find(|n| n.kind() == IMPORT_NAMES)
        {
            let items: Vec<SyntaxNode> = names.children().collect();
            return match items.iter().find(|n| n.text().to_string().as_str() > name) {
                Some(n) => (file, empty(n.text_range().start()), format!("{name}, ")),
                None => (file, empty(items[items.len() - 1].text_range().end()), format!(", {name}")),
            };
        }
        let line = format!("import {path}");
        if let Some(i) = imports.iter().find(|i| i.path.join(".").as_str() > path) {
            return (file, empty(start_of(&i.node)), format!("{line}\n"));
        }
        if let Some(last) = imports.last() {
            return (file, empty(last.node.text_range().end()), format!("\n{line}"));
        }
        // Before the first declaration, with what is said of it.
        let Some(item) = root.children().next() else { return (file, empty(0.into()), format!("{line}\n")) };
        let mut at = start_of(&item);
        let mut lines = 0;
        let mut t = item.first_token().and_then(|t| t.prev_token());
        while let Some(x) = t {
            match x.kind() {
                NEWLINE => lines += x.text().matches('\n').count(),
                WHITESPACE => {}
                COMMENT | DOC_COMMENT if lines < 2 => {
                    at = x.text_range().start();
                    lines = 0;
                }
                _ => break,
            }
            if lines > 1 {
                break;
            }
            t = x.prev_token();
        }
        (file, empty(at), format!("{line}\n\n"))
    }

    /// The edits that put the imports of `file` in order: sorted, each once,
    /// those that `problems` says unused left out. Imports with a blank line
    /// or a comment between them stay apart.
    pub fn organised(&self, file: usize, problems: &[Problem]) -> Vec<Edit> {
        let f = &self.files[file];
        let unused: Vec<TextRange> = problems
            .iter()
            .filter(|p| p.file == file && p.help.as_deref() == Some("remove the import"))
            .map(|p| p.range)
            .collect();
        let mut runs: Vec<Vec<SyntaxNode>> = Vec::new();
        for node in f.parse.syntax().children().filter(|n| n.kind() == IMPORT) {
            let joined = runs.last().and_then(|r| r.last()).is_some_and(|p| {
                let between = TextRange::new(p.text_range().end(), node.text_range().start().max(p.text_range().end()));
                let text = self.text(file, between);
                text.trim().is_empty() && text.matches('\n').count() == 1
            });
            // One with a comment in it is left where it is.
            let plain = !node.descendants_with_tokens().any(|e| matches!(e.kind(), COMMENT | DOC_COMMENT));
            match runs.last_mut().filter(|_| joined && plain) {
                Some(r) => r.push(node),
                None if plain => runs.push(vec![node]),
                None => {}
            }
        }
        let mut out = Vec::new();
        for run in runs {
            let whole = TextRange::new(run[0].text_range().start(), run[run.len() - 1].text_range().end());
            let mut lines: Vec<String> = run.iter().filter_map(|n| tidied(n, &unused)).collect();
            lines.sort_by_cached_key(|l| sort_key(l));
            lines.dedup();
            let text = lines.join("\n");
            if text == self.text(file, whole) {
                continue;
            }
            if text.is_empty() {
                out.push((file, super::actions::whole_lines(&f.text, whole), text));
            } else {
                out.push((file, whole, text));
            }
        }
        out
    }
}

/// The path first, whatever is written before it.
fn sort_key(line: &str) -> (String, String) {
    let path = line.split("import ").nth(1).unwrap_or(line);
    (path.replace(['{', '}'], ""), line.to_string())
}

/// Where a declaration starts, past the blanks the tree puts in it.
fn start_of(node: &SyntaxNode) -> TextSize {
    let tokens = node.descendants_with_tokens().filter_map(NodeOrToken::into_token);
    tokens.filter(|t| !t.kind().is_trivia()).map(|t| t.text_range().start()).next().unwrap_or(node.text_range().start())
}

/// An import without the names at `unused`, the others in order; none when
/// nothing of it is left.
fn tidied(node: &SyntaxNode, unused: &[TextRange]) -> Option<String> {
    let text = node.text().to_string();
    let gone = |r: TextRange| unused.contains(&r);
    let Some(names) = node.children().find(|n| n.kind() == IMPORT_NAMES) else {
        let hit = unused.iter().any(|u| node.text_range().contains_range(*u));
        return (!hit).then_some(text);
    };
    let items: Vec<SyntaxNode> = names.children().collect();
    // The whole import is unused: the problem is not at one of its names.
    let at_names = |u: &TextRange| names.text_range().contains_range(*u);
    if unused.iter().any(|u| node.text_range().contains_range(*u) && !at_names(u)) {
        return None;
    }
    let kept = items.iter().filter(|n| !gone(n.text_range())).map(|n| n.text().to_string());
    let mut kept: Vec<String> = kept.collect();
    if kept.is_empty() {
        return None;
    }
    let before: Vec<String> = items.iter().map(|n| n.text().to_string()).collect();
    kept.sort();
    kept.dedup();
    if kept == before {
        return Some(text);
    }
    let start = usize::from(names.text_range().start() - node.text_range().start());
    let end = usize::from(names.text_range().end() - node.text_range().start());
    Some(format!("{}{{{}}}{}", &text[..start], kept.join(", "), &text[end..]))
}
