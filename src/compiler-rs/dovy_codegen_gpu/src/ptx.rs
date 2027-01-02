// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as LLVM IR for `nvptx64-nvidia-cuda`, and that IR to PTX with
//! LLVM's own tools (`llc`, or `clang`, which carries the same targets).
//!
//! Every local is a stack slot, as in the release backend before LLVM
//! promotes them to registers; checks and conversions are the release
//! backend's, so a kernel fails on a GPU exactly where it fails on the
//! CPU. A failure stores the thread's index plus one in the failure cell
//! and returns.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use dovy_mir::{Base, BinOp, Const, MTy, Num, Operand, Place, Rvalue, UnOp};

use crate::{EntryParam, FStmt, FTerm, Kernel, reachable};

/// The GPU architecture PTX is written for: Volta, the oldest CUDA 12
/// supports, so the code runs on every GPU a current driver drives.
pub const ARCH: &str = "sm_70";

pub(crate) const DATALAYOUT: &str = "e-i64:64-i128:128-v16:16-v32:32-n16:32:64";

fn ty(t: MTy) -> &'static str {
    match t {
        MTy::I8 => "i8",
        MTy::I16 => "i16",
        MTy::I32 => "i32",
        MTy::I64 => "i64",
        MTy::F32 => "float",
        MTy::F64 => "double",
        MTy::Ptr => "ptr",
        MTy::Agg(_) | MTy::Vec(..) => "ptr",
    }
}

fn float_const(v: f64) -> String {
    format!("0x{:016X}", v.to_bits())
}

pub(crate) fn int_min(bits: u8) -> i64 {
    if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) }
}

pub(crate) fn int_range(bits: u8, signed: bool) -> (i128, i128) {
    if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) }
}

struct Writer<'k, 'p> {
    k: &'k Kernel<'p>,
    out: String,
    next: u32,
}

impl Writer<'_, '_> {
    fn tmp(&mut self) -> String {
        self.next += 1;
        format!("%t{}", self.next)
    }

    fn ins(&mut self, rhs: String) -> String {
        let t = self.tmp();
        let _ = writeln!(self.out, "  {t} = {rhs}");
        t
    }

    fn line(&mut self, s: String) {
        let _ = writeln!(self.out, "  {s}");
    }

    fn label(&mut self, l: &str) {
        let _ = writeln!(self.out, "{l}:");
    }

    /// Branch to the failure when `cond` (an `i1`) holds.
    fn check(&mut self, cond: &str) {
        self.next += 1;
        let ok = format!("ok{}", self.next);
        self.line(format!("br i1 {cond}, label %fail, label %{ok}"));
        self.label(&ok);
    }

    fn addr(&mut self, p: Place) -> String {
        let base = match p.base {
            Base::Local(l) => format!("%l{}", l.0),
            Base::Deref(l) => self.ins(format!("load ptr, ptr %l{}", l.0)),
        };
        if p.offset == 0 { base } else { self.ins(format!("getelementptr i8, ptr {base}, i64 {}", p.offset)) }
    }

    fn load(&mut self, p: Place) -> String {
        let a = self.addr(p);
        self.ins(format!("load {}, ptr {a}", ty(p.ty)))
    }

    fn store(&mut self, p: Place, v: &str) {
        let a = self.addr(p);
        self.line(format!("store {} {v}, ptr {a}", ty(p.ty)));
    }

    fn size_of(&self, t: MTy) -> u32 {
        match t {
            MTy::Agg(l) => self.k.program.layouts[l.0 as usize].size,
            s => crate::scalar_size(s, 8),
        }
    }

    /// An operand as a value of type `want`.
    fn operand(&mut self, o: &Operand, want: &str) -> String {
        let (v, t) = match o {
            Operand::Copy(p) => (self.load(*p), ty(p.ty)),
            Operand::Addr(p) => (self.addr(*p), "ptr"),
            Operand::Const(Const::Int(v, t)) => {
                if *t == MTy::Ptr {
                    if *v == 0 { ("null".to_string(), "ptr") } else { (format!("inttoptr (i64 {v} to ptr)"), "ptr") }
                } else {
                    (v.to_string(), ty(*t))
                }
            }
            Operand::Const(Const::F32(v)) => (float_const(*v as f64), "float"),
            Operand::Const(Const::F64(v)) => (float_const(*v), "double"),
            Operand::Const(_) => unreachable!("refused by `flatten`"),
        };
        self.coerce(v, t, want)
    }

