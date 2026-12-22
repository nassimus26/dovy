// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions (chapter 27.7) to code for GPUs: PTX for CUDA,
//! through LLVM's NVPTX target, and Metal Shading Language for Metal.
//!
//! A kernel is read from the lowered program, the MIR every backend
//! reads, so it means on a GPU exactly what it means on the CPU, where
//! the same function runs as compiled code (the CPU fallback of
//! `gpu.Device`). First [`flatten`] makes one function of it: every call
//! is inlined (a GPU kernel has no stack to recurse on), a pointer
//! parameter that addresses a caller's variable becomes that variable,
//! and a block from which every path fails becomes a failure, so that the
//! message a failure would build (strings, which a GPU cannot make) is
//! never computed. What is left must be numbers, value types, pointers
//! into device memory and branches; anything else is refused with the
//! function and the line that use it. Then [`ptx`] writes LLVM IR for
//! `nvptx64` and [`msl`] writes Metal source from that one function.
//!
//! The entry point of a kernel `k(thread, p1, ..., pn)` takes `p1` to `pn`
//! (a `GpuSlice` as its address then its count, any other value as
//! itself), then the number of threads of the launch, then the address of
//! a 64-bit cell where a failing thread writes its index plus one. Threads
//! past the count return at once, as the CPU never runs them.

pub mod amdgpu;
pub mod msl;
pub mod ptx;
pub mod spirv;
pub mod structure;
pub mod wgsl;

use std::collections::HashMap;

use dovy_mir::{
    Base, Callee, Const, FuncId, Function, LayoutId, Loc, LocalId, MTy, Operand, Place, Program, RuntimeFn, Rvalue,
    Stmt, Terminator,
};

/// Why a kernel cannot run on a GPU, and where.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub message: String,
    pub loc: Loc,
}

/// One function holding a whole kernel, its calls inlined.
#[derive(Debug, Clone)]
pub struct Flat {
    /// The kernel's name, the entry point's symbol.
    pub name: String,
    pub locals: Vec<MTy>,
    /// The kernel's parameters, `Thread` first.
    pub params: Vec<LocalId>,
    pub blocks: Vec<FBlock>,
    /// The block's shared arrays (`thread.shared<T>(n)`), by their
    /// index in `FStmt::Shared`: their size in bytes.
    pub shared: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct FBlock {
    pub stmts: Vec<FStmt>,
    pub term: FTerm,
}

#[derive(Debug, Clone)]
pub enum FStmt {
    Assign(Place, Rvalue),
    Copy {
        dst: Place,
        src: Place,
    },
    /// A call of one of the C library's mathematical functions, by its C
    /// name (`exp`, `powf`...), which each writer gives its GPU form.
    Math {
        dest: Option<Place>,
        symbol: &'static str,
        args: Vec<Operand>,
    },
    /// `thread.sync()`: every thread of the block meets here.
    Barrier,
    /// `thread.shared<T>(count)`: the block's shared array `index` as a
    /// `GpuSlice` in `dest`, of `count` elements.
    Shared {
        dest: Place,
        index: u32,
        count: i64,
    },
}

/// The C library's mathematical functions a kernel may call (the
/// methods of `f64` and `f32` such as `exp`, `tanh` and `pow`; not
/// `gamma` and `lnGamma`, which stay on the CPU): on CUDA
/// they are the functions of `math/math.c`, on Metal its `precise` ones.
pub const MATH: &[&str] = &[
    "exp", "exp2", "expm1", "log", "log2", "log10", "log1p", "sin", "cos", "tan", "asin", "acos", "atan", "sinh",
    "cosh", "tanh", "asinh", "acosh", "atanh", "cbrt", "floor", "ceil", "round", "trunc", "fabs", "pow", "atan2",
    "hypot", "erf", "erfc", "expf", "exp2f", "expm1f", "logf", "log2f", "log10f", "log1pf", "sinf", "cosf", "tanf",
    "asinf", "acosf", "atanf", "sinhf", "coshf", "tanhf", "asinhf", "acoshf", "atanhf", "cbrtf", "floorf", "ceilf",
    "roundf", "truncf", "fabsf", "powf", "atan2f", "erff", "erfcf", "fmaf",
];

/// Whether a math function's C name is the `float` one.
pub fn math_is_f32(symbol: &str) -> bool {
    symbol.ends_with('f') && symbol != "erf"
}

#[derive(Debug, Clone)]
pub enum FTerm {
    Goto(u32),
    Branch(Operand, u32, u32),
    Return,
    /// The thread failed: it records itself and returns.
    Fail,
}

/// A parameter of the entry point, as the launch passes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryParam {
    /// A scalar of this type.
    Scalar(MTy),
    /// A `GpuSlice`: its address, then its count.
    Slice,
    /// Another value type, by its bytes.
    Bytes(LayoutId),
}

