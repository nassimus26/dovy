// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The functions of a script made ready for the in-process engine
//! (`script_machine.rs`): the small functions of the prelude written out
//! where they are called, then what that leaves (copies of copies, jumps to
//! jumps, branches on constants) taken away. An interpreter pays for every
//! instruction and most for a call, and the prelude's lists and maps are
//! made of small functions.
//!
//! A trace leaves out the prelude's functions, so writing them out changes
//! none; a function of the script is written out only when it cannot fail.

use std::collections::{BTreeMap, HashMap};

use dovy_mir::{
    Abi, Base, Block, BlockId, Callee, Const, DbgTy, FuncId, Function, LayoutId, LocalId, MTy, Operand, PROVED, Place,
    Program, RuntimeFn, Rvalue, Statement, Stmt, TableEntry, Terminator, TypeInfoId, VTableId,
};

/// The largest function written out, in statements and blocks.
const STATEMENTS: usize = 16;
const BLOCKS: usize = 9;
/// A function that grew this large takes no other in.
const LARGE: usize = 3000;

pub fn inlined(p: &Program, hosts: &[usize]) -> Vec<Function> {
    let mut all = All { p, hosts, done: vec![None; p.functions.len()], open: vec![false; p.functions.len()] };
    for i in 0..p.functions.len() {
        all.visit(i);
    }
    all.done.into_iter().zip(&p.functions).map(|(d, f)| d.unwrap_or_else(|| f.clone())).collect()
}

/// What a program run from some functions may reach: of the rest, the host
/// is sent neither the code nor the constants.
pub struct Used {
    pub functions: Vec<bool>,
    pub data: Vec<bool>,
    pub vtables: Vec<bool>,
    pub infos: Vec<bool>,
}

/// What is reached from the functions `from`; `hosts` have no code here.
pub fn used(p: &Program, functions: &mut [Function], hosts: &[usize], from: &[usize]) -> Used {
    let mut u = Used {
        functions: vec![false; functions.len()],
        data: vec![false; p.data.len()],
        vtables: vec![false; p.vtables.len()],
        infos: vec![false; p.type_infos.len()],
    };
    let mut left: Vec<usize> = from.to_vec();
    let (mut tables, mut infos) = (Vec::new(), Vec::new());
    while let Some(i) = left.pop() {
        if std::mem::replace(&mut u.functions[i], true) || hosts.contains(&i) {
            continue;
        }
        let mut seen = |o: &Operand| {
            if let Operand::Const(c) = o {
                match c {
                    Const::Data(d) | Const::DataAt(d, _) => u.data[d.0 as usize] = true,
                    Const::VTable(v) => tables.push(*v),
                    Const::FuncAddr(g) => left.push(g.0 as usize),
                    Const::TypeInfo(t) => infos.push(*t),
                    _ => {}
                }
            }
        };
        let mut called = Vec::new();
        for b in &mut functions[i].blocks {
            for s in &mut b.stmts {
                match &mut s.kind {
                    Stmt::Assign(_, rv) => each_operand(rv, &mut |o| seen(o)),
                    Stmt::Copy { .. } => {}
                    Stmt::Call { callee, args, .. } => {
                        args.iter().for_each(&mut seen);
                        if let Callee::Func(g) = callee {
                            called.push(g.0 as usize);
                        }
                    }
                }
            }
            if let Some(o) = term_operand(&mut b.term) {
                seen(o);
            }
        }
        left.extend(called);
        while !tables.is_empty() || !infos.is_empty() {
            if let Some(TypeInfoId(t)) = infos.pop()
                && !std::mem::replace(&mut u.infos[t as usize], true)
            {
                let info = &p.type_infos[t as usize];
                left.extend([info.drop, info.trace, info.close].into_iter().flatten().map(|f| f.0 as usize));
                infos.extend(info.parent);
                for m in &info.methods {
                    match m {
                        TableEntry::Func(f) => left.push(f.0 as usize),
                        TableEntry::VTable(v) => tables.push(*v),
                    }
                }
            }
            if let Some(VTableId(v)) = tables.pop()
                && !std::mem::replace(&mut u.vtables[v as usize], true)
            {
                left.extend(p.vtables[v as usize].funcs.iter().map(|f| f.0 as usize));
            }
        }
    }
    u
}

struct All<'p> {
    p: &'p Program,
    /// What the host's process has as its own, never written out.
    hosts: &'p [usize],
    done: Vec<Option<Function>>,
    open: Vec<bool>,
}

