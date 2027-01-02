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

mod annotations;
mod bodies;
mod check;
pub use check::secret::hidden_options;
pub use check::{PythonUsed, request_python_used, take_python_used};
mod chains;
mod codecs;
mod collect;
pub mod comptime;
pub mod conds;
mod constraints;
mod consume;
pub mod contracts;
pub mod costs;
pub mod costs_report;
mod declared;
mod derive;
mod diff;
mod docquery;
mod docrepo;
mod doubles;
pub mod effects;
pub mod embed;
mod exhaust;
pub mod facts;
pub mod facts_report;
mod finished;
pub mod foreign;
mod formats;
pub mod fused;
mod gates;
mod gohandles;
mod graphql;
pub mod half;
mod handed;
pub mod incremental;
mod inherit;
mod init_cycles;
pub mod inject;
pub mod kernel;
pub mod libm;
mod lints;
pub mod live;
pub mod manifest;
mod mapper;
mod marks;
pub mod named;
mod names;
pub mod native;
mod packages;
mod pulled;
mod quote;
mod reflect;
pub mod replicated;
mod repo;
mod requires;
pub mod schema;
mod scriptapi;
mod security;
mod sharing;
mod signatures;
mod swaps;
pub mod switches;
pub mod tested;
pub mod testing;
mod tx;
pub mod ty;
pub mod uses;
mod views;
mod web;
mod web_clauses;
pub mod when;
pub mod within;
mod wrap;

use dovy_syntax::Parse;

/// Set by a build that writes [`Hir::generated_file`] next to its output:
/// the code the compiler writes for `@Data`, `@Builder` and `@Derive`
/// then has its positions in that file, where a debugger shows it and
/// steps through it, and no longer the one position of its type.
pub static GENERATED_FILE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub use annotations::EXPERIMENTAL;
pub use constraints::is_constraint;
pub use dovy_syntax::{TextRange, TextSize};
pub use effects::children as expr_children;
pub use marks::marked;
pub use packages::{import_key, official_import, official_name, official_package, plain_import, root_name};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnnId(pub u32);

/// `@Derive(Trait)` on a type.
#[derive(Debug, Clone, Copy)]
pub struct Derived {
    pub adt: AdtId,
    pub trait_: TraitId,
    pub span: Span,
}

/// `annotation Name(params) on targets` (chapter 13.3).
#[derive(Debug, Clone)]
pub struct AnnotationDef {
    /// `@Runtime`: run-time reflection tells its uses (13.5).
    pub runtime: bool,
    pub name: String,
    pub span: Span,
    pub params: Vec<AnnParam>,
    /// Where it may be written; `None` for anywhere.
    pub targets: Option<Vec<Target>>,
    /// Declared by the prelude: the compiler gives it its meaning.
    pub builtin: bool,
    /// The rules of a constraint of the program's own, one for each
    /// `Constraint<T>` it is declared with (24.1).
    pub rules: Vec<Rule>,
    /// Its functions when it is a `Codec<T>` (24.2).
    pub codec: Option<AnnCodec>,
    /// `include` of a `FieldRule` (24.2), which says whether a field is
    /// written or read.
    pub include: Option<FuncId>,
    /// Its functions `message`, `field` and `apply`, which take the
    /// annotation's arguments.
    pub message: Option<FuncId>,
    pub field: Option<FuncId>,
    pub apply: Option<FuncId>,
    /// `@Switchable`: whether its uses are on when the configuration does
    /// not say (13.6).
    pub switch: Option<bool>,
    /// The keys of `[annotations]` that name it, when it has a switch.
    pub switch_names: Vec<String>,
}

/// The members run-time reflection reaches, chosen by the author of the
/// type with `@Derive(Reflect(include = ...))` (13.5): each reach has those
/// of the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    Pub,
    Internal,
    All,
}

/// What a constraint declared as `Constraint<T>` checks: a `T`, or any
/// type that implements a trait, `Constraint<some Trait>`. `is_valid` takes
/// the annotation's arguments, then the value.
#[derive(Debug, Clone)]
pub struct Rule {
    pub ty: Ty,
    pub trait_: Option<TraitId>,
    pub is_valid: FuncId,
}

/// What an annotation declared as `Codec<T>` writes and reads: a `T`. Each
/// function takes the annotation's arguments first.
#[derive(Debug, Clone, Copy)]
pub struct AnnCodec {
    pub ty: Ty,
    pub encode: FuncId,
    pub decode: FuncId,
    pub shape: Option<FuncId>,
}

/// A codec on a type or a field, in the formats it is written for, by
/// name (none for all): the functions generated for it, which write a
/// value, read one and give its shape.
#[derive(Debug, Clone)]
pub struct CodecUse {
    pub owner: Annotated,
    pub formats: Vec<String>,
    pub write: FuncId,
    pub read: FuncId,
    pub shape: FuncId,
}

#[derive(Debug, Clone)]
pub struct AnnParam {
    pub name: String,
    pub ty: Ty,
    /// A constant computing the default value.
    pub default: Option<FuncId>,
}

/// The kinds of declaration an annotation may be written on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Type,
    Function,
    Field,
    Parameter,
    Variant,
    Property,
    Constant,
    Import,
    TypeArgument,
    Fact,
    /// An `extend` block; no annotation names it as its target.
    Extend,
}

impl Target {
    pub const ALL: [Target; 10] = [
        Target::Type,
        Target::Function,
        Target::Field,
        Target::Parameter,
        Target::Variant,
        Target::Property,
        Target::Constant,
        Target::Import,
        Target::TypeArgument,
        Target::Fact,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Target::Type => "Type",
            Target::Function => "Function",
            Target::Field => "Field",
            Target::Parameter => "Parameter",
            Target::Variant => "Variant",
            Target::Property => "Property",
            Target::Constant => "Constant",
            Target::Import => "Import",
            Target::TypeArgument => "TypeArgument",
            Target::Fact => "Fact",
            Target::Extend => "Extend",
        }
    }

    /// How a declaration of this kind is described in a message.
    pub fn describe(self) -> &'static str {
        match self {
            Target::Type => "a type",
            Target::Extend => "an `extend` block",
            Target::Function => "a function",
            Target::Field => "a field",
            Target::Parameter => "a parameter",
            Target::Variant => "a variant",
            Target::Property => "a property",
            Target::Constant => "a constant",
            Target::Import => "an import",
            Target::TypeArgument => "a type argument",
            Target::Fact => "a fact",
        }
    }
}

/// What an annotation is written on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Annotated {
    /// A function, method, property, or constant.
    Func(FuncId),
    Adt(AdtId),
    Trait(TraitId),
    Field(AdtId, usize),
    /// A type argument inside the type of a field, `List<@Email String>`:
    /// the field, and the argument's place ([`annotations::place_path`]).
    Place(AdtId, usize, u32),
    Variant(AdtId, usize),
    Param(FuncId, usize),
    /// An `extend` block: its file, and where it starts there. Only an
    /// annotation that wraps functions is written on one (13.6).
    Extend(u32, u32),
}

/// One annotation written on a declaration. Each argument, given or
/// default, is a constant the compiler computes (chapter 13.4).
#[derive(Debug, Clone)]
pub struct AnnotationUse {
    pub owner: Annotated,
    pub ann: AnnId,
    pub args: Vec<FuncId>,
    pub span: Span,
    /// As written in the composed annotation that brought it, whose use
    /// `span` is; `None` for one written on the declaration.
    pub part: Option<String>,
}

/// A file an annotation wrote with `emitResource(path, text)` (13.9): the
/// package that declares the annotation, and the path under its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub package: String,
    pub path: String,
    pub text: String,
}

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

/// The backing type of an enum and each variant's value (chapter 2.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Backing {
    pub ty: Ty,
    pub values: Vec<RawValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RawValue {
    Int(i128),
    /// A string, as its literal is written in the source.
    Str(String),
}

/// How a value type is laid out (chapter 10.5): `@Layout(C)` fixes C's
/// field order and padding, so that it crosses to C by value (25.8);
/// `@Layout(Packed)` leaves no padding; `@Align(n)` raises the alignment.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Repr {
    pub c: bool,
    pub packed: bool,
    pub align: Option<u32>,
    /// The file that declares the type.
    pub file: u32,
}

/// A block that runs on another node (chapter 29.4): the key it is sent
/// under, its entry point, what it captures and what it gives back.
#[derive(Debug, Clone)]
pub struct RemoteTask {
    pub key: String,
    pub entry: FuncId,
    pub captures: Vec<(String, Ty)>,
    pub ret: Ty,
    pub span: Span,
}

