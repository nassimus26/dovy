// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as Metal Shading Language source.
//!
//! Metal has no `goto`, so the blocks of the kernel are nested as loops and
//! branches ([`crate::structure`]), and every variable is declared before
//! them. A value
//! type held in a variable is an array of bytes read at its fields'
//! offsets, as MIR reads it. Metal's integers overflow silently (and
//! signed overflow is undefined), so the checks the CPU makes are written
//! out with unsigned arithmetic. A pointer is a pointer into device memory
//! unless it was made from the address of a variable; Metal has no
//! `double`, so a kernel computing in `f64` has no Metal form.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use dovy_mir::{Base, BinOp, Const, LocalId, MTy, Num, Operand, Place, Rvalue, UnOp};

use crate::structure::{self, Piece, Source, Words};
use crate::{EntryParam, FStmt, FTerm, Kernel, reachable};

/// What the Metal source of every kernel starts with: the checked
/// arithmetic, one overload per integer type.
const PRELUDE: &str = r#"#include <metal_stdlib>
using namespace metal;

#define DOVY_SIGNED(T, U) \
static inline bool dovy_add(T a, T b, thread T& r) { r = T(U(a) + U(b)); return ((a ^ r) & (b ^ r)) < 0; } \
static inline bool dovy_sub(T a, T b, thread T& r) { r = T(U(a) - U(b)); return ((a ^ b) & (a ^ r)) < 0; }
#define DOVY_UNSIGNED(U) \
static inline bool dovy_add(U a, U b, thread U& r) { r = a + b; return r < a; } \
static inline bool dovy_sub(U a, U b, thread U& r) { r = a - b; return a < b; }
DOVY_SIGNED(char, uchar)
DOVY_SIGNED(short, ushort)
DOVY_SIGNED(int, uint)
DOVY_SIGNED(long, ulong)
DOVY_UNSIGNED(uchar)
DOVY_UNSIGNED(ushort)
DOVY_UNSIGNED(uint)
DOVY_UNSIGNED(ulong)
// A failing thread writes its index plus one, the smallest of them kept.
static inline void dovy_fail_at(device long* failed, long index) {
    uint seen = 0, mine = uint(index) + 1;
    while (!atomic_compare_exchange_weak_explicit((device atomic_uint*)failed, &seen, mine, memory_order_relaxed, memory_order_relaxed)) {
        if (seen != 0 && seen <= mine) { return; }
    }
}
// The C functions Metal lacks, from its `precise` ones: Kahan's forms of
// expm1 and log1p, a cube root corrected by one Newton step, and erf and
// erfc as fdlibm computes them in `float` (s_erff.c).
static inline float dovy_expm1(float x) {
    float u = precise::exp(x);
    if (u == 1.0f || isinf(u)) { return u == 1.0f ? x : u; }
    float m = u - 1.0f;
    if (m == -1.0f) { return -1.0f; }
    return m * (x / precise::log(u));
}
static inline float dovy_log1p(float x) {
    float u = 1.0f + x;
    if (u == 1.0f || isinf(u)) { return u == 1.0f ? x : u; }
    return precise::log(u) * (x / (u - 1.0f));
}
static inline float dovy_cbrt(float x) {
    if (x == 0.0f || isinf(x) || isnan(x)) { return x; }
    float a = fabs(x);
    float t = precise::pow(a, 1.0f / 3.0f);
    t = t - (t - a / (t * t)) * (1.0f / 3.0f);
    return copysign(t, x);
}
static inline float dovy_erfc_tail(float x) {
    float s = 1.0f / (x * x);
    float R, S;
    if (x < 1.0f / 0.35f) {
        R = -9.8649440333e-03f + s * (-6.9385856390e-01f + s * (-1.0558626175e+01f + s * (-6.2375331879e+01f
            + s * (-1.6239666748e+02f + s * (-1.8460508728e+02f + s * (-8.1287437439e+01f + s * -9.8143291473e+00f))))));
        S = 1.0f + s * (1.9651271820e+01f + s * (1.3765776062e+02f + s * (4.3456588745e+02f + s * (6.4538726807e+02f
            + s * (4.2900814819e+02f + s * (1.0863500214e+02f + s * (6.5702495575e+00f + s * -6.0424413532e-02f)))))));
    } else {
        R = -9.8649431020e-03f + s * (-7.9928326607e-01f + s * (-1.7757955551e+01f + s * (-1.6063638306e+02f
            + s * (-6.3756646729e+02f + s * (-1.0250950928e+03f + s * -4.8351919556e+02f)))));
        S = 1.0f + s * (3.0338060379e+01f + s * (3.2579251099e+02f + s * (1.5367296143e+03f + s * (3.1998581543e+03f
            + s * (2.5530502930e+03f + s * (4.7452853394e+02f + s * -2.2440952301e+01f))))));
    }
    float z = as_type<float>(as_type<uint>(x) & 0xffffe000u);
    return precise::exp(-z * z - 0.5625f) * precise::exp((z - x) * (z + x) + R / S) / x;
}
static inline float dovy_erf_small(float x) {
    float z = x * x;
    float r = 1.2837916613e-01f + z * (-3.2504209876e-01f + z * (-2.8481749818e-02f + z * (-5.7702702470e-03f
        + z * -2.3763017452e-05f)));
    float s = 1.0f + z * (3.9791721106e-01f + z * (6.5022252500e-02f + z * (5.0813062117e-03f
        + z * (1.3249473704e-04f + z * -3.9602282413e-06f))));
    return r / s;
}
static inline float dovy_erf_mid(float s) {
    float p = -2.3621185683e-03f + s * (4.1485610604e-01f + s * (-3.7220788002e-01f + s * (3.1834661961e-01f
        + s * (-1.1089469492e-01f + s * (3.5478305072e-02f + s * -2.1663755178e-03f)))));
    float q = 1.0f + s * (1.0642088205e-01f + s * (5.4039794207e-01f + s * (7.1828655899e-02f
        + s * (1.2617121637e-01f + s * (1.3637083583e-02f + s * 1.1984500103e-02f)))));
    return p / q;
}
static inline float dovy_erf(float x) {
    float a = fabs(x);
    if (isnan(x)) { return x; }
    if (a < 0.84375f) { return x + x * dovy_erf_small(x); }
    if (a < 1.25f) { return copysign(8.4506291151e-01f + dovy_erf_mid(a - 1.0f), x); }
    if (a >= 4.0f) { return copysign(1.0f, x); }
    return copysign(1.0f - dovy_erfc_tail(a), x);
}
static inline float dovy_erfc(float x) {
    float a = fabs(x);
    if (isnan(x)) { return x; }
    if (a < 0.84375f) {
        float y = dovy_erf_small(x);
        return x < 0.25f ? 1.0f - (x + x * y) : 0.5f - (x * y + (x - 0.5f));
    }
    if (a < 1.25f) {
        float p = dovy_erf_mid(a - 1.0f);
        return x >= 0.0f ? (1.0f - 8.4506291151e-01f) - p : 1.0f + (8.4506291151e-01f + p);
    }
    if (a < 10.0f) {
        if (x < -4.0f) { return 2.0f; }
        float r = dovy_erfc_tail(a);
        return x > 0.0f ? r : 2.0f - r;
    }
    return x > 0.0f ? 0.0f : 2.0f;
}
static inline bool dovy_mul(char a, char b, thread char& r) { int w = int(a) * int(b); r = char(w); return w < -128 || w > 127; }
static inline bool dovy_mul(short a, short b, thread short& r) { int w = int(a) * int(b); r = short(w); return w < -32768 || w > 32767; }
static inline bool dovy_mul(int a, int b, thread int& r) { long w = long(a) * long(b); r = int(w); return w < -2147483648L || w > 2147483647L; }
static inline bool dovy_mul(long a, long b, thread long& r) {
    if (a == long(int(a)) && b == long(int(b))) { r = long(int(a)) * long(int(b)); return false; }
    r = long(ulong(a) * ulong(b)); long h = mulhi(a, b); return h != (r < 0 ? -1L : 0L);
}
// Apple GPUs divide in 32 bits. The division of 64 is a loop, which no
// compiler runs beside the short form to choose between the two after.
static inline ulong dovy_long_division(ulong a, ulong b, bool rest) {
    ulong q = 0, r = 0;
    for (int i = 63; i >= 0; i--) {
        bool over = (r >> 63) != 0;
        r = (r << 1) | ((a >> i) & 1);
        if (over || r >= b) { r -= b; q |= 1UL << i; }
    }
    return rest ? r : q;
}
static inline ulong dovy_size(long a) { return a < 0 ? 0UL - ulong(a) : ulong(a); }
static inline long dovy_div(long a, long b) {
    if (((ulong(a) | ulong(b)) >> 32) == 0) { return long(uint(a) / uint(b)); }
    ulong q = dovy_long_division(dovy_size(a), dovy_size(b), false);
    return long((a < 0) != (b < 0) ? 0UL - q : q);
}
static inline long dovy_rem(long a, long b) {
    if (((ulong(a) | ulong(b)) >> 32) == 0) { return long(uint(a) % uint(b)); }
    ulong r = dovy_long_division(dovy_size(a), dovy_size(b), true);
    return long(a < 0 ? 0UL - r : r);
}
static inline bool dovy_mul(uchar a, uchar b, thread uchar& r) { uint w = uint(a) * uint(b); r = uchar(w); return w > 255u; }
static inline bool dovy_mul(ushort a, ushort b, thread ushort& r) { uint w = uint(a) * uint(b); r = ushort(w); return w > 65535u; }
static inline bool dovy_mul(uint a, uint b, thread uint& r) { ulong w = ulong(a) * ulong(b); r = uint(w); return w > 4294967295UL; }
static inline bool dovy_mul(ulong a, ulong b, thread ulong& r) { r = a * b; return mulhi(a, b) != 0UL; }
"#;

