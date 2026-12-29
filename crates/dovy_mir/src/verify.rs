// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The MIR verifier (chapter 21.4).
//!
//! It is independent of lowering, of the optimization passes and of both
//! backends: it reads only the MIR and its ownership contract, which is
//! three facts the MIR states about itself:
//!
//! - [`Layout::refs`]: where memory of a layout holds counted references,
//!   and under which tag or flag;
//! - [`Function::ret_refs`]: the references a result gives its caller;
//! - [`Function::local_refs`]: which scalar locals hold counted references.
//!
//! There are three parts. The *contract check* makes sure every function is
//! well formed for any backend: places inside their locals, operands of
//! the type their operation reads, calls that match their callee, branch
//! targets that exist, results where results are declared.
//!
//! The second part finds a read of a local that nothing has set
//! ([`crate::unset`]).
//!
//! The *ownership proof* executes each function symbolically, on every
//! path, including every unwinding edge and every failure that leaves the
//! function. A pointer is a symbol; for each symbol it counts the
//! references the frame owns. Calls, allocations and runtime functions
//! that make values give owned references; retains add one; releases,
//! stores into the heap, returns and raised failures take one. It reports:
//!
//! - a release of a reference the frame does not own (a double drop);
//! - a reference the frame owns that no local holds any more (a leak),
//!   at the statement that lost it, and any reference still owned where
//!   the function returns or a failure leaves it;
//! - a use of a block after the frame dropped its last reference to it;
//! - a result, or a borrowed value, given away without its reference;
//! - an object lock still held, or released twice, on any path.
//!
//! States are canonical (symbols renumbered by where they are held), so a
//! loop is followed until its state repeats: the proof covers every
//! iteration count. Branches on an enum's tag or a `T?`'s flag are
//! remembered as facts, so a reference held only by one variant is owed
//! only on the paths where the value is that variant.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use crate::lower::unwind::may_raise;
use crate::{
    Abi, Base, BinOp, Block, BlockId, Callee, Const, FuncId, Function, GuardTest, LayoutId, LocalId, MTy, Num, Operand,
    Place, Program, RcKind, RefSlot, RuntimeFn, Rvalue, STRING, Stmt, Terminator,
};

/// A broken invariant: a compiler bug, found before code generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyError {
    /// The pass after which the MIR was checked.
    pub pass: String,
    pub func: String,
    pub block: u32,
    /// The statement in the block, or `None` for its terminator.
    pub stmt: Option<usize>,
    /// The blocks of the path that leads there, from the entry.
    pub path: Vec<u32>,
    pub message: String,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = match self.stmt {
            Some(i) => format!("b{}[{i}]", self.block),
            None => format!("b{} (terminator)", self.block),
        };
        write!(f, "MIR verifier, after {}: `{}` at {at}: {}", self.pass, self.func, self.message)?;
        if !self.path.is_empty() {
            let path: Vec<String> = self.path.iter().map(|b| format!("b{b}")).collect();
            write!(f, "\n  path: {}", path.join(" -> "))?;
        }
        Ok(())
    }
}

/// What the verifier found in a program.
#[derive(Debug, Default)]
pub struct Report {
    pub errors: Vec<VerifyError>,
    /// Functions whose ownership proof stopped at the state limit, with
    /// the number of states it explored.
    pub incomplete: Vec<(String, usize)>,
    /// States explored, over all functions.
    pub states: usize,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Whether lowering verifies what it makes: always in the compiler's
/// debug builds, and in release builds with `DOVY_VERIFY_MIR` set (which
/// `dovy --verify-mir` sets). `DOVY_VERIFY_MIR=0` turns it off.
pub fn enabled() -> bool {
    match std::env::var("DOVY_VERIFY_MIR") {
        Ok(v) => v != "0",
        Err(_) => cfg!(debug_assertions),
    }
}

/// Verify every function of a program.
pub fn verify(program: &Program, pass: &str) -> Report {
    let mut report = Report::default();
    check_program(program, pass, &mut report);
    for func in &program.functions {
        verify_function(program, func, pass, &mut report);
    }
    report
}

/// Verify one function, which may be a version of one of the program's
/// functions from before a pass: calls are checked against the program.
pub fn verify_function(program: &Program, func: &Function, pass: &str, report: &mut Report) {
    let before = report.errors.len();
    Contract { program, func, pass, errors: &mut report.errors }.check();
    if report.errors.len() > before {
        // The proof assumes a well-formed function.
        return;
    }
    let never_runs = doomed(func);
    for u in crate::unset::reads(program, func) {
        if never_runs[u.block] {
            continue;
        }
        let name = func.vars.iter().find(|v| v.local.0 == u.local).map(|v| format!(" (`{}`)", v.name));
        report.errors.push(VerifyError {
            pass: pass.into(),
            func: func.name.clone(),
            block: u.block as u32,
            stmt: u.stmt,
            path: Vec::new(),
            message: format!("reads _{}{}, which nothing has set", u.local, name.unwrap_or_default()),
        });
    }
    if report.errors.len() > before {
        return;
    }
    let mut prover = Prover::new(program, func, pass);
    if std::env::var_os("DOVY_VERIFY_STATS").is_some() {
        eprintln!("verify {pass} `{}`: starting", func.name);
    }
    let start = std::time::Instant::now();
    let result = prover.run();
    if std::env::var_os("DOVY_VERIFY_STATS").is_some() {
        eprintln!(
            "verify {pass} `{}`: {} states of weight {}, {:?}",
            func.name,
            prover.explored,
            prover.weight,
            start.elapsed()
        );
    }
    report.states += prover.explored;
    match result {
        Ok(true) => {}
        Ok(false) => report.incomplete.push((func.name.clone(), prover.explored)),
        Err(e) => report.errors.push(*e),
    }
}

// ------------------------------------------------------------- the contract

fn check_program(program: &Program, pass: &str, report: &mut Report) {
    let err = |message: String| VerifyError {
        pass: pass.into(),
        func: "<program>".into(),
        block: 0,
        stmt: None,
        path: Vec::new(),
        message,
    };
    for (i, l) in program.layouts.iter().enumerate() {
        for r in &l.refs {
            let width = if r.kind == RcKind::Dyn { 2 * program.ptr_bytes } else { program.ptr_bytes };
            if r.offset + width > l.size {
                report.errors.push(err(format!("layout {i} ({}): reference at {} is outside it", l.name, r.offset)));
            }
            for g in &r.guards {
                if g.ty.is_agg() || g.offset + program.size_of(g.ty) > l.size {
                    report.errors.push(err(format!("layout {i} ({}): guard at {} is outside it", l.name, g.offset)));
                }
            }
        }
    }
    if let Some(e) = program.entry {
        match program.functions.get(e.0 as usize) {
            Some(f) if !f.params.is_empty() => report.errors.push(err("the entry function takes parameters".into())),
            None => report.errors.push(err("the entry function does not exist".into())),
            _ => {}
        }
    }
}

/// Two machine types an operation may use for one another: a pointer and
/// the integer of its width.
fn same_ty(program: &Program, a: MTy, b: MTy) -> bool {
    let word = if program.ptr_bytes == 8 { MTy::I64 } else { MTy::I32 };
    a == b || (a == MTy::Ptr && b == word) || (a == word && b == MTy::Ptr)
}

struct Contract<'a> {
    program: &'a Program,
    func: &'a Function,
    pass: &'a str,
    errors: &'a mut Vec<VerifyError>,
}

