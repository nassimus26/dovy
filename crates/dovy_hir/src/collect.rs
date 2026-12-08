// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The first pass: every declaration of the package and its signature.

use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::{self, *};
use dovy_syntax::ast::{AstNode, FunDecl};
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, SyntaxToken, TextRange};

use crate::{
    AdtDef, AdtId, AdtKind, Diagnostic, FieldDef, FuncDef, FuncId, FuncKind, GenericParam, Hir, Impl, Param, ParamId,
    Span, TraitDef, TraitId, TraitMember, TraitRef, Ty, VariantDef,
};

/// Said when a feature parses but is not compiled yet.
pub(crate) const NOT_YET: &str = "this build compiles primitives, strings, lists, functions, values, classes, enums, `match`, nullable types, generics, `Result`, traits, extensions and lambdas; the rest of the language arrives in the next steps of the roadmap";

/// A name at the top level of the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Func(FuncId),
    Adt(AdtId),
    /// A `const`: a function without parameters, called where it is used.
    Const(FuncId),
    /// A variant usable by its name alone everywhere: `Ok` and `Err`.
    Variant(AdtId, usize),
    Trait(TraitId),
}

/// A name inside a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Member {
    Field(usize),
    Method(FuncId),
    Getter(FuncId),
    Static(FuncId),
    /// A variant of an enum, by index.
    Variant(usize),
}

/// Where a function's body comes from.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    /// A `fun` or a `get`.
    Fun {
        file: usize,
        node: SyntaxNode,
    },
    Const {
        file: usize,
        node: SyntaxNode,
    },
    /// The constructor of the type declared by `node`.
    Ctor {
        file: usize,
        node: SyntaxNode,
    },
    /// The default value of a parameter or header field.
    Default {
        file: usize,
        expr: SyntaxNode,
    },
    /// A `test` block (chapter 19.1).
    Test {
        file: usize,
        node: SyntaxNode,
    },
    /// A property made from a field, implementing a trait's property.
    FieldGetter {
        file: usize,
        adt: AdtId,
        index: usize,
    },
}

/// Whether a function's result type is known yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetState {
    Known,
    /// An expression body without a written type: found by checking it.
    Infer,
    /// Being inferred now; asking again means the function calls itself.
    Inferring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Progress {
    NotStarted,
    Running,
    Done,
}

pub(crate) struct Cx {
    pub hir: Hir,
    pub diags: Vec<Diagnostic>,
    /// The packages, their top-level names and each file's imports.
    pub pkgs: crate::packages::Packages,
    pub members: Vec<HashMap<String, Member>>,
    /// Per type, its members that are restricted ([`Vis::Private`],
    /// [`Vis::Protected`] or [`Vis::PubRead`]). Members absent are as
    /// visible as their type.
    pub member_vis: Vec<HashMap<String, Vis>>,
    /// The package of each type, by [`AdtId`]: `internal` members are seen
    /// only inside it.
    pub adt_pkg: Vec<usize>,
    /// Types declared `pub(read)`: only the type itself constructs them or
    /// changes their fields.
    pub read_only: std::collections::HashSet<AdtId>,
    /// The type being resolved follows `any`, so a trait name is allowed.
    after_any: bool,
    pub sources: Vec<Source>,
    pub ret_state: Vec<RetState>,
    pub checked: Vec<Progress>,
    /// The type parameters whose names are in scope.
    pub scope: Vec<ParamId>,
    /// Bounds written on type parameters, resolved once every trait and
    /// type is known: the parameter, its file, the `BOUND` node and the
    /// type parameters in scope there.
    pending_bounds: Vec<(ParamId, usize, SyntaxNode, Vec<ParamId>)>,
    /// Traits used as types, with where: checked once members are known.
    pending_dyn: Vec<(TraitId, usize, TextRange)>,
    /// Extension functions and properties by their short name (chapter 3.8).
    pub extensions: HashMap<String, Vec<Extension>>,
    /// Bodies that may be reused from the previous check, and the reads
    /// of the bodies being checked (chapter 21.3).
    pub incr: crate::incremental::Incr,
    /// The test view, when checking one (chapter 19.2).
    pub tests: Option<crate::testing::TestView>,
    /// A test block's body is being checked: it sees every declaration of
    /// its project.
    pub in_test_body: bool,
    /// Each `__test_K`, which only the runner names.
    pub test_items: HashMap<String, Item>,
}

/// An extension function or property, and where it can be seen from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Extension {
    pub func: FuncId,
    pub file: usize,
    /// Declared `pub` or `internal`: visible in every file of the package.
    /// Otherwise only in its own file, like any top-level declaration.
    pub public: bool,
    /// Declared `pub`: other packages see it once they import its name,
    /// or everything of its package.
    pub exported: bool,
}

impl Cx {
    pub fn error(&mut self, file: usize, range: TextRange, message: impl Into<String>, help: Option<String>) {
        self.diags.push(Diagnostic { file, range, message: message.into(), help });
    }

    /// A top-level name as `file` sees it, without reporting anything:
    /// its package's, then its imports', then the prelude's.
    pub fn lookup(&self, file: usize, name: &str) -> Option<Item> {
        let own = self.pkgs.pkg_of(file);
        if let Some(item) = self.pkgs.items[own].get(name) {
            return Some(*item);
        }
        if let Some(item) = self.pkgs.imported(file, name).or_else(|| self.pkgs.exported(self.pkgs.prelude, name)) {
            return Some(item);
        }
        if self.is_runner(file) {
            return self.test_items.get(name).or_else(|| self.pkgs.items[self.pkgs.prelude].get(name)).copied();
        }
        None
    }

    /// Whether code in `file` is test code, which sees every declaration
    /// of its project whatever its visibility (chapter 19.2).
    pub fn test_access(&self, file: usize) -> bool {
        self.in_test_body || self.tests.as_ref().is_some_and(|t| t.test_files.get(file).copied().unwrap_or(false))
    }

    /// The runner `dovy test` generates.
    pub fn is_runner(&self, file: usize) -> bool {
        self.tests.as_ref().is_some_and(|t| t.runner == Some(file))
    }

    /// Whether the extension `name` is seen from `file`: in its own
    /// package as any declaration is; from another, once imported.
    pub fn extension_visible(&self, e: &Extension, name: &str, file: usize) -> bool {
        let (own, theirs) = (self.pkgs.pkg_of(file), self.pkgs.pkg_of(e.file));
        if own == theirs {
            return e.public || e.file == file;
        }
        if !e.exported {
            return false;
        }
        if theirs == self.pkgs.prelude {
            return true;
        }
        let found = self.pkgs.imports[file].iter().position(|i| {
            i.pkg == theirs
                && match i.kind {
                    crate::packages::ImportKind::Name => i.name == name,
                    crate::packages::ImportKind::Star => true,
                    crate::packages::ImportKind::Package => false,
                }
        });
        if let Some(k) = found {
            self.pkgs.used.borrow_mut().insert((file, k));
        }
        found.is_some()
    }

    /// A declaration of the prelude, which the compiler knows by name.
    pub fn prelude_item(&self, name: &str) -> Option<Item> {
        self.pkgs.items[self.pkgs.prelude].get(name).copied()
    }

    /// Record a top-level name of the package of `file`.
    pub fn insert_item(&mut self, file: usize, name: String, item: Item) {
        let pkg = self.pkgs.pkg_of(file);
        self.pkgs.items[pkg].insert(name, item);
    }

    /// `pkg.name`, written in `file` with `pkg` an imported package,
    /// reporting it when the package has no such public declaration.
    pub fn qualified_item(&mut self, file: usize, pkg: usize, name: &str, range: TextRange) -> Option<Item> {
        if let Some(item) = self.pkgs.exported(pkg, name) {
            return Some(item);
        }
        if self.test_access(file)
            && self.pkgs.same_project(file, pkg)
            && let Some(item) = self.pkgs.items[pkg].get(name)
        {
            return Some(*item);
        }
        let shown = self.pkgs.shown(pkg);
        match self.pkgs.vis[pkg].get(name) {
            Some((Vis::Internal, _)) => self.error(
                file,
                range,
                format!("`{name}` is `internal` to {shown}"),
                Some("mark it `pub` to use it from another package".into()),
            ),
            Some(_) => self.error(
                file,
                range,
                format!("`{name}` is private to its file in {shown}"),
                Some("mark it `pub` to use it from another package".into()),
            ),
            None => self.error(file, range, format!("{shown} has no `{name}`"), None),
        }
        None
    }

    /// A top-level declaration named in `file`, reporting it when it is
    /// private to another file.
    pub fn item(&mut self, file: usize, name: &str, range: TextRange) -> Option<Item> {
        let item = self.lookup(file, name)?;
        let owner = match item {
            Item::Variant(adt, _) => self.hir.adts[adt.0 as usize].name.clone(),
            _ => name.to_string(),
        };
        let own = self.pkgs.pkg_of(file);
        if let Some(&(Vis::Private, f)) = self.pkgs.vis[own].get(&owner)
            && self.pkgs.items[own].contains_key(&owner)
            && f != file
            && !self.test_access(file)
        {
            self.error(
                file,
                range,
                format!("`{owner}` is private to the file that declares it"),
                Some("mark it `internal` to use it in the whole package, or `pub` to export it".to_string()),
            );
        }
        Some(item)
    }

    pub fn not_yet(&mut self, file: usize, range: TextRange, what: &str) {
        self.error(file, range, format!("{what} is not compiled yet"), Some(NOT_YET.into()));
    }

    pub fn show(&self, ty: Ty) -> String {
        self.hir.show(ty)
    }