/// The fields of the `Thread` value, each a `Dim3` at its offset, in the
/// order `global`, `local`, `block`, `blockSize`, `gridSize`; and the
/// offsets of `x`, `y` and `z` in a `Dim3`.
#[derive(Debug, Clone, Copy)]
pub struct ThreadLayout {
    pub dims: [u32; 5],
    pub xyz: [u32; 3],
    pub size: u32,
}

/// What both writers need to know about a kernel.
pub struct Kernel<'p> {
    pub program: &'p Program,
    pub flat: Flat,
    pub entry: Vec<EntryParam>,
    pub thread: ThreadLayout,
    /// For each `GpuSlice` parameter's layout: the offsets of its address
    /// and of its count.
    pub slice_fields: (u32, u32),
}

fn layout_name(program: &Program, l: LayoutId) -> &str {
    &program.layouts[l.0 as usize].name
}

fn is_named(program: &Program, ty: MTy, name: &str) -> bool {
    match ty {
        MTy::Agg(l) => {
            let n = layout_name(program, l);
            n == name
                || n.ends_with(&format!(".{name}"))
                || n.starts_with(&format!("{name}<"))
                || n.contains(&format!(".{name}<"))
        }
        _ => false,
    }
}

fn field(program: &Program, l: LayoutId, name: &str) -> Option<u32> {
    program.layouts[l.0 as usize].fields.iter().find(|f| f.name == name).map(|f| f.offset)
}

/// The kernel called by launcher `launcher`, a function generated next to
/// it (`dovy_hir::kernel`): the function it calls, itself or through the
/// closure it runs the threads in, whose first parameter is a `Thread`.
pub fn kernel_of(program: &Program, launcher: FuncId) -> Option<FuncId> {
    let mut todo = vec![(launcher, 0)];
    let mut seen = vec![launcher];
    while let Some((id, depth)) = todo.pop() {
        let f = &program.functions[id.0 as usize];
        for b in &f.blocks {
            for s in &b.stmts {
                let mut next = Vec::new();
                match &s.kind {
                    Stmt::Call { callee: Callee::Func(k), args, .. } => {
                        let kf = &program.functions[k.0 as usize];
                        if let Some(&p) = kf.params.first()
                            && is_named(program, kf.locals[p.0 as usize], "Thread")
                        {
                            return Some(*k);
                        }
                        next.push(*k);
                        for a in args {
                            if let Operand::Const(Const::FuncAddr(c)) = a {
                                next.push(*c);
                            }
                        }
                    }
                    Stmt::Assign(_, Rvalue::Use(Operand::Const(Const::FuncAddr(c)))) => next.push(*c),
                    _ => {}
                }
                for n in next {
                    if depth < 3 && !seen.contains(&n) {
                        seen.push(n);
                        todo.push((n, depth + 1));
                    }
                }
            }
        }
    }
    None
}