impl All<'_> {
    fn visit(&mut self, i: usize) {
        if self.done[i].is_some() || self.open[i] {
            return;
        }
        self.open[i] = true;
        let mut f = self.p.functions[i].clone();
        let mut b = 0;
        let mut size: usize = f.blocks.iter().map(|b| b.stmts.len()).sum();
        while b < f.blocks.len() {
            let mut k = 0;
            while k < f.blocks[b].stmts.len() {
                // The code is for the host's process: what the worker does
                // instead falls away.
                if let Stmt::Call { callee: Callee::Func(FuncId(g)), dest: Some(d), .. } = f.blocks[b].stmts[k].kind
                    && self.p.functions[g as usize].name == "__dovyInside"
                    && self.hosts.contains(&(g as usize))
                {
                    let yes = Rvalue::Use(Operand::Const(Const::Int(1, MTy::I8)));
                    f.blocks[b].stmts[k].kind = Stmt::Assign(d, yes);
                }
                if let Stmt::Call { callee: Callee::Func(FuncId(g)), .. } = f.blocks[b].stmts[k].kind
                    && size < LARGE
                    && !self.hosts.contains(&(g as usize))
                {
                    self.visit(g as usize);
                    if let Some(g) = &self.done[g as usize]
                        && self.small(g)
                    {
                        size += g.blocks.iter().map(|b| b.stmts.len()).sum::<usize>();
                        write_out(&mut f, b, k, g);
                        // What follows the call is in a block of its own,
                        // which the loop reaches.
                        break;
                    }
                }
                k += 1;
            }
            b += 1;
        }
        simplify(self.p, &mut f);
        self.open[i] = false;
        self.done[i] = Some(f);
    }

    fn small(&self, g: &Function) -> bool {
        let handlers = g.exn.is_some() || g.blocks.iter().any(|b| b.unwind.is_some());
        let prelude = self.p.files.get(g.loc.file as usize).is_some_and(|f| f.display.starts_with("<prelude>"));
        g.abi == Abi::Dovy
            && !handlers
            && g.blocks.len() <= BLOCKS
            && g.blocks.iter().map(|b| b.stmts.len()).sum::<usize>() <= STATEMENTS
            && (prelude || !fails(g))
    }
}

/// Whether a function may fail, or call what does.
fn fails(g: &Function) -> bool {
    g.blocks.iter().any(|b| {
        matches!(b.term, Terminator::Fail { .. } | Terminator::Trap { .. })
            || b.stmts.iter().any(|s| match &s.kind {
                Stmt::Assign(_, Rvalue::Bin(op, _, _, _, site)) => {
                    use dovy_mir::BinOp::*;
                    *site != PROVED && matches!(op, Add | Sub | Mul | Div | Rem | Shl | Shr)
                }
                Stmt::Assign(_, Rvalue::Un(_, _, _, site) | Rvalue::Cast { site, .. }) => *site != PROVED,
                Stmt::Call { callee, .. } => !quiet(callee),
                _ => false,
            })
    })
}

/// A function of the runtime that neither fails nor writes memory.
fn quiet(c: &Callee) -> bool {
    use RuntimeFn as R;
    matches!(
        c,
        Callee::Runtime(R::HashMix | R::HashStr | R::HashF64 | R::HashSeed | R::HashFinish | R::StrEq | R::StrCount)
    )
}

/// Whether nothing of the function writes memory but its own locals.
fn pure(g: &Function) -> bool {
    let own = |p: &Place| matches!(p.base, Base::Local(_));
    g.blocks.iter().all(|b| {
        b.stmts.iter().all(|s| match &s.kind {
            Stmt::Assign(d, _) => own(d),
            Stmt::Copy { dst, .. } => own(dst),
            Stmt::Call { dest, callee, .. } => quiet(callee) && dest.is_none_or(|d| own(&d)),
        })
    })
}

fn aggregate(t: MTy) -> bool {
    matches!(t, MTy::Agg(_) | MTy::Vec(..))
}

/// The places a statement or terminator names; `true` for one written.
fn each_place(s: &mut Stmt, f: &mut dyn FnMut(&mut Place, bool)) {
    fn op(o: &mut Operand, f: &mut dyn FnMut(&mut Place, bool)) {
        if let Operand::Copy(p) | Operand::Addr(p) = o {
            f(p, false);
        }
    }
    match s {
        Stmt::Assign(d, rv) => {
            each_operand(rv, &mut |o| op(o, f));
            f(d, true);
        }
        Stmt::Copy { dst, src } => {
            f(src, false);
            f(dst, true);
        }
        Stmt::Call { dest, callee, args } => {
            for a in args {
                op(a, f);
            }
            if let Callee::Indirect(p) | Callee::IndirectC(p) | Callee::ForeignPtr(_, p) = callee {
                f(p, false);
            }
            if let Some(d) = dest {
                f(d, true);
            }
        }
    }
}

fn each_operand(rv: &mut Rvalue, f: &mut dyn FnMut(&mut Operand)) {
    match rv {
        Rvalue::Use(a) | Rvalue::Un(_, _, a, _) | Rvalue::Splat(a) | Rvalue::Cast { value: a, .. } => f(a),
        Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
            f(a);
            f(b);
        }
        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
            f(a);
            f(b);
            f(c);
        }
    }
}

fn term_operand(t: &mut Terminator) -> Option<&mut Operand> {
    match t {
        Terminator::Branch { cond: o, .. } | Terminator::Fail { message: o, .. } => Some(o),
        _ => None,
    }
}

fn targets(t: &mut Terminator) -> Vec<&mut BlockId> {
    match t {
        Terminator::Goto(b) => vec![b],
        Terminator::Branch { then, els, .. } => vec![then, els],
        _ => Vec::new(),
    }
}

