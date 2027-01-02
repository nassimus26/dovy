// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! MIR: the mid-level representation both backends consume.
//!
//! MIR makes control flow, memory layout and every check explicit (chapter
//! 21.4). Everything observable is decided here, before code generation, so
//! that the Cranelift and LLVM backends cannot disagree: the order of
//! evaluation, where values live, which operations can fail and with which
//! message.
//!
//! A function is a list of basic blocks over typed locals. Scalar locals
//! are machine values; aggregate locals (strings, values) are memory. A
//! place is a local, or memory reached through a pointer held in a local,
//! plus a byte offset.

pub mod counts;
mod each;
pub mod effects;
mod fast;
mod held;
mod lambdas;
mod lent;
mod letgo;
mod listed;
mod lockorder;
pub mod lower;
pub mod moved;
pub mod opt;
pub mod reach;
mod taken;
mod unset;
pub mod vector;
pub mod verify;

use std::fmt;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FuncId(pub u32);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DataId(pub u32);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalId(pub u32);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayoutId(pub u32);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VTableId(pub u32);

/// The method table of one type for one trait: a pointer-sized number
/// that identifies the type, then the address of the function for each
/// member of the trait, in order.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VTable {
    pub type_id: u64,
    /// How far the data's address is from the start of its heap block:
    /// 0 for a class instance, `OBJECT_HEADER` for a boxed value.
    pub obj_offset: u32,
    pub funcs: Vec<FuncId>,
    /// The trait type the table is for: tables of one trait type have the
    /// same number, and a call through that trait type finds one of them.
    pub dyn_key: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeInfoId(pub u32);

/// What the runtime knows of the type of a heap block, which the block's
/// header points to: how to release its contents, how to visit the blocks
/// it references (for the cycle collector), and whether it can be part of
/// a cycle.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TypeInfo {
    pub name: String,
    pub drop: Option<FuncId>,
    pub trace: Option<FuncId>,
    pub cyclic: bool,
    /// Its instances hold strings only: releasing their contents frees
    /// those and reaches nothing further, so the runtime does it at once
    /// instead of through a destruction's work list (10.4).
    pub shallow: bool,
    /// In a program built for a recorded run ([`recorded_build`]): the end
    /// of a block of this type can be seen by the program, because it runs
    /// a `close()`, waits for a task or leaves a weak reference empty, in
    /// the block or in what it holds. The order in which fibers give up
    /// such a block is then recorded (33.4). `false` in any other build.
    pub seen: bool,
    /// For a `Closeable` class: calls its `close()`, which the runtime runs
    /// before `drop` when the last reference goes (chapter 10.12).
    pub close: Option<FuncId>,
    /// For a class in a hierarchy: the method table, after the words the
    /// runtime reads; a call to a member a subclass replaces loads its
    /// entry (chapter 5.6).
    pub methods: Vec<TableEntry>,
    /// For a class with a superclass: the superclass's information, which
    /// a type test walks (chapter 2.16).
    pub parent: Option<TypeInfoId>,
}

/// An entry of a class's method table: a function, or the class's method
/// table for a trait.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableEntry {
    Func(FuncId),
    VTable(VTableId),
}

/// The words of a type's information before its method table: drop,
/// trace, flags and close.
pub const TYPE_INFO_WORDS: u32 = 5;

/// The words before the first method in a method table: the type's
/// number and the data's offset in its block.
pub const VTABLE_HEADER_WORDS: u32 = 2;

/// Bit set in the count of a block that is never freed.
pub const IMMORTAL: u64 = 1 << 63;

/// Bytes before the fields of every class instance: the reference count
/// (8 bytes) and the type descriptor (8 bytes, a pointer on 64-bit
/// targets).
pub const OBJECT_HEADER: u32 = 16;

/// The size class of a heap block of `size` bytes, header included: the
/// runtime carves blocks of up to 256 bytes from its own pages, in steps
/// of 16 bytes, and every block of such a size comes from them (the
/// runtime's `pool`). 0 for a larger block.
pub fn size_class(size: u32) -> u32 {
    if size <= 256 { size.div_ceil(16).max(1) } else { 0 }
}

/// The offsets in a list's block of its length and of its first element.
pub const LIST_LEN: u32 = 16;
pub const LIST_CAP: u32 = 24;
/// How many elements a list's block has room for, from its start.
pub const LIST_ROOM: u32 = 24;
/// The last argument of `RuntimeFn::ReleaseExact` for a list, where a
/// class's instance gives its size class: the list's block is its holder's
/// alone when the bits of [`LIST_UNIQUE_MASK`] say one, whatever the bit
/// that makes its counts atomic, and its memory is freed by its address.
pub const EXACT_LIST: i64 = 1 << 32;
/// The bits of a block's count that say whether anything but one strong
/// reference holds it (strong and weak counts, buffered for the cycle
/// collector, immortal), as the runtime reads them: masked, a list block
/// is its user's alone when they equal 1.
pub const LIST_UNIQUE_MASK: u64 = 0xFFFF_FFFF | (0x07FF_FFFF << 32) | (1 << 62) | (1 << 63);
pub const LIST_ELEMS: u32 = 32;

/// A source file of the program.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct SourceFile {
    /// The path shown in failures, such as `src/main.dovy`.
    pub display: String,
    /// The absolute path, for debug information.
    pub path: String,
}

/// A position in the source: an index into [`Program::files`], and a line
/// and column counted from 1. Line 0 means no position.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Loc {
    pub file: u32,
    pub line: u32,
    pub col: u32,
}

/// A whole program, ready for a backend.
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct Program {
    pub files: Vec<SourceFile>,
    pub functions: Vec<Function>,
    /// Constant bytes, such as the text of string literals.
    pub data: Vec<Vec<u8>>,
    /// Each blob of `data`, to give the same bytes the same id.
    data_ids: std::collections::HashMap<Vec<u8>, DataId>,
    pub layouts: Vec<Layout>,
    pub vtables: Vec<VTable>,
    /// What letting go of the last reference to each kind of value may run,
    /// by the numbers in [`effects::Marks::releases`].
    #[serde(skip)]
    pub let_go: Vec<Vec<FuncId>>,
    /// In a cell of a live session, the types trait values hold and the
    /// trait types cast to, for the cells after it.
    #[serde(skip)]
    pub live: Vec<dovy_hir::live::Traits>,
    /// Those of [`Program::let_go`] that run for one of several types.
    pub let_go_several: Vec<FuncId>,
    /// The order of the locks taken in calls that are written (chapter 11.6).
    #[serde(skip)]
    pub locks: dovy_hir::effects::Locks,
    pub type_infos: Vec<TypeInfo>,
    /// The enum tags the debug information names.
    pub tags: Vec<TagNames>,
    /// In a program built for a recorded run, the options of its command
    /// line that may give a secret ([`dovy_hir::hidden_options`]); the trace
    /// table has them after the files, each after [`HIDDEN`].
    pub hidden: Vec<String>,
    /// The function `fun main` lowers to; the backend emits `dovy_entry`,
    /// which the runtime calls, as a call to it.
    pub entry: Option<FuncId>,
    /// 8 on 64-bit targets, 4 on WebAssembly.
    pub ptr_bytes: u32,
    /// The C functions the program calls (chapter 15.2).
    pub foreigns: Vec<Foreign>,
    /// The `@Layout(C)` values that cross to C by value: each scalar in
    /// them, nested ones flattened, by its offset. A backend passes them as
    /// the platform's C convention says (chapter 25.8).
    pub c_structs: std::collections::HashMap<LayoutId, Vec<(u32, MTy)>>,
    /// The `@Layout(C)` enums that cross to C: C sees their tag, an
    /// integer of this type, signed or not.
    pub c_enums: std::collections::HashMap<LayoutId, (MTy, bool)>,
    /// The functions of the C convention that C calls by their symbol:
    /// `@Export` (chapter 15.2). The linker keeps them.
    pub exports: Vec<Export>,
    /// The C declaration of each of `exports`, for a library's header.
    pub prototypes: Vec<CPrototype>,
    /// The structs they use, each after the structs its fields use.
    pub c_struct_decls: Vec<CStructDecl>,
    /// The number of cells of writable static memory ([`Const::Global`]).
    pub globals: u32,
    /// Set when the program cannot be lowered: a generic function is
    /// called with types that grow without end. The program is then
    /// empty, and the build reports this.
    pub endless: Option<Endless>,
}

/// A generic function whose instances have no end (chapter 2.13): its
/// name, where it is declared, and the start of the type that grew past
/// [`MAX_TYPE_DEPTH`].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Endless {
    pub name: String,
    pub loc: Loc,
    pub ty: String,
}

/// How deep the type arguments of a generic function's instance may nest
/// types in types. A program reaches this only when a function calls
/// itself with a larger type each time.
pub const MAX_TYPE_DEPTH: u32 = 64;

/// A function C calls by its symbol, and how a narrow integer result is
/// extended: `Some(true)` as signed.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Export {
    pub func: FuncId,
    pub ret_signed: Option<bool>,
}

/// A `@Layout(C)` value an `@Export` function takes or gives, as a C
/// header declares it: its name, the file that declares it (a binding of
/// `import c`, or Dovy code), and each field's C type and name.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct CStructDecl {
    pub name: String,
    pub file: u32,
    pub fields: Vec<(String, String)>,
    /// For a `@Layout(C)` enum: its integer type, as C spells it, and its
    /// variants' names and values. It has no fields.
    pub values: Option<(String, Vec<(String, i64)>)>,
}

/// An `@Export` function as a C header declares it, without its symbol:
/// the result type and each parameter's type and name.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct CPrototype {
    pub ret: String,
    pub params: Vec<(String, String)>,
}

/// A C function: its symbol, and its parameters and result, each with
/// whether a narrow integer is extended as signed.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Foreign {
    pub symbol: String,
    pub params: Vec<(MTy, bool)>,
    pub ret: Option<(MTy, bool)>,
    /// For one call of a C variadic function: how many of `params` C
    /// declares; the others are its `...`, promoted as C promotes them.
    pub variadic: Option<usize>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ForeignId(pub u32);

/// What comes before each of [`Program::hidden`] in the trace table's list
/// of files: no path starts so.
const HIDDEN: &str = "<hidden>";

impl Program {
    /// The names the trace table lists as files: the program's, then its
    /// hidden options.
    pub fn table_files(&self) -> Vec<String> {
        let files = self.files.iter().map(|f| f.display.clone());
        files.chain(self.hidden.iter().map(|h| format!("{HIDDEN}{h}"))).collect()
    }

