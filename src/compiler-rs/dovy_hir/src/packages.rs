// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Packages and imports (chapter 12.1 and 12.2).
//!
//! Every file belongs to a package, named by its directory under `src/`
//! (`orders`, `storage.postgres`; the root package has the empty name).
//! Each package has its own top-level names. A file sees its package's
//! names, then the names it imports, then the prelude's. Another
//! package's declaration is seen only if it is `pub`, or re-exported with
//! `pub import`. Packages of one project may import each other in a cycle (12.2).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::Diagnostic;
use crate::collect::{Cx, Item, Vis, child, vis_of};

/// The name of the prelude's package, which no file of a project can have.
pub(crate) const PRELUDE: &str = "<prelude>";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportKind {
    /// `import orders.Order`, `import orders.{Order, price}`.
    Name,
    /// `import storage.postgres as pg`: the package, as a qualifier.
    Package,
    /// `import math.*`.
    Star,
}

#[derive(Debug, Clone)]
pub(crate) struct Import {
    pub kind: ImportKind,
    /// The package imported from.
    pub pkg: usize,
    /// The declaration's name in that package (`Name` only).
    pub name: String,
    /// The name it gets in this file (empty for `Star`).
    pub bind: String,
    pub range: TextRange,
    /// `pub import`: re-exported from this file's package.
    pub public: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Packages {
    /// Dotted names; the root package is `""`.
    pub names: Vec<String>,
    pub file_pkg: Vec<usize>,
    pub files_of: Vec<Vec<usize>>,
    pub prelude: usize,
    pub items: Vec<HashMap<String, Item>>,
    /// The visibility written on each top-level declaration, with its file.
    /// A name without an entry (`Result`, `Ok`, `Err`) is public.
    pub vis: Vec<HashMap<String, (Vis, usize)>>,
    pub imports: Vec<Vec<Import>>,
    /// The imports used, by file and index.
    pub used: RefCell<HashSet<(usize, usize)>>,
    /// Those the bodies checked so far use, while `used` holds those of the
    /// body being checked.
    pub used_in_bodies: RefCell<HashSet<(usize, usize)>>,
    /// The project of each file, which import paths are relative to; all
    /// files are in the one project when empty.
    pub file_scope: Vec<usize>,
    pub scopes: Vec<crate::ProjectScope>,
    /// Per file: test code, whose imports reach every declaration of its
    /// own project (chapter 19.2).
    pub relaxed: Vec<bool>,
    /// Packages of C bindings (chapter 15.2): the header's shown name, and
    /// what the header declares that is not bound yet, with why.
    pub foreign: HashMap<usize, Foreign>,
    /// `import py "module" as name` (chapter 15.3), per file: the name, the
    /// module, and the `python` package that imports it when used.
    pub python: HashMap<(usize, String), (String, usize)>,
    /// The Python modules that a facade of Dovy's own library stands for
    /// (chapter 15.10), per file and name: the module and the facade.
    pub facades: HashMap<(usize, String), (String, usize)>,
}

#[derive(Debug, Default)]
pub(crate) struct Foreign {
    pub shown: String,
    pub unbound: HashMap<String, String>,
}

impl Packages {
    /// `pkgs` names the package of each file; the prelude is the last file.
    pub fn new(pkgs: &[&str]) -> Packages {
        let mut p = Packages::default();
        for (file, name) in pkgs.iter().enumerate() {
            let name = if file + 1 == pkgs.len() { PRELUDE } else { name };
            let id = match p.names.iter().position(|n| n == name) {
                Some(i) => i,
                None => {
                    p.names.push(name.to_string());
                    p.items.push(HashMap::new());
                    p.vis.push(HashMap::new());
                    p.files_of.push(Vec::new());
                    p.names.len() - 1
                }
            };
            p.file_pkg.push(id);
            p.files_of[id].push(file);
            p.imports.push(Vec::new());
        }
        p.prelude = p.file_pkg.last().copied().unwrap_or(0);
        p
    }

    /// [`Packages::new`], with each file's project.
    pub fn with_scopes(layout: &crate::Layout<'_>) -> Packages {
        let mut p = Packages::new(layout.packages);
        p.file_scope = layout.file_scope.to_vec();
        p.scopes = layout.scopes.to_vec();
        if let Some(t) = layout.tests {
            p.relaxed = t.test_files.clone();
            if let Some(r) = t.runner {
                p.relaxed.resize(r + 1, false);
                p.relaxed[r] = true;
            }
        }
        p
    }

    /// The Python module `file` imports under `name`, with the `python`
    /// package.
    pub fn python_module(&self, file: usize, name: &str) -> Option<(String, usize)> {
        self.python.get(&(file, name.to_string())).cloned()
    }

    /// The typed wrapper of the class `class` of the Python module `file`
    /// imports under `name`, when the module's stub declares it (15.3).
    pub fn python_class(&self, file: usize, name: &str, class: &str) -> Option<Item> {
        let (target, pkg) = self.python_module(file, name)?;
        self.items[pkg].get(&format!("__PyStub_{}_{class}", target.replace('.', "__"))).cloned()
    }

    /// Whether `file` works with Python: it imports a Python module or the
    /// `python` package, whose values are `dyn` by design (chapter 15.3).
    pub fn uses_python(&self, file: usize) -> bool {
        if self.python.keys().any(|(f, _)| *f == file) {
            return true;
        }
        self.imports.get(file).is_some_and(|list| {
            list.iter().any(|i| self.names.get(i.pkg).is_some_and(|n| n == "std.python" || n.ends_with(".std.python")))
        })
    }

