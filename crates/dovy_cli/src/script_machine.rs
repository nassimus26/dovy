// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The in-process engine of `std/script` (chapter 31.10, stage 2): the
//! whole MIR of a checked script as a flat register code, which
//! `std/script/machine.dovy` runs in the host's process.
//!
//! A call has a memory of its own, a run of bytes the code reaches by
//! offsets the machine checks. It starts with an image made here: the
//! program's constants, its method tables and type descriptions. A
//! function's scalars are registers; what has an address (strings, values,
//! captured scalars) is in the call's frame, whose address register 0
//! holds. The functions of the runtime are the machine's own, by number
//! (`runtime`): the one it does not have is `UNSUP`, where the call starts
//! again in the worker.
//!
//! The numbers of the operations, of the runtime's functions and the
//! layout of a function's header are the two files' agreement: a change
//! takes a new `VERSION`, and a host of another version does without.

use std::collections::HashMap;
use std::fmt::Write as _;

use dovy_mir::{
    Abi, Base, BinOp, Callee, Const, FuncId, Function, LocalId, MTy, Num, Operand, PROVED, Place, Program, RuntimeFn,
    Rvalue, Site, Statement, Stmt, TableEntry, Terminator, UnOp,
};
use serde_json::{Value, json};

pub const VERSION: i64 = 2;

/// Where the image starts in a call's memory: address 0 is null.
const IMAGE: i64 = 64;
/// The runtime's numbers from here on are the host's functions.
const HOSTED: i32 = 200;
/// The address of function `i` is this plus `i`.
const FUNCS: i64 = 1 << 40;

