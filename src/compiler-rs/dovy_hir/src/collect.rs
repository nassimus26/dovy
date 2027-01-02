// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The first pass: every declaration of the package and its signature.

use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::{self, *};
use dovy_syntax::ast::{AstNode, FunDecl};
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, SyntaxToken, TextRange};

use crate::annotations;
use crate::contracts::fields::{Unread, UnreadCond};
use crate::within::Within;
use crate::{
    AdtDef, AdtId, AdtKind, Diagnostic, FieldDef, FuncDef, FuncId, FuncKind, GenericParam, Hir, Impl, Param, ParamId,
    Span, TraitDef, TraitId, TraitMember, TraitRef, Ty, VariantDef,
};
use crate::{Annotated, BinOp, Operator, Target, UnOp};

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
    /// An `annotation` (chapter 13.3).
    Annotation(crate::AnnId),
    /// A type alias (chapter 2.12), by its index in [`Cx::aliases`].
    Alias(usize),
    /// A `fact` (chapter 13.6), by its index in [`Hir::named_facts`].
    Fact(u32),
}

/// `type Name<T> = Type` (chapter 2.12): another name for a type.
pub(crate) struct Alias {
    pub name: String,
    pub file: usize,
    pub node: SyntaxNode,
    pub generics: Vec<ParamId>,
    /// The type named, once resolved.
    pub ty: Option<Ty>,
    /// Being resolved: met again, the alias names itself.
    pub busy: bool,
    /// Its condition (32.2), among [`Hir::conds`].
    pub cond: Option<u32>,
    /// The conditions of the parts of the type named.
    pub parts: Within,
}