impl Contract<'_> {
    fn err(&mut self, block: usize, stmt: Option<usize>, message: String) {
        self.errors.push(VerifyError {
            pass: self.pass.into(),
            func: self.func.name.clone(),
            block: block as u32,
            stmt,
            path: Vec::new(),
            message,
        });
    }

    fn check(&mut self) {
        let f = self.func;
        let n = f.locals.len();
        for (i, t) in f.locals.iter().enumerate() {
            if t.is_vec() {
                self.err(0, None, format!("_{i} is a vector: vectors are places in memory, not locals"));
            }
        }
        let mut seen = HashSet::new();
        for p in &f.params {
            if p.0 as usize >= n || !seen.insert(*p) {
                self.err(0, None, format!("parameter _{} is not a distinct local", p.0));
            }
        }
        match (f.ret, f.ret_local) {
            (Some(t), Some(l)) if f.locals.get(l.0 as usize) == Some(&t) => {}
            (None, None) => {
                if !f.ret_refs.is_empty() {
                    self.err(0, None, "declares references in a result it does not have".into());
                }
            }
            _ => self.err(0, None, "its result and its result local disagree".into()),
        }
        if let Some(MTy::Agg(l)) = f.ret
            && self.program.layout(l).refs != f.ret_refs
        {
            self.err(0, None, "the references of its result differ from its layout's".into());
        }
        for l in f.local_refs.keys() {
            if f.locals.get(l.0 as usize).is_none_or(|t| t.is_agg()) {
                self.err(0, None, format!("_{} is declared to hold a reference but is not a scalar local", l.0));
            }
        }
        for v in &f.vars {
            if v.local.0 as usize >= n {
                self.err(0, None, format!("variable `{}` has no local", v.name));
            }
        }
        if let Some(e) = f.exn
            && f.locals.get(e.0 as usize) != Some(&MTy::Ptr)
        {
            self.err(0, None, "its failure local is not a pointer".into());
        }
        if f.blocks.is_empty() {
            self.err(0, None, "has no blocks".into());
            return;
        }
        for (bi, b) in f.blocks.iter().enumerate() {
            for (si, s) in b.stmts.iter().enumerate() {
                if let Some(h) = s.unwind {
                    self.target(bi, Some(si), h);
                    if f.exn.is_none() {
                        self.err(bi, Some(si), "has a handler but the function has no failure local".into());
                    }
                }
                self.stmt(bi, si, &s.kind);
                // Checked arithmetic in glue (a loop's index) traps rather
                // than unwinding; calls must not raise through C frames.
                if f.abi == Abi::C
                    && s.unwind.is_none()
                    && may_raise(&s.kind)
                    && matches!(s.kind, Stmt::Call { callee: Callee::Func(_) | Callee::Runtime(_), .. })
                {
                    self.err(bi, Some(si), "may raise a failure in a function the runtime calls".into());
                }
            }
            if let Some(h) = b.unwind {
                self.target(bi, None, h);
            }
            self.term(bi, b);
        }
    }

    fn target(&mut self, bi: usize, si: Option<usize>, t: BlockId) {
        if t.0 as usize >= self.func.blocks.len() {
            self.err(bi, si, format!("goes to b{}, which does not exist", t.0));
        }
    }

    fn place(&mut self, bi: usize, si: Option<usize>, p: &Place) {
        let f = self.func;
        let (Base::Local(l) | Base::Deref(l)) = p.base;
        let Some(&lty) = f.locals.get(l.0 as usize) else {
            self.err(bi, si, format!("uses _{}, which does not exist", l.0));
            return;
        };
        match p.base {
            Base::Deref(_) if lty != MTy::Ptr => {
                self.err(bi, si, format!("goes through _{}, which is not a pointer", l.0));
            }
            Base::Local(_) => {
                let size = self.program.size_of(p.ty);
                match lty {
                    MTy::Agg(lid) => {
                        if p.offset + size > self.program.layout(lid).size {
                            self.err(bi, si, format!("{p} is outside _{}", l.0));
                        }
                    }
                    t => {
                        if p.offset != 0 || !same_ty(self.program, t, p.ty) {
                            self.err(bi, si, format!("{p} reads _{} ({t:?}) as another type", l.0));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn op_ty(&mut self, bi: usize, si: Option<usize>, o: &Operand) -> MTy {
        match o {
            Operand::Copy(p) => {
                self.place(bi, si, p);
                if p.ty.is_agg() {
                    self.err(bi, si, format!("reads the aggregate {p} as a scalar"));
                }
                p.ty
            }
            Operand::Addr(p) => {
                self.place(bi, si, p);
                MTy::Ptr
            }
            Operand::Const(c) => match c {
                Const::Int(_, t) => *t,
                Const::F32(_) => MTy::F32,
                Const::F64(_) => MTy::F64,
                Const::Data(d) | Const::DataAt(d, _) => {
                    if d.0 as usize >= self.program.data.len() {
                        self.err(bi, si, format!("names data d{}, which does not exist", d.0));
                    }
                    MTy::Ptr
                }
                Const::VTable(v) => {
                    if v.0 as usize >= self.program.vtables.len() {
                        self.err(bi, si, format!("names vtable {}, which does not exist", v.0));
                    }
                    MTy::Ptr
                }
                Const::FuncAddr(id) => {
                    if id.0 as usize >= self.program.functions.len() {
                        self.err(bi, si, format!("names f{}, which does not exist", id.0));
                    }
                    MTy::Ptr
                }
                Const::ForeignAddr(id) => {
                    if id.0 as usize >= self.program.foreigns.len() {
                        self.err(bi, si, format!("names C function {}, which does not exist", id.0));
                    }
                    MTy::Ptr
                }
                Const::Global(g) => {
                    if *g >= self.program.globals {
                        self.err(bi, si, format!("names global {g}, which does not exist"));
                    }
                    MTy::Ptr
                }
                Const::TypeInfo(t) => {
                    if t.0 as usize >= self.program.type_infos.len() {
                        self.err(bi, si, format!("names type information {}, which does not exist", t.0));
                    }
                    MTy::Ptr
                }
            },
        }
    }

    fn expect(&mut self, bi: usize, si: Option<usize>, what: &str, got: MTy, want: MTy) {
        if !same_ty(self.program, got, want) {
            self.err(bi, si, format!("{what} is {got:?} where {want:?} is expected"));
        }
    }

    fn stmt(&mut self, bi: usize, si: usize, s: &Stmt) {
        let at = Some(si);
        match s {
            Stmt::Assign(dst, rv) => {
                self.place(bi, at, dst);
                if dst.ty.is_agg() {
                    self.err(bi, at, format!("assigns a scalar to the aggregate {dst}"));
                    return;
                }
                match rv {
                    Rvalue::Use(o) => {
                        let t = self.op_ty(bi, at, o);
                        self.expect(bi, at, "the value", t, dst.ty);
                    }
                    Rvalue::Bin(op, num, a, b, _) if dst.ty.is_vec() && op.is_comparison() => {
                        // A lane of 0 or 1 for each lane compared.
                        let (ta, tb) = (self.op_ty(bi, at, a), self.op_ty(bi, at, b));
                        let MTy::Vec(_, n) = dst.ty else { unreachable!("a vector") };
                        match crate::Lane::of(num.mty()) {
                            Some(lane) if !matches!(num, Num::Half { .. }) => {
                                let want = MTy::Vec(lane, n);
                                self.expect(bi, at, "the left operand", ta, want);
                                self.expect(bi, at, "the right operand", tb, want);
                            }
                            _ => self.err(bi, at, format!("{op:?} on a vector of {num:?}")),
                        }
                        self.expect(bi, at, "the result", dst.ty, MTy::Vec(crate::Lane::I8, n));
                    }
                    Rvalue::Bin(op, num, a, b, _) if dst.ty.is_vec() => {
                        // Lane by lane: only operations that cannot fail.
                        let (ta, tb) = (self.op_ty(bi, at, a), self.op_ty(bi, at, b));
                        self.expect(bi, at, "the left operand", ta, dst.ty);
                        self.expect(bi, at, "the right operand", tb, dst.ty);
                        if let MTy::Vec(lane, _) = dst.ty {
                            self.expect(bi, at, "a lane", lane.mty(), num.mty());
                        }
                        let ok = match num {
                            Num::Float { .. } => matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div),
                            Num::Int { .. } => matches!(op, BinOp::And | BinOp::Or | BinOp::Xor),
                            Num::Half { .. } => false,
                        };
                        if !ok {
                            self.err(bi, at, format!("{op:?} on a vector of {num:?}"));
                        }
                    }
                    Rvalue::Un(op, num, a, _) if dst.ty.is_vec() => {
                        let t = self.op_ty(bi, at, a);
                        self.expect(bi, at, "the operand", t, dst.ty);
                        if let MTy::Vec(lane, _) = dst.ty {
                            self.expect(bi, at, "a lane", lane.mty(), num.mty());
                        }
                        if !matches!(num, Num::Float { .. }) {
                            self.err(bi, at, format!("{op:?} on a vector of {num:?}"));
                        }
                    }
                    Rvalue::Fma(num, a, b, c) => {
                        // On floats only, scalar or vector: it cannot fail.
                        let want = match dst.ty {
                            MTy::Vec(lane, _) => {
                                self.expect(bi, at, "a lane", lane.mty(), num.mty());
                                dst.ty
                            }
                            _ => num.mty(),
                        };
                        for (what, o) in [("the first operand", a), ("the second operand", b), ("the addend", c)] {
                            let t = self.op_ty(bi, at, o);
                            self.expect(bi, at, what, t, want);
                        }
                        self.expect(bi, at, "the result", dst.ty, want);
                        if !matches!(num, Num::Float { .. }) {
                            self.err(bi, at, format!("fma on {num:?}"));
                        }
                    }
                    Rvalue::Select(num, c, a, b) => {
                        let (want, cond) = match dst.ty {
                            MTy::Vec(lane, n) => {
                                self.expect(bi, at, "a lane", lane.mty(), num.mty());
                                (dst.ty, MTy::Vec(crate::Lane::I8, n))
                            }
                            _ => (num.mty(), MTy::I8),
                        };
                        for (what, o, want) in
                            [("the condition", c, cond), ("the first choice", a, want), ("the second choice", b, want)]
                        {
                            let t = self.op_ty(bi, at, o);
                            self.expect(bi, at, what, t, want);
                        }
                        self.expect(bi, at, "the result", dst.ty, want);
                    }
                    Rvalue::Splat(o) => {
                        let t = self.op_ty(bi, at, o);
                        match dst.ty {
                            MTy::Vec(lane, _) => self.expect(bi, at, "the lane", t, lane.mty()),
                            _ => self.err(bi, at, format!("splats into {dst}, which is not a vector")),
                        }
                    }
                    Rvalue::Bin(op, num, a, b, _) => {
                        let (ta, tb) = (self.op_ty(bi, at, a), self.op_ty(bi, at, b));
                        self.expect(bi, at, "the left operand", ta, num.mty());
                        self.expect(bi, at, "the right operand", tb, num.mty());
                        let want = if op.is_comparison() { MTy::I8 } else { num.mty() };
                        self.expect(bi, at, "the result", dst.ty, want);
                        if matches!(num, Num::Float { .. })
                            && matches!(op, BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr)
                        {
                            self.err(bi, at, format!("{op:?} on floats"));
                        }
                    }
                    Rvalue::Offset(a, b, _) => {
                        let (ta, tb) = (self.op_ty(bi, at, a), self.op_ty(bi, at, b));
                        self.expect(bi, at, "the base", ta, MTy::Ptr);
                        self.expect(bi, at, "the index", tb, MTy::Ptr);
                        self.expect(bi, at, "the result", dst.ty, MTy::Ptr);
                    }
                    Rvalue::Un(_, num, a, _) => {
                        let t = self.op_ty(bi, at, a);
                        self.expect(bi, at, "the operand", t, num.mty());
                        self.expect(bi, at, "the result", dst.ty, num.mty());
                    }
                    Rvalue::Cast { from, to, value, .. } => {
                        let t = self.op_ty(bi, at, value);
                        self.expect(bi, at, "the converted value", t, from.mty());
                        self.expect(bi, at, "the result", dst.ty, to.mty());
                    }
                }
            }
            Stmt::Copy { dst, src } => {
                self.place(bi, at, dst);
                self.place(bi, at, src);
                if !dst.ty.is_agg() || dst.ty != src.ty {
                    self.err(bi, at, format!("copies {src} to {dst}: not one aggregate type"));
                }
            }
            Stmt::Call { dest, callee, args } => {
                let tys: Vec<MTy> = args.iter().map(|a| self.op_ty(bi, at, a)).collect();
                if let Some(d) = dest {
                    self.place(bi, at, d);
                }
                match callee {
                    Callee::Func(id) => {
                        let Some(c) = self.program.functions.get(id.0 as usize) else {
                            self.err(bi, at, format!("calls f{}, which does not exist", id.0));
                            return;
                        };
                        if c.abi != Abi::Dovy {
                            self.err(bi, at, format!("calls `{}`, which only the runtime calls", c.name));
                        }
                        if c.params.len() != args.len() {
                            self.err(
                                bi,
                                at,
                                format!(
                                    "passes {} arguments to `{}`, which takes {}",
                                    args.len(),
                                    c.name,
                                    c.params.len()
                                ),
                            );
                            return;
                        }
                        for (i, (p, a)) in c.params.iter().zip(args).enumerate() {
                            match c.locals[p.0 as usize] {
                                MTy::Agg(_) => {
                                    if !matches!(a, Operand::Addr(_)) {
                                        self.err(
                                            bi,
                                            at,
                                            format!("passes argument {i} of `{}` by value, not by address", c.name),
                                        );
                                    }
                                }
                                t => self.expect(bi, at, &format!("argument {i} of `{}`", c.name), tys[i], t),
                            }
                        }
                        match (dest, c.ret) {
                            (Some(d), Some(r)) => self.expect(bi, at, "the destination", d.ty, r),
                            (Some(_), None) => {
                                self.err(bi, at, format!("takes a result from `{}`, which has none", c.name))
                            }
                            (None, _) => {}
                        }
                    }
                    Callee::Runtime(rt) => {
                        let (ps, r) = rt.signature();
                        if ps.len() != args.len() {
                            self.err(
                                bi,
                                at,
                                format!("passes {} arguments to {}, which takes {}", args.len(), rt.symbol(), ps.len()),
                            );
                            return;
                        }
                        for (i, p) in ps.iter().enumerate() {
                            self.expect(bi, at, &format!("argument {i} of {}", rt.symbol()), tys[i], *p);
                        }
                        match (dest, r) {
                            (Some(d), Some(r)) => self.expect(bi, at, "the destination", d.ty, r),
                            (Some(_), None) => {
                                self.err(bi, at, format!("takes a result from {}, which has none", rt.symbol()))
                            }
                            (None, _) => {}
                        }
                    }
                    Callee::Indirect(p) | Callee::IndirectC(p) => {
                        self.place(bi, at, p);
                        if p.ty != MTy::Ptr {
                            self.err(bi, at, format!("calls through {p}, which is not a pointer"));
                        }
                    }
                    Callee::Foreign(id) | Callee::ForeignPtr(id, _) => {
                        if let Callee::ForeignPtr(_, p) = callee {
                            self.place(bi, at, p);
                        }
                        let c = &self.program.foreigns[id.0 as usize];
                        if c.params.len() != args.len() {
                            self.err(bi, at, format!("passes {} arguments to `{}`", args.len(), c.symbol));
                            return;
                        }
                        for (i, ((p, _), a)) in c.params.iter().zip(args).enumerate() {
                            // A `@Layout(C)` value goes by address, as to Dovy.
                            if p.is_agg() {
                                if !matches!(a, Operand::Addr(_)) {
                                    let what =
                                        format!("passes argument {i} of `{}` by value, not by address", c.symbol);
                                    self.err(bi, at, what);
                                }
                                continue;
                            }
                            self.expect(bi, at, &format!("argument {i} of `{}`", c.symbol), tys[i], *p);
                        }
                        if let (Some(d), Some((r, _))) = (dest, c.ret) {
                            self.expect(bi, at, "the destination", d.ty, r);
                        }
                    }
                }
            }
        }
    }

    fn term(&mut self, bi: usize, b: &Block) {
        match &b.term {
            Terminator::Goto(t) => self.target(bi, None, *t),
            Terminator::Branch { cond, then, els } => {
                let t = self.op_ty(bi, None, cond);
                self.expect(bi, None, "the condition", t, MTy::I8);
                self.target(bi, None, *then);
                self.target(bi, None, *els);
            }
            Terminator::Return => {}
            Terminator::Fail { message, .. } => {
                let t = self.op_ty(bi, None, message);
                self.expect(bi, None, "the message", t, MTy::Ptr);
            }
            Terminator::Trap { .. } | Terminator::Unreachable => {}
        }
    }
}

// --------------------------------------------------------- the ownership proof

type Sym = u32;

/// Memory the function can name: one of its locals, or the block a
/// pointer symbol points into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Region {
    Local(u32),
    Obj(Sym),
}

/// A symbolic scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Av {
    Int(i64),
    Sym(Sym),
    /// `a == k` (or `a != k`): a comparison a branch can learn from.
    Cmp {
        a: Sym,
        k: i64,
        eq: bool,
    },
    /// The address of memory the function knows: a local, or inside a block.
    Ptr(Region, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Origin {
    /// Constant data, a function or a method table: never counted.
    Static,
    /// Read from a parameter: borrowed from the caller.
    Param,
    /// Read from a block: the block holds a reference to it.
    Heap,
    /// Made by a call, an allocation or a runtime function: owned.
    Owned,
    /// Read from memory nothing wrote.
    Uninit,
    /// Computed: an integer, or a pointer into memory.
    Plain,
    /// A number read from a block: a tag or a flag the code may test.
    Data,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Info {
    origin: Origin,
    /// Where it was made: block and statement.
    born: (u32, u32),
    /// Strong references the frame owns.
    strong: i32,
    /// Weak references the frame owns.
    weak: i32,
    /// The reference a block holds (for `Heap`), which a release may take:
    /// a drop releasing the fields of its block, an assignment releasing a
    /// field's old value.
    held: i32,
    held_weak: i32,
    /// The frame gave a reference to the heap: the block outlives the
    /// frame's own references.
    stored: bool,
    /// The frame released its last reference to a block it made.
    dropped: bool,
    /// References of `held` that were read from a block whose memory was
    /// then overwritten: they were moved out, to the frame.
    detached: i32,
    /// An allocation whose memory nothing wrote yet.
    fresh: bool,
    /// The conditions for the owned references to exist.
    guard: Vec<(Av, Cond)>,
    /// Other conditions, any of which also makes them exist: the variants
    /// of an enum whose references share an offset under guards that do
    /// not merge into one (`Result<String?, E>`: `Ok` with its flag set,
    /// or `Err`).
    alts: Vec<Vec<(Av, Cond)>>,
    /// Known to be a counted reference, by the type of where it was read.
    counted: bool,
    /// Object locks the frame holds on it.
    locks: i32,
    /// The tag of an enum of so many variants, whose number is below it.
    variants: Option<i64>,
}

impl Info {
    fn new(origin: Origin, born: (u32, u32)) -> Info {
        Info {
            origin,
            born,
            strong: 0,
            weak: 0,
            held: i32::from(origin == Origin::Heap),
            held_weak: i32::from(origin == Origin::Heap),
            stored: false,
            dropped: false,
            detached: 0,
            fresh: false,
            guard: Vec::new(),
            alts: Vec::new(),
            counted: false,
            locks: 0,
            variants: None,
        }
    }
}

/// A condition on an integer: one of these values (enum tags, of the
/// variants that hold a reference at one offset), or not zero (a flag).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Cond {
    In(Vec<i64>),
    NonZero,
}

impl From<GuardTest> for Cond {
    fn from(t: GuardTest) -> Cond {
        match t {
            GuardTest::Eq(k) => Cond::In(vec![k]),
            GuardTest::NonZero => Cond::NonZero,
        }
    }
}

/// The guard of two variants' references at one place, either holding,
/// when one guard says exactly that.
fn either(a: &[(Av, Cond)], b: &[(Av, Cond)]) -> Option<Vec<(Av, Cond)>> {
    if a.is_empty() || b.is_empty() {
        return Some(Vec::new());
    }
    if a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0) {
        let n = a.len();
        let same = n == 0 || a[..n - 1] == b[..n - 1];
        if same
            && n > 0
            && let (Cond::In(x), Cond::In(y)) = (&a[n - 1].1, &b[n - 1].1)
        {
            let mut ks = x.clone();
            ks.extend(y.iter().filter(|k| !x.contains(k)));
            ks.sort();
            let mut out = a[..n - 1].to_vec();
            out.push((a[n - 1].0, Cond::In(ks)));
            return Some(out);
        }
    }
    if a == b { Some(a.to_vec()) } else { None }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Fact {
    eq: Option<i64>,
    ne: BTreeSet<i64>,
}

#[derive(Debug, Clone, Default)]
struct State {
    /// Per region, offset and type: one place can hold several views
    /// (the variants of an enum, laid out at the same offsets).
    mem: BTreeMap<(Region, u32, MTy), Av>,
    syms: BTreeMap<Sym, Info>,
    facts: BTreeMap<Sym, Fact>,
    next: Sym,
}

/// What a guard is known to be on a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Truth {
    True,
    False,
    Unknown,
}

/// The canonical form of a state, for finding states already explored.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Canon {
    mem: Vec<(Region, u32, MTy, Av)>,
    syms: Vec<Info>,
    facts: Vec<(u32, Fact)>,
}

impl Canon {
    /// 128 bits that stand for the state among those explored, which
    /// would take gigabytes themselves.
    fn digest(&self) -> u128 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let half = |salt: u8| {
            let mut h = DefaultHasher::new();
            salt.hash(&mut h);
            self.hash(&mut h);
            h.finish() as u128
        };
        half(0) << 64 | half(1)
    }
}

/// How many states one function may explore before the proof gives up.
const STATE_LIMIT: usize = 200_000;
/// How much state one function may keep, summed over the states it
/// explored (memory cells, symbols and facts of each), before the proof
/// gives up: a function with large states stops long before
/// `STATE_LIMIT`, instead of holding gigabytes of them.
const WEIGHT_LIMIT: usize = 3_000_000;
/// A count the frame owns beyond this grows with each iteration of a loop.
const COUNT_LIMIT: i32 = 32;
/// The frame owning more distinct references than this makes them in a loop.
const OWNED_LIMIT: usize = 512;
/// References blocks hold to one value, counted up to this.
const HELD_LIMIT: i32 = 3;

struct Prover<'a> {
    program: &'a Program,
    func: &'a Function,
    pass: &'a str,
    explored: usize,
    /// The sizes of the states explored, summed (`WEIGHT_LIMIT`).
    weight: usize,
    params: HashSet<u32>,
    /// Per block, the locals read on some path from its start before
    /// being overwritten: what the state must remember there.
    live_in: Vec<HashSet<u32>>,
    /// Blocks from which every path ends in `unreachable`.
    doomed: Vec<bool>,
    /// Per block and statement, the locals the block never mentions again
    /// and does not pass on: the state forgets them after the statement,
    /// so a long block keeps a small state.
    dead_after: Vec<Vec<Vec<u32>>>,
    /// How many references the frame may own at once before the proof
    /// calls it unbounded growth: `OWNED_LIMIT`, plus what the function's
    /// own locals can hold, so a long function is not a loop.
    owned_limit: usize,
}