/// Writes `g` out in place of the call that is statement `k` of block `b`.
fn write_out(f: &mut Function, b: usize, k: usize, g: &Function) {
    let mut rest = f.blocks[b].stmts.split_off(k);
    let call = rest.remove(0);
    let Stmt::Call { dest, args, .. } = call.kind else { return };
    let after = BlockId(f.blocks.len() as u32);
    let old = std::mem::take(&mut f.blocks[b].term);
    f.blocks.push(Block { stmts: rest, term: old, term_loc: f.blocks[b].term_loc, unwind: f.blocks[b].unwind });
    let first = f.locals.len() as u32;
    let start = f.blocks.len() as u32;
    f.locals.extend(&g.locals);
    f.blocks[b].term = Terminator::Goto(BlockId(start));
    f.blocks[b].term_loc = call.loc;

    // A parameter is a local that takes the argument, or, for an aggregate
    // nothing changes meanwhile, the caller's place itself.
    let still = pure(g);
    let mut places: Vec<Option<Place>> = vec![None; g.locals.len()];
    for (l, a) in g.params.iter().zip(&args) {
        let t = g.locals[l.0 as usize];
        let to = Place::local(LocalId(first + l.0), t);
        let kind = if aggregate(t) {
            let src = match *a {
                Operand::Addr(p) => Some(Place { ty: t, ..p }),
                Operand::Copy(Place { base: Base::Local(p), offset: 0, .. }) => {
                    Some(Place { base: Base::Deref(p), offset: 0, ty: t })
                }
                _ => None,
            };
            match src {
                Some(src) if still && !written(g, *l) && !same_local(dest, src) => {
                    places[l.0 as usize] = Some(src);
                    continue;
                }
                Some(src) => Stmt::Copy { dst: to, src },
                None => {
                    // The address in a register first.
                    f.locals.push(MTy::Ptr);
                    let at = LocalId(f.locals.len() as u32 - 1);
                    let set = Stmt::Assign(Place::local(at, MTy::Ptr), Rvalue::Use(*a));
                    f.blocks[b].stmts.push(Statement { kind: set, loc: call.loc, unwind: call.unwind });
                    Stmt::Copy { dst: to, src: Place { base: Base::Deref(at), offset: 0, ty: t } }
                }
            }
        } else {
            Stmt::Assign(to, Rvalue::Use(*a))
        };
        f.blocks[b].stmts.push(Statement { kind, loc: call.loc, unwind: call.unwind });
    }
    let moved = |p: &mut Place| match p.base {
        Base::Local(l) => match places[l.0 as usize] {
            Some(at) => (p.base, p.offset) = (at.base, at.offset + p.offset),
            None => p.base = Base::Local(LocalId(first + l.0)),
        },
        Base::Deref(l) => p.base = Base::Deref(LocalId(first + l.0)),
    };
    for block in &g.blocks {
        let mut block = block.clone();
        for s in &mut block.stmts {
            each_place(&mut s.kind, &mut |p, _| moved(p));
            s.loc = call.loc;
            s.unwind = call.unwind;
        }
        if let Some(Operand::Copy(p) | Operand::Addr(p)) = term_operand(&mut block.term) {
            moved(p);
        }
        for t in targets(&mut block.term) {
            t.0 += start;
        }
        block.term_loc = call.loc;
        block.unwind = call.unwind;
        if block.term == Terminator::Return {
            if let (Some(d), Some(t), Some(r)) = (dest, g.ret, g.ret_local) {
                let mut from = Place::local(r, t);
                moved(&mut from);
                let kind = if aggregate(t) {
                    Stmt::Copy { dst: d, src: from }
                } else {
                    Stmt::Assign(d, Rvalue::Use(Operand::Copy(from)))
                };
                block.stmts.push(Statement { kind, loc: call.loc, unwind: call.unwind });
            }
            block.term = Terminator::Goto(after);
        }
        f.blocks.push(block);
    }
}

/// Whether `g` writes its local `l` or gives its address away.
fn written(g: &Function, l: LocalId) -> bool {
    let is = |p: &Place| p.base == Base::Local(l);
    let given = |o: &Operand| matches!(o, Operand::Addr(p) if is(p));
    g.ret_local == Some(l)
        || g.blocks.iter().any(|b| {
            matches!(&b.term, Terminator::Fail { message, .. } if given(message))
                || b.stmts.iter().any(|s| match &s.kind {
                    Stmt::Assign(d, rv) => {
                        let mut found = is(d);
                        each_operand(&mut rv.clone(), &mut |o| found |= given(o));
                        found
                    }
                    Stmt::Copy { dst, .. } => is(dst),
                    // Those a pure function calls only read what they are
                    // given.
                    Stmt::Call { dest, .. } => dest.is_some_and(|d| is(&d)),
                })
        })
}

fn same_local(a: Option<Place>, b: Place) -> bool {
    a.is_some_and(|a| a.base == b.base)
}

/// What the uses and definitions of a function's locals are.
struct Locals {
    /// Definitions of the whole local; a parameter has one.
    defs: Vec<u32>,
    uses: Vec<u32>,
    /// Locals in memory: an address taken, a part or another type read.
    fixed: Vec<bool>,
}