/// Read kernel `id` of `program`, named `name`, for the GPU writers.
pub fn kernel<'p>(program: &'p Program, id: FuncId, name: &str) -> Result<Kernel<'p>, Refusal> {
    let f = &program.functions[id.0 as usize];
    let refuse = |message: String| Refusal { message, loc: f.loc };
    let flat = flatten(program, id, name)?;
    let thread_ty = flat.locals[flat.params[0].0 as usize];
    let MTy::Agg(tl) = thread_ty else {
        return Err(refuse(format!("the first parameter of kernel `{name}` is a `Thread`")));
    };
    let mut dims = [0u32; 5];
    let mut dim3 = None;
    for (i, n) in ["global", "local", "block", "blockSize", "gridSize"].iter().enumerate() {
        let lf = program.layouts[tl.0 as usize].fields.iter().find(|f| f.name == *n);
        let Some(lf) = lf else { return Err(refuse(format!("`Thread` has no field `{n}`"))) };
        dims[i] = lf.offset;
        if let dovy_mir::DbgTy::Value(d) = lf.ty {
            dim3 = Some(d);
        }
    }
    let Some(d) = dim3 else { return Err(refuse("`Thread` holds `Dim3` values".into())) };
    let mut xyz = [0u32; 3];
    for (i, n) in ["x", "y", "z"].iter().enumerate() {
        xyz[i] = field(program, d, n).ok_or_else(|| refuse(format!("`Dim3` has no field `{n}`")))?;
    }
    let thread = ThreadLayout { dims, xyz, size: program.layouts[tl.0 as usize].size };
    let mut entry = Vec::new();
    let mut slice_fields = (0, 8);
    for &p in &flat.params[1..] {
        let t = flat.locals[p.0 as usize];
        entry.push(match t {
            MTy::Agg(l) if is_named(program, t, "GpuSlice") => {
                slice_fields =
                    (field(program, l, "ptr").unwrap_or(0), field(program, l, "count").unwrap_or(program.ptr_bytes));
                EntryParam::Slice
            }
            MTy::Agg(l) => {
                if !program.layouts[l.0 as usize].refs.is_empty() || program.layouts[l.0 as usize].class {
                    return Err(refuse(format!(
                        "a parameter of kernel `{name}` holds `{}`, which has counted references",
                        layout_name(program, l)
                    )));
                }
                EntryParam::Bytes(l)
            }
            MTy::Vec(..) => return Err(refuse("a kernel's parameter cannot be a `Simd` yet".into())),
            s => EntryParam::Scalar(s),
        });
    }
    Ok(Kernel { program, flat, entry, thread, slice_fields })
}

/// Whether each block of `f` can reach a `return`: the others fail.
fn returns(f: &Function) -> Vec<bool> {
    let n = f.blocks.len();
    let mut can = vec![false; n];
    let mut changed = true;
    while changed {
        changed = false;
        for (i, b) in f.blocks.iter().enumerate() {
            if can[i] {
                continue;
            }
            let yes = match &b.term {
                Terminator::Return => true,
                Terminator::Goto(t) => can[t.0 as usize],
                Terminator::Branch { then, els, .. } => can[then.0 as usize] || can[els.0 as usize],
                _ => false,
            };
            if yes {
                can[i] = true;
                changed = true;
            }
        }
    }
    can
}

struct Flattener<'p> {
    program: &'p Program,
    kernel: String,
    locals: Vec<MTy>,
    blocks: Vec<FBlock>,
    stack: Vec<FuncId>,
    shared: Vec<u64>,
}

/// One inlined call of a function: where its locals and blocks start in
/// the flat function, and the caller's places its pointer parameters
/// stand for.
struct Instance {
    locals: u32,
    blocks: u32,
    aliases: HashMap<u32, Place>,
    /// Where `return` goes, and where the result is put.
    ret_to: Option<(u32, Option<Place>)>,
}

/// Make one function of kernel `id`, its calls inlined.
pub fn flatten(program: &Program, id: FuncId, name: &str) -> Result<Flat, Refusal> {
    let mut fl = Flattener {
        program,
        kernel: name.to_string(),
        locals: Vec::new(),
        blocks: Vec::new(),
        stack: Vec::new(),
        shared: Vec::new(),
    };
    let f = &program.functions[id.0 as usize];
    let inst = fl.instance(id, HashMap::new(), None)?;
    let params = f.params.iter().map(|p| LocalId(inst.locals + p.0)).collect();
    // The entry block is the kernel's first.
    debug_assert_eq!(inst.blocks, 0);
    Ok(Flat { name: name.to_string(), locals: fl.locals, params, blocks: fl.blocks, shared: fl.shared })
}

impl<'p> Flattener<'p> {
    fn refuse(&self, func: &Function, loc: Loc, why: String) -> Refusal {
        let who = if func.name == self.kernel { "it".to_string() } else { format!("`{}`, which it calls,", func.name) };
        Refusal { message: format!("kernel `{}` cannot run on a GPU: {who} {why}", self.kernel), loc }
    }