/// Why a kernel has no Metal form.
pub type NoMetal = String;

fn signed_ty(bits: u8) -> &'static str {
    match bits {
        8 => "char",
        16 => "short",
        32 => "int",
        _ => "long",
    }
}

/// The smallest integer of `bits` bits: that of 64 has no literal, its
/// digits being past the largest one.
fn int_min(bits: u8) -> String {
    match bits {
        64 => "(-9223372036854775807L - 1L)".into(),
        _ => format!("{}({})", signed_ty(bits), crate::ptx_int_min(bits)),
    }
}

fn unsigned_ty(bits: u8) -> &'static str {
    match bits {
        8 => "uchar",
        16 => "ushort",
        32 => "uint",
        _ => "ulong",
    }
}

/// The Metal type of a scalar held in memory or a variable: integers are
/// kept signed, as bits; how they are read is the operation's.
fn scalar(t: MTy) -> &'static str {
    match t {
        MTy::I8 => "char",
        MTy::I16 => "short",
        MTy::I32 => "int",
        MTy::I64 => "long",
        MTy::F32 => "float",
        MTy::F64 => "double",
        MTy::Ptr => "device uchar*",
        _ => "uchar*",
    }
}

/// A float constant of Metal source; Metal has only `float` (a kernel
/// with `f64` has no Metal form), so its bits are those of an `f32`.
fn float_lit(v: f64) -> String {
    if v.is_nan() {
        return "NAN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "INFINITY".into() } else { "(-INFINITY)".into() };
    }
    // Its bits, exactly.
    let f = v as f32;
    format!("as_type<float>(0x{:08X}u)", f.to_bits())
}

