// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! HIR: the program after name resolution and type checking.
//!
//! Checking runs in two passes (chapter 21.3). The first collects every
//! declaration of the package and resolves the types in its signature. The
//! second checks each function body on its own against those signatures,
//! so a change inside one body never changes how another type-checks
//! (chapter 2.17). Types flow both ways inside a body: from initializers to
//! bindings, and from the expected type into literals (chapter 25.4).
//!
//! The checks are written as plain functions over the package today; they
//! become cached queries when the language server needs incremental
//! re-checking (Phase 2), without changing their shape.

mod check;
mod collect;
mod effects;
mod exhaust;
pub mod incremental;
mod init_cycles;
mod packages;
pub mod testing;
pub mod ty;

use dovy_syntax::Parse;
pub use dovy_syntax::{TextRange, TextSize};
pub use ty::{AdtId, FloatTy, IntTy, ParamId, Ty, TyDisplay, TyId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FuncId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExprId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PatId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TraitId(pub u32);

/// A problem in the program, pointing into one of the package's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: usize,
    pub range: TextRange,
    pub message: String,
    pub help: Option<String>,
}

/// A source location, for failure messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub file: usize,
    pub range: TextRange,
}

/// The checked package.
#[derive(Debug, Default, Clone)]
pub struct Hir {
    pub adts: Vec<AdtDef>,
    pub traits: Vec<TraitDef>,
    pub funcs: Vec<FuncDef>,
    /// `fun main`.
    pub entry: Option<FuncId>,
    /// The types built from other types.
    pub tys: TyTable,
    /// The built-in `Result<T, E>`.
    pub result: Option<AdtId>,
    /// `List<T>` from the prelude, whose storage the compiler provides.
    pub list: Option<AdtId>,
    /// `Map<K, V>` from the prelude, which map literals build.
    pub map: Option<AdtId>,
    /// `Set<T>` from the prelude.
    pub set: Option<AdtId>,
    /// `Task<T>`, which `async` makes, and `Duration`, which duration
    /// literals make.
    pub task: Option<AdtId>,
    pub duration: Option<AdtId>,
    /// The prelude's `Failure`, whose instances the runtime makes.
    pub failure: Option<AdtId>,
    /// The index of the prelude among the files.
    pub prelude_file: usize,
    /// The prelude's `Eq` and `Hash`, which values, enums, strings and
    /// the other built-in types get generated (chapter 4.8).
    pub eq_trait: Option<TraitId>,
    pub hash_trait: Option<TraitId>,
    /// The prelude's `Closeable`, which `use` and the last release close
    /// (chapters 9.7 and 10.12).
    pub closeable: Option<TraitId>,
    /// The type parameters of every generic declaration, by [`ParamId`].
    pub params: Vec<GenericParam>,
    /// Methods marked `@ParksLocked`: they may park holding their object's
    /// lock, by the author's choice (chapter 11.6).
    pub parks_locked: Vec<FuncId>,
    /// Warnings, such as unused imports: they do not stop the build.
    pub warnings: Vec<Diagnostic>,
    /// The package of each file, by its dotted path (`""` for the root and
    /// the prelude), which symbols include (chapter 12.1).
    pub file_packages: Vec<String>,
    /// In a test view: each `test` block's function, with its name
    /// (chapter 19.1).
    pub tests: Vec<(FuncId, String)>,
}

impl Hir {
    /// The name of a test block's function: `test "deposit"`.
    pub fn test_name(&self, f: FuncId) -> Option<&str> {
        self.tests.iter().find(|(id, _)| *id == f).map(|(_, n)| n.as_str())
    }
}

/// The types built from other types, each made once and named by a
/// [`TyId`]. Ids never change, so a copy of the table taken after checking
/// (by code generation, which makes instances of generic types) agrees with
/// the types in the checked program.
#[derive(Debug, Default, Clone)]
pub struct TyTable {
    pub types: Vec<TyData>,
    ids: std::collections::HashMap<TyData, TyId>,
}

impl TyTable {
    fn intern(&mut self, data: TyData) -> TyId {
        if let Some(id) = self.ids.get(&data) {
            return *id;
        }
        let id = TyId(self.types.len() as u32);
        self.types.push(data.clone());
        self.ids.insert(data, id);
        id
    }

    /// `T?`, made once per `T`.
    pub fn nullable(&mut self, inner: Ty) -> Ty {
        if matches!(inner, Ty::Error | Ty::Never) {
            return inner;
        }
        Ty::Nullable(self.intern(TyData::Nullable(inner)))
    }