    fn coerce(&mut self, v: String, from: &str, to: &str) -> String {
        if from == to {
            return v;
        }
        match (from, to) {
            ("ptr", t) if t.starts_with('i') => {
                let w = self.ins(format!("ptrtoint ptr {v} to i64"));
                if t == "i64" { w } else { self.ins(format!("trunc i64 {w} to {t}")) }
            }
            (f, "ptr") if f.starts_with('i') => {
                let w = if f == "i64" { v } else { self.ins(format!("zext {f} {v} to i64")) };
                self.ins(format!("inttoptr i64 {w} to ptr"))
            }
            (f, t) if f.starts_with('i') && t.starts_with('i') => {
                let (fb, tb): (u32, u32) = (f[1..].parse().unwrap_or(64), t[1..].parse().unwrap_or(64));
                if fb < tb {
                    self.ins(format!("zext {f} {v} to {t}"))
                } else {
                    self.ins(format!("trunc {f} {v} to {t}"))
                }
            }
            _ => self.ins(format!("bitcast {from} {v} to {to}")),
        }
    }

    fn bool8(&mut self, c: String) -> String {
        self.ins(format!("zext i1 {c} to i8"))
    }

    fn rvalue(&mut self, rv: &Rvalue, dest: MTy) -> String {
        match rv {
            Rvalue::Use(o) => self.operand(o, ty(dest)),
            Rvalue::Bin(op, num, a, b, _) => {
                let t = ty(num.mty());
                let (a, b) = (self.operand(a, t), self.operand(b, t));
                self.binary(*op, *num, &a, &b)
            }
            Rvalue::Offset(a, b, k) => {
                let (a, b) = (self.operand(a, "ptr"), self.operand(b, "i64"));
                let off = self.ins(format!("mul nuw i64 {b}, {k}"));
                self.ins(format!("getelementptr i8, ptr {a}, i64 {off}"))
            }
            Rvalue::Un(op, num, a, _) => {
                let t = ty(num.mty());
                let a = self.operand(a, t);
                match (op, num) {
                    (UnOp::Neg, Num::Float { .. }) => self.ins(format!("fneg {t} {a}")),
                    (UnOp::Neg, Num::Int { bits, signed }) => {
                        if *signed {
                            let is_min = self.ins(format!("icmp eq {t} {a}, {}", int_min(*bits)));
                            self.check(&is_min);
                        }
                        self.ins(format!("sub {t} 0, {a}"))
                    }
                    (UnOp::Not, _) => self.ins(format!("xor {t} {a}, -1")),
                    (UnOp::Sqrt, Num::Float { bits }) => {
                        let f = if *bits == 32 { "f32" } else { "f64" };
                        self.ins(format!("call {t} @llvm.sqrt.{f}({t} {a})"))
                    }
                    _ => unreachable!("halves are written out in lowering"),
                }
            }
            Rvalue::Cast { from, to, value, .. } => {
                let v = self.operand(value, ty(from.mty()));
                self.cast(*from, *to, &v)
            }
            Rvalue::Fma(num, a, b, c) => {
                let t = ty(num.mty());
                let f = if num.mty() == MTy::F32 { "f32" } else { "f64" };
                let [a, b, c] = [a, b, c].map(|o| self.operand(o, t));
                self.ins(format!("call {t} @llvm.fma.{f}({t} {a}, {t} {b}, {t} {c})"))
            }
            Rvalue::Select(num, c, a, b) => {
                let t = ty(num.mty());
                let c = self.operand(c, "i8");
                let [a, b] = [a, b].map(|o| self.operand(o, t));
                let c = self.ins(format!("icmp ne i8 {c}, 0"));
                self.ins(format!("select i1 {c}, {t} {a}, {t} {b}"))
            }
            Rvalue::Splat(_) => unreachable!("refused by `flatten`"),
        }
    }