fn locals_of(f: &mut Function) -> Locals {
    let n = f.locals.len();
    let mut r = Locals { defs: vec![0; n], uses: vec![0; n], fixed: f.locals.iter().map(|t| aggregate(*t)).collect() };
    for l in &f.params {
        r.defs[l.0 as usize] += 1;
    }
    if let Some(l) = f.exn {
        r.fixed[l.0 as usize] = true;
        r.uses[l.0 as usize] += 1;
    }
    if let Some(l) = f.ret_local {
        r.uses[l.0 as usize] += 1;
    }
    let types = f.locals.clone();
    let mut see = |p: &mut Place, write: bool| match p.base {
        Base::Local(l) => {
            let i = l.0 as usize;
            if p.offset != 0 || p.ty != types[i] {
                r.fixed[i] = true;
            }
            if write { r.defs[i] += 1 } else { r.uses[i] += 1 }
        }
        Base::Deref(l) => r.uses[l.0 as usize] += 1,
    };
    let mut taken = Vec::new();
    for b in &mut f.blocks {
        for s in &mut b.stmts {
            each_place(&mut s.kind, &mut see);
            let mut address = |o: &mut Operand| {
                if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
                    taken.push(l.0 as usize);
                }
            };
            match &mut s.kind {
                Stmt::Assign(_, rv) => each_operand(rv, &mut address),
                Stmt::Call { args, .. } => args.iter_mut().for_each(address),
                Stmt::Copy { .. } => {}
            }
        }
        if let Some(o) = term_operand(&mut b.term)
            && let Operand::Copy(p) | Operand::Addr(p) = o
        {
            see(p, false);
            if let (Operand::Addr(_), Base::Local(l)) = (&*o, p_base(o)) {
                taken.push(l.0 as usize);
            }
        }
    }
    for i in taken {
        r.fixed[i] = true;
    }
    r
}

fn p_base(o: &Operand) -> Base {
    match o {
        Operand::Copy(p) | Operand::Addr(p) => p.base,
        Operand::Const(_) => Base::Local(LocalId(0)),
    }
}

fn simplify(p: &Program, f: &mut Function) {
    straighten(f);
    parts(p, f);
    for _ in 0..4 {
        straighten(f);
        let a = propagate(f);
        let b = join(f);
        if !a && !b {
            break;
        }
    }
    straighten(f);
}

/// The bytes of a layout that hold something, in `out` from `at` on: all but
/// the few that align a field.
fn used_bytes(p: &Program, id: LayoutId, at: usize, out: &mut [bool]) {
    let layout = &p.layouts[id.0 as usize];
    for field in layout.fields.iter().chain(layout.variants.iter().flat_map(|v| &v.1)) {
        let from = at + field.offset as usize;
        let size = match field.ty {
            DbgTy::Bool => 1,
            DbgTy::Char => 4,
            DbgTy::Int { bits, .. } | DbgTy::Float { bits } => usize::from(bits) / 8,
            DbgTy::String => 16,
            DbgTy::Bytes | DbgTy::Class(_) => 8,
            DbgTy::Tag(t) => usize::from(p.tags[t as usize].bytes),
            DbgTy::Value(v) => {
                used_bytes(p, v, from, out);
                continue;
            }
        };
        let end = (from + size).min(out.len());
        out[from.min(end)..end].fill(true);
    }
}

/// The scalars a local of an aggregate type is read and written by: each
/// one's place in it, size and type.
type Leaves = BTreeMap<u32, (u32, MTy)>;

/// Adds a scalar; false when it overlaps another in part, or is another
/// type of fewer than eight bytes, which a register holds differently.
fn add_leaf(to: &mut Leaves, at: u32, size: u32, ty: MTy) -> bool {
    if let Some((n, t)) = to.get(&at) {
        return *n == size && (size == 8 || *t == ty);
    }
    let before = to.range(..at).next_back().is_none_or(|(o, (n, _))| o + n <= at);
    let after = to.range(at..).next().is_none_or(|(o, _)| at + size <= *o);
    if before && after {
        to.insert(at, (size, ty));
    }
    before && after
}

/// The largest aggregate held as scalars, in bytes and in scalars.
const PARTED: u32 = 64;
const PARTS: usize = 8;

