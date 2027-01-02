// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the language server knows of a checked package: the checker's
//! HIR, where each name in the source refers to, and where each item is
//! declared. Everything here is read from one result of the incremental
//! check (chapter 21.3), the same one `dovy check` and builds compute.

use std::collections::HashMap;

use dovy_hir::{AdtId, AdtKind, AnnId, Body, ExprKind, FuncId, FuncKind, Hir, LocalId, PatKind, TraitId, Ty};
use dovy_syntax::SyntaxKind::{self, *};
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, TextRange, TextSize};

use super::names;

use super::lines::LineIndex;

/// One file of the check.
pub struct File {
    /// Its path on disk; `None` for the standard library and the prelude,
    /// which are compiled into `dovy`.
    pub path: Option<std::path::PathBuf>,
    /// The name diagnostics use: `<std>/time/date.dovy`, `<prelude>`.
    pub display: String,
    pub text: String,
    pub lines: LineIndex,
    pub parse: Parse,
    /// A file of the program (not generated, not the library's): only
    /// these are indexed name by name.
    pub user: bool,
    /// A file whose statements at the top may be the program (18.7).
    pub script: bool,
}

/// What a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Func(FuncId),
    Local(FuncId, LocalId),
    Field(AdtId, usize),
    Variant(AdtId, usize),
    Adt(AdtId),
    Trait(TraitId),
    Annotation(AnnId),
    /// A type alias: its file, and its place in the declarations there.
    Alias(usize, usize),
}

/// A name in the source and what it refers to.
#[derive(Debug, Clone, Copy)]
pub struct Occ {
    pub file: usize,
    pub range: TextRange,
    pub target: Target,
    /// The name of the declaration itself.
    pub def: bool,
}

/// A declaration as written: the items of a file and their members.
#[derive(Debug, Clone)]
pub struct Decl {
    pub name: String,
    pub kind: SyntaxKind,
    /// The whole declaration.
    pub range: TextRange,
    /// Its name.
    pub name_range: TextRange,
    pub parent: Option<usize>,
}

pub struct Analysis {
    pub files: Vec<File>,
    pub hir: Hir,
    pub diags: Vec<dovy_hir::Diagnostic>,
    /// Sorted by file, then position.
    pub occs: Vec<Occ>,
    /// The declarations of each file, parents before their members.
    pub decls: Vec<Vec<Decl>>,
    /// Where each type and trait is declared: file and declaration.
    pub(super) adt_decls: Vec<Option<(usize, usize)>>,
    pub(super) trait_decls: Vec<Option<(usize, usize)>>,
    /// The packages the project depends on, by the names it imports.
    pub deps: Vec<String>,
    /// The file whose text changed since the check: what is known of it was
    /// moved to where it is now ([`Analysis::follow`]).
    pub changed: Option<usize>,
    /// The names of the prelude, described once: every file has them.
    prelude: std::sync::OnceLock<Vec<Named>>,
}

/// A name that can be written at a place.
#[derive(Clone)]
pub struct Named {
    pub label: String,
    pub kind: Member,
    pub detail: String,
    pub docs: Option<String>,
    /// For what is called, its arguments to fill in: `(${1:name})`.
    pub arguments: Option<String>,
}

const FIELD_DECLS: &[SyntaxKind] = &[FIELD, BODY_FIELD, PROPERTY, VARIANT_FIELD];

/// The part of a function's or type's name after its owner: `sum` of
/// `Point.sum`, `Date` of `time.Date`.
pub fn short(name: &str) -> &str {
    // `List<Int>.second`: the dot that matters is outside the brackets.
    let mut depth = 0i32;
    let mut cut = 0;
    for (i, c) in name.char_indices() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            '.' if depth == 0 => cut = i + 1,
            _ => {}
        }
    }
    &name[cut..]
}

/// The name a function is called by: a copy of a function that reflects,
/// `change<Dot>`, by the function's.
pub fn bare(name: &str) -> &str {
    let name = short(name);
    name.find('<').filter(|at| *at > 0).map_or(name, |at| &name[..at])
}

/// A name the program wrote, as opposed to one the compiler made.
fn written(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('<') && !name.starts_with("__")
}

impl Analysis {
    pub fn new(files: Vec<File>, hir: Hir, diags: Vec<dovy_hir::Diagnostic>) -> Analysis {
        let decls = files.iter().map(|f| collect_decls(&f.parse.syntax())).collect();
        let mut a = Analysis {
            files,
            hir,
            diags,
            occs: Vec::new(),
            decls,
            adt_decls: Vec::new(),
            trait_decls: Vec::new(),
            deps: Vec::new(),
            changed: None,
            prelude: std::sync::OnceLock::new(),
        };
        a.adt_decls = (0..a.hir.adts.len()).map(|i| a.find_adt_decl(AdtId(i as u32))).collect();
        a.trait_decls = (0..a.hir.traits.len()).map(|i| a.find_trait_decl(TraitId(i as u32))).collect();
        a.index();
        a
    }

    pub fn text(&self, file: usize, range: TextRange) -> &str {
        self.files[file].text.get(std::ops::Range::<usize>::from(range)).unwrap_or("")
    }

    // ------------------------------------------------------- declarations

    fn find_adt_decl(&self, adt: AdtId) -> Option<(usize, usize)> {
        let def = self.hir.adt(adt);
        let name = short(&def.name);
        // An enum has no constructor to be near: its variants tell it from
        // another of its name.
        if def.kind == AdtKind::Enum {
            let same = |f: usize, i: usize| {
                let mine = self.decls[f].iter().filter(|d| d.parent == Some(i) && d.kind == VARIANT);
                mine.map(|d| &d.name).eq(def.variants.iter().map(|v| &v.name))
            };
            let all = self.decls.iter().enumerate().flat_map(|(f, ds)| (0..ds.len()).map(move |i| (f, i)));
            let mut named = all.filter(|(f, i)| {
                let d = &self.decls[*f][*i];
                d.kind == ENUM_DECL && d.name == name
            });
            let first = named.next()?;
            return if same(first.0, first.1) {
                Some(first)
            } else {
                named.find(|(f, i)| same(*f, *i)).or(Some(first))
            };
        }
        let ctor = self.hir.funcs.get(def.ctor.0 as usize).filter(|f| f.kind == FuncKind::Ctor { adt });
        self.find_decl(name, &[VALUE_DECL, CLASS_DECL], ctor.map(|c| c.span))
    }

    fn find_trait_decl(&self, t: TraitId) -> Option<(usize, usize)> {
        let def = self.hir.trait_def(t);
        let member = def.members.first().map(|m| self.hir.func(m.func).span);
        self.find_decl(short(&def.name), &[TRAIT_DECL], member)
    }

    /// The type declaration named `name`: the one at `near` (a span in
    /// its declaration) when there are several.
    fn find_decl(&self, name: &str, kinds: &[SyntaxKind], near: Option<dovy_hir::Span>) -> Option<(usize, usize)> {
        let mut found = Vec::new();
        for (f, decls) in self.decls.iter().enumerate() {
            for (i, d) in decls.iter().enumerate() {
                if d.name == name && kinds.contains(&d.kind) {
                    found.push((f, i));
                }
            }
        }
        if found.len() > 1
            && let Some(span) = near
            && let Some(&hit) =
                found.iter().find(|(f, i)| *f == span.file && self.decls[*f][*i].range.contains_range(span.range))
        {
            return Some(hit);
        }
        found.first().copied()
    }

    /// The function whose name is declared at `span`, by its declaration.
    pub fn decl_node(&self, file: usize, name_range: TextRange) -> Option<SyntaxNode> {
        let root = self.files[file].parse.syntax();
        if name_range.end() > root.text_range().end() {
            return None;
        }
        let name = root.covering_element(name_range);
        let node = match name {
            NodeOrToken::Node(n) => n,
            NodeOrToken::Token(t) => t.parent()?,
        };
        node.ancestors().find(|n| {
            matches!(n.kind(), FUN_DECL | VALUE_DECL | CLASS_DECL | ENUM_DECL | TRAIT_DECL | PROPERTY | CONST_DECL)
                || n.kind() == LET_DECL
        })
    }

