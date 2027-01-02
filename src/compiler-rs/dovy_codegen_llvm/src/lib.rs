// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The release backend (chapter 21.8): MIR to an optimized object file
//! through LLVM.
//!
//! The backend writes LLVM IR as text and hands it to the LLVM toolchain
//! (`clang`), which optimizes it and writes assembly; the backend adds the
//! table the runtime reads for stack traces ([`asm`]) and assembles the
//! result. It needs no LLVM library linked into `dovy`, only the toolchain,
//! which the bundled toolchain of chapter 23.4 will provide; until then
//! `clang` 15 or later on the `PATH`, or the one `DOVY_CLANG` names.
//!
//! It keeps every decision MIR made: the same checks with the same
//! messages, the same reference counts, layouts and evaluation order.
//! Only how failures travel differs from the Cranelift backend, which
//! unwinds: here a Dovy function gives its failure as a second result (a
//! null pointer when it succeeded), and each call checks it and goes to
//! the handler MIR names, or gives the failure to its own caller. LLVM
//! sees every path, so it optimizes across them, and a failure costs a
//! test and a branch the processor predicts.
//!
//! Calling convention between Dovy functions: scalars are passed as
//! values; an aggregate argument as the address of the caller's copy,
//! which the callee copies on entry; an aggregate result is written
//! through a hidden first parameter. The result is `{ ptr, T }` for a
//! scalar result and `ptr` (the failure) otherwise: the failure comes
//! first, in the first result register, so that a call through a function
//! value whose result is not used, which MIR types as giving nothing,
//! still finds it there. Functions the runtime
//! or C calls use the C convention.

mod asm;
mod dot;
mod dwarf;
mod explain;
mod lent;
mod profile;
mod residue;
mod sampled;
mod wasm;
mod wide;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use dovy_codegen::{Backend, Capabilities, ENTRY_SYMBOL, Error, Options, PREEMPT_SYMBOL, Triple, cabi};
use dovy_mir::{
    Abi, Base, BinOp, BlockId, Callee, Const, DbgTy, Function, LayoutId, Loc, MTy, Num, Operand, PROVED, Place,
    Program, RuntimeFn, Rvalue, Site, Stmt, Terminator, TrapKind, UnOp,
};

pub use asm::{DotFeatures, cpu_features, cpu_flag, dot_features, find_clang};
pub use profile::merge_profiles;
pub use sampled::{Mapped, Recording, map};

/// The release backend.
pub struct Llvm;

impl Backend for Llvm {
    fn name(&self) -> &'static str {
        "LLVM"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            architectures: vec![
                "x86_64",
                "aarch64",
                "wasm32",
                "thumbv6m",
                "thumbv7m",
                "thumbv7em",
                "thumbv8m.main",
                "riscv32imac",
                "riscv32imc",
            ],
            optimizes: true,
        }
    }

    fn compile(&self, program: &Program, options: &Options) -> Result<Vec<u8>, Error> {
        let triple = match &options.target {
            Some(t) => t.clone(),
            None => Triple::host(),
        };
        self.check_target(&triple)?;
        let ir = emit_ir_with(program, &triple, options)?;
        asm::build(program, &ir, &triple, options)
    }
}

/// The most MIR statements of a function that the other parts of a split
/// build copy for their inliners; LLVM's own threshold is near this size.
const COPY_LIMIT: usize = 80;

/// The runtime's four hash keys (chapter 28.3): the start of every hash,
/// the two of its last step, and the key of string hashes.
const HASH_KEYS: &str = "dovy_rt_hash_keys";

/// The LLVM IR of a program, as text.
pub fn emit_ir(program: &Program, triple: &Triple) -> Result<String, Error> {
    emit_ir_with(program, triple, &Options::new("module"))
}

/// The LLVM IR of a program, or of the part of it `options` asks for in a
/// mixed build, as text.
pub fn emit_ir_with(program: &Program, triple: &Triple, options: &Options) -> Result<String, Error> {
    if program.ptr_bytes != 8 {
        return Err(Error("the LLVM backend generates code for 64-bit targets only for now".into()));
    }
    let mut m = Module::new(program, triple, options);
    m.globals();
    for index in dovy_mir::reach::layout(program) {
        let func = &program.functions[index];
        if m.twice(func, index) {
            FnGen::run(&mut m, func, index as u32, Form::Base)?;
            FnGen::run(&mut m, func, index as u32, Form::Wide)?;
        } else {
            FnGen::run(&mut m, func, index as u32, Form::Only)?;
            if m.unfolds(func, index as u32) {
                FnGen::run(&mut m, func, index as u32, Form::Again)?;
            }
        }
    }
    if options.primary() {
        m.entry_points();
    }
    let ir = m.finish(triple);
    Ok(if is_wasm(triple) || is_board(triple) { wasm::rewrite(&ir) } else { ir })
}

/// Whether the target is WebAssembly with 32-bit addresses (`wasm.rs`).
fn is_wasm(triple: &Triple) -> bool {
    triple.architecture == target_lexicon::Architecture::Wasm32
}

/// Whether the target is a microcontroller (chapter 23.8), whose addresses
/// have 32 bits as WebAssembly's do.
fn is_board(triple: &Triple) -> bool {
    matches!(triple.architecture, target_lexicon::Architecture::Arm(_) | target_lexicon::Architecture::Riscv32(_))
}

// ------------------------------------------------------------------ types

/// The LLVM type of a scalar or a vector; an aggregate is held by its
/// address.
fn ty(t: MTy) -> &'static str {
    match t {
        MTy::Vec(lane, n) => vec_ty(lane, n),
        MTy::I8 => "i8",
        MTy::I16 => "i16",
        MTy::I32 => "i32",
        MTy::I64 => "i64",
        MTy::F32 => "float",
        MTy::F64 => "double",
        MTy::Ptr | MTy::Agg(_) => "ptr",
    }
}

/// The LLVM comparison `op` makes on `num`, scalar or vector: the first
/// words of its instruction.
fn comparison(op: BinOp, num: Num) -> &'static str {
    let which = match op {
        BinOp::Eq => 0,
        BinOp::Ne => 1,
        BinOp::Lt => 2,
        BinOp::Le => 3,
        BinOp::Gt => 4,
        BinOp::Ge => 5,
        other => panic!("{other:?} is not a comparison"),
    };
    let names = match num {
        Num::Float { .. } => ["fcmp oeq", "fcmp une", "fcmp olt", "fcmp ole", "fcmp ogt", "fcmp oge"],
        Num::Int { signed: true, .. } => ["icmp eq", "icmp ne", "icmp slt", "icmp sle", "icmp sgt", "icmp sge"],
        Num::Int { .. } => ["icmp eq", "icmp ne", "icmp ult", "icmp ule", "icmp ugt", "icmp uge"],
        Num::Half { .. } => unreachable!("halves are written out in lowering"),
    };
    names[which]
}

/// `<n x lane>`, made once per kind of vector.
fn vec_ty(lane: dovy_mir::Lane, n: u8) -> &'static str {
    use std::sync::Mutex;
    static MADE: Mutex<Vec<(dovy_mir::Lane, u8, &'static str)>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, t)) = made.iter().find(|(l, k, _)| *l == lane && *k == n) {
        return t;
    }
    let t: &'static str = Box::leak(format!("<{n} x {}>", ty(lane.mty())).into_boxed_str());
    made.push((lane, n, t));
    t
}

fn is_float(t: &str) -> bool {
    t == "float" || t == "double"
}

fn int_bits(t: &str) -> Option<u32> {
    t.strip_prefix('i').and_then(|b| b.parse().ok())
}

/// A symbol as LLVM IR spells it, quoted so that any byte is allowed.
fn sym(s: &str) -> String {
    let mut out = String::from("@\"");
    for b in s.bytes() {
        if b == b'"' || b == b'\\' || !(0x20..0x7f).contains(&b) {
            let _ = write!(out, "\\{b:02X}");
        } else {
            out.push(b as char);
        }
    }
    out.push('"');
    out
}

/// Bytes as an LLVM string constant.
fn bytes_const(bytes: &[u8]) -> String {
    let mut out = String::from("c\"");
    for &b in bytes {
        if b == b'"' || b == b'\\' || !(0x20..0x7f).contains(&b) {
            let _ = write!(out, "\\{b:02X}");
        } else {
            out.push(b as char);
        }
    }
    out.push('"');
    out
}

/// Text for metadata strings.
fn md_string(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        if b == b'"' || b == b'\\' || !(0x20..0x7f).contains(&b) {
            let _ = write!(out, "\\{b:02X}");
        } else {
            out.push(b as char);
        }
    }
    out.push('"');
    out
}

/// The aggregates a function is given by address and reads where the caller
/// has them, without a copy of its own: it writes nothing but its own
/// locals, and never those, and calls nothing that could change the
/// caller's. So reading one element of an `Array` reads only that.
fn read_in_place(func: &Function) -> Vec<dovy_mir::LocalId> {
    let mut kept: Vec<dovy_mir::LocalId> =
        func.params.iter().copied().filter(|p| func.locals[p.0 as usize].is_agg()).collect();
    if func.abi != Abi::Dovy || kept.is_empty() {
        return Vec::new();
    }
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => match dst.base {
                Base::Local(l) => kept.retain(|k| *k != l),
                Base::Deref(_) => return Vec::new(),
            },
            Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), .. } => {}
            Stmt::Call { .. } => return Vec::new(),
        }
    }
    kept
}

/// The bytes of the largest result that is stored two words at a time
/// (`FnGen::give`).
const GIVEN_WHOLE: u32 = 64;

/// The attributes of a call that a Dovy function makes to `symbol` of the C
/// math library: its result depends on its arguments alone. LLVM may
/// compute what is exact by itself, and leaves the others to the library,
/// so that every build gives the same digits.
fn math_call(symbol: &str) -> &'static str {
    const EXACT: [&str; 6] = ["floor", "ceil", "round", "trunc", "fabs", "fma"];
    if EXACT.contains(&symbol) || symbol.strip_suffix('f').is_some_and(|s| EXACT.contains(&s)) {
        " #12"
    } else {
        " #13"
    }
}

/// A float constant: LLVM takes the bits of the `double` holding it.
fn float_const(v: f64) -> String {
    format!("0x{:016X}", v.to_bits())
}

/// The result type of a Dovy function.
fn dovy_ret(ret: Option<MTy>) -> String {
    match ret {
        Some(t) if !t.is_agg() => format!("{{ ptr, {} }}", ty(t)),
        _ => "ptr".to_string(),
    }
}

/// A result type with the extension attribute of a narrow integer, which
/// comes before the type.
fn ret_ext(t: &str, signed: bool) -> String {
    match ext(t, signed) {
        "" => t.to_string(),
        a => format!("{} {t}", a.trim()),
    }
}

/// The result type of a function that is called, not defined, here: no
/// promise that a narrow integer comes back widened. Apple's convention
/// makes one, but Arm's (Linux and Windows) leaves the rest of the register
/// as it is, and the other compiler's code need not clear it.
fn without_ext(ret: &str) -> &str {
    ret.strip_prefix("signext ").or_else(|| ret.strip_prefix("zeroext ")).unwrap_or(ret)
}

/// The extension attribute of a narrow integer the C convention widens.
fn ext(t: &str, signed: bool) -> &'static str {
    match int_bits(t) {
        Some(b) if b < 32 => {
            if signed {
                " signext"
            } else {
                " zeroext"
            }
        }
        _ => "",
    }
}

// ----------------------------------------------------------------- module

/// The access tags of the parts of a list (`Module::list_tags`).
#[derive(Clone, Copy, Default)]
struct ListTags {
    slot: usize,
    count: usize,
    len: usize,
    room: usize,
    number: usize,
}

struct Module<'p> {
    program: &'p Program,
    arch: cabi::Arch,
    darwin: bool,
    /// A release for a microcontroller, whose size comes first.
    small: bool,
    /// x86-64 Linux, where generated code reads the thread's pool of small
    /// blocks from its thread-local slot (`dovy_rt_pool_slot`).
    pool_slot: bool,
    /// The target and `--cpu`, and what they have for dot products of
    /// bytes, asked of clang when a program first needs it.
    triple: Triple,
    cpu: Option<String>,
    dot: Option<asm::DotFeatures>,
    /// Declarations of external functions and data, by symbol.
    decls: BTreeMap<String, String>,
    /// Definitions of data.
    data: String,
    /// Definitions of functions.
    code: String,
    /// Metadata nodes; node `i` is `!i`.
    meta: Vec<String>,
    /// The compile unit, and the file of each source file.
    unit: usize,
    files: Vec<usize>,
    /// The file of positions in no source file.
    no_file: usize,
    /// The subroutine type every subprogram shares.
    sub_ty: usize,
    /// Locations, by subprogram, line and column.
    locs: HashMap<(usize, u32, u32), usize>,
    /// The scope of the code of a function that is written in another
    /// file than the function, or that a sample profile tells apart, by
    /// (subprogram, file, discriminator).
    file_scopes: HashMap<(usize, u32, u32), usize>,
    /// Whether the build follows a recording of the CPU profiler.
    sampled: bool,
    /// Branch weights for a path taken almost never.
    unlikely: usize,
    /// Branch weights for a fast path almost always taken.
    likely: usize,
    /// Access tags of class fields for alias analysis: a `let` field and a
    /// `var` field are never the same memory (MIR `Function::fields`).
    fixed_field: usize,
    var_field: usize,
    /// The types under them, and the tags of scalar fields by `let` or
    /// `var`, offset and type: fields at different offsets, or of
    /// different types, are never the same memory (`Function::field_at`).
    field_types: (usize, usize),
    field_tags: HashMap<(bool, u32, &'static str), usize>,
    /// The range of a list's count: `!{i64 0, i64 2^56}`.
    count_range: usize,
    /// The range of a text's length: `!{i64 0, i64 2^63}`.
    length_range: usize,
    /// Access tags of lists: the variable that holds one, the reference
    /// count, the length and the room of its block, and its elements that
    /// are numbers are never the same memory, so that a loop that adds to
    /// a list keeps the first ones in registers.
    list_tags: ListTags,
    /// In a mixed build: which functions this part holds, and whether it is
    /// the first part, which defines the shared data.
    part: Option<(Vec<bool>, bool)>,
    /// Whether to copy small functions of other parts for the inliner
    /// (a release build split across cores).
    copy_small: bool,
    /// The parameters read where the caller has them ([`lent::params`]).
    lent: Vec<Vec<bool>>,
    /// The lambdas and functions the program makes values of, by the types
    /// of what they take, their captures first, and of what they give.
    values: HashMap<Signature, Vec<dovy_mir::FuncId>>,
}

/// What a function takes and gives.
type Signature = (Vec<MTy>, Option<MTy>);

/// The functions `program` makes values of, by signature: what a call
/// through a function value can reach, but for those that other code made.
fn function_values(program: &Program) -> HashMap<Signature, Vec<dovy_mir::FuncId>> {
    let mut out: HashMap<Signature, Vec<dovy_mir::FuncId>> = HashMap::new();
    for s in program.functions.iter().flat_map(|f| &f.blocks).flat_map(|b| &b.stmts) {
        let Stmt::Assign(_, Rvalue::Use(Operand::Const(Const::FuncAddr(id)))) = &s.kind else { continue };
        let f = program.function(*id);
        if f.abi != Abi::Dovy {
            continue;
        }
        let takes = f.params.iter().map(|p| f.locals[p.0 as usize]).collect();
        let same = out.entry((takes, f.ret)).or_default();
        if !same.contains(id) {
            same.push(*id);
        }
    }
    out
}

/// The thread's pool of small blocks, read from its thread-local slot on
/// x86-64 Linux. Assembly, as in the runtime, marked `sideeffect` so that
/// the read is never merged with an earlier one nor moved out of a loop:
/// without it LLVM takes assembly with no memory operand for a pure
/// function, and a fiber may have moved to another thread since, after a
/// call that parked it, and would push and pop on that thread's lists.
const POOL_SLOT: &str = "call ptr asm sideeffect \"movq dovy_rt_pool_slot@GOTTPOFF(%rip), $0\\0Amovq %fs:($0), $0\", \"=r,~{dirflag},~{fpsr},~{flags}\"()";

/// The runtime's flag that the program has one thread (`SOLO`), a byte.
const SOLO_SYMBOL: &str = "dovy_rt_solo";

