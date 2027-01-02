// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel through MLIR (chapter 21.8): as operations of the
//! `dovy.kernel` dialect, and lowered from them to MLIR's `gpu` and
//! `llvm` dialects, which `mlir-opt` takes to NVIDIA's or AMD's own
//! (`nvvm`, `rocdl`) and `mlir-translate` to LLVM IR.
//!
//! [`DIALECT`] declares the dialect to MLIR (in IRDL, MLIR's language for
//! that), so `mlir-opt` refuses a kernel whose operations do not fit
//! together. Both forms are written from the one flat kernel by one
//! writer: an operation of `dovy.kernel` and what it is lowered to stand
//! side by side below. Checks and conversions are [`crate::ptx`]'s, so a
//! kernel means the same by either way.

use std::fmt::Write as _;

use dovy_mir::{Base, BinOp, Const, MTy, Num, Operand, Place, Rvalue, UnOp};

use crate::{EntryParam, FStmt, FTerm, Kernel, reachable};

/// The `dovy.kernel` dialect, for `mlir-opt --irdl-file`.
pub const DIALECT: &str = include_str!("../dialect/dovy_kernel.mlir");

/// The oldest LLVM whose `mlir-opt` takes what is written here: the one of
/// the toolchain component.
pub const OLDEST: u32 = 18;

