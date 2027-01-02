// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as WGSL, for WebGPU.
//!
//! WGSL has no pointers into buffers, no 64-bit integers and no `f64`, so
//! the kernel is written over a model of memory that MIR's code can run
//! on unchanged:
//!
//! - Memory is three arrays of 32-bit words: the device's (binding 0, the
//!   storage buffer every slice of the launch lives in), the block's
//!   shared arrays (`var<workgroup>`) and the thread's own (`var<private>`,
//!   for value types and variables whose address is taken). An address is
//!   an `i32` byte offset whose high bits say which: below `DOVY_PRIVATE`
//!   the device's, from it the thread's, from `DOVY_SHARED` the block's.
//!   So pointer arithmetic stays arithmetic, and a load or a store finds
//!   its array at run time. Device and shared words are atomic, so that a
//!   byte stored by one thread does not overwrite its neighbours'.
//! - Every integer is held in an `i32`: 8, 16 and 32-bit integers exactly
//!   (as their bits, an 8 or 16-bit one sign-extended), with the checks the
//!   CPU makes; a 64-bit integer must fit 32 bits, and an operation whose
//!   64-bit result does not fails the thread, as a check would. A kernel
//!   computing within 32 bits means on WebGPU what it means on the CPU; one
//!   that needs more fails rather than giving another answer.
//! - A kernel computing in `f64` or `f16`, or calling `thread.sync()`
//!   (WGSL allows a barrier only where it can tell that every thread of
//!   the block reaches it), has no WebGPU form.
//!
//! The kernel's blocks are nested as loops and branches
//! ([`crate::structure`]).
//!
//! The entry point takes the launch's arguments as words (binding 1): each
//! parameter as `Args` packs it, 8 bytes for a scalar, a slice's address
//! in the device's buffer then its count, a value's bytes rounded up to 8,
//! then the number of threads. A failing thread writes its index to the
//! atomic of binding 2 with `atomicMin`, which the launch sets to
//! `i32` max first, so the first failing thread is the one told, as on
//! the CPU. The block's size is the override constant `dovy_block_size`.

use std::collections::HashSet;
use std::fmt::Write as _;

use dovy_mir::{Base, BinOp, Const, MTy, Num, Operand, Place, Rvalue, UnOp};

use crate::structure::{self, Piece, Source, Words};
use crate::{EntryParam, FStmt, FTerm, Kernel, reachable};

/// Why a kernel has no WebGPU form.
pub type NoWgsl = String;

const PRELUDE: &str = r#"const DOVY_PRIVATE: i32 = 0x20000000;
const DOVY_SHARED: i32 = 0x40000000;

@group(0) @binding(0) var<storage, read_write> dovy_device: array<atomic<u32>>;
@group(0) @binding(1) var<storage, read> dovy_args: array<u32>;
@group(0) @binding(2) var<storage, read_write> dovy_failed: atomic<i32>;
override dovy_block_size: u32 = 256u;

// An index of the block's or the thread's words is kept in them: a driver
// may read a way not taken, with an address of another memory (Mesa's CPU
// one does when the threads agree on the address).
fn dovy_ldw(a: i32) -> u32 {
    if a >= DOVY_SHARED { return atomicLoad(&dovy_shared[dovy_shared_at(a)]); }
    if a >= DOVY_PRIVATE { return dovy_private[dovy_private_at(a)]; }
    return atomicLoad(&dovy_device[a >> 2u]);
}

fn dovy_stw(a: i32, v: u32) {
    if a >= DOVY_SHARED { atomicStore(&dovy_shared[dovy_shared_at(a)], v); return; }
    if a >= DOVY_PRIVATE { dovy_private[dovy_private_at(a)] = v; return; }
    atomicStore(&dovy_device[a >> 2u], v);
}

// The `mask` bits of `v`, stored at byte `a` of its word.
fn dovy_stsub(a: i32, v: u32, mask: u32) {
    let s = u32(a & 3) * 8u;
    let keep = ~(mask << s);
    let put = (v & mask) << s;
    let w = a & ~3;
    if w >= DOVY_SHARED {
        let i = dovy_shared_at(w);
        atomicAnd(&dovy_shared[i], keep);
        atomicOr(&dovy_shared[i], put);
        return;
    }
    if w >= DOVY_PRIVATE {
        let i = dovy_private_at(w);
        dovy_private[i] = (dovy_private[i] & keep) | put;
        return;
    }
    atomicAnd(&dovy_device[w >> 2u], keep);
    atomicOr(&dovy_device[w >> 2u], put);
}

fn dovy_ld8(a: i32) -> i32 {
    let s = u32(a & 3) * 8u;
    return bitcast<i32>(dovy_ldw(a & ~3) << (24u - s)) >> 24u;
}

fn dovy_ld16(a: i32) -> i32 {
    let s = u32(a & 3) * 8u;
    return bitcast<i32>(dovy_ldw(a & ~3) << (16u - s)) >> 16u;
}

fn dovy_fail_at(index: i32) {
    atomicMin(&dovy_failed, index);
}
"#;