impl<'p> Module<'p> {
    /// The function that allocates a block of a size class: the runtime's,
    /// or where the thread's pool is at hand a pop from its free list, then
    /// the next block of the class's current page, which calls the runtime
    /// when that page is full. The pool is the runtime's `pool::Pool`: 17
    /// list heads, then the 17 next blocks of the pages, then their ends,
    /// then the blocks handed out and freed per class, which the runtime's
    /// counters read (chapter 20.10).
    fn pool_alloc(&mut self) -> &'static str {
        if !self.pool_slot {
            return "@\"dovy_rt_alloc_class\"";
        }
        let name = "@\"dovy.pool.alloc\"";
        self.declare(
            name,
            format!(
                "define internal ptr {name}(i64 %class) #3 {{\n\
                 entry:\n\
                 \x20 %h = {POOL_SLOT}\n\
                 \x20 %none = icmp eq ptr %h, null\n\
                 \x20 br i1 %none, label %slow, label %list\n\
                 list:\n\
                 \x20 %slot = getelementptr inbounds ptr, ptr %h, i64 %class\n\
                 \x20 %head = load ptr, ptr %slot, align 8\n\
                 \x20 %empty = icmp eq ptr %head, null\n\
                 \x20 br i1 %empty, label %page, label %pop\n\
                 pop:\n\
                 \x20 %next = load ptr, ptr %head, align 8\n\
                 \x20 store ptr %next, ptr %slot, align 8\n\
                 \x20 %pi = add i64 %class, 51\n\
                 \x20 %pc = getelementptr inbounds i64, ptr %h, i64 %pi\n\
                 \x20 %pn = load i64, ptr %pc, align 8\n\
                 \x20 %pn1 = add i64 %pn, 1\n\
                 \x20 store i64 %pn1, ptr %pc, align 8\n\
                 \x20 ret ptr %head\n\
                 page:\n\
                 \x20 %ni = add i64 %class, 17\n\
                 \x20 %ei = add i64 %class, 34\n\
                 \x20 %np = getelementptr inbounds ptr, ptr %h, i64 %ni\n\
                 \x20 %ep = getelementptr inbounds ptr, ptr %h, i64 %ei\n\
                 \x20 %fresh = load ptr, ptr %np, align 8\n\
                 \x20 %end = load ptr, ptr %ep, align 8\n\
                 \x20 %room = icmp ult ptr %fresh, %end\n\
                 \x20 br i1 %room, label %bump, label %slow\n\
                 bump:\n\
                 \x20 %bytes = shl i64 %class, 4\n\
                 \x20 %after = getelementptr inbounds i8, ptr %fresh, i64 %bytes\n\
                 \x20 store ptr %after, ptr %np, align 8\n\
                 \x20 %bi = add i64 %class, 51\n\
                 \x20 %bc = getelementptr inbounds i64, ptr %h, i64 %bi\n\
                 \x20 %bn = load i64, ptr %bc, align 8\n\
                 \x20 %bn1 = add i64 %bn, 1\n\
                 \x20 store i64 %bn1, ptr %bc, align 8\n\
                 \x20 ret ptr %fresh\n\
                 slow:\n\
                 \x20 %p = call ptr @\"dovy_rt_alloc_class\"(i64 %class)\n\
                 \x20 ret ptr %p\n}}"
            ),
        );
        name
    }

    /// `dovy_rt_read_bytes` and `dovy_rt_add_bytes`, inline: a number of a
    /// size known where it is read or written is one load or one store, its
    /// bytes swapped for the big-endian ones. Any other size calls the
    /// runtime.
    fn number_bytes(&mut self, rt: RuntimeFn) -> &'static str {
        for t in ["i16", "i32", "i64"] {
            let swap = format!("@llvm.bswap.{t}");
            self.declare(&swap, format!("declare {t} {swap}({t})"));
        }
        let read = rt == RuntimeFn::ReadBytes;
        let name = if read { "@\"dovy.bytes.read\"" } else { "@\"dovy.bytes.add\"" };
        let line = if read {
            format!(
                "define internal i64 {name}(ptr %b, i64 %at, i64 %size) #3 {{\n\
                 entry:\n\
                 \x20 %q = getelementptr i8, ptr %b, i64 32\n\
                 \x20 %p = getelementptr i8, ptr %q, i64 %at\n\
                 \x20 switch i64 %size, label %any [\n\
                 \x20   i64 1, label %one\n\
                 \x20   i64 2, label %little2\n\
                 \x20   i64 -2, label %big2\n\
                 \x20   i64 4, label %little4\n\
                 \x20   i64 -4, label %big4\n\
                 \x20   i64 8, label %little8\n\
                 \x20   i64 -8, label %big8\n\
                 \x20 ]\n\
                 one:\n\
                 \x20 %v1 = load i8, ptr %p, align 1\n\
                 \x20 %w1 = zext i8 %v1 to i64\n\
                 \x20 ret i64 %w1\n\
                 little2:\n\
                 \x20 %little2.v = load i16, ptr %p, align 1\n\
                 \x20 %little2.w = zext i16 %little2.v to i64\n\
                 \x20 ret i64 %little2.w\n\
                 big2:\n\
                 \x20 %big2.v = load i16, ptr %p, align 1\n\
                 \x20 %big2.s = call i16 @llvm.bswap.i16(i16 %big2.v)\n\
                 \x20 %big2.w = zext i16 %big2.s to i64\n\
                 \x20 ret i64 %big2.w\n\
                 little4:\n\
                 \x20 %little4.v = load i32, ptr %p, align 1\n\
                 \x20 %little4.w = zext i32 %little4.v to i64\n\
                 \x20 ret i64 %little4.w\n\
                 big4:\n\
                 \x20 %big4.v = load i32, ptr %p, align 1\n\
                 \x20 %big4.s = call i32 @llvm.bswap.i32(i32 %big4.v)\n\
                 \x20 %big4.w = zext i32 %big4.s to i64\n\
                 \x20 ret i64 %big4.w\n\
                 little8:\n\
                 \x20 %little8.v = load i64, ptr %p, align 1\n\
                 \x20 ret i64 %little8.v\n\
                 big8:\n\
                 \x20 %big8.v = load i64, ptr %p, align 1\n\
                 \x20 %big8.s = call i64 @llvm.bswap.i64(i64 %big8.v)\n\
                 \x20 ret i64 %big8.s\n\
                 any:\n\
                 \x20 %r = call i64 @\"dovy_rt_read_bytes\"(ptr %b, i64 %at, i64 %size)\n\
                 \x20 ret i64 %r\n\
                 }}"
            )
        } else {
            format!(
                "define internal void {name}(ptr %b, i64 %v, i64 %size) #3 {{\n\
                 entry:\n\
                 \x20 %c = getelementptr i8, ptr %b, i64 16\n\
                 \x20 %n = load i64, ptr %c, align 8\n\
                 \x20 %q = getelementptr i8, ptr %b, i64 32\n\
                 \x20 %p = getelementptr i8, ptr %q, i64 %n\n\
                 \x20 switch i64 %size, label %any [\n\
                 \x20   i64 2, label %little2\n\
                 \x20   i64 -2, label %big2\n\
                 \x20   i64 4, label %little4\n\
                 \x20   i64 -4, label %big4\n\
                 \x20   i64 8, label %little8\n\
                 \x20   i64 -8, label %big8\n\
                 \x20 ]\n\
                 little2:\n\
                 \x20 %little2.t = trunc i64 %v to i16\n\
                 \x20 store i16 %little2.t, ptr %p, align 1\n\
                 \x20 %little2.n = add i64 %n, 2\n\
                 \x20 store i64 %little2.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 big2:\n\
                 \x20 %big2.t = trunc i64 %v to i16\n\
                 \x20 %big2.s = call i16 @llvm.bswap.i16(i16 %big2.t)\n\
                 \x20 store i16 %big2.s, ptr %p, align 1\n\
                 \x20 %big2.n = add i64 %n, 2\n\
                 \x20 store i64 %big2.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 little4:\n\
                 \x20 %little4.t = trunc i64 %v to i32\n\
                 \x20 store i32 %little4.t, ptr %p, align 1\n\
                 \x20 %little4.n = add i64 %n, 4\n\
                 \x20 store i64 %little4.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 big4:\n\
                 \x20 %big4.t = trunc i64 %v to i32\n\
                 \x20 %big4.s = call i32 @llvm.bswap.i32(i32 %big4.t)\n\
                 \x20 store i32 %big4.s, ptr %p, align 1\n\
                 \x20 %big4.n = add i64 %n, 4\n\
                 \x20 store i64 %big4.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 little8:\n\
                 \x20 store i64 %v, ptr %p, align 1\n\
                 \x20 %little8.n = add i64 %n, 8\n\
                 \x20 store i64 %little8.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 big8:\n\
                 \x20 %big8.s = call i64 @llvm.bswap.i64(i64 %v)\n\
                 \x20 store i64 %big8.s, ptr %p, align 1\n\
                 \x20 %big8.n = add i64 %n, 8\n\
                 \x20 store i64 %big8.n, ptr %c, align 8\n\
                 \x20 ret void\n\
                 any:\n\
                 \x20 call void @\"dovy_rt_add_bytes\"(ptr %b, i64 %v, i64 %size)\n\
                 \x20 ret void\n\
                 }}"
            )
        };
        self.declare(name, line);
        name
    }

    fn new(program: &'p Program, triple: &Triple, options: &Options) -> Module<'p> {
        let mut m = Module {
            program,
            arch: dovy_codegen::c_arch(triple),
            darwin: triple.operating_system.is_like_darwin(),
            small: is_board(triple) && options.opt == dovy_codegen::OptLevel::Release,
            // Not Android: its programs are shared libraries, where the
            // executable's static TLS block is not theirs.
            pool_slot: triple.operating_system == target_lexicon::OperatingSystem::Linux
                && triple.environment != target_lexicon::Environment::Android
                && triple.architecture == target_lexicon::Architecture::X86_64,
            triple: triple.clone(),
            cpu: options.cpu.clone(),
            dot: None,
            decls: BTreeMap::new(),
            data: String::new(),
            code: String::new(),
            meta: Vec::new(),
            unit: 0,
            files: Vec::new(),
            no_file: 0,
            sub_ty: 0,
            locs: HashMap::new(),
            file_scopes: HashMap::new(),
            sampled: matches!(options.profile, dovy_codegen::Profile::Samples { .. }),
            unlikely: 0,
            likely: 0,
            fixed_field: 0,
            var_field: 0,
            field_types: (0, 0),
            field_tags: HashMap::new(),
            count_range: 0,
            length_range: 0,
            list_tags: ListTags::default(),
            part: options.part.as_ref().map(|p| (p.functions.clone(), p.index == 0)),
            copy_small: options.part.as_ref().is_some_and(|p| p.all_release),
            // Another backend's functions copy what they are given.
            lent: match &options.part {
                Some(p) if !p.all_release => vec![Vec::new(); program.functions.len()],
                _ => lent::params(program),
            },
            values: function_values(program),
        };
        m.no_file = m.md("!DIFile(filename: \"<generated>\", directory: \"\")".into());
        for f in &program.files {
            let path = if f.path.is_empty() { &f.display } else { &f.path };
            let id = m.md(format!("!DIFile(filename: {}, directory: \"\")", md_string(path)));
            m.files.push(id);
        }
        let first = m.files.first().copied().unwrap_or(m.no_file);
        m.unit = m.md(format!(
            "distinct !DICompileUnit(language: DW_LANG_C99, file: !{first}, producer: \"dovy\", isOptimized: true, runtimeVersion: 0, emissionKind: LineTablesOnly, nameTableKind: None)"
        ));
        m.sub_ty = m.md("!DISubroutineType(types: !{})".into());
        m.unlikely = m.md("!{!\"branch_weights\", i32 1, i32 2000}".into());
        m.likely = m.md("!{!\"branch_weights\", i32 2000, i32 1}".into());
        let root = m.md("!{!\"dovy fields\"}".into());
        let fixed = m.md(format!("!{{!\"let field\", !{root}, i64 0}}"));
        let var = m.md(format!("!{{!\"var field\", !{root}, i64 0}}"));
        m.fixed_field = m.md(format!("!{{!{fixed}, !{fixed}, i64 0}}"));
        m.var_field = m.md(format!("!{{!{var}, !{var}, i64 0}}"));
        m.field_types = (fixed, var);
        m.count_range = m.md("!{i64 0, i64 72057594037927936}".into());
        m.length_range = m.md("!{i64 0, i64 -9223372036854775808}".into());
        let lists = m.md("!{!\"dovy lists\"}".into());
        let mut tag = |what: &str| {
            let node = m.md(format!("!{{!\"list {what}\", !{lists}, i64 0}}"));
            m.md(format!("!{{!{node}, !{node}, i64 0}}"))
        };
        m.list_tags = ListTags {
            slot: tag("slot"),
            count: tag("count"),
            len: tag("length"),
            room: tag("room"),
            number: tag("number"),
        };
        m
    }

    fn md(&mut self, text: String) -> usize {
        self.meta.push(text);
        self.meta.len() - 1
    }

    fn file_md(&self, file: u32) -> usize {
        self.files.get(file as usize).copied().unwrap_or(self.no_file)
    }

    fn subprogram(&mut self, func: &Function) -> usize {
        let file = self.file_md(func.loc.file);
        let line = func.loc.line;
        self.md(format!(
            "distinct !DISubprogram(name: {}, linkageName: {}, scope: !{file}, file: !{file}, line: {line}, type: !{}, scopeLine: {line}, spFlags: DISPFlagDefinition | DISPFlagOptimized, unit: !{})",
            md_string(&func.name),
            md_string(&func.symbol),
            self.sub_ty,
            self.unit
        ))
    }

    /// The scope of code of the subprogram `sp` that is written in `file`,
    /// another file than the subprogram's: what an annotation's `quote`
    /// generates beside a type of another file (13.9). And that of code a
    /// sample profile tells apart from the rest of its line by `apart`
    /// ([`sampled`]), which DWARF writes as its double.
    fn file_scope(&mut self, sp: usize, file: u32, apart: u32) -> usize {
        if let Some(id) = self.file_scopes.get(&(sp, file, apart)) {
            return *id;
        }
        let id = self.md(format!(
            "!DILexicalBlockFile(scope: !{sp}, file: !{}, discriminator: {})",
            self.file_md(file),
            apart * 2
        ));
        self.file_scopes.insert((sp, file, apart), id);
        id
    }

    fn loc(&mut self, sp: usize, line: u32, col: u32) -> usize {
        // LLVM keeps columns in 16 bits: a column past that (a long line of
        // data) is given as the last one it holds.
        let col = col.min(u32::from(u16::MAX));
        if let Some(id) = self.locs.get(&(sp, line, col)) {
            return *id;
        }
        let id = self.md(format!("!DILocation(line: {line}, column: {col}, scope: !{sp})"));
        self.locs.insert((sp, line, col), id);
        id
    }

    fn declare(&mut self, symbol: &str, line: String) {
        self.decls.entry(symbol.to_string()).or_insert(line);
    }

    /// The inline fast path of `Retain` and `Release`, defined in the
    /// module on first use; `None` for every other runtime function.
    ///
    /// A block that only its own thread uses (no `ATOMIC` bit), that is
    /// not immortal, not being collected (no color, not buffered) and
    /// still alive has its count changed in place. So does a release that
    /// is not the last, of a type that cannot be part of a cycle (its type
    /// information has no `CYCLIC` flag), which would otherwise make it a
    /// candidate for the collector. Everything else calls the runtime,
    /// which decides the same way (chapter 10.4).
    ///
    /// A release for a microcontroller calls the runtime for every one: the
    /// fast path takes 60 bytes of the flash at each place, and has to call
    /// functions there for the 64-bit count.
    fn counting(&mut self, rt: RuntimeFn) -> Option<&'static str> {
        self.counting_as(rt, false)
    }

    /// [`Module::counting`], and with `own` the helper of a place that
    /// seldom counts a block other threads may hold: without the test of
    /// the runtime's flag ([`Module::solo`]), whose code in a loop over
    /// objects costs more than the call it saves there.
    fn counting_as(&mut self, rt: RuntimeFn, own: bool) -> Option<&'static str> {
        if self.small {
            return None;
        }
        // A trait type's value: its block starts the table's offset before
        // its data, and is counted as any block is.
        if matches!(rt, RuntimeFn::RetainDyn | RuntimeFn::ReleaseDyn) {
            let retain = rt == RuntimeFn::RetainDyn;
            let plain = if retain { RuntimeFn::Retain } else { RuntimeFn::Release };
            self.runtime(plain.symbol(), &["ptr"], None, false);
            let inner = self.counting(plain)?;
            let name = if retain { "@\"dovy.rc.retain_dyn\"" } else { "@\"dovy.rc.release_dyn\"" };
            self.declare(
                name,
                format!(
                    "define internal void {name}(ptr %data, ptr %table) #3 {{\n\
                     entry:\n\
                     \x20 %none = icmp eq ptr %table, null\n\
                     \x20 br i1 %none, label %done, label %go\n\
                     done:\n\
                     \x20 ret void\n\
                     go:\n\
                     \x20 %op = getelementptr i8, ptr %table, i64 8\n\
                     \x20 %off = load i64, ptr %op, align 8\n\
                     \x20 %neg = sub i64 0, %off\n\
                     \x20 %p = getelementptr i8, ptr %data, i64 %neg\n\
                     \x20 call void {inner}(ptr %p)\n\
                     \x20 ret void\n}}"
                ),
            );
            return Some(name);
        }
        // The memory of a block whose drop function was called by another
        // one, before its fields are released.
        if rt == RuntimeFn::FreeEarly {
            self.runtime("dovy_rt_free_class", &["ptr", "i64"], None, false);
            let name = "@\"dovy.rc.free_early\"";
            let push = self.push_dead();
            self.declare(
                name,
                format!(
                    "define internal void {name}(ptr %p, i64 %depth, i64 %class) #3 {{\n\
                     entry:\n\
                     \x20 %top = icmp eq i64 %depth, 0\n\
                     \x20 br i1 %top, label %done, label %free\n\
                     done:\n\
                     \x20 ret void\n\
                     free:\n\
                     {push}\
                     \x20 call void @\"dovy_rt_free_class\"(ptr %p, i64 %class)\n\
                     \x20 ret void\n}}"
                ),
            );
            return Some(name);
        }
        // A string: its block starts 16 bytes before its bytes, and it has
        // none when it is empty (null) or kept in the word itself (the low
        // bit set). Its block is counted as any block is, here, where each
        // count of a string was a call.
        if matches!(rt, RuntimeFn::RetainStr | RuntimeFn::ReleaseStr) {
            let retain = rt == RuntimeFn::RetainStr;
            let plain = if retain { RuntimeFn::Retain } else { RuntimeFn::Release };
            self.runtime(plain.symbol(), &["ptr"], None, false);
            let inner = self.counting(plain)?;
            let name = if retain { "@\"dovy.rc.retain_str\"" } else { "@\"dovy.rc.release_str\"" };
            self.declare(
                name,
                format!(
                    "define internal void {name}(ptr %bytes) #3 {{\n\
                     entry:\n\
                     \x20 %a = ptrtoint ptr %bytes to i64\n\
                     \x20 %low = and i64 %a, 1\n\
                     \x20 %kept = icmp ne i64 %low, 0\n\
                     \x20 %empty = icmp eq ptr %bytes, null\n\
                     \x20 %none = or i1 %kept, %empty\n\
                     \x20 br i1 %none, label %done, label %go\n\
                     done:\n\
                     \x20 ret void\n\
                     go:\n\
                     \x20 %p = getelementptr i8, ptr %bytes, i64 -16\n\
                     \x20 call void {inner}(ptr %p)\n\
                     \x20 ret void\n}}"
                ),
            );
            return Some(name);
        }
        // A field's instance of a class known exactly, released by a drop
        // function: with one plain reference and nothing else in its count
        // word, it dies here. Its fields are released by its class's own
        // drop function, called directly, and its memory is freed. Past a
        // depth, or with any other count, it is released as any block is,
        // so a long chain never deepens the stack.
        if rt == RuntimeFn::ReleaseExact {
            self.runtime("dovy_rt_release_into", &["ptr", "ptr"], None, false);
            self.runtime("dovy_rt_free_dead", &["ptr"], None, false);
            self.runtime("dovy_rt_free_class", &["ptr", "i64"], None, false);
            let inner = self.counting(RuntimeFn::ReleaseInto)?;
            let name = "@\"dovy.rc.release_exact\"";
            let push = self.push_dead();
            self.declare(
                name,
                format!(
                    "define internal void {name}(ptr %p, ptr %list, i64 %depth, ptr %drop, i64 %class) #3 {{\n\
                     entry:\n\
                     \x20 %null = icmp eq ptr %p, null\n\
                     \x20 br i1 %null, label %done, label %load\n\
                     done:\n\
                     \x20 ret void\n\
                     load:\n\
                     \x20 %c = load i64, ptr %p, align 8\n\
                     \x20 %lst = icmp eq i64 %class, 4294967296\n\
                     \x20 %m = and i64 %c, -4035225266123964417\n\
                     \x20 %own = select i1 %lst, i64 %m, i64 %c\n\
                     \x20 %one = icmp eq i64 %own, 1\n\
                     \x20 %shallow = icmp ult i64 %depth, 48\n\
                     \x20 %ok = and i1 %one, %shallow\n\
                     \x20 br i1 %ok, label %direct, label %generic\n\
                     direct:\n\
                     \x20 %none = icmp eq ptr %drop, null\n\
                     \x20 br i1 %none, label %free, label %fields\n\
                     fields:\n\
                     \x20 %d = add i64 %depth, 1\n\
                     \x20 call void %drop(ptr %p, ptr %list, i64 %d)\n\
                     \x20 %gone = icmp slt i64 %class, 0\n\
                     \x20 br i1 %gone, label %done, label %free\n\
                     free:\n\
                     \x20 %low = and i64 %class, 4294967295\n\
                     \x20 %sized = icmp ne i64 %low, 0\n\
                     \x20 br i1 %sized, label %pooled, label %any\n\
                     pooled:\n\
                     {push}\
                     \x20 call void @\"dovy_rt_free_class\"(ptr %p, i64 %class)\n\
                     \x20 ret void\n\
                     any:\n\
                     \x20 call void @\"dovy_rt_free_dead\"(ptr %p)\n\
                     \x20 ret void\n\
                     generic:\n\
                     \x20 call void {inner}(ptr %p, ptr %list)\n\
                     \x20 ret void\n}}"
                ),
            );
            return Some(name);
        }
        let (name, body) = match rt {
            RuntimeFn::Retain => (
                if own { "@\"dovy.rc.retain_own\"" } else { "@\"dovy.rc.retain\"" },
                // Neither IMMORTAL nor ATOMIC; the colour goes, as the block
                // is in use again.
                "  %c = load atomic i64, ptr %p monotonic, align 8\n\
                 \x20 %hi = and i64 %c, -8646911284551352320\n\
                 \x20 %s = and i64 %c, 4294967295\n\
                 \x20 %plain = icmp eq i64 %hi, 0\n\
                 \x20 %alive = icmp ne i64 %s, 0\n\
                 \x20 %ok = and i1 %plain, %alive\n\
                 \x20 br i1 %ok, label %fast, label %RETAIN_SHARED, !prof !LIKELY\n\
                 fast:\n\
                 \x20 %b = and i64 %c, -3458764513820540929\n\
                 \x20 %n = add i64 %b, 1\n\
                 \x20 store atomic i64 %n, ptr %p monotonic, align 8\n\
                 \x20 ret void\n\
                 slow:\n\
                 \x20 call void @\"dovy_rt_retain\"(ptr %p)\n\
                 \x20 ret void\n",
            ),
            // A block that can be in a cycle waits for the collector from its
            // first release on (BUFFERED, 8 in `hi`): in use again or already
            // a candidate (14), it only has to be made one.
            RuntimeFn::Release | RuntimeFn::ReleaseInto => (
                match (rt == RuntimeFn::Release, own) {
                    (true, false) => "@\"dovy.rc.release\"",
                    (true, true) => "@\"dovy.rc.release_own\"",
                    (false, false) => "@\"dovy.rc.release_into\"",
                    (false, true) => "@\"dovy.rc.release_into_own\"",
                },
                "  %c = load atomic i64, ptr %p monotonic, align 8\n\
                 \x20 %hi = lshr i64 %c, 59\n\
                 \x20 %s = and i64 %c, 4294967295\n\
                 \x20 %more = icmp ugt i64 %s, 1\n\
                 \x20 br i1 %more, label %kept, label %slow, !prof !LIKELY\n\
                 kept:\n\
                 \x20 switch i64 %hi, label %slow [\n\
                 \x20   i64 0, label %info\n\
                 \x20   i64 8, label %waits\n\
                 \x20   i64 14, label %waits\n\
                 RELEASE_SHARED\x20 ]\n\
                 waits:\n\
                 \x20 %w = sub i64 %c, 1\n\
                 \x20 %cand = or i64 %w, 3458764513820540928\n\
                 \x20 store atomic i64 %cand, ptr %p monotonic, align 8\n\
                 \x20 ret void\n\
                 info:\n\
                 \x20 %ip = getelementptr i8, ptr %p, i64 8\n\
                 \x20 %i = load ptr, ptr %ip, align 8\n\
                 \x20 %none = icmp eq ptr %i, null\n\
                 \x20 br i1 %none, label %fast, label %flags\n\
                 flags:\n\
                 \x20 %fp = getelementptr i8, ptr %i, i64 16\n\
                 \x20 %f = load i64, ptr %fp, align 8\n\
                 \x20 %cyc = and i64 %f, 1\n\
                 \x20 %acyclic = icmp eq i64 %cyc, 0\n\
                 \x20 br i1 %acyclic, label %fast, label %slow, !prof !LIKELY\n\
                 fast:\n\
                 \x20 %n = sub i64 %c, 1\n\
                 \x20 store atomic i64 %n, ptr %p monotonic, align 8\n\
                 \x20 ret void\n\
                 slow:\n\
                 \x20 SLOW\n\
                 \x20 ret void\n",
            ),
            _ => return None,
        };
        let (params, slow) = if rt == RuntimeFn::ReleaseInto {
            ("ptr %p, ptr %list", "call void @\"dovy_rt_release_into\"(ptr %p, ptr %list)")
        } else {
            ("ptr %p", "call void @\"dovy_rt_release\"(ptr %p)")
        };
        let body =
            if own { body.replace("RETAIN_SHARED", "slow").replace("RELEASE_SHARED", "") } else { self.solo(body) };
        let body = body.replace("!LIKELY", &format!("!{}", self.likely)).replace("SLOW", slow);
        self.declare(
            name,
            format!(
                "define internal void {name}({params}) #3 {{\n\
                 entry:\n\
                 \x20 %null = icmp eq ptr %p, null\n\
                 \x20 br i1 %null, label %done, label %load\n\
                 done:\n\
                 \x20 ret void\n\
                 load:\n{body}}}"
            ),
        );
        Some(name)
    }

    /// Where the thread's pool is at hand: the dead block `%p` of the size
    /// class `%class` put back on its free list, and the function left. What
    /// follows is for a thread that has none.
    fn push_dead(&self) -> String {
        if !self.pool_slot || dovy_codegen::recorded_build() {
            return String::new();
        }
        format!(
            "  %h = {POOL_SLOT}\n\
             \x20 %noh = icmp eq ptr %h, null\n\
             \x20 br i1 %noh, label %call, label %push\n\
             push:\n\
             \x20 %slot = getelementptr inbounds ptr, ptr %h, i64 %class\n\
             \x20 %head = load ptr, ptr %slot, align 8\n\
             \x20 store ptr %head, ptr %p, align 8\n\
             \x20 store ptr %p, ptr %slot, align 8\n\
             \x20 %fi = add i64 %class, 68\n\
             \x20 %fc = getelementptr inbounds i64, ptr %h, i64 %fi\n\
             \x20 %fn = load i64, ptr %fc, align 8\n\
             \x20 %fn1 = add i64 %fn, 1\n\
             \x20 store i64 %fn1, ptr %fc, align 8\n\
             \x20 ret void\n\
             call:\n"
        )
    }

    /// `AppendText` with the list's block given and taken back: a list
    /// variable whose own address goes nowhere stays in a register. A text
    /// held in its own word (2.3), which most of what a program puts
    /// between two numbers is, is one store when the list has room for it:
    /// the bytes after its last go where nothing is yet. The runtime gets
    /// a copy of the text's two words, so that one whose own address goes
    /// nowhere, such as one written in the program, stays in registers.
    fn appending(&mut self, rt: RuntimeFn) -> Option<&'static str> {
        if rt != RuntimeFn::AppendText || dovy_codegen::recorded_build() {
            return None;
        }
        self.runtime("dovy_rt_append_text_to", &["ptr", "ptr", "i64", "i64"], Some("ptr"), false);
        let name = "@\"dovy.list.append_text\"";
        let ListTags { slot, count, len, room, .. } = self.list_tags;
        // STRONG | WEAK | IMMORTAL | BUFFERED of the runtime's count word.
        let mask: i64 = -4035225266123964417;
        self.declare(
            name,
            format!(
                "define internal void {name}(ptr %slot, ptr %s, i64 %from, i64 %until) #3 {{\n\
                 entry:\n\
                 \x20 %own = alloca [16 x i8], align 8\n\
                 \x20 %word = load i64, ptr %s, align 8\n\
                 \x20 %sp = getelementptr i8, ptr %s, i64 8\n\
                 \x20 %size = load i64, ptr %sp, align 8\n\
                 \x20 %old = load ptr, ptr %slot, align 8, !tbaa !{slot}\n\
                 \x20 %null = icmp eq ptr %old, null\n\
                 \x20 br i1 %null, label %slow, label %short\n\
                 short:\n\
                 \x20 %low = and i64 %word, 1\n\
                 \x20 %inline = icmp ne i64 %low, 0\n\
                 \x20 br i1 %inline, label %head, label %slow\n\
                 head:\n\
                 \x20 %c = load atomic i64, ptr %old monotonic, align 8, !tbaa !{count}\n\
                 \x20 %m = and i64 %c, {mask}\n\
                 \x20 %unique = icmp eq i64 %m, 1\n\
                 \x20 %lp = getelementptr i8, ptr %old, i64 16\n\
                 \x20 %len = load i64, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 %cp = getelementptr i8, ptr %old, i64 24\n\
                 \x20 %cap = load i64, ptr %cp, align 8, !tbaa !{room}\n\
                 \x20 %free = sub i64 %cap, %len\n\
                 \x20 %room = icmp uge i64 %free, 8\n\
                 \x20 %n = sub i64 %until, %from\n\
                 \x20 %part = icmp ult i64 %n, 8\n\
                 \x20 %fits = and i1 %room, %part\n\
                 \x20 %ok = and i1 %unique, %fits\n\
                 \x20 br i1 %ok, label %fast, label %slow, !prof !{}\n\
                 fast:\n\
                 \x20 %bytes = lshr i64 %word, 8\n\
                 \x20 %bits = shl i64 %from, 3\n\
                 \x20 %text = lshr i64 %bytes, %bits\n\
                 \x20 %start = getelementptr i8, ptr %old, i64 32\n\
                 \x20 %to = getelementptr i8, ptr %start, i64 %len\n\
                 \x20 store i64 %text, ptr %to, align 1\n\
                 \x20 %now = add i64 %len, %n\n\
                 \x20 store i64 %now, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 ret void\n\
                 slow:\n\
                 \x20 store i64 %word, ptr %own, align 8\n\
                 \x20 %op = getelementptr i8, ptr %own, i64 8\n\
                 \x20 store i64 %size, ptr %op, align 8\n\
                 \x20 %new = call ptr @\"dovy_rt_append_text_to\"(ptr %old, ptr %own, i64 %from, i64 %until)\n\
                 \x20 store ptr %new, ptr %slot, align 8, !tbaa !{slot}\n\
                 \x20 ret void\n\
                 }}",
                self.likely
            ),
        );
        Some(name)
    }

    /// `ReadBytes` and `AddBytes`, where the block is read and written: a
    /// size known here, as nearly every one is, leaves one load or store.
    fn in_bytes(&mut self, rt: RuntimeFn) -> Option<&'static str> {
        if !matches!(rt, RuntimeFn::ReadBytes | RuntimeFn::AddBytes) {
            return None;
        }
        for t in ["i16", "i32", "i64"] {
            let name = format!("@llvm.bswap.{t}");
            self.declare(&name, format!("declare {t} {name}({t})"));
        }
        if rt == RuntimeFn::ReadBytes {
            self.runtime("dovy_rt_read_bytes", &["ptr", "i64", "i64"], Some("i64"), false);
            let name = "@\"dovy.list.read_bytes\"";
            self.declare(
                name,
                format!(
                "define internal i64 {name}(ptr %block, i64 %at, i64 %size) #3 {{\n\
                 entry:\n\
                 \x20 %data = getelementptr i8, ptr %block, i64 32\n\
                 \x20 %p = getelementptr i8, ptr %data, i64 %at\n\
                 \x20 switch i64 %size, label %other [ i64 1, label %one i64 -1, label %one i64 2, label %two i64 -2, label %two.big i64 4, label %four i64 -4, label %four.big i64 8, label %eight i64 -8, label %eight.big ]\n\
                 one:\n\
                 \x20 %v1 = load i8, ptr %p, align 1\n\
                 \x20 %w1 = zext i8 %v1 to i64\n\
                 \x20 ret i64 %w1\n\
                 two:\n\
                 \x20 %v2 = load i16, ptr %p, align 1\n\
                 \x20 %w2 = zext i16 %v2 to i64\n\
                 \x20 ret i64 %w2\n\
                 two.big:\n\
                 \x20 %b2 = load i16, ptr %p, align 1\n\
                 \x20 %s2 = call i16 @llvm.bswap.i16(i16 %b2)\n\
                 \x20 %x2 = zext i16 %s2 to i64\n\
                 \x20 ret i64 %x2\n\
                 four:\n\
                 \x20 %v4 = load i32, ptr %p, align 1\n\
                 \x20 %w4 = zext i32 %v4 to i64\n\
                 \x20 ret i64 %w4\n\
                 four.big:\n\
                 \x20 %b4 = load i32, ptr %p, align 1\n\
                 \x20 %s4 = call i32 @llvm.bswap.i32(i32 %b4)\n\
                 \x20 %x4 = zext i32 %s4 to i64\n\
                 \x20 ret i64 %x4\n\
                 eight:\n\
                 \x20 %v8 = load i64, ptr %p, align 1\n\
                 \x20 ret i64 %v8\n\
                 eight.big:\n\
                 \x20 %b8 = load i64, ptr %p, align 1\n\
                 \x20 %s8 = call i64 @llvm.bswap.i64(i64 %b8)\n\
                 \x20 ret i64 %s8\n\
                 other:\n\
                 \x20 %r = call i64 @\"dovy_rt_read_bytes\"(ptr %block, i64 %at, i64 %size)\n\
                 \x20 ret i64 %r\n\
                 }}"
                ),
            );
            return Some(name);
        }
        self.runtime("dovy_rt_add_bytes", &["ptr", "i64", "i64"], None, false);
        let name = "@\"dovy.list.add_bytes\"";
        let len = self.list_tags.len;
        self.declare(
            name,
            format!(
                "define internal void {name}(ptr %block, i64 %v, i64 %size) #3 {{\n\
                 entry:\n\
                 \x20 %lp = getelementptr i8, ptr %block, i64 16\n\
                 \x20 %n = load i64, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 %data = getelementptr i8, ptr %block, i64 32\n\
                 \x20 %p = getelementptr i8, ptr %data, i64 %n\n\
                 \x20 switch i64 %size, label %other [ i64 1, label %one i64 -1, label %one i64 2, label %two i64 -2, label %two.big i64 4, label %four i64 -4, label %four.big i64 8, label %eight i64 -8, label %eight.big ]\n\
                 one:\n\
                 \x20 %v1 = trunc i64 %v to i8\n\
                 \x20 store i8 %v1, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 two:\n\
                 \x20 %v2 = trunc i64 %v to i16\n\
                 \x20 store i16 %v2, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 two.big:\n\
                 \x20 %b2 = trunc i64 %v to i16\n\
                 \x20 %s2 = call i16 @llvm.bswap.i16(i16 %b2)\n\
                 \x20 store i16 %s2, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 four:\n\
                 \x20 %v4 = trunc i64 %v to i32\n\
                 \x20 store i32 %v4, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 four.big:\n\
                 \x20 %b4 = trunc i64 %v to i32\n\
                 \x20 %s4 = call i32 @llvm.bswap.i32(i32 %b4)\n\
                 \x20 store i32 %s4, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 eight:\n\
                 \x20 store i64 %v, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 eight.big:\n\
                 \x20 %s8 = call i64 @llvm.bswap.i64(i64 %v)\n\
                 \x20 store i64 %s8, ptr %p, align 1\n\
                 \x20 br label %done\n\
                 done:\n\
                 \x20 %k = phi i64 [ 1, %one ], [ 2, %two ], [ 2, %two.big ], [ 4, %four ], [ 4, %four.big ], [ 8, %eight ], [ 8, %eight.big ]\n\
                 \x20 %m = add i64 %n, %k\n\
                 \x20 store i64 %m, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 ret void\n\
                 other:\n\
                 \x20 call void @\"dovy_rt_add_bytes\"(ptr %block, i64 %v, i64 %size)\n\
                 \x20 ret void\n\
                 }}"
            ),
        );
        Some(name)
    }

    /// The counts of a block that fibers on other threads may hold (a
    /// string, a list of shareable elements) change as plain words while
    /// the program has one thread (chapter 10.4). The helpers take such a
    /// block too, after reading the runtime's flag: without it every count
    /// of a list or a string was a call. Of the bits above the counts, such
    /// a block has only the lowest set, and keeps it: a second thread may
    /// start later. The flag is cleared before one does, by a call, and
    /// never set again; it is read as an atomic, so that LLVM reads it at
    /// each count.
    ///
    /// Not in a program built for a recorded run, whose runtime puts what
    /// fibers do to such counts in order, and not on a page or a board,
    /// whose runtime has no such flag.
    fn solo(&mut self, body: &str) -> String {
        if is_wasm(&self.triple) || is_board(&self.triple) || dovy_codegen::recorded_build() {
            return body.replace("RETAIN_SHARED", "slow").replace("RELEASE_SHARED", "");
        }
        self.declare(SOLO_SYMBOL, format!("@{SOLO_SYMBOL} = external global i8"));
        let read = |then: &str| {
            format!(
                "solo:\n\
                 \x20 %sv = load atomic i8, ptr @{SOLO_SYMBOL} monotonic, align 1\n\
                 \x20 %single = icmp ne i8 %sv, 0\n\
                 \x20 br i1 %single, label %{then}, label %slow, !prof !LIKELY\n"
            )
        };
        if body.contains("RETAIN_SHARED") {
            let shared = format!(
                "shared:\n\
                 \x20 %only = icmp eq i64 %hi, 576460752303423488\n\
                 \x20 %both = and i1 %only, %alive\n\
                 \x20 br i1 %both, label %solo, label %slow\n\
                 {}\
                 marked:\n\
                 \x20 %m = add i64 %c, 1\n\
                 \x20 store atomic i64 %m, ptr %p monotonic, align 8\n\
                 \x20 ret void\n",
                read("marked")
            );
            body.replace("RETAIN_SHARED", "shared").replace("slow:\n", &format!("{shared}slow:\n"))
        } else {
            body.replace("RELEASE_SHARED", "    i64 1, label %solo\n")
                .replace("info:\n", &format!("{}info:\n", read("info")))
        }
    }

    /// What `ListReserve` calls when the list is not held by its variable
    /// alone with room enough. A list that has no block, or the empty one
    /// a constant holds, gets its first here, with room for four elements
    /// as the runtime gives it, from the thread's pool where it is at hand.
    /// Anything else is the runtime's. Out of line: the functions that add
    /// to lists stay as short as with the call to the runtime.
    fn growing(&mut self) -> &'static str {
        let name = "@\"dovy.list.grow\"";
        let ListTags { count, len, room, .. } = self.list_tags;
        self.runtime("dovy_rt_alloc_class", &["i64"], Some("ptr"), false);
        let alloc = self.pool_alloc();
        self.declare(
            name,
            format!(
                "define internal void {name}(ptr %own, ptr %size, ptr %extra, ptr %retain, ptr %info) noinline nounwind {{\n\
                 entry:\n\
                 \x20 %old = load ptr, ptr %own, align 8\n\
                 \x20 %null = icmp eq ptr %old, null\n\
                 \x20 br i1 %null, label %make, label %head\n\
                 head:\n\
                 \x20 %c = load atomic i64, ptr %old monotonic, align 8, !tbaa !{count}\n\
                 \x20 %lp = getelementptr i8, ptr %old, i64 16\n\
                 \x20 %len = load i64, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 %imm = icmp slt i64 %c, 0\n\
                 \x20 %bare = icmp eq i64 %len, 0\n\
                 \x20 %first = and i1 %imm, %bare\n\
                 \x20 br i1 %first, label %kind, label %slow\n\
                 kind:\n\
                 \x20 %kp = getelementptr i8, ptr %old, i64 8\n\
                 \x20 %its = load ptr, ptr %kp, align 8\n\
                 \x20 %typed = icmp ne ptr %its, null\n\
                 \x20 %mine = select i1 %typed, ptr %its, ptr %info\n\
                 \x20 br label %make\n\
                 make:\n\
                 \x20 %inf = phi ptr [ %info, %entry ], [ %mine, %kind ]\n\
                 \x20 %sz = ptrtoint ptr %size to i64\n\
                 \x20 %each = and i64 %sz, 9223372036854775807\n\
                 \x20 %want = ptrtoint ptr %extra to i64\n\
                 \x20 %less = add i64 %want, -1\n\
                 \x20 %few = icmp ult i64 %less, 4\n\
                 \x20 %small = icmp ule i64 %each, 56\n\
                 \x20 %here = and i1 %few, %small\n\
                 \x20 br i1 %here, label %fresh, label %slow\n\
                 fresh:\n\
                 \x20 %four = shl i64 %each, 2\n\
                 \x20 %bytes = add i64 %four, 47\n\
                 \x20 %class = lshr i64 %bytes, 4\n\
                 \x20 %blk = call ptr {alloc}(i64 %class)\n\
                 \x20 %sh = lshr i64 %sz, 63\n\
                 \x20 %at = shl i64 %sh, 59\n\
                 \x20 %one = or i64 %at, 1\n\
                 \x20 store i64 %one, ptr %blk, align 8, !tbaa !{count}\n\
                 \x20 %bi = getelementptr i8, ptr %blk, i64 8\n\
                 \x20 store ptr %inf, ptr %bi, align 8\n\
                 \x20 %bl = getelementptr i8, ptr %blk, i64 16\n\
                 \x20 store i64 0, ptr %bl, align 8, !tbaa !{len}\n\
                 \x20 %br = getelementptr i8, ptr %blk, i64 24\n\
                 \x20 store i64 4, ptr %br, align 8, !tbaa !{room}\n\
                 \x20 store ptr %blk, ptr %own, align 8\n\
                 \x20 ret void\n\
                 slow:\n\
                 \x20 call void @\"dovy_rt_list_reserve\"(ptr %own, ptr %size, ptr %extra, ptr %retain, ptr %info)\n\
                 \x20 ret void\n\
                 }}"
            ),
        );
        name
    }

    /// The inline fast path of `ListReserve`, defined in the module on
    /// first use: a list held only by its variable, with room for `extra`
    /// more elements, needs nothing, which is what nearly every `add` in a
    /// loop finds. Anything else calls the runtime, with the address of a
    /// copy of the variable: a list variable whose own address goes nowhere
    /// stays in a register.
    fn reserving(&mut self, rt: RuntimeFn) -> Option<&'static str> {
        // In a program built for a recorded run, whether a list is held by
        // its variable alone may depend on another fiber, and is recorded.
        if rt != RuntimeFn::ListReserve || dovy_codegen::recorded_build() {
            return None;
        }
        let name = "@\"dovy.list.reserve\"";
        let ListTags { slot, count, len, room, .. } = self.list_tags;
        self.declare("@llvm.assume", "declare void @llvm.assume(i1 noundef)".to_string());
        let grow = self.growing();
        // STRONG | WEAK | IMMORTAL | BUFFERED of the runtime's count word.
        let mask: i64 = -4035225266123964417;
        self.declare(
            name,
            format!(
                "define internal void {name}(ptr %slot, ptr %size, ptr %extra, ptr %retain, ptr %info) #3 {{\n\
                 entry:\n\
                 \x20 %own = alloca ptr, align 8\n\
                 \x20 %old = load ptr, ptr %slot, align 8, !tbaa !{slot}\n\
                 \x20 %null = icmp eq ptr %old, null\n\
                 \x20 br i1 %null, label %slow, label %head\n\
                 head:\n\
                 \x20 %c = load atomic i64, ptr %old monotonic, align 8, !tbaa !{count}\n\
                 \x20 %m = and i64 %c, {mask}\n\
                 \x20 %unique = icmp eq i64 %m, 1\n\
                 \x20 %lp = getelementptr i8, ptr %old, i64 16\n\
                 \x20 %len = load i64, ptr %lp, align 8, !tbaa !{len}\n\
                 \x20 %cp = getelementptr i8, ptr %old, i64 24\n\
                 \x20 %cap = load i64, ptr %cp, align 8, !tbaa !{room}\n\
                 \x20 %x = ptrtoint ptr %extra to i64\n\
                 \x20 %need = add nuw i64 %len, %x\n\
                 \x20 %room = icmp ule i64 %need, %cap\n\
                 \x20 %none = icmp eq i64 %x, 0\n\
                 \x20 %fits = or i1 %room, %none\n\
                 \x20 %ok = and i1 %unique, %fits\n\
                 \x20 br i1 %ok, label %done, label %slow, !prof !{}\n\
                 done:\n\
                 \x20 ret void\n\
                 slow:\n\
                 \x20 store ptr %old, ptr %own, align 8\n\
                 \x20 call void {grow}(ptr %own, ptr %size, ptr %extra, ptr %retain, ptr %info)\n\
                 \x20 %new = load ptr, ptr %own, align 8\n\
                 \x20 %there = icmp ne ptr %new, null\n\
                 \x20 %asked = ptrtoint ptr %extra to i64\n\
                 \x20 %nothing = icmp eq i64 %asked, 0\n\
                 \x20 %known = or i1 %there, %nothing\n\
                 \x20 call void @llvm.assume(i1 %known)\n\
                 \x20 store ptr %new, ptr %slot, align 8, !tbaa !{slot}\n\
                 \x20 ret void\n\
                 }}",
                self.likely
            ),
        );
        Some(name)
    }

    /// Declare a runtime function, with the C convention.
    fn runtime(&mut self, symbol: &str, params: &[&str], ret: Option<&str>, cold: bool) {
        let params: Vec<String> = params.iter().map(|t| format!("{t}{}", ext(t, false))).collect();
        let attrs = if cold { " #1" } else { "" };
        let line = format!("declare {} {}({}){attrs}", ret.unwrap_or("void"), sym(symbol), params.join(", "));
        self.declare(symbol, line);
    }

    /// The name of shared data: private to the object in a whole build,
    /// shared by name between the parts of a mixed one.
    fn shared(&self, kind: dovy_codegen::Shared, i: usize) -> String {
        match (&self.part, kind) {
            (None, dovy_codegen::Shared::Global) => format!("@.g{i}"),
            (None, dovy_codegen::Shared::VTable) => format!("@.vt{i}"),
            (None, dovy_codegen::Shared::TypeInfo) => format!("@.ti{i}"),
            (Some(_), _) => sym(&dovy_codegen::shared_symbol(kind, i)),
        }
    }

    /// The parameters that `func` reads where the caller has them.
    fn in_place(&self, func: &Function, index: u32) -> Vec<dovy_mir::LocalId> {
        let read = read_in_place(func);
        if !read.is_empty() {
            return read;
        }
        let lent = func.params.iter().zip(&self.lent[index as usize]).filter(|(_, lent)| **lent).map(|(p, _)| *p);
        let short = |p: &dovy_mir::LocalId| match func.locals[p.0 as usize] {
            MTy::Agg(l) => self.program.layout(l).size <= lent::SHORT && self.program.layout(l).refs.is_empty(),
            _ => false,
        };
        let mut lent: Vec<_> = lent.collect();
        if lent.iter().any(short) {
            let looped = lent::looped(func);
            lent.retain(|p| !short(p) || !looped[p.0 as usize]);
        }
        lent
    }

    /// Whether this object defines the shared data, and with what linkage.
    fn shared_linkage(&self) -> Option<&'static str> {
        match &self.part {
            None => Some("private unnamed_addr"),
            Some((_, true)) => Some("hidden"),
            Some((_, false)) => None,
        }
    }

    /// Whether this part has a copy of another part's function for its
    /// inliner: a small function, or one marked `@Inline`, whose body is
    /// given as `available_externally`, so that splitting a program into
    /// parts loses none of the inlining a whole build does (chapter 21.8).
    /// The part that holds it compiles the code that is called.
    fn copies(&self, func: &Function, index: u32) -> bool {
        let Some((held, _)) = &self.part else { return false };
        if !self.copy_small {
            return false;
        }
        if held[index as usize]
            || func.abi != Abi::Dovy
            || func.idiom.is_some()
            || self.is_export(index as usize).is_some()
        {
            return false;
        }
        match func.inline {
            dovy_mir::Inline::Always => true,
            dovy_mir::Inline::Never | dovy_mir::Inline::Cold => false,
            dovy_mir::Inline::Default | dovy_mir::Inline::Lambda => {
                func.blocks.iter().map(|b| b.stmts.len() + 1).sum::<usize>() <= COPY_LIMIT
            }
        }
    }

    /// Whether the calls `func` makes to itself are compiled in place, once:
    /// each frame then does the work of two levels, and a function such as
    /// one that walks a tree makes a third of the calls. For short functions
    /// with few such calls, whose code stays small.
    fn unfolds(&self, func: &Function, index: u32) -> bool {
        let itself =
            |s: &dovy_mir::Statement| matches!(&s.kind, Stmt::Call { callee: Callee::Func(f), .. } if f.0 == index);
        let calls = func.blocks.iter().flat_map(|b| &b.stmts).filter(|s| itself(s)).count();
        !self.small
            && (1..=UNFOLDED_CALLS).contains(&calls)
            && func.blocks.iter().map(|b| b.stmts.len() + 1).sum::<usize>() <= UNFOLDED_LENGTH
            && func.abi == Abi::Dovy
            && func.inline == dovy_mir::Inline::Default
            && func.idiom.is_none()
            && self.is_export(index as usize).is_none()
            && (self.copies(func, index) || self.part.as_ref().is_none_or(|(fs, _)| fs[index as usize]))
            && !self.twice(func, index as usize)
    }

    /// Whether `func` is compiled twice (see [`wide`]): in a build for any
    /// x86-64 processor, where a loop gains from wider vectors.
    fn twice(&self, func: &Function, index: usize) -> bool {
        self.triple.architecture == target_lexicon::Architecture::X86_64
            && self.cpu.is_none()
            && !self.small
            && func.abi == Abi::Dovy
            && matches!(func.inline, dovy_mir::Inline::Default | dovy_mir::Inline::Lambda)
            && func.idiom.is_none()
            && self.is_export(index).is_none()
            && self.part.as_ref().is_none_or(|(fs, _)| fs[index])
            && wide::worth(func, |f| {
                let f = self.program.function(f);
                if self.dot_wide(f) {
                    wide::Called { vectors: true, ..wide::Called::default() }
                } else if wide::placed(f) {
                    wide::called(f)
                } else {
                    wide::Called::default()
                }
            })
    }

    /// The bytes `dotAccumulate` (27.5) takes at once when `func` is it.
    /// In memory, the lanes are side by side: three parameters and a
    /// result of the same size, four bytes a lane.
    fn dot_bytes(&self, func: &Function) -> Option<u32> {
        if func.idiom != Some(dovy_mir::Idiom::DotAccumulate) || func.abi != Abi::Dovy {
            return None;
        }
        let size = |t: MTy| t.is_agg().then(|| self.program.size_of(t));
        let [acc, a, b] = func.params.as_slice() else { return None };
        let bytes = size(func.locals[acc.0 as usize])?;
        let same = size(func.locals[a.0 as usize]) == Some(bytes)
            && size(func.locals[b.0 as usize]) == Some(bytes)
            && func.ret.and_then(size) == Some(bytes);
        (same && bytes.is_power_of_two() && (4..=256).contains(&bytes)).then_some(bytes)
    }

    /// Whether `func` is `dotAccumulate` with a second form for AVX2, which
    /// the second code of a function compiled twice calls.
    fn dot_wide(&self, func: &Function) -> bool {
        self.triple.architecture == target_lexicon::Architecture::X86_64
            && self.cpu.is_none()
            && !self.small
            && self.dot_bytes(func).is_some_and(|bytes| bytes >= 32)
    }

    fn is_export(&self, index: usize) -> Option<&dovy_mir::Export> {
        self.program.exports.iter().find(|e| e.func.0 as usize == index)
    }

    /// The plan of a function of the C convention that takes or gives a
    /// `@Layout(C)` value; none for one of scalars only.
    fn c_plan_of(&self, func: &Function) -> Result<Option<cabi::Plan>, Error> {
        if func.abi != Abi::C {
            return Ok(None);
        }
        let params: Vec<MTy> = func.params.iter().map(|p| func.locals[p.0 as usize]).collect();
        let plan = cabi::plan(self.arch, self.program, &params, func.ret).map_err(Error)?;
        Ok(plan.has_structs().then_some(plan))
    }

    fn c_plan(&self, c: &dovy_mir::Foreign) -> Result<cabi::Plan, Error> {
        let params: Vec<MTy> = c.params.iter().map(|p| p.0).collect();
        cabi::plan(self.arch, self.program, &params, c.ret.map(|r| r.0)).map_err(Error)
    }

    /// The parameter and result types of a C signature under a plan.
    fn planned(&self, plan: &cabi::Plan, params: &[(MTy, bool)], ret: Option<(MTy, bool)>) -> (Vec<String>, String) {
        let mut out = Vec::new();
        if plan.ret == cabi::Ret::Sret {
            let size = ret.map_or(0, |(t, _)| self.program.size_of(t));
            out.push(format!("ptr sret([{size} x i8]) align 8"));
        }
        for (pass, (t, signed)) in plan.params.iter().zip(params) {
            match pass {
                cabi::Pass::Scalar => out.push(format!("{}{}", ty(*t), ext(ty(*t), *signed))),
                cabi::Pass::Parts { skip, parts } => {
                    out.extend(skip.iter().map(|t| ty(*t).to_string()));
                    out.extend(parts.iter().map(|(_, t)| ty(*t).to_string()));
                }
                cabi::Pass::Stack(size) => out.push(format!("ptr byval([{size} x i8]) align 8")),
                cabi::Pass::Ref => out.push("ptr".into()),
                cabi::Pass::Enum(t, signed) => out.push(format!("{}{}", ty(*t), ext(ty(*t), *signed))),
            }
        }
        let ret = match &plan.ret {
            cabi::Ret::None | cabi::Ret::Sret => "void".to_string(),
            cabi::Ret::Scalar => match ret {
                Some((t, signed)) => ret_ext(ty(t), signed),
                None => "void".to_string(),
            },
            cabi::Ret::Parts(parts) if parts.len() == 1 => ty(parts[0].1).to_string(),
            cabi::Ret::Parts(parts) => {
                let tys: Vec<&str> = parts.iter().map(|(_, t)| ty(*t)).collect();
                format!("{{ {} }}", tys.join(", "))
            }
            cabi::Ret::Enum(t, signed) => ret_ext(ty(*t), *signed),
        };
        (out, ret)
    }

    /// Declare a C function with the parameters C declares for it.
    fn foreign(&mut self, c: &dovy_mir::Foreign) -> Result<(), Error> {
        // The program may export the function itself (15.2): the module has it
        // already, and LLVM takes one line for a name.
        let own = |e: &dovy_mir::Export| self.program.functions[e.func.0 as usize].symbol == c.symbol;
        if self.program.exports.iter().any(own) {
            return Ok(());
        }
        let fixed = match c.variadic {
            Some(n) => dovy_mir::Foreign { params: c.params[..n].to_vec(), variadic: None, ..c.clone() },
            None => c.clone(),
        };
        let plan = self.c_plan(&fixed)?;
        let (params, ret) = self.planned(&plan, &fixed.params, fixed.ret);
        let dots = if c.variadic.is_some() { if params.is_empty() { "..." } else { ", ..." } } else { "" };
        let ret = without_ext(&ret);
        // A register of a chip (23.8), read or written where the program
        // does it: one instruction in place of a call.
        if self.small
            && let Some(name) = c.symbol.strip_prefix("dovy_board_")
            && let Some((bits, writes)) = [("read", false), ("write", true)]
                .into_iter()
                .find_map(|(verb, writes)| Some((name.strip_prefix(verb)?, writes)))
            && let Some(bytes) = bits.parse::<u32>().ok().map(|b| b / 8)
        {
            let symbol = sym(&c.symbol);
            let at = "entry:\n  %p = inttoptr i64 %at to ptr";
            let line = if writes {
                format!(
                    "define internal void {symbol}(i64 %at, i{bits} %v) #3 {{\n{at}\n  \
                     store volatile i{bits} %v, ptr %p, align {bytes}\n  ret void\n}}"
                )
            } else {
                format!(
                    "define internal {ret} {symbol}(i64 %at) #3 {{\n{at}\n  \
                     %v = load volatile i{bits}, ptr %p, align {bytes}\n  ret i{bits} %v\n}}"
                )
            };
            self.declare(&c.symbol, line);
            return Ok(());
        }
        let line = format!("declare {ret} {}({}{dots})", sym(&c.symbol), params.join(", "));
        self.declare(&c.symbol, line);
        Ok(())
    }

    /// Constant data, method tables, type information and `lazy let` cells.
    fn globals(&mut self) {
        use dovy_codegen::Shared;
        let p = self.program;
        let Some(linkage) = self.shared_linkage() else {
            // Another part defines them.
            for (kind, n) in [
                (Shared::Global, p.globals as usize),
                (Shared::VTable, p.vtables.len()),
                (Shared::TypeInfo, p.type_infos.len()),
            ] {
                for i in 0..n {
                    let _ = writeln!(self.data, "{} = external hidden global i8", self.shared(kind, i));
                }
            }
            for (i, bytes) in p.data.iter().enumerate() {
                let contents: &[u8] = if bytes.is_empty() { &[0] } else { bytes };
                let _ = writeln!(
                    self.data,
                    "@.d{i} = private unnamed_addr constant [{} x i8] {}, align 8",
                    contents.len(),
                    bytes_const(contents)
                );
            }
            return;
        };
        let writable = if linkage == "hidden" { "hidden" } else { "internal" };
        for g in 0..p.globals {
            let _ = writeln!(
                self.data,
                "{} = {writable} global [{} x i8] zeroinitializer, align 8",
                self.shared(Shared::Global, g as usize),
                dovy_mir::GLOBAL_BYTES
            );
        }
        for (i, bytes) in p.data.iter().enumerate() {
            let contents: &[u8] = if bytes.is_empty() { &[0] } else { bytes };
            let _ = writeln!(
                self.data,
                "@.d{i} = private unnamed_addr constant [{} x i8] {}, align 8",
                contents.len(),
                bytes_const(contents)
            );
        }
        for (i, vt) in p.vtables.iter().enumerate() {
            let mut fields = vec![format!("i64 {}", vt.type_id as i64), format!("i64 {}", vt.obj_offset)];
            fields.extend(vt.funcs.iter().map(|f| format!("ptr {}", sym(&p.function(*f).symbol))));
            let tys: Vec<&str> = fields.iter().map(|f| f.split(' ').next().unwrap()).collect();
            debug_assert_eq!(dovy_mir::VTABLE_HEADER_WORDS, 2);
            let _ = writeln!(
                self.data,
                "{} = {linkage} constant <{{ {} }}> <{{ {} }}>, align 8",
                self.shared(Shared::VTable, i),
                tys.join(", "),
                fields.join(", ")
            );
        }
        for (i, info) in p.type_infos.iter().enumerate() {
            let f = |x: Option<dovy_mir::FuncId>| match x {
                Some(f) => format!("ptr {}", sym(&p.function(f).symbol)),
                None => "ptr null".into(),
            };
            let mut fields = vec![
                f(info.drop),
                f(info.trace),
                format!("i64 {}", u64::from(info.cyclic) | u64::from(info.shallow) << 1 | u64::from(info.seen) << 2),
                f(info.close),
                match info.parent {
                    Some(t) => format!("ptr {}", self.shared(Shared::TypeInfo, t.0 as usize)),
                    None => "ptr null".into(),
                },
            ];
            for e in &info.methods {
                fields.push(match e {
                    dovy_mir::TableEntry::Func(f) => format!("ptr {}", sym(&p.function(*f).symbol)),
                    dovy_mir::TableEntry::VTable(v) => format!("ptr {}", self.shared(Shared::VTable, v.0 as usize)),
                });
            }
            let tys: Vec<&str> = fields.iter().map(|f| f.split(' ').next().unwrap()).collect();
            let _ = writeln!(
                self.data,
                "{} = {linkage} constant <{{ {} }}> <{{ {} }}>, align 8",
                self.shared(Shared::TypeInfo, i),
                tys.join(", "),
                fields.join(", ")
            );
        }
    }

    /// `dovy_entry`, which the runtime calls to run `fun main`, and the
    /// process's `main`, which calls the runtime's.
    fn entry_points(&mut self) {
        let Some(entry) = self.program.entry else { return };
        let main = self.program.function(entry);
        let ret = dovy_ret(main.ret);
        self.runtime("dovy_rt_uncaught", &["ptr"], None, true);
        // It has debug information too: without it, the code of `main`
        // and of what `main` calls that LLVM inlines into it would lose
        // its lines, and stack traces their frames.
        let file = self.no_file;
        let sp = self.md(format!(
            "distinct !DISubprogram(name: \"{ENTRY_SYMBOL}\", linkageName: \"{ENTRY_SYMBOL}\", scope: !{file}, file: !{file}, line: 0, type: !{}, scopeLine: 0, spFlags: DISPFlagDefinition | DISPFlagOptimized, unit: !{})",
            self.sub_ty, self.unit
        ));
        let at = self.loc(sp, 0, 0);
        let call = if main.ret.is_some_and(|t| !t.is_agg()) {
            format!("  %r = call {ret} {}(), !dbg !{at}\n  %f = extractvalue {ret} %r, 0\n", sym(&main.symbol))
        } else {
            format!("  %f = call ptr {}(), !dbg !{at}\n", sym(&main.symbol))
        };
        let _ = write!(
            self.code,
            "define void {}() #0 !dbg !{sp} {{\n{call}  %failed = icmp ne ptr %f, null\n  br i1 %failed, label %bad, label %ok\nbad:\n  call void @dovy_rt_uncaught(ptr %f)\n  unreachable\nok:\n  ret void\n}}\n\n",
            sym(ENTRY_SYMBOL)
        );
        // A program of Dovy code alone has one thread until the runtime
        // starts another, and says so: its strings and other shareable
        // blocks are then counted without atomic steps (chapter 10.4).
        // Foreign code could start threads the runtime never sees.
        let closed = self.program.foreigns.is_empty() && self.program.exports.is_empty();
        let start = dovy_codegen::runtime_main(closed);
        self.runtime(start, &["i32", "ptr", "ptr"], Some("i32"), false);
        let _ = write!(
            self.code,
            "define i32 @main(i32 %argc, ptr %argv) #0 {{\n  %r = call i32 @{start}(i32 %argc, ptr %argv, ptr {})\n  ret i32 %r\n}}\n\n",
            sym(ENTRY_SYMBOL)
        );
    }

    fn finish(self, triple: &Triple) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "; Generated by dovy from MIR (chapter 21.8)");
        let _ = writeln!(out, "target triple = \"{}\"", llvm_triple(triple));
        out.push('\n');
        out += &self.data;
        out.push('\n');
        let _ = writeln!(out, "@{PREEMPT_SYMBOL} = external global i8");
        for line in self.decls.values() {
            out += line;
            out.push('\n');
        }
        out += "declare ptr @llvm.frameaddress.p0(i32)\n";
        out += "declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)\n";
        out += "declare double @llvm.trunc.f64(double)\n";
        out += "declare float @llvm.fabs.f32(float)\n";
        out += "declare double @llvm.fabs.f64(double)\n";
        out += "declare float @llvm.sqrt.f32(float)\n";
        out += "declare double @llvm.sqrt.f64(double)\n";
        for op in ["sadd", "uadd", "ssub", "usub", "smul", "umul"] {
            for bits in [8, 16, 32, 64] {
                let _ = writeln!(out, "declare {{ i{bits}, i1 }} @llvm.{op}.with.overflow.i{bits}(i{bits}, i{bits})");
            }
        }
        out.push('\n');
        out += &self.code;
        // Frame pointers, and no tail calls: a failure's stack trace walks
        // the frames, and a call that replaced its caller's frame would
        // leave the caller out (chapter 21.8).
        // A microcontroller has no trace to walk, and its flash is small.
        let base = if self.small {
            "nounwind minsize optsize"
        } else {
            "nounwind uwtable \"frame-pointer\"=\"all\" \"disable-tail-calls\"=\"true\""
        };
        let base = if self.sampled { format!("{base} \"use-sample-profile\"") } else { base.to_string() };
        let _ = writeln!(out, "attributes #0 = {{ {base} }}");
        out += "attributes #1 = { cold nounwind }\n";
        // On the calls that make a failure: two of them are never merged
        // into one, which would leave the trace one line for both.
        out += "attributes #2 = { nomerge }\n";
        out += "attributes #3 = { alwaysinline nounwind }\n";
        // `@Inline`, `@NoInline` and `@Cold` (chapter 13.4), with #0's.
        let _ = writeln!(out, "attributes #4 = {{ alwaysinline {base} }}");
        let _ = writeln!(out, "attributes #5 = {{ noinline {base} }}");
        let _ = writeln!(out, "attributes #6 = {{ cold noinline {base} }}");
        out += "attributes #7 = { noreturn }\n";
        // The second code of a function compiled twice.
        let _ = writeln!(out, "attributes #10 = {{ noinline {base} \"target-features\"=\"{}\" }}", wide::FEATURES);
        // What it calls that has a form for the same processor.
        let _ = writeln!(out, "attributes #11 = {{ {base} \"target-features\"=\"{}\" }}", wide::FEATURES);
        // A call of the C math library ([`math_call`]).
        out += "attributes #12 = { nounwind readnone willreturn }\n";
        out += "attributes #13 = { nobuiltin nounwind readnone willreturn }\n\n";
        let _ = writeln!(out, "!llvm.dbg.cu = !{{!{}}}", self.unit);
        let dwarf = if self.darwin { 4 } else { 5 };
        let flags = self.meta.len();
        let _ = writeln!(out, "!llvm.module.flags = !{{!{flags}, !{}}}", flags + 1);
        for (i, m) in self.meta.iter().enumerate() {
            let _ = writeln!(out, "!{i} = {m}");
        }
        let _ = writeln!(out, "!{flags} = !{{i32 7, !\"Dwarf Version\", i32 {dwarf}}}");
        let _ = writeln!(out, "!{} = !{{i32 2, !\"Debug Info Version\", i32 3}}", flags + 1);
        out
    }
}