type Split = BTreeMap<u32, BTreeMap<u32, MTy>>;

struct Writer {
    decls: Vec<String>,
    body: String,
    next: u32,
    /// Locals kept as arrays of bytes: value types, and scalars whose
    /// address is taken.
    arrays: HashSet<u32>,
    /// Value types kept as a variable for each scalar in them, by offset.
    split: Split,
    /// Pointer locals that address a variable, not device memory.
    thread_ptrs: HashSet<u32>,
    /// Pointer locals into the block's shared array of this index.
    group_ptrs: HashMap<u32, u32>,
    /// Slices held at a local and offset that are the block's shared
    /// array of this index.
    group_slices: HashMap<(u32, u32), u32>,
    /// Where a `GpuSlice` keeps its address and its count.
    slice_fields: (u32, u32),
    indent: String,
}

impl Writer {
    fn tmp(&mut self, ty: &str) -> String {
        self.next += 1;
        let name = format!("t{}", self.next);
        self.decls.push(format!("    {ty} {name};"));
        name
    }

    fn line(&mut self, s: &str) {
        let _ = writeln!(self.body, "{}{s}", self.indent);
    }

    fn fail_if(&mut self, cond: &str) {
        let s = format!("if ({cond}) {{ dovy_fail(); }}");
        self.line(&s);
    }