macro_rules! ops {
    ($($name:ident = $n:expr;)*) => { $(#[allow(dead_code, reason = "some are reached from the first of their row")] const $name: i32 = $n;)* };
}

ops! {
    MOV = 0; MOVI = 1; ADD = 2; ADDI = 3; SUB = 4; MUL = 5; MULI = 6; ADDW = 7; ADDWI = 8; SUBW = 9; ADDU = 10;
    AND = 11; ANDI = 12; OR = 13; XOR = 14; SHLI = 15; SHRI = 16; LOW = 17; EQ = 18; EQI = 19; NEI = 20;
    LT = 21; FADD = 22; FSUB = 23; FMUL = 24; OFFS = 25; LD8 = 26; LD32 = 27; LD64 = 28; ST8 = 29; ST32 = 30;
    ST64 = 31; LDX8 = 32; LDX64 = 33; STX8 = 34; STX64 = 35; COPY = 36; JMP = 37; LOOP = 38; JNZ = 39; JZ = 40;
    JEQ = 41; JNE = 42; JLT = 43; JLE = 44; JGT = 45; JGE = 46; JEQI = 47; JNEI = 48; JLTI = 49; JLEI = 50;
    JGTI = 51; JGEI = 52; LEN = 53; CALL = 54; RT = 55; RET = 56; RETV = 57; RESV = 101; HASHF = 100; RETAIN = 60;
    RELEASE = 61; MULW = 102; FDIV = 63; ITOF = 64; SELECT = 65; CALLI = 66; FLT = 67; DIV = 68; REM = 69;
    NE = 70; LE = 71; GT = 72; GE = 73; LTI = 74; LEI = 75; GTI = 76; GEI = 77; ULT = 78; ULE = 79; FEQ = 80;
    FNE = 81; FLE = 82; FGT = 83; FGE = 84; BIN = 85; NEG = 86; UN = 87; CAST = 88; FTOI = 89; FMA = 90;
    LD16 = 91; ST16 = 92; FAIL = 93; TRAP = 94; UNSUP = 95; MATH = 96; FIND = 97;
    PUT = 98; FILL = 99; NEXT = 59; NEXTI = 58; REMI = 62; DIVI = 103;
}

/// The number of a function of the runtime, or None for one the machine
/// does not have.
fn runtime(r: RuntimeFn) -> Option<i32> {
    use RuntimeFn as R;
    Some(match r {
        R::Print => 0,
        R::Concat | R::ConcatGrow => 1,
        R::Concat3 => 2,
        R::Concat4 | R::ConcatGrow4 => 3,
        R::FmtI64 => 4,
        R::FmtU64 => 5,
        R::FmtI64In => 6,
        R::FmtU64In => 7,
        R::FmtHex => 8,
        R::FmtF64 => 9,
        R::FmtF32 => 10,
        R::FmtBool => 11,
        R::FmtChar => 12,
        R::StrEq => 13,
        R::StrCmp => 14,
        R::StrCount => 15,
        R::StrSlice => 16,
        R::StrFind => 17,
        R::StrFromBytes => 18,
        R::StrAsciiState => 19,
        R::StrAsciiCase => 20,
        R::StrCuts => 21,
        R::SplitInto => 22,
        R::StrToFloat => 23,
        R::SortStrs => 24,
        R::OrderStrs => 25,
        R::CompareBytes => 26,
        R::AppendBytes => 27,
        R::AppendWords => 28,
        R::ReadBytes => 29,
        R::AddBytes => 30,
        R::Crc32c => 31,
        R::Rehash => 32,
        R::CopyBytes => 33,
        R::Alloc => 34,
        R::RemF64 => 35,
        R::RemF32 => 36,
        R::Retain => 37,
        R::Release | R::ReleaseInto | R::ReleaseExact => 38,
        R::RetainStr => 39,
        R::ReleaseStr => 40,
        R::RetainDyn => 41,
        R::ReleaseDyn => 42,
        R::ListReserve => 43,
        R::HashMix => 44,
        R::HashStr => 45,
        R::HashF64 => 46,
        R::HashSeed => 47,
        R::HashFinish => 48,
        R::WeakRetain => 49,
        R::WeakRelease => 50,
        R::WeakLoad => 51,
        R::WeakPeek => 52,
        R::IsA => 53,
        R::Rethrow => 54,
        R::FailureText => 55,
        R::CloseFailed => 56,
        R::Suppress => 57,
        R::ErrStart => 58,
        R::ErrPass => 59,
        R::ErrTrace => 60,
        R::OnceBegin => 61,
        R::OnceDone => 62,
        R::OnceFail => 63,
        R::OnceFailed => 64,
        R::OnceFailure => 65,
        R::OnceValue => 66,
        R::MonitorEnter => 67,
        R::MonitorExit => 68,
        R::MonitorEnterPair | R::MonitorEnterOrder => 69,
        R::MonitorExitPair => 70,
        R::ContextGet => 71,
        R::ContextSwap => 72,
        R::FiberScopeGet => 73,
        R::FiberScopeSwap => 74,
        R::ReadLine => 75,
        R::PrintError => 76,
        R::Now | R::CpuNow => 77,
        R::WallNow => 78,
        R::CatchEnter => 79,
        R::AtomicLoad => 80,
        R::AtomicStore => 81,
        R::AtomicSwap => 82,
        R::AtomicCas => 83,
        R::AtomicAdd => 84,
        R::WordOf | R::WordRef => 85,
        R::WordRelease => 86,
        R::EffectNew => 87,
        R::TasksFailing => 88,
        // `(task, offset)`: with no task to wait for.
        R::TaskWait => 89,
        R::TaskFailure => 90,
        R::ArgCount => 91,
        R::ArgAt => 92,
        R::FfiCall => 93,
        R::BufferHold => 94,
        R::BufferRelease => 95,
        R::Stripe => 96,
        // Nothing to do where one fiber runs.
        R::Poll
        | R::UseCycles
        | R::MainEnd
        | R::Prefetch
        | R::HandOver
        | R::Shield
        | R::CatchLeave
        | R::CheckCancelled
        | R::Cover => 97,
        R::EpochEnter => 98,
        R::EpochLeave => 99,
        R::WordRetire => 100,
        R::StrHasAt => 101,
        R::TurnBytes => 102,
        R::StrJoin => 103,
        R::QuoteBytes => 104,
        R::IntBytes => 105,
        _ => return None,
    })
}

/// The functions of the C math library, by the prelude's names.
const MATHS: [&str; 28] = [
    "exp", "exp2", "expm1", "log", "log2", "log10", "log1p", "sin", "cos", "tan", "asin", "acos", "atan", "sinh",
    "cosh", "tanh", "asinh", "acosh", "atanh", "cbrt", "floor", "ceil", "round", "trunc", "fabs", "pow", "atan2",
    "hypot",
];

fn bits_of(t: MTy) -> u32 {
    match t {
        MTy::I8 => 8,
        MTy::I16 => 16,
        MTy::I32 | MTy::F32 => 32,
        _ => 64,
    }
}

/// A number's kind in one integer: its bits, 256 when signed, 512 for a
/// float.
fn kind(n: Num) -> i32 {
    match n {
        Num::Int { bits, signed } => i32::from(bits) | if signed { 256 } else { 0 },
        Num::Float { bits } => i32::from(bits) | 512,
        Num::Half { .. } => 0,
    }
}

/// Where the constants are in the image.
struct Image {
    words: Vec<i64>,
    data: Vec<i64>,
    vtables: Vec<i64>,
    infos: Vec<i64>,
    globals: i64,
}

impl Image {
    /// Bytes that nothing reaches take no place: one of them can name the
    /// folder of the process that compiles, and the file of a built script
    /// is the same wherever it is made. Tables keep theirs, as zeros.
    fn new(p: &Program, used: &crate::script_inline::Used) -> Image {
        let mut im = Image { words: Vec::new(), data: Vec::new(), vtables: Vec::new(), infos: Vec::new(), globals: 0 };
        for (bytes, used) in p.data.iter().zip(&used.data) {
            let at = im.next();
            im.data.push(at);
            if !*used {
                continue;
            }
            for c in bytes.chunks(8) {
                let mut w = [0u8; 8];
                w[..c.len()].copy_from_slice(c);
                im.words.push(i64::from_le_bytes(w));
            }
            if bytes.is_empty() {
                im.words.push(0);
            }
        }
        for (vt, used) in p.vtables.iter().zip(&used.vtables) {
            let at = im.next();
            im.vtables.push(at);
            if !used {
                im.words.extend(std::iter::repeat_n(0, vt.funcs.len() + 2));
                continue;
            }
            im.words.extend([vt.type_id as i64, i64::from(vt.obj_offset)]);
            im.words.extend(vt.funcs.iter().map(|f| address(*f)));
        }
        let mut at = im.next();
        for info in &p.type_infos {
            im.infos.push(at);
            at += 8 * (i64::from(dovy_mir::TYPE_INFO_WORDS) + info.methods.len() as i64);
        }
        for (info, used) in p.type_infos.iter().zip(&used.infos) {
            if !used {
                im.words.extend(std::iter::repeat_n(0, info.methods.len() + dovy_mir::TYPE_INFO_WORDS as usize));
                continue;
            }
            let f = |x: Option<FuncId>| x.map_or(0, address);
            let parent = info.parent.map_or(0, |t| im.infos[t.0 as usize]);
            let flags = i64::from(info.cyclic) | i64::from(info.shallow) << 1;
            im.words.extend([f(info.drop), f(info.trace), flags, f(info.close), parent]);
            for m in &info.methods {
                let v = match m {
                    TableEntry::Func(f) => address(*f),
                    TableEntry::VTable(v) => im.vtables[v.0 as usize],
                };
                im.words.push(v);
            }
        }
        im.globals = im.next();
        im
    }

    fn next(&self) -> i64 {
        IMAGE + 8 * self.words.len() as i64
    }
}

fn address(f: FuncId) -> i64 {
    FUNCS + i64::from(f.0)
}

/// Where a local is: a register, or bytes of the frame.
#[derive(Clone, Copy, PartialEq)]
enum Home {
    Reg(i32),
    Frame(u32),
}

struct Emit<'p> {
    p: &'p Program,
    im: &'p Image,
    f: &'p Function,
    code: Vec<i32>,
    homes: Vec<Home>,
    /// How often each local is read.
    uses: Vec<u32>,
    /// The first of the registers a statement may use for itself.
    temps: i32,
    used: i32,
    most: i32,
    /// `[pc, file, line, handler, site]`, from `pc` on.
    places: Vec<[i64; 5]>,
    /// Jumps to patch: where, and the block.
    patches: Vec<(usize, u32)>,
    starts: Vec<i32>,
    block: u32,
    /// Where the code ended when a local was last stepped by a constant.
    stepped: usize,
    /// Blocks that end by reading a list's length when there is a list
    /// (`x = 0`, then `x = p.len` in a block of its own): the block of the
    /// read, `x`, `p` and the length's place. One instruction does both.
    lengths: HashMap<u32, (u32, LocalId, LocalId, u32)>,
    /// The numbers that calls are given, for the whole program.
    pool: &'p mut Pool,
}

/// The constants arguments are read from.
#[derive(Default)]
struct Pool {
    values: Vec<i64>,
    ids: HashMap<i64, i32>,
}

impl Pool {
    /// The constant as an argument: `-1 - i`.
    fn id(&mut self, v: i64) -> i32 {
        *self.ids.entry(v).or_insert_with(|| {
            self.values.push(v);
            -(self.values.len() as i32)
        })
    }
}

/// The search of a map for an `Int` or a `String` (`FIND`), or the entry it
/// is given when it has room (`PUT`, with where the value is in a pair and
/// whether it is a text), which are instructions: the prelude's code is
/// called after the second for the rest.
struct MapStep {
    text: i32,
    size: i32,
    put: Option<(i32, i32)>,
}

fn map_step(p: &Program, f: &Function) -> Option<MapStep> {
    let of = |s: &str| f.name.strip_prefix(s).and_then(|n| n.strip_suffix('>'));
    let (types, puts) = of("Map.find<").map(|t| (t, false)).or_else(|| of("Map.put<").map(|t| (t, true)))?;
    let text = i32::from(types.starts_with("String, "));
    if text == 0 && !types.starts_with("Int, ") {
        return None;
    }
    let name = format!("({types})");
    let l = p.layouts.iter().find(|l| l.name == name)?;
    let [key, value] = &l.fields[..] else { return None };
    if key.offset != 0 || value.offset as i32 != 8 + 8 * text {
        return None;
    }
    let put = match types.split_once(", ")?.1 {
        _ if !puts => None,
        "Int" | "f64" => Some((0, value.offset as i32)),
        "String" => Some((1, value.offset as i32)),
        _ => return None,
    };
    Some(MapStep { text, size: l.size as i32, put })
}

/// The blocks of `f` that only read a length, by the block before each.
fn lengths(f: &Function) -> HashMap<u32, (u32, LocalId, LocalId, u32)> {
    let mut ways = vec![0; f.blocks.len()];
    for b in &f.blocks {
        match &b.term {
            Terminator::Goto(t) => ways[t.0 as usize] += 1,
            Terminator::Branch { then, els, .. } => {
                ways[then.0 as usize] += 1;
                ways[els.0 as usize] += 1;
            }
            _ => {}
        }
        for t in b.stmts.iter().filter_map(|s| s.unwind).chain(b.unwind) {
            ways[t.0 as usize] += 2;
        }
    }
    let mut out = HashMap::new();
    for (i, b) in f.blocks.iter().enumerate() {
        let Terminator::Branch { cond: Operand::Copy(c), then, els } = &b.term else { continue };
        let read = &f.blocks[then.0 as usize];
        let Some(Stmt::Assign(
            d,
            Rvalue::Bin(BinOp::Ne, Num::Int { bits: 64, .. }, Operand::Copy(p), Operand::Const(Const::Int(0, _)), _),
        )) = b.stmts.last().map(|s| &s.kind)
        else {
            continue;
        };
        if d != c || ways[then.0 as usize] != 1 || !matches!(read.term, Terminator::Goto(t) if t == *els) {
            continue;
        }
        let [Statement { kind: Stmt::Assign(x, Rvalue::Use(Operand::Copy(from))), .. }] = &read.stmts[..] else {
            continue;
        };
        let (Base::Local(x), Base::Local(p), Base::Deref(q)) = (x.base, p.base, from.base) else { continue };
        let zero = |s: &Stmt| matches!(s, Stmt::Assign(Place { base: Base::Local(l), offset: 0, .. }, Rvalue::Use(Operand::Const(Const::Int(0, _)))) if *l == x);
        // Set to zero here, and only read after the branch.
        let set = b.stmts.iter().rposition(|s| zero(&s.kind));
        let quiet = set.is_some_and(|k| {
            b.stmts[k + 1..].iter().all(|s| {
                let mut named = false;
                places_of(&s.kind, &mut |pl, _| named |= pl.base == Base::Local(x));
                !named
            })
        });
        if p == q && x != p && quiet && bits_of(from.ty) == 64 && bits_of(f.locals[x.0 as usize]) == 64 {
            out.insert(i as u32, (then.0, x, p, from.offset));
        }
    }
    out
}

fn vector(t: MTy) -> bool {
    matches!(t, MTy::Agg(_) | MTy::Vec(..))
}

/// Every place of a statement or terminator, as read or written.
fn places_of(s: &Stmt, f: &mut dyn FnMut(&Place, bool)) {
    let mut op = |o: &Operand, addr_too: bool| match o {
        Operand::Copy(p) => f(p, false),
        Operand::Addr(p) => f(p, addr_too),
        Operand::Const(_) => {}
    };
    match s {
        Stmt::Assign(d, rv) => {
            match rv {
                Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Splat(a) | Rvalue::Cast { value: a, .. } => {
                    op(a, true)
                }
                Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                    op(a, true);
                    op(b, true);
                }
                Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                    op(a, true);
                    op(b, true);
                    op(c, true);
                }
            }
            f(d, false);
        }
        Stmt::Copy { dst, src } => {
            f(dst, true);
            f(src, true);
        }
        Stmt::Call { dest, callee, args } => {
            for a in args {
                op(a, true);
            }
            if let Callee::Indirect(p) | Callee::IndirectC(p) | Callee::ForeignPtr(_, p) = callee {
                f(p, false);
            }
            if let Some(d) = dest {
                f(d, vector(d.ty));
            }
        }
    }
}