/// [`DIALECT`] as the `mlir-opt` of LLVM `version` reads it: before LLVM 20
/// the values an operation takes and gives have no names, and before LLVM 19
/// a type of the dialect is not written with the dialect's name.
pub fn dialect(version: u32) -> String {
    if version >= 20 {
        return DIALECT.to_string();
    }
    let mut out = String::new();
    for line in DIALECT.lines() {
        let listed = line.trim_start().starts_with("irdl.operands(") || line.trim_start().starts_with("irdl.results(");
        match line.split_once('(') {
            Some((head, values)) if listed => {
                let values: Vec<&str> =
                    values.split(", ").map(|v| v.split_once(": ").map_or(v, |(_, value)| value)).collect();
                out.push_str(&format!("{head}({}\n", values.join(", ")));
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    if version < 19 { out.replace("@dovy::@ref", "@ref") } else { out }
}

/// The LLVM version in what `mlir-opt --version` says, as 21 of
/// `LLVM version 21.1.8`.
pub fn version(said: &str) -> Option<u32> {
    let after = said.split("LLVM version ").nth(1)?;
    after.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Which form of a kernel is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Operations of `dovy.kernel`.
    Dialect,
    /// Lowered, for NVIDIA's GPUs.
    Cuda,
    /// Lowered, for AMD's: local variables in the private address space,
    /// a value parameter in the kernel's argument segment.
    Rocm,
}

impl Form {
    /// The target's data layout and triple.
    fn target(self) -> (&'static str, &'static str) {
        match self {
            Form::Rocm => (crate::amdgpu::DATALAYOUT, "amdgcn-amd-amdhsa"),
            _ => (crate::ptx::DATALAYOUT, "nvptx64-nvidia-cuda"),
        }
    }

    /// The passes that take the lowered form to LLVM's dialect.
    pub fn passes(self) -> &'static str {
        match self {
            Form::Rocm => {
                "--pass-pipeline=builtin.module(gpu.module(convert-gpu-to-rocdl,convert-arith-to-llvm,reconcile-unrealized-casts))"
            }
            _ => {
                "--pass-pipeline=builtin.module(gpu.module(convert-gpu-to-nvvm,convert-arith-to-llvm,reconcile-unrealized-casts))"
            }
        }
    }
}

fn ty(t: MTy) -> &'static str {
    match t {
        MTy::I8 => "i8",
        MTy::I16 => "i16",
        MTy::I32 => "i32",
        MTy::I64 => "i64",
        MTy::F32 => "f32",
        MTy::F64 => "f64",
        MTy::Ptr | MTy::Agg(_) | MTy::Vec(..) => "ptr",
    }
}

fn f64_const(v: f64) -> String {
    format!("0x{:016X}", v.to_bits())
}

struct Writer<'k, 'p> {
    k: &'k Kernel<'p>,
    form: Form,
    out: String,
    next: u32,
}

impl Writer<'_, '_> {
    fn high(&self) -> bool {
        self.form == Form::Dialect
    }

    /// A type as this form writes it: an address is `!dovy.ref` in the
    /// dialect, a pointer once lowered.
    fn t(&self, t: &str) -> String {
        match (t, self.high()) {
            ("ptr", true) => "!dovy.ref".into(),
            ("ptr", false) => "!llvm.ptr".into(),
            (t, _) => t.into(),
        }
    }

    fn ins(&mut self, rhs: String) -> String {
        self.next += 1;
        let _ = writeln!(self.out, "    %t{} = {rhs}", self.next);
        format!("%t{}", self.next)
    }

    fn line(&mut self, s: String) {
        let _ = writeln!(self.out, "    {s}");
    }

    fn label(&mut self, l: &str) {
        let _ = writeln!(self.out, "  ^{l}:");
    }

    /// An operation of `dovy.kernel` with a result.
    fn op(&mut self, name: &str, args: &[&str], attrs: &str, from: &[&str], to: &str) -> String {
        let text = self.op_text(name, args, attrs, from, &self.t(to));
        self.ins(text)
    }

    /// One without.
    fn act(&mut self, name: &str, args: &[&str], attrs: &str, from: &[&str]) {
        let text = self.op_text(name, args, attrs, from, "()");
        self.line(text);
    }

    fn op_text(&self, name: &str, args: &[&str], attrs: &str, from: &[&str], to: &str) -> String {
        let from: Vec<String> = from.iter().map(|t| self.t(t)).collect();
        let attrs = if attrs.is_empty() { String::new() } else { format!(" {{{attrs}}}") };
        format!("\"dovy.kernel_{name}\"({}){attrs} : ({}) -> {to}", args.join(", "), from.join(", "))
    }

    /// A constant, by its text in MLIR.
    fn constant(&mut self, v: &str, t: &str) -> String {
        if self.high() {
            self.op("constant", &[], &format!("value = {v} : {t}"), &[], t)
        } else {
            self.ins(format!("llvm.mlir.constant({v} : {t}) : {t}"))
        }
    }

    fn jump(&mut self, to: &str) {
        let op = if self.high() { "cf.br" } else { "llvm.br" };
        self.line(format!("{op} ^{to}"));
    }

    fn fork(&mut self, cond: &str, yes: &str, no: &str) {
        let op = if self.high() { "cf.cond_br" } else { "llvm.cond_br" };
        self.line(format!("{op} {cond}, ^{yes}, ^{no}"));
    }

    /// Branch to the failure when `cond` (an `i1`) holds.
    fn check(&mut self, cond: &str) {
        self.next += 1;
        let ok = format!("ok{}", self.next);
        self.fork(cond, "fail", &ok);
        self.label(&ok);
    }

    fn icmp(&mut self, cc: &str, a: &str, b: &str, t: &str) -> String {
        self.ins(format!("arith.cmpi {cc}, {a}, {b} : {t}"))
    }

    fn fcmp(&mut self, cc: &str, a: &str, b: &str, t: &str) -> String {
        self.ins(format!("arith.cmpf {cc}, {a}, {b} : {t}"))
    }

    /// The address `offset` bytes after `base`.
    fn field(&mut self, base: &str, offset: u32) -> String {
        if offset == 0 {
            return base.to_string();
        }
        if self.high() {
            return self.op("field", &[base], &format!("offset = {offset} : i64"), &["ptr"], "ptr");
        }
        self.ins(format!("llvm.getelementptr {base}[{offset}] : (!llvm.ptr) -> !llvm.ptr, i8"))
    }

    fn addr(&mut self, p: Place) -> String {
        let base = match p.base {
            Base::Local(l) => format!("%l{}", l.0),
            Base::Deref(l) => self.load_at(&format!("%l{}", l.0), "ptr"),
        };
        self.field(&base, p.offset)
    }

    fn load_at(&mut self, at: &str, t: &str) -> String {
        if self.high() {
            return self.op("load", &[at], "", &["ptr"], t);
        }
        let t = self.t(t);
        self.ins(format!("llvm.load {at} : !llvm.ptr -> {t}"))
    }

    fn store_at(&mut self, at: &str, v: &str, t: &str) {
        if self.high() {
            return self.act("store", &[v, at], "", &[t, "ptr"]);
        }
        let t = self.t(t);
        self.line(format!("llvm.store {v}, {at} : {t}, !llvm.ptr"));
    }

    fn load(&mut self, p: Place) -> String {
        let a = self.addr(p);
        self.load_at(&a, ty(p.ty))
    }

    fn store(&mut self, p: Place, v: &str) {
        let a = self.addr(p);
        self.store_at(&a, v, ty(p.ty));
    }

    fn copy(&mut self, dst: &str, src: &str, bytes: u32) {
        if self.high() {
            return self.act("copy", &[dst, src], &format!("bytes = {bytes} : i64"), &["ptr", "ptr"]);
        }
        let n = self.constant(&bytes.to_string(), "i64");
        self.line(format!(
            "\"llvm.intr.memcpy\"({dst}, {src}, {n}) <{{isVolatile = false}}> : (!llvm.ptr, !llvm.ptr, i64) -> ()"
        ));
    }

    /// An operand as a value of type `want`.
    fn operand(&mut self, o: &Operand, want: &str) -> String {
        let (v, t) = match o {
            Operand::Copy(p) => (self.load(*p), ty(p.ty)),
            Operand::Addr(p) => (self.addr(*p), "ptr"),
            Operand::Const(Const::Int(v, MTy::Ptr)) => (self.constant(&v.to_string(), "i64"), "i64"),
            Operand::Const(Const::Int(v, t)) => (self.constant(&v.to_string(), ty(*t)), ty(*t)),
            Operand::Const(Const::F32(v)) => (self.constant(&format!("0x{:08X}", v.to_bits()), "f32"), "f32"),
            Operand::Const(Const::F64(v)) => (self.constant(&f64_const(*v), "f64"), "f64"),
            Operand::Const(_) => unreachable!("refused by `flatten`"),
        };
        self.coerce(v, t, want)
    }

    /// The bits of `v` as another type: widened with zeros or cut.
    fn coerce(&mut self, v: String, from: &str, to: &str) -> String {
        if from == to {
            return v;
        }
        if self.high() {
            return self.op("bits", &[&v], "", &[from], to);
        }
        match (from, to) {
            ("ptr", t) if t.starts_with('i') => {
                let w = self.ins(format!("llvm.ptrtoint {v} : !llvm.ptr to i64"));
                if t == "i64" { w } else { self.ins(format!("arith.trunci {w} : i64 to {t}")) }
            }
            (f, "ptr") if f.starts_with('i') => {
                let w = if f == "i64" { v } else { self.ins(format!("arith.extui {v} : {f} to i64")) };
                self.ins(format!("llvm.inttoptr {w} : i64 to !llvm.ptr"))
            }
            (f, t) if f.starts_with('i') && t.starts_with('i') => {
                let (fb, tb): (u32, u32) = (f[1..].parse().unwrap_or(64), t[1..].parse().unwrap_or(64));
                let op = if fb < tb { "arith.extui" } else { "arith.trunci" };
                self.ins(format!("{op} {v} : {f} to {t}"))
            }
            _ => self.ins(format!("arith.bitcast {v} : {from} to {to}")),
        }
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
                if self.high() {
                    return self.op("offset", &[&a, &b], &format!("step = {k} : i64"), &["ptr", "i64"], "ptr");
                }
                let k = self.constant(&k.to_string(), "i64");
                let off = self.ins(format!("arith.muli {b}, {k} overflow<nuw> : i64"));
                self.ins(format!("llvm.getelementptr {a}[{off}] : (!llvm.ptr, i64) -> !llvm.ptr, i8"))
            }
            Rvalue::Un(op, num, a, _) => {
                let t = ty(num.mty());
                let a = self.operand(a, t);
                self.unary(*op, *num, &a)
            }
            Rvalue::Cast { from, to, value, .. } => {
                let v = self.operand(value, ty(from.mty()));
                if self.high() {
                    let attrs = format!("from = \"{}\", to = \"{}\"", num_name(*from), num_name(*to));
                    return self.op("cast", &[&v], &attrs, &[ty(from.mty())], ty(to.mty()));
                }
                self.cast(*from, *to, &v)
            }
            Rvalue::Fma(num, a, b, c) => {
                let t = ty(num.mty());
                let [a, b, c] = [a, b, c].map(|o| self.operand(o, t));
                if self.high() {
                    return self.op("fma", &[&a, &b, &c], "", &[t, t, t], t);
                }
                self.intrinsic(&format!("llvm.fma.{t}"), &[&a, &b, &c], t)
            }
            Rvalue::Select(num, c, a, b) => {
                let t = ty(num.mty());
                let c = self.operand(c, "i8");
                let [a, b] = [a, b].map(|o| self.operand(o, t));
                if self.high() {
                    return self.op("select", &[&c, &a, &b], "", &["i8", t, t], t);
                }
                let c = self.truth(&c);
                self.ins(format!("arith.select {c}, {a}, {b} : {t}"))
            }
            Rvalue::Splat(_) => unreachable!("refused by `flatten`"),
        }
    }

    /// A `Bool`, a byte, as an `i1`.
    fn truth(&mut self, c: &str) -> String {
        if self.high() {
            return self.op("truth", &[c], "", &["i8"], "i1");
        }
        let zero = self.constant("0", "i8");
        self.icmp("ne", c, &zero, "i8")
    }

    fn intrinsic(&mut self, name: &str, args: &[&str], t: &str) -> String {
        let types = vec![t; args.len()].join(", ");
        self.ins(format!("llvm.call_intrinsic \"{name}\"({}) : ({types}) -> {t}", args.join(", ")))
    }

    fn unary(&mut self, op: UnOp, num: Num, a: &str) -> String {
        let t = ty(num.mty());
        if self.high() {
            let name = match op {
                UnOp::Neg => "neg",
                UnOp::Not => "not",
                _ => "sqrt",
            };
            return self.op("unary", &[a], &format!("op = \"{name}\", type = \"{}\"", num_name(num)), &[t], t);
        }
        match (op, num) {
            (UnOp::Neg, Num::Float { .. }) => self.ins(format!("arith.negf {a} : {t}")),
            (UnOp::Neg, Num::Int { bits, signed }) => {
                if signed {
                    let min = self.constant(&crate::ptx::int_min(bits).to_string(), t);
                    let is_min = self.icmp("eq", a, &min, t);
                    self.check(&is_min);
                }
                let zero = self.constant("0", t);
                self.ins(format!("arith.subi {zero}, {a} : {t}"))
            }
            (UnOp::Not, _) => {
                let ones = self.constant("-1", t);
                self.ins(format!("arith.xori {a}, {ones} : {t}"))
            }
            (UnOp::Sqrt, Num::Float { .. }) => self.intrinsic(&format!("llvm.sqrt.{t}"), &[a], t),
            _ => unreachable!("halves are written out in lowering"),
        }
    }

    fn binary(&mut self, op: BinOp, num: Num, a: &str, b: &str) -> String {
        let t = ty(num.mty());
        if self.high() {
            let attrs = format!("op = \"{}\", type = \"{}\"", bin_name(op), num_name(num));
            let (name, to) = if op.is_comparison() { ("compare", "i8") } else { ("arith", t) };
            return self.op(name, &[a, b], &attrs, &[t, t], to);
        }
        let plain = |w: &mut Self, name: &str| w.ins(format!("arith.{name} {a}, {b} : {t}"));
        if let Num::Float { .. } = num {
            let cc = match op {
                BinOp::Add => return plain(self, "addf"),
                BinOp::Sub => return plain(self, "subf"),
                BinOp::Mul => return plain(self, "mulf"),
                BinOp::Div => return plain(self, "divf"),
                BinOp::Eq => "oeq",
                BinOp::Ne => "une",
                BinOp::Lt => "olt",
                BinOp::Le => "ole",
                BinOp::Gt => "ogt",
                _ => "oge",
            };
            let c = self.fcmp(cc, a, b, t);
            return self.ins(format!("arith.extui {c} : i1 to i8"));
        }
        let Num::Int { bits, signed } = num else { unreachable!("halves are written out in lowering") };
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let name = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    _ => "mul",
                };
                let sign = if signed { 's' } else { 'u' };
                let pair = self.ins(format!(
                    "\"llvm.intr.{sign}{name}.with.overflow\"({a}, {b}) : ({t}, {t}) -> !llvm.struct<({t}, i1)>"
                ));
                let over = self.ins(format!("llvm.extractvalue {pair}[1] : !llvm.struct<({t}, i1)>"));
                self.check(&over);
                self.ins(format!("llvm.extractvalue {pair}[0] : !llvm.struct<({t}, i1)>"))
            }
            BinOp::Div | BinOp::Rem => {
                let zero = self.constant("0", t);
                let by_zero = self.icmp("eq", b, &zero, t);
                self.check(&by_zero);
                if !signed {
                    return plain(self, if op == BinOp::Div { "divui" } else { "remui" });
                }
                let ones = self.constant("-1", t);
                let minus_one = self.icmp("eq", b, &ones, t);
                if op == BinOp::Div {
                    let min = self.constant(&crate::ptx::int_min(bits).to_string(), t);
                    let is_min = self.icmp("eq", a, &min, t);
                    let over = self.ins(format!("arith.andi {is_min}, {minus_one} : i1"));
                    self.check(&over);
                    plain(self, "divsi")
                } else {
                    let one = self.constant("1", t);
                    let d = self.ins(format!("arith.select {minus_one}, {one}, {b} : {t}"));
                    self.ins(format!("arith.remsi {a}, {d} : {t}"))
                }
            }
            BinOp::Shl | BinOp::Shr => {
                let width = self.constant(&bits.to_string(), t);
                let out = self.icmp("uge", b, &width, t);
                self.check(&out);
                plain(
                    self,
                    match (op, signed) {
                        (BinOp::Shl, _) => "shli",
                        (_, true) => "shrsi",
                        (_, false) => "shrui",
                    },
                )
            }
            BinOp::And => plain(self, "andi"),
            BinOp::Or => plain(self, "ori"),
            BinOp::Xor => plain(self, "xori"),
            BinOp::AddWrap => plain(self, "addi"),
            BinOp::SubWrap => plain(self, "subi"),
            BinOp::MulWrap => plain(self, "muli"),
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
                let c = self.icmp(cc, a, b, t);
                self.ins(format!("arith.extui {c} : i1 to i8"))
            }
        }
    }

    /// An integer of `t` as an `i64`.
    fn wide(&mut self, v: &str, t: &str, signed: bool) -> String {
        if t == "i64" {
            return v.to_string();
        }
        let op = if signed { "arith.extsi" } else { "arith.extui" };
        self.ins(format!("{op} {v} : {t} to i64"))
    }

    fn cast(&mut self, from: Num, to: Num, v: &str) -> String {
        let (from_ty, to_ty) = (ty(from.mty()), ty(to.mty()));
        match (from, to) {
            (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
                let wide = self.wide(v, from_ty, fs);
                let (tmin, tmax) = crate::ptx::int_range(tb, ts);
                let (fmin, fmax) = crate::ptx::int_range(fb, fs);
                let bound = |w: &mut Self, cc: &str, k: i128| {
                    let k = w.constant(&(k as i64).to_string(), "i64");
                    let out = w.icmp(cc, &wide, &k, "i64");
                    w.check(&out);
                };
                if fs {
                    if tmin > fmin {
                        bound(self, "slt", tmin);
                    }
                    if tmax < fmax {
                        bound(self, "sgt", tmax);
                    }
                } else if tmax < fmax {
                    bound(self, "ugt", tmax);
                }
                if tb < 64 { self.ins(format!("arith.trunci {wide} : i64 to {to_ty}")) } else { wide }
            }
            (Num::Int { signed, .. }, Num::Float { .. }) => {
                let wide = self.wide(v, from_ty, signed);
                let op = if signed { "arith.sitofp" } else { "arith.uitofp" };
                self.ins(format!("{op} {wide} : i64 to {to_ty}"))
            }
            (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
                let x = if fb == 32 { self.ins(format!("arith.extf {v} : f32 to f64")) } else { v.to_string() };
                let t = self.intrinsic("llvm.trunc.f64", &[&x], "f64");
                let part = self.fcmp("une", &t, &x, "f64");
                self.check(&part);
                let (lo, hi) = if signed {
                    (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
                } else {
                    (0.0, 2f64.powi(bits as i32))
                };
                let lo = self.constant(&f64_const(lo), "f64");
                let below = self.fcmp("olt", &x, &lo, "f64");
                let hi = self.constant(&f64_const(hi), "f64");
                let above = self.fcmp("oge", &x, &hi, "f64");
                let out = self.ins(format!("arith.ori {below}, {above} : i1"));
                self.check(&out);
                let op = if signed { "arith.fptosi" } else { "arith.fptoui" };
                let r = self.ins(format!("{op} {x} : f64 to i64"));
                if bits < 64 { self.ins(format!("arith.trunci {r} : i64 to {to_ty}")) } else { r }
            }
            (Num::Float { bits: 32 }, Num::Float { .. }) => self.ins(format!("arith.extf {v} : f32 to f64")),
            (Num::Float { .. }, Num::Float { .. }) => {
                let r = self.ins(format!("arith.truncf {v} : f64 to f32"));
                let ar = self.intrinsic("llvm.fabs.f32", &[&r], "f32");
                let av = self.intrinsic("llvm.fabs.f64", &[v], "f64");
                let inf = self.constant("0x7F800000", "f32");
                let r_inf = self.fcmp("oeq", &ar, &inf, "f32");
                let inf = self.constant(&f64_const(f64::INFINITY), "f64");
                let v_fin = self.fcmp("olt", &av, &inf, "f64");
                let over = self.ins(format!("arith.andi {r_inf}, {v_fin} : i1"));
                self.check(&over);
                r
            }
            _ => unreachable!("halves are written out in lowering"),
        }
    }

    /// A local variable of `size` bytes.
    fn slot(&mut self, i: usize, size: u32, align: u32) {
        if self.high() {
            let text =
                self.op_text("slot", &[], &format!("bytes = {size} : i64, align = {align} : i64"), &[], &self.t("ptr"));
            return self.line(format!("%l{i} = {text}"));
        }
        let (name, space) = if self.form == Form::Rocm { (format!("%a{i}"), "<5>") } else { (format!("%l{i}"), "") };
        self.line(format!(
            "{name} = llvm.alloca %one x !llvm.array<{size} x i8> {{alignment = {align} : i64}} : (i64) -> !llvm.ptr{space}"
        ));
        if self.form == Form::Rocm {
            self.line(format!("%l{i} = llvm.addrspacecast {name} : !llvm.ptr<5> to !llvm.ptr"));
        }
    }

    /// Where the thread is: `what` along `axis`.
    fn thread(&mut self, what: &str, axis: &str) -> String {
        if self.high() {
            return self.op("thread", &[], &format!("what = \"{what}\", axis = \"{axis}\""), &[], "i64");
        }
        let op = match what {
            "local" => "thread_id",
            "block" => "block_id",
            "blockSize" => "block_dim",
            _ => "grid_dim",
        };
        let v = self.ins(format!("gpu.{op} {axis}"));
        self.ins(format!("arith.index_cast {v} : index to i64"))
    }

    fn stmt(&mut self, s: &FStmt) {
        match s {
            FStmt::Assign(p, rv) => {
                let v = self.rvalue(rv, p.ty);
                let from = match rv {
                    Rvalue::Use(_) | Rvalue::Splat(_) => ty(p.ty),
                    Rvalue::Bin(op, ..) if op.is_comparison() => "i8",
                    Rvalue::Bin(_, num, ..)
                    | Rvalue::Un(_, num, ..)
                    | Rvalue::Fma(num, ..)
                    | Rvalue::Select(num, ..) => ty(num.mty()),
                    Rvalue::Cast { to, .. } => ty(to.mty()),
                    Rvalue::Offset(..) => "ptr",
                };
                let v = self.coerce(v, from, ty(p.ty));
                self.store(*p, &v);
            }
            FStmt::Barrier => {
                if self.high() {
                    self.act("sync", &[], "", &[]);
                } else {
                    self.line("gpu.barrier".into());
                }
            }
            FStmt::Shared { dest, index, count } => {
                let p = if self.high() {
                    self.op("shared", &[], &format!("index = {index} : i64"), &[], "ptr")
                } else {
                    let g = self.ins(format!("llvm.mlir.addressof @dovy_shared_{index} : !llvm.ptr<3>"));
                    self.ins(format!("llvm.addrspacecast {g} : !llvm.ptr<3> to !llvm.ptr"))
                };
                let (ptr_at, count_at) = self.k.slice_fields;
                let base = self.addr(*dest);
                let a = self.field(&base, ptr_at);
                self.store_at(&a, &p, "ptr");
                let n = self.constant(&count.to_string(), "i64");
                let c = self.field(&base, count_at);
                self.store_at(&c, &n, "i64");
            }
            FStmt::Math { dest, symbol, args } => {
                let t = if crate::math_is_f32(symbol) { "f32" } else { "f64" };
                let vs: Vec<String> = args.iter().map(|a| self.operand(a, t)).collect();
                let types = vec![t; vs.len()];
                let v = if self.high() {
                    let vs: Vec<&str> = vs.iter().map(String::as_str).collect();
                    self.op("math", &vs, &format!("name = \"{symbol}\""), &types, t)
                } else {
                    self.ins(format!("llvm.call @dovy_gpu_{symbol}({}) : ({}) -> {t}", vs.join(", "), types.join(", ")))
                };
                if let Some(p) = dest {
                    let v = self.coerce(v, t, ty(p.ty));
                    self.store(*p, &v);
                }
            }
            // Its kernel goes straight to LLVM IR.
            FStmt::Own { .. } => {}
            FStmt::Copy { dst, src } => {
                if let MTy::Agg(l) = dst.ty {
                    let n = self.k.program.layouts[l.0 as usize].size;
                    let (d, s) = (self.addr(*dst), self.addr(*src));
                    self.copy(&d, &s, n);
                } else {
                    let v = self.load(*src);
                    self.store(*dst, &v);
                }
            }
        }
    }
}