    /// What the project of `file` says of Dovy's own libraries in place of
    /// Python packages (15.10).
    pub fn native_choices(&self, file: usize) -> Vec<String> {
        self.file_scope.get(file).and_then(|s| self.scopes.get(*s)).map(|s| s.native.clone()).unwrap_or_default()
    }

    /// `name` of the facade `pkg` (15.10), as written or in Dovy's shape:
    /// `accuracyScore` for `accuracy_score`.
    pub fn facade_item(&self, pkg: usize, name: &str) -> Option<Item> {
        self.exported(pkg, name).or_else(|| {
            self.facades.values().any(|(_, p)| *p == pkg).then(|| self.exported(pkg, &crate::native::camel(name)))?
        })
    }

    /// The Python module that has `name` when `file` writes `bind.name` and
    /// `bind` is a facade without it: the module, and whether the facade is
    /// a typed binding of that module (15.3), not a library in its place.
    pub fn native_gap(&self, file: usize, bind: &str, name: &str) -> Option<(String, bool)> {
        let key = (file, bind.to_string());
        let (target, pkg) = self.facades.get(&key)?;
        (self.python.contains_key(&key) && self.facade_item(*pkg, name).is_none())
            .then(|| (target.clone(), crate::native::typed_module(target, &self.native_choices(file)).is_some()))
    }

    /// Whether `file` is in a Python extension module (chapter 15.3).
    pub fn in_python_module(&self, file: usize) -> bool {
        self.file_scope.get(file).and_then(|s| self.scopes.get(*s)).is_some_and(|s| s.python_module)
    }

    /// Whether `file` belongs to a Java library (15.5).
    pub fn in_java_module(&self, file: usize) -> bool {
        self.file_scope.get(file).and_then(|s| self.scopes.get(*s)).is_some_and(|s| s.java_module)
    }

    /// Whether package `pkg` is in a project marked `migrated`.
    pub fn migrated(&self, pkg: usize) -> bool {
        let Some(&file) = self.files_of.get(pkg).and_then(|f| f.first()) else { return false };
        self.file_scope.get(file).and_then(|s| self.scopes.get(*s)).is_some_and(|s| s.migrated)
    }

    /// The full name of the package of `file`: `std.golang`.
    pub fn name_of(&self, file: usize) -> &str {
        self.names.get(self.pkg_of(file)).map_or("", |n| n)
    }