type Res<T> = Result<T, Box<VerifyError>>;

/// Where the walk is: for error messages.
#[derive(Clone)]
struct Pos {
    block: u32,
    stmt: Option<usize>,
    path: Vec<u32>,
}

impl<'a> Prover<'a> {
    fn new(program: &'a Program, func: &'a Function, pass: &'a str) -> Prover<'a> {
        let live_in = liveness(program, func);
        let dead_after = dead_after(func, &live_in);
        let params = func.params.iter().map(|p| p.0).collect();
        let slots: usize = func
            .locals
            .iter()
            .map(|t| match t {
                MTy::Agg(l) => program.layout(*l).refs.len(),
                MTy::Ptr => 1,
                _ => 0,
            })
            .sum();
        let owned_limit = OWNED_LIMIT + slots;
        let doomed = doomed(func);
        Prover { program, func, pass, explored: 0, weight: 0, params, live_in, doomed, dead_after, owned_limit }
    }

    fn fail<T>(&self, pos: &Pos, message: String) -> Res<T> {
        Err(Box::new(VerifyError {
            pass: self.pass.into(),
            func: self.func.name.clone(),
            block: pos.block,
            stmt: pos.stmt,
            path: pos.path.clone(),
            message,
        }))
    }

    /// Explore every path. `Ok(false)` when the state limit stopped it.
    fn run(&mut self) -> Res<bool> {
        let mut seen: HashSet<(u32, u128)> = HashSet::new();
        let mut start = State::default();
        for l in &self.func.given {
            self.make_owned(&mut start, Region::Local(l.0), 0, &self.given_refs(self.func, *l), (0, 0));
        }
        let mut work: Vec<(u32, State, Vec<u32>)> = vec![(0, start, Vec::new())];
        while let Some((b, mut st, mut path)) = work.pop() {
            // A path into a block lowering marked as never reached (the
            // arm after an exhaustive `match`) ends there.
            let blk = &self.func.blocks[b as usize];
            if blk.stmts.is_empty() && blk.term == Terminator::Unreachable {
                continue;
            }
            // So does a path into a block from which every path ends in
            // `unreachable`, such as an arm that binds a `Never` value.
            if self.doomed[b as usize] {
                continue;
            }
            // What dead locals hold can never be released: a reference
            // they own is lost, which `holders` reports.
            let live = &self.live_in[b as usize];
            st.mem.retain(|(r, _, _), _| match r {
                Region::Local(l) => live.contains(l) || Some(*l) == self.func.ret_local.map(|x| x.0),
                Region::Obj(_) => true,
            });
            let pos = Pos { block: b, stmt: Some(0), path: path.clone() };
            self.holders(&st, &pos)?;
            self.gc(&mut st);
            let key = (b, self.canon(&st).digest());
            if !seen.insert(key) {
                continue;
            }
            self.explored += 1;
            // Every so many states, one is shown.
            let every = std::env::var("DOVY_VERIFY_TRACE").ok().map(|n| n.parse().unwrap_or(2000).max(2));
            if every.is_some_and(|n: usize| self.explored.is_multiple_of(n)) {
                let c = self.canon(&st);
                let mem: Vec<String> = c.mem.iter().map(|(r, o, t, v)| format!("{r:?}+{o}:{t:?}={v:?}")).collect();
                let syms: Vec<String> = c
                    .syms
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        format!("s{i}:{:?} s{} w{} h{} g{:?}", x.origin, x.strong, x.weak, x.held, (&x.guard, &x.alts))
                    })
                    .collect();
                eprintln!(
                    "verify trace `{}`: {} states, at b{b}\n  {}\n  {}\n  {:?}",
                    self.func.name,
                    self.explored,
                    mem.join(" "),
                    syms.join(" | "),
                    c.facts
                );
            }
            self.weight += st.mem.len() + st.syms.len() + st.facts.len();
            if self.explored > STATE_LIMIT || self.weight > WEIGHT_LIMIT {
                return Ok(false);
            }
            path.push(b);
            if path.len() > 48 {
                path.remove(0);
            }
            for (next, st) in self.block(b, st, &path)? {
                work.push((next, st, path.clone()));
            }
        }
        Ok(true)
    }

    // ---------------------------------------------------------- symbols

    fn new_sym(&self, st: &mut State, origin: Origin, born: (u32, u32)) -> Sym {
        let s = st.next;
        st.next += 1;
        st.syms.insert(s, Info::new(origin, born));
        s
    }

    fn info<'s>(&self, st: &'s mut State, s: Sym) -> &'s mut Info {
        st.syms.entry(s).or_insert_with(|| Info::new(Origin::Plain, (0, 0)))
    }

    fn describe(&self, st: &State, s: Sym) -> String {
        let Some(i) = st.syms.get(&s) else { return "a value".into() };
        let (b, n) = i.born;
        let what = match i.origin {
            Origin::Static => "a constant",
            Origin::Param => "a value borrowed from a parameter",
            Origin::Heap => "a value read from a block",
            Origin::Owned => "a reference made",
            Origin::Uninit => "memory nothing wrote",
            Origin::Plain => "a computed value",
            Origin::Data => "a number read from a block",
        };
        if i.origin == Origin::Param { what.into() } else { format!("{what} at b{b}[{n}]") }
    }

    // ------------------------------------------------------------ memory

    fn size(&self, ty: MTy) -> u32 {
        self.program.size_of(ty)
    }

    /// Forget what memory held in `[off, off + size)` of a region.
    fn clobber(&self, st: &mut State, r: Region, off: u32, size: u32) {
        let lo = (r, off.saturating_sub(8), MTy::I8);
        let hi = (r, off + size, MTy::I8);
        let hit: Vec<(Region, u32, MTy)> = st
            .mem
            .range(lo..hi)
            .filter(|((_, o, t), _)| *o + self.size(*t) > off && *o < off + size)
            .map(|(k, _)| *k)
            .collect();
        for k in hit {
            st.mem.remove(&k);
        }
    }

    fn write(&self, st: &mut State, r: Region, off: u32, ty: MTy, v: Av) {
        self.clobber(st, r, off, self.size(ty));
        st.mem.insert((r, off, ty), v);
    }

    /// Write one view of memory, keeping the other views of it: a variant
    /// of an enum written by a call, alongside the others.
    fn write_view(&self, st: &mut State, r: Region, off: u32, ty: MTy, v: Av) {
        st.mem.insert((r, off, ty), v);
    }

    fn get(&self, st: &State, r: Region, off: u32, ty: MTy) -> Option<Av> {
        let word = if self.program.ptr_bytes == 8 { MTy::I64 } else { MTy::I32 };
        let alt = match ty {
            MTy::Ptr => Some(word),
            t if t == word => Some(MTy::Ptr),
            _ => None,
        };
        st.mem.get(&(r, off, ty)).or_else(|| alt.and_then(|a| st.mem.get(&(r, off, a)))).copied()
    }

    /// The value at a scalar place, made on first read.
    fn read(&self, st: &mut State, r: Region, off: u32, ty: MTy, born: (u32, u32)) -> Av {
        if let Some(v) = self.get(st, r, off, ty) {
            return v;
        }
        let origin = match r {
            Region::Local(l) if self.params.contains(&l) => Origin::Param,
            Region::Local(_) => Origin::Uninit,
            Region::Obj(b) if st.syms.get(&b).is_some_and(|i| i.fresh) => Origin::Uninit,
            Region::Obj(_) if ty != MTy::Ptr => Origin::Data,
            Region::Obj(_) => Origin::Heap,
        };
        let s = self.new_sym(st, origin, born);
        if let Region::Local(l) = r
            && off == 0
            && self.func.local_refs.contains_key(&crate::LocalId(l))
        {
            self.info(st, s).counted = true;
        }
        self.write_view(st, r, off, ty, Av::Sym(s));
        if origin == Origin::Param
            && let Region::Local(l) = r
        {
            self.guard_param(st, s, l, off, born);
        }
        Av::Sym(s)
    }

    /// The conditions for a word of an enum parameter to be a reference:
    /// the tags of the variants that hold one there. In the other variants
    /// the same bytes are plain data (an `Int` field), which a function may
    /// store anywhere without retaining it.
    fn guard_param(&self, st: &mut State, s: Sym, l: u32, off: u32, born: (u32, u32)) {
        let MTy::Agg(layout) = self.func.locals[l as usize] else { return };
        let slots: Vec<&RefSlot> = self.layout_refs(layout).iter().filter(|r| r.offset == off).collect();
        if slots.is_empty() || slots.iter().any(|r| r.guards.is_empty()) {
            return;
        }
        let mut guard: Option<Vec<(Av, Cond)>> = None;
        let mut alts: Vec<Vec<(Av, Cond)>> = Vec::new();
        for slot in slots {
            let g: Vec<(Av, Cond)> = slot
                .guards
                .iter()
                .map(|g| (self.read(st, Region::Local(l), g.offset, g.ty, born), g.test.into()))
                .collect();
            guard = Some(match guard {
                None => g,
                Some(prev) => match either(&prev, &g) {
                    Some(merged) => merged,
                    None => {
                        if !alts.contains(&g) {
                            alts.push(g);
                        }
                        prev
                    }
                },
            });
        }
        let guard = guard.unwrap_or_default();
        if guard.is_empty() {
            return;
        }
        let i = self.info(st, s);
        i.guard = guard;
        i.alts = alts;
    }

    fn resolve(&self, st: &mut State, p: &Place, pos: &Pos, born: (u32, u32)) -> Res<(Region, u32)> {
        match p.base {
            Base::Local(l) => Ok((Region::Local(l.0), p.offset)),
            Base::Deref(l) => match self.read(st, Region::Local(l.0), 0, MTy::Ptr, born) {
                Av::Sym(s) => {
                    self.use_check(st, s, pos)?;
                    Ok((Region::Obj(s), p.offset))
                }
                Av::Ptr(r, o) => Ok((r, o + p.offset)),
                _ => {
                    // A null or computed address: memory the proof does not follow.
                    let s = self.new_sym(st, Origin::Plain, born);
                    Ok((Region::Obj(s), p.offset))
                }
            },
        }
    }

    fn operand(&self, st: &mut State, o: &Operand, pos: &Pos, born: (u32, u32)) -> Res<Av> {
        Ok(match o {
            Operand::Copy(p) => {
                let (r, off) = self.resolve(st, p, pos, born)?;
                self.read(st, r, off, p.ty, born)
            }
            Operand::Addr(p) => {
                let (r, off) = self.resolve(st, p, pos, born)?;
                Av::Ptr(r, off)
            }
            Operand::Const(Const::Int(v, _)) => Av::Int(*v),
            Operand::Const(Const::F32(_) | Const::F64(_)) => Av::Sym(self.new_sym(st, Origin::Plain, born)),
            Operand::Const(_) => Av::Sym(self.new_sym(st, Origin::Static, born)),
        })
    }

    /// The counted references of a layout at a place: materialized, so
    /// that a copy carries the same symbols.
    fn layout_refs(&self, l: LayoutId) -> &'a [RefSlot] {
        &self.program.layout(l).refs
    }

    fn materialize(&self, st: &mut State, r: Region, off: u32, refs: &[RefSlot], born: (u32, u32)) {
        for slot in refs {
            // What another variant has at the offset is no reference.
            let mut other = false;
            for g in &slot.guards {
                let v = self.read(st, r, off + g.offset, g.ty, born);
                other |= self.truth(st, v, &g.test.into()) == Truth::False;
            }
            if let Av::Sym(s) = self.read(st, r, off + slot.offset, MTy::Ptr, born)
                && !other
            {
                self.info(st, s).counted = true;
            }
        }
    }

    /// Copy `size` bytes of memory: the copy holds the same symbols.
    fn copy_mem(&self, st: &mut State, dst: (Region, u32), src: (Region, u32), size: u32) {
        let entries: Vec<(u32, MTy, Av)> = st
            .mem
            .range((src.0, src.1, MTy::I8)..(src.0, src.1 + size, MTy::I8))
            .map(|((_, o, t), v)| (*o - src.1, *t, *v))
            .collect();
        self.clobber(st, dst.0, dst.1, size);
        for (o, t, v) in entries {
            st.mem.insert((dst.0, dst.1 + o, t), v);
        }
    }

    // ------------------------------------------------------------- facts

    fn truth(&self, st: &State, v: Av, test: &Cond) -> Truth {
        let holds = |x: i64| match test {
            Cond::In(ks) => ks.contains(&x),
            Cond::NonZero => x != 0,
        };
        match v {
            Av::Int(x) => {
                if holds(x) {
                    Truth::True
                } else {
                    Truth::False
                }
            }
            Av::Sym(s) => match st.facts.get(&s) {
                Some(Fact { eq: Some(x), .. }) => {
                    if holds(*x) {
                        Truth::True
                    } else {
                        Truth::False
                    }
                }
                Some(f) => match test {
                    Cond::In(ks) if ks.iter().all(|k| f.ne.contains(k)) => Truth::False,
                    Cond::NonZero if f.ne.contains(&0) => Truth::True,
                    _ => Truth::Unknown,
                },
                None => Truth::Unknown,
            },
            Av::Ptr(..) => Truth::Unknown,
            Av::Cmp { .. } => Truth::Unknown,
        }
    }

    /// Whether a symbol's owned references are known not to exist on this
    /// path: a guard is false, or it is null.
    fn void(&self, st: &State, s: Sym) -> bool {
        if st.facts.get(&s).is_some_and(|f| f.eq == Some(0)) {
            return true;
        }
        let fails = |g: &[(Av, Cond)]| g.iter().any(|(v, t)| self.truth(st, *v, t) == Truth::False);
        st.syms.get(&s).is_some_and(|i| fails(&i.guard) && i.alts.iter().all(|g| fails(g)))
    }

    /// Learn `s == k` or `s != k`; false if the path is impossible.
    fn learn(&self, st: &mut State, s: Sym, k: i64, eq: bool) -> bool {
        let f = st.facts.entry(s).or_default();
        if eq {
            if f.eq.is_some_and(|x| x != k) || f.ne.contains(&k) {
                return false;
            }
            f.eq = Some(k);
            f.ne.clear();
        } else {
            if f.eq == Some(k) {
                return false;
            }
            if f.eq.is_none() {
                f.ne.insert(k);
            }
            // Every variant refused: no value takes this path.
            if let Some(n) = st.syms.get(&s).and_then(|i| i.variants) {
                return f.eq.is_some() || !(0..n).all(|v| f.ne.contains(&v));
            }
        }
        true
    }

    /// How many variants the enum has whose tag is read from a local.
    fn tag_of(&self, o: &Operand) -> Option<i64> {
        let Operand::Copy(Place { base: Base::Local(l), offset: 0, ty }) = o else { return None };
        let MTy::Agg(layout) = self.func.locals[l.0 as usize] else { return None };
        let layout = self.program.layout(layout);
        let tag = layout.fields.first().is_some_and(|f| f.offset == 0);
        (tag && !ty.is_agg() && !layout.refs.is_empty() && !layout.variants.is_empty())
            .then_some(layout.variants.len() as i64)
    }

    // ------------------------------------------------------------ counts

    fn use_check(&self, st: &State, s: Sym, pos: &Pos) -> Res<()> {
        if let Some(i) = st.syms.get(&s)
            && i.dropped
            && !self.void(st, s)
        {
            return self.fail(pos, format!("uses {} after its last reference was released", self.describe(st, s)));
        }
        Ok(())
    }

    /// A pointer into a block (a boxed value's data) counts the block.
    fn block_of(v: Av) -> Av {
        match v {
            Av::Ptr(Region::Obj(s), _) => Av::Sym(s),
            v => v,
        }
    }

    /// Whether `v` is null for sure.
    fn null(st: &State, v: Av) -> bool {
        match v {
            Av::Int(n) => n == 0,
            Av::Sym(s) => st.facts.get(&s).is_some_and(|f| f.eq == Some(0)),
            _ => false,
        }
    }

    fn retain(&self, st: &mut State, v: Av, weak: bool, pos: &Pos) -> Res<()> {
        let Av::Sym(s) = Self::block_of(v) else { return Ok(()) };
        self.use_check(st, s, pos)?;
        let abi = self.func.abi;
        let i = self.info(st, s);
        // Glue the runtime calls retains for a block it copied (see `exit`).
        if i.origin == Origin::Static || (i.origin == Origin::Heap && abi == Abi::C) {
            return Ok(());
        }
        if weak {
            i.weak += 1;
        } else {
            i.strong += 1;
        }
        if i.strong.max(i.weak) > COUNT_LIMIT {
            return self
                .fail(pos, format!("retains {} without bound (a loop that never releases)", self.describe(st, s)));
        }
        Ok(())
    }

    fn release(&self, st: &mut State, v: Av, weak: bool, pos: &Pos) -> Res<()> {
        let s = match Self::block_of(v) {
            Av::Int(0) => return Ok(()),
            Av::Sym(s) => s,
            Av::Int(_) | Av::Cmp { .. } | Av::Ptr(..) => {
                return self.fail(pos, "releases something that is not a reference".into());
            }
        };
        if self.void(st, s) {
            return Ok(());
        }
        self.use_check(st, s, pos)?;
        let what = self.describe(st, s);
        let i = self.info(st, s);
        if i.origin == Origin::Static {
            return Ok(());
        }
        let (own, held) = if weak { (&mut i.weak, &mut i.held_weak) } else { (&mut i.strong, &mut i.held) };
        if *own > 0 {
            *own -= 1;
        } else if *held > 0 {
            *held -= 1;
            if !weak {
                i.detached = i.detached.min(i.held);
            }
        } else {
            let kind = if weak { "weak reference" } else { "reference" };
            return self.fail(
                pos,
                format!(
                    "releases a {kind} to {what} that the function does not own (released twice, or never retained)"
                ),
            );
        }
        if i.origin == Origin::Owned && i.strong == 0 && i.held == 0 && !i.stored && !weak {
            i.dropped = true;
        }
        Ok(())
    }

    /// Give one owned reference away: to the heap, to the caller.
    fn give(&self, st: &mut State, v: Av, kind: RcKind, to_heap: bool, pos: &Pos) -> Res<()> {
        let s = match Self::block_of(v) {
            Av::Int(0) => return Ok(()),
            Av::Sym(s) => s,
            _ => return Ok(()),
        };
        if self.void(st, s) {
            return Ok(());
        }
        self.use_check(st, s, pos)?;
        let what = self.describe(st, s);
        let i = self.info(st, s);
        match i.origin {
            Origin::Static | Origin::Plain | Origin::Data | Origin::Uninit => return Ok(()),
            _ => {}
        }
        let weak = kind == RcKind::Weak || (to_heap && i.weak > 0);
        let own = if weak { &mut i.weak } else { &mut i.strong };
        if *own > 0 {
            *own -= 1;
            if to_heap {
                // The block holds it now: a later read of the field sees
                // it, and an assignment can move it out again.
                i.stored = true;
                // Saturated: blocks the proof stopped following still hold
                // theirs, and a loop must not grow the state.
                if weak {
                    i.held_weak = (i.held_weak + 1).min(HELD_LIMIT);
                } else {
                    i.held = (i.held + 1).min(HELD_LIMIT);
                }
            }
            return Ok(());
        }
        if to_heap && i.origin == Origin::Heap {
            // Moved from one block to another, as lists shift elements.
            return Ok(());
        }
        if i.detached > 0 && i.held > 0 {
            // Moved out of a field the function then overwrote: into another
            // block, which holds it from now on, or to the caller.
            i.detached -= 1;
            if !to_heap {
                i.held -= 1;
            }
            return Ok(());
        }
        if to_heap && (i.origin != Origin::Param || !i.counted) {
            return Ok(());
        }
        let to = if to_heap { "stores into a block" } else { "returns" };
        self.fail(pos, format!("{to} {what} without a reference of its own (it must be retained first)"))
    }

    /// Memory of a block is overwritten: a reference it held that the
    /// frame read before, and did not release, now belongs to the frame
    /// (the old value of a field, moved out by an assignment).
    fn unhold(&self, st: &mut State, r: Region, off: u32, size: u32) {
        let old: Vec<Av> = st
            .mem
            .range((r, off.saturating_sub(8), MTy::I8)..(r, off + size, MTy::I8))
            .filter(|((_, o, t), _)| *o + self.size(*t) > off && *o < off + size)
            .map(|(_, v)| *v)
            .collect();
        for v in old {
            if let Av::Sym(s) = v
                && let Some(i) = st.syms.get_mut(&s)
                && i.held > 0
            {
                i.detached = (i.detached + 1).min(i.held);
            }
        }
    }

    /// Owned references made by a call, at memory it wrote.
    fn make_owned(&self, st: &mut State, r: Region, off: u32, refs: &[RefSlot], born: (u32, u32)) {
        for slot in refs {
            let guard: Vec<(Av, Cond)> =
                slot.guards.iter().map(|g| (self.read(st, r, off + g.offset, g.ty, born), g.test.into())).collect();
            if guard.iter().any(|(v, t)| self.truth(st, *v, t) == Truth::False) {
                continue;
            }
            let heap = matches!(r, Region::Obj(_));
            // Two variants with a reference at the same offset: one value,
            // owed when either variant is stored.
            if let Some(Av::Sym(prev)) = st.mem.get(&(r, off + slot.offset, MTy::Ptr)).copied()
                && st.syms.get(&prev).is_some_and(|i| i.born == born && i.origin != Origin::Uninit)
            {
                let info = self.info(st, prev);
                match either(&info.guard, &guard) {
                    Some(merged) => info.guard = merged,
                    None => {
                        if !info.alts.contains(&guard) {
                            info.alts.push(guard);
                        }
                    }
                }
                if info.guard.is_empty() {
                    info.alts.clear();
                }
                continue;
            }
            let s = self.new_sym(st, if heap { Origin::Heap } else { Origin::Owned }, born);
            let i = self.info(st, s);
            if !heap {
                if slot.kind == RcKind::Weak {
                    i.weak = 1;
                } else {
                    i.strong = 1;
                }
            }
            i.guard = guard;
            self.write_view(st, r, off + slot.offset, MTy::Ptr, Av::Sym(s));
        }
    }

    /// Give away the references memory owns.
    fn give_refs(
        &self,
        st: &mut State,
        r: Region,
        off: u32,
        refs: &[RefSlot],
        to_heap: bool,
        pos: &Pos,
        born: (u32, u32),
    ) -> Res<()> {
        // Two variants with a reference at the same offset hold one value
        // (see `make_owned`): it is given once, whichever variant is live.
        let mut given: Vec<u32> = Vec::new();
        for slot in refs {
            let mut skip = false;
            for g in &slot.guards {
                let v = self.read(st, r, off + g.offset, g.ty, born);
                if self.truth(st, v, &g.test.into()) == Truth::False {
                    skip = true;
                }
            }
            if skip || (!slot.guards.is_empty() && given.contains(&slot.offset)) {
                continue;
            }
            given.push(slot.offset);
            let v = self.read(st, r, off + slot.offset, MTy::Ptr, born);
            // Out of a block the frame may own none: the block's own
            // reference moves, as lists shift their elements.
            if matches!(r, Region::Obj(_))
                && let Av::Sym(s) = Self::block_of(v)
                && st.syms.get(&s).is_none_or(|i| i.strong == 0 && i.weak == 0)
            {
                continue;
            }
            self.give(st, v, slot.kind, to_heap, pos)?;
        }
        Ok(())
    }

    /// A callee replaced what memory of the frame owned (a `mut fun` on a
    /// value, a list made unique): it released the old references and the
    /// memory owns new ones.
    fn replace_owned(
        &self,
        st: &mut State,
        r: Region,
        off: u32,
        refs: &[RefSlot],
        size: u32,
        pos: &Pos,
        born: (u32, u32),
    ) -> Res<()> {
        if matches!(r, Region::Obj(_)) {
            self.clobber(st, r, off, size);
            return Ok(());
        }
        for slot in refs {
            let mut skip = false;
            for g in &slot.guards {
                let v = self.read(st, r, off + g.offset, g.ty, born);
                skip |= self.truth(st, v, &g.test.into()) == Truth::False;
            }
            if skip {
                continue;
            }
            let v = self.read(st, r, off + slot.offset, MTy::Ptr, born);
            if let Av::Sym(s) = v
                && !self.void(st, s)
            {
                let i = self.info(st, s);
                let weak = slot.kind == RcKind::Weak;
                let own = if weak { &mut i.weak } else { &mut i.strong };
                if *own > 0 {
                    *own -= 1;
                } else if i.origin == Origin::Param {
                    let what = self.describe(st, s);
                    return self.fail(pos, format!("lets a callee replace {what}, which the function does not own"));
                }
            }
        }
        self.clobber(st, r, off, size);
        self.make_owned(st, r, off, refs, born);
        Ok(())
    }

    // ------------------------------------------------------------- checks

    /// Every reference the frame owns must be held by one of its locals.
    fn holders(&self, st: &State, pos: &Pos) -> Res<()> {
        // Symbols are numbered densely: a bit per symbol.
        let mut held = vec![false; st.next as usize + 1];
        for v in st.mem.values() {
            if let Av::Sym(s) | Av::Ptr(Region::Obj(s), _) = v
                && let Some(h) = held.get_mut(*s as usize)
            {
                *h = true;
            }
        }
        let mut owned = 0;
        for (s, i) in &st.syms {
            owned += usize::from(i.strong > 0 || i.weak > 0);
            if (i.strong > 0 || i.weak > 0) && !held.get(*s as usize).copied().unwrap_or(false) && !self.void(st, *s) {
                return self.fail(
                    pos,
                    format!("loses {}: nothing holds it any more and it was never released", self.describe(st, *s)),
                );
            }
        }
        if owned > self.owned_limit {
            return self.fail(pos, "owns more and more references (a loop that never releases what it makes)".into());
        }
        Ok(())
    }

    /// Leaving the function: it must own nothing and hold no lock.
    fn exit(&self, st: &State, pos: &Pos, how: &str) -> Res<()> {
        for (s, i) in &st.syms {
            if i.origin == Origin::Static || self.void(st, *s) {
                continue;
            }
            // Glue the runtime calls retains what a block it copies holds:
            // references it gives to memory the proof does not see.
            if i.origin == Origin::Heap && self.func.abi == Abi::C {
                continue;
            }
            if i.strong > 0 || i.weak > 0 {
                return self.fail(
                    pos,
                    format!("{how} still owning {}: it is never released on this path", self.describe(st, *s)),
                );
            }
            if i.locks > 0 {
                return self.fail(pos, format!("{how} still holding the lock of {}", self.describe(st, *s)));
            }
        }
        Ok(())
    }

    /// A failure raised here: to the handler, with the failure owned in
    /// the function's failure local, or out of the function.
    fn raise(&self, st: &State, handler: Option<BlockId>, pos: &Pos, out: &mut Vec<(u32, State)>) -> Res<()> {
        match handler {
            Some(h) => {
                let mut st = st.clone();
                let exn = self.func.exn.expect("checked by the contract");
                let s = self.new_sym(&mut st, Origin::Owned, (pos.block, pos.stmt.unwrap_or(usize::MAX) as u32));
                self.info(&mut st, s).strong = 1;
                self.write(&mut st, Region::Local(exn.0), 0, MTy::Ptr, Av::Sym(s));
                out.push((h.0, st));
                Ok(())
            }
            None => self.exit(st, pos, "a failure leaves the function"),
        }
    }

    // ------------------------------------------------------------- blocks

    fn block(&self, b: u32, mut st: State, path: &[u32]) -> Res<Vec<(u32, State)>> {
        let block = &self.func.blocks[b as usize];
        let mut out = Vec::new();
        let mut pos = Pos { block: b, stmt: None, path: path.to_vec() };
        for (si, s) in block.stmts.iter().enumerate() {
            pos.stmt = Some(si);
            let born = (b, si as u32);
            if may_raise(&s.kind) && !matches!(s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Rethrow), .. }) {
                match &s.kind {
                    Stmt::Call { callee: Callee::Func(id), args, .. }
                        if !self.program.function(*id).given.is_empty() =>
                    {
                        let mut left = st.clone();
                        let mut vals = Vec::new();
                        for a in args {
                            vals.push(self.operand(&mut left, a, &pos, born)?);
                        }
                        self.give_args(&mut left, self.program.function(*id), args, &vals, &pos, born)?;
                        self.raise(&left, s.unwind, &pos, &mut out)?;
                    }
                    _ => self.raise(&st, s.unwind, &pos, &mut out)?,
                }
            }
            if !self.stmt(&mut st, &s.kind, s.unwind, &pos, born, &mut out)? {
                return Ok(out);
            }
            // A call of a function that never returns ends the path: what is
            // held here is let go of as it fails, which was looked at above.
            let last = si + 1 == block.stmts.len() && block.term == Terminator::Unreachable;
            if last && matches!(s.kind, Stmt::Call { callee: Callee::Func(_) | Callee::Indirect(_), .. }) {
                return Ok(out);
            }
            let dead = &self.dead_after[b as usize][si];
            for l in dead {
                let keys: Vec<_> = st
                    .mem
                    .range(
                        (Region::Local(*l), 0, MTy::I8)..=(Region::Local(*l), u32::MAX, MTy::Agg(LayoutId(u32::MAX))),
                    )
                    .map(|(k, _)| *k)
                    .collect();
                for k in keys {
                    st.mem.remove(&k);
                }
            }
            // A reference nothing holds stays lost, so in a long block with
            // a large state checking every few statements finds the same
            // leaks, at the cost of a less precise position.
            let small = st.mem.len() + st.syms.len() < 1024;
            if small || si % 256 == 255 || si + 1 == block.stmts.len() {
                self.holders(&st, &pos)?;
                if !dead.is_empty() || !small {
                    self.forget_syms(&mut st);
                }
            }
        }
        pos.stmt = None;
        let born = (b, block.stmts.len() as u32);
        match &block.term {
            Terminator::Goto(t) => out.push((t.0, st)),
            Terminator::Branch { cond, then, els } => {
                let c = self.operand(&mut st, cond, &pos, born)?;
                match c {
                    Av::Int(x) => out.push((if x != 0 { then.0 } else { els.0 }, st)),
                    Av::Ptr(..) => out.push((then.0, st)),
                    Av::Sym(s) => {
                        let mut yes = st.clone();
                        if self.learn(&mut yes, s, 0, false) {
                            out.push((then.0, yes));
                        }
                        let mut no = st;
                        if self.learn(&mut no, s, 0, true) {
                            out.push((els.0, no));
                        }
                    }
                    Av::Cmp { a, k, eq } => {
                        let mut yes = st.clone();
                        if self.learn(&mut yes, a, k, eq) {
                            out.push((then.0, yes));
                        }
                        let mut no = st;
                        if self.learn(&mut no, a, k, !eq) {
                            out.push((els.0, no));
                        }
                    }
                }
            }
            Terminator::Return => {
                if let Some(r) = self.func.ret_local {
                    let refs = self.func.ret_refs.clone();
                    if let MTy::Agg(_) = self.func.locals[r.0 as usize] {
                        self.materialize(&mut st, Region::Local(r.0), 0, &refs, born);
                    }
                    self.give_refs(&mut st, Region::Local(r.0), 0, &refs, false, &pos, born)?;
                }
                self.exit(&st, &pos, "returns")?;
            }
            Terminator::Fail { message, .. } => {
                self.operand(&mut st, message, &pos, born)?;
                self.raise(&st, block.unwind, &pos, &mut out)?;
            }
            Terminator::Trap { .. } => self.raise(&st, block.unwind, &pos, &mut out)?,
            // Lowering's claim that no path gets here; a path the proof
            // cannot rule out (a `match` whose arms cover every variant)
            // ends here.
            Terminator::Unreachable => {}
        }
        Ok(out)
    }

    /// Whether the statement after `pos` sets `p` to null.
    fn clears_next(&self, p: &Place, pos: &Pos) -> bool {
        pos.stmt.and_then(|n| self.func.blocks[pos.block as usize].stmts.get(n + 1)).is_some_and(
            |s| matches!(&s.kind, Stmt::Assign(d, Rvalue::Use(Operand::Const(Const::Int(0, _)))) if d == p),
        )
    }

    /// Execute a statement. False when the path ends in it.
    fn stmt(
        &self,
        st: &mut State,
        s: &Stmt,
        unwind: Option<BlockId>,
        pos: &Pos,
        born: (u32, u32),
        out: &mut Vec<(u32, State)>,
    ) -> Res<bool> {
        // A vector holds numbers only: the proof follows it lane by lane.
        if let Some(lanes) = crate::vector::lanes(s) {
            for lane in &lanes {
                if !self.stmt(st, lane, unwind, pos, born, out)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        match s {
            Stmt::Assign(dst, rv) => {
                let v = self.rvalue(st, rv, pos, born)?;
                let (r, off) = self.resolve(st, dst, pos, born)?;
                if let Region::Obj(_) = r {
                    // Moved out of a field that the next statement clears:
                    // cleared first, its reference is the frame's to store.
                    if let Rvalue::Use(Operand::Copy(src)) = rv
                        && src.ty == MTy::Ptr
                        && self.clears_next(src, pos)
                        && let (sr @ Region::Obj(_), soff) = self.resolve(st, src, pos, born)?
                    {
                        self.unhold(st, sr, soff, self.size(src.ty));
                        self.write(st, sr, soff, src.ty, Av::Int(0));
                    }
                    self.give(st, v, RcKind::Strong, true, pos)?;
                    self.unhold(st, r, off, self.size(dst.ty));
                }
                self.write(st, r, off, dst.ty, v);
            }
            Stmt::Copy { dst, src } => {
                let (sr, soff) = self.resolve(st, src, pos, born)?;
                let (dr, doff) = self.resolve(st, dst, pos, born)?;
                let MTy::Agg(l) = src.ty else { unreachable!("checked by the contract") };
                let refs = self.layout_refs(l);
                self.materialize(st, sr, soff, refs, born);
                if let Region::Obj(_) = dr {
                    // From one block to another too: an element retained
                    // in its list, then copied into the box of a variable
                    // a function literal captures.
                    self.give_refs(st, sr, soff, refs, true, pos, born)?;
                    self.unhold(st, dr, doff, self.size(dst.ty));
                }
                self.copy_mem(st, (dr, doff), (sr, soff), self.size(src.ty));
            }
            Stmt::Call { dest, callee, args } => {
                let mut vals = Vec::new();
                for a in args {
                    let v = self.operand(st, a, pos, born)?;
                    if let Av::Sym(s) = v {
                        self.use_check(st, s, pos)?;
                    }
                    vals.push(v);
                }
                if let Some(p) = callee.place() {
                    self.operand(st, &Operand::Copy(*p), pos, born)?;
                }
                if self.touches_heap(callee) {
                    self.forget_heap(st);
                }
                match callee {
                    Callee::Func(id) => self.call_func(st, *id, args, &vals, dest.as_ref(), pos, born)?,
                    Callee::Indirect(_) | Callee::IndirectC(_) => {
                        if let Some(d) = dest {
                            let refs = match d.ty {
                                MTy::Agg(l) => self.layout_refs(l).to_vec(),
                                _ => match d.base {
                                    Base::Local(l) if d.offset == 0 => self
                                        .func
                                        .local_refs
                                        .get(&l)
                                        .map(|k| vec![RefSlot { offset: 0, kind: *k, guards: Vec::new() }])
                                        .unwrap_or_default(),
                                    _ => Vec::new(),
                                },
                            };
                            self.result(st, d, &refs, pos, born)?;
                        }
                    }
                    Callee::Runtime(rt) => {
                        return self.call_runtime(st, *rt, &vals, dest.as_ref(), unwind, pos, born, out);
                    }
                    // C sees no counted reference: it gets and gives plain data.
                    Callee::Foreign(_) | Callee::ForeignPtr(..) => {
                        if let Some(d) = dest {
                            self.result(st, d, &[], pos, born)?;
                        }
                    }
                }
            }
        }
        Ok(true)
    }

    /// Whether a call may change memory of blocks: Dovy code, and the
    /// runtime functions that run other fibers or write into blocks.
    fn touches_heap(&self, callee: &Callee) -> bool {
        use RuntimeFn as R;
        match callee {
            Callee::Func(_)
            | Callee::Indirect(_)
            | Callee::IndirectC(_)
            | Callee::Foreign(_)
            | Callee::ForeignPtr(..) => true,
            Callee::Runtime(rt) => matches!(
                rt,
                R::FiberStart
                    | R::FiberWait
                    | R::TaskWait
                    | R::TaskFailed
                    | R::CatchEnter
                    | R::CatchLeave
                    | R::FiberJoin
                    | R::Sleep
                    | R::MonitorEnter
                    | R::MonitorExit
                    | R::MonitorWait
                    | R::MonitorRewait
                    | R::MonitorEnterPair
                    | R::MonitorEnterOrder
                    | R::MonitorExitPair
                    | R::TaskFailure
                    | R::TaskDropFailure
                    | R::TaskCancel
                    | R::CheckCancelled
                    | R::Poll
            ),
        }
    }

    /// Forget what blocks held: the next read of a field is a new value.
    /// References the frame gave to blocks stay given.
    fn forget_heap(&self, st: &mut State) {
        st.mem.retain(|(r, _, _), _| matches!(r, Region::Local(_)));
        for i in st.syms.values_mut() {
            i.fresh = false;
        }
    }

    /// A call's result written to `d`, owning `refs`.
    fn result(&self, st: &mut State, d: &Place, refs: &[RefSlot], pos: &Pos, born: (u32, u32)) -> Res<()> {
        let (r, off) = self.resolve(st, d, pos, born)?;
        self.clobber(st, r, off, self.size(d.ty));
        if refs.is_empty() && !d.ty.is_agg() {
            let s = self.new_sym(st, Origin::Plain, born);
            self.write(st, r, off, d.ty, Av::Sym(s));
        }
        self.make_owned(st, r, off, refs, born);
        Ok(())
    }

    /// The references of the parameter `p` of `f`, which `f` owns.
    fn given_refs(&self, f: &Function, p: LocalId) -> Vec<RefSlot> {
        match f.locals[p.0 as usize] {
            MTy::Agg(l) => self.layout_refs(l).to_vec(),
            _ => {
                f.local_refs.get(&p).map(|k| RefSlot { offset: 0, kind: *k, guards: Vec::new() }).into_iter().collect()
            }
        }
    }

    /// `callee` owns what it is given, whether it returns or raises.
    fn give_args(
        &self,
        st: &mut State,
        callee: &Function,
        args: &[Operand],
        vals: &[Av],
        pos: &Pos,
        born: (u32, u32),
    ) -> Res<()> {
        for (i, p) in callee.params.iter().enumerate().filter(|(_, p)| callee.given.contains(p)) {
            let refs = self.given_refs(callee, *p);
            match (vals[i], &args[i]) {
                (Av::Ptr(r, off), Operand::Addr(_)) => self.give_refs(st, r, off, &refs, false, pos, born)?,
                (v, _) => self.give(st, v, RcKind::Strong, false, pos)?,
            }
        }
        Ok(())
    }

    fn call_func(
        &self,
        st: &mut State,
        id: FuncId,
        args: &[Operand],
        vals: &[Av],
        dest: Option<&Place>,
        pos: &Pos,
        born: (u32, u32),
    ) -> Res<()> {
        let callee = self.program.function(id);
        // An `inout` parameter, or `self` of a `mut fun` on a value: the
        // callee may replace what the caller's storage holds.
        for (i, p) in callee.params.iter().enumerate() {
            let Some(refs) = callee.by_ref.get(p) else { continue };
            match (vals[i], &args[i]) {
                (Av::Ptr(r, off), Operand::Addr(place)) => {
                    let size = self.size(place.ty);
                    self.materialize(st, r, off, refs, born);
                    self.replace_owned(st, r, off, refs, size, pos, born)?;
                }
                (Av::Ptr(Region::Obj(_), _), _) | (Av::Sym(_), _) => {
                    let r = match vals[i] {
                        Av::Sym(s) => Region::Obj(s),
                        Av::Ptr(r, _) => r,
                        _ => unreachable!(),
                    };
                    let keys: Vec<_> = st.mem.range((r, 0, MTy::I8)..(r, u32::MAX, MTy::I8)).map(|(k, _)| *k).collect();
                    for k in keys {
                        st.mem.remove(&k);
                    }
                }
                _ => {}
            }
        }
        self.give_args(st, callee, args, vals, pos, born)?;
        match dest {
            Some(d) => self.result(st, d, &callee.ret_refs, pos, born)?,
            None => {
                if !callee.ret_refs.is_empty() {
                    return self.fail(pos, format!("drops the result of `{}`, which owns references", callee.name));
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn call_runtime(
        &self,
        st: &mut State,
        rt: RuntimeFn,
        vals: &[Av],
        dest: Option<&Place>,
        unwind: Option<BlockId>,
        pos: &Pos,
        born: (u32, u32),
        out: &mut Vec<(u32, State)>,
    ) -> Res<bool> {
        use RuntimeFn as R;
        let string_out = |me: &Self, st: &mut State, v: Av| {
            if let Av::Ptr(r, off) = v {
                me.clobber(st, r, off, me.size(MTy::Agg(STRING)));
                me.make_owned(st, r, off, &me.program.layout(STRING).refs, born);
            }
        };
        // The runtime goes by the table: with one, it counts the data. Only a
        // null that was written says so: one that a test found (`x as? T`
        // compared with null) has a null table too, or its path is never
        // taken.
        if matches!(rt, R::RetainDyn | R::ReleaseDyn) && vals[0] == Av::Int(0) && !Self::null(st, vals[1]) {
            return self.fail(pos, "counts a trait value whose data is gone and whose table is not".into());
        }
        match rt {
            R::Retain | R::RetainStr | R::RetainDyn => self.retain(st, vals[0], false, pos)?,
            R::Release | R::ReleaseStr | R::ReleaseDyn | R::ReleaseInto | R::ReleaseExact => {
                self.release(st, vals[0], false, pos)?
            }
            // Both take the reference of the failure of `close()`.
            R::CloseFailed | R::CallbackFailed => self.release(st, vals[0], false, pos)?,
            // The runtime keeps the value's cell, or the failure.
            R::OnceDone | R::OnceFail => self.release(st, vals[1], false, pos)?,
            R::Suppress => self.release(st, vals[1], false, pos)?,
            R::WeakRetain => self.retain(st, vals[0], true, pos)?,
            R::WeakRelease => self.release(st, vals[0], true, pos)?,
            R::Concat
            | R::ConcatGrow
            | R::ConcatGrow4
            | R::Concat3
            | R::Concat4
            | R::FmtI64
            | R::FmtU64
            | R::FmtHex
            | R::FmtF64
            | R::FmtF32
            | R::FmtF16
            | R::FmtBf16
            | R::FmtBool
            | R::FmtChar => {
                string_out(self, st, vals[0]);
            }
            // Text in the caller's own memory: a string nothing owns.
            R::FmtI64In | R::FmtU64In => {
                if let Av::Ptr(r, off) = vals[0] {
                    self.clobber(st, r, off, self.size(MTy::Agg(STRING)));
                }
            }
            R::FailureText => string_out(self, st, vals[2]),
            R::FromC | R::ArgAt | R::Fs | R::ErrTrace => string_out(self, st, vals[0]),
            R::ReadLine => {
                let d = dest.expect("`ReadLine` gives whether there was a line");
                let (r, off) = self.resolve(st, d, pos, born)?;
                let flag = self.new_sym(st, Origin::Plain, born);
                self.write(st, r, off, d.ty, Av::Sym(flag));
                if let Av::Ptr(pr, poff) = vals[0] {
                    self.clobber(st, pr, poff, self.size(MTy::Agg(STRING)));
                    let mut refs = self.program.layout(STRING).refs.clone();
                    for slot in &mut refs {
                        slot.guards.clear();
                    }
                    self.make_owned(st, pr, poff, &refs, born);
                    if let Some(Av::Sym(s)) = self.get(st, pr, poff, MTy::Ptr) {
                        let info = self.info(st, s);
                        info.guard = vec![(Av::Sym(flag), Cond::NonZero)];
                        info.alts.clear();
                    }
                }
                return Ok(true);
            }
            R::ListReserve => match vals[0] {
                Av::Sym(b) => self.clobber(st, Region::Obj(b), 0, self.program.ptr_bytes),
                Av::Ptr(r, off) => {
                    let one = [RefSlot { offset: 0, kind: RcKind::Strong, guards: Vec::new() }];
                    self.materialize(st, r, off, &one, born);
                    self.replace_owned(st, r, off, &one, self.program.ptr_bytes, pos, born)?;
                }
                _ => return self.fail(pos, "makes a list unique without the address of its slot".into()),
            },
            // Borrowed, as what is read from a block is.
            R::WeakPeek => {
                let d = dest.expect("the runtime function has a result");
                let (r, off) = self.resolve(st, d, pos, born)?;
                let s = self.new_sym(st, Origin::Heap, born);
                self.write(st, r, off, MTy::Ptr, Av::Sym(s));
                return Ok(true);
            }
            R::Alloc | R::WeakLoad | R::TaskFailure | R::OnceFailure => {
                let d = dest.expect("the runtime function has a result");
                let (r, off) = self.resolve(st, d, pos, born)?;
                let heap = matches!(r, Region::Obj(_));
                let s = self.new_sym(st, if heap { Origin::Heap } else { Origin::Owned }, born);
                let i = self.info(st, s);
                if !heap {
                    i.strong = 1;
                }
                i.fresh = rt == R::Alloc;
                self.write(st, r, off, MTy::Ptr, Av::Sym(s));
                return Ok(true);
            }
            R::Rethrow => {
                self.give(st, vals[0], RcKind::Strong, false, pos)?;
                match unwind {
                    Some(h) => {
                        let mut st = st.clone();
                        let exn = self.func.exn.expect("checked by the contract");
                        if let Av::Sym(s) = vals[0] {
                            self.info(&mut st, s).strong += 1;
                        }
                        self.write(&mut st, Region::Local(exn.0), 0, MTy::Ptr, vals[0]);
                        out.push((h.0, st));
                    }
                    None => self.exit(st, pos, "a failure leaves the function")?,
                }
                return Ok(false);
            }
            R::MonitorEnter => {
                if let Av::Sym(s) = vals[0] {
                    self.info(st, s).locks += 1;
                }
            }
            R::MonitorExit => {
                if let Av::Sym(s) = vals[0] {
                    let what = self.describe(st, s);
                    let i = self.info(st, s);
                    if i.locks == 0 && i.origin != Origin::Param && i.origin != Origin::Heap {
                        return self.fail(pos, format!("gives back the lock of {what}, which it does not hold"));
                    }
                    i.locks = (i.locks - 1).max(0);
                }
            }
            _ => {}
        }
        if let Some(d) = dest {
            self.result(st, d, &[], pos, born)?;
        }
        Ok(true)
    }

    fn rvalue(&self, st: &mut State, rv: &Rvalue, pos: &Pos, born: (u32, u32)) -> Res<Av> {
        let plain = |me: &Self, st: &mut State| Av::Sym(me.new_sym(st, Origin::Plain, born));
        Ok(match rv {
            Rvalue::Use(o) => self.operand(st, o, pos, born)?,
            Rvalue::Bin(op, num, a, b, _) => {
                let tag = self.tag_of(a);
                let (a, b) = (self.operand(st, a, pos, born)?, self.operand(st, b, pos, born)?);
                let int = matches!(num, Num::Int { .. });
                if let (Some(n), Av::Sym(s)) = (tag, a) {
                    self.info(st, s).variants = Some(n);
                }
                match (op, a, b) {
                    (BinOp::Eq | BinOp::Ne, Av::Int(x), Av::Int(y)) if int => {
                        Av::Int(i64::from((x == y) == (*op == BinOp::Eq)))
                    }
                    (BinOp::Eq | BinOp::Ne, Av::Sym(s), Av::Int(k))
                    | (BinOp::Eq | BinOp::Ne, Av::Int(k), Av::Sym(s))
                        if int =>
                    {
                        Av::Cmp { a: s, k, eq: *op == BinOp::Eq }
                    }
                    // Bitwise operations on known numbers, and the negation
                    // of a comparison (`x != null` flipped by `xor 1`, as
                    // `not` lowers): what a branch tests stays known.
                    (BinOp::And | BinOp::Or | BinOp::Xor, Av::Int(x), Av::Int(y)) if int => Av::Int(match op {
                        BinOp::And => x & y,
                        BinOp::Or => x | y,
                        _ => x ^ y,
                    }),
                    (BinOp::Xor, Av::Cmp { a, k, eq }, Av::Int(1)) | (BinOp::Xor, Av::Int(1), Av::Cmp { a, k, eq })
                        if int =>
                    {
                        Av::Cmp { a, k, eq: !eq }
                    }
                    // An address into a local stays one; an address into a
                    // block computed by arithmetic (a list's elements) is any
                    // address, so that a loop walking a block converges.
                    (BinOp::Add, Av::Ptr(r @ Region::Local(_), o), Av::Int(k))
                    | (BinOp::Add, Av::Int(k), Av::Ptr(r @ Region::Local(_), o))
                        if k >= 0 =>
                    {
                        Av::Ptr(r, o + k as u32)
                    }
                    _ => plain(self, st),
                }
            }
            Rvalue::Un(_, _, a, _) | Rvalue::Splat(a) => {
                self.operand(st, a, pos, born)?;
                plain(self, st)
            }
            Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                self.operand(st, a, pos, born)?;
                self.operand(st, b, pos, born)?;
                self.operand(st, c, pos, born)?;
                plain(self, st)
            }
            // An element of a block: any address, as for `Add` above.
            Rvalue::Offset(a, b, _) => {
                self.operand(st, a, pos, born)?;
                self.operand(st, b, pos, born)?;
                plain(self, st)
            }
            Rvalue::Cast { value, .. } => match self.operand(st, value, pos, born)? {
                Av::Int(x) => Av::Int(x),
                _ => plain(self, st),
            },
        })
    }

    // ------------------------------------------------ canonical states

    /// Forget what no longer matters: symbols nothing refers to, and what
    /// is known of blocks the locals do not point to directly. Knowing one
    /// level of the heap is enough for the proof (fields are read through a
    /// pointer held in a local), and it keeps a loop that builds a chain of
    /// objects from growing the state at each iteration.
    /// Drop the symbols nothing refers to any more: no count, lock, fact,
    /// guard or memory entry. What they stood for can never be seen again.
    fn forget_syms(&self, st: &mut State) {
        let mut keep: HashSet<Sym> = HashSet::new();
        let note = |v: &Av, set: &mut HashSet<Sym>| match v {
            Av::Sym(s) | Av::Cmp { a: s, .. } | Av::Ptr(Region::Obj(s), _) => {
                set.insert(*s);
            }
            _ => {}
        };
        for ((r, _, _), v) in &st.mem {
            if let Region::Obj(s) = r {
                keep.insert(*s);
            }
            note(v, &mut keep);
        }
        keep.extend(st.facts.keys().copied());
        for (s, i) in &st.syms {
            if i.strong != 0 || i.weak != 0 || i.locks != 0 || i.held != 0 || i.held_weak != 0 {
                keep.insert(*s);
            }
            for (v, _) in i.guard.iter().chain(i.alts.iter().flatten()) {
                note(v, &mut keep);
            }
        }
        st.syms.retain(|s, _| keep.contains(s));
    }

    fn gc(&self, st: &mut State) {
        // An owned reference known not to exist (a null, a variant the
        // value is not) is owed nothing.
        let void: Vec<Sym> = st.syms.keys().copied().filter(|s| self.void(st, *s)).collect();
        for s in void {
            if let Some(i) = st.syms.get_mut(&s) {
                i.strong = 0;
                i.weak = 0;
            }
        }
        // A pointer a test found null is the null a program writes, or each
        // local that may hold either doubles the states. A trait value whose
        // table is not null keeps its own: see `RetainDyn`.
        let nulls: Vec<(Region, u32, MTy)> = st
            .mem
            .iter()
            .filter(|((r, off, t), v)| {
                let beside = st.mem.get(&(*r, *off + self.program.ptr_bytes, MTy::Ptr));
                *t == MTy::Ptr
                    && matches!(v, Av::Sym(s) if st.facts.get(s).is_some_and(|f| f.eq == Some(0)))
                    && !matches!(beside, Some(Av::Sym(_) | Av::Ptr(..)))
            })
            .map(|(k, _)| *k)
            .collect();
        for k in nulls {
            st.mem.insert(k, Av::Int(0));
        }
        let mut roots: HashSet<Sym> = HashSet::new();
        let note = |v: &Av, set: &mut HashSet<Sym>| match v {
            Av::Sym(s) | Av::Cmp { a: s, .. } | Av::Ptr(Region::Obj(s), _) => {
                set.insert(*s);
            }
            _ => {}
        };
        for ((r, _, _), v) in &st.mem {
            if let Region::Local(_) = r {
                note(v, &mut roots);
            }
        }
        for (s, i) in &st.syms {
            if i.strong != 0 || i.weak != 0 || i.locks != 0 {
                roots.insert(*s);
            }
        }
        // Entries of the roots' blocks that hold other roots. What blocks
        // hold besides references (numbers, a list's elements being
        // sorted) never decides ownership, and would only split states.
        let tested: HashSet<Sym> = st.facts.keys().copied().collect();
        let mut forgotten: HashSet<Sym> = HashSet::new();
        st.mem.retain(|(r, _, t), v| match r {
            Region::Local(_) => true,
            Region::Obj(b) => {
                let keep = roots.contains(b)
                    && match v {
                        Av::Sym(s) => roots.contains(s) || tested.contains(s),
                        Av::Ptr(Region::Obj(s), _) => roots.contains(s),
                        // Tags and flags of values held in blocks.
                        Av::Int(_) => matches!(t, MTy::I8 | MTy::I16),
                        _ => false,
                    };
                if !keep {
                    forgotten.insert(*b);
                }
                keep
            }
        });
        // A new block whose fields were written and then forgotten here is
        // no longer known to be unwritten: a later read of a field is
        // whatever the heap holds, as after a call.
        for b in forgotten {
            if let Some(i) = st.syms.get_mut(&b) {
                i.fresh = false;
            }
        }
        for ((r, _, _), v) in &st.mem {
            if let (Region::Obj(_), Av::Sym(s)) = (r, v) {
                roots.insert(*s);
            }
        }
        let mut live = roots.clone();
        for s in &roots {
            if let Some(i) = st.syms.get(s) {
                for (v, _) in i.guard.iter().chain(i.alts.iter().flatten()) {
                    note(v, &mut live);
                }
            }
        }
        st.syms.retain(|s, _| live.contains(s));
        // Facts about computed values (the result of `<`) only split the
        // states; those about tags, flags and pointers decide ownership.
        let plain: HashSet<Sym> = st.syms.iter().filter(|(_, i)| i.origin == Origin::Plain).map(|(s, _)| *s).collect();
        st.facts.retain(|s, f| live.contains(s) && !plain.contains(s) && (f.eq.is_some() || !f.ne.is_empty()));
    }

    fn canon(&self, st: &State) -> Canon {
        let mut names: HashMap<Sym, u32> = HashMap::new();
        let mut order: Vec<Sym> = Vec::new();
        let name = |s: Sym, names: &mut HashMap<Sym, u32>, order: &mut Vec<Sym>| -> u32 {
            *names.entry(s).or_insert_with(|| {
                order.push(s);
                order.len() as u32 - 1
            })
        };
        let mut mem = Vec::new();
        let rename = |v: Av, names: &mut HashMap<Sym, u32>, order: &mut Vec<Sym>| -> Av {
            match v {
                Av::Sym(s) => Av::Sym(name(s, names, order)),
                Av::Cmp { a, k, eq } => Av::Cmp { a: name(a, names, order), k, eq },
                Av::Ptr(Region::Obj(s), o) => Av::Ptr(Region::Obj(name(s, names, order)), o),
                v => v,
            }
        };
        for ((r, off, t), v) in &st.mem {
            if let Region::Local(l) = r {
                let v = rename(*v, &mut names, &mut order);
                mem.push((Region::Local(*l), *off, *t, v));
            }
        }
        // Blocks, in the order their symbols got their names.
        let mut i = 0;
        while i < order.len() {
            let s = order[i];
            let entries: Vec<(u32, MTy, Av)> = st
                .mem
                .range((Region::Obj(s), 0, MTy::I8)..(Region::Obj(s), u32::MAX, MTy::I8))
                .map(|((_, o, t), v)| (*o, *t, *v))
                .collect();
            for (o, t, v) in entries {
                let v = rename(v, &mut names, &mut order);
                mem.push((Region::Obj(i as u32), o, t, v));
            }
            if let Some(info) = st.syms.get(&s) {
                for (v, _) in info.guard.iter().chain(info.alts.iter().flatten()) {
                    rename(*v, &mut names, &mut order);
                }
            }
            i += 1;
        }
        // Symbols that only counts keep alive.
        for s in st.syms.keys() {
            if !names.contains_key(s) {
                name(*s, &mut names, &mut order);
            }
        }
        let mut syms: Vec<Info> = Vec::new();
        for s in order.clone() {
            let mut info = st.syms.get(&s).cloned().unwrap_or_else(|| Info::new(Origin::Plain, (0, 0)));
            // Where a symbol was made only names it in messages.
            info.born = (0, 0);
            info.guard = info.guard.iter().map(|(v, t)| (rename(*v, &mut names, &mut order), t.clone())).collect();
            info.alts = info
                .alts
                .iter()
                .map(|g| g.iter().map(|(v, t)| (rename(*v, &mut names, &mut order), t.clone())).collect())
                .collect();
            syms.push(info);
        }
        let mut facts: Vec<(u32, Fact)> =
            st.facts.iter().filter_map(|(s, f)| names.get(s).map(|n| (*n, f.clone()))).collect();
        facts.sort_by_key(|(n, _)| *n);
        Canon { mem, syms, facts }
    }
}

// ------------------------------------------------------------- liveness

fn place_local(p: &Place) -> u32 {
    let (Base::Local(l) | Base::Deref(l)) = p.base;
    l.0
}

/// Per block and statement: the locals mentioned last there (by the
/// statement, or by the handler of a later one) that are not live after the
/// block, and whose address the function never takes.
fn dead_after(func: &Function, live_in: &[HashSet<u32>]) -> Vec<Vec<Vec<u32>>> {
    let mut addressed: HashSet<u32> = HashSet::new();
    let mut mentions = |o: &Operand| {
        if let Operand::Addr(p) = o {
            addressed.insert(place_local(p));
        }
    };
    for b in &func.blocks {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(
                    _,
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. },
                ) => mentions(o),
                Stmt::Assign(_, Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _)) => {
                    mentions(a);
                    mentions(c);
                }
                Stmt::Assign(_, Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c)) => {
                    mentions(a);
                    mentions(b);
                    mentions(c);
                }
                Stmt::Call { args, .. } => args.iter().for_each(&mut mentions),
                Stmt::Copy { .. } => {}
            }
        }
    }
    let keep_always: HashSet<u32> =
        func.params.iter().map(|p| p.0).chain(func.ret_local.map(|r| r.0)).chain(func.exn.map(|e| e.0)).collect();
    func.blocks
        .iter()
        .enumerate()
        .map(|(bi, b)| {
            let mut out: HashSet<u32> = HashSet::new();
            let succ = |t: BlockId, out: &mut HashSet<u32>| out.extend(live_in[t.0 as usize].iter().copied());
            match &b.term {
                Terminator::Goto(t) => succ(*t, &mut out),
                Terminator::Branch { then, els, .. } => {
                    succ(*then, &mut out);
                    succ(*els, &mut out);
                }
                _ => {}
            }
            if let Some(h) = b.unwind {
                succ(h, &mut out);
            }
            let _ = bi;
            let mut last: HashMap<u32, usize> = HashMap::new();
            let n = b.stmts.len();
            let see = |p: &Place, i: usize, last: &mut HashMap<u32, usize>| {
                last.insert(place_local(p), i);
            };
            for (i, s) in b.stmts.iter().enumerate() {
                let op = |o: &Operand, last: &mut HashMap<u32, usize>| {
                    if let Operand::Copy(p) | Operand::Addr(p) = o {
                        last.insert(place_local(p), i);
                    }
                };
                match &s.kind {
                    Stmt::Assign(d, rv) => {
                        see(d, i, &mut last);
                        match rv {
                            Rvalue::Use(o)
                            | Rvalue::Splat(o)
                            | Rvalue::Un(_, _, o, _)
                            | Rvalue::Cast { value: o, .. } => op(o, &mut last),
                            Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _) => {
                                op(a, &mut last);
                                op(c, &mut last);
                            }
                            Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                                op(a, &mut last);
                                op(b, &mut last);
                                op(c, &mut last);
                            }
                        }
                    }
                    Stmt::Copy { dst, src } => {
                        see(dst, i, &mut last);
                        see(src, i, &mut last);
                    }
                    Stmt::Call { dest, callee, args } => {
                        if let Some(d) = dest {
                            see(d, i, &mut last);
                        }
                        if let Some(p) = callee.place() {
                            see(p, i, &mut last);
                        }
                        args.iter().for_each(|a| op(a, &mut last));
                    }
                }
                if let Some(h) = s.unwind {
                    for l in &live_in[h.0 as usize] {
                        last.insert(*l, i);
                    }
                }
            }
            // The terminator's own uses stay to the end.
            match &b.term {
                Terminator::Branch { cond: Operand::Copy(p) | Operand::Addr(p), .. } => {
                    last.insert(place_local(p), n);
                }
                Terminator::Fail { message: Operand::Copy(p) | Operand::Addr(p), .. } => {
                    last.insert(place_local(p), n);
                }
                _ => {}
            }
            let mut dead: Vec<Vec<u32>> = vec![Vec::new(); n];
            for (l, i) in last {
                if i < n && !out.contains(&l) && !addressed.contains(&l) && !keep_always.contains(&l) {
                    dead[i].push(l);
                }
            }
            for d in &mut dead {
                d.sort_unstable();
            }
            dead
        })
        .collect()
}