/// The triple as LLVM spells it.
fn llvm_triple(triple: &Triple) -> String {
    // LLVM takes the extensions of a RISC-V apart (`asm.rs`).
    if matches!(triple.architecture, target_lexicon::Architecture::Riscv32(_)) {
        return "riscv32-unknown-none-elf".into();
    }
    // clang refuses `ios-sim`, and takes iOS without a version for iOS 7: the
    // oldest release Dovy links for is part of the triple (`clang_triple`).
    let text = triple.to_string();
    if text.ends_with("apple-ios-sim") {
        return "arm64-apple-ios16.0-simulator".into();
    }
    if text.ends_with("apple-ios") {
        return "arm64-apple-ios16.0".into();
    }
    // target-lexicon and LLVM spell triples alike (LLVM takes `aarch64`
    // for Apple's `arm64` too).
    text
}

// --------------------------------------------------------------- functions

/// A value: its text and its LLVM type.
#[derive(Clone)]
struct V {
    text: String,
    ty: String,
}

impl V {
    fn new(text: impl Into<String>, ty: impl Into<String>) -> V {
        V { text: text.into(), ty: ty.into() }
    }
}

/// The most calls of itself, and the most statements, terminators included,
/// of a function whose calls of itself are compiled in place once.
const UNFOLDED_CALLS: usize = 3;
const UNFOLDED_LENGTH: usize = 100;