    pub fn new(ptr_bytes: u32) -> Program {
        let s = Layout {
            size: 2 * ptr_bytes,
            align: ptr_bytes,
            name: "String".into(),
            class: false,
            variants: Vec::new(),
            refs: vec![RefSlot { offset: 0, kind: RcKind::Str, guards: Vec::new() }],
            fields: vec![
                LayoutField { name: "ptr".into(), offset: 0, ty: DbgTy::Bytes },
                LayoutField {
                    name: "len".into(),
                    offset: ptr_bytes,
                    ty: DbgTy::Int { bits: 8 * ptr_bytes as u8, signed: false },
                },
            ],
        };
        Program {
            files: Vec::new(),
            functions: Vec::new(),
            endless: None,
            exports: Vec::new(),
            prototypes: Vec::new(),
            c_struct_decls: Vec::new(),
            c_structs: Default::default(),
            c_enums: Default::default(),
            data: Vec::new(),
            data_ids: Default::default(),
            layouts: vec![s],
            vtables: Vec::new(),
            let_go: Vec::new(),
            live: Vec::new(),
            let_go_several: Vec::new(),
            locks: dovy_hir::effects::Locks::default(),
            type_infos: Vec::new(),
            tags: Vec::new(),
            hidden: Vec::new(),
            entry: None,
            ptr_bytes,
            foreigns: Vec::new(),
            globals: 0,
        }
    }

    pub fn function(&self, id: FuncId) -> &Function {
        &self.functions[id.0 as usize]
    }

    pub fn layout(&self, id: LayoutId) -> &Layout {
        &self.layouts[id.0 as usize]
    }

    pub fn add_data(&mut self, bytes: Vec<u8>) -> DataId {
        if let Some(i) = self.data_ids.get(&bytes) {
            return *i;
        }
        let id = DataId(self.data.len() as u32);
        self.data_ids.insert(bytes.clone(), id);
        self.data.push(bytes);
        id
    }

    pub fn size_of(&self, ty: MTy) -> u32 {
        match ty {
            MTy::I8 => 1,
            MTy::I16 => 2,
            MTy::I32 | MTy::F32 => 4,
            MTy::I64 | MTy::F64 => 8,
            MTy::Ptr => self.ptr_bytes,
            MTy::Agg(l) => self.layout(l).size,
            MTy::Vec(lane, n) => lane.size() * u32::from(n),
        }
    }

    pub fn align_of(&self, ty: MTy) -> u32 {
        match ty {
            MTy::Agg(l) => self.layout(l).align,
            MTy::Vec(lane, _) => lane.size(),
            t => self.size_of(t),
        }
    }
}

/// The layout of a string (pointer, then byte length).
pub const STRING: LayoutId = LayoutId(0);

/// A block of memory with a size and alignment: a string, a value, or the
/// fields of a class instance.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Layout {
    pub size: u32,
    pub align: u32,
    pub name: String,
    /// The fields of a class instance; they follow the object header.
    pub class: bool,
    /// The fields that take space, for debug information.
    pub fields: Vec<LayoutField>,
    /// For an enum: per variant, its name and fields. The first field
    /// above is then the tag, which says which variant is stored.
    pub variants: Vec<(String, Vec<LayoutField>)>,
    /// The counted references the memory holds when it owns its contents:
    /// what releasing it releases, and what moving it moves. This is the
    /// ownership contract of the layout (chapter 21.4); the MIR verifier
    /// reads it, and so can a backend that needs to find references.
    pub refs: Vec<RefSlot>,
}

/// How a counted reference is counted.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RcKind {
    /// A pointer to a counted block: a class instance, a list, a task, a
    /// closure's environment, a captured variable's cell.
    Strong,
    /// A string: the pointer to its bytes' block is the first word.
    Str,
    /// A trait value: the pointer to its data is the first word, the
    /// method table the second.
    Dyn,
    /// A `weak` field: a pointer whose block counts it as weak.
    Weak,
}

/// A counted reference at an offset, present only when every guard holds.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RefSlot {
    pub offset: u32,
    pub kind: RcKind,
    /// The conditions, on other bytes of the same memory, for the slot to
    /// hold a reference: the tag of an enum variant, the flag of a `T?`.
    pub guards: Vec<Guard>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Guard {
    pub offset: u32,
    pub ty: MTy,
    pub test: GuardTest,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuardTest {
    /// The integer there equals this (an enum's tag).
    Eq(i64),
    /// The integer there is not zero (the flag of a `T?`).
    NonZero,
}

impl RefSlot {
    /// The slot moved `by` bytes further, under one more guard.
    pub fn shifted(&self, by: u32, guard: Option<Guard>) -> RefSlot {
        let mut guards: Vec<Guard> = guard.into_iter().collect();
        guards.extend(self.guards.iter().map(|g| Guard { offset: g.offset + by, ..*g }));
        RefSlot { offset: self.offset + by, kind: self.kind, guards }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct LayoutField {
    pub name: String,
    /// From the start of the layout (after the header of a class instance).
    pub offset: u32,
    pub ty: DbgTy,
}

/// The source-level type of a variable or field, for debug information.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbgTy {
    Bool,
    Char,
    Int {
        bits: u8,
        signed: bool,
    },
    Float {
        bits: u8,
    },
    String,
    /// The UTF-8 bytes a string points to.
    Bytes,
    /// A value, stored in place.
    Value(LayoutId),
    /// A class instance, a pointer to its object.
    Class(LayoutId),
    /// The tag of an enum, shown as the name of its variant: an index
    /// into [`Program::tags`].
    Tag(u32),
}

/// The variant names an enum's tag stands for.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TagNames {
    pub name: String,
    pub bytes: u8,
    pub variants: Vec<String>,
    /// The tag of each variant: its index, or a C enum's value.
    pub values: Vec<i64>,
}

/// A variable of the source, for the debugger.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Var {
    pub name: String,
    pub local: LocalId,
    pub ty: DbgTy,
    pub param: bool,
    /// The local holds the address of the variable (`self` of a `mut fun`
    /// on a value).
    pub by_ref: bool,
}

/// Machine-level types of locals and places.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MTy {
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    /// A pointer, or a pointer-sized integer.
    Ptr,
    /// Memory of the given layout.
    Agg(LayoutId),
    /// `n` lanes of a scalar type side by side, worked on all at once: the
    /// lanes of a `Simd` (chapter 27.5). In memory it is the lanes in
    /// order with no padding, aligned like one lane. It is only ever a
    /// place inside memory, never a local: see [`vector`].
    Vec(Lane, u8),
}

impl MTy {
    pub fn is_agg(self) -> bool {
        matches!(self, MTy::Agg(_))
    }

    pub fn is_vec(self) -> bool {
        matches!(self, MTy::Vec(..))
    }
}

/// The type of each lane of a [`MTy::Vec`].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lane {
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
}

impl Lane {
    pub fn of(ty: MTy) -> Option<Lane> {
        Some(match ty {
            MTy::I8 => Lane::I8,
            MTy::I16 => Lane::I16,
            MTy::I32 => Lane::I32,
            MTy::I64 => Lane::I64,
            MTy::F32 => Lane::F32,
            MTy::F64 => Lane::F64,
            _ => return None,
        })
    }

    pub fn mty(self) -> MTy {
        match self {
            Lane::I8 => MTy::I8,
            Lane::I16 => MTy::I16,
            Lane::I32 => MTy::I32,
            Lane::I64 => MTy::I64,
            Lane::F32 => MTy::F32,
            Lane::F64 => MTy::F64,
        }
    }

    pub fn size(self) -> u32 {
        match self {
            Lane::I8 => 1,
            Lane::I16 => 2,
            Lane::I32 | Lane::F32 => 4,
            Lane::I64 | Lane::F64 => 8,
        }
    }
}

/// How the bits of an operation are read.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Num {
    Int {
        bits: u8,
        signed: bool,
    },
    Float {
        bits: u8,
    },
    /// `f16`, or `bf16` when `brain`: held as 16 bits, and computed in
    /// `f32` by [`opt::halves`] before any backend sees it (25.9).
    Half {
        brain: bool,
    },
}