    fn new_block(&mut self) -> u32 {
        self.blocks.push(FBlock { stmts: Vec::new(), term: FTerm::Fail });
        (self.blocks.len() - 1) as u32
    }

    fn instance(
        &mut self,
        id: FuncId,
        aliases: HashMap<u32, Place>,
        ret_to: Option<(u32, Option<Place>)>,
    ) -> Result<Instance, Refusal> {
        let program = self.program;
        let f = &program.functions[id.0 as usize];
        if self.stack.contains(&id) {
            return Err(self.refuse(f, f.loc, "is recursive, and a GPU has no stack to recurse on".into()));
        }
        if f.abi != dovy_mir::Abi::Dovy && !self.is_math_thunk(id) {
            return Err(self.refuse(f, f.loc, "is called by C".into()));
        }
        for t in &f.locals {
            if t.is_vec() {
                return Err(self.refuse(f, f.loc, "uses `Simd`, which kernels cannot use yet".into()));
            }
        }
        self.stack.push(id);
        let locals = self.locals.len() as u32;
        self.locals.extend(f.locals.iter().copied());
        let blocks = self.blocks.len() as u32;
        for _ in &f.blocks {
            self.new_block();
        }
        let inst = Instance { locals, blocks, aliases, ret_to };
        let can = returns(f);
        for (i, b) in f.blocks.iter().enumerate() {
            if !can[i] {
                // Every path from here fails.
                continue;
            }
            let mut cur = blocks + i as u32;
            for s in &b.stmts {
                match &s.kind {
                    Stmt::Assign(p, rv) => {
                        self.check_rvalue(f, s.loc, rv)?;
                        let st = FStmt::Assign(self.place(&inst, *p), self.rvalue(&inst, rv));
                        self.blocks[cur as usize].stmts.push(st);
                    }
                    Stmt::Copy { dst, src } => {
                        let st = FStmt::Copy { dst: self.place(&inst, *dst), src: self.place(&inst, *src) };
                        self.blocks[cur as usize].stmts.push(st);
                    }
                    Stmt::Call { dest, callee, args } => {
                        // A preemption point: a GPU's threads are not fibers.
                        if let Callee::Runtime(RuntimeFn::Poll) = callee {
                            continue;
                        }
                        // The block's own operations, which the CPU runs
                        // through the `gpu` package.
                        if let Callee::Func(c) = callee
                            && let Some(op) = self.thread_method(*c)
                        {
                            let st = match op {
                                "sync" => Some(FStmt::Barrier),
                                _ => self.shared_array(f, s.loc, *c, dest.map(|d| self.place(&inst, d)), args)?,
                            };
                            self.blocks[cur as usize].stmts.extend(st);
                            continue;
                        }
                        if let Callee::Foreign(id) = callee
                            && let Some(&symbol) =
                                MATH.iter().find(|m| **m == self.program.foreigns[id.0 as usize].symbol)
                        {
                            let dest = dest.map(|d| self.place(&inst, d));
                            let args: Vec<Operand> = args.iter().map(|a| self.operand(&inst, a)).collect();
                            // `a * b + c` rounded once is an instruction, not
                            // a function.
                            let st = match (symbol, dest, &args[..]) {
                                ("fmaf", Some(d), [a, b, c]) => {
                                    let float = dovy_mir::Num::Float { bits: 32 };
                                    FStmt::Assign(d, Rvalue::Fma(float, *a, *b, *c))
                                }
                                _ => FStmt::Math { dest, symbol, args },
                            };
                            self.blocks[cur as usize].stmts.push(st);
                            continue;
                        }
                        // A C call goes through a thunk that reads its
                        // arguments from a pack: for a mathematical function,
                        // the thunk is inlined, and its call is the one above.
                        if let Callee::Runtime(RuntimeFn::FfiCall) = callee
                            && let [Operand::Const(Const::FuncAddr(t)), pack] = &args[..]
                            && self.is_math_thunk(*t)
                        {
                            cur = self.call(&inst, cur, *t, None, std::slice::from_ref(pack), s.loc)?;
                            continue;
                        }
                        let Callee::Func(c) = callee else {
                            let why = match callee {
                                Callee::Runtime(RuntimeFn::FfiCall) => match &args[..] {
                                    [Operand::Const(Const::FuncAddr(t)), _] => format!(
                                        "calls C (`{}`): of C, a kernel may call only the mathematical functions",
                                        self.thunk_symbol(*t)
                                    ),
                                    _ => "calls C".to_string(),
                                },
                                Callee::Runtime(rt) => format!(
                                    "uses the runtime ({rt:?}): strings, lists, classes and counted references \
                                     cannot run on a GPU"
                                ),
                                Callee::Foreign(id) => format!(
                                    "calls C (`{}`): of C, a kernel may call only the mathematical functions",
                                    self.program.foreigns[id.0 as usize].symbol
                                ),
                                Callee::ForeignPtr(..) => "calls C".to_string(),
                                _ => "calls a function value".to_string(),
                            };
                            return Err(self.refuse(f, s.loc, why));
                        };
                        cur = self.call(&inst, cur, *c, dest.map(|d| self.place(&inst, d)), args, s.loc)?;
                    }
                }
            }
            let term = match &b.term {
                Terminator::Goto(t) => FTerm::Goto(blocks + t.0),
                Terminator::Branch { cond, then, els } => {
                    FTerm::Branch(self.operand(&inst, cond), blocks + then.0, blocks + els.0)
                }
                Terminator::Return => match &inst.ret_to {
                    None => FTerm::Return,
                    Some((to, dest)) => {
                        if let (Some(d), Some(r)) = (dest, f.ret_local) {
                            let src = Place::local(LocalId(locals + r.0), f.locals[r.0 as usize]);
                            let st = if src.ty.is_agg() {
                                FStmt::Copy { dst: *d, src }
                            } else {
                                FStmt::Assign(*d, Rvalue::Use(Operand::Copy(src)))
                            };
                            self.blocks[cur as usize].stmts.push(st);
                        }
                        FTerm::Goto(*to)
                    }
                },
                _ => FTerm::Fail,
            };
            self.blocks[cur as usize].term = term;
        }
        self.stack.pop();
        Ok(inst)
    }