    pub fn pkg_of(&self, file: usize) -> usize {
        self.file_pkg[file]
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// The package an import path names from `file`: a package of the
    /// file's own project, or of one of its dependencies by its key.
    pub fn find_from(&self, file: usize, path: &str) -> Option<usize> {
        let Some(scope) = self.file_scope.get(file).and_then(|s| self.scopes.get(*s)) else {
            return self.find(path).filter(|p| *p != self.prelude);
        };
        let me = self.file_scope[file];
        let own = if scope.prefix.is_empty() { path.to_string() } else { format!("{}.{path}", scope.prefix) };
        // Only a package of the same project: the root's names do not
        // reach the dependencies' packages.
        if let Some(p) = self.find(&own).filter(|p| self.scope_of(*p) == Some(me)) {
            return Some(p);
        }
        let (first, rest) = path.split_once('.').map_or((path, None), |(a, b)| (a, Some(b)));
        // The project's root package, by the project's name.
        if !scope.name.is_empty() && first == scope.name {
            let name = match (rest, scope.prefix.is_empty()) {
                (None, _) => scope.prefix.clone(),
                (Some(r), true) => r.to_string(),
                (Some(r), false) => format!("{}.{r}", scope.prefix),
            };
            if let Some(p) = self.find(&name).filter(|p| self.scope_of(*p) == Some(me)) {
                return Some(p);
            }
        }
        let (_, global) = scope.deps.iter().find(|(k, _)| k == first)?;
        let name = match rest {
            Some(r) => format!("{global}.{r}"),
            None => global.clone(),
        };
        self.find(&name).filter(|p| *p != self.prelude)
    }

    /// Whether `first` names a module of the standard library from `file`:
    /// not a package or a dependency of the project that hides it.
    pub fn standard(&self, file: usize, first: &str) -> bool {
        let std = format!("std.{first}");
        match self.file_scope.get(file).and_then(|s| self.scopes.get(*s)) {
            Some(scope) => scope.deps.iter().find(|(k, _)| k == first).is_some_and(|(_, v)| *v == std),
            None => self.names.iter().any(|n| *n == std || n.starts_with(&format!("{std}."))),
        }
    }

    /// The project a package belongs to.
    fn scope_of(&self, pkg: usize) -> Option<usize> {
        self.files_of[pkg].first().and_then(|f| self.file_scope.get(*f).copied())
    }

    /// Whether `name` starts with the key of an optional dependency that
    /// the build of `file`'s project leaves out (12.7).
    pub fn left_out(&self, file: usize, name: &str) -> Option<&str> {
        let scope = self.file_scope.get(file).and_then(|s| self.scopes.get(*s))?;
        let first = name.split('.').next().unwrap_or(name);
        scope.off.iter().find(|k| *k == first).map(String::as_str)
    }

    /// What `[modules]` (12.3) says against `file` importing `pkg`: the
    /// message and its help. A module imports the packages of the project it
    /// lists, and another module's own package only, never one inside it.
    /// The root package, which puts the modules together, and test code
    /// import what they like.
    fn module_refusal(&self, file: usize, pkg: usize) -> Option<(String, String)> {
        let scope = self.file_scope.get(file).and_then(|s| self.scopes.get(*s))?;
        if scope.modules.is_empty() || self.relaxed.get(file).copied().unwrap_or(false) || !self.same_project(file, pkg)
        {
            return None;
        }
        let name = |p: usize| -> &str {
            let n = self.names[p].as_str();
            if n == scope.prefix {
                ""
            } else if scope.prefix.is_empty() {
                n
            } else {
                n.strip_prefix(scope.prefix.as_str()).and_then(|r| r.strip_prefix('.')).unwrap_or(n)
            }
        };
        let within = |n: &str, m: &str| n == m || n.strip_prefix(m).is_some_and(|r| r.starts_with('.'));
        // The module a package belongs to: the innermost.
        let module = |n: &str| scope.modules.iter().filter(|(m, _)| within(n, m)).max_by_key(|(m, _)| m.len());
        let (from, to) = (name(self.pkg_of(file)), name(pkg));
        if from.is_empty() {
            return None;
        }
        let (mine, its) = (module(from), module(to));
        if mine.map(|m| &m.0) == its.map(|m| &m.0) {
            return None;
        }
        let listed = mine.is_some_and(|(_, may)| may.iter().any(|m| m == to));
        if listed || (mine.is_none() && its.is_some_and(|(m, _)| m == to)) {
            return None;
        }
        // Of a module it may import, or by code in none, only the inside is
        // refused.
        if let Some((m, _)) = its
            && m != to
            && mine.is_none_or(|(_, may)| may.contains(m))
        {
            return Some((
                format!("`{to}` is inside the module `{m}`"),
                format!("import what `{m}` itself makes `pub`; [modules] in dovy.toml says what the modules are"),
            ));
        }
        let shown = if to.is_empty() { "the root package".to_string() } else { format!("`{to}`") };
        let (mine, may) = mine?;
        let help = if to.is_empty() {
            "the root package puts the modules together: move what they share to a package of its own".to_string()
        } else {
            let list: Vec<String> = may.iter().map(String::as_str).chain([to]).map(|m| format!("\"{m}\"")).collect();
            format!("if it should, say so in [modules] of dovy.toml: `{mine} = [{}]`", list.join(", "))
        };
        Some((format!("the module `{mine}` may not import {shown}"), help))
    }

    /// The package names `file` can import, for suggestions.
    fn importable(&self, file: usize) -> Vec<String> {
        let Some(scope) = self.file_scope.get(file).and_then(|s| self.scopes.get(*s)) else {
            return self.names.iter().filter(|n| !n.is_empty() && *n != PRELUDE).cloned().collect();
        };
        let mut out = Vec::new();
        let me = self.file_scope[file];
        for (pkg, n) in self.names.iter().enumerate() {
            if self.scope_of(pkg) != Some(me) || n.is_empty() || n == &scope.prefix {
                continue;
            }
            if scope.prefix.is_empty() {
                out.push(n.clone());
            } else if let Some(rest) = n.strip_prefix(&format!("{}.", scope.prefix)) {
                out.push(rest.to_string());
            }
        }
        out.extend(scope.deps.iter().map(|(k, _)| k.clone()));
        out
    }

    /// The package's shown name: `orders`, or `the root package`.
    pub fn shown(&self, pkg: usize) -> String {
        if let Some(f) = self.foreign.get(&pkg) {
            return f.shown.clone();
        }
        match self.names[pkg].as_str() {
            "" => "the root package".to_string(),
            n => format!("package `{n}`"),
        }
    }

    /// What `pkg` exports under `name`: its own `pub` declaration, or a
    /// name one of its files imports with `pub import`.
    pub fn exported(&self, pkg: usize, name: &str) -> Option<Item> {
        self.exported_at(pkg, name, 0)
    }

    fn exported_at(&self, pkg: usize, name: &str, depth: usize) -> Option<Item> {
        if depth > self.names.len() {
            return None;
        }
        if let Some(item) = self.items[pkg].get(name) {
            return match self.vis[pkg].get(name) {
                None | Some((Vis::Pub | Vis::PubRead, _)) => Some(*item),
                _ => None,
            };
        }
        self.files_of[pkg].iter().flat_map(|f| &self.imports[*f]).find_map(|i| match i.kind {
            ImportKind::Name if i.public && i.bind == name => self.exported_at(i.pkg, &i.name, depth + 1),
            ImportKind::Name if i.public && name.strip_prefix('@') == Some(i.bind.as_str()) => {
                self.exported_at(i.pkg, &format!("@{}", i.name), depth + 1)
            }
            ImportKind::Star if i.public => self.exported_at(i.pkg, name, depth + 1),
            _ => None,
        })
    }

    /// `name` of `pkg` as `file` may import it: exported, or, from test
    /// code, any declaration of its own project.
    pub fn import_item(&self, file: usize, pkg: usize, name: &str) -> Option<Item> {
        self.exported(pkg, name).or_else(|| {
            (self.relaxed.get(file).copied().unwrap_or(false) && self.same_project(file, pkg))
                .then(|| self.items[pkg].get(name).copied())
                .flatten()
        })
    }

    /// Whether `pkg` belongs to the project of `file`.
    pub fn same_project(&self, file: usize, pkg: usize) -> bool {
        pkg != self.prelude && (self.file_scope.is_empty() || self.scope_of(pkg) == self.file_scope.get(file).copied())
    }

    /// Whether the packages `a` and `b` are of one project, not the prelude.
    pub fn one_project(&self, a: usize, b: usize) -> bool {
        b != self.prelude && (self.file_scope.is_empty() || self.scope_of(a) == self.scope_of(b))
    }

    /// Whether `file` is of the project checked, not of the standard
    /// library or a dependency.
    pub fn own(&self, file: usize) -> bool {
        let pkg = self.pkg_of(file);
        let name = &self.names[pkg];
        let root = self.names.iter().position(|n| n.is_empty()).unwrap_or(0);
        !name.starts_with("std.") && !name.contains(".std.") && self.one_project(root, pkg)
    }

    /// A name `file` imports, marking the import used.
    pub fn imported(&self, file: usize, name: &str) -> Option<Item> {
        let imports = &self.imports[file];
        // Importing a `@Differentiable` function imports the derivatives
        // the compiler wrote for it (chapter 27.8).
        let derived = ["__vjp", "__grad", "__valueAndGrad", "__jacobian", "__jvp"]
            .iter()
            .find_map(|s| name.strip_suffix(s).map(|base| (base, *s)));
        let found = imports.iter().enumerate().find_map(|(k, i)| match i.kind {
            ImportKind::Name if i.bind == name => self.import_item(file, i.pkg, &i.name).map(|item| (k, item)),
            // `import web.{Get}` imports the annotation `@Get` too.
            ImportKind::Name if name.strip_prefix('@') == Some(i.bind.as_str()) => {
                self.import_item(file, i.pkg, &format!("@{}", i.name)).map(|item| (k, item))
            }
            ImportKind::Name if derived.is_some_and(|(base, _)| i.bind == base) => {
                let suffix = derived.map(|(_, s)| s).unwrap_or_default();
                self.import_item(file, i.pkg, &format!("{}{suffix}", i.name)).map(|item| (k, item))
            }
            _ => None,
        });
        let found = found.or_else(|| {
            imports.iter().enumerate().find_map(|(k, i)| match i.kind {
                ImportKind::Star => self.import_item(file, i.pkg, name).map(|item| (k, item)),
                _ => None,
            })
        });
        let (k, item) = found?;
        self.used.borrow_mut().insert((file, k));
        Some(item)
    }

    /// The package `file` imports under `name`, marking the import used.
    pub fn alias(&self, file: usize, name: &str) -> Option<usize> {
        let (k, i) =
            self.imports[file].iter().enumerate().find(|(_, i)| i.kind == ImportKind::Package && i.bind == name)?;
        self.used.borrow_mut().insert((file, k));
        Some(i.pkg)
    }

    /// Every name `file` can use without a qualifier, for suggestions.
    pub fn visible_names(&self, file: usize) -> Vec<String> {
        let own = self.pkg_of(file);
        let mut out: Vec<String> = self.items[own].keys().cloned().collect();
        for i in &self.imports[file] {
            match i.kind {
                ImportKind::Name => out.push(i.bind.clone()),
                ImportKind::Star => {
                    out.extend(self.items[i.pkg].keys().filter(|n| self.exported(i.pkg, n).is_some()).cloned());
                }
                ImportKind::Package => {}
            }
        }
        if own != self.prelude {
            let p = self.prelude;
            out.extend(self.items[p].keys().filter(|n| self.exported(p, n).is_some()).cloned());
        }
        out
    }
}

/// Read the imports of every file. Run once the packages are known and
/// before any name is resolved; whether each imported name exists is
/// checked by [`check_imports`], once every declaration is collected.
pub(crate) fn read_imports(cx: &mut Cx, files: &[Parse]) {
    for (file, parse) in files.iter().enumerate() {
        // The parser reports an import after a declaration.
        for decl in parse.tree().decls().filter(|d| d.kind() == IMPORT) {
            read_import(cx, file, &decl, files);
        }
        // A file with kernels sees `gpu` as `__gpu`, which the functions
        // generated next to them name (`kernel.rs`).
        if let Some(k) = parse.tree().decls().find(crate::kernel::uses_gpu)
            && let Some(pkg) = cx.pkgs.find_from(file, "gpu")
            && pkg != cx.pkgs.pkg_of(file)
        {
            let range = k.text_range();
            let bind = crate::kernel::GPU_ALIAS.to_string();
            cx.pkgs.imports[file].push(Import {
                kind: ImportKind::Package,
                pkg,
                name: String::new(),
                bind,
                range,
                public: false,
            });
        }
    }
}

fn read_import(cx: &mut Cx, file: usize, decl: &SyntaxNode, files: &[Parse]) {
    let public = vis_of(decl) == Vis::Pub;
    if let Some(f) = dovy_syntax::ast::ForeignImport::of(decl) {
        foreign_import(cx, file, &f, decl.text_range(), public, files);
        return;
    }
    let Some(path) = child(decl, PATH) else { return };
    let segs: Vec<SyntaxNode> = path.children().filter(|n| n.kind() == NAME_REF).collect();
    let written: Vec<String> = segs.iter().map(|s| s.text().to_string()).collect();
    // `import dovy.format.json`: the name under Dovy's root (12.2). A
    // package is qualified by its own name: `dovyflow` for `dovy.flow`.
    let Some(text) = under_root(cx, file, &written, path.text_range()) else { return };
    let alias = child(decl, IMPORT_ALIAS).and_then(|a| child(&a, NAME)).map(|n| n.text().to_string());
    let names = child(decl, IMPORT_NAMES);
    let star = decl.children_with_tokens().any(|t| t.kind() == STAR);
    let range = decl.text_range();
    let push = |cx: &mut Cx, kind, pkg, name: String, bind: String, range| {
        cx.pkgs.imports[file].push(Import { kind, pkg, name, bind, range, public });
    };
    if names.is_some() || star {
        let Some(pkg) = package(cx, file, &text, path.text_range()) else { return };
        if star {
            push(cx, ImportKind::Star, pkg, String::new(), String::new(), range);
        }
        for n in names.iter().flat_map(|n| n.children()).filter(|n| n.kind() == NAME_REF) {
            let name = n.text().to_string();
            push(cx, ImportKind::Name, pkg, name.clone(), name, n.text_range());
        }
        return;
    }
    let whole = text.join(".");
    if let Some(pkg) = cx.pkgs.find_from(file, &whole) {
        let bind = alias.unwrap_or_else(|| text.last().cloned().unwrap_or_default());
        push(cx, ImportKind::Package, pkg, String::new(), bind, range);
        return;
    }
    if text.len() < 2 {
        unknown_package(cx, file, &whole, path.text_range());
        return;
    }
    let Some(pkg) = package(cx, file, &text[..text.len() - 1], path.text_range()) else { return };
    let name = text.last().cloned().unwrap_or_default();
    push(cx, ImportKind::Name, pkg, name.clone(), alias.unwrap_or(name), range);
}

/// `import c "x.h" as x`: the `dovy` command has read the header into a
/// package of bindings (chapter 15.2), which the import binds.
fn foreign_import(
    cx: &mut Cx,
    file: usize,
    f: &dovy_syntax::ast::ForeignImport,
    range: TextRange,
    public: bool,
    files: &[Parse],
) {
    if f.lang == "py" {
        python_import(cx, file, f, range);
        return;
    }
    if f.lang != "c"
        && f.lang != "cpp"
        && f.lang != "openapi"
        && f.lang != "proto"
        && f.lang != "go"
        && f.lang != "rust"
    {
        let what = match f.lang.as_str() {
            "java" => "Java",
            "js" => "JavaScript",
            _ => {
                cx.error(
                    file,
                    range,
                    format!("Dovy does not import from `{}`", f.lang),
                    Some("the languages are `c`, `cpp`, `go`, `py`, `java`, `rust` and `js` (chapter 15), and schemas are imported with `openapi` and `proto` (chapter 18.8)".into()),
                );
                return;
            }
        };
        cx.not_yet(file, range, &format!("importing from {what}"));
        return;
    }
    let bind = f.bind();
    if !is_identifier(&bind) {
        cx.error(
            file,
            f.target_range,
            format!("`{}` does not give a name to import it as", f.target),
            Some(format!("name it: `import {} \"...\" as name`", f.lang)),
        );
        return;
    }
    match cx.pkgs.find_from(file, &f.package()) {
        Some(pkg) => {
            if !cx.pkgs.foreign.contains_key(&pkg) {
                let text = cx.pkgs.files_of[pkg].first().and_then(|f| files.get(*f)).map(|p| p.syntax().to_string());
                cx.pkgs.foreign.insert(
                    pkg,
                    Foreign {
                        shown: if f.lang == "c" {
                            format!("the C header \"{}\"", f.target)
                        } else if f.lang == "cpp" {
                            format!("the C++ header \"{}\"", f.target)
                        } else if f.lang == "proto" {
                            format!("the Protocol Buffers file \"{}\"", f.target)
                        } else if f.lang == "go" {
                            format!("the Go package \"{}\"", f.target)
                        } else if f.lang == "rust" {
                            format!("the Rust module \"{}\"", f.target)
                        } else {
                            format!("the OpenAPI document \"{}\"", f.target)
                        },
                        unbound: unbound(&text.unwrap_or_default()),
                    },
                );
            }
            cx.pkgs.imports[file].push(Import {
                kind: ImportKind::Package,
                pkg,
                name: String::new(),
                bind,
                range,
                public,
            })
        }
        None if f.lang == "proto" => cx.error(
            file,
            f.target_range,
            format!("the Protocol Buffers file `{}` was not read", f.target),
            Some("`import proto` is compiled by the `dovy` command, which reads the file".into()),
        ),
        None if f.lang == "go" => cx.error(
            file,
            f.target_range,
            format!("the Go package `{}` was not read", f.target),
            Some("`import go` is compiled by the `dovy` command, which reads the package with the Go toolchain".into()),
        ),
        None if f.lang == "rust" => cx.error(
            file,
            f.target_range,
            format!("the Rust module `{}` was not read", f.target),
            Some("`import rust` is compiled by the `dovy` command, which reads the crate with Cargo".into()),
        ),
        None if f.lang == "openapi" => cx.error(
            file,
            f.target_range,
            format!("the OpenAPI document `{}` was not read", f.target),
            Some("`import openapi` is compiled by the `dovy` command, which reads the document".into()),
        ),
        None => cx.error(
            file,
            f.target_range,
            format!("the C header `{}` was not read", f.target),
            Some("`import c` is compiled by the `dovy` command, which reads the header with clang".into()),
        ),
    }
}

/// `import py "module" as name`: `name` is the module, as `dyn`, imported
/// when first used (chapter 15.3).
fn python_import(cx: &mut Cx, file: usize, f: &dovy_syntax::ast::ForeignImport, range: TextRange) {
    let bind = f.alias.clone().unwrap_or_else(|| f.target.rsplit('.').next().unwrap_or(&f.target).to_string());
    if !is_identifier(&bind) {
        cx.error(
            file,
            f.target_range,
            format!("`{}` does not give a name to import it as", f.target),
            Some("name it: `import py \"...\" as name`".into()),
        );
        return;
    }
    // Dovy's own library first (15.10): its facade is bound, and Python has
    // the names it lacks, when the build has Python.
    let choices = cx.pkgs.native_choices(file);
    let facade = crate::native::of_module(&f.target, &choices)
        .filter(|n| !crate::native::kept(&choices, n))
        .and_then(|n| cx.pkgs.find_from(file, n.facade).map(|p| (n, p)));
    let python = cx.pkgs.find_from(file, "python");
    if let Some((n, pkg)) = facade {
        // `native = "only"`: what the facade lacks is an error.
        let python = python.filter(|_| !crate::native::only(&choices, &n));
        cx.pkgs
            .foreign
            .entry(pkg)
            .or_insert_with(|| Foreign { shown: format!("Dovy's own `{}`", n.module), unbound: HashMap::new() });
        cx.pkgs.facades.insert((file, bind.clone()), (f.target.clone(), pkg));
        cx.pkgs.imports[file].push(Import {
            kind: ImportKind::Package,
            pkg,
            name: String::new(),
            bind: bind.clone(),
            range,
            public: false,
        });
        if let Some(p) = python {
            cx.pkgs.python.insert((file, bind), (f.target.clone(), p));
        }
        return;
    }
    // The typed binding a project asks for (15.3), Python having the rest.
    let typed = crate::native::typed_module(&f.target, &choices).and_then(|t| cx.pkgs.find_from(file, t));
    if let (Some(pkg), Some(python)) = (typed, python) {
        cx.pkgs.facades.insert((file, bind.clone()), (f.target.clone(), pkg));
        cx.pkgs.python.insert((file, bind.clone()), (f.target.clone(), python));
        cx.pkgs.imports[file].push(Import {
            kind: ImportKind::Package,
            pkg,
            name: String::new(),
            bind,
            range,
            public: false,
        });
        return;
    }
    match python {
        Some(pkg) => {
            cx.pkgs.python.insert((file, bind), (f.target.clone(), pkg));
        }
        None => cx.error(
            file,
            range,
            "Python modules are imported through the standard library's `python` package, which is not available",
            Some("`import py` is compiled by the `dovy` command, which adds the package".into()),
        ),
    }
}

/// The `// - \`name\`: why` lines that end a package of C bindings.
fn unbound(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("// - `") else { continue };
        if let Some((name, why)) = rest.split_once("`: ") {
            out.insert(name.to_string(), why.to_string());
        }
    }
    out
}

fn is_identifier(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && dovy_syntax::SyntaxKind::from_keyword(s).is_none()
}

/// The names of Dovy's products under the root `dovy` (12.2), and the one
/// package of the standard library whose name there is not its own:
/// `dovy.cache` is Dovy-Cache, so the caching library is `dovy.caching`.
const ROOT_NAMES: &[(&str, &str)] = &[
    ("caching", "cache"),
    ("db", "dovydb"),
    ("cache", "dovycache"),
    ("flow", "dovyflow"),
    ("broker", "dovystream"),
    ("three", "dovy3d"),
];

/// An import line without Dovy's root, for the checks that read a file's
/// text: `import sql.{Crud}` for `import dovy.sql.{Crud}`.
pub fn plain_import(line: &str) -> std::borrow::Cow<'_, str> {
    match line.strip_prefix("import dovy.") {
        Some(rest) => format!("import {rest}").into(),
        None => line.into(),
    }
}