impl Num {
    pub fn mty(self) -> MTy {
        match self {
            Num::Int { bits: 8, .. } => MTy::I8,
            Num::Int { bits: 16, .. } => MTy::I16,
            Num::Int { bits: 32, .. } => MTy::I32,
            Num::Int { .. } => MTy::I64,
            Num::Float { bits: 32 } => MTy::F32,
            Num::Float { .. } => MTy::F64,
            Num::Half { .. } => MTy::I16,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Function {
    /// The Dovy name, for diagnostics and debug information.
    pub name: String,
    /// The linker symbol.
    pub symbol: String,
    pub locals: Vec<MTy>,
    /// The parameters, in order. An aggregate parameter arrives as a
    /// pointer to the caller's copy and is copied into the local on entry.
    pub params: Vec<LocalId>,
    /// The result, held in `ret_local` until `Return`. An aggregate result
    /// is written through a hidden first parameter.
    pub ret: Option<MTy>,
    pub ret_local: Option<LocalId>,
    pub blocks: Vec<Block>,
    /// Where the function is declared.
    pub loc: Loc,
    /// The variables of the source, in order of declaration.
    pub vars: Vec<Var>,
    pub abi: Abi,
    /// Where a handler finds the failure it handles (see `Statement`).
    pub exn: Option<LocalId>,
    /// The counted references the result gives the caller, which owns
    /// them (chapter 10.4). For an aggregate result, those of its layout.
    pub ret_refs: Vec<RefSlot>,
    /// The scalar locals that hold counted references by type: parameters
    /// and temporaries of a managed type. Aggregate locals have theirs in
    /// their layout. The verifier needs them where nothing else says what
    /// a pointer is, such as the result of a call through a function value.
    pub local_refs: std::collections::BTreeMap<LocalId, RcKind>,
    /// The parameters that hold the address of the caller's storage (an
    /// `inout` parameter, `self` in a `mut fun` on a value), with the
    /// references stored there. The callee may replace them: the caller
    /// owns whatever is there when the call returns.
    pub by_ref: std::collections::BTreeMap<LocalId, Vec<RefSlot>>,
    /// The parameters whose references the function owns: the caller gives
    /// them with the call, whether it returns or raises.
    pub given: Vec<LocalId>,
    /// `@Optimize`: compiled by the release backend even in dev builds
    /// (mixed builds, chapter 21.8).
    pub optimize: bool,
    /// `@Inline`, `@NoInline` and `@Cold` (chapter 13.4): what the release
    /// backend tells its inliner. The reference backends ignore it.
    pub inline: Inline,
    /// `@Hot`: what the optimizer leaves in its loops is a `perf-hot-loop`
    /// warning (chapter 27.4).
    pub hot: bool,
    /// `@NoAlloc` and `@NoFail` (chapter 34), with what their proof needs:
    /// [`effects::check`] reads it once the program is lowered, and
    /// nothing after.
    #[serde(skip)]
    pub marks: effects::Marks,
    /// Pointer temporaries that address one class field, with whether the
    /// field is `let`: such a field is written only while its instance is
    /// built, so no write to a `var` field reaches it. The release backend
    /// tells its alias analysis so (`!tbaa`); other backends ignore it.
    pub fields: std::collections::BTreeMap<LocalId, bool>,
    /// For the temporaries of `fields`: the offset of the field in the
    /// instance. Instances never overlap and a field has one offset and
    /// one type in all of them, so a scalar read or written at exactly
    /// this offset through the temporary is not the memory of a scalar
    /// field at another offset. The release backend tells its alias
    /// analysis so; what is inside a field that is itself a value keeps
    /// the coarser tag of `fields`.
    pub field_at: std::collections::BTreeMap<LocalId, u32>,
    /// Pointer temporaries that hold a list's block: the count read from
    /// one is never negative and under 2^56, since a list's elements take
    /// memory that addresses can reach. The release backend states the
    /// range, which removes overflow checks on sums of indices.
    pub list_blocks: std::collections::BTreeSet<LocalId>,
    /// Pointer temporaries that hold the address computed for an element of
    /// a list, less the list's head: what is read or written through one,
    /// past the head, lies in the list's block. The release backend tells its alias
    /// analysis that this is no field of an object.
    pub list_elems: std::collections::BTreeSet<LocalId>,
    /// A function of the prelude that a backend may compute in a way of
    /// its own, with the same results; its body is the meaning.
    pub idiom: Option<Idiom>,
    /// Pointers to elements of lists of `Int` whose every element is
    /// known to lie in a range, with the range, both ends included: a read
    /// through one gives a value in it (`lower::range`).
    pub elem_ranges: std::collections::BTreeMap<LocalId, (i64, i64)>,
    /// Pointer temporaries that hold the method table of a trait type's
    /// value, with the `dyn_key` of the trait type: a call through one
    /// reaches a function of a table with that key. The release backend
    /// calls the few such functions directly when the address matches.
    pub vcalls: std::collections::BTreeMap<LocalId, u32>,
}

/// What a backend may recognize a prelude function as (`Function::idiom`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idiom {
    /// `Simd<i32, N>.dotAccumulate(a, b)` (chapter 27.5): each lane plus
    /// the products of its four bytes of `a` and `b`. Its parameters are
    /// the three vectors, in memory, and it returns the new lanes.
    DotAccumulate,
}

/// An inlining hint for the release backend.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Inline {
    #[default]
    Default,
    /// `@Inline`: inlined at every call the backend can inline.
    Always,
    /// A function that takes a lambda, until `opt::lambda_inline` has seen
    /// its size and its calls: then `Always` or `Default`.
    Lambda,
    /// `@NoInline`: kept a call.
    Never,
    /// `@Cold`: rarely called, so kept out of line and the paths that call
    /// it laid out last.
    Cold,
}

/// How a function is called.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Abi {
    /// From Dovy code only: the platform's C convention, returning the
    /// failure, or null, first and the scalar result after it (21.8).
    #[default]
    Dovy,
    /// The platform's C convention, for functions the runtime calls: drop,
    /// trace and retain glue, and the start of a task.
    C,
}

impl Function {
    /// Whether a local holds a variable of the source. Dev builds keep such
    /// locals in memory so the debugger can always show them.
    pub fn is_var(&self, l: LocalId) -> bool {
        self.vars.iter().any(|v| v.local == l)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Default, Clone)]
pub struct Block {
    pub stmts: Vec<Statement>,
    pub term: Terminator,
    pub term_loc: Loc,
    /// The handler of a failure the terminator raises.
    pub unwind: Option<BlockId>,
}

/// A statement and the source position it comes from.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Statement {
    pub kind: Stmt,
    pub loc: Loc,
    /// Where a failure raised by this statement (a failing call, a failed
    /// check) goes first: a block that finds the failure in the function's
    /// `exn` local, runs cleanups and raises it again. None: the failure
    /// leaves the function directly.
    pub unwind: Option<BlockId>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Base {
    Local(LocalId),
    /// The memory a pointer local points to.
    Deref(LocalId),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    pub base: Base,
    pub offset: u32,
    pub ty: MTy,
}

impl Place {
    pub fn local(l: LocalId, ty: MTy) -> Place {
        Place { base: Base::Local(l), offset: 0, ty }
    }