    /// Where `target` is declared: its file and the range of its name.
    pub fn def_of(&self, target: Target) -> Option<(usize, TextRange)> {
        match target {
            Target::Func(f) => {
                let def = self.hir.funcs.get(f.0 as usize)?;
                if let FuncKind::Ctor { adt } = def.kind {
                    return self.def_of(Target::Adt(adt));
                }
                let span = def.span;
                (span.file < self.files.len() && self.text(span.file, span.range) == bare(&def.name))
                    .then_some((span.file, span.range))
            }
            Target::Local(f, l) => {
                let def = self.hir.funcs.get(f.0 as usize)?;
                let body = def.body.as_ref()?;
                let local = body.locals.get(l.0 as usize)?;
                if let Some(r) = local.def.or_else(|| self.param_place(def, body, l)) {
                    return Some((def.span.file, r));
                }
                self.binding_of(f, body, l).map(|r| (def.span.file, r))
            }
            Target::Adt(a) => {
                let (f, i) = (*self.adt_decls.get(a.0 as usize)?)?;
                Some((f, self.decls[f][i].name_range))
            }
            Target::Trait(t) => {
                let (f, i) = (*self.trait_decls.get(t.0 as usize)?)?;
                Some((f, self.decls[f][i].name_range))
            }
            Target::Annotation(a) => {
                let span = self.hir.annotation_defs.get(a.0 as usize)?.span;
                (span.file < self.files.len()).then_some((span.file, span.range))
            }
            Target::Alias(f, i) => Some((f, self.decls.get(f)?.get(i)?.name_range)),
            Target::Field(a, index) => {
                let def = self.hir.adts.get(a.0 as usize)?;
                let name = &def.fields.get(index)?.name;
                let mut adt = Some(a);
                // An inherited field is declared by an ancestor.
                while let Some(cur) = adt {
                    // The class may have a parameter of that name too.
                    if index >= self.hir.adt(cur).inherited
                        && let Some((f, i)) = self.adt_decls[cur.0 as usize]
                        && let Some(d) = self.member(f, i, name, FIELD_DECLS)
                    {
                        return Some((f, d.name_range));
                    }
                    adt = self.hir.adt(cur).parent.and_then(|p| self.hir.adt_of(p)).map(|(p, _)| p);
                }
                None
            }
            Target::Variant(a, v) => {
                let name = &self.hir.adts.get(a.0 as usize)?.variants.get(v)?.name;
                let (f, i) = (*self.adt_decls.get(a.0 as usize)?)?;
                self.member(f, i, name, &[VARIANT]).map(|d| (f, d.name_range))
            }
        }
    }

    /// The member of declaration `i` of file `f` named `name`.
    fn member(&self, f: usize, i: usize, name: &str, kinds: &[SyntaxKind]) -> Option<&Decl> {
        let decls = &self.decls[f];
        decls.iter().enumerate().find_map(|(j, d)| {
            let mut p = d.parent;
            let mut inside = false;
            while let Some(k) = p {
                // A field of a variant is not a field of the type.
                if k == i {
                    inside = true;
                    break;
                }
                if decls[k].kind == VARIANT {
                    break;
                }
                p = decls[k].parent;
            }
            (j != i && inside && d.name == name && kinds.contains(&d.kind)).then_some(d)
        })
    }

    /// A local without a recorded binding (a parameter, a loop variable):
    /// the last name bound so before its first use, in its function.
    fn binding_of(&self, f: FuncId, body: &Body, l: LocalId) -> Option<TextRange> {
        let def = self.hir.func(f);
        let name = &body.local(l).name;
        let first = body
            .exprs
            .iter()
            .filter(|e| matches!(e.kind, ExprKind::Local(x) if x == l) && e.span.file == def.span.file)
            .map(|e| e.span.range.start())
            .min()
            .unwrap_or(TextSize::from(u32::MAX));
        let decl = self.decl_node(def.span.file, def.span.range)?;
        decl.descendants()
            .filter(|n| n.kind() == NAME)
            .filter(|n| {
                n.parent().is_some_and(|p| matches!(p.kind(), BIND_PAT | PARAM | FIELD | REST_PAT | LAMBDA_PARAM))
            })
            .filter(|n| n.text() == name.as_str() && n.text_range().start() < first)
            .map(|n| n.text_range())
            .last()
    }

    // -------------------------------------------------------------- index