/// The checked package.
#[derive(Debug, Default, Clone)]
pub struct Hir {
    /// The conditions of type aliases (32.2), and the parameters and
    /// results whose written type has one.
    pub conds: Vec<conds::Cond>,
    pub param_conds: std::collections::HashMap<(FuncId, usize), u32>,
    pub ret_conds: std::collections::HashMap<FuncId, u32>,
    /// The conditions of the parts of these types: `List<Port>`.
    pub param_parts: std::collections::HashMap<(FuncId, usize), within::Within>,
    pub ret_parts: std::collections::HashMap<FuncId, within::Within>,
    /// Whether a type written in a declaration has a part with a condition.
    pub parts: bool,
    /// Whether a field has a condition, or a part of one.
    pub field_conds: bool,
    /// The `requires` and `ensures` of functions (32.6), in the order written.
    pub(crate) contracts: std::collections::HashMap<FuncId, Vec<contracts::Clause>>,
    /// The functions a clause calls (32.7).
    pub(crate) predicates: std::collections::HashSet<FuncId>,
    /// The facts that packages declare (13.6), those the parameters and
    /// results of functions name, and the functions marked `@Gives`.
    pub named_facts: Vec<named::FactDef>,
    pub(crate) param_facts: std::collections::HashMap<(FuncId, usize), named::Tags>,
    pub(crate) ret_facts: std::collections::HashMap<FuncId, named::Tags>,
    pub(crate) givers: std::collections::HashSet<FuncId>,
    /// The facts that an annotation of their package gives the result of a
    /// function, with `target.gives(...)`.
    pub(crate) vouched: std::collections::HashMap<FuncId, Vec<(u32, AnnId)>>,
    /// `sql.Loaded`, the fact of a loaded relation (24.6).
    pub(crate) loaded_fact: Option<u32>,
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
    pub show_trait: Option<TraitId>,
    /// The prelude's `CLayout`, which the types that cross to C have.
    pub c_layout_trait: Option<TraitId>,
    /// The `@Kernel` function (chapter 27.7) whose code each
    /// `__kernelPtx_name` gives: what reaches one needs the other, which
    /// no code may call.
    pub kernels: std::collections::HashMap<FuncId, FuncId>,
    pub ord_trait: Option<TraitId>,
    /// The prelude's `TypeKind`, what `T.kind` gives (chapter 13.5).
    pub type_kind: Option<AdtId>,
    /// The prelude's `Ptr<T>` and `CStr` (`c.Str`): addresses of C memory,
    /// not counted (chapters 10.8 and 15.2).
    pub ptr: Option<AdtId>,
    /// The prelude's `Array<T, N>` (chapter 2.8).
    pub array: Option<AdtId>,
    /// The prelude's `Simd<T, N>` and `Mask<N>` (chapter 27.5).
    pub simd: Option<AdtId>,
    pub mask: Option<AdtId>,
    /// The prelude's operator traits (`Add`, `Neg`, ...) and the operator
    /// each stands for, which the primitive types implement built in.
    pub operator_traits: Vec<(TraitId, Operator)>,
    pub cstr: Option<AdtId>,
    /// The prelude's `Tuple2` to `Tuple8`: `(A, B)` and longer (chapter 2.7).
    pub tuples: Vec<AdtId>,
    /// Each `lazy let`'s getter, and the initializer it runs once
    /// (chapter 3.1).
    pub lazy_lets: std::collections::HashMap<FuncId, FuncId>,
    /// In a test build, each `lazy let` that a test stubs, by its getter,
    /// and the function its readers call instead (chapter 19.7).
    pub stub_readers: std::collections::HashMap<FuncId, FuncId>,
    /// The prelude's `Lazy<T>`, the type of a `lazy` parameter.
    pub lazy: Option<AdtId>,
    /// The prelude's `Provider<T>` (chapter 24.4): it holds only a shared
    /// function, so it is safe to share whatever `T` is.
    pub provider: Option<AdtId>,
    /// The prelude's `__Indirect<T>`: the box a field of an enum variant
    /// is stored in when its type holds the enum again (chapter 2.6).
    pub indirect: Option<AdtId>,
    /// Those fields: (enum, variant, field). They keep their declared type;
    /// only how they are stored changes.
    pub boxed_fields: std::collections::HashSet<(AdtId, usize, usize)>,
    /// The prelude's `Dynamic`, the class behind `dyn` (chapter 2.15), and
    /// the trait `Anything`, which every type implements, for the value
    /// it holds.
    pub dynamic: Option<AdtId>,
    pub anything: Option<TraitId>,
    /// The prelude's `concatLists`, for spread arguments mixed with others.
    pub concat_lists: Option<FuncId>,
    /// The prelude's `__sublist`, for `[first, ...rest]` (chapter 8.2).
    pub sublist: Option<FuncId>,
    /// Methods and getters of classes that a subclass may replace: declared
    /// `open`, or replacing one in an `open class` (chapter 5.6).
    pub virtuals: std::collections::HashSet<FuncId>,
    /// Each `override` of a superclass member, and the member it replaces.
    pub overrides: std::collections::HashMap<FuncId, FuncId>,
    /// What each private function was found to say of its result, place 0,
    /// and of its parameters, from place 1 (32.6).
    pub(crate) inferred: std::collections::HashMap<FuncId, check::prove::Form>,
    /// Those of them whose body reads the value of a `const`, which another
    /// build may change.
    pub(crate) by_const: std::collections::HashSet<FuncId>,
    /// Per extended class: the function that computes its fields for a
    /// subclass's constructor, and the value type that holds them.
    pub parent_inits: std::collections::HashMap<AdtId, (FuncId, AdtId)>,
    /// Per trait with fields: the function that computes them from its
    /// header arguments for an implementing type's constructor, running
    /// its `init` blocks, and the value type holding them (chapter 5.3).
    pub trait_inits: std::collections::HashMap<TraitId, (FuncId, AdtId)>,
    /// Per class in a hierarchy: its method table, the superclass's
    /// entries first, so that an entry has one index in every subclass.
    pub method_tables: std::collections::HashMap<AdtId, Vec<TableEntry>>,
    /// The entry of an open class's table holding the method table of a
    /// trait it implements: an instance stored as `any Trait` takes the
    /// table of its own class from there.
    pub trait_entries: std::collections::HashMap<(AdtId, TraitId), usize>,
    /// A call to the member `f` on a `C` goes through the method table,
    /// at this entry, because a subclass of `C` replaces it.
    pub dispatch: std::collections::HashMap<(AdtId, FuncId), usize>,
    /// The prelude's `CFunction<F>`: `@Convention(C) F`.
    pub cfn: Option<AdtId>,
    /// `@Export` functions (chapter 15.2).
    pub exports: Vec<FuncId>,
    /// The function that C calls in the place of an `@Export` one with a
    /// `requires`: see `gates.rs`.
    pub gates: std::collections::BTreeMap<FuncId, FuncId>,
    /// `@Interrupt(line)` functions, by line (chapter 23.8).
    pub interrupts: std::collections::BTreeMap<u32, FuncId>,
    /// The functions a microcontroller's runtime calls, `@PanicHandler`,
    /// `@Allocate` and `@Deallocate`, by their annotation (chapter 23.8).
    pub runtime_calls: std::collections::BTreeMap<&'static str, FuncId>,
    /// `@Layout` and `@Align` of value types (chapter 10.5).
    pub reprs: std::collections::HashMap<AdtId, Repr>,
    /// Enums with a backing value, `enum Level: Int` (chapter 2.6).
    pub backings: std::collections::HashMap<AdtId, Backing>,
    /// Functions declared `@Foreign`: C functions, called through the C
    /// calling convention (chapter 15.2).
    pub foreign: std::collections::HashSet<FuncId>,
    /// Those declared `writes = false`: they write no memory of Dovy's and
    /// call nothing back, so a recorded run holds their result (33.4).
    pub foreign_reads: std::collections::HashSet<FuncId>,
    /// Functions only `unsafe` code may call (chapter 10.8).
    pub unsafe_funcs: std::collections::HashSet<FuncId>,
    /// The `@Foreign` functions that end with `c.Arg...`, a C `...`: a
    /// call passes any number of C values after the declared parameters.
    pub c_variadic: std::collections::HashSet<FuncId>,
    /// The prelude's `Closeable`, which `use` and the last release close
    /// (chapters 9.7 and 10.12).
    pub closeable: Option<TraitId>,
    /// The type parameters of every generic declaration, by [`ParamId`].
    pub params: Vec<GenericParam>,
    /// Methods marked `@ParksLocked`: they may park holding their object's
    /// lock, by the author's choice (chapter 11.6).
    pub parks_locked: Vec<FuncId>,
    /// Methods made by the compiler that only call the object's own methods
    /// (`__dynCall`, chapter 2.15): each of those takes the lock, so these
    /// hold none, while they convert the arguments and the result.
    pub unlocked: std::collections::HashSet<FuncId>,
    /// What the proof of lock order found in the calls that are written.
    pub locks: effects::Locks,
    /// The functions held to `@NoCopy` (chapter 33.1): a call makes their
    /// `inout` arguments held once before it.
    pub no_copy: std::collections::HashSet<FuncId>,
    /// Declared annotations, the prelude's built-ins included (chapter 13.3).
    pub annotation_defs: Vec<AnnotationDef>,
    /// Where the name of an annotation is written, and the one it names:
    /// what an editor follows. A place read twice is listed twice.
    pub annotation_names: Vec<(Span, AnnId)>,
    /// Every annotation written, in source order (chapter 13.1).
    pub annotations: Vec<AnnotationUse>,
    /// The traits each type asks for with `@Derive` (chapter 13.7).
    pub derives: Vec<Derived>,
    /// The types that are `@EncodedAs(String)`, each with the function
    /// that reads one from its text (24.2).
    pub text_forms: std::collections::HashMap<AdtId, FuncId>,
    /// The codecs of types and fields, `@Codec(C)` and the annotations
    /// that are one (24.2).
    pub codecs: Vec<CodecUse>,
    /// The data formats each type derives with `@Derive(Json)` and the
    /// like (chapter 24.2): generic code in the format's package reads and
    /// writes it, and reflection there sees every field, as the author
    /// asked (chapter 13.5).
    pub derive_formats: Vec<(AdtId, String)>,
    /// The types marked `@Derive(Reflect)`, which tell their members while
    /// the program runs, and which of them (chapter 13.5).
    pub reflected: Vec<(AdtId, Reach)>,
    /// The Dovy text of each member and type the compiler wrote for a
    /// type's annotations (`@Data`, `@Derive`, `@Builder`, enum members),
    /// in the order written, for the editor to show (chapter 18.5).
    pub generated: Vec<(AdtId, String)>,
    /// The same text as one file, for a debugger (20.2): the code of a
    /// generated member has its positions in it when [`GENERATED_FILE`] is
    /// set. Its file number is the count of the files checked, the prelude
    /// included. Empty when the program's own types have none.
    pub generated_file: String,
    /// Each member an annotation's `apply` generated with `quote` (13.9):
    /// the type, the annotation's name, whether it is static, and its
    /// text, for `dovy expand`.
    pub quoted: Vec<(AdtId, String, bool, String)>,
    /// The nested types and the declarations annotations generated (13.9):
    /// the file, the annotation, the code, and the type it is written on.
    pub declared: Vec<(usize, String, String, String)>,
    /// The files annotations emitted (13.9).
    pub resources: Vec<Resource>,
    /// The wrappers around each wrapped function, outermost first: where
    /// each annotation is written, and whether it is written on the type
    /// (13.6), for `dovy explain wrappers`.
    pub wrappers: Vec<(FuncId, Vec<(Span, String)>)>,
    /// The functions of `wrappers` that nothing wraps in this build: every
    /// annotation on them is switched off (13.6).
    pub switched_off: Vec<FuncId>,
    /// What is wrong in `[annotations]` of the configuration, which is not
    /// a source file: the command reports it.
    pub switch_problems: Vec<String>,
    /// The methods left out of an annotation of their type, and by what:
    /// `@Unwrapped`, or `only` or `except` of the annotation (13.6).
    pub exempt: Vec<(FuncId, AnnId, &'static str)>,
    /// The files of the standard library, the prelude's among them.
    pub std_files: Vec<usize>,
    /// Every route of the program's controllers and who may call it
    /// (24.12), for `dovy explain security`.
    pub ruled_routes: Vec<RuledRoute>,
    /// The `show()` of each type, generated or written (chapter 4.8).
    pub show_methods: std::collections::HashMap<AdtId, FuncId>,
    /// Traits implemented for built-in types in `extend` blocks
    /// (`extend Int : Describe`, chapter 4.7): the type, and per member of
    /// the trait the function that implements it, the trait's default
    /// when the block writes none.
    pub builtin_impls: Vec<(Ty, Impl)>,
    /// The generated equality of each class that derives `Eq` (with
    /// `@Data` or `@Derive(Eq, Hash)`): `__eq(other)`, and its `hash()`.
    pub eq_methods: std::collections::HashMap<AdtId, (FuncId, FuncId)>,
    /// The hidden classes of traits a lambda can implement (chapter 5.3),
    /// without those of which some lambda makes an instance.
    pub lambda_classes_unused: std::collections::HashSet<AdtId>,
    /// The generated `compare(other)` of each type with `@Derive(Ord)`.
    pub ord_methods: std::collections::HashMap<AdtId, FuncId>,
    /// The expansions of the reflective members a call finds through a
    /// trait or a method table (chapter 13.5), by the member and the types
    /// it is expanded for: what runs in place of that instance.
    pub late: std::collections::HashMap<(FuncId, Vec<Ty>), FuncId>,
    /// The types with `@Derive(Default)`: they get `static fun default()`.
    pub derive_default: Vec<(AdtId, Span)>,
    /// Warnings, such as unused imports: they do not stop the build.
    pub warnings: Vec<Diagnostic>,
    /// What only an editor shows: true, and maybe wanted as it is.
    pub hints: Vec<Diagnostic>,
    /// The remote tasks the compiler made, `on.run(node) { ... }`
    /// (chapter 29.4), for the cluster manifest (29.8).
    pub remote_tasks: Vec<RemoteTask>,
    /// The stages of distributed collections (29.10): the function whose
    /// body makes the stage, the `Bool` literal saying whether the stage is
    /// free of effects, and the stage's entry point, whose effects decide it.
    pub distributed_stages: Vec<(FuncId, ExprId, FuncId)>,
    /// The classes other nodes can call once published (chapter 29.5),
    /// with the methods a `Remote` reaches, for the cluster manifest.
    pub remote_classes: Vec<(AdtId, Vec<(String, FuncId)>)>,
    /// The package of each file, by its dotted path (`""` for the root and
    /// the prelude), which symbols include (chapter 12.1).
    pub file_packages: Vec<String>,
    /// The package of each type, as `file_packages` names it, but `std`
    /// for the prelude's.
    pub adt_packages: Vec<String>,
    /// In a test view: each `test` block's function, with its name
    /// (chapter 19.1).
    pub tests: Vec<(FuncId, String)>,
    /// The ambient types each function requires of its callers, as the
    /// checks of Dovy-UI infer them (30.11): the type's name and the
    /// smallest name of a function that reads it, for editors to show.
    pub ambient_requires: std::collections::HashMap<FuncId, Vec<(String, String)>>,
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
        Ty::Fn(self.intern(TyData::Fn(params, ret, FnMarks::default())))
    }