    pub fn field(self, offset: u32, ty: MTy) -> Place {
        Place { base: self.base, offset: self.offset + offset, ty }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Const {
    /// An integer of the given type, as bits.
    Int(i64, MTy),
    F32(f32),
    F64(f64),
    /// The address of constant data.
    Data(DataId),
    /// The address `offset` bytes into constant data.
    DataAt(DataId, u32),
    /// The address of a method table.
    VTable(VTableId),
    /// The address of a function.
    FuncAddr(FuncId),
    /// The address of a C function (chapter 15.2).
    ForeignAddr(ForeignId),
    /// The address of a type's information, for a block header.
    TypeInfo(TypeInfoId),
    /// The address of a cell of writable static memory, zeroed at start:
    /// the state of a `lazy let` (chapter 3.1), [`GLOBAL_BYTES`] long.
    Global(u32),
}

/// The size of each of [`Program::globals`]: the runtime's `Once`.
pub const GLOBAL_BYTES: u32 = 40;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Operand {
    /// The scalar stored at a place.
    Copy(Place),
    /// The address of a place, which is in memory: an aggregate local, or
    /// memory behind a pointer.
    Addr(Place),
    Const(Const),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    /// Integer addition that wraps around instead of failing: only for
    /// code the compiler writes and has proven, such as a vectorized sum
    /// whose block cannot overflow (14.5).
    AddWrap,
    /// Subtraction and multiplication that wrap, on the same condition.
    SubWrap,
    MulWrap,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    /// Bitwise complement.
    Not,
    /// The square root of a float, correctly rounded (IEEE 754).
    Sqrt,
}

/// Why a check fails. The runtime has the message for each.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TrapKind {
    Overflow = 1,
    DivideByZero = 2,
    ShiftOutOfRange = 3,
    LossyConversion = 4,
    NegativeExponent = 5,
    Requirement = 6,
    Assertion = 7,
    IndexOutOfRange = 8,
}

/// Where a check sits in the source, as text such as `src/main.dovy:3`.
pub type Site = DataId;

/// The site of an operation that is proved not to fail (32.10): it has no
/// check.
pub const PROVED: Site = DataId(u32::MAX);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    /// Arithmetic fails on integer overflow, division by zero and shifts
    /// of the full width or more. Comparisons give an `I8` that is 0 or 1.
    Bin(BinOp, Num, Operand, Operand, Site),
    Un(UnOp, Num, Operand, Site),
    /// `base + index * scale`, the address of an element whose index was
    /// checked against its block's length already: it cannot overflow,
    /// and is computed without a check. Pointer-sized.
    Offset(Operand, Operand, u32),
    /// A vector of the destination's type with every lane the scalar.
    Splat(Operand),
    /// `a * b + c` with one rounding (IEEE 754 fusedMultiplyAdd), on
    /// `f32` or `f64` scalars or vectors. It cannot fail.
    Fma(Num, Operand, Operand, Operand),
    /// The second operand where the first, an `I8` (0 or 1), is 1, else the
    /// third: with no branch, both already computed. On vectors the first
    /// is a vector of `I8` as long as the others, and each lane chooses.
    Select(Num, Operand, Operand, Operand),
    /// A numeric conversion that fails if an integer result cannot hold the
    /// value. A float result is the nearest one; it fails only if the value
    /// is too large for it.
    Cast {
        from: Num,
        to: Num,
        value: Operand,
        site: Site,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Store a scalar.
    Assign(Place, Rvalue),
    /// Copy an aggregate.
    Copy {
        dst: Place,
        src: Place,
    },
    Call {
        dest: Option<Place>,
        callee: Callee,
        args: Vec<Operand>,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callee {
    Func(FuncId),
    Runtime(RuntimeFn),
    /// The function whose address is in the place: its parameters are the
    /// types of the arguments, its result the type of the destination.
    Indirect(Place),
    /// As `Indirect`, for a function of the C convention that cannot fail:
    /// the visitor the runtime gives a trace function.
    IndirectC(Place),
    /// A C function, called with the platform's C convention. Only the
    /// thunk of a C call does this, on the carrier's stack (chapter 15.8).
    Foreign(ForeignId),
    /// A C function whose address is in the place, with the signature of
    /// the foreign entry: the thunk of a call through a C function pointer.
    ForeignPtr(ForeignId, Place),
}

impl Callee {
    /// The place holding the address called, if any.
    pub fn place(&self) -> Option<&Place> {
        match self {
            Callee::Indirect(p) | Callee::IndirectC(p) | Callee::ForeignPtr(_, p) => Some(p),
            _ => None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub enum Terminator {
    Goto(BlockId),
    /// To `then` if the `I8` condition is not zero.
    Branch {
        cond: Operand,
        then: BlockId,
        els: BlockId,
    },
    Return,
    /// `fail(message)`: the message is the address of a string.
    Fail {
        message: Operand,
        site: Site,
    },
    /// A failed check.
    Trap {
        kind: TrapKind,
        site: Site,
    },
    /// Never reached.
    #[default]
    Unreachable,
}

/// Functions the runtime library provides. Strings are passed by address.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeFn {
    /// `(text: *String)`
    Print,
    /// `(out: *String, a: *String, b: *String)`
    Concat,
    /// As `Concat`, for `s += b` on a local: when nothing else holds
    /// `a`'s block and it has room after `a`, `b` is copied there and the
    /// result shares the block; a new block is made with room to grow.
    ConcatGrow,
    /// `ConcatGrow` of three more texts, any of them empty.
    ConcatGrow4,
    /// `(out: *String, a, b, c: *String)`: three texts joined in one new
    /// string, for interpolations.
    Concat3,
    /// `(out: *String, a, b, c, d: *String)`: four texts joined.
    Concat4,
    /// `(out: *String, v: i64)`
    FmtI64,
    /// `(out: *String, v: u64)`
    FmtU64,
    /// `(out: *String, v: i64, room: pointer)`: the number's text written
    /// into `room`, 40 bytes of the caller's own, after a header that is
    /// never counted: a string for an interpolation to join, made without
    /// an allocation. It must not outlive `room`.
    FmtI64In,
    /// The same for a `u64`.
    FmtU64In,
    /// `(out: *String, v: u64)`: hexadecimal, for an object's identity.
    FmtHex,
    /// `(thunk: fn(*u8), data: *u8)`: run the thunk of a C call on the
    /// carrier's stack (chapter 15.8).
    FfiCall,
    /// `(thunk: fn(*u8), data: *u8, shape: i64, count: i64)`: the same for
    /// a C function declared `writes = false`, in a program built for a
    /// recorded run (33.4), which holds its result. Three bits for each
    /// slot of `data`, the result's last: 0 for one left out, an address,
    /// else 1 more than the logarithm of its size.
    FfiRecorded,
    /// `(text: *String) -> *u8`: a copy ending in a zero byte, freed by
    /// `CRelease`.
    ToC,
    /// `(out: *String, p: *u8)`: a copy of a C string.
    FromC,
    /// `() -> i64`: where the fiber's C strings are now.
    CMark,
    /// `(list: *u8) -> *u8`: the address of a list's elements, its block
    /// counted once more until `BufferRelease` (15.3); null when empty.
    BufferHold,
    /// `(data: *u8)`: give back the count `BufferHold` took.
    BufferRelease,
    /// `() -> I8`: move the fiber to the dedicated thread; 1 if it moved.
    DedicatedEnter,
    /// `()`: move it back to its carrier.
    DedicatedLeave,
    /// `(seed: i64, shuffle: i64) -> I8`: move the fiber onto a carrier
    /// that runs a deterministic simulation (19.9); 1 if it moved.
    SimEnter,
    /// `()`: move it back from the simulation's carrier.
    SimLeave,
    /// `(op: i64, group: i64) -> i64`: the fibers of a test clock (19.7),
    /// see the prelude's `__clockGroup`.
    ClockGroup,
    /// `(mark: i64)`: free the C strings made since the mark.
    CRelease,
    /// `() -> I8`: C calls a Dovy function. 1 on a thread of Dovy's: it
    /// runs as the fiber that called C, which stays on its carrier until
    /// the function returns (15.8). 0 on another thread: run it with
    /// `RunForeign`.
    CallbackEnter,
    /// `(entry: fn(*u8), slots: *u8)`: run the entry on a temporary fiber
    /// while this thread, which Dovy did not start, waits.
    RunForeign,
    /// `()`: the Dovy function C called returns.
    CallbackLeave,
    /// `(failure: *u8)`: the Dovy function C called failed; the failure
    /// cannot unwind through C, so it ends the program. Does not return.
    CallbackFailed,
    /// `(out: *String, v: f64)`
    FmtF64,
    /// `(out: *String, v: f32)`
    FmtF32,
    /// Show an `f16` (`bf16` for the second) by its shortest text.
    FmtF16,
    FmtBf16,
    /// Widen a half to `f32`, exactly.
    F16ToF32,
    Bf16ToF32,
    /// Round an `f32` to a half, to nearest even.
    F32ToF16,
    F32ToBf16,
    F64ToF16,
    F64ToBf16,
    /// `(out: *String, v: Bool)`
    FmtBool,
    /// `(out: *String, v: Char)`
    FmtChar,
    /// `(a: *String, b: *String) -> Bool`
    StrEq,
    /// `(a: *String, b: *String) -> i32`: negative, zero or positive.
    StrCmp,
    /// `(s: *String) -> i64`: the number of characters.
    StrCount,
    /// `(out: *String, s: *String, start, end)`: a new string of bytes
    /// `start..end` of `s`, which the caller checked.
    StrSlice,
    /// `(s: *String, needle: *String, from) -> i64`: the first byte
    /// position at or after `from` where `needle` starts, or -1.
    StrFind,
    /// `(out: *String, bytes: pointer, count)`: a new string of those
    /// bytes, which the caller checked are UTF-8.
    StrFromBytes,
    /// `(s: *String, which) -> i64`: 0 when a byte of `s` is not ASCII,
    /// 1 when all are and upper-casing (`which` 0) or lower-casing it
    /// changes a letter, 2 when all are and none changes.
    StrAsciiState,
    /// `(out: *String, s: *String, which)`: a new string, `s` with its
    /// ASCII letters upper-cased (`which` 0) or lower-cased.
    StrAsciiCase,
    /// Sort the strings of a list's block, where they are, by their bytes.
    SortStrs,
    CompareBytes,
    AppendBytes,
    /// `(list, text, from, until)`: the bytes `from..until` of a string
    /// added to the `List<u8>` whose variable is at `list`, which is made
    /// its block's only holder and grows for them as `ListReserve` does.
    AppendText,
    /// `(list, number)`: the digits of an integer added as `AppendText` adds a
    /// text.
    AppendInt,
    /// `(out, list)`: the text of the bytes of the `List<u8>` whose variable is
    /// at `list`, which is empty afterwards: the string takes a large list's
    /// block when nothing else holds it.
    TakeText,
    /// `(out, src, at, count)`: `count` little-endian 8-byte integers of
    /// the bytes `src` from `at` added at the end of the list of `Int`
    /// `out`, which has room for them.
    AppendWords,
    ReadBytes,
    AddBytes,
    Crc32c,
    /// Fill a list of `Int` with the places of a list's strings in sorted
    /// order, equal strings in the order they have: `(order, keys)`.
    OrderStrs,
    /// How many times a string holds another, counted as `split` cuts.
    StrCuts,
    /// `(s: *String, part: *String, at) -> i64`: 1 when `part` is in `s`
    /// from byte `at`, otherwise 0.
    StrHasAt,
    /// `(out: *String, list, separator: *String)`: the strings of a list
    /// block in one.
    StrJoin,
    /// The pieces of a string between a separator, put at the end of a
    /// list block of strings that has room for them.
    SplitInto,
    /// Fill a hash table of slots from the slots of a smaller one.
    Rehash,
    /// `(s: *String) -> f64`: the nearest `f64` to a float literal the
    /// caller checked, without `_`.
    StrToFloat,
    /// `(to: pointer, from: pointer, count)`: copy bytes that do not overlap.
    CopyBytes,
    /// `(at: pointer, count, by)`: turn `count` bytes round by `by` bytes,
    /// the last ones to the start, or the first ones to the end where `by`
    /// is below 0.
    TurnBytes,
    /// `(to, from, count) -> i64`: a `"`, then the bytes before the first
    /// one a JSON string escapes, and a `"` after them when there is none
    /// (then the result is `count + 2`). `to` has room for that.
    QuoteBytes,
    /// `(to, v: i64) -> i64`: the decimal digits of `v`, at most 20 bytes,
    /// and how many they are.
    IntBytes,
    /// `(size, align) -> pointer`
    Alloc,
    /// `(a: f64, b: f64) -> f64`: the remainder, with the sign of `a`.
    RemF64,
    /// `(a: f32, b: f32) -> f32`
    RemF32,
    /// Count a reference to a heap block (null does nothing).
    Retain,
    /// Give up a reference to a heap block, freeing it with the last one.
    Release,
    /// `(block, list)`: `Release` from a type's drop function, which is
    /// given the work list of the destruction it is part of: a block whose
    /// last reference goes joins that list directly (chapter 10.12).
    ReleaseInto,
    /// `(block, list, depth, drop, class)`: `ReleaseInto` from a drop
    /// function, of a field whose class is known exactly and has no
    /// `close()`. `drop` is that class's drop function, or null when it
    /// holds nothing, `depth` how many drop functions deep the destruction
    /// is, and `class` the size class of its instances ([`size_class`]), 0
    /// when they are too large to have one. The
    /// release backend destroys a block with one plain reference in
    /// place, calling `drop` directly, while the depth is small; anything
    /// else is `ReleaseInto` (chapter 10.12). A `class` below 0 says that
    /// `drop` gives the block's memory back itself (`FreeEarly`), and minus
    /// it is the size class.
    ReleaseExact,
    /// `(block, depth, class)`, from the drop function of a class whose few
    /// references are all read by then: gives the memory of the block back
    /// before its fields are released, where a drop function called this
    /// one (`depth` is not 0) and so leaves that to it. The blocks of a
    /// tree so come back in the order it asked for them, and the next one
    /// is built through memory in order.
    FreeEarly,
    /// `Retain` on the block of a string's bytes.
    RetainStr,
    ReleaseStr,
    /// `Retain` on the block of a trait value: its data and method table.
    RetainDyn,
    ReleaseDyn,
    /// Make a list's block unique, with room for more elements.
    ListReserve,
    /// Combine a hash with the hash of one more part.
    HashMix,
    HashStr,
    HashF64,
    /// The process's random key that every hash starts from (chapter
    /// 28.3).
    HashSeed,
    /// The last step of a hash: mix in the process's other keys, so that
    /// which keys collide cannot be worked out ahead of a run.
    HashFinish,
    /// A hint to fetch the cache line at an address ahead of its reads
    /// (`Ptr.prefetch`); optimized code does it inline.
    Prefetch,
    /// Weak references to class instances (chapter 10.5).
    WeakRetain,
    WeakRelease,
    WeakLoad,
    /// `(block) -> block`: the target of a weak reference, or null when it
    /// is gone, looked at without a reference of its own: for a read that
    /// nothing can come before, of an object no other fiber can reach.
    WeakPeek,
    /// `(block) -> Int`: the address that names an object, in a program
    /// built for a recorded run, where a replay gives the recorded one.
    Identity,
    /// `(entry, arg, owned) -> fiber`: start a fiber running `entry(arg)`;
    /// `owned` makes it a task of the current call, whose first failure
    /// cancels the call's other tasks (chapter 11.3).
    FiberStart,
    /// `(task, fiber offset)`: park until a task (or null) has finished;
    /// fails if the current fiber is cancelled or one of its tasks failed.
    TaskWait,
    /// `(failure)`: a task's function failed (on the task's fiber).
    TaskFailed,
    /// `() -> region` / `(region)`: `runCaught` starts and ends a catch
    /// region, which bounds what a task's failure cancels.
    CatchEnter,
    CatchLeave,
    /// `(fiber)`: park until the fiber has finished.
    FiberWait,
    /// `(fiber)`: wait for the fiber, then free it.
    FiberJoin,
    /// `(nanos)`: park the current fiber.
    Sleep,
    /// `(object)`: take, give back, or wait on the lock of a `shared class`
    /// instance, which is the first `MONITOR` bytes of its fields.
    MonitorEnter,
    MonitorExit,
    /// `(object)`: the same for a class whose methods are a few instructions
    /// long and never wait: the lock is never waited for in a queue.
    ShortEnter,
    ShortExit,
    /// `(object, key)`: `waitUntil` parking. Fibers waiting on one object
    /// with the same key, when it is not 0, wait on the same condition
    /// (one that reads only the object): the runtime wakes one of them at
    /// a time to check it. Bit 62 of such a key says that the wait is the
    /// first thing its method does: unless the fiber already held the
    /// lock, the object has not changed, and no waiter is woken.
    MonitorWait,
    /// `waitUntil` parking again after its condition was checked once
    /// more: the object has not changed, so no other waiter is woken.
    MonitorRewait,
    /// `(a, b)`: take the locks of two instances in the order of their
    /// addresses, or give them back in reverse (`locked(a, b)`, 11.6).
    MonitorEnterPair,
    /// `(first, second: Ptr)`: `locked(a, b)` of two classes, whose locks
    /// the whole program takes in this order (`lockorder.rs`).
    MonitorEnterOrder,
    MonitorExitPair,
    /// `(failure)`: raise a failure again; does not return.
    Rethrow,
    /// `(slot) -> failure`: the failure of a finished task, or null.
    TaskFailure,
    /// `(slot)`: release a dropped task's failure; one never awaited ends
    /// the program.
    TaskDropFailure,
    /// `(failure, part, out: *String)`: a failure's message (part 0) or
    /// stack trace (1).
    FailureText,
    /// `checkCancelled()`: fail if the current fiber is cancelled.
    CheckCancelled,
    /// `(task, fiber offset)`: cancel a task's fiber (chapter 11.3).
    TaskCancel,
    /// While a handler lets go of a value that may hold tasks, the tasks
    /// that end with it are cancelled before they are waited for (chapter
    /// 11.3): with -1 from here on, giving what it was; with that, back.
    TasksFailing,
    /// A handler calls the `close()` of a `use` binding: with 1 before, a
    /// cancellation from outside waits until -1 after (chapter 11.4).
    Shield,
    /// `(nanos) -> timer`: cancel the current fiber after `nanos`.
    TimeoutArm,
    /// `(timer)`: disarm a timer, forgetting the cancellation it caused.
    TimeoutDisarm,
    /// Fire a timeout now, from any fiber.
    TimeoutFire,
    /// `(failure, timer) -> Bool`: whether the failure is that timer's.
    IsTimeout,
    /// `() -> nanos` on a clock that only goes forward.
    Now,
    /// `() -> nanos` since 1970-01-01 UTC, from the system's clock, which
    /// can be set back (chapter 17.6).
    WallNow,
    /// Processor time the process has used, in nanoseconds.
    CpuNow,
    /// `(out: *String) -> Bool`: the next line of the standard input, or
    /// 0 at its end.
    ReadLine,
    /// `() -> count`: the number of command-line arguments, the program's
    /// name included (chapter 3.9).
    ArgCount,
    /// `(out: *String, index)`: a command-line argument.
    ArgAt,
    /// `(code)`: the status the process exits with when `main` returns.
    SetExitStatus,
    /// `(text: *String)`: a line on the standard error.
    PrintError,
    /// `(site: *u8)`: an `Err` was made at `site`, a function's name, a
    /// tab and `file:line`, ending in a zero byte: the current fiber's
    /// error return trace starts there (chapter 9.3).
    ErrStart,
    /// `(site: *u8)`: a `?` at `site` passed an `Err` on: the site is
    /// added to the fiber's error return trace.
    ErrPass,
    /// `(out: *String)`: the fiber's error return trace, a line
    /// `\n  at name  file:line` for each site, innermost first.
    ErrTrace,
    /// `(out: *String, op, a: *String, b: *String)`: a file operation of
    /// the `fs` package, its text result in `out`; its status is kept for
    /// the fiber (chapter 17.2).
    Fs,
    /// `() -> status` of the fiber's last `Fs`: 0, or a failure.
    FsStatus,
    /// `() -> frame`: the fiber's context values (chapter 11.9), retained.
    ContextGet,
    /// `(frame) -> frame`: make the frame (borrowed) the fiber's context
    /// values; the one it had, owned by the caller.
    ContextSwap,
    /// `() -> scope`: the fiber's scope of `Fiber` components (chapter
    /// 24.4), retained.
    FiberScopeGet,
    /// `(scope) -> scope`: make the scope (borrowed) the fiber's; the one
    /// it had, owned by the caller.
    FiberScopeSwap,
    /// `(object)`: count the object (borrowed) and all it reaches
    /// atomically, before a task takes it (chapter 28.7).
    HandOver,
    /// `(object, info) -> I8`: whether the class instance is of the class
    /// whose type information is `info`, or of a subclass (chapter 2.16).
    IsA,
    /// `(cell, name: *u8) -> I8`: 1 when the caller is the first reader of
    /// a `lazy let` and computes it; 0 once it is computed or failed,
    /// after parking while another fiber computes it.
    OnceBegin,
    /// `(cell, value)`: the value, in a heap cell whose reference the
    /// runtime takes.
    OnceDone,
    /// `(cell, failure)`: the initializer failed; takes the reference.
    OnceFail,
    /// `(cell) -> I8`: whether the initializer failed.
    OnceFailed,
    /// `(cell) -> failure`: the failure, with a new reference.
    OnceFailure,
    /// `(cell) -> value`: the heap cell holding the value, borrowed.
    OnceValue,
    /// `(name: *u8) -> cell`: the cell of a `lazy let` in a live session
    /// (chapter 18.7), one for all the libraries of the process.
    LiveGlobal,
    /// `(name: *u8, info)`: in a live session, the type information is
    /// the class `name`'s, as is any other registered under that name.
    LiveType,
    /// `(trait, type, table)`: in a live session, the method table of the
    /// type of that number for the trait type of that number.
    LiveCast,
    /// `(trait, type) -> table`: what another library of the session gave
    /// `LiveCast`, or null.
    LiveCastOf,
    /// `(failure)`: report a failure of `close()` and go on with the
    /// cleanup (chapter 10.12); takes the failure's reference.
    CloseFailed,
    /// `(first, second)`: attach `second`, a failure of `close()` while
    /// `first` unwinds, to `first` as suppressed; takes `second`'s
    /// reference.
    Suppress,
    /// `()`: a preemption poll, at function entry and loop back-edges
    /// (chapter 11.1). Backends read the runtime's flag inline and call
    /// the slow path only when it is set; it may run other fibers.
    Poll,
    /// `()`: an object whose destruction does more than free memory was
    /// made, a `Closeable` class instance (chapter 10.12).
    EffectNew,
    /// `()`: the program's `main`, which nothing calls, reached the end of
    /// its body, where only the release of its variables is left (chapter
    /// 10.12).
    MainEnd,
    /// `(key)`: the line `key & 0xffffffff` of file `key >> 32` ran, for
    /// `dovy test --coverage`: [`opt::cover`] adds these calls.
    Cover,
    /// `()`: link the cycle collector, at the start of a program that has
    /// a type that can be part of a cycle (chapter 23.7). Without this
    /// call, which [`opt::components`] adds, the collector is left out.
    UseCycles,
    /// `(list, index) -> value`: element `index` of a `List<Int>`'s block
    /// read atomically, for the lock-free collections (chapter 28.4).
    AtomicLoad,
    /// `(list, index, value)`: an atomic store.
    AtomicStore,
    /// `(list, index, value) -> old`: an atomic exchange.
    AtomicSwap,
    /// `(list, index, expected, value) -> old`: compare and swap.
    AtomicCas,
    /// `(list, index, n) -> old`: an atomic add.
    AtomicAdd,
    /// `(block) -> word`: a reference kept in an atomic word, retained.
    WordOf,
    /// `(word) -> block`: the block a word names, retained.
    WordRef,
    /// `(word)`: give up a word's reference now.
    WordRelease,
    /// `(word)`: give it up once no operation can still hold the block.
    WordRetire,
    /// `()`: enter an operation of a lock-free collection.
    EpochEnter,
    /// `()`: leave it.
    EpochLeave,
    /// `() -> stripe`: this thread's stripe of a striped counter.
    Stripe,
}

/// Whether the program is built for a recorded run (chapter 33.4): its
/// atomic operations are then calls of the runtime, which records their
/// order, rather than instructions; so is the identity of an object the
/// program can see; and type information says whose end is seen.
/// `dovy run --record` and `dovy replay` build that way, and nothing else
/// does.
static RECORDED_BUILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_recorded_build(on: bool) {
    RECORDED_BUILD.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn recorded_build() -> bool {
    RECORDED_BUILD.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the running program may be given functions compiled later, by
/// `dovy run --watch`: what holds of all the code of the program today may
/// not hold of theirs.
static PATCHED_BUILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_patched_build(on: bool) {
    PATCHED_BUILD.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn patched_build() -> bool {
    PATCHED_BUILD.load(std::sync::atomic::Ordering::Relaxed)
}

/// The bytes of a `shared class` instance's lock, before its fields.
pub const MONITOR: u32 = 32;

/// The bit of a block's count word saying that its counts change
/// atomically: blocks that fibers on other threads may hold.
pub const ATOMIC: i64 = 1 << 59;

impl RuntimeFn {
    pub fn symbol(self) -> &'static str {
        match self {
            RuntimeFn::Print => "dovy_rt_print",
            RuntimeFn::Concat => "dovy_rt_concat",
            RuntimeFn::ConcatGrow => "dovy_rt_concat_grow",
            RuntimeFn::ConcatGrow4 => "dovy_rt_concat_grow4",
            RuntimeFn::Concat3 => "dovy_rt_concat3",
            RuntimeFn::Concat4 => "dovy_rt_concat4",
            RuntimeFn::FmtI64 => "dovy_rt_fmt_i64",
            RuntimeFn::FmtU64 => "dovy_rt_fmt_u64",
            RuntimeFn::FmtI64In => "dovy_rt_fmt_i64_in",
            RuntimeFn::FmtU64In => "dovy_rt_fmt_u64_in",
            RuntimeFn::FmtHex => "dovy_rt_fmt_hex",
            RuntimeFn::FfiCall => "dovy_rt_ffi_call",
            RuntimeFn::FfiRecorded => "dovy_rt_ffi_recorded",
            RuntimeFn::ToC => "dovy_rt_to_c",
            RuntimeFn::FromC => "dovy_rt_from_c",
            RuntimeFn::CMark => "dovy_rt_c_mark",
            RuntimeFn::BufferHold => "dovy_rt_buffer_hold",
            RuntimeFn::BufferRelease => "dovy_rt_buffer_release",
            RuntimeFn::DedicatedEnter => "dovy_rt_dedicated_enter",
            RuntimeFn::DedicatedLeave => "dovy_rt_dedicated_leave",
            RuntimeFn::SimEnter => "dovy_rt_sim_enter",
            RuntimeFn::SimLeave => "dovy_rt_sim_leave",
            RuntimeFn::ClockGroup => "dovy_rt_clock_group",
            RuntimeFn::CRelease => "dovy_rt_c_release",
            RuntimeFn::CallbackEnter => "dovy_rt_callback_enter",
            RuntimeFn::RunForeign => "dovy_rt_run_foreign",
            RuntimeFn::CallbackLeave => "dovy_rt_callback_leave",
            RuntimeFn::CallbackFailed => "dovy_rt_callback_failed",
            RuntimeFn::FmtF64 => "dovy_rt_fmt_f64",
            RuntimeFn::FmtF32 => "dovy_rt_fmt_f32",
            RuntimeFn::FmtF16 => "dovy_rt_fmt_f16",
            RuntimeFn::FmtBf16 => "dovy_rt_fmt_bf16",
            RuntimeFn::F16ToF32 => "dovy_rt_f16_to_f32",
            RuntimeFn::Bf16ToF32 => "dovy_rt_bf16_to_f32",
            RuntimeFn::F32ToF16 => "dovy_rt_f32_to_f16",
            RuntimeFn::F32ToBf16 => "dovy_rt_f32_to_bf16",
            RuntimeFn::F64ToF16 => "dovy_rt_f64_to_f16",
            RuntimeFn::F64ToBf16 => "dovy_rt_f64_to_bf16",
            RuntimeFn::FmtBool => "dovy_rt_fmt_bool",
            RuntimeFn::FmtChar => "dovy_rt_fmt_char",
            RuntimeFn::StrEq => "dovy_rt_str_eq",
            RuntimeFn::StrCmp => "dovy_rt_str_cmp",
            RuntimeFn::StrCount => "dovy_rt_str_count",
            RuntimeFn::StrSlice => "dovy_rt_str_slice",
            RuntimeFn::StrFind => "dovy_rt_str_find",
            RuntimeFn::StrToFloat => "dovy_rt_str_to_f64",
            RuntimeFn::StrFromBytes => "dovy_rt_str_from_bytes",
            RuntimeFn::StrAsciiState => "dovy_rt_str_ascii_state",
            RuntimeFn::StrAsciiCase => "dovy_rt_str_ascii_case",
            RuntimeFn::SortStrs => "dovy_rt_sort_strs",
            RuntimeFn::CompareBytes => "dovy_rt_compare_bytes",
            RuntimeFn::AppendBytes => "dovy_rt_append_bytes",
            RuntimeFn::AppendText => "dovy_rt_append_text",
            RuntimeFn::AppendInt => "dovy_rt_append_int",
            RuntimeFn::TakeText => "dovy_rt_take_text",
            RuntimeFn::AppendWords => "dovy_rt_append_words",
            RuntimeFn::ReadBytes => "dovy_rt_read_bytes",
            RuntimeFn::AddBytes => "dovy_rt_add_bytes",
            RuntimeFn::Crc32c => "dovy_rt_crc32c",
            RuntimeFn::OrderStrs => "dovy_rt_order_strs",
            RuntimeFn::StrCuts => "dovy_rt_str_cuts",
            RuntimeFn::StrHasAt => "dovy_rt_str_has_at",
            RuntimeFn::StrJoin => "dovy_rt_str_join",
            RuntimeFn::SplitInto => "dovy_rt_split_into",
            RuntimeFn::Rehash => "dovy_rt_rehash",
            RuntimeFn::CopyBytes => "dovy_rt_copy_bytes",
            RuntimeFn::TurnBytes => "dovy_rt_turn_bytes",
            RuntimeFn::QuoteBytes => "dovy_rt_quote_bytes",
            RuntimeFn::IntBytes => "dovy_rt_int_bytes",
            RuntimeFn::Alloc => "dovy_rt_alloc",
            RuntimeFn::RemF64 => "dovy_rt_rem_f64",
            RuntimeFn::RemF32 => "dovy_rt_rem_f32",
            RuntimeFn::Retain => "dovy_rt_retain",
            RuntimeFn::Release => "dovy_rt_release",
            RuntimeFn::ReleaseInto => "dovy_rt_release_into",
            RuntimeFn::ReleaseExact => "dovy_rt_release_exact",
            RuntimeFn::FreeEarly => "dovy_rt_free_early",
            RuntimeFn::RetainStr => "dovy_rt_retain_str",
            RuntimeFn::ReleaseStr => "dovy_rt_release_str",
            RuntimeFn::RetainDyn => "dovy_rt_retain_dyn",
            RuntimeFn::ReleaseDyn => "dovy_rt_release_dyn",
            RuntimeFn::ListReserve => "dovy_rt_list_reserve",
            RuntimeFn::HashMix => "dovy_rt_hash_mix",
            RuntimeFn::Prefetch => "dovy_rt_prefetch",
            RuntimeFn::HashStr => "dovy_rt_hash_str",
            RuntimeFn::HashF64 => "dovy_rt_hash_f64",
            RuntimeFn::HashSeed => "dovy_rt_hash_seed",
            RuntimeFn::HashFinish => "dovy_rt_hash_finish",
            RuntimeFn::WeakRetain => "dovy_rt_weak_retain",
            RuntimeFn::WeakRelease => "dovy_rt_weak_release",
            RuntimeFn::WeakLoad => "dovy_rt_weak_load",
            RuntimeFn::WeakPeek => "dovy_rt_weak_peek",
            RuntimeFn::Identity => "dovy_rt_identity",
            RuntimeFn::FiberStart => "dovy_rt_fiber_start",
            RuntimeFn::TaskWait => "dovy_rt_task_wait",
            RuntimeFn::TaskFailed => "dovy_rt_task_failed",
            RuntimeFn::CatchEnter => "dovy_rt_catch_enter",
            RuntimeFn::CatchLeave => "dovy_rt_catch_leave",
            RuntimeFn::FiberWait => "dovy_rt_fiber_wait",
            RuntimeFn::FiberJoin => "dovy_rt_fiber_join",
            RuntimeFn::Sleep => "dovy_rt_sleep",
            RuntimeFn::MonitorEnter => "dovy_rt_monitor_enter",
            RuntimeFn::MonitorExit => "dovy_rt_monitor_exit",
            RuntimeFn::ShortEnter => "dovy_rt_short_enter",
            RuntimeFn::ShortExit => "dovy_rt_short_exit",
            RuntimeFn::MonitorWait => "dovy_rt_monitor_wait",
            RuntimeFn::MonitorRewait => "dovy_rt_monitor_rewait",
            RuntimeFn::MonitorEnterPair => "dovy_rt_monitor_enter_pair",
            RuntimeFn::MonitorEnterOrder => "dovy_rt_monitor_enter_order",
            RuntimeFn::MonitorExitPair => "dovy_rt_monitor_exit_pair",
            RuntimeFn::Rethrow => "dovy_rt_rethrow",
            RuntimeFn::TaskFailure => "dovy_rt_task_failure",
            RuntimeFn::TaskDropFailure => "dovy_rt_task_drop_failure",
            RuntimeFn::FailureText => "dovy_rt_failure_text",
            RuntimeFn::CheckCancelled => "dovy_rt_check_cancelled",
            RuntimeFn::TaskCancel => "dovy_rt_task_cancel",
            RuntimeFn::TasksFailing => "dovy_rt_tasks_failing",
            RuntimeFn::Shield => "dovy_rt_shield",
            RuntimeFn::TimeoutArm => "dovy_rt_timeout_arm",
            RuntimeFn::TimeoutDisarm => "dovy_rt_timeout_disarm",
            RuntimeFn::TimeoutFire => "dovy_rt_timeout_fire",
            RuntimeFn::IsTimeout => "dovy_rt_is_timeout",
            RuntimeFn::Now => "dovy_rt_now",
            RuntimeFn::WallNow => "dovy_rt_wall_now",
            RuntimeFn::CpuNow => "dovy_rt_cpu_now",
            RuntimeFn::ReadLine => "dovy_rt_read_line",
            RuntimeFn::ArgCount => "dovy_rt_arg_count",
            RuntimeFn::ArgAt => "dovy_rt_arg_at",
            RuntimeFn::SetExitStatus => "dovy_rt_set_exit_status",
            RuntimeFn::PrintError => "dovy_rt_print_error",
            RuntimeFn::ErrStart => "dovy_rt_err_start",
            RuntimeFn::ErrPass => "dovy_rt_err_pass",
            RuntimeFn::ErrTrace => "dovy_rt_err_trace",
            RuntimeFn::Fs => "dovy_rt_fs",
            RuntimeFn::FsStatus => "dovy_rt_fs_status",
            RuntimeFn::ContextGet => "dovy_rt_context_get",
            RuntimeFn::ContextSwap => "dovy_rt_context_swap",
            RuntimeFn::FiberScopeGet => "dovy_rt_fiber_scope_get",
            RuntimeFn::FiberScopeSwap => "dovy_rt_fiber_scope_swap",
            RuntimeFn::HandOver => "dovy_rt_hand_over",
            RuntimeFn::IsA => "dovy_rt_is_a",
            RuntimeFn::OnceBegin => "dovy_rt_once_begin",
            RuntimeFn::OnceDone => "dovy_rt_once_done",
            RuntimeFn::OnceFail => "dovy_rt_once_fail",
            RuntimeFn::OnceFailed => "dovy_rt_once_failed",
            RuntimeFn::OnceFailure => "dovy_rt_once_failure",
            RuntimeFn::OnceValue => "dovy_rt_once_value",
            RuntimeFn::LiveGlobal => "dovy_rt_live_global",
            RuntimeFn::LiveType => "dovy_rt_live_type",
            RuntimeFn::LiveCast => "dovy_rt_live_cast",
            RuntimeFn::LiveCastOf => "dovy_rt_live_cast_of",
            RuntimeFn::CloseFailed => "dovy_rt_close_failed",
            RuntimeFn::Suppress => "dovy_rt_suppress",
            RuntimeFn::Poll => "dovy_rt_preempt_poll",
            RuntimeFn::EffectNew => "dovy_rt_effect_new",
            RuntimeFn::MainEnd => "dovy_rt_main_end",
            RuntimeFn::UseCycles => "dovy_rt_use_cycles",
            RuntimeFn::AtomicLoad => "dovy_rt_atomic_load",
            RuntimeFn::AtomicStore => "dovy_rt_atomic_store",
            RuntimeFn::AtomicSwap => "dovy_rt_atomic_swap",
            RuntimeFn::AtomicCas => "dovy_rt_atomic_cas",
            RuntimeFn::AtomicAdd => "dovy_rt_atomic_add",
            RuntimeFn::WordOf => "dovy_rt_word_of",
            RuntimeFn::WordRef => "dovy_rt_word_ref",
            RuntimeFn::WordRelease => "dovy_rt_word_release",
            RuntimeFn::WordRetire => "dovy_rt_word_retire",
            RuntimeFn::EpochEnter => "dovy_rt_epoch_enter",
            RuntimeFn::EpochLeave => "dovy_rt_epoch_leave",
            RuntimeFn::Stripe => "dovy_rt_stripe",
            RuntimeFn::Cover => "dovy_rt_cover",
        }
    }

    /// The parameter types and the result type.
    pub fn signature(self) -> (&'static [MTy], Option<MTy>) {
        use MTy::*;
        match self {
            RuntimeFn::Print => (&[Ptr], None),
            RuntimeFn::Concat | RuntimeFn::ConcatGrow => (&[Ptr, Ptr, Ptr], None),
            RuntimeFn::Concat3 => (&[Ptr, Ptr, Ptr, Ptr], None),
            RuntimeFn::Concat4 | RuntimeFn::ConcatGrow4 => (&[Ptr, Ptr, Ptr, Ptr, Ptr], None),
            RuntimeFn::FmtI64 | RuntimeFn::FmtU64 | RuntimeFn::FmtHex => (&[Ptr, I64], None),
            RuntimeFn::FmtI64In | RuntimeFn::FmtU64In => (&[Ptr, I64, Ptr], None),
            RuntimeFn::FfiCall | RuntimeFn::FromC => (&[Ptr, Ptr], None),
            RuntimeFn::FfiRecorded => (&[Ptr, Ptr, I64, I64], None),
            RuntimeFn::ToC => (&[Ptr], Some(Ptr)),
            RuntimeFn::CMark => (&[], Some(I64)),
            RuntimeFn::BufferHold => (&[Ptr], Some(Ptr)),
            RuntimeFn::BufferRelease => (&[Ptr], None),
            RuntimeFn::DedicatedEnter => (&[], Some(I8)),
            RuntimeFn::DedicatedLeave => (&[], None),
            RuntimeFn::SimEnter => (&[I64, I64], Some(I8)),
            RuntimeFn::SimLeave => (&[], None),
            RuntimeFn::ClockGroup => (&[I64, I64], Some(I64)),
            RuntimeFn::CRelease => (&[I64], None),
            RuntimeFn::CallbackEnter => (&[], Some(I8)),
            RuntimeFn::CallbackLeave => (&[], None),
            RuntimeFn::RunForeign => (&[Ptr, Ptr], None),
            RuntimeFn::CallbackFailed => (&[Ptr], None),
            RuntimeFn::FmtF64 => (&[Ptr, F64], None),
            RuntimeFn::FmtF32 => (&[Ptr, F32], None),
            RuntimeFn::FmtF16 | RuntimeFn::FmtBf16 => (&[Ptr, I16], None),
            RuntimeFn::F16ToF32 | RuntimeFn::Bf16ToF32 => (&[I16], Some(F32)),
            RuntimeFn::F32ToF16 | RuntimeFn::F32ToBf16 => (&[F32], Some(I16)),
            RuntimeFn::F64ToF16 | RuntimeFn::F64ToBf16 => (&[F64], Some(I16)),
            RuntimeFn::FmtBool => (&[Ptr, I8], None),
            RuntimeFn::FmtChar => (&[Ptr, I32], None),
            RuntimeFn::StrEq => (&[Ptr, Ptr], Some(I8)),
            RuntimeFn::StrCmp => (&[Ptr, Ptr], Some(I32)),
            RuntimeFn::StrCount => (&[Ptr], Some(I64)),
            RuntimeFn::StrSlice => (&[Ptr, Ptr, I64, I64], None),
            RuntimeFn::StrFind => (&[Ptr, Ptr, I64], Some(I64)),
            RuntimeFn::StrToFloat => (&[Ptr], Some(F64)),
            RuntimeFn::StrFromBytes => (&[Ptr, Ptr, I64], None),
            RuntimeFn::StrAsciiState => (&[Ptr, I64], Some(I64)),
            RuntimeFn::StrAsciiCase => (&[Ptr, Ptr, I64], None),
            RuntimeFn::SortStrs => (&[Ptr], None),
            RuntimeFn::CompareBytes => (&[Ptr, Ptr], Some(I64)),
            RuntimeFn::AppendBytes => (&[Ptr, Ptr, I64, I64], None),
            RuntimeFn::AppendText => (&[Ptr, Ptr, I64, I64], None),
            RuntimeFn::AppendInt => (&[Ptr, I64], None),
            RuntimeFn::TakeText => (&[Ptr, Ptr], None),
            RuntimeFn::AppendWords => (&[Ptr, Ptr, I64, I64], None),
            RuntimeFn::ReadBytes => (&[Ptr, I64, I64], Some(I64)),
            RuntimeFn::AddBytes => (&[Ptr, I64, I64], None),
            RuntimeFn::Crc32c => (&[Ptr, I64], Some(I64)),
            RuntimeFn::OrderStrs => (&[Ptr, Ptr], None),
            RuntimeFn::StrCuts => (&[Ptr, Ptr], Some(I64)),
            RuntimeFn::StrHasAt => (&[Ptr, Ptr, I64], Some(I64)),
            RuntimeFn::StrJoin => (&[Ptr, Ptr, Ptr], None),
            RuntimeFn::SplitInto => (&[Ptr, Ptr, Ptr], Some(I64)),
            RuntimeFn::Rehash => (&[Ptr, Ptr], None),
            RuntimeFn::CopyBytes => (&[Ptr, Ptr, I64], None),
            RuntimeFn::TurnBytes => (&[Ptr, I64, I64], None),
            RuntimeFn::QuoteBytes => (&[Ptr, Ptr, I64], Some(I64)),
            RuntimeFn::IntBytes => (&[Ptr, I64], Some(I64)),
            RuntimeFn::Alloc => (&[Ptr, Ptr], Some(Ptr)),
            RuntimeFn::RemF64 => (&[F64, F64], Some(F64)),
            RuntimeFn::RemF32 => (&[F32, F32], Some(F32)),
            RuntimeFn::Retain | RuntimeFn::Release | RuntimeFn::RetainStr | RuntimeFn::ReleaseStr => (&[Ptr], None),
            RuntimeFn::RetainDyn | RuntimeFn::ReleaseDyn => (&[Ptr, Ptr], None),
            RuntimeFn::ListReserve => (&[Ptr, Ptr, Ptr, Ptr, Ptr], None),
            RuntimeFn::HashMix => (&[I64, I64], Some(I64)),
            RuntimeFn::Prefetch => (&[Ptr], None),
            RuntimeFn::HashStr => (&[Ptr], Some(I64)),
            RuntimeFn::HashF64 => (&[F64], Some(I64)),
            RuntimeFn::HashSeed => (&[], Some(I64)),
            RuntimeFn::HashFinish => (&[I64], Some(I64)),
            RuntimeFn::WeakRetain | RuntimeFn::WeakRelease => (&[Ptr], None),
            RuntimeFn::ReleaseInto => (&[Ptr, Ptr], None),
            RuntimeFn::ReleaseExact => (&[Ptr, Ptr, I64, Ptr, I64], None),
            RuntimeFn::FreeEarly => (&[Ptr, I64, I64], None),
            RuntimeFn::WeakLoad | RuntimeFn::WeakPeek => (&[Ptr], Some(Ptr)),
            RuntimeFn::Identity => (&[Ptr], Some(I64)),
            RuntimeFn::FiberStart => (&[Ptr, Ptr, Ptr], Some(Ptr)),
            RuntimeFn::TaskWait => (&[Ptr, Ptr], None),
            RuntimeFn::TaskFailed => (&[Ptr], None),
            RuntimeFn::CatchEnter => (&[], Some(I64)),
            RuntimeFn::TasksFailing => (&[I64], Some(I64)),
            RuntimeFn::CatchLeave | RuntimeFn::Shield => (&[I64], None),
            RuntimeFn::FiberWait | RuntimeFn::FiberJoin => (&[Ptr], None),
            RuntimeFn::Sleep => (&[I64], None),
            RuntimeFn::MonitorEnter | RuntimeFn::MonitorExit | RuntimeFn::ShortEnter | RuntimeFn::ShortExit => {
                (&[Ptr], None)
            }
            RuntimeFn::MonitorWait | RuntimeFn::MonitorRewait => (&[Ptr, I64], None),
            RuntimeFn::MonitorEnterPair | RuntimeFn::MonitorEnterOrder | RuntimeFn::MonitorExitPair => {
                (&[Ptr, Ptr], None)
            }
            RuntimeFn::Rethrow | RuntimeFn::TaskDropFailure | RuntimeFn::CloseFailed => (&[Ptr], None),
            RuntimeFn::Suppress => (&[Ptr, Ptr], None),
            RuntimeFn::TaskFailure => (&[Ptr], Some(Ptr)),
            RuntimeFn::FailureText => (&[Ptr, I32, Ptr], None),
            RuntimeFn::CheckCancelled
            | RuntimeFn::Poll
            | RuntimeFn::UseCycles
            | RuntimeFn::EffectNew
            | RuntimeFn::MainEnd => (&[], None),
            RuntimeFn::AtomicLoad => (&[I64, I64], Some(I64)),
            RuntimeFn::AtomicStore => (&[I64, I64, I64], None),
            RuntimeFn::AtomicSwap | RuntimeFn::AtomicAdd => (&[I64, I64, I64], Some(I64)),
            RuntimeFn::AtomicCas => (&[I64, I64, I64, I64], Some(I64)),
            RuntimeFn::WordOf => (&[Ptr], Some(I64)),
            RuntimeFn::WordRef => (&[I64], Some(Ptr)),
            RuntimeFn::WordRelease | RuntimeFn::WordRetire | RuntimeFn::Cover => (&[I64], None),
            RuntimeFn::EpochEnter | RuntimeFn::EpochLeave => (&[], None),
            RuntimeFn::Stripe => (&[], Some(I64)),
            RuntimeFn::TaskCancel => (&[Ptr, Ptr], None),
            RuntimeFn::TimeoutArm => (&[I64], Some(I64)),
            RuntimeFn::TimeoutDisarm => (&[I64], None),
            RuntimeFn::TimeoutFire => (&[I64], None),
            RuntimeFn::IsTimeout => (&[Ptr, I64], Some(I8)),
            RuntimeFn::Now | RuntimeFn::WallNow | RuntimeFn::CpuNow => (&[], Some(I64)),
            RuntimeFn::ReadLine => (&[Ptr], Some(I8)),
            RuntimeFn::ArgCount => (&[], Some(I64)),
            RuntimeFn::ArgAt => (&[Ptr, I64], None),
            RuntimeFn::SetExitStatus => (&[I64], None),
            RuntimeFn::PrintError => (&[Ptr], None),
            RuntimeFn::ErrStart | RuntimeFn::ErrPass | RuntimeFn::ErrTrace => (&[Ptr], None),
            RuntimeFn::Fs => (&[Ptr, I64, Ptr, Ptr], None),
            RuntimeFn::FsStatus => (&[], Some(I64)),
            RuntimeFn::ContextGet => (&[], Some(Ptr)),
            RuntimeFn::ContextSwap => (&[Ptr], Some(Ptr)),
            RuntimeFn::FiberScopeGet => (&[], Some(Ptr)),
            RuntimeFn::FiberScopeSwap => (&[Ptr], Some(Ptr)),
            RuntimeFn::HandOver => (&[Ptr], None),
            RuntimeFn::IsA => (&[Ptr, Ptr], Some(I8)),
            RuntimeFn::OnceBegin => (&[Ptr, Ptr], Some(I8)),
            RuntimeFn::OnceDone | RuntimeFn::OnceFail => (&[Ptr, Ptr], None),
            RuntimeFn::OnceFailed => (&[Ptr], Some(I8)),
            RuntimeFn::OnceFailure | RuntimeFn::OnceValue | RuntimeFn::LiveGlobal => (&[Ptr], Some(Ptr)),
            RuntimeFn::LiveType => (&[Ptr, Ptr], None),
            RuntimeFn::LiveCast => (&[Ptr, Ptr, Ptr], None),
            RuntimeFn::LiveCastOf => (&[Ptr, Ptr], Some(Ptr)),
        }
    }

    /// Whether it may raise a failure: `Rethrow`, and the functions that
    /// park, which fail when the fiber is cancelled (chapter 11.4). Code
    /// calls the `_value` entry of a parking function, which gives the
    /// failure or null; `Rethrow` is a jump to the handler or a return.
    pub fn raises(self) -> bool {
        matches!(
            self,
            RuntimeFn::Rethrow
                | RuntimeFn::Sleep
                | RuntimeFn::FiberWait
                | RuntimeFn::TaskWait
                | RuntimeFn::MonitorWait
                | RuntimeFn::MonitorRewait
                | RuntimeFn::CheckCancelled
        )
    }
}

/// A linker symbol for a Dovy function: `_DV`, then each component of the
/// package path and the name, each preceded by its length in bytes. The
/// `@` of an annotation's name is written `$A`: linkers read what follows
/// an `@` in a symbol as a version of it.
pub fn mangle(package: &[&str], name: &str) -> String {
    let mut out = String::from("_DV");
    for part in package.iter().copied().chain(name.split('.')) {
        let part = part.replace('@', "$A");
        out.push_str(&part.len().to_string());
        out.push_str(&part);
    }
    out
}

// ------------------------------------------------------------------ display

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.base {
            Base::Local(l) => write!(f, "_{}", l.0)?,
            Base::Deref(l) => write!(f, "*_{}", l.0)?,
        }
        if self.offset != 0 {
            write!(f, "+{}", self.offset)?;
        }
        write!(f, ":{:?}", self.ty)
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Copy(p) => write!(f, "{p}"),
            Operand::Addr(p) => write!(f, "&{p}"),
            Operand::Const(Const::Int(v, t)) => write!(f, "{v}{t:?}"),
            Operand::Const(Const::F32(v)) => write!(f, "{v}f32"),
            Operand::Const(Const::F64(v)) => write!(f, "{v}f64"),
            Operand::Const(Const::Data(d)) => write!(f, "&d{}", d.0),
            Operand::Const(Const::DataAt(d, o)) => write!(f, "&d{}+{o}", d.0),
            Operand::Const(Const::VTable(v)) => write!(f, "&vtable{}", v.0),
            Operand::Const(Const::FuncAddr(id)) => write!(f, "&f{}", id.0),
            Operand::Const(Const::ForeignAddr(id)) => write!(f, "&c{}", id.0),
            Operand::Const(Const::TypeInfo(id)) => write!(f, "&typeinfo{}", id.0),
            Operand::Const(Const::Global(g)) => write!(f, "&global{g}"),
        }
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.data.iter().enumerate() {
            writeln!(f, "data d{i} = {:?}", String::from_utf8_lossy(d))?;
        }
        for (i, l) in self.layouts.iter().enumerate() {
            write!(f, "layout {i} {} size {} align {}", l.name, l.size, l.align)?;
            for r in &l.refs {
                write!(f, " [{:?}@{}", r.kind, r.offset)?;
                for g in &r.guards {
                    match g.test {
                        GuardTest::Eq(k) => write!(f, " if {}:{:?}=={k}", g.offset, g.ty)?,
                        GuardTest::NonZero => write!(f, " if {}:{:?}!=0", g.offset, g.ty)?,
                    }
                }
                write!(f, "]")?;
            }
            writeln!(f)?;
        }
        for (i, func) in self.functions.iter().enumerate() {
            let entry = if self.entry == Some(FuncId(i as u32)) { " (entry)" } else { "" };
            let params: Vec<String> = func.params.iter().map(|p| format!("_{}", p.0)).collect();
            writeln!(f, "fn f{i} {}({}) -> {:?} [{}]{entry} {{", func.name, params.join(", "), func.ret, func.symbol)?;
            for (l, ty) in func.locals.iter().enumerate() {
                writeln!(f, "  let _{l}: {ty:?}")?;
            }
            for (b, block) in func.blocks.iter().enumerate() {
                writeln!(f, "  b{b}:")?;
                for s in &block.stmts {
                    if let Some(h) = s.unwind {
                        write!(f, "    [unwind b{}]", h.0)?;
                    }
                    match &s.kind {
                        Stmt::Assign(p, rv) => {
                            let rv = match rv {
                                Rvalue::Use(o) => o.to_string(),
                                Rvalue::Bin(op, n, a, b, _) => format!("{op:?}.{n:?}({a}, {b})"),
                                Rvalue::Un(op, n, a, _) => format!("{op:?}.{n:?}({a})"),
                                Rvalue::Offset(a, b, k) => format!("offset({a}, {b} * {k})"),
                                Rvalue::Splat(a) => format!("splat({a})"),
                                Rvalue::Fma(n, a, b, c) => format!("fma.{n:?}({a}, {b}, {c})"),
                                Rvalue::Select(n, a, b, c) => format!("select.{n:?}({a}, {b}, {c})"),
                                Rvalue::Cast { from, to, value, .. } => format!("cast {from:?} -> {to:?} ({value})"),
                            };
                            writeln!(f, "    {p} = {rv}")?;
                        }
                        Stmt::Copy { dst, src } => writeln!(f, "    copy {dst} <- {src}")?,
                        Stmt::Call { dest, callee, args } => {
                            let callee = match callee {
                                Callee::Func(id) => format!("f{}", id.0),
                                Callee::Runtime(rt) => rt.symbol().to_string(),
                                Callee::Indirect(p) => format!("*{p}"),
                                Callee::IndirectC(p) => format!("c *{p}"),
                                Callee::Foreign(id) => format!("c f{}", id.0),
                                Callee::ForeignPtr(id, p) => format!("c *{p} as f{}", id.0),
                            };
                            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                            match dest {
                                Some(d) => writeln!(f, "    {d} = call {callee}({})", args.join(", "))?,
                                None => writeln!(f, "    call {callee}({})", args.join(", "))?,
                            }
                        }
                    }
                }
                if let Some(h) = block.unwind {
                    write!(f, "    [unwind b{}]", h.0)?;
                }
                match &block.term {
                    Terminator::Goto(t) => writeln!(f, "    goto b{}", t.0)?,
                    Terminator::Branch { cond, then, els } => writeln!(f, "    if {cond} b{} else b{}", then.0, els.0)?,
                    Terminator::Return => writeln!(f, "    return")?,
                    Terminator::Fail { message, .. } => writeln!(f, "    fail {message}")?,
                    Terminator::Trap { kind, .. } => writeln!(f, "    trap {kind:?}")?,
                    Terminator::Unreachable => writeln!(f, "    unreachable")?,
                }
            }
            writeln!(f, "}}")?;
        }
        Ok(())
    }
}

impl Program {
    /// The program as bytes, to keep on disk (the script worker's cache,
    /// 31.10); read back with `from_bytes` by the same build of `dovy`.
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).unwrap_or_default()
    }

    /// A program written by `to_bytes`, or None when the bytes are not one.
    pub fn from_bytes(bytes: &[u8]) -> Option<Program> {
        postcard::from_bytes(bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mangling() {
        assert_eq!(super::mangle(&["hello"], "main"), "_DV5hello4main");
        assert_eq!(super::mangle(&["a", "bc"], "θ"), "_DV1a2bc2θ");
        assert_eq!(super::mangle(&["app"], "Point.scale"), "_DV3app5Point5scale");
        assert_eq!(super::mangle(&["app"], "@Export.name$7"), "_DV3app8$AExport6name$7");
    }
}