/// The blocks from which every path ends in an `unreachable` that no call
/// leads to: code lowering knows never runs, such as what follows the
/// binding of a `Never` value.
fn doomed(func: &Function) -> Vec<bool> {
    let n = func.blocks.len();
    let mut out = vec![false; n];
    let mut changed = true;
    while changed {
        changed = false;
        for b in 0..n {
            if out[b] {
                continue;
            }
            let blk = &func.blocks[b];
            let now = match &blk.term {
                // After a call it may stand for "this call never returns",
                // as after a rethrow: only a block of plain moves counts.
                Terminator::Unreachable => !blk.stmts.iter().any(|s| matches!(s.kind, Stmt::Call { .. })),
                Terminator::Goto(t) => out[t.0 as usize],
                Terminator::Branch { then, els, .. } => out[then.0 as usize] && out[els.0 as usize],
                _ => false,
            };
            if now {
                out[b] = true;
                changed = true;
            }
        }
    }
    out
}

/// Whether the parts written, from and to a byte, make up `size` bytes.
fn covers(parts: &mut [(u32, u32)], size: u32) -> bool {
    parts.sort_unstable();
    let mut end = 0;
    for &(from, to) in parts.iter() {
        if from > end {
            return false;
        }
        end = end.max(to);
    }
    end >= size
}