    fn add_func(&mut self, def: FuncDef, source: Source, ret: RetState) -> FuncId {
        let id = FuncId(self.hir.funcs.len() as u32);
        self.hir.funcs.push(def);
        self.sources.push(source);
        self.ret_state.push(ret);
        self.checked.push(Progress::NotStarted);
        id
    }

    /// Resolve a written type. `self_adt` is what `Self` means.
    pub fn resolve_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        match node.kind() {
            PATH_TYPE => {
                let names: Vec<SyntaxNode> = node
                    .children()
                    .find(|n| n.kind() == PATH)
                    .map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect())
                    .unwrap_or_default();
                let targs = type_args(node);
                let qualifier = match names.len() {
                    1 => None,
                    2 => match self.pkgs.alias(file, &names[0].text().to_string()) {
                        Some(pkg) => Some(pkg),
                        None => {
                            self.not_yet(file, node.text_range(), "a type nested in another");
                            return Ty::Error;
                        }
                    },
                    _ => {
                        self.not_yet(file, node.text_range(), "a type nested in another");
                        return Ty::Error;
                    }
                };
                let name = names[names.len() - 1].text().to_string();
                let plain = |cx: &mut Cx, ty: Ty| {
                    if targs.is_some() {
                        let t = cx.show(ty);
                        cx.error(file, node.text_range(), format!("`{t}` takes no type arguments"), None);
                    }
                    ty
                };
                let found = match qualifier {
                    Some(pkg) => self.qualified_item(file, pkg, &name, names[1].text_range()),
                    None => {
                        if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == name) {
                            return plain(self, Ty::Param(*p));
                        }
                        if name == "Self" {
                            let t = self.self_type(file, node, self_adt);
                            return plain(self, t);
                        }
                        if let Some(ty) = Ty::primitive(&name) {
                            return plain(self, ty);
                        }
                        self.item(file, &name, node.text_range())
                    }
                };
                match found.as_ref() {
                    Some(Item::Adt(id)) => {
                        let id = *id;
                        let generics = self.hir.adts[id.0 as usize].generics.clone();
                        let want = generics.len();
                        let required =
                            generics.iter().take_while(|p| self.hir.params[p.0 as usize].default.is_none()).count();
                        let given = targs.unwrap_or_default();
                        if given.len() < required || given.len() > want {
                            let s = if want == 1 { "" } else { "s" };
                            let want = if required < want { format!("{required} or {want}") } else { want.to_string() };
                            self.error(
                                file,
                                node.text_range(),
                                format!(
                                    "`{name}` takes {want} type argument{s}, and {} {} given",
                                    given.len(),
                                    if given.len() == 1 { "is" } else { "are" }
                                ),
                                (required > 0 && given.is_empty()).then(|| {
                                    let ps: Vec<String> = self.hir.adts[id.0 as usize]
                                        .generics
                                        .iter()
                                        .map(|p| self.hir.params[p.0 as usize].name.clone())
                                        .collect();
                                    format!("write them: `{name}<{}>`", ps.join(", "))
                                }),
                            );
                            return Ty::Error;
                        }
                        let mut args: Vec<Ty> = given.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
                        if args.contains(&Ty::Error) {
                            return Ty::Error;
                        }
                        for p in &generics[args.len()..] {
                            args.push(self.hir.params[p.0 as usize].default.expect("checked: it has a default"));
                        }
                        self.hir.app(id, args)
                    }
                    Some(Item::Trait(_)) => {
                        if !std::mem::take(&mut self.after_any) {
                            self.error(
                                file,
                                node.text_range(),
                                format!("`{name}` is a trait; a value of any type implementing it is `any {name}`"),
                                Some(format!("write `any {}`, or use `{name}` as a bound: `<T: {name}>`", node.text())),
                            );
                        }
                        self.dyn_type(file, node, self_adt)
                    }
                    Some(_) => {
                        self.error(file, node.text_range(), format!("`{name}` is not a type"), None);
                        Ty::Error
                    }
                    None if qualifier.is_some() => Ty::Error,
                    None => {
                        let help = self.suggest_type(file, &name).map(|s| format!("did you mean `{s}`?"));
                        self.error(file, node.text_range(), format!("unknown type `{name}`"), help);
                        Ty::Error
                    }
                }
            }
            SELF_TYPE => self.self_type(file, node, self_adt),
            DYN_TYPE => {
                self.not_yet(file, node.text_range(), "the `dyn` type");
                Ty::Error
            }
            ANY_TYPE => {
                let Some(inner) = child(node, PATH_TYPE) else { return Ty::Error };
                self.after_any = true;
                let t = self.resolve_type(file, &inner, self_adt);
                self.after_any = false;
                if t != Ty::Error && self.hir.dyn_of(t).is_none() {
                    let shown = self.show(t);
                    self.error(
                        file,
                        node.text_range(),
                        format!("`any` is written before a trait, and `{shown}` is not one"),
                        None,
                    );
                    return Ty::Error;
                }
                t
            }
            SOME_TYPE => {
                self.not_yet(file, node.text_range(), "a `some` type");
                Ty::Error
            }
            NULLABLE_TYPE => match node.children().find(|n| is_type_node(n.kind())) {
                Some(inner) => {
                    let t = self.resolve_type(file, &inner, self_adt);
                    self.hir.nullable(t)
                }
                None => Ty::Error,
            },
            TUPLE_TYPE if node.children().next().is_none() => Ty::Unit,
            TUPLE_TYPE => {
                self.not_yet(file, node.text_range(), "a tuple type");
                Ty::Error
            }
            FUN_TYPE => {
                let tys: Vec<SyntaxNode> = node.children().filter(|n| is_type_node(n.kind())).collect();
                let Some((ret, params)) = tys.split_last() else { return Ty::Error };
                let params: Vec<Ty> = params.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
                let ret = self.resolve_type(file, ret, self_adt);
                if params.contains(&Ty::Error) || ret == Ty::Error {
                    return Ty::Error;
                }
                self.hir.fn_(params, ret)
            }
            _ => {
                self.not_yet(file, node.text_range(), "this kind of type");
                Ty::Error
            }
        }
    }

    /// A trait used as a type. Whether the trait can be one is checked once
    /// its members are known.
    fn dyn_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        match self.resolve_trait_ref(file, node, self_adt) {
            Some(tr) => {
                self.pending_dyn.push((tr.trait_, file, node.text_range()));
                self.hir.dyn_(tr)
            }
            None => Ty::Error,
        }
    }

    /// A trait whose members all work through a method table can be used
    /// as a type (chapter 5.8): none takes or gives `Self` other than as
    /// the receiver, and none has type parameters of its own.
    pub fn check_dyn(&mut self) {
        for (t, file, range) in std::mem::take(&mut self.pending_dyn) {
            let def = &self.hir.traits[t.0 as usize];
            let (name, self_param, outer) = (def.name.clone(), def.self_param, def.generics.len() + 1);
            let problem = def.members.iter().find_map(|m| {
                let f = &self.hir.funcs[m.func.0 as usize];
                if f.generics.len() > outer {
                    return Some(format!("its member `{}` has type parameters of its own", m.name));
                }
                let mentions = |ty: Ty| self.mentions(ty, self_param);
                (f.params.iter().any(|p| mentions(p.ty)) || mentions(f.ret))
                    .then(|| format!("its member `{}` takes or gives `Self`", m.name))
            });
            if let Some(why) = problem {
                self.error(
                    file,
                    range,
                    format!("`{name}` cannot be used as a type: {why}"),
                    Some(format!("an `any {name}` value does not know its type; use a type parameter: `<T: {name}>`")),
                );
            }
        }
    }

    fn mentions(&self, ty: Ty, p: ParamId) -> bool {
        match ty {
            Ty::Param(q) => q == p,
            Ty::Nullable(_) => self.mentions(self.hir.inner(ty).unwrap(), p),
            Ty::App(_) => self.hir.adt_of(ty).unwrap().1.iter().any(|a| self.mentions(*a, p)),
            Ty::Dyn(_) => self.hir.dyn_of(ty).unwrap().args.iter().any(|a| self.mentions(*a, p)),
            _ => false,
        }
    }

    fn self_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        // Inside a trait, `Self` is a type parameter of that name.
        if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == "Self") {
            return Ty::Param(*p);
        }
        match self_adt {
            Some(id) => self.hir.self_ty(id),
            None => {
                self.error(file, node.text_range(), "`Self` means the enclosing type, and there is none here", None);
                Ty::Error
            }
        }
    }

    /// Resolve a trait named with its type arguments: `Shape`,
    /// `Repository<User, Int>`. `None` after reporting a problem.
    pub fn resolve_trait_ref(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Option<TraitRef> {
        let range = node.text_range();
        let names: Vec<SyntaxNode> = match node.kind() {
            PATH_TYPE => child(node, PATH).map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect()),
            _ => None,
        }
        .unwrap_or_default();
        let qualifier = match names.len() {
            1 => None,
            2 => self.pkgs.alias(file, &names[0].text().to_string()),
            _ => None,
        };
        if names.len() != 1 && qualifier.is_none() {
            self.error(file, range, "expected the name of a trait", None);
            return None;
        }
        let name = names[names.len() - 1].text().to_string();
        let found = match qualifier {
            Some(pkg) => match self.qualified_item(file, pkg, &name, names[1].text_range()) {
                None => return None,
                found => found,
            },
            None => self.item(file, &name, range),
        };
        let id = match found {
            Some(Item::Trait(id)) => id,
            Some(Item::Adt(_)) => {
                let kind = self.hir.adts.iter().find(|a| a.name == name).map(|a| a.kind);
                if kind == Some(AdtKind::Class) {
                    self.not_yet(file, range, "inheriting from a class");
                } else {
                    self.error(
                        file,
                        range,
                        format!("`{name}` is a type, not a trait"),
                        Some("only a trait can be implemented; reuse a type's code by holding one".into()),
                    );
                }
                return None;
            }
            Some(_) => {
                self.error(file, range, format!("`{name}` is not a trait"), None);
                return None;
            }
            None if self.scope.iter().any(|p| self.hir.params[p.0 as usize].name == name)
                || Ty::primitive(&name).is_some() =>
            {
                self.error(file, range, format!("`{name}` is not a trait"), None);
                return None;
            }
            None => {
                let names = self.pkgs.visible_names(file);
                let traits =
                    names.iter().filter(|n| matches!(self.lookup(file, n), Some(Item::Trait(_)))).map(String::as_str);
                let help = crate::check::closest(&name, traits).map(|s| format!("did you mean `{s}`?"));
                self.error(file, range, format!("unknown trait `{name}`"), help);
                return None;
            }
        };
        let want = self.hir.traits[id.0 as usize].generics.len();
        let given = type_args(node).unwrap_or_default();
        if given.len() != want {
            let s = if want == 1 { "" } else { "s" };
            let verb = if given.len() == 1 { "is" } else { "are" };
            self.error(
                file,
                range,
                format!("`{name}` takes {want} type argument{s}, and {} {verb} given", given.len()),
                None,
            );
            return None;
        }
        let args: Vec<Ty> = given.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
        if args.contains(&Ty::Error) {
            return None;
        }
        Some(TraitRef { trait_: id, args })
    }

    fn suggest_type(&self, file: usize, name: &str) -> Option<String> {
        const PRIMS: [&str; 15] = [
            "Bool", "Char", "String", "Unit", "Never", "Int", "Float", "i8", "i16", "i32", "i64", "u8", "u16", "u32",
            "u64",
        ];
        let names = self.pkgs.visible_names(file);
        let adts = names.iter().filter(|n| matches!(self.lookup(file, n), Some(Item::Adt(_)))).map(String::as_str);
        crate::check::closest(name, PRIMS.iter().copied().chain(adts).chain(["f32", "f64"]))
    }
}