/// Which code of a function is written: the only one, one of the two of
/// a function compiled twice (see [`wide`]), or the copy that a function
/// which calls itself has in place of those calls ([`Module::unfolds`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Only,
    Base,
    Wide,
    Again,
}

struct FnGen<'m, 'p> {
    m: &'m mut Module<'p>,
    func: &'p Function,
    index: u32,
    out: String,
    next: u32,
    /// The current source position.
    dbg: usize,
    sp: usize,
    /// In a build that follows a recording: what tells the code of one line
    /// apart.
    shape: Option<sampled::Shape>,
    /// The position last set, and the block being generated.
    at: Loc,
    block: usize,
    /// The handler of failures the statement being generated raises.
    unwind: Option<BlockId>,
    /// The hidden parameter an aggregate result is written through.
    sret: Option<String>,
    c_plan: Option<cabi::Plan>,
    /// The label of the block being generated.
    cur: String,
    /// Each way out of a function returning a `{ ptr, T }` pair: the block,
    /// the failure (or null) and the result. They all branch to one exit
    /// block that builds the pair, so that once the function is inlined
    /// the failure is a plain pointer `phi`, and the caller's test of it
    /// folds away on each path where it is known: a failure path then goes
    /// straight to the caller's own exit, instead of rejoining the hot
    /// path and keeping its values on the stack around the call that made
    /// the failure.
    exits: Vec<(String, String, String)>,
    /// `Int` locals that are never negative ([`non_negative`]).
    non_negative: Vec<bool>,
    /// Pointers into a value that lies in a list or that the caller holds
    /// ([`into_values`]).
    into_values: Vec<bool>,
    /// While a call that no function known here answers is written: what it
    /// is given in memory, and its result, are copies in slots of their own.
    apart: bool,
    /// The locals nothing else changes ([`lent::own`]).
    own: Vec<bool>,
    /// Those slots, and where they go in `out`: after the locals'.
    spare: Vec<String>,
    slots_end: usize,
    form: Form,
    /// Whether the counts of the block being generated are calls, not
    /// written in place ([`wide::seldom`]).
    counts_called: bool,
}

/// Which pointer locals of `func` hold an address computed once from a list
/// and an index, or are parameters with the address of the caller's value.
/// A number read or written through one, past the head of the list, is never
/// a list's count of users, length or room, nor a variable that holds a
/// list, so a store to it leaves those in registers.
fn into_values(func: &Function) -> Vec<bool> {
    let mut out = vec![false; func.locals.len()];
    let mut seen = vec![false; func.locals.len()];
    for p in &func.params {
        seen[p.0 as usize] = true;
    }
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        let (dst, address) = match &s.kind {
            Stmt::Assign(dst, rv) => (dst, matches!(rv, Rvalue::Offset(..))),
            Stmt::Copy { dst, .. } => (dst, false),
            Stmt::Call { dest: Some(dst), .. } => (dst, false),
            Stmt::Call { dest: None, .. } => continue,
        };
        if let Base::Local(l) = dst.base {
            let l = l.0 as usize;
            out[l] = address && !seen[l];
            seen[l] = true;
        }
    }
    for l in func.by_ref.keys() {
        out[l.0 as usize] = true;
    }
    out
}

