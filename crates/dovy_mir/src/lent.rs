// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A method called on what a `weak` field refers to, or on an entry of a
//! map, counts nothing when nothing it runs lets go of an object (spec
//! chapter 10.15).
//!
//! Lowering reads the object without a count, adds one, calls the method
//! and gives it back ([`Marks::peeked`]). The one that held the object when
//! it was read holds it still at the end when nothing was released in
//! between, by the method or by anything it calls: then the count and its
//! release go. The cycle collector starts from a release too, so it cannot
//! have run either. No other fiber can reach the object, which lowering
//! made sure of.
//!
//! The compiler written in Dovy has the same (`compiler/src/mir/lent.dovy`).
//!
//! [`Marks::peeked`]: crate::effects::Marks::peeked

use std::collections::{HashMap, HashSet};

use crate::{Base, BlockId, Callee, FuncId, Function, LocalId, Operand, Place, Program, RuntimeFn, Stmt, Terminator};

/// Above this many functions reached, a call may release anything.
const REACHED: usize = 256;

pub(crate) fn uncounted(program: &mut Program) {
    let mut quiet = HashMap::new();
    for f in 0..program.functions.len() {
        for x in std::mem::take(&mut program.functions[f].marks.peeked) {
            let Some(gone) = pairs(program, &program.functions[f], x, &mut quiet) else { continue };
            let func = &mut program.functions[f];
            for (b, i) in gone {
                func.blocks[b].stmts.remove(i);
            }
        }
    }
}

/// The statement that counts `x` and those that give the count back, the
/// last of each block first, when nothing on any path between them may
/// release an object.
fn pairs(
    program: &Program,
    func: &Function,
    x: LocalId,
    quiet: &mut HashMap<FuncId, bool>,
) -> Option<Vec<(usize, usize)>> {
    let is = |s: &Stmt, want: RuntimeFn| {
        matches!(s, Stmt::Call { callee: Callee::Runtime(rt), args, .. } if *rt == want
            && matches!(args[..], [Operand::Copy(Place { base: Base::Local(l), offset: 0, .. })] if l == x))
    };
    let mut counts = func.blocks.iter().enumerate().flat_map(|(b, block)| {
        block.stmts.iter().enumerate().filter(|(_, s)| is(&s.kind, RuntimeFn::Retain)).map(move |(i, _)| (b, i))
    });
    let start = counts.next()?;
    if counts.next().is_some() {
        return None;
    }
    let mut gone = vec![start];
    let mut entered: HashSet<usize> = HashSet::new();
    let mut queue = vec![(start.0, start.1 + 1)];
    let go = |to: BlockId, queue: &mut Vec<(usize, usize)>, entered: &mut HashSet<usize>| {
        if entered.insert(to.0 as usize) {
            queue.push((to.0 as usize, 0));
        }
    };
    'paths: while let Some((b, from)) = queue.pop() {
        let block = &func.blocks[b];
        for (i, s) in block.stmts.iter().enumerate().skip(from) {
            if is(&s.kind, RuntimeFn::Release) {
                gone.push((b, i));
                continue 'paths;
            }
            let written = match &s.kind {
                Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. } => Some(*d),
                Stmt::Call { dest, .. } => *dest,
            };
            // Back where it was read, or a call that may release something.
            if written.is_some_and(|d| d.base == Base::Local(x)) || !calls_quiet(program, &s.kind, quiet) {
                return None;
            }
            if let Some(to) = s.unwind {
                go(to, &mut queue, &mut entered);
            }
        }
        if let Some(to) = block.unwind {
            go(to, &mut queue, &mut entered);
        }
        match &block.term {
            Terminator::Goto(to) => go(*to, &mut queue, &mut entered),
            Terminator::Branch { then, els, .. } => {
                go(*then, &mut queue, &mut entered);
                go(*els, &mut queue, &mut entered);
            }
            Terminator::Fail { .. } | Terminator::Trap { .. } if block.unwind.is_some() => {}
            Terminator::Unreachable => {}
            // Left with its count.
            _ => return None,
        }
    }
    gone.sort_by_key(|&(b, i)| (b, std::cmp::Reverse(i)));
    Some(gone)
}

/// Whether `s` releases no object, itself or by what it calls.
fn calls_quiet(program: &Program, s: &Stmt, quiet: &mut HashMap<FuncId, bool>) -> bool {
    let Stmt::Call { callee, .. } = s else { return true };
    match callee {
        Callee::Runtime(rt) => releases_none(*rt),
        Callee::Func(g) => is_quiet(program, *g, quiet),
        _ => false,
    }
}

/// Whether `f`, and every function it may call, releases no object.
fn is_quiet(program: &Program, f: FuncId, quiet: &mut HashMap<FuncId, bool>) -> bool {
    if let Some(q) = quiet.get(&f) {
        return *q;
    }
    let mut seen = HashSet::from([f]);
    let mut queue = vec![f];
    let mut ok = true;
    'all: while let Some(g) = queue.pop() {
        match quiet.get(&g) {
            Some(true) => continue,
            Some(false) => {
                ok = false;
                break;
            }
            None => {}
        }
        for s in program.functions[g.0 as usize].blocks.iter().flat_map(|b| &b.stmts) {
            let Stmt::Call { callee, .. } = &s.kind else { continue };
            match callee {
                Callee::Runtime(rt) if releases_none(*rt) => {}
                Callee::Func(h) if seen.len() < REACHED || seen.contains(h) => {
                    if seen.insert(*h) {
                        queue.push(*h);
                    }
                }
                _ => {
                    ok = false;
                    break 'all;
                }
            }
        }
    }
    if ok {
        quiet.extend(seen.into_iter().map(|g| (g, true)));
    } else {
        quiet.insert(f, false);
    }
    ok
}

/// The functions of the runtime that release no object and run no code of
/// the program. The text of a string holds no reference.
fn releases_none(rt: RuntimeFn) -> bool {
    use RuntimeFn::*;
    matches!(
        rt,
        Print
            | Concat
            | ConcatGrow
            | ConcatGrow4
            | Concat3
            | Concat4
            | FmtI64
            | FmtU64
            | FmtI64In
            | FmtU64In
            | FmtHex
            | FmtF64
            | FmtF32
            | FmtBool
            | FmtChar
            | StrEq
            | StrCmp
            | StrCount
            | StrSlice
            | StrFind
            | RemF64
            | RemF32
            | Alloc
            | Retain
            | RetainStr
            | RetainDyn
            | ReleaseStr
            | HashMix
            | HashStr
            | HashF64
            | HashSeed
            | HashFinish
            | Prefetch
            | WeakPeek
            | Identity
            | IsA
            | Poll
            | Rethrow
            | Cover
    )
}
