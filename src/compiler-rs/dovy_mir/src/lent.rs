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
//! The compiler written in Dovy has the same (`src/compiler/src/mir/lent.dovy`).
//!
//! [`Marks::peeked`]: crate::effects::Marks::peeked

use std::collections::{HashMap, HashSet};

use crate::moved::reached;
use crate::{Base, BlockId, Callee, Function, LocalId, Operand, Place, Program, RuntimeFn, Stmt, Terminator};

/// The count of one object read, and what runs while it is held.
struct Pair {
    func: usize,
    /// The statement that counts the object and those that give the count
    /// back, by block and place in it.
    stmts: Vec<At>,
    calls: Vec<usize>,
    /// The calls of the runtime that may let go of an object.
    drops: Vec<At>,
}

/// A statement: its block and its place in it.
type At = (usize, usize);

/// What may let go of an object: the pairs, by number, then the functions
/// they reach, each with those that are so because of it.
struct Reached {
    users: Vec<Vec<usize>>,
    drops: Vec<bool>,
    /// The number of each function reached.
    funcs: HashMap<usize, usize>,
    /// The pair whose release a statement is.
    paired: HashMap<(usize, At), usize>,
}

/// Takes out every pair that nothing needs. A function lets go of nothing
/// when its only releases are those of pairs that go: so all are taken to
/// go, then those with something else in between stay, then those that
/// reach one that stays, and so on. The order of the functions decides
/// nothing, and a method may call itself.
pub(crate) fn uncounted(program: &mut Program) {
    let mut all = Vec::new();
    for f in 0..program.functions.len() {
        for x in std::mem::take(&mut program.functions[f].marks.peeked) {
            all.extend(pair(&program.functions[f], f, x));
        }
    }
    if all.is_empty() {
        return;
    }
    let mut r = Reached {
        users: vec![Vec::new(); all.len()],
        drops: vec![false; all.len()],
        funcs: HashMap::new(),
        paired: HashMap::new(),
    };
    for (k, p) in all.iter().enumerate() {
        r.paired.extend(p.stmts.iter().map(|&at| ((p.func, at), k)));
    }
    let mut queue = Vec::new();
    for (k, p) in all.iter().enumerate() {
        for &at in &p.drops {
            r.drop_at(k, p.func, at);
        }
        for &g in &p.calls {
            r.call(k, g, &mut queue);
        }
    }
    while let Some(g) = queue.pop() {
        let n = r.funcs[&g];
        let func = &program.functions[g];
        for (b, (block, _)) in func.blocks.iter().zip(reached(func)).enumerate().filter(|(_, (_, r))| *r) {
            for (i, s) in block.stmts.iter().enumerate() {
                let Stmt::Call { callee, .. } = &s.kind else { continue };
                match callee {
                    Callee::Runtime(rt) if releases_none(*rt) => {}
                    Callee::Runtime(_) => r.drop_at(n, g, (b, i)),
                    Callee::Func(h) => r.call(n, h.0 as usize, &mut queue),
                    _ => r.drops[n] = true,
                }
            }
            if r.drops[n] {
                break;
            }
        }
    }
    let mut spread: Vec<usize> = (0..r.drops.len()).filter(|&n| r.drops[n]).collect();
    while let Some(n) = spread.pop() {
        for user in std::mem::take(&mut r.users[n]) {
            if !std::mem::replace(&mut r.drops[user], true) {
                spread.push(user);
            }
        }
    }
    let mut gone: Vec<(usize, At)> = Vec::new();
    for (k, p) in all.iter().enumerate() {
        if !r.drops[k] {
            gone.extend(p.stmts.iter().map(|&at| (p.func, at)));
        }
    }
    gone.sort_unstable();
    for (f, (b, i)) in gone.into_iter().rev() {
        program.functions[f].blocks[b].stmts.remove(i);
    }
}

impl Reached {
    /// `n` has the statement `at` of `f`, which lets go of an object unless
    /// it is of a pair that goes.
    fn drop_at(&mut self, n: usize, f: usize, at: At) {
        match self.paired.get(&(f, at)) {
            Some(&k) => self.users[k].push(n),
            None => self.drops[n] = true,
        }
    }

    /// `n` calls the function `g`.
    fn call(&mut self, n: usize, g: usize, queue: &mut Vec<usize>) {
        let next = self.drops.len();
        let at = *self.funcs.entry(g).or_insert(next);
        if at == next {
            self.users.push(Vec::new());
            self.drops.push(false);
            queue.push(g);
        }
        self.users[at].push(n);
    }
}

/// The count of the object in the local `x` of the function `f`, with what
/// runs on every path from it to the statements that give it back; none
/// when a path leaves with the count, or when something that is not known
/// runs.
fn pair(func: &Function, f: usize, x: LocalId) -> Option<Pair> {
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
    let mut out = Pair { func: f, stmts: vec![start], calls: Vec::new(), drops: Vec::new() };
    let mut entered: HashSet<usize> = HashSet::new();
    let mut queue = vec![(start.0, start.1 + 1)];
    let go = |to: BlockId, queue: &mut Vec<At>, entered: &mut HashSet<usize>| {
        if entered.insert(to.0 as usize) {
            queue.push((to.0 as usize, 0));
        }
    };
    'paths: while let Some((b, from)) = queue.pop() {
        let block = &func.blocks[b];
        for (i, s) in block.stmts.iter().enumerate().skip(from) {
            if is(&s.kind, RuntimeFn::Release) {
                out.stmts.push((b, i));
                continue 'paths;
            }
            let written = match &s.kind {
                Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. } => Some(*d),
                Stmt::Call { dest, .. } => *dest,
            };
            // Back where it was read.
            if written.is_some_and(|d| d.base == Base::Local(x)) {
                return None;
            }
            if let Stmt::Call { callee, .. } = &s.kind {
                match callee {
                    Callee::Runtime(rt) if releases_none(*rt) => {}
                    Callee::Runtime(_) => out.drops.push((b, i)),
                    Callee::Func(g) => out.calls.push(g.0 as usize),
                    _ => return None,
                }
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
    Some(out)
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