    /// Inline a call made in block `cur`; the block where the caller goes
    /// on.
    fn call(
        &mut self,
        inst: &Instance,
        cur: u32,
        callee: FuncId,
        dest: Option<Place>,
        args: &[Operand],
        loc: Loc,
    ) -> Result<u32, Refusal> {
        let program = self.program;
        let g = &program.functions[callee.0 as usize];
        let cont = self.new_block();
        // The callee's pointer parameters that address a caller's place and
        // that it never assigns stand for that place.
        let mut aliases = HashMap::new();
        let assigned = assigned_locals(g);
        for (k, a) in args.iter().enumerate() {
            let Some(&p) = g.params.get(k) else { break };
            if let Operand::Addr(place) = a
                && !g.locals[p.0 as usize].is_agg()
                && !assigned.contains(&p.0)
            {
                aliases.insert(p.0, self.place(inst, *place));
            }
        }
        let sub = self.instance(callee, aliases, Some((cont, dest)))?;
        let _ = loc;
        for (k, a) in args.iter().enumerate() {
            let Some(&p) = g.params.get(k) else { break };
            if sub.aliases.contains_key(&p.0) {
                continue;
            }
            let pty = g.locals[p.0 as usize];
            let dst = Place::local(LocalId(sub.locals + p.0), pty);
            let st = if pty.is_agg() {
                let src = match a {
                    Operand::Addr(place) => self.place(inst, Place { ty: pty, ..*place }),
                    Operand::Copy(place) if place.ty.is_agg() => self.place(inst, *place),
                    Operand::Copy(place) => {
                        // The address of the caller's copy, in a pointer.
                        let tmp = self.locals.len() as u32;
                        self.locals.push(MTy::Ptr);
                        let v = self.place(inst, *place);
                        let set = FStmt::Assign(Place::local(LocalId(tmp), MTy::Ptr), Rvalue::Use(Operand::Copy(v)));
                        self.blocks[cur as usize].stmts.push(set);
                        Place { base: Base::Deref(LocalId(tmp)), offset: 0, ty: pty }
                    }
                    Operand::Const(_) => return Err(self.refuse(g, loc, "takes a constant aggregate".into())),
                };
                FStmt::Copy { dst, src }
            } else {
                FStmt::Assign(dst, Rvalue::Use(self.operand(inst, a)))
            };
            self.blocks[cur as usize].stmts.push(st);
        }
        self.blocks[cur as usize].term = FTerm::Goto(sub.blocks);
        Ok(cont)
    }

