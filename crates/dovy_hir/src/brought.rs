// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What composed annotations bring that the compiler reads from the text
//! of a declaration (chapter 13.6): `@Repository`, `@Query`, `@Table` and
//! the others of [`READ`], which say what to generate before anything is
//! declared.
//!
//! For each use of a composed annotation that lists one, those it brings
//! are written after the file, with the arguments of the use put in, on a
//! constant named after the place of the use. `web::annotation_named`
//! finds them there, and what is wrong with them is reported at the use.
//! The constant itself is never declared.

use std::cell::RefCell;
use std::collections::HashSet;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange, TextSize};

use crate::collect::{child, initializer, name_of};

/// The built-in annotations read from the text of what they are on.
pub(crate) const READ: &[&str] = &[
    "Repository",
    "Query",
    "Load",
    "Table",
    "Document",
    "SoftDelete",
    "History",
    "Filter",
    "CachedRows",
    "BeforeInsert",
    "BeforeUpdate",
    "BeforeWrite",
    "Id",
    "HasMany",
    "HasOne",
    "BelongsTo",
    "ManyToMany",
    "Embedded",
    "Renamed",
    "Version",
    "CreatedAt",
    "UpdatedAt",
    "CreatedBy",
    "UpdatedBy",
    "DeletedAt",
    "TenantId",
    "AsJson",
    "Separated",
    "Encrypted",
    "NaturalId",
    "HttpClient",
    "Get",
    "Post",
    "Put",
    "Patch",
    "Delete",
    "Body",
    "GraphQLClient",
    "Operation",
    "Mapper",
    "Map",
    "Ignore",
    "IgnoreSource",
    "InverseOf",
    "Target",
    "Loaded",
    "Owned",
    "Builder",
    "Soa",
];

/// How the constants are named: this, then where the use starts and ends.
const PLACE: &str = "__brought_";

thread_local! {
    /// Where the uses with something written after their file start, in
    /// any file: a quick answer for the declarations that have none.
    static USES: RefCell<HashSet<TextSize>> = RefCell::default();
}

/// A composed annotation, as written.
struct Composed {
    file: usize,
    name: String,
    /// Its parameters with their defaults.
    params: Vec<(String, Option<String>)>,
    parts: Vec<SyntaxNode>,
}

struct Found<'a> {
    composed: Vec<Composed>,
    /// The annotations the program declares, by name, with their files.
    own: Vec<(usize, String)>,
    packages: &'a [&'a str],
    /// What each file imports.
    imports: Vec<Vec<String>>,
}

/// The files with what their composed annotations bring written after
/// them; nothing when none does. `packages` has the package of each file.
pub(crate) fn with_brought(files: &[Parse], packages: &[&str]) -> Option<Vec<Parse>> {
    USES.with_borrow_mut(HashSet::clear);
    let found = read(files, packages)?;
    let names: Vec<&str> = found.composed.iter().map(|c| c.name.as_str()).collect();
    let mut out: Option<Vec<Parse>> = None;
    for (file, parse) in files.iter().enumerate() {
        if !names.iter().any(|n| parse.text().contains(n)) {
            continue;
        }
        let mut extra = String::new();
        for a in parse.syntax().descendants().filter(|n| n.kind() == ANNOTATION) {
            // A part of a composed annotation is reached from its uses.
            if a.parent().is_some_and(|p| p.kind() == LIST_EXPR) {
                continue;
            }
            let mut texts = Vec::new();
            found.bring(file, &a, &[], 0, &mut texts);
            if texts.is_empty() {
                continue;
            }
            let at = a.text_range();
            USES.with_borrow_mut(|u| u.insert(at.start()));
            extra.push_str(&format!(
                "\n{}\nconst {PLACE}{}_{}: Int = 0\n",
                texts.join("\n"),
                u32::from(at.start()),
                u32::from(at.end())
            ));
        }
        if !extra.is_empty() {
            out.get_or_insert_with(|| files.to_vec())[file] = parse.edited(&[], &format!("\n{extra}"));
        }
    }
    out
}

/// The composed annotations of `files` that list one of [`READ`], itself
/// or through others; `None` when there is none.
fn read<'a>(files: &[Parse], packages: &'a [&'a str]) -> Option<Found<'a>> {
    let mut composed = Vec::new();
    let mut own = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        // The prelude has none.
        if !parse.text().contains("annotation ") || parse.text().contains("\npub annotation Deprecated(") {
            continue;
        }
        for decl in parse.tree().decls().filter(|d| d.kind() == ANNOTATION_DECL) {
            let Some((name, _)) = name_of(&decl) else { continue };
            // `@Owned` is known by its name, as the built-in ones are.
            if name != "Owned" {
                own.push((file, name.clone()));
            }
            let Some(list) = child(&decl, LIST_EXPR) else { continue };
            let fields = child(&decl, HEADER);
            let params = fields
                .iter()
                .flat_map(|h| h.children().filter(|n| n.kind() == FIELD))
                .filter_map(|f| Some((name_of(&f)?.0, initializer(&f).map(|e| e.text().to_string()))))
                .collect();
            let parts = list.children().filter(|n| n.kind() == ANNOTATION).collect();
            composed.push(Composed { file, name, params, parts });
        }
    }
    let named = |c: &Composed| c.parts.iter().filter_map(last_name).collect::<Vec<_>>();
    let mut reach: HashSet<String> = READ.iter().map(|n| n.to_string()).collect();
    loop {
        let before = reach.len();
        for c in &composed {
            if named(c).iter().any(|n| reach.contains(n)) {
                reach.insert(c.name.clone());
            }
        }
        if reach.len() == before {
            break;
        }
    }
    composed.retain(|c| named(c).iter().any(|n| reach.contains(n)));
    if composed.is_empty() {
        return None;
    }
    let imports = files
        .iter()
        .map(|p| p.tree().decls().filter(|d| d.kind() == IMPORT).map(|d| d.text().to_string()).collect())
        .collect();
    Some(Found { composed, own, packages, imports })
}