    /// A function type, `shared (A) -> R` when `shared`: its values capture
    /// only what is safe to share between fibers (chapter 11.5).
    pub fn fn_shared(&mut self, params: Vec<Ty>, ret: Ty, shared: bool) -> Ty {
        self.fn_marked(params, ret, FnMarks { shared, ..FnMarks::default() })
    }

    /// A function type with what is written before it.
    pub fn fn_marked(&mut self, params: Vec<Ty>, ret: Ty, marks: FnMarks) -> Ty {
        Ty::Fn(self.intern(TyData::Fn(params, ret, marks)))
    }

    /// What is written before a function type; nothing for another type.
    pub fn fn_marks(&self, ty: Ty) -> FnMarks {
        match ty {
            Ty::Fn(id) => match &self.types[id.0 as usize] {
                TyData::Fn(_, _, marks) => *marks,
                _ => FnMarks::default(),
            },
            _ => FnMarks::default(),
        }
    }

    /// The same function type with `marks` in place of its own.
    pub fn fn_with_marks(&mut self, ty: Ty, marks: FnMarks) -> Ty {
        match self.fn_of(ty) {
            Some((params, ret)) => {
                let params = params.to_vec();
                self.fn_marked(params, ret, marks)
            }
            None => ty,
        }
    }

    /// The parameters and result of a function type.
    pub fn fn_of(&self, ty: Ty) -> Option<(&[Ty], Ty)> {
        match ty {
            Ty::Fn(id) => match &self.types[id.0 as usize] {
                TyData::Fn(params, ret, _) => Some((params, *ret)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether `ty` is a `shared` function type.
    pub fn fn_is_shared(&self, ty: Ty) -> bool {
        self.fn_marks(ty).shared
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
                let marks = self.fn_marks(ty);
                let (params, ret) = self.fn_of(ty).unwrap();
                let (params, ret) = (params.to_vec(), ret);
                let params = params.into_iter().map(|p| self.subst(p, subst)).collect();
                let ret = self.subst(ret, subst);
                self.fn_marked(params, ret, marks)
            }
            _ => ty,
        }
    }

    /// How deep `ty` nests types in types: 0 for `Int`, 1 for
    /// `List<Int>`, 2 for `List<List<Int>>`.
    pub fn depth(&self, ty: Ty) -> u32 {
        match ty {
            Ty::Nullable(_) => self.depth(self.inner(ty).unwrap()),
            Ty::App(_) => 1 + self.adt_of(ty).unwrap().1.iter().map(|a| self.depth(*a)).max().unwrap_or(0),
            Ty::Dyn(_) => 1 + self.dyn_of(ty).unwrap().args.iter().map(|a| self.depth(*a)).max().unwrap_or(0),
            Ty::Fn(_) => {
                let (params, ret) = self.fn_of(ty).unwrap();
                1 + params.iter().map(|p| self.depth(*p)).max().unwrap_or(0).max(self.depth(ret))
            }
            _ => 0,
        }
    }

    /// Whether `ty` names the type parameter `p`.
    pub fn names(&self, ty: Ty, p: ParamId) -> bool {
        match ty {
            Ty::Param(q) => q == p,
            Ty::Nullable(_) => self.names(self.inner(ty).unwrap(), p),
            Ty::App(_) => self.adt_of(ty).unwrap().1.iter().any(|a| self.names(*a, p)),
            Ty::Dyn(_) => self.dyn_of(ty).unwrap().args.iter().any(|a| self.names(*a, p)),
            Ty::Fn(_) => {
                let (params, ret) = self.fn_of(ty).unwrap();
                params.iter().any(|a| self.names(*a, p)) || self.names(ret, p)
            }
            _ => false,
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
    /// Parameters, result, and what is written before them.
    Fn(Vec<Ty>, Ty, FnMarks),
}

/// What is written before a function type: `shared` (chapter 11.5), and
/// the effects its values are proved free of (chapter 34).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FnMarks {
    pub shared: bool,
    pub no_suspend: bool,
    pub no_alloc: bool,
    pub no_fail: bool,
}

impl FnMarks {
    /// As written: `@NoSuspend shared `, or nothing.
    pub fn text(self) -> String {
        let mut out = String::new();
        for (on, text) in [
            (self.no_suspend, "@NoSuspend "),
            (self.no_alloc, "@NoAlloc "),
            (self.no_fail, "@NoFail "),
            (self.shared, "shared "),
        ] {
            if on {
                out.push_str(text);
            }
        }
        out
    }

    /// Whether these effects are all excluded by `other` too.
    pub fn effects_within(self, other: FnMarks) -> bool {
        (!self.no_suspend || other.no_suspend) && (!self.no_alloc || other.no_alloc) && (!self.no_fail || other.no_fail)
    }
}

#[derive(Debug, Clone)]
pub struct GenericParam {
    pub name: String,
    /// The traits a type standing for it implements: `T: Shape`.
    pub bounds: Vec<TraitRef>,
    /// The type it stands for when left out: `E = Error`.
    pub default: Option<Ty>,
    /// `N: Int`: it stands for a compile-time integer, such as the size of
    /// an `Array<T, N>`, and reads as that `Int` in expressions.
    pub size: bool,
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
    /// The traits it extends (`trait Collection<T> : Iterable<T>`), in
    /// terms of its own type parameters (chapter 5.2).
    pub supers: Vec<TraitRef>,
    /// What the type arguments of each of `supers` meet, as written:
    /// `Port` in `trait Ports : Source<Port>` (32.2).
    pub super_conds: Vec<Vec<within::Within>>,
    /// The fields in its header (chapter 5.3): each implementing type
    /// holds them first, in this order.
    pub fields: Vec<FieldDef>,
}

#[derive(Debug, Clone)]
pub struct TraitMember {
    pub name: String,
    /// The declaration: without a body when `required`.
    pub func: FuncId,
    pub required: bool,
    /// A property (`get name: String`) rather than a method.
    pub getter: bool,
    /// A `mut fun`: it may change the value it is called on.
    pub mutates: bool,
    /// A `static fun`: called on a type, `T.parse(s)` (chapter 5.2).
    pub is_static: bool,
}

/// A type's implementation of a trait.
#[derive(Debug, Clone)]
pub struct Impl {
    pub trait_ref: TraitRef,
    /// Per member of the trait, the function that implements it for this
    /// type: its own method, a property made from a field, or the trait's
    /// default.
    pub funcs: Vec<FuncId>,
    /// The conditions of the type arguments, `Port` in `Source<Port>`, or
    /// nothing where none has one (32.2).
    pub conds: Vec<within::Within>,
}

/// An entry of a class's method table (chapter 5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableEntry {
    /// The member that runs for the class.
    Func(FuncId),
    /// The class's method table for this trait.
    Trait(TraitId),
}

/// `ty` seen as an instance of its ancestor class `owner`, with the type
/// table `tys` (the program's, or a copy of it).
pub fn ancestor(adts: &[AdtDef], tys: &mut TyTable, mut ty: Ty, owner: AdtId) -> Option<Ty> {
    loop {
        let (adt, args) = tys.adt_of(ty).map(|(a, x)| (a, x.to_vec()))?;
        if adt == owner {
            return Some(ty);
        }
        let def = &adts[adt.0 as usize];
        let parent = def.parent?;
        let s: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args.iter().copied()).collect();
        ty = tys.subst(parent, &s);
    }
}

/// The types that stand for type parameters, in an instance.
pub type Subst = [(ParamId, Ty)];

impl Hir {
    /// The conditions of the parameter `i` of `func`: its own, and those
    /// of its parts.
    pub fn param_whole(&self, func: FuncId, i: usize) -> within::Within {
        let own = self.param_conds.get(&(func, i)).copied();
        within::Within { own, ..self.param_parts.get(&(func, i)).cloned().unwrap_or_default() }
    }

    /// Whether values of `ty` can be used from two fibers at once without
    /// a data race (chapter 11.5).
    pub fn shareable(&self, ty: Ty) -> bool {
        match self.shareable_at_sight(ty) {
            Some(known) => known,
            None => self.shareable_with(&mut self.tys.clone(), ty),
        }
    }

    /// `shareable`, where the answer needs no type the table lacks: a
    /// copy of the table for each capture of each closure was a tenth of
    /// the time taken to check a small program.
    pub(crate) fn shareable_at_sight(&self, ty: Ty) -> Option<bool> {
        match ty {
            Ty::Nullable(_) => self.shareable_at_sight(self.tys.inner(ty)?),
            Ty::Dyn(_) => Some(false),
            Ty::Fn(_) => Some(self.tys.fn_is_shared(ty)),
            Ty::Adt(_) | Ty::App(_) => {
                let (id, args) = self.tys.adt_of(ty)?;
                let def = self.adt(id);
                if Some(id) == self.task {
                    return Some(false);
                }
                if Some(id) == self.provider || Some(id) == self.cfn {
                    return Some(true);
                }
                match def.kind {
                    AdtKind::Class if !def.shared || def.confined => Some(false),
                    AdtKind::Class if def.trusted || (args.is_empty() && !self.given_above(id)) => Some(true),
                    _ => None,
                }
            }
            _ => Some(true),
        }
    }