/// The first part of a path written after `dovy.`, as the package is named.
pub fn root_name(first: &str) -> &str {
    ROOT_NAMES.iter().find(|(k, _)| *k == first).map_or(first, |(_, v)| *v)
}

/// The packages of the standard library that belong to a group (17.2), and
/// the group with the name there.
const GROUPED: &[(&str, &str)] = &[
    ("json", "format.json"),
    ("yaml", "format.yaml"),
    ("toml", "format.toml"),
    ("xml", "format.xml"),
    ("csv", "format.csv"),
    ("avro", "format.avro"),
    ("proto", "format.proto"),
    ("parquet", "format.parquet"),
    ("golang", "interop.go"),
    ("python", "interop.python"),
    ("rustbridge", "interop.rust"),
    ("cppbridge", "interop.cpp"),
    ("javalib", "interop.java"),
    ("log", "observe.log"),
    ("metrics", "observe.metrics"),
    ("trace", "observe.trace"),
    ("otel", "observe.otel"),
    ("perf", "observe.perf"),
    ("diagnostics", "observe.diagnostics"),
    ("ml", "ai.ml"),
    ("learn", "ai.learn"),
    ("tensor", "ai.tensor"),
    ("gpu", "ai.gpu"),
    ("image", "media.image"),
    ("audio", "media.audio"),
    ("video", "media.video"),
];