// --------------------------------------------------------------- tree access

pub(crate) fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

pub(crate) fn token(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == kind)
}

pub(crate) fn name_of(node: &SyntaxNode) -> Option<(String, TextRange)> {
    let n = child(node, NAME)?;
    Some((n.text().to_string(), n.text_range()))
}

/// The type arguments written on a path type: `<A, B>`.
fn type_args(node: &SyntaxNode) -> Option<Vec<SyntaxNode>> {
    child(node, TYPE_ARGS).map(|a| {
        a.children()
            .flat_map(|t| {
                if is_type_node(t.kind()) { vec![t] } else { t.children().filter(|c| is_type_node(c.kind())).collect() }
            })
            .collect()
    })
}

pub(crate) fn is_type_node(kind: SyntaxKind) -> bool {
    matches!(kind, PATH_TYPE | NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE | DYN_TYPE | ANY_TYPE | SOME_TYPE | SELF_TYPE)
}

/// The type node written after `:` among `node`'s children.
pub(crate) fn written_type(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut after_colon = false;
    for e in node.children_with_tokens() {
        match e {
            NodeOrToken::Token(t) if t.kind() == COLON => after_colon = true,
            NodeOrToken::Token(t) if t.kind() == EQ => return None,
            NodeOrToken::Node(n) if after_colon && is_type_node(n.kind()) => return Some(n),
            _ => {}
        }
    }
    None
}

/// The expression written after `=` among `node`'s children.
pub(crate) fn initializer(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut after_eq = false;
    for e in node.children_with_tokens() {
        match e {
            NodeOrToken::Token(t) if t.kind() == EQ => after_eq = true,
            NodeOrToken::Node(n) if after_eq => return Some(n),
            _ => {}
        }
    }
    None
}

/// A visibility as written ([chapter 6](spec/06-visibility.md)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vis {
    /// No modifier: the enclosing type, or the file.
    Private,
    Internal,
    Protected,
    Pub,
    /// `pub(read)`: readable everywhere, changed only inside its type.
    PubRead,
}

/// The visibility written on a declaration.
pub(crate) fn vis_of(node: &SyntaxNode) -> Vis {
    let Some(v) = child(node, VISIBILITY) else { return Vis::Private };
    let toks: Vec<SyntaxKind> =
        v.children_with_tokens().filter_map(|e| e.into_token()).map(|t| t.kind()).filter(|k| !k.is_trivia()).collect();
    match toks.first() {
        Some(PUB_KW) if toks.len() > 1 => Vis::PubRead,
        Some(PUB_KW) => Vis::Pub,
        Some(INTERNAL_KW) => Vis::Internal,
        Some(PROTECTED_KW) => Vis::Protected,
        _ => Vis::Private,
    }
}

fn modifiers(node: &SyntaxNode) -> Vec<SyntaxToken> {
    child(node, MODIFIERS)
        .map(|m| m.children_with_tokens().filter_map(|e| e.into_token()).filter(|t| !t.kind().is_trivia()).collect())
        .unwrap_or_default()
}

fn describe(kind: SyntaxKind) -> &'static str {
    match kind {
        IMPORT => "an import",
        TRAIT_DECL => "a trait",
        ENUM_DECL => "an enum",
        EXTEND_DECL => "an `extend` block",
        TYPE_ALIAS => "a type alias",
        ANNOTATION_DECL => "an annotation declaration",
        LET_DECL => "a top-level `let`",
        TEST_DECL => "a test",
        BENCH_DECL => "a benchmark",
        SETTER => "a setter",
        PROPERTY => "a property",
        BODY_FIELD => "a body field",
        _ => "this declaration",
    }
}

// ------------------------------------------------------------------- collect

struct AdtSyntax {
    id: AdtId,
    file: usize,
    node: SyntaxNode,
}