/// The locals that some path writes in part before it writes their tag, or
/// after the value was passed on: there a tag may complete a value rather
/// than start one.
fn tagged_late(func: &Function, whole: &dyn Fn(&Place) -> Option<u32>, tag: &dyn Fn(&Place) -> bool) -> HashSet<u32> {
    enum Step {
        Tag(u32),
        Part(u32),
        Read(u32),
    }
    let mut steps: Vec<Vec<Step>> = Vec::with_capacity(func.blocks.len());
    let mut all: HashSet<u32> = HashSet::new();
    for b in &func.blocks {
        let mut at = Vec::new();
        for s in &b.stmts {
            let read = |o: &Operand, at: &mut Vec<Step>| {
                if let Operand::Copy(p) | Operand::Addr(p) = o
                    && let Some(l) = whole(p)
                {
                    at.push(Step::Read(l));
                }
            };
            match &s.kind {
                Stmt::Assign(_, Rvalue::Use(o)) => read(o, &mut at),
                Stmt::Assign(..) => {}
                Stmt::Copy { src, .. } => read(&Operand::Copy(*src), &mut at),
                Stmt::Call { args, .. } => args.iter().for_each(|a| read(a, &mut at)),
            }
            let (Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. } | Stmt::Call { dest: Some(d), .. }) = &s.kind else {
                continue;
            };
            if matches!(d.base, Base::Deref(_)) {
                continue;
            }
            let l = place_local(d);
            if tag(d) {
                all.insert(l);
            }
            at.push(if whole(d).is_some() || tag(d) { Step::Tag(l) } else { Step::Part(l) });
        }
        steps.push(at);
    }
    let mut late = HashSet::new();
    if all.is_empty() {
        return late;
    }
    // Per block, the locals whose tag every path to it has written.
    let mut tagged: Vec<Option<HashSet<u32>>> = vec![None; func.blocks.len()];
    tagged[0] = Some(HashSet::new());
    let mut todo = vec![0usize];
    while let Some(b) = todo.pop() {
        let Some(mut set) = tagged[b].clone() else { continue };
        // What a handler knows: what held all through the block.
        let mut least = set.clone();
        for s in &steps[b] {
            match s {
                Step::Tag(l) if all.contains(l) => {
                    set.insert(*l);
                }
                Step::Read(l) => {
                    set.remove(l);
                    least.remove(l);
                }
                Step::Part(l) if !set.contains(l) => {
                    late.insert(*l);
                }
                _ => {}
            }
        }
        let blk = &func.blocks[b];
        let mut go = |t: BlockId, with: &HashSet<u32>| {
            let t = t.0 as usize;
            let next = match &tagged[t] {
                Some(known) => known.intersection(with).copied().collect(),
                None => with.clone(),
            };
            if tagged[t].as_ref() != Some(&next) {
                tagged[t] = Some(next);
                todo.push(t);
            }
        };
        match &blk.term {
            Terminator::Goto(t) => go(*t, &set),
            Terminator::Branch { then, els, .. } => {
                go(*then, &set);
                go(*els, &set);
            }
            _ => {}
        }
        for h in blk.stmts.iter().filter_map(|s| s.unwind).chain(blk.unwind) {
            go(h, &least);
        }
    }
    late
}