impl<'p> Emit<'p> {
    fn new(p: &'p Program, im: &'p Image, f: &'p Function, pool: &'p mut Pool) -> Emit<'p> {
        let mut in_frame: Vec<bool> = f.locals.iter().map(|t| vector(*t)).collect();
        let mut uses = vec![0u32; f.locals.len()];
        let mut see = |pl: &Place, address: bool| match pl.base {
            Base::Local(l) => {
                uses[l.0 as usize] += 1;
                let own = f.locals[l.0 as usize];
                if address || pl.offset != 0 || bits_of(own) != bits_of(pl.ty) || vector(pl.ty) {
                    in_frame[l.0 as usize] = true;
                }
            }
            Base::Deref(l) => uses[l.0 as usize] += 1,
        };
        for b in &f.blocks {
            for s in &b.stmts {
                match dovy_mir::vector::lanes(&s.kind) {
                    Some(lanes) => lanes.iter().for_each(|k| places_of(k, &mut see)),
                    None => places_of(&s.kind, &mut see),
                }
            }
            match &b.term {
                Terminator::Branch { cond: Operand::Copy(p), .. } => see(p, false),
                Terminator::Fail { message: Operand::Copy(p), .. } => see(p, false),
                Terminator::Fail { message: Operand::Addr(p), .. } => see(p, true),
                _ => {}
            }
        }
        // The end of a function reads its result, a handler its failure.
        for l in f.ret_local.iter().chain(f.exn.iter()) {
            uses[l.0 as usize] += 1;
        }
        // Register 0 is the frame's address, then the parameters in order.
        let hidden = i32::from(returns_through(f));
        let mut next = 1 + hidden + f.params.len() as i32;
        let mut frame = 0u32;
        let mut homes = Vec::new();
        for (i, t) in f.locals.iter().enumerate() {
            homes.push(if in_frame[i] {
                let size = p.size_of(*t).max(8);
                let at = frame;
                frame += size.div_ceil(8) * 8;
                Home::Frame(at)
            } else if let Some(k) = f.params.iter().position(|l| l.0 as usize == i) {
                Home::Reg(1 + hidden + k as i32)
            } else {
                next += 1;
                Home::Reg(next - 1)
            });
        }
        Emit {
            p,
            im,
            f,
            code: Vec::new(),
            homes,
            uses,
            temps: next,
            used: next,
            most: next,
            places: Vec::new(),
            patches: Vec::new(),
            starts: Vec::new(),
            block: 0,
            stepped: 0,
            lengths: lengths(f),
            pool,
        }
    }

    fn frame(&self) -> i64 {
        let mut size = 0;
        for (i, h) in self.homes.iter().enumerate() {
            if let Home::Frame(at) = h {
                size = size.max(i64::from(*at) + i64::from(self.p.size_of(self.f.locals[i]).max(8).div_ceil(8) * 8));
            }
        }
        size
    }

    fn temp(&mut self) -> i32 {
        self.used += 1;
        self.most = self.most.max(self.used);
        self.used - 1
    }

    fn put(&mut self, words: &[i32]) {
        self.code.extend_from_slice(words);
    }

    fn jump(&mut self, block: u32) {
        self.patches.push((self.code.len(), block));
        self.code.push(0);
    }

    /// The register and offset a place is reached by.
    fn base(&mut self, p: &Place) -> (i32, i32) {
        match p.base {
            Base::Local(l) => match self.homes[l.0 as usize] {
                Home::Frame(at) => (0, (at + p.offset) as i32),
                // Asked for only through an address, which puts the local
                // in the frame.
                Home::Reg(r) => (r, p.offset as i32),
            },
            Base::Deref(l) => (self.local(l), p.offset as i32),
        }
    }

    /// The register that holds a pointer local.
    fn local(&mut self, l: LocalId) -> i32 {
        match self.homes[l.0 as usize] {
            Home::Reg(r) => r,
            Home::Frame(at) => {
                let t = self.temp();
                self.put(&[LD64, t, 0, at as i32]);
                t
            }
        }
    }

    fn load(&mut self, d: i32, p: &Place) {
        let (r, off) = self.base(p);
        let op = match bits_of(p.ty) {
            8 => LD8,
            16 => LD16,
            32 => LD32,
            _ => LD64,
        };
        self.put(&[op, d, r, off]);
    }

    /// The register of a place, when it is a local of its own.
    fn own(&self, p: &Place) -> Option<i32> {
        match p.base {
            Base::Local(l) => match self.homes[l.0 as usize] {
                Home::Reg(r) => Some(r),
                Home::Frame(_) => None,
            },
            Base::Deref(_) => None,
        }
    }

    fn constant(&self, c: &Const) -> Option<i64> {
        Some(match *c {
            Const::Int(v, t) => match bits_of(t) {
                64 => v,
                n => v & ((1 << n) - 1),
            },
            Const::F32(x) => i64::from(x.to_bits()),
            Const::F64(x) => x.to_bits() as i64,
            Const::Data(d) => self.im.data[d.0 as usize],
            Const::DataAt(d, off) => self.im.data[d.0 as usize] + i64::from(off),
            Const::VTable(v) => self.im.vtables[v.0 as usize],
            Const::FuncAddr(g) => address(g),
            Const::TypeInfo(t) => self.im.infos[t.0 as usize],
            Const::Global(i) => self.im.globals + i64::from(i) * i64::from(dovy_mir::GLOBAL_BYTES),
            Const::ForeignAddr(_) => return None,
        })
    }

    fn set(&mut self, d: i32, v: i64) {
        self.put(&[MOVI, d, v as i32, (v >> 32) as i32]);
    }

    /// Puts an operand in the register `d`.
    fn into(&mut self, d: i32, o: &Operand) {
        match o {
            Operand::Copy(p) => match self.own(p) {
                Some(r) if r == d => {}
                Some(r) => self.put(&[MOV, d, r]),
                None => self.load(d, p),
            },
            Operand::Addr(p) => {
                let (r, off) = self.base(p);
                if off == 0 { self.put(&[MOV, d, r]) } else { self.put(&[ADDWI, d, r, off]) }
            }
            Operand::Const(c) => match self.constant(c) {
                Some(v) => self.set(d, v),
                None => self.put(&[UNSUP]),
            },
        }
    }

    /// The register that holds an operand.
    fn reg(&mut self, o: &Operand) -> i32 {
        if let Operand::Copy(p) = o
            && let Some(r) = self.own(p)
        {
            return r;
        }
        if let Operand::Addr(Place { base, offset: 0, .. }) = o {
            match base {
                Base::Deref(l) => return self.local(*l),
                Base::Local(l) if self.homes[l.0 as usize] == Home::Frame(0) => return 0,
                Base::Local(_) => {}
            }
        }
        let t = self.temp();
        self.into(t, o);
        t
    }

    /// The operand, when it is a constant of 32 bits.
    fn small(&self, o: &Operand) -> Option<i32> {
        match o {
            Operand::Const(c @ Const::Int(..)) => self.constant(c).and_then(|v| i32::try_from(v).ok()),
            _ => None,
        }
    }

    /// Where a scalar result goes: its register, or one to store from.
    fn dest(&mut self, p: &Place) -> i32 {
        self.own(p).unwrap_or_else(|| self.temp())
    }

    fn store(&mut self, p: &Place, r: i32) {
        if self.own(p).is_some() {
            return;
        }
        let (b, off) = self.base(p);
        let op = match bits_of(p.ty) {
            8 => ST8,
            16 => ST16,
            32 => ST32,
            _ => ST64,
        };
        self.put(&[op, b, off, r]);
    }

    fn place(&mut self, loc: dovy_mir::Loc, unwind: Option<dovy_mir::BlockId>, site: i64) {
        let at = [
            self.code.len() as i64,
            i64::from(loc.file),
            i64::from(loc.line),
            unwind.map_or(-1, |b| i64::from(b.0)),
            site,
        ];
        match self.places.last_mut() {
            Some(l) if l[1..] == at[1..] => {}
            // One statement gave no code.
            Some(l) if l[0] == at[0] => *l = at,
            _ => self.places.push(at),
        }
    }

    fn assign(&mut self, dst: &Place, rv: &Rvalue) {
        // A store of a register or of an operand needs no other.
        if let Rvalue::Use(o) = rv {
            if self.own(dst).is_none() {
                let r = self.reg(o);
                self.store(dst, r);
                return;
            }
            let d = self.dest(dst);
            self.into(d, o);
            return;
        }
        let d = self.dest(dst);
        match rv {
            Rvalue::Use(_) => {}
            Rvalue::Bin(op, num, a, b, site) => self.binary(d, *op, *num, a, b, *site == PROVED),
            Rvalue::Un(op, num, a, _) => {
                let a = self.reg(a);
                match (op, num) {
                    (UnOp::Neg, Num::Int { bits: 64, signed: true }) => self.put(&[NEG, d, a]),
                    _ => {
                        let what = match op {
                            UnOp::Neg => 0,
                            UnOp::Not => 1,
                            UnOp::Sqrt => 2,
                        };
                        self.put(&[UN, d, a, what, kind(*num)]);
                    }
                }
            }
            Rvalue::Offset(a, b, k) => {
                let (a, b) = (self.reg(a), self.reg(b));
                self.put(&[OFFS, d, a, b, *k as i32]);
            }
            Rvalue::Select(_, c, a, b) => {
                let (c, a, b) = (self.reg(c), self.reg(a), self.reg(b));
                self.put(&[SELECT, d, c, a, b]);
            }
            Rvalue::Fma(num, a, b, c) => {
                let (a, b, c) = (self.reg(a), self.reg(b), self.reg(c));
                self.put(&[FMA, d, a, b, c, kind(*num)]);
            }
            Rvalue::Splat(_) => self.put(&[UNSUP]),
            Rvalue::Cast { from, to, value, .. } => {
                let a = self.reg(value);
                match (from, to) {
                    (Num::Int { bits: 64, signed: true }, Num::Float { bits: 64 }) => self.put(&[ITOF, d, a]),
                    (Num::Float { bits: 64 }, Num::Int { bits: 64, signed: true }) => self.put(&[FTOI, d, a]),
                    _ => self.put(&[CAST, d, a, kind(*from), kind(*to)]),
                }
            }
        }
        self.store(dst, d);
    }

    fn binary(&mut self, d: i32, op: BinOp, num: Num, a: &Operand, b: &Operand, proved: bool) {
        use BinOp::*;
        let float = matches!(num, Num::Float { bits: 64 });
        let (wide, signed) = match num {
            Num::Int { bits, signed } => (bits == 64, signed),
            _ => (false, false),
        };
        // Kept as their bits with zeros above, integers compare as `Int`
        // unless they are `u64` or signed and narrow.
        let plain = matches!(num, Num::Int { .. }) && (wide == signed);
        let int = matches!(num, Num::Int { .. });
        let k = self.small(b);
        let quick = match op {
            Add if wide && signed && !proved => k.map(|k| (ADDI, k)),
            Sub if wide && signed && !proved => k.and_then(i32::checked_neg).map(|k| (ADDI, k)),
            Mul if wide && signed && !proved => k.map(|k| (MULI, k)),
            Add if wide && proved => k.map(|k| (ADDWI, k)),
            AddWrap if wide => k.map(|k| (ADDWI, k)),
            Sub if wide && proved => k.and_then(i32::checked_neg).map(|k| (ADDWI, k)),
            SubWrap if wide => k.and_then(i32::checked_neg).map(|k| (ADDWI, k)),
            And if int => k.filter(|k| *k >= 0).map(|k| (ANDI, k)),
            Shl if wide => k.filter(|k| (0..64).contains(k)).map(|k| (SHLI, k)),
            Shr if wide && signed => k.filter(|k| (0..64).contains(k)).map(|k| (SHRI, k)),
            Add if wide => k.filter(|k| *k >= 0).map(|k| (ADDU, k)),
            Rem if wide && signed => k.filter(|k| *k > 0).map(|k| (REMI, k)),
            Div if wide && signed => k.filter(|k| *k > 0).map(|k| (DIVI, k)),
            Eq if int => k.map(|k| (EQI, k)),
            Ne if int => k.map(|k| (NEI, k)),
            Lt if plain => k.map(|k| (LTI, k)),
            Le if plain => k.map(|k| (LEI, k)),
            Gt if plain => k.map(|k| (GTI, k)),
            Ge if plain => k.map(|k| (GEI, k)),
            _ => None,
        };
        if let Some((op, k)) = quick {
            let a = self.reg(a);
            self.put(&[op, d, a, k]);
            if a == d && matches!(op, ADDI | ADDWI) {
                self.stepped = self.code.len();
            }
            return;
        }
        if op == And
            && wide
            && let Operand::Const(Const::Int(0xFFFF_FFFF, _)) = b
        {
            let a = self.reg(a);
            self.put(&[LOW, d, a]);
            return;
        }
        let (a, b) = (self.reg(a), self.reg(b));
        let code = match op {
            Add if wide && proved => ADDW,
            Sub if wide && proved => SUBW,
            Mul if wide && proved => MULW,
            AddWrap if wide => ADDW,
            SubWrap if wide => SUBW,
            MulWrap if wide => MULW,
            Add if wide && signed => ADD,
            Sub if wide && signed => SUB,
            Mul if wide && signed => MUL,
            Div if wide && signed => DIV,
            Rem if wide && signed => REM,
            And if int => AND,
            Or if int => OR,
            Xor if int => XOR,
            Eq if int => EQ,
            Ne if int => NE,
            Lt if plain => LT,
            Le if plain => LE,
            Gt if plain => GT,
            Ge if plain => GE,
            Lt if wide => ULT,
            Le if wide => ULE,
            Gt if wide => {
                self.put(&[ULT, d, b, a]);
                return;
            }
            Ge if wide => {
                self.put(&[ULE, d, b, a]);
                return;
            }
            Add if float => FADD,
            Sub if float => FSUB,
            Mul if float => FMUL,
            Div if float => FDIV,
            Eq if float => FEQ,
            Ne if float => FNE,
            Lt if float => FLT,
            Le if float => FLE,
            Gt if float => FGT,
            Ge if float => FGE,
            _ => {
                self.put(&[BIN, d, a, b, op as i32, kind(num)]);
                return;
            }
        };
        self.put(&[code, d, a, b]);
    }

    fn call(&mut self, dest: &Option<Place>, callee: &Callee, args: &[Operand]) {
        // What most calls of the runtime do has instructions of its own.
        if let (Callee::Runtime(r), [a, ..]) = (callee, args) {
            let count = match r {
                RuntimeFn::Retain => Some((RETAIN, 0)),
                RuntimeFn::RetainStr => Some((RETAIN, 16)),
                RuntimeFn::Release | RuntimeFn::ReleaseInto | RuntimeFn::ReleaseExact => Some((RELEASE, 0)),
                RuntimeFn::ReleaseStr => Some((RELEASE, 16)),
                _ => None,
            };
            if let Some((op, head)) = count {
                let a = self.reg(a);
                self.put(&[op, a, head]);
                return;
            }
            if let (RuntimeFn::HashFinish, Some(p)) = (r, dest) {
                let (a, d) = (self.reg(a), self.dest(p));
                self.put(&[HASHF, d, a]);
                self.store(p, d);
                return;
            }
        }
        let step = match callee {
            Callee::Func(id) => map_step(self.p, &self.p.functions[id.0 as usize]),
            _ => None,
        };
        let mut over = None;
        if let (Some(step), Some(to)) = (step, dest) {
            let regs: Vec<i32> = args.iter().map(|a| self.reg(a)).collect();
            let d = self.dest(to);
            match step.put {
                None => {
                    self.put(&[FIND, d]);
                    self.put(&regs);
                    self.put(&[step.text, step.size]);
                    self.store(to, d);
                    return;
                }
                Some((words, offset)) => {
                    self.put(&[PUT, d]);
                    self.put(&regs);
                    self.put(&[step.text, words, step.size, offset, JGEI, d, 0]);
                    over = Some(self.code.len());
                    self.put(&[0]);
                }
            }
        }
        let mut regs = Vec::new();
        // An aggregate result is written where the hidden first argument
        // says.
        let agg = dest.filter(|d| vector(d.ty));
        if let Some(d) = agg {
            let r = self.reg(&Operand::Addr(d));
            regs.push(r);
        }
        let through = regs.len();
        for a in args {
            // A constant is read where it is kept.
            let known = match a {
                Operand::Const(c) => self.constant(c),
                _ => None,
            };
            let r = match known {
                Some(v) => self.pool.id(v),
                None => self.reg(a),
            };
            regs.push(r);
        }
        let d = match dest {
            Some(p) if agg.is_none() => self.dest(p),
            _ => -1,
        };
        let head = match callee {
            Callee::Func(id) => [CALL, id.0 as i32],
            Callee::Indirect(p) | Callee::IndirectC(p) => [CALLI, self.reg(&Operand::Copy(*p))],
            Callee::Runtime(RuntimeFn::ListReserve) => {
                self.put(&[RESV, regs.len() as i32, -1]);
                self.put(&regs);
                return;
            }
            Callee::Runtime(r) => match runtime(*r) {
                Some(n) => [RT, n],
                None => {
                    self.put(&[UNSUP]);
                    return;
                }
            },
            Callee::Foreign(id) => {
                let c = &self.p.foreigns[id.0 as usize];
                let known = match c.symbol.as_str() {
                    "dovy_rt_worker_count" => Some(1),
                    "dovy_rt_profile_on" => Some(0),
                    s if s.starts_with("dovy_fused_") && s.ends_with("_ready") => Some(0),
                    _ => None,
                };
                if let (Some(v), Some(p)) = (known, dest) {
                    self.set(d, v);
                    self.store(p, d);
                    return;
                }
                let double = |t: MTy| t == MTy::F64;
                let fits = c.ret.is_some_and(|(t, _)| double(t)) && c.params.iter().all(|(t, _)| double(*t));
                match MATHS.iter().position(|m| *m == c.symbol).filter(|_| fits && through == 0) {
                    Some(n) => [MATH, n as i32],
                    None => {
                        self.put(&[UNSUP]);
                        return;
                    }
                }
            }
            Callee::ForeignPtr(..) => {
                self.put(&[UNSUP]);
                return;
            }
        };
        self.put(&head);
        self.put(&[regs.len() as i32, d]);
        self.put(&regs);
        if let Some(at) = over {
            self.code[at] = self.code.len() as i32;
        }
        if let Some(p) = dest
            && agg.is_none()
        {
            self.store(p, d);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Assign(p, rv) => self.assign(p, rv),
            Stmt::Copy { dst, src } => {
                let (d, doff) = self.base(dst);
                let (s, soff) = self.base(src);
                let size = self.p.size_of(dst.ty) as i32;
                if size > 0 {
                    self.put(&[COPY, d, doff, s, soff, size]);
                }
            }
            Stmt::Call { dest, callee, args } => self.call(dest, callee, args),
        }
    }

    /// The body of a loop that puts one value in the elements of a list
    /// from `i` to `end` (`p = &list[i]; *p = v; i += 1`): one step for
    /// them all.
    fn fill(&mut self, b: &dovy_mir::Block) -> bool {
        let Terminator::Goto(head) = b.term else { return false };
        let [a, s, next] = &b.stmts[..] else { return false };
        let head = &self.f.blocks[head.0 as usize];
        let (
            Stmt::Assign(at, Rvalue::Offset(base, Operand::Copy(i), k)),
            Stmt::Assign(d, Rvalue::Use(v)),
            Stmt::Assign(
                up,
                Rvalue::Bin(
                    BinOp::Add,
                    Num::Int { bits: 64, .. },
                    Operand::Copy(from),
                    Operand::Const(Const::Int(1, _)),
                    _,
                ),
            ),
            Some(Stmt::Assign(
                test,
                Rvalue::Bin(BinOp::Lt, Num::Int { bits: 64, signed: true }, Operand::Copy(low), end, _),
            )),
            Terminator::Branch { cond: Operand::Copy(cond), then, .. },
        ) = (&a.kind, &s.kind, &next.kind, head.stmts.last().map(|s| &s.kind), &head.term)
        else {
            return false;
        };
        let (Base::Local(l), Base::Local(_)) = (at.base, i.base) else { return false };
        let still = |o: &Operand| match o {
            Operand::Copy(p) => matches!(p.base, Base::Local(x) if x != l && p != i),
            Operand::Const(_) => true,
            Operand::Addr(_) => false,
        };
        if up != i
            || from != i
            || low != i
            || test != cond
            || then.0 != self.block
            || d.base != Base::Deref(l)
            || self.uses[l.0 as usize] != 2
            || self.own(at).is_none()
            || self.own(i).is_none()
            || !matches!(bits_of(d.ty), 8 | 64)
            || vector(d.ty)
            || !still(base)
            || !still(v)
            || !still(end)
        {
            return false;
        }
        self.place(s.loc, s.unwind, -1);
        let regs = [self.reg(base), self.reg(&Operand::Copy(*i)), self.reg(end), self.reg(v)];
        self.put(&[FILL]);
        self.put(&regs);
        self.put(&[*k as i32, d.offset as i32, bits_of(d.ty) as i32 / 8]);
        true
    }

    /// `p = &list[i]` then a read or a write of what is there: one step.
    fn element(&mut self, a: &Stmt, b: &Stmt) -> bool {
        let Stmt::Assign(at, Rvalue::Offset(base, index, k)) = a else { return false };
        let Base::Local(l) = at.base else { return false };
        if self.uses[l.0 as usize] != 2 || self.own(at).is_none() {
            return false;
        }
        let through = |p: &Place| p.base == Base::Deref(l) && matches!(bits_of(p.ty), 8 | 64) && !vector(p.ty);
        match b {
            Stmt::Assign(d, Rvalue::Use(Operand::Copy(p))) if through(p) && d.base != Base::Deref(l) => {
                let (r, i) = (self.reg(base), self.reg(index));
                let to = self.dest(d);
                let op = if bits_of(p.ty) == 8 { LDX8 } else { LDX64 };
                self.put(&[op, to, r, i, *k as i32, p.offset as i32]);
                self.store(d, to);
                true
            }
            Stmt::Assign(d, Rvalue::Use(o)) if through(d) => {
                if let Operand::Copy(p) | Operand::Addr(p) = o
                    && matches!(p.base, Base::Local(x) | Base::Deref(x) if x == l)
                {
                    return false;
                }
                let (r, i, v) = (self.reg(base), self.reg(index), self.reg(o));
                let op = if bits_of(d.ty) == 8 { STX8 } else { STX64 };
                self.put(&[op, r, i, *k as i32, d.offset as i32, v]);
                true
            }
            _ => false,
        }
    }

    fn ret(&mut self) {
        let f = self.f;
        match (f.ret, f.ret_local) {
            (Some(t), Some(r)) if vector(t) => {
                let size = self.p.size_of(t) as i32;
                if let (Home::Frame(at), true) = (self.homes[r.0 as usize], size > 0) {
                    self.put(&[COPY, 1, 0, 0, at as i32, size]);
                }
                self.put(&[RET]);
            }
            (Some(t), Some(r)) => {
                let v = self.reg(&Operand::Copy(Place::local(r, t)));
                self.put(&[RETV, v]);
            }
            _ => self.put(&[RET]),
        }
    }

    /// The block that comes next in the code.
    fn after(&self) -> u32 {
        let next = self.block + 1;
        if self.lengths.values().any(|l| l.0 == next) { next + 1 } else { next }
    }

    /// Goes to `t`: backwards, the machine looks at its limits.
    fn go(&mut self, t: u32) {
        let to = &self.f.blocks[t as usize];
        if to.stmts.is_empty() && to.term == Terminator::Return {
            self.ret();
            return;
        }
        if t == self.after() {
            return;
        }
        if t <= self.block && self.next(t) {
            return;
        }
        self.put(&[if t <= self.block { LOOP } else { JMP }]);
        self.jump(t);
    }

    /// The end of a loop that counts: the step just written, the jump back
    /// and the test `i < limit` there are one instruction.
    fn next(&mut self, t: u32) -> bool {
        let at = self.code.len().wrapping_sub(4);
        let begins = self.starts.last().is_some_and(|s| *s as usize <= at);
        if self.stepped != self.code.len() || !begins || self.lengths.iter().any(|(b, l)| *b == t || l.0 == t) {
            return false;
        }
        let to = &self.f.blocks[t as usize];
        let [Statement { kind: Stmt::Assign(d, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(a), b, _)), .. }] =
            &to.stmts[..]
        else {
            return false;
        };
        let Terminator::Branch { cond: Operand::Copy(c), then, els } = &to.term else { return false };
        let (Base::Local(l), Base::Local(m)) = (d.base, c.base) else { return false };
        let step = self.code[at + 1];
        if *num != (Num::Int { bits: 64, signed: true })
            || l != m
            || self.uses[l.0 as usize] != 2
            || self.own(d).is_none()
            || self.own(a) != Some(step)
        {
            return false;
        }
        let (op, limit) = match (self.small(b), b) {
            (Some(k), _) => (NEXTI, k),
            (None, Operand::Copy(p)) => match self.own(p) {
                Some(r) => (NEXT, r),
                None => return false,
            },
            _ => return false,
        };
        let (by, checked) = (self.code[at + 3], self.code[at] == ADDI);
        self.code.truncate(at);
        self.put(&[op, step, by, limit]);
        self.jump(then.0);
        self.jump(els.0);
        self.put(&[i32::from(checked)]);
        true
    }

    /// A comparison whose result only the branch after it reads.
    fn compare(&mut self, last: Option<&Stmt>, cond: &Operand) -> Option<([i32; 3], i32)> {
        let Some(Stmt::Assign(d, Rvalue::Bin(op, Num::Int { bits, signed }, a, b, _))) = last else { return None };
        let Operand::Copy(c) = cond else { return None };
        let (Base::Local(l), Base::Local(m)) = (d.base, c.base) else { return None };
        if l != m || self.uses[l.0 as usize] != 2 || self.own(d).is_none() {
            return None;
        }
        let plain = (*bits == 64) == *signed;
        let (code, not) = match op {
            BinOp::Eq => (JEQ, JNE),
            BinOp::Ne => (JNE, JEQ),
            BinOp::Lt if plain => (JLT, JGE),
            BinOp::Le if plain => (JLE, JGT),
            BinOp::Gt if plain => (JGT, JLE),
            BinOp::Ge if plain => (JGE, JLT),
            _ => return None,
        };
        let small = self.small(b);
        let a = self.reg(a);
        Some(match small {
            Some(k) => ([code + (JEQI - JEQ), a, k], not + (JEQI - JEQ)),
            None => ([code, a, self.reg(b)], not),
        })
    }

    fn function(mut self) -> Emit<'p> {
        let f = self.f;
        if returns_through(f) && f.abi != Abi::Dovy {
            self.put(&[UNSUP]);
            return self;
        }
        self.place(f.loc, None, -1);
        // Aggregate parameters arrive as addresses; what the function takes
        // the address of moves to the frame.
        let first = 1 + i32::from(returns_through(f));
        for (k, l) in f.params.iter().enumerate() {
            if let Home::Frame(at) = self.homes[l.0 as usize] {
                let t = f.locals[l.0 as usize];
                let r = first + k as i32;
                if vector(t) {
                    let size = self.p.size_of(t) as i32;
                    if size > 0 {
                        self.put(&[COPY, 0, at as i32, r, 0, size]);
                    }
                } else {
                    self.put(&[ST64, 0, at as i32, r]);
                }
            }
        }
        for (i, b) in f.blocks.iter().enumerate() {
            self.block = i as u32;
            self.starts.push(self.code.len() as i32);
            if self.lengths.values().any(|l| l.0 == self.block) {
                continue;
            }
            let mut stmts: Vec<(Stmt, &dovy_mir::Statement)> = Vec::new();
            for s in &b.stmts {
                match dovy_mir::vector::lanes(&s.kind) {
                    Some(lanes) => stmts.extend(lanes.into_iter().map(|k| (k, s))),
                    None => stmts.push((s.kind.clone(), s)),
                }
            }
            let length = self.lengths.get(&self.block).copied();
            if let Some((_, x, ..)) = length {
                // The comparison is part of the instruction, and so is the
                // zero.
                stmts.pop();
                let zero = stmts
                    .iter()
                    .rposition(|(s, _)| matches!(s, Stmt::Assign(Place { base: Base::Local(l), .. }, _) if *l == x));
                if let Some(k) = zero {
                    stmts.remove(k);
                }
            }
            self.used = self.temps;
            if self.fill(b) {
                // Then back to the test, which leaves the loop.
                self.place(b.term_loc, b.unwind, -1);
                if let Terminator::Goto(t) = b.term {
                    self.go(t.0);
                }
                continue;
            }
            // The comparison a branch ends with is part of it.
            let joined = match &b.term {
                Terminator::Branch { cond, .. } => {
                    let keep = (self.code.len(), self.most);
                    let ok = self.compare(stmts.last().map(|s| &s.0), cond).is_some();
                    self.code.truncate(keep.0);
                    ok
                }
                _ => false,
            };
            let n = stmts.len() - usize::from(joined);
            let mut k = 0;
            while k < n {
                self.used = self.temps;
                let (s, at) = &stmts[k];
                self.place(at.loc, at.unwind, site_of(s));
                if k + 1 < n && self.element(s, &stmts[k + 1].0) {
                    k += 2;
                    continue;
                }
                self.stmt(s);
                k += 1;
            }
            self.used = self.temps;
            let site = match &b.term {
                Terminator::Fail { site, .. } | Terminator::Trap { site, .. } => i64::from(site.0),
                _ => -1,
            };
            self.place(b.term_loc, b.unwind, site);
            match &b.term {
                Terminator::Goto(t) => self.go(t.0),
                Terminator::Branch { els, .. } if length.is_some() => {
                    if let Some((_, x, p, off)) = length {
                        let to = Place::local(x, MTy::I64);
                        let from = self.local(p);
                        let d = self.dest(&to);
                        self.put(&[LEN, d, from, off as i32]);
                        self.store(&to, d);
                    }
                    self.go(els.0);
                }
                Terminator::Branch { cond, then, els } => {
                    let (test, not) = match joined.then(|| self.compare(stmts.last().map(|s| &s.0), cond)).flatten() {
                        Some((t, not)) => (t.to_vec(), not),
                        None => (vec![JNZ, self.reg(cond)], JZ),
                    };
                    let (yes, no) = (then.0, els.0);
                    // The way that is not the next block is the jump; one
                    // that goes back passes the look at the limits.
                    if yes == self.after() && no > self.block {
                        self.put(&[not]);
                        self.put(&test[1..]);
                        self.jump(no);
                    } else if yes > self.block {
                        self.put(&test);
                        self.jump(yes);
                        self.go(no);
                    } else {
                        // Over the jump back.
                        self.put(&[not]);
                        self.put(&test[1..]);
                        let over = self.code.len();
                        self.code.push(0);
                        self.put(&[LOOP]);
                        self.jump(yes);
                        self.code[over] = self.code.len() as i32;
                        self.go(no);
                    }
                }
                Terminator::Return => self.ret(),
                Terminator::Fail { message, .. } => {
                    let m = self.reg(message);
                    self.put(&[FAIL, m]);
                }
                Terminator::Trap { kind, .. } => self.put(&[TRAP, *kind as i32]),
                Terminator::Unreachable => self.put(&[TRAP, 0]),
            }
        }
        for (at, b) in std::mem::take(&mut self.patches) {
            self.code[at] = self.starts[b as usize];
        }
        for p in &mut self.places {
            if p[3] >= 0 {
                p[3] = i64::from(self.starts[p[3] as usize]);
            }
        }
        self
    }
}