    fn space_of(&self, l: LocalId) -> &'static str {
        if self.group_ptrs.contains_key(&l.0) {
            "threadgroup"
        } else if self.thread_ptrs.contains(&l.0) {
            "thread"
        } else {
            "device"
        }
    }

    /// The shared array a pointer read from place `p` addresses, when `p`
    /// is the address field of a shared array's slice.
    fn group_of(&self, p: &Place) -> Option<u32> {
        let Base::Local(l) = p.base else { return None };
        let at = p.offset.checked_sub(self.slice_fields.0)?;
        self.group_slices.get(&(l.0, at)).copied()
    }

    /// The bytes a place starts at, as a pointer expression, and its
    /// address space.
    fn base(&self, p: Place) -> (String, &'static str) {
        match p.base {
            Base::Local(l) => (format!("(l{} + {})", l.0, p.offset), "thread"),
            Base::Deref(l) => (format!("(l{} + {})", l.0, p.offset), self.space_of(l)),
        }
    }

    /// A place as an lvalue.
    fn lvalue(&self, p: Place) -> String {
        if let Base::Local(l) = p.base
            && self.split.contains_key(&l.0)
        {
            return format!("l{}_{}", l.0, p.offset);
        }
        if let Base::Local(l) = p.base
            && !self.arrays.contains(&l.0)
            && p.offset == 0
        {
            return format!("l{}", l.0);
        }
        let (b, space) = self.base(p);
        let t = match p.ty {
            MTy::Ptr => "device uchar*".to_string(),
            t => scalar(t).to_string(),
        };
        format!("(*(({t} {space}*){b}))")
    }

    fn operand(&mut self, o: &Operand) -> String {
        match o {
            Operand::Copy(p) => self.lvalue(*p),
            Operand::Addr(p) => self.base(*p).0,
            Operand::Const(Const::Int(v, t)) => match t {
                MTy::Ptr => {
                    if *v == 0 {
                        "nullptr".into()
                    } else {
                        format!("((device uchar*)nullptr + {v})")
                    }
                }
                MTy::I64 => {
                    if *v == i64::MIN {
                        "(-9223372036854775807L - 1L)".into()
                    } else {
                        format!("{v}L")
                    }
                }
                MTy::I32 => format!("int({v})"),
                MTy::I16 => format!("short({v})"),
                _ => format!("char({v})"),
            },
            Operand::Const(Const::F32(v)) => float_lit(f64::from(*v)),
            Operand::Const(Const::F64(v)) => format!("double({})", float_lit(*v)),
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

    /// An integer operand read as `bits` bits, signed or not.
    fn int(&mut self, o: &Operand, bits: u8, signed: bool) -> String {
        let v = self.operand(o);
        let t = if signed { signed_ty(bits) } else { unsigned_ty(bits) };
        format!("{t}({v})")
    }

    /// Store `value`, an expression, into place `p`.
    fn store(&mut self, p: Place, value: &str) {
        let lv = self.lvalue(p);
        let s = format!("{lv} = {value};");
        self.line(&s);
    }

    fn assign(&mut self, p: Place, rv: &Rvalue) -> Result<(), NoMetal> {
        // The address of a shared array, read from its slice.
        if let (Base::Local(l), Rvalue::Use(Operand::Copy(src))) = (p.base, rv)
            && let Some(&i) = self.group_ptrs.get(&l.0)
            && self.group_of(src) == Some(i)
        {
            self.store(p, &format!("dovy_shared_{i}"));
            return Ok(());
        }
        let value = match rv {
            Rvalue::Use(o) => {
                let v = self.operand(o);
                match p.ty {
                    MTy::Ptr => v,
                    t => format!("{}({v})", scalar(t)),
                }
            }
            Rvalue::Offset(a, b, k) => {
                let a = self.operand(a);
                let b = self.operand(b);
                format!("({a} + long({b}) * {k}L)")
            }
            Rvalue::Fma(_, a, b, c) => {
                let (a, b, c) = (self.operand(a), self.operand(b), self.operand(c));
                format!("fma({a}, {b}, {c})")
            }
            Rvalue::Select(_, c, a, b) => {
                let (c, a, b) = (self.operand(c), self.operand(a), self.operand(b));
                format!("({c} != 0 ? {a} : {b})")
            }
            Rvalue::Un(op, num, a, _) => match (op, num) {
                (UnOp::Neg, Num::Float { .. }) => format!("(-{})", self.operand(a)),
                (UnOp::Neg, Num::Int { bits, signed }) => {
                    let v = self.int(a, *bits, *signed);
                    if *signed {
                        let min = int_min(*bits);
                        self.fail_if(&format!("{v} == {min}"));
                    }
                    let u = unsigned_ty(*bits);
                    format!("{}({u}(0) - {u}({v}))", signed_ty(*bits))
                }
                (UnOp::Not, Num::Int { bits, .. }) => format!("{}(~{})", signed_ty(*bits), self.int(a, *bits, true)),
                (UnOp::Sqrt, _) => format!("sqrt({})", self.operand(a)),
                _ => return Err("it computes in `f16`".into()),
            },
            Rvalue::Bin(op, num, a, b, _) => self.binary(*op, *num, a, b)?,
            Rvalue::Cast { from, to, value, .. } => self.cast(*from, *to, value)?,
            Rvalue::Splat(_) => unreachable!("refused by `flatten`"),
        };
        self.store(p, &value);
        Ok(())
    }

    fn binary(&mut self, op: BinOp, num: Num, a: &Operand, b: &Operand) -> Result<String, NoMetal> {
        if self.is_pointer(a) || self.is_pointer(b) {
            let (x, y) = (self.operand(a), self.operand(b));
            return Ok(match op {
                BinOp::Add | BinOp::AddWrap => format!("({x} + long({y}))"),
                BinOp::Sub | BinOp::SubWrap if self.is_pointer(b) => format!("long({x} - {y})"),
                BinOp::Sub | BinOp::SubWrap => format!("({x} - long({y}))"),
                BinOp::Eq => format!("char({x} == {y})"),
                BinOp::Ne => format!("char({x} != {y})"),
                _ => return Err("it reads a pointer as a number".into()),
            });
        }
        match num {
            Num::Float { bits } => {
                if bits == 64 {
                    return Err("it computes in `f64`, which Metal GPUs do not have".into());
                }
                let (x, y) = (self.operand(a), self.operand(b));
                Ok(match op {
                    BinOp::Add => format!("({x} + {y})"),
                    BinOp::Sub => format!("({x} - {y})"),
                    BinOp::Mul => format!("({x} * {y})"),
                    BinOp::Div => format!("({x} / {y})"),
                    BinOp::Eq => format!("char({x} == {y})"),
                    BinOp::Ne => format!("char({x} != {y})"),
                    BinOp::Lt => format!("char({x} < {y})"),
                    BinOp::Le => format!("char({x} <= {y})"),
                    BinOp::Gt => format!("char({x} > {y})"),
                    _ => format!("char({x} >= {y})"),
                })
            }
            Num::Int { bits, signed } => {
                let st = signed_ty(bits);
                let ut = unsigned_ty(bits);
                let t = if signed { st } else { ut };
                let (x, y) = (self.int(a, bits, signed), self.int(b, bits, signed));
                Ok(match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul => {
                        let name = match op {
                            BinOp::Add => "dovy_add",
                            BinOp::Sub => "dovy_sub",
                            _ => "dovy_mul",
                        };
                        let r = self.tmp(t);
                        self.fail_if(&format!("{name}({x}, {y}, {r})"));
                        format!("{st}({r})")
                    }
                    BinOp::Div | BinOp::Rem => {
                        let (xv, yv) = (self.tmp(t), self.tmp(t));
                        self.line(&format!("{xv} = {x}; {yv} = {y};"));
                        self.fail_if(&format!("{yv} == {t}(0)"));
                        if !signed {
                            let sym = if op == BinOp::Div { "/" } else { "%" };
                            format!("{st}({xv} {sym} {yv})")
                        } else {
                            let min = int_min(bits);
                            if op == BinOp::Div {
                                self.fail_if(&format!("{xv} == {min} && {yv} == {st}(-1)"));
                                if bits == 64 { format!("dovy_div({xv}, {yv})") } else { format!("{st}({xv} / {yv})") }
                            } else if bits == 64 {
                                format!("({yv} == -1L ? 0L : dovy_rem({xv}, {yv}))")
                            } else {
                                format!("{st}({yv} == {st}(-1) ? {st}(0) : {xv} % {yv})")
                            }
                        }
                    }
                    BinOp::Shl | BinOp::Shr => {
                        let yv = self.tmp(ut);
                        let yu = self.int(b, bits, false);
                        self.line(&format!("{yv} = {yu};"));
                        self.fail_if(&format!("{yv} >= {ut}({bits})"));
                        match (op, signed) {
                            (BinOp::Shl, _) => format!("{st}({ut}({x}) << {yv})"),
                            (_, true) => format!("{st}({x} >> {yv})"),
                            _ => format!("{st}({x} >> {yv})"),
                        }
                    }
                    BinOp::And => format!("{st}({x} & {y})"),
                    BinOp::Or => format!("{st}({x} | {y})"),
                    BinOp::Xor => format!("{st}({x} ^ {y})"),
                    BinOp::AddWrap => format!("{st}({ut}({x}) + {ut}({y}))"),
                    BinOp::SubWrap => format!("{st}({ut}({x}) - {ut}({y}))"),
                    BinOp::MulWrap => format!("{st}({ut}({x}) * {ut}({y}))"),
                    BinOp::Eq => format!("char({x} == {y})"),
                    BinOp::Ne => format!("char({x} != {y})"),
                    BinOp::Lt => format!("char({x} < {y})"),
                    BinOp::Le => format!("char({x} <= {y})"),
                    BinOp::Gt => format!("char({x} > {y})"),
                    BinOp::Ge => format!("char({x} >= {y})"),
                })
            }
            Num::Half { .. } => Err("it computes in `f16`".into()),
        }
    }

    fn cast(&mut self, from: Num, to: Num, value: &Operand) -> Result<String, NoMetal> {
        match (from, to) {
            (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
                let v = self.int(value, fb, fs);
                let (tmin, tmax) = crate::int_range(tb, ts);
                let (fmin, fmax) = crate::int_range(fb, fs);
                let w = self.tmp(if fs { "long" } else { "ulong" });
                self.line(&format!("{w} = {v};"));
                if fs {
                    if tmin > fmin {
                        self.fail_if(&format!("{w} < {}L", tmin as i64));
                    }
                    if tmax < fmax {
                        self.fail_if(&format!("{w} > {}L", tmax as i64));
                    }
                } else if tmax < fmax {
                    self.fail_if(&format!("{w} > {}UL", tmax as u64));
                }
                Ok(format!("{}({w})", signed_ty(tb)))
            }
            (Num::Int { bits, signed }, Num::Float { bits: tb }) => {
                if tb == 64 {
                    return Err("it computes in `f64`, which Metal GPUs do not have".into());
                }
                let v = self.int(value, bits, signed);
                Ok(format!("float({v})"))
            }
            (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
                if fb == 64 {
                    return Err("it computes in `f64`, which Metal GPUs do not have".into());
                }
                let v = self.operand(value);
                let x = self.tmp("float");
                self.line(&format!("{x} = {v};"));
                self.fail_if(&format!("trunc({x}) != {x}"));
                let (lo, hi) = if signed {
                    (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
                } else {
                    (0.0, 2f64.powi(bits as i32))
                };
                self.fail_if(&format!("!({x} >= {} && {x} < {})", float_lit(lo), float_lit(hi)));
                let t = if signed { signed_ty(bits) } else { unsigned_ty(bits) };
                Ok(format!("{}({t}({x}))", signed_ty(bits)))
            }
            (Num::Float { .. }, Num::Float { .. }) => Err("it computes in `f64`, which Metal GPUs do not have".into()),
            _ => Err("it computes in `f16`".into()),
        }
    }
}

/// The Metal form of a C mathematical function of `float`s.
fn math_function(symbol: &str) -> Option<String> {
    let base = symbol.strip_suffix('f')?;
    Some(match base {
        "expm1" | "log1p" | "cbrt" | "erf" | "erfc" => format!("dovy_{base}"),
        "floor" | "ceil" | "round" | "trunc" | "fabs" => base.to_string(),
        _ => format!("precise::{base}"),
    })
}

/// The value types a kernel can keep as a variable for each scalar in them,
/// which stay in registers: those whose address is not taken and whose bytes
/// are always read as the same scalars. Metal's compiler leaves an array of
/// bytes in memory, tens of cycles away.
fn split(k: &Kernel, live: &[bool]) -> Split {
    let flat = &k.flat;
    let agg = |p: &Place| match p.base {
        Base::Local(l) if flat.locals[l.0 as usize].is_agg() => Some(l.0),
        _ => None,
    };
    let mut fields = Split::new();
    let mut whole: BTreeSet<u32> = BTreeSet::new();
    let mut copies: Vec<(Place, Place, u32)> = Vec::new();
    // The scalar `ty` at `at` of `l`: whether it was not known.
    let mut note = |l: u32, at: u32, ty: MTy, whole: &mut BTreeSet<u32>| {
        let known = fields.entry(l).or_default();
        match known.get(&at) {
            Some(t) if *t == ty => false,
            Some(_) => whole.insert(l),
            None => {
                if !matches!(ty, MTy::I8 | MTy::I16 | MTy::I32 | MTy::I64 | MTy::F32 | MTy::Ptr) {
                    whole.insert(l);
                }
                known.insert(at, ty);
                true
            }
        }
    };
    let (ptr_at, count_at) = k.slice_fields;
    for off in k.thread.dims {
        for xo in k.thread.xyz {
            note(flat.params[0].0, off + xo, MTy::I64, &mut whole);
        }
    }
    for (e, local) in k.entry.iter().zip(&flat.params[1..]) {
        if let EntryParam::Slice = e {
            note(local.0, ptr_at, MTy::Ptr, &mut whole);
            note(local.0, count_at, MTy::I64, &mut whole);
        }
    }
    for (b, block) in flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        let mut operands: Vec<&Operand> = Vec::new();
        for s in &block.stmts {
            match s {
                FStmt::Assign(p, rv) => {
                    if let Some(l) = agg(p) {
                        note(l, p.offset, p.ty, &mut whole);
                    }
                    match rv {
                        Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } | Rvalue::Splat(a) => {
                            operands.push(a);
                        }
                        Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _) => operands.extend([a, c]),
                        Rvalue::Fma(_, a, c, d) | Rvalue::Select(_, a, c, d) => operands.extend([a, c, d]),
                    }
                }
                FStmt::Barrier => {}
                FStmt::Shared { dest, .. } => {
                    if let Some(l) = agg(dest) {
                        note(l, dest.offset + ptr_at, MTy::Ptr, &mut whole);
                        note(l, dest.offset + count_at, MTy::I64, &mut whole);
                    }
                }
                FStmt::Math { dest, args, .. } => {
                    if let Some(p) = dest
                        && let Some(l) = agg(p)
                    {
                        note(l, p.offset, p.ty, &mut whole);
                    }
                    operands.extend(args);
                }
                FStmt::Copy { dst, src } => {
                    if let MTy::Agg(t) = dst.ty {
                        copies.push((*dst, *src, k.program.layouts[t.0 as usize].size));
                    } else {
                        for p in [dst, src] {
                            if let Some(l) = agg(p) {
                                note(l, p.offset, p.ty, &mut whole);
                            }
                        }
                    }
                }
            }
        }
        if let FTerm::Branch(c, _, _) = &block.term {
            operands.push(c);
        }
        for o in operands {
            match o {
                Operand::Copy(p) => {
                    if let Some(l) = agg(p) {
                        note(l, p.offset, p.ty, &mut whole);
                    }
                }
                Operand::Addr(p) => {
                    if let Some(l) = agg(p) {
                        whole.insert(l);
                    }
                }
                Operand::Const(_) => {}
            }
        }
    }
    // What is read of a copy is read of what it was copied from.
    let mut fields = std::mem::take(&mut fields);
    let mut changed = true;
    while changed {
        changed = false;
        for (dst, src, size) in &copies {
            let (Some(d), Some(s)) = (agg(dst), agg(src)) else { continue };
            let read: Vec<(u32, MTy)> = fields
                .get(&d)
                .map(|f| f.range(dst.offset..dst.offset + size).map(|(at, t)| (at - dst.offset + src.offset, *t)).collect())
                .unwrap_or_default();
            let known = fields.entry(s).or_default();
            for (at, t) in read {
                match known.get(&at) {
                    Some(have) if *have == t => {}
                    Some(_) => changed |= whole.insert(s),
                    None => {
                        known.insert(at, t);
                        changed = true;
                    }
                }
            }
        }
    }
    for (l, f) in &fields {
        let mut end = 0;
        for (at, t) in f {
            if *at < end {
                whole.insert(*l);
            }
            end = at + crate::scalar_size(*t, 8);
        }
    }
    // What is copied to bytes is bytes: who reads them is not known.
    changed = true;
    while changed {
        changed = false;
        for (dst, src, _) in &copies {
            if let Some(s) = agg(src)
                && agg(dst).is_none_or(|d| whole.contains(&d))
            {
                changed |= whole.insert(s);
            }
        }
    }
    (0u32..)
        .zip(&flat.locals)
        .filter(|(l, t)| t.is_agg() && !whole.contains(l))
        .map(|(l, _)| (l, fields.remove(&l).unwrap_or_default()))
        .collect()
}