    /// Find every name of the program's files and what it refers to.
    fn index(&mut self) {
        let mut occs = Vec::new();
        let mut calls = names::Calls::new();
        for (fi, f) in self.hir.funcs.iter().enumerate() {
            let fid = FuncId(fi as u32);
            let file = f.span.file;
            if !self.files.get(file).is_some_and(|x| x.user) {
                continue;
            }
            if !matches!(f.kind, FuncKind::Ctor { .. }) && self.text(file, f.span.range) == bare(&f.name) {
                occs.push(Occ { file, range: f.span.range, target: Target::Func(fid), def: true });
            }
            let Some(body) = &f.body else { continue };
            for (li, l) in body.locals.iter().enumerate() {
                if let Some(r) = l.def
                    && self.text(file, r) == l.name
                {
                    occs.push(Occ { file, range: r, target: Target::Local(fid, LocalId(li as u32)), def: true });
                }
            }
            // A parameter of a constructor is the field it gives.
            let ctor = matches!(f.kind, FuncKind::Ctor { .. });
            for l in &body.params {
                if let Some(r) = self.param_place(f, body, *l) {
                    let target = self.param_named(fid, &body.local(*l).name).unwrap_or(Target::Local(fid, *l));
                    occs.push(Occ { file, range: r, target, def: true });
                }
            }
            for (ei, e) in body.exprs.iter().enumerate() {
                if e.span.file != file {
                    continue;
                }
                if let ExprKind::Call { func, .. } = &e.kind {
                    calls.entry((file, e.span.range)).or_default().push(*func);
                }
                let found = match &e.kind {
                    ExprKind::Local(l) => {
                        let local = body.local(*l);
                        let field = ctor && body.params.contains(l);
                        let target = field.then(|| self.param_named(fid, &local.name)).flatten();
                        (!local.is_self && written(&local.name) && self.text(file, e.span.range) == local.name)
                            .then_some((e.span.range, target.unwrap_or(Target::Local(fid, *l))))
                    }
                    ExprKind::Call { func, .. } | ExprKind::CCallback(func) => {
                        let def = self.hir.func(*func);
                        let target = match def.kind {
                            FuncKind::Ctor { adt } => Target::Adt(adt),
                            _ => Target::Func(*func),
                        };
                        let skip = self.children(body, dovy_hir::ExprId(ei as u32));
                        self.name_in(file, e.span.range, &skip, bare(&def.name)).map(|r| (r, target))
                    }
                    ExprKind::Field { base, index } => {
                        let ty = body.expr(*base).ty;
                        let ty = self.hir.inner(ty).unwrap_or(ty);
                        self.hir.adt_of(ty).and_then(|(adt, _)| {
                            let name = &self.hir.adt(adt).fields.get(*index)?.name;
                            let skip = self.children(body, dovy_hir::ExprId(ei as u32));
                            self.name_in(file, e.span.range, &skip, name).map(|r| (r, Target::Field(adt, *index)))
                        })
                    }
                    ExprKind::Variant { adt, variant, .. } => {
                        let name = &self.hir.adt(*adt).variants[*variant].name;
                        let skip = self.children(body, dovy_hir::ExprId(ei as u32));
                        self.name_in(file, e.span.range, &skip, name).map(|r| (r, Target::Variant(*adt, *variant)))
                    }
                    _ => None,
                };
                if let Some((range, target)) = found {
                    occs.push(Occ { file, range, target, def: false });
                }
            }
            for p in &body.pats {
                if p.span.file != file {
                    continue;
                }
                let (adt, variant, fields) = match &p.kind {
                    PatKind::Variant { adt, variant, fields } => (*adt, Some(*variant), fields),
                    PatKind::Fields { adt, fields } => (*adt, None, fields),
                    _ => continue,
                };
                let skip: Vec<TextRange> = fields.iter().map(|(_, q)| body.pat(*q).span.range).collect();
                let (name, target) = match variant {
                    Some(v) => (&self.hir.adt(adt).variants[v].name, Target::Variant(adt, v)),
                    None => (&self.hir.adt(adt).name, Target::Adt(adt)),
                };
                if let Some(r) = self.name_in(file, p.span.range, &skip, short(name)) {
                    occs.push(Occ { file, range: r, target, def: false });
                }
            }
        }
        // The declarations of types, traits, fields and variants.
        for (a, d) in self.adt_decls.iter().enumerate() {
            let Some((f, i)) = *d else { continue };
            if !self.files[f].user {
                continue;
            }
            let adt = AdtId(a as u32);
            occs.push(Occ { file: f, range: self.decls[f][i].name_range, target: Target::Adt(adt), def: true });
            let def = self.hir.adt(adt);
            for (k, field) in def.fields.iter().enumerate().skip(def.inherited) {
                if let Some(m) = self.member(f, i, &field.name, FIELD_DECLS) {
                    occs.push(Occ { file: f, range: m.name_range, target: Target::Field(adt, k), def: true });
                }
            }
            for (k, v) in def.variants.iter().enumerate() {
                if let Some(m) = self.member(f, i, &v.name, &[VARIANT]) {
                    occs.push(Occ { file: f, range: m.name_range, target: Target::Variant(adt, k), def: true });
                }
            }
        }
        for (t, d) in self.trait_decls.iter().enumerate() {
            if let Some((f, i)) = *d
                && self.files[f].user
            {
                let target = Target::Trait(TraitId(t as u32));
                occs.push(Occ { file: f, range: self.decls[f][i].name_range, target, def: true });
            }
        }
        // Annotations, by the declaration the checker found: one of the
        // program's or of a package may have the name of a standard one.
        let mut imported: HashMap<&str, Vec<Target>> = HashMap::new();
        for (i, def) in self.hir.annotation_defs.iter().enumerate() {
            let Some(f) = self.files.get(def.span.file) else { continue };
            let target = Target::Annotation(AnnId(i as u32));
            if f.user {
                occs.push(Occ { file: def.span.file, range: def.span.range, target, def: true });
            }
            if !def.builtin {
                imported.entry(&def.name).or_default().push(target);
            }
        }
        for (span, ann) in &self.hir.annotation_names {
            if self.files.get(span.file).is_some_and(|f| f.user) {
                occs.push(Occ { file: span.file, range: span.range, target: Target::Annotation(*ann), def: false });
            }
        }
        // Names the checker leaves no trace of (types in annotations, the
        // type before a variant or a static member): read by name.
        let by_name = self.types_by_name();
        for (f, decls) in self.decls.iter().enumerate().filter(|(f, _)| self.files[*f].user) {
            for (i, d) in decls.iter().enumerate().filter(|(_, d)| d.kind == TYPE_ALIAS) {
                occs.push(Occ { file: f, range: d.name_range, target: Target::Alias(f, i), def: true });
            }
        }
        occs.extend(self.by_place(&calls, &by_name));
        occs.sort_by_key(|o| (o.file, o.range.start(), o.range.end()));
        occs.dedup_by_key(|o| (o.file, o.range));
        let mut extra = Vec::new();
        for (fi, file) in self.files.iter().enumerate().filter(|(_, f)| f.user) {
            let mine: Vec<&Occ> = occs.iter().filter(|o| o.file == fi).collect();
            for t in file.parse.syntax().descendants_with_tokens().filter_map(|e| e.into_token()) {
                // `x is Port` and `Port -> ...`: a type, or a constant, alone
                // in a pattern is written as a name that binds would be.
                let tested = names::in_pattern(&t);
                if t.kind() != IDENT || !tested && t.parent().is_none_or(|p| p.kind() != NAME_REF) {
                    continue;
                }
                let r = t.text_range();
                let at = mine.partition_point(|o| o.range.start() < r.start());
                if mine.get(at).is_some_and(|o| o.range == r) {
                    continue;
                }
                let mut named = names::type_named(self, &by_name, fi, t.text());
                if !by_name.contains_key(t.text())
                    && t.parent_ancestors().any(|n| n.kind() == IMPORT)
                    && let Some([target]) = imported.get(t.text()).map(Vec::as_slice)
                {
                    named = Some(*target);
                }
                if tested && named.is_none() {
                    named = self.function(fi, t.text());
                }
                if named.is_none() {
                    named = self.imported_function(&t);
                }
                if let Some(target) = named {
                    extra.push(Occ { file: fi, range: r, target, def: false });
                }
            }
        }
        occs.extend(extra);
        occs.sort_by_key(|o| (o.file, o.range.start(), o.range.end()));
        self.occs = occs;
    }

    /// The ranges of the expressions directly under `e` that the program
    /// wrote: the compiler's own `self` receivers sit on the name.
    fn children(&self, body: &Body, e: dovy_hir::ExprId) -> Vec<TextRange> {
        dovy_hir::expr_children(body, e)
            .into_iter()
            .filter(|c| !matches!(body.expr(*c).kind, ExprKind::Local(l) if body.local(l).is_self))
            .map(|c| body.expr(c).span.range)
            .collect()
    }