    /// The help for a value of `ty` that is not safe to share: `plain`,
    /// unless `ty` is a `shared class` given a type that is not.
    pub fn share_help(&self, ty: Ty, plain: &'static str) -> &'static str {
        if let Some(help) = gohandles::help(self, ty) {
            help
        } else if self.adt_of(ty).is_some_and(|(id, _)| self.adt(id).shared) {
            "a `shared class` is safe to share only when the types it is given are: give it values or `shared class` instances"
        } else {
            plain
        }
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
            Ty::Dyn(_) => false,
            Ty::Fn(_) => tys.fn_is_shared(ty),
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
                // A C function pointer is the address of code: copying
                // it between fibers shares nothing (chapter 15.2).
                if Some(id) == self.provider || Some(id) == self.cfn {
                    return true;
                }
                match def.kind {
                    // A `shared class` that holds a type parameter in a
                    // field is safe to share only when the type given for
                    // it is: `Store<Node>` of a plain `Node` hands that
                    // `Node`, counted without atomics, to every fiber
                    // (chapter 11.6).
                    AdtKind::Class if !def.shared || def.confined => false,
                    AdtKind::Class if def.trusted || (args.is_empty() && !self.given_above(id)) => true,
                    // A value is copied, so it is safe when what it holds is.
                    _ => {
                        let parts = self.shared_parts(tys, ty).unwrap_or_default();
                        parts.into_iter().all(|t| self.shareable_in(tys, t, seen))
                    }
                }
            }
            _ => true,
        }
    }

    /// Whether letting go of a value of `ty`, a type in `tys`, may run code of
    /// the program: a `close()`, of the value or of something it may hold. A
    /// function, an `any Trait` and an object of an `open class` may hold
    /// anything.
    pub fn may_close(&self, tys: &mut TyTable, ty: Ty) -> bool {
        self.may_close_in(tys, ty, &mut Vec::new())
    }