/// Aggregates only this function reads and writes (strings, values, `T?`)
/// become a scalar per part, which registers hold.
fn parts(p: &Program, f: &mut Function) {
    let n = f.locals.len();
    let mut can: Vec<bool> = f.locals.iter().map(|t| t.is_agg() && (1..=PARTED).contains(&p.size_of(*t))).collect();
    for l in f.params.iter().chain(&f.ret_local).chain(&f.exn) {
        can[l.0 as usize] = false;
    }
    let mut leaves: Vec<Leaves> = vec![Leaves::new(); n];
    // `(to, from, bytes)` of the copies between two such locals.
    let mut copies: Vec<((usize, u32), (usize, u32), u32)> = Vec::new();
    // Where in a local a copy begins or ends: no part goes over it.
    let mut cuts: Vec<Vec<u32>> = vec![Vec::new(); n];
    let own = |p: &Place| match p.base {
        Base::Local(l) => Some((l.0 as usize, p.offset)),
        Base::Deref(_) => None,
    };
    for b in &mut f.blocks {
        for s in &mut b.stmts {
            if let Stmt::Copy { dst, src } = &s.kind {
                let size = p.size_of(dst.ty);
                for (l, at) in own(dst).into_iter().chain(own(src)) {
                    cuts[l].extend([at, at + size]);
                }
                if let (Some(d), Some(s)) = (own(dst), own(src)) {
                    copies.push((d, s, size));
                }
                continue;
            }
            let mut address = |o: &mut Operand| {
                if let Operand::Addr(q) = o
                    && let Some((l, _)) = own(q)
                {
                    can[l] = false;
                }
            };
            match &mut s.kind {
                Stmt::Assign(_, rv) => each_operand(rv, &mut address),
                Stmt::Call { args, .. } => args.iter_mut().for_each(address),
                Stmt::Copy { .. } => {}
            }
            each_place(&mut s.kind, &mut |q, _| {
                if let Some((l, at)) = own(q) {
                    can[l] &= !aggregate(q.ty) && add_leaf(&mut leaves[l], at, p.size_of(q.ty), q.ty);
                }
            });
        }
        match term_operand(&mut b.term) {
            Some(Operand::Copy(q)) => {
                if let Some((l, at)) = own(q) {
                    can[l] &= add_leaf(&mut leaves[l], at, p.size_of(q.ty), q.ty);
                }
            }
            Some(Operand::Addr(q)) => {
                if let Some((l, _)) = own(q) {
                    can[l] = false;
                }
            }
            _ => {}
        }
    }
    // Two that are copied have the same parts.
    let agree = |can: &mut Vec<bool>, leaves: &mut Vec<Leaves>| loop {
        let mut changed = false;
        for &((d, at), (s, from), size) in &copies {
            for ((a, x), (b, y)) in [((d, at), (s, from)), ((s, from), (d, at))] {
                if !can[a] || !can[b] || a == b {
                    continue;
                }
                let given: Vec<_> = leaves[a].iter().map(|(o, l)| (*o, *l)).collect();
                for (o, (n, ty)) in given {
                    if o + n <= x || o >= x + size {
                        continue;
                    }
                    if o < x || o + n > x + size {
                        can[a] = false;
                        changed = true;
                        break;
                    }
                    let had = leaves[b].len();
                    if !add_leaf(&mut leaves[b], o - x + y, n, ty) {
                        can[b] = false;
                        changed = true;
                        break;
                    }
                    changed |= leaves[b].len() != had;
                }
            }
        }
        if !changed {
            break;
        }
    };
    agree(&mut can, &mut leaves);
    // What only copies move along is a part too.
    for i in 0..n {
        let MTy::Agg(id) = f.locals[i] else { continue };
        can[i] &= !leaves[i].is_empty();
        if !can[i] {
            continue;
        }
        let size = p.size_of(f.locals[i]);
        let mut used = vec![false; size as usize];
        used_bytes(p, id, 0, &mut used);
        let mut held = vec![false; size as usize];
        for (o, (n, _)) in &leaves[i] {
            held[*o as usize..(o + n) as usize].fill(true);
        }
        let mut at = 0;
        while at < size {
            let end = cuts[i].iter().copied().filter(|c| *c > at).min().unwrap_or(size);
            let run = (at..end).take_while(|k| !held[*k as usize]).count() as u32;
            // Fewer than eight that nothing names are there to align.
            if run == 0 || (run < 8 && !used[at as usize..(at + run) as usize].contains(&true)) {
                at += run.max(1);
                continue;
            }
            let ty = [(8, MTy::I64), (4, MTy::I32), (2, MTy::I16), (1, MTy::I8)]
                .into_iter()
                .find(|(n, _)| at.is_multiple_of(*n) && *n <= run)
                .unwrap_or((1, MTy::I8));
            add_leaf(&mut leaves[i], at, ty.0, ty.1);
            at += ty.0;
        }
    }
    agree(&mut can, &mut leaves);
    for i in 0..n {
        can[i] &= leaves[i].len() <= PARTS
            && !cuts[i].iter().any(|c| leaves[i].range(..c).next_back().is_some_and(|(o, (n, _))| o + n > *c));
    }
    if !can.contains(&true) {
        return;
    }
    let mut held: HashMap<(usize, u32), Place> = HashMap::new();
    for i in (0..n).filter(|i| can[*i]) {
        for (at, (_, ty)) in &leaves[i] {
            f.locals.push(*ty);
            held.insert((i, *at), Place::local(LocalId(f.locals.len() as u32 - 1), *ty));
        }
    }
    let moved = |q: &mut Place| {
        if let Some(at) = own(q)
            && let Some(to) = held.get(&at)
            && can[at.0]
        {
            *q = *to;
        }
    };
    for b in &mut f.blocks {
        let mut out = Vec::with_capacity(b.stmts.len());
        for mut s in b.stmts.drain(..) {
            let Stmt::Copy { dst, src } = s.kind else {
                each_place(&mut s.kind, &mut |q, _| moved(q));
                out.push(s);
                continue;
            };
            let side = |q: &Place| own(q).filter(|(l, _)| can[*l]);
            let Some((l, from)) = side(&dst).or(side(&src)) else {
                out.push(s);
                continue;
            };
            let size = p.size_of(dst.ty);
            for (at, (_, ty)) in leaves[l].range(from..from + size) {
                let (mut to, mut of) = (dst.field(at - from, *ty), src.field(at - from, *ty));
                moved(&mut to);
                moved(&mut of);
                let kind = Stmt::Assign(Place { ty: *ty, ..to }, Rvalue::Use(Operand::Copy(Place { ty: *ty, ..of })));
                out.push(Statement { kind, loc: s.loc, unwind: s.unwind });
            }
        }
        b.stmts = out;
        if let Some(Operand::Copy(q)) = term_operand(&mut b.term) {
            moved(q);
        }
    }
}