/// The name an annotation is written with, without its package.
fn last_name(a: &SyntaxNode) -> Option<String> {
    let path = child(a, PATH)?.text().to_string();
    Some(path.trim().rsplit('.').next()?.trim().to_string())
}

impl Found<'_> {
    /// Whether what `of` declares is what `name` means in `file`: it is in
    /// the file's package, or in one that the file imports.
    fn sees(&self, file: usize, of: usize, name: &str) -> bool {
        if file == of || self.packages.get(file) == self.packages.get(of) {
            return true;
        }
        let package = self.packages.get(of).copied().unwrap_or("");
        let last = package.rsplit('.').next().unwrap_or(package);
        let word = |c: char| !(c.is_alphanumeric() || c == '_');
        self.imports[file].iter().any(|i| {
            let words: Vec<&str> = i.split(word).filter(|w| !w.is_empty()).collect();
            words.contains(&last) && (!i.contains('{') || words.contains(&name))
        })
    }

    /// The composed annotation that `a`, written in `file`, uses.
    fn of(&self, file: usize, a: &SyntaxNode) -> Option<&Composed> {
        let name = last_name(a)?;
        self.composed.iter().find(|c| c.name == name && self.sees(file, c.file, &name))
    }

    /// Each annotation of [`READ`] that the use `a` in `file` brings, as
    /// text. `outer` are the arguments of the composed one it is part of.
    fn bring(&self, file: usize, a: &SyntaxNode, outer: &[(String, String)], depth: usize, out: &mut Vec<String>) {
        // One that lists itself is reported elsewhere.
        let Some(c) = self.of(file, a).filter(|_| depth < 8) else { return };
        let given = arguments(a, outer);
        let mut args: Vec<(String, String)> = Vec::new();
        for (i, (p, default)) in c.params.iter().enumerate() {
            let by_name = given.iter().find(|(n, _)| n.as_deref() == Some(p));
            let by_place = given.get(i).filter(|(n, _)| n.is_none());
            if let Some(v) = by_name.or(by_place).map(|(_, v)| v.clone()).or_else(|| default.clone()) {
                args.push((p.clone(), v));
            }
        }
        for part in &c.parts {
            let Some(name) = last_name(part) else { continue };
            if self.of(c.file, part).is_some() {
                self.bring(c.file, part, &args, depth + 1, out);
            } else if READ.contains(&name.as_str())
                && !self.own.iter().any(|(f, n)| *n == name && self.sees(c.file, *f, &name))
            {
                let list: Vec<String> = arguments(part, &args)
                    .into_iter()
                    .map(|(n, v)| n.map_or(v.clone(), |n| format!("{n} = {v}")))
                    .collect();
                let list = if list.is_empty() { String::new() } else { format!("({})", list.join(", ")) };
                out.push(format!("@{name}{list}"));
            }
        }
    }
}

/// The arguments of the annotation `a`, each with its name if it has one;
/// one that names a parameter of `outer` is what it stands for.
fn arguments(a: &SyntaxNode, outer: &[(String, String)]) -> Vec<(Option<String>, String)> {
    let list = child(a, ARG_LIST);
    let args = list.iter().flat_map(|l| l.children().filter(|n| n.kind() == ARG));
    args.filter_map(|arg| {
        let expr = arg.children().filter(|n| n.kind() != NAME).last()?;
        let text = expr.text().to_string();
        let given = outer.iter().find(|(p, _)| expr.kind() == PATH_EXPR && *p == text.trim());
        let name = child(&arg, NAME).map(|n| n.text().to_string().trim().to_string());
        Some((name, given.map_or(text.trim().to_string(), |(_, v)| v.clone())))
    })
    .collect()
}

/// Whether `name` is that of a constant written here.
pub(crate) fn is_place(name: &str) -> bool {
    name.starts_with(PLACE)
}

/// The annotation `name` that a composed one brings to `node`, and where
/// that one is used.
pub(crate) fn annotation(node: &SyntaxNode, name: &str) -> Option<(SyntaxNode, TextRange)> {
    if USES.with_borrow(HashSet::is_empty) {
        return None;
    }
    let uses = node.children().filter(|n| n.kind() == ANNOTATION).map(|a| a.text_range());
    let uses: Vec<TextRange> = uses.filter(|r| USES.with_borrow(|u| u.contains(&r.start()))).collect();
    uses.into_iter().find_map(|r| {
        let wanted = format!("{PLACE}{}_{}", u32::from(r.start()), u32::from(r.end()));
        let root = node.ancestors().last()?;
        let place = root.children().find(|d| d.kind() == CONST_DECL && name_of(d).is_some_and(|(n, _)| n == wanted))?;
        Some((crate::web::written_annotation(&place, name)?, r))
    })
}

/// Where what is written here is in `file`, each with its use.
pub(crate) fn places(file: &Parse) -> Vec<(TextRange, TextRange)> {
    if USES.with_borrow(HashSet::is_empty) || !file.text().contains(PLACE) {
        return Vec::new();
    }
    let tree = file.tree();
    let places = tree.decls().filter(|d| d.kind() == CONST_DECL).filter_map(|d| {
        let (name, _) = name_of(&d)?;
        let (start, end) = name.strip_prefix(PLACE)?.split_once('_')?;
        let at = |s: &str| s.parse().ok().map(|n: u32| TextSize::from(n));
        Some((d.text_range(), TextRange::new(at(start)?, at(end)?)))
    });
    places.collect()
}