fn site_of(s: &Stmt) -> i64 {
    let site: Option<Site> = match s {
        Stmt::Assign(_, Rvalue::Bin(_, _, _, _, s) | Rvalue::Un(_, _, _, s) | Rvalue::Cast { site: s, .. }) => Some(*s),
        _ => None,
    };
    site.filter(|s| *s != PROVED).map_or(-1, |s| i64::from(s.0))
}

/// Whether the function writes its result through a hidden first parameter.
fn returns_through(f: &Function) -> bool {
    f.ret.is_some_and(vector)
}

/// Numbers as text a JSON string holds as it is: each in groups of five
/// bits, lowest first, one character a group.
struct Numbers(String);

impl Numbers {
    fn add(&mut self, v: i64) {
        let mut z = ((v << 1) ^ (v >> 63)) as u64;
        loop {
            let more = z >> 5 != 0;
            let g = (z & 31) as u8 | if more { 32 } else { 0 };
            z >>= 5;
            // `(` to `h`, without the backslash.
            let c = 40 + g;
            self.0.push(char::from(if c >= 92 { c + 1 } else { c }));
            if !more {
                break;
            }
        }
    }
}

fn numbers(all: &[i64]) -> String {
    let mut out = Numbers(String::new());
    all.iter().for_each(|v| out.add(*v));
    out.0
}