/// A name inside a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Member {
    Field(usize),
    Method(FuncId),
    Getter(FuncId),
    Static(FuncId),
    /// `static get`: read on the type, `Level.all`.
    StaticGetter(FuncId),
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
    /// The initializer of a `lazy let` (chapter 3.1), run once by its
    /// getter.
    Lazy {
        file: usize,
        node: SyntaxNode,
    },
    /// The getter of a `lazy let`, which every use calls: the value of
    /// `init`, computed on the first call (chapter 3.1).
    LazyGetter {
        file: usize,
        node: SyntaxNode,
        init: FuncId,
    },
    /// The `main` of a script (chapter 18.7): `node` is its generated
    /// declaration, and `stmts` the statements at the top of the file,
    /// which are its body.
    Script {
        file: usize,
        node: SyntaxNode,
        stmts: Vec<SyntaxNode>,
    },
    /// The constructor of the type declared by `node`.
    Ctor {
        file: usize,
        node: SyntaxNode,
    },
    /// The part of a subclass's constructor that a superclass declared by
    /// `node` runs: its fields, in a value (chapter 5.6).
    ParentInit {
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
    /// A member the compiler writes, such as a generated `show()`: `node`
    /// is parsed from generated text, and its positions become `at`.
    Generated {
        file: usize,
        node: SyntaxNode,
        at: TextRange,
    },
    /// A member a trait's field gives the trait (chapter 5.3): its
    /// getter, or its hidden setter `name$set`; both are required, and
    /// each implementing type provides them from its own field.
    TraitField {
        file: usize,
        node: SyntaxNode,
    },
    /// The function computing a trait's fields from its header arguments
    /// (chapter 5.3); `node` is the trait's declaration.
    TraitInit {
        file: usize,
        node: SyntaxNode,
        trait_: TraitId,
    },
    /// The hidden setter of a field implementing a trait's field.
    FieldSetter {
        file: usize,
        adt: AdtId,
        index: usize,
    },
    /// A property made from a field, implementing a trait's property.
    FieldGetter {
        file: usize,
        adt: AdtId,
        index: usize,
    },
    /// `set name(v) { ... }` (chapter 4.4): `node` is the `SETTER`;
    /// `guard` the field it guards, when `name` is a stored field.
    Setter {
        file: usize,
        node: SyntaxNode,
        guard: Option<usize>,
    },
    /// The getter of `lazy let name = ...` in a class (chapter 4.1):
    /// `node` is the `BODY_FIELD`, `field` the hidden field holding the
    /// value once computed (an empty or one-element list).
    LazyField {
        file: usize,
        node: SyntaxNode,
        field: usize,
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
    /// [`crate::ProjectScope::unproved`] of the project checked, and what
    /// was not proved, with the function it is in, when it is asked for.
    pub unproved_lint: Option<bool>,
    pub unproved: Vec<(FuncId, crate::facts_report::Entry)>,
    /// The packages, their top-level names and each file's imports.
    pub pkgs: crate::packages::Packages,
    pub members: Vec<HashMap<String, Member>>,
    /// Per type, its members that are restricted ([`Vis::Private`],
    /// [`Vis::Protected`] or [`Vis::PubRead`]). Members absent are as
    /// visible as their type.
    pub member_vis: Vec<HashMap<String, Vis>>,
    /// Per type, the members it inherits, with the class that declares
    /// each: visibility is judged from there (chapter 6).
    pub member_owner: Vec<HashMap<String, AdtId>>,
    /// Each type's declaration as written, and its file; a type the
    /// compiler makes has none.
    pub adt_nodes: HashMap<AdtId, (usize, SyntaxNode)>,
    /// Each class's entry in its parent list naming its superclass.
    pub superclasses: HashMap<AdtId, (SyntaxNode, AdtId)>,
    /// Each type implementing a trait with fields: the entry of its parent
    /// list naming the trait, with the trait as written (chapter 5.3).
    pub trait_states: HashMap<AdtId, (SyntaxNode, TraitRef)>,
    /// The visibility written on each field of a trait.
    pub trait_field_vis: HashMap<(TraitId, String), Vis>,
    /// The package of each type, by [`AdtId`]: `internal` members are seen
    /// only inside it.
    pub adt_pkg: Vec<usize>,
    /// Types declared `pub(read)`: only the type itself constructs them or
    /// changes their fields.
    pub read_only: std::collections::HashSet<AdtId>,
    /// The type being resolved follows `any`, so a trait name is allowed.
    after_any: bool,
    /// Fields of `shared class`es checked by [`shared_fields`]: the class,
    /// the field's index, and where it is declared.
    pub late_shared: Vec<(AdtId, usize, usize, TextRange)>,
    pub sources: Vec<Source>,
    /// Whether functions are written as private ones, of those asked about,
    /// with the declaration that was read.
    pub private: std::cell::RefCell<HashMap<FuncId, (SyntaxNode, bool)>>,
    pub ret_state: Vec<RetState>,
    pub checked: Vec<Progress>,
    /// The type parameters whose names are in scope.
    pub scope: Vec<ParamId>,
    /// The type aliases, by [`Item::Alias`].
    pub aliases: Vec<Alias>,
    /// The types declared inside a type (chapter 4.6), by the outer type
    /// and the short name.
    pub nested: HashMap<(AdtId, String), AdtId>,
    /// Each nested type's outer type, and whether it is `pub` (seen where
    /// the outer type is) rather than private to the outer type.
    pub nested_in: HashMap<AdtId, (AdtId, bool)>,
    /// The types declared inside a trait (chapter 5.2), by the trait and
    /// the short name.
    pub trait_nested: HashMap<(TraitId, String), AdtId>,
    /// Each type declared inside a trait: the trait, and whether it is
    /// `pub` rather than private to the trait.
    pub trait_nested_in: HashMap<AdtId, (TraitId, bool)>,
    /// The trait whose members are being read or checked, whose nested
    /// types are named by their short name there (chapter 5.2).
    pub in_trait: Option<TraitId>,
    /// The traits declared inside a type (chapter 4.6), by the outer type
    /// and the short name.
    pub nested_traits: HashMap<(AdtId, String), TraitId>,
    /// Each trait declared inside a type: that type, and whether the
    /// trait is `pub` rather than private to it.
    pub trait_outer: HashMap<TraitId, (AdtId, bool)>,
    /// The `static const`s and `static lazy let`s of a trait (chapter
    /// 5.2), by the trait and the short name: the getter, and whether it
    /// is seen outside the trait (read as `Trait.NAME`) rather than
    /// private to the trait's own members.
    pub trait_statics: HashMap<(TraitId, String), (FuncId, bool)>,
    /// Bounds written on type parameters, resolved once every trait and
    /// type is known: the parameter, its file, the `BOUND` node and the
    /// type parameters in scope there.
    pending_bounds: Vec<(ParamId, usize, SyntaxNode, Vec<ParamId>)>,
    /// Defaults written on type parameters (`Rhs = Self`), resolved when
    /// first needed: the file, the type and the type parameters in scope.
    pending_defaults: HashMap<ParamId, (usize, SyntaxNode, Vec<ParamId>)>,
    /// Defaults being resolved, to catch one that needs itself.
    resolving_defaults: Vec<(ParamId, usize, TextRange)>,
    /// The type `Self` stands for in the trait being resolved, when that
    /// is a bound on a type parameter (`T: Add` means `Add<T, T>`).
    bound_self: Option<Ty>,
    /// While a function's parameter types are resolved: the type
    /// parameters each `some Trait` stands for (chapter 2.14).
    some_params: Option<Vec<ParamId>>,
    /// The written type that may name an alias with a condition (32.2):
    /// the whole type of a parameter, of a `let` or of a result.
    pub cond_at: Option<(usize, TextRange)>,
    /// The written type that may name facts (13.6), those to be read once
    /// every type has a name, and where one is named.
    pub(crate) facts_at: Option<(usize, TextRange)>,
    pub(crate) fact_decls: Vec<(u32, usize, SyntaxNode)>,
    pub(crate) fact_uses: Vec<crate::named::Use>,
    pub(crate) fact_gives: Vec<crate::named::Gives>,
    /// The condition of the alias that type named.
    pub cond_found: Option<u32>,
    /// The aliases met in a written type whose parts may have conditions:
    /// where each is written.
    pub noted: Option<Vec<(TextRange, usize)>>,
    /// Packages already warned about `dyn` (chapter 2.15).
    pub(crate) dyn_warned: std::collections::HashSet<usize>,
    /// What `@Hidden` is written on, once a check asked (32.13).
    pub(crate) hidden: Option<crate::check::secret::Hidden>,
    /// Traits used as types, with where: checked once members are known.
    pub(crate) pending_dyn: Vec<(TraitId, usize, TextRange)>,
    /// Extension functions and properties by their short name (chapter 3.8).
    pub extensions: HashMap<String, Vec<Extension>>,
    /// The setters of each type's properties and guarded fields (chapter
    /// 4.4), by the name they set.
    pub setters: HashMap<(AdtId, String), FuncId>,
    /// Bodies that may be reused from the previous check, and the reads
    /// of the bodies being checked (chapter 21.3).
    pub incr: crate::incremental::Incr,
    /// The checks of private functions that their calls may prove (32.6).
    pub(crate) callers: crate::check::flow::callers::Callers,
    /// The clauses to read once every type has its fields, and whether
    /// each has.
    pub(crate) unread_clauses: Vec<Unread>,
    /// What each condition of [`Hir::conds`] is made of: what its alias
    /// writes after `where`, after those of the alias it names, each with
    /// its file.
    pub(crate) cond_parts: HashMap<u32, Vec<(usize, SyntaxNode)>>,
    pub(crate) unread_conds: Vec<UnreadCond>,
    /// The conditions being read for a clause that asks for them, each
    /// inside the one before.
    pub(crate) asking: Vec<u32>,
    pub(crate) fields_known: bool,
    /// The test view, when checking one (chapter 19.2).
    pub tests: Option<crate::testing::TestView>,
    /// Per file: marked `@PublicApiOnly` at its top (19.2), so even its
    /// tests see only what is visible to any other package.
    pub public_only: Vec<bool>,
    /// A test block's body is being checked: it sees every declaration of
    /// its project.
    pub in_test_body: bool,
    /// What the tests of this build turn off (`None`) or replace, by
    /// annotation (13.6).
    pub swaps: HashMap<crate::AnnId, Vec<Option<crate::AnnId>>>,
    /// While a body the compiler wrote is checked: it sees the prelude's
    /// private helpers, such as `__programArgs`.
    pub in_generated_body: bool,
    /// Checking code an annotation generated, or a declaration made for
    /// it: style lints such as large tuples are not the program's.
    pub in_generated_code: bool,
    /// The length of each file as written: what lies after it was
    /// generated, and draws no style lints.
    pub written: Vec<usize>,
    /// The entry points made for remote tasks (chapter 29.4): the key a
    /// task is sent under and the function that runs it.
    pub remote_tasks: Vec<(String, crate::FuncId)>,
    /// Errors of expansions a generated body asked for: they keep their
    /// own positions, rather than taking the generated body's.
    pub held_diags: Vec<crate::Diagnostic>,
    /// The variables of the `comptime for` loops being unrolled that a
    /// type can name (chapter 13.5): each with the type it stands for, and
    /// whether it is a field (named as `f.type`) or a type (named as `a`).
    pub meta_types: Vec<(String, Ty, bool)>,
    /// The functions generated for `wire<T>()` (chapter 24.4).
    pub wires: Vec<crate::inject::Wire>,
    /// Each `__test_K`, which only the runner names.
    pub test_items: HashMap<String, Item>,
    /// The annotations each composed annotation stands for.
    pub composed: HashMap<crate::AnnId, annotations::Composed>,
    /// The composed annotation that makes each layer of a field's place.
    pub layers: HashMap<(AdtId, usize, u32), crate::AnnId>,
    /// The functions with constraints on their parameters or result, and
    /// the methods of a trait whose constraints each implementation has.
    pub signatures: std::collections::BTreeMap<FuncId, crate::signatures::Signature>,
    pub inherited_signatures: HashMap<FuncId, Vec<FuncId>>,
    /// The formats of `@Derive(Binary)` and the like, to check (24.2).
    pub derived_formats: Vec<crate::formats::Derived>,
    /// Declarations with annotations, read by `annotations::resolve`.
    pub pending_annotations: Vec<crate::annotations::Pending>,
    /// Where each type with `@Layout` or `@Align` is named, for messages.
    pub adt_spans: HashMap<AdtId, (usize, TextRange)>,
    /// Where the name of each trait is, by its number.
    pub trait_spans: Vec<Span>,
    /// Each `@Builder` type: the builder, the type it builds, and the
    /// position of the latter's name.
    pub builders: Vec<(AdtId, AdtId, TextRange)>,
    /// The hidden class of each trait a lambda can implement (5.3).
    pub lambda_impls: HashMap<TraitId, AdtId>,
    /// Every such class, kept when its trait's types do not resolve.
    pub lambda_classes: Vec<AdtId>,
    /// Whether the members of a generated type are being declared: it
    /// repeats the types of the fields of the type that asked for it, and
    /// a condition where none is kept says nothing there (32.2).
    pub repeats_types: bool,
    /// The columns declared for each `@Soa` type, as `builders`.
    pub soas: Vec<(AdtId, AdtId, TextRange)>,
    /// The handle type each `@View` function `F` declares, also named `F`
    /// (chapter 30.2): by package and name until the function is declared,
    /// then by the function, which holds the name in value positions.
    pub view_types: HashMap<(usize, String), AdtId>,
    /// Where the `@View` function that asked for a handle type writes its
    /// name, by the handle type: its members take that place.
    pub view_ats: HashMap<AdtId, TextRange>,
    pub func_views: HashMap<FuncId, AdtId>,
    /// Functions of generated declarations, with the position their code
    /// takes.
    pub synthetic: HashMap<FuncId, TextRange>,
    /// The bodies written around the functions that annotations wrap.
    pub wrap_bodies: std::collections::HashSet<FuncId>,
    /// The members an annotation's `quote` made (13.9): the annotation's
    /// file and, for each byte of the member's text, where it is written
    /// there. Their code takes those positions, for a debugger.
    pub quoted_at: HashMap<FuncId, (usize, Vec<u32>)>,
    /// The members the compiler wrote as Dovy text for a type of the
    /// program (`@Data`, `@Builder`, `@Derive`): what to add to a position
    /// of their code to have its place in [`crate::Hir::generated_file`].
    pub gen_place: HashMap<FuncId, i64>,
    /// The same for the members of a generated type, by type.
    pub gen_types: HashMap<AdtId, i64>,
    /// Where the members of a generated type start in such a build: the
    /// annotation that asked for the type.
    pub gen_entries: HashMap<AdtId, TextRange>,
    /// The number of the generated file: the count of the files checked.
    pub gen_file: usize,
    /// Compile-time reflection (chapter 13.5): the generic functions
    /// expanded for each type they are called with, their expansions, and
    /// the type arguments of the expansion being checked.
    pub reflect: crate::reflect::Reflect,
    /// The fields with a constraint (24.1), found when first asked for.
    pub constrained: crate::check::Constrained,
    /// `extend Type : Trait { ... }` blocks of declared types, joined to the
    /// type once its own members are known (4.7).
    pub trait_extends: Vec<(usize, SyntaxNode, AdtId)>,
    /// The members a `@Repository` trait gets from the `Crud` it extends
    /// (24.6), by file and trait name.
    pub inherited: crate::web::Inherited,
    /// Operator traits implemented for built-in types in `extend` blocks,
    /// `extend f64 : Mul<V, V>` (4.9): the receiver, the trait, the method,
    /// and the block's type parameters.
    pub primitive_impls: Vec<(Ty, crate::TraitRef, FuncId, Vec<ParamId>)>,
    /// The methods of `extend` blocks of built-in types that implement a
    /// member of one of their traits, by file and range.
    pub builtin_written: std::collections::HashSet<(usize, TextRange)>,
    /// Their blocks, read once the traits' members are known.
    pub builtin_extends: Vec<(usize, SyntaxNode, Ty, Vec<ParamId>)>,
    /// Annotations whose `apply` wraps a function or registers it (13.6).
    pub applies: Vec<crate::wrap::Apply>,
    /// The annotations that declare `finish` (13.9).
    pub finishes: Vec<crate::wrap::Finish>,
    /// Each wrapping annotation written on a type, with the methods it
    /// chooses (13.6).
    pub type_wraps: HashMap<(Annotated, crate::AnnId), crate::wrap::Choice>,
    /// The annotations `@Unwrapped` leaves out of each method.
    pub unwrapped: HashMap<FuncId, Vec<crate::AnnId>>,
    /// The functions made from the block of an `apply` that checks a type
    /// (13.9): in their expansions, `if` and `for` on what reflection
    /// gives are taken at compile time.
    pub check_templates: std::collections::HashSet<FuncId>,
    /// For each check and the type it checks, the annotation's parameters
    /// and the functions computing the use's arguments.
    pub check_args: HashMap<(FuncId, AdtId), Vec<(String, FuncId)>>,
    /// `comptime let` registries (13.6).
    pub registries: Vec<crate::wrap::RegistryDecl>,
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

    /// `c.Arg` written anywhere but as `name: c.Arg...`.
    pub fn error_help_c_arg(&mut self, file: usize, range: TextRange) {
        self.error(
            file,
            range,
            "`c.Arg` is only the type of C's variable arguments",
            Some("write the last parameter of a `@Foreign` function as `args: c.Arg...`".into()),
        );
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
        if self.in_generated_body
            && let Some(item) = self.pkgs.items[self.pkgs.prelude].get(name)
        {
            return Some(*item);
        }
        if self.is_runner(file) {
            return self.test_items.get(name).or_else(|| self.pkgs.items[self.pkgs.prelude].get(name)).copied();
        }
        // What is generated for a test double (19.7) is found where the
        // type it stands for is: `__MockMailer` beside `Mailer`.
        if self.tests.is_some()
            && let Some(of) = name.strip_prefix("__Mock").or_else(|| name.strip_prefix("__spy_"))
            && !of.starts_with('_')
        {
            let pkg = match self.lookup(file, of)? {
                Item::Trait(t) => self.pkgs.pkg_of(self.trait_spans.get(t.0 as usize)?.file),
                Item::Adt(a) => *self.adt_pkg.get(a.0 as usize)?,
                _ => return None,
            };
            return self.pkgs.items[pkg].get(name).copied();
        }
        // So is what sets a stub, beside the function or the `lazy let`.
        if self.tests.is_some()
            && let Some(of) = name.strip_prefix("__stb")
        {
            let f = match self.lookup(file, of)? {
                Item::Func(f) | Item::Const(f) => f,
                _ => return None,
            };
            let pkg = self.pkgs.pkg_of(self.hir.funcs[f.0 as usize].span.file);
            return self.pkgs.items[pkg].get(name).copied();
        }
        None
    }

    /// The type or trait whose code is checked: `self_adt`, else the
    /// trait whose members are read or checked.
    fn scope_start(&self, self_adt: Option<AdtId>) -> Option<Item> {
        self_adt.map(Item::Adt).or(self.in_trait.map(Item::Trait))
    }

    /// The type or trait that declares `s`, a nested type or trait.
    fn scope_parent(&self, s: Item) -> Option<(Item, bool)> {
        match s {
            Item::Adt(a) => self
                .nested_in
                .get(&a)
                .map(|&(o, p)| (Item::Adt(o), p))
                .or_else(|| self.trait_nested_in.get(&a).map(|&(o, p)| (Item::Trait(o), p))),
            Item::Trait(t) => self.trait_outer.get(&t).map(|&(o, p)| (Item::Adt(o), p)),
            _ => None,
        }
    }

    /// What `outer`, a type or a trait, declares under `name`: a type,
    /// or a trait declared in a type (chapters 4.6 and 5.2).
    pub fn nested_of(&self, outer: Item, name: &str) -> Option<Item> {
        match outer {
            Item::Adt(a) => self
                .nested
                .get(&(a, name.to_string()))
                .map(|&i| Item::Adt(i))
                .or_else(|| self.nested_traits.get(&(a, name.to_string())).map(|&t| Item::Trait(t))),
            Item::Trait(t) => self.trait_nested.get(&(t, name.to_string())).map(|&i| Item::Adt(i)),
            _ => None,
        }
    }

    /// The type or trait named `name` declared inside `self_adt` (or the
    /// trait being checked) or around it, the nearest first (chapter 4.6).
    pub fn nested_item_here(&self, self_adt: Option<AdtId>, name: &str) -> Option<Item> {
        let mut at = self.scope_start(self_adt);
        while let Some(s) = at {
            if let Some(found) = self.nested_of(s, name) {
                return Some(found);
            }
            at = self.scope_parent(s).map(|p| p.0);
        }
        None
    }

    /// Whether `adt` is declared inside a type or a trait.
    pub fn is_nested(&self, adt: AdtId) -> bool {
        self.nested_in.contains_key(&adt) || self.trait_nested_in.contains_key(&adt)
    }

    /// Whether code in `self_adt`, or in the members of the trait being
    /// checked, is inside `outer`, a type or a trait.
    pub fn inside_scope(&self, self_adt: Option<AdtId>, outer: Item) -> bool {
        let mut at = self.scope_start(self_adt);
        while let Some(s) = at {
            if s == outer {
                return true;
            }
            at = self.scope_parent(s).map(|p| p.0);
        }
        false
    }

    /// The name of a type or a trait.
    pub fn item_name(&self, i: Item) -> String {
        match i {
            Item::Trait(t) => self.hir.traits[t.0 as usize].name.clone(),
            Item::Adt(a) => self.hir.adts[a.0 as usize].name.clone(),
            _ => String::new(),
        }
    }

    /// `Outer.name`, the type or trait `name` declared in `outer`, a type
    /// or a trait, reporting one private to `outer` used outside it.
    pub fn nested_item_path(
        &mut self,
        file: usize,
        outer: Item,
        name: &str,
        range: TextRange,
        self_adt: Option<AdtId>,
    ) -> Option<Item> {
        let inner = self.nested_of(outer, name)?;
        let public = self.scope_parent(inner).is_some_and(|p| p.1);
        if !public && !self.inside_scope(self_adt, outer) && !self.test_access(file) {
            let o = self.item_name(outer);
            self.error(
                file,
                range,
                format!("`{o}.{name}` is private to `{o}`"),
                Some(format!("mark it `pub` to use it outside `{o}`")),
            );
        }
        Some(inner)
    }

    /// `name` as seen inside `self_adt`: a nested type or trait, else an
    /// item.
    pub fn lookup_scoped(&self, file: usize, name: &str, self_adt: Option<AdtId>) -> Option<Item> {
        self.nested_item_here(self_adt, name).or_else(|| self.lookup(file, name))
    }

    /// `A.B.C` naming a type or trait declared inside a type or trait, or
    /// none.
    fn nested_type_path(&mut self, file: usize, names: &[SyntaxNode], self_adt: Option<AdtId>) -> Option<Item> {
        let mut at @ (Item::Adt(_) | Item::Trait(_)) =
            self.lookup_scoped(file, &names[0].text().to_string(), self_adt)?
        else {
            return None;
        };
        self.nested_of(at, &names[1].text().to_string())?;
        for n in &names[1..] {
            at = self.nested_item_path(file, at, &n.text().to_string(), n.text_range(), self_adt)?;
        }
        Some(at)
    }

    /// `A.B` names nothing: `A` is a type or trait declaring no `B`, or
    /// unknown.
    fn no_nested_type(&mut self, file: usize, names: &[SyntaxNode], self_adt: Option<AdtId>) {
        let first = names[0].text().to_string();
        match self.lookup_scoped(file, &first, self_adt) {
            Some(mut at @ (Item::Adt(_) | Item::Trait(_))) => {
                for n in &names[1..] {
                    let name = n.text().to_string();
                    match self.nested_of(at, &name) {
                        Some(inner) => at = inner,
                        None => {
                            let o = self.item_name(at);
                            self.error(file, n.text_range(), format!("`{o}` declares no type `{name}`"), None);
                            return;
                        }
                    }
                }
            }
            _ => self.error(file, names[0].text_range(), format!("unknown type `{first}`"), None),
        }
    }

    /// `Outer.name`, the type `name` declared in `outer`, reporting one
    /// that is private to `outer` used outside it.
    pub fn nested_path(
        &mut self,
        file: usize,
        outer: AdtId,
        name: &str,
        range: TextRange,
        self_adt: Option<AdtId>,
    ) -> Option<AdtId> {
        match self.nested_item_path(file, Item::Adt(outer), name, range, self_adt)? {
            Item::Adt(a) => Some(a),
            _ => None,
        }
    }

    /// Whether code in `file` is test code, which sees every declaration
    /// of its project whatever its visibility (chapter 19.2).
    pub fn test_access(&self, file: usize) -> bool {
        !self.public_only.get(file).copied().unwrap_or(false)
            && (self.in_test_body
                || self.tests.as_ref().is_some_and(|t| t.test_files.get(file).copied().unwrap_or(false)))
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

    /// The prelude's value for tuples of `n` elements (chapter 2.7). More
    /// than three draw a lint; more than eight are an error.
    pub(crate) fn tuple_adt(&mut self, file: usize, range: TextRange, n: usize) -> Option<AdtId> {
        if n > MAX_TUPLE {
            self.error(
                file,
                range,
                format!("a tuple has at most {MAX_TUPLE} elements, and this one has {n}"),
                Some("declare a `value` with named fields".into()),
            );
            return None;
        }
        let generated = self.written.get(file).is_some_and(|&end| usize::from(range.start()) >= end);
        if n > 3 && self.pkgs.pkg_of(file) != self.pkgs.prelude && !generated && !self.in_generated_code {
            self.hir.warnings.push(crate::Diagnostic {
                file,
                range,
                message: format!("a tuple of {n} elements is hard to read"),
                help: Some("declare a `value` with named fields".into()),
            });
        }
        match self.prelude_item(&format!("Tuple{n}")) {
            Some(Item::Adt(id)) => Some(id),
            _ => None,
        }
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

    /// The item `name` of the package `pkg` that `file` may name.
    pub(crate) fn seen_item(&self, file: usize, pkg: usize, name: &str) -> Option<Item> {
        self.pkgs.facade_item(pkg, name).or_else(|| {
            let own = self.test_access(file) && self.pkgs.same_project(file, pkg);
            self.pkgs.items[pkg].get(name).copied().filter(|_| own)
        })
    }

    /// `pkg.name`, written in `file` with `pkg` an imported package,
    /// reporting it when the package has no such public declaration.
    pub fn qualified_item(&mut self, file: usize, pkg: usize, name: &str, range: TextRange) -> Option<Item> {
        if let Some(item) = self.seen_item(file, pkg, name) {
            return Some(item);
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
            None => {
                let why = self.pkgs.foreign.get(&pkg).and_then(|f| f.unbound.get(name));
                let help = why.map(|w| {
                    if shown.starts_with("the Rust module") {
                        format!("the crate declares it, but it is not bound yet: {w} (chapter 15.4)")
                    } else if shown.starts_with("the C++ header") {
                        format!("the header declares it, but it is not bound yet: {w} (chapter 15.6)")
                    } else {
                        format!("the header declares it, but it is not bound yet: {w} (chapter 15.2)")
                    }
                });
                let help = help.or_else(|| {
                    shown.starts_with("Dovy's own ").then(|| {
                        "the Python package has it: `native = false` on its line in [python-dependencies] uses that one".into()
                    })
                });
                self.error(file, range, format!("{shown} has no `{name}`"), help)
            }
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

    pub(crate) fn add_func(&mut self, def: FuncDef, source: Source, ret: RetState) -> FuncId {
        let id = FuncId(self.hir.funcs.len() as u32);
        self.hir.funcs.push(def);
        self.sources.push(source);
        self.ret_state.push(ret);
        self.checked.push(Progress::NotStarted);
        id
    }

    /// A constraint on a type argument where nothing checks it, said once.
    fn stray_constraint(&mut self, file: usize, range: TextRange) {
        let message = "a constraint on a type argument is written in the type of a field, a parameter or a result, whose value it checks";
        if !self.diags.iter().any(|d| d.file == file && d.range == range && d.message == message) {
            self.error(file, range, message, None);
        }
    }

    /// The number a type argument reads from a place of `T.places`, `p.index`
    /// or `p.place` (chapter 13.5).
    fn meta_number(&self, name: &str) -> Option<Ty> {
        self.meta_types.iter().rev().find(|(n, t, _)| n == name && matches!(t, Ty::Size(_))).map(|(_, t, _)| *t)
    }

    /// A type named through reflection in an expansion (chapter 13.5):
    /// `T.inner`, `f.type` for a field `f` of `comptime for`, or `a` for a
    /// type of `T.typeArgs`.
    fn meta_type(&mut self, names: &[SyntaxNode]) -> Option<Ty> {
        if self.meta_types.is_empty() && self.reflect.bindings.is_empty() {
            return None;
        }
        let first = names.first()?.text().to_string();
        let meta = self.meta_types.iter().rev().find(|(n, _, _)| *n == first).cloned();
        let base = match (meta, names.get(1).map(|n| n.text().to_string())) {
            (Some((_, t, true)), Some(second)) if second == "type" => t,
            (Some((_, t, false)), _) => t,
            // What a method of `comptime for` gives.
            (Some(_), Some(second)) if second == "returnType" => {
                let returns = format!("{first}.returnType");
                self.meta_types.iter().rev().find(|(n, _, _)| *n == returns).map(|(_, t, _)| *t)?
            }
            (Some(_), _) => return None,
            (None, _) => {
                let p = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == first)?;
                let t = self.reflect.bindings.iter().find(|(q, _)| q == p).map(|(_, t)| *t)?;
                if names.len() == 1 {
                    return None;
                }
                t
            }
        };
        let mut t = base;
        let skip = if names.len() > 1 && matches!(names[1].text().to_string().as_str(), "type" | "returnType") {
            2
        } else {
            1
        };
        for n in names.iter().skip(skip) {
            if n.text() == "supertype" {
                let (adt, _) = self.hir.adt_of(t)?;
                let parent = self.hir.adts[adt.0 as usize].parent?;
                let s = self.hir.adt_subst(t);
                t = self.hir.subst(parent, &s);
                continue;
            }
            if n.text() != "inner" {
                return None;
            }
            t = match self.hir.inner(t) {
                Some(i) => i,
                // A list's, a set's or an array's element, a map's value.
                None => {
                    let (adt, args) = self.hir.adt_of(t)?;
                    if [self.hir.list, self.hir.set, self.hir.array].contains(&Some(adt)) {
                        *args.first()?
                    } else if Some(adt) == self.hir.map {
                        *args.get(1)?
                    } else {
                        return None;
                    }
                }
            };
        }
        Some(t)
    }

    /// The type the alias `id` names, in terms of its own parameters.
    pub fn alias_type(&mut self, id: usize) -> Ty {
        if let Some(t) = self.aliases[id].ty {
            return t;
        }
        let (file, node) = (self.aliases[id].file, self.aliases[id].node.clone());
        if self.aliases[id].busy {
            let name = self.aliases[id].name.clone();
            let range = name_of(&node).map_or(node.text_range(), |(_, r)| r);
            self.error(
                file,
                range,
                format!("the type alias `{name}` names itself"),
                Some(
                    "an alias is another name for a type; for a recursive type, declare an `enum` or a `class`".into(),
                ),
            );
            return Ty::Error;
        }
        self.aliases[id].busy = true;
        // The aliased type sees the alias's own type parameters only.
        let outer = std::mem::replace(&mut self.scope, self.aliases[id].generics.clone());
        let (t, inherited) = match node.children().find(|n| is_type_node(n.kind())) {
            Some(target) => self.resolve_whole(file, &target, None),
            None => (Ty::Error, Within::default()),
        };
        self.aliases[id].cond = self.alias_cond(id, t, inherited.own);
        self.aliases[id].parts = inherited.without_own();
        self.scope = outer;
        self.aliases[id].busy = false;
        let t = self.aliases[id].ty.unwrap_or(t);
        self.aliases[id].ty = Some(t);
        t
    }

    /// Whether `adt` is what a `@Builder` declared: its methods take what
    /// meets the conditions of the fields.
    pub(crate) fn builds(&self, adt: Option<AdtId>) -> bool {
        adt.is_some_and(|a| self.builders.iter().any(|b| b.0 == a))
    }

    /// Resolve a written type that may be an alias with a condition (32.2),
    /// and give that condition.
    pub fn resolve_with_cond(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> (Ty, Option<u32>) {
        let outer = (self.cond_at.replace((file, node.text_range())), self.cond_found.take());
        let noted = self.noted.take();
        let t = self.resolve_type(file, node, self_adt);
        self.noted = noted;
        let found = self.cond_found.take();
        (self.cond_at, self.cond_found) = outer;
        (t, found)
    }

    /// Resolve a written type, and give its condition and those of its
    /// parts: `List<Port>`, `Port?`, `(Port) -> Int` (32.2).
    pub fn resolve_whole(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> (Ty, Within) {
        self.whole_of(file, node, |cx| cx.resolve_type(file, node, self_adt))
    }

    /// The trait written at `node`, with the conditions of its type
    /// arguments, or nothing where none has one: `Source<Port>`.
    fn resolve_trait_whole(
        &mut self,
        file: usize,
        node: &SyntaxNode,
        self_adt: Option<AdtId>,
    ) -> Option<(TraitRef, Vec<Within>)> {
        let mut found = None;
        let (_, whole) = self.whole_of(file, node, |cx| {
            found = cx.resolve_trait_ref(file, node, self_adt);
            Ty::Unit
        });
        found.map(|tr| (tr, whole.parts))
    }

    /// The type argument written at `node`, as [`Cx::resolve_targ`] reads
    /// it, with its conditions: `emit<Port>(n)`.
    pub(crate) fn resolve_targ_whole(
        &mut self,
        file: usize,
        node: &SyntaxNode,
        self_adt: Option<AdtId>,
    ) -> (Ty, Within) {
        self.whole_of(file, node, |cx| cx.resolve_targ(file, node, self_adt))
    }

    fn whole_of(&mut self, file: usize, node: &SyntaxNode, resolve: impl FnOnce(&mut Self) -> Ty) -> (Ty, Within) {
        let outer = self.noted.replace(Vec::new());
        let t = resolve(self);
        let noted = std::mem::replace(&mut self.noted, outer).unwrap_or_default();
        let has = |a: &Alias| a.cond.is_some() || !a.parts.is_none();
        if t == Ty::Error || !noted.iter().any(|(_, id)| has(&self.aliases[*id])) {
            return (t, Within::default());
        }
        let whole = crate::within::written(self, file, node, &noted);
        self.hir.parts |= !whole.parts.is_empty();
        (t, whole)
    }

    /// The condition of the alias `id` of the type `t`: what it writes
    /// after `where`, with the condition of the alias it names.
    fn alias_cond(&mut self, id: usize, t: Ty, inherited: Option<u32>) -> Option<u32> {
        use crate::conds::{Base, Bounds, Cond, NOT_BOUNDS, Read, Subject, UNREAD, base_of, one_line, read};
        let (file, node, name) = (self.aliases[id].file, self.aliases[id].node.clone(), self.aliases[id].name.clone());
        let Some(clause) = child(&node, WHERE_CLAUSE) else { return inherited };
        let Some(expr) = clause.children().next() else { return inherited };
        if t == Ty::Error {
            return inherited;
        }
        if expr.descendants().any(|n| n.kind() == CALL_EXPR) {
            return self.opaque_cond(name, file, &expr, t, inherited);
        }
        let is_counted = self.hir.adt_of(t).is_some_and(|(a, _)| self.counted().contains(&Some(a)));
        if !is_counted && self.hir.adt_of(t).is_some_and(|(a, _)| self.hir.adt(a).kind == AdtKind::Class) {
            let what = format!("a class takes no condition, and `{name}` gives one to a class");
            self.error(file, expr.text_range(), what, Some(crate::conds::ON_CLASS.into()));
            return inherited;
        }
        if !is_counted && self.hir.adt_of(t).is_some_and(|(a, _)| self.hir.adt(a).kind == AdtKind::Value) {
            return Some(self.fields_cond(name, file, &expr, t, inherited));
        }
        let base = base_of(t, is_counted);
        let found = match (read(&expr, base), base) {
            (Ok(found), _) => Ok((found, Vec::new())),
            (Err(range), Base::Float(_)) => Err((range, "is not a bound on a float", NOT_BOUNDS)),
            _ => self.summed_cond(&expr, t, base).map_err(|range| (range, "is not read yet", UNREAD)),
        };
        let (Read { subject, set, form, bounds }, sums) = match found {
            Ok(found) => found,
            Err((range, what, help)) => {
                let what = format!("this part of the condition of `{name}` {what}");
                self.error(file, range, what, Some(help.into()));
                return inherited;
            }
        };
        let (fits, what, needs) = match subject {
            Subject::It | Subject::Float => (matches!(t, Ty::Int(_) | Ty::Float(_)), "`it`", "a number"),
            Subject::Count => (is_counted, "`it.count`", "a `List`, a `Map` or a `Set`"),
            Subject::Bytes => (t == Ty::Str, "`it.byteCount`", "a `String`"),
            Subject::Fields => (true, "its fields", "a value"),
        };
        if !fits {
            let shown = self.show(t);
            self.error(
                file,
                expr.text_range(),
                format!("the condition of `{name}` compares {what} with numbers, and `{shown}` is not {needs}"),
                Some(UNREAD.into()),
            );
            return inherited;
        }
        let text = one_line(&expr.text().to_string());
        let mut cond = Cond { name, text, subject, set, form, bounds, ty: t, sums, opaque: Vec::new() };
        if let Some(i) = inherited {
            let first = self.hir.conds[i as usize].clone();
            cond.opaque = first.opaque;
            cond.sums.splice(0..0, first.sums);
            if first.subject == subject {
                cond.set = cond.set.intersect(&first.set);
                cond.form = crate::check::prove::Form::All(vec![first.form, cond.form]);
                cond.bounds = match (first.bounds, cond.bounds) {
                    (Some(a), Some(b)) => Some(Bounds::All(vec![a, b])),
                    (a, b) => a.or(b),
                };
                cond.text = format!("{} and {}", first.text, cond.text);
            }
        }
        // What the base type can hold: `i8 where it > 200` has no value either.
        let reach = match (subject, t) {
            (Subject::It, Ty::Int(int)) => crate::conds::Set::between(int.min(), int.max()),
            (Subject::Float, _) => crate::conds::ranks(),
            _ => crate::conds::Set::between(0, crate::conds::MOST),
        };
        if cond.set.intersect(&reach).is_empty() {
            self.error(
                file,
                expr.text_range(),
                format!("no value meets the condition of `{}`", cond.name),
                Some("a type nothing can have is not useful; check the bounds".into()),
            );
        }
        Some(self.keep_cond(cond, file, &expr, inherited))
    }

    /// Adds `cond`, which `expr` writes over the condition `inherited`.
    fn keep_cond(&mut self, cond: crate::conds::Cond, file: usize, expr: &SyntaxNode, inherited: Option<u32>) -> u32 {
        let id = self.hir.conds.len() as u32;
        self.hir.conds.push(cond);
        let mut parts = inherited.and_then(|i| self.cond_parts.get(&i).cloned()).unwrap_or_default();
        parts.push((file, expr.clone()));
        self.cond_parts.insert(id, parts);
        id
    }

    /// The condition of an alias on a value, read once its type has its
    /// fields.
    fn fields_cond(&mut self, name: String, file: usize, expr: &SyntaxNode, t: Ty, first: Option<u32>) -> u32 {
        use crate::check::prove::Form;
        use crate::conds::{Cond, Set, Subject, one_line};
        let own = one_line(&expr.text().to_string());
        let outer = first.map(|i| &self.hir.conds[i as usize]);
        let cond = Cond {
            name,
            text: outer.map_or(own.clone(), |c| format!("{} and {own}", c.text)),
            subject: Subject::Fields,
            set: Set::all(),
            form: Form::All(Vec::new()),
            bounds: None,
            ty: t,
            sums: Vec::new(),
            opaque: outer.map(|c| c.opaque.clone()).unwrap_or_default(),
        };
        let at = self.keep_cond(cond, file, expr, first);
        self.unread_conds.push(UnreadCond { at, first, file, expr: expr.clone() });
        at
    }

    /// The condition of an alias on a `t` with a part that no set of
    /// intervals says: the set of the other parts, and those as clauses.
    fn summed_cond(
        &mut self,
        expr: &SyntaxNode,
        t: Ty,
        base: crate::conds::Base,
    ) -> Result<(crate::conds::Read, Vec<crate::contracts::Clause>), TextRange> {
        use crate::check::prove::Form;
        use crate::conds::{Read, Set, Subject, each_part, read};
        let subject = match t {
            Ty::Int(_) => Subject::It,
            Ty::Str => Subject::Bytes,
            _ => Subject::Count,
        };
        let it = [Param { name: "it".into(), ty: t, default: None, inout: false, lazy: false, variadic: false }];
        let (mut set, mut forms, mut sums) = (Set::all(), Vec::new(), Vec::new());
        for part in each_part(expr) {
            match read(&part, base) {
                Ok(found) if found.subject == subject => {
                    set = set.intersect(&found.set);
                    forms.push(found.form);
                }
                _ => {
                    let none = crate::contracts::nothing_inside();
                    let clause =
                        crate::contracts::read_condition(&self.hir, none, &self.counted(), &part, &it, None, false);
                    // `1 <= 2` says nothing of the value.
                    let of_it = |c: &crate::contracts::Clause| !c.named.is_empty();
                    sums.push(clause.map_err(|e| e.0).and_then(|c| of_it(&c).then_some(c).ok_or(part.text_range()))?);
                }
            }
        }
        Ok((Read { subject, set, form: Form::All(forms), bounds: None }, sums))
    }

    /// The condition of an alias that calls a predicate (32.7).
    fn opaque_cond(
        &mut self,
        name: String,
        file: usize,
        expr: &SyntaxNode,
        t: Ty,
        inherited: Option<u32>,
    ) -> Option<u32> {
        use crate::check::prove::Form;
        use crate::conds::{Cond, NOT_BOUNDS, Set, Subject, UNREAD};
        let it = [Param { name: "it".into(), ty: t, default: None, inout: false, lazy: false, variadic: false }];
        let mut clause = match crate::contracts::read_condition(
            &self.hir,
            crate::contracts::nothing_inside(),
            &self.counted(),
            expr,
            &it,
            None,
            false,
        ) {
            Ok(clause) => clause,
            Err((range, _, help)) => {
                let (what, help) = if help == crate::contracts::NOT_BOUNDS {
                    ("is not a bound on a float", NOT_BOUNDS)
                } else {
                    ("is not read yet", UNREAD)
                };
                self.error(file, range, format!("this part of the condition of `{name}` {what}"), Some(help.into()));
                return inherited;
            }
        };
        clause.calls.iter_mut().for_each(|c| c.file = Some(file));
        let subject = match t {
            Ty::Int(_) => Subject::It,
            Ty::Float(_) => Subject::Float,
            Ty::Str => Subject::Bytes,
            _ => Subject::Count,
        };
        let text = clause.text.clone();
        let (set, form, opaque) = (Set::all(), Form::All(Vec::new()), Vec::new());
        let mut cond = Cond { name, text, subject, set, form, bounds: None, ty: t, sums: Vec::new(), opaque };
        if let Some(i) = inherited {
            let first = self.hir.conds[i as usize].clone();
            cond.text = format!("{} and {}", first.text, cond.text);
            (cond.set, cond.form, cond.bounds, cond.opaque) = (first.set, first.form, first.bounds, first.opaque);
            cond.sums = first.sums;
        }
        cond.opaque.push(clause);
        Some(self.keep_cond(cond, file, expr, inherited))
    }

    /// The facts of a type written where it names none (13.6).
    fn stray_facts(&mut self, file: usize, node: &SyntaxNode) {
        if let Some(list) = child(node, FACT_LIST)
            && !self.facts_at.is_some_and(|(f, r)| f == file && r.contains_range(node.text_range()))
        {
            let what = "a type names facts only in the parameters, the result and the bounds of a function";
            let help = "leave them out: a `let` keeps the facts of its value (13.6)";
            self.error(file, list.text_range(), what, Some(help.into()));
        }
    }

    /// Resolve a written type. `self_adt` is what `Self` means.
    pub fn resolve_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        match node.kind() {
            PATH_TYPE => {
                self.stray_facts(file, node);
                let names: Vec<SyntaxNode> = node
                    .children()
                    .find(|n| n.kind() == PATH)
                    .map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect())
                    .unwrap_or_default();
                let targs = type_args(node);
                if let Some(range) = annotations::stray(node) {
                    self.stray_constraint(file, range);
                }
                if targs.is_none()
                    && let Some(t) = self.meta_type(&names)
                {
                    return t;
                }
                // `Outer.Inner` (4.6).
                let nested = if names.len() >= 2 && self.pkgs.alias(file, &names[0].text().to_string()).is_none() {
                    self.nested_type_path(file, &names, self_adt)
                } else {
                    None
                };
                let qualifier = match names.len() {
                    _ if nested.is_some() => None,
                    1 => None,
                    2 => match self.pkgs.alias(file, &names[0].text().to_string()) {
                        Some(pkg) => Some(pkg),
                        // `module.Class`, a class of a stubbed Python module (15.3).
                        None if let Some(Item::Adt(id)) = self.pkgs.python_class(
                            file,
                            &names[0].text().to_string(),
                            &names[1].text().to_string(),
                        ) =>
                        {
                            if targs.is_some() {
                                self.error(file, node.text_range(), "a Python class takes no type arguments", None);
                            }
                            return Ty::Adt(id);
                        }
                        // `c.Int` and the other C types (chapter 15.2).
                        None if names[0].text() == "c" => {
                            let name = names[1].text().to_string();
                            return match crate::foreign::c_type(self, &name) {
                                Some(t) => t,
                                None => {
                                    self.error(
                                        file,
                                        names[1].text_range(),
                                        format!("there is no C type `c.{name}`"),
                                        Some(crate::foreign::C_TYPES_HELP.into()),
                                    );
                                    Ty::Error
                                }
                            };
                        }
                        None => {
                            self.no_nested_type(file, &names, self_adt);
                            return Ty::Error;
                        }
                    },
                    _ => {
                        self.no_nested_type(file, &names, self_adt);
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
                    _ if let Some(inner) = nested => Some(inner),
                    Some(pkg) => self.qualified_item(file, pkg, &name, names[1].text_range()),
                    None => {
                        if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == name) {
                            if self.hir.params[p.0 as usize].size {
                                self.error(
                                    file,
                                    node.text_range(),
                                    format!("`{name}` is a compile-time integer, not a type"),
                                    Some(format!("it is given where a size is expected, as in `Array<T, {name}>`")),
                                );
                                return Ty::Error;
                            }
                            let bound = self.reflect.bindings.iter().find(|(q, _)| q == p).map(|(_, t)| *t);
                            return plain(self, bound.unwrap_or(Ty::Param(*p)));
                        }
                        if name == "Self" {
                            let t = self.self_type(file, node, self_adt);
                            return plain(self, t);
                        }
                        if let Some(ty) = Ty::primitive(&name) {
                            return plain(self, ty);
                        }
                        match self.nested_item_here(self_adt, &name) {
                            Some(inner) => Some(inner),
                            None => self.item(file, &name, node.text_range()),
                        }
                    }
                };
                match found.as_ref() {
                    Some(Item::Adt(id)) => {
                        let id = *id;
                        let generics = self.hir.adts[id.0 as usize].generics.clone();
                        let want = generics.len();
                        let required = generics.iter().rposition(|p| !self.has_default(*p)).map_or(0, |i| i + 1);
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
                        let mut args: Vec<Ty> = match self.auto_lanes(file, id, &given, self_adt) {
                            Some(args) => args,
                            None => given.iter().map(|t| self.resolve_targ(file, t, self_adt)).collect(),
                        };
                        if args.contains(&Ty::Error)
                            || !self.kinds_match(file, &name, &generics, &given, &args)
                            || !self.lanes_fit(file, id, &given, &args)
                        {
                            return Ty::Error;
                        }
                        for i in args.len()..generics.len() {
                            let d = self.param_default(generics[i]).expect("checked: it has a default");
                            let subst: Vec<(ParamId, Ty)> =
                                generics.iter().copied().zip(args.iter().copied()).collect();
                            let d = self.hir.subst(d, &subst);
                            args.push(d);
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
                    Some(Item::Alias(id)) => {
                        let id = *id;
                        let t = self.alias_type(id);
                        if let Some(notes) = &mut self.noted {
                            notes.push((node.text_range(), id));
                        } else if self.aliases[id].cond.is_some() || !self.aliases[id].parts.is_none() {
                            let whole = self.aliases[id].parts.is_none();
                            if let Some(c) = self.aliases[id].cond
                                && whole
                                && self.cond_at == Some((file, node.text_range()))
                            {
                                self.cond_found = Some(c);
                            } else if !self.repeats_types {
                                self.error(
                                    file,
                                    node.text_range(),
                                    format!("`{name}` has a condition, which is not checked here yet"),
                                    Some(crate::conds::UNCHECKED.into()),
                                );
                            }
                        }
                        let generics = self.aliases[id].generics.clone();
                        let given = targs.unwrap_or_default();
                        if given.len() != generics.len() {
                            let want = generics.len();
                            let s = if want == 1 { "" } else { "s" };
                            self.error(
                                file,
                                node.text_range(),
                                format!(
                                    "`{name}` takes {want} type argument{s}, and {} {} given",
                                    given.len(),
                                    if given.len() == 1 { "is" } else { "are" }
                                ),
                                None,
                            );
                            return Ty::Error;
                        }
                        let args: Vec<Ty> = given.iter().map(|g| self.resolve_targ(file, g, self_adt)).collect();
                        if t == Ty::Error || args.contains(&Ty::Error) {
                            return Ty::Error;
                        }
                        let subst: Vec<(ParamId, Ty)> = generics.into_iter().zip(args).collect();
                        self.hir.subst(t, &subst)
                    }
                    // The handle type of a `@View` function (30.2).
                    Some(Item::Func(f)) if self.func_views.contains_key(f) => {
                        let id = self.func_views[f];
                        self.hir.app(id, Vec::new())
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
            DYN_TYPE => match self.prelude_item("Dynamic") {
                Some(Item::Adt(id)) => Ty::Adt(id),
                _ => Ty::Error,
            },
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
                // `s: some Shape` is `<T: Shape>` and `s: T`, the
                // parameter unnamed.
                let Some(params) = self.some_params.as_mut() else {
                    let trait_name = child(node, PATH_TYPE).map_or("Trait".to_string(), |t| t.text().to_string());
                    self.error(
                        file,
                        node.text_range(),
                        "`some` is written in the type of a function's parameter",
                        Some(format!(
                            "name a type parameter, `<T: {trait_name}>`, or hold any implementation: `any {trait_name}`"
                        )),
                    );
                    return Ty::Error;
                };
                let id = ParamId(self.hir.params.len() as u32);
                params.push(id);
                self.hir.params.push(GenericParam {
                    name: node.text().to_string().split_whitespace().collect::<Vec<_>>().join(" "),
                    bounds: Vec::new(),
                    default: None,
                    size: false,
                });
                let mut scope = self.scope.clone();
                scope.push(id);
                self.pending_bounds.push((id, file, node.clone(), scope));
                Ty::Param(id)
            }
            NULLABLE_TYPE => match node.children().find(|n| is_type_node(n.kind())) {
                Some(inner) => {
                    let t = self.resolve_type(file, &inner, self_adt);
                    self.hir.nullable(t)
                }
                None => Ty::Error,
            },
            TUPLE_TYPE if node.children().next().is_none() => Ty::Unit,
            // `((Int) -> Int)?`: parentheses around one type group it.
            TUPLE_TYPE if node.children().count() == 1 && !node.children_with_tokens().any(|t| t.kind() == COMMA) => {
                let inner = node.children().next().unwrap();
                self.resolve_type(file, &inner, self_adt)
            }
            TUPLE_TYPE => {
                let elems: Vec<SyntaxNode> = node.children().filter(|n| is_type_node(n.kind())).collect();
                let tys: Vec<Ty> = elems.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
                match self.tuple_adt(file, node.text_range(), tys.len()) {
                    Some(adt) if !tys.contains(&Ty::Error) => self.hir.app(adt, tys),
                    _ => Ty::Error,
                }
            }
            FUN_TYPE => {
                let tys: Vec<SyntaxNode> = node.children().filter(|n| is_type_node(n.kind())).collect();
                let Some((ret, params)) = tys.split_last() else { return Ty::Error };
                let params: Vec<Ty> = params.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
                let ret = self.resolve_type(file, ret, self_adt);
                if params.contains(&Ty::Error) || ret == Ty::Error {
                    return Ty::Error;
                }
                let shared = node.children_with_tokens().any(|t| t.kind() == SHARED_KW);
                let written: Vec<SyntaxNode> = node.children().filter(|n| n.kind() == ANNOTATION).collect();
                if let [a] = &written[..]
                    && crate::marks::mark_of(a).is_none()
                {
                    let f = self.hir.fn_shared(params, ret, shared);
                    return self.convention(file, a, f);
                }
                match crate::marks::written(self, file, &written) {
                    Some(marks) => self.hir.fn_marked(params, ret, crate::FnMarks { shared, ..marks }),
                    None => Ty::Error,
                }
            }
            _ => {
                self.not_yet(file, node.text_range(), "this kind of type");
                Ty::Error
            }
        }
    }

    /// `@Convention(C) (A) -> R`: a C function pointer (chapter 15.2).
    fn convention(&mut self, file: usize, annotation: &SyntaxNode, f: Ty) -> Ty {
        let text: String = annotation.text().to_string().split_whitespace().collect();
        if text != "@Convention(C)" {
            self.error(
                file,
                annotation.text_range(),
                "the annotations of a function type are `@NoSuspend`, `@NoAlloc`, `@NoFail` and `@Convention(C)`",
                Some("the first three say what its functions never do (chapter 34); the last makes it a C function pointer (chapter 15.2)".into()),
            );
            return Ty::Error;
        }
        let Some(Item::Adt(cfn)) = self.prelude_item("CFunction") else { return Ty::Error };
        let Some((params, ret)) = self.hir.fn_of(f).map(|(p, r)| (p.to_vec(), r)) else { return Ty::Error };
        for t in params.iter().chain((ret != Ty::Unit).then_some(&ret)) {
            if !crate::foreign::crosses_early(self, *t) {
                let shown = self.show(*t);
                self.error(
                    file,
                    annotation.text_range(),
                    format!("a C function cannot take or give {}", crate::check::a(&shown)),
                    Some(crate::foreign::CROSSING_HELP.into()),
                );
                return Ty::Error;
            }
        }
        self.hir.app(cfn, vec![f])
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
                if m.is_static {
                    let what = if m.getter { "property, read" } else { "function, called" };
                    return Some(format!("its member `{}` is a static {what} on a type", m.name));
                }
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
        let bindings = &self.reflect.bindings;
        if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == "Self") {
            return bindings.iter().find(|(q, _)| q == p).map_or(Ty::Param(*p), |(_, t)| *t);
        }
        match self_adt {
            // In the expansion of a reflective method, with the type's own
            // parameters filled in.
            Some(id) if !bindings.is_empty() => {
                let (own, bindings) = (self.hir.self_ty(id), bindings.clone());
                self.hir.subst(own, &bindings)
            }
            Some(id) => self.hir.self_ty(id),
            None => {
                self.error(file, node.text_range(), "`Self` means the enclosing type, and there is none here", None);
                Ty::Error
            }
        }
    }

    /// Whether the type parameter `p` has a default, resolved or not.
    fn has_default(&self, p: ParamId) -> bool {
        self.hir.params[p.0 as usize].default.is_some() || self.pending_defaults.contains_key(&p)
    }

    /// The default of the type parameter `p`, resolved the first time.
    pub(crate) fn param_default(&mut self, p: ParamId) -> Option<Ty> {
        if let Some(&(_, file, range)) = self.resolving_defaults.iter().find(|r| r.0 == p) {
            let name = self.hir.params[p.0 as usize].name.clone();
            self.error(file, range, format!("the default of `{name}` needs itself"), None);
            self.hir.params[p.0 as usize].default = Some(Ty::Error);
        }
        if let Some((file, node, scope)) = self.pending_defaults.remove(&p) {
            self.resolving_defaults.push((p, file, node.text_range()));
            let saved = std::mem::replace(&mut self.scope, scope);
            let bound = self.bound_self.take();
            let ty = self.resolve_type(file, &node, None);
            self.bound_self = bound;
            self.scope = saved;
            self.resolving_defaults.retain(|r| r.0 != p);
            self.hir.params[p.0 as usize].default = Some(ty);
        }
        self.hir.params[p.0 as usize].default
    }

    /// Resolve a trait named with its type arguments: `Shape`,
    /// `Repository<User, Int>`. `None` after reporting a problem.
    pub fn resolve_trait_ref(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Option<TraitRef> {
        let range = node.text_range();
        self.stray_facts(file, node);
        let names: Vec<SyntaxNode> = match node.kind() {
            PATH_TYPE => child(node, PATH).map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect()),
            _ => None,
        }
        .unwrap_or_default();
        // `Outer.Trait` (4.6).
        let nested = if names.len() >= 2 && self.pkgs.alias(file, &names[0].text().to_string()).is_none() {
            self.nested_type_path(file, &names, self_adt)
        } else {
            None
        };
        let qualifier = match names.len() {
            _ if nested.is_some() => None,
            1 => None,
            2 => self.pkgs.alias(file, &names[0].text().to_string()),
            _ => None,
        };
        if names.len() != 1 && qualifier.is_none() && nested.is_none() {
            self.error(file, range, "expected the name of a trait", None);
            return None;
        }
        let name = names[names.len() - 1].text().to_string();
        let found = match qualifier {
            _ if nested.is_some() => nested,
            Some(pkg) => match self.qualified_item(file, pkg, &name, names[1].text_range()) {
                None => return None,
                found => found,
            },
            None => match self.nested_item_here(self_adt, &name) {
                Some(inner) => Some(inner),
                None => self.item(file, &name, range),
            },
        };
        let id = match found {
            Some(Item::Trait(id)) => id,
            Some(Item::Adt(a)) => {
                if self.hir.adts[a.0 as usize].kind == AdtKind::Class {
                    self.error(
                        file,
                        range,
                        format!("`{name}` is a class, not a trait"),
                        Some(format!(
                            "write `{name}` itself as the type: its subclasses convert to it; only a class extends a class"
                        )),
                    );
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
        let generics = self.hir.traits[id.0 as usize].generics.clone();
        let want = generics.len();
        let required = generics.iter().rposition(|p| !self.has_default(*p)).map_or(0, |i| i + 1);
        let given = type_args(node).unwrap_or_default();
        if given.len() < required || given.len() > want {
            let s = if want == 1 { "" } else { "s" };
            let verb = if given.len() == 1 { "is" } else { "are" };
            let want = if required < want { format!("{required} to {want}") } else { want.to_string() };
            self.error(
                file,
                range,
                format!("`{name}` takes {want} type argument{s}, and {} {verb} given", given.len()),
                None,
            );
            return None;
        }
        let mut args: Vec<Ty> = given.iter().map(|t| self.resolve_targ(file, t, self_adt)).collect();
        if args.contains(&Ty::Error) || !self.kinds_match(file, &name, &generics, &given, &args) {
            return None;
        }
        if args.len() < want {
            // The defaults, with the arguments before them and `Self` put
            // in: the implementing type, or the parameter a bound is on.
            let self_param = self.hir.traits[id.0 as usize].self_param;
            let self_ty = match (self.bound_self, self_adt) {
                (Some(t), _) => Some(t),
                (None, Some(adt)) => Some(self.hir.self_ty(adt)),
                (None, None) => None,
            };
            for i in args.len()..want {
                let d = self.param_default(generics[i]).expect("checked: it has a default");
                if self.mentions(d, self_param) && self_ty.is_none() {
                    let ps: Vec<String> = generics.iter().map(|p| self.hir.params[p.0 as usize].name.clone()).collect();
                    self.error(
                        file,
                        range,
                        format!("`{name}`'s defaults mention `Self`, which means nothing here"),
                        Some(format!("write every type argument: `{name}<{}>`", ps.join(", "))),
                    );
                    return None;
                }
                let mut subst: Vec<(ParamId, Ty)> = generics.iter().copied().zip(args.iter().copied()).collect();
                subst.extend(self_ty.map(|t| (self_param, t)));
                let d = self.hir.subst(d, &subst);
                args.push(d);
            }
        }
        Some(TraitRef { trait_: id, args })
    }

    /// A type argument: a type, a compile-time integer such as the `4` of
    /// `Array<Int, 4>`, or a size parameter in scope.
    pub(crate) fn resolve_targ(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        if node.kind() == CONST_ARG {
            return self.const_size(file, node);
        }
        if node.kind() == PATH_TYPE && child(node, TYPE_ARGS).is_none() {
            let name = node.text().to_string();
            let name = name.trim();
            if let Some(n) = self.meta_number(name) {
                return n;
            }
            if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == name)
                && self.hir.params[p.0 as usize].size
            {
                let bound = self.reflect.bindings.iter().find(|(q, _)| q == p).map(|(_, t)| *t);
                return bound.unwrap_or(Ty::Param(*p));
            }
        }
        self.resolve_type(file, node, self_adt)
    }

    /// The compile-time integer written as a type argument.
    fn const_size(&mut self, file: usize, node: &SyntaxNode) -> Ty {
        let range = node.text_range();
        let kids: Vec<SyntaxNode> = node.children().collect();
        let lit = match kids.as_slice() {
            [l] if l.kind() == LITERAL => token(l, INT_NUMBER),
            [p] if p.kind() == PREFIX_EXPR && token(p, MINUS).is_some() => {
                self.error(file, range, "a size is never negative", None);
                return Ty::Error;
            }
            _ => None,
        };
        let Some(lit) = lit else {
            let what = match kids.first().map(|k| k.kind()) {
                Some(LIST_EXPR) => "a shape as a type argument",
                Some(STRING_LIT) => "a string as a type argument",
                _ => "a computed size as a type argument",
            };
            self.not_yet(file, range, what);
            return Ty::Error;
        };
        let text: String = lit.text().chars().filter(|c| *c != '_').collect();
        let value = if let Some(h) = text.strip_prefix("0x") {
            u64::from_str_radix(h, 16).ok()
        } else if let Some(b) = text.strip_prefix("0b") {
            u64::from_str_radix(b, 2).ok()
        } else {
            text.parse::<u64>().ok()
        };
        match value.and_then(|v| u32::try_from(v).ok()) {
            Some(n) => Ty::Size(n),
            None => {
                self.error(file, range, format!("`{}` is too large for a size", lit.text()), None);
                Ty::Error
            }
        }
    }

    /// Whether each argument is of the kind its parameter takes: a type,
    /// or a compile-time integer for a size parameter (`N: Int`).
    pub(crate) fn kinds_match(
        &mut self,
        file: usize,
        owner: &str,
        generics: &[ParamId],
        nodes: &[SyntaxNode],
        args: &[Ty],
    ) -> bool {
        let mut ok = true;
        for ((p, node), arg) in generics.iter().zip(nodes).zip(args) {
            let size = self.hir.params[p.0 as usize].size;
            let given_size = self.is_size(*arg);
            let pname = self.hir.params[p.0 as usize].name.clone();
            if size && !given_size {
                let shown = self.show(*arg);
                self.error(
                    file,
                    node.text_range(),
                    format!("`{pname}` of `{owner}` is a compile-time integer, and `{shown}` is a type"),
                    Some(format!("write a number, as in `{owner}<…, 4>`")),
                );
                ok = false;
            } else if !size && given_size {
                let shown = self.show(*arg);
                self.error(
                    file,
                    node.text_range(),
                    format!("`{pname}` of `{owner}` is a type, and `{shown}` is a compile-time integer"),
                    None,
                );
                ok = false;
            }
        }
        ok
    }

    /// The lanes of a `Simd<T, N>` or `Mask<N>`: `T` a number and `N` a
    /// power of two up to 64 (chapter 27.5).
    /// `Simd<T, auto>`: as many lanes of `T` as the target's widest
    /// efficient vector holds (27.5).
    pub(crate) fn auto_lanes(
        &mut self,
        file: usize,
        id: AdtId,
        given: &[SyntaxNode],
        self_adt: Option<AdtId>,
    ) -> Option<Vec<Ty>> {
        let [lane, n] = given else { return None };
        if self.prelude_item("Simd") != Some(Item::Adt(id))
            || n.kind() != PATH_TYPE
            || n.text().to_string().trim() != "auto"
        {
            return None;
        }
        if self.scope.iter().any(|p| self.hir.params[p.0 as usize].name == "auto") {
            return None;
        }
        let t = self.resolve_targ(file, lane, self_adt);
        let bytes = match t {
            Ty::Int(i) => i.bits() / 8,
            Ty::Float(crate::FloatTy::F64) => 8,
            Ty::Float(crate::FloatTy::F32) => 4,
            Ty::Float(_) => 2,
            Ty::Error => return Some(vec![Ty::Error, Ty::Error]),
            _ => {
                // Reported as a lane type that is not a number, or:
                if let Ty::Param(_) = t {
                    self.error(
                        file,
                        n.text_range(),
                        "`auto` needs the lane type, and it is a type parameter here".to_string(),
                        Some("give the width: `Simd<T, N>` with `N: Int`".into()),
                    );
                    return Some(vec![t, Ty::Error]);
                }
                return Some(vec![t, Ty::Size(1)]);
            }
        };
        Some(vec![t, Ty::Size((crate::foreign::vector_bytes() / bytes).max(1))])
    }

    fn lanes_fit(&mut self, file: usize, id: AdtId, nodes: &[SyntaxNode], args: &[Ty]) -> bool {
        // Before the prelude's ids are recorded, while it is collected.
        let simd = self.prelude_item("Simd") == Some(Item::Adt(id));
        let mask = self.prelude_item("Mask") == Some(Item::Adt(id));
        if !simd && !mask {
            return true;
        }
        let mut ok = true;
        if simd
            && let (Some(t), Some(node)) = (args.first(), nodes.first())
            && !matches!(t, Ty::Int(_) | Ty::Float(_) | Ty::Param(_))
        {
            let shown = self.show(*t);
            self.error(
                file,
                node.text_range(),
                format!("the lanes of a `Simd` are numbers, and `{shown}` is not one"),
                Some("use an integer or floating-point type, such as `f32` or `i32`".into()),
            );
            ok = false;
        }
        let at = if simd { 1 } else { 0 };
        if let (Some(Ty::Size(n)), Some(node)) = (args.get(at), nodes.get(at))
            && !(n.is_power_of_two() && *n <= 64)
        {
            let what = if simd { "Simd" } else { "Mask" };
            self.error(
                file,
                node.text_range(),
                format!("a `{what}` has a power of two lanes, up to 64, and {n} is not one"),
                None,
            );
            ok = false;
        }
        ok
    }

    /// A compile-time integer, or a size parameter standing for one.
    pub(crate) fn is_size(&self, t: Ty) -> bool {
        match t {
            Ty::Size(_) => true,
            Ty::Param(p) => self.hir.params[p.0 as usize].size,
            _ => false,
        }
    }

    fn suggest_type(&self, file: usize, name: &str) -> Option<String> {
        const PRIMS: [&str; 15] = [
            "Bool", "Char", "String", "Unit", "Never", "Int", "Float", "i8", "i16", "i32", "i64", "u8", "u16", "u32",
            "u64",
        ];
        let names = self.pkgs.visible_names(file);
        let adts = names.iter().filter(|n| matches!(self.lookup(file, n), Some(Item::Adt(_)))).map(String::as_str);
        crate::check::closest(name, PRIMS.iter().copied().chain(adts).chain(["f32", "f64", "f16", "bf16"]))
    }
}

// --------------------------------------------------------------- tree access

pub(crate) fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

pub(crate) fn token(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == kind)
}

/// The most elements a tuple has (chapter 2.7).
pub const MAX_TUPLE: usize = 8;

pub(crate) fn name_of(node: &SyntaxNode) -> Option<(String, TextRange)> {
    let n = child(node, NAME)?;
    Some((n.text().to_string(), n.text_range()))
}

/// The type arguments written on a path type: `<A, B>`.
pub(crate) fn type_args(node: &SyntaxNode) -> Option<Vec<SyntaxNode>> {
    child(node, TYPE_ARGS).map(|a| {
        a.children()
            .flat_map(|t| {
                if is_type_node(t.kind()) || t.kind() == CONST_ARG {
                    vec![t]
                } else {
                    t.children().filter(|c| is_type_node(c.kind())).collect()
                }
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

pub(crate) fn modifiers(node: &SyntaxNode) -> Vec<SyntaxToken> {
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
        FACT_DECL => "a `fact`",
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

pub(crate) struct AdtSyntax {
    pub id: AdtId,
    pub file: usize,
    pub node: SyntaxNode,
}

/// The first pass, interning types in `tys` (kept across incremental
/// checks, so that a type keeps its id).
/// Whether a file starts with `@PublicApiOnly` (19.2): its first
/// declaration carries it.
fn public_api_only(file: &dovy_syntax::ast::SourceFile) -> bool {
    file.decls().next().is_some_and(|d| {
        d.children().any(|n| {
            n.kind() == ANNOTATION
                && n.text().to_string().trim_start_matches('@').trim_start().starts_with("PublicApiOnly")
        })
    })
}

/// Where the annotation `name` is written on `decl`, in a build that
/// writes the generated file.
fn annotation_range(decl: &SyntaxNode, name: &str) -> Option<TextRange> {
    if !crate::GENERATED_FILE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    decl.children()
        .filter(|n| n.kind() == ANNOTATION)
        .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == name))
        .map(|a| a.text_range())
}

impl Cx {
    /// Whether `node` of `file` was written after it by the compiler.
    pub(crate) fn is_generated(&self, file: usize, node: &SyntaxNode) -> bool {
        self.written.get(file).is_some_and(|&end| usize::from(node.text_range().start()) >= end)
    }

    /// Where a member generated for the annotation `name` of `adt` starts,
    /// in a build that writes the generated file: the annotation.
    pub(crate) fn generated_entry(&self, adt: AdtId, name: &str) -> Option<TextRange> {
        if !crate::GENERATED_FILE.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.hir.builtin_on(crate::Annotated::Adt(adt), name).map(|u| u.span.range)
    }

    /// Writes `text`, code the compiler generated for the type `owner` of
    /// `file`, in the generated file (20.2), under a line naming the type
    /// and `what` it is. Returns where it starts there; nothing for the
    /// prelude's types, which are not the program's.
    pub(crate) fn write_generated(&mut self, file: usize, owner: AdtId, what: &str, text: &str) -> Option<i64> {
        if file + 1 >= self.gen_file {
            return None;
        }
        let out = &mut self.hir.generated_file;
        if out.is_empty() {
            out.push_str(
                "// The code the compiler writes for the annotations of this program's types.\n\
                 // It is written again at each build, for the debugger to show: changing it changes nothing.\n",
            );
        }
        out.push_str(&format!("\n// {} · {what}\n", self.hir.adts[owner.0 as usize].name));
        let base = out.len() as i64;
        out.push_str(text);
        if !text.ends_with('\n') {
            out.push('\n');
        }
        Some(base)
    }
}

pub(crate) fn collect_with(files: &[Parse], layout: &crate::Layout<'_>, tys: crate::TyTable) -> Cx {
    // `@HttpClient` and `@Repository` traits get a generated class
    // (chapters 24.5 and 24.6).
    let written: Vec<usize> = files.iter().map(|p| usize::from(p.syntax().text_range().end())).collect();
    // What `@When` leaves out of this build (chapter 12.7).
    crate::facts::set_projects(layout.file_scope, layout.scopes);
    let (kept, when_errors) =
        crate::when::without_excluded(files, &crate::when::Build::current(layout.tests.is_some()));
    let files: &[Parse] = kept.as_deref().unwrap_or(files);
    // The types and declarations annotations generate (chapter 13.9).
    let (made, made_errors, declared) = crate::declared::with_declared(files);
    let files: &[Parse] = made.as_deref().unwrap_or(files);
    let (augmented, mut generated_errors, inherited) = crate::web::with_generated(files);
    generated_errors.splice(0..0, when_errors.into_iter().chain(made_errors));
    let files: &[Parse] = augmented.as_deref().unwrap_or(files);
    // `@Differentiable` functions get their derivatives (chapter 27.8).
    let derived = crate::diff::with_derivatives(files);
    let files: &[Parse] = match &derived {
        Some((out, errors)) => {
            generated_errors.extend(errors.iter().map(|(f, (r, m))| (*f, *r, m.clone())));
            out
        }
        None => files,
    };
    // `@Fused` functions call their kernel (chapter 27.6).
    let fused = crate::fused::with_kernels(files);
    let files: &[Parse] = match &fused {
        Some((out, errors)) => {
            generated_errors.extend(errors.iter().map(|(f, (r, m))| (*f, *r, m.clone())));
            out
        }
        None => files,
    };
    // Test doubles (chapter 19.7), in test builds alone.
    let doubled = layout.tests.and_then(|t| crate::doubles::with_doubles(files, layout.packages, &t.test_files));
    let files: &[Parse] = match &doubled {
        Some((out, errors)) => {
            generated_errors.extend(errors.iter().cloned());
            out
        }
        None => files,
    };
    let mut cx = Cx {
        hir: Hir { tys, declared, ..Hir::default() },
        incr: Default::default(),
        unproved_lint: None,
        unproved: Vec::new(),
        callers: Default::default(),
        unread_clauses: Vec::new(),
        cond_parts: HashMap::new(),
        unread_conds: Vec::new(),
        asking: Vec::new(),
        fields_known: false,
        diags: Vec::new(),
        pkgs: crate::packages::Packages::with_scopes(layout),
        members: Vec::new(),
        member_vis: Vec::new(),
        member_owner: Vec::new(),
        superclasses: HashMap::new(),
        adt_nodes: HashMap::new(),
        trait_states: HashMap::new(),
        trait_field_vis: HashMap::new(),
        adt_pkg: Vec::new(),
        read_only: Default::default(),
        after_any: false,
        late_shared: Vec::new(),
        sources: Vec::new(),
        private: Default::default(),
        ret_state: Vec::new(),
        checked: Vec::new(),
        scope: Vec::new(),
        pending_bounds: Vec::new(),
        pending_defaults: HashMap::new(),
        resolving_defaults: Vec::new(),
        bound_self: None,
        some_params: None,
        cond_at: None,
        facts_at: None,
        fact_decls: Vec::new(),
        fact_uses: Vec::new(),
        fact_gives: Vec::new(),
        cond_found: None,
        noted: None,
        dyn_warned: Default::default(),
        hidden: None,
        pending_dyn: Vec::new(),
        extensions: HashMap::new(),
        setters: HashMap::new(),
        tests: layout.tests.cloned(),
        public_only: files.iter().map(|p| public_api_only(&p.tree())).collect(),
        in_test_body: false,
        swaps: HashMap::new(),
        in_generated_body: false,
        in_generated_code: false,
        written,
        remote_tasks: Vec::new(),
        held_diags: Vec::new(),
        meta_types: Vec::new(),
        composed: HashMap::new(),
        layers: HashMap::new(),
        signatures: Default::default(),
        inherited_signatures: HashMap::new(),
        wires: Vec::new(),
        test_items: HashMap::new(),
        derived_formats: Vec::new(),
        pending_annotations: Vec::new(),
        adt_spans: HashMap::new(),
        trait_spans: Vec::new(),
        builders: Vec::new(),
        repeats_types: false,
        lambda_impls: HashMap::new(),
        lambda_classes: Vec::new(),
        soas: Vec::new(),
        view_types: HashMap::new(),
        view_ats: HashMap::new(),
        func_views: HashMap::new(),
        synthetic: HashMap::new(),
        wrap_bodies: Default::default(),
        quoted_at: HashMap::new(),
        gen_place: HashMap::new(),
        gen_types: HashMap::new(),
        gen_entries: HashMap::new(),
        gen_file: files.len(),
        reflect: Default::default(),
        constrained: Default::default(),
        trait_extends: Vec::new(),
        primitive_impls: Vec::new(),
        builtin_written: Default::default(),
        builtin_extends: Vec::new(),
        aliases: Vec::new(),
        nested: HashMap::new(),
        trait_statics: HashMap::new(),
        nested_in: HashMap::new(),
        trait_nested: HashMap::new(),
        trait_nested_in: HashMap::new(),
        in_trait: None,
        nested_traits: HashMap::new(),
        trait_outer: HashMap::new(),
        inherited,
        applies: Vec::new(),
        finishes: Vec::new(),
        type_wraps: HashMap::new(),
        unwrapped: HashMap::new(),
        check_templates: Default::default(),
        check_args: HashMap::new(),
        registries: Vec::new(),
    };
    for (file, range, message) in generated_errors {
        cx.error(file, range, message, None);
    }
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
                && !is_statement(decl.kind())
                && child(&decl, RECEIVER).is_none()
            {
                // Annotations have names of their own: `@Range` beside the
                // type `Range`.
                let name = if decl.kind() == ANNOTATION_DECL { format!("@{name}") } else { name };
                cx.pkgs.vis[pkg].entry(name).or_insert((vis_of(&decl), file));
            }
        }
    }
    crate::packages::read_imports(&mut cx, files);

    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls().filter(|d| d.kind() == FACT_DECL) {
            crate::named::declare(&mut cx, file, &decl);
        }
    }
    let loaded = |f: &crate::named::FactDef| f.name == "Loaded" && cx.pkgs.names[f.pkg] == "std.sql";
    cx.hir.loaded_fact = cx.hir.named_facts.iter().position(loaded).map(|i| i as u32);
    // Traits and types first, so that signatures can name ones declared
    // later.
    let mut traits = Vec::new();
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
            let Some((name, range)) = name_of(&decl) else { continue };
            if !declare(&mut cx, file, &name, range) {
                continue;
            }
            let id = push_trait(&mut cx, file, &decl, name.clone());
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
                FUN_DECL => {
                    declare_view_type(&mut cx, file, &decl, &mut adts);
                    continue;
                }
                _ => continue,
            };
            let Some(id) = declare_adt(&mut cx, file, &decl, kind) else { continue };
            crate::foreign::read_repr(&mut cx, file, &decl, id, kind);
            // `@Builder` (chapter 4.8): a value type declared next to it.
            let builder = (kind != AdtKind::Enum).then(|| crate::derive::builder_decl(&mut cx, file, &decl)).flatten();
            adts.push(AdtSyntax { id, file, node: decl.clone() });
            if let Some(node) = builder
                && let Some(b) = declare_adt(&mut cx, file, &node, AdtKind::Value)
            {
                let at = name_of(&decl).map_or(decl.text_range(), |(_, r)| r);
                cx.builders.push((b, id, at));
                cx.hir.generated.push((id, node.text().to_string()));
                let whole = node.ancestors().last().map_or_else(|| node.text().to_string(), |r| r.text().to_string());
                if let Some(base) = cx.write_generated(file, id, "@Builder", &whole) {
                    cx.gen_types.insert(b, base);
                    if let Some(entry) = annotation_range(&decl, "Builder") {
                        cx.gen_entries.insert(b, entry);
                    }
                }
                adts.push(AdtSyntax { id: b, file, node });
            }
            declare_nested(&mut cx, file, &decl, id, &mut adts);
            // `@Soa` (chapter 4.8): the columns of a value type, declared
            // next to it.
            match crate::derive::soa_decl(&decl, kind) {
                Some(Ok(node)) => {
                    if let Some(b) = declare_adt(&mut cx, file, &node, AdtKind::Value) {
                        let at = name_of(&decl).map_or(decl.text_range(), |(_, r)| r);
                        cx.soas.push((b, id, at));
                        cx.hir.generated.push((id, node.text().to_string()));
                        let whole =
                            node.ancestors().last().map_or_else(|| node.text().to_string(), |r| r.text().to_string());
                        if let Some(base) = cx.write_generated(file, id, "@Soa", &whole) {
                            cx.gen_types.insert(b, base);
                            if let Some(entry) = annotation_range(&decl, "Soa") {
                                cx.gen_entries.insert(b, entry);
                            }
                        }
                        adts.push(AdtSyntax { id: b, file, node });
                    }
                }
                Some(Err((range, why, help))) => cx.error(file, range, why, (!help.is_empty()).then_some(help)),
                None => {}
            }
        }
    }
    // The types annotations generated inside others (13.9), each in an
    // `extend` block after what its file has written.
    if !cx.hir.declared.is_empty() {
        for (file, parse) in prelude_first(files) {
            let blocks: Vec<SyntaxNode> =
                parse.tree().decls().filter(|d| d.kind() == EXTEND_DECL && cx.is_generated(file, d)).collect();
            for decl in blocks {
                let named = decl.children().find(|n| is_type_node(n.kind())).and_then(|t| child(&t, PATH));
                let Some(name) = named.and_then(|p| child(&p, NAME_REF)).map(|n| n.text().to_string()) else {
                    continue;
                };
                let own = adts.iter().find(|a| {
                    a.file == file && !cx.nested_in.contains_key(&a.id) && cx.hir.adts[a.id.0 as usize].name == name
                });
                if let Some(outer) = own.map(|a| a.id) {
                    declare_nested(&mut cx, file, &decl, outer, &mut adts);
                }
            }
        }
    }
    // The types declared inside a trait (5.2), after every other type.
    for (id, file, decl) in &traits {
        declare_trait_nested(&mut cx, *file, decl, *id, &mut adts);
    }
    // A trait a lambda can implement (5.3): its hidden class, declared
    // next to it.
    for (id, file, decl) in &traits {
        let Some(text) = crate::derive::lambda_impl_decl(decl) else { continue };
        let parse = dovy_syntax::parse(&text);
        if !parse.errors().is_empty() {
            continue;
        }
        let Some(node) = parse.tree().decls().find(|d| d.kind() == CLASS_DECL) else { continue };
        let diags = cx.diags.len();
        if let Some(b) = declare_adt(&mut cx, *file, &node, AdtKind::Class) {
            let at = name_of(decl).map_or(decl.text_range(), |(_, r)| r);
            // Its type parameters are the trait's, whose errors are
            // reported there: it says nothing, and is not used.
            if cx.diags.len() == diags {
                cx.lambda_impls.insert(*id, b);
            }
            cx.diags.truncate(diags);
            cx.lambda_classes.push(b);
            cx.hir.lambda_classes_unused.insert(b);
            cx.view_ats.insert(b, at);
            adts.push(AdtSyntax { id: b, file: *file, node });
        }
    }
    // The traits declared inside a type (4.6), and the types inside them.
    let mut i = 0;
    while i < adts.len() {
        let (outer, file, node) = (adts[i].id, adts[i].file, adts[i].node.clone());
        i += 1;
        let Some(body) = child(&node, BODY) else { continue };
        for m in body.children().filter(|m| m.kind() == TRAIT_DECL) {
            let Some((name, range)) = name_of(&m) else { continue };
            let outer_name = cx.hir.adts[outer.0 as usize].name.clone();
            if cx.nested.contains_key(&(outer, name.clone())) || cx.nested_traits.contains_key(&(outer, name.clone())) {
                cx.error(file, range, format!("`{name}` is declared twice in `{outer_name}`"), None);
                continue;
            }
            let id = push_trait(&mut cx, file, &m, format!("{outer_name}.{name}"));
            cx.nested_traits.insert((outer, name), id);
            cx.trait_outer.insert(id, (outer, !matches!(vis_of(&m), Vis::Private)));
            declare_trait_nested(&mut cx, file, &m, id, &mut adts);
            traits.push((id, file, m));
        }
    }
    // Type aliases, once every type and trait has its name: each is
    // resolved when first named, so one may name another declared later.
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls().filter(|d| d.kind() == TYPE_ALIAS) {
            let Some((name, range)) = name_of(&decl) else { continue };
            if !declare(&mut cx, file, &name, range) {
                continue;
            }
            let generics = type_params(&mut cx, file, &decl);
            let id = cx.aliases.len();
            cx.aliases.push(Alias {
                name: name.clone(),
                file,
                node: decl.clone(),
                generics,
                ty: None,
                busy: false,
                cond: None,
                parts: Within::default(),
            });
            cx.insert_item(file, name, Item::Alias(id));
        }
    }
    for id in 0..cx.aliases.len() {
        cx.alias_type(id);
    }
    crate::named::read(&mut cx);

    // The annotations before the functions: whether one wraps what it is
    // written on says how the types there are read.
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls().filter(|d| d.kind() == ANNOTATION_DECL) {
            annotations::declare(&mut cx, file, &decl);
        }
    }

    let mut next_test = 0;
    for (file, parse) in prelude_first(files) {
        for decl in parse.tree().decls() {
            match decl.kind() {
                VALUE_DECL | CLASS_DECL | ENUM_DECL | TRAIT_DECL | TYPE_ALIAS => {}
                FUN_DECL => {
                    if let Some(m) = modifiers(&decl).into_iter().find(|m| m.kind() != UNSAFE_KW) {
                        cx.not_yet(file, m.text_range(), &format!("`{}` on a function", m.text()));
                        continue;
                    }
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if child(&decl, RECEIVER).is_some() {
                        if let Some(id) = fun_signature(&mut cx, file, &decl, name.clone(), FuncKind::Free, None, false)
                        {
                            annotations::note(&mut cx, file, &decl, Annotated::Func(id), Target::Function);
                            add_extension(&mut cx, file, &decl, name, range, id);
                        }
                        continue;
                    }
                    let view = cx.view_types.get(&(cx.pkgs.pkg_of(file), name.clone())).copied();
                    if view.is_none() && !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    if let Some(id) = fun_signature(&mut cx, file, &decl, name.clone(), FuncKind::Free, None, false) {
                        annotations::note(&mut cx, file, &decl, Annotated::Func(id), Target::Function);
                        cx.insert_item(file, name.clone(), Item::Func(id));
                        if crate::kernel::is_kernel(&decl) {
                            crate::kernel::expand(&mut cx, file, &decl, id);
                        }
                        crate::kernel::check_backend_only(&mut cx, file, &decl);
                        if crate::kernel::is_op_part(&decl) {
                            if decl
                                .children()
                                .filter(|n| n.kind() == ANNOTATION)
                                .any(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Op"))
                            {
                                crate::kernel::expand_op(&mut cx, file, &decl, id);
                            }
                            crate::kernel::check_op_part(&mut cx, file, &decl);
                        }
                        if let Some(adt) = view {
                            cx.func_views.insert(id, adt);
                        }
                        let runner = cx.tests.as_ref().and_then(|t| t.runner);
                        let entry = match runner {
                            Some(r) => file == r && name == "__main",
                            None => name == "main" && cx.pkgs.names[cx.pkgs.pkg_of(file)].is_empty(),
                        };
                        if entry {
                            cx.hir.entry = Some(entry_of(&mut cx, file, &decl, id));
                        }
                    }
                }
                CONST_DECL => {
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    let mut cond = Within::default();
                    let (ret, state) = match written_type(&decl) {
                        Some(t) => {
                            let (t, c) = cx.resolve_whole(file, &t, None);
                            cond = c;
                            (t, RetState::Known)
                        }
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
                    keep_cond(&mut cx, id, &cond, false);
                    annotations::note(&mut cx, file, &decl, Annotated::Func(id), Target::Constant);
                    cx.insert_item(file, name, Item::Const(id));
                }
                ANNOTATION_DECL => {}
                EXTEND_DECL => extend_block(&mut cx, file, &decl),
                PROPERTY => {
                    let Some((name, range)) = name_of(&decl) else { continue };
                    // The parser reports a top-level property without a receiver.
                    let Some(t) = child(&decl, RECEIVER).and_then(|r| r.children().find(|n| is_type_node(n.kind())))
                    else {
                        continue;
                    };
                    let (recv, whole) = if decl.children().any(|n| n.kind() == ANNOTATION) {
                        (cx.resolve_type(file, &t, None), Within::default())
                    } else {
                        cx.resolve_whole(file, &t, None)
                    };
                    let owner = cx.show(recv);
                    let kind = FuncKind::Extension { recv, getter: true };
                    let id = property_signature(&mut cx, file, &decl, &owner, kind, None, false);
                    keep_param(&mut cx, id, crate::conds::RECEIVER, &whole);
                    annotations::note(&mut cx, file, &decl, Annotated::Func(id), Target::Property);
                    add_extension(&mut cx, file, &decl, name, range, id);
                }
                LET_DECL if modifiers(&decl).iter().any(|t| t.text() == "comptime") => {
                    crate::wrap::comptime_let(&mut cx, file, &decl)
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
                LET_DECL if token(&decl, LET_KW).is_some() => lazy_let(&mut cx, file, &decl),
                // Read by `packages::read_imports`.
                IMPORT | FACT_DECL => {}
                // Test code is compiled only by `dovy test` (chapter 19.1).
                TEST_DECL | BENCH_DECL if cx.tests.is_none() => {}
                TEST_DECL | BENCH_DECL => {
                    test_decl(&mut cx, file, &decl, next_test);
                    next_test += 1;
                }
                // The body of a script's `main`, below.
                kind if is_statement(kind) => {}
                kind => cx.not_yet(file, decl.text_range(), describe(kind)),
            }
        }
        let stmts: Vec<SyntaxNode> = parse.tree().decls().filter(|d| is_statement(d.kind())).collect();
        if !stmts.is_empty() {
            script_main(&mut cx, file, stmts);
        }
    }

    for (id, file, decl) in &traits {
        trait_members(&mut cx, *id, *file, decl);
    }
    crate::inherit::parents_first(&mut cx, &mut adts);
    for adt in &adts {
        let first = cx.hir.funcs.len();
        let diags = cx.diags.len();
        cx.repeats_types = cx.builders.iter().chain(&cx.soas).any(|b| b.0 == adt.id);
        adt_members(&mut cx, adt);
        cx.repeats_types = false;
        // A trait's hidden class (5.3) whose types do not resolve, such as
        // a type nested in the trait, is not used, and says nothing.
        if cx.lambda_classes.contains(&adt.id) && cx.diags.len() > diags {
            cx.diags.truncate(diags);
            cx.lambda_impls.retain(|_, b| *b != adt.id);
        }
        // The members of a generated type take the place of what asked
        // for it.
        let asked = cx.builders.iter().chain(&cx.soas).find(|b| b.0 == adt.id).map(|b| b.2);
        if let Some(at) = asked.or_else(|| cx.view_ats.get(&adt.id).copied()) {
            let base = cx.gen_types.get(&adt.id).copied();
            // In a build that writes the generated file, a member starts
            // at the annotation that asked for it: a breakpoint on that
            // line stops in each of them.
            let entry = cx.gen_entries.get(&adt.id).copied().unwrap_or(at);
            for f in first..cx.hir.funcs.len() {
                cx.synthetic.insert(FuncId(f as u32), at);
                cx.hir.funcs[f].span.range = if base.is_some() { entry } else { at };
                if let Some(base) = base {
                    cx.gen_place.insert(FuncId(f as u32), base);
                }
            }
        }
    }
    for (file, decl, adt) in std::mem::take(&mut cx.trait_extends) {
        extend_with_traits(&mut cx, file, &decl, adt);
    }
    for (file, decl, recv, own) in std::mem::take(&mut cx.builtin_extends) {
        extend_builtin(&mut cx, file, &decl, recv, own);
    }
    crate::inherit::finish(&mut cx, &adts);
    cx.fields_known = true;
    // A clause reads the fields a type parameter has by its bounds.
    resolve_bounds(&mut cx);
    crate::contracts::fields::read_all(&mut cx);
    crate::check::opaque::resolve(&mut cx);
    crate::contracts::inherit(&mut cx);
    crate::conds::inherit(&mut cx);
    // Defaults no reference needed are still checked.
    let mut left: Vec<ParamId> = cx.pending_defaults.keys().copied().collect();
    left.sort();
    for p in left {
        cx.param_default(p);
    }
    for (name, slot) in [("Show", 0), ("Eq", 1), ("Hash", 2), ("Ord", 3)] {
        if let Some(Item::Trait(id)) = cx.prelude_item(name) {
            let slots = [&mut cx.hir.show_trait, &mut cx.hir.eq_trait, &mut cx.hir.hash_trait, &mut cx.hir.ord_trait];
            *slots.into_iter().nth(slot).unwrap() = Some(id);
        }
    }
    if let Some(Item::Trait(id)) = cx.prelude_item("CLayout") {
        cx.hir.c_layout_trait = Some(id);
    }
    // `Ord.compare` has a body for primitives only: a type writes its own.
    if let Some(ord) = cx.hir.ord_trait
        && let Some(m) = cx.hir.traits[ord.0 as usize].members.first_mut()
    {
        m.required = true;
    }
    annotations::resolve(&mut cx);
    crate::named::vouch(&mut cx);
    crate::named::check(&mut cx);
    crate::formats::check(&mut cx);
    crate::packages::check_imports(&mut cx);
    check_extensions(&mut cx);
    cx.hir.prelude_file = files.len().saturating_sub(1);
    if let Some(Item::Adt(id)) = &cx.prelude_item("Provider") {
        cx.hir.provider = Some(*id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("__Indirect") {
        cx.hir.indirect = Some(*id);
    }
    // A C function pointer is safe to share (chapter 15.3), which the
    // check of shared classes needs to know before `foreign::collect`.
    if let Some(Item::Adt(a)) = cx.prelude_item("CFunction") {
        cx.hir.cfn = Some(a);
    }
    check_shared(&mut cx, &adts);
    cx.check_dyn();
    check_value_cycles(&mut cx, &adts);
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
    cx.hir.tuples = (2..=MAX_TUPLE)
        .filter_map(|n| match cx.prelude_item(&format!("Tuple{n}")) {
            Some(Item::Adt(id)) => Some(id),
            _ => None,
        })
        .collect();
    if let Some(Item::Adt(id)) = &cx.prelude_item("Lazy") {
        cx.hir.lazy = Some(*id);
    }

    if let Some(Item::Adt(id)) = &cx.prelude_item("Dynamic") {
        cx.hir.dynamic = Some(*id);
        // Shown, and reflected on, as it is written.
        cx.hir.adts[id.0 as usize].name = "dyn".into();
    }
    if let Some(Item::Trait(id)) = &cx.prelude_item("Anything") {
        cx.hir.anything = Some(*id);
    }
    if let Some(Item::Func(id)) = &cx.prelude_item("__sublist") {
        cx.hir.sublist = Some(*id);
    }
    if let Some(Item::Func(id)) = &cx.prelude_item("concatLists") {
        cx.hir.concat_lists = Some(*id);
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
    for (name, op) in [
        ("Add", Operator::Bin(BinOp::Add)),
        ("Sub", Operator::Bin(BinOp::Sub)),
        ("Mul", Operator::Bin(BinOp::Mul)),
        ("Div", Operator::Bin(BinOp::Div)),
        ("Rem", Operator::Bin(BinOp::Rem)),
        ("MatMul", Operator::Bin(BinOp::MatMul)),
        ("Pow", Operator::Bin(BinOp::Pow)),
        ("BitAnd", Operator::Bin(BinOp::BitAnd)),
        ("BitOr", Operator::Bin(BinOp::BitOr)),
        ("BitXor", Operator::Bin(BinOp::BitXor)),
        ("Shl", Operator::Bin(BinOp::Shl)),
        ("Shr", Operator::Bin(BinOp::Shr)),
        ("Neg", Operator::Un(UnOp::Neg)),
        ("BitNot", Operator::Un(UnOp::BitNot)),
    ] {
        if let Some(Item::Trait(id)) = cx.prelude_item(name) {
            cx.hir.operator_traits.push((id, op));
        }
    }
    if let Some(Item::Adt(id)) = cx.prelude_item("Simd") {
        cx.hir.simd = Some(id);
    }
    if let Some(Item::Adt(id)) = cx.prelude_item("Mask") {
        cx.hir.mask = Some(id);
    }
    if let Some(Item::Adt(id)) = &cx.prelude_item("Array") {
        let def = &cx.hir.adts[id.0 as usize];
        if def.kind == AdtKind::Value
            && def.fields.is_empty()
            && def.generics.len() == 2
            && cx.hir.params[def.generics[1].0 as usize].size
        {
            cx.hir.array = Some(*id);
        }
    }
    // Generated members, once the prelude's types are known (chapter 4.8).
    let mut shown: Vec<(AdtId, usize, TextRange)> =
        adts.iter().filter_map(|a| name_of(&a.node).map(|(_, range)| (a.id, a.file, range))).collect();
    // `Result` has no declaration to point at: the start of the prelude.
    if let Some(r) = cx.hir.result {
        shown.push((r, files.len().saturating_sub(1), TextRange::empty(0.into())));
    }
    crate::derive::reflectable(&mut cx, &adts);
    crate::derive::equality(&mut cx, &shown);
    crate::derive::orders(&mut cx, &shown);
    crate::derive::defaults(&mut cx, &shown);
    crate::derive::builders(&mut cx);
    crate::derive::shows(&mut cx, &shown);
    crate::inherit::open_shows(&mut cx, &adts);
    crate::derive::enum_members(&mut cx, &shown);
    // Only a program that writes `dyn` somewhere, or reflects while it runs,
    // reaches methods by name.
    if !cx.hir.reflected.is_empty() || files.iter().any(|p| p.syntax().descendants().any(|n| n.kind() == DYN_TYPE)) {
        crate::derive::dyn_calls(&mut cx, &shown);
    }
    crate::derive::remote_calls(&mut cx, &adts);
    if let Some(Item::Adt(id)) = &cx.prelude_item("TypeKind") {
        cx.hir.type_kind = Some(*id);
    }
    check_tasks(&mut cx, &adts);
    crate::foreign::collect(&mut cx);
    crate::signatures::generate(&mut cx);
    crate::web::controllers(&mut cx);
    crate::graphql::schemas(&mut cx);
    crate::tx::transactional(&mut cx, &adts);
    crate::inject::wire(&mut cx, files);
    // A `lazy let` that a test stubs is read through the function
    // generated beside it (19.7).
    if cx.tests.is_some() {
        for i in 0..cx.hir.funcs.len() {
            let (name, file) = (cx.hir.funcs[i].name.clone(), cx.hir.funcs[i].span.file);
            if let Some(of) = name.strip_prefix("__stubread_")
                && let Some(Item::Const(getter)) = cx.lookup(file, of)
            {
                cx.hir.stub_readers.insert(getter, FuncId(i as u32));
            }
        }
    }
    crate::swaps::read(&mut cx, files);
    crate::wrap::generate(&mut cx);
    crate::doubles::redirect(&mut cx);
    crate::quote::finish(&mut cx);
    crate::reflect::detect(&mut cx);
    cx
}

/// The prelude's shared classes that give the items they are sent to other
/// fibers, with the ones they keep them in.
const HANDS_ITEMS: [&str; 9] = [
    "Channel",
    "ChannelItems",
    "ChannelWaits",
    "Broadcast",
    "BroadcastSubs",
    "SubBuffer",
    "Signal",
    "SignalState",
    "SignalView",
];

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
        for (index, (field, ty, mutable)) in fields.into_iter().enumerate() {
            // The hidden field of a `lazy let` has its name and a suffix.
            let lazy = field.strip_suffix("$lazy");
            let Some(node) = field_node(&a.node, lazy.unwrap_or(&field)) else { continue };
            let range = name_of(&node).map(|n| n.1).unwrap_or(node.text_range());
            // A type its initializer gives is known once that is checked
            // (`shared_fields`).
            if ty == Ty::Error || lazy.is_some() {
                cx.late_shared.push((a.id, index, a.file, range));
            } else {
                // The prelude's task scope keeps its tasks under its lock,
                // and awaits or cancels them only once taken out (11.3).
                let held_task = a.file == cx.hir.prelude_file && name == "ScopeTasks";
                if !held_task && !cx.hir.shareable(ty) {
                    not_shareable(cx, a.file, range, &name, ty);
                } else if !held_task && cx.hir.shareable_at_sight(ty).is_none() {
                    // What it holds may have a field without a written type.
                    cx.late_shared.push((a.id, index, a.file, range));
                }
            }
            // A `lazy let` is changed by its getter only, a method.
            if mutable && lazy.is_none() && matches!(vis_of(&node), Vis::Pub | Vis::Internal | Vis::Protected) {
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

fn not_shareable(cx: &mut Cx, file: usize, range: TextRange, class: &str, ty: Ty) {
    let shown = cx.hir.show(ty);
    let help = crate::gohandles::help(&cx.hir, ty);
    cx.error(
        file,
        range,
        format!("a field of the `shared class` `{class}` must be safe to share, and `{shown}` is not"),
        Some(help.unwrap_or("use a `shared class`, a value, or a collection of them").into()),
    );
}

/// `check_shared` for the fields whose type is known only once every body
/// is checked: those without a written type, and `lazy let`s.
pub(crate) fn shared_fields(cx: &mut Cx) {
    for (id, index, file, range) in std::mem::take(&mut cx.late_shared) {
        let def = cx.hir.adt(id);
        let field = &def.fields[index];
        // A `lazy let` of type `T` is kept as a `List<T>`.
        let ty = match cx.hir.adt_of(field.ty) {
            Some((_, args)) if field.name.ends_with("$lazy") => args[0],
            _ => field.ty,
        };
        let name = def.name.clone();
        if !cx.hir.shareable(ty) {
            not_shareable(cx, file, range, &name, ty);
        }
    }
}

/// The syntax of the field `name` of a type declaration.
/// A `Task` belongs to the block that started it: it is not stored in a
/// field nor returned (chapter 11.3). Long-lived work
/// goes to a `TaskScope`. The prelude's scope keeps its own tasks.
fn check_tasks(cx: &mut Cx, adts: &[AdtSyntax]) {
    let Some(task) = cx.hir.task else { return };
    let prelude = cx.hir.prelude_file;
    let help = "await it in the block that started it, or start long-lived work with `TaskScope.spawn`";
    for a in adts {
        if a.file == prelude {
            continue;
        }
        let def = &cx.hir.adts[a.id.0 as usize];
        let name = def.name.clone();
        let fields: Vec<(String, Ty)> = def
            .fields
            .iter()
            .chain(def.variants.iter().flat_map(|v| v.fields.iter()))
            .map(|f| (f.name.clone(), f.ty))
            .collect();
        for (field, ty) in fields {
            if !holds_task(cx, task, ty, &mut Vec::new()) {
                continue;
            }
            let node = field_node(&a.node, &field).unwrap_or_else(|| a.node.clone());
            let range = name_of(&node).map(|n| n.1).unwrap_or(node.text_range());
            let shown = cx.hir.show(ty);
            cx.error(
                a.file,
                range,
                format!("the field `{field}` of `{name}` holds a `Task` (`{shown}`): a task cannot outlive the block that started it"),
                Some(help.into()),
            );
        }
    }
    // A `lazy let` is read from any fiber: its type is checked as shared.
    let lazy: Vec<FuncId> = cx.hir.lazy_lets.iter().flat_map(|(g, i)| [*g, *i]).collect();
    let funcs: Vec<(String, Ty, crate::Span)> = cx
        .hir
        .funcs
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            f.span.file != prelude && !matches!(f.kind, FuncKind::Ctor { .. }) && !lazy.contains(&FuncId(*i as u32))
        })
        .map(|(_, f)| (f.name.clone(), f.ret, f.span))
        .collect();
    for (name, ret, span) in funcs {
        if !holds_task(cx, task, ret, &mut Vec::new()) {
            continue;
        }
        let shown = cx.hir.show(ret);
        cx.error(
            span.file,
            span.range,
            format!("`{name}` returns a `Task` (`{shown}`): a task cannot outlive the block that started it"),
            Some(help.into()),
        );
    }
}

/// Whether a value of `ty` holds a `Task`: the task, or a value, list,
/// map or nullable type holding one.
fn holds_task(cx: &mut Cx, task: AdtId, ty: Ty, seen: &mut Vec<Ty>) -> bool {
    if seen.contains(&ty) {
        return false;
    }
    seen.push(ty);
    if let Some(inner) = cx.hir.tys.inner(ty) {
        return holds_task(cx, task, inner, seen);
    }
    let Some((id, args)) = cx.hir.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return false };
    if id == task {
        return true;
    }
    args.into_iter().any(|t| holds_task(cx, task, t, seen))
}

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
        cx.hir.params.push(GenericParam { name: name.into(), bounds: Vec::new(), default: None, size: false });
    }
    let variant = |name: &str, field: &str, p: ParamId| VariantDef {
        name: name.into(),
        fields: vec![FieldDef {
            name: field.into(),
            ty: Ty::Param(p),
            mutable: true,
            weak: false,
            cond: None,
            parts: Within::default(),
        }],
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
        trusted: false,
        confined: false,
        open: false,
        parent: None,
        inherited: 0,
    });
    cx.hir.result = Some(id);
    cx.members.push(HashMap::from([("Ok".to_string(), Member::Variant(0)), ("Err".to_string(), Member::Variant(1))]));
    cx.member_vis.push(HashMap::new());
    cx.member_owner.push(HashMap::new());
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
    // A type parameter's type: weak where the parameter is a class.
    let param = cx.hir.inner(ty).is_some_and(|t| matches!(t, Ty::Param(_)));
    mutable && (class || param || ty == Ty::Error)
}

/// The type parameters a declaration introduces: `<T, U>`.
fn type_params(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> Vec<ParamId> {
    let Some(list) = child(decl, TYPE_PARAMS) else { return Vec::new() };
    let mut out: Vec<ParamId> = Vec::new();
    let mut bounds = Vec::new();
    for tp in list.children().filter(|n| n.kind() == TYPE_PARAM) {
        let Some((name, range)) = name_of(&tp) else { continue };
        let default = tp.children().find(|n| is_type_node(n.kind()));
        if let Some(b) = &default
            && decl.kind() == FUN_DECL
        {
            cx.not_yet(file, b.text_range(), "a default on a function's type parameter");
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
        cx.hir.params.push(GenericParam { name, bounds: Vec::new(), default: None, size: false });
        if let Some(b) = default.filter(|_| decl.kind() != FUN_DECL) {
            let mut scope = cx.scope.clone();
            scope.extend(&out);
            cx.pending_defaults.insert(id, (file, b, scope));
        } else if out.iter().any(|p| cx.pending_defaults.contains_key(p)) {
            let name = cx.hir.params[id.0 as usize].name.clone();
            cx.error(
                file,
                range,
                format!("`{name}` comes after a type parameter with a default, so it needs one too"),
                None,
            );
        }
        out.push(id);
        if let Some(b) = child(&tp, BOUND) {
            // `N: Int`: a compile-time integer (chapter 2.8).
            let written: Vec<SyntaxNode> = b.children().filter(|n| is_type_node(n.kind())).collect();
            if written.iter().any(|t| t.text() == "Int") {
                if written.len() > 1 {
                    cx.error(
                        file,
                        b.text_range(),
                        format!("`{}` is a compile-time integer, which takes no trait bounds", tp_name(cx, id)),
                        None,
                    );
                }
                if decl.kind() == TRAIT_DECL {
                    cx.not_yet(file, tp.text_range(), "a compile-time integer parameter on a trait");
                }
                cx.hir.params[id.0 as usize].size = true;
            } else {
                bounds.push((id, b));
            }
        }
    }
    let mut scope = cx.scope.clone();
    scope.extend(&out);
    for (id, b) in bounds {
        cx.pending_bounds.push((id, file, b, scope.clone()));
    }
    out
}

fn tp_name(cx: &Cx, id: ParamId) -> String {
    cx.hir.params[id.0 as usize].name.clone()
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
pub(crate) fn resolve_bounds(cx: &mut Cx) {
    let saved = std::mem::take(&mut cx.scope);
    for (id, file, bound, scope) in std::mem::take(&mut cx.pending_bounds) {
        cx.scope = scope;
        for t in bound.children().filter(|n| is_type_node(n.kind())) {
            cx.bound_self = Some(Ty::Param(id));
            let of_function = bound.ancestors().nth(3).is_some_and(|d| d.kind() == FUN_DECL);
            cx.facts_at = of_function.then(|| (file, t.text_range()));
            let tr = cx.resolve_trait_ref(file, &t, None);
            cx.facts_at = None;
            cx.bound_self = None;
            if of_function {
                crate::named::bound(cx, file, &t, id);
            }
            if let Some(tr) = tr {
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
    // A bound brings the traits its trait extends (chapter 5.2): `T:
    // Collection<Int>` is also `T: Iterable<Int>`. A trait's `Self` too.
    for i in 0..cx.hir.params.len() {
        let bounds = cx.hir.params[i].bounds.clone();
        let mut all = bounds.clone();
        for b in &bounds {
            for s in cx.hir.with_supers(b, Some(Ty::Param(ParamId(i as u32)))).into_iter().skip(1) {
                if !all.iter().any(|a| a.trait_ == s.trait_) {
                    all.push(s);
                }
            }
        }
        cx.hir.params[i].bounds = all;
    }
}

/// Declare the value, class or enum `decl`.
fn declare_adt(cx: &mut Cx, file: usize, decl: &SyntaxNode, kind: AdtKind) -> Option<AdtId> {
    let (name, range) = name_of(decl)?;
    if !declare(cx, file, &name, range) {
        return None;
    }
    let id = push_adt(cx, file, decl, kind, name.clone());
    let pkg = cx.pkgs.pkg_of(file);
    cx.pkgs.vis[pkg].entry(name.clone()).or_insert((vis_of(decl), file));
    cx.insert_item(file, name, Item::Adt(id));
    Some(id)
}

/// A `@View` function `F` declares a handle type `F` too (chapter 30.2),
/// and so does a built-in component marked `@Component`:
/// a class without fields, named in type positions (`byType<F>()`,
/// `ref<F>()`) while `F` in a value position stays the function. It is
/// declared with the types, so a signature may name it before the
/// function is declared.
fn declare_view_type(cx: &mut Cx, file: usize, decl: &SyntaxNode, adts: &mut Vec<AdtSyntax>) {
    let view = decl.children().filter(|n| n.kind() == ANNOTATION).any(|a| {
        a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "View" || p.text() == "Component")
    });
    if !view || child(decl, RECEIVER).is_some() {
        return;
    }
    let Some((name, range)) = name_of(decl) else { return };
    if !declare(cx, file, &name, range) {
        return;
    }
    let exposed = match exposed_of(decl) {
        Some(e) => match e.members {
            Ok(m) => m,
            Err((range, message)) => {
                cx.error(file, range, message, None);
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    let text = view_type_text(&name, &exposed);
    let parse = dovy_syntax::parse(&text);
    let Some(node) = parse.tree().decls().find(|d| d.kind() == CLASS_DECL) else { return };
    let id = push_adt(cx, file, &node, AdtKind::Class, name.clone());
    let pkg = cx.pkgs.pkg_of(file);
    cx.pkgs.vis[pkg].entry(name.clone()).or_insert((vis_of(decl), file));
    cx.insert_item(file, name.clone(), Item::Adt(id));
    // The name the code of an `expose { }` block makes the handle by.
    cx.insert_item(file, format!("__dovy_view_{name}"), Item::Adt(id));
    cx.view_types.insert((pkg, name), id);
    cx.view_ats.insert(id, range);
    adts.push(AdtSyntax { id, file, node });
}

/// A member an `expose { }` block publishes (30.2): a function, with its
/// parameters and result, or a value with its type.
#[derive(Clone, Debug)]
pub(crate) struct ExposedMember {
    pub fun: bool,
    pub name: String,
    pub params: Vec<(String, String)>,
    pub ty: String,
}

/// The `expose { }` block of a component's body: the call, the block, and
/// what it declares, or the first thing it may not hold.
pub(crate) struct ExposeBlock {
    pub call: SyntaxNode,
    pub lambda: SyntaxNode,
    pub members: Result<Vec<ExposedMember>, (TextRange, String)>,
}

/// The `expose { }` statement at the top of the body of `decl`, if any.
pub(crate) fn exposed_of(decl: &SyntaxNode) -> Option<ExposeBlock> {
    let block = child(&child(decl, FUN_BODY)?, BLOCK)?;
    for stmt in block.children().filter(|n| n.kind() == EXPR_STMT) {
        let Some(call) = child(&stmt, CALL_EXPR) else { continue };
        let callee = child(&call, PATH_EXPR);
        if callee.is_none_or(|c| c.text() != "expose") || child(&call, ARG_LIST).is_some() {
            continue;
        }
        let Some(lambda) = child(&call, LAMBDA) else { continue };
        let mut members = Vec::new();
        let mut problem = None;
        for m in lambda.children() {
            match m.kind() {
                FUN_DECL => {
                    let Some((name, _)) = name_of(&m) else { continue };
                    let mut params = Vec::new();
                    for p in child(&m, PARAM_LIST)
                        .map(|l| l.children().filter(|p| p.kind() == PARAM).collect::<Vec<_>>())
                        .unwrap_or_default()
                    {
                        match (name_of(&p), written_type(&p)) {
                            (Some((n, _)), Some(t)) => params.push((n, t.text().to_string())),
                            _ => {
                                problem = problem.or(Some((
                                    p.text_range(),
                                    "a parameter of an exposed function spells out its type".to_string(),
                                )))
                            }
                        }
                    }
                    let ty = child(&m, RET_TYPE)
                        .and_then(|r| r.children().find(|n| is_type_node(n.kind())))
                        .map_or("Unit".to_string(), |t| t.text().to_string());
                    members.push(ExposedMember { fun: true, name, params, ty });
                }
                LOCAL_DECL if token(&m, LET_KW).is_some() => {
                    let name = child(&m, BIND_PAT).and_then(|b| name_of(&b)).map(|(n, _)| n);
                    match (name, written_type(&m)) {
                        (Some(n), Some(t)) => members.push(ExposedMember {
                            fun: false,
                            name: n,
                            params: Vec::new(),
                            ty: t.text().to_string(),
                        }),
                        _ => {
                            problem = problem.or(Some((
                                m.text_range(),
                                "an exposed value is a `let` with a name and a written type: `let month: Int = ...`"
                                    .to_string(),
                            )))
                        }
                    }
                }
                _ => {
                    problem = problem.or(Some((
                        m.text_range(),
                        "an `expose` block holds only functions and `let` values (30.2)".to_string(),
                    )))
                }
            }
        }
        let members = match problem {
            Some(p) => Err(p),
            None => Ok(members),
        };
        return Some(ExposeBlock { call, lambda, members });
    }
    None
}

/// The text of the handle type of the component `name`: a class with a
/// field for each exposed member and a method for each exposed function.
pub(crate) fn view_type_text(name: &str, members: &[ExposedMember]) -> String {
    let mut fields = Vec::new();
    let mut methods = String::new();
    for m in members {
        if m.fun {
            let types: Vec<&str> = m.params.iter().map(|(_, t)| t.as_str()).collect();
            fields.push(format!("internal let __exposed_{}: ({}) -> {}", m.name, types.join(", "), m.ty));
            let header: Vec<String> = m.params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
            let names: Vec<&str> = m.params.iter().map(|(n, _)| n.as_str()).collect();
            methods.push_str(&format!(
                "    pub fun {}({}): {} = __exposed_{}({})\n",
                m.name,
                header.join(", "),
                m.ty,
                m.name,
                names.join(", ")
            ));
        } else {
            fields.push(format!("pub let {}: {}", m.name, m.ty));
        }
    }
    let ctor = if fields.is_empty() { String::new() } else { format!("({})", fields.join(", ")) };
    format!(
        "class {name}{ctor} : ViewHandle, ViewType {{\n{methods}    static fun fromHandle(h: any ViewHandle): {name}? = h as? {name}\n}}\n"
    )
}

/// The body of a component with an `expose { }` block, as the function
/// `$body` checks it: the block's braces and keyword taken away, so what it
/// declares is in the body's scope, and the handle made at the body's
/// end. Everything keeps its place in the file.
/// With a problem in the block, the block is left out whole, so that only
/// the problem is reported.
pub(crate) fn exposed_body(decl: &SyntaxNode, name: &str, e: &ExposeBlock) -> Option<String> {
    let start = usize::from(decl.text_range().start());
    let mut text: Vec<u8> = decl.text().to_string().into_bytes();
    let mut blank = |r: TextRange| {
        for b in &mut text[usize::from(r.start()) - start..usize::from(r.end()) - start] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        blank(a.text_range());
    }
    let Ok(members) = &e.members else {
        blank(e.call.text_range());
        let mut out = " ".repeat(start);
        out.push_str(std::str::from_utf8(&text).ok()?);
        return Some(out);
    };
    blank(child(&e.call, PATH_EXPR)?.text_range());
    blank(token(&e.lambda, L_BRACE)?.text_range());
    blank(token(&e.lambda, R_BRACE)?.text_range());
    let block = child(&child(decl, FUN_BODY)?, BLOCK)?;
    let close = usize::from(token(&block, R_BRACE)?.text_range().start()) - start;
    let args: Vec<String> = members
        .iter()
        .map(|m| {
            if !m.fun {
                return m.name.clone();
            }
            let names: Vec<&str> = m.params.iter().map(|(n, _)| n.as_str()).collect();
            if names.is_empty() {
                format!("{{ {}() }}", m.name)
            } else {
                format!("{{ {} -> {}({}) }}", names.join(", "), m.name, names.join(", "))
            }
        })
        .collect();
    let made = format!("__expose(__dovy_view_{name}({}))\n", args.join(", "));
    let mut out = " ".repeat(start);
    out.push_str(std::str::from_utf8(&text[..close]).ok()?);
    out.push_str(&made);
    out.push_str(std::str::from_utf8(&text[close..]).ok()?);
    Some(out)
}

/// The types declared in the body of `decl`, the type `outer` (chapter
/// 4.6), and theirs: each is named `Outer.Name`, and seen by its short
/// name inside `outer`.
fn declare_nested(cx: &mut Cx, file: usize, decl: &SyntaxNode, outer: AdtId, adts: &mut Vec<AdtSyntax>) {
    let Some(body) = child(decl, BODY) else { return };
    for m in body.children() {
        let kind = match m.kind() {
            VALUE_DECL => AdtKind::Value,
            CLASS_DECL => AdtKind::Class,
            ENUM_DECL => AdtKind::Enum,
            _ => continue,
        };
        let Some((name, range)) = name_of(&m) else { continue };
        let outer_name = cx.hir.adts[outer.0 as usize].name.clone();
        if cx.nested.contains_key(&(outer, name.clone())) {
            cx.error(file, range, format!("`{name}` is declared twice in `{outer_name}`"), None);
            continue;
        }
        let id = push_adt(cx, file, &m, kind, format!("{outer_name}.{name}"));
        cx.nested.insert((outer, name), id);
        cx.nested_in.insert(id, (outer, !matches!(vis_of(&m), Vis::Private)));
        adts.push(AdtSyntax { id, file, node: m.clone() });
        declare_nested(cx, file, &m, id, adts);
    }
}

/// The types declared in the body of the trait `decl` (chapter 5.2),
/// and theirs: each is named `Trait.Name`, and seen by its short name in
/// the trait's own members.
fn declare_trait_nested(cx: &mut Cx, file: usize, decl: &SyntaxNode, outer: TraitId, adts: &mut Vec<AdtSyntax>) {
    let Some(body) = child(decl, BODY) else { return };
    for m in body.children() {
        let kind = match m.kind() {
            VALUE_DECL => AdtKind::Value,
            CLASS_DECL => AdtKind::Class,
            ENUM_DECL => AdtKind::Enum,
            _ => continue,
        };
        let Some((name, range)) = name_of(&m) else { continue };
        let outer_name = cx.hir.traits[outer.0 as usize].name.clone();
        if cx.trait_nested.contains_key(&(outer, name.clone())) {
            cx.error(file, range, format!("`{name}` is declared twice in `{outer_name}`"), None);
            continue;
        }
        let id = push_adt(cx, file, &m, kind, format!("{outer_name}.{name}"));
        cx.trait_nested.insert((outer, name), id);
        cx.trait_nested_in.insert(id, (outer, !matches!(vis_of(&m), Vis::Private)));
        adts.push(AdtSyntax { id, file, node: m.clone() });
        declare_nested(cx, file, &m, id, adts);
    }
}

/// A new trait named `name`, with its type parameters and `Self`, and
/// without its members.
fn push_trait(cx: &mut Cx, file: usize, decl: &SyntaxNode, name: String) -> TraitId {
    let id = TraitId(cx.hir.traits.len() as u32);
    let generics = type_params(cx, file, decl);
    let self_param = ParamId(cx.hir.params.len() as u32);
    let args = generics.iter().map(|p| Ty::Param(*p)).collect();
    cx.hir.params.push(GenericParam {
        name: "Self".into(),
        bounds: vec![TraitRef { trait_: id, args }],
        default: None,
        size: false,
    });
    for g in &generics {
        if let Some(d) = cx.pending_defaults.get_mut(g) {
            d.2.push(self_param);
        }
    }
    let range = name_of(decl).map_or(decl.text_range(), |(_, range)| range);
    cx.trait_spans.push(Span { file, range });
    cx.hir.traits.push(TraitDef {
        name,
        generics,
        self_param,
        members: Vec::new(),
        supers: Vec::new(),
        super_conds: Vec::new(),
        fields: Vec::new(),
    });
    id
}

/// A new type named `name`, without its members.
fn push_adt(cx: &mut Cx, file: usize, decl: &SyntaxNode, kind: AdtKind, name: String) -> AdtId {
    let id = AdtId(cx.hir.adts.len() as u32);
    let generics = type_params(cx, file, decl);
    let shared = modifiers(decl).iter().any(|t| t.kind() == SHARED_KW);
    cx.hir.adts.push(AdtDef {
        name: name.clone(),
        kind,
        fields: Vec::new(),
        variants: Vec::new(),
        ctor: FuncId(u32::MAX),
        generics,
        impls: Vec::new(),
        shared: shared && kind == AdtKind::Class,
        // A channel, a signal and a broadcast hand their items to other
        // fibers, so they are as safe to share as the items are (11.5).
        trusted: shared
            && kind == AdtKind::Class
            && cx.pkgs.pkg_of(file) == cx.pkgs.prelude
            && !HANDS_ITEMS.contains(&name.as_str()),
        confined: crate::gohandles::confined(cx.pkgs.name_of(file), &name) == Some(true),
        open: false,
        parent: None,
        inherited: 0,
    });
    cx.members.push(HashMap::new());
    cx.member_vis.push(HashMap::new());
    cx.member_owner.push(HashMap::new());
    cx.adt_pkg.push(cx.pkgs.pkg_of(file));
    cx.adt_nodes.insert(id, (file, decl.clone()));
    if vis_of(decl) == Vis::PubRead {
        cx.read_only.insert(id);
    }
    id
}

/// Record a top-level name, or report that it is taken.
pub(crate) fn declare(cx: &mut Cx, file: usize, name: &str, range: TextRange) -> bool {
    let own = cx.pkgs.pkg_of(file);
    // A package's own declaration hides the prelude's name inside it, as
    // an explicit import does (chapter 12.2): the prelude can grow without
    // breaking a program that already uses one of its new names.
    if cx.pkgs.items[own].contains_key(name) {
        cx.error(file, range, format!("`{name}` is declared twice in this package"), None);
        return false;
    }
    if Ty::primitive(name).is_some() || matches!(name, "f32" | "f64" | "f16" | "bf16" | "print" | "require" | "fail") {
        cx.error(file, range, format!("`{name}` is a built-in name and cannot be declared again"), None);
        return false;
    }
    true
}

/// Whether a method is marked `@ParksLocked` (chapter 11.6). Every
/// annotation is checked later, by `annotations::resolve`.
pub(crate) fn method_annotations(_cx: &mut Cx, _file: usize, decl: &SyntaxNode) -> Option<bool> {
    Some(decl.children().filter(|n| n.kind() == ANNOTATION).any(|a| {
        a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "ParksLocked")
            && !a.children().any(|n| n.kind() == ARG_LIST)
    }))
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
    // A test is found by its file and its name (19.1): reports, an
    // editor's test tree and `dovy test "name"` tell two apart by them.
    if cx.hir.tests.iter().any(|(f, n)| *n == t.name && cx.hir.funcs[f.0 as usize].span.file == file) {
        cx.error(
            file,
            t.range,
            format!("two tests of this file are named \"{}\"", t.name),
            Some("a test is found by its file and its name; give each its own".into()),
        );
    }
    let (Some(result), Some(Item::Trait(error))) = (cx.hir.result, cx.prelude_item("Error")) else { return };
    let err = cx.hir.dyn_(TraitRef { trait_: error, args: Vec::new() });
    let ret = cx.hir.tys.app(result, vec![Ty::Unit, err]);
    let name = crate::testing::test_fn_name(k);
    // A benchmark's parameters (19.14), which `@Param` gives their values.
    let mut params = Vec::new();
    for p in crate::testing::params_of(decl) {
        let Some((name, node)) = crate::testing::param_parts(&p) else { continue };
        let ty = node.map_or(Ty::Error, |n| cx.resolve_type(file, &n, None));
        params.push(Param { name, ty, default: None, inout: false, lazy: false, variadic: false });
    }
    let def = FuncDef {
        name: name.clone(),
        kind: FuncKind::Free,
        params,
        ret,
        body: None,
        span: Span { file, range: t.range },
        generics: Vec::new(),
    };
    let id = cx.add_func(def, Source::Test { file, node: decl.clone() }, RetState::Known);
    cx.hir.tests.push((id, t.name));
    cx.test_items.insert(name, Item::Func(id));
}

/// `lazy let name = init` (chapter 3.1): `name` is a getter that every
/// use calls, and `name.init` the initializer it runs once.
pub(crate) fn lazy_let(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let pat = decl.children().find(|n| n.kind() == BIND_PAT);
    let Some((name, range)) = pat.as_ref().and_then(name_of) else {
        let range = decl
            .children()
            .find(|n| n.kind() != NAME && !is_type_node(n.kind()))
            .map_or(decl.text_range(), |n| n.text_range());
        cx.error(file, range, "a `lazy let` binds one name", Some("write one `lazy let` for each value".into()));
        return;
    };
    if !declare(cx, file, &name, range) {
        return;
    }
    let mut cond = Within::default();
    let (ret, state) = match written_type(decl) {
        Some(t) => {
            let (t, c) = cx.resolve_whole(file, &t, None);
            cond = c;
            (t, RetState::Known)
        }
        None => {
            if matches!(vis_of(decl), Vis::Pub | Vis::PubRead) {
                cx.error(
                    file,
                    range,
                    format!("`{name}` is `pub`, so it spells out its type"),
                    Some(format!("write it: `pub lazy let {name}: Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
    };
    if initializer(decl).is_none() {
        cx.error(file, range, format!("`lazy let {name}` needs its value: `lazy let {name} = ...`"), None);
        return;
    }
    let span = Span { file, range };
    let def = |name: String| FuncDef {
        name,
        kind: FuncKind::Free,
        params: Vec::new(),
        ret,
        body: None,
        span,
        generics: Vec::new(),
    };
    let init = cx.add_func(def(format!("{name}.init")), Source::Lazy { file, node: decl.clone() }, state);
    let getter = cx.add_func(def(name.clone()), Source::LazyGetter { file, node: decl.clone(), init }, state);
    keep_cond(cx, init, &cond, false);
    keep_cond(cx, getter, &cond, false);
    cx.hir.lazy_lets.insert(getter, init);
    cx.insert_item(file, name, Item::Const(getter));
}

/// A statement at the top of a file, which only a script has (chapter 18.7).
pub(crate) fn is_statement(kind: SyntaxKind) -> bool {
    matches!(kind, EXPR_STMT | LOCAL_DECL | ASSIGN_STMT | WHILE_STMT | FOR_STMT | ASSERT_STMT | USE_STMT)
}

/// The `main` of a script: its statements, in order, with the command
/// line as `args`; a failure passed on by `?` ends the program as an `Err`
/// returned from `main` does (chapter 18.7).
fn script_main(cx: &mut Cx, file: usize, stmts: Vec<SyntaxNode>) {
    let at = stmts[0].text_range();
    let at = TextRange::at(at.start(), 0.into());
    if matches!(cx.lookup(file, "main"), Some(Item::Func(_))) {
        // In a file with `main`, a `let` at the top is most often meant as
        // a global.
        for s in &stmts {
            let n = s.descendants().find(|n| n.kind() == NAME);
            if s.kind() == LOCAL_DECL
                && token(s, LET_KW).is_some()
                && let Some(n) = n
            {
                let name = n.text().to_string();
                cx.error(
                    file,
                    n.text_range(),
                    format!("a top-level `let` is computed at run time, so it is written `lazy let {name}`"),
                    Some(format!(
                        "use `const {name} = ...` for a value known at compile time, or `lazy let {name} = ...`"
                    )),
                );
            } else {
                cx.error(
                    file,
                    s.text_range(),
                    "a file with `fun main` cannot also have statements outside functions",
                    Some("move them into `main`, or remove `main` to make the file a script".into()),
                );
                break;
            }
        }
        return;
    }
    let text = "fun main(args: List<String>): Result<Unit> {\n    Ok(Unit)\n}\n";
    let parse = dovy_syntax::parse(text);
    assert!(parse.errors().is_empty(), "the generated `main` parses: {:?}", parse.errors());
    let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return };
    let Some(id) = fun_signature(cx, file, &node, "main".into(), FuncKind::Free, None, false) else { return };
    cx.sources[id.0 as usize] = Source::Script { file, node: node.clone(), stmts };
    cx.hir.funcs[id.0 as usize].span.range = at;
    cx.insert_item(file, "main".into(), Item::Func(id));
    let entry = entry_of(cx, file, &node, id);
    if entry != id {
        cx.sources[entry.0 as usize] = match cx.sources[entry.0 as usize].clone() {
            Source::Generated { file, node, .. } => Source::Generated { file, node, at },
            other => other,
        };
        cx.hir.funcs[entry.0 as usize].span.range = at;
    }
    cx.hir.entry = Some(entry);
}

/// The function the program starts at (chapter 3.9): `main` itself, or,
/// when it takes the command line or returns `Int` or `Result<Unit>`, a
/// generated `__entry` that passes the arguments and turns the result
/// into the exit status.
fn entry_of(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: FuncId) -> FuncId {
    let f = &cx.hir.funcs[id.0 as usize];
    let span = f.span;
    let at = name_of(decl).map_or(span.range, |(_, r)| r);
    if !f.generics.is_empty() {
        cx.error(span.file, at, "`main` cannot be generic", None);
        return id;
    }
    let strings = cx.hir.list.or_else(|| match cx.prelude_item("List") {
        Some(Item::Adt(a)) => Some(a),
        _ => None,
    });
    let strings = strings.map(|l| cx.hir.app(l, vec![Ty::Str]));
    let f = &cx.hir.funcs[id.0 as usize];
    let args = match f.params.as_slice() {
        [] => "",
        [p] if Some(p.ty) == strings && !p.inout && !p.lazy && !p.variadic => "__programArgs()",
        [p] if p.ty == Ty::Error => return id,
        _ => {
            cx.error(
                span.file,
                at,
                "`main` takes no parameters, or one: the command-line arguments",
                Some("write `fun main(args: List<String>)`".into()),
            );
            return id;
        }
    };
    let ret = f.ret;
    let body = if cx.ret_state[id.0 as usize] != RetState::Known {
        // An expression body: its result is checked with the body.
        if args.is_empty() {
            return id;
        }
        format!("main({args})")
    } else if ret == Ty::Unit || ret == Ty::Never || ret == Ty::Error {
        if args.is_empty() {
            return id;
        }
        format!("main({args})")
    } else if ret == Ty::Int(crate::IntTy::I64) {
        format!("__setExitStatus(main({args}))")
    } else if let Some((Ty::Unit, err)) = cx.hir.result_of(ret) {
        // An error of a built-in type, such as a `String`, is shown as
        // its text; any other is an `Error`, shown by its message and its
        // causes, as `orFail` shows them.
        let shown = if matches!(err, Ty::Str | Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char) {
            "e"
        } else {
            "__errorChain(e)"
        };
        format!(
            "match main({args}) {{\n        Ok(_) -> {{}}\n        Err(e) -> {{\n            __printError(\"error: ${{{shown}}}${{__errorTrace()}}\")\n            __setExitStatus(1)\n        }}\n    }}"
        )
    } else {
        let shown = cx.hir.show(ret);
        cx.error(
            span.file,
            at,
            format!("`main` returns `Unit`, `Int` or `Result<Unit>`, and this one returns `{shown}`"),
            Some("an `Int` is the exit status; an `Err` prints the error and exits with status 1".into()),
        );
        return id;
    };
    let text = format!("fun __entry() {{\n    {body}\n}}\n");
    let parse = dovy_syntax::parse(&text);
    assert!(parse.errors().is_empty(), "the generated entry parses:\n{text}\n{:?}", parse.errors());
    let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return id };
    let Some(entry) = fun_signature(cx, file, &node, "__entry".into(), FuncKind::Free, None, false) else { return id };
    cx.sources[entry.0 as usize] = Source::Generated { file, node: node.clone(), at };
    cx.hir.funcs[entry.0 as usize].span.range = at;
    entry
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
/// `extend Type { ... }` (4.7): each method and property is an extension
/// of `Type`, with the block's type parameters, as if written
/// `fun Type.name()`.
fn extend_block(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let Some(tnode) = decl.children().find(|n| is_type_node(n.kind())) else { return };
    let at = u32::from(decl.text_range().start());
    annotations::note(cx, file, decl, Annotated::Extend(file as u32, at), Target::Extend);
    if let Some(parents) = child(decl, PARENTS) {
        // A trait for a declared type: joined to it with its members.
        let own = type_params(cx, file, decl);
        let outer = std::mem::replace(&mut cx.scope, own.clone());
        let (named, whole) = cx.resolve_whole(file, &tnode, None);
        cx.scope = outer;
        // A value seen as the trait does not say which condition it meets.
        if !whole.is_none() {
            let (all, one) = (cx.show(named), crate::within::show(cx, named, &whole));
            cx.error(
                file,
                tnode.text_range(),
                format!(
                    "a trait is implemented for every `{all}`, not only for what is {} `{one}`",
                    crate::check::known::article(&one)
                ),
                Some(format!("write `extend {all}`, or hold the `{one}` in a `value` type that implements the trait")),
            );
            return;
        }
        if let Some((adt, args)) = cx.hir.adt_of(named) {
            let args = args.to_vec();
            let generics = cx.hir.adts[adt.0 as usize].generics.clone();
            // `extend<T> Box<T> : Show`: the type's own parameters, in order.
            let same = args.len() == generics.len()
                && args.iter().zip(&own).all(|(a, p)| *a == Ty::Param(*p))
                && own.len() == generics.len()
                && own
                    .iter()
                    .zip(&generics)
                    .all(|(p, q)| cx.hir.params[p.0 as usize].name == cx.hir.params[q.0 as usize].name);
            if same {
                cx.trait_extends.push((file, decl.clone(), adt));
                return;
            }
            cx.not_yet(file, parents.text_range(), "a trait implemented for one instantiation of a generic type");
            return;
        }
        if named != Ty::Error {
            cx.builtin_extends.push((file, decl.clone(), named, own));
        }
        return;
    }
    let own = type_params(cx, file, decl);
    let outer = std::mem::replace(&mut cx.scope, own);
    where_bounds(cx, file, decl);
    // What the block is on meets the conditions of its type: each call of a
    // member checks it (32.2), unless an annotation acts on one of them.
    let acts = |cx: &Cx, m: &SyntaxNode| match m.kind() {
        FUN_DECL => !annotations::all_plain(cx, file, m),
        _ => m.children().any(|n| n.kind() == ANNOTATION),
    };
    let wrapped = child(decl, BODY).is_some_and(|b| b.children().any(|m| acts(cx, &m)));
    let (recv, whole) = if wrapped {
        (cx.resolve_type(file, &tnode, None), Within::default())
    } else {
        cx.resolve_whole(file, &tnode, None)
    };
    let shown = cx.show(recv);
    if recv != Ty::Error
        && let Some(body) = child(decl, BODY)
    {
        for m in body.children() {
            match m.kind() {
                FUN_DECL => {
                    let Some((name, range)) = name_of(&m) else { continue };
                    if let Some(t) = modifiers(&m).into_iter().find(|t| t.kind() != PUB_KW && t.kind() != INTERNAL_KW) {
                        cx.not_yet(file, t.text_range(), &format!("`{}` in an `extend` block", t.text()));
                        continue;
                    }
                    let kind = FuncKind::Extension { recv, getter: false };
                    let scope = cx.scope.clone();
                    if let Some(id) = fun_signature(cx, file, &m, format!("{shown}.{name}"), kind, None, false) {
                        keep_param(cx, id, crate::conds::RECEIVER, &whole);
                        annotations::note(cx, file, &m, Annotated::Func(id), Target::Function);
                        add_extension(cx, file, &m, name, range, id);
                    }
                    cx.scope = scope;
                }
                PROPERTY => {
                    let Some((name, range)) = name_of(&m) else { continue };
                    let kind = FuncKind::Extension { recv, getter: true };
                    let scope = cx.scope.clone();
                    let id = property_signature(cx, file, &m, &shown, kind, None, false);
                    keep_param(cx, id, crate::conds::RECEIVER, &whole);
                    cx.scope = scope;
                    annotations::note(cx, file, &m, Annotated::Func(id), Target::Property);
                    add_extension(cx, file, &m, name, range, id);
                }
                ERROR => {}
                VALUE_DECL | CLASS_DECL | ENUM_DECL if cx.is_generated(file, &m) => {}
                k => cx.not_yet(file, m.text_range(), &format!("{} in an `extend` block", describe(k))),
            }
        }
    }
    cx.scope = outer;
}

/// `extend f64 : Mul<V, V> { fun mul(v: V): V = ... }`: an operator trait
/// for a built-in type, so that `2.0 * v` works (4.9). Its method is an
/// extension of the type, picked by the operator only.
fn extend_builtin(cx: &mut Cx, file: usize, decl: &SyntaxNode, recv: Ty, own: Vec<ParamId>) {
    let Some(parents) = child(decl, PARENTS) else { return };
    let outer = std::mem::replace(&mut cx.scope, own.clone());
    where_bounds(cx, file, decl);
    let shown = cx.show(recv);
    let methods: Vec<SyntaxNode> =
        child(decl, BODY).map(|b| b.children().filter(|m| m.kind() == FUN_DECL).collect()).unwrap_or_default();
    let mut traits = false;
    for parent in parents.children().filter(|n| n.kind() == PARENT) {
        let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
        let Some((tr, conds)) = cx.resolve_trait_whole(file, &tnode, None) else { continue };
        let def = &cx.hir.traits[tr.trait_.0 as usize];
        let tname = def.name.clone();
        let operator = def.members.len() == 1
            && OPERATOR_METHODS.contains(&def.members[0].name.as_str())
            && cx.prelude_item(&tname) == Some(Item::Trait(tr.trait_));
        if !operator {
            builtin_trait(cx, file, &tnode, recv, &own, (tr, conds), &methods);
            traits = true;
            continue;
        }
        let mname = def.members[0].name.clone();
        // An operator does not look at what it is given or gives.
        if !conds.is_empty() {
            cx.resolve_trait_ref(file, &tnode, None);
        }
        let Some(m) = methods.iter().find(|m| name_of(m).is_some_and(|(n, _)| n == mname)) else {
            cx.error(
                file,
                tnode.text_range(),
                format!("`{shown}` does not implement the member `{mname}` that `{tname}` requires"),
                None,
            );
            continue;
        };
        let kind = FuncKind::Extension { recv, getter: false };
        if let Some(f) = fun_signature(cx, file, m, format!("{shown}.{mname}"), kind, None, false) {
            annotations::note(cx, file, m, Annotated::Func(f), Target::Function);
            cx.primitive_impls.push((recv, tr, f, own.clone()));
        }
        cx.scope = own.clone();
    }
    for m in &methods {
        let used = name_of(m).is_some_and(|(n, _)| {
            OPERATOR_METHODS.contains(&n.as_str()) || (traits && cx.builtin_written.contains(&(file, m.text_range())))
        });
        if !used {
            // A method of no trait: an extension of the type, as in a
            // block without traits.
            let Some((name, range)) = name_of(m) else { continue };
            let kind = FuncKind::Extension { recv, getter: false };
            if let Some(id) = fun_signature(cx, file, m, format!("{shown}.{name}"), kind, None, false) {
                annotations::note(cx, file, m, Annotated::Func(id), Target::Function);
                add_extension(cx, file, m, name, range, id);
            }
            cx.scope = own.clone();
        }
    }
    cx.scope = outer;
}

/// `extend Int : Describe { fun describe(): String = ... }`: a trait of
/// any kind for a built-in type (4.7). Each member the block writes is a
/// function of the type, reached through the trait (a call on an `Int`, a
/// `T: Describe` bound, an `any Describe`), and the trait's defaults fill
/// the rest.
fn builtin_trait(
    cx: &mut Cx,
    file: usize,
    tnode: &SyntaxNode,
    recv: Ty,
    own: &[ParamId],
    (tr, conds): (TraitRef, Vec<Within>),
    methods: &[SyntaxNode],
) {
    let shown = cx.show(recv);
    let tname = cx.hir.traits[tr.trait_.0 as usize].name.clone();
    // The block's methods named by the trait belong to it, even when it
    // cannot be implemented here.
    for m in methods {
        if name_of(m).is_some_and(|(n, _)| cx.hir.traits[tr.trait_.0 as usize].members.iter().any(|x| x.name == n)) {
            cx.builtin_written.insert((file, m.text_range()));
        }
    }
    if !own.is_empty() {
        cx.not_yet(
            file,
            tnode.text_range(),
            &format!("`{tname}` implemented for a built-in type with type parameters"),
        );
        return;
    }
    if language_trait(cx, tr.trait_) {
        cx.error(
            file,
            tnode.text_range(),
            format!("`{tname}` of a built-in type comes with the language"),
            Some("wrap the value in a `value` type to give it another".into()),
        );
        return;
    }
    if cx.hir.builtin_impl(recv, tr.trait_).is_some() {
        cx.error(file, tnode.text_range(), format!("`{shown}` implements `{tname}` already"), None);
        return;
    }
    let members: Vec<(String, FuncId, bool, bool, bool)> = cx.hir.traits[tr.trait_.0 as usize]
        .members
        .iter()
        .map(|m| (m.name.clone(), m.func, m.required, m.getter, m.is_static))
        .collect();
    let mut funcs = Vec::new();
    let mut missing = Vec::new();
    for (mname, mfunc, required, getter, is_static) in members {
        let written = methods.iter().find(|m| name_of(m).is_some_and(|(n, _)| n == mname));
        match written {
            Some(m) if getter || is_static => {
                let what = if getter { "a property" } else { "a `static fun`" };
                cx.not_yet(file, m.text_range(), &format!("{what} of a trait implemented for a built-in type"));
                funcs.push(mfunc);
            }
            Some(m) => {
                let kind = FuncKind::Extension { recv, getter: false };
                match fun_signature(cx, file, m, format!("{shown}.{mname}"), kind, None, false) {
                    Some(f) => {
                        annotations::note(cx, file, m, Annotated::Func(f), Target::Function);
                        if cx.ret_state[f.0 as usize] == RetState::Infer
                            && cx.ret_state[mfunc.0 as usize] == RetState::Known
                        {
                            let s = cx.hir.impl_subst(recv, &tr, mfunc, f);
                            let ret = cx.hir.funcs[mfunc.0 as usize].ret;
                            cx.hir.funcs[f.0 as usize].ret = cx.hir.subst(ret, &s);
                            cx.ret_state[f.0 as usize] = RetState::Known;
                        }
                        funcs.push(f);
                    }
                    None => funcs.push(mfunc),
                }
                cx.scope = own.to_vec();
            }
            None if required => {
                missing.push(mname);
                funcs.push(mfunc);
            }
            None => funcs.push(mfunc),
        }
    }
    if !missing.is_empty() {
        let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
        let s = if missing.len() == 1 { "" } else { "s" };
        cx.error(
            file,
            tnode.text_range(),
            format!("`{shown}` does not implement the member{s} {list} that `{tname}` requires"),
            None,
        );
    }
    cx.hir.builtin_impls.push((recv, Impl { trait_ref: tr, funcs, conds }));
}

/// `Ord`, whose `compare` has a body for numbers and text only: a type that
/// names the trait writes its own.
fn is_ord(cx: &Cx, trait_: crate::TraitId) -> bool {
    cx.prelude_item("Ord") == Some(Item::Trait(trait_))
}

fn order_help(cx: &Cx, me: Ty, before: &str) -> String {
    let method = format!("`{before}fun compare(other: {}): Int`", cx.show(me));
    format!("write {method}; where the fields give the order, `@Derive(Ord)` replaces `: Ord`")
}

/// `Show`, `Hash`, `Eq` and `Ord`, which the language gives the built-in
/// types that have them.
fn language_trait(cx: &Cx, trait_: crate::TraitId) -> bool {
    let name = &cx.hir.traits[trait_.0 as usize].name;
    ["Show", "Hash", "Eq", "Ord"].contains(&name.as_str()) && cx.prelude_item(name) == Some(Item::Trait(trait_))
}

/// `extend Type : Trait { ... }` on a declared type: its methods become
/// members of the type, and each trait an implementation of it, as if
/// written in the type's declaration (4.7).
fn extend_with_traits(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: AdtId) {
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let kind = cx.hir.adts[id.0 as usize].kind;
    cx.scope = cx.hir.adts[id.0 as usize].generics.clone();
    let mut names: HashMap<String, Member> = HashMap::new();
    if let Some(body) = child(decl, BODY) {
        for m in body.children() {
            match m.kind() {
                FUN_DECL => {
                    let Some((mname, mrange)) = name_of(&m) else { continue };
                    let mut mutates = false;
                    let mut ok = true;
                    for t in modifiers(&m) {
                        match t.kind() {
                            PUB_KW | INTERNAL_KW => {}
                            MUT_KW if kind.is_value() => mutates = true,
                            _ => {
                                cx.not_yet(file, t.text_range(), &format!("`{}` in an `extend` block", t.text()));
                                ok = false;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    if names.contains_key(&mname) || cx.members[id.0 as usize].contains_key(&mname) {
                        cx.error(file, mrange, format!("`{mname}` is declared twice in `{adt_name}`"), None);
                        continue;
                    }
                    let fkind = FuncKind::Method { adt: id, mutates };
                    if let Some(f) = fun_signature(cx, file, &m, format!("{adt_name}.{mname}"), fkind, Some(id), false)
                    {
                        annotations::note(cx, file, &m, Annotated::Func(f), Target::Function);
                        names.insert(mname, Member::Method(f));
                    }
                    cx.scope = cx.hir.adts[id.0 as usize].generics.clone();
                }
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), &format!("{} in an `extend` block with a trait", describe(k))),
            }
        }
    }
    let parents = child(decl, PARENTS).expect("a trait");
    let mut impls = Vec::new();
    for parent in parents.children().filter(|n| n.kind() == PARENT) {
        let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
        let Some((tr, conds)) = cx.resolve_trait_whole(file, &tnode, Some(id)) else { continue };
        let tname = cx.hir.traits[tr.trait_.0 as usize].name.clone();
        if cx.hir.adts[id.0 as usize].impls.iter().chain(&impls).any(|i: &Impl| i.trait_ref.trait_ == tr.trait_) {
            cx.error(file, tnode.text_range(), format!("`{adt_name}` implements `{tname}` already"), None);
            continue;
        }
        let members: Vec<(String, FuncId, bool, bool, bool)> = cx.hir.traits[tr.trait_.0 as usize]
            .members
            .iter()
            .map(|m| (m.name.clone(), m.func, m.required, m.getter, m.is_static))
            .collect();
        let orders = is_ord(cx, tr.trait_);
        let mut funcs = Vec::new();
        let mut missing = Vec::new();
        for (mname, mfunc, required, getter, is_static) in members {
            match names.get(&mname).copied() {
                Some(Member::Static(f)) if is_static && !getter => funcs.push(f),
                Some(Member::StaticGetter(f)) if is_static && getter => funcs.push(f),
                Some(Member::Method(f)) if !getter && !is_static => {
                    if cx.ret_state[f.0 as usize] == RetState::Infer
                        && cx.ret_state[mfunc.0 as usize] == RetState::Known
                    {
                        let self_ty = cx.hir.self_ty(id);
                        let s = cx.hir.impl_subst(self_ty, &tr, mfunc, f);
                        let ret = cx.hir.funcs[mfunc.0 as usize].ret;
                        cx.hir.funcs[f.0 as usize].ret = cx.hir.subst(ret, &s);
                        cx.ret_state[f.0 as usize] = RetState::Known;
                    }
                    funcs.push(f);
                }
                _ if required || orders => {
                    missing.push(mname);
                    funcs.push(mfunc);
                }
                _ => {
                    names.entry(mname).or_insert(default_member(getter, is_static, mfunc));
                    funcs.push(mfunc);
                }
            }
        }
        if !missing.is_empty() {
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let s = if missing.len() == 1 { "" } else { "s" };
            let me = cx.hir.self_ty(id);
            let help = orders.then(|| order_help(cx, me, ""));
            cx.error(
                file,
                tnode.text_range(),
                format!("`{adt_name}` does not implement the member{s} {list} that `{tname}` requires"),
                help,
            );
        }
        impls.push(Impl { trait_ref: tr, funcs, conds });
    }
    cx.members[id.0 as usize].extend(names);
    cx.hir.adts[id.0 as usize].impls.extend(impls);
    cx.scope.clear();
}

impl Cx {
    /// The types whose count a condition can name, read from the prelude:
    /// an alias can be resolved before `Hir::list` is set.
    pub(crate) fn counted(&self) -> [Option<AdtId>; 3] {
        crate::contracts::COUNTED.map(|name| match self.prelude_item(name) {
            Some(Item::Adt(a)) => Some(a),
            _ => None,
        })
    }
}

pub(crate) fn fun_signature(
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
    let mut param_facts: Vec<(usize, crate::named::Tags)> = Vec::new();
    let mut param_conds: Vec<(usize, Within)> = Vec::new();
    // `fun List<T>.second<T>()`: the receiver may name the function's own
    // type parameters, so it is resolved with them in scope.
    let receiver = child(decl, RECEIVER).and_then(|r| r.children().find(|n| is_type_node(n.kind())));
    let (kind, name) = match receiver {
        Some(t) => {
            cx.facts_at = Some((file, t.text_range()));
            let recv = if fun.body().is_some() && annotations::all_plain(cx, file, decl) {
                let (recv, whole) = cx.resolve_whole(file, &t, None);
                if !whole.is_none() {
                    param_conds.push((crate::conds::RECEIVER, whole));
                }
                recv
            } else {
                cx.resolve_type(file, &t, None)
            };
            cx.facts_at = None;
            let named = crate::named::in_type(cx, file, &t, recv, &[]);
            param_facts.push((crate::named::RECEIVER_FACTS, named));
            (FuncKind::Extension { recv, getter: false }, format!("{}.{name}", cx.show(recv)))
        }
        None => (kind, name),
    };
    let mut generics = cx.scope.clone();
    let mut params = Vec::new();
    let mut ret_cond = Within::default();
    // A condition is checked at the calls: of a function with a body, or
    // of a member of a trait, whatever stands for it. `main`, a `@Foreign`
    // function and one with an annotation that acts are called by the
    // compiler or from outside, as one exported to C is (32.16).
    let conditioned = (fun.body().is_some() || matches!(kind, FuncKind::Trait { .. }))
        && name != "main"
        && annotations::plain_or_wraps(cx, file, decl);
    let outer_some = cx.some_params.replace(Vec::new());
    let param_nodes: Vec<SyntaxNode> =
        fun.param_list().map(|l| l.params().map(|p| p.syntax().clone()).collect()).unwrap_or_default();
    let count = param_nodes.len();
    let all_names: Vec<String> = param_nodes.iter().filter_map(|p| name_of(p).map(|n| n.0)).collect();
    let mut c_variadic = false;
    for (k, p) in param_nodes.into_iter().enumerate() {
        let Some((pname, prange)) = name_of(&p) else { continue };
        let inout = token(&p, INOUT_KW).is_some();
        // `args: c.Arg...`: C's `...`, for a `@Foreign` function (15.2).
        let c_arg = written_type(&p).is_some_and(|t| {
            // Comments inside the type do not count.
            let tokens = t.descendants_with_tokens().filter_map(|e| e.into_token());
            tokens.filter(|k| !k.kind().is_trivia()).map(|k| k.text().to_string()).collect::<String>() == "c.Arg"
        });
        if c_arg && token(&p, DOT3).is_some() && token(&p, LAZY_KW).is_none() && !inout {
            if !crate::foreign::is_foreign_decl(decl) {
                cx.error(
                    file,
                    p.text_range(),
                    "only a `@Foreign` function has a `c.Arg...` parameter",
                    Some("it stands for C's `...`, the variable arguments of a C function such as `printf`".into()),
                );
            } else if k + 1 != count {
                cx.error(file, p.text_range(), "`c.Arg...` is the last parameter, as `...` is in C", None);
            } else {
                c_variadic = true;
            }
            continue;
        }
        if c_arg {
            cx.error_help_c_arg(file, p.text_range());
            continue;
        }
        let lazy = token(&p, LAZY_KW).is_some();
        let mut variadic = token(&p, DOT3).is_some();
        if lazy && variadic {
            cx.error(file, p.text_range(), format!("`{pname}` cannot be both `lazy` and variadic"), None);
            variadic = false;
        }
        if variadic && inout {
            cx.error(
                file,
                p.text_range(),
                format!("the variadic parameter `{pname}` cannot be `inout`"),
                Some("its arguments are gathered into a new list; take `inout List<T>` instead".into()),
            );
            variadic = false;
        }
        if variadic && k + 1 != count {
            cx.error(
                file,
                p.text_range(),
                format!("the variadic parameter `{pname}` must be the last one"),
                Some("it takes every remaining argument written by position, so nothing can follow it".into()),
            );
        }
        if (lazy || variadic) && initializer(&p).is_some() {
            let what = if lazy { "a `lazy`" } else { "a variadic" };
            let help = if lazy {
                "pass the argument at each call, or drop `lazy` to keep the default"
            } else {
                "when no argument is given it is an empty list"
            };
            cx.error(
                file,
                p.text_range(),
                format!("`{pname}` is {what} parameter, so it has no default value"),
                Some(help.into()),
            );
        }
        if params.iter().any(|q: &Param| q.name == pname) {
            cx.error(file, prange, format!("there are two parameters named `{pname}`"), None);
        }
        let written = written_type(&p);
        if let Some(list) =
            written.as_ref().filter(|_| inout || lazy).and_then(|t| t.descendants().find(|n| n.kind() == FACT_LIST))
        {
            let what = if inout { "an `inout`" } else { "a `lazy`" };
            let help =
                if inout { "what it holds changes; take the value, and give the new one back" } else { "drop `lazy`" };
            cx.error(file, list.text_range(), format!("{what} parameter does not name facts"), Some(help.into()));
        }
        cx.facts_at = written.as_ref().map(|t| (file, t.text_range()));
        let ty = match written.clone() {
            Some(t) if !conditioned => cx.resolve_type(file, &t, self_adt),
            Some(t) => {
                let (ty, cond) = cx.resolve_whole(file, &t, self_adt);
                if !cond.is_none() {
                    // `ports: Port...` is a list of them, and what a `lazy`
                    // one computes meets it.
                    let whole = if variadic || lazy { Within::of(None, vec![cond]) } else { cond };
                    cx.hir.parts |= variadic || lazy;
                    param_conds.push((params.len(), whole));
                }
                ty
            }
            None => {
                cx.error(file, prange, format!("the parameter `{pname}` needs a type: `{pname}: Type`"), None);
                Ty::Error
            }
        };
        cx.facts_at = None;
        if let Some(t) = written.filter(|_| !inout && !lazy) {
            let mut tags = crate::named::in_type(cx, file, &t, ty, &all_names);
            tags = tags.also(&crate::named::loaded_param(cx, &p, ty));
            // `orders: Order[Paid]...` is a list of them.
            if variadic {
                tags = crate::named::Tags { args: vec![tags], ..Default::default() };
            }
            param_facts.push((params.len(), tags));
        }
        let ty = match (lazy, variadic, cx.prelude_item("Lazy"), cx.prelude_item("List")) {
            _ if ty == Ty::Error => ty,
            (true, _, Some(Item::Adt(a)), _) => cx.hir.app(a, vec![ty]),
            (_, true, _, Some(Item::Adt(a))) => cx.hir.app(a, vec![ty]),
            _ => ty,
        };
        if inout && initializer(&p).is_some() {
            cx.error(
                file,
                prange,
                format!("the `inout` parameter `{pname}` cannot have a default value"),
                Some("the caller passes its own variable with `&`".into()),
            );
        }
        let default = (!inout && !lazy && !variadic)
            .then(|| {
                initializer(&p).map(|expr| {
                    // A default that names an earlier parameter (3.4) is a
                    // function of the earlier parameters, given their values.
                    let earlier = earlier_params(&expr, &params);
                    let id = add_default(cx, file, &name, &pname, ty, expr);
                    cx.hir.funcs[id.0 as usize].params = earlier;
                    // The default of a parameter whose type has a condition
                    // gives a value that meets it (32.2): proved, refused or
                    // checked where the default is computed.
                    if let Some((_, c)) = param_conds.last().filter(|(i, _)| *i == params.len()) {
                        keep_ret(cx, id, c);
                    }
                    if let Some((_, t)) = param_facts.last().filter(|(i, t)| *i == params.len() && !t.is_plain()) {
                        cx.hir.ret_facts.insert(id, t.clone());
                    }
                    id
                })
            })
            .flatten();
        params.push(Param { name: pname, ty, default, inout, lazy, variadic });
    }
    let some = std::mem::replace(&mut cx.some_params, outer_some).unwrap_or_default();
    generics.extend(&some);
    let body = fun.body();
    let expression_body = body.as_ref().is_some_and(|b| b.expr().is_some());
    let ret_node = fun.ret_type().and_then(|r| r.syntax().children().find(|n| is_type_node(n.kind())));
    cx.facts_at = ret_node.as_ref().map(|t| (file, t.text_range()));
    let (ret, state) = match ret_node.clone() {
        Some(t) if !conditioned => (cx.resolve_type(file, &t, self_adt), RetState::Known),
        Some(t) => {
            let (ty, cond) = cx.resolve_whole(file, &t, self_adt);
            ret_cond = cond;
            (ty, RetState::Known)
        }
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
    cx.facts_at = None;
    let ret_facts = ret_node.map(|t| crate::named::in_type(cx, file, &t, ret, &all_names)).unwrap_or_default();
    let written_ret = matches!(state, RetState::Known).then_some(ret);
    // A C function is declared without a body (chapter 15.2).
    let foreign = crate::foreign::is_foreign_decl(decl);
    // The compiler calls `main`, the functions of an annotation and most of
    // those with an annotation itself.
    let stated = foreign
        || (fun.body().is_some() || matches!(kind, FuncKind::Trait { .. }))
            && !(kind == FuncKind::Free && name == "main")
            && !name.starts_with('@');
    if body.is_none() && !body_optional && !foreign {
        cx.error(file, range, format!("the function `{name}` has no body"), None);
    }
    cx.scope.truncate(outer);
    let def = FuncDef { name, kind, params, ret, body: None, span: Span { file, range }, generics };
    let id = cx.add_func(def, Source::Fun { file, node: decl.clone() }, state);
    for (i, c) in param_conds {
        keep_param(cx, id, i, &c);
    }
    keep_ret(cx, id, &ret_cond);
    if !cx.hir.named_facts.is_empty() {
        crate::named::note(cx, id, decl, param_facts, ret_facts);
    }
    if decl.children().any(|n| n.kind() == CONTRACT) {
        let decl = decl.clone();
        cx.unread_clauses.push(Unread { func: id, file, decl, checked: stated, ret: written_ret, within: self_adt });
        if cx.fields_known {
            crate::contracts::fields::read_all(cx);
        }
    }
    if foreign || modifiers(decl).iter().any(|t| t.kind() == UNSAFE_KW) {
        cx.hir.unsafe_funcs.insert(id);
    }
    if c_variadic {
        cx.hir.c_variadic.insert(id);
    }
    Some(id)
}

/// The signature of a method of `adt` declared by `decl`, with the type's
/// parameters in scope.
pub(crate) fn method_signature(
    cx: &mut Cx,
    file: usize,
    decl: &SyntaxNode,
    name: String,
    kind: FuncKind,
    adt: AdtId,
) -> Option<FuncId> {
    fun_signature(cx, file, decl, name, kind, Some(adt), false)
}

/// The parameters before a default value that it can read, when it names
/// one of them: every earlier one that is neither `inout` nor `lazy`.
/// Empty when it names none.
fn earlier_params(expr: &SyntaxNode, params: &[Param]) -> Vec<Param> {
    let readable: Vec<&Param> = params.iter().filter(|q| !q.inout && !q.lazy).collect();
    let names = expr
        .descendants_with_tokens()
        .any(|t| t.as_token().is_some_and(|t| t.kind() == IDENT && readable.iter().any(|q| q.name == t.text())));
    if !names {
        return Vec::new();
    }
    readable
        .into_iter()
        .map(|q| Param { name: q.name.clone(), ty: q.ty, default: None, inout: false, lazy: false, variadic: false })
        .collect()
}

/// A default value becomes a function without parameters, called for each
/// call that leaves the parameter out; one that names earlier parameters
/// takes them (`earlier_params`).
pub(crate) fn add_default(cx: &mut Cx, file: usize, owner: &str, param: &str, ty: Ty, expr: SyntaxNode) -> FuncId {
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

    annotations::note(cx, file, node, Annotated::Adt(id), Target::Type);
    for m in modifiers(node) {
        if m.kind() == SHARED_KW && kind != AdtKind::Class {
            cx.error(
                file,
                m.text_range(),
                "only a class can be `shared`: a value or an enum is copied, so it is shared safely already"
                    .to_string(),
                None,
            );
        } else if m.kind() == OPEN_KW && kind == AdtKind::Class {
            cx.hir.adts[id.0 as usize].open = true;
        } else if m.kind() == OPEN_KW {
            let what = if kind == AdtKind::Value { "a value" } else { "an enum" };
            cx.error(
                file,
                m.text_range(),
                format!("{what} cannot be extended: its size must be known to store it inline"),
                Some("share behaviour through a trait".into()),
            );
        } else if m.kind() != SHARED_KW {
            cx.not_yet(file, m.text_range(), &format!("a `{}` class", m.text()));
        }
    }
    cx.scope = cx.hir.adts[id.0 as usize].generics.clone();
    where_bounds(cx, file, node);

    let inherited = crate::inherit::inherit(cx, id, file);
    let mut fields = inherited.as_ref().map(|i| i.fields.clone()).unwrap_or_default();
    // A trait with fields gives them first (5.3).
    let state = state_parent(cx, id, file, node, inherited.is_some());
    let state_fields: Vec<String> = state.iter().flat_map(|f| f.iter().map(|x| x.name.clone())).collect();
    let mut field_ranges: HashMap<String, TextRange> = HashMap::new();
    let mut opened: HashMap<String, TextRange> = HashMap::new();
    let mut params = Vec::new();
    let mut names: HashMap<String, Member> = HashMap::new();
    // Second operator methods, for further implementations of their trait.
    let mut overloads: Vec<(String, FuncId, TextRange)> = Vec::new();
    // Restricted members: a value's header fields take its visibility.
    let mut vis: HashMap<String, Vis> = HashMap::new();
    let restrict = |vis: &mut HashMap<String, Vis>, name: &str, n: &SyntaxNode| {
        let v = vis_of(n);
        if matches!(v, Vis::Private | Vis::Protected | Vis::PubRead | Vis::Internal) {
            vis.insert(name.to_string(), v);
        }
    };
    if let Some(state) = state {
        cx.hir.adts[id.0 as usize].inherited = state.len();
        for f in state {
            if let Some((_, tr)) = cx.trait_states.get(&id) {
                let v = cx.trait_field_vis.get(&(tr.trait_, f.name.clone())).copied().unwrap_or(Vis::Private);
                if v != Vis::Pub {
                    vis.insert(f.name.clone(), v);
                }
            }
            names.insert(f.name.clone(), Member::Field(fields.len()));
            fields.push(FieldDef { mutable: f.mutable || kind == AdtKind::Value, ..f });
        }
    }
    let columns = crate::conds::columns(node);
    let mut param_conds: Vec<(usize, Within)> = Vec::new();
    // A default gives a value that meets the condition (32.2).
    let keep = |cx: &mut Cx, i: usize, cond: &Within, default: Option<FuncId>, to: &mut Vec<(usize, Within)>| {
        if cond.is_none() {
            return;
        }
        to.push((i, cond.clone()));
        if let Some(d) = default {
            keep_ret(cx, d, cond);
        }
    };
    if let Some(header) = child(node, HEADER) {
        for f in header.children().filter(|n| n.kind() == FIELD) {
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
            let (ty, cond) = match written_type(&f) {
                Some(t) => cx.resolve_whole(file, &t, Some(id)),
                None => {
                    cx.error(file, frange, format!("the field `{fname}` needs a type: `{fname}: Type`"), None);
                    (Ty::Error, Within::default())
                }
            };
            if let Some(c) = cond.any_cond().filter(|_| columns) {
                let alias = cx.hir.conds[c as usize].name.clone();
                cx.error(
                    file,
                    frange,
                    format!("`{fname}` is a column of `{adt_name}Soa`, a list whose elements may be any, and `{alias}` has a condition"),
                    Some(format!("write the field's type without the condition, or keep a `List<{adt_name}>`, without `@Soa`")),
                );
            }
            if names.contains_key(&fname) && !state_fields.contains(&fname) {
                cx.error(file, frange, format!("`{fname}` is declared twice in `{adt_name}`"), None);
                continue;
            }
            // Named like an inherited field: a parameter passed on to the
            // superclass, not a field of its own (chapter 5.6).
            let passed = inherited
                .as_ref()
                .is_some_and(|i| i.names.iter().any(|(n, m)| *n == fname && matches!(m, Member::Field(_))))
                || state_fields.contains(&fname);
            if passed {
                if let Some(v) = &var {
                    let whose = if state_fields.contains(&fname) { "the trait" } else { "the superclass" };
                    cx.error(
                        file,
                        v.text_range(),
                        format!("`{fname}` is a field of {whose}, so here it is only passed on"),
                        Some(format!("remove `var`: {whose} decides whether it can change")),
                    );
                }
                let default = initializer(&f).map(|expr| add_default(cx, file, &adt_name, &fname, ty, expr));
                keep(cx, params.len(), &cond, default, &mut param_conds);
                params.push(Param { name: fname, ty, default, inout: false, lazy: false, variadic: false });
                continue;
            }
            field_ranges.insert(fname.clone(), frange);
            let default = initializer(&f).map(|expr| add_default(cx, file, &adt_name, &fname, ty, expr));
            keep(cx, params.len(), &cond, default, &mut param_conds);
            cx.hir.field_conds |= !cond.is_none();
            if kind == AdtKind::Class {
                restrict(&mut vis, &fname, &f);
            }
            annotations::note(cx, file, &f, Annotated::Field(id, fields.len()), Target::Field);
            names.insert(fname.clone(), Member::Field(fields.len()));
            fields.push(FieldDef {
                name: fname.clone(),
                ty,
                mutable: kind == AdtKind::Value || var.is_some(),
                weak: false,
                cond: cond.own,
                parts: cond.without_own(),
            });
            params.push(Param { name: fname, ty, default, inout: false, lazy: false, variadic: false });
        }
    } else if kind == AdtKind::Value {
        // The parser reported it.
    }

    let mut variants = Vec::new();
    // Each variant's backing value, as written.
    let mut raw_inits: Vec<Option<SyntaxNode>> = Vec::new();
    let mut methods = Vec::new();
    // Members marked `override`, with where the keyword is.
    let mut overrides: HashMap<String, TextRange> = HashMap::new();
    if let Some(body) = child(node, BODY) {
        for m in body.children() {
            match m.kind() {
                VARIANT_LIST => {
                    for v in m.children().filter(|n| n.kind() == VARIANT) {
                        let Some((vname, vrange)) = name_of(&v) else { continue };
                        if is_taken(cx, file, &names, &vname, vrange, &adt_name) {
                            continue;
                        }
                        raw_inits.push(initializer(&v));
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
                            let (ty, cond) = match f.children().find(|n| is_type_node(n.kind())) {
                                Some(t) => cx.resolve_whole(file, &t, Some(id)),
                                None => (Ty::Error, Within::default()),
                            };
                            cx.hir.field_conds |= !cond.is_none();
                            let parts = cond.without_own();
                            vfields.push(FieldDef {
                                name: fname,
                                ty,
                                mutable: true,
                                weak: false,
                                cond: cond.own,
                                parts,
                            });
                        }
                        annotations::note(cx, file, &v, Annotated::Variant(id, variants.len()), Target::Variant);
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
                            OPEN_KW if kind == AdtKind::Class && !is_static => {
                                opened.insert(mname.clone(), t.text_range());
                            }
                            UNSAFE_KW => {}
                            _ => {
                                cx.not_yet(file, t.text_range(), &format!("`{}` on a method", t.text()));
                                ok = false;
                            }
                        }
                    }
                    // A second `mul` (or other operator method) may implement
                    // another `Mul<Rhs>` of the type (4.7); which one is
                    // settled with the implementations.
                    if ok
                        && !is_static
                        && OPERATOR_METHODS.contains(&mname.as_str())
                        && matches!(names.get(&mname), Some(Member::Method(_)))
                    {
                        let k = overloads.iter().filter(|(n, _, _)| *n == mname).count() + 1;
                        let full = format!("{adt_name}.{mname}${k}");
                        let fkind = FuncKind::Method { adt: id, mutates };
                        if let Some(fid) = fun_signature(cx, file, &m, full, fkind, Some(id), false) {
                            annotations::note(cx, file, &m, Annotated::Func(fid), Target::Function);
                            overloads.push((mname, fid, mrange));
                            methods.push(fid);
                        }
                        continue;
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
                        annotations::note(cx, file, &m, Annotated::Func(fid), Target::Function);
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
                    let Some(is_static) = getter_modifiers(cx, file, &m, &pname, &mut overrides, &mut opened) else {
                        continue;
                    };
                    if is_taken(cx, file, &names, &pname, prange, &adt_name) {
                        continue;
                    }
                    let kind = if is_static {
                        FuncKind::Static { adt: id }
                    } else {
                        FuncKind::Method { adt: id, mutates: false }
                    };
                    let fid = property_signature(cx, file, &m, &adt_name, kind, Some(id), false);
                    annotations::note(cx, file, &m, Annotated::Func(fid), Target::Property);
                    restrict(&mut vis, &pname, &m);
                    names.insert(pname, if is_static { Member::StaticGetter(fid) } else { Member::Getter(fid) });
                }
                // `static const NAME = ...` (4.5): a constant of the type.
                CONST_DECL => {
                    let Some((cname, crange)) = name_of(&m) else { continue };
                    if !modifiers(&m).iter().any(|t| t.kind() == STATIC_KW) {
                        cx.error(
                            file,
                            crange,
                            format!("a constant in a type belongs to the type: `static const {cname}`"),
                            None,
                        );
                        continue;
                    }
                    if let Some(t) = modifiers(&m).iter().find(|t| t.kind() != STATIC_KW) {
                        cx.not_yet(file, t.text_range(), &format!("`{}` on a constant", t.text()));
                        continue;
                    }
                    if is_taken(cx, file, &names, &cname, crange, &adt_name) {
                        continue;
                    }
                    let fid = static_value(cx, id, file, &m, &adt_name, false);
                    restrict(&mut vis, &cname, &m);
                    names.insert(cname, Member::StaticGetter(fid));
                }
                // `static lazy let name = ...` (4.5): computed on first use.
                BODY_FIELD if modifiers(&m).iter().any(|t| t.kind() == STATIC_KW) => {
                    let Some((fname, frange)) = name_of(&m) else { continue };
                    let mods = modifiers(&m);
                    if !mods.iter().any(|t| t.kind() == LAZY_KW) || token(&m, LET_KW).is_none() {
                        cx.error(
                            file,
                            frange,
                            "a type has no `static` variables: its state is computed once with `static lazy let`",
                            Some(
                                "for state that changes, keep a `shared class` or an `Atomic` in a `static lazy let`"
                                    .into(),
                            ),
                        );
                        continue;
                    }
                    if let Some(t) = mods.iter().find(|t| !matches!(t.kind(), STATIC_KW | LAZY_KW)) {
                        cx.not_yet(file, t.text_range(), &format!("a `{}` field", t.text()));
                        continue;
                    }
                    if initializer(&m).is_none() {
                        cx.error(file, frange, format!("`static lazy let {fname}` needs its value"), None);
                        continue;
                    }
                    if is_taken(cx, file, &names, &fname, frange, &adt_name) {
                        continue;
                    }
                    let fid = static_value(cx, id, file, &m, &adt_name, true);
                    restrict(&mut vis, &fname, &m);
                    names.insert(fname, Member::StaticGetter(fid));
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
                    let lazy = mods.iter().any(|t| t.kind() == LAZY_KW);
                    if let Some(t) = mods.iter().find(|t| t.kind() != WEAK_KW && t.kind() != LAZY_KW) {
                        cx.not_yet(file, t.text_range(), &format!("a `{}` field", t.text()));
                        continue;
                    }
                    if is_taken(cx, file, &names, &fname, frange, &adt_name) {
                        continue;
                    }
                    if lazy {
                        lazy_field(cx, file, &m, id, &adt_name, &fname, frange, weak, &mut fields);
                        let getter = cx.hir.funcs.len() - 1;
                        restrict(&mut vis, &fname, &m);
                        names.insert(fname, Member::Getter(FuncId(getter as u32)));
                        continue;
                    }
                    field_ranges.insert(fname.clone(), frange);
                    if initializer(&m).is_none() {
                        cx.error(file, frange, format!("the field `{fname}` needs an initial value"), None);
                    }
                    let (ty, cond) = match written_type(&m) {
                        Some(t) => cx.resolve_whole(file, &t, Some(id)),
                        // Found when the constructor is checked.
                        None => (Ty::Error, Within::default()),
                    };
                    cx.hir.field_conds |= !cond.is_none();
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
                    annotations::note(cx, file, &m, Annotated::Field(id, fields.len()), Target::Field);
                    names.insert(fname.clone(), Member::Field(fields.len()));
                    let parts = cond.without_own();
                    fields.push(FieldDef { name: fname, ty, mutable, weak, cond: cond.own, parts });
                }
                INIT_BLOCK | SETTER => {}
                // Declared with the types (4.6).
                VALUE_DECL | CLASS_DECL | ENUM_DECL | TRAIT_DECL => {}
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), describe(k)),
            }
        }
        // Setters last: they find the property or field they set.
        for m in body.children().filter(|m| m.kind() == SETTER) {
            setter(cx, file, &m, id, kind, &adt_name, &names, &fields);
        }
    }

    cx.hir.adts[id.0 as usize].fields = fields;
    // `open` members of a class without a superclass are checked too.
    let none = crate::inherit::Inherited { fields: Vec::new(), names: Vec::new(), parent: id };
    let inh = inherited.as_ref().unwrap_or(&none);
    let replaced = crate::inherit::merge(cx, id, file, inh, &mut names, &mut overrides, &opened, &field_ranges);
    for n in &replaced {
        vis.remove(n);
    }
    let impls = adt_impls(cx, id, file, node, &mut names, &overrides, &replaced, &mut overloads);
    // A second operator method that no implementation took.
    for (n, _, range) in overloads {
        let mut tr = n.clone();
        tr[..1].make_ascii_uppercase();
        cx.error(
            file,
            range,
            format!("`{n}` is declared twice in `{adt_name}`"),
            Some(format!(
                "two `{n}` methods implement `{tr}` for two right operands, both listed: `: {tr}, {tr}<f64>`"
            )),
        );
    }
    // Implementing a trait member keeps the trait's visibility; a trait's
    // field keeps its own (5.3).
    for i in &impls {
        for m in &cx.hir.traits[i.trait_ref.trait_.0 as usize].members {
            if !state_fields.contains(&m.name) {
                vis.remove(&m.name);
            }
        }
    }
    cx.member_vis[id.0 as usize].extend(vis);
    cx.hir.adts[id.0 as usize].impls = impls;

    if kind == AdtKind::Enum {
        if variants.is_empty() {
            let (_, range) = name_of(node).unwrap();
            cx.not_yet(file, range, "an enum without variants");
        }
        backing_values(cx, id, file, node, &variants, &raw_inits);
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
    for (i, c) in param_conds {
        keep_param(cx, ctor, i, &c);
    }
    cx.hir.adts[id.0 as usize].ctor = ctor;
    cx.members[id.0 as usize] = names;
    cx.scope.clear();
}

/// `lazy let name: T = init` in a class body (chapter 4.1): a hidden field
/// `name$lazy`, a `List<T>` empty until the first read, and the getter
/// `name` that fills it. The getter is the last function added.
#[allow(clippy::too_many_arguments)]
fn lazy_field(
    cx: &mut Cx,
    file: usize,
    m: &SyntaxNode,
    id: AdtId,
    adt_name: &str,
    fname: &str,
    frange: TextRange,
    weak: bool,
    fields: &mut Vec<FieldDef>,
) {
    if weak {
        cx.error(file, frange, format!("`{fname}` is `lazy`, so it cannot be `weak` too"), None);
    }
    if token(m, VAR_KW).is_some() {
        cx.error(file, frange, format!("a `lazy` field is computed once, so it is declared `lazy let {fname}`"), None);
    }
    if initializer(m).is_none() {
        cx.error(file, frange, format!("the field `{fname}` needs an initial value"), None);
    }
    let mut cond = Within::default();
    let (ret, state) = match written_type(m) {
        Some(t) => {
            let (t, c) = cx.resolve_whole(file, &t, Some(id));
            cond = c;
            (t, RetState::Known)
        }
        None => {
            if matches!(vis_of(m), Vis::Pub | Vis::PubRead) {
                cx.error(
                    file,
                    frange,
                    format!("`{fname}` is `pub`, so it spells out its type"),
                    Some(format!("write it: `pub lazy let {fname}: Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
    };
    // Its type, `List<T>`, is set when the getter is checked: the
    // prelude's `List` is not known yet.
    let slot = match (ret, cx.hir.list) {
        (Ty::Error, _) | (_, None) => Ty::Error,
        (t, Some(list)) => cx.hir.app(list, vec![t]),
    };
    let field = fields.len();
    fields.push(FieldDef {
        name: format!("{fname}$lazy"),
        ty: slot,
        mutable: true,
        weak: false,
        cond: None,
        parts: Within::of(None, vec![cond.without_own()]),
    });
    let def = FuncDef {
        name: format!("{adt_name}.{fname}"),
        kind: FuncKind::Method { adt: id, mutates: false },
        params: Vec::new(),
        ret,
        body: None,
        span: Span { file, range: frange },
        generics: cx.scope.clone(),
    };
    let func = cx.add_func(def, Source::LazyField { file, node: m.clone(), field }, state);
    cx.hir.field_conds |= !cond.is_none();
    keep_cond(cx, func, &cond, false);
}

/// `set name(v) { ... }` in a type body (chapter 4.4): the setter of the
/// property `name`, or the guard of the stored field `name`, a method
/// `Type.name$set` taking the new value.
#[allow(clippy::too_many_arguments)]
fn setter(
    cx: &mut Cx,
    file: usize,
    m: &SyntaxNode,
    id: AdtId,
    kind: AdtKind,
    adt_name: &str,
    names: &HashMap<String, Member>,
    fields: &[FieldDef],
) {
    let Some((name, range)) = name_of(m) else { return };
    if let Some(t) = modifiers(m).first() {
        cx.not_yet(file, t.text_range(), &format!("`{}` on a setter", t.text()));
        return;
    }
    let Some(param) = child(m, PARAM_LIST).and_then(|l| child(&l, PARAM)).and_then(|p| name_of(&p)) else {
        return;
    };
    if kind != AdtKind::Class {
        cx.error(
            file,
            range,
            "only a class has setters",
            Some("a value is changed by its `mut fun`s, or copied with `copy(...)`".into()),
        );
        return;
    }
    // The new value meets the conditions of the parts of the type: a
    // `List<Port>` holds ports.
    let (ty, guard, parts) = match names.get(&name) {
        Some(Member::Getter(g)) => {
            if cx.ret_state[g.0 as usize] != RetState::Known {
                cx.error(
                    file,
                    range,
                    format!("`{name}` has a setter, so it spells out its type"),
                    Some(format!("write it: `get {name}: Type = ...`")),
                );
                return;
            }
            if matches!(cx.sources[g.0 as usize], Source::LazyField { .. }) {
                cx.error(file, range, format!("`{name}` is `lazy`, so it is computed once and never set"), None);
                return;
            }
            (cx.hir.funcs[g.0 as usize].ret, None, cx.hir.ret_parts.get(g).cloned().unwrap_or_default())
        }
        Some(Member::Field(i)) => {
            let f = &fields[*i];
            if !f.mutable {
                cx.error(
                    file,
                    range,
                    format!("`{name}` is not a `var` field, so nothing writes it after construction"),
                    Some(format!("declare it `var {name}`")),
                );
                return;
            }
            if f.ty == Ty::Error {
                cx.error(
                    file,
                    range,
                    format!("`{name}` has a setter, so it spells out its type"),
                    Some(format!("write it: `var {name}: Type = ...`")),
                );
                return;
            }
            (f.ty, Some(*i), f.parts.clone())
        }
        _ => {
            cx.error(
                file,
                range,
                format!("`{name}` is not a field or a property of `{adt_name}`"),
                Some(format!("a setter sets a `var` field or a `get` declared in the type: `get {name}: Type`")),
            );
            return;
        }
    };
    if cx.setters.contains_key(&(id, name.clone())) {
        cx.error(file, range, format!("`{name}` has two setters"), None);
        return;
    }
    let def = FuncDef {
        name: format!("{adt_name}.{name}$set"),
        kind: FuncKind::Method { adt: id, mutates: false },
        params: vec![Param { name: param.0, ty, default: None, inout: false, lazy: false, variadic: false }],
        ret: Ty::Unit,
        body: None,
        span: Span { file, range },
        generics: cx.scope.clone(),
    };
    let f = cx.add_func(def, Source::Setter { file, node: m.clone(), guard }, RetState::Known);
    keep_param(cx, f, 0, &parts);
    cx.setters.insert((id, name), f);
}

/// `static const NAME = ...` or, with `lazy`, `static lazy let name =
/// ...` in the type `adt` (chapter 4.5): read on the type as `Type.NAME`,
/// and by its name inside the type. A constant is computed as a top-level
/// one is; a lazy value once, on first use, as a top-level `lazy let`.
fn static_value(cx: &mut Cx, adt: AdtId, file: usize, m: &SyntaxNode, adt_name: &str, lazy: bool) -> FuncId {
    let (name, range) = name_of(m).expect("checked by the caller");
    let mut cond = Within::default();
    let (ret, state) = match written_type(m) {
        Some(t) => {
            let (t, c) = cx.resolve_whole(file, &t, Some(adt));
            cond = c;
            (t, RetState::Known)
        }
        None => {
            if matches!(vis_of(m), Vis::Pub | Vis::PubRead) {
                let how = if lazy { "static lazy let" } else { "static const" };
                cx.error(
                    file,
                    range,
                    format!("`{name}` is `pub`, so it spells out its type"),
                    Some(format!("write it: `pub {how} {name}: Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
    };
    let span = Span { file, range };
    let def = |name: String| FuncDef {
        name,
        kind: FuncKind::Static { adt },
        params: Vec::new(),
        ret,
        body: None,
        span,
        generics: Vec::new(),
    };
    let full = format!("{adt_name}.{name}");
    if !lazy {
        let id = cx.add_func(def(full), Source::Const { file, node: m.clone() }, state);
        keep_cond(cx, id, &cond, false);
        annotations::note(cx, file, m, Annotated::Func(id), Target::Constant);
        return id;
    }
    let init = cx.add_func(def(format!("{full}.init")), Source::Lazy { file, node: m.clone() }, state);
    let getter = cx.add_func(def(full), Source::LazyGetter { file, node: m.clone(), init }, state);
    keep_cond(cx, init, &cond, false);
    keep_cond(cx, getter, &cond, false);
    cx.hir.lazy_lets.insert(getter, init);
    getter
}

/// A `static const` or `static lazy let` of a trait: a value of its own,
/// named `Trait.NAME`, whose type cannot name the trait's parameters or
/// `Self`, since it is the same for every type implementing the trait.
fn trait_static(cx: &mut Cx, file: usize, m: &SyntaxNode, tname: &str, lazy: bool) -> FuncId {
    let (name, range) = name_of(m).expect("checked by the caller");
    let scope = std::mem::take(&mut cx.scope);
    let mut cond = Within::default();
    let (ret, state) = match written_type(m) {
        Some(t) => {
            let (t, c) = cx.resolve_whole(file, &t, None);
            cond = c;
            (t, RetState::Known)
        }
        None => {
            if matches!(vis_of(m), Vis::Pub | Vis::PubRead) {
                let how = if lazy { "static lazy let" } else { "static const" };
                cx.error(
                    file,
                    range,
                    format!("`{name}` is `pub`, so it spells out its type"),
                    Some(format!("write it: `pub {how} {name}: Type = ...`")),
                );
            }
            (Ty::Error, RetState::Infer)
        }
    };
    cx.scope = scope;
    let span = Span { file, range };
    let def = |name: String| FuncDef {
        name,
        kind: FuncKind::Free,
        params: Vec::new(),
        ret,
        body: None,
        span,
        generics: Vec::new(),
    };
    let full = format!("{tname}.{name}");
    if !lazy {
        let id = cx.add_func(def(full), Source::Const { file, node: m.clone() }, state);
        keep_cond(cx, id, &cond, false);
        annotations::note(cx, file, m, Annotated::Func(id), Target::Constant);
        return id;
    }
    let init = cx.add_func(def(format!("{full}.init")), Source::Lazy { file, node: m.clone() }, state);
    let getter = cx.add_func(def(full), Source::LazyGetter { file, node: m.clone(), init }, state);
    keep_cond(cx, init, &cond, false);
    keep_cond(cx, getter, &cond, false);
    cx.hir.lazy_lets.insert(getter, init);
    getter
}

/// The modifiers of a `get`: `override` and `static`. Whether it is
/// static, or none when a modifier is not compiled.
fn getter_modifiers(
    cx: &mut Cx,
    file: usize,
    m: &SyntaxNode,
    name: &str,
    overrides: &mut HashMap<String, TextRange>,
    opened: &mut HashMap<String, TextRange>,
) -> Option<bool> {
    let mut ok = true;
    let mut is_static = false;
    for t in modifiers(m) {
        match t.kind() {
            OVERRIDE_KW => {
                overrides.insert(name.to_string(), t.text_range());
            }
            OPEN_KW => {
                opened.insert(name.to_string(), t.text_range());
            }
            STATIC_KW => is_static = true,
            _ => {
                cx.not_yet(file, t.text_range(), &format!("`{}` on a property", t.text()));
                ok = false;
            }
        }
    }
    ok.then_some(is_static)
}

/// The signature of `get name: Type { ... }` or `get name = ...`.
pub(crate) fn property_signature(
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
    let mut cond = Within::default();
    let (ret, state) = match written_type(m) {
        Some(t) if m.children().any(|n| n.kind() == ANNOTATION) => {
            (cx.resolve_type(file, &t, self_adt), RetState::Known)
        }
        Some(t) => {
            let (ty, c) = cx.resolve_whole(file, &t, self_adt);
            cond = c;
            (ty, RetState::Known)
        }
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
    let func = cx.add_func(def, Source::Fun { file, node: m.clone() }, state);
    keep_cond(cx, func, &cond, false);
    func
}

/// The members of a trait: methods and properties, required when they
/// have no body (chapter 5.2).
fn trait_members(cx: &mut Cx, id: TraitId, file: usize, node: &SyntaxNode) {
    let tname = cx.hir.traits[id.0 as usize].name.clone();
    annotations::note(cx, file, node, Annotated::Trait(id), Target::Type);
    for m in modifiers(node) {
        cx.not_yet(file, m.text_range(), &format!("a `{}` trait", m.text()));
    }
    // A repository's parent gives its members, written out (24.6).
    let from_parent: Vec<SyntaxNode> = match cx.inherited.get(&(file, tname.clone())) {
        Some(p) => {
            // The parent is read here, so the import naming it is used.
            let names: Vec<String> = child(node, PARENTS)
                .map(|ps| ps.descendants().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect())
                .unwrap_or_default();
            for (i, imp) in cx.pkgs.imports[file].iter().enumerate() {
                if names.contains(&imp.bind) {
                    cx.pkgs.used.borrow_mut().insert((file, i));
                }
            }
            p.tree().decls().flat_map(|d| child(&d, BODY)).flat_map(|b| b.children().collect::<Vec<_>>()).collect()
        }
        None => Vec::new(),
    };
    let t = &cx.hir.traits[id.0 as usize];
    cx.scope = t.generics.clone();
    cx.scope.push(t.self_param);
    cx.in_trait = Some(id);
    // The traits it extends: a type implementing it implements them too,
    // and their members are its members (chapter 5.2).
    let unknown = cx.inherited.get(&(file, tname.clone())).is_some_and(|p| p.text().starts_with("trait Unknown"));
    if !unknown && let Some(ps) = child(node, PARENTS) {
        let mut supers: Vec<TraitRef> = Vec::new();
        let mut super_conds = Vec::new();
        for parent in ps.children().filter(|n| n.kind() == PARENT) {
            if let Some(a) = child(&parent, ARG_LIST) {
                cx.error(file, a.text_range(), "a trait extends a trait, which takes no arguments", None);
                continue;
            }
            let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
            let Some((tr, conds)) = cx.resolve_trait_whole(file, &tnode, None) else { continue };
            if tr.trait_ == id || supers.iter().any(|s| s.trait_ == tr.trait_) {
                let n = cx.hir.traits[tr.trait_.0 as usize].name.clone();
                cx.error(file, tnode.text_range(), format!("`{tname}` extends `{n}` twice, or itself"), None);
                continue;
            }
            supers.push(tr);
            super_conds.push(conds);
        }
        cx.hir.traits[id.0 as usize].supers = supers;
        cx.hir.traits[id.0 as usize].super_conds = super_conds;
    }
    where_bounds(cx, file, node);
    let mut members: Vec<TraitMember> = Vec::new();
    let header = child(node, HEADER);
    if let Some(h) = &header {
        trait_header(cx, id, file, node, h, &mut members);
    }
    let own: Vec<SyntaxNode> = child(node, BODY).map(|b| b.children().collect()).unwrap_or_default();
    {
        for m in from_parent.into_iter().chain(own) {
            let index = members.len();
            let kind = FuncKind::Trait { trait_: id, index };
            match m.kind() {
                FUN_DECL | PROPERTY => {
                    let Some((mname, mrange)) = name_of(&m) else { continue };
                    let mut ok = true;
                    let mut is_static = false;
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
                            STATIC_KW => is_static = true,
                            MUT_KW if m.kind() == FUN_DECL => {}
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
                    // `T.name` and the like are what reflection reads on a
                    // type parameter (13.4), so a static property cannot
                    // take their names.
                    if getter && is_static && crate::reflect::META_PROPS.contains(&mname.as_str()) {
                        cx.error(
                            file,
                            mrange,
                            format!("`T.{mname}` is what reflection reads on a type"),
                            Some("give the static property another name".into()),
                        );
                        continue;
                    }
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
                    let target = if getter { Target::Property } else { Target::Function };
                    annotations::note(cx, file, &m, Annotated::Func(func), target);
                    let required = child(&m, FUN_BODY).is_none();
                    let mutates = modifiers(&m).iter().any(|t| t.kind() == MUT_KW);
                    if is_static && mutates {
                        cx.error(file, mrange, "a static function has no `self` to change; remove `mut`", None);
                    }
                    members.push(TraitMember { name: mname, func, required, getter, mutates, is_static });
                }
                // `static const NAME = ...` and `static lazy let name = ...`
                // (5.2): one value for the trait, whatever implements it.
                CONST_DECL | BODY_FIELD if modifiers(&m).iter().any(|t| t.kind() == STATIC_KW) => {
                    let Some((sname, srange)) = name_of(&m) else { continue };
                    let lazy = m.kind() == BODY_FIELD;
                    let mods = modifiers(&m);
                    if lazy && (!mods.iter().any(|t| t.kind() == LAZY_KW) || token(&m, LET_KW).is_none()) {
                        cx.error(
                            file,
                            srange,
                            "a trait has no `static` variables: its state is computed once with `static lazy let`",
                            None,
                        );
                        continue;
                    }
                    if let Some(t) = mods.iter().find(|t| !matches!(t.kind(), STATIC_KW | LAZY_KW)) {
                        cx.not_yet(file, t.text_range(), &format!("`{}` on a static value of a trait", t.text()));
                        continue;
                    }
                    if lazy && initializer(&m).is_none() {
                        cx.error(file, srange, format!("`static lazy let {sname}` needs its value"), None);
                        continue;
                    }
                    if members.iter().any(|x| x.name == sname) || cx.trait_statics.contains_key(&(id, sname.clone())) {
                        cx.error(file, srange, format!("`{sname}` is declared twice in `{tname}`"), None);
                        continue;
                    }
                    let f = trait_static(cx, file, &m, &tname, lazy);
                    let public = vis_of(&m) != Vis::Private;
                    cx.trait_statics.insert((id, sname), (f, public));
                }
                // Run by the function computing the fields (5.3).
                INIT_BLOCK if header.is_some() => {}
                INIT_BLOCK => cx.error(
                    file,
                    m.text_range(),
                    format!("`{tname}` has no fields for an `init` block to check"),
                    Some(format!("declare its fields in a header: `trait {tname}(id: Int)`")),
                ),
                BODY_FIELD => cx.not_yet(file, m.text_range(), "a field in the body of a trait"),
                // Declared with the types (5.2).
                VALUE_DECL | CLASS_DECL | ENUM_DECL => {}
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), describe(k)),
            }
        }
    }
    cx.hir.traits[id.0 as usize].members = members;
    cx.scope.clear();
    cx.in_trait = None;
}

/// The trait an entry of a parent list names, if it names one.
fn trait_entry(cx: &Cx, file: usize, parent: &SyntaxNode) -> Option<TraitId> {
    let tnode = parent.children().find(|n| is_type_node(n.kind()))?;
    let names: Vec<String> =
        child(&tnode, PATH)?.children().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
    let item = match names.as_slice() {
        [name] => cx.lookup(file, name),
        [pkg, name] => cx.pkgs.alias(file, pkg).and_then(|p| cx.pkgs.exported(p, name)),
        _ => None,
    };
    match item {
        Some(Item::Trait(id)) => Some(id),
        _ => None,
    }
}

/// The trait with fields that `id` implements, recorded with its entry,
/// and its fields for `id` (5.3). One parent gives a type its fields: a
/// superclass or one trait with fields.
fn state_parent(cx: &mut Cx, id: AdtId, file: usize, node: &SyntaxNode, has_super: bool) -> Option<Vec<FieldDef>> {
    let parents = child(node, PARENTS)?;
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let mut found: Option<(SyntaxNode, TraitRef)> = None;
    for parent in parents.children().filter(|n| n.kind() == PARENT) {
        let Some(t) = trait_entry(cx, file, &parent) else { continue };
        if cx.hir.traits[t.0 as usize].fields.is_empty() {
            continue;
        }
        let tname = cx.hir.traits[t.0 as usize].name.clone();
        let range = parent.text_range();
        if child(&parent, DELEGATE).is_some() {
            cx.error(file, range, format!("`{tname}` has fields, so it is implemented, not delegated"), None);
            continue;
        }
        if cx.hir.adts[id.0 as usize].kind == AdtKind::Enum {
            cx.error(
                file,
                range,
                format!("an enum cannot implement `{tname}`, which has fields"),
                Some("a variant holds its own fields; implement a trait without fields".into()),
            );
            continue;
        }
        if has_super {
            cx.error(
                file,
                range,
                format!("`{adt_name}` has a superclass, so it cannot take the fields of `{tname}` too"),
                Some("a type takes fields from one parent: a superclass or one trait with fields".into()),
            );
            continue;
        }
        if let Some((_, tr)) = &found {
            let first = cx.hir.traits[tr.trait_.0 as usize].name.clone();
            cx.error(
                file,
                range,
                format!("`{adt_name}` takes the fields of `{first}`, so it cannot take those of `{tname}` too"),
                Some("a type takes fields from one parent: hold the other in a field".into()),
            );
            continue;
        }
        if child(&parent, ARG_LIST).is_none() {
            cx.error(
                file,
                range,
                format!("`{adt_name}` must give the fields of `{tname}`"),
                Some(format!("pass them after its name: `{tname}(...)`")),
            );
            continue;
        }
        let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
        let Some(tr) = cx.resolve_trait_ref(file, &tnode, Some(id)) else { continue };
        found = Some((parent, tr));
    }
    let (parent, tr) = found?;
    let t = &cx.hir.traits[tr.trait_.0 as usize];
    let subst: Vec<(ParamId, Ty)> = t.generics.iter().copied().zip(tr.args.iter().copied()).collect();
    let fields: Vec<FieldDef> = t.fields.clone();
    let fields = fields
        .into_iter()
        .map(|f| FieldDef { ty: if f.ty == Ty::Error { Ty::Error } else { cx.hir.subst(f.ty, &subst) }, ..f })
        .collect();
    cx.trait_states.insert(id, (parent, tr));
    Some(fields)
}

/// The fields of `trait Entity(id: Int, var version: Int = 0)` (5.3): a
/// required property for each, and a hidden required setter `name$set`
/// for each `var`, which the trait's own members read and write them
/// through; and the function computing them from the header arguments.
fn trait_header(
    cx: &mut Cx,
    id: TraitId,
    file: usize,
    node: &SyntaxNode,
    header: &SyntaxNode,
    members: &mut Vec<TraitMember>,
) {
    let tname = cx.hir.traits[id.0 as usize].name.clone();
    let generics = cx.hir.traits[id.0 as usize].generics.clone();
    let outer = std::mem::replace(&mut cx.scope, generics.clone());
    let mut fields: Vec<FieldDef> = Vec::new();
    let mut params: Vec<Param> = Vec::new();
    let mut nodes: Vec<SyntaxNode> = Vec::new();
    for f in header.children().filter(|n| n.kind() == FIELD) {
        let Some((fname, frange)) = name_of(&f) else { continue };
        let (ty, cond) = match written_type(&f) {
            Some(t) => cx.resolve_whole(file, &t, None),
            None => {
                cx.error(file, frange, format!("the field `{fname}` needs a type: `{fname}: Type`"), None);
                (Ty::Error, Within::default())
            }
        };
        cx.hir.field_conds |= !cond.is_none();
        if fields.iter().any(|x| x.name == fname) {
            cx.error(file, frange, format!("`{fname}` is declared twice in `{tname}`"), None);
            continue;
        }
        let default = initializer(&f).map(|expr| add_default(cx, file, &tname, &fname, ty, expr));
        if let Some(d) = default {
            keep_ret(cx, d, &cond);
        }
        cx.trait_field_vis.insert((id, fname.clone()), vis_of(&f));
        let (mutable, parts) = (token(&f, VAR_KW).is_some(), cond.without_own());
        fields.push(FieldDef { name: fname.clone(), ty, mutable, weak: false, cond: cond.own, parts });
        params.push(Param { name: fname, ty, default, inout: false, lazy: false, variadic: false });
        nodes.push(f);
    }
    // Its members see `Self`.
    let mut scope = generics.clone();
    scope.push(cx.hir.traits[id.0 as usize].self_param);
    cx.scope = scope;
    for (f, n) in fields.iter().zip(&nodes) {
        let range = name_of(n).map_or(n.text_range(), |(_, r)| r);
        let add = |cx: &mut Cx, members: &mut Vec<TraitMember>, name: String, setter: bool| {
            let index = members.len();
            let def = FuncDef {
                name: format!("{tname}.{name}"),
                kind: FuncKind::Trait { trait_: id, index },
                params: if setter {
                    vec![Param {
                        name: "value".into(),
                        ty: f.ty,
                        default: None,
                        inout: false,
                        lazy: false,
                        variadic: false,
                    }]
                } else {
                    Vec::new()
                },
                ret: if setter { Ty::Unit } else { f.ty },
                body: None,
                span: Span { file, range },
                generics: cx.scope.clone(),
            };
            let func = cx.add_func(def, Source::TraitField { file, node: n.clone() }, RetState::Known);
            keep_cond(cx, func, &f.whole(), setter);
            members.push(TraitMember {
                name,
                func,
                required: true,
                getter: !setter,
                mutates: setter,
                is_static: false,
            });
        };
        add(cx, members, f.name.clone(), false);
        if f.mutable {
            add(cx, members, format!("{}$set", f.name), true);
        }
    }
    cx.scope = generics.clone();
    let state = AdtId(cx.hir.adts.len() as u32);
    cx.hir.adts.push(AdtDef {
        name: format!("{tname}.parts"),
        kind: AdtKind::Value,
        fields: fields.clone(),
        ctor: FuncId(u32::MAX),
        variants: Vec::new(),
        generics: generics.clone(),
        impls: Vec::new(),
        shared: false,
        trusted: false,
        confined: false,
        open: false,
        parent: None,
        inherited: 0,
    });
    cx.members.push(HashMap::new());
    cx.member_vis.push(HashMap::new());
    cx.member_owner.push(HashMap::new());
    cx.adt_pkg.push(cx.pkgs.pkg_of(file));
    for (i, n) in nodes.iter().enumerate() {
        annotations::note(cx, file, n, Annotated::Field(state, i), Target::Field);
    }
    let ret = cx.hir.self_ty(state);
    let init = FuncDef {
        // Messages about its arguments name the trait.
        name: tname.clone(),
        kind: FuncKind::Free,
        params,
        ret,
        body: None,
        span: Span { file, range: name_of(node).map_or(header.text_range(), |(_, r)| r) },
        generics,
    };
    let f = cx.add_func(init, Source::TraitInit { file, node: node.clone(), trait_: id }, RetState::Known);
    for (i, field) in fields.iter().enumerate() {
        keep_param(cx, f, i, &field.whole());
    }
    cx.hir.trait_inits.insert(id, (f, state));
    cx.hir.traits[id.0 as usize].fields = fields;
    cx.scope = outer;
}

/// The first parent of an enum when it names a backing type, an integer
/// type or `String`, rather than a trait: `enum Level: Int`.
fn backing_parent(cx: &Cx, id: AdtId, node: &SyntaxNode) -> Option<SyntaxNode> {
    if cx.hir.adts[id.0 as usize].kind != AdtKind::Enum {
        return None;
    }
    let parent = child(node, PARENTS)?.children().find(|n| n.kind() == PARENT)?;
    let text: String = parent.text().to_string().split_whitespace().collect();
    let ints = ["Int", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "String"];
    let c_types = text.strip_prefix("c.").is_some_and(|t| crate::foreign::C_INT_NAMES.contains(&t));
    (ints.contains(&text.as_str()) || c_types).then_some(parent)
}

/// Read an enum's backing type and its variants' values: an integer
/// counts up from the previous one (from 0), a string defaults to the
/// variant's name.
fn backing_values(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    node: &SyntaxNode,
    variants: &[VariantDef],
    inits: &[Option<SyntaxNode>],
) {
    let parent = backing_parent(cx, id, node);
    let Some(parent) = parent else {
        if let Some(e) = inits.iter().flatten().next() {
            cx.error(
                file,
                e.text_range(),
                "a variant has a backing value only when the enum names its type",
                Some("write the type after the name: `enum Level: Int { Low = 1 }`".into()),
            );
        }
        return;
    };
    let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { return };
    let ty = cx.resolve_type(file, &tnode, Some(id));
    if let Some(v) = variants.iter().find(|v| !v.fields.is_empty()) {
        cx.error(
            file,
            parent.text_range(),
            format!("an enum with a backing value has no fields in its variants, and `{}` has some", v.name),
            None,
        );
        return;
    }
    let mut values: Vec<crate::RawValue> = Vec::new();
    for (v, init) in variants.iter().zip(inits) {
        let value = match (ty, init) {
            (Ty::Int(t), None) => {
                let next = match values.last() {
                    Some(crate::RawValue::Int(n)) => n + 1,
                    _ => 0,
                };
                if !int_fits(t, next) {
                    let (_, r) = name_of(node).unwrap();
                    cx.error(
                        file,
                        r,
                        format!("the value of `{}`, {next}, does not fit in {}", v.name, cx.show(ty)),
                        None,
                    );
                    return;
                }
                crate::RawValue::Int(next)
            }
            (Ty::Int(t), Some(e)) => match int_literal(e) {
                Some(n) if int_fits(t, n) => crate::RawValue::Int(n),
                Some(n) => {
                    cx.error(file, e.text_range(), format!("{n} does not fit in {}", cx.show(ty)), None);
                    return;
                }
                None => {
                    cx.error(file, e.text_range(), "a backing value is an integer literal, such as `1` or `-1`", None);
                    return;
                }
            },
            (Ty::Str, None) => crate::RawValue::Str(format!("\"{}\"", v.name)),
            (Ty::Str, Some(e)) if e.kind() == STRING_LIT && !e.children().any(|c| c.kind() == INTERP) => {
                // An unterminated literal is already a syntax error, and
                // would not parse again inside generated members.
                if !terminated(&e.text().to_string()) {
                    return;
                }
                crate::RawValue::Str(e.text().to_string())
            }
            (Ty::Str, Some(e)) => {
                cx.error(file, e.text_range(), "a backing value is a string literal without `${...}`", None);
                return;
            }
            _ => return,
        };
        if let Some(i) = values.iter().position(|x| *x == value) {
            let (_, r) = name_of(node).unwrap();
            cx.error(
                file,
                r,
                format!("`{}` and `{}` have the same backing value", variants[i].name, v.name),
                Some("each variant's value must be its own, so that `fromRaw` finds one".into()),
            );
            return;
        }
        values.push(value);
    }
    cx.hir.backings.insert(id, crate::Backing { ty, values });
}

/// Whether a string literal's text parses again on its own: an
/// unterminated one does not.
fn terminated(t: &str) -> bool {
    dovy_syntax::parse(&format!("const X = {t}\n")).errors().is_empty()
}

/// An integer literal, maybe negative: `1`, `-1`, `0xFF`.
fn int_literal(e: &SyntaxNode) -> Option<i128> {
    let (neg, lit) = match e.kind() {
        LITERAL => (false, e.clone()),
        PREFIX_EXPR if e.first_token().is_some_and(|t| t.kind() == MINUS) => {
            (true, e.children().find(|n| n.kind() == LITERAL)?)
        }
        _ => return None,
    };
    let tok = lit.first_token().filter(|t| t.kind() == INT_NUMBER)?;
    let text = tok.text().replace('_', "");
    let v = match text.get(..2) {
        Some("0x") => u128::from_str_radix(&text[2..], 16),
        Some("0b") => u128::from_str_radix(&text[2..], 2),
        Some("0o") => u128::from_str_radix(&text[2..], 8),
        _ => text.parse::<u128>(),
    }
    .ok()?;
    let v = i128::try_from(v).ok()?;
    Some(if neg { -v } else { v })
}

fn int_fits(t: crate::IntTy, n: i128) -> bool {
    let bits = t.bits();
    if t.signed() {
        let half = 1i128 << (bits - 1);
        (-half..half).contains(&n)
    } else {
        (0..(1i128 << bits)).contains(&n)
    }
}

/// The traits a type lists after `:`, and per member of each, the function
/// that implements it (chapter 5.4). Defaults the type does not replace
/// become its members.
/// `T by field` (chapter 5.5): the field holding the part, and its name.
fn delegate_part(
    cx: &mut Cx,
    file: usize,
    id: AdtId,
    d: &SyntaxNode,
    names: &HashMap<String, Member>,
) -> Option<(usize, String)> {
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let Some(e) = d.children().next().filter(|e| e.kind() == PATH_EXPR) else {
        cx.error(
            file,
            d.text_range(),
            "`by` names a field of the type that holds the part",
            Some(format!("declare the part in `{adt_name}`'s header: `{adt_name}(part: Type) : Trait by part`")),
        );
        return None;
    };
    let fname = e.text().to_string().trim().to_string();
    let Some(Member::Field(index)) = names.get(&fname).copied() else {
        cx.error(file, e.text_range(), format!("`{fname}` is not a field of `{adt_name}`"), None);
        return None;
    };
    let def = &cx.hir.adts[id.0 as usize];
    // The fields of a value are never `var`: they change with the binding.
    let mutable = def.fields[index].mutable && def.kind == AdtKind::Class;
    if mutable {
        cx.error(
            file,
            e.text_range(),
            format!("`{fname}` is a `var`, and a part is never replaced"),
            Some(format!("declare it without `var`: `{fname}: Type`")),
        );
        return None;
    }
    Some((index, fname))
}

/// The method of `id` that forwards the trait member `member` to the part
/// in field `field`: `fun find(id: Int): User? = self.inner.find(id)`, its
/// signature the member's for this type, its body written as text.
#[allow(clippy::too_many_arguments)]
fn forwarder(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    node: &SyntaxNode,
    tr: &TraitRef,
    member: FuncId,
    getter: bool,
    field: usize,
    fname: &str,
) -> Option<FuncId> {
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let (_, at) = name_of(node)?;
    let t = cx.hir.traits[tr.trait_.0 as usize].clone();
    let mdef = cx.hir.funcs[member.0 as usize].clone();
    let mname = mdef.name.rsplit('.').next().unwrap_or(&mdef.name).to_string();
    let _ = field;
    if mdef.generics.len() > t.generics.len() + 1 {
        cx.not_yet(file, at, &format!("forwarding `{mname}`, which has type parameters of its own"));
        return None;
    }
    if mdef.params.iter().any(|p| p.inout || p.lazy || p.variadic || p.default.is_some()) {
        cx.not_yet(
            file,
            at,
            &format!("forwarding `{mname}`, which has an `inout`, `lazy`, variadic or default parameter"),
        );
        return None;
    }
    let self_ty = cx.hir.self_ty(id);
    let mut s: Vec<(ParamId, Ty)> = t.generics.iter().copied().zip(tr.args.iter().copied()).collect();
    s.push((t.self_param, self_ty));
    let params: Vec<Param> =
        mdef.params.iter().map(|p| Param { ty: cx.hir.subst(p.ty, &s), default: None, ..p.clone() }).collect();
    let known = cx.ret_state[member.0 as usize] == RetState::Known;
    let ret = if known { cx.hir.subst(mdef.ret, &s) } else { Ty::Error };
    let args: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
    let text = if getter {
        format!("fun {mname}() = self.{fname}.{mname}\n")
    } else {
        format!("fun {mname}() = self.{fname}.{mname}({})\n", args.join(", "))
    };
    cx.hir.generated.push((id, text.clone()));
    let parse = dovy_syntax::parse(&text);
    let decl = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let mutates = mdef_mutates(cx, tr, member) && cx.hir.adts[id.0 as usize].kind != AdtKind::Class;
    let def = FuncDef {
        name: format!("{adt_name}.{mname}"),
        kind: FuncKind::Method { adt: id, mutates },
        params,
        ret,
        body: None,
        span: Span { file, range: at },
        generics: cx.hir.adts[id.0 as usize].generics.clone(),
    };
    let state = if known { RetState::Known } else { RetState::Infer };
    Some(cx.add_func(def, Source::Generated { file, node: decl, at }, state))
}

/// Whether the trait member `member` is a `mut fun`.
fn mdef_mutates(cx: &Cx, tr: &TraitRef, member: FuncId) -> bool {
    cx.hir.traits[tr.trait_.0 as usize].members.iter().any(|m| m.func == member && m.mutates)
}

/// A trait's default member, as a member of a type that takes it.
fn default_member(getter: bool, is_static: bool, f: FuncId) -> Member {
    if getter && is_static {
        Member::StaticGetter(f)
    } else if getter {
        Member::Getter(f)
    } else if is_static {
        Member::Static(f)
    } else {
        Member::Method(f)
    }
}

fn adt_impls(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    node: &SyntaxNode,
    names: &mut HashMap<String, Member>,
    overrides: &HashMap<String, TextRange>,
    replaced_inherited: &[String],
    overloads: &mut Vec<(String, FuncId, TextRange)>,
) -> Vec<Impl> {
    let inherited = crate::inherit::inherited_impls(cx, id, names);
    let Some(parents) = child(node, PARENTS) else {
        for (name, range) in overrides {
            if !replaced_inherited.contains(name) {
                nothing_to_override(cx, file, id, name, *range);
            }
        }
        return inherited;
    };
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();
    let own = names.clone();
    let self_ty = cx.hir.self_ty(id);
    let superclass = cx.superclasses.get(&id).map(|(p, _)| p.clone());
    let mut impls: Vec<Impl> = Vec::new();
    // Defaults taken from a trait, by name.
    let mut defaults: HashMap<String, TraitId> = HashMap::new();
    // Names that replace a trait's default.
    let mut replaced: HashSet<String> = HashSet::new();
    let backing = backing_parent(cx, id, node);
    // The traits listed, then those they extend (chapter 5.2), which the
    // type implements with the same members.
    // A trait delegated to a part (5.5) carries the part's field, which
    // the traits it extends are delegated to as well.
    type Entry = (Option<SyntaxNode>, Option<(TraitRef, TextRange, Vec<Within>)>, Option<(usize, String)>);
    let mut queue: Vec<Entry> =
        parents.children().filter(|n| n.kind() == PARENT).map(|p| (Some(p), None, None)).collect();
    let mut next = 0;
    while next < queue.len() {
        let (listed, implied, mut part) = queue[next].clone();
        next += 1;
        let (tr, trange, conds) = if let Some((tr, r, conds)) = implied {
            if impls.iter().chain(inherited.iter()).any(|i| i.trait_ref.trait_ == tr.trait_) {
                continue;
            }
            (tr, r, conds)
        } else {
            let Some(parent) = listed else { continue };
            if backing.as_ref() == Some(&parent) {
                continue;
            }
            if superclass.as_ref() == Some(&parent) {
                continue;
            }
            // A superclass refused already (a cycle) is not a trait either.
            if superclass.is_none() && crate::inherit::superclass_entry(cx, file, &parent).is_some() {
                continue;
            }
            if let Some(class) = superclass.as_ref().and_then(|_| crate::inherit::superclass_entry(cx, file, &parent)) {
                let cname = cx.hir.adts[class.0 as usize].name.clone();
                cx.error(
                    file,
                    parent.text_range(),
                    format!("`{adt_name}` already has a superclass, and a class has at most one"),
                    Some(format!(
                        "implement a trait that `{cname}` implements, or delegate to a part: `Trait by field`"
                    )),
                );
                continue;
            }
            if let Some(d) = child(&parent, DELEGATE) {
                let Some(found) = delegate_part(cx, file, id, &d, names) else { continue };
                part = Some(found);
            }
            let stated = cx.trait_states.get(&id).filter(|(p, _)| *p == parent).map(|(_, tr)| tr.clone());
            let Some(tnode) = parent.children().find(|n| is_type_node(n.kind())) else { continue };
            if let Some(tr) = stated {
                (tr, tnode.text_range(), Vec::new())
            } else {
                // A trait with fields not taken was reported (5.3).
                if trait_entry(cx, file, &parent).is_some_and(|t| !cx.hir.traits[t.0 as usize].fields.is_empty()) {
                    continue;
                }
                if let Some(a) = child(&parent, ARG_LIST) {
                    let shown = tnode.text().to_string();
                    cx.error(
                        file,
                        a.text_range(),
                        format!("`{shown}` has no fields, so it takes no arguments"),
                        Some(format!("remove the arguments: `{shown}`")),
                    );
                    continue;
                }
                // What is delegated gives what the part gives.
                let found = if part.is_some() {
                    cx.resolve_trait_ref(file, &tnode, Some(id)).map(|tr| (tr, Vec::new()))
                } else {
                    cx.resolve_trait_whole(file, &tnode, Some(id))
                };
                let Some((tr, conds)) = found else { continue };
                (tr, tnode.text_range(), conds)
            }
        };
        let tname = cx.hir.traits[tr.trait_.0 as usize].name.clone();
        // An operator trait may be implemented again with another right
        // operand (4.7); `Out` is not part of an implementation's identity.
        let operator = cx.hir.traits[tr.trait_.0 as usize].members.len() == 1
            && OPERATOR_METHODS.contains(&cx.hir.traits[tr.trait_.0 as usize].members[0].name.as_str())
            && cx.prelude_item(&tname) == Some(Item::Trait(tr.trait_));
        let same =
            |i: &Impl| i.trait_ref.trait_ == tr.trait_ && (!operator || i.trait_ref.args.first() == tr.args.first());
        if impls.iter().any(same) {
            cx.error(file, trange, format!("`{tname}` is listed twice"), None);
            continue;
        }
        let again = impls.iter().any(|i| i.trait_ref.trait_ == tr.trait_);
        if inherited.iter().any(|i| i.trait_ref.trait_ == tr.trait_) {
            cx.error(
                file,
                trange,
                format!("`{adt_name}` implements `{tname}` through its superclass already"),
                Some(format!("remove `{tname}` here; override the members to change them")),
            );
            continue;
        }
        let members: Vec<(String, FuncId, bool, bool, bool)> = cx.hir.traits[tr.trait_.0 as usize]
            .members
            .iter()
            .map(|m| (m.name.clone(), m.func, m.required, m.getter, m.is_static))
            .collect();
        let orders = is_ord(cx, tr.trait_);
        let mut funcs = Vec::new();
        let mut missing = Vec::new();
        for (mname, mfunc, required, getter, is_static) in members {
            // A member forwarded to a part: replaced with `override`, and
            // otherwise forwarded, a default or a requirement alike.
            if let Some((field, fname)) = part.as_ref().filter(|_| !is_static) {
                let mine = match own.get(&mname).copied() {
                    Some(Member::Method(f)) if !getter => Some(Some(f)),
                    Some(Member::Getter(f)) if getter => Some(Some(f)),
                    None => Some(None),
                    // A field, or a member of the wrong kind: the usual rules.
                    _ => None,
                };
                match mine {
                    Some(Some(f)) => {
                        if !overrides.contains_key(&mname) {
                            let span = cx.hir.funcs[f.0 as usize].span;
                            cx.error(
                                span.file,
                                span.range,
                                format!("`{mname}` replaces the member `{tname}` forwards to `{fname}`"),
                                Some(format!("mark it `override`: `override {}`", if getter { "get" } else { "fun" })),
                            );
                        }
                        replaced.insert(mname.clone());
                        if cx.ret_state[f.0 as usize] == RetState::Infer
                            && cx.ret_state[mfunc.0 as usize] == RetState::Known
                        {
                            let s = cx.hir.impl_subst(self_ty, &tr, mfunc, f);
                            let ret = cx.hir.funcs[mfunc.0 as usize].ret;
                            cx.hir.funcs[f.0 as usize].ret = cx.hir.subst(ret, &s);
                            cx.ret_state[f.0 as usize] = RetState::Known;
                        }
                        funcs.push(f);
                        continue;
                    }
                    Some(None) => {
                        // Written again by a trait that extends this one:
                        // the same member, forwarded already.
                        let again = defaults.get(&mname).is_some_and(|d| extends(cx, *d, tr.trait_));
                        if again && let Some(Member::Method(f) | Member::Getter(f)) = names.get(&mname).copied() {
                            funcs.push(f);
                        } else if let Some(other) = defaults.get(&mname) {
                            let oname = cx.hir.traits[other.0 as usize].name.clone();
                            let (_, range) = name_of(node).unwrap();
                            cx.error(
                                file,
                                range,
                                format!("both `{oname}` and `{tname}` give `{adt_name}` a `{mname}`"),
                                Some(format!(
                                    "replace it here: `override {} {mname} ...`",
                                    if getter { "get" } else { "fun" }
                                )),
                            );
                            funcs.push(mfunc);
                        } else if let Some(f) = forwarder(cx, id, file, node, &tr, mfunc, getter, *field, fname) {
                            defaults.insert(mname.clone(), tr.trait_);
                            names.insert(mname.clone(), if getter { Member::Getter(f) } else { Member::Method(f) });
                            funcs.push(f);
                        } else {
                            funcs.push(mfunc);
                        }
                        continue;
                    }
                    None => {}
                }
            }
            let what = if getter && is_static {
                "static property"
            } else if getter {
                "property"
            } else if is_static {
                "static function"
            } else {
                "method"
            };
            // Several implementations of one operator trait: each takes the
            // method whose operand is its right operand.
            let rhs = tr.args.first().copied();
            let takes = |cx: &Cx, f: FuncId| cx.hir.funcs[f.0 as usize].params.first().map(|p| p.ty) == rhs;
            if operator && !getter {
                let first = match own.get(&mname) {
                    Some(Member::Method(f)) if takes(cx, *f) => Some(*f),
                    _ => None,
                };
                let chosen = first.or_else(|| {
                    let at = overloads.iter().position(|(n, f, _)| *n == mname && takes(cx, *f))?;
                    Some(overloads.remove(at).1)
                });
                if let Some(f) = chosen {
                    funcs.push(f);
                    continue;
                }
                if again {
                    let shown = rhs.map(|t| cx.show(t)).unwrap_or_default();
                    cx.error(
                        file,
                        trange,
                        format!("`{adt_name}` has no `{mname}` taking `{shown}` for this `{tname}`"),
                        Some(format!("add `fun {mname}(other: {shown})`")),
                    );
                    funcs.push(mfunc);
                    continue;
                }
            }
            // The hidden setter of a trait's `var` field (5.3).
            if let Some(field) = mname.strip_suffix("$set") {
                match own.get(field).copied() {
                    Some(Member::Field(index)) => funcs.push(field_setter(cx, id, file, index, trange)),
                    _ => funcs.push(mfunc),
                }
                continue;
            }
            let imp = match own.get(&mname).copied() {
                Some(Member::Method(f)) if !getter && !is_static => Some(f),
                Some(Member::Static(f)) if is_static && !getter => Some(f),
                Some(Member::StaticGetter(f)) if is_static && getter => Some(f),
                Some(Member::Getter(f)) if getter && !is_static => Some(f),
                Some(Member::Field(index)) if getter && !is_static => Some(field_getter(cx, id, file, index, trange)),
                Some(_) => {
                    cx.error(
                        file,
                        trange,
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
                None if required || (orders && !defaults.contains_key(&mname)) => {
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
                        names.insert(mname, default_member(getter, is_static, mfunc));
                    }
                    funcs.push(mfunc);
                }
            }
        }
        if !missing.is_empty() {
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let s = if missing.len() == 1 { "" } else { "s" };
            let help = orders.then(|| order_help(cx, self_ty, "override "));
            cx.error(
                file,
                trange,
                format!("`{adt_name}` does not implement the member{s} {list} that `{tname}` requires"),
                help,
            );
        }
        for s in cx.hir.with_supers(&tr, Some(self_ty)).into_iter().skip(1) {
            let above = crate::within::above(&cx.hir, tr.trait_, &conds, s.trait_);
            queue.push((None, Some((s, trange, above)), part.clone()));
        }
        impls.push(Impl { trait_ref: tr, funcs, conds });
    }
    for (name, range) in overrides {
        if !replaced.contains(name)
            && !replaced_inherited.contains(name)
            && !impls.iter().any(|i| implements_member(cx, i, name))
        {
            nothing_to_override(cx, file, id, name, *range);
        }
    }
    let mut all = inherited;
    all.extend(impls);
    all
}

/// The methods of the prelude's operator traits, which a type may
/// implement several times with different right operands (4.7).
pub(crate) const OPERATOR_METHODS: &[&str] =
    &["add", "sub", "mul", "div", "rem", "pow", "bitAnd", "bitOr", "bitXor", "shl", "shr", "matmul"];

/// Whether the trait `sub` extends `above`, itself or through others.
fn extends(cx: &Cx, sub: crate::TraitId, above: crate::TraitId) -> bool {
    cx.hir.traits[sub.0 as usize].supers.iter().any(|s| s.trait_ == above || extends(cx, s.trait_, above))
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

/// The hidden setter `name$set(value)` of the field `index`, implementing
/// a trait's `var` field (5.3).
fn field_setter(cx: &mut Cx, adt: AdtId, file: usize, index: usize, range: TextRange) -> FuncId {
    let f = &cx.hir.adts[adt.0 as usize].fields[index];
    let (name, ty) = (f.name.clone(), f.ty);
    let def = FuncDef {
        name: format!("{}.{name}$set", cx.hir.adts[adt.0 as usize].name),
        kind: FuncKind::Method { adt, mutates: cx.hir.adts[adt.0 as usize].kind.is_value() },
        params: vec![Param { name: "value".into(), ty, default: None, inout: false, lazy: false, variadic: false }],
        ret: Ty::Unit,
        body: None,
        span: Span { file, range },
        generics: cx.scope.clone(),
    };
    let cond = f.whole();
    let func = cx.add_func(def, Source::FieldSetter { file, adt, index }, RetState::Known);
    keep_cond(cx, func, &cond, true);
    func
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
    let cond = f.whole();
    let func = cx.add_func(def, Source::FieldGetter { file, adt, index }, state);
    keep_cond(cx, func, &cond, false);
    func
}

/// The getter of a field of a type with the condition `cond` gives what
/// meets it, and its setter asks for it (32.2).
fn keep_cond(cx: &mut Cx, func: FuncId, cond: &Within, setter: bool) {
    if setter { keep_param(cx, func, 0, cond) } else { keep_ret(cx, func, cond) }
}

/// The parameter `i` of `func` meets the conditions of its written type,
/// and so do its parts.
pub(crate) fn keep_param(cx: &mut Cx, func: FuncId, i: usize, cond: &Within) {
    if let Some(c) = cond.own {
        cx.hir.param_conds.insert((func, i), c);
    }
    if !cond.parts.is_empty() {
        cx.hir.param_parts.insert((func, i), cond.without_own());
    }
}

fn keep_ret(cx: &mut Cx, func: FuncId, cond: &Within) {
    if let Some(c) = cond.own {
        cx.hir.ret_conds.insert(func, c);
    }
    if !cond.parts.is_empty() {
        cx.hir.ret_parts.insert(func, cond.without_own());
    }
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

/// A value is stored inline, so it cannot contain itself. An enum can:
/// a field of a variant whose type reaches the enum again, through values
/// and enums stored inline (and nullable ones), is stored in a box
/// (chapter 2.6), which breaks the cycle. So only a cycle of values,
/// with no enum on the way, is an error.
fn check_value_cycles(cx: &mut Cx, adts: &[AdtSyntax]) {
    /// The value or enum a field's type stores inline, if any.
    fn inline_adt(cx: &Cx, ty: Ty) -> Option<AdtId> {
        let mut ty = ty;
        while let Some(i) = cx.hir.inner(ty) {
            ty = i;
        }
        let (inner, _) = cx.hir.adt_of(ty)?;
        cx.hir.adts[inner.0 as usize].kind.is_value().then_some(inner)
    }
    /// Whether `id` reaches `target` through fields stored inline;
    /// `through_enums` lets the walk go into enums' variants.
    fn visit(cx: &Cx, id: AdtId, target: AdtId, through_enums: bool, seen: &mut Vec<AdtId>) -> bool {
        let def = &cx.hir.adts[id.0 as usize];
        if def.kind == AdtKind::Enum && !through_enums && id != target {
            return false;
        }
        for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields)) {
            if let Some(inner) = inline_adt(cx, f.ty) {
                if inner == target {
                    return true;
                }
                if !seen.contains(&inner) {
                    seen.push(inner);
                    if visit(cx, inner, target, through_enums, seen) {
                        return true;
                    }
                }
            }
        }
        false
    }
    for adt in adts {
        let def = &cx.hir.adts[adt.id.0 as usize];
        if def.kind != AdtKind::Enum {
            continue;
        }
        let mut boxed = Vec::new();
        for (vi, v) in def.variants.iter().enumerate() {
            for (fi, f) in v.fields.iter().enumerate() {
                if let Some(inner) = inline_adt(cx, f.ty)
                    && (inner == adt.id || visit(cx, inner, adt.id, true, &mut vec![inner]))
                {
                    boxed.push((adt.id, vi, fi));
                }
            }
        }
        cx.hir.boxed_fields.extend(boxed);
    }
    for adt in adts {
        let kind = cx.hir.adts[adt.id.0 as usize].kind;
        if kind != AdtKind::Value {
            continue;
        }
        if visit(cx, adt.id, adt.id, false, &mut Vec::new()) {
            let name = cx.hir.adts[adt.id.0 as usize].name.clone();
            let (_, range) = name_of(&adt.node).unwrap();
            cx.error(
                adt.file,
                range,
                format!("the value `{name}` contains itself, so it would have no size"),
                Some("a value is stored inline; hold the inner one in a class, a `Box` or a collection".into()),
            );
            // Break the cycle so later passes terminate.
            let def = &mut cx.hir.adts[adt.id.0 as usize];
            for f in def.fields.iter_mut() {
                if matches!(f.ty, Ty::Adt(_) | Ty::Nullable(_)) {
                    f.ty = Ty::Error;
                }
            }
        }
    }
}