    fn may_close_in(&self, tys: &mut TyTable, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        match ty {
            Ty::Nullable(_) => {
                let inner = tys.inner(ty).unwrap();
                self.may_close_in(tys, inner, seen)
            }
            Ty::Dyn(_) | Ty::Fn(_) => true,
            Ty::Adt(_) | Ty::App(_) => {
                if seen.contains(&ty) {
                    return false;
                }
                seen.push(ty);
                let (id, args) = tys.adt_of(ty).unwrap();
                let args = args.to_vec();
                let def = self.adt(id);
                if def.open
                    || def.trusted
                    || [self.task, self.provider, self.cfn].contains(&Some(id))
                    || self.closes(id)
                {
                    return true;
                }
                // The type arguments too: a class may keep what it is given
                // in words of its own, as a `ConcurrentMap` does.
                let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args.iter().copied()).collect();
                let fields = def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter()));
                let mut parts = args;
                parts.extend(fields.map(|f| tys.subst(f.ty, &subst)));
                parts.into_iter().any(|t| self.may_close_in(tys, t, seen))
            }
            _ => false,
        }
    }

    /// Whether the type or an ancestor of it is `Closeable`.
    fn closes(&self, id: AdtId) -> bool {
        let def = self.adt(id);
        def.impls.iter().any(|i| Some(i.trait_ref.trait_) == self.closeable)
            || def.parent.and_then(|p| self.tys.adt_of(p)).is_some_and(|(p, _)| self.closes(p))
    }

    /// The types that decide whether the generic type `ty` is safe to share:
    /// what a value or a `shared class` holds, and what a value is given.
    /// `None` when its type arguments do not decide it.
    pub(crate) fn shared_parts(&self, tys: &mut TyTable, ty: Ty) -> Option<Vec<Ty>> {
        let (id, args) = tys.adt_of(ty)?;
        let args = args.to_vec();
        let def = self.adt(id);
        let class = def.kind == AdtKind::Class;
        if [self.task, self.provider, self.cfn].contains(&Some(id)) || (class && (!def.shared || def.trusted)) {
            return None;
        }
        let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args.iter().copied()).collect();
        if class {
            // What it takes from its superclass is asked of that class with
            // the types it is given: `Named : Store<Node>` holds a `Node`.
            let own = &def.fields[def.inherited.min(def.fields.len())..];
            let held: Vec<Ty> = def.parent.iter().copied().chain(own.iter().map(|f| f.ty)).collect();
            // A parameter that nothing in the class names is kept where the
            // types do not show it, as `ConcurrentMap` keeps its values in
            // words of its own: it counts as held.
            let known = !held.contains(&Ty::Error);
            let unseen = subst.iter().filter(|(p, _)| known && !held.iter().any(|t| tys.names(*t, *p)));
            let mut parts: Vec<Ty> = unseen.map(|(_, t)| *t).collect();
            parts.extend(held.iter().map(|t| tys.subst(*t, &subst)));
            return Some(parts);
        }
        let fields = def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter()));
        let mut parts = args;
        parts.extend(fields.map(|f| tys.subst(f.ty, &subst)));
        Some(parts)
    }

    /// Whether a superclass of `id` is given types: `Named : Store<Node>`,
    /// which holds what a `Store<Node>` does.
    fn given_above(&self, id: AdtId) -> bool {
        let mut at = self.adt(id).parent;
        while let Some((up, args)) = at.and_then(|t| self.tys.adt_of(t)) {
            if !args.is_empty() {
                return true;
            }
            at = self.adt(up).parent;
        }
        false
    }

    /// `ty` seen as an instance of its ancestor class `owner`: `Base<Int>`
    /// for a `Derived` declared `class Derived : Base<Int>(...)`.
    pub fn ancestor(&mut self, ty: Ty, owner: AdtId) -> Option<Ty> {
        ancestor(&self.adts, &mut self.tys, ty, owner)
    }

    /// The number of elements, when `ty` is a tuple.
    pub fn tuple_arity(&self, ty: Ty) -> Option<usize> {
        let (adt, _) = self.adt_of(ty)?;
        self.tuples.contains(&adt).then(|| self.adts[adt.0 as usize].fields.len())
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

    pub fn fn_shared(&mut self, params: Vec<Ty>, ret: Ty, shared: bool) -> Ty {
        self.tys.fn_shared(params, ret, shared)
    }

    pub fn fn_is_shared(&self, ty: Ty) -> bool {
        self.tys.fn_is_shared(ty)
    }

    pub fn fn_marked(&mut self, params: Vec<Ty>, ret: Ty, marks: FnMarks) -> Ty {
        self.tys.fn_marked(params, ret, marks)
    }

    pub fn fn_marks(&self, ty: Ty) -> FnMarks {
        self.tys.fn_marks(ty)
    }

    pub fn fn_with_marks(&mut self, ty: Ty, marks: FnMarks) -> Ty {
        self.tys.fn_with_marks(ty, marks)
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

    /// An enum with an integer backing value and `@Layout(C)`, stored as
    /// that value: C sees an integer (chapter 25.8).
    pub fn c_enum(&self, adt: AdtId) -> Option<IntTy> {
        let b = self.backings.get(&adt)?;
        match (b.ty, self.reprs.get(&adt)) {
            (Ty::Int(t), Some(r)) if r.c => Some(t),
            _ => None,
        }
    }

    /// The `@Layout(C)` value type of `ty`, which crosses to C by value.
    pub fn c_struct(&self, ty: Ty) -> Option<AdtId> {
        let (a, _) = self.adt_of(ty)?;
        (self.reprs.get(&a).is_some_and(|r| r.c) && self.adts[a.0 as usize].kind == AdtKind::Value).then_some(a)
    }

    /// The variant tag of `variant` in memory: its index, or for a
    /// `@Layout(C)` enum its backing value (chapter 25.8).
    pub fn tag_value(&self, adt: AdtId, variant: usize) -> i64 {
        match (self.c_enum(adt), self.backings.get(&adt).and_then(|b| b.values.get(variant))) {
            (Some(_), Some(RawValue::Int(n))) => *n as i64,
            _ => variant as i64,
        }
    }

    pub fn subst(&mut self, ty: Ty, subst: &Subst) -> Ty {
        self.tys.subst(ty, subst)
    }

    pub fn has_params(&self, ty: Ty) -> bool {
        self.tys.has_params(ty)
    }

    /// Whether `ty` is `dyn`.
    pub fn is_dyn(&self, ty: Ty) -> bool {
        self.dynamic.is_some_and(|d| ty == Ty::Adt(d))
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
                let cfn = tys.adt_of(inner).is_some_and(|(a, _)| Some(a) == self.cfn);
                match inner {
                    Ty::Fn(_) => format!("({})?", self.show_with(tys, inner)),
                    _ if cfn => format!("({})?", self.show_with(tys, inner)),
                    _ => format!("{}?", self.show_with(tys, inner)),
                }
            }
            Ty::Fn(_) => {
                let (params, ret) = tys.fn_of(ty).unwrap();
                let params: Vec<String> = params.iter().map(|p| self.show_with(tys, *p)).collect();
                let marks = tys.fn_marks(ty).text();
                format!("{marks}({}) -> {}", params.join(", "), self.show_with(tys, ret))
            }
            Ty::App(_) if tys.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.cfn) => {
                let (_, args) = tys.adt_of(ty).unwrap();
                format!("@Convention(C) {}", self.show_with(tys, args[0]))
            }
            Ty::App(_) => {
                let (adt, args) = tys.adt_of(ty).unwrap();
                let args: Vec<String> = args.iter().map(|a| self.show_with(tys, *a)).collect();
                if self.tuples.contains(&adt) {
                    return format!("({})", args.join(", "));
                }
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
    /// The type that declares the field `index` of `adt`: `adt`, or the
    /// superclass it inherits the field from, where it has the same place.
    pub fn declaring(&self, adt: AdtId, index: usize) -> AdtId {
        let def = &self.adts[adt.0 as usize];
        match def.parent.and_then(|p| self.adt_of(p)) {
            Some((parent, _)) if index < def.inherited => self.declaring(parent, index),
            _ => adt,
        }
    }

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
    /// The fields `==` and `hash()` read (chapter 4.8): the `@Key` fields
    /// if any; otherwise every field of a value, and the header fields of a
    /// class.
    pub fn eq_fields(&self, adt: AdtId) -> Vec<usize> {
        let def = self.adt(adt);
        let keys: Vec<usize> =
            (0..def.fields.len()).filter(|i| self.has_builtin(Annotated::Field(adt, *i), "Key")).collect();
        if !keys.is_empty() {
            return keys;
        }
        match def.kind {
            AdtKind::Class => self.header_fields(adt),
            _ => (0..def.fields.len()).collect(),
        }
    }

    /// The fields a type's header declares, not its body: first those of
    /// its superclass's header or of its trait with fields, which come
    /// first in `fields`, then its own. A header parameter passed on to the
    /// parent is no field of its own.
    pub fn header_fields(&self, adt: AdtId) -> Vec<usize> {
        let def = self.adt(adt);
        let mut out = match def.parent.and_then(|p| self.adt_of(p)) {
            Some((parent, _)) => self.header_fields(parent),
            None => (0..def.inherited).collect(),
        };
        let params = &self.funcs[def.ctor.0 as usize].params;
        out.extend((def.inherited..def.fields.len()).filter(|i| params.iter().any(|p| p.name == def.fields[*i].name)));
        out
    }

    /// The operator of an operator trait implemented built in by the
    /// primitive `ty`, with these trait arguments: `Int: Add<Int, Int>`,
    /// `String: Add<String, String>`, `Bool: BitAnd<Bool, Bool>`.
    pub fn primitive_operator(&self, ty: Ty, tr: &TraitRef) -> Option<Operator> {
        let &(_, op) = self.operator_traits.iter().find(|(t, _)| *t == tr.trait_)?;
        let all_ty = tr.args.iter().all(|a| *a == ty);
        let fits = match op {
            Operator::Bin(BinOp::Add) => ty.is_numeric() || ty == Ty::Str,
            Operator::Bin(BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem) | Operator::Un(UnOp::Neg) => {
                ty.is_numeric()
            }
            Operator::Bin(BinOp::Pow) => matches!(ty, Ty::Int(_) | Ty::Float(_)),
            Operator::Bin(BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor) => matches!(ty, Ty::Int(_) | Ty::Bool),
            Operator::Bin(BinOp::Shl | BinOp::Shr) | Operator::Un(UnOp::BitNot) => matches!(ty, Ty::Int(_)),
            _ => false,
        };
        (fits && all_ty).then_some(op)
    }

    /// The prelude's `pow` on the float type `ty`, which `a ** b` calls
    /// when `a` is a type parameter that is a float in this
    /// specialization (chapter 7.3).
    pub fn float_pow(&self, ty: Ty) -> Option<FuncId> {
        if !matches!(ty, Ty::Float(_)) {
            return None;
        }
        let at = self.funcs.iter().position(|f| {
            f.name.ends_with(".pow")
                && f.params.len() == 1
                && matches!(f.kind, FuncKind::Extension { recv, getter: false } if recv == ty)
        })?;
        Some(FuncId(at as u32))
    }

    /// The length of an `Array<T, N>` whose `N` is known.
    pub fn array_len(&self, ty: Ty) -> Option<usize> {
        match self.adt_of(ty) {
            Some((id, args)) if Some(id) == self.array => match args[1] {
                Ty::Size(n) => Some(n as usize),
                _ => None,
            },
            _ => None,
        }
    }

    /// How many lanes the vector type `ty` has.
    pub fn lanes(&self, ty: Ty) -> Option<u32> {
        match self.adt_of(ty) {
            Some((id, args)) if Some(id) == self.simd => match args[1] {
                Ty::Size(n) => Some(n),
                _ => None,
            },
            _ => None,
        }
    }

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
                if Some(id) == self.list || Some(id) == self.array || Some(id) == self.simd {
                    return self.derives_eq_in(args[0], seen);
                }
                if Some(id) == self.mask {
                    return true;
                }
                // Their contents do not depend on insertion order, so the
                // field-by-field comparison does not apply; they get `Eq`
                // with user-written implementations.
                if Some(id) == self.map || Some(id) == self.set {
                    return false;
                }
                let def = self.adt(id);
                if def.kind == AdtKind::Class && !self.eq_methods.contains_key(&id) {
                    return false;
                }
                seen.push(ty);
                let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(args).collect();
                let compared = self.eq_fields(id);
                let fields =
                    compared.iter().map(|i| &def.fields[*i]).chain(def.variants.iter().flat_map(|v| v.fields.iter()));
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

    /// `tr` and every trait it extends, directly or through others, with
    /// their arguments for `tr`'s; `self_ty` stands for `Self` in them
    /// (chapter 5.2). `tr` comes first; each trait appears once.
    pub fn with_supers(&mut self, tr: &TraitRef, self_ty: Option<Ty>) -> Vec<TraitRef> {
        let traits = std::mem::take(&mut self.traits);
        let tys = &mut self.tys;
        let out = Self::supers_in(&traits, tr, self_ty, &mut |t, s| tys.subst(t, s));
        self.traits = traits;
        out
    }

    /// `with_supers`, substituting with `subst`: for those who hold the
    /// types apart from the program.
    pub fn supers_in(
        traits: &[TraitDef],
        tr: &TraitRef,
        self_ty: Option<Ty>,
        subst_with: &mut dyn FnMut(Ty, &Subst) -> Ty,
    ) -> Vec<TraitRef> {
        let mut out = vec![tr.clone()];
        let mut i = 0;
        while i < out.len() {
            let cur = out[i].clone();
            let def = &traits[cur.trait_.0 as usize];
            let mut subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(cur.args.iter().copied()).collect();
            if let Some(t) = self_ty {
                subst.push((def.self_param, t));
            }
            for s in def.supers.clone() {
                if out.iter().any(|o| o.trait_ == s.trait_) {
                    continue;
                }
                let args = s.args.iter().map(|a| subst_with(*a, &subst)).collect();
                out.push(TraitRef { trait_: s.trait_, args });
            }
            i += 1;
        }
        out
    }

    /// The member that gives the text of a value held as a trait type of
    /// `tr`, by its place in the method table: `message()` of an error,
    /// `show()` of a trait that extends `Show`; `None` for the others.
    pub fn text_slot(&self, tr: &TraitRef) -> Option<usize> {
        let all = Self::supers_in(&self.traits, tr, None, &mut |t, _| t);
        let slot = |found: &dyn Fn(&TraitDef, TraitId) -> bool, name: &str| {
            let mut at = 0;
            for t in &all {
                let def = self.trait_def(t.trait_);
                if found(def, t.trait_) {
                    return def.members.iter().position(|m| m.name == name).map(|i| at + i);
                }
                at += def.members.len();
            }
            None
        };
        slot(&|def, _| def.name == "Error", "message").or_else(|| slot(&|_, id| Some(id) == self.show_trait, "show"))
    }

    /// The implementation of `trait_` by the declared type of `ty`, with its
    /// trait arguments for `ty`.
    pub fn impl_of(&mut self, ty: Ty, trait_: TraitId) -> Option<(Impl, Vec<Ty>)> {
        if let Some(imp) = self.builtin_impl(ty, trait_) {
            let args = imp.trait_ref.args.clone();
            return Some((imp.clone(), args));
        }
        let (adt, _) = self.adt_of(ty)?;
        let imp = self.adts[adt.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == trait_)?.clone();
        let s = self.adt_subst(ty);
        let args = imp.trait_ref.args.iter().map(|a| self.subst(*a, &s)).collect();
        Some((imp, args))
    }

    /// The implementation of `trait_` for the built-in type `ty`, written
    /// in an `extend` block.
    pub fn builtin_impl(&self, ty: Ty, trait_: TraitId) -> Option<&Impl> {
        self.builtin_impls.iter().find(|(t, i)| *t == ty && i.trait_ref.trait_ == trait_).map(|(_, i)| i)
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
    /// A `shared class` of the prelude, safe to share whatever it is
    /// given: its own code keeps a plain value to the fiber that gave it,
    /// as a context key does. Any other generic `shared class` is safe to
    /// share only when its fields are, with the types it is given.
    pub trusted: bool,
    /// A Go handle's class, which stays on one fiber though it is written
    /// `shared class` (chapter 15.11, `gohandles`).
    pub confined: bool,
    /// An `open class`, which other classes may extend (chapter 5.6).
    pub open: bool,
    /// The superclass, with the type's own parameters in its arguments.
    pub parent: Option<Ty>,
    /// How many of `fields` come from the superclass: they come first, at
    /// the offsets they have in it.
    pub inherited: usize,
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
    /// The condition its value always meets (32.2), among [`Hir::conds`].
    pub cond: Option<u32>,
    /// The conditions of the parts of its type: `List<Port>`.
    pub parts: within::Within,
}

impl FieldDef {
    /// Its condition, and those of its parts.
    pub fn whole(&self) -> within::Within {
        within::Within { own: self.cond, ..self.parts.clone() }
    }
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
    /// `p: lazy T`: the type is the prelude's `Lazy<T>`, made by the call
    /// from the argument's code (chapter 3.4).
    pub lazy: bool,
    /// `p: T...`: the type is `List<T>`, made by the call from the
    /// remaining arguments (chapter 3.4).
    pub variadic: bool,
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
    /// Results dropped on purpose, with `let _ = e` or `_ = e`.
    pub discarded: Vec<ExprId>,
    /// Constructor calls whose broken constraints are a result, not a
    /// failure: those of `T.checked(...)` (24.1).
    pub may_break: Vec<ExprId>,
    /// `comptime { ... }` blocks, inner ones first (chapter 13.4).
    pub comptime: Vec<ExprId>,
    /// The conditions of `comptime if`, which run at compile time too.
    pub comptime_conds: Vec<ExprId>,
    /// Calls through `super`: they run the implementation named, never a
    /// subclass's replacement (chapter 5.4).
    pub direct: Vec<ExprId>,
    /// `for (i, v) in xs.lanes(like).indexed()` loops that write only their
    /// own lanes, read from the list itself (27.5): the loop, the list's
    /// variable, and the loop as written, which lowering takes instead
    /// when a lambda captures the variable.
    pub live_lanes: Vec<(ExprId, LocalId, ExprId)>,
    /// The tests of the body, for the lint `known-condition` (18.4).
    pub tested: Vec<tested::Tested>,
    /// The operations proved not to fail (32.10), which are made without a
    /// check: `xs[i]`, read or written, integer arithmetic, conversions,
    /// and `x += 1` by its `x`. In order.
    pub proved: Vec<ExprId>,
    /// The tests with the one answer they can give, and the patterns that
    /// never match, which are not in the program made (32.10). In order.
    pub settled: Vec<(ExprId, bool)>,
    pub never_taken: Vec<PatId>,
    /// The named facts (13.6) of the variables that have any, for the
    /// language server.
    pub facts: Vec<(LocalId, named::Tags)>,
    /// The temporaries made once a lambda was checked, for a value inside
    /// it: they are its own, outside the range it has.
    pub late_locals: Vec<(LocalId, ExprId)>,
    /// What the facts of chapter 32 say of the variables and the fields
    /// read, each with where it was learned, for the language server.
    pub known: Vec<Known>,
    /// The conditions of the body, proved or not, for the same.
    pub conditions: facts_report::Conditions,
}

/// What is known of what is read at `range`.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub range: TextRange,
    pub facts: Vec<(String, u32)>,
}

impl Body {
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.0 as usize]
    }

    /// The one expression the body of a function gives back, if it is one.
    pub fn single(&self) -> Option<ExprId> {
        let mut e = self.root?;
        loop {
            match &self.expr(e).kind {
                ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => e = *t,
                ExprKind::Block { stmts, tail: None } => match &stmts[..] {
                    [Stmt::Expr(x)] => e = *x,
                    _ => return None,
                },
                ExprKind::Block { .. } => return None,
                ExprKind::Return(Some(v)) => e = *v,
                _ => return Some(e),
            }
        }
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
    /// `[a, b]`, or `[first, ...rest]` with `rest`: the elements matched
    /// from the front and from the back. `whole`, when the rest is bound,
    /// receives the list itself, from which the arm computes the rest.
    List { before: Vec<PatId>, after: Vec<PatId>, rest: bool, whole: Option<LocalId> },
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
    /// `is T` or `name is T`: the value is a `T` (chapter 2.16), bound
    /// as one.
    Type { target: Ty, bind: Option<LocalId> },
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
    /// Where the program names it when it is bound (a `let`, a pattern, a
    /// lambda's parameter), in the function's file: for the language
    /// server. Parameters of functions and loop variables have none here.
    pub def: Option<TextRange>,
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

/// The operator an operator trait stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Bin(BinOp),
    Un(UnOp),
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
    /// `@`: the matrix product, only through the `MatMul` trait (14.2).
    MatMul,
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
    /// The identity of an object, as text: its address in hexadecimal.
    Identity,
    /// The address of an object as an `Int`, for the identity-keyed
    /// collections of the standard library.
    Address,
    /// The index of the variant an enum value holds, for a generated
    /// `compare` (chapter 4.8).
    Tag,
    /// `s.toC()`: a copy of the text ending in a zero byte, for C, freed
    /// at the end of the `unsafe` block (chapter 15.2).
    ToC,
    /// `String.fromC(p)`: a copy of a C string.
    FromC,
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
    /// A size parameter `N: Int` read as a value: the `Int` it stands for
    /// in each specialization (chapter 2.8).
    SizeParam(ParamId),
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
    /// A top-level function as a C function pointer, `@Convention(C)`
    /// (chapter 15.2): a C function's own address, or a Dovy function's
    /// through a wrapper of the C convention.
    CCallback(FuncId),
    /// Calling a C function pointer, `@Convention(C)` (chapter 15.2).
    CallC {
        callee: ExprId,
        args: Vec<ExprId>,
    },
    /// A class instance seen as an instance of one of its superclasses: the
    /// same reference (chapter 5.6).
    Upcast(ExprId),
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
    /// `x is T` (chapter 2.16), or `x is not T` when `negated`: whether
    /// the value of a class, trait or nullable type is a `T` at run time.
    TypeTest {
        value: ExprId,
        target: Ty,
        negated: bool,
    },
    /// A value known to be a `T` here, read as one: a local after `is T`
    /// (chapter 2.16). Its type is the `T`.
    Downcast(ExprId),
    /// `x as T`, which fails when the value is not a `T`, or `x as? T`,
    /// null then (chapter 2.16). Its type is `T` or `T?`.
    Cast {
        value: ExprId,
        target: Ty,
        optional: bool,
    },
    /// `x is pattern` for a pattern other than a type (chapter 8.2).
    Matches {
        value: ExprId,
        pat: PatId,
    },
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
    /// `break` and `continue`: of the innermost loop with 0, of the loop
    /// that many loops further out with a label (`break outer`).
    Break(u32),
    Continue(u32),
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
pub const PRELUDE: &str = concat!(
    include_str!("prelude.dovy"),
    "\n",
    include_str!("unicode.dovy"),
    "\n",
    include_str!("seq.dovy"),
    "\n",
    include_str!("assertions.dovy"),
    "\n",
    include_str!("doubles.dovy"),
    "\n",
    include_str!("reflection.dovy")
);

/// The statements that bring the schema of `migrations` to the `@Table`
/// types of `files` (`dovy db diff`).
pub fn schema_diff(
    files: &[Parse],
    migrations: &[(String, String)],
    dialect: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let schema = schema::build(migrations)?;
    Ok(repo::diff(files, &schema, dialect))
}

/// Every `@Repository` of `files`, with each method and the SQL it runs.
pub fn repository_queries(files: &[Parse]) -> Vec<(String, Vec<(String, Vec<String>)>)> {
    repo::queries(files)
}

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
    /// The project's own name, from its manifest: its sub-packages import
    /// its root package by it (`import mongo` in `mongo.docs`, 12.2).
    pub name: String,
    /// Marked `migrated` in its manifest (chapter 2.15).
    pub migrated: bool,
    /// A Python extension module, `[lib] type = "python"` (chapter 15.3):
    /// its `@Export` functions and values are exported to Python, and only
    /// the generated glue's `__py` functions to C.
    pub python_module: bool,
    /// A Java library, `[lib] type = "java"` (chapter 15.5): its `@Export`
    /// functions and values are exported to Java, and only the generated
    /// glue's `__java` functions to C.
    pub java_module: bool,
    /// The features enabled in a dependency (12.7): those its dependents
    /// ask for. The first project's are those of the build
    /// ([`facts::features`]).
    pub features: Vec<String>,
    /// The features its manifest declares, sorted, its optional
    /// dependencies among them: a condition naming another is an error.
    /// `None` without a manifest, as for a single file.
    pub known_features: Option<Vec<String>>,
    /// The keys of its optional dependencies that the build leaves out
    /// (12.7), so that an import of one says what to enable.
    pub off: Vec<String>,
    /// `[modules]` of its manifest (12.3): each module, by its package's
    /// name in the project, and the packages it may import.
    pub modules: Vec<(String, Vec<String>)>,
    /// `[lints] unproved-condition` of its manifest (32.8), which counts for
    /// the first project alone: whether a condition of its code that is
    /// checked at run time is a warning (`Some(false)`) or an error.
    pub unproved: Option<bool>,
    /// What it says of Dovy's own libraries in place of Python packages
    /// (15.10, [`native`]).
    pub native: Vec<String>,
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
    check_view(files, packages, file_scope, scopes, None, false)
}