/// The prelude, without the ways to the block's memory for a kernel that
/// has none of it, nor to the thread's for one that never takes an address
/// there: a driver can then keep the thread's words in registers.
fn prelude(shared: bool, private: bool) -> String {
    let mut out = String::new();
    let mut lines = PRELUDE.lines();
    while let Some(line) = lines.next() {
        let way = |memory: &str| line.trim_start().starts_with("if ") && line.contains(memory);
        if !shared && way(">= DOVY_SHARED") || !private && way(">= DOVY_PRIVATE") {
            if !line.ends_with('}') {
                lines.by_ref().find(|l| *l == "    }");
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn bits_of(t: MTy) -> u8 {
    match t {
        MTy::I8 => 8,
        MTy::I16 => 16,
        MTy::I32 => 32,
        _ => 64,
    }
}

/// An `i32` literal of WGSL.
fn lit(v: i64) -> String {
    if v == i64::from(i32::MIN) {
        "(-2147483647 - 1)".into()
    } else if v < 0 {
        format!("({v})")
    } else {
        format!("{v}")
    }
}

/// A float constant, by its bits: WGSL has only `f32` here.
fn float_lit(v: f64) -> String {
    format!("bitcast<f32>(0x{:08X}u)", (v as f32).to_bits())
}

/// `x`, an `i32` holding the low `bits` of a value, as the variable of an
/// integer of `bits` bits holds it.
fn repr(bits: u8, x: &str) -> String {
    if bits >= 32 {
        x.to_string()
    } else {
        let s = 32 - bits;
        format!("(({x} << {s}u) >> {s}u)")
    }
}

/// How the value of an integer type is computed: exactly in `i32` (8 and
/// 16 bits, and the signed 32 and 64-bit ones, the latter within 32 bits),
/// or in `u32` (unsigned 32 bits).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Small,
    Signed,
    U32,
    U64,
}

fn kind(bits: u8, signed: bool) -> Kind {
    match (bits, signed) {
        (8 | 16, _) => Kind::Small,
        (32, false) => Kind::U32,
        (_, true) => Kind::Signed,
        _ => Kind::U64,
    }
}

/// The values an integer type can hold here, as `i64`s: a 64-bit one only
/// within 32 bits.
fn range(bits: u8, signed: bool) -> (i64, i64) {
    if bits == 64 {
        return if signed { (i64::from(i32::MIN), i64::from(i32::MAX)) } else { (0, i64::from(i32::MAX)) };
    }
    let (lo, hi) = crate::int_range(bits, signed);
    (lo as i64, hi as i64)
}

struct Writer {
    decls: Vec<String>,
    body: String,
    next: u32,
    /// Locals kept in the thread's memory: value types, and scalars whose
    /// address is taken, with their byte offset there.
    arrays: std::collections::HashMap<u32, u32>,
    /// The 64-bit constants beyond 32 bits the kernel uses.
    wide: Option<i64>,
    /// Whether a check was made since the last `settle`.
    unsettled: bool,
    /// The blocks before each block, and whether it is in a loop.
    before: Vec<Vec<u32>>,
    looped: Vec<bool>,
    /// The blocks written that end with every check settled.
    settled: HashSet<u32>,
    /// The blocks that end with a check which does not leave either: those
    /// out of any loop.
    soft: HashSet<u32>,
}

impl Writer {
    fn tmp(&mut self, ty: &str) -> String {
        self.next += 1;
        let name = format!("t{}", self.next);
        self.decls.push(format!("    var {name}: {ty};"));
        name
    }

    fn line(&mut self, s: &str) {
        let _ = writeln!(self.body, "            {s}");
    }

    /// Fails the thread if `cond`, at the next [`Writer::settle`]: until
    /// then it only computes. A `return` for each check would be too much
    /// for some drivers, which make what follows it a branch of its own,
    /// one in the other: past some eighty in a line Mesa's CPU driver has
    /// threads fail that did not.
    fn fail_if(&mut self, cond: &str) {
        self.line(&format!("dovy_bad = dovy_bad || ({cond});"));
        self.unsettled = true;
    }

    /// Leaves here if a check before failed. Between a check and this, a
    /// load past the thread's own memory reads the first word instead, and
    /// a store writes nothing; a loop settles before it goes round.
    fn settle(&mut self) {
        if self.unsettled {
            self.line("if (dovy_bad) { dovy_fail_at(dovy_index); return; }");
            self.unsettled = false;
        }
    }

    /// The address a place starts at.
    fn address(&self, p: Place) -> String {
        match p.base {
            Base::Local(l) => {
                let at = self.arrays.get(&l.0).copied().unwrap_or(0);
                format!("(DOVY_PRIVATE + {})", at + p.offset)
            }
            Base::Deref(l) => format!("(l{} + {})", l.0, p.offset),
        }
    }

    /// The word of the thread's memory a place is, when it is there.
    fn own(&self, p: &Place) -> Option<u32> {
        let Base::Local(l) = p.base else { return None };
        let at = self.arrays.get(&l.0)? + p.offset;
        at.is_multiple_of(4).then_some(at / 4)
    }

    fn is_var(&self, p: &Place) -> bool {
        matches!(p.base, Base::Local(l) if !self.arrays.contains_key(&l.0) && p.offset == 0)
    }

    /// The value at a place, read: for an integer, as its variable holds it.
    fn load(&mut self, p: Place) -> String {
        if self.is_var(&p) {
            let Base::Local(l) = p.base else { unreachable!() };
            return format!("l{}", l.0);
        }
        let own = self.own(&p);
        match (own, p.ty) {
            (Some(i), MTy::I32) => return format!("bitcast<i32>(dovy_private[{i}])"),
            (Some(i), MTy::F32) => return format!("bitcast<f32>(dovy_private[{i}])"),
            (Some(i), t) if bits_of(t) == 64 => {
                let lo = self.tmp("i32");
                self.line(&format!("{lo} = bitcast<i32>(dovy_private[{i}]);"));
                self.fail_if(&format!("bitcast<i32>(dovy_private[{}]) != ({lo} >> 31u)", i + 1));
                return lo;
            }
            _ => {}
        }
        let mut a = self.address(p);
        if self.unsettled && matches!(p.base, Base::Deref(_)) {
            let t = self.tmp("i32");
            self.line(&format!("{t} = select({a}, 0, dovy_bad);"));
            a = t;
        }
        match p.ty {
            MTy::I8 => format!("dovy_ld8({a})"),
            MTy::I16 => format!("dovy_ld16({a})"),
            MTy::I32 => format!("bitcast<i32>(dovy_ldw({a}))"),
            MTy::F32 => format!("bitcast<f32>(dovy_ldw({a}))"),
            _ => {
                // 64 bits: the high word must be the sign of the low one.
                let lo = self.tmp("i32");
                self.line(&format!("{lo} = bitcast<i32>(dovy_ldw({a}));"));
                self.fail_if(&format!("bitcast<i32>(dovy_ldw({a} + 4)) != ({lo} >> 31u)"));
                lo
            }
        }
    }

    fn store(&mut self, p: Place, value: &str) {
        if self.is_var(&p) {
            let Base::Local(l) = p.base else { unreachable!() };
            let s = format!("l{} = {value};", l.0);
            self.line(&s);
            return;
        }
        match (self.own(&p), p.ty) {
            (Some(i), MTy::I32 | MTy::F32) => {
                self.line(&format!("dovy_private[{i}] = bitcast<u32>({value});"));
                return;
            }
            (Some(i), t) if bits_of(t) == 64 => {
                let v = self.tmp("i32");
                self.line(&format!("{v} = {value};"));
                self.line(&format!(
                    "dovy_private[{i}] = bitcast<u32>({v}); dovy_private[{}] = bitcast<u32>({v} >> 31u);",
                    i + 1
                ));
                return;
            }
            _ => {}
        }
        let guarded = self.unsettled && matches!(p.base, Base::Deref(_));
        let a = self.address(p);
        let s = match p.ty {
            MTy::I8 => format!("dovy_stsub({a}, bitcast<u32>({value}), 0xFFu);"),
            MTy::I16 => format!("dovy_stsub({a}, bitcast<u32>({value}), 0xFFFFu);"),
            MTy::I32 | MTy::F32 => format!("dovy_stw({a}, bitcast<u32>({value}));"),
            _ => {
                let v = self.tmp("i32");
                self.line(&format!("{v} = {value};"));
                format!("dovy_stw({a}, bitcast<u32>({v})); dovy_stw({a} + 4, bitcast<u32>({v} >> 31u));")
            }
        };
        self.line(&if guarded { format!("if (!dovy_bad) {{ {s} }}") } else { s });
    }

    fn operand(&mut self, o: &Operand) -> String {
        match o {
            Operand::Copy(p) => self.load(*p),
            Operand::Addr(p) => self.address(*p),
            Operand::Const(Const::Int(v, t)) => match t {
                MTy::I8 => lit(i64::from(*v as i8)),
                MTy::I16 => lit(i64::from(*v as i16)),
                MTy::I32 => lit(i64::from(*v as i32)),
                _ => {
                    if *v < i64::from(i32::MIN) || *v > i64::from(i32::MAX) {
                        self.wide.get_or_insert(*v);
                    }
                    lit(*v)
                }
            },
            Operand::Const(Const::F32(v)) => float_lit(f64::from(*v)),
            Operand::Const(Const::F64(v)) => float_lit(*v),
            Operand::Const(_) => unreachable!("refused by `flatten`"),
        }
    }

    fn is_pointer(&self, o: &Operand) -> bool {
        match o {
            Operand::Copy(p) => p.ty == MTy::Ptr,
            Operand::Addr(_) => true,
            Operand::Const(Const::Int(_, t)) => *t == MTy::Ptr,
            _ => false,
        }
    }

    /// An integer operand's value: an `i32` expression, or a `u32` one for
    /// an unsigned 32-bit integer. An unsigned 64-bit one must be at least
    /// 0 (a negative `i32` stands for a value past 32 bits).
    fn value(&mut self, o: &Operand, bits: u8, signed: bool) -> String {
        let v = self.operand(o);
        match kind(bits, signed) {
            Kind::Small if !signed => format!("({v} & {})", (1i64 << bits) - 1),
            Kind::U32 => format!("bitcast<u32>({v})"),
            Kind::U64 => {
                let t = self.tmp("i32");
                self.line(&format!("{t} = {v};"));
                self.fail_if(&format!("{t} < 0"));
                t
            }
            _ => v,
        }
    }

    /// A value computed in `i32` checked against the range of its type,
    /// as its variable holds it.
    fn checked(&mut self, bits: u8, signed: bool, r: &str) -> String {
        let (lo, hi) = range(bits, signed);
        if lo > i64::from(i32::MIN) {
            self.fail_if(&format!("{r} < {}", lit(lo)));
        }
        if hi < i64::from(i32::MAX) {
            self.fail_if(&format!("{r} > {}", lit(hi)));
        }
        repr(bits, r)
    }

    fn assign(&mut self, p: Place, rv: &Rvalue) -> Result<(), NoWgsl> {
        let value = match rv {
            Rvalue::Use(o) => {
                let v = self.operand(o);
                match p.ty {
                    MTy::I8 | MTy::I16 if !self.is_pointer(o) => repr(bits_of(p.ty), &v),
                    _ => v,
                }
            }
            Rvalue::Offset(a, b, k) => {
                let a = self.operand(a);
                let b = self.operand(b);
                format!("({a} + {b} * {k})")
            }
            Rvalue::Fma(_, a, b, c) => {
                let (a, b, c) = (self.operand(a), self.operand(b), self.operand(c));
                format!("fma({a}, {b}, {c})")
            }
            Rvalue::Select(_, c, a, b) => {
                let (c, a, b) = (self.operand(c), self.operand(a), self.operand(b));
                format!("select({b}, {a}, {c} != 0)")
            }
            Rvalue::Un(op, num, a, _) => match (op, num) {
                (UnOp::Neg, Num::Float { bits: 32 }) => format!("(-{})", self.operand(a)),
                (UnOp::Neg, Num::Int { bits, signed }) => {
                    let v = self.operand(a);
                    let t = self.tmp("i32");
                    self.line(&format!("{t} = {v};"));
                    match kind(*bits, *signed) {
                        Kind::U64 => {
                            self.fail_if(&format!("{t} != 0"));
                            "0".into()
                        }
                        Kind::Small | Kind::U32 if !*signed => {
                            repr(*bits, &format!("bitcast<i32>(0u - bitcast<u32>({t}))"))
                        }
                        _ => {
                            let (lo, _) = range(*bits, true);
                            self.fail_if(&format!("{t} == {}", lit(lo)));
                            format!("(0 - {t})")
                        }
                    }
                }
                (UnOp::Not, Num::Int { bits, signed }) => {
                    let v = self.operand(a);
                    if kind(*bits, *signed) == Kind::U64 {
                        // The complement of a value within 31 bits is past them.
                        self.fail_if("true");
                    }
                    format!("(~{v})")
                }
                (UnOp::Sqrt, Num::Float { bits: 32 }) => format!("sqrt({})", self.operand(a)),
                (_, Num::Float { bits: 64 }) => return Err(F64.into()),
                _ => return Err("it computes in `f16`".into()),
            },
            Rvalue::Bin(op, num, a, b, _) => self.binary(*op, *num, a, b)?,
            Rvalue::Cast { from, to, value, .. } => self.cast(*from, *to, value)?,
            Rvalue::Splat(_) => unreachable!("refused by `flatten`"),
        };
        self.store(p, &value);
        Ok(())
    }

    fn binary(&mut self, op: BinOp, num: Num, a: &Operand, b: &Operand) -> Result<String, NoWgsl> {
        if self.is_pointer(a) || self.is_pointer(b) {
            let (x, y) = (self.operand(a), self.operand(b));
            return Ok(match op {
                BinOp::Add | BinOp::AddWrap => format!("({x} + {y})"),
                BinOp::Sub | BinOp::SubWrap => format!("({x} - {y})"),
                BinOp::Eq => format!("select(0, 1, {x} == {y})"),
                BinOp::Ne => format!("select(0, 1, {x} != {y})"),
                _ => return Err("it reads a pointer as a number".into()),
            });
        }
        let (bits, signed) = match num {
            Num::Float { bits: 32 } => {
                let (x, y) = (self.operand(a), self.operand(b));
                let cmp = |s: &str| format!("select(0, 1, {x} {s} {y})");
                return Ok(match op {
                    BinOp::Add => format!("({x} + {y})"),
                    BinOp::Sub => format!("({x} - {y})"),
                    BinOp::Mul => format!("({x} * {y})"),
                    BinOp::Div => format!("({x} / {y})"),
                    BinOp::Eq => cmp("=="),
                    BinOp::Ne => cmp("!="),
                    BinOp::Lt => cmp("<"),
                    BinOp::Le => cmp("<="),
                    BinOp::Gt => cmp(">"),
                    _ => cmp(">="),
                });
            }
            Num::Float { .. } => return Err(F64.into()),
            Num::Half { .. } => return Err("it computes in `f16`".into()),
            Num::Int { bits, signed } => (bits, signed),
        };
        let k = kind(bits, signed);
        // The bits themselves: and, or, xor and equality need no value.
        match op {
            BinOp::And | BinOp::Or | BinOp::Xor => {
                let (x, y) = (self.operand(a), self.operand(b));
                let s = match op {
                    BinOp::And => "&",
                    BinOp::Or => "|",
                    _ => "^",
                };
                return Ok(format!("({x} {s} {y})"));
            }
            BinOp::Eq | BinOp::Ne => {
                let (x, y) = (self.operand(a), self.operand(b));
                let s = if op == BinOp::Eq { "==" } else { "!=" };
                return Ok(format!("select(0, 1, {x} {s} {y})"));
            }
            _ => {}
        }
        let (x, y) = (self.value(a, bits, signed), self.value(b, bits, signed));
        let cmp = |s: &str| format!("select(0, 1, {x} {s} {y})");
        Ok(match op {
            BinOp::Lt => cmp("<"),
            BinOp::Le => cmp("<="),
            BinOp::Gt => cmp(">"),
            BinOp::Ge => cmp(">="),
            BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap if bits <= 32 => {
                let s = match op {
                    BinOp::AddWrap => "+",
                    BinOp::SubWrap => "-",
                    _ => "*",
                };
                let xs = if k == Kind::U32 { x.clone() } else { format!("bitcast<u32>({x})") };
                let ys = if k == Kind::U32 { y.clone() } else { format!("bitcast<u32>({y})") };
                repr(bits, &format!("bitcast<i32>({xs} {s} {ys})"))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap => {
                let s = match op {
                    BinOp::Add | BinOp::AddWrap => "+",
                    BinOp::Sub | BinOp::SubWrap => "-",
                    _ => "*",
                };
                match k {
                    Kind::Small => {
                        // Exact in `i32`, but the product of two unsigned
                        // 16-bit ones, which `u32` holds.
                        let r = self.tmp("i32");
                        if bits == 16 && !signed && s == "*" {
                            let w = self.tmp("u32");
                            self.line(&format!("{w} = u32({x}) * u32({y});"));
                            self.fail_if(&format!("{w} > 65535u"));
                            self.line(&format!("{r} = i32({w});"));
                        } else {
                            self.line(&format!("{r} = {x} {s} {y};"));
                        }
                        self.checked(bits, signed, &r)
                    }
                    Kind::U32 => {
                        let (xv, yv, r) = (self.tmp("u32"), self.tmp("u32"), self.tmp("u32"));
                        self.line(&format!("{xv} = {x}; {yv} = {y}; {r} = {xv} {s} {yv};"));
                        match s {
                            "+" => self.fail_if(&format!("{r} < {xv}")),
                            "-" => self.fail_if(&format!("{xv} < {yv}")),
                            _ => self.fail_if(&format!("{xv} != 0u && {r} / {xv} != {yv}")),
                        }
                        format!("bitcast<i32>({r})")
                    }
                    Kind::Signed | Kind::U64 => {
                        // Within 32 bits: an `i32` that overflows is a
                        // result past them.
                        let (xv, yv, r) = (self.tmp("i32"), self.tmp("i32"), self.tmp("i32"));
                        self.line(&format!("{xv} = {x}; {yv} = {y}; {r} = {xv} {s} {yv};"));
                        match s {
                            "+" => self.fail_if(&format!("(({xv} ^ {r}) & ({yv} ^ {r})) < 0")),
                            "-" => self.fail_if(&format!("(({xv} ^ {yv}) & ({xv} ^ {r})) < 0")),
                            _ => self.fail_if(&format!(
                                "{xv} != 0 && (({xv} == -1 && {yv} == {}) || ({yv} == -1 && {xv} == {}) || {r} / {xv} != {yv})",
                                lit(i64::from(i32::MIN)),
                                lit(i64::from(i32::MIN))
                            )),
                        }
                        if k == Kind::U64 {
                            self.fail_if(&format!("{r} < 0"));
                        }
                        r
                    }
                }
            }
            BinOp::Div | BinOp::Rem => {
                let t = if k == Kind::U32 { "u32" } else { "i32" };
                let zero = if k == Kind::U32 { "0u" } else { "0" };
                let (xv, yv) = (self.tmp(t), self.tmp(t));
                self.line(&format!("{xv} = {x}; {yv} = {y};"));
                self.fail_if(&format!("{yv} == {zero}"));
                if op == BinOp::Div && !matches!(k, Kind::U32 | Kind::Small) {
                    self.fail_if(&format!("{xv} == {} && {yv} == -1", lit(i64::from(i32::MIN))));
                }
                self.settle();
                let sym = if op == BinOp::Div { "/" } else { "%" };
                match k {
                    Kind::U32 => format!("bitcast<i32>({xv} {sym} {yv})"),
                    Kind::Small => {
                        let r = self.tmp("i32");
                        self.line(&format!("{r} = {xv} {sym} {yv};"));
                        self.checked(bits, signed, &r)
                    }
                    _ => {
                        if op == BinOp::Div {
                            format!("({xv} / {yv})")
                        } else {
                            format!("select({xv} % {yv}, 0, {yv} == -1)")
                        }
                    }
                }
            }
            BinOp::Shl | BinOp::Shr => {
                let n = self.tmp("u32");
                let yu = if k == Kind::U32 { y.clone() } else { format!("u32({y})") };
                self.line(&format!("{n} = {yu};"));
                self.fail_if(&format!("{n} >= {bits}u"));
                match (op, k) {
                    (BinOp::Shl, Kind::U32) => format!("bitcast<i32>({x} << {n})"),
                    (BinOp::Shr, Kind::U32) => format!("bitcast<i32>({x} >> {n})"),
                    (BinOp::Shl, Kind::Small) => repr(bits, &format!("({x} << {n})")),
                    (BinOp::Shr, Kind::Small) => format!("({x} >> {n})"),
                    (BinOp::Shl, _) if bits == 32 => format!("({x} << {n})"),
                    (BinOp::Shr, _) if bits == 32 => format!("({x} >> {n})"),
                    (BinOp::Shl, _) => {
                        // 64 bits within 32: nothing may be shifted out.
                        let (xv, r) = (self.tmp("i32"), self.tmp("i32"));
                        self.line(&format!("{xv} = {x};"));
                        self.fail_if(&format!("{xv} != 0 && {n} >= 31u"));
                        self.line(&format!("{r} = {xv} << ({n} & 31u);"));
                        self.fail_if(&format!("({r} >> ({n} & 31u)) != {xv}"));
                        if k == Kind::U64 {
                            self.fail_if(&format!("{r} < 0"));
                        }
                        r
                    }
                    _ => format!("({x} >> min({n}, 31u))"),
                }
            }
            _ => unreachable!("handled above"),
        })
    }

    fn cast(&mut self, from: Num, to: Num, value: &Operand) -> Result<String, NoWgsl> {
        match (from, to) {
            (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
                let m = self.value(value, fb, fs);
                let (tlo, thi) = range(tb, ts);
                if kind(fb, fs) == Kind::U32 {
                    let w = self.tmp("u32");
                    self.line(&format!("{w} = {m};"));
                    if thi < i64::from(u32::MAX) {
                        self.fail_if(&format!("{w} > {thi}u"));
                    }
                    return Ok(repr(tb, &format!("bitcast<i32>({w})")));
                }
                let w = self.tmp("i32");
                self.line(&format!("{w} = {m};"));
                if tlo > i64::from(i32::MIN) {
                    self.fail_if(&format!("{w} < {}", lit(tlo)));
                }
                if thi < i64::from(i32::MAX) {
                    self.fail_if(&format!("{w} > {}", lit(thi)));
                }
                Ok(repr(tb, &w))
            }
            (Num::Int { bits, signed }, Num::Float { bits: 32 }) => {
                let m = self.value(value, bits, signed);
                Ok(format!("f32({m})"))
            }
            (Num::Float { bits: 32 }, Num::Int { bits, signed }) => {
                let v = self.operand(value);
                let x = self.tmp("f32");
                self.line(&format!("{x} = {v};"));
                self.fail_if(&format!("trunc({x}) != {x}"));
                let (lo, hi) = if bits == 32 && !signed {
                    (0.0, 4294967296.0)
                } else {
                    let (lo, hi) = range(bits, signed);
                    (lo as f64, hi as f64 + 1.0)
                };
                self.fail_if(&format!("!({x} >= {} && {x} < {})", float_lit(lo), float_lit(hi)));
                self.settle();
                if bits == 32 && !signed {
                    Ok(format!("bitcast<i32>(u32({x}))"))
                } else {
                    Ok(repr(bits, &format!("i32({x})")))
                }
            }
            (Num::Float { .. } | Num::Int { .. }, Num::Float { .. }) | (Num::Float { .. }, Num::Int { .. }) => {
                Err(F64.into())
            }
            _ => Err("it computes in `f16`".into()),
        }
    }
}

const F64: &str = "it computes in `f64`, which WebGPU does not have";

/// The WGSL form of a C mathematical function of `float`s, when WGSL has
/// it as a built-in function.
fn math_function(symbol: &str) -> Option<&'static str> {
    Some(match symbol.strip_suffix('f')? {
        "sqrt" => "sqrt",
        "fabs" => "abs",
        "floor" => "floor",
        "ceil" => "ceil",
        "trunc" => "trunc",
        "fmin" => "min",
        "fmax" => "max",
        "exp" => "exp",
        "exp2" => "exp2",
        "log" => "log",
        "log2" => "log2",
        "pow" => "pow",
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "asin" => "asin",
        "acos" => "acos",
        "atan" => "atan",
        "atan2" => "atan2",
        "sinh" => "sinh",
        "cosh" => "cosh",
        "tanh" => "tanh",
        "asinh" => "asinh",
        "acosh" => "acosh",
        "atanh" => "atanh",
        _ => return None,
    })
}

/// Whether block `t` does nothing but fail.
fn fails(flat: &crate::Flat, t: u32) -> bool {
    let b = &flat.blocks[t as usize];
    b.stmts.is_empty() && matches!(b.term, FTerm::Fail)
}

/// The blocks before each block, and whether control comes back to it.
fn ways(flat: &crate::Flat) -> (Vec<Vec<u32>>, Vec<bool>) {
    let n = flat.blocks.len();
    let next = |b: usize| match &flat.blocks[b].term {
        FTerm::Goto(a) => vec![*a],
        FTerm::Branch(_, a, c) => vec![*a, *c],
        FTerm::Return | FTerm::Fail => vec![],
    };
    let live = reachable(flat);
    let mut before = vec![Vec::new(); n];
    let mut looped = vec![false; n];
    for b in (0..n).filter(|b| live[*b]) {
        for s in next(b) {
            before[s as usize].push(b as u32);
        }
        let mut seen = vec![false; n];
        let mut todo = next(b);
        while let Some(x) = todo.pop() {
            looped[b] |= x as usize == b;
            if !std::mem::replace(&mut seen[x as usize], true) {
                todo.extend(next(x as usize));
            }
        }
    }
    (before, looped)
}

/// The statements of block `at`; `shared_at` is where each of the block's
/// shared arrays starts.
fn statements(w: &mut Writer, k: &Kernel, shared_at: &[u32], at: u32) -> Result<String, NoWgsl> {
    let block = &k.flat.blocks[at as usize];
    w.body.clear();
    w.unsettled = !w.before[at as usize].iter().all(|b| w.settled.contains(b));
    for s in &block.stmts {
        match s {
            FStmt::Assign(p, rv) => w.assign(*p, rv)?,
            FStmt::Barrier => {
                return Err("it calls `thread.sync()`: WGSL allows a barrier only where every thread of the block reaches it together".into());
            }
            FStmt::Shared { dest, index, count } => {
                let (ptr_at, count_at) = k.slice_fields;
                let base = format!("(DOVY_SHARED + {})", shared_at[*index as usize]);
                w.store(Place { offset: dest.offset + ptr_at, ty: MTy::Ptr, ..*dest }, &base);
                w.store(Place { offset: dest.offset + count_at, ty: MTy::I64, ..*dest }, &lit(*count));
            }
            FStmt::Math { dest, symbol, args } => {
                if !crate::math_is_f32(symbol) {
                    return Err(F64.into());
                }
                let Some(f) = math_function(symbol) else {
                    return Err(format!("WGSL has no `{symbol}` of the precision Dovy promises"));
                };
                let vs: Vec<String> = args.iter().map(|a| w.operand(a)).collect();
                let call = format!("{f}({})", vs.join(", "));
                match dest {
                    Some(p) => w.store(*p, &call),
                    None => w.line(&format!("_ = {call};")),
                }
            }
            FStmt::Own { dest, own, args, .. } => {
                let vs: Vec<String> = args.iter().map(|a| w.operand(a)).collect();
                let call = own.expression(&vs);
                match dest {
                    Some(p) => w.store(*p, &call),
                    None => w.line(&format!("_ = {call};")),
                }
            }
            FStmt::Copy { dst, src } => {
                if dst.ty.is_agg() {
                    if matches!(dst.base, Base::Deref(_)) || matches!(src.base, Base::Deref(_)) {
                        w.settle();
                    }
                    let n = match dst.ty {
                        MTy::Agg(l) => k.program.layouts[l.0 as usize].size,
                        _ => 0,
                    };
                    let (d, s2) = (w.address(*dst), w.address(*src));
                    // Word by word when the size is one of words, as the
                    // sizes and the places of value types nearly always are.
                    if let (Some(d), Some(s), 0) = (w.own(dst), w.own(src), n % 4) {
                        for i in 0..n / 4 {
                            w.line(&format!("dovy_private[{}] = dovy_private[{}];", d + i, s + i));
                        }
                        continue;
                    }
                    w.line(&format!(
                        "for (var i = 0; i < {n}; i++) {{ dovy_stsub({d} + i, bitcast<u32>(dovy_ld8({s2} + i)), 0xFFu); }}"
                    ));
                } else {
                    let v = w.load(*src);
                    w.store(*dst, &v);
                }
            }
        }
    }
    let soft = w.soft.contains(&at);
    if w.unsettled && !soft {
        // A check that ends the block leaves for those before it too.
        let fails = |t: u32| fails(&k.flat, t);
        let next = match &block.term {
            FTerm::Goto(a) => vec![*a],
            FTerm::Branch(_, a, b) => vec![*a, *b],
            FTerm::Return | FTerm::Fail => vec![],
        };
        match &block.term {
            FTerm::Branch(Operand::Copy(p), a, b) if w.is_var(p) && a != b && (fails(*a) || fails(*b)) => {
                let Base::Local(l) = p.base else { unreachable!() };
                w.line(&format!("l{0} = select(l{0}, {1}, dovy_bad);", l.0, i32::from(fails(*a))));
                w.unsettled = false;
            }
            FTerm::Fail => w.unsettled = false,
            FTerm::Goto(_) | FTerm::Branch(..)
                if !w.looped[at as usize] && next.iter().all(|n| !w.looped[*n as usize]) => {}
            _ => w.settle(),
        }
    }
    if !w.unsettled && !soft {
        w.settled.insert(at);
    }
    Ok(std::mem::take(&mut w.body))
}

/// The blocks of the kernel as the cases of a `switch` in a loop: for a
/// graph that does not nest.
fn as_cases(w: &mut Writer, k: &Kernel, shared_at: &[u32], live: &[bool]) -> Result<String, NoWgsl> {
    let mut out = String::from("    var dovy_next: i32 = 0;\n    loop {\n        switch dovy_next {\n");
    for (b, block) in k.flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        let code = statements(w, k, shared_at, b as u32)?;
        let term = match &block.term {
            FTerm::Goto(t) => format!("dovy_next = {t};"),
            FTerm::Branch(c, a, e) => {
                let c = w.operand(c);
                format!("dovy_next = select({e}, {a}, ({c}) != 0);")
            }
            FTerm::Return => "return;".into(),
            FTerm::Fail => "dovy_fail_at(dovy_index); return;".into(),
        };
        let _ = write!(out, "        case {b}: {{\n{code}            {term}\n        }}\n");
    }
    out.push_str("        default: { return; }\n        }\n    }\n");
    Ok(out)
}

/// The blocks of the kernel as loops and branches ([`crate::structure`]).
fn as_nested(w: &mut Writer, k: &Kernel, shared_at: &[u32], pieces: &[Piece]) -> Result<String, NoWgsl> {
    let w = std::cell::RefCell::new(w);
    let mut source = Source {
        code: &mut |b, indent| {
            let text = statements(&mut w.borrow_mut(), k, shared_at, b)?;
            Ok(text.lines().map(|l| format!("{indent}{}\n", l.trim_start())).collect())
        },
        condition: &mut |c| w.borrow_mut().operand(c),
        words: Words::Wgsl,
        real: structure::broken(pieces),
        far: false,
    };
    let text = source.write(pieces, "    ")?;
    Ok(if source.far { format!("    var dovy_to: i32 = 0;\n{text}") } else { text })
}

/// The kernel as WGSL, or why it has none.
pub fn write(k: &Kernel) -> Result<String, NoWgsl> {
    let flat = &k.flat;
    let own = crate::own::backend(flat);
    if let Some(b) = own.filter(|b| !matches!(*b, "vulkan" | "webgpu")) {
        return Err(crate::own::elsewhere(b));
    }
    for t in &flat.locals {
        if *t == MTy::F64 {
            return Err("it uses `f64`, which WebGPU does not have".into());
        }
    }
    let live = reachable(flat);
    // Value types, and scalars whose address is taken, live in the
    // thread's memory.
    let mut kept: HashSet<u32> = HashSet::new();
    for (i, t) in flat.locals.iter().enumerate() {
        if t.is_agg() {
            kept.insert(i as u32);
        }
    }
    for (b, block) in flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        for s in &block.stmts {
            let FStmt::Assign(_, rv) = s else { continue };
            let ops: Vec<&Operand> = match rv {
                Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => vec![a],
                Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _) => vec![a, c],
                Rvalue::Fma(_, a, c, d) | Rvalue::Select(_, a, c, d) => vec![a, c, d],
                Rvalue::Splat(_) => vec![],
            };
            for o in ops {
                if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
                    kept.insert(l.0);
                }
            }
        }
    }
    let mut arrays = std::collections::HashMap::new();
    let mut private = 0u32;
    let mut sorted: Vec<u32> = kept.into_iter().collect();
    sorted.sort_unstable();
    for i in sorted {
        let size = match flat.locals[i as usize] {
            MTy::Agg(l) => k.program.layouts[l.0 as usize].size.max(1),
            s => crate::scalar_size(s, 8),
        };
        arrays.insert(i, private);
        private += size.div_ceil(16) * 16;
    }
    let (before, looped) = ways(flat);
    let mut w = Writer {
        decls: Vec::new(),
        body: String::new(),
        next: 0,
        arrays,
        wide: None,
        unsettled: false,
        before,
        looped,
        settled: HashSet::new(),
        soft: HashSet::new(),
    };
    for (i, t) in flat.locals.iter().enumerate() {
        if w.arrays.contains_key(&(i as u32)) {
            continue;
        }
        let ty = if *t == MTy::F32 { "f32" } else { "i32" };
        w.decls.push(format!("    var l{i}: {ty};"));
    }
    // The block's shared arrays, one after the other.
    let mut shared_at = Vec::new();
    let mut shared = 0u32;
    for bytes in &flat.shared {
        shared_at.push(shared);
        shared += (*bytes as u32).div_ceil(16) * 16;
    }
    // The thread and the parameters, into their variables.
    let mut setup = String::new();
    let thread = flat.params[0];
    let dims = [
        "vec3<i32>(dovy_global)",
        "vec3<i32>(dovy_local)",
        "vec3<i32>(dovy_block)",
        "vec3<i32>(i32(dovy_block_size), 1, 1)",
        "vec3<i32>(dovy_blocks)",
    ];
    let thread_at = w.arrays.get(&thread.0).copied().unwrap_or(0);
    for (d, off) in k.thread.dims.iter().enumerate() {
        for (axis, xo) in k.thread.xyz.iter().enumerate() {
            let a = ["x", "y", "z"][axis];
            let at = thread_at + off + xo;
            let _ = writeln!(
                setup,
                "    dovy_private[{}] = bitcast<u32>({}.{a}); dovy_private[{}] = 0u;",
                at / 4,
                dims[d],
                at / 4 + 1
            );
        }
    }
    // The words of the arguments: 2 for a scalar, 4 for a slice.
    let mut word = 0u32;
    let mut checks = String::new();
    for (i, e) in k.entry.iter().enumerate() {
        let local = flat.params[i + 1];
        let lt = flat.locals[local.0 as usize];
        match e {
            EntryParam::Scalar(t) => {
                let raw = format!("dovy_args[{word}]");
                let v = match t {
                    MTy::F32 => format!("bitcast<f32>({raw})"),
                    MTy::I8 => repr(8, &format!("bitcast<i32>({raw})")),
                    MTy::I16 => repr(16, &format!("bitcast<i32>({raw})")),
                    MTy::I32 => format!("bitcast<i32>({raw})"),
                    MTy::F64 => return Err(F64.into()),
                    _ => {
                        let _ = writeln!(
                            checks,
                            "    if (bitcast<i32>(dovy_args[{}]) != (bitcast<i32>({raw}) >> 31u)) {{ dovy_fail_at(dovy_index); return; }}",
                            word + 1
                        );
                        format!("bitcast<i32>({raw})")
                    }
                };
                if let Some(&at) = w.arrays.get(&local.0) {
                    let _ = writeln!(setup, "    dovy_private[{}] = bitcast<u32>({v});", at / 4);
                    if crate::scalar_size(lt, 8) == 8 {
                        let _ = writeln!(setup, "    dovy_private[{}] = dovy_args[{}];", at / 4 + 1, word + 1);
                    }
                } else {
                    let _ = writeln!(setup, "    l{} = {v};", local.0);
                }
                word += 2;
            }
            EntryParam::Slice => {
                let (po, co) = k.slice_fields;
                let at = w.arrays.get(&local.0).copied().unwrap_or(0);
                for (field, src) in [(po, word), (co, word + 2)] {
                    let _ = writeln!(
                        setup,
                        "    dovy_private[{}] = dovy_args[{src}]; dovy_private[{}] = dovy_args[{}];",
                        (at + field) / 4,
                        (at + field) / 4 + 1,
                        src + 1
                    );
                }
                word += 4;
            }
            EntryParam::Bytes(l) => {
                let n = k.program.layouts[l.0 as usize].size;
                let at = w.arrays.get(&local.0).copied().unwrap_or(0);
                for j in 0..n.div_ceil(4) {
                    let _ = writeln!(setup, "    dovy_private[{}] = dovy_args[{}];", at / 4 + j, word + j);
                }
                word += n.div_ceil(8) * 2;
            }
        }
    }
    let threads_word = word;
    let body = match structure::nest(flat) {
        Some(pieces) => {
            for (b, block) in flat.blocks.iter().enumerate() {
                if let FTerm::Branch(_, x, y) = &block.term {
                    let on = if fails(flat, *x) { *y } else { *x };
                    if x != y && (fails(flat, *x) || fails(flat, *y)) && !w.looped[b] && !w.looped[on as usize] {
                        w.soft.insert(b as u32);
                    }
                }
            }
            let pieces = structure::softened(pieces, &w.soft);
            as_nested(&mut w, k, &shared_at, &pieces)?
        }
        None => as_cases(&mut w, k, &shared_at, &live)?,
    };
    if let Some(v) = w.wide {
        return Err(format!("it uses the constant {v}, past the 32 bits WebGPU's integers have"));
    }
    let mut out = prelude(shared > 0, body.contains("(DOVY_PRIVATE +"));
    if own == Some("webgpu") {
        // The threads of a group need not all reach a call of the group's, as
        // on the other backends; naga knows neither line, nor needs them.
        out = format!("enable subgroups;\ndiagnostic(off, subgroup_uniformity);\n{out}");
    }
    let lanes = if own.is_some() {
        ", @builtin(subgroup_invocation_id) dovy_lane: u32, @builtin(subgroup_size) dovy_lanes: u32"
    } else {
        ""
    };
    let words = (private / 4).max(1);
    let _ = writeln!(out, "var<private> dovy_private: array<u32, {words}>;");
    let _ = writeln!(
        out,
        "fn dovy_private_at(a: i32) -> u32 {{ return min(u32(a - DOVY_PRIVATE) >> 2u, {}u); }}",
        words - 1
    );
    if shared > 0 {
        let _ = writeln!(out, "var<workgroup> dovy_shared: array<atomic<u32>, {}>;", shared / 4);
        let _ = writeln!(
            out,
            "fn dovy_shared_at(a: i32) -> u32 {{ return min(u32(a - DOVY_SHARED) >> 2u, {}u); }}",
            shared / 4 - 1
        );
    }
    let _ = writeln!(out, "\n// A Dovy kernel (chapter 27.7), written by dovy_codegen_gpu.");
    let _ = writeln!(out, "@compute @workgroup_size(dovy_block_size)");
    let _ = writeln!(
        out,
        "fn {}(@builtin(global_invocation_id) dovy_global: vec3<u32>, @builtin(local_invocation_id) dovy_local: vec3<u32>, @builtin(workgroup_id) dovy_block: vec3<u32>, @builtin(num_workgroups) dovy_blocks: vec3<u32>{lanes}) {{",
        flat.name
    );
    let _ = writeln!(out, "    let dovy_index = i32(dovy_global.x);");
    let _ = writeln!(out, "    if (dovy_index >= bitcast<i32>(dovy_args[{threads_word}])) {{ return; }}");
    if body.contains("dovy_bad") {
        out.push_str("    var dovy_bad: bool = false;\n");
    }
    for d in &w.decls {
        out.push_str(d);
        out.push('\n');
    }
    out.push_str(&checks);
    out.push_str(&setup);
    out.push_str(&body);
    out.push_str("}\n");
    Ok(out)
}