    /// The identifier `name` inside `range` and outside `skip`.
    fn name_in(&self, file: usize, range: TextRange, skip: &[TextRange], name: &str) -> Option<TextRange> {
        if name.is_empty() {
            return None;
        }
        let root = self.files[file].parse.syntax();
        if range.end() > root.text_range().end() {
            return None;
        }
        let node = match root.covering_element(range) {
            NodeOrToken::Node(n) => n,
            NodeOrToken::Token(t) => {
                if t.kind() == IDENT && t.text() == name {
                    return Some(t.text_range());
                }
                t.parent()?
            }
        };
        node.descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| {
                let r = t.text_range();
                t.kind() == IDENT
                    && t.text() == name
                    && range.contains_range(r)
                    && !skip.iter().any(|s| s.contains_range(r) && *s != range)
            })
            .map(|t| t.text_range())
    }

    // ------------------------------------------------------------ queries

    /// The name at `offset`: the innermost one around it, or the one that
    /// ends there (the cursor just after a name).
    /// The type declared around `offset`, the annotation under it if any,
    /// and the code the compiler wrote for that type (chapter 18.5).
    pub fn generated_at(&self, file: usize, offset: usize) -> Option<(AdtId, Option<TextRange>, Vec<String>)> {
        let root = self.files[file].parse.syntax();
        let at = TextSize::from(offset as u32);
        if at > root.text_range().end() {
            return None;
        }
        let token = root.token_at_offset(at).right_biased()?;
        let annotation = token.parent_ancestors().find(|n| n.kind() == ANNOTATION);
        let decl = token.parent_ancestors().find(|n| matches!(n.kind(), VALUE_DECL | CLASS_DECL | ENUM_DECL))?;
        let name = decl.children().find(|n| n.kind() == NAME)?;
        let Target::Adt(adt) = self.occ_at(file, name.text_range().start().into())?.target else { return None };
        let annotation = annotation.filter(|n| n.parent().as_ref() == Some(&decl)).map(|n| n.text_range());
        // On an annotation, only what that one wrote.
        let by = annotation.and_then(|r| self.makers(file, r));
        let code = self.pieces(adt).into_iter().filter(|(ann, _)| match &by {
            None => true,
            Some(None) => ann.is_none(),
            Some(Some(names)) => ann.is_some_and(|a| names.contains(&a)),
        });
        Some((adt, annotation, code.map(|(_, text)| text).collect()))
    }

    /// The code written for a type, each piece with the annotation of the
    /// program that wrote it (13.9), or none for the compiler's own.
    fn pieces(&self, adt: AdtId) -> Vec<(Option<&str>, String)> {
        let mut out: Vec<(Option<&str>, String)> = Vec::new();
        for (_, text) in self.hir.generated.iter().filter(|(a, _)| *a == adt) {
            out.push(match self.hir.quoted.iter().find(|(a, _, _, t)| *a == adt && t == text) {
                Some((_, ann, true, _)) => (Some(ann), format!("static {text}")),
                Some((_, ann, false, _)) => (Some(ann), text.clone()),
                None => (None, text.clone()),
            });
        }
        // The types and the declarations written beside it.
        if let Some((file, _)) = self.adt_decls[adt.0 as usize] {
            let name = short(&self.hir.adt(adt).name);
            let beside = self.hir.declared.iter().filter(|(f, _, _, on)| *f == file && on == name);
            out.extend(beside.map(|(_, ann, code, _)| (Some(ann.as_str()), code.clone())));
        }
        out
    }

    /// The annotations that write code where the one at `range` is used:
    /// itself and those it is composed of. `Some(None)` for a standard one,
    /// whose code is the compiler's.
    fn makers(&self, file: usize, range: TextRange) -> Option<Option<Vec<&str>>> {
        let inside = |file: usize, range: TextRange| {
            let names = self.hir.annotation_names.iter();
            names
                .filter(move |(s, _)| s.file == file && range.contains_range(s.range))
                .map(|(s, a)| (s.range.start(), *a))
        };
        let (_, used) = inside(file, range).min_by_key(|(at, _)| *at)?;
        if self.hir.annotation_defs[used.0 as usize].builtin {
            return Some(None);
        }
        let mut all = vec![used];
        let mut next = 0;
        while let Some(a) = all.get(next).copied() {
            next += 1;
            let span = self.hir.annotation_defs[a.0 as usize].span;
            let Some(f) = self.files.get(span.file) else { continue };
            let name = f.parse.syntax().covering_element(span.range);
            let Some(decl) = name.ancestors().find(|n| n.kind() == ANNOTATION_DECL) else { continue };
            let Some(list) = decl.children().find(|n| n.kind() == LIST_EXPR) else { continue };
            for (_, part) in inside(span.file, list.text_range()) {
                if !all.contains(&part) {
                    all.push(part);
                }
            }
        }
        Some(Some(all.iter().map(|a| self.hir.annotation_defs[a.0 as usize].name.as_str()).collect()))
    }

    pub fn occ_at(&self, file: usize, offset: usize) -> Option<&Occ> {
        let at = TextSize::from(offset as u32);
        let here = self.occs.iter().filter(|o| o.file == file);
        let inside = here.clone().filter(|o| o.range.start() <= at && at < o.range.end()).min_by_key(|o| o.range.len());
        inside.or_else(|| here.filter(|o| o.range.end() == at).min_by_key(|o| o.range.len()))
    }

    /// Every name that refers to `target`.
    pub fn references(&self, target: Target) -> impl Iterator<Item = &Occ> {
        self.occs.iter().filter(move |o| o.target == target)
    }

    /// The innermost expression of a body around `offset`, and its type.
    pub fn expr_at(&self, file: usize, offset: usize) -> Option<(TextRange, Ty)> {
        let at = TextSize::from(offset as u32);
        let mut best: Option<(TextRange, Ty)> = None;
        // The class made for a lambda that implements a trait is not code.
        let own = |f: &&dovy_hir::FuncDef| f.span.file == file && !f.name.starts_with("__Lambda");
        for f in self.hir.funcs.iter().filter(own) {
            let Some(body) = &f.body else { continue };
            // Code the compiler wrote for a function has places of its own.
            let within = self.decl_node(file, f.span.range).map(|d| d.text_range());
            for e in &body.exprs {
                if e.span.file == file
                    && e.span.range.contains_inclusive(at)
                    && within.is_none_or(|w| w.contains_range(e.span.range))
                    && e.ty != Ty::Error
                    && best.is_none_or(|(r, _)| e.span.range.len() < r.len())
                {
                    best = Some((e.span.range, e.ty));
                }
            }
        }
        best
    }

    /// The type of the expression written exactly at `range`, the
    /// outermost when several share it.
    pub fn expr_with_range(&self, file: usize, range: TextRange) -> Option<Ty> {
        let mut found = None;
        for f in self.hir.funcs.iter().filter(|f| f.span.file == file) {
            let Some(body) = &f.body else { continue };
            for e in &body.exprs {
                if e.span.file == file && e.span.range == range && !matches!(e.ty, Ty::Error) {
                    // Wrappers (a lift to `T?`, a boxing) come after what
                    // they wrap: keep the first, as written.
                    found.get_or_insert(e.ty);
                }
            }
        }
        found
    }

    /// The function whose declaration holds `offset`, innermost first.
    pub fn func_at(&self, file: usize, offset: usize) -> Option<FuncId> {
        let root = self.files[file].parse.syntax();
        let at = TextSize::from(offset.min(self.files[file].text.len()) as u32);
        let token = root.token_at_offset(at).left_biased()?;
        for decl in token.parent_ancestors().filter(|n| n.kind() == FUN_DECL) {
            let Some(name) = decl.children().find(|n| n.kind() == NAME) else { continue };
            let r = name.text_range();
            if let Some(i) = self.hir.funcs.iter().position(|f| f.span.file == file && f.span.range == r) {
                return Some(FuncId(i as u32));
            }
        }
        None
    }

    /// What the facts of chapter 32 say of the variable or the field read
    /// at `range`, the name alone: `` `1 <= port` (line 3) ``.
    pub fn known_at(&self, file: usize, range: TextRange) -> Vec<String> {
        let func = self.func_at(file, range.start().into());
        let Some(body) = func.and_then(|f| self.hir.func(f).body.as_ref()) else { return Vec::new() };
        let of = body.known.iter().find(|k| k.range.end() == range.end() && k.range.contains_range(range));
        let text = &self.files[file].text;
        let line = |at: u32| text[..(at as usize).min(text.len())].matches('\n').count() + 1;
        let shown = |f: &(String, u32)| format!("`{}` (line {})", f.0, line(f.1));
        of.map(|k| k.facts.iter().map(shown).collect()).unwrap_or_default()
    }

    /// How `target` is shown on hover, in Dovy.
    pub fn describe(&self, target: Target) -> String {
        let hir = &self.hir;
        match target {
            Target::Func(f) => self.signature(f),
            Target::Local(f, l) => {
                let body = hir.func(f).body.as_ref();
                let Some(local) = body.map(|b| b.local(l)) else { return String::new() };
                let param = body.is_some_and(|b| b.params.contains(&l));
                let ty = match body.and_then(|b| b.facts.iter().find(|x| x.0 == l)) {
                    Some((_, tags)) => {
                        let names: Vec<String> = hir.func(f).params.iter().map(|p| p.name.clone()).collect();
                        hir.show_with_facts(local.ty, tags, &names)
                    }
                    None => hir.show(local.ty),
                };
                if param {
                    format!("{}: {ty}", local.name)
                } else {
                    format!("{} {}: {ty}", if local.mutable { "var" } else { "let" }, local.name)
                }
            }
            Target::Field(a, i) => {
                let def = hir.adt(a);
                let field = &def.fields[i];
                let kw = if field.mutable && def.kind == AdtKind::Class { "var " } else { "" };
                format!("{kw}{}.{}: {}", short(&def.name), field.name, hir.show(field.ty))
            }
            Target::Variant(a, v) => {
                let def = hir.adt(a);
                let variant = &def.variants[v];
                let fields: Vec<String> = variant
                    .fields
                    .iter()
                    .map(|f| if variant.named { format!("{}: {}", f.name, hir.show(f.ty)) } else { hir.show(f.ty) })
                    .collect();
                let fields = if fields.is_empty() { String::new() } else { format!("({})", fields.join(", ")) };
                format!("{}.{}{fields}", short(&def.name), variant.name)
            }
            Target::Adt(a) => {
                let def = hir.adt(a);
                let kw = match def.kind {
                    AdtKind::Value => "value",
                    AdtKind::Enum => "enum",
                    AdtKind::Class if def.shared => "shared class",
                    AdtKind::Class if def.open => "open class",
                    AdtKind::Class => "class",
                };
                let generics = self.generics(&def.generics);
                let header = if def.kind == AdtKind::Enum {
                    String::new()
                } else {
                    let ctor = hir.funcs.get(def.ctor.0 as usize).is_some_and(|c| c.kind == FuncKind::Ctor { adt: a });
                    if ctor { format!("({})", self.params(def.ctor)) } else { String::new() }
                };
                format!("{kw} {}{generics}{header}", short(&def.name))
            }
            Target::Trait(t) => {
                let def = hir.trait_def(t);
                format!("trait {}{}", short(&def.name), self.generics(&def.generics))
            }
            Target::Annotation(a) => self.annotation_text(a),
            Target::Alias(f, i) => {
                self.text(f, self.decls[f][i].range).split_whitespace().collect::<Vec<_>>().join(" ")
            }
        }
    }

    /// Says that an annotation has the name of a standard one, whose place
    /// it takes in the files that import it (13.6).
    pub fn stands_for(&self, target: Target) -> Option<String> {
        let Target::Annotation(a) = target else { return None };
        let def = &self.hir.annotation_defs[a.0 as usize];
        let standard = |d: &dovy_hir::AnnotationDef| d.builtin || self.hir.std_files.contains(&d.span.file);
        let shadows = !standard(def) && self.hir.annotation_defs.iter().any(|d| d.name == def.name && standard(d));
        shadows.then(|| format!("In place of the standard `@{}`.", def.name))
    }

    /// An annotation as its declaration writes it, on one line and without
    /// its body.
    fn annotation_text(&self, a: AnnId) -> String {
        let def = &self.hir.annotation_defs[a.0 as usize];
        let short = format!("annotation {}", def.name);
        let Some(f) = self.files.get(def.span.file) else { return short };
        let root = f.parse.syntax();
        if def.span.range.end() > root.text_range().end() {
            return short;
        }
        let decl = root.covering_element(def.span.range).ancestors().find(|n| n.kind() == ANNOTATION_DECL);
        let Some(decl) = decl else { return short };
        let end =
            decl.children().find(|n| n.kind() == BODY).map_or(decl.text_range().end(), |b| b.text_range().start());
        let rest = self.text(def.span.file, TextRange::new(def.span.range.start(), end));
        format!("annotation {}", rest.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn generics(&self, params: &[dovy_hir::ParamId]) -> String {
        if params.is_empty() {
            return String::new();
        }
        let names: Vec<&str> = params.iter().map(|p| self.hir.params[p.0 as usize].name.as_str()).collect();
        format!("<{}>", names.join(", "))
    }

    /// The parameters of a function as written, without `self`.
    pub fn param_labels(&self, f: FuncId) -> Vec<String> {
        let def = self.hir.func(f);
        def.params
            .iter()
            .enumerate()
            .filter(|(_, p)| p.name != "self")
            .map(|(i, p)| {
                let ty = if p.variadic {
                    match self.hir.adt_of(p.ty) {
                        Some((_, [elem])) => format!("{}...", self.hir.show(*elem)),
                        _ => self.hir.show(p.ty),
                    }
                } else if p.lazy {
                    match self.hir.adt_of(p.ty) {
                        Some((_, [inner])) => format!("lazy {}", self.hir.show(*inner)),
                        _ => self.hir.show(p.ty),
                    }
                } else {
                    dovy_hir::facts_report::type_of_param(&self.hir, f, i).unwrap_or_else(|| self.hir.show_param(f, i))
                };
                let inout = if p.inout { "inout " } else { "" };
                let default = if p.default.is_some() { " = ..." } else { "" };
                format!("{}: {inout}{ty}{default}", p.name)
            })
            .collect()
    }

    fn result(&self, f: FuncId) -> String {
        dovy_hir::facts_report::type_of_result(&self.hir, f).unwrap_or_else(|| self.hir.show_result(f))
    }

    fn params(&self, f: FuncId) -> String {
        self.param_labels(f).join(", ")
    }

    /// `fun Point.scale(by: Int): Point`.
    pub fn signature(&self, f: FuncId) -> String {
        let def = self.hir.func(f);
        if let FuncKind::Ctor { adt } = def.kind {
            return self.describe(Target::Adt(adt));
        }
        if let Some(word) = self.value_word(f) {
            return format!("{word} {}: {}", def.name, self.result(f));
        }
        let ret = if def.ret == Ty::Unit { String::new() } else { format!(": {}", self.result(f)) };
        let static_ = if matches!(def.kind, FuncKind::Static { .. }) { "static " } else { "" };
        format!("{static_}fun {}({}){ret}", def.name, self.params(f))
    }

    /// The doc comment written above the declaration at `name_range`.
    pub fn docs(&self, file: usize, name_range: TextRange) -> Option<String> {
        let root = self.files[file].parse.syntax();
        if name_range.end() > root.text_range().end() {
            return None;
        }
        let token = root.token_at_offset(name_range.start()).right_biased()?;
        let decl = token.parent_ancestors().find(|n| {
            matches!(
                n.kind(),
                FUN_DECL
                    | VALUE_DECL
                    | CLASS_DECL
                    | ENUM_DECL
                    | TRAIT_DECL
                    | FIELD
                    | BODY_FIELD
                    | PROPERTY
                    | VARIANT
                    | CONST_DECL
                    | LET_DECL
                    | TYPE_ALIAS
                    | ANNOTATION_DECL
                    | FACT_DECL
            )
        })?;
        let mut lines = Vec::new();
        // Doc comments are trivia before the declaration's first token,
        // inside it or before it.
        let first = decl.first_token()?;
        let mut t = Some(first.clone());
        if first.kind() != DOC_COMMENT {
            t = first.prev_token();
        }
        let mut seen_inside = false;
        for tok in decl.children_with_tokens().filter_map(|e| e.into_token()) {
            if tok.kind() == DOC_COMMENT {
                lines.push(tok.text().to_string());
                seen_inside = true;
            } else if !tok.kind().is_trivia() {
                break;
            }
        }
        if !seen_inside {
            while let Some(tok) = t {
                match tok.kind() {
                    DOC_COMMENT => lines.push(tok.text().to_string()),
                    WHITESPACE | NEWLINE => {}
                    _ => break,
                }
                t = tok.prev_token();
            }
            lines.reverse();
        }
        let text: Vec<String> = lines
            .iter()
            .map(|l| {
                let l = l.trim_end();
                let l = l.strip_prefix("///").unwrap_or(l);
                l.strip_prefix(' ').unwrap_or(l).to_string()
            })
            .collect();
        (!text.is_empty()).then(|| text.join("\n"))
    }

    // --------------------------------------------------------- completion

    /// The members a value of type `ty` offers after `.`: name, what it
    /// is, and its type or signature.
    pub fn members(&self, ty: Ty) -> Vec<Named> {
        let hir = &self.hir;
        let ty = hir.inner(ty).unwrap_or(ty);
        let mut out: Vec<Named> = Vec::new();
        let mut traits: Vec<TraitId> = Vec::new();
        let mut adts = Vec::new();
        if let Some((adt, _)) = hir.adt_of(ty) {
            let mut cur = Some(adt);
            while let Some(a) = cur {
                adts.push(a);
                cur = hir.adt(a).parent.and_then(|p| hir.adt_of(p)).map(|(p, _)| p);
            }
            let def = hir.adt(adt);
            for (i, f) in def.fields.iter().enumerate() {
                if written(&f.name) {
                    out.push(self.named(&f.name, Member::Field, hir.show(f.ty), Target::Field(adt, i)));
                }
            }
            for a in &adts {
                traits.extend(hir.adt(*a).impls.iter().map(|i| i.trait_ref.trait_));
            }
        }
        if let Some(tr) = hir.dyn_of(ty) {
            traits.push(tr.trait_);
        }
        if let Ty::Param(p) = ty {
            traits.extend(hir.params[p.0 as usize].bounds.iter().map(|b| b.trait_));
        }
        for (i, f) in hir.funcs.iter().enumerate() {
            let fits = match f.kind {
                FuncKind::Method { adt, .. } => adts.contains(&adt),
                FuncKind::Trait { trait_, .. } => traits.contains(&trait_),
                FuncKind::Extension { recv, .. } => {
                    recv == ty || hir.adt_of(recv).is_some_and(|(a, _)| adts.first() == Some(&a))
                }
                _ => false,
            };
            let name = short(&f.name);
            if fits && written(name) {
                let f = FuncId(i as u32);
                out.push(self.named(name, Member::Method, self.signature(f), Target::Func(f)));
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|n| seen.insert(n.label.clone()));
        out
    }

    /// The names in scope at `offset` of `file`: its function's locals
    /// bound before it, then the package's functions and types and those
    /// the file imports.
    pub fn names_at(&self, file: usize, offset: usize) -> Vec<Named> {
        let hir = &self.hir;
        let mut out = Vec::new();
        if let Some(f) = self.func_at(file, offset)
            && let Some(body) = &hir.func(f).body
        {
            let at = TextSize::from(offset as u32);
            for (i, l) in body.locals.iter().enumerate() {
                let l_id = LocalId(i as u32);
                if l.is_self || !written(&l.name) {
                    continue;
                }
                let target = Target::Local(f, l_id);
                let bound = match self.def_of(target) {
                    Some((_, r)) => r.end() <= at && !self.being_given(file, r, at),
                    None => body.params.contains(&l_id),
                };
                // Code being written does not say every type.
                let ty = Some(hir.show(l.ty)).filter(|t| !t.contains("{error}")).unwrap_or_default();
                if bound {
                    let label = l.name.clone();
                    out.push(Named { label, kind: Member::Local, detail: ty, docs: None, arguments: None });
                }
            }
            out.reverse();
        }
        if self.changed == Some(file) {
            out.extend(self.bound_before(file, offset));
        }
        let scope = self.scope_of(file);
        out.extend(self.declared_names(&|f, at, name| scope.label(self, f, at, name)));
        let prelude = |f, at, name: &str| (f == hir.prelude_file && self.is_pub(f, at)).then(|| name.to_string());
        out.extend(self.prelude.get_or_init(|| self.declared_names(&prelude)).iter().cloned());
        let mut seen = std::collections::HashSet::new();
        out.retain(|n| seen.insert(n.label.clone()));
        out
    }

    /// The types that `name` can be in `file`: those in scope before others
    /// of that name.
    pub fn types_called(&self, file: usize, name: &str) -> Vec<AdtId> {
        let scope = self.scope_of(file);
        let reached = |i: usize| {
            let Some((f, d)) = self.adt_decls[i] else { return false };
            let (at, own) = (self.decls[f][d].name_range, short(&self.hir.adts[i].name));
            if f == self.hir.prelude_file {
                own == name && self.is_pub(f, at)
            } else {
                scope.label(self, f, at, own).as_deref() == Some(name)
            }
        };
        let mut all: Vec<usize> = (0..self.hir.adts.len()).filter(|i| reached(*i)).collect();
        if all.is_empty() {
            all = (0..self.hir.adts.len()).filter(|i| short(&self.hir.adts[*i].name) == name).collect();
        }
        all.into_iter().map(|i| AdtId(i as u32)).collect()
    }

    /// The functions, the types and the traits that `label` gives a name to,
    /// by their file, their place and their own name.
    fn declared_names(&self, label: &dyn Fn(usize, TextRange, &str) -> Option<String>) -> Vec<Named> {
        let hir = &self.hir;
        let mut out = Vec::new();
        for (i, f) in hir.funcs.iter().enumerate() {
            if f.kind == FuncKind::Free
                && written(&f.name)
                && !f.name.contains('.')
                && let Some(label) = label(f.span.file, f.span.range, &f.name)
            {
                let f = FuncId(i as u32);
                out.push(self.named(&label, Member::Function, self.signature(f), Target::Func(f)));
            }
        }
        for (i, a) in hir.adts.iter().enumerate() {
            if let Some((f, d)) = self.adt_decls[i]
                && written(&a.name)
                && let Some(label) = label(f, self.decls[f][d].name_range, short(&a.name))
            {
                let target = Target::Adt(AdtId(i as u32));
                out.push(self.named(&label, Member::Type, self.describe(target), target));
            }
        }
        for (i, t) in hir.traits.iter().enumerate() {
            if let Some((f, d)) = self.trait_decls[i]
                && written(&t.name)
                && let Some(label) = label(f, self.decls[f][d].name_range, short(&t.name))
            {
                let target = Target::Trait(TraitId(i as u32));
                out.push(self.named(&label, Member::Trait, self.describe(target), target));
            }
        }
        for (f, decls) in self.decls.iter().enumerate() {
            for (i, d) in decls.iter().enumerate().filter(|(_, d)| d.kind == TYPE_ALIAS && written(&d.name)) {
                if let Some(label) = label(f, d.name_range, &d.name) {
                    let target = Target::Alias(f, i);
                    out.push(self.named(&label, Member::Type, self.describe(target), target));
                }
            }
        }
        out
    }

    /// `target` as a name: with its documentation and, for a function, the
    /// arguments it needs.
    pub fn named(&self, label: &str, kind: Member, detail: String, target: Target) -> Named {
        let docs = self.def_of(target).and_then(|(f, r)| self.docs(f, r)).filter(|d| !d.is_empty());
        let arguments = match target {
            Target::Func(f) if self.is_called(f) => {
                // Those with a value of their own are left out.
                let params = self.hir.func(f).params.iter().filter(|p| p.name != "self");
                let needed = params.clone().filter(|p| p.default.is_none() && !p.variadic);
                let filled: Vec<String> =
                    needed.enumerate().map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name)).collect();
                Some(match (filled.is_empty(), params.count()) {
                    (true, 0) => "()".to_string(),
                    (true, _) => "($1)".to_string(),
                    _ => format!("({})", filled.join(", ")),
                })
            }
            _ => None,
        };
        Named { label: label.to_string(), kind, detail, docs, arguments }
    }

    /// The names bound before `offset` in the function around it, as the
    /// tree has them: of code no check has seen yet.
    fn bound_before(&self, file: usize, offset: usize) -> Vec<Named> {
        let root = self.files[file].parse.syntax();
        let at = TextSize::from(offset as u32);
        let Some(token) = root.token_at_offset(at).left_biased() else { return Vec::new() };
        let decl = token.parent_ancestors().filter(|n| matches!(n.kind(), FUN_DECL | TEST_DECL)).last();
        let binds = |n: &SyntaxNode| n.parent().is_some_and(|p| matches!(p.kind(), BIND_PAT | PARAM | LAMBDA_PARAM));
        let names = decl.iter().flat_map(|d| d.descendants()).filter(|n| n.kind() == NAME && binds(n));
        let before = names.filter(|n| n.text_range().end() <= at && !self.being_given(file, n.text_range(), at));
        let named = |n: SyntaxNode| Named {
            label: n.text().to_string(),
            kind: Member::Local,
            detail: String::new(),
            docs: None,
            arguments: None,
        };
        let mut out: Vec<Named> = before.map(named).collect();
        out.reverse();
        out
    }

    /// Take `text` for `file`, which changed in one place since the check:
    /// what comes after the change moves with it. Names and types are those
    /// of the check, for what has to be answered before the next one.
    pub fn follow(&mut self, file: usize, text: &str) {
        let old = std::mem::take(&mut self.files[file].text);
        let same = |a: &mut dyn Iterator<Item = (char, char)>| {
            a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>()
        };
        let start = same(&mut old.chars().zip(text.chars()));
        let end = same(&mut old[start..].chars().rev().zip(text[start..].chars().rev()));
        let (from, until) = (TextSize::from(start as u32), TextSize::from((old.len() - end) as u32));
        let grown = text.len() as i64 - old.len() as i64;
        let last = TextSize::from((text.len() - end) as u32);
        let shifted = |p: TextSize| TextSize::from((i64::from(u32::from(p)) + grown) as u32);
        // What is written at the end of a name is part of none yet.
        let moved = |r: &mut TextRange| {
            let first = match r.start() {
                p if p >= until => shifted(p),
                p => p.min(last),
            };
            let after = match r.end() {
                p if p <= from => p,
                p if p >= until => shifted(p),
                _ => last,
            };
            *r = TextRange::new(first, after.max(first));
        };
        for f in self.hir.funcs.iter_mut().filter(|f| f.span.file == file) {
            moved(&mut f.span.range);
            let Some(body) = &mut f.body else { continue };
            body.locals.iter_mut().filter_map(|l| l.def.as_mut()).for_each(moved);
            body.exprs.iter_mut().filter(|e| e.span.file == file).for_each(|e| moved(&mut e.span.range));
            body.pats.iter_mut().filter(|p| p.span.file == file).for_each(|p| moved(&mut p.span.range));
        }
        for d in self.hir.annotation_defs.iter_mut().filter(|d| d.span.file == file) {
            moved(&mut d.span.range);
        }
        self.occs.iter_mut().filter(|o| o.file == file).for_each(|o| moved(&mut o.range));
        for d in &mut self.decls[file] {
            moved(&mut d.range);
            moved(&mut d.name_range);
        }
        let f = &mut self.files[file];
        f.text = text.to_string();
        f.lines = LineIndex::new(text);
        f.parse = if f.script { dovy_syntax::parse_snippet(text) } else { dovy_syntax::parse(text) };
        self.changed = Some(file);
    }

    /// Whether `at` is in the value that the variable declared at `name`
    /// is given, which cannot name it.
    fn being_given(&self, file: usize, name: TextRange, at: TextSize) -> bool {
        let root = self.files[file].parse.syntax();
        if name.end() > root.text_range().end() {
            return false;
        }
        let decl = root.covering_element(name).ancestors().find(|n| matches!(n.kind(), LOCAL_DECL | USE_STMT));
        let Some(decl) = decl else { return false };
        if at <= decl.text_range().end() {
            return true;
        }
        // `let x = ` with nothing after it yet.
        let last = decl.descendants_with_tokens().filter_map(|e| e.into_token()).filter(|t| !t.kind().is_trivia());
        let unfinished = last.last().is_some_and(|t| t.kind() == EQ);
        let between = TextRange::new(decl.text_range().end(), at);
        unfinished && !self.text(file, between).contains('\n')
    }

    /// Whether the declaration named at `name` is `pub`.
    pub fn is_pub(&self, file: usize, name: TextRange) -> bool {
        let root = self.files[file].parse.syntax();
        if name.end() > root.text_range().end() {
            return false;
        }
        let Some(t) = root.token_at_offset(name.start()).right_biased() else { return false };
        let Some(decl) = t.parent_ancestors().find(|n| !matches!(n.kind(), NAME | NAME_REF | BIND_PAT)) else {
            return false;
        };
        decl.children().any(|n| n.kind() == VISIBILITY && n.text() == "pub")
    }

    /// The type of the expression that ends at `offset` (the receiver
    /// before a `.`), the outermost one.
    pub fn receiver_type(&self, file: usize, offset: usize) -> Option<Ty> {
        let at = TextSize::from(offset as u32);
        let mut best: Option<(TextRange, Ty)> = None;
        for f in self.hir.funcs.iter().filter(|f| f.span.file == file) {
            let Some(body) = &f.body else { continue };
            for e in &body.exprs {
                if e.span.file == file
                    && e.span.range.end() == at
                    && !matches!(e.ty, Ty::Error | Ty::Never)
                    && best.is_none_or(|(r, _)| e.span.range.len() > r.len())
                {
                    best = Some((e.span.range, e.ty));
                }
            }
        }
        best.map(|(_, t)| t)
    }

    /// The function a call at `call` (a `CALL_EXPR`'s range) calls.
    pub fn callee(&self, file: usize, call: TextRange, name: Option<TextRange>) -> Option<FuncId> {
        for f in self.hir.funcs.iter().filter(|f| f.span.file == file) {
            let Some(body) = &f.body else { continue };
            for e in &body.exprs {
                if let ExprKind::Call { func, .. } = e.kind
                    && e.span.file == file
                    && e.span.range == call
                {
                    return Some(func);
                }
            }
        }
        let name = name?;
        match self.occs.iter().find(|o| o.file == file && o.range == name)?.target {
            Target::Func(f) => Some(f),
            Target::Adt(a) => {
                let ctor = self.hir.adt(a).ctor;
                (self.hir.funcs.get(ctor.0 as usize)?.kind == FuncKind::Ctor { adt: a }).then_some(ctor)
            }
            _ => None,
        }
    }

    /// The annotations wrapping `f`, outermost first, as written (13.6).
    pub fn wrappers(&self, f: FuncId) -> Vec<String> {
        let file = self.hir.func(f).span.file;
        self.files.get(file).map(|x| dovy_hir::wrappers_of(&self.hir, f, &x.text)).unwrap_or_default()
    }

    /// What the editor shows inline in `range` of `file`: the inferred
    /// type after a binding written without one (`: Int`), and the name
    /// of the parameter before an argument passed by position (`by:`).
    /// Each is the place, the text, and whether it is a type.
    pub fn inlay_hints(&self, file: usize, range: TextRange) -> Vec<(TextSize, String, bool)> {
        let mut out = Vec::new();
        let root = self.files[file].parse.syntax();
        let end = root.text_range().end();
        let node_at = |r: TextRange| -> Option<SyntaxNode> {
            if r.end() > end {
                return None;
            }
            match root.covering_element(r) {
                NodeOrToken::Node(n) => Some(n),
                NodeOrToken::Token(t) => t.parent(),
            }
        };
        for f in self.hir.funcs.iter().filter(|f| f.span.file == file) {
            let Some(body) = &f.body else { continue };
            for l in &body.locals {
                let Some(def) = l.def.filter(|d| range.contains_range(*d)) else { continue };
                if l.ty == Ty::Error || !written(&l.name) {
                    continue;
                }
                // The binding's declaration: a `let`, a lambda's parameter,
                // or a pattern; a type written there needs no hint.
                let Some(name) = node_at(def) else { continue };
                let typed = name.ancestors().skip(1).take(3).any(|n| {
                    matches!(n.kind(), LOCAL_DECL | LAMBDA_PARAM | USE_STMT)
                        && n.children().any(|c| {
                            matches!(
                                c.kind(),
                                PATH_TYPE
                                    | NULLABLE_TYPE
                                    | TUPLE_TYPE
                                    | FUN_TYPE
                                    | DYN_TYPE
                                    | ANY_TYPE
                                    | SOME_TYPE
                                    | SELF_TYPE
                            )
                        })
                });
                if !typed {
                    out.push((def.end(), format!(": {}", self.hir.show(l.ty)), true));
                }
            }
            for e in &body.exprs {
                let ExprKind::Call { func, args, .. } = &e.kind else { continue };
                if e.span.file != file || !range.contains_range(e.span.range) {
                    continue;
                }
                let params = &self.hir.func(*func).params;
                if params.len() < 2 {
                    continue;
                }
                for (index, arg) in args {
                    let a = body.expr(*arg);
                    let Some(param) = params.get(*index) else { continue };
                    if a.span.file != file || !written(&param.name) || param.name == "self" {
                        continue;
                    }
                    // Only arguments written by position in a call's list.
                    let Some(n) = node_at(a.span.range) else { continue };
                    let Some(arg_node) = n.ancestors().find(|x| x.kind() == ARG) else { continue };
                    if arg_node.text_range().start() != a.span.range.start()
                        || arg_node.children().any(|c| c.kind() == NAME)
                        || self.text(file, a.span.range) == param.name
                        || self.text(file, a.span.range).ends_with(&format!(".{}", param.name))
                    {
                        continue;
                    }
                    out.push((a.span.range.start(), format!("{}:", param.name), false));
                }
            }
        }
        // The wrappers a function has that are not written on it: from its
        // type, its `extend` block or a composed annotation (13.6).
        for (f, uses) in &self.hir.wrappers {
            let at = self.hir.func(*f).span;
            if at.file != file || !range.contains_range(at.range) || uses.iter().all(|(_, from)| from.is_empty()) {
                continue;
            }
            let Some(decl) = node_at(at.range).and_then(|n| n.ancestors().find(|x| x.kind() == FUN_DECL)) else {
                continue;
            };
            let first = decl
                .children_with_tokens()
                .find(|c| !c.kind().is_trivia() && c.kind() != ANNOTATION)
                .map_or(at.range.start(), |c| c.text_range().start());
            let shown: Vec<String> = self.wrappers(*f);
            out.push((first, format!("wrapped by {}", shown.join(", ")), false));
        }
        // The ambient values a function needs from its callers, as the
        // compiler infers them (30.11), after its header.
        for (i, f) in self.hir.funcs.iter().enumerate() {
            if f.span.file != file || !range.contains_range(f.span.range) {
                continue;
            }
            let Some(needs) = self.hir.ambient_requires.get(&FuncId(i as u32)) else { continue };
            let Some(decl) = node_at(f.span.range).and_then(|n| n.ancestors().find(|x| x.kind() == FUN_DECL)) else {
                continue;
            };
            let Some(head) = decl.children().filter(|c| matches!(c.kind(), PARAM_LIST | RET_TYPE)).last() else {
                continue;
            };
            let names: Vec<String> = needs.iter().map(|(t, _)| format!("ambient<{t}>")).collect();
            out.push((head.text_range().end(), format!(" needs {}", names.join(", ")), true));
        }
        out.sort_by_key(|h| h.0);
        out.dedup_by_key(|h| (h.0, h.1.clone()));
        out
    }

    /// The calls in the declaration of `f`: each function called, and
    /// where.
    pub fn calls_from(&self, f: FuncId) -> Vec<(FuncId, usize, TextRange)> {
        let def = self.hir.func(f);
        let Some(decl) = self.decl_node(def.span.file, def.span.range) else { return Vec::new() };
        let r = decl.text_range();
        self.occs
            .iter()
            .filter(|o| o.file == def.span.file && !o.def && r.contains_range(o.range))
            .filter_map(|o| match o.target {
                Target::Func(g) => Some((g, o.file, o.range)),
                Target::Adt(a) => {
                    let ctor = self.hir.adt(a).ctor;
                    (self.hir.funcs.get(ctor.0 as usize)?.kind == FuncKind::Ctor { adt: a })
                        .then_some((ctor, o.file, o.range))
                }
                _ => None,
            })
            // A name inside a nested function belongs to it.
            .filter(|(_, file, range)| self.func_at(*file, range.start().into()) == Some(f))
            .collect()
    }

    /// The functions that call `f`, and where.
    pub fn calls_to(&self, f: FuncId) -> Vec<(FuncId, usize, TextRange)> {
        let target = match self.hir.func(f).kind {
            FuncKind::Ctor { adt } => Target::Adt(adt),
            _ => Target::Func(f),
        };
        self.references(target)
            .filter(|o| !o.def)
            .filter_map(|o| self.func_at(o.file, o.range.start().into()).map(|caller| (caller, o.file, o.range)))
            .collect()
    }

    /// The types `target` extends or implements.
    pub fn supertypes(&self, target: Target) -> Vec<Target> {
        let Target::Adt(a) = target else { return Vec::new() };
        let def = self.hir.adt(a);
        let mut out: Vec<Target> =
            def.parent.and_then(|p| self.hir.adt_of(p)).map(|(p, _)| Target::Adt(p)).into_iter().collect();
        out.extend(def.impls.iter().map(|i| Target::Trait(i.trait_ref.trait_)));
        out.dedup();
        out
    }

    /// The types that extend or implement `target`.
    pub fn subtypes(&self, target: Target) -> Vec<Target> {
        let hir = &self.hir;
        let mut out = Vec::new();
        for (i, def) in hir.adts.iter().enumerate() {
            let fits = match target {
                Target::Adt(a) => def.parent.and_then(|p| hir.adt_of(p)).is_some_and(|(p, _)| p == a),
                Target::Trait(t) => def.impls.iter().any(|imp| imp.trait_ref.trait_ == t),
                _ => false,
            };
            if fits {
                out.push(Target::Adt(AdtId(i as u32)));
            }
        }
        out
    }

    /// What implements `target`: the types that implement a trait, or
    /// the functions that implement a trait's member.
    pub fn implementations(&self, target: Target) -> Vec<Target> {
        let hir = &self.hir;
        let (trait_, member) = match target {
            Target::Trait(t) => (t, None),
            Target::Func(f) => match hir.func(f).kind {
                FuncKind::Trait { trait_, index } => (trait_, Some(index)),
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        let mut out = Vec::new();
        for (a, def) in hir.adts.iter().enumerate() {
            for imp in def.impls.iter().filter(|i| i.trait_ref.trait_ == trait_) {
                match member {
                    None => out.push(Target::Adt(AdtId(a as u32))),
                    Some(i) => {
                        if let Some(&f) = imp.funcs.get(i)
                            && !matches!(hir.func(f).kind, FuncKind::Trait { .. })
                        {
                            out.push(Target::Func(f));
                        }
                    }
                }
            }
        }
        out.dedup();
        out
    }

    /// The semantic token type and whether it is a declaration.
    pub fn token_kind(&self, target: Target) -> u32 {
        use super::semantic::*;
        match target {
            Target::Func(f) if self.is_const(f) => VARIABLE,
            Target::Func(f) => match self.hir.func(f).kind {
                FuncKind::Method { .. } | FuncKind::Trait { .. } | FuncKind::Extension { .. } => METHOD,
                _ => FUNCTION,
            },
            Target::Local(f, l) => {
                if self.hir.func(f).body.as_ref().is_some_and(|b| b.params.contains(&l)) {
                    PARAMETER
                } else {
                    VARIABLE
                }
            }
            Target::Field(..) => PROPERTY,
            Target::Variant(..) => ENUM_MEMBER,
            Target::Adt(a) => match self.hir.adt(a).kind {
                AdtKind::Class => CLASS,
                AdtKind::Value => STRUCT,
                AdtKind::Enum => ENUM,
            },
            Target::Trait(_) => INTERFACE,
            Target::Annotation(_) | Target::Alias(..) => TYPE,
        }
    }

    /// Whether `target` never changes: a constant.
    pub fn read_only(&self, target: Target) -> bool {
        matches!(target, Target::Func(f) if self.is_const(f))
    }

    fn is_const(&self, f: FuncId) -> bool {
        self.value_word(f) == Some("const")
    }

    /// Whether `f` is called with arguments: not a constant, nor a property.
    pub fn is_called(&self, f: FuncId) -> bool {
        let def = self.hir.func(f);
        let declared = self.def_of(Target::Func(f)).and_then(|(file, r)| self.decl_node(file, r));
        match declared {
            Some(d) => d.kind() == FUN_DECL,
            None => !def.params.is_empty(),
        }
    }

    /// `const`, or `lazy let` for a value of the whole program: each is a
    /// function without parameters to the checker.
    fn value_word(&self, f: FuncId) -> Option<&'static str> {
        let def = self.hir.func(f);
        let named = def.params.is_empty()
            && def.span.file < self.files.len()
            && def.span.range.end() <= TextSize::of(self.files[def.span.file].text.as_str())
            && self.text(def.span.file, def.span.range) == bare(&def.name);
        match self.decl_node(def.span.file, def.span.range).filter(|_| named)?.kind() {
            CONST_DECL => Some("const"),
            LET_DECL => Some("lazy let"),
            _ => None,
        }
    }
}

/// What a completion is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Member {
    Field,
    Method,
    Local,
    Function,
    Type,
    Trait,
    Keyword,
    Module,
    Variant,
}