/// Branches on constants, jumps to jumps, blocks with one way in, and
/// blocks nothing reaches.
fn straighten(f: &mut Function) {
    let n = f.blocks.len();
    for b in &mut f.blocks {
        if let Terminator::Branch { cond, then, els } = &b.term {
            let known = match cond {
                Operand::Const(Const::Int(v, _)) => Some(*v & 0xFF != 0),
                _ if then == els => Some(true),
                _ => None,
            };
            if let Some(yes) = known {
                b.term = Terminator::Goto(if yes { *then } else { *els });
            }
        }
    }
    // Where a jump to an empty block that jumps ends.
    let end = |f: &Function, mut t: BlockId| {
        for _ in 0..n {
            match &f.blocks[t.0 as usize] {
                Block { stmts, term: Terminator::Goto(next), .. } if stmts.is_empty() && *next != t => t = *next,
                _ => break,
            }
        }
        t
    };
    for b in 0..n {
        let mut term = std::mem::take(&mut f.blocks[b].term);
        for t in targets(&mut term) {
            *t = end(f, *t);
        }
        f.blocks[b].term = term;
    }
    let mut seen = vec![false; n];
    let mut ways = vec![0u32; n];
    let mut stack = vec![0usize];
    ways[0] = 2;
    seen[0] = true;
    while let Some(b) = stack.pop() {
        let block = &mut f.blocks[b];
        let mut next: Vec<(usize, u32)> = targets(&mut block.term).iter().map(|t| (t.0 as usize, 1)).collect();
        // A handler is never joined to what raises.
        next.extend(block.stmts.iter().filter_map(|s| s.unwind).chain(block.unwind).map(|t| (t.0 as usize, 2)));
        for (t, k) in next {
            ways[t] += k;
            if !std::mem::replace(&mut seen[t], true) {
                stack.push(t);
            }
        }
    }
    for b in 0..n {
        if !seen[b] {
            continue;
        }
        while let Terminator::Goto(t) = f.blocks[b].term {
            let t = t.0 as usize;
            if t == b || ways[t] != 1 {
                break;
            }
            let next = std::mem::take(&mut f.blocks[t]);
            seen[t] = false;
            let block = &mut f.blocks[b];
            block.stmts.extend(next.stmts);
            (block.term, block.term_loc, block.unwind) = (next.term, next.term_loc, next.unwind);
        }
    }
    // The blocks in the order they run, where the ways of a branch meet
    // after both: only a loop goes back. Handlers come last.
    let mut order = Vec::new();
    let mut at = vec![u32::MAX; n];
    let mut entered = vec![false; n];
    let mut heads = vec![0usize];
    while let Some(head) = heads.pop() {
        if entered[head] {
            continue;
        }
        let mut after = Vec::new();
        let mut stack = vec![(head, 0usize)];
        entered[head] = true;
        while let Some((b, k)) = stack.pop() {
            let next: Vec<usize> = targets(&mut f.blocks[b].term).iter().map(|t| t.0 as usize).collect();
            match next.get(k) {
                Some(&t) => {
                    stack.push((b, k + 1));
                    if !std::mem::replace(&mut entered[t], true) {
                        stack.push((t, 0));
                    }
                }
                None => after.push(b),
            }
        }
        for b in after.into_iter().rev() {
            at[b] = order.len() as u32;
            order.push(b);
            let block = &f.blocks[b];
            heads.extend(block.stmts.iter().filter_map(|s| s.unwind).chain(block.unwind).map(|t| t.0 as usize));
        }
    }
    let mut blocks = Vec::with_capacity(order.len());
    for b in order {
        let mut block = std::mem::take(&mut f.blocks[b]);
        for t in targets(&mut block.term) {
            t.0 = at[t.0 as usize];
        }
        for t in block.stmts.iter_mut().filter_map(|s| s.unwind.as_mut()).chain(block.unwind.as_mut()) {
            t.0 = at[t.0 as usize];
        }
        blocks.push(block);
    }
    f.blocks = blocks;
}