    fn binary(&mut self, op: BinOp, num: Num, a: &str, b: &str) -> String {
        let t = ty(num.mty());
        match num {
            Num::Float { .. } => match op {
                BinOp::Add => self.ins(format!("fadd {t} {a}, {b}")),
                BinOp::Sub => self.ins(format!("fsub {t} {a}, {b}")),
                BinOp::Mul => self.ins(format!("fmul {t} {a}, {b}")),
                BinOp::Div => self.ins(format!("fdiv {t} {a}, {b}")),
                cmp => {
                    let cc = match cmp {
                        BinOp::Eq => "oeq",
                        BinOp::Ne => "une",
                        BinOp::Lt => "olt",
                        BinOp::Le => "ole",
                        BinOp::Gt => "ogt",
                        _ => "oge",
                    };
                    let c = self.ins(format!("fcmp {cc} {t} {a}, {b}"));
                    self.bool8(c)
                }
            },
            Num::Int { bits, signed } => match op {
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
                    self.check(&of);
                    self.ins(format!("extractvalue {{ {t}, i1 }} {pair}, 0"))
                }
                BinOp::Div | BinOp::Rem => {
                    let zero = self.ins(format!("icmp eq {t} {b}, 0"));
                    self.check(&zero);
                    if !signed {
                        let name = if op == BinOp::Div { "udiv" } else { "urem" };
                        return self.ins(format!("{name} {t} {a}, {b}"));
                    }
                    let minus_one = self.ins(format!("icmp eq {t} {b}, -1"));
                    if op == BinOp::Div {
                        let is_min = self.ins(format!("icmp eq {t} {a}, {}", int_min(bits)));
                        let of = self.ins(format!("and i1 {is_min}, {minus_one}"));
                        self.check(&of);
                        self.ins(format!("sdiv {t} {a}, {b}"))
                    } else {
                        let d = self.ins(format!("select i1 {minus_one}, {t} 1, {t} {b}"));
                        self.ins(format!("srem {t} {a}, {d}"))
                    }
                }
                BinOp::Shl | BinOp::Shr => {
                    let out = self.ins(format!("icmp uge {t} {b}, {bits}"));
                    self.check(&out);
                    let name = match (op, signed) {
                        (BinOp::Shl, _) => "shl",
                        (_, true) => "ashr",
                        (_, false) => "lshr",
                    };
                    self.ins(format!("{name} {t} {a}, {b}"))
                }
                BinOp::And => self.ins(format!("and {t} {a}, {b}")),
                BinOp::Or => self.ins(format!("or {t} {a}, {b}")),
                BinOp::Xor => self.ins(format!("xor {t} {a}, {b}")),
                BinOp::AddWrap => self.ins(format!("add {t} {a}, {b}")),
                BinOp::SubWrap => self.ins(format!("sub {t} {a}, {b}")),
                BinOp::MulWrap => self.ins(format!("mul {t} {a}, {b}")),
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
                        _ => "uge",
                    };
                    let c = self.ins(format!("icmp {cc} {t} {a}, {b}"));
                    self.bool8(c)
                }
            },
            Num::Half { .. } => unreachable!("halves are written out in lowering"),
        }
    }

    fn cast(&mut self, from: Num, to: Num, v: &str) -> String {
        let to_ty = ty(to.mty());
        let from_ty = ty(from.mty());
        match (from, to) {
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
                        self.check(&low);
                    }
                    if tmax < fmax {
                        let high = self.ins(format!("icmp sgt i64 {wide}, {}", tmax as i64));
                        self.check(&high);
                    }
                } else if tmax < fmax {
                    let high = self.ins(format!("icmp ugt i64 {wide}, {}", tmax as i64));
                    self.check(&high);
                }
                if tb < 64 { self.ins(format!("trunc i64 {wide} to {to_ty}")) } else { wide }
            }
            (Num::Int { bits, signed }, Num::Float { .. }) => {
                let wide = match (bits < 64, signed) {
                    (false, _) => v.to_string(),
                    (true, true) => self.ins(format!("sext {from_ty} {v} to i64")),
                    (true, false) => self.ins(format!("zext {from_ty} {v} to i64")),
                };
                let op = if signed { "sitofp" } else { "uitofp" };
                self.ins(format!("{op} i64 {wide} to {to_ty}"))
            }
            (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
                let x = if fb == 32 { self.ins(format!("fpext float {v} to double")) } else { v.to_string() };
                let t = self.ins(format!("call double @llvm.trunc.f64(double {x})"));
                let frac = self.ins(format!("fcmp une double {t}, {x}"));
                self.check(&frac);
                let (lo, hi) = if signed {
                    (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
                } else {
                    (0.0, 2f64.powi(bits as i32))
                };
                let below = self.ins(format!("fcmp olt double {x}, {}", float_const(lo)));
                let above = self.ins(format!("fcmp oge double {x}, {}", float_const(hi)));
                let out = self.ins(format!("or i1 {below}, {above}"));
                self.check(&out);
                let op = if signed { "fptosi" } else { "fptoui" };
                let r = self.ins(format!("{op} double {x} to i64"));
                if bits < 64 { self.ins(format!("trunc i64 {r} to {to_ty}")) } else { r }
            }
            (Num::Float { bits: 32 }, Num::Float { .. }) => self.ins(format!("fpext float {v} to double")),
            (Num::Float { .. }, Num::Float { .. }) => {
                let r = self.ins(format!("fptrunc double {v} to float"));
                let ar = self.ins(format!("call float @llvm.fabs.f32(float {r})"));
                let av = self.ins(format!("call double @llvm.fabs.f64(double {v})"));
                let r_inf = self.ins(format!("fcmp oeq float {ar}, {}", float_const(f64::INFINITY)));
                let v_fin = self.ins(format!("fcmp olt double {av}, {}", float_const(f64::INFINITY)));
                let over = self.ins(format!("and i1 {r_inf}, {v_fin}"));
                self.check(&over);
                r
            }
            _ => unreachable!("halves are written out in lowering"),
        }
    }
}