/// The prelude, parsed once for the process: a tree never changes.
fn prelude() -> Parse {
    PRELUDE_TREE.get_or_init(|| dovy_syntax::parse(PRELUDE)).clone()
}

static PRELUDE_TREE: std::sync::OnceLock<Parse> = std::sync::OnceLock::new();

/// [`dovy_syntax::parse_all`] for the files of a program about to be
/// checked: the prelude, which every check needs, is parsed with them.
pub fn parse_files(files: &[(&str, bool)]) -> Vec<Parse> {
    if PRELUDE_TREE.get().is_some() {
        return dovy_syntax::parse_all(files);
    }
    let mut all = files.to_vec();
    all.push((PRELUDE, false));
    let mut out = dovy_syntax::parse_all(&all);
    if let Some(p) = out.pop() {
        // Another thread may have been first; its tree is the same.
        let _ = PRELUDE_TREE.set(p);
    }
    out
}

/// [`check_with_dependencies`], as the test view when `tests` is given
/// (chapter 19.2): test blocks are compiled, and test code sees every
/// declaration of its project. Without it, test blocks are skipped.
/// A `library` (chapter 15.2) needs no `fun main`.
pub fn check_view(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    tests: Option<&testing::TestView>,
    library: bool,
) -> (Hir, Vec<Diagnostic>) {
    let mut all = files.to_vec();
    all.push(prelude());
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests, library };
    let (hir, diags, _) = check_parses(&all, &layout, TyTable::default(), incremental::Incr::default());
    (hir, diags)
}

/// What the first pass collects from a package of `files`, as text: the
/// traits and the types in the order they are numbered, each with its type
/// parameters (`N: Int` for a size), and under each type its superclass,
/// its own fields and its variants. The compiler written in Dovy (`src/compiler/`) prints the same,
/// and the `selfhost` test compares the two; the dump grows with it.
pub fn declarations(files: &[Parse]) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    let hir = &cx.hir;
    let generics = |ids: &[ParamId]| {
        if ids.is_empty() {
            return String::new();
        }
        let names: Vec<String> = ids
            .iter()
            .map(|p| {
                let p = &hir.params[p.0 as usize];
                if p.size { format!("{}: Int", p.name) } else { p.name.clone() }
            })
            .collect();
        format!("<{}>", names.join(", "))
    };
    let mut out = String::new();
    for (i, t) in hir.traits.iter().enumerate() {
        let _ = writeln!(out, "trait {i} {}{}", t.name, generics(&t.generics));
    }
    for (i, a) in hir.adts.iter().enumerate() {
        let kind = match a.kind {
            AdtKind::Value => "value",
            AdtKind::Class => "class",
            AdtKind::Enum => "enum",
        };
        let shared = if a.shared { "shared " } else { "" };
        let parent = a.parent.map(|t| format!(" : {}", hir.show(t))).unwrap_or_default();
        let _ = writeln!(out, "{shared}{kind} {i} {}{}{parent}", a.name, generics(&a.generics));
        for f in &a.fields[a.inherited..] {
            let weak = if f.weak { "weak " } else { "" };
            let var = if f.mutable { "var" } else { "let" };
            let _ = writeln!(out, "  {weak}{var} {}: {}", f.name, hir.show(f.ty));
        }
        for v in &a.variants {
            let fields: Vec<String> = v
                .fields
                .iter()
                .map(|f| if v.named { format!("{}: {}", f.name, hir.show(f.ty)) } else { hir.show(f.ty) })
                .collect();
            let fields = if fields.is_empty() { String::new() } else { format!("({})", fields.join(", ")) };
            let _ = writeln!(out, "  case {}{fields}", v.name);
        }
    }
    out
}