fn num_name(n: Num) -> String {
    match n {
        Num::Int { bits, signed: true } => format!("i{bits}"),
        Num::Int { bits, signed: false } => format!("u{bits}"),
        Num::Float { bits } => format!("f{bits}"),
        Num::Half { .. } => unreachable!("halves are written out in lowering"),
    }
}

fn bin_name(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::Mul => "mul",
        BinOp::Div => "div",
        BinOp::Rem => "rem",
        BinOp::Shl => "shl",
        BinOp::Shr => "shr",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::Xor => "xor",
        BinOp::AddWrap => "addWrap",
        BinOp::SubWrap => "subWrap",
        BinOp::MulWrap => "mulWrap",
        BinOp::Eq => "eq",
        BinOp::Ne => "ne",
        BinOp::Lt => "lt",
        BinOp::Le => "le",
        BinOp::Gt => "gt",
        BinOp::Ge => "ge",
    }
}

/// The kernel in `form`, as a module of MLIR.
pub fn write(k: &Kernel, form: Form) -> String {
    let mut w = Writer { k, form, out: String::new(), next: 0 };
    let flat = &k.flat;
    let high = w.high();
    let size = |l: dovy_mir::LayoutId| k.program.layouts[l.0 as usize].size.max(1);
    let mut params = Vec::new();
    for (i, e) in k.entry.iter().enumerate() {
        match e {
            EntryParam::Scalar(t) => params.push(format!("%p{i}: {}", w.t(ty(*t)))),
            EntryParam::Slice => {
                params.push(format!("%p{i}_ptr: {}", w.t("ptr")));
                params.push(format!("%p{i}_count: i64"));
            }
            EntryParam::Bytes(l) => params.push(match form {
                Form::Dialect => format!("%p{i}: !dovy.ref {{dovy.bytes = {} : i64}}", size(*l)),
                Form::Cuda => {
                    format!("%p{i}: !llvm.ptr {{llvm.byval = !llvm.array<{} x i8>, llvm.align = 8 : i64}}", size(*l))
                }
                Form::Rocm => {
                    format!("%k{i}: !llvm.ptr<4> {{llvm.byref = !llvm.array<{} x i8>, llvm.align = 8 : i64}}", size(*l))
                }
            }),
        }
    }
    params.push("%threads: i64".into());
    params.push(format!("%failed: {}", w.t("ptr")));
    let params = params.join(", ");
    let _ = match form {
        Form::Dialect => {
            let shared: Vec<String> = flat.shared.iter().map(u64::to_string).collect();
            writeln!(
                w.out,
                "  func.func @\"{}\"({params}) attributes {{dovy.kernel, dovy.shared = [{}]}} {{",
                flat.name,
                shared.join(", ")
            )
        }
        Form::Cuda => writeln!(w.out, "  llvm.func @\"{}\"({params}) attributes {{nvvm.kernel}} {{", flat.name),
        Form::Rocm => writeln!(w.out, "  llvm.func @\"{}\"({params}) attributes {{rocdl.kernel}} {{", flat.name),
    };
    if !high {
        w.line("%one = llvm.mlir.constant(1 : i64) : i64".into());
    }
    for (i, t) in flat.locals.iter().enumerate() {
        match t {
            MTy::Agg(l) => w.slot(i, size(*l), k.program.layouts[l.0 as usize].align.max(1)),
            s => {
                let n = crate::scalar_size(*s, 8);
                w.slot(i, n, n);
            }
        }
    }
    if form == Form::Rocm {
        for (i, e) in k.entry.iter().enumerate() {
            if matches!(e, EntryParam::Bytes(_)) {
                w.line(format!("%p{i} = llvm.addrspacecast %k{i} : !llvm.ptr<4> to !llvm.ptr"));
            }
        }
    }
    let mut dims = Vec::new();
    for axis in ["x", "y", "z"] {
        let at = ["local", "block", "blockSize", "gridSize"].map(|what| w.thread(what, axis));
        let global = if high {
            w.thread("global", axis)
        } else {
            let base = w.ins(format!("arith.muli {}, {} : i64", at[1], at[2]));
            w.ins(format!("arith.addi {base}, {} : i64", at[0]))
        };
        let [local, block, block_size, grid] = at;
        dims.push([global, local, block, block_size, grid]);
    }
    // The threads past the last one of the launch, in its last block.
    let past = if high {
        w.op("past", &[&dims[0][0], "%threads"], "", &["i64", "i64"], "i1")
    } else {
        w.icmp("sge", &dims[0][0].clone(), "%threads", "i64")
    };
    w.fork(&past, "done", "start");
    w.label("start");
    for (d, off) in k.thread.dims.iter().enumerate() {
        for (axis, xo) in k.thread.xyz.iter().enumerate() {
            let p = Place { base: Base::Local(flat.params[0]), offset: off + xo, ty: MTy::I64 };
            let v = dims[axis][d].clone();
            w.store(p, &v);
        }
    }
    for (i, e) in k.entry.iter().enumerate() {
        let local = flat.params[i + 1];
        match e {
            EntryParam::Scalar(_) => w.store(Place::local(local, flat.locals[local.0 as usize]), &format!("%p{i}")),
            EntryParam::Slice => {
                let (po, co) = k.slice_fields;
                w.store(Place { base: Base::Local(local), offset: po, ty: MTy::Ptr }, &format!("%p{i}_ptr"));
                w.store(Place { base: Base::Local(local), offset: co, ty: MTy::I64 }, &format!("%p{i}_count"));
            }
            EntryParam::Bytes(l) => w.copy(&format!("%l{}", local.0), &format!("%p{i}"), size(*l)),
        }
    }
    w.jump("b0");
    let live = reachable(flat);
    for (b, block) in flat.blocks.iter().enumerate() {
        if !live[b] {
            continue;
        }
        w.label(&format!("b{b}"));
        for s in &block.stmts {
            w.stmt(s);
        }
        match &block.term {
            FTerm::Goto(t) => w.jump(&format!("b{t}")),
            FTerm::Branch(c, a, e) => {
                let c = w.operand(c, "i8");
                let set = w.truth(&c);
                w.fork(&set, &format!("b{a}"), &format!("b{e}"));
            }
            FTerm::Return => w.jump("done"),
            FTerm::Fail => w.jump("fail"),
        }
    }
    w.label("fail");
    // The first thread to fail is the one reported.
    let gid = dims[0][0].clone();
    if high {
        w.act("fail", &[&gid, "%failed"], "", &["i64", "ptr"]);
    } else {
        let index = w.ins(format!("arith.addi {gid}, %one : i64"));
        let none = w.constant("0", "i64");
        let _ = w.ins(format!("llvm.cmpxchg %failed, {none}, {index} monotonic monotonic : !llvm.ptr, i64"));
    }
    w.jump("done");
    w.label("done");
    w.line(if high { "func.return" } else { "llvm.return" }.into());
    let body = w.out + "  }\n";
    if high {
        return format!("// Kernel `{}` in the `dovy.kernel` dialect.\nmodule {{\n{body}}}\n", flat.name);
    }
    let mut out = String::from("gpu.module @dovy {\n");
    for (i, bytes) in flat.shared.iter().enumerate() {
        let _ = writeln!(
            out,
            "  llvm.mlir.global internal @dovy_shared_{i}() {{addr_space = 3 : i32, alignment = 16 : i64}} : !llvm.array<{bytes} x i8>"
        );
    }
    for symbol in called(k) {
        let t = if crate::math_is_f32(symbol) { "f32" } else { "f64" };
        let n = flat
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .find_map(|s| match s {
                FStmt::Math { symbol: s, args, .. } if *s == symbol => Some(args.len()),
                _ => None,
            })
            .unwrap_or(1);
        let _ = writeln!(out, "  llvm.func @dovy_gpu_{symbol}({}) -> {t}", vec![t; n].join(", "));
    }
    format!("{out}{body}}}\n")
}