/// Which slices are the block's shared arrays and which pointer locals
/// address them: Metal keeps `threadgroup` memory apart from `device`
/// memory, so each pointer must be known to be one or the other.
#[allow(clippy::type_complexity)]
fn shared_arrays(
    flat: &crate::Flat,
    live: &[bool],
    (ptr_at, _): (u32, u32),
) -> Result<(HashMap<(u32, u32), u32>, HashMap<u32, u32>), NoMetal> {
    let mut slices: HashMap<(u32, u32), u32> = HashMap::new();
    let mut ptrs: HashMap<u32, u32> = HashMap::new();
    let at = |p: &Place| match p.base {
        Base::Local(l) => Some((l.0, p.offset)),
        Base::Deref(_) => None,
    };
    let mixed = || "it mixes shared arrays with other memory in one variable, which Metal cannot do".to_string();
    let mut changed = true;
    while changed {
        changed = false;
        for (b, block) in flat.blocks.iter().enumerate() {
            if !live[b] {
                continue;
            }
            for st in &block.stmts {
                match st {
                    FStmt::Shared { dest, index, .. } => {
                        let key = at(dest).ok_or_else(mixed)?;
                        if slices.insert(key, *index).is_none() {
                            changed = true;
                        }
                    }
                    FStmt::Copy { dst, src } => {
                        if let Some(i) = at(src).and_then(|k| slices.get(&k).copied()) {
                            let key = at(dst).ok_or_else(mixed)?;
                            match slices.insert(key, i) {
                                None => changed = true,
                                Some(j) if j != i => return Err(mixed()),
                                _ => {}
                            }
                        }
                    }
                    FStmt::Assign(p, rv) if p.ty == MTy::Ptr => {
                        let from = match rv {
                            Rvalue::Use(Operand::Copy(c)) | Rvalue::Offset(Operand::Copy(c), _, _) => match c.base {
                                Base::Local(l) if c.ty == MTy::Ptr && c.offset == 0 && ptrs.contains_key(&l.0) => {
                                    ptrs.get(&l.0).copied()
                                }
                                Base::Local(l) => {
                                    c.offset.checked_sub(ptr_at).and_then(|o| slices.get(&(l.0, o)).copied())
                                }
                                Base::Deref(_) => None,
                            },
                            _ => None,
                        };
                        if let Some(i) = from {
                            let Base::Local(l) = p.base else { return Err(mixed()) };
                            match ptrs.insert(l.0, i) {
                                None => changed = true,
                                Some(j) if j != i => return Err(mixed()),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok((slices, ptrs))
}

/// The statements of `block`, at the writer's indent.
fn statements(w: &mut Writer, k: &Kernel, block: &crate::FBlock) -> Result<String, NoMetal> {
    w.body.clear();
    for s in &block.stmts {
        match s {
            FStmt::Assign(p, rv) => w.assign(*p, rv)?,
            FStmt::Barrier => w.line("threadgroup_barrier(mem_flags::mem_threadgroup);"),
            FStmt::Shared { dest, count, .. } => {
                let (ptr_at, count_at) = w.slice_fields;
                let a = w.lvalue(Place { offset: dest.offset + ptr_at, ty: MTy::Ptr, ..*dest });
                w.line(&format!("{a} = nullptr;"));
                let c = w.lvalue(Place { offset: dest.offset + count_at, ty: MTy::I64, ..*dest });
                w.line(&format!("{c} = {count}L;"));
            }
            FStmt::Math { dest, symbol, args } => {
                let Some(f) = crate::math_is_f32(symbol).then(|| math_function(symbol)).flatten() else {
                    return Err("it computes in `f64`, which Metal GPUs do not have".into());
                };
                let vs: Vec<String> = args.iter().map(|a| format!("float({})", w.operand(a))).collect();
                let call = format!("{f}({})", vs.join(", "));
                match dest {
                    Some(p) => w.store(*p, &call),
                    None => w.line(&format!("(void){call};")),
                }
            }
            FStmt::Copy { dst, src } => {
                if dst.ty.is_agg() {
                    let n = match dst.ty {
                        MTy::Agg(l) => k.program.layouts[l.0 as usize].size,
                        _ => 0,
                    };
                    if let Base::Local(l) = dst.base
                        && let Some(fields) = w.split.get(&l.0)
                    {
                        let fields: Vec<(u32, MTy)> =
                            fields.range(dst.offset..dst.offset + n).map(|(at, t)| (*at, *t)).collect();
                        for (at, ty) in fields {
                            let v = w.lvalue(Place { offset: at - dst.offset + src.offset, ty, ..*src });
                            w.store(Place { offset: at, ty, ..*dst }, &v);
                        }
                        continue;
                    }
                    let (d, ds) = w.base(*dst);
                    let (s2, ss) = w.base(*src);
                    let line =
                        format!("for (int i = 0; i < {n}; i++) {{ (({ds} uchar*){d})[i] = (({ss} uchar*){s2})[i]; }}");
                    w.line(&line);
                } else {
                    let v = w.lvalue(*src);
                    w.store(*dst, &v);
                }
            }
        }
    }
    Ok(std::mem::take(&mut w.body))
}

/// The blocks of the kernel as the cases of a `switch` in a loop: for a
/// graph that does not nest.
fn as_cases(w: &mut Writer, k: &Kernel, live: &[bool]) -> Result<String, NoMetal> {
    let mut out = String::from("    int dovy_next = 0;\n    while (true) {\n        switch (dovy_next) {\n");
    w.indent = "            ".into();
    for (b, block) in k.flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        let code = statements(w, k, block)?;
        let term = match &block.term {
            FTerm::Goto(t) => format!("dovy_next = {t}; continue;"),
            FTerm::Branch(c, a, e) => {
                let c = w.operand(c);
                format!("dovy_next = ({c}) != 0 ? {a} : {e}; continue;")
            }
            FTerm::Return => "return;".into(),
            FTerm::Fail => "dovy_fail();".into(),
        };
        let _ = write!(out, "        case {b}: {{\n{code}            {term}\n        }}\n");
    }
    out.push_str("        default: return;\n        }\n    }\n");
    Ok(out)
}

/// The blocks of the kernel as loops and branches.
fn as_nested(w: &mut Writer, k: &Kernel, pieces: &[Piece]) -> Result<String, NoMetal> {
    let w = std::cell::RefCell::new(w);
    let mut source = Source {
        code: &mut |b, indent| {
            let mut w = w.borrow_mut();
            w.indent = indent.to_string();
            statements(&mut w, k, &k.flat.blocks[b as usize])
        },
        condition: &mut |c| w.borrow_mut().operand(c),
        words: Words::C,
        real: structure::broken(pieces),
        far: false,
    };
    let text = source.write(pieces, "    ")?;
    Ok(if source.far { format!("    int dovy_to = 0;\n{text}") } else { text })
}

/// The kernel as Metal source, or why it has none.
pub fn write(k: &Kernel) -> Result<String, NoMetal> {
    let flat = &k.flat;
    for t in &flat.locals {
        if *t == MTy::F64 {
            return Err("it uses `f64`, which Metal GPUs do not have".into());
        }
    }
    let live = reachable(flat);
    let mut arrays: HashSet<u32> = HashSet::new();
    let mut thread_ptrs: HashSet<u32> = HashSet::new();
    for (i, t) in flat.locals.iter().enumerate() {
        if t.is_agg() {
            arrays.insert(i as u32);
        }
    }
    // Scalars whose address is taken are arrays too; pointers made from
    // an address are thread pointers.
    let mut changed = true;
    while changed {
        changed = false;
        for (b, block) in flat.blocks.iter().enumerate() {
            if !live[b] {
                continue;
            }
            for s in &block.stmts {
                let FStmt::Assign(p, rv) = s else { continue };
                let mut ops = Vec::new();
                match rv {
                    Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => ops.push(a),
                    Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _) => {
                        ops.push(a);
                        ops.push(c);
                    }
                    Rvalue::Fma(_, a, c, d) | Rvalue::Select(_, a, c, d) => ops.extend([a, c, d]),
                    Rvalue::Splat(_) => {}
                }
                for o in ops {
                    let from_thread = match o {
                        Operand::Addr(ap) => {
                            if let Base::Local(l) = ap.base {
                                changed |= arrays.insert(l.0);
                            }
                            !matches!(ap.base, Base::Deref(l) if !thread_ptrs.contains(&l.0))
                        }
                        Operand::Copy(cp) => {
                            cp.ty == MTy::Ptr
                                && matches!(cp.base, Base::Local(l) if cp.offset == 0 && thread_ptrs.contains(&l.0))
                        }
                        _ => false,
                    };
                    if from_thread
                        && p.ty == MTy::Ptr
                        && let Base::Local(l) = p.base
                        && p.offset == 0
                        && !arrays.contains(&l.0)
                    {
                        changed |= thread_ptrs.insert(l.0);
                    }
                }
            }
        }
    }
    let (group_slices, group_ptrs) = shared_arrays(flat, &live, k.slice_fields)?;
    let split = split(k, &live);
    let mut w = Writer {
        decls: Vec::new(),
        body: String::new(),
        next: 0,
        arrays,
        split,
        thread_ptrs,
        group_ptrs,
        group_slices,
        slice_fields: k.slice_fields,
        indent: String::new(),
    };
    for (i, bytes) in flat.shared.iter().enumerate() {
        // Metal takes no `alignas` on a `threadgroup` array: its elements align it.
        w.decls.push(format!("    threadgroup float4 dovy_room_{i}[{}];", bytes.div_ceil(16)));
        w.decls.push(format!("    threadgroup uchar* dovy_shared_{i} = (threadgroup uchar*)dovy_room_{i};"));
    }
    for (i, t) in flat.locals.iter().enumerate() {
        let i32_ = i as u32;
        if let Some(fields) = w.split.get(&i32_) {
            for (at, t) in fields {
                let zero = if *t == MTy::Ptr { "nullptr" } else { "0" };
                w.decls.push(format!("    {} l{i}_{at} = {zero};", scalar(*t)));
            }
        } else if w.arrays.contains(&i32_) {
            let size = match t {
                MTy::Agg(l) => k.program.layouts[l.0 as usize].size.max(1),
                s => crate::scalar_size(*s, 8),
            };
            w.decls.push(format!("    alignas(16) uchar l{i}[{size}];"));
        } else if *t == MTy::Ptr {
            let space = w.space_of(LocalId(i32_));
            w.decls.push(format!("    {space} uchar* l{i} = nullptr;"));
        } else {
            w.decls.push(format!("    {} l{i} = 0;", scalar(*t)));
        }
    }
    let mut params = Vec::new();
    let mut slot = 0;
    for (i, e) in k.entry.iter().enumerate() {
        match e {
            EntryParam::Scalar(t) => {
                params.push(format!("constant {}& p{i} [[buffer({slot})]]", scalar(*t)));
                slot += 1;
            }
            EntryParam::Slice => {
                params.push(format!("device uchar* p{i}_ptr [[buffer({slot})]]"));
                params.push(format!("constant long& p{i}_count [[buffer({})]]", slot + 1));
                slot += 2;
            }
            EntryParam::Bytes(_) => {
                params.push(format!("constant uchar* p{i} [[buffer({slot})]]"));
                slot += 1;
            }
        }
    }
    params.push(format!("constant long& dovy_threads [[buffer({slot})]]"));
    params.push(format!("device long* dovy_failed [[buffer({})]]", slot + 1));
    for (name, attr) in [
        ("dovy_global", "thread_position_in_grid"),
        ("dovy_local", "thread_position_in_threadgroup"),
        ("dovy_block", "threadgroup_position_in_grid"),
        ("dovy_block_size", "threads_per_threadgroup"),
        ("dovy_grid_size", "threadgroups_per_grid"),
    ] {
        params.push(format!("uint3 {name} [[{attr}]]"));
    }
    // The thread and the parameters, into their variables.
    let mut setup = String::new();
    let thread = flat.params[0];
    let names = ["dovy_global", "dovy_local", "dovy_block", "dovy_block_size", "dovy_grid_size"];
    for (d, off) in k.thread.dims.iter().enumerate() {
        for (axis, xo) in k.thread.xyz.iter().enumerate() {
            let a = ["x", "y", "z"][axis];
            let lv = w.lvalue(Place { base: Base::Local(thread), offset: off + xo, ty: MTy::I64 });
            let _ = writeln!(setup, "    {lv} = long({}.{a});", names[d]);
        }
    }
    for (i, e) in k.entry.iter().enumerate() {
        let local = flat.params[i + 1];
        match e {
            EntryParam::Scalar(_) => {
                let lv = w.lvalue(Place::local(local, flat.locals[local.0 as usize]));
                let _ = writeln!(setup, "    {lv} = p{i};");
            }
            EntryParam::Slice => {
                let (po, co) = k.slice_fields;
                let to = w.lvalue(Place { base: Base::Local(local), offset: po, ty: MTy::Ptr });
                let _ = writeln!(setup, "    {to} = p{i}_ptr;");
                let to = w.lvalue(Place { base: Base::Local(local), offset: co, ty: MTy::I64 });
                let _ = writeln!(setup, "    {to} = p{i}_count;");
            }
            EntryParam::Bytes(l) => {
                if let Some(fields) = w.split.get(&local.0) {
                    for (at, t) in fields {
                        let _ = writeln!(setup, "    l{}_{at} = *((constant {}*)(p{i} + {at}));", local.0, scalar(*t));
                    }
                    continue;
                }
                let n = k.program.layouts[l.0 as usize].size;
                // Word by word at constant places, so that the copy can stay in registers.
                for at in (0..n / 8).map(|w| w * 8) {
                    let _ = writeln!(setup, "    *((thread long*)(l{} + {at})) = *((constant long*)(p{i} + {at}));", local.0);
                }
                for at in n / 8 * 8..n {
                    let _ = writeln!(setup, "    l{}[{at}] = p{i}[{at}];", local.0);
                }
            }
        }
    }
    let body = match structure::nest(flat) {
        Some(pieces) => as_nested(&mut w, k, &pieces)?,
        None => as_cases(&mut w, k, &live)?,
    };
    let mut out = String::from(PRELUDE);
    let _ = writeln!(out, "\n// A Dovy kernel (chapter 27.7), written by dovy_codegen_gpu.");
    let _ = writeln!(out, "kernel void {}(\n    {}) {{", flat.name, params.join(",\n    "));
    out.push_str("    long dovy_index = long(dovy_global.x);\n");
    out.push_str("    if (dovy_index >= dovy_threads) { return; }\n");
    out.push_str("#define dovy_fail() do { dovy_fail_at(dovy_failed, dovy_index); return; } while (false)\n");
    for d in &w.decls {
        out.push_str(d);
        out.push('\n');
    }
    out.push_str(&setup);
    out.push_str(&body);
    out.push_str("#undef dovy_fail\n}\n");
    Ok(out)
}
