// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A part of the MIR verifier (chapter 21.4): no local is read where no
//! path from the entry has set it. What it would read is whatever the
//! memory held before.
//!
//! One path that sets it is enough: whether the others may lead to the read
//! is a matter of values, such as a flag set with the local, that this does
//! not follow. A write of a part counts as one of the local, and so does
//! taking its address.

use crate::{Base, BlockId, Callee, Function, Operand, Place, Program, Rvalue, Stmt, Terminator};

/// A read of a local that nothing has set.
pub(crate) struct Unset {
    pub block: usize,
    /// The statement in the block, or `None` for its terminator.
    pub stmt: Option<usize>,
    pub local: u32,
}

/// The locals set, a bit for each.
#[derive(Clone, PartialEq)]
struct Locals(Vec<u64>);

impl Locals {
    fn has(&self, l: u32) -> bool {
        self.0[l as usize / 64] >> (l % 64) & 1 == 1
    }

    fn add(&mut self, l: u32) {
        self.0[l as usize / 64] |= 1 << (l % 64);
    }

    /// Adds those of `other`, and says whether any was missing.
    fn join(&mut self, other: &Locals) -> bool {
        let mut more = false;
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            more |= b & !*a != 0;
            *a |= b;
        }
        more
    }
}

/// What a statement reads, and what it sets once it has read.
#[derive(Default)]
struct Uses {
    reads: Vec<u32>,
    sets: Vec<u32>,
}

impl Uses {
    fn read(&mut self, p: &Place) {
        let (Base::Local(l) | Base::Deref(l)) = p.base;
        self.reads.push(l.0);
    }

    fn operand(&mut self, o: &Operand) {
        match o {
            Operand::Copy(p) => self.read(p),
            Operand::Addr(p) => match p.base {
                Base::Local(l) => self.sets.push(l.0),
                Base::Deref(_) => self.read(p),
            },
            Operand::Const(_) => {}
        }
    }

    fn write(&mut self, p: &Place) {
        match p.base {
            Base::Local(l) => self.sets.push(l.0),
            Base::Deref(_) => self.read(p),
        }
    }

    fn of(s: &Stmt) -> Uses {
        let mut u = Uses::default();
        match s {
            Stmt::Assign(dst, value) => {
                match value {
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                        u.operand(o)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                        u.operand(a);
                        u.operand(b);
                    }
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        u.operand(a);
                        u.operand(b);
                        u.operand(c);
                    }
                }
                u.write(dst);
            }
            Stmt::Copy { dst, src } => {
                u.read(src);
                u.write(dst);
            }
            Stmt::Call { dest, callee, args } => {
                args.iter().for_each(|a| u.operand(a));
                if let Some(p) = Callee::place(callee) {
                    u.read(p);
                }
                if let Some(d) = dest {
                    u.write(d);
                }
            }
        }
        u
    }
}

/// The first read of each block that no path leads to with the local set.
pub(crate) fn reads(program: &Program, func: &Function) -> Vec<Unset> {
    let mut entry = Locals(vec![0; func.locals.len().div_ceil(64)]);
    for (l, ty) in func.locals.iter().enumerate() {
        // A type without bytes has nothing to set.
        if program.size_of(*ty) == 0 {
            entry.add(l as u32);
        }
    }
    func.params.iter().chain(&func.ret_local).chain(&func.exn).for_each(|l| entry.add(l.0));
    let uses: Vec<Vec<Uses>> =
        func.blocks.iter().map(|b| b.stmts.iter().map(|s| Uses::of(&s.kind)).collect()).collect();
    // What is set where each block begins; none for a block not reached.
    let mut at: Vec<Option<Locals>> = vec![None; func.blocks.len()];
    let Some(first) = at.first_mut() else { return Vec::new() };
    *first = Some(entry);
    let mut todo = vec![0];
    while let Some(b) = todo.pop() {
        let Some(mut set) = at[b].clone() else { continue };
        uses[b].iter().flat_map(|u| &u.sets).for_each(|l| set.add(*l));
        let block = &func.blocks[b];
        let mut go = |t: BlockId| {
            let t = t.0 as usize;
            let more = match &mut at[t] {
                Some(known) => known.join(&set),
                none => {
                    *none = Some(set.clone());
                    true
                }
            };
            if more {
                todo.push(t);
            }
        };
        match &block.term {
            Terminator::Goto(t) => go(*t),
            Terminator::Branch { then, els, .. } => {
                go(*then);
                go(*els);
            }
            _ => {}
        }
        block.stmts.iter().filter_map(|s| s.unwind).chain(block.unwind).for_each(go);
    }
    let mut out = Vec::new();
    for (b, block) in func.blocks.iter().enumerate() {
        let Some(mut set) = at[b].take() else { continue };
        let mut found = None;
        for (i, u) in uses[b].iter().enumerate() {
            if let Some(&local) = u.reads.iter().find(|l| !set.has(**l)) {
                found = Some(Unset { block: b, stmt: Some(i), local });
                break;
            }
            u.sets.iter().for_each(|l| set.add(*l));
        }
        if found.is_none() {
            let mut u = Uses::default();
            match &block.term {
                Terminator::Branch { cond: o, .. } | Terminator::Fail { message: o, .. } => u.operand(o),
                _ => {}
            }
            found = u.reads.into_iter().find(|l| !set.has(*l)).map(|local| Unset { block: b, stmt: None, local });
        }
        out.extend(found);
    }
    out
}