/// The immediate dominator of each block, blocks being in an order where
/// it comes first.
fn dominators(f: &mut Function) -> Vec<u32> {
    let n = f.blocks.len();
    let mut before: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (b, block) in f.blocks.iter_mut().enumerate() {
        let mut next: Vec<u32> = targets(&mut block.term).iter().map(|t| t.0).collect();
        next.extend(block.stmts.iter().filter_map(|s| s.unwind).chain(block.unwind).map(|t| t.0));
        for t in next {
            before[t as usize].push(b as u32);
        }
    }
    let mut dom = vec![u32::MAX; n];
    dom[0] = 0;
    loop {
        let mut changed = false;
        for b in 1..n {
            let mut d = u32::MAX;
            for &q in &before[b] {
                if dom[q as usize] == u32::MAX {
                    continue;
                }
                if d == u32::MAX {
                    d = q;
                    continue;
                }
                // The common one, walking up: a block's dominator may have
                // a larger number here, so by depth.
                d = common(&dom, d, q);
            }
            if d != u32::MAX && dom[b] != d {
                dom[b] = d;
                changed = true;
            }
        }
        if !changed {
            return dom;
        }
    }
}

fn common(dom: &[u32], a: u32, b: u32) -> u32 {
    let mut up = Vec::new();
    let mut x = a;
    loop {
        up.push(x);
        if x == 0 {
            break;
        }
        x = dom[x as usize];
    }
    let mut y = b;
    while !up.contains(&y) {
        y = dom[y as usize];
    }
    y
}

/// Reads through copies: of a constant, or of a local, where each is set
/// once and the copy is made on every way to what reads it.
fn propagate(f: &mut Function) -> bool {
    let known = locals_of(f);
    let once = |l: LocalId| known.defs[l.0 as usize] == 1 && !known.fixed[l.0 as usize];
    let mut to: Vec<Option<Operand>> = vec![None; f.locals.len()];
    let mut made: Vec<(u32, u32)> = vec![(0, 0); f.locals.len()];
    let mut any = false;
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, s) in block.stmts.iter().enumerate() {
            if let Stmt::Assign(Place { base: Base::Local(d), offset: 0, ty }, Rvalue::Use(o)) = &s.kind
                && once(*d)
            {
                match o {
                    Operand::Const(_) => to[d.0 as usize] = Some(*o),
                    Operand::Copy(Place { base: Base::Local(from), offset: 0, ty: t })
                        if t == ty && once(*from) && from != d =>
                    {
                        to[d.0 as usize] = Some(*o);
                    }
                    _ => continue,
                }
                made[d.0 as usize] = (b as u32, k as u32);
                any = true;
            }
        }
    }
    if !any {
        return near_copies(f, &known);
    }
    let dom = dominators(f);
    let above = |a: u32, mut b: u32| loop {
        if a == b {
            return true;
        }
        if b == 0 {
            return false;
        }
        b = dom[b as usize];
    };
    // Every read must come after the copy.
    let types = f.locals.clone();
    let mut check = |p: &Place, b: u32, k: u32, whole: bool| {
        let (Base::Local(l) | Base::Deref(l)) = p.base;
        let i = l.0 as usize;
        if to[i].is_none() {
            return;
        }
        let (mb, mk) = made[i];
        let after = if mb == b { mk < k } else { above(mb, b) };
        let fits = whole || !matches!(to[i], Some(Operand::Const(_)));
        if !after || !fits || (matches!(p.base, Base::Local(_)) && p.ty != types[i]) {
            to[i] = None;
        }
    };
    for (b, block) in f.blocks.iter_mut().enumerate() {
        for (k, s) in block.stmts.iter_mut().enumerate() {
            let is_copy = matches!(s.kind, Stmt::Copy { .. });
            each_place(&mut s.kind, &mut |p, write| {
                if !write || matches!(p.base, Base::Deref(_)) {
                    check(p, b as u32, k as u32, matches!(p.base, Base::Local(_)) && !is_copy);
                }
            });
            if let Stmt::Call {
                callee: Callee::Indirect(p) | Callee::IndirectC(p) | Callee::ForeignPtr(_, p), ..
            } = &s.kind
            {
                check(p, b as u32, k as u32, false);
            }
        }
        if let Some(Operand::Copy(p) | Operand::Addr(p)) = term_operand(&mut block.term) {
            check(p, b as u32, u32::MAX, matches!(p.base, Base::Local(_)));
        }
        // The result is read at each return.
        if block.term == Terminator::Return
            && let Some(r) = f.ret_local
        {
            check(&Place::local(r, types[r.0 as usize]), b as u32, u32::MAX, false);
        }
    }
    // What a copy of a copy is in the end.
    let last = |l: LocalId| -> Option<Operand> {
        let mut o = to[l.0 as usize]?;
        for _ in 0..to.len() {
            match o {
                Operand::Copy(Place { base: Base::Local(next), .. }) => match to[next.0 as usize] {
                    Some(n) => o = n,
                    None => break,
                },
                _ => break,
            }
        }
        Some(o)
    };
    let last: Vec<Option<Operand>> = (0..to.len()).map(|i| last(LocalId(i as u32))).collect();
    if last.iter().all(Option::is_none) {
        return near_copies(f, &known);
    }
    let base = |p: &mut Place| {
        if let Base::Deref(l) = p.base
            && let Some(Operand::Copy(Place { base: Base::Local(n), .. })) = last[l.0 as usize]
        {
            p.base = Base::Deref(n);
        }
    };
    let whole = |o: &mut Operand| {
        if let Operand::Copy(Place { base: Base::Local(l), .. }) = o
            && let Some(n) = last[l.0 as usize]
        {
            *o = n;
        }
    };
    let mut changed = false;
    for block in &mut f.blocks {
        for s in &mut block.stmts {
            let before = s.kind.clone();
            match &mut s.kind {
                Stmt::Assign(_, rv) => each_operand(rv, &mut |o| whole(o)),
                Stmt::Call { args, callee, .. } => {
                    args.iter_mut().for_each(whole);
                    if let Callee::Indirect(p) | Callee::IndirectC(p) = callee
                        && let Base::Local(l) = p.base
                        && let Some(Operand::Copy(n)) = last[l.0 as usize]
                    {
                        *p = n;
                    }
                }
                Stmt::Copy { .. } => {}
            }
            each_place(&mut s.kind, &mut |p, _| base(p));
            changed |= s.kind != before;
        }
        if let Some(o) = term_operand(&mut block.term) {
            let before = *o;
            whole(o);
            if let Operand::Copy(p) | Operand::Addr(p) = o {
                base(p);
            }
            changed |= *o != before;
        }
    }
    if let Some(r) = f.ret_local
        && let Some(Operand::Copy(Place { base: Base::Local(n), .. })) = last[r.0 as usize]
    {
        f.ret_local = Some(n);
        changed = true;
    }
    changed
}