/// The members the first pass writes for the types of `files` (`show`,
/// `==`, an enum's `name`), as the Dovy text it parses, in the order it
/// writes them, each under the number and the name of its type. Like
/// [`declarations`], for the compiler written in Dovy to print the same.
pub fn generated(files: &[Parse]) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    let mut out = String::new();
    for (adt, text) in &cx.hir.generated {
        let _ = writeln!(out, "-- {} {}", adt.0, cx.hir.adts[adt.0 as usize].name);
        out.push_str(text);
        // A quoted member's text ends without a line break.
        if !text.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// The first of `files` as the compiler sees it once every annotation
/// ran (`dovy expand`, 13.9): its text, then, for each of its types, the
/// members its annotations generated, as an `extend` block marked with
/// the annotation.
pub fn expand(files: &[Parse]) -> String {
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    expansion(&files[0].syntax().text().to_string(), &cx.hir, 0, &cx.hir.quoted)
}

/// `dovy explain wrappers` (13.6): each wrapped function declared in the
/// file `at` of `text`, with the annotations wrapping it, outermost first,
/// as written; those written on its type or its `extend` block are
/// marked, and those a composed annotation lists follow it.
pub fn wrapper_list(hir: &Hir, at: usize, text: &str) -> String {
    let mut out = String::new();
    let mut list: Vec<&(FuncId, Vec<(Span, String)>)> =
        hir.wrappers.iter().filter(|(f, _)| hir.funcs[f.0 as usize].span.file == at).collect();
    list.sort_by_key(|(f, _)| f.0);
    for (f, _) in list {
        out.push_str(&format!("{}: {}\n", hir.funcs[f.0 as usize].name, wrappers_of(hir, *f, text).join(", ")));
    }
    out
}

/// What `dovy expand` says after the generated code: the functions of the
/// file that annotations wrap (13.6), as `wrapper_list` gives them, in
/// comments, since a wrapper has no text of its own.
pub fn expanded_wrappers(hir: &Hir, at: usize, text: &str) -> String {
    let list = wrapper_list(hir, at, text);
    if list.is_empty() {
        return String::new();
    }
    let lines: String = list.lines().map(|l| format!("//     {l}\n")).collect();
    format!("\n// Wrapped functions, each with its annotations, the outermost first:\n{lines}")
}

/// The annotations wrapping `f`, declared in the file of `text`, outermost
/// first, as `dovy explain wrappers` and the editor show them (13.6).
pub fn wrappers_of(hir: &Hir, f: FuncId, text: &str) -> Vec<String> {
    let uses = hir.wrappers.iter().find(|(g, _)| *g == f).map(|(_, uses)| uses.as_slice()).unwrap_or_default();
    uses.iter()
        .map(|(span, from)| {
            let written = text.get(usize::from(span.range.start())..usize::from(span.range.end())).unwrap_or("");
            format!("{}{from}", written.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .collect()
}

/// A route and the annotations that say who may call it: where each is
/// written, and whether on the class. None are there in a program that does
/// not import `security`; `signed_in` is for an OpenAPI document whose
/// class says nothing.
#[derive(Clone, Debug)]
pub struct RuledRoute {
    pub file: usize,
    pub method: String,
    pub pattern: String,
    pub name: String,
    pub rules: Vec<(Span, bool)>,
    pub signed_in: bool,
}

/// `dovy explain security` (24.12): the routes of the controllers of the
/// files `mine`, each with who may call it. `texts` are all the files'.
pub fn route_list(hir: &Hir, texts: &[&str], mine: &[bool]) -> String {
    let mut out = String::new();
    for r in hir.ruled_routes.iter().filter(|r| mine.get(r.file) == Some(&true)) {
        let mut shown: Vec<String> = r
            .rules
            .iter()
            .map(|(span, from_type)| {
                let text = texts.get(span.file).copied().unwrap_or("");
                let written = text.get(usize::from(span.range.start())..usize::from(span.range.end())).unwrap_or("");
                let written = written.split_whitespace().collect::<Vec<_>>().join(" ");
                if *from_type { format!("{written} (from the class)") } else { written }
            })
            .collect();
        if shown.is_empty() {
            shown.push(if r.signed_in { "any caller who has signed in" } else { "no rule: anyone" }.into());
        }
        out.push_str(&format!("{} {}: {}: {}\n", r.method, r.pattern, r.name, shown.join(", ")));
    }
    if out.is_empty() { "no `@Controller` has a route\n".into() } else { out }
}

/// `text` followed by the generated members of `quoted`, grouped by type
/// and annotation in the order generated.
pub fn expansion(text: &str, hir: &Hir, at: usize, quoted: &[(AdtId, String, bool, String)]) -> String {
    let mut out = text.to_string();
    let adts = &hir.adts;
    for (_, ann, code, _) in hir.declared.iter().filter(|(f, ..)| *f == at) {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("\n// Generated by @{ann}\n{code}"));
    }
    let mut groups: Vec<(AdtId, &str, Vec<String>)> = Vec::new();
    for (adt, ann, is_static, member) in quoted {
        let lines: Vec<String> = member
            .lines()
            .enumerate()
            .map(|(i, l)| {
                let l = if i == 0 && *is_static { format!("static {l}") } else { l.to_string() };
                if l.is_empty() { l } else { format!("    {l}") }
            })
            .collect();
        match groups.iter_mut().find(|(a, n, _)| a == adt && n == ann) {
            Some((_, _, list)) => list.push(lines.join("\n")),
            None => groups.push((*adt, ann, vec![lines.join("\n")])),
        }
    }
    for (adt, ann, members) in groups {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("\n// Generated by @{ann}\nextend {} {{\n", adts[adt.0 as usize].name));
        out.push_str(&members.join("\n\n"));
        out.push_str("\n}\n");
    }
    out
}

/// The text of the first of `files` once the classes of its `@HttpClient`
/// and `@Repository` traits and the derivatives of its `@Differentiable`
/// functions are written into it, as the first pass reads it; for the
/// compiler written in Dovy to write the same.
pub fn expanded(files: &[Parse]) -> String {
    let mut all = files.to_vec();
    all.push(prelude());
    let (declared, _, _) = crate::declared::with_declared(&all);
    let all: Vec<Parse> = declared.unwrap_or(all);
    let (augmented, _, _) = crate::web::with_generated(&all);
    let all: Vec<Parse> = augmented.unwrap_or(all);
    let all = match crate::diff::with_derivatives(&all) {
        Some((out, _)) => out,
        None => all,
    };
    match crate::fused::with_kernels(&all) {
        Some((out, _)) => out[0].syntax().text().to_string(),
        None => all[0].syntax().text().to_string(),
    }
}

/// The functions the first pass collects from a package of `files`, as
/// text, in the order they are numbered: what each is (a function, a
/// method, a constructor, a trait member), its name, the type parameters
/// in its scope, its parameters and its result. Like [`declarations`],
/// for the compiler written in Dovy to print the same.
pub fn signatures(files: &[Parse]) -> String {
    project_signatures(files, &vec![""; files.len()], &[], &[], false)
}

/// The bodies the checker makes for the functions of the first of
/// `files`, with the errors it finds in that file, as text: for the
/// compiler written in Dovy to print the same (`dovy bodies`).
pub fn bodies(files: &[Parse]) -> String {
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let mut cx = collect::collect_with(&all, &layout, TyTable::default());
    // Only what checking the bodies finds: the first pass is compared on its own.
    let collected = cx.diags.len();
    check::check_bodies(&mut cx);
    let mut errors: Vec<(usize, String)> = cx.diags[collected..]
        .iter()
        .filter(|d| d.file == 0)
        .map(|d| (usize::from(d.range.start()), d.message.clone()))
        .collect();
    errors.sort();
    errors.dedup();
    bodies::dump(&cx.hir, &errors)
}

/// [`bodies`] after compile-time evaluation (chapter 13.4): when checking
/// finds no error, each constant's body is the value it computed and each
/// `comptime` block the value it gave, with the errors evaluation finds,
/// literal regular expressions and time patterns included (`dovy
/// evaluated`), for the compiler written in Dovy to print the same.
pub fn evaluated(files: &[Parse]) -> String {
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let mut cx = collect::collect_with(&all, &layout, TyTable::default());
    let collected = cx.diags.len();
    check::check_bodies(&mut cx);
    // As `check_parses`, a single file being a library: it needs no `main`.
    let mut found = std::mem::take(&mut cx.diags);
    after_bodies(&mut cx, &all, &mut found, false);
    // As `bodies`: the first pass is compared on its own.
    let mut errors: Vec<(usize, String)> = found[collected..]
        .iter()
        .filter(|d| d.file == 0)
        .map(|d| (usize::from(d.range.start()), d.message.clone()))
        .collect();
    errors.sort();
    errors.dedup();
    bodies::dump(&cx.hir, &errors)
}

/// [`evaluated`] of a project with its dependencies, laid out as
/// [`project_signatures`] takes it: the bodies of the files outside the
/// standard library, once checked, evaluated and proved about locks, with
/// the errors of those files as `error FILE START: message` (`dovy unit`
/// writes it to `bodies.txt`). With `tests`, as `dovy test` checks it:
/// test code sees every declaration of its project and each `test` block
/// is a function (`test-bodies.txt`).
pub fn project_bodies(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    library: bool,
    tests: Option<&testing::TestView>,
) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests, library };
    let mut cx = collect::collect_with(&all, &layout, TyTable::default());
    let collected = cx.diags.len();
    check::check_bodies(&mut cx);
    let mut found = std::mem::take(&mut cx.diags);
    after_bodies(&mut cx, &all, &mut found, !library);
    let shown = |file: usize| file < packages.len() && !packages[file].starts_with("std.") && packages[file] != "std";
    let mut errors: Vec<(usize, usize, String)> = found[collected..]
        .iter()
        .filter(|d| shown(d.file))
        .map(|d| (d.file, usize::from(d.range.start()), d.message.clone()))
        .collect();
    errors.sort();
    errors.dedup();
    let mut out = bodies::dump_files(&cx.hir, shown);
    for (file, at, message) in errors {
        let _ = writeln!(out, "error {file} {at}: {message}");
    }
    out
}

/// The warnings of a project with its dependencies, as [`warnings`], in
/// the files outside the standard library, as `warning FILE
/// START..END: message` (`warnings.txt` of `dovy unit`).
pub fn project_warnings(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    library: bool,
) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests: None, library };
    let warnings = checked_warnings(&all, &layout);
    let shown = |file: usize| file < packages.len() && !packages[file].starts_with("std.") && packages[file] != "std";
    let mut out = String::new();
    for d in warnings.iter().filter(|d| shown(d.file)) {
        let _ = writeln!(
            out,
            "warning {} {}..{}: {}",
            d.file,
            u32::from(d.range.start()),
            u32::from(d.range.end()),
            d.message
        );
    }
    out
}

/// Every warning of checking `all` as `check_parses` does.
fn checked_warnings(all: &[Parse], layout: &Layout<'_>) -> Vec<Diagnostic> {
    let mut cx = collect::collect_with(all, layout, TyTable::default());
    cx.unproved_lint = layout.scopes.first().and_then(|s| s.unproved);
    check::check_bodies(&mut cx);
    check::remote_dispatch(&mut cx);
    let mut diags = std::mem::take(&mut cx.diags);
    after_bodies(&mut cx, all, &mut diags, !layout.library);
    let unused = packages::unused_imports(&cx);
    cx.hir.warnings.extend(unused);
    if diags.is_empty() {
        cx.hir.warnings.extend(annotations::deprecations(&cx.hir));
        cx.hir.warnings.extend(finished::lint(&cx.hir, all));
        let found = lints::check(&cx.hir, all, layout.file_scope);
        cx.hir.warnings.extend(found);
        tested::check(&mut cx.hir, all, layout.file_scope);
        cx.hir.warnings.extend(facts_report::unproved(&cx, all, layout.file_scope));
    }
    cx.hir.warnings
}

/// [`signatures`] of a project with its dependencies, laid out as
/// [`check_view`] takes it: the package of each file, its project in
/// `scopes`, and whether it is a library.
pub fn project_signatures(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    library: bool,
) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests: None, library };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    let hir = &cx.hir;
    let mut out = String::new();
    // The bounds of every type parameter, with the traits they bring, first:
    // a list cut short by a generator not written in Dovy yet still has
    // them whole.
    for (i, p) in hir.params.iter().enumerate() {
        if p.bounds.is_empty() {
            continue;
        }
        let bounds: Vec<String> = p
            .bounds
            .iter()
            .map(|b| {
                let name = &hir.traits[b.trait_.0 as usize].name;
                if b.args.is_empty() {
                    name.clone()
                } else {
                    let args: Vec<String> = b.args.iter().map(|a| hir.show(*a)).collect();
                    format!("{name}<{}>", args.join(", "))
                }
            })
            .collect();
        let _ = writeln!(out, "bound {i} {}: {}", p.name, bounds.join(" + "));
    }
    for (i, f) in hir.funcs.iter().enumerate() {
        let kind = match f.kind {
            FuncKind::Free => "fun".to_string(),
            FuncKind::Method { mutates: true, .. } => "mut method".to_string(),
            FuncKind::Method { .. } => "method".to_string(),
            FuncKind::Static { .. } => "static".to_string(),
            FuncKind::Ctor { .. } => "ctor".to_string(),
            FuncKind::Trait { index, .. } => format!("member {index}"),
            FuncKind::Extension { recv, getter } => {
                format!("{} on {}", if getter { "get" } else { "extension" }, hir.show(recv))
            }
        };
        let generics: Vec<String> = f
            .generics
            .iter()
            .map(|p| {
                let p = &hir.params[p.0 as usize];
                if p.size { format!("{}: Int", p.name) } else { p.name.clone() }
            })
            .collect();
        let generics = if generics.is_empty() { String::new() } else { format!("<{}>", generics.join(", ")) };
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| {
                let how = if p.inout {
                    "inout "
                } else if p.lazy {
                    "lazy "
                } else {
                    ""
                };
                let more = if p.variadic { "..." } else { "" };
                let default = if p.default.is_some() { " = default" } else { "" };
                format!("{how}{}: {}{more}{default}", p.name, hir.show(p.ty))
            })
            .collect();
        let _ = writeln!(out, "{i} {kind} {}{generics}({}): {}", f.name, params.join(", "), hir.show(f.ret));
    }
    out
}