    /// A generic type applied to arguments.
    pub fn app(&mut self, adt: AdtId, args: Vec<Ty>) -> Ty {
        if args.is_empty() {
            return Ty::Adt(adt);
        }
        Ty::App(self.intern(TyData::App(adt, args)))
    }

    /// `T` of `T?`.
    pub fn inner(&self, ty: Ty) -> Option<Ty> {
        match ty {
            Ty::Nullable(id) => match &self.types[id.0 as usize] {
                TyData::Nullable(t) => Some(*t),
                _ => None,
            },
            _ => None,
        }
    }

    /// The declared type and its arguments, for a `value`, `class` or
    /// `enum` type.
    pub fn adt_of(&self, ty: Ty) -> Option<(AdtId, &[Ty])> {
        match ty {
            Ty::Adt(id) => Some((id, &[])),
            Ty::App(id) => match &self.types[id.0 as usize] {
                TyData::App(adt, args) => Some((*adt, args)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A trait used as a type.
    pub fn dyn_(&mut self, tr: TraitRef) -> Ty {
        Ty::Dyn(self.intern(TyData::Dyn(tr)))
    }

    /// The trait of a trait type.
    pub fn dyn_of(&self, ty: Ty) -> Option<&TraitRef> {
        match ty {
            Ty::Dyn(id) => match &self.types[id.0 as usize] {
                TyData::Dyn(tr) => Some(tr),
                _ => None,
            },
            _ => None,
        }
    }

    /// A function type.
    pub fn fn_(&mut self, params: Vec<Ty>, ret: Ty) -> Ty {
        Ty::Fn(self.intern(TyData::Fn(params, ret)))
    }

    /// The parameters and result of a function type.
    pub fn fn_of(&self, ty: Ty) -> Option<(&[Ty], Ty)> {
        match ty {
            Ty::Fn(id) => match &self.types[id.0 as usize] {
                TyData::Fn(params, ret) => Some((params, *ret)),
                _ => None,
            },
            _ => None,
        }
    }

    /// `ty` with the parameters in `subst` replaced.
    pub fn subst(&mut self, ty: Ty, subst: &Subst) -> Ty {
        if subst.is_empty() {
            return ty;
        }
        match ty {
            Ty::Param(p) => subst.iter().find(|(q, _)| *q == p).map_or(ty, |(_, t)| *t),
            Ty::Nullable(_) => {
                let inner = self.inner(ty).unwrap();
                let t = self.subst(inner, subst);
                self.nullable(t)
            }
            Ty::App(id) => {
                let TyData::App(adt, args) = self.types[id.0 as usize].clone() else { unreachable!() };
                let args = args.into_iter().map(|a| self.subst(a, subst)).collect();
                self.app(adt, args)
            }
            Ty::Dyn(_) => {
                let tr = self.dyn_of(ty).unwrap().clone();
                let args = tr.args.iter().map(|a| self.subst(*a, subst)).collect();
                self.dyn_(TraitRef { trait_: tr.trait_, args })
            }
            Ty::Fn(_) => {
                let (params, ret) = self.fn_of(ty).unwrap();
                let (params, ret) = (params.to_vec(), ret);
                let params = params.into_iter().map(|p| self.subst(p, subst)).collect();
                let ret = self.subst(ret, subst);
                self.fn_(params, ret)
            }
            _ => ty,
        }
    }

    /// Whether `ty` mentions a type parameter.
    pub fn has_params(&self, ty: Ty) -> bool {
        match ty {
            Ty::Param(_) => true,
            Ty::Nullable(_) => self.has_params(self.inner(ty).unwrap()),
            Ty::App(_) => self.adt_of(ty).unwrap().1.iter().any(|a| self.has_params(*a)),
            Ty::Dyn(_) => self.dyn_of(ty).unwrap().args.iter().any(|a| self.has_params(*a)),
            Ty::Fn(_) => {
                let (params, ret) = self.fn_of(ty).unwrap();
                params.iter().any(|p| self.has_params(*p)) || self.has_params(ret)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TyData {
    Nullable(Ty),
    App(AdtId, Vec<Ty>),
    Dyn(TraitRef),
    Fn(Vec<Ty>, Ty),
}

#[derive(Debug, Clone)]
pub struct GenericParam {
    pub name: String,
    /// The traits a type standing for it implements: `T: Shape`.
    pub bounds: Vec<TraitRef>,
    /// The type it stands for when left out: `E = Error`.
    pub default: Option<Ty>,
}

/// A trait with its type arguments: `Shape`, `Repository<User, Int>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TraitRef {
    pub trait_: TraitId,
    pub args: Vec<Ty>,
}

#[derive(Debug, Clone)]
pub struct TraitDef {
    pub name: String,
    pub generics: Vec<ParamId>,
    /// `Self`: the implementing type, inside the trait.
    pub self_param: ParamId,
    pub members: Vec<TraitMember>,
}

#[derive(Debug, Clone)]
pub struct TraitMember {
    pub name: String,
    /// The declaration: without a body when `required`.
    pub func: FuncId,
    pub required: bool,
    /// A property (`get name: String`) rather than a method.
    pub getter: bool,
}

/// A type's implementation of a trait.
#[derive(Debug, Clone)]
pub struct Impl {
    pub trait_ref: TraitRef,
    /// Per member of the trait, the function that implements it for this
    /// type: its own method, a property made from a field, or the trait's
    /// default.
    pub funcs: Vec<FuncId>,
}

/// The types that stand for type parameters, in an instance.
pub type Subst = [(ParamId, Ty)];

impl Hir {
    /// Whether values of `ty` can be used from two fibers at once without
    /// a data race (chapter 11.5).
    pub fn shareable(&self, ty: Ty) -> bool {
        self.shareable_with(&mut self.tys.clone(), ty)
    }

    /// As `shareable`, for a type in `tys`, a table extended from `self.tys`.
    pub fn shareable_with(&self, tys: &mut TyTable, ty: Ty) -> bool {
        self.shareable_in(tys, ty, &mut Vec::new())
    }

    fn shareable_in(&self, tys: &mut TyTable, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Nullable(_) => {
                let inner = tys.inner(ty).unwrap();
                self.shareable_in(tys, inner, seen)
            }
            Ty::Dyn(_) | Ty::Fn(_) => false,
            Ty::Adt(_) | Ty::App(_) => {
                if seen.contains(&ty) {
                    return true;
                }
                seen.push(ty);
                let (id, args) = tys.adt_of(ty).unwrap();
                let args = args.to_vec();
                let def = self.adt(id);
                if Some(id) == self.task {
                    return false;
                }
                match def.kind {
                    AdtKind::Class => def.shared,
                    // A value is copied, so it is safe when what it holds is.
                    _ => {
                        let subst: Vec<(ParamId, Ty)> =
                            def.generics.iter().copied().zip(args.iter().copied()).collect();
                        let fields: Vec<Ty> = def
                            .fields
                            .iter()
                            .chain(def.variants.iter().flat_map(|v| v.fields.iter()))
                            .map(|f| f.ty)
                            .collect();
                        args.iter().all(|a| self.shareable_in(tys, *a, seen))
                            && fields.into_iter().all(|f| {
                                let f = tys.subst(f, &subst);
                                self.shareable_in(tys, f, seen)
                            })
                    }
                }
            }
            _ => true,
        }
    }

    pub fn adt(&self, id: AdtId) -> &AdtDef {
        &self.adts[id.0 as usize]
    }

    pub fn func(&self, id: FuncId) -> &FuncDef {
        &self.funcs[id.0 as usize]
    }

    pub fn nullable(&mut self, inner: Ty) -> Ty {
        self.tys.nullable(inner)
    }

    pub fn app(&mut self, adt: AdtId, args: Vec<Ty>) -> Ty {
        self.tys.app(adt, args)
    }

    pub fn inner(&self, ty: Ty) -> Option<Ty> {
        self.tys.inner(ty)
    }

    pub fn dyn_(&mut self, tr: TraitRef) -> Ty {
        self.tys.dyn_(tr)
    }

    pub fn dyn_of(&self, ty: Ty) -> Option<&TraitRef> {
        self.tys.dyn_of(ty)
    }

    pub fn fn_(&mut self, params: Vec<Ty>, ret: Ty) -> Ty {
        self.tys.fn_(params, ret)
    }

    pub fn fn_of(&self, ty: Ty) -> Option<(&[Ty], Ty)> {
        self.tys.fn_of(ty)
    }

    /// `T` and `E` of `Result<T, E>`.
    pub fn result_of(&self, ty: Ty) -> Option<(Ty, Ty)> {
        self.result_of_in(&self.tys, ty)
    }

    /// As [`Hir::result_of`], for a type made in a copy of the table.
    pub fn result_of_in(&self, tys: &TyTable, ty: Ty) -> Option<(Ty, Ty)> {
        match tys.adt_of(ty) {
            Some((adt, args)) if Some(adt) == self.result => Some((args[0], args[1])),
            _ => None,
        }
    }

    pub fn adt_of(&self, ty: Ty) -> Option<(AdtId, &[Ty])> {
        self.tys.adt_of(ty)
    }

    pub fn subst(&mut self, ty: Ty, subst: &Subst) -> Ty {
        self.tys.subst(ty, subst)
    }

    pub fn has_params(&self, ty: Ty) -> bool {
        self.tys.has_params(ty)
    }

    /// A type as the programmer writes it.
    pub fn show(&self, ty: Ty) -> String {
        self.show_with(&self.tys, ty)
    }

    /// A type built in `tys`, a copy of this program's table that may have
    /// grown since.
    pub fn show_with(&self, tys: &TyTable, ty: Ty) -> String {
        match ty {
            Ty::Adt(id) => self.adts[id.0 as usize].name.clone(),
            Ty::Nullable(_) => {
                let inner = tys.inner(ty).unwrap();
                match inner {
                    Ty::Fn(_) => format!("({})?", self.show_with(tys, inner)),
                    _ => format!("{}?", self.show_with(tys, inner)),
                }
            }
            Ty::Fn(_) => {
                let (params, ret) = tys.fn_of(ty).unwrap();
                let params: Vec<String> = params.iter().map(|p| self.show_with(tys, *p)).collect();
                format!("({}) -> {}", params.join(", "), self.show_with(tys, ret))
            }
            Ty::App(_) => {
                let (adt, args) = tys.adt_of(ty).unwrap();
                let args: Vec<String> = args.iter().map(|a| self.show_with(tys, *a)).collect();
                format!("{}<{}>", self.adts[adt.0 as usize].name, args.join(", "))
            }
            Ty::Param(p) => self.params[p.0 as usize].name.clone(),
            Ty::Dyn(_) => {
                let tr = tys.dyn_of(ty).unwrap();
                let name = self.traits[tr.trait_.0 as usize].name.clone();
                if tr.args.is_empty() {
                    return format!("any {name}");
                }
                let args: Vec<String> = tr.args.iter().map(|a| self.show_with(tys, *a)).collect();
                format!("any {name}<{}>", args.join(", "))
            }
            _ => TyDisplay { ty, adt_names: &[] }.to_string(),
        }
    }

    /// The type of `self` inside a declaration: `Box<T>` inside `Box`.
    pub fn self_ty(&mut self, adt: AdtId) -> Ty {
        let args = self.adts[adt.0 as usize].generics.iter().map(|p| Ty::Param(*p)).collect();
        self.app(adt, args)
    }

    /// The substitution that instantiates `adt`'s parameters for `ty`.
    pub fn adt_subst(&self, ty: Ty) -> Vec<(ParamId, Ty)> {
        match self.adt_of(ty) {
            Some((adt, args)) => self.adts[adt.0 as usize].generics.iter().copied().zip(args.iter().copied()).collect(),
            None => Vec::new(),
        }
    }

    /// Whether `ty` has the generated `Eq` and `Hash`: primitives,
    /// strings, and values, enums, nullable types and lists made of such
    /// types; a type parameter bound by `Eq` or `Hash`.
    pub fn derives_eq(&mut self, ty: Ty) -> bool {
        self.derives_eq_in(ty, &mut Vec::new())
    }

    fn derives_eq_in(&mut self, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str | Ty::Unit | Ty::Error | Ty::Never => true,
            Ty::Nullable(_) => self.inner(ty).is_some_and(|t| self.derives_eq_in(t, seen)),
            Ty::Param(p) => self.params[p.0 as usize]
                .bounds
                .iter()
                .any(|b| Some(b.trait_) == self.eq_trait || Some(b.trait_) == self.hash_trait),
            Ty::Adt(_) | Ty::App(_) => {
                if seen.contains(&ty) {
                    return true;
                }
                let Some((id, args)) = self.adt_of(ty) else { return false };
                let args = args.to_vec();
                if Some(id) == self.list {
                    return self.derives_eq_in(args[0], seen);
                }
                // Their contents do not depend on insertion order, so the
                // field-by-field comparison does not apply; they get `Eq`
                // with user-written implementations.
                if Some(id) == self.map || Some(id) == self.set {
                    return false;
                }
                let def = self.adt(id);
                if def.kind == AdtKind::Class {
                    return false;
                }
                seen.push(ty);
                let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args).collect();
                let fields = def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter()));
                let tys: Vec<Ty> = fields.map(|f| f.ty).collect();
                tys.into_iter().all(|t| {
                    let t = self.tys.subst(t, &subst);
                    self.derives_eq_in(t, seen)
                })
            }
            _ => false,
        }
    }

    pub fn trait_def(&self, id: TraitId) -> &TraitDef {
        &self.traits[id.0 as usize]
    }

    /// The implementation of `trait_` by the declared type of `ty`, with its
    /// trait arguments for `ty`.
    pub fn impl_of(&mut self, ty: Ty, trait_: TraitId) -> Option<(Impl, Vec<Ty>)> {
        let (adt, _) = self.adt_of(ty)?;
        let imp = self.adts[adt.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == trait_)?.clone();
        let s = self.adt_subst(ty);
        let args = imp.trait_ref.args.iter().map(|a| self.subst(*a, &s)).collect();
        Some((imp, args))
    }

    /// The types that the trait member `member` has when `self_ty`
    /// implements `tr` with the function `imp`: the trait's parameters, its
    /// `Self`, and the member's own type parameters renamed to `imp`'s.
    pub fn impl_subst(&self, self_ty: Ty, tr: &TraitRef, member: FuncId, imp: FuncId) -> Vec<(ParamId, Ty)> {
        let t = &self.traits[tr.trait_.0 as usize];
        let mut s: Vec<(ParamId, Ty)> = t.generics.iter().copied().zip(tr.args.iter().copied()).collect();
        s.push((t.self_param, self_ty));
        let own = &self.funcs[member.0 as usize].generics[t.generics.len() + 1..];
        let outer = match self.funcs[imp.0 as usize].kind {
            FuncKind::Method { adt, .. } | FuncKind::Static { adt } => self.adts[adt.0 as usize].generics.len(),
            _ => 0,
        };
        let imp_own = self.funcs[imp.0 as usize].generics.get(outer..).unwrap_or(&[]);
        s.extend(own.iter().copied().zip(imp_own.iter().map(|p| Ty::Param(*p))));
        s
    }

    pub fn adt_names(&self) -> Vec<String> {
        self.adts.iter().map(|a| a.name.clone()).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdtKind {
    /// No identity, stored inline, copied on assignment.
    Value,
    /// Identity, on the heap, shared by reference.
    Class,
    /// An algebraic data type: one of its variants, with a tag. A value.
    Enum,
}

impl AdtKind {
    /// Stored inline and copied, as opposed to shared through a reference.
    pub fn is_value(self) -> bool {
        matches!(self, AdtKind::Value | AdtKind::Enum)
    }
}

#[derive(Debug, Clone)]
pub struct AdtDef {
    pub name: String,
    pub kind: AdtKind,
    /// Header fields, then body fields.
    pub fields: Vec<FieldDef>,
    /// The constructor: takes the header fields, runs the body field
    /// initializers and `init` blocks, and returns the instance. An enum
    /// has none.
    pub ctor: FuncId,
    /// The variants of an enum, in declaration order; the index is the tag.
    pub variants: Vec<VariantDef>,
    /// Its type parameters.
    pub generics: Vec<ParamId>,
    /// The traits it implements.
    pub impls: Vec<Impl>,
    /// A `shared class` (chapter 11.6).
    pub shared: bool,
}

#[derive(Debug, Clone)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    /// Whether its fields were declared with names (`Circle(radius: f64)`).
    pub named: bool,
}

#[derive(Debug, Clone)]
pub struct FieldDef {
    pub name: String,
    pub ty: Ty,
    /// Assignable: every field of a value (when its binding is `var`), and
    /// `var` fields of a class.
    pub mutable: bool,
    /// `weak var`: a class reference that does not keep the instance
    /// alive, and reads as null once it is gone (chapter 10.5).
    pub weak: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncKind {
    Free,
    /// A method or getter: takes `self` first. `mutates` for `mut fun` on a
    /// value, which receives its receiver by reference.
    Method {
        adt: AdtId,
        mutates: bool,
    },
    Static {
        adt: AdtId,
    },
    Ctor {
        adt: AdtId,
    },
    /// A member of a trait, called on a type that implements it: `self` is
    /// of the trait's `Self` type.
    Trait {
        trait_: TraitId,
        index: usize,
    },
    /// An extension function or property declared outside its receiver's
    /// type (chapter 3.8): takes `self` of type `recv` first, which may
    /// name the function's own type parameters.
    Extension {
        recv: Ty,
        getter: bool,
    },
}

#[derive(Debug, Clone)]
pub struct FuncDef {
    /// For diagnostics and symbols: `area`, `Point.scale`.
    pub name: String,
    pub kind: FuncKind,
    pub params: Vec<Param>,
    pub ret: Ty,
    pub body: Option<Body>,
    pub span: Span,
    /// The type parameters in scope: those of its type (for a method, a
    /// constructor or a default), then its own.
    pub generics: Vec<ParamId>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
    /// The default value: a function without parameters, called for each
    /// call that leaves this parameter out.
    pub default: Option<FuncId>,
    /// `p: inout T`: the function receives the caller's storage itself,
    /// passed as `&place` (chapter 3.4).
    pub inout: bool,
}

/// A checked function body (or default value).
#[derive(Debug, Default, Clone)]
pub struct Body {
    pub locals: Vec<LocalDef>,
    /// The parameters, in order; for methods `self` comes first.
    pub params: Vec<LocalId>,
    pub exprs: Vec<Expr>,
    pub pats: Vec<Pat>,
    pub root: Option<ExprId>,
}

impl Body {
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.0 as usize]
    }

    pub fn local(&self, id: LocalId) -> &LocalDef {
        &self.locals[id.0 as usize]
    }

    pub fn pat(&self, id: PatId) -> &Pat {
        &self.pats[id.0 as usize]
    }
}

#[derive(Debug, Clone)]
pub struct Pat {
    pub kind: PatKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatKind {
    /// `_`, and `else`.
    Wild,
    /// A name, bound to the matched value when everything else matches.
    Bind(LocalId),
    /// A literal: an integer, float, `Char`, `Bool` or string.
    Lit(Lit),
    /// `lo..hi` or `lo..<hi` on integers and characters.
    Range { lo: Lit, hi: Lit, inclusive: bool },
    /// An enum variant, with patterns for some of its fields by index.
    Variant { adt: AdtId, variant: usize, fields: Vec<(usize, PatId)> },
    /// A value taken apart: `Point(0, y)`.
    Fields { adt: AdtId, fields: Vec<(usize, PatId)> },
    /// Alternatives, which bind the same names.
    Or(Vec<PatId>),
    /// `null`, matching a nullable value that is null.
    Null,
    /// A pattern for the `T` inside a `T?` that is not null.
    Some(PatId),
}

#[derive(Debug, Clone)]
pub struct Arm {
    /// `None` in a `match` without a subject, where the guard is the
    /// condition (and `else` has neither).
    pub pat: Option<PatId>,
    pub guard: Option<ExprId>,
    pub body: ExprId,
}

#[derive(Debug, Clone)]
pub struct LocalDef {
    pub name: String,
    pub ty: Ty,
    pub mutable: bool,
    /// `self` of a method: refers to the receiver.
    pub is_self: bool,
    /// A `var` that a lambda captures: it lives in a heap cell shared by
    /// the scope and the lambdas (chapter 3.7).
    pub boxed: bool,
    /// An `inout` parameter: it refers to the caller's storage.
    pub inout: bool,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Int(i128),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    Unit,
    Null,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    BitNot,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `===`: the same class instance.
    Identical,
    /// `!==`
    NotIdentical,
}

impl BinOp {
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::Identical
                | BinOp::NotIdentical
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logic {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    /// `print(x)`: `x` shown, then a line break.
    Print,
    /// `fail(message)`.
    Fail,
    /// `require(condition, message)`: the message is evaluated only on failure.
    Require,
    /// `assert condition, message`: as `require`.
    Assert,
    /// `f64(x)`, `u8(n)`: a numeric conversion that fails if it loses the value.
    Convert,
    /// `s.byteCount`
    ByteCount,
    /// `s.count`: the number of characters.
    CharCount,
    /// `intrinsic()`, the body of a prelude function the compiler
    /// provides.
    Intrinsic,
    /// `waitUntil { condition }` in a method of a `shared class`: the
    /// arguments are `self` and the condition.
    WaitUntil,
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Text(String),
    Expr(ExprId),
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Lit(Lit),
    Local(LocalId),
    /// `{ params -> body }`: its own locals are `locals.0..locals.1`; the
    /// enclosing function's locals it uses are `captures`.
    Lambda {
        params: Vec<LocalId>,
        body: ExprId,
        captures: Vec<LocalId>,
        locals: (u32, u32),
    },
    /// `async { ... }`: the lambda the new fiber runs; a `Task<T>`.
    Async(ExprId),
    /// `await task`.
    Await(ExprId),
    /// Calling a value of a function type.
    CallValue {
        callee: ExprId,
        args: Vec<ExprId>,
    },
    /// A field of a value or class instance.
    Field {
        base: ExprId,
        index: usize,
    },
    /// A call. `args` are in the order written, with the parameter each
    /// fills; parameters not given use their defaults, evaluated after the
    /// written arguments in parameter order (chapter 25.5). For a method,
    /// `receiver` is `self`.
    Call {
        func: FuncId,
        receiver: Option<ExprId>,
        args: Vec<(usize, ExprId)>,
        defaults: Vec<usize>,
        /// The types for the function's `generics`, in order.
        targs: Vec<Ty>,
    },
    /// Inside a constructor: a new instance from all its field values.
    New {
        adt: AdtId,
        fields: Vec<ExprId>,
    },
    /// An enum variant with a value for each of its fields, in the order
    /// written, with the field each fills.
    Variant {
        adt: AdtId,
        variant: usize,
        fields: Vec<(usize, ExprId)>,
    },
    /// `match`: the first arm whose pattern matches and whose guard holds.
    /// Checked to be exhaustive.
    Match {
        scrutinee: Option<ExprId>,
        arms: Vec<Arm>,
    },
    Builtin(Builtin, Vec<ExprId>),
    /// A `T` used where a `T?` is expected.
    Lift(ExprId),
    /// A value used where a trait type it implements is expected: boxed,
    /// with its method table.
    ToDyn(ExprId),
    /// A `T?` known to hold a `T` here, read as the `T` (after narrowing).
    NonNull(ExprId),
    /// `x == null`, or `x != null` when `negated`.
    IsNull {
        value: ExprId,
        negated: bool,
    },
    /// `value?`: the `T` in a `T?` or a `Result<T, E>`; when it is null or
    /// an `Err`, the function returns null or that `Err`.
    Try(ExprId),
    /// `value ?? default`: the `T` in `value` (a `T?`, or the `Ok` of a
    /// `Result<T, E>`), or `default` when it is null or an `Err`. When the
    /// expression's type is `T?`, `value` is used whole.
    Elvis {
        value: ExprId,
        default: ExprId,
    },
    /// `base?.member`: null when `base` is null; otherwise `tmp` holds the
    /// `T` inside and `access` is evaluated (and lifted, unless it is
    /// already nullable or `Unit`).
    SafeAccess {
        base: ExprId,
        tmp: LocalId,
        access: ExprId,
    },
    Unary(UnOp, ExprId),
    /// Arithmetic, bitwise and comparison on numbers, `Bool` and `Char`;
    /// `+`, `==` and the comparisons also on strings.
    Binary(BinOp, ExprId, ExprId),
    Logic(Logic, ExprId, ExprId),
    Block {
        stmts: Vec<Stmt>,
        tail: Option<ExprId>,
    },
    If {
        cond: ExprId,
        then: ExprId,
        els: Option<ExprId>,
    },
    While {
        cond: ExprId,
        body: ExprId,
    },
    /// `for x in list`: the list as it was when the loop started.
    ForEach {
        var: LocalId,
        list: ExprId,
        body: ExprId,
    },
    /// `[a, b, c]`: a new `List`.
    ListLit(Vec<ExprId>),
    /// `for i in start..end` (or `..<`) over integers.
    ForRange {
        var: LocalId,
        start: ExprId,
        end: ExprId,
        inclusive: bool,
        body: ExprId,
    },
    Return(Option<ExprId>),
    Break,
    Continue,
    Interp(Vec<InterpPart>),
    Error,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        local: LocalId,
        init: Option<ExprId>,
    },
    Expr(ExprId),
    /// `use local = init`: `close` (the call `local.close()`) runs when the
    /// block ends, on every path, before its variables are released.
    Use {
        local: LocalId,
        init: ExprId,
        close: ExprId,
    },
    /// `target = value`; the target is a `Local` or `Field` expression.
    Assign {
        target: ExprId,
        value: ExprId,
    },
    /// `target op= value`.
    CompoundAssign {
        target: ExprId,
        op: BinOp,
        value: ExprId,
    },
}

/// Check a package: every file of one directory.
/// Declarations every package sees, such as the `Error` trait. The
/// package checker adds it after the package's own files.
pub const PRELUDE: &str = include_str!("prelude.dovy");

/// Check a package. Its files are followed by the prelude, which has the
/// index `files.len()` in spans.
pub fn check_package(files: &[Parse]) -> (Hir, Vec<Diagnostic>) {
    check_project(files, &vec![""; files.len()])
}

/// Check a project: `files` with the package of each, its dotted path
/// under `src/` (`orders`, `storage.postgres`, and `""` for the root,
/// whose `fun main` the program starts at). The prelude follows them.
pub fn check_project(files: &[Parse], packages: &[&str]) -> (Hir, Vec<Diagnostic>) {
    check_with_dependencies(files, packages, &[], &[])
}

/// A project in a build with dependencies (chapter 12.4): its packages'
/// names start with `prefix` (`""` for the root project, else the name the
/// graph gives the dependency), and `deps` maps each key it imports a
/// dependency by to that dependency's prefix.
#[derive(Debug, Clone, Default)]
pub struct ProjectScope {
    pub prefix: String,
    pub deps: Vec<(String, String)>,
}

/// Check a project with its dependencies: `packages` gives each file's
/// full package name, `file_scope` its project in `scopes`. Import paths
/// are read relative to the file's project.
pub fn check_with_dependencies(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
) -> (Hir, Vec<Diagnostic>) {
    check_view(files, packages, file_scope, scopes, None)
}

/// [`check_with_dependencies`], as the test view when `tests` is given
/// (chapter 19.2): test blocks are compiled, and test code sees every
/// declaration of its project. Without it, test blocks are skipped.
pub fn check_view(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    tests: Option<&testing::TestView>,
) -> (Hir, Vec<Diagnostic>) {
    let mut all = files.to_vec();
    all.push(dovy_syntax::parse(PRELUDE));
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests };
    let (hir, diags, _) = check_parses(&all, &layout, TyTable::default(), incremental::Incr::default());
    (hir, diags)
}

/// Where each file of a check belongs: its package, and its project.
pub(crate) struct Layout<'a> {
    pub packages: &'a [&'a str],
    pub file_scope: &'a [usize],
    pub scopes: &'a [ProjectScope],
    pub tests: Option<&'a testing::TestView>,
}

