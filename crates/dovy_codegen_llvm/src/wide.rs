// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Functions compiled twice for x86-64 (chapter 27.4): for the processor
//! every such machine has, whose vectors hold two `f64`, and for one with
//! AVX2, whose vectors hold four. A small function under the name of the
//! two asks the runtime which it is at each call, and goes there.
//!
//! It is worth its second copy where LLVM will compute several turns of a
//! loop at once and the loop runs often: a loop inside another one, whose
//! turn computes floats and stores them, and calls nothing. So is a loop
//! that adds products of bytes with `dotAccumulate` (27.5), 32 bytes or
//! more at once.

use dovy_mir::{Base, BinOp, Callee, FuncId, Function, MTy, Num, Rvalue, Stmt, Terminator};

/// Whether the processor has AVX2, FMA and BMI, set before `main`.
pub const FLAG: &str = "dovy_rt_wide";

/// The features of the second copy.
pub const FEATURES: &str = "+avx,+avx2,+bmi,+bmi2,+fma,+lzcnt,+popcnt,+sse3,+sse4.1,+sse4.2,+ssse3";

/// Whether `func` has a loop worth compiling twice; `dots` says which
/// functions it calls are `dotAccumulate` with a form for AVX2.
pub fn worth(func: &Function, dots: impl Fn(FuncId) -> bool) -> bool {
    let float = |t: MTy| matches!(t, MTy::F32 | MTy::F64);
    // What each block has: arithmetic on floats, a float stored, a call.
    let mut computes = vec![false; func.blocks.len()];
    let mut stores = vec![false; func.blocks.len()];
    let mut calls = vec![false; func.blocks.len()];
    let mut adds = vec![false; func.blocks.len()];
    for (i, b) in func.blocks.iter().enumerate() {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(dst, rv) => {
                    stores[i] |= matches!(dst.base, Base::Deref(_)) && float(dst.ty);
                    computes[i] |= matches!(
                        rv,
                        Rvalue::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, Num::Float { .. }, ..)
                    );
                }
                Stmt::Copy { .. } => {}
                Stmt::Call { callee, .. } => {
                    calls[i] = true;
                    adds[i] |= matches!(callee, Callee::Func(f) if dots(*f));
                }
            }
        }
    }
    let dots = adds.contains(&true);
    if !dots && (!computes.contains(&true) || !stores.contains(&true)) {
        return false;
    }
    let loops = loops(func);
    if dots && loops.iter().any(|(_, own)| own.iter().zip(&adds).any(|(o, a)| *o && *a)) {
        return true;
    }
    loops.iter().enumerate().any(|(i, (_, own))| {
        let has = |what: &[bool]| own.iter().zip(what).any(|(o, w)| *o && *w);
        let inside = |(j, (head, _)): (usize, &(usize, Vec<bool>))| j != i && own[*head];
        let around = |(j, (_, of)): (usize, &(usize, Vec<bool>))| j != i && of[loops[i].0];
        has(&computes)
            && has(&stores)
            && !has(&calls)
            && !loops.iter().enumerate().any(inside)
            && loops.iter().enumerate().any(around)
    })
}

/// The loops of `func`: the block each starts at, and which blocks are in
/// it.
fn loops(func: &Function) -> Vec<(usize, Vec<bool>)> {
    let n = func.blocks.len();
    let next = |b: usize| -> [Option<usize>; 2] {
        match func.blocks[b].term {
            Terminator::Goto(t) => [Some(t.0 as usize), None],
            Terminator::Branch { then, els, .. } => [Some(then.0 as usize), Some(els.0 as usize)],
            _ => [None, None],
        }
    };
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); n];
    // 1: on the way from the entry; 2: done.
    let mut state = vec![0u8; n];
    let mut found: Vec<(usize, Vec<bool>)> = Vec::new();
    let mut ends: Vec<(usize, usize)> = Vec::new();
    let mut way: Vec<(usize, usize)> = vec![(0, 0)];
    state[0] = 1;
    while let Some((b, k)) = way.pop() {
        if k == 2 {
            state[b] = 2;
            continue;
        }
        way.push((b, k + 1));
        let Some(t) = next(b)[k] else { continue };
        before[t].push(b);
        match state[t] {
            0 => {
                state[t] = 1;
                way.push((t, 0));
            }
            1 => ends.push((b, t)),
            _ => {}
        }
    }
    for (end, head) in ends {
        let at = match found.iter().position(|(h, _)| *h == head) {
            Some(at) => at,
            None => {
                let mut own = vec![false; n];
                own[head] = true;
                found.push((head, own));
                found.len() - 1
            }
        };
        let own = &mut found[at].1;
        let mut left = vec![end];
        while let Some(b) = left.pop() {
            if !own[b] {
                own[b] = true;
                left.extend(&before[b]);
            }
        }
    }
    found
}