/// The packages that are parts of a product or of a family, whose names do
/// not join the two with `_`, or whose family other publishers may extend.
const PARTS: &[(&str, &str)] = &[
    ("dovylua", "cache.lua"),
    ("dovy3dui", "three.ui"),
    ("uishell", "ui.shell"),
    ("uimetal", "ui.metal"),
    ("uivulkan", "ui.vulkan"),
    ("uid3d12", "ui.d3d12"),
    ("uiweb", "ui.web"),
    ("security_ldap", "security.ldap"),
    ("security_kerberos", "security.kerberos"),
    ("security_saml", "security.saml"),
    ("keystore_java", "keystore.java"),
];

/// The official name (17.2) of a package of the standard library, or of
/// something in it, from its own: `dovy.format.json` for `json`,
/// `dovy.caching` for `cache`, `dovy.math.BigInt` for `math.BigInt`.
pub fn official_name(path: &str) -> String {
    let (first, rest) = path.split_at(path.find('.').unwrap_or(path.len()));
    let named = GROUPED.iter().find(|(own, _)| *own == first).map_or(first, |(_, under)| *under);
    let named = if first == "cache" { "caching" } else { named };
    format!("dovy.{named}{rest}")
}

/// The official name of a package Dovy publishes beside the standard
/// library: `dovy.postgres`, `dovy.db.sql` for `dovydb_sql`. `None` for
/// another publisher's.
pub fn official_package(path: &str) -> Option<String> {
    let (first, rest) = path.split_at(path.find('.').unwrap_or(path.len()));
    if let Some((_, under)) = PARTS.iter().find(|(own, _)| *own == first) {
        return Some(format!("dovy.{under}{rest}"));
    }
    let (base, part) = match first.split_once('_') {
        Some((b, p)) if b.starts_with("dovy") => (b, format!(".{p}")),
        _ => (first, String::new()),
    };
    let named = ROOT_NAMES.iter().find(|(_, own)| *own == base).map_or(base, |(k, _)| *k);
    PUBLISHED.contains(&base).then(|| format!("dovy.{named}{part}{rest}"))
}