/// The first pass, interning types in `tys` (kept across incremental
/// checks, so that a type keeps its id).
pub(crate) fn collect_with(files: &[Parse], layout: &crate::Layout<'_>, tys: crate::TyTable) -> Cx {
    let mut cx = Cx {
        hir: Hir { tys, ..Hir::default() },
        incr: Default::default(),
        diags: Vec::new(),
        pkgs: crate::packages::Packages::with_scopes(layout),
        members: Vec::new(),
        member_vis: Vec::new(),
        adt_pkg: Vec::new(),
        read_only: Default::default(),
        after_any: false,
        sources: Vec::new(),
        ret_state: Vec::new(),
        checked: Vec::new(),
        scope: Vec::new(),
        pending_bounds: Vec::new(),
        pending_dyn: Vec::new(),
        extensions: HashMap::new(),
        tests: layout.tests.cloned(),
        in_test_body: false,
        test_items: HashMap::new(),
    };
    for (file, parse) in prelude_first(files) {
        for e in parse.errors() {
            cx.error(file, e.range, e.message.clone(), None);
        }
    }

    builtin_result(&mut cx);
    for (file, parse) in prelude_first(files) {
        let pkg = cx.pkgs.pkg_of(file);
        for decl in parse.tree().decls() {
            if let Some((name, _)) = name_of(&decl)
                && decl.kind() != IMPORT
                && child(&decl, RECEIVER).is_none()
            {
                cx.pkgs.vis[pkg].entry(name).or_insert((vis_of(&decl), file));
            }
        }
    }
    crate::packages::read_imports(&mut cx, files);

    // Traits and types first, so that signatures can name ones declared
    // later.
    let mut traits = Vec::new();
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
            let Some((name, range)) = name_of(&decl) else { continue };
            if !declare(&mut cx, file, &name, range) {
                continue;
            }
            let id = TraitId(cx.hir.traits.len() as u32);
            let generics = type_params(&mut cx, file, &decl);
            let self_param = ParamId(cx.hir.params.len() as u32);
            let args = generics.iter().map(|p| Ty::Param(*p)).collect();
            cx.hir.params.push(GenericParam {
                name: "Self".into(),
                bounds: vec![TraitRef { trait_: id, args }],
                default: None,
            });
            cx.hir.traits.push(TraitDef { name: name.clone(), generics, self_param, members: Vec::new() });
            cx.insert_item(file, name, Item::Trait(id));
            traits.push((id, file, decl));
        }
    }
    // `Result<T>` is `Result<T, Error>`.
    if let (Some(Item::Trait(error)), Some(result)) = (cx.prelude_item("Error"), cx.hir.result) {
        let e = cx.hir.adts[result.0 as usize].generics[1];
        let ty = cx.hir.dyn_(TraitRef { trait_: error, args: Vec::new() });
        cx.hir.params[e.0 as usize].default = Some(ty);
    }
    let mut adts = Vec::new();
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls() {
            let kind = match decl.kind() {
                VALUE_DECL => AdtKind::Value,
                CLASS_DECL => AdtKind::Class,
                ENUM_DECL => AdtKind::Enum,
                _ => continue,
            };
            let Some((name, range)) = name_of(&decl) else { continue };
            if !declare(&mut cx, file, &name, range) {
                continue;
            }
            let id = AdtId(cx.hir.adts.len() as u32);
            let generics = type_params(&mut cx, file, &decl);
            let shared = modifiers(&decl).iter().any(|t| t.kind() == SHARED_KW);
            cx.hir.adts.push(AdtDef {
                name: name.clone(),
                kind,
                fields: Vec::new(),
                variants: Vec::new(),
                ctor: FuncId(u32::MAX),
                generics,
                impls: Vec::new(),
                shared: shared && kind == AdtKind::Class,
            });
            cx.members.push(HashMap::new());
            cx.member_vis.push(HashMap::new());
            cx.adt_pkg.push(cx.pkgs.pkg_of(file));
            if vis_of(&decl) == Vis::PubRead {
                cx.read_only.insert(id);
            }
            cx.insert_item(file, name, Item::Adt(id));
            adts.push(AdtSyntax { id, file, node: decl });
        }
    }

    let mut next_test = 0;
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls() {
            match decl.kind() {
                VALUE_DECL | CLASS_DECL | ENUM_DECL | TRAIT_DECL => {}
                FUN_DECL => {
                    if reject_annotations(&mut cx, file, &decl) {
                        continue;
                    }
                    if let Some(m) = modifiers(&decl).first() {
                        cx.not_yet(file, m.text_range(), &format!("`{}` on a function", m.text()));
                        continue;
                    }
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if child(&decl, RECEIVER).is_some() {
                        if let Some(id) = fun_signature(&mut cx, file, &decl, name.clone(), FuncKind::Free, None, false)
                        {
                            add_extension(&mut cx, file, &decl, name, range, id);
                        }
                        continue;
                    }
                    if !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    if let Some(id) = fun_signature(&mut cx, file, &decl, name.clone(), FuncKind::Free, None, false) {
                        cx.insert_item(file, name.clone(), Item::Func(id));
                        let runner = cx.tests.as_ref().and_then(|t| t.runner);
                        let entry = match runner {
                            Some(r) => file == r && name == "__main",
                            None => name == "main" && cx.pkgs.names[cx.pkgs.pkg_of(file)].is_empty(),
                        };
                        if entry {
                            check_main(&mut cx, id);
                            cx.hir.entry = Some(id);
                        }
                    }
                }
                CONST_DECL => {
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    let (ret, state) = match written_type(&decl) {
                        Some(t) => (cx.resolve_type(file, &t, None), RetState::Known),
                        None => {
                            if matches!(vis_of(&decl), Vis::Pub | Vis::PubRead) {
                                cx.error(
                                    file,
                                    range,
                                    format!("`{name}` is `pub`, so it spells out its type"),
                                    Some(format!("write it: `pub const {name}: Type = ...`")),
                                );
                            }
                            (Ty::Error, RetState::Infer)
                        }
                    };
                    let def = FuncDef {
                        name: name.clone(),
                        kind: FuncKind::Free,
                        params: Vec::new(),
                        ret,
                        body: None,
                        span: Span { file, range },
                        generics: Vec::new(),
                    };
                    let id = cx.add_func(def, Source::Const { file, node: decl.clone() }, state);
                    cx.insert_item(file, name, Item::Const(id));
                }
                PROPERTY => {
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if reject_annotations(&mut cx, file, &decl) {
                        continue;
                    }
                    // The parser reports a top-level property without a receiver.
                    let Some(t) = child(&decl, RECEIVER).and_then(|r| r.children().find(|n| is_type_node(n.kind())))
                    else {
                        continue;
                    };
                    let recv = cx.resolve_type(file, &t, None);
                    let owner = cx.show(recv);
                    let kind = FuncKind::Extension { recv, getter: true };
                    let id = property_signature(&mut cx, file, &decl, &owner, kind, None, false);
                    add_extension(&mut cx, file, &decl, name, range, id);
                }
                LET_DECL if token(&decl, LET_KW).is_some() && !modifiers(&decl).iter().any(|t| t.kind() == LAZY_KW) => {
                    let n = decl.descendants().find(|n| n.kind() == NAME);
                    let name = n.as_ref().map_or("x".to_string(), |n| n.text().to_string());
                    let range = n.map_or(decl.text_range(), |n| n.text_range());
                    cx.error(
                        file,
                        range,
                        format!("a top-level `let` is computed at run time, so it is written `lazy let {name}`"),
                        Some(format!(
                            "use `const {name} = ...` for a value known at compile time, or `lazy let {name} = ...`"
                        )),
                    );
                }
                LET_DECL if token(&decl, LET_KW).is_some() => cx.not_yet(file, decl.text_range(), "a `lazy let`"),
                // Read by `packages::read_imports`.
                IMPORT => {}
                // Test code is compiled only by `dovy test` (chapter 19.1).
                TEST_DECL | BENCH_DECL if cx.tests.is_none() => {}
                TEST_DECL => {
                    test_decl(&mut cx, file, &decl, next_test);
                    next_test += 1;
                }
                kind => cx.not_yet(file, decl.text_range(), describe(kind)),
            }
        }
    }

    for (id, file, decl) in &traits {
        trait_members(&mut cx, *id, *file, decl);
    }
    for adt in &adts {
        adt_members(&mut cx, adt);
    }
    resolve_bounds(&mut cx);
    crate::packages::check_imports(&mut cx);
    check_extensions(&mut cx);
    check_shared(&mut cx, &adts);
    cx.check_dyn();
    check_value_cycles(&mut cx, &adts);
    cx.hir.prelude_file = files.len().saturating_sub(1);
    let trait_named = |cx: &Cx, name: &str| match cx.prelude_item(name) {
        Some(Item::Trait(id)) => Some(id),
        _ => None,
    };
    cx.hir.eq_trait = trait_named(&cx, "Eq");
    cx.hir.hash_trait = trait_named(&cx, "Hash");
    if let Some(Item::Trait(id)) = cx.prelude_item("Closeable") {
        cx.hir.closeable = Some(id);
        check_closeable(&mut cx, id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Map") {
        cx.hir.map = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Set") {
        cx.hir.set = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Task") {
        cx.hir.task = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Duration") {
        cx.hir.duration = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Failure") {
        cx.hir.failure = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("List") {
        let def = &cx.hir.adts[id.0 as usize];
        if def.kind == AdtKind::Value && def.fields.is_empty() && def.generics.len() == 1 {
            cx.hir.list = Some(*id);
        }
    }
    cx
}

/// The fields of a `shared class` must be safe to share, and its `var`
/// fields are reached only through its methods, which hold its lock
/// (chapter 11.6).
fn check_shared(cx: &mut Cx, adts: &[AdtSyntax]) {
    for a in adts {
        let def = &cx.hir.adts[a.id.0 as usize];
        if !def.shared {
            continue;
        }
        let name = def.name.clone();
        let fields: Vec<(String, Ty, bool)> = def.fields.iter().map(|f| (f.name.clone(), f.ty, f.mutable)).collect();
        for (field, ty, mutable) in fields {
            let Some(node) = field_node(&a.node, &field) else { continue };
            let range = name_of(&node).map(|n| n.1).unwrap_or(node.text_range());
            if !cx.hir.shareable(ty) {
                let shown = cx.hir.show(ty);
                cx.error(
                    a.file,
                    range,
                    format!("a field of the `shared class` `{name}` must be safe to share, and `{shown}` is not"),
                    Some("use a `shared class`, a value, or a collection of them".into()),
                );
            }
            if mutable && matches!(vis_of(&node), Vis::Pub | Vis::Internal | Vis::Protected) {
                cx.error(
                    a.file,
                    range,
                    format!("the `var` field `{field}` of a `shared class` is changed only by its methods, which hold its lock"),
                    Some("make it private and add a method or a property".into()),
                );
            }
        }
    }
}

/// The syntax of the field `name` of a type declaration.
fn field_node(decl: &SyntaxNode, name: &str) -> Option<SyntaxNode> {
    decl.descendants()
        .filter(|n| matches!(n.kind(), FIELD | BODY_FIELD))
        .find(|n| name_of(n).is_some_and(|(x, _)| x == name))
}

/// The files with the prelude (the last one) first, so that its names are
/// declared before the package's.
fn prelude_first(files: &[Parse]) -> impl Iterator<Item = (usize, &Parse)> {
    let last = files.len().saturating_sub(1);
    files.iter().enumerate().skip(last).chain(files.iter().enumerate().take(last))
}

/// `enum Result<T, E> { Ok(value: T)  Err(error: E) }` (chapter 9.3), with
/// `Ok` and `Err` usable by name everywhere.
fn builtin_result(cx: &mut Cx) {
    let id = AdtId(cx.hir.adts.len() as u32);
    let mut generics = Vec::new();
    for name in ["T", "E"] {
        generics.push(ParamId(cx.hir.params.len() as u32));
        cx.hir.params.push(GenericParam { name: name.into(), bounds: Vec::new(), default: None });
    }
    let variant = |name: &str, field: &str, p: ParamId| VariantDef {
        name: name.into(),
        fields: vec![FieldDef { name: field.into(), ty: Ty::Param(p), mutable: true, weak: false }],
        named: true,
    };
    cx.hir.adts.push(AdtDef {
        name: "Result".into(),
        kind: AdtKind::Enum,
        fields: Vec::new(),
        variants: vec![variant("Ok", "value", generics[0]), variant("Err", "error", generics[1])],
        ctor: FuncId(u32::MAX),
        generics,
        impls: Vec::new(),
        shared: false,
    });
    cx.hir.result = Some(id);
    cx.members.push(HashMap::from([("Ok".to_string(), Member::Variant(0)), ("Err".to_string(), Member::Variant(1))]));
    cx.member_vis.push(HashMap::new());
    let prelude = cx.pkgs.prelude;
    cx.adt_pkg.push(prelude);
    cx.pkgs.items[prelude].insert("Result".into(), Item::Adt(id));
    cx.pkgs.items[prelude].insert("Ok".into(), Item::Variant(id, 0));
    cx.pkgs.items[prelude].insert("Err".into(), Item::Variant(id, 1));
}

/// A `weak` field is a `var` of type `C?`, with `C` a class.
fn weak_field_ok(cx: &Cx, ty: Ty, mutable: bool) -> bool {
    let class = cx
        .hir
        .inner(ty)
        .and_then(|t| cx.hir.adt_of(t))
        .is_some_and(|(id, _)| cx.hir.adts[id.0 as usize].kind == AdtKind::Class);
    mutable && (class || ty == Ty::Error)
}

/// The type parameters a declaration introduces: `<T, U>`.
fn type_params(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> Vec<ParamId> {
    let Some(list) = child(decl, TYPE_PARAMS) else { return Vec::new() };
    let mut out: Vec<ParamId> = Vec::new();
    let mut bounds = Vec::new();
    for tp in list.children().filter(|n| n.kind() == TYPE_PARAM) {
        let Some((name, range)) = name_of(&tp) else { continue };
        if let Some(b) = tp.children().find(|n| is_type_node(n.kind())) {
            cx.not_yet(file, b.text_range(), "a default on a type parameter");
        }
        if tp.first_token().is_some_and(|t| t.kind() == IN_KW || t.text() == "out") {
            cx.not_yet(file, tp.text_range(), "variance on a type parameter");
        }
        if out.iter().any(|p| cx.hir.params[p.0 as usize].name == name) {
            cx.error(file, range, format!("there are two type parameters named `{name}`"), None);
            continue;
        }
        // A type private to another file is not seen here, and the prelude
        // sees none of the package's.
        let own = cx.pkgs.pkg_of(file);
        let visible = own != cx.pkgs.prelude
            && match cx.pkgs.items[own].get(&name) {
                Some(_) => cx.pkgs.vis[own].get(&name).is_none_or(|&(v, f)| v != Vis::Private || f == file),
                None => cx.lookup(file, &name).is_some(),
            };
        if Ty::primitive(&name).is_some() || visible {
            cx.error(file, range, format!("`{name}` already names a type; give the type parameter another name"), None);
        }
        let id = ParamId(cx.hir.params.len() as u32);
        cx.hir.params.push(GenericParam { name, bounds: Vec::new(), default: None });
        out.push(id);
        if let Some(b) = child(&tp, BOUND) {
            bounds.push((id, b));
        }
    }
    let mut scope = cx.scope.clone();
    scope.extend(&out);
    for (id, b) in bounds {
        cx.pending_bounds.push((id, file, b, scope.clone()));
    }
    out
}

/// `where T: Shape + Show, U: Eq`, on a declaration whose type parameters
/// are in scope.
fn where_bounds(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let Some(clause) = child(decl, WHERE_CLAUSE) else { return };
    for pred in clause.children().filter(|n| n.kind() == WHERE_PRED) {
        let (Some((name, range)), Some(bound)) = (name_of(&pred), child(&pred, BOUND)) else { continue };
        match cx.scope.iter().rev().find(|p| cx.hir.params[p.0 as usize].name == name) {
            Some(p) => cx.pending_bounds.push((*p, file, bound, cx.scope.clone())),
            None => cx.error(file, range, format!("`{name}` is not a type parameter here"), None),
        }
    }
}

/// `T: Shape + Show`: each bound names a trait.
fn resolve_bounds(cx: &mut Cx) {
    let saved = std::mem::take(&mut cx.scope);
    for (id, file, bound, scope) in std::mem::take(&mut cx.pending_bounds) {
        cx.scope = scope;
        for t in bound.children().filter(|n| is_type_node(n.kind())) {
            if let Some(tr) = cx.resolve_trait_ref(file, &t, None) {
                let p = &mut cx.hir.params[id.0 as usize];
                if p.bounds.iter().any(|b| b.trait_ == tr.trait_) {
                    let name = cx.hir.traits[tr.trait_.0 as usize].name.clone();
                    cx.error(file, t.text_range(), format!("`{name}` is listed twice"), None);
                } else {
                    p.bounds.push(tr);
                }
            }
        }
    }
    cx.scope = saved;
}

/// Record a top-level name, or report that it is taken.
fn declare(cx: &mut Cx, file: usize, name: &str, range: TextRange) -> bool {
    let own = cx.pkgs.pkg_of(file);
    let prelude = cx.pkgs.prelude;
    if cx.pkgs.items[own].contains_key(name) || (own != prelude && cx.pkgs.exported(prelude, name).is_some()) {
        cx.error(file, range, format!("`{name}` is declared twice in this package"), None);
        return false;
    }
    if Ty::primitive(name).is_some() || matches!(name, "f32" | "f64" | "print" | "require" | "fail") {
        cx.error(file, range, format!("`{name}` is a built-in name and cannot be declared again"), None);
        return false;
    }
    true
}

/// The annotations of a method: `@ParksLocked` (chapter 11.6), whether
/// it has it; `None` after reporting any other.
fn method_annotations(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> Option<bool> {
    let mut parks_locked = false;
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        let name: String = a.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string()).unwrap_or_default();
        let has_args = a.children().any(|n| n.kind() == ARG_LIST);
        if name == "ParksLocked" && !has_args {
            parks_locked = true;
        } else {
            cx.not_yet(file, a.text_range(), "an annotation other than `@ParksLocked`");
            return None;
        }
    }
    Some(parks_locked)
}

fn reject_annotations(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> bool {
    if let Some(a) = child(decl, ANNOTATION) {
        cx.not_yet(file, a.text_range(), "an annotation");
        return true;
    }
    false
}

/// Record an extension under its short name. Duplicates are found once
/// bounds are resolved, by `check_extensions`.
fn add_extension(cx: &mut Cx, file: usize, decl: &SyntaxNode, name: String, range: TextRange, func: FuncId) {
    let _ = range;
    let public = vis_of(decl) != Vis::Private;
    let exported = matches!(vis_of(decl), Vis::Pub | Vis::PubRead);
    cx.extensions.entry(name).or_default().push(Extension { func, file, public, exported });
}

/// Extensions that could never be called. A member always wins over an
/// extension of the same name (chapter 3.8), so one on a declared type with
/// such a member is dead; and two of one name whose receivers and bounds
/// are the same up to the names of type parameters are declared twice.
fn check_extensions(cx: &mut Cx) {
    let mut errors = Vec::new();
    let mut dead = Vec::new();
    let mut names: Vec<&String> = cx.extensions.keys().collect();
    names.sort();
    for name in names {
        let list = &cx.extensions[name];
        let mut seen: Vec<String> = Vec::new();
        for e in list {
            let def = &cx.hir.funcs[e.func.0 as usize];
            let FuncKind::Extension { recv, .. } = def.kind else { continue };
            if let Some((adt, _)) = cx.hir.adt_of(recv)
                && cx.members[adt.0 as usize].contains_key(name)
            {
                let tname = cx.hir.adts[adt.0 as usize].name.clone();
                errors.push((
                    def.span,
                    format!("`{tname}` already has a member `{name}`, so this extension would never be called"),
                    Some("a member always wins over an extension; give the extension another name".to_string()),
                ));
                dead.push(e.func);
                continue;
            }
            let shape = extension_shape(cx, def, recv);
            if seen.contains(&shape) {
                errors.push((def.span, format!("`{}` is declared twice in this package", def.name), None));
                dead.push(e.func);
            } else {
                seen.push(shape);
            }
        }
    }
    // Calls resolve as if the rejected ones were not there.
    for list in cx.extensions.values_mut() {
        list.retain(|e| !dead.contains(&e.func));
    }
    errors.sort_by_key(|(s, _, _)| (s.file, s.range.start()));
    for (span, msg, help) in errors {
        cx.error(span.file, span.range, msg, help);
    }
}

/// An extension's receiver and bounds with its type parameters numbered in
/// order, so `T.pick<T>` and `U.pick<U>` compare equal. A property and a
/// function of one name on one receiver also collide.
fn extension_shape(cx: &Cx, def: &FuncDef, recv: Ty) -> String {
    let number = |name: &str| {
        def.generics.iter().position(|p| cx.hir.params[p.0 as usize].name == name).map(|i| format!("#{i}"))
    };
    // Rename whole identifiers only: `T` in `List<T>`, not in `Tree`.
    let shown = cx.show(recv);
    let mut text = String::new();
    let mut word = String::new();
    for c in shown.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        let w = std::mem::take(&mut word);
        text.push_str(&number(&w).unwrap_or(w));
        text.push(c);
    }
    let mut bounds = Vec::new();
    for (i, p) in def.generics.iter().enumerate() {
        for b in &cx.hir.params[p.0 as usize].bounds {
            bounds.push(format!("#{i}:{}", cx.hir.traits[b.trait_.0 as usize].name));
        }
    }
    bounds.sort();
    format!("{text}{}", bounds.join(","))
}

/// A `test` block: the function `__test_K`, returning `Result<Unit>` so
/// that its body may use `?` (chapter 19.4).
fn test_decl(cx: &mut Cx, file: usize, decl: &SyntaxNode, k: usize) {
    let t = crate::testing::read(file, decl);
    for (range, message) in &t.problems {
        cx.error(file, *range, message.clone(), None);
    }
    if t.table {
        cx.not_yet(file, t.range, "a table test (`test \"...\" for row in rows`)");
        return;
    }
    let (Some(result), Some(Item::Trait(error))) = (cx.hir.result, cx.prelude_item("Error")) else { return };
    let err = cx.hir.dyn_(TraitRef { trait_: error, args: Vec::new() });
    let ret = cx.hir.tys.app(result, vec![Ty::Unit, err]);
    let name = crate::testing::test_fn_name(k);
    let def = FuncDef {
        name: name.clone(),
        kind: FuncKind::Free,
        params: Vec::new(),
        ret,
        body: None,
        span: Span { file, range: t.range },
        generics: Vec::new(),
    };
    let id = cx.add_func(def, Source::Test { file, node: decl.clone() }, RetState::Known);
    cx.hir.tests.push((id, t.name));
    cx.test_items.insert(name, Item::Func(id));
}

fn check_main(cx: &mut Cx, id: FuncId) {
    let f = &cx.hir.funcs[id.0 as usize];
    let span = f.span;
    if !f.params.is_empty() {
        cx.not_yet(span.file, span.range, "`main` with parameters");
    } else if !f.generics.is_empty() {
        cx.error(span.file, span.range, "`main` cannot be generic", None);
    } else if cx.ret_state[id.0 as usize] == RetState::Known && f.ret != Ty::Unit {
        cx.not_yet(span.file, span.range, "`main` returning a value");
    }
}

/// Only a class can be `Closeable`: closing happens to an object, once,
/// when its last reference goes or its `use` block ends (chapter 10.12).
fn check_closeable(cx: &mut Cx, closeable: TraitId) {
    for a in 0..cx.hir.adts.len() {
        let def = &cx.hir.adts[a];
        if def.kind != AdtKind::Class && def.impls.iter().any(|i| i.trait_ref.trait_ == closeable) {
            let (name, span) = (def.name.clone(), cx.hir.funcs[def.ctor.0 as usize].span);
            cx.error(
                span.file,
                span.range,
                format!("`{name}` is not a class, so it cannot be `Closeable`"),
                Some("a value is copied and has no last reference to close it at; make it a `class`".into()),
            );
        }
    }
}

/// The signature of a `fun` declaration. Its body is checked later.
fn fun_signature(
    cx: &mut Cx,
    file: usize,
    decl: &SyntaxNode,
    name: String,
    kind: FuncKind,
    self_adt: Option<AdtId>,
    body_optional: bool,
) -> Option<FuncId> {
    let fun = FunDecl::cast(decl.clone())?;
    let (_, range) = name_of(decl)?;
    if fun.has_receiver() && kind != FuncKind::Free {
        cx.not_yet(file, decl.text_range(), "an extension function declared inside a type");
        return None;
    }
    let own = type_params(cx, file, decl);
    let outer = cx.scope.len();
    cx.scope.extend(&own);
    where_bounds(cx, file, decl);
    // `fun List<T>.second<T>()`: the receiver may name the function's own
    // type parameters, so it is resolved with them in scope.
    let receiver = child(decl, RECEIVER).and_then(|r| r.children().find(|n| is_type_node(n.kind())));
    let (kind, name) = match receiver {
        Some(t) => {
            let recv = cx.resolve_type(file, &t, None);
            (FuncKind::Extension { recv, getter: false }, format!("{}.{name}", cx.show(recv)))
        }
        None => (kind, name),
    };
    let generics = cx.scope.clone();
    let mut params = Vec::new();
    let param_nodes: Vec<SyntaxNode> =
        fun.param_list().map(|l| l.params().map(|p| p.syntax().clone()).collect()).unwrap_or_default();
    for p in param_nodes {
        let Some((pname, prange)) = name_of(&p) else { continue };
        let inout = token(&p, INOUT_KW).is_some();
        if token(&p, LAZY_KW).is_some() || token(&p, DOT3).is_some() {
            cx.not_yet(file, p.text_range(), "a `lazy` or variable-arguments parameter");
        }
        if params.iter().any(|q: &Param| q.name == pname) {
            cx.error(file, prange, format!("there are two parameters named `{pname}`"), None);
        }
        let ty = match written_type(&p) {
            Some(t) => cx.resolve_type(file, &t, self_adt),
            None => {
                cx.error(file, prange, format!("the parameter `{pname}` needs a type: `{pname}: Type`"), None);
                Ty::Error
            }
        };
        if inout && initializer(&p).is_some() {
            cx.error(
                file,
                prange,
                format!("the `inout` parameter `{pname}` cannot have a default value"),
                Some("the caller passes its own variable with `&`".into()),
            );
        }
        let default =
            (!inout).then(|| initializer(&p).map(|expr| add_default(cx, file, &name, &pname, ty, expr))).flatten();
        params.push(Param { name: pname, ty, default, inout });
    }
    let body = fun.body();
    let expression_body = body.as_ref().is_some_and(|b| b.expr().is_some());
    let (ret, state) = match fun.ret_type().and_then(|r| r.syntax().children().find(|n| is_type_node(n.kind()))) {
        Some(t) => (cx.resolve_type(file, &t, self_adt), RetState::Known),
        None if expression_body => {
            if matches!(vis_of(fun.syntax()), Vis::Pub | Vis::PubRead) {
                let short = name.rsplit('.').next().unwrap_or(&name).to_string();
                cx.error(
                    file,
                    range,
                    format!("`{short}` is `pub`, so it spells out its result type"),
                    Some(format!("write it: `pub fun {short}(...): Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
        None => (Ty::Unit, RetState::Known),
    };
    if body.is_none() && !body_optional {
        cx.error(file, range, format!("the function `{name}` has no body"), None);
    }
    cx.scope.truncate(outer);
    let def = FuncDef { name, kind, params, ret, body: None, span: Span { file, range }, generics };
    Some(cx.add_func(def, Source::Fun { file, node: decl.clone() }, state))
}

/// A default value becomes a function without parameters, called for each
/// call that leaves the parameter out.
fn add_default(cx: &mut Cx, file: usize, owner: &str, param: &str, ty: Ty, expr: SyntaxNode) -> FuncId {
    let def = FuncDef {
        name: format!("{owner}.{param}$default"),
        kind: FuncKind::Free,
        params: Vec::new(),
        ret: ty,
        body: None,
        span: Span { file, range: expr.text_range() },
        generics: cx.scope.clone(),
    };
    cx.add_func(def, Source::Default { file, expr }, RetState::Known)
}

fn adt_members(cx: &mut Cx, adt: &AdtSyntax) {
    let AdtSyntax { id, file, ref node } = *adt;
    let kind = cx.hir.adts[id.0 as usize].kind;
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();

    reject_annotations(cx, file, node);
    for m in modifiers(node) {
        if m.kind() == SHARED_KW && kind != AdtKind::Class {
            cx.error(
                file,
                m.text_range(),
                "only a class can be `shared`: a value or an enum is copied, so it is shared safely already"
                    .to_string(),
                None,
            );
        } else if m.kind() != SHARED_KW {
            cx.not_yet(file, m.text_range(), &format!("a `{}` class", m.text()));
        }
    }
    cx.scope = cx.hir.adts[id.0 as usize].generics.clone();
    where_bounds(cx, file, node);

    let mut fields = Vec::new();
    let mut params = Vec::new();
    let mut names: HashMap<String, Member> = HashMap::new();
    // Restricted members: a value's header fields take its visibility.
    let mut vis: HashMap<String, Vis> = HashMap::new();
    let restrict = |vis: &mut HashMap<String, Vis>, name: &str, n: &SyntaxNode| {
        let v = vis_of(n);
        if matches!(v, Vis::Private | Vis::Protected | Vis::PubRead | Vis::Internal) {
            vis.insert(name.to_string(), v);
        }
    };
    if let Some(header) = child(node, HEADER) {
        for f in header.children().filter(|n| n.kind() == FIELD) {
            reject_annotations(cx, file, &f);
            let Some((fname, frange)) = name_of(&f) else { continue };
            let var = token(&f, VAR_KW);
            if let Some(v) = var.as_ref().filter(|_| kind == AdtKind::Value) {
                cx.error(
                    file,
                    v.text_range(),
                    "the fields of a value are not declared `var`",
                    Some("they are mutable exactly when the binding holding the value is `var`".into()),
                );
            }
            let ty = match written_type(&f) {
                Some(t) => cx.resolve_type(file, &t, Some(id)),
                None => {
                    cx.error(file, frange, format!("the field `{fname}` needs a type: `{fname}: Type`"), None);
                    Ty::Error
                }
            };
            if names.contains_key(&fname) {
                cx.error(file, frange, format!("`{fname}` is declared twice in `{adt_name}`"), None);
                continue;
            }
            let default = initializer(&f).map(|expr| add_default(cx, file, &adt_name, &fname, ty, expr));
            if kind == AdtKind::Class {
                restrict(&mut vis, &fname, &f);
            }
            names.insert(fname.clone(), Member::Field(fields.len()));
            fields.push(FieldDef {
                name: fname.clone(),
                ty,
                mutable: kind == AdtKind::Value || var.is_some(),
                weak: false,
            });
            params.push(Param { name: fname, ty, default, inout: false });
        }
    } else if kind == AdtKind::Value {
        // The parser reported it.
    }

    let mut variants = Vec::new();
    let mut methods = Vec::new();
    // Members marked `override`, with where the keyword is.
    let mut overrides: HashMap<String, TextRange> = HashMap::new();
    if let Some(body) = child(node, BODY) {
        for m in body.children() {
            match m.kind() {
                VARIANT_LIST => {
                    for v in m.children().filter(|n| n.kind() == VARIANT) {
                        if reject_annotations(cx, file, &v) {
                            continue;
                        }
                        let Some((vname, vrange)) = name_of(&v) else { continue };
                        if let Some(e) = initializer(&v) {
                            cx.not_yet(file, e.text_range(), "a backing value of a variant");
                        }
                        if is_taken(cx, file, &names, &vname, vrange, &adt_name) {
                            continue;
                        }
                        let mut vfields: Vec<FieldDef> = Vec::new();
                        let mut named = false;
                        for (i, f) in v.children().filter(|n| n.kind() == VARIANT_FIELD).enumerate() {
                            let fname = match name_of(&f) {
                                Some((n, r)) => {
                                    named = true;
                                    if vfields.iter().any(|x| x.name == n) {
                                        cx.error(file, r, format!("`{n}` is declared twice in `{vname}`"), None);
                                    }
                                    n
                                }
                                None => i.to_string(),
                            };
                            let ty = match f.children().find(|n| is_type_node(n.kind())) {
                                Some(t) => cx.resolve_type(file, &t, Some(id)),
                                None => Ty::Error,
                            };
                            vfields.push(FieldDef { name: fname, ty, mutable: true, weak: false });
                        }
                        names.insert(vname.clone(), Member::Variant(variants.len()));
                        variants.push(VariantDef { name: vname, fields: vfields, named });
                    }
                }
                FUN_DECL => {
                    let Some(parks_locked) = method_annotations(cx, file, &m) else { continue };
                    let Some((mname, mrange)) = name_of(&m) else { continue };
                    let mut is_static = false;
                    let mut mutates = false;
                    let mut ok = true;
                    for t in modifiers(&m) {
                        match t.kind() {
                            STATIC_KW => is_static = true,
                            MUT_KW if kind.is_value() => mutates = true,
                            MUT_KW => {
                                cx.error(
                                    file,
                                    t.text_range(),
                                    "only methods of a value are declared `mut fun`",
                                    Some("methods of a class may change its `var` fields freely".into()),
                                );
                            }
                            OVERRIDE_KW => {
                                overrides.insert(mname.clone(), t.text_range());
                            }
                            _ => {
                                cx.not_yet(file, t.text_range(), &format!("`{}` on a method", t.text()));
                                ok = false;
                            }
                        }
                    }
                    if !ok || is_taken(cx, file, &names, &mname, mrange, &adt_name) {
                        continue;
                    }
                    let fkind =
                        if is_static { FuncKind::Static { adt: id } } else { FuncKind::Method { adt: id, mutates } };
                    if is_static && mutates {
                        cx.error(file, mrange, "a static function has no `self` to change; remove `mut`", None);
                    }
                    let full = format!("{adt_name}.{mname}");
                    if let Some(fid) = fun_signature(cx, file, &m, full, fkind, Some(id), false) {
                        if parks_locked {
                            cx.hir.parks_locked.push(fid);
                        }
                        restrict(&mut vis, &mname, &m);
                        names.insert(mname, if is_static { Member::Static(fid) } else { Member::Method(fid) });
                        methods.push(fid);
                    }
                }
                PROPERTY => {
                    let Some((pname, prange)) = name_of(&m) else { continue };
                    if child(&m, RECEIVER).is_some() {
                        cx.not_yet(file, m.text_range(), "an extension property");
                        continue;
                    }
                    if !getter_modifiers(cx, file, &m, &pname, &mut overrides) {
                        continue;
                    }
                    if is_taken(cx, file, &names, &pname, prange, &adt_name) {
                        continue;
                    }
                    let kind = FuncKind::Method { adt: id, mutates: false };
                    let fid = property_signature(cx, file, &m, &adt_name, kind, Some(id), false);
                    restrict(&mut vis, &pname, &m);
                    names.insert(pname, Member::Getter(fid));
                }
                BODY_FIELD if kind == AdtKind::Enum => {
                    cx.error(
                        file,
                        m.text_range(),
                        "an enum keeps its data in its variants",
                        Some("give the variants fields: `Circle(radius: f64)`".into()),
                    );
                }
                BODY_FIELD if kind == AdtKind::Value => {
                    cx.error(
                        file,
                        m.text_range(),
                        "a value declares all its fields in its header",
                        Some("so its layout, `copy` and equality are visible in one place".into()),
                    );
                }
                BODY_FIELD => {
                    let Some((fname, frange)) = name_of(&m) else { continue };
                    let mods = modifiers(&m);
                    let weak = mods.iter().any(|t| t.kind() == WEAK_KW);
                    if let Some(t) = mods.iter().find(|t| t.kind() != WEAK_KW) {
                        cx.not_yet(file, t.text_range(), &format!("a `{}` field", t.text()));
                        continue;
                    }
                    if is_taken(cx, file, &names, &fname, frange, &adt_name) {
                        continue;
                    }
                    if initializer(&m).is_none() {
                        cx.error(file, frange, format!("the field `{fname}` needs an initial value"), None);
                    }
                    let ty = match written_type(&m) {
                        Some(t) => cx.resolve_type(file, &t, Some(id)),
                        // Found when the constructor is checked.
                        None => Ty::Error,
                    };
                    let mutable = token(&m, VAR_KW).is_some();
                    if weak && !weak_field_ok(cx, ty, mutable) {
                        cx.error(
                            file,
                            frange,
                            "a `weak` field is a `var` holding a class reference that may be null".to_string(),
                            Some(format!("declare it `weak var {fname}: Type?`, with a class for `Type`")),
                        );
                    }
                    restrict(&mut vis, &fname, &m);
                    names.insert(fname.clone(), Member::Field(fields.len()));
                    fields.push(FieldDef { name: fname, ty, mutable, weak });
                }
                INIT_BLOCK => {}
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), describe(k)),
            }
        }
    }

    cx.hir.adts[id.0 as usize].fields = fields;
    let impls = adt_impls(cx, id, file, node, &mut names, &overrides);
    // Implementing a trait member keeps the trait's visibility.
    for i in &impls {
        for m in &cx.hir.traits[i.trait_ref.trait_.0 as usize].members {
            vis.remove(&m.name);
        }
    }
    cx.member_vis[id.0 as usize] = vis;
    cx.hir.adts[id.0 as usize].impls = impls;

    if kind == AdtKind::Enum {
        if variants.is_empty() {
            let (_, range) = name_of(node).unwrap();
            cx.not_yet(file, range, "an enum without variants");
        }
        cx.hir.adts[id.0 as usize].variants = variants;
        cx.members[id.0 as usize] = names;
        cx.scope.clear();
        return;
    }
    let (_, range) = name_of(node).unwrap();
    let ret = cx.hir.self_ty(id);
    let ctor = FuncDef {
        name: adt_name.clone(),
        kind: FuncKind::Ctor { adt: id },
        params,
        ret,
        body: None,
        span: Span { file, range },
        generics: cx.scope.clone(),
    };
    let ctor = cx.add_func(ctor, Source::Ctor { file, node: node.clone() }, RetState::Known);
    cx.hir.adts[id.0 as usize].ctor = ctor;
    cx.members[id.0 as usize] = names;
    cx.scope.clear();
}

/// The modifiers of a `get`: only `override` is compiled.
fn getter_modifiers(
    cx: &mut Cx,
    file: usize,
    m: &SyntaxNode,
    name: &str,
    overrides: &mut HashMap<String, TextRange>,
) -> bool {
    let mut ok = true;
    for t in modifiers(m) {
        if t.kind() == OVERRIDE_KW {
            overrides.insert(name.to_string(), t.text_range());
        } else {
            cx.not_yet(file, t.text_range(), &format!("`{}` on a property", t.text()));
            ok = false;
        }
    }
    ok
}

/// The signature of `get name: Type { ... }` or `get name = ...`.
fn property_signature(
    cx: &mut Cx,
    file: usize,
    m: &SyntaxNode,
    owner: &str,
    kind: FuncKind,
    self_adt: Option<AdtId>,
    body_optional: bool,
) -> FuncId {
    let (pname, prange) = name_of(m).unwrap();
    let body = child(m, FUN_BODY);
    let expression_body = body.as_ref().is_some_and(|b| token(b, EQ).is_some());
    let (ret, state) = match written_type(m) {
        Some(t) => (cx.resolve_type(file, &t, self_adt), RetState::Known),
        None if expression_body => {
            if matches!(vis_of(m), Vis::Pub | Vis::PubRead) {
                cx.error(
                    file,
                    prange,
                    format!("`{pname}` is `pub`, so it spells out its type"),
                    Some(format!("write it: `pub get {pname}: Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
        None => {
            cx.error(file, prange, format!("the property `{pname}` needs a type: `get {pname}: Type {{ ... }}`"), None);
            (Ty::Error, RetState::Known)
        }
    };
    if body.is_none() && !body_optional {
        cx.error(file, prange, format!("the property `{pname}` has no body"), None);
    }
    let def = FuncDef {
        name: format!("{owner}.{pname}"),
        kind,
        params: Vec::new(),
        ret,
        body: None,
        span: Span { file, range: prange },
        generics: cx.scope.clone(),
    };
    cx.add_func(def, Source::Fun { file, node: m.clone() }, state)
}

/// The members of a trait: methods and properties, required when they
/// have no body (chapter 5.2).
fn trait_members(cx: &mut Cx, id: TraitId, file: usize, node: &SyntaxNode) {
    let tname = cx.hir.traits[id.0 as usize].name.clone();
    reject_annotations(cx, file, node);
    for m in modifiers(node) {
        cx.not_yet(file, m.text_range(), &format!("a `{}` trait", m.text()));
    }
    if let Some(h) = child(node, HEADER) {
        cx.not_yet(file, h.text_range(), "a trait with fields");
    }
    if let Some(p) = child(node, PARENTS) {
        cx.not_yet(file, p.text_range(), "a trait that extends other traits");
    }
    let t = &cx.hir.traits[id.0 as usize];
    cx.scope = t.generics.clone();
    cx.scope.push(t.self_param);
    where_bounds(cx, file, node);
    let mut members: Vec<TraitMember> = Vec::new();
    if let Some(body) = child(node, BODY) {
        for m in body.children() {
            let index = members.len();
            let kind = FuncKind::Trait { trait_: id, index };
            match m.kind() {
                FUN_DECL | PROPERTY => {
                    if reject_annotations(cx, file, &m) {
                        continue;
                    }
                    let Some((mname, mrange)) = name_of(&m) else { continue };
                    let mut ok = true;
                    for t in modifiers(&m) {
                        match t.kind() {
                            OVERRIDE_KW => {
                                cx.error(
                                    file,
                                    t.text_range(),
                                    "a trait has nothing to override; remove `override`",
                                    None,
                                );
                            }
                            STATIC_KW => {
                                cx.not_yet(file, t.text_range(), "a static function in a trait");
                                ok = false;
                            }
                            MUT_KW => {
                                cx.not_yet(file, t.text_range(), "a `mut fun` in a trait");
                                ok = false;
                            }
                            _ => {
                                cx.not_yet(file, t.text_range(), &format!("`{}` in a trait", t.text()));
                                ok = false;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    if members.iter().any(|x| x.name == mname) {
                        cx.error(file, mrange, format!("`{mname}` is declared twice in `{tname}`"), None);
                        continue;
                    }
                    let getter = m.kind() == PROPERTY;
                    let func = if getter {
                        if child(&m, RECEIVER).is_some() {
                            cx.not_yet(file, m.text_range(), "an extension property");
                            continue;
                        }
                        property_signature(cx, file, &m, &tname, kind, None, true)
                    } else {
                        let full = format!("{tname}.{mname}");
                        let Some(f) = fun_signature(cx, file, &m, full, kind, None, true) else { continue };
                        f
                    };
                    let required = child(&m, FUN_BODY).is_none();
                    members.push(TraitMember { name: mname, func, required, getter });
                }
                BODY_FIELD | INIT_BLOCK => cx.not_yet(file, m.text_range(), "a trait with fields"),
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), describe(k)),
            }
        }
    }
    cx.hir.traits[id.0 as usize].members = members;
    cx.scope.clear();
}

/// The traits a type lists after `:`, and per member of each, the function
/// that implements it (chapter 5.4). Defaults the type does not replace
/// become its members.
fn adt_impls(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    node: &SyntaxNode,
    names: &mut HashMap<String, Member>,
    overrides: &HashMap<String, TextRange>,
) -> Vec<Impl> {
    let Some(parents) = child(node, PARENTS) else {
        for (name, range) in overrides {
            nothing_to_override(cx, file, id, name, *range);
        }
        return Vec::new();
    };
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let own = names.clone();
    let self_ty = cx.hir.self_ty(id);
    let mut impls: Vec<Impl> = Vec::new();
    // Defaults taken from a trait, by name.
    let mut defaults: HashMap<String, TraitId> = HashMap::new();
    // Names that replace a trait's default.
    let mut replaced: HashSet<String> = HashSet::new();
    for parent in parents.children().filter(|n| n.kind() == PARENT) {
        if let Some(d) = child(&parent, DELEGATE) {
            cx.not_yet(file, d.text_range(), "delegation with `by`");
            continue;
        }
        if let Some(a) = child(&parent, ARG_LIST) {
            cx.not_yet(file, a.text_range(), "a trait with fields");
            continue;
        }
        let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
        let Some(tr) = cx.resolve_trait_ref(file, &tnode, Some(id)) else { continue };
        let tname = cx.hir.traits[tr.trait_.0 as usize].name.clone();
        if impls.iter().any(|i| i.trait_ref.trait_ == tr.trait_) {
            cx.error(file, tnode.text_range(), format!("`{tname}` is listed twice"), None);
            continue;
        }
        let members: Vec<(String, FuncId, bool, bool)> = cx.hir.traits[tr.trait_.0 as usize]
            .members
            .iter()
            .map(|m| (m.name.clone(), m.func, m.required, m.getter))
            .collect();
        let mut funcs = Vec::new();
        let mut missing = Vec::new();
        for (mname, mfunc, required, getter) in members {
            let what = if getter { "property" } else { "method" };
            let imp = match own.get(&mname).copied() {
                Some(Member::Method(f)) if !getter => Some(f),
                Some(Member::Getter(f)) if getter => Some(f),
                Some(Member::Field(index)) if getter => Some(field_getter(cx, id, file, index, tnode.text_range())),
                Some(_) => {
                    cx.error(
                        file,
                        tnode.text_range(),
                        format!("`{tname}` needs `{mname}` to be a {what}, and in `{adt_name}` it is not"),
                        None,
                    );
                    funcs.push(mfunc);
                    continue;
                }
                None => None,
            };
            match imp {
                Some(f) => {
                    let marked = overrides.get(&mname);
                    if required {
                        if let Some(r) = marked {
                            cx.error(
                                file,
                                *r,
                                format!("`{mname}` is required by `{tname}`, so it is implemented, not replaced"),
                                Some("remove `override`".into()),
                            );
                        }
                    } else {
                        replaced.insert(mname.clone());
                        let is_field = matches!(own.get(&mname), Some(Member::Field(_)));
                        if marked.is_none() && !is_field {
                            let span = cx.hir.funcs[f.0 as usize].span;
                            cx.error(
                                span.file,
                                span.range,
                                format!("`{mname}` replaces the default {what} from `{tname}`"),
                                Some(format!("mark it `override`: `override {}`", if getter { "get" } else { "fun" })),
                            );
                        }
                    }
                    // A method without a written result type takes the trait's.
                    if cx.ret_state[f.0 as usize] == RetState::Infer
                        && cx.ret_state[mfunc.0 as usize] == RetState::Known
                    {
                        let s = cx.hir.impl_subst(self_ty, &tr, mfunc, f);
                        let ret = cx.hir.funcs[mfunc.0 as usize].ret;
                        cx.hir.funcs[f.0 as usize].ret = cx.hir.subst(ret, &s);
                        cx.ret_state[f.0 as usize] = RetState::Known;
                    }
                    funcs.push(f);
                }
                None if required => {
                    missing.push(mname);
                    funcs.push(mfunc);
                }
                None => {
                    if let Some(other) = defaults.get(&mname) {
                        let oname = cx.hir.traits[other.0 as usize].name.clone();
                        let (_, range) = name_of(node).unwrap();
                        cx.error(
                            file,
                            range,
                            format!("both `{oname}` and `{tname}` give `{adt_name}` a default `{mname}`"),
                            Some(format!(
                                "replace it here: `override {} {mname} ...`",
                                if getter { "get" } else { "fun" }
                            )),
                        );
                    } else {
                        defaults.insert(mname.clone(), tr.trait_);
                        names.insert(mname, if getter { Member::Getter(mfunc) } else { Member::Method(mfunc) });
                    }
                    funcs.push(mfunc);
                }
            }
        }
        if !missing.is_empty() {
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let s = if missing.len() == 1 { "" } else { "s" };
            cx.error(
                file,
                tnode.text_range(),
                format!("`{adt_name}` does not implement the member{s} {list} that `{tname}` requires"),
                None,
            );
        }
        impls.push(Impl { trait_ref: tr, funcs });
    }
    for (name, range) in overrides {
        if !replaced.contains(name) && !impls.iter().any(|i| implements_member(cx, i, name)) {
            nothing_to_override(cx, file, id, name, *range);
        }
    }
    impls
}

fn implements_member(cx: &Cx, imp: &Impl, name: &str) -> bool {
    cx.hir.traits[imp.trait_ref.trait_.0 as usize].members.iter().any(|m| m.name == name)
}

fn nothing_to_override(cx: &mut Cx, file: usize, id: AdtId, name: &str, range: TextRange) {
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    cx.error(
        file,
        range,
        format!("`{name}` is marked `override`, and no trait of `{adt_name}` gives it a default"),
        Some("remove `override`".into()),
    );
}

/// A property that reads the field `index`, implementing a trait's
/// property.
fn field_getter(cx: &mut Cx, adt: AdtId, file: usize, index: usize, range: TextRange) -> FuncId {
    let f = &cx.hir.adts[adt.0 as usize].fields[index];
    let (name, ty) = (f.name.clone(), f.ty);
    let def = FuncDef {
        name: format!("{}.{name}", cx.hir.adts[adt.0 as usize].name),
        kind: FuncKind::Method { adt, mutates: false },
        params: Vec::new(),
        ret: ty,
        body: None,
        span: Span { file, range },
        generics: cx.scope.clone(),
    };
    let state = if ty == Ty::Error { RetState::Infer } else { RetState::Known };
    cx.add_func(def, Source::FieldGetter { file, adt, index }, state)
}

fn is_taken(
    cx: &mut Cx,
    file: usize,
    names: &HashMap<String, Member>,
    name: &str,
    range: TextRange,
    adt: &str,
) -> bool {
    if names.contains_key(name) {
        cx.error(file, range, format!("`{name}` is declared twice in `{adt}`"), None);
        return true;
    }
    false
}

/// A value is stored inline, so it cannot contain itself.
fn check_value_cycles(cx: &mut Cx, adts: &[AdtSyntax]) {
    fn visit(cx: &Cx, id: AdtId, target: AdtId, seen: &mut Vec<AdtId>) -> bool {
        let def = &cx.hir.adts[id.0 as usize];
        for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields)) {
            if let Ty::Adt(inner) = f.ty {
                if !cx.hir.adts[inner.0 as usize].kind.is_value() {
                    continue;
                }
                if inner == target {
                    return true;
                }
                if !seen.contains(&inner) {
                    seen.push(inner);
                    if visit(cx, inner, target, seen) {
                        return true;
                    }
                }
            }
        }
        false
    }
    for adt in adts {
        let kind = cx.hir.adts[adt.id.0 as usize].kind;
        if !kind.is_value() {
            continue;
        }
        if visit(cx, adt.id, adt.id, &mut Vec::new()) {
            let name = cx.hir.adts[adt.id.0 as usize].name.clone();
            let (_, range) = name_of(&adt.node).unwrap();
            if kind == AdtKind::Enum {
                cx.not_yet(adt.file, range, "a recursive enum");
            } else {
                cx.error(
                    adt.file,
                    range,
                    format!("the value `{name}` contains itself, so it would have no size"),
                    Some("a value is stored inline; hold the inner one in a class, a `Box` or a collection".into()),
                );
            }
            // Break the cycle so later passes terminate.
            let def = &mut cx.hir.adts[adt.id.0 as usize];
            for f in def.fields.iter_mut().chain(def.variants.iter_mut().flat_map(|v| v.fields.iter_mut())) {
                if matches!(f.ty, Ty::Adt(_)) {
                    f.ty = Ty::Error;
                }
            }
        }
    }
}