/// The declarations of a file: types, traits, functions, and their
/// members, without looking into function bodies.
pub fn collect_decls(root: &SyntaxNode) -> Vec<Decl> {
    let mut out = Vec::new();
    walk_decls(root, None, &mut out);
    out
}

fn walk_decls(node: &SyntaxNode, parent: Option<usize>, out: &mut Vec<Decl>) {
    for child in node.children() {
        let kind = child.kind();
        let declares = matches!(
            kind,
            FUN_DECL
                | VALUE_DECL
                | CLASS_DECL
                | ENUM_DECL
                | TRAIT_DECL
                | EXTEND_DECL
                | TYPE_ALIAS
                | ANNOTATION_DECL
                | FACT_DECL
                | CONST_DECL
                | LET_DECL
                | FIELD
                | BODY_FIELD
                | PROPERTY
                | VARIANT
                | VARIANT_FIELD
                | TEST_DECL
        );
        if declares {
            let name_node = child.children().find(|n| n.kind() == NAME).or_else(|| {
                // `let x = ...` at the top: the name is in its pattern.
                child.children().find(|n| n.kind() == BIND_PAT).and_then(|p| p.children().find(|n| n.kind() == NAME))
            });
            let (name, name_range) = match (&name_node, kind) {
                (Some(n), _) => (n.text().to_string(), n.text_range()),
                (None, EXTEND_DECL) => {
                    let ty = child.children().find(|n| n.kind() == PATH_TYPE);
                    let shown = ty.as_ref().map(|t| t.text().to_string()).unwrap_or_default();
                    (format!("extend {shown}"), ty.map_or(child.text_range(), |t| t.text_range()))
                }
                (None, TEST_DECL) => {
                    let s = child.children().find(|n| n.kind() == STRING_LIT);
                    let shown = s.as_ref().map(|t| t.text().to_string()).unwrap_or_default();
                    (format!("test {shown}"), s.map_or(child.text_range(), |t| t.text_range()))
                }
                // An unnamed variant field.
                (None, _) => continue,
            };
            out.push(Decl { name, kind, range: child.text_range(), name_range, parent });
            let me = out.len() - 1;
            if kind != FUN_DECL && kind != TEST_DECL {
                walk_decls(&child, Some(me), out);
            }
        } else if matches!(kind, BODY | HEADER | VARIANT_LIST) {
            walk_decls(&child, parent, out);
        }
    }
}