    /// `sync` or `shared` when `f` is that method of `gpu.Thread`.
    fn thread_method(&self, f: FuncId) -> Option<&'static str> {
        let g = &self.program.functions[f.0 as usize];
        if !g.symbol.contains("3gpu6Thread") {
            return None;
        }
        if g.name == "Thread.sync" {
            Some("sync")
        } else if g.name.starts_with("Thread.shared<") {
            Some("shared")
        } else {
            None
        }
    }

    /// The statement for a call of `Thread.shared<T>` (function `c`):
    /// its count must be a constant, and `T` a type of known size.
    fn shared_array(
        &mut self,
        f: &Function,
        loc: Loc,
        c: FuncId,
        dest: Option<Place>,
        args: &[Operand],
    ) -> Result<Option<FStmt>, Refusal> {
        let g = &self.program.functions[c.0 as usize];
        let elem = g.name.trim_start_matches("Thread.shared<").trim_end_matches('>');
        let size = elem_size(self.program, elem)
            .ok_or_else(|| self.refuse(f, loc, format!("makes a shared array of `{elem}`, whose size is unknown")))?;
        let count = match args.get(1) {
            Some(Operand::Const(Const::Int(n, _))) if *n > 0 => *n,
            _ => return Err(self.refuse(f, loc, "makes a shared array whose count is not a constant".into())),
        };
        let Some(dest) = dest else { return Ok(None) };
        let index = self.shared.len() as u32;
        self.shared.push(count as u64 * u64::from(size));
        Ok(Some(FStmt::Shared { dest, index, count }))
    }

    /// The C function the thunk `f` calls.
    fn thunk_symbol(&self, f: FuncId) -> &str {
        let g = &self.program.functions[f.0 as usize];
        g.blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .find_map(|s| match &s.kind {
                Stmt::Call { callee: Callee::Foreign(id), .. } => {
                    Some(self.program.foreigns[id.0 as usize].symbol.as_str())
                }
                _ => None,
            })
            .unwrap_or(g.name.as_str())
    }

    /// Whether `f` is the thunk of a C call of a mathematical function.
    fn is_math_thunk(&self, f: FuncId) -> bool {
        self.program.functions[f.0 as usize].blocks.iter().flat_map(|b| &b.stmts).any(|s| {
            matches!(&s.kind, Stmt::Call { callee: Callee::Foreign(id), .. }
                if MATH.contains(&self.program.foreigns[id.0 as usize].symbol.as_str()))
        })
    }

    fn check_rvalue(&self, f: &Function, loc: Loc, rv: &Rvalue) -> Result<(), Refusal> {
        let mut bad = None;
        let mut look = |o: &Operand| {
            if let Operand::Const(c) = o {
                match c {
                    Const::Int(..) | Const::F32(_) | Const::F64(_) => {}
                    Const::Data(_) | Const::DataAt(..) => bad = Some("uses a string or other constant data"),
                    Const::Global(_) => bad = Some("uses a global variable"),
                    _ => bad = Some("uses a function, a type or a method table as a value"),
                }
            }
        };
        match rv {
            Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => look(a),
            Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                look(a);
                look(b);
            }
            Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                look(a);
                look(b);
                look(c);
            }
            Rvalue::Splat(_) => bad = Some("uses `Simd`, which kernels cannot use yet"),
        }
        if let Rvalue::Bin(_, dovy_mir::Num::Half { .. }, ..) = rv {
            bad = Some("computes in `f16`");
        }
        match bad {
            Some(why) => Err(self.refuse(f, loc, why.to_string())),
            None => Ok(()),
        }
    }

    fn place(&self, inst: &Instance, p: Place) -> Place {
        match p.base {
            Base::Local(l) => Place { base: Base::Local(LocalId(inst.locals + l.0)), ..p },
            Base::Deref(l) => match inst.aliases.get(&l.0) {
                Some(a) => Place { base: a.base, offset: a.offset + p.offset, ty: p.ty },
                None => Place { base: Base::Deref(LocalId(inst.locals + l.0)), ..p },
            },
        }
    }

    fn operand(&self, inst: &Instance, o: &Operand) -> Operand {
        match o {
            Operand::Copy(p) => {
                if let Base::Local(l) = p.base
                    && p.offset == 0
                    && let Some(a) = inst.aliases.get(&l.0)
                {
                    return Operand::Addr(*a);
                }
                Operand::Copy(self.place(inst, *p))
            }
            Operand::Addr(p) => Operand::Addr(self.place(inst, *p)),
            Operand::Const(c) => Operand::Const(*c),
        }
    }

    fn rvalue(&self, inst: &Instance, rv: &Rvalue) -> Rvalue {
        let o = |x: &Operand| self.operand(inst, x);
        match rv {
            Rvalue::Use(a) => Rvalue::Use(o(a)),
            Rvalue::Bin(op, n, a, b, s) => Rvalue::Bin(*op, *n, o(a), o(b), *s),
            Rvalue::Un(op, n, a, s) => Rvalue::Un(*op, *n, o(a), *s),
            Rvalue::Offset(a, b, k) => Rvalue::Offset(o(a), o(b), *k),
            Rvalue::Splat(a) => Rvalue::Splat(o(a)),
            Rvalue::Fma(n, a, b, c) => Rvalue::Fma(*n, o(a), o(b), o(c)),
            Rvalue::Select(n, a, b, c) => Rvalue::Select(*n, o(a), o(b), o(c)),
            Rvalue::Cast { from, to, value, site } => {
                Rvalue::Cast { from: *from, to: *to, value: o(value), site: *site }
            }
        }
    }
}