/// Which `Int` locals of `func` are never negative: every value they are
/// given is a constant that is not negative, a list's count, another such
/// local, or the checked sum, product, quotient or remainder of two such
/// values (a checked operation fails instead of wrapping). A loop's
/// counter is the usual case. The backend states it after each such
/// operation, which lets LLVM drop overflow checks on what is computed
/// from them.
fn non_negative(func: &Function) -> Vec<bool> {
    let int = Num::Int { bits: 64, signed: true };
    let n = func.locals.len();
    let whole = |p: &Place| match p.base {
        Base::Local(l) if p.offset == 0 && p.ty == MTy::I64 => Some(l.0 as usize),
        _ => None,
    };
    let mut ok: Vec<bool> = func.locals.iter().map(|t| *t == MTy::I64).collect();
    for p in &func.params {
        ok[p.0 as usize] = false;
    }
    for l in func.by_ref.keys().chain(func.exn.iter()).chain(func.ret_local.iter()) {
        ok[l.0 as usize] = false;
    }
    // Written in any way but a whole assignment, or reachable by address.
    let taint = |p: &Place, ok: &mut Vec<bool>| {
        if let Base::Local(l) = p.base {
            ok[l.0 as usize] = false;
        }
    };
    let addr = |o: &Operand, ok: &mut Vec<bool>| {
        if let Operand::Addr(p) = o {
            taint(p, ok);
        }
    };
    for b in &func.blocks {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(dst, rv) => {
                    if whole(dst).is_none() {
                        taint(dst, &mut ok);
                    }
                    match rv {
                        Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Splat(a) => addr(a, &mut ok),
                        Rvalue::Cast { value, .. } => addr(value, &mut ok),
                        Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                            addr(a, &mut ok);
                            addr(b, &mut ok);
                        }
                        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                            addr(a, &mut ok);
                            addr(b, &mut ok);
                            addr(c, &mut ok);
                        }
                    }
                }
                Stmt::Copy { dst, src } => {
                    taint(dst, &mut ok);
                    taint(src, &mut ok);
                }
                Stmt::Call { dest, args, .. } => {
                    if let Some(d) = dest {
                        taint(d, &mut ok);
                    }
                    for a in args {
                        addr(a, &mut ok);
                    }
                }
            }
        }
    }
    let value = |o: &Operand, ok: &[bool]| match o {
        Operand::Const(Const::Int(v, MTy::I64)) => *v >= 0,
        Operand::Copy(p) => match p.base {
            Base::Local(_) => whole(p).is_some_and(|l| ok[l]),
            Base::Deref(l) => p.offset == dovy_mir::LIST_LEN && p.ty == MTy::I64 && func.list_blocks.contains(&l),
        },
        _ => false,
    };
    loop {
        let mut changed = false;
        for b in &func.blocks {
            for s in &b.stmts {
                let Stmt::Assign(dst, rv) = &s.kind else { continue };
                let Some(l) = whole(dst) else { continue };
                if !ok[l] {
                    continue;
                }
                let keeps = match rv {
                    Rvalue::Use(a) => value(a, &ok),
                    Rvalue::Bin(BinOp::Add | BinOp::Mul | BinOp::Div | BinOp::Rem, num, a, b, _) if *num == int => {
                        value(a, &ok) && value(b, &ok)
                    }
                    _ => false,
                };
                if !keeps {
                    ok[l] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let _ = n;
    ok
}

impl<'m, 'p> FnGen<'m, 'p> {
    fn run(m: &'m mut Module<'p>, func: &'p Function, index: u32, form: Form) -> Result<(), Error> {
        let held = m.part.as_ref().is_none_or(|(fs, _)| fs[index as usize]) || m.copies(func, index);
        let sp = if held { m.subprogram(func) } else { 0 };
        let shape = (held && m.sampled).then(|| sampled::Shape::of(m.program, func));
        let dbg = match &shape {
            // What a function does first is done once, its line or not.
            Some(s) if s.lines.get(&func.loc.line).is_some_and(|d| *d > 0) => {
                let scope = m.file_scope(sp, func.loc.file, sampled::ELSEWHERE);
                m.loc(scope, func.loc.line, func.loc.col)
            }
            _ if held => m.loc(sp, func.loc.line, func.loc.col),
            _ => 0,
        };
        let c_plan = m.c_plan_of(func)?;
        let mut g = FnGen {
            m,
            func,
            index,
            out: String::new(),
            next: 0,
            dbg,
            sp,
            shape,
            at: func.loc,
            block: 0,
            unwind: None,
            sret: None,
            c_plan,
            cur: String::new(),
            exits: Vec::new(),
            non_negative: non_negative(func),
            into_values: into_values(func),
            apart: false,
            own: lent::own(func),
            spare: Vec::new(),
            slots_end: 0,
            form,
            counts_called: false,
        };
        g.body()?;
        let mut text = std::mem::take(&mut g.out);
        if !g.spare.is_empty() {
            let lines: String = g.spare.iter().map(|s| format!("  {s}\n")).collect();
            text.insert_str(g.slots_end, &lines);
        }
        g.m.code += &text;
        Ok(())
    }

    fn tmp(&mut self) -> String {
        self.next += 1;
        format!("%t{}", self.next)
    }

    fn label(&mut self) -> String {
        self.next += 1;
        format!("x{}", self.next)
    }

    /// An instruction with a result.
    fn ins(&mut self, rhs: String) -> String {
        let t = self.tmp();
        let _ = writeln!(self.out, "  {t} = {rhs}, !dbg !{}", self.dbg);
        t
    }

    /// The two halves of the 128-bit product of `a` and `b`, xored.
    fn fold_mul(&mut self, a: &str, b: &str) -> String {
        let wa = self.ins(format!("zext i64 {a} to i128"));
        let wb = self.ins(format!("zext i64 {b} to i128"));
        let p = self.ins(format!("mul i128 {wa}, {wb}"));
        let lo = self.ins(format!("trunc i128 {p} to i64"));
        let hs = self.ins(format!("lshr i128 {p}, 64"));
        let hi = self.ins(format!("trunc i128 {hs} to i64"));
        self.ins(format!("xor i64 {hi}, {lo}"))
    }

    /// An instruction without a result.
    fn emit(&mut self, text: String) {
        let _ = writeln!(self.out, "  {text}, !dbg !{}", self.dbg);
    }

    /// A terminator, which takes no debug location here.
    fn term_line(&mut self, text: String) {
        let _ = writeln!(self.out, "  {text}");
    }

    fn start(&mut self, label: &str) {
        let _ = writeln!(self.out, "{label}:");
        self.cur = label.to_string();
    }

    /// Leave through the shared exit block with `failure` and `value`.
    fn exit_with(&mut self, failure: &str, value: &str) {
        let from = self.cur.clone();
        self.exits.push((from, failure.to_string(), value.to_string()));
        self.term_line("br label %exit".into());
    }

    fn set_loc(&mut self, loc: Loc) {
        if loc.line != 0 {
            self.at = loc;
            let apart = self.shape.as_ref().map_or(0, |s| s.place(loc.line, self.block));
            self.place(apart);
        }
    }

    /// Give the code that follows the position last set, told apart from
    /// the rest of its line by `apart` (0: not) for a sample profile.
    fn place(&mut self, apart: u32) {
        let loc = self.at;
        let own = loc.file == self.func.loc.file && apart == 0;
        let scope = if own { self.sp } else { self.m.file_scope(self.sp, loc.file, apart) };
        self.dbg = self.m.loc(scope, loc.line, loc.col);
    }

    /// The same when the build follows a recording, and nothing otherwise:
    /// the position to go back to ([`Self::dbg`]).
    fn mark(&mut self, apart: u32) -> usize {
        let before = self.dbg;
        if self.shape.is_some() && self.at.line != 0 {
            self.place(apart);
        }
        before
    }

    fn local(l: dovy_mir::LocalId) -> String {
        format!("%l{}", l.0)
    }

    /// `dotAccumulate` (27.5) computed with the target's vectors: the
    /// function under its own name, written here, and the name its body
    /// gets, which it calls when a lane of the accumulator is near enough
    /// to the ends of `i32` that the sums could leave it (the body then
    /// fails exactly as written). `None` when the function is not it or
    /// has not the shape expected.
    fn dot_accumulate(&mut self, linkage: &str, ret_text: &str) -> Option<String> {
        let func = self.func;
        if self.c_plan.is_some() || ret_text != "ptr" {
            return None;
        }
        let n = self.m.dot_bytes(func)? / 4;
        let features = match self.m.dot {
            Some(f) => f,
            None => {
                let f = asm::dot_features(self.m.cpu.as_deref(), &self.m.triple);
                self.m.dot = Some(f);
                f
            }
        };
        let x86 = self.m.triple.architecture == target_lexicon::Architecture::X86_64;
        let arm = matches!(self.m.triple.architecture, target_lexicon::Architecture::Aarch64(_));
        let way = if x86 && ((n == 16 && features.vnni512) || (matches!(n, 4 | 8) && features.vnni256)) {
            dot::Way::Vnni
        } else if arm && features.sdot && n >= 4 {
            dot::Way::Sdot
        } else if x86 && features.avx2 && n >= 8 {
            dot::Way::Pairs(32)
        } else if x86 && n >= 4 {
            dot::Way::Pairs(16)
        } else {
            dot::Way::Any
        };
        let body = format!("{}.lanes", func.symbol);
        let mut forms = vec![(sym(&func.symbol), 0, way)];
        if self.m.dot_wide(func) {
            forms.push((sym(&format!("{}.wide", func.symbol)), 11, dot::Way::Pairs(32)));
        }
        for (symbol, attrs, way) in forms {
            let sp = self.m.subprogram(func);
            let attrs = format!("#{attrs} !dbg !{sp}");
            let at = format!(", !dbg !{}", self.m.loc(sp, func.loc.line, func.loc.col));
            let (text, declares) = dot::wrapper(&symbol, &attrs, (&sym(&body), &at), linkage, n, way, self.m.likely);
            for (name, line) in declares {
                self.m.declare(&name, line);
            }
            self.out += &text;
        }
        Some(body)
    }

    /// The function under the name of one compiled twice: it goes on to the
    /// code for this processor, and leaves no frame in a stack trace.
    fn choose(&mut self, linkage: &str, ret_text: &str, params: &[String]) {
        self.m.declare(wide::FLAG, format!("@{} = external global i32", wide::FLAG));
        let given = params.join(", ");
        let symbol = &self.func.symbol;
        let go = |form: &str| {
            let f = sym(&format!("{symbol}.{form}"));
            format!("{form}:\n  %r.{form} = musttail call {ret_text} {f}({given})\n  ret {ret_text} %r.{form}\n")
        };
        let (wide, base) = (go("wide"), go("base"));
        let _ = writeln!(
            self.out,
            "define {linkage}{ret_text} {}({given}) #0 {{\nentry:\n  %has = load i32, ptr @{}, align 4\n  \
             %is = icmp ne i32 %has, 0\n  br i1 %is, label %wide, label %base\n{wide}{base}}}\n",
            sym(symbol),
            wide::FLAG
        );
    }

    fn body(&mut self) -> Result<(), Error> {
        let func = self.func;
        let program = self.m.program;
        let export = self.m.is_export(self.index as usize).copied();
        let copy = self.m.copies(func, self.index);
        let held = copy || self.m.part.as_ref().is_none_or(|(fs, _)| fs[self.index as usize]);
        // In a mixed build the parts call each other's functions by name.
        let linkage = match (export.is_some(), &self.m.part) {
            _ if copy => "available_externally ",
            (true, _) => "",
            (false, Some(_)) => "hidden ",
            (false, None) => "internal ",
        };
        let linkage = if self.form == Form::Again { "internal " } else { linkage };
        let mut params: Vec<String> = Vec::new();
        // The incoming values, for the prologue.
        let mut incoming: Vec<V> = Vec::new();
        let mut n = 0;
        let mut param = |ty: &str, attrs: &str, params: &mut Vec<String>| {
            n += 1;
            let name = format!("%p{n}");
            params.push(format!("{ty}{attrs} {name}"));
            V::new(name, ty)
        };
        let ret_text: String = match (&self.c_plan, func.abi) {
            (Some(plan), _) => {
                let plan = plan.clone();
                let ps: Vec<(MTy, bool)> = func.params.iter().map(|p| (func.locals[p.0 as usize], false)).collect();
                let ret = func.ret.map(|r| (r, export.and_then(|e| e.ret_signed) == Some(true)));
                let (tys, ret) = self.m.planned(&plan, &ps, ret);
                for t in &tys {
                    let (t, attrs) = match t.split_once(' ') {
                        Some((t, a)) => (t.to_string(), format!(" {a}")),
                        None => (t.clone(), String::new()),
                    };
                    incoming.push(param(&t, &attrs, &mut params));
                }
                ret
            }
            (None, Abi::C) => {
                if func.ret.is_some_and(MTy::is_agg) {
                    incoming.push(param("ptr", "", &mut params));
                }
                for p in &func.params {
                    incoming.push(param(ty(func.locals[p.0 as usize]), "", &mut params));
                }
                match func.ret.filter(|r| !r.is_agg()) {
                    Some(r) => match export.and_then(|e| e.ret_signed) {
                        Some(signed) => ret_ext(ty(r), signed),
                        None => ty(r).to_string(),
                    },
                    None => "void".into(),
                }
            }
            (None, Abi::Dovy) => {
                if func.ret.is_some_and(MTy::is_agg) {
                    incoming.push(param("ptr", "", &mut params));
                }
                for p in &func.params {
                    incoming.push(param(ty(func.locals[p.0 as usize]), "", &mut params));
                }
                dovy_ret(func.ret)
            }
        };
        if !held {
            // Another part of a mixed build compiles it.
            let _ = writeln!(self.out, "declare {ret_text} {}({}) #0\n", sym(&func.symbol), params.join(", "));
            if self.m.dot_wide(func) {
                let wide = sym(&format!("{}.wide", func.symbol));
                let _ = writeln!(self.out, "declare {ret_text} {wide}({}) #11\n", params.join(", "));
            }
            return Ok(());
        }
        // A function the backend computes its own way keeps its body under
        // another name, for the cases its own way leaves to it. Such names
        // are linked as the function's own is: the trace table is an object
        // of its own (`asm.rs` `joined`), which can name no local symbol,
        // and a part with one would be compiled a second time.
        let own_way = self.dot_accumulate(linkage, &ret_text);
        let symbol = match &own_way {
            Some(body) => body.clone(),
            None if self.form == Form::Base => {
                self.choose(linkage, &ret_text, &params);
                format!("{}.base", func.symbol)
            }
            None if self.form == Form::Wide => format!("{}.wide", func.symbol),
            None if self.form == Form::Again => format!("{}.again", func.symbol),
            None => func.symbol.clone(),
        };
        let _ = writeln!(
            self.out,
            "define {linkage}{ret_text} {}({}) #{} !dbg !{} {{",
            sym(&symbol),
            self.param_text(&params).join(", "),
            match (func.inline, own_way.is_some()) {
                (_, true) => 6,
                _ if self.form == Form::Base => 5,
                _ if self.form == Form::Wide => 10,
                _ if self.form == Form::Again => 4,
                (dovy_mir::Inline::Default | dovy_mir::Inline::Lambda, _) => 0,
                (dovy_mir::Inline::Always, _) => 4,
                (dovy_mir::Inline::Never, _) => 5,
                (dovy_mir::Inline::Cold, _) => 6,
            },
            self.sp
        );
        self.start("entry");
        // Every local in memory; LLVM promotes the scalars to registers.
        let in_place = if self.c_plan.is_none() { self.m.in_place(func, self.index) } else { Vec::new() };
        for (i, t) in func.locals.iter().enumerate() {
            if in_place.iter().any(|l| l.0 as usize == i) {
                continue;
            }
            let size = program.size_of(*t).max(1);
            let align = program.align_of(*t).clamp(1, 16);
            match t {
                MTy::Agg(_) => {
                    let _ = writeln!(self.out, "  %l{i} = alloca [{size} x i8], align {}", align.max(8));
                }
                t => {
                    let _ = writeln!(self.out, "  %l{i} = alloca {}, align {align}", ty(*t));
                }
            }
        }
        self.slots_end = self.out.len();
        // Deep enough to leave room under this frame (chapter 9.6)? The
        // stack's size is a power of two and so is where it starts, so
        // the low bits of an address in it are the bytes left under it.
        // Nothing comes back from the call: once this test has passed,
        // the same test in a function inlined here is known to pass.
        if func.abi == Abi::Dovy && self.c_plan.is_none() && dovy_codegen::stack_checked(&self.m.triple) {
            let frame: u64 = func.locals.iter().map(|t| program.size_of(*t).max(1) as u64).sum();
            let room = dovy_codegen::STACK_ROOM + if frame >= dovy_codegen::STACK_FRAME { frame } else { 0 };
            self.m.runtime("dovy_rt_stack_overflow", &["ptr"], None, true);
            let fp = self.ins("call ptr @llvm.frameaddress.p0(i32 0)".into());
            let at = self.ins(format!("ptrtoint ptr {fp} to i64"));
            let left = self.ins(format!("and i64 {at}, {}", dovy_codegen::STACK_SIZE - 1));
            let full = self.ins(format!("icmp ult i64 {left}, {room}"));
            let (bad, ok) = (self.label(), self.label());
            self.term_line(format!("br i1 {full}, label %{bad}, label %{ok}, !prof !{}", self.m.unlikely));
            self.start(&bad);
            let here = self.mark(sampled::NEVER);
            self.emit(format!("call void @dovy_rt_stack_overflow(ptr {fp}) #7"));
            self.term_line("unreachable".into());
            self.dbg = here;
            self.start(&ok);
        }
        // Every scalar starts at zero, so no path reads an undefined one.
        for (i, t) in func.locals.iter().enumerate() {
            if !t.is_agg() {
                let zero = if is_float(ty(*t)) {
                    "0.0"
                } else if *t == MTy::Ptr {
                    "null"
                } else {
                    "0"
                };
                let _ = writeln!(self.out, "  store {} {zero}, ptr %l{i}", ty(*t));
            }
        }
        let mut incoming = incoming.into_iter();
        if func.ret.is_some_and(MTy::is_agg) && self.c_plan.as_ref().is_none_or(|p| p.ret == cabi::Ret::Sret) {
            self.sret = incoming.next().map(|v| v.text);
        }
        if let Some(plan) = self.c_plan.clone() {
            for (p, pass) in func.params.iter().zip(&plan.params) {
                let t = func.locals[p.0 as usize];
                let dst = Self::local(*p);
                match pass {
                    cabi::Pass::Scalar => {
                        let v = incoming.next().expect("a parameter");
                        self.emit(format!("store {} {}, ptr {dst}", v.ty, v.text));
                    }
                    cabi::Pass::Parts { skip, parts } => {
                        for _ in skip {
                            incoming.next();
                        }
                        let tmp = self.struct_slot(t);
                        for (off, _) in parts {
                            let v = incoming.next().expect("a part of a struct");
                            let at = self.gep(&tmp, *off);
                            self.emit(format!("store {} {}, ptr {at}", v.ty, v.text));
                        }
                        self.copy(&dst, &tmp, t);
                    }
                    cabi::Pass::Stack(_) | cabi::Pass::Ref => {
                        let v = incoming.next().expect("a struct's address");
                        self.copy(&dst, &v.text, t);
                    }
                    cabi::Pass::Enum(..) => {
                        let v = incoming.next().expect("an enum's value");
                        self.emit(format!("store {} {}, ptr {dst}", v.ty, v.text));
                    }
                }
            }
        } else {
            for (p, v) in func.params.iter().zip(incoming) {
                let t = func.locals[p.0 as usize];
                let dst = Self::local(*p);
                if in_place.contains(p) {
                    self.emit(format!("{dst} = getelementptr i8, ptr {}, i64 0", v.text));
                } else if t.is_agg() {
                    self.copy(&dst, &v.text, t);
                } else {
                    self.emit(format!("store {} {}, ptr {dst}", v.ty, v.text));
                }
            }
        }
        self.term_line("br label %b0".into());
        let seldom = wide::seldom(func, self.m.program.entry == Some(dovy_mir::FuncId(self.index)));
        for (i, block) in func.blocks.iter().enumerate() {
            self.start(&format!("b{i}"));
            self.block = i;
            self.counts_called = seldom[i];
            let mut stmts = block.stmts.iter().peekable();
            while let Some(s) = stmts.next() {
                self.set_loc(s.loc);
                self.unwind = s.unwind;
                if let Some(next) = stmts.peek()
                    && self.two_words(&s.kind, &next.kind)
                {
                    stmts.next();
                    continue;
                }
                self.stmt(&s.kind)?;
            }
            self.set_loc(block.term_loc);
            self.unwind = block.unwind;
            self.term(&block.term)?;
        }
        self.mark(sampled::ELSEWHERE);
        if !self.exits.is_empty() {
            let t = func.ret.expect("a pair result");
            let rt = dovy_ret(Some(t));
            let exits = std::mem::take(&mut self.exits);
            self.start("exit");
            let f: Vec<String> = exits.iter().map(|(b, f, _)| format!("[ {f}, %{b} ]")).collect();
            let v: Vec<String> = exits.iter().map(|(b, _, v)| format!("[ {v}, %{b} ]")).collect();
            let fail = self.ins(format!("phi ptr {}", f.join(", ")));
            let val = self.ins(format!("phi {} {}", ty(t), v.join(", ")));
            let a = self.ins(format!("insertvalue {rt} poison, ptr {fail}, 0"));
            let b = self.ins(format!("insertvalue {rt} {a}, {} {val}, 1", ty(t)));
            self.term_line(format!("ret {rt} {b}"));
        }
        self.out += "}\n\n";
        Ok(())
    }

    // ----------------------------------------------------------- places

    fn gep(&mut self, base: &str, offset: u32) -> String {
        if offset == 0 {
            return base.to_string();
        }
        self.ins(format!("getelementptr i8, ptr {base}, i64 {offset}"))
    }

    fn addr(&mut self, p: Place) -> String {
        match p.base {
            Base::Local(l) => {
                let base = Self::local(l);
                self.gep(&base, p.offset)
            }
            Base::Deref(l) => {
                let base = self.ins(format!("load ptr, ptr {}", Self::local(l)));
                self.gep(&base, p.offset)
            }
        }
    }

    fn load(&mut self, p: Place) -> V {
        let at = self.addr(p);
        let t = ty(p.ty);
        let align = Self::align(p);
        let tag = self.tbaa(p);
        // A list's count (`Function::list_blocks`).
        let range = match p.base {
            Base::Deref(l)
                if p.offset == dovy_mir::LIST_LEN && p.ty == MTy::I64 && self.func.list_blocks.contains(&l) =>
            {
                format!(", !range !{}", self.m.count_range)
            }
            // An element of a list whose elements all lie in a range
            // (`Function::elem_ranges`); the end is one past, and wraps.
            Base::Deref(l) if p.offset == dovy_mir::LIST_ELEMS && p.ty == MTy::I64 => {
                match self.func.elem_ranges.get(&l) {
                    Some(&(lo, hi)) => {
                        let md = self.m.md(format!("!{{i64 {lo}, i64 {}}}", hi.wrapping_add(1)));
                        format!(", !range !{md}")
                    }
                    None => String::new(),
                }
            }
            // A text's length, which is never negative.
            Base::Local(l)
                if p.offset == 8
                    && self.m.program.ptr_bytes == 8
                    && matches!(p.ty, MTy::I64 | MTy::Ptr)
                    && self.func.locals[l.0 as usize] == MTy::Agg(dovy_mir::STRING) =>
            {
                let range = format!(", !range !{}", self.m.length_range);
                let n = self.ins(format!("load i64, ptr {at}{align}{tag}{range}"));
                if p.ty == MTy::I64 {
                    return V::new(n, t);
                }
                return V::new(self.ins(format!("inttoptr i64 {n} to ptr")), t);
            }
            _ => String::new(),
        };
        V::new(self.ins(format!("load {t}, ptr {at}{align}{tag}{range}")), t)
    }

    fn store(&mut self, p: Place, v: V) {
        let t = ty(p.ty);
        let v = self.coerce(v, t);
        let at = self.addr(p);
        let align = Self::align(p);
        let tag = self.tbaa(p);
        self.emit(format!("store {t} {}, ptr {at}{align}{tag}", v.text));
    }

    /// Whether an access at `offset` from what `l` holds is inside a value
    /// ([`into_values`]): past the head of the list, for an element.
    fn inside_value(&self, l: dovy_mir::LocalId, offset: u32) -> bool {
        self.into_values[l.0 as usize] && (self.func.by_ref.contains_key(&l) || offset >= dovy_mir::LIST_ELEMS)
    }

    /// The alias tag of an access to a class field: `let` and `var` fields
    /// never overlap, so a store to one does not make LLVM reload the
    /// other. The parts of a list have tags of their own (`list_tags`).
    /// Every other access carries no tag and may alias anything.
    fn tbaa(&mut self, p: Place) -> String {
        let tags = self.m.list_tags;
        let l = match p.base {
            Base::Deref(l) => l,
            Base::Local(l) => {
                let whole = p.offset == 0 && p.ty == MTy::Ptr && self.func.locals[l.0 as usize] == MTy::Ptr;
                return if whole { format!(", !tbaa !{}", tags.slot) } else { String::new() };
            }
        };
        let Some(fixed) = self.func.fields.get(&l).copied() else {
            let number = p.ty != MTy::Ptr && !p.ty.is_agg();
            return if p.offset == dovy_mir::LIST_LEN && p.ty == MTy::I64 && self.func.list_blocks.contains(&l) {
                format!(", !tbaa !{}", tags.len)
            } else if number && (p.offset == dovy_mir::LIST_ELEMS || self.inside_value(l, p.offset)) {
                format!(", !tbaa !{}", tags.number)
            } else {
                String::new()
            };
        };
        // The field itself, a scalar: its own tag under its kind's.
        if self.func.field_at.get(&l) == Some(&p.offset) && !p.ty.is_agg() && !p.ty.is_vec() {
            let key = (fixed, p.offset, ty(p.ty));
            let tag = match self.m.field_tags.get(&key) {
                Some(t) => *t,
                None => {
                    let parent = if fixed { self.m.field_types.0 } else { self.m.field_types.1 };
                    let kind = if fixed { "let" } else { "var" };
                    let node = self.m.md(format!("!{{!\"{kind} {} at {}\", !{parent}, i64 0}}", key.2, p.offset));
                    let tag = self.m.md(format!("!{{!{node}, !{node}, i64 0}}"));
                    self.m.field_tags.insert(key, tag);
                    tag
                }
            };
            return format!(", !tbaa !{tag}");
        }
        match fixed {
            true => format!(", !tbaa !{}", self.m.fixed_field),
            false => format!(", !tbaa !{}", self.m.var_field),
        }
    }

    /// The alignment a load or store of `p` states: none for a scalar local
    /// itself, one lane for a vector (its lanes are only lane-aligned), and
    /// one byte inside memory.
    fn align(p: Place) -> &'static str {
        match p.ty {
            MTy::Vec(lane, _) => match lane.size() {
                1 => ", align 1",
                2 => ", align 2",
                4 => ", align 4",
                _ => ", align 8",
            },
            _ if matches!(p.base, Base::Local(_)) && p.offset == 0 => "",
            _ => ", align 1",
        }
    }

    fn copy(&mut self, dst: &str, src: &str, t: MTy) {
        let size = self.m.program.size_of(t);
        if self.by_words(t) {
            // Both read before either is written, as `memmove` would.
            let first = self.ins(format!("load ptr, ptr {src}, align 8"));
            let next = self.ins(format!("getelementptr inbounds i8, ptr {src}, i64 8"));
            // The length, which is never negative.
            let second = self.ins(format!("load i64, ptr {next}, align 8, !range !{}", self.m.length_range));
            self.emit(format!("store ptr {first}, ptr {dst}, align 8"));
            let after = self.ins(format!("getelementptr inbounds i8, ptr {dst}, i64 8"));
            self.emit(format!("store i64 {second}, ptr {after}, align 8"));
        } else if let Some(parts) = self.parts(t) {
            let mut read = Vec::new();
            for &(at, _, ty) in &parts {
                let from = self.ins(format!("getelementptr inbounds i8, ptr {src}, i64 {at}"));
                read.push(self.ins(format!("load {ty}, ptr {from}, align 1")));
            }
            for (&(at, _, ty), v) in parts.iter().zip(read) {
                let to = self.ins(format!("getelementptr inbounds i8, ptr {dst}, i64 {at}"));
                self.emit(format!("store {ty} {v}, ptr {to}, align 1"));
            }
        } else if size > 0 {
            self.emit(format!("call void @llvm.memmove.p0.p0.i64(ptr {dst}, ptr {src}, i64 {size}, i1 false)"));
        }
    }

    /// The parts that a small value with padding is copied by, each with
    /// its offset, size and type: the tag and the payload of a `T?`, say.
    /// They are mostly stored one by one just before, and what LLVM makes
    /// of a move of the whole reads words across the padding, which would
    /// wait until those stores have left the store buffer.
    fn parts(&self, t: MTy) -> Option<Vec<(u32, u32, &'static str)>> {
        let MTy::Agg(id) = t else { return None };
        let layout = self.m.program.layout(id);
        if self.m.program.ptr_bytes != 8 || !(9..=48).contains(&layout.size) {
            return None;
        }
        let mut parts = Vec::new();
        if !self.add_parts(id, 0, &mut parts) {
            return None;
        }
        let (mut end, mut padded) = (0, false);
        for &(at, size, _) in &parts {
            if at < end || at - end >= layout.align {
                return None;
            }
            padded |= at > end;
            end = at + size;
        }
        padded |= layout.size > end;
        (padded && layout.size - end < layout.align).then_some(parts)
    }

    /// Add the scalars of a layout that starts at `start` to `out`, in the
    /// order of their offsets; `false` when it has some that are not known,
    /// or more than six.
    fn add_parts(&self, id: LayoutId, start: u32, out: &mut Vec<(u32, u32, &'static str)>) -> bool {
        let layout = self.m.program.layout(id);
        if layout.class || (layout.fields.is_empty() && layout.size > 0) {
            return false;
        }
        // The two words of a function value or of an `any Trait`.
        let word = |f: &dovy_mir::LayoutField| matches!(f.ty, DbgTy::Int { bits: 64, .. });
        if !layout.refs.is_empty() && layout.fields.iter().all(word) {
            return layout.fields.iter().all(|f| add_part(out, start + f.offset, 8, "ptr"));
        }
        for f in layout.fields.iter().chain(layout.variants.iter().flat_map(|v| &v.1)) {
            let at = start + f.offset;
            let known = match f.ty {
                DbgTy::Bool => add_part(out, at, 1, "i8"),
                DbgTy::Char => add_part(out, at, 4, "i32"),
                DbgTy::Float { bits: 32 } => add_part(out, at, 4, "float"),
                DbgTy::Float { bits: 64 } => add_part(out, at, 8, "double"),
                DbgTy::Int { bits, .. } | DbgTy::Float { bits } => add_whole(out, at, u32::from(bits) / 8),
                DbgTy::Tag(tag) => add_whole(out, at, u32::from(self.m.program.tags[tag as usize].bytes)),
                DbgTy::Bytes | DbgTy::Class(_) => add_part(out, at, 8, "ptr"),
                DbgTy::String => add_part(out, at, 8, "ptr") && add_part(out, at + 8, 8, "i64"),
                DbgTy::Value(v) => self.add_parts(v, at, out),
            };
            if !known {
                return false;
            }
        }
        true
    }

    /// Whether a value is copied word by word. The two words of a `String`
    /// are mostly stored one by one just before: a load of both at once
    /// would wait until the two stores have left the store buffer, which was
    /// two thirds of the time of a map's lookup by a text.
    fn by_words(&self, t: MTy) -> bool {
        t == MTy::Agg(dovy_mir::STRING) && self.m.program.ptr_bytes == 8
    }

    /// `copy` of a result to where the caller asked for it. One of a few
    /// words, such as a `String` or an enum that may hold one, is stored two
    /// words at a time, as the caller mostly loads it: it would wait until
    /// two stores of a word have left the store buffer. A larger one that
    /// holds no reference is numbers, such as a vector, which stay in the
    /// registers they are in.
    fn give(&mut self, dst: &str, src: &str, t: MTy) {
        let size = self.m.program.size_of(t);
        let mixed = match t {
            MTy::Agg(l) => size == 16 || !self.m.program.layout(l).refs.is_empty(),
            _ => false,
        };
        if !mixed || !(16..=GIVEN_WHOLE).contains(&size) || !size.is_multiple_of(8) {
            return self.copy(dst, src, t);
        }
        let mut at = 0;
        while at < size {
            let (from, to) = (self.word_at(src, at), self.word_at(dst, at));
            let first = self.ins(format!("load i64, ptr {from}, align 8"));
            at += 8;
            if at == size {
                self.emit(format!("store i64 {first}, ptr {to}, align 8"));
                break;
            }
            let next = self.word_at(src, at);
            at += 8;
            let second = self.ins(format!("load i64, ptr {next}, align 8"));
            let half = self.ins(format!("insertelement <2 x i64> poison, i64 {first}, i32 0"));
            let whole = self.ins(format!("insertelement <2 x i64> {half}, i64 {second}, i32 1"));
            self.emit(format!("store <2 x i64> {whole}, ptr {to}, align 8"));
        }
    }

    /// The address `at` bytes from `base`.
    fn word_at(&mut self, base: &str, at: u32) -> String {
        if at == 0 { base.to_string() } else { self.ins(format!("getelementptr inbounds i8, ptr {base}, i64 {at}")) }
    }

    /// Two statements that make a text written in the program: a copy of both
    /// its words from the program's data, which is one store in memory, for
    /// the reason of [`Self::give`]. LLVM splits the copy into the words
    /// where the local stays in registers. False when they are not that.
    /// Numbers side by side are read one by one, so they are written so.
    fn two_words(&mut self, a: &Stmt, b: &Stmt) -> bool {
        let (Stmt::Assign(p, Rvalue::Use(Operand::Const(x))), Stmt::Assign(q, Rvalue::Use(Operand::Const(y)))) = (a, b)
        else {
            return false;
        };
        let Base::Local(l) = p.base else { return false };
        if self.m.program.ptr_bytes != 8
            || self.func.locals[l.0 as usize] != MTy::Agg(dovy_mir::STRING)
            || q.base != p.base
            || (p.offset, q.offset) != (0, 8)
        {
            return false;
        }
        let bits = |c: &Const| match *c {
            Const::Int(v, _) => Some((v.to_string(), format!("i64 {v}"))),
            Const::DataAt(d, off) => {
                let d = format!("@.d{}", d.0);
                Some((format!("{}+{off}", &d[1..]), format!("ptr getelementptr (i8, ptr {d}, i64 {off})")))
            }
            _ => None,
        };
        let (Some((x, first)), Some((y, second))) = (bits(x), bits(y)) else { return false };
        let words = format!("@\".w.{x}.{y}\"");
        let (one, two) = (&first[..3], &second[..3]);
        let line =
            format!("{words} = private unnamed_addr constant {{ {one}, {two} }} {{ {first}, {second} }}, align 16");
        self.m.declare(&words, line);
        let at = self.addr(*p);
        self.emit(format!("call void @llvm.memmove.p0.p0.i64(ptr {at}, ptr {words}, i64 16, i1 false)"));
        true
    }

    /// A stack slot for a C struct, at least 16 bytes and a multiple of 8,
    /// so that its registers' worth may be read or written whole.
    fn struct_slot(&mut self, t: MTy) -> String {
        let size = self.m.program.size_of(t).max(16).next_multiple_of(8);
        // In the entry block's allocas would be better; LLVM moves static
        // allocas there when it inlines, and these are few.
        self.ins(format!("alloca [{size} x i8], align 8"))
    }

    /// `v` as type `to`: a pointer and a pointer-sized integer are one type
    /// in MIR.
    fn coerce(&mut self, v: V, to: &str) -> V {
        if v.ty == to {
            return v;
        }
        match (v.ty.as_str(), to) {
            ("ptr", "i64") => V::new(self.ins(format!("ptrtoint ptr {} to i64", v.text)), "i64"),
            ("i64", "ptr") => V::new(self.ins(format!("inttoptr i64 {} to ptr", v.text)), "ptr"),
            (from, to) if int_bits(from).is_some() && int_bits(to).is_some() => {
                let (a, b) = (int_bits(from).unwrap(), int_bits(to).unwrap());
                let op = if a > b { "trunc" } else { "zext" };
                V::new(self.ins(format!("{op} {from} {} to {to}", v.text)), to)
            }
            ("ptr", to) if int_bits(to).is_some() => {
                let w = self.ins(format!("ptrtoint ptr {} to i64", v.text));
                V::new(self.ins(format!("trunc i64 {w} to {to}")), to)
            }
            (from, to) => panic!("MIR gives a `{from}` where a `{to}` is needed"),
        }
    }

    fn operand(&mut self, o: &Operand) -> V {
        let p = self.m.program;
        match *o {
            Operand::Copy(place) => self.load(place),
            Operand::Addr(place) => V::new(self.addr(place), "ptr"),
            Operand::Const(Const::Int(v, t)) => {
                let lt = ty(t);
                if t == MTy::Ptr {
                    return if v == 0 {
                        V::new("null", "ptr")
                    } else {
                        V::new(format!("inttoptr (i64 {v} to ptr)"), "ptr")
                    };
                }
                let bits = int_bits(lt).unwrap_or(64);
                let v = if bits < 64 { (v << (64 - bits)) >> (64 - bits) } else { v };
                V::new(v.to_string(), lt)
            }
            Operand::Const(Const::F32(v)) => V::new(float_const(f64::from(v)), "float"),
            Operand::Const(Const::F64(v)) => V::new(float_const(v), "double"),
            Operand::Const(Const::Data(d)) => V::new(format!("@.d{}", d.0), "ptr"),
            Operand::Const(Const::DataAt(d, off)) => {
                V::new(format!("getelementptr (i8, ptr @.d{}, i64 {off})", d.0), "ptr")
            }
            Operand::Const(Const::VTable(v)) => {
                V::new(self.m.shared(dovy_codegen::Shared::VTable, v.0 as usize), "ptr")
            }
            Operand::Const(Const::TypeInfo(t)) => {
                V::new(self.m.shared(dovy_codegen::Shared::TypeInfo, t.0 as usize), "ptr")
            }
            Operand::Const(Const::Global(g)) => V::new(self.m.shared(dovy_codegen::Shared::Global, g as usize), "ptr"),
            Operand::Const(Const::FuncAddr(f)) => V::new(sym(&p.function(f).symbol), "ptr"),
            Operand::Const(Const::ForeignAddr(id)) => {
                let c = &p.foreigns[id.0 as usize];
                self.m.foreign(c).expect("declaring a C function");
                V::new(sym(&c.symbol), "ptr")
            }
        }
    }

    // --------------------------------------------------------- failures

    /// Go on with `failure`: to the handler of the current statement, which
    /// finds it in the function's `exn` local, or out of the function.
    fn raise(&mut self, failure: &str) {
        if let Some(h) = self.unwind {
            let exn = self.func.exn.expect("a function with handlers has an `exn` local");
            self.emit(format!("store ptr {failure}, ptr {}", Self::local(exn)));
            self.term_line(format!("br label %b{}", h.0));
        } else if self.func.abi == Abi::Dovy {
            match self.func.ret.filter(|t| !t.is_agg()) {
                Some(_) => self.exit_with(failure, "poison"),
                None => self.term_line(format!("ret ptr {failure}")),
            }
        } else {
            // Glue the runtime or C calls: a failure cannot go further.
            self.m.runtime("dovy_rt_uncaught", &["ptr"], None, true);
            self.emit(format!("call void @dovy_rt_uncaught(ptr {failure})"));
            self.term_line("unreachable".into());
        }
    }

    /// Raise `failure` when it is not null.
    fn check_failure(&mut self, failure: &str) {
        let failed = self.ins(format!("icmp ne ptr {failure}, null"));
        let (bad, ok) = (self.label(), self.label());
        self.term_line(format!("br i1 {failed}, label %{bad}, label %{ok}, !prof !{}", self.m.unlikely));
        self.start(&bad);
        let here = self.mark(sampled::NEVER);
        self.raise(failure);
        self.dbg = here;
        self.start(&ok);
    }

    /// What the runtime needs to make a failure: the site, then this
    /// frame's frame pointer and this function's index, for the trace.
    fn site_args(&mut self, site: Site) -> String {
        let len = self.m.program.data[site.0 as usize].len();
        let fp = self.ins("call ptr @llvm.frameaddress.p0(i32 0)".into());
        format!("ptr @.d{}, i64 {len}, ptr {fp}, i32 {}", site.0, self.index)
    }

    fn trap(&mut self, kind: TrapKind, site: Site) {
        self.m.runtime("dovy_rt_trap_value", &["i32", "ptr", "i64", "ptr", "i32"], Some("ptr"), true);
        if self.m.small {
            // Two arguments in registers, not five of which most go through
            // the stack: a program has many checks. The length goes above
            // the kind, and nothing walks a stack.
            let name = "@\"dovy.trap\"";
            self.m.declare(
                name,
                format!(
                    "define internal ptr {name}(ptr %site, i32 %what) #6 {{\n\
                     entry:\n\
                     \x20 %kind = and i32 %what, 255\n\
                     \x20 %len = lshr i32 %what, 8\n\
                     \x20 %long = zext i32 %len to i64\n\
                     \x20 %f = call ptr @dovy_rt_trap_value(i32 %kind, ptr %site, i64 %long, ptr null, i32 0)\n\
                     \x20 ret ptr %f\n}}"
                ),
            );
            let len = self.m.program.data[site.0 as usize].len();
            let what = len << 8 | kind as usize;
            let f = self.ins(format!("call nonnull ptr {name}(ptr @.d{}, i32 {what}) #2", site.0));
            return self.raise(&f);
        }
        let args = self.site_args(site);
        // Never null: knowing it, the optimizer sends the failure path
        // straight to the function's exit instead of back through the
        // hot path's check, where it would keep values on the stack.
        let f = self.ins(format!("call nonnull ptr @dovy_rt_trap_value(i32 {}, {args}) #2", kind as u32));
        self.raise(&f);
    }

    /// Fail with `kind` at `site` when the `i1` `cond` holds.
    fn check(&mut self, cond: &str, kind: TrapKind, site: Site) {
        if site == PROVED {
            return;
        }
        let (bad, ok) = (self.label(), self.label());
        self.term_line(format!("br i1 {cond}, label %{bad}, label %{ok}, !prof !{}", self.m.unlikely));
        self.start(&bad);
        let here = self.mark(sampled::NEVER);
        self.trap(kind, site);
        self.dbg = here;
        self.start(&ok);
    }

    /// A preemption poll (chapter 11.1): read the runtime's flag, and only
    /// when it is set call the slow path, which may run other fibers.
    fn poll(&mut self) {
        self.m.runtime(RuntimeFn::Poll.symbol(), &[], None, false);
        let flag = self.ins(format!("load atomic i8, ptr @{PREEMPT_SYMBOL} monotonic, align 1"));
        let set = self.ins(format!("icmp ne i8 {flag}, 0"));
        let (slow, go) = (self.label(), self.label());
        self.term_line(format!("br i1 {set}, label %{slow}, label %{go}, !prof !{}", self.m.unlikely));
        self.start(&slow);
        let here = self.mark(sampled::NEVER);
        self.emit(format!("call void {}()", sym(RuntimeFn::Poll.symbol())));
        self.term_line(format!("br label %{go}"));
        self.dbg = here;
        self.start(&go);
    }

    // ------------------------------------------------------- statements

    fn stmt(&mut self, s: &Stmt) -> Result<(), Error> {
        match s {
            Stmt::Assign(dst, rv) if dst.ty.is_vec() => {
                let v = self.vector(dst.ty, rv);
                self.store(*dst, v);
            }
            Stmt::Assign(dst, rv) => {
                let v = self.rvalue(rv);
                // A local that is never negative: say so of what an
                // operation gives it (a copy or a count already says it).
                if let Base::Local(l) = dst.base
                    && self.non_negative[l.0 as usize]
                    && matches!(rv, Rvalue::Bin(..))
                {
                    let is = self.ins(format!("icmp sge i64 {}, 0", v.text));
                    self.m.declare("@llvm.assume", "declare void @llvm.assume(i1 noundef)".to_string());
                    self.emit(format!("call void @llvm.assume(i1 {is})"));
                }
                self.store(*dst, v);
            }
            Stmt::Copy { dst, src } => {
                let (d, s) = (self.addr(*dst), self.addr(*src));
                self.copy(&d, &s, dst.ty);
            }
            Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. } => self.poll(),
            Stmt::Call { dest, callee, args } => match callee {
                Callee::Foreign(id) | Callee::ForeignPtr(id, _) => self.c_call(*id, callee, *dest, args)?,
                Callee::Runtime(rt) => self.runtime_call(*rt, *dest, args),
                Callee::Indirect(place) if !self.devirtualize(*place, *dest, args) => {
                    self.dovy_call(callee, *dest, args)
                }
                Callee::Indirect(_) => {}
                Callee::Func(_) => self.dovy_call(callee, *dest, args),
                Callee::IndirectC(place) => {
                    let target = self.load(*place).text;
                    let vals = self.args(args);
                    let text: Vec<String> = vals.iter().map(|v| format!("{} {}", v.ty, v.text)).collect();
                    let ret = dest.map(|d| ty(d.ty));
                    let call = format!("call {} {target}({})", ret.unwrap_or("void"), text.join(", "));
                    match (ret, dest) {
                        (Some(r), Some(d)) => {
                            let v = self.ins(call);
                            self.store(*d, V::new(v, r));
                        }
                        _ => self.emit(call),
                    }
                }
            },
        }
        Ok(())
    }

    fn args(&mut self, args: &[Operand]) -> Vec<V> {
        args.iter().map(|a| self.operand(a)).collect()
    }

    /// A call through the method table of a trait type that few types
    /// implement: the address in the table is compared with each function
    /// it can be, and the one that matches is called directly, so the
    /// optimizer inlines it. Any other address is called as before. False
    /// when the call is not such a call, and nothing was written.
    fn devirtualize(&mut self, slot: Place, dest: Option<Place>, args: &[Operand]) -> bool {
        let p = self.m.program;
        if !matches!(slot.base, Base::Deref(_)) {
            return self.known_values(slot, dest, args);
        }
        let Some(targets) = sampled::table_targets(p, self.func, slot, dest, args) else { return false };
        let address = self.load(slot).text;
        let join = self.label();
        let here = self.dbg;
        for f in targets {
            let (direct, next) = (self.label(), self.label());
            let same = self.ins(format!("icmp eq ptr {address}, {}", sym(&p.function(f).symbol)));
            self.term_line(format!("br i1 {same}, label %{direct}, label %{next}"));
            self.start(&direct);
            let ran = self.shape.as_ref().map_or(0, |s| s.target(self.at.line, f));
            self.mark(ran);
            self.dovy_call(&Callee::Func(f), dest, args);
            self.term_line(format!("br label %{join}"));
            self.start(&next);
            self.mark(sampled::ELSEWHERE);
        }
        self.mark(sampled::NEVER);
        self.dovy_call(&Callee::Indirect(slot), dest, args);
        self.term_line(format!("br label %{join}"));
        self.dbg = here;
        self.start(&join);
        true
    }

    /// A call through a function value, when the program makes at most a few
    /// values of such a function: each is compared and called directly, as
    /// [`Self::devirtualize`] does, so that the order given to a queue, or
    /// what a callback does, is compiled into the loop that calls it.
    fn known_values(&mut self, slot: Place, dest: Option<Place>, args: &[Operand]) -> bool {
        const MOST: usize = 2;
        if self.m.small {
            return false;
        }
        let p = self.m.program;
        let takes: Vec<MTy> = args
            .iter()
            .map(|a| match a {
                Operand::Copy(place) | Operand::Addr(place) => place.ty,
                Operand::Const(Const::Int(_, t)) => *t,
                Operand::Const(Const::F32(_)) => MTy::F32,
                Operand::Const(Const::F64(_)) => MTy::F64,
                Operand::Const(_) => MTy::Ptr,
            })
            .collect();
        let targets = match self.m.values.get(&(takes, dest.map(|d| d.ty))) {
            Some(fs) if fs.len() <= MOST => fs.clone(),
            _ => return false,
        };
        let address = self.load(slot).text;
        let join = self.label();
        let here = self.dbg;
        for f in targets {
            let (direct, next) = (self.label(), self.label());
            let same = self.ins(format!("icmp eq ptr {address}, {}", sym(&p.function(f).symbol)));
            self.term_line(format!("br i1 {same}, label %{direct}, label %{next}, !prof !{}", self.m.likely));
            self.start(&direct);
            self.dbg = here;
            self.dovy_call(&Callee::Func(f), dest, args);
            self.term_line(format!("br label %{join}"));
            self.start(&next);
            self.mark(sampled::ELSEWHERE);
        }
        // An argument in memory is given as a copy here: its own address
        // then goes only to the functions above, and once they are inlined
        // it stays in registers.
        self.apart = true;
        self.mark(sampled::NEVER);
        self.dovy_call(&Callee::Indirect(slot), dest, args);
        self.apart = false;
        self.term_line(format!("br label %{join}"));
        self.dbg = here;
        self.start(&join);
        true
    }

    fn dovy_call(&mut self, callee: &Callee, dest: Option<Place>, args: &[Operand]) {
        let p = self.m.program;
        let (target, params): (String, Option<Vec<&str>>) = match callee {
            Callee::Func(f) => {
                let func = p.function(*f);
                let params = func.params.iter().map(|l| ty(func.locals[l.0 as usize])).collect();
                if self.form == Form::Wide && self.m.dot_wide(func) {
                    (sym(&format!("{}.wide", func.symbol)), Some(params))
                } else if self.form == Form::Only && f.0 == self.index && self.m.unfolds(func, self.index) {
                    (sym(&format!("{}.again", func.symbol)), Some(params))
                } else {
                    (sym(&func.symbol), Some(params))
                }
            }
            Callee::Indirect(place) => (self.load(*place).text, None),
            _ => unreachable!("a Dovy call"),
        };
        let ret = match callee {
            Callee::Func(f) => p.function(*f).ret,
            _ => dest.map(|d| d.ty),
        };
        let sret = ret.is_some_and(MTy::is_agg);
        let mut values = Vec::new();
        let mut made = None;
        if sret {
            let to = dest.expect("an aggregate result has a destination");
            let mut d = self.addr(to);
            if self.apart {
                let slot = self.spare_slot(to.ty);
                made = Some((d, slot.clone(), to.ty));
                d = slot;
            }
            values.push(format!("ptr {d}"));
        }
        let vals = self.args(args);
        for (i, mut v) in vals.into_iter().enumerate() {
            if self.apart
                && let Operand::Addr(place) = args[i]
            {
                let copy = self.spare_slot(place.ty);
                self.copy(&copy, &v.text, place.ty);
                v.text = copy;
            }
            // The function reads it where it is, so there it stays.
            if !self.apart
                && let Callee::Func(f) = callee
                && let Operand::Addr(place) = args[i]
                && self.m.lent[f.0 as usize].get(i) == Some(&true)
                && !lent::still(p, &self.own, *f, dest, args, i)
                && read_in_place(p.function(*f)).is_empty()
            {
                let copy = self.spare_slot(place.ty);
                self.copy(&copy, &v.text, place.ty);
                v.text = copy;
            }
            let v = match params.as_ref().and_then(|ps| ps.get(i)) {
                Some(t) => self.coerce(v, t),
                None => v,
            };
            values.push(format!("{} {}", v.ty, v.text));
        }
        let rt = dovy_ret(ret);
        let r = self.ins(format!("call {rt} {target}({})", values.join(", ")));
        match ret.filter(|t| !t.is_agg()) {
            Some(t) => {
                let failure = self.ins(format!("extractvalue {rt} {r}, 0"));
                self.check_failure(&failure);
                let v = self.ins(format!("extractvalue {rt} {r}, 1"));
                if let Some(d) = dest {
                    self.store(d, V::new(v, ty(t)));
                }
            }
            None => {
                self.check_failure(&r);
                if let Some((to, slot, t)) = made {
                    self.copy(&to, &slot, t);
                }
            }
        }
    }

    /// The parameters as the function is defined with them: what it reads
    /// where the caller has it, nothing changes meanwhile; and the storage
    /// of the caller that it changes is there from start to end, up to the
    /// last reference in it. A loop then reads the lists of `self` once,
    /// before it starts, where nothing in it writes to them.
    fn param_text(&self, params: &[String]) -> Vec<String> {
        let (func, mut out) = (self.func, params.to_vec());
        let first = usize::from(func.ret.is_some_and(MTy::is_agg));
        for (i, p) in func.params.iter().enumerate() {
            if let Some(last) = func.by_ref.get(p).and_then(|slots| slots.iter().map(|s| s.offset).max()) {
                let size = last + self.m.program.ptr_bytes;
                out[first + i] = params[first + i].replacen("ptr", &format!("ptr dereferenceable({size})"), 1);
            }
        }
        if !read_in_place(func).is_empty() {
            return out;
        }
        for (i, _) in self.m.lent[self.index as usize].iter().enumerate().filter(|(_, l)| **l) {
            let size = self.m.program.size_of(func.locals[func.params[i].0 as usize]).max(1);
            out[first + i] =
                params[first + i].replacen("ptr", &format!("ptr noalias readonly dereferenceable({size})"), 1);
        }
        out
    }

    /// A slot of its own for a value of type `t`.
    fn spare_slot(&mut self, t: MTy) -> String {
        let name = format!("%apart{}", self.spare.len());
        self.spare.push(format!("{name} = alloca [{} x i8], align 8", self.m.program.size_of(t).max(1)));
        name
    }

    fn runtime_call(&mut self, rt: RuntimeFn, dest: Option<Place>, args: &[Operand]) {
        let (params, ret) = rt.signature();
        let vals = self.args(args);
        let vals: Vec<V> = vals.into_iter().zip(params).map(|(v, t)| self.coerce(v, ty(*t))).collect();
        let text: Vec<String> = vals.iter().map(|v| format!("{}{} {}", v.ty, ext(&v.ty, false), v.text)).collect();
        if rt == RuntimeFn::Rethrow {
            self.raise(&vals[0].text);
            let dead = self.label();
            self.start(&dead);
            return;
        }
        if rt.raises() {
            // The functions that park give a failure, or null.
            let symbol = format!("{}_value", rt.symbol());
            let ps: Vec<&str> = params.iter().map(|t| ty(*t)).collect();
            self.m.runtime(&symbol, &ps, Some("ptr"), false);
            let f = self.ins(format!("call ptr {}({})", sym(&symbol), text.join(", ")));
            self.check_failure(&f);
            return;
        }
        if rt == RuntimeFn::Alloc
            && let Some(Operand::Const(Const::Int(size, _))) = args.first()
            && let Ok(size) = u32::try_from(*size)
            && dovy_mir::size_class(size) != 0
        {
            // A block of a size known here: its size class is passed, so
            // the runtime neither computes nor checks it.
            self.m.runtime("dovy_rt_alloc_class", &["i64"], Some("ptr"), false);
            let class = dovy_mir::size_class(size);
            let callee = self.m.pool_alloc();
            let v = self.ins(format!("call ptr {callee}(i64 {class})"));
            if let Some(d) = dest {
                self.store(d, V::new(v, "ptr"));
            }
            return;
        }
        if rt == RuntimeFn::Prefetch {
            // Inline: a read prefetch into every level of cache.
            let name = "@llvm.prefetch.p0";
            self.m.declare(name, format!("declare void {name}(ptr, i32, i32, i32)"));
            self.emit(format!("call void {name}(ptr {}, i32 0, i32 3, i32 1)", vals[0].text));
            return;
        }
        if rt == RuntimeFn::FfiCall && self.m.small {
            // C code runs on this stack there, so nothing changes stacks:
            // the function that makes the call is called, or inlined.
            self.emit(format!("call void {}(ptr {})", vals[0].text, vals[1].text));
            return;
        }
        let ps: Vec<&str> = params.iter().map(|t| ty(*t)).collect();
        let r = ret.map(ty);
        self.m.runtime(rt.symbol(), &ps, r, false);
        if matches!(rt, RuntimeFn::ReadBytes | RuntimeFn::AddBytes) {
            let callee = self.m.number_bytes(rt);
            if let Some(d) = dest {
                let v = self.ins(format!("call i64 {callee}({})", text.join(", ")));
                self.store(d, V::new(v, "i64"));
            } else {
                self.emit(format!("call void {callee}({})", text.join(", ")));
            }
            return;
        }
        if rt == RuntimeFn::HashMix {
            // `dovy_rt_hash_mix`, inline: it runs once per hashed field,
            // in every map lookup.
            let (h, x) = (&vals[0].text, &vals[1].text);
            let a = self.ins(format!("xor i64 {h}, {x}"));
            let out = self.fold_mul(&a, "-7046029254386353131");
            if let Some(d) = dest {
                self.store(d, V::new(out, "i64"));
            }
            return;
        }
        if matches!(rt, RuntimeFn::HashSeed | RuntimeFn::HashFinish) {
            // The process's hash keys, which the runtime sets before
            // `main` and never changes, read inline (chapter 28.3).
            self.m.declare(HASH_KEYS, format!("@{HASH_KEYS} = external global [4 x i64]"));
            let out = if rt == RuntimeFn::HashSeed {
                self.ins(format!("load i64, ptr @{HASH_KEYS}, align 8"))
            } else {
                // `dovy_rt_hash_finish`: a multiply and add with keys,
                // the upper half folded into the lower one.
                let h = &vals[0].text;
                let p1 = self.ins(format!("getelementptr inbounds i8, ptr @{HASH_KEYS}, i64 8"));
                let k1 = self.ins(format!("load i64, ptr {p1}, align 8"));
                let p2 = self.ins(format!("getelementptr inbounds i8, ptr @{HASH_KEYS}, i64 16"));
                let k2 = self.ins(format!("load i64, ptr {p2}, align 8"));
                let m = self.ins(format!("mul i64 {h}, {k1}"));
                let m = self.ins(format!("add i64 {m}, {k2}"));
                let hi = self.ins(format!("lshr i64 {m}, 32"));
                self.ins(format!("xor i64 {m}, {hi}"))
            };
            if let Some(d) = dest {
                self.store(d, V::new(out, "i64"));
            }
            return;
        }
        if !dovy_codegen::recorded_build()
            && matches!(
                rt,
                RuntimeFn::AtomicLoad
                    | RuntimeFn::AtomicStore
                    | RuntimeFn::AtomicSwap
                    | RuntimeFn::AtomicCas
                    | RuntimeFn::AtomicAdd
            )
        {
            // An element of a `List<Int>`'s block, changed by one atomic
            // instruction rather than a call (chapter 28.4); a call in a
            // program built for a recorded run (33.4).
            let (list, index) = (&vals[0].text, &vals[1].text);
            let scaled = self.ins(format!("shl i64 {index}, 3"));
            let offset = self.ins(format!("add i64 {scaled}, {}", dovy_codegen::LIST_HEAD));
            let base = self.ins(format!("inttoptr i64 {list} to ptr"));
            let at = self.ins(format!("getelementptr i8, ptr {base}, i64 {offset}"));
            let out = match rt {
                RuntimeFn::AtomicLoad => Some(self.ins(format!("load atomic i64, ptr {at} seq_cst, align 8"))),
                RuntimeFn::AtomicStore => {
                    self.emit(format!("store atomic i64 {}, ptr {at} seq_cst, align 8", vals[2].text));
                    None
                }
                RuntimeFn::AtomicSwap => {
                    Some(self.ins(format!("atomicrmw xchg ptr {at}, i64 {} seq_cst, align 8", vals[2].text)))
                }
                RuntimeFn::AtomicAdd => {
                    Some(self.ins(format!("atomicrmw add ptr {at}, i64 {} seq_cst, align 8", vals[2].text)))
                }
                _ => {
                    let pair = self.ins(format!(
                        "cmpxchg ptr {at}, i64 {}, i64 {} seq_cst seq_cst, align 8",
                        vals[2].text, vals[3].text
                    ));
                    Some(self.ins(format!("extractvalue {{ i64, i1 }} {pair}, 0")))
                }
            };
            if let (Some(d), Some(v)) = (dest, out) {
                self.store(d, V::new(v, "i64"));
            }
            return;
        }
        // A list known as one, and inside the prelude's lists the elements,
        // often lists and strings themselves, are counted with the test of
        // the runtime's flag; elsewhere mostly objects are (`counting_as`).
        let a_list = matches!(
            args.first(),
            Some(Operand::Copy(Place { base: Base::Local(l), offset: 0, .. })) if self.func.list_blocks.contains(l)
        );
        let own = !a_list
            && !wide::of_list(&self.func.symbol)
            && matches!(rt, RuntimeFn::Retain | RuntimeFn::Release | RuntimeFn::ReleaseInto);
        let helper = if self.counts_called && wide::counts(rt) { None } else { self.m.counting_as(rt, own) };
        if let Some(helper) = helper.or_else(|| self.m.reserving(rt)).or_else(|| self.m.appending(rt)) {
            self.emit(format!("call void {helper}({})", text.join(", ")));
            return;
        }
        let callee = self.m.in_bytes(rt).map_or_else(|| sym(rt.symbol()), str::to_string);
        let call = format!("call {} {callee}({})", r.unwrap_or("void"), text.join(", "));
        match (r, dest) {
            (Some(r), Some(d)) => {
                let v = self.ins(call);
                self.store(d, V::new(v, r));
            }
            _ => self.emit(call),
        }
    }

    /// A call of a C function, directly or through a pointer, with its
    /// `@Layout(C)` values passed as the platform's C convention says.
    fn c_call(
        &mut self,
        id: dovy_mir::ForeignId,
        callee: &Callee,
        dest: Option<Place>,
        args: &[Operand],
    ) -> Result<(), Error> {
        let p = self.m.program;
        let c = &p.foreigns[id.0 as usize];
        let n = c.variadic.unwrap_or(c.params.len());
        let fixed = dovy_mir::Foreign { params: c.params[..n].to_vec(), variadic: None, ..c.clone() };
        let plan = self.m.c_plan(&fixed)?;
        if c.variadic.is_some()
            && (!plan.params.iter().all(|p| matches!(p, cabi::Pass::Scalar | cabi::Pass::Enum(..)))
                || !matches!(plan.ret, cabi::Ret::None | cabi::Ret::Scalar | cabi::Ret::Enum(..)))
        {
            return Err(Error(format!(
                "`{}` is variadic and takes or gives a struct by value, which is not compiled yet",
                c.symbol
            )));
        }
        let (param_tys, ret) = self.m.planned(&plan, &fixed.params, fixed.ret);
        let mut values = Vec::new();
        if plan.ret == cabi::Ret::Sret {
            let d = self.addr(dest.expect("a struct result has a destination"));
            values.push(format!("{} {d}", param_tys[0]));
        }
        let mut k = values.len();
        for ((a, (t, signed)), pass) in args.iter().zip(&fixed.params).zip(&plan.params) {
            let v = self.operand(a);
            match pass {
                cabi::Pass::Scalar => {
                    let v = self.coerce(v, ty(*t));
                    values.push(format!("{}{} {}", v.ty, ext(&v.ty, *signed), v.text));
                    k += 1;
                }
                cabi::Pass::Parts { skip, parts } => {
                    for s in skip {
                        let zero = if is_float(ty(*s)) { "0.0" } else { "0" };
                        values.push(format!("{} {zero}", ty(*s)));
                        k += 1;
                    }
                    let tmp = self.struct_slot(*t);
                    self.copy(&tmp, &v.text, *t);
                    for (off, pt) in parts {
                        let at = self.gep(&tmp, *off);
                        let x = self.ins(format!("load {}, ptr {at}, align 1", ty(*pt)));
                        values.push(format!("{} {x}", ty(*pt)));
                        k += 1;
                    }
                }
                cabi::Pass::Stack(_) | cabi::Pass::Ref => {
                    let tmp = self.struct_slot(*t);
                    self.copy(&tmp, &v.text, *t);
                    values.push(format!("{} {tmp}", param_tys[k]));
                    k += 1;
                }
                cabi::Pass::Enum(et, signed) => {
                    let x = self.ins(format!("load {}, ptr {}, align 1", ty(*et), v.text));
                    values.push(format!("{}{} {x}", ty(*et), ext(ty(*et), *signed)));
                    k += 1;
                }
            }
        }
        // The variable arguments, already promoted as C promotes them.
        for (a, (t, signed)) in args[n..].iter().zip(&c.params[n..]) {
            let v = self.operand(a);
            let v = self.coerce(v, ty(*t));
            values.push(format!("{}{} {}", v.ty, ext(&v.ty, *signed), v.text));
        }
        let ret_ty = without_ext(&ret).to_string();
        let fn_ty = if c.variadic.is_some() {
            let fixed_tys: Vec<&str> = param_tys.iter().map(|t| t.split(' ').next().unwrap()).collect();
            let dots = if fixed_tys.is_empty() { "..." } else { ", ..." };
            format!("{ret_ty} ({}{dots})", fixed_tys.join(", "))
        } else {
            ret_ty.clone()
        };
        let target = match callee {
            Callee::ForeignPtr(_, place) => self.load(*place).text,
            _ => {
                self.m.foreign(c)?;
                sym(&c.symbol)
            }
        };
        let c_call =
            if self.func.abi == Abi::Dovy && !c.symbol.starts_with("dovyrs_leaf_") { math_call(&c.symbol) } else { "" };
        let call = format!("call {fn_ty} {target}({}){c_call}", values.join(", "));
        if ret_ty == "void" {
            self.emit(call);
            return Ok(());
        }
        let r = self.ins(call);
        let Some(d) = dest else { return Ok(()) };
        match &plan.ret {
            cabi::Ret::Scalar => self.store(d, V::new(r, ret_ty)),
            cabi::Ret::Enum(..) => {
                let at = self.addr(d);
                self.emit(format!("store {ret_ty} {r}, ptr {at}, align 1"));
            }
            cabi::Ret::Parts(parts) => {
                let tmp = self.struct_slot(d.ty);
                if parts.len() == 1 {
                    self.emit(format!("store {ret_ty} {r}, ptr {tmp}"));
                } else {
                    for (i, (off, pt)) in parts.iter().enumerate() {
                        let x = self.ins(format!("extractvalue {ret_ty} {r}, {i}"));
                        let at = self.gep(&tmp, *off);
                        self.emit(format!("store {} {x}, ptr {at}, align 1", ty(*pt)));
                    }
                }
                let dst = self.addr(d);
                self.copy(&dst, &tmp, d.ty);
            }
            cabi::Ret::None | cabi::Ret::Sret => {}
        }
        Ok(())
    }

    // ---------------------------------------------------------- rvalues

    fn rvalue(&mut self, rv: &Rvalue) -> V {
        match rv {
            Rvalue::Use(o) => self.operand(o),
            Rvalue::Splat(_) => unreachable!("a splat makes a vector"),
            Rvalue::Bin(op, num, a, b, site) => {
                let t = ty(num.mty());
                let (a, b) = (self.operand(a), self.operand(b));
                let (a, b) = (self.coerce(a, t), self.coerce(b, t));
                self.binary(*op, *num, &a.text, &b.text, *site)
            }
            Rvalue::Offset(a, b, k) => {
                let (a, b) = (self.operand(a), self.operand(b));
                let (a, b) = (self.coerce(a, "ptr"), self.coerce(b, "i64"));
                let off = self.ins(format!("mul nuw i64 {}, {k}", b.text));
                V::new(self.ins(format!("getelementptr i8, ptr {}, i64 {off}", a.text)), "ptr")
            }
            Rvalue::Un(op, num, a, site) => {
                let t = ty(num.mty());
                let a = self.operand(a);
                let a = self.coerce(a, t);
                match (op, num) {
                    (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
                    (UnOp::Neg, Num::Float { .. }) => V::new(self.ins(format!("fneg {t} {}", a.text)), t),
                    (UnOp::Neg, Num::Int { bits, signed }) => {
                        if *signed {
                            let is_min = self.ins(format!("icmp eq {t} {}, {}", a.text, int_min(*bits)));
                            self.check(&is_min, TrapKind::Overflow, *site);
                        }
                        V::new(self.ins(format!("sub {t} 0, {}", a.text)), t)
                    }
                    (UnOp::Not, _) => V::new(self.ins(format!("xor {t} {}, -1", a.text)), t),
                    (UnOp::Sqrt, Num::Float { bits }) => {
                        let f = if *bits == 32 { "f32" } else { "f64" };
                        V::new(self.ins(format!("call {t} @llvm.sqrt.{f}({t} {})", a.text)), t)
                    }
                    (UnOp::Sqrt, _) => unreachable!("the square root of a float"),
                }
            }
            Rvalue::Cast { from, to, value, site } => {
                let v = self.operand(value);
                let v = self.coerce(v, ty(from.mty()));
                self.cast(*from, *to, &v.text, *site)
            }
            Rvalue::Select(num, c, a, b) => {
                let t = ty(num.mty());
                let c = self.operand(c);
                let c = self.coerce(c, "i8").text;
                let [a, b] = [a, b].map(|o| {
                    let v = self.operand(o);
                    self.coerce(v, t).text
                });
                let c = self.ins(format!("icmp ne i8 {c}, 0"));
                V::new(self.ins(format!("select i1 {c}, {t} {a}, {t} {b}")), t)
            }
            Rvalue::Fma(num, a, b, c) => {
                let t = ty(num.mty());
                let f = if num.mty() == MTy::F32 { "f32" } else { "f64" };
                let name = format!("@llvm.fma.{f}");
                self.m.declare(&name, format!("declare {t} {name}({t}, {t}, {t})"));
                let [a, b, c] = [a, b, c].map(|o| {
                    let v = self.operand(o);
                    self.coerce(v, t).text
                });
                V::new(self.ins(format!("call {t} {name}({t} {a}, {t} {b}, {t} {c})")), t)
            }
        }
    }

    /// A vector rvalue of type `t`: every lane at once (chapter 27.5).
    fn vector(&mut self, t: MTy, rv: &Rvalue) -> V {
        let vt = ty(t);
        let MTy::Vec(lane, n) = t else { unreachable!("a vector") };
        let lt = ty(lane.mty());
        let bits = 8 * lane.size();
        match rv {
            Rvalue::Use(o) => self.operand(o),
            Rvalue::Splat(o) => {
                let s = self.operand(o);
                let s = self.coerce(s, lt);
                let one = self.ins(format!("insertelement {vt} poison, {lt} {}, i64 0", s.text));
                V::new(self.ins(format!("shufflevector {vt} {one}, {vt} poison, <{n} x i32> zeroinitializer")), vt)
            }
            Rvalue::Bin(op, num, a, b, _) if op.is_comparison() => {
                let lanes = format!("<{n} x {}>", ty(num.mty()));
                let (a, b) = (self.operand(a), self.operand(b));
                let c = self.ins(format!("{} {lanes} {}, {}", comparison(*op, *num), a.text, b.text));
                V::new(self.ins(format!("zext <{n} x i1> {c} to {vt}")), vt)
            }
            Rvalue::Select(_, c, a, b) => {
                let [c, a, b] = [c, a, b].map(|o| self.operand(o).text);
                let c = self.ins(format!("icmp ne <{n} x i8> {c}, zeroinitializer"));
                V::new(self.ins(format!("select <{n} x i1> {c}, {vt} {a}, {vt} {b}")), vt)
            }
            Rvalue::Bin(op, num, a, b, _) => {
                let (a, b) = (self.operand(a), self.operand(b));
                let name = match (op, num) {
                    (BinOp::Add, Num::Float { .. }) => "fadd",
                    (BinOp::Sub, Num::Float { .. }) => "fsub",
                    (BinOp::Mul, Num::Float { .. }) => "fmul",
                    (BinOp::Div, Num::Float { .. }) => "fdiv",
                    (BinOp::And, Num::Int { .. }) => "and",
                    (BinOp::Or, Num::Int { .. }) => "or",
                    (BinOp::Xor, Num::Int { .. }) => "xor",
                    other => unreachable!("{other:?} on a vector"),
                };
                V::new(self.ins(format!("{name} {vt} {}, {}", a.text, b.text)), vt)
            }
            Rvalue::Un(op, _, a, _) => {
                let a = self.operand(a);
                match op {
                    UnOp::Neg => V::new(self.ins(format!("fneg {vt} {}", a.text)), vt),
                    UnOp::Sqrt => {
                        let f = if bits == 32 { "f32" } else { "f64" };
                        let name = format!("@llvm.sqrt.v{n}{f}");
                        self.m.declare(&name, format!("declare {vt} {name}({vt})"));
                        V::new(self.ins(format!("call {vt} {name}({vt} {})", a.text)), vt)
                    }
                    UnOp::Not => unreachable!("`not` on a vector of floats"),
                }
            }
            Rvalue::Fma(_, a, b, c) => {
                let f = if bits == 32 { "f32" } else { "f64" };
                let name = format!("@llvm.fma.v{n}{f}");
                self.m.declare(&name, format!("declare {vt} {name}({vt}, {vt}, {vt})"));
                let [a, b, c] = [a, b, c].map(|o| self.operand(o).text);
                V::new(self.ins(format!("call {vt} {name}({vt} {a}, {vt} {b}, {vt} {c})")), vt)
            }
            other => unreachable!("{other:?} as a vector"),
        }
    }

    fn bool8(&mut self, cond: String) -> V {
        V::new(self.ins(format!("zext i1 {cond} to i8")), "i8")
    }

    fn binary(&mut self, op: BinOp, num: Num, a: &str, b: &str, site: Site) -> V {
        let t = ty(num.mty());
        match num {
            Num::Half { .. } => unreachable!("halves are written out in lowering"),
            Num::Float { .. } => {
                let arith = |name: &str| format!("{name} {t} {a}, {b}");
                match op {
                    BinOp::Add => V::new(self.ins(arith("fadd")), t),
                    BinOp::Sub => V::new(self.ins(arith("fsub")), t),
                    BinOp::Mul => V::new(self.ins(arith("fmul")), t),
                    BinOp::Div => V::new(self.ins(arith("fdiv")), t),
                    cmp => {
                        let cc = match cmp {
                            BinOp::Eq => "oeq",
                            BinOp::Ne => "une",
                            BinOp::Lt => "olt",
                            BinOp::Le => "ole",
                            BinOp::Gt => "ogt",
                            BinOp::Ge => "oge",
                            other => panic!("{other:?} on floats"),
                        };
                        let c = self.ins(format!("fcmp {cc} {t} {a}, {b}"));
                        self.bool8(c)
                    }
                }
            }
            Num::Int { bits, signed } => match op {
                BinOp::Add | BinOp::Sub
                    if const_step(op, a, b).is_some_and(|(_, c)| signed || (op == BinOp::Add) == (c >= 0)) =>
                {
                    // A constant step, as in `i += 1`: the check is a
                    // comparison of the variable with a bound, and the
                    // operation is marked as not wrapping, which loop
                    // analyses read and `with.overflow` hides from them.
                    let (x, c) = const_step(op, a, b).unwrap();
                    let (lo, hi) = int_range(bits, signed);
                    let (wrap, flag) = if signed { ("nsw", 's') } else { ("nuw", 'u') };
                    if c != 0 {
                        let (cc, bound) = if c > 0 { ("gt", hi - c) } else { ("lt", lo - c) };
                        let of = self.ins(format!("icmp {flag}{cc} {t} {x}, {bound}"));
                        self.check(&of, TrapKind::Overflow, site);
                    }
                    let r = if c >= 0 || signed {
                        format!("add {wrap} {t} {x}, {c}")
                    } else {
                        format!("sub {wrap} {t} {x}, {}", -c)
                    };
                    V::new(self.ins(r), t)
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul if site == PROVED => {
                    let name = match op {
                        BinOp::Add => "add",
                        BinOp::Sub => "sub",
                        _ => "mul",
                    };
                    let wrap = if signed { "nsw" } else { "nuw" };
                    V::new(self.ins(format!("{name} {wrap} {t} {a}, {b}")), t)
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    let name = match (op, signed) {
                        (BinOp::Add, true) => "sadd",
                        (BinOp::Add, false) => "uadd",
                        (BinOp::Sub, true) => "ssub",
                        (BinOp::Sub, false) => "usub",
                        (_, true) => "smul",
                        (_, false) => "umul",
                    };
                    let pair = self.ins(format!("call {{ {t}, i1 }} @llvm.{name}.with.overflow.{t}({t} {a}, {t} {b})"));
                    let of = self.ins(format!("extractvalue {{ {t}, i1 }} {pair}, 1"));
                    self.check(&of, TrapKind::Overflow, site);
                    V::new(self.ins(format!("extractvalue {{ {t}, i1 }} {pair}, 0")), t)
                }
                BinOp::Div | BinOp::Rem => {
                    let zero = self.ins(format!("icmp eq {t} {b}, 0"));
                    self.check(&zero, TrapKind::DivideByZero, site);
                    if !signed {
                        let name = if op == BinOp::Div { "udiv" } else { "urem" };
                        return V::new(self.ins(format!("{name} {t} {a}, {b}")), t);
                    }
                    let minus_one = self.ins(format!("icmp eq {t} {b}, -1"));
                    if op == BinOp::Div {
                        let is_min = self.ins(format!("icmp eq {t} {a}, {}", int_min(bits)));
                        let of = self.ins(format!("and i1 {is_min}, {minus_one}"));
                        self.check(&of, TrapKind::Overflow, site);
                        V::new(self.ins(format!("sdiv {t} {a}, {b}")), t)
                    } else {
                        // `x % -1` is 0, as `x % 1`; the machine instruction
                        // would fault for the most negative `x`.
                        let d = self.ins(format!("select i1 {minus_one}, {t} 1, {t} {b}"));
                        V::new(self.ins(format!("srem {t} {a}, {d}")), t)
                    }
                }
                BinOp::Shl | BinOp::Shr => {
                    let out = self.ins(format!("icmp uge {t} {b}, {bits}"));
                    self.check(&out, TrapKind::ShiftOutOfRange, site);
                    let name = match (op, signed) {
                        (BinOp::Shl, _) => "shl",
                        (_, true) => "ashr",
                        (_, false) => "lshr",
                    };
                    V::new(self.ins(format!("{name} {t} {a}, {b}")), t)
                }
                BinOp::And => V::new(self.ins(format!("and {t} {a}, {b}")), t),
                BinOp::Or => V::new(self.ins(format!("or {t} {a}, {b}")), t),
                BinOp::Xor => V::new(self.ins(format!("xor {t} {a}, {b}")), t),
                BinOp::AddWrap => V::new(self.ins(format!("add {t} {a}, {b}")), t),
                BinOp::SubWrap => V::new(self.ins(format!("sub {t} {a}, {b}")), t),
                BinOp::MulWrap => V::new(self.ins(format!("mul {t} {a}, {b}")), t),
                cmp => {
                    let cc = match (cmp, signed) {
                        (BinOp::Eq, _) => "eq",
                        (BinOp::Ne, _) => "ne",
                        (BinOp::Lt, true) => "slt",
                        (BinOp::Lt, false) => "ult",
                        (BinOp::Le, true) => "sle",
                        (BinOp::Le, false) => "ule",
                        (BinOp::Gt, true) => "sgt",
                        (BinOp::Gt, false) => "ugt",
                        (BinOp::Ge, true) => "sge",
                        (_, _) => "uge",
                    };
                    let c = self.ins(format!("icmp {cc} {t} {a}, {b}"));
                    self.bool8(c)
                }
            },
        }
    }

    fn cast(&mut self, from: Num, to: Num, v: &str, site: Site) -> V {
        let to_ty = ty(to.mty());
        let from_ty = ty(from.mty());
        let lossy = TrapKind::LossyConversion;
        match (from, to) {
            (Num::Half { .. }, _) | (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
            (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
                let wide = match (fb < 64, fs) {
                    (false, _) => v.to_string(),
                    (true, true) => self.ins(format!("sext {from_ty} {v} to i64")),
                    (true, false) => self.ins(format!("zext {from_ty} {v} to i64")),
                };
                let (tmin, tmax) = int_range(tb, ts);
                let (fmin, fmax) = int_range(fb, fs);
                if fs {
                    if tmin > fmin {
                        let low = self.ins(format!("icmp slt i64 {wide}, {}", tmin as i64));
                        self.check(&low, lossy, site);
                    }
                    if tmax < fmax {
                        let high = self.ins(format!("icmp sgt i64 {wide}, {}", tmax as i64));
                        self.check(&high, lossy, site);
                    }
                } else if tmax < fmax {
                    let high = self.ins(format!("icmp ugt i64 {wide}, {}", tmax as i64));
                    self.check(&high, lossy, site);
                }
                if tb < 64 {
                    V::new(self.ins(format!("trunc i64 {wide} to {to_ty}")), to_ty)
                } else {
                    V::new(wide, "i64")
                }
            }
            (Num::Int { bits, signed }, Num::Float { .. }) => {
                let wide = match (bits < 64, signed) {
                    (false, _) => v.to_string(),
                    (true, true) => self.ins(format!("sext {from_ty} {v} to i64")),
                    (true, false) => self.ins(format!("zext {from_ty} {v} to i64")),
                };
                let op = if signed { "sitofp" } else { "uitofp" };
                V::new(self.ins(format!("{op} i64 {wide} to {to_ty}")), to_ty)
            }
            (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
                // Fails for NaN, for a fraction and for a value out of range.
                let x = if fb == 32 { self.ins(format!("fpext float {v} to double")) } else { v.to_string() };
                let t = self.ins(format!("call double @llvm.trunc.f64(double {x})"));
                let frac = self.ins(format!("fcmp une double {t}, {x}"));
                self.check(&frac, lossy, site);
                let (lo, hi) = if signed {
                    (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
                } else {
                    (0.0, 2f64.powi(bits as i32))
                };
                let below = self.ins(format!("fcmp olt double {x}, {}", float_const(lo)));
                let above = self.ins(format!("fcmp oge double {x}, {}", float_const(hi)));
                let out = self.ins(format!("or i1 {below}, {above}"));
                self.check(&out, lossy, site);
                let op = if signed { "fptosi" } else { "fptoui" };
                let r = self.ins(format!("{op} double {x} to i64"));
                if bits < 64 { V::new(self.ins(format!("trunc i64 {r} to {to_ty}")), to_ty) } else { V::new(r, "i64") }
            }
            (Num::Float { bits: 32 }, Num::Float { .. }) => {
                V::new(self.ins(format!("fpext float {v} to double")), "double")
            }
            (Num::Float { .. }, Num::Float { .. }) => {
                // Rounds to the nearest `f32`; fails only when it is too large.
                let r = self.ins(format!("fptrunc double {v} to float"));
                let ar = self.ins(format!("call float @llvm.fabs.f32(float {r})"));
                let av = self.ins(format!("call double @llvm.fabs.f64(double {v})"));
                let r_inf = self.ins(format!("fcmp oeq float {ar}, {}", float_const(f64::INFINITY)));
                let v_fin = self.ins(format!("fcmp olt double {av}, {}", float_const(f64::INFINITY)));
                let over = self.ins(format!("and i1 {r_inf}, {v_fin}"));
                self.check(&over, lossy, site);
                V::new(r, "float")
            }
        }
    }

    // ------------------------------------------------------ terminators

    fn term(&mut self, t: &Terminator) -> Result<(), Error> {
        match t {
            Terminator::Goto(b) => self.term_line(format!("br label %b{}", b.0)),
            Terminator::Branch { cond, then, els } => {
                let c = self.operand(cond);
                let c = self.coerce(c, "i8");
                let set = self.ins(format!("icmp ne i8 {}, 0", c.text));
                self.term_line(format!("br i1 {set}, label %b{}, label %b{}", then.0, els.0));
            }
            Terminator::Return => self.ret(),
            Terminator::Fail { message, site } => {
                self.m.runtime("dovy_rt_fail_value", &["ptr", "ptr", "i64", "ptr", "i32"], Some("ptr"), true);
                self.mark(sampled::NEVER);
                let m = self.operand(message);
                let args = self.site_args(*site);
                let f = self.ins(format!("call nonnull ptr @dovy_rt_fail_value(ptr {}, {args}) #2", m.text));
                self.raise(&f);
            }
            Terminator::Trap { kind, site } => {
                self.mark(sampled::NEVER);
                self.trap(*kind, *site);
            }
            Terminator::Unreachable => self.term_line("unreachable".into()),
        }
        Ok(())
    }

    fn ret(&mut self) {
        let func = self.func;
        let result = match (func.ret, func.ret_local) {
            (Some(t), Some(r)) => Some((t, r)),
            _ => None,
        };
        if let Some(plan) = self.c_plan.clone() {
            match (&plan.ret, result) {
                (cabi::Ret::Parts(parts), Some((t, r))) => {
                    let tmp = self.struct_slot(t);
                    self.copy(&tmp, &Self::local(r), t);
                    if parts.len() == 1 {
                        let x = self.ins(format!("load {}, ptr {tmp}", ty(parts[0].1)));
                        self.term_line(format!("ret {} {x}", ty(parts[0].1)));
                    } else {
                        let tys: Vec<&str> = parts.iter().map(|(_, t)| ty(*t)).collect();
                        let st = format!("{{ {} }}", tys.join(", "));
                        let mut acc = "poison".to_string();
                        for (i, (off, pt)) in parts.iter().enumerate() {
                            let at = self.gep(&tmp, *off);
                            let x = self.ins(format!("load {}, ptr {at}, align 1", ty(*pt)));
                            acc = self.ins(format!("insertvalue {st} {acc}, {} {x}, {i}", ty(*pt)));
                        }
                        self.term_line(format!("ret {st} {acc}"));
                    }
                    return;
                }
                (cabi::Ret::Enum(et, _), Some((_, r))) => {
                    let x = self.ins(format!("load {}, ptr {}", ty(*et), Self::local(r)));
                    self.term_line(format!("ret {} {x}", ty(*et)));
                    return;
                }
                (cabi::Ret::Sret, Some((t, r))) => {
                    let dst = self.sret.clone().expect("a hidden result parameter");
                    self.copy(&dst, &Self::local(r), t);
                    self.term_line("ret void".into());
                    return;
                }
                _ => {}
            }
        }
        match (func.abi, result) {
            (Abi::Dovy, Some((t, r))) if t.is_agg() => {
                let dst = self.sret.clone().expect("a hidden result parameter");
                self.give(&dst, &Self::local(r), t);
                self.term_line("ret ptr null".into());
            }
            (Abi::Dovy, Some((t, r))) => {
                let v = self.load(Place::local(r, t));
                let v = self.coerce(v, ty(t));
                self.exit_with("null", &v.text);
            }
            (Abi::Dovy, None) => self.term_line("ret ptr null".into()),
            (Abi::C, Some((t, r))) if t.is_agg() => {
                let dst = self.sret.clone().expect("a hidden result parameter");
                self.copy(&dst, &Self::local(r), t);
                self.term_line("ret void".into());
            }
            (Abi::C, Some((t, r))) => {
                let v = self.load(Place::local(r, t));
                self.term_line(format!("ret {} {}", v.ty, v.text));
            }
            (Abi::C, None) => self.term_line("ret void".into()),
        }
    }
}

/// Add the integer of `size` bytes at `at` to `parts` (`FnGen::parts`).
fn add_whole(parts: &mut Vec<(u32, u32, &'static str)>, at: u32, size: u32) -> bool {
    match size {
        1 => add_part(parts, at, 1, "i8"),
        2 => add_part(parts, at, 2, "i16"),
        4 => add_part(parts, at, 4, "i32"),
        8 => add_part(parts, at, 8, "i64"),
        _ => false,
    }
}

/// Add a scalar to `parts`, which stay in the order of their offsets. What
/// two variants of an enum hold at one place is one part.
fn add_part(parts: &mut Vec<(u32, u32, &'static str)>, at: u32, size: u32, ty: &'static str) -> bool {
    let i = parts.partition_point(|p| p.0 < at);
    let full = parts.len() == 6;
    match parts.get_mut(i).filter(|p| p.0 == at) {
        Some(p) if p.1 != size => return false,
        Some(p) if p.2 == ty || p.2 == "ptr" => {}
        Some(p) => {
            p.2 = match size {
                _ if ty == "ptr" => "ptr",
                4 => "i32",
                _ => "i64",
            }
        }
        None if full => return false,
        None => parts.insert(i, (at, size, ty)),
    }
    true
}

/// For `x + c`, `c + x` or `x - c` with a constant `c`: the variable
/// operand and the constant step added to it. `x - MIN` has no step.
fn const_step<'a>(op: BinOp, a: &'a str, b: &'a str) -> Option<(&'a str, i128)> {
    let lit = |s: &str| s.parse::<i128>().ok();
    match (op, lit(a), lit(b)) {
        (_, Some(_), Some(_)) => None,
        (BinOp::Add, None, Some(c)) => Some((a, c)),
        (BinOp::Add, Some(c), None) => Some((b, c)),
        (BinOp::Sub, None, Some(c)) if c != i64::MIN as i128 => Some((a, -c)),
        _ => None,
    }
}

fn int_min(bits: u8) -> i64 {
    if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) }
}

/// The range of an integer type, as `i128`.
fn int_range(bits: u8, signed: bool) -> (i128, i128) {
    if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) }
}