/// Reads through a copy of a local that changes, where all that reads the
/// copy is in its block, before the change.
fn near_copies(f: &mut Function, known: &Locals) -> bool {
    let mut changed = false;
    let result = f.ret_local;
    for block in &mut f.blocks {
        let mut k = 0;
        while k < block.stmts.len() {
            let Stmt::Assign(
                Place { base: Base::Local(d), offset: 0, ty },
                Rvalue::Use(Operand::Copy(Place { base: Base::Local(from), offset: 0, ty: t })),
            ) = block.stmts[k].kind
            else {
                k += 1;
                continue;
            };
            let (i, j) = (d.0 as usize, from.0 as usize);
            if t != ty || d == from || known.defs[i] != 1 || known.fixed[i] || known.fixed[j] || result == Some(d) {
                k += 1;
                continue;
            }
            // How far the two are the same, and how many reads are there.
            let mut reads = 0;
            let mut until = block.stmts.len();
            for (m, s) in block.stmts.iter_mut().enumerate().skip(k + 1) {
                let mut set = false;
                each_place(&mut s.kind, &mut |p, write| {
                    if p.base == Base::Local(d) && !write || p.base == Base::Deref(d) {
                        reads += 1;
                    }
                    set |= write && p.base == Base::Local(from);
                });
                if set {
                    until = m + 1;
                    break;
                }
            }
            let whole = until == block.stmts.len();
            if whole
                && let Some(Operand::Copy(p)) = term_operand(&mut block.term)
                && matches!(p.base, Base::Local(l) | Base::Deref(l) if l == d)
            {
                reads += 1;
            }
            if reads != known.uses[i] {
                k += 1;
                continue;
            }
            let renamed = |p: &mut Place, write: bool| {
                if p.base == Base::Deref(d) {
                    p.base = Base::Deref(from);
                } else if p.base == Base::Local(d) && !write {
                    p.base = Base::Local(from);
                }
            };
            for s in &mut block.stmts[k + 1..until] {
                each_place(&mut s.kind, &mut |p, write| renamed(p, write));
            }
            if whole && let Some(Operand::Copy(p)) = term_operand(&mut block.term) {
                renamed(p, false);
            }
            block.stmts.remove(k);
            changed = true;
        }
    }
    changed
}

/// A result set aside to be copied goes straight to its place, and what
/// nothing reads is not computed.
fn join(f: &mut Function) -> bool {
    let known = locals_of(f);
    let mut changed = false;
    for block in &mut f.blocks {
        let mut out: Vec<Statement> = Vec::with_capacity(block.stmts.len());
        for s in block.stmts.drain(..) {
            if let Stmt::Assign(to, Rvalue::Use(Operand::Copy(Place { base: Base::Local(t), offset: 0, ty }))) = &s.kind
                && known.uses[t.0 as usize] == 1
                && known.defs[t.0 as usize] == 1
                && !known.fixed[t.0 as usize]
                && *ty == to.ty
                && to.base != Base::Deref(*t)
                && let Some(last) = out.last_mut()
                && last.unwind == s.unwind
            {
                let set = |p: &Place| p.base == Base::Local(*t);
                match &mut last.kind {
                    Stmt::Assign(d, _) if set(d) => {
                        *d = *to;
                        changed = true;
                        continue;
                    }
                    // A call that fails leaves the place as it was.
                    Stmt::Call { dest: Some(d), .. } if set(d) => {
                        *d = *to;
                        changed = true;
                        continue;
                    }
                    _ => {}
                }
            }
            if let Stmt::Assign(Place { base: Base::Local(d), .. }, rv) = &s.kind
                && known.uses[d.0 as usize] == 0
                && !known.fixed[d.0 as usize]
                && match rv {
                    Rvalue::Use(_) | Rvalue::Offset(..) | Rvalue::Select(..) => true,
                    Rvalue::Bin(_, _, _, _, site) => *site == PROVED,
                    _ => false,
                }
            {
                changed = true;
                continue;
            }
            out.push(s);
        }
        block.stmts = out;
    }
    changed
}