/// Where a runtime function that makes a string writes it, without a look
/// at what was there: its first argument.
fn text_out<'a>(callee: &Callee, args: &'a [Operand]) -> Option<&'a Place> {
    use RuntimeFn as R;
    let Callee::Runtime(
        R::Concat
        | R::Concat3
        | R::Concat4
        | R::FmtI64
        | R::FmtU64
        | R::FmtHex
        | R::FmtF64
        | R::FmtF32
        | R::FmtF16
        | R::FmtBf16
        | R::FmtBool
        | R::FmtChar
        | R::FmtI64In
        | R::FmtU64In,
    ) = callee
    else {
        return None;
    };
    match args.first() {
        Some(Operand::Addr(p)) => Some(p),
        _ => None,
    }
}

/// Per block, the locals live at its start. A local is used by any read
/// of it or through it, and killed only by a write of all of it,
/// in one statement or in parts. Handlers
/// count as successors of every block whose statements unwind to them.
fn liveness(program: &Program, func: &Function) -> Vec<HashSet<u32>> {
    let n = func.blocks.len();
    // Per block: the locals read before being written, and the statement
    // that first wrote all of each of the others.
    let mut gen_kill: Vec<(HashSet<u32>, HashMap<u32, usize>)> = Vec::with_capacity(n);
    let whole = |p: &Place| -> Option<u32> {
        match p.base {
            Base::Local(l) if p.offset == 0 && program.size_of(p.ty) == program.size_of(func.locals[l.0 as usize]) => {
                Some(l.0)
            }
            _ => None,
        }
    };
    // A write of the tag of an enum, or of the flag of a `T?`, starts a new
    // value: every reference the local holds is there only for some tags.
    let tag = |p: &Place| match (p.base, func.locals[place_local(p) as usize]) {
        (Base::Local(_), MTy::Agg(l)) => {
            let refs = &program.layout(l).refs;
            let guarded = |r: &crate::RefSlot| r.guards.iter().any(|g| g.offset == 0 && g.ty == p.ty);
            p.offset == 0 && !refs.is_empty() && refs.iter().all(guarded)
        }
        _ => false,
    };
    let late = tagged_late(func, &whole, &tag);
    for b in &func.blocks {
        let mut uses = HashSet::new();
        let mut kills: HashMap<u32, usize> = HashMap::new();
        // Per local not read yet: the bytes the block has written, in
        // order. A string is written as an address and a length: once all
        // of it is written, what it held before the block is gone.
        let mut parts: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let use_op = |o: &Operand, uses: &mut HashSet<u32>, kills: &HashMap<u32, usize>| {
            if let Operand::Copy(p) | Operand::Addr(p) = o {
                let l = place_local(p);
                if !kills.contains_key(&l) {
                    uses.insert(l);
                }
            }
        };
        for (at, s) in b.stmts.iter().enumerate() {
            let written: Option<&Place> = match &s.kind {
                Stmt::Assign(dst, rv) => {
                    match rv {
                        Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                            use_op(o, &mut uses, &kills)
                        }
                        Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _) => {
                            use_op(a, &mut uses, &kills);
                            use_op(c, &mut uses, &kills);
                        }
                        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                            use_op(a, &mut uses, &kills);
                            use_op(b, &mut uses, &kills);
                            use_op(c, &mut uses, &kills);
                        }
                    }
                    Some(dst)
                }
                Stmt::Copy { dst, src } => {
                    use_op(&Operand::Copy(*src), &mut uses, &kills);
                    Some(dst)
                }
                Stmt::Call { dest, callee, args } => {
                    let text = text_out(callee, args).filter(|p| whole(p).is_some());
                    for a in &args[text.is_some() as usize..] {
                        use_op(a, &mut uses, &kills);
                    }
                    if let Some(p) = callee.place() {
                        use_op(&Operand::Copy(*p), &mut uses, &kills);
                    }
                    dest.as_ref().or(text)
                }
            };
            if let Some(d) = written {
                match whole(d) {
                    Some(l) => {
                        kills.entry(l).or_insert(at);
                        parts.remove(&l);
                    }
                    None => {
                        // A partial write, or one through a pointer, reads
                        // the rest (and the pointer).
                        let l = place_local(d);
                        if !kills.contains_key(&l) && !uses.contains(&l) {
                            if let Base::Local(_) = d.base {
                                let wrote = parts.entry(l).or_default();
                                wrote.push((d.offset, d.offset + program.size_of(d.ty)));
                                let anew = wrote.len() == 1 && tag(d) && !late.contains(&l);
                                if anew || covers(wrote, program.size_of(func.locals[l as usize])) {
                                    kills.entry(l).or_insert(at);
                                    parts.remove(&l);
                                }
                            } else {
                                uses.insert(l);
                            }
                        }
                    }
                }
            }
        }
        match &b.term {
            Terminator::Branch { cond, .. } => use_op(cond, &mut uses, &kills),
            Terminator::Fail { message, .. } => use_op(message, &mut uses, &kills),
            _ => {}
        }
        uses.extend(parts.into_keys());
        gen_kill.push((uses, kills));
    }
    let succs: Vec<Vec<usize>> = func
        .blocks
        .iter()
        .map(|b| {
            let mut out: Vec<usize> = match &b.term {
                Terminator::Goto(t) => vec![t.0 as usize],
                Terminator::Branch { then, els, .. } => vec![then.0 as usize, els.0 as usize],
                _ => Vec::new(),
            };
            out.extend(b.stmts.iter().filter_map(|s| s.unwind).map(|h| h.0 as usize));
            out.extend(b.unwind.map(|h| h.0 as usize));
            out
        })
        .collect();
    let mut live: Vec<HashSet<u32>> = vec![HashSet::new(); n];
    let mut changed = true;
    while changed {
        changed = false;
        for b in (0..n).rev() {
            let mut out: HashSet<u32> = HashSet::new();
            for &t in &succs[b] {
                out.extend(live[t].iter().copied());
            }
            let (uses, kills) = &gen_kill[b];
            let mut inn: HashSet<u32> = out.into_iter().filter(|l| !kills.contains_key(l)).collect();
            inn.extend(uses.iter().copied());
            // A handler's uses are live before the statement that unwinds to
            // it, unless one before that wrote the local anew.
            for (at, s) in func.blocks[b].stmts.iter().enumerate() {
                if let Some(h) = s.unwind {
                    let seen = |l: &&u32| kills.get(*l).is_none_or(|k| *k >= at);
                    inn.extend(live[h.0 as usize].iter().filter(seen).copied());
                }
            }
            if inn != live[b] {
                live[b] = inn;
                changed = true;
            }
        }
    }
    live
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Loc, SourceFile, Statement};

    fn lower(src: &str) -> Program {
        // As a file given to `dovy run` is read: it may be a script.
        let parse = dovy_syntax::parse_snippet(src);
        let (hir, diags) = dovy_hir::check_package(&[parse]);
        assert!(diags.is_empty(), "{diags:?}");
        let files = ["t.dovy", "<prelude>"].map(|n| SourceFile { display: n.into(), path: n.into() }).to_vec();
        crate::lower::lower(&hir, &["t"], 8, files, &|s| Loc { file: s.file as u32, line: 1, col: 1 })
    }

    fn func<'p>(p: &'p Program, name: &str) -> &'p Function {
        p.functions.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no function `{name}`"))
    }

    fn check(p: &Program, f: &Function) -> Report {
        let mut r = Report::default();
        verify_function(p, f, "test", &mut r);
        r
    }

    fn is_rt(s: &Statement, rt: RuntimeFn) -> bool {
        matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(r), .. } if *r == rt)
    }

    /// Remove the `n`th statement that calls `rt`, counting over the blocks.
    fn remove_nth(f: &mut Function, rt: RuntimeFn, n: usize) {
        let mut k = 0;
        for b in &mut f.blocks {
            if let Some(i) = b.stmts.iter().enumerate().filter(|(_, s)| is_rt(s, rt)).map(|(i, _)| i).nth(n - k) {
                b.stmts.remove(i);
                return;
            }
            k += b.stmts.iter().filter(|s| is_rt(s, rt)).count();
        }
        panic!("no call {n} to {rt:?}");
    }

    const STRINGS: &str = "fun label(n: Int): String {\n    let s = \"item $n\"\n    let t = s + \"!\"\n    return t\n}\nfun main() {\n    print(label(3))\n}\n";

    #[test]
    fn lowered_code_is_proven() {
        let p = lower(STRINGS);
        let r = verify(&p, "test");
        assert!(r.is_ok(), "{:?}", r.errors);
        assert!(r.incomplete.is_empty(), "{:?}", r.incomplete);
    }

    #[test]
    fn a_read_of_what_nothing_has_set_is_reported() {
        let p = lower(
            "fun twice(n: Int): Int {\n    let m = n + 1\n    return m * 2\n}\nfun main() {\n    print(twice(3))\n}\n",
        );
        let mut f = func(&p, "twice").clone();
        assert!(check(&p, &f).is_ok());
        let m = f.vars.iter().find(|v| v.name == "m").expect("the variable").local;
        for b in &mut f.blocks {
            b.stmts.retain(|s| !matches!(&s.kind, Stmt::Assign(d, _) if d.base == Base::Local(m)));
        }
        let r = check(&p, &f);
        let e = r.errors.first().expect("a read of `m`");
        assert!(e.message.contains("(`m`), which nothing has set"), "{e}");
    }

    #[test]
    fn a_missing_release_is_a_leak() {
        let p = lower(STRINGS);
        let mut f = func(&p, "label").clone();
        remove_nth(&mut f, RuntimeFn::ReleaseStr, 0);
        let r = check(&p, &f);
        let e = r.errors.first().expect("a leak");
        assert!(e.message.contains("never released"), "{e}");
    }

    #[test]
    fn a_second_release_is_a_double_drop() {
        let p = lower(STRINGS);
        let mut f = func(&p, "label").clone();
        let (bi, si) = f
            .blocks
            .iter()
            .enumerate()
            .find_map(|(bi, b)| b.stmts.iter().position(|s| is_rt(s, RuntimeFn::ReleaseStr)).map(|si| (bi, si)))
            .unwrap();
        let again = f.blocks[bi].stmts[si].clone();
        f.blocks[bi].stmts.insert(si, again);
        let e = check(&p, &f).errors.first().cloned().expect("a double release");
        assert!(e.message.contains("does not own") || e.message.contains("after its last reference"), "{e}");
    }

    /// A call that may fail while a variable and its moved copy are both
    /// alive: the handler must release each exactly once. Before the fix
    /// in `opt::moves`, the cancelled pair left a handler releasing both.
    const MOVE_THEN_FAIL: &str = "class Box(pub var v: Int) {\n    init { require(v > 0) }\n}\nvalue P(name: String, b: Box)\nfun size(p: P): Int {\n    require(p.b.v > 0)\n    return p.name.byteCount\n}\nfun mk(n: Int): Box {\n    var s = \"x$n\"\n    let p = P(s, Box(1))\n    print(size(p))\n    return p.b\n}\nfun main() {\n    print(mk(2).v)\n}\n";

    #[test]
    fn failure_paths_after_a_move_are_proven() {
        let p = lower(MOVE_THEN_FAIL);
        let r = verify(&p, "test");
        assert!(r.is_ok(), "{:?}", r.errors);
    }

    #[test]
    fn a_handler_releasing_a_moved_variable_is_a_double_drop() {
        let p = lower(MOVE_THEN_FAIL);
        let mut f = func(&p, "mk").clone();
        // Point every handler-using statement at the heaviest handler: the
        // one that releases the most, as the old optimization did.
        let heaviest = f
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.stmts.iter().any(|s| is_rt(s, RuntimeFn::Rethrow)))
            .max_by_key(|(_, b)| b.stmts.len())
            .map(|(i, _)| BlockId(i as u32))
            .expect("a handler");
        let mut changed = false;
        for b in &mut f.blocks {
            for s in &mut b.stmts {
                if let Some(h) = s.unwind
                    && h != heaviest
                {
                    s.unwind = Some(heaviest);
                    changed = true;
                }
            }
        }
        assert!(changed, "the function has more than one handler");
        let r = check(&p, &f);
        assert!(!r.is_ok(), "a handler that releases what is not owned must be reported");
    }

    #[test]
    fn a_leak_on_the_failure_path_is_reported() {
        let p = lower(MOVE_THEN_FAIL);
        let mut f = func(&p, "mk").clone();
        // Empty a handler of its releases: the failure leaves owning them.
        let used: HashSet<u32> = f.blocks.iter().flat_map(|b| &b.stmts).filter_map(|s| s.unwind).map(|h| h.0).collect();
        let h = (0..f.blocks.len())
            .find(|&i| {
                used.contains(&(i as u32))
                    && f.blocks[i].stmts.iter().any(|s| is_rt(s, RuntimeFn::ReleaseStr) || is_rt(s, RuntimeFn::Release))
            })
            .expect("a handler with releases");
        f.blocks[h].stmts.retain(|s| !is_rt(s, RuntimeFn::ReleaseStr) && !is_rt(s, RuntimeFn::Release));
        let e = check(&p, &f).errors.first().cloned().expect("a leak on failure");
        // The handler no longer reads the variables: they are lost on entry.
        assert!(e.message.contains("never released"), "{e}");
    }

    #[test]
    fn a_retain_in_a_loop_without_release_is_a_leak() {
        let src = "class Node(next: Node?)\nfun count(n: Node): Int {\n    var i = 0\n    while i < 10 {\n        i += 1\n    }\n    return i\n}\nfun main() {\n    print(count(Node(null)))\n}\n";
        let p = lower(src);
        let mut f = func(&p, "count").clone();
        let param = f.params[0];
        let body = f
            .blocks
            .iter()
            .position(|b| b.stmts.iter().any(|s| matches!(s.kind, Stmt::Assign(_, Rvalue::Bin(BinOp::Add, ..)))))
            .unwrap();
        let retain = Statement {
            kind: Stmt::Call {
                dest: None,
                callee: Callee::Runtime(RuntimeFn::Retain),
                args: vec![Operand::Copy(Place::local(param, MTy::Ptr))],
            },
            loc: Loc::default(),
            unwind: None,
        };
        f.blocks[body].stmts.insert(0, retain);
        let e = check(&p, &f).errors.first().cloned().expect("a leak in the loop");
        assert!(e.message.contains("without bound") || e.message.contains("never released"), "{e}");
    }

    /// An aggregate read from a list into a variable a function literal
    /// captures: retained in the list's block, copied into the box's.
    const BLOCK_TO_BOX: &str = "value Node(leaf: Bool, ids: List<Int>)\nfun pick(path: List<Node>): Int {\n    var current = path[1]\n    let kept = current.ids.filter { not (current.leaf and it == 1) }\n    current = path[0]\n    return kept.count + current.ids.count\n}\nfun main() {\n    print(pick([Node(false, [4]), Node(true, [1, 2])]))\n}\n";

    #[test]
    fn a_retained_element_copied_into_a_box_is_given_to_it() {
        let p = lower(BLOCK_TO_BOX);
        let r = check(&p, func(&p, "pick"));
        assert!(r.is_ok(), "{:?}", r.errors);
        // One retain more than the box takes is still a leak.
        let mut f = func(&p, "pick").clone();
        let (bi, si) = f
            .blocks
            .iter()
            .enumerate()
            .find_map(|(bi, b)| b.stmts.iter().position(|s| is_rt(s, RuntimeFn::Retain)).map(|si| (bi, si)))
            .unwrap();
        let again = f.blocks[bi].stmts[si].clone();
        f.blocks[bi].stmts.insert(si, again);
        let e = check(&p, &f).errors.first().cloned().expect("a leak");
        assert!(e.message.contains("never released"), "{e}");
    }

    #[test]
    fn a_lock_held_on_return_is_reported() {
        let src = "shared class Counter {\n    var n = 0\n    pub fun bump() {\n        n += 1\n    }\n}\nfun main() {\n    let c = Counter()\n    c.bump()\n}\n";
        let p = lower(src);
        let mut f = func(&p, "Counter.bump").clone();
        assert!(f.blocks.iter().flat_map(|b| &b.stmts).any(|s| is_rt(s, RuntimeFn::MonitorExit)), "a locked method");
        let n = f.blocks.iter().flat_map(|b| &b.stmts).filter(|s| is_rt(s, RuntimeFn::MonitorExit)).count();
        for _ in 0..n {
            remove_nth(&mut f, RuntimeFn::MonitorExit, 0);
        }
        let e = check(&p, &f).errors.first().cloned().expect("a held lock");
        assert!(e.message.contains("lock"), "{e}");
    }

    #[test]
    fn the_contract_catches_a_bad_call() {
        let p = lower(STRINGS);
        let mut f = func(&p, "main").clone();
        for b in &mut f.blocks {
            for s in &mut b.stmts {
                if let Stmt::Call { callee: Callee::Func(_), args, .. } = &mut s.kind {
                    args.clear();
                }
            }
        }
        let e = check(&p, &f).errors.first().cloned().expect("a contract error");
        assert!(e.message.contains("arguments"), "{e}");
    }

    const SIMD: &str = "fun axpy(a: f64, xs: List<f64>, ys: List<f64>): Simd<f64, 4> {\n    let x: Simd<f64, 4> = Simd.load(xs, 0)\n    let y: Simd<f64, 4> = Simd.load(ys, 0)\n    return Simd.splat(a) * x + y\n}\nfun main() {\n    print(axpy(2.0, [1.0, 2.0, 3.0, 4.0], [1.0, 1.0, 1.0, 1.0]).sum())\n}\n";

    fn vector_assigns(f: &Function) -> Vec<(BlockId, usize)> {
        let mut out = Vec::new();
        for (bi, b) in f.blocks.iter().enumerate() {
            for (si, s) in b.stmts.iter().enumerate() {
                if matches!(&s.kind, Stmt::Assign(d, _) if d.ty.is_vec()) {
                    out.push((BlockId(bi as u32), si));
                }
            }
        }
        out
    }

    /// Float lanes are added, multiplied, splatted and loaded as whole
    /// vectors (27.5), and the proof follows them lane by lane.
    #[test]
    fn simd_lanes_are_vectors_and_proven() {
        let p = lower(SIMD);
        let r = verify(&p, "test");
        assert!(r.is_ok(), "{}", r.errors[0]);
        for name in ["Simd.add", "Simd.mul", "Simd.splat", "Simd.load"] {
            let f = p.functions.iter().find(|f| f.name.starts_with(name)).unwrap_or_else(|| panic!("{name}"));
            assert!(!vector_assigns(f).is_empty(), "{name} works on a vector:\n{p}");
        }
        // A vector operation that could fail is refused.
        let mut f = p.functions.iter().find(|f| f.name.starts_with("Simd.add")).unwrap().clone();
        let (b, i) = vector_assigns(&f)[0];
        if let Stmt::Assign(_, Rvalue::Bin(op, ..)) = &mut f.blocks[b.0 as usize].stmts[i].kind {
            *op = BinOp::Rem;
        }
        let e = check(&p, &f).errors.first().cloned().expect("a vector remainder");
        assert!(e.message.contains("on a vector"), "{e}");
        // And so is a vector local.
        let mut f = p.functions.iter().find(|f| f.name.starts_with("Simd.add")).unwrap().clone();
        f.locals.push(MTy::Vec(crate::Lane::F64, 4));
        let e = check(&p, &f).errors.first().cloned().expect("a vector local");
        assert!(e.message.contains("not locals"), "{e}");
    }

    /// An element read with `let` from a borrowed list is borrowed: no
    /// count in the loop, and the proof agrees (27.4).
    #[test]
    fn borrowed_list_elements_are_not_counted() {
        let src = "class P(pub var x: Int)\nfun total(ps: List<P>): Int {\n    var t = 0\n    var i = 0\n    while i < ps.count {\n        let p = ps[i]\n        t += p.x\n        i += 1\n    }\n    return t\n}\nfun main() {\n    print(total([P(1), P(2)]))\n}\n";
        let p = lower(src);
        let r = verify(&p, "test");
        assert!(r.is_ok(), "{}", r.errors[0]);
        let f = func(&p, "total");
        let counts = f
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| is_rt(s, RuntimeFn::Retain) || is_rt(s, RuntimeFn::Release))
            .count();
        let calls = f
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| matches!(s.kind, Stmt::Call { callee: Callee::Func(_), .. }))
            .count();
        assert_eq!((counts, calls), (0, 0), "{p}");
    }

    /// `xs[i]` on a list parameter is read in place, checked against the
    /// count read at entry: no call is left for the optimizer to inline.
    #[test]
    fn list_parameter_reads_use_the_count_read_at_entry() {
        let src = "fun total(xs: List<Int>): Int {\n    var t = 0\n    var i = 0\n    while i < xs.count {\n        t += xs[i]\n        i += 1\n    }\n    return t\n}\nfun main() {\n    print(total([1, 2, 3]))\n}\n";
        let p = lower(src);
        assert!(verify(&p, "test").is_ok());
        let f = func(&p, "total");
        let calls = f
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| matches!(s.kind, Stmt::Call { callee: Callee::Func(_), .. }))
            .count();
        assert_eq!(calls, 0, "{p}");
    }

    /// `for x in xs` over a list parameter takes no reference of its own
    /// to the list, and the proof agrees (27.4).
    #[test]
    fn loops_over_list_parameters_take_no_count() {
        let src = "class P(pub var x: Int)\nfun bump(ps: List<P>) {\n    for p in ps {\n        p.x += 1\n    }\n}\nfun main() {\n    let ps = [P(1), P(2)]\n    bump(ps)\n    print(ps[0].x)\n}\n";
        let p = lower(src);
        let r = verify(&p, "test");
        assert!(r.is_ok(), "{}", r.errors[0]);
        let f = func(&p, "bump");
        let counts = f
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| is_rt(s, RuntimeFn::Retain) || is_rt(s, RuntimeFn::Release))
            .count();
        assert_eq!(counts, 0, "{p}");
    }

    #[test]
    fn vector_statements_split_into_lanes() {
        let l = crate::LocalId(0);
        let v = MTy::Vec(crate::Lane::F32, 4);
        let dst = Place::local(l, MTy::I64).field(16, v);
        let src = Place::local(l, MTy::I64).field(0, v);
        let site = crate::DataId(0);
        let s = Stmt::Assign(
            dst,
            Rvalue::Bin(BinOp::Mul, Num::Float { bits: 32 }, Operand::Copy(src), Operand::Copy(dst), site),
        );
        let lanes = crate::vector::lanes(&s).expect("a vector statement");
        assert_eq!(lanes.len(), 4);
        let Stmt::Assign(d, Rvalue::Bin(_, _, Operand::Copy(a), _, _)) = &lanes[3] else { panic!("{:?}", lanes[3]) };
        assert_eq!((d.offset, d.ty, a.offset, a.ty), (28, MTy::F32, 12, MTy::F32));
        let splat = Stmt::Assign(dst, Rvalue::Splat(Operand::Const(Const::F32(1.0))));
        assert!(
            crate::vector::lanes(&splat)
                .unwrap()
                .iter()
                .all(|s| matches!(s, Stmt::Assign(_, Rvalue::Use(Operand::Const(_)))))
        );
    }

    #[test]
    fn every_conformance_program_is_proven() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/run");
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        files.retain(|p| p.extension().is_some_and(|e| e == "dovy"));
        files.sort();
        assert!(!files.is_empty());
        // The packages of the standard library: the directories of `std/`.
        let std_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
        let packages: Vec<String> = std::fs::read_dir(&std_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        for path in files {
            let src = std::fs::read_to_string(&path).unwrap();
            // Its bindings and the standard packages it imports are added
            // by the `dovy` command, which the conformance suite runs,
            // verifier included.
            let standard = |line: &str| {
                let Some(rest) = line.strip_prefix("import ") else { return false };
                let first: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                ["c", "cpp", "py"].contains(&first.as_str()) || packages.contains(&first)
            };
            // Constraints bring in `validation` with no import (24.1).
            let constrains = src.split('@').skip(1).any(|t| {
                let end = t.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(t.len());
                dovy_hir::is_constraint(&t[..end])
            }) || (src.contains("init {") && src.contains("check("))
                || (src.contains("annotation ") && src.contains("= ["));
            if constrains || src.lines().any(standard) {
                continue;
            }
            let p = lower(&src);
            let r = verify(&p, "test");
            assert!(r.is_ok(), "{}: {}", path.display(), r.errors[0]);
            assert!(r.incomplete.is_empty(), "{}: unproven {:?}", path.display(), r.incomplete);
        }
    }
}