/// The kernel as LLVM IR for `nvptx64-nvidia-cuda`.
/// The LLVM IR of `math/math.c`, the mathematical functions a kernel may
/// call, written by `math/generate.py`.
const MATH_LL: &str = include_str!("../math/math.ll");

/// The functions of [`MATH_LL`] named `called` and those they call, with
/// the constants they read: `llc` keeps every function it is given.
pub(crate) fn math_ir(called: &[String]) -> String {
    // Each definition and constant of the library, by its name.
    let mut parts: Vec<(String, &str)> = Vec::new();
    let mut rest = MATH_LL;
    while let Some(at) = rest.find('@') {
        let line_start = rest[..at].rfind('\n').map_or(0, |n| n + 1);
        let line = &rest[line_start..];
        let (name_start, end) = if line.starts_with("define ") {
            (at + 1, line_start + line.find("\n}\n").map_or(line.len(), |e| e + 3))
        } else if line.starts_with('@') {
            (line_start + 1, line_start + line.find('\n').map_or(line.len(), |e| e + 1))
        } else {
            rest = &rest[at + 1..];
            continue;
        };
        let name: String =
            rest[name_start..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.').collect();
        parts.push((name, &rest[line_start..end]));
        rest = &rest[end..];
    }
    let mut wanted: Vec<String> = called.to_vec();
    let mut kept = std::collections::HashSet::new();
    while let Some(n) = wanted.pop() {
        if !kept.insert(n.clone()) {
            continue;
        }
        let Some((_, text)) = parts.iter().find(|(p, _)| *p == n) else { continue };
        for (i, _) in text.match_indices('@') {
            let name: String =
                text[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.').collect();
            wanted.push(name);
        }
    }
    let mut out = String::new();
    for (name, text) in &parts {
        if kept.contains(name) {
            out.push_str(text);
            out.push('\n');
        }
    }
    out
}

pub fn llvm_ir(k: &Kernel) -> String {
    let mut w = Writer { k, out: String::new(), next: 0 };
    let flat = &k.flat;
    let mut params = Vec::new();
    for (i, e) in k.entry.iter().enumerate() {
        match e {
            EntryParam::Scalar(t) => params.push(format!("{} %p{i}", ty(*t))),
            EntryParam::Slice => {
                params.push(format!("ptr %p{i}.ptr"));
                params.push(format!("i64 %p{i}.count"));
            }
            EntryParam::Bytes(l) => {
                let n = k.program.layouts[l.0 as usize].size;
                params.push(format!("ptr byval([{n} x i8]) align 8 %p{i}"));
            }
        }
    }
    params.push("i64 %threads".into());
    params.push("ptr %failed".into());
    let _ = writeln!(w.out, "define void @\"{}\"({}) {{", flat.name, params.join(", "));
    w.label("entry");
    for (i, t) in flat.locals.iter().enumerate() {
        match t {
            MTy::Agg(l) => {
                let lay = &k.program.layouts[l.0 as usize];
                w.line(format!("%l{i} = alloca [{} x i8], align {}", lay.size.max(1), lay.align.max(1)));
            }
            s => w.line(format!("%l{i} = alloca {}", ty(*s))),
        }
    }
    // Where the thread is.
    let sreg = |w: &mut Writer, name: &str| {
        let v = w.ins(format!("call i32 @llvm.nvvm.read.ptx.sreg.{name}()"));
        // Never past 2^31: widened with its sign, LLVM sees that and drops
        // the overflow checks of most index arithmetic.
        w.ins(format!("sext i32 {v} to i64"))
    };
    let mut dims = Vec::new();
    for axis in ["x", "y", "z"] {
        let tid = sreg(&mut w, &format!("tid.{axis}"));
        let ctaid = sreg(&mut w, &format!("ctaid.{axis}"));
        let ntid = sreg(&mut w, &format!("ntid.{axis}"));
        let nctaid = sreg(&mut w, &format!("nctaid.{axis}"));
        let base = w.ins(format!("mul i64 {ctaid}, {ntid}"));
        let global = w.ins(format!("add i64 {base}, {tid}"));
        dims.push([global, tid, ctaid, ntid, nctaid]);
    }
    let _ = writeln!(w.out, "  %gid = add i64 {}, 0", dims[0][0]);
    w.line(format!("%past = icmp sge i64 {}, %threads", dims[0][0]));
    w.line("br i1 %past, label %done, label %start".into());
    w.label("start");
    let thread = flat.params[0];
    for (d, off) in k.thread.dims.iter().enumerate() {
        for (axis, xo) in k.thread.xyz.iter().enumerate() {
            let p = Place { base: Base::Local(thread), offset: off + xo, ty: MTy::I64 };
            let v = dims[axis][d].clone();
            w.store(p, &v);
        }
    }
    for (i, e) in k.entry.iter().enumerate() {
        let local = flat.params[i + 1];
        let lt = flat.locals[local.0 as usize];
        match e {
            EntryParam::Scalar(_) => w.store(Place::local(local, lt), &format!("%p{i}")),
            EntryParam::Slice => {
                let (po, co) = k.slice_fields;
                w.store(Place { base: Base::Local(local), offset: po, ty: MTy::Ptr }, &format!("%p{i}.ptr"));
                w.store(Place { base: Base::Local(local), offset: co, ty: MTy::I64 }, &format!("%p{i}.count"));
            }
            EntryParam::Bytes(l) => {
                let n = k.program.layouts[l.0 as usize].size;
                w.line(format!("call void @llvm.memcpy.p0.p0.i64(ptr %l{}, ptr %p{i}, i64 {n}, i1 false)", local.0));
            }
        }
    }
    w.line("br label %b0".into());
    let live = reachable(flat);
    for (b, block) in flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        w.label(&format!("b{b}"));
        for s in &block.stmts {
            match s {
                FStmt::Assign(p, rv) => {
                    let v = w.rvalue(rv, p.ty);
                    let from = match rv {
                        Rvalue::Use(_) => ty(p.ty),
                        Rvalue::Bin(op, ..) if op.is_comparison() => "i8",
                        Rvalue::Bin(_, num, ..)
                        | Rvalue::Un(_, num, ..)
                        | Rvalue::Fma(num, ..)
                        | Rvalue::Select(num, ..) => ty(num.mty()),
                        Rvalue::Cast { to, .. } => ty(to.mty()),
                        Rvalue::Offset(..) => "ptr",
                        Rvalue::Splat(_) => ty(p.ty),
                    };
                    let v = w.coerce(v, from, ty(p.ty));
                    w.store(*p, &v);
                }
                FStmt::Barrier => w.line("call void @llvm.nvvm.barrier0()".into()),
                FStmt::Shared { dest, index, count } => {
                    let p = w.ins(format!("addrspacecast ptr addrspace(3) @dovy_shared_{index} to ptr"));
                    let (ptr_at, count_at) = k.slice_fields;
                    let base = w.addr(*dest);
                    let a = w.ins(format!("getelementptr i8, ptr {base}, i64 {ptr_at}"));
                    w.line(format!("store ptr {p}, ptr {a}"));
                    let c = w.ins(format!("getelementptr i8, ptr {base}, i64 {count_at}"));
                    w.line(format!("store i64 {count}, ptr {c}"));
                }
                FStmt::Math { dest, symbol, args } => {
                    let t = if crate::math_is_f32(symbol) { "float" } else { "double" };
                    let vs: Vec<String> = args.iter().map(|a| format!("{t} {}", w.operand(a, t))).collect();
                    let v = w.ins(format!("call {t} @dovy_gpu_{symbol}({})", vs.join(", ")));
                    if let Some(p) = dest {
                        let v = w.coerce(v, t, ty(p.ty));
                        w.store(*p, &v);
                    }
                }
                FStmt::Own { dest, own, args, .. } => {
                    let ts = own.args.chars().map(crate::own::Own::llvm);
                    let vs: Vec<String> =
                        args.iter().zip(ts).map(|(a, t)| format!("{t} {}", w.operand(a, t))).collect();
                    let t = crate::own::Own::llvm(own.ret);
                    let v = w.ins(format!("call {t} @{}({})", own.symbol(), vs.join(", ")));
                    if let Some(p) = dest {
                        let v = w.coerce(v, t, ty(p.ty));
                        w.store(*p, &v);
                    }
                }
                FStmt::Copy { dst, src } => {
                    if dst.ty.is_agg() {
                        let n = w.size_of(dst.ty);
                        let (d, s) = (w.addr(*dst), w.addr(*src));
                        w.line(format!("call void @llvm.memcpy.p0.p0.i64(ptr {d}, ptr {s}, i64 {n}, i1 false)"));
                    } else {
                        let v = w.load(*src);
                        w.store(*dst, &v);
                    }
                }
            }
        }
        match &block.term {
            FTerm::Goto(t) => w.line(format!("br label %b{t}")),
            FTerm::Branch(c, a, e) => {
                let c = w.operand(c, "i8");
                let set = w.ins(format!("icmp ne i8 {c}, 0"));
                w.line(format!("br i1 {set}, label %b{a}, label %b{e}"));
            }
            FTerm::Return => w.line("br label %done".into()),
            FTerm::Fail => w.line("br label %fail".into()),
        }
    }
    w.label("fail");
    w.line("%failed.index = add i64 %gid, 1".into());
    // The first thread to fail is the one reported.
    w.line("%failed.old = cmpxchg ptr %failed, i64 0, i64 %failed.index monotonic monotonic".into());
    w.line("ret void".into());
    w.label("done");
    w.line("ret void".into());
    w.out.push_str("}\n");
    let body = w.out;
    let mut out = String::new();
    out.push_str("; A Dovy kernel (chapter 27.7), written by dovy_codegen_gpu.\n");
    let _ = writeln!(out, "target datalayout = \"{DATALAYOUT}\"");
    out.push_str("target triple = \"nvptx64-nvidia-cuda\"\n\n");
    // The block's shared arrays, in the GPU's shared memory.
    for (i, bytes) in flat.shared.iter().enumerate() {
        let _ = writeln!(out, "@dovy_shared_{i} = internal addrspace(3) global [{bytes} x i8] undef, align 16");
    }
    out.push_str(&body);
    out.push('\n');
    // The mathematical functions, when the kernel calls one: LLVM keeps
    // only those it calls.
    let called: Vec<String> = flat
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter_map(|s| match s {
            FStmt::Math { symbol, .. } => Some(format!("dovy_gpu_{symbol}")),
            _ => None,
        })
        .collect();
    if !called.is_empty() {
        out.push_str(&math_ir(&called));
        out.push('\n');
        for d in [
            "declare i32 @llvm.smax.i32(i32, i32)",
            "declare i32 @llvm.smin.i32(i32, i32)",
            "declare i1 @llvm.is.fpclass.f64(double, i32 immarg)",
            "declare double @llvm.copysign.f64(double, double)",
        ] {
            out.push_str(d);
            out.push('\n');
        }
    }
    for d in [
        "declare i32 @llvm.nvvm.read.ptx.sreg.tid.x()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.tid.y()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.tid.z()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ctaid.x()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ctaid.y()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ctaid.z()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ntid.x()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ntid.y()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.ntid.z()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.nctaid.x()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.nctaid.y()",
        "declare i32 @llvm.nvvm.read.ptx.sreg.nctaid.z()",
        "declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)",
        "declare void @llvm.nvvm.barrier0()",
        "declare float @llvm.sqrt.f32(float)",
        "declare double @llvm.sqrt.f64(double)",
        "declare float @llvm.fma.f32(float, float, float)",
        "declare double @llvm.fma.f64(double, double, double)",
        "declare float @llvm.fabs.f32(float)",
        "declare double @llvm.fabs.f64(double)",
        "declare double @llvm.trunc.f64(double)",
    ] {
        out.push_str(d);
        out.push('\n');
    }
    for t in ["i8", "i16", "i32", "i64"] {
        for op in ["sadd", "uadd", "ssub", "usub", "smul", "umul"] {
            let _ = writeln!(out, "declare {{ {t}, i1 }} @llvm.{op}.with.overflow.{t}({t}, {t})");
        }
    }
    let _ = writeln!(out, "\n!nvvm.annotations = !{{!0}}\n!0 = !{{ptr @\"{}\", !\"kernel\", i32 1}}", flat.name);
    out
}

/// The kernel's IR made to run on the machine that builds it, for tests
/// without a GPU: the thread's registers are read from functions
/// `dovy_sreg_tid_x()` and so on that a harness defines, and the target
/// is the host's. The code is otherwise the GPU's, byte for byte.
pub fn host_ir(ir: &str) -> String {
    let mut out = String::new();
    for line in ir.lines() {
        if line.starts_with("target ") || line.starts_with('!') {
            continue;
        }
        let mut l = line.to_string();
        // A shared array's address inside an instruction, as MLIR's
        // translation writes it.
        while let Some(at) = l.find("addrspacecast (ptr addrspace(3) ") {
            let rest = &l[at + "addrspacecast (ptr addrspace(3) ".len()..];
            let Some(end) = rest.find(" to ptr)") else { break };
            l = format!("{}{}{}", &l[..at], &rest[..end], &rest[end + " to ptr)".len()..]);
        }
        // Shared memory is ordinary memory on the host, and the barrier a
        // function the harness defines.
        if let Some(at) = l.find("addrspacecast ptr addrspace(3) ") {
            let rest = &l[at + "addrspacecast ptr addrspace(3) ".len()..];
            let g = rest.split(' ').next().unwrap_or("").to_string();
            l = format!("{}getelementptr i8, ptr {g}, i64 0", &l[..at]);
        }
        l = l.replace("internal addrspace(3) global", "internal global");
        l = l.replace("@llvm.nvvm.barrier0", "@dovy_barrier");
        // The barrier and the entry as MLIR writes them since LLVM 20.
        l = l.replace("@llvm.nvvm.barrier.cta.sync.aligned.all(i32 0)", "@dovy_barrier()");
        l = l.replace("@llvm.nvvm.barrier.cta.sync.aligned.all(i32)", "@dovy_barrier()");
        l = l.replace("define ptx_kernel void", "define void");
        while let Some(at) = l.find("@llvm.nvvm.read.ptx.sreg.") {
            let rest = &l[at + "@llvm.nvvm.read.ptx.sreg.".len()..];
            let end = rest.find('(').unwrap_or(rest.len());
            let reg = rest[..end].replace('.', "_");
            l = format!("{}@dovy_sreg_{reg}{}", &l[..at], &rest[end..]);
        }
        out.push_str(&l);
        out.push('\n');
    }
    out
}

/// The tool that turns LLVM IR into PTX here: `DOVY_LLC`, else `llc`,
/// else `clang` (or `DOVY_CLANG`), if it has the NVPTX target.
fn tool() -> Option<(PathBuf, bool)> {
    let has_nvptx =
        |cmd: &mut Command| cmd.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("nvptx64"));
    if let Some(p) = std::env::var_os("DOVY_LLC") {
        return Some((PathBuf::from(p), true));
    }
    if has_nvptx(Command::new("llc").arg("--version")) {
        return Some((PathBuf::from("llc"), true));
    }
    let clang = std::env::var_os("DOVY_CLANG").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("clang"));
    if has_nvptx(Command::new(&clang).arg("-print-targets")) {
        return Some((clang, false));
    }
    None
}