/// Check the package's files followed by the prelude, interning types in
/// `tys`, with `incr` saying which bodies may be reused.
pub(crate) fn check_parses(
    all: &[Parse],
    layout: &Layout<'_>,
    tys: TyTable,
    incr: incremental::Incr,
) -> (Hir, Vec<Diagnostic>, incremental::Incr) {
    let mut cx = collect::collect_with(all, layout, tys);
    cx.incr = incr;
    check::check_bodies(&mut cx);
    let mut diags = std::mem::take(&mut cx.diags);
    if cx.hir.entry.is_none() && diags.is_empty() {
        diags.push(Diagnostic {
            file: 0,
            range: TextRange::empty(0.into()),
            message: "this program has no `fun main`".into(),
            help: Some("a program starts at `fun main() { ... }` in `src/main.dovy`".into()),
        });
    }
    if diags.is_empty() {
        diags.extend(unreported_error(&cx.hir));
    }
    if diags.is_empty() {
        init_cycles::check(&cx, &mut diags);
    }
    // The proofs about object locks need every body checked (chapter 11.6).
    if diags.is_empty() {
        effects::check(&cx.hir, &mut diags);
    }
    diags.sort_by_key(|d| (d.file, d.range.start()));
    cx.hir.warnings = packages::unused_imports(&cx);
    cx.hir.file_packages = cx.pkgs.file_pkg.iter().map(|p| cx.pkgs.names[*p].clone()).collect();
    if let Some(last) = cx.hir.file_packages.last_mut() {
        last.clear();
    }
    let incr = std::mem::take(&mut cx.incr);
    (cx.hir, diags, incr)
}

/// A checker that gives up on an expression reports why. If one gave up
/// silently, the program would reach lowering with a hole in it: report it
/// here as a compiler bug at the place it happened, instead of crashing.
fn unreported_error(hir: &Hir) -> Option<Diagnostic> {
    let bug = |span: Span| Diagnostic {
        file: span.file,
        range: span.range,
        message: "internal compiler error: this was rejected without a reason".into(),
        help: Some("this is a bug in the compiler; please report it with this program".into()),
    };
    for f in &hir.funcs {
        let Some(body) = &f.body else { continue };
        if f.ret == Ty::Error {
            return Some(bug(f.span));
        }
        if let Some(e) = body.exprs.iter().find(|e| e.ty == Ty::Error || matches!(e.kind, ExprKind::Error)) {
            return Some(bug(e.span));
        }
        if body.locals.iter().any(|l| l.ty == Ty::Error) {
            return Some(bug(f.span));
        }
    }
    None
}

#[cfg(test)]
mod tests;
