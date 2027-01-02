// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The names the checker's bodies do not hold, found by their place in the
//! tree: the parameters where they are declared, the arguments given by
//! name, and what the conditions of chapter 32 name.

use std::collections::{HashMap, HashSet};

use dovy_hir::{AdtId, Body, FuncDef, FuncId, FuncKind, LocalId, TraitId, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, SyntaxToken, TextRange, TextSize};

use super::analysis::{Analysis, Occ, Target, bare, short};

/// The types, the traits and the aliases, by name.
pub type Types<'a> = HashMap<&'a str, Vec<Target>>;

/// The calls of the program: where each is written, and what it calls.
pub type Calls = HashMap<(usize, TextRange), Vec<FuncId>>;

/// What the names of a condition are read against.
struct Scope<'a> {
    file: usize,
    /// The function a clause is of.
    func: Option<FuncId>,
    /// The type of `it`, in the condition of a type.
    it: Option<Ty>,
    types: &'a Types<'a>,
}

fn child(node: &SyntaxNode, kind: dovy_syntax::SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

/// The type of `types` that `name` is in `file`: the one the file declares
/// when several have the name.
pub fn type_named(a: &Analysis, types: &Types, file: usize, name: &str) -> Option<Target> {
    let all = types.get(name)?;
    let own = all.iter().find(|t| a.def_of(**t).is_some_and(|(f, _)| f == file));
    own.or(if all.len() == 1 { all.first() } else { None }).copied()
}

/// Whether `t` is a name alone in a pattern that starts with a capital: a
/// type or a constant to test, not a name that binds the value.
pub fn in_pattern(t: &SyntaxToken) -> bool {
    let name = t.parent().filter(|p| p.kind() == NAME);
    t.text().starts_with(char::is_uppercase) && name.and_then(|n| n.parent()).is_some_and(|p| p.kind() == BIND_PAT)
}

impl Analysis {
    /// The types, the traits and the aliases of the program, by name.
    pub(super) fn types_by_name(&self) -> Types<'_> {
        let mut out = Types::new();
        for (a, def) in self.hir.adts.iter().enumerate().filter(|(a, _)| self.adt_decls[*a].is_some()) {
            out.entry(short(&def.name)).or_default().push(Target::Adt(AdtId(a as u32)));
        }
        for (t, def) in self.hir.traits.iter().enumerate().filter(|(t, _)| self.trait_decls[*t].is_some()) {
            out.entry(short(&def.name)).or_default().push(Target::Trait(TraitId(t as u32)));
        }
        for (f, decls) in self.decls.iter().enumerate() {
            for (i, d) in decls.iter().enumerate().filter(|(_, d)| d.kind == TYPE_ALIAS) {
                out.entry(&d.name).or_default().push(Target::Alias(f, i));
            }
        }
        out
    }

    /// The condition that the token ending at `offset` is part of: a clause
    /// of a function, or the `where` of a type.
    pub(super) fn condition_around(&self, file: usize, offset: usize) -> Option<(SyntaxToken, SyntaxNode)> {
        let root = self.files[file].parse.syntax();
        let token = root.token_at_offset(TextSize::from(offset as u32)).left_biased()?;
        let is = |n: &SyntaxNode| {
            n.kind() == CONTRACT || n.kind() == WHERE_CLAUSE && n.parent().is_some_and(|p| p.kind() == TYPE_ALIAS)
        };
        let node = token.parent_ancestors().find(is)?;
        Some((token, node))
    }

    /// The type of what ends at `offset` in a condition: `it`, `result`, a
    /// parameter, or a field of one.
    pub fn type_in_condition(&self, file: usize, offset: usize) -> Option<Ty> {
        let (token, clause) = self.condition_around(file, offset)?;
        let named = token
            .parent_ancestors()
            .take_while(|n| usize::from(n.text_range().end()) == offset)
            .filter(|n| matches!(n.kind(), PATH_EXPR | FIELD_EXPR | PAREN_EXPR | CALL_EXPR))
            .last()?;
        let types = self.types_by_name();
        let decl = clause.parent()?;
        let scope = if clause.kind() == CONTRACT {
            let func = child(&decl, NAME).and_then(|n| self.func_named_at(file, n.text_range()));
            Scope { file, func, it: None, types: &types }
        } else {
            Scope { file, func: None, it: self.aliased(&types, file, &decl, 0), types: &types }
        };
        self.type_in(&scope, &named)
    }

    /// Whether what begins at `start` is part of a condition.
    pub fn in_condition(&self, file: usize, start: usize) -> bool {
        let before = self.files[file].text[..start].trim_end_matches([' ', '\t']);
        self.condition_around(file, before.len()).is_some()
    }

    /// The name that only the condition around `offset` has, with its type:
    /// `it` in the condition of a type, `result` in an `ensures`.
    pub fn name_of_condition(&self, file: usize, offset: usize) -> Option<(&'static str, String)> {
        let (_, clause) = self.condition_around(file, offset)?;
        let decl = clause.parent()?;
        if clause.kind() == WHERE_CLAUSE {
            return Some(("it", child(&decl, PATH_TYPE).map_or(String::new(), |t| t.text().to_string())));
        }
        if clause.first_token()?.kind() != ENSURES_KW {
            return None;
        }
        let func = self.func_named_at(file, child(&decl, NAME)?.text_range())?;
        Some(("result", self.hir.show(self.hir.func(func).ret)))
    }

    /// Every name that refers to `target`, or to what is declared at the
    /// same place: the body of a function that an annotation wraps, and the
    /// copies of one that reflects, are functions of their own.
    pub fn same_name(&self, target: Target) -> Vec<&Occ> {
        self.named_as(&[target])
    }

    fn named_as(&self, targets: &[Target]) -> Vec<&Occ> {
        let places: HashSet<_> = targets.iter().filter_map(|t| self.def_of(*t)).collect();
        let mut same: HashMap<Target, bool> = HashMap::new();
        let mut fits = |t: Target| {
            *same
                .entry(t)
                .or_insert_with(|| targets.contains(&t) || self.def_of(t).is_some_and(|p| places.contains(&p)))
        };
        self.occs.iter().filter(|o| fits(o.target)).collect()
    }

    /// The names that change with the one of `target`: those of
    /// [`Analysis::same_name`] and, for a member that implements a trait's
    /// or overrides a class's, that one and the others that do.
    pub fn renamed(&self, target: Target) -> Vec<&Occ> {
        self.named_as(&self.family(target))
    }

    /// The members that must have the name of `target`, itself first.
    pub fn family(&self, target: Target) -> Vec<Target> {
        let mut all = vec![target];
        let Target::Func(f) = target else { return all };
        let name = bare(&self.hir.func(f).name);
        let mut left: Vec<Vec<Target>> = (0..self.hir.funcs.len())
            .map(|i| FuncId(i as u32))
            .filter(|g| {
                matches!(self.hir.func(*g).kind, FuncKind::Trait { .. }) && bare(&self.hir.func(*g).name) == name
            })
            .map(|g| {
                let mut of = self.implementations(Target::Func(g));
                if let FuncKind::Trait { trait_, index } = self.hir.func(g).kind {
                    let basic = self.hir.builtin_impls.iter().filter(|(_, i)| i.trait_ref.trait_ == trait_);
                    of.extend(basic.filter_map(|(_, i)| i.funcs.get(index)).map(|f| Target::Func(*f)));
                }
                of.push(Target::Func(g));
                of
            })
            .collect();
        let same = |g: &FuncId| bare(&self.hir.func(*g).name) == name;
        let over = self.hir.overrides.iter().filter(|(g, _)| same(g));
        left.extend(over.map(|(g, of)| vec![Target::Func(*g), Target::Func(*of)]));
        // By place too: a member that an annotation wraps has two functions.
        let mut places: HashSet<_> = self.def_of(target).into_iter().collect();
        loop {
            let near = |t: &Target| all.contains(t) || self.def_of(*t).is_some_and(|p| places.contains(&p));
            let Some(at) = left.iter().position(|of| of.iter().any(near)) else { return all };
            let of = left.swap_remove(at);
            places.extend(of.iter().filter_map(|t| self.def_of(*t)));
            all.extend(of);
        }
    }

    /// Where the parameter `l` of `f` is declared, by its name in the
    /// signature: no local of the body has its place.
    pub(super) fn param_place(&self, f: &FuncDef, body: &Body, l: LocalId) -> Option<TextRange> {
        let local = body.local(l);
        if local.is_self || local.def.is_some() || !body.params.contains(&l) {
            return None;
        }
        let decl = self.decl_node(f.span.file, f.span.range)?;
        let (list, each) = if matches!(f.kind, FuncKind::Ctor { .. }) { (HEADER, FIELD) } else { (PARAM_LIST, PARAM) };
        let mut names = child(&decl, list)?.children().filter(|n| n.kind() == each).filter_map(|p| child(&p, NAME));
        names.find(|n| n.text() == local.name.as_str()).map(|n| n.text_range())
    }

    /// What the parameter `name` of `f` is to a caller: the field of a
    /// constructor, or the parameter itself.
    pub(super) fn param_named(&self, f: FuncId, name: &str) -> Option<Target> {
        let def = self.hir.func(f);
        if let FuncKind::Ctor { adt } = def.kind
            && let Some(i) = self.hir.adt(adt).fields.iter().position(|x| x.name == name)
            // One named like an inherited field only passes a value on.
            && i >= self.hir.adt(adt).inherited
        {
            return Some(Target::Field(adt, i));
        }
        let body = def.body.as_ref()?;
        body.params.iter().find(|l| body.local(**l).name == name).map(|l| Target::Local(f, *l))
    }

    /// The arguments given by name and the names of the conditions in the
    /// files of the program.
    pub(super) fn by_place(&self, calls: &Calls, types: &Types) -> Vec<Occ> {
        let mut out = Vec::new();
        for (file, f) in self.files.iter().enumerate().filter(|(_, f)| f.user) {
            for node in f.parse.syntax().descendants() {
                match node.kind() {
                    ARG => out.extend(self.argument(file, &node, calls)),
                    CONTRACT => {
                        let decl = node.parent().and_then(|d| child(&d, NAME)).map(|n| n.text_range());
                        let func = decl.and_then(|r| self.func_named_at(file, r));
                        self.condition(&Scope { file, func, it: None, types }, &node, &mut out);
                    }
                    WHERE_CLAUSE if node.parent().is_some_and(|p| p.kind() == TYPE_ALIAS) => {
                        let it = node.parent().and_then(|p| self.aliased(types, file, &p, 0));
                        self.condition(&Scope { file, func: None, it, types }, &node, &mut out);
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// The function whose name is declared at `range`.
    pub(super) fn func_named_at(&self, file: usize, range: TextRange) -> Option<FuncId> {
        let at = self.hir.funcs.iter().position(|f| f.span.file == file && f.span.range == range)?;
        Some(FuncId(at as u32))
    }

    /// The name of `name = value`, by what the call it is written in calls.
    fn argument(&self, file: usize, arg: &SyntaxNode, calls: &Calls) -> Option<Occ> {
        let name = child(arg, NAME)?;
        let call = arg.parent()?.parent()?;
        let called = calls.get(&(file, call.text_range()))?;
        let text = name.text().to_string();
        let target = called.iter().find_map(|f| self.param_named(*f, &text))?;
        Some(Occ { file, range: name.text_range(), target, def: false })
    }

    /// The type the alias `decl` stands for, when it is one with fields.
    fn aliased(&self, types: &Types, file: usize, decl: &SyntaxNode, deep: usize) -> Option<Ty> {
        let ty = child(decl, PATH_TYPE)?;
        let name = ty.descendants().filter(|n| n.kind() == NAME_REF).last()?;
        match type_named(self, types, file, &name.text().to_string())? {
            Target::Adt(a) => Some(Ty::Adt(a)),
            Target::Alias(f, i) if deep < 8 => {
                let node = self.files[f].parse.syntax();
                let at = self.decls[f][i].range;
                let decl = node.descendants().find(|n| n.kind() == TYPE_ALIAS && n.text_range() == at)?;
                self.aliased(types, f, &decl, deep + 1)
            }
            _ => None,
        }
    }

    /// The names of the condition under `node`.
    fn condition(&self, scope: &Scope, node: &SyntaxNode, out: &mut Vec<Occ>) {
        let mut add = |name: &SyntaxNode, target| {
            out.push(Occ { file: scope.file, range: name.text_range(), target, def: false });
        };
        for n in node.descendants() {
            match n.kind() {
                PATH_EXPR => {
                    let Some(name) = n.descendants().find(|x| x.kind() == NAME_REF) else { continue };
                    let called = n.parent().is_some_and(|p| p.kind() == CALL_EXPR);
                    if let Some(t) = self.condition_name(scope, &name.text().to_string(), called) {
                        add(&name, t);
                    }
                }
                FIELD_EXPR => {
                    let (Some(base), Some(name)) = (n.children().next(), n.children().nth(1)) else { continue };
                    let text = name.text().to_string();
                    let called = n.parent().is_some_and(|p| p.kind() == CALL_EXPR);
                    let target = match self.type_in(scope, &base).and_then(|t| self.field_in(t, &text)) {
                        Some((adt, i, _)) => Some(Target::Field(adt, i)),
                        // `Color.Red`, and `lists.isOrdered(xs)`.
                        None => self
                            .variant_in(scope, &base.text().to_string(), &text)
                            .or_else(|| called.then(|| self.function(scope.file, &text)).flatten()),
                    };
                    if let Some(t) = target {
                        add(&name, t);
                    }
                }
                IS_EXPR => {
                    // `shape is Circle`, of an enum: the variant.
                    let of = n.children().next().and_then(|v| self.type_in(scope, &v));
                    let Some((adt, _)) = of.and_then(|t| self.hir.adt_of(self.hir.inner(t).unwrap_or(t))) else {
                        continue;
                    };
                    let variants = &self.hir.adt(adt).variants;
                    for name in n.children().skip(1).flat_map(|c| c.descendants()).filter(|x| x.kind() == NAME_REF) {
                        if let Some(i) = variants.iter().position(|v| name.text() == v.name.as_str()) {
                            add(&name, Target::Variant(adt, i));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// A name alone in a condition: a parameter, a field of the method's
    /// object, a function or a constant.
    fn condition_name(&self, scope: &Scope, name: &str, called: bool) -> Option<Target> {
        if !called && let Some(f) = scope.func {
            if let Some(t) = self.param_named(f, name) {
                return Some(t);
            }
            if self.hir.func(f).params.iter().any(|p| p.name == name) {
                return None;
            }
            if let FuncKind::Method { adt, .. } = self.hir.func(f).kind
                && let Some(i) = self.hir.adt(adt).fields.iter().position(|x| x.name == name)
            {
                return Some(Target::Field(adt, i));
            }
        }
        if matches!(name, "it" | "result" | "old") { None } else { self.function(scope.file, name) }
    }

    /// The function or the constant `name` for `file`: its own, or the only
    /// one of the program.
    pub(super) fn function(&self, file: usize, name: &str) -> Option<Target> {
        let all: Vec<usize> = (0..self.hir.funcs.len())
            .filter(|i| {
                let f = &self.hir.funcs[*i];
                f.kind == FuncKind::Free
                    && short(&f.name) == name
                    && self.files.get(f.span.file).is_some_and(|x| x.user)
                    && self.text(f.span.file, f.span.range) == name
            })
            .collect();
        let own = all.iter().find(|i| self.hir.funcs[**i].span.file == file);
        own.or(if all.len() == 1 { all.first() } else { None }).map(|i| Target::Func(FuncId(*i as u32)))
    }

    /// The function or the constant that `t` names in an import, as `mean`
    /// in `import shapes.{mean}` and `import shapes.mean`: one that a file
    /// of that package declares.
    pub(super) fn imported_function(&self, t: &SyntaxToken) -> Option<Target> {
        let import = t.parent_ancestors().find(|n| n.kind() == IMPORT)?;
        let path = child(&import, PATH)?;
        let mut parts: Vec<String> =
            path.descendants().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
        if child(&import, IMPORT_NAMES).is_none_or(|n| !n.text_range().contains_range(t.text_range())) {
            let last = path.descendants().filter(|n| n.kind() == NAME_REF).last()?;
            if last.text_range() != t.text_range() {
                return None;
            }
            parts.pop();
        }
        let package = parts.last()?;
        let inside = |p: &std::path::Path| p.parent().is_some_and(|d| d.ends_with(package));
        let at = self.hir.funcs.iter().position(|f| {
            f.kind == FuncKind::Free
                && short(&f.name) == t.text()
                && self.files.get(f.span.file).is_some_and(|x| x.user && x.path.as_deref().is_some_and(inside))
                && self.text(f.span.file, f.span.range) == t.text()
        })?;
        Some(Target::Func(FuncId(at as u32)))
    }

    fn variant_in(&self, scope: &Scope, ty: &str, name: &str) -> Option<Target> {
        let Target::Adt(adt) = type_named(self, scope.types, scope.file, short(ty))? else { return None };
        let i = self.hir.adt(adt).variants.iter().position(|v| v.name == name)?;
        Some(Target::Variant(adt, i))
    }

    /// The type of what `node` names in a condition.
    fn type_in(&self, scope: &Scope, node: &SyntaxNode) -> Option<Ty> {
        match node.kind() {
            PAREN_EXPR => self.type_in(scope, &node.children().next()?),
            // `old(x)` is of the type of `x`.
            CALL_EXPR if node.children().next()?.text() == "old" => {
                self.type_in(scope, &child(node, ARG_LIST)?.children().next()?.children().last()?)
            }
            FIELD_EXPR => {
                let base = self.type_in(scope, &node.children().next()?)?;
                self.field_in(base, &node.children().nth(1)?.text().to_string()).map(|(_, _, t)| t)
            }
            PATH_EXPR => {
                let name = node.text().to_string();
                if name == "it" && scope.it.is_some() {
                    return scope.it;
                }
                let def = self.hir.func(scope.func?);
                if let Some(p) = def.params.iter().find(|p| p.name == name) {
                    return Some(p.ty);
                }
                match (name.as_str(), def.kind) {
                    ("result", _) => Some(def.ret),
                    ("self", FuncKind::Method { adt, .. }) => Some(Ty::Adt(adt)),
                    ("self", FuncKind::Extension { recv, .. }) => Some(recv),
                    (_, FuncKind::Method { adt, .. }) => self.field_in(Ty::Adt(adt), &name).map(|(_, _, t)| t),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The field `name` of a value of type `ty`: its place, and its type.
    fn field_in(&self, ty: Ty, name: &str) -> Option<(AdtId, usize, Ty)> {
        let (adt, args) = self.hir.adt_of(self.hir.inner(ty).unwrap_or(ty))?;
        let def = self.hir.adt(adt);
        let i = def.fields.iter().position(|x| x.name == name)?;
        let ty = def.fields[i].ty;
        let given = def.generics.iter().position(|p| Ty::Param(*p) == ty).and_then(|k| args.get(k));
        Some((adt, i, given.copied().unwrap_or(ty)))
    }
}