/// `input`, a file of LLVM IR, through LLVM's optimizer for `cpu` of
/// `triple` into `output`: `llc` generates code for the IR as it is, so
/// without this a kernel's loops keep every check and load the writers
/// spelled out, and its code takes `llc` longer. False where there is no
/// `opt` (`DOVY_OPT` names one), or one that refuses the IR.
pub(crate) fn optimize(input: &std::path::Path, output: &std::path::Path, triple: &str, cpu: &str) -> bool {
    let opt = std::env::var_os("DOVY_OPT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("opt"));
    Command::new(opt)
        .args(["-O3", "-S", &format!("-mtriple={triple}"), &format!("-mcpu={cpu}"), "-o"])
        .arg(output)
        .arg(input)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A directory of its own for the files of one kernel: two kernels of one
/// name, in two files or packages, are compiled at the same time.
pub fn fresh_dir(what: &str, name: &str) -> Result<PathBuf, String> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("dovy-{what}-{}-{n}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// The kernel's PTX, or `None` when no LLVM here has the NVPTX target.
/// `Err` when LLVM refused the IR, which is a bug of this crate.
pub fn compile(ir: &str, name: &str) -> Result<Option<String>, String> {
    let Some((tool, llc)) = tool() else { return Ok(None) };
    let dir = fresh_dir("ptx", name)?;
    let input = dir.join("kernel.ll");
    let output = dir.join("kernel.ptx");
    std::fs::write(&input, ir).map_err(|e| format!("cannot write {}: {e}", input.display()))?;
    let optimized = dir.join("kernel.opt.ll");
    let ready = llc && optimize(&input, &optimized, "nvptx64-nvidia-cuda", ARCH);
    let generate = |input: &std::path::Path| {
        let mut cmd = Command::new(&tool);
        if llc {
            cmd.args(["-mtriple=nvptx64-nvidia-cuda", &format!("-mcpu={ARCH}"), "-O3", "-o"]);
        } else {
            // The feature is for LLVM 22, which takes the PTX version of a
            // toolkit it does not find, and refuses it for the chip.
            cmd.args(["-target", "nvptx64-nvidia-cuda", &format!("-march={ARCH}"), &format!("--cuda-feature=+{ARCH}")]);
            cmd.args(["-O3", "-S", "-x", "ir", "-o"]);
        }
        cmd.arg(&output).arg(input).output().map_err(|e| format!("cannot run {}: {e}", tool.display()))
    };
    let mut run = generate(if ready { &optimized } else { &input })?;
    if ready && !run.status.success() {
        // An `opt` of another version than `llc`.
        run = generate(&input)?;
    }
    let result = if run.status.success() {
        std::fs::read_to_string(&output).map(Some).map_err(|e| format!("cannot read {}: {e}", output.display()))
    } else {
        Err(format!("{} refused kernel `{name}`:\n{}", tool.display(), String::from_utf8_lossy(&run.stderr)))
    };
    let _ = std::fs::remove_dir_all(&dir);
    result
}
