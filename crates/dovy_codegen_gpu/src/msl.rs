// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as Metal Shading Language source.
//!
//! Metal has no `goto`, so the blocks of the kernel are the cases of a
//! `switch` in a loop, and every variable is declared before it. A value
//! type held in a variable is an array of bytes read at its fields'
//! offsets, as MIR reads it. Metal's integers overflow silently (and
//! signed overflow is undefined), so the checks the CPU makes are written
//! out with unsigned arithmetic. A pointer is a pointer into device memory
//! unless it was made from the address of a variable; Metal has no
//! `double`, so a kernel computing in `f64` has no Metal form.

use std::collections::HashSet;
use std::fmt::Write as _;

use dovy_mir::{Base, BinOp, Const, LocalId, MTy, Num, Operand, Place, Rvalue, UnOp};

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
static inline bool dovy_mul(char a, char b, thread char& r) { int w = int(a) * int(b); r = char(w); return w < -128 || w > 127; }
static inline bool dovy_mul(short a, short b, thread short& r) { int w = int(a) * int(b); r = short(w); return w < -32768 || w > 32767; }
static inline bool dovy_mul(int a, int b, thread int& r) { long w = long(a) * long(b); r = int(w); return w < -2147483648L || w > 2147483647L; }
static inline bool dovy_mul(long a, long b, thread long& r) { r = long(ulong(a) * ulong(b)); long h = mulhi(a, b); return h != (r < 0 ? -1L : 0L); }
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

struct Writer {
    decls: Vec<String>,
    body: String,
    next: u32,
    /// Locals kept as arrays of bytes: value types, and scalars whose
    /// address is taken.
    arrays: HashSet<u32>,
    /// Pointer locals that address a variable, not device memory.
    thread_ptrs: HashSet<u32>,
    indent: &'static str,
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
        if self.thread_ptrs.contains(&l.0) { "thread" } else { "device" }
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
                        let min = format!("{}({})", signed_ty(*bits), crate::ptx_int_min(*bits));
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
                            let min = format!("{st}({})", crate::ptx_int_min(bits));
                            if op == BinOp::Div {
                                self.fail_if(&format!("{xv} == {min} && {yv} == {st}(-1)"));
                                format!("{st}({xv} / {yv})")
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
    let mut w = Writer { decls: Vec::new(), body: String::new(), next: 0, arrays, thread_ptrs, indent: "            " };
    for (i, t) in flat.locals.iter().enumerate() {
        let i32_ = i as u32;
        if w.arrays.contains(&i32_) {
            let size = match t {
                MTy::Agg(l) => k.program.layouts[l.0 as usize].size.max(1),
                s => crate::scalar_size(*s, 8),
            };
            w.decls.push(format!("    alignas(16) uchar l{i}[{size}];"));
        } else if *t == MTy::Ptr {
            let space = if w.thread_ptrs.contains(&i32_) { "thread" } else { "device" };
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
            let _ = writeln!(setup, "    *((thread long*)(l{} + {})) = long({}.{a});", thread.0, off + xo, names[d]);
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
                let _ = writeln!(setup, "    *((device uchar* thread*)(l{} + {po})) = p{i}_ptr;", local.0);
                let _ = writeln!(setup, "    *((thread long*)(l{} + {co})) = p{i}_count;", local.0);
            }
            EntryParam::Bytes(l) => {
                let n = k.program.layouts[l.0 as usize].size;
                let _ = writeln!(setup, "    for (int i = 0; i < {n}; i++) {{ l{}[i] = p{i}[i]; }}", local.0);
            }
        }
    }
    let mut cases = String::new();
    for (b, block) in flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        w.body.clear();
        for s in &block.stmts {
            match s {
                FStmt::Assign(p, rv) => w.assign(*p, rv)?,
                FStmt::Copy { dst, src } => {
                    if dst.ty.is_agg() {
                        let n = match dst.ty {
                            MTy::Agg(l) => k.program.layouts[l.0 as usize].size,
                            _ => 0,
                        };
                        let (d, ds) = w.base(*dst);
                        let (s2, ss) = w.base(*src);
                        let line = format!(
                            "for (int i = 0; i < {n}; i++) {{ (({ds} uchar*){d})[i] = (({ss} uchar*){s2})[i]; }}"
                        );
                        w.line(&line);
                    } else {
                        let v = w.lvalue(*src);
                        w.store(*dst, &v);
                    }
                }
            }
        }
        let term = match &block.term {
            FTerm::Goto(t) => format!("dovy_next = {t}; continue;"),
            FTerm::Branch(c, a, e) => {
                let c = w.operand(c);
                format!("dovy_next = ({c}) != 0 ? {a} : {e}; continue;")
            }
            FTerm::Return => "return;".into(),
            FTerm::Fail => "dovy_fail();".into(),
        };
        w.line(&term);
        let _ = write!(cases, "        case {b}: {{\n{}        }}\n", w.body);
    }
    let mut out = String::from(PRELUDE);
    let _ = writeln!(out, "\n// A Dovy kernel (chapter 27.7), written by dovy_codegen_gpu.");
    let _ = writeln!(out, "kernel void {}(\n    {}) {{", flat.name, params.join(",\n    "));
    out.push_str("    long dovy_index = long(dovy_global.x);\n");
    out.push_str("    if (dovy_index >= dovy_threads) { return; }\n");
    out.push_str("#define dovy_fail() do { *dovy_failed = dovy_index + 1; return; } while (false)\n");
    for d in &w.decls {
        out.push_str(d);
        out.push('\n');
    }
    out.push_str(&setup);
    out.push_str("    int dovy_next = 0;\n    while (true) {\n        switch (dovy_next) {\n");
    out.push_str(&cases);
    out.push_str("        default: return;\n        }\n    }\n#undef dovy_fail\n}\n");
    Ok(out)
}