/// An import line with the official name of what it imports from the
/// standard library: `import dovy.caching.{Cached}` for
/// `import cache.{Cached}`. `standard` says whether a name is one of its
/// packages. Every other line is left as it is, and so is a line that has
/// the root already.
pub fn official_import(line: &str, standard: impl Fn(&str) -> bool) -> String {
    let Some(rest) = line.strip_prefix("import ") else { return line.to_string() };
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(rest.len());
    let (path, after) = (rest[..end].trim_end_matches('.'), &rest[rest[..end].trim_end_matches('.').len()..]);
    let first = path.split('.').next().unwrap_or(path);
    // `import py "numpy"` names a module of another language.
    if !standard(first) || after.trim_start().starts_with('"') {
        return line.to_string();
    }
    let named = official_name(path);
    // `dovy.interop.go` is used as `go`, and the file's code says `golang`.
    let keeps = path.contains('.') || first == "cache" || named.ends_with(&format!(".{path}"));
    let code = after.split("//").next().unwrap_or(after).trim();
    let bound = if !keeps && code.is_empty() { format!(" as {path}") } else { String::new() };
    format!("import {named}{bound}{after}")
}

/// What an import line imports, the same text however the line names it:
/// `import json`, `import dovy.json` and `import dovy.format.json` are one
/// import, for what gathers the imports of several texts into one file.
pub fn import_key(line: &str, standard: impl Fn(&str) -> bool) -> String {
    let own = plain_import(line);
    let first = own.strip_prefix("import ").and_then(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_')).next());
    // `dovy.cache` is another package than the library's `cache`.
    if own != line && first.is_some_and(|f| root_name(f) == f && standard(f)) {
        return official_import(&own, standard);
    }
    official_import(line, standard)
}

/// The packages Dovy publishes beside the standard library, by their own
/// names: only these, and the standard library, have a name under `dovy`.
const PUBLISHED: &[&str] = &[
    "postgres",
    "sqlite",
    "mysql",
    "mongo",
    "migrate",
    "validators",
    "kafka",
    "outbox",
    "flags",
    "timeseries",
    "kv",
    "onnxruntime",
    "xgboost",
    "graph",
    "geo",
    "mcp",
    "batch",
    "lightgbm",
    "jobs",
    "vector",
    "gateway",
    "hypermedia",
    "keystore",
    "ui",
    "dovydb",
    "dovycache",
    "dovyflow",
    "dovystream",
    "dovy3d",
];

/// The names whose parts are packages of their own: `dovy.db.sql` is
/// `dovydb_sql`, `dovy.ui.shell` is `uishell`, `dovy.security.ldap` is
/// `security_ldap`.
const WITH_PARTS: &[&str] = &["dovydb", "dovycache", "dovyflow", "dovy3d", "ui", "security", "keystore"];

/// `path` without Dovy's root: `dovy.format.json` is `format.json`,
/// `dovy.postgres` is `postgres`, `dovy.db.sql` is the package `dovydb_sql`
/// and `dovy.ui.shell` is `uishell`. Only the standard library and the
/// packages Dovy publishes have a name there: another is reported, and
/// `None` returned. A project's own package named `dovy` comes first, and
/// the path is then left as written.
fn under_root(cx: &mut Cx, file: usize, path: &[String], range: TextRange) -> Option<Vec<String>> {
    if path.len() < 2 || path[0] != "dovy" || cx.pkgs.find_from(file, "dovy").is_some() {
        return Some(path.to_vec());
    }
    let base = root_name(&path[1]);
    if path[1] == "cache" && cx.pkgs.find_from(file, base).is_none() {
        cx.error(
            file,
            range,
            "`dovy.cache` is Dovy-Cache, which this project does not depend on".to_string(),
            Some(
                "the caching library, `cache`, is `import dovy.caching`; Dovy-Cache is added with `dovy add dovycache`"
                    .into(),
            ),
        );
        return None;
    }
    if !PUBLISHED.contains(&base) && !cx.pkgs.standard(file, base) {
        cx.error(
            file,
            range,
            format!("`dovy.{}` is not a package that Dovy publishes", path[1]),
            Some(format!(
                "only the standard library and Dovy's own packages are under `dovy` (chapter 17.2); import another package by its name: `import {}`",
                path[1..].join(".")
            )),
        );
        return None;
    }
    if let Some(second) = path.get(2).filter(|_| WITH_PARTS.contains(&base)) {
        let lua = (base == "dovycache" && second == "lua").then(|| "dovylua".to_string());
        for joined in lua.into_iter().chain([format!("{base}_{second}"), format!("{base}{second}")]) {
            if cx.pkgs.find_from(file, &joined).is_some() {
                let mut out = vec![joined];
                out.extend(path[3..].iter().cloned());
                return Some(out);
            }
        }
    }
    let mut out = vec![base.to_string()];
    out.extend(path[2..].iter().cloned());
    Some(out)
}

/// The package a path names, reporting it when there is none.
fn package(cx: &mut Cx, file: usize, path: &[String], range: TextRange) -> Option<usize> {
    let name = path.join(".");
    match cx.pkgs.find_from(file, &name) {
        Some(p) => Some(p),
        None => {
            unknown_package(cx, file, &name, range);
            None
        }
    }
}

fn unknown_package(cx: &mut Cx, file: usize, name: &str, range: TextRange) {
    if let Some(key) = cx.pkgs.left_out(file, name).map(str::to_string) {
        cx.error(
            file,
            range,
            format!("`{key}` is an optional dependency, and this build leaves it out"),
            Some(format!(
                "enable it with the feature `{key}`, and put what uses it under `@When(feature = \"{key}\")`"
            )),
        );
        return;
    }
    let known = cx.pkgs.importable(file);
    let help = crate::check::closest(name, known.iter().map(String::as_str))
        .map(|s| format!("did you mean `{s}`?"))
        .or_else(|| Some("a project's packages are the directories under `src/`".into()));
    cx.error(file, range, format!("there is no package `{name}`"), help);
}

/// Once every declaration is known: each imported name exists and is
/// `pub`, and no import clashes with a declaration or another import.
/// Packages may import each other in a cycle: a project is checked as a
/// whole, so a cycle costs nothing (chapter 12.2).
pub(crate) fn check_imports(cx: &mut Cx) {
    for file in 0..cx.pkgs.imports.len() {
        let own = cx.pkgs.pkg_of(file);
        let mut bound: HashMap<String, TextRange> = HashMap::new();
        for i in cx.pkgs.imports[file].clone() {
            if i.pkg == own {
                cx.error(
                    file,
                    i.range,
                    "this imports the file's own package",
                    Some("the files of a package see each other's declarations without imports".into()),
                );
                continue;
            }
            if let Some((message, help)) = cx.pkgs.module_refusal(file, i.pkg) {
                cx.error(file, i.range, message, Some(help));
                continue;
            }
            let extension = cx
                .extensions
                .get(&i.name)
                .is_some_and(|list| list.iter().any(|e| e.exported && cx.pkgs.pkg_of(e.file) == i.pkg));
            if i.kind == ImportKind::Name
                && !extension
                && cx.pkgs.import_item(file, i.pkg, &i.name).is_none()
                && cx.pkgs.import_item(file, i.pkg, &format!("@{}", i.name)).is_none()
            {
                let pkg = cx.pkgs.shown(i.pkg);
                match cx.pkgs.vis[i.pkg].get(&i.name) {
                    Some((Vis::Internal, _)) => cx.error(
                        file,
                        i.range,
                        format!("`{}` is `internal` to {pkg}", i.name),
                        Some("mark it `pub` to use it from another package".into()),
                    ),
                    Some(_) => cx.error(
                        file,
                        i.range,
                        format!("`{}` is private to its file in {pkg}", i.name),
                        Some("mark it `pub` to use it from another package".into()),
                    ),
                    None => {
                        let names: Vec<String> = cx.pkgs.items[i.pkg]
                            .keys()
                            .filter(|n| cx.pkgs.exported(i.pkg, n).is_some())
                            .cloned()
                            .collect();
                        let help = crate::check::closest(&i.name, names.iter().map(String::as_str))
                            .map(|s| format!("did you mean `{s}`?"));
                        cx.error(file, i.range, format!("{pkg} has no `{}`", i.name), help);
                    }
                }
                continue;
            }
            if i.kind == ImportKind::Star {
                continue;
            }
            if cx.pkgs.items[own].contains_key(&i.bind) {
                cx.error(
                    file,
                    i.range,
                    format!("`{}` is imported, and declared in this package too", i.bind),
                    Some(format!("rename one, or import it under another name: `import ... as Other{}`", i.bind)),
                );
            } else if bound.insert(i.bind.clone(), i.range).is_some() {
                cx.error(file, i.range, format!("`{}` is imported twice", i.bind), None);
            }
        }
    }
}

/// An import nothing uses is a warning (chapter 12.2).
pub(crate) fn unused_imports(cx: &Cx) -> Vec<Diagnostic> {
    let (used, in_bodies) = (cx.pkgs.used.borrow(), cx.pkgs.used_in_bodies.borrow());
    let mut out = Vec::new();
    for (file, imports) in cx.pkgs.imports.iter().enumerate() {
        for (k, i) in imports.iter().enumerate() {
            if i.public
                || used.contains(&(file, k))
                || in_bodies.contains(&(file, k))
                || i.bind == crate::kernel::GPU_ALIAS
            {
                continue;
            }
            // Calls of these name a `@Differentiable` function and were
            // replaced by its generated derivatives (`diff.rs`).
            if cx.pkgs.names[i.pkg].ends_with("math.diff")
                && ["grad", "valueAndGrad", "vjp", "jacobian", "jvp", "valueAndStep"].contains(&i.bind.as_str())
            {
                continue;
            }
            let what = match i.kind {
                ImportKind::Star => format!("nothing from `{}` is used", cx.pkgs.names[i.pkg]),
                _ => format!("`{}` is imported but never used", i.bind),
            };
            out.push(Diagnostic { file, range: i.range, message: what, help: Some("remove the import".into()) });
        }
    }
    out
}