/// The mathematical functions the kernel calls, each once.
fn called(k: &Kernel) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for s in k.flat.blocks.iter().flat_map(|b| &b.stmts) {
        if let FStmt::Math { symbol, .. } = s
            && !out.contains(symbol)
        {
            out.push(symbol);
        }
    }
    out
}

/// What `mlir-opt` made of the lowered form, as the module
/// `mlir-translate` takes: the kernel's own, out of the `gpu` dialect's,
/// with the target named, whose layout says how values are aligned.
pub fn inner(text: &str, form: Form) -> Option<String> {
    let at = text.find("gpu.module @")?;
    // Newer versions write attributes of their own on the module, a data
    // layout among them: its body opens after those.
    let first = text[at..].lines().next()?;
    let open = at + first.find("} {").map(|i| i + 2).or_else(|| first.find('{'))?;
    let close = text.rfind('}')?;
    // The module's end closes what `mlir-opt` wraps everything in.
    let end = if text[..at].contains("module") { text[..close].rfind('}')? } else { close };
    let (layout, triple) = form.target();
    Some(format!(
        "module attributes {{llvm.data_layout = \"{layout}\", llvm.target_triple = \"{triple}\"}} {}}}\n",
        &text[open..end]
    ))
}

/// The LLVM IR `mlir-translate` wrote, ready for `llc`: the mathematical
/// functions the kernel calls added.
pub fn finish(k: &Kernel, form: Form, ir: &str) -> String {
    let mut out = String::from("; A Dovy kernel (chapter 27.7), written through MLIR.\n");
    let called: Vec<String> = called(k).iter().map(|s| format!("dovy_gpu_{s}")).collect();
    for line in ir.lines() {
        if line.starts_with("; ModuleID") || line.starts_with("source_filename") {
            continue;
        }
        if line.starts_with("declare") && called.iter().any(|c| line.contains(&format!("@{c}("))) {
            continue;
        }
        if line.starts_with("declare") && line.contains("@__ockl_get_") {
            continue;
        }
        let mut l = line.to_string();
        if l.starts_with("define ") {
            // The entry's name in quotes, as the direct path writes it.
            l = l.replacen(&format!("@{}(", k.flat.name), &format!("@\"{}\"(", k.flat.name), 1);
        }
        out.push_str(&l);
        out.push('\n');
    }
    out.push('\n');
    let mut extra = String::new();
    if !called.is_empty() {
        extra.push_str(&crate::ptx::math_ir(&called));
        extra.push('\n');
    }
    if form == Form::Rocm {
        extra.push_str(&crate::amdgpu::sizes());
    }
    // Each declaration once: a module may have a name once.
    for line in extra.lines() {
        if !(line.starts_with("declare") && declared(&out, line)) {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !called.is_empty() {
        for d in MATH_DECLARES.iter().filter(|d| !declared(ir, d)) {
            out.push_str(d);
            out.push('\n');
        }
    }
    out
}

/// What the mathematical functions use of LLVM's.
const MATH_DECLARES: [&str; 9] = [
    "declare double @llvm.copysign.f64(double, double)",
    "declare double @llvm.fabs.f64(double)",
    "declare double @llvm.fma.f64(double, double, double)",
    "declare double @llvm.sqrt.f64(double)",
    "declare float @llvm.fabs.f32(float)",
    "declare float @llvm.fma.f32(float, float, float)",
    "declare i1 @llvm.is.fpclass.f64(double, i32 immarg)",
    "declare i32 @llvm.smax.i32(i32, i32)",
    "declare i32 @llvm.smin.i32(i32, i32)",
];

/// Whether `ir` declares what `line` does.
fn declared(ir: &str, line: &str) -> bool {
    let name = |l: &str| {
        let from = &l[l.find('@')?..];
        Some(from[..from.find('(')?].to_string())
    };
    let wanted = name(line);
    ir.lines().any(|l| l.starts_with("declare") && name(l) == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialect_is_written_as_each_llvm_reads_it() {
        assert_eq!(dialect(20), DIALECT);
        let (last, first) = (dialect(19), dialect(18));
        assert!(DIALECT.contains("irdl.operands(a: %value, b: %ref)") && last.contains("irdl.operands(%value, %ref)"));
        assert!(last.contains("irdl.operands(variadic %t)") && last.contains("irdl.base @dovy::@ref"));
        assert!(first.contains("irdl.base @ref") && !first.contains("@dovy::"));
        // Nothing but the names goes.
        assert_eq!(last.lines().count(), DIALECT.lines().count());
        assert!(!last.lines().any(|l| l.trim_start().starts_with("irdl.") && l.contains(": %")));
    }

    #[test]
    fn the_module_is_taken_out_with_or_without_attributes_of_its_own() {
        let (layout, triple) = Form::Rocm.target();
        let want = format!(
            "module attributes {{llvm.data_layout = \"{layout}\", llvm.target_triple = \"{triple}\"}} {{\n    llvm.func @k()\n  }}\n"
        );
        for given in ["", "attributes {llvm.data_layout = \"e-p:64:64\"} "] {
            let text = format!("module {{\n  gpu.module @dovy {given}{{\n    llvm.func @k()\n  }}\n}}\n");
            assert_eq!(inner(&text, Form::Rocm).as_deref(), Some(want.as_str()), "{given}");
        }
    }

    #[test]
    fn the_version_is_read_from_what_the_tool_says() {
        assert_eq!(version("Ubuntu LLVM version 18.1.3\n  Optimized build."), Some(18));
        assert_eq!(version("LLVM (http://llvm.org/):\n  LLVM version 23.0.0git"), Some(23));
        assert_eq!(version("something else"), None);
    }
}