/// The problems the first pass records in the first of `files`, one per
/// line as `start..end message`, in the order they are found. The compiler
/// written in Dovy prints the same (`dovyc problems`).
/// The problems the first pass finds in a whole project (generated code
/// that cannot be written, repositories that do not fit the migrations'
/// schema...), one per line, sorted: `file start..end message`.
pub fn project_problems(
    files: &[Parse],
    packages: &[&str],
    file_scope: &[usize],
    scopes: &[ProjectScope],
    library: bool,
) -> String {
    let mut all = files.to_vec();
    all.push(prelude());
    let mut pkgs = packages.to_vec();
    pkgs.push("");
    let layout = Layout { packages: &pkgs, file_scope, scopes, tests: None, library };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    let mut lines: Vec<(usize, u32, u32, &str)> = cx
        .diags
        .iter()
        .map(|d| (d.file, u32::from(d.range.start()), u32::from(d.range.end()), d.message.as_str()))
        .collect();
    lines.sort();
    lines.iter().map(|(f, a, b, m)| format!("{f} {a}..{b} {m}\n")).collect()
}

pub fn problems(files: &[Parse]) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: false };
    let cx = collect::collect_with(&all, &layout, TyTable::default());
    let mut out = String::new();
    for d in cx.diags.iter().filter(|d| d.file == 0) {
        let _ = writeln!(out, "{}..{} {}", u32::from(d.range.start()), u32::from(d.range.end()), d.message);
    }
    out
}

/// The warnings a check of the first of `files` gives, one per line as
/// `start..end message`, in the order they are found (`dovy warnings`).
/// The compiler written in Dovy prints the same (`dovyc
/// warnings`).
pub fn warnings(files: &[Parse]) -> String {
    use std::fmt::Write;
    let mut all = files.to_vec();
    all.push(prelude());
    let pkgs = vec![""; all.len()];
    let layout = Layout { packages: &pkgs, file_scope: &[], scopes: &[], tests: None, library: true };
    let mut out = String::new();
    for d in checked_warnings(&all, &layout).iter().filter(|d| d.file == 0) {
        let _ = writeln!(out, "{}..{} {}", u32::from(d.range.start()), u32::from(d.range.end()), d.message);
    }
    out
}

/// Where each file of a check belongs: its package, and its project.
pub(crate) struct Layout<'a> {
    pub packages: &'a [&'a str],
    pub file_scope: &'a [usize],
    pub scopes: &'a [ProjectScope],
    pub tests: Option<&'a testing::TestView>,
    /// A C library (chapter 15.2): it has no `fun main`.
    pub library: bool,
}

/// `Feature.enabled`, `Target.os()` and `Target.arch()` describe the build
/// and exist only at compile time (chapter 13.4): in a constant, an
/// annotation's argument or a `comptime` block.
fn build_facts_at_compile_time(cx: &collect::Cx, diags: &mut Vec<Diagnostic>) {
    let facts: Vec<FuncId> = (0..cx.hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .filter(|f| {
            let def = &cx.hir.funcs[f.0 as usize];
            def.span.file == cx.hir.prelude_file
                && matches!(def.kind, FuncKind::Static { adt } if matches!(cx.hir.adts[adt.0 as usize].name.as_str(), "Feature" | "Target"))
        })
        .collect();
    if facts.is_empty() {
        return;
    }
    for (i, def) in cx.hir.funcs.iter().enumerate() {
        if matches!(cx.sources[i], collect::Source::Const { .. } | collect::Source::Default { .. }) {
            continue;
        }
        let Some(body) = &def.body else { continue };
        let blocks: Vec<TextRange> =
            body.comptime.iter().chain(&body.comptime_conds).map(|e| body.expr(*e).span.range).collect();
        for e in &body.exprs {
            if let ExprKind::Call { func, .. } = e.kind
                && facts.contains(&func)
                && e.span.file != cx.hir.prelude_file
                && !blocks.iter().any(|b| b.contains_range(e.span.range))
            {
                let name = &cx.hir.funcs[func.0 as usize].name;
                diags.push(Diagnostic {
                    file: e.span.file,
                    range: e.span.range,
                    message: format!("`{name}` describes the build, so it is known only at compile time"),
                    help: Some("use it in a `const`, an annotation's argument such as `@Component(when = ...)`, a `comptime` block or the condition of a `comptime if`".into()),
                });
            }
        }
    }
}

/// The passes that run once every body is checked, in order, each only
/// while there are no errors: `@MustUse`, the entry point, the build facts
/// known only at compile time, initialization cycles, constants, and the
/// proofs about object locks. `check_parses`, `evaluated` and
/// `project_bodies` share them, so the dumps compare what `dovy check` runs.
fn after_bodies(cx: &mut collect::Cx, all: &[Parse], diags: &mut Vec<Diagnostic>, needs_main: bool) {
    cx.hir.file_packages = cx.pkgs.file_pkg.iter().map(|p| cx.pkgs.names[*p].clone()).collect();
    if let Some(last) = cx.hir.file_packages.last_mut() {
        last.clear();
    }
    let named = |p: &usize| if *p == cx.pkgs.prelude { "std".to_string() } else { cx.pkgs.names[*p].clone() };
    cx.hir.adt_packages = cx.adt_pkg.iter().map(named).collect();
    annotations::must_use(&cx.hir, diags);
    annotations::experimental(cx, diags);
    consume::check(&cx.hir, diags);
    finished::check(&cx.hir, all, diags);
    requires::check(cx, diags);
    check::opaque::check_pure(&cx.hir, diags);
    kernel::check_backends(&cx.hir, diags);
    if needs_main && cx.hir.entry.is_none() && diags.is_empty() {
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
        build_facts_at_compile_time(cx, diags);
    }
    if diags.is_empty() {
        init_cycles::check(cx, diags);
    }
    // Constants are computed by the compiler (chapter 13.4).
    if diags.is_empty() {
        comptime::evaluate_consts(cx, diags);
    }
    // The proofs about object locks need every body checked (chapter 11.6).
    if diags.is_empty() {
        let parking = effects::check(&cx.hir, &mut cx.incr, &|file| cx.pkgs.own(file), diags);
        mark_pure_stages(cx, &parking);
        cx.hir.locks = parking.locks;
    }
    // Copies of buffers (chapter 33.1), and the report of `--costs`.
    cx.hir.no_copy = costs::no_copy(&cx.hir);
    if diags.is_empty() && (!cx.hir.no_copy.is_empty() || costs_report::asked()) {
        let files = costs::Files::new(all);
        costs::check(&cx.hir, &files, diags);
        costs_report::make(&cx.hir, &files, &cx.trait_spans);
    }
    if diags.is_empty() {
        effects::complete_summaries(|funcs| costs::lines(&cx.hir, &costs::Files::new(all), funcs));
    }
    // What generic code hands to other fibers (chapter 11.5).
    if diags.is_empty() {
        sharing::check(&cx.hir, diags);
    } else {
        sharing::late(&cx.hir, diags);
    }
    // Ambient values and child modifiers of Dovy-UI (spec 30.11).
    if diags.is_empty() {
        views::check(cx, diags);
    }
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
    cx.unproved_lint = layout.scopes.first().and_then(|s| s.unproved);
    // What a body kept from the last check does not prove is not kept.
    cx.incr = if cx.unproved_lint.is_some() {
        incremental::Incr { enabled: incr.enabled, ..Default::default() }
    } else {
        incr
    };
    incremental::keep_or_drop(&mut cx);
    check::check_bodies(&mut cx);
    check::remote_dispatch(&mut cx);
    let mut diags = std::mem::take(&mut cx.diags);
    after_bodies(&mut cx, all, &mut diags, !layout.library);
    diags.sort_by_key(|d| (d.file, d.range.start()));
    let unused = packages::unused_imports(&cx);
    cx.hir.warnings.extend(unused);
    if diags.is_empty() {
        cx.hir.warnings.extend(annotations::deprecations(&cx.hir));
        cx.hir.warnings.extend(finished::lint(&cx.hir, all));
        let found = lints::check(&cx.hir, all, layout.file_scope);
        cx.hir.warnings.extend(found);
        tested::check(&mut cx.hir, all, layout.file_scope);
        let found = facts_report::unproved(&cx, all, layout.file_scope);
        if cx.unproved_lint == Some(true) { diags = found } else { cx.hir.warnings.extend(found) }
    }
    // Chains of operations on tensors, in a build (chapter 27.6).
    if diags.is_empty() && !cx.incr.enabled {
        chains::fuse(&mut cx);
        diags.append(&mut cx.diags);
    }
    let incr = std::mem::take(&mut cx.incr);
    (cx.hir, diags, incr)
}

/// A distributed stage whose entry point may not park, other than in
/// functions marked `@Idempotent`, has no effect outside its result that
/// running it twice would repeat, so a lost partition may run again
/// (chapter 29.10): its `pure` literal becomes `true`.
fn mark_pure_stages(cx: &mut collect::Cx, parking: &effects::Parking) {
    let idempotent: std::collections::HashSet<FuncId> = cx
        .hir
        .annotations
        .iter()
        .filter(|u| {
            let def = &cx.hir.annotation_defs[u.ann.0 as usize];
            def.name == "Idempotent"
                && cx.pkgs.file_pkg.get(def.span.file).is_some_and(|p| cx.pkgs.names[*p] == "std.cluster")
        })
        .filter_map(|u| match u.owner {
            Annotated::Func(f) => Some(f),
            _ => None,
        })
        .collect();
    for (f, lit, entry) in cx.hir.distributed_stages.clone() {
        let parks = parking.parks_outside(entry, &idempotent);
        if let Some(body) = cx.hir.funcs[f.0 as usize].body.as_mut()
            && let Some(e) = body.exprs.get_mut(lit.0 as usize)
            && let ExprKind::Lit(Lit::Bool(b)) = &mut e.kind
        {
            *b = !parks;
        }
    }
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