/// The program as the host's machine takes it, with the functions it may
/// be entered by: `main` and `__dovyCall`.
/// `hosts` are the functions that are the host's own and take and give plain
/// values, by index: their code is one call of the runtime, whose number is
/// `HOSTED` and their place in the list. `entries` are the functions the
/// host enters the program by beside `main` and, with `json`,
/// `__dovyCall`; what none of them reaches has no code.
pub fn machine_code(p: &Program, hosts: &[usize], entries: &[usize], json: bool) -> Value {
    let find = |name: &str| p.functions.iter().position(|f| f.name == name || f.name.ends_with(&format!(".{name}")));
    let call = find("__dovyCall").filter(|_| json);
    let mut functions = crate::script_inline::inlined(p, hosts);
    let mut from: Vec<usize> = p.entry.iter().map(|f| f.0 as usize).chain(call).collect();
    from.extend(entries);
    let used = crate::script_inline::used(p, &mut functions, hosts, &from);
    let im = Image::new(p, &used);
    let mut sites: Vec<String> = Vec::new();
    let mut site_ids: HashMap<i64, i64> = HashMap::new();
    let (mut code, mut meta, mut places) = (Numbers(String::new()), Numbers(String::new()), Numbers(String::new()));
    let mut names = Vec::new();
    let (mut at, mut placed) = (0i64, 0i64);
    let mut pool = Pool::default();
    for (i, f) in functions.iter().enumerate() {
        if !used.functions[i] {
            for v in [at, 1, 0, 0, -1, 0, placed, 1] {
                meta.add(v);
            }
            code.add(i64::from(RET));
            [0, 0, 0, -1, -1].into_iter().for_each(|v| places.add(v));
            names.push(String::new());
            at += 1;
            placed += 1;
            continue;
        }
        let mut e = Emit::new(p, &im, f, &mut pool).function();
        if let Some(k) = hosts.iter().position(|h| *h == i) {
            let n = f.params.len() as i32 + i32::from(returns_through(f));
            let gives = f.ret.is_some() && !returns_through(f);
            e.code = vec![RT, HOSTED + k as i32, n, if gives { n + 1 } else { -1 }];
            e.code.extend(1..=n);
            e.code.extend(if gives { vec![RETV, n + 1] } else { vec![RET] });
            e.most = n + 2;
            e.places.truncate(1);
            e.places[0] = [0, i64::from(f.loc.file), i64::from(f.loc.line), -1, -1];
        }
        let exn = f.exn.map_or(-1, |l| match e.homes[l.0 as usize] {
            Home::Reg(r) => i64::from(r),
            Home::Frame(off) => -2 - i64::from(off),
        });
        let params = f.params.len() as i64 + i64::from(returns_through(f));
        let flags = i64::from(f.abi == Abi::C);
        for v in [at, i64::from(e.most), e.frame(), params, exn, flags, placed, e.places.len() as i64] {
            meta.add(v);
        }
        for w in &e.code {
            code.add(i64::from(*w));
        }
        at += e.code.len() as i64;
        placed += e.places.len() as i64;
        let mut before = 0;
        for pl in &e.places {
            let site = if pl[4] < 0 {
                -1
            } else {
                *site_ids.entry(pl[4]).or_insert_with(|| {
                    sites.push(String::from_utf8_lossy(&p.data[pl[4] as usize]).into_owned());
                    sites.len() as i64 - 1
                })
            };
            for v in [pl[0] - before, pl[1], pl[2], pl[3], site] {
                places.add(v);
            }
            before = pl[0];
        }
        names.push(f.name.clone());
    }
    let mut image = Numbers(String::new());
    let mut k = 0;
    while k < im.words.len() {
        // A run of zeros is a zero and its length.
        if im.words[k] == 0 {
            let run = im.words[k..].iter().take_while(|w| **w == 0).count();
            image.add(0);
            image.add(run as i64);
            k += run;
        } else {
            image.add(im.words[k]);
            k += 1;
        }
    }
    let mut files = String::new();
    for (i, f) in p.files.iter().enumerate() {
        let _ = write!(files, "{}{}", if i > 0 { "\n" } else { "" }, f.display);
    }
    json!({
        "version": VERSION,
        "words": at,
        "code": code.0,
        "meta": meta.0,
        "places": places.0,
        "pool": numbers(&pool.values),
        "image": image.0,
        "imageWords": im.words.len(),
        "globals": i64::from(p.globals) * i64::from(dovy_mir::GLOBAL_BYTES),
        "names": names.join("\n"),
        "sites": sites.join("\n"),
        "files": files,
        "main": p.entry.map_or(-1, |f| i64::from(f.0)),
        "call": call.map_or(-1, |i| i as i64),
    })
}