/// The locals of `f` that a statement writes as a whole.
fn assigned_locals(f: &Function) -> Vec<u32> {
    let mut out = Vec::new();
    let mut note = |p: &Place| {
        if let Base::Local(l) = p.base {
            out.push(l.0);
        }
    };
    for b in &f.blocks {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(p, _) => note(p),
                Stmt::Copy { dst, .. } => note(dst),
                Stmt::Call { dest: Some(d), .. } => note(d),
                _ => {}
            }
        }
    }
    out
}

/// The blocks of `flat` reachable from its entry, in order.
pub fn reachable(flat: &Flat) -> Vec<bool> {
    let mut seen = vec![false; flat.blocks.len()];
    let mut todo = vec![0u32];
    while let Some(b) = todo.pop() {
        if std::mem::replace(&mut seen[b as usize], true) {
            continue;
        }
        match &flat.blocks[b as usize].term {
            FTerm::Goto(t) => todo.push(*t),
            FTerm::Branch(_, a, c) => {
                todo.push(*a);
                todo.push(*c);
            }
            _ => {}
        }
    }
    seen
}

/// The number of bytes of a scalar.
/// The size of one element of type `name`, as a type argument is written
/// in a function's name: a number type or a value type of the program.
fn elem_size(program: &Program, name: &str) -> Option<u32> {
    Some(match name {
        "i8" | "u8" | "Bool" => 1,
        "i16" | "u16" | "f16" | "bf16" => 2,
        "i32" | "u32" | "f32" | "Char" => 4,
        "i64" | "u64" | "f64" | "Int" | "UInt" => 8,
        _ => {
            let l = program.layouts.iter().find(|l| l.name == name || l.name.ends_with(&format!(".{name}")))?;
            l.size
        }
    })
}

pub fn scalar_size(t: MTy, ptr_bytes: u32) -> u32 {
    match t {
        MTy::I8 => 1,
        MTy::I16 => 2,
        MTy::I32 | MTy::F32 => 4,
        MTy::I64 | MTy::F64 => 8,
        MTy::Ptr => ptr_bytes,
        _ => 0,
    }
}

/// The most negative value of a signed integer of `bits` bits.
pub(crate) fn ptx_int_min(bits: u8) -> i64 {
    if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) }
}

/// The values of an integer of `bits` bits.
pub(crate) fn int_range(bits: u8, signed: bool) -> (i128, i128) {
    if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) }
}
