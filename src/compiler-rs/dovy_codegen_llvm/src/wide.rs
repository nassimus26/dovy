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
//! that works on `Simd` values of 32 bytes or more or adds products with
//! one rounding (27.5), which takes a call for each number without FMA,
//! and an innermost loop with products of 32 bits.

use dovy_mir::{Base, BinOp, Callee, FuncId, Function, Inline, MTy, Num, Operand, RuntimeFn, Rvalue, Stmt, Terminator};

/// Whether the processor has AVX2, FMA and BMI, set before `main`.
pub const FLAG: &str = "dovy_rt_wide";

/// The features of the second copy.
pub const FEATURES: &str = "+avx,+avx2,+bmi,+bmi2,+fma,+lzcnt,+popcnt,+sse3,+sse4.1,+sse4.2,+ssse3";

/// The most statements of a function that LLVM surely compiles where it is
/// called.
const SHORT: usize = 8;

/// Whether the assignment `dst = rv` computes 32 bytes or more at once, or
/// a product and a sum with one rounding.
fn gains(dst: MTy, rv: &Rvalue) -> bool {
    matches!(rv, Rvalue::Fma(..)) || matches!(dst, MTy::Vec(lane, n) if lane.size() * u32::from(n) >= 32)
}

/// Whether `rv` is a product of two variables in 32 bits that wraps: every
/// x86-64 processor takes it for two lanes at a time, one with AVX2 for
/// eight.
fn product(rv: &Rvalue) -> bool {
    let varies = |o: &Operand| !matches!(o, Operand::Const(_));
    matches!(rv, Rvalue::Bin(BinOp::MulWrap, Num::Int { bits: 32, .. }, a, b, _) if varies(a) && varies(b))
}

/// What a function does where a loop calls it.
#[derive(Default)]
pub struct Called {
    /// It computes 32 bytes or more at once.
    pub vectors: bool,
    /// It has a product of 32 bits.
    pub products: bool,
    /// It is compiled where it is called, and calls nothing itself.
    pub part: bool,
}

/// Whether `func` is compiled where it is called: it must be, or it is so
/// short that LLVM does it, such as `wrappingMul`.
pub fn placed(func: &Function) -> bool {
    let stmts = || func.blocks.iter().flat_map(|b| &b.stmts);
    match func.inline {
        Inline::Always => true,
        Inline::Default => stmts().count() <= SHORT && !stmts().any(|s| matches!(s.kind, Stmt::Call { .. })),
        _ => false,
    }
}

/// What `func`, which is compiled where it is called, does there.
pub fn called(func: &Function) -> Called {
    let mut found = Called { part: true, ..Called::default() };
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(dst, rv) => {
                found.vectors |= gains(dst.ty, rv);
                found.products |= product(rv);
            }
            Stmt::Copy { .. } => {}
            Stmt::Call { .. } => found.part = false,
        }
    }
    found
}

/// Whether `func` has a loop worth compiling twice; `does` says what the
/// functions it calls do.
pub fn worth(func: &Function, does: impl Fn(FuncId) -> Called) -> bool {
    let float = |t: MTy| matches!(t, MTy::F32 | MTy::F64);
    // What each block has: arithmetic on floats, a float stored, a call,
    // vectors, products of 32 bits.
    let mut computes = vec![false; func.blocks.len()];
    let mut stores = vec![false; func.blocks.len()];
    let mut calls = vec![false; func.blocks.len()];
    // A call that stays one.
    let mut leaves = vec![false; func.blocks.len()];
    let mut adds = vec![false; func.blocks.len()];
    let mut products = vec![false; func.blocks.len()];
    for (i, b) in func.blocks.iter().enumerate() {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(dst, rv) => {
                    adds[i] |= gains(dst.ty, rv);
                    products[i] |= product(rv);
                    stores[i] |= matches!(dst.base, Base::Deref(_)) && float(dst.ty);
                    computes[i] |= matches!(
                        rv,
                        Rvalue::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, Num::Float { .. }, ..)
                    );
                }
                Stmt::Copy { .. } => {}
                Stmt::Call { callee, .. } => {
                    let of = match callee {
                        Callee::Func(f) => does(*f),
                        _ => Called::default(),
                    };
                    calls[i] = true;
                    leaves[i] |= !of.part;
                    adds[i] |= of.vectors;
                    products[i] |= of.products;
                }
            }
        }
    }
    let vectors = adds.contains(&true);
    if !vectors && !products.contains(&true) && (!computes.contains(&true) || !stores.contains(&true)) {
        return false;
    }
    let loops = loops(func);
    if vectors && loops.iter().any(|(_, own)| own.iter().zip(&adds).any(|(o, a)| *o && *a)) {
        return true;
    }
    loops.iter().enumerate().any(|(i, (_, own))| {
        let has = |what: &[bool]| own.iter().zip(what).any(|(o, w)| *o && *w);
        let inside = |(j, (head, _)): (usize, &(usize, Vec<bool>))| j != i && own[*head];
        let around = |(j, (_, of)): (usize, &(usize, Vec<bool>))| j != i && of[loops[i].0];
        let integers = has(&products) && !has(&leaves);
        let floats = has(&computes) && has(&stores) && !has(&calls) && loops.iter().enumerate().any(around);
        (integers || floats) && !loops.iter().enumerate().any(inside)
    })
}

/// The statements of a function that counts references in place everywhere:
/// a longer one does it in its loops.
const LONG: usize = 100;

/// Whether `rt` counts a reference of a block, a string or a trait's value.
pub fn counts(rt: RuntimeFn) -> bool {
    use RuntimeFn::{Release, ReleaseDyn, ReleaseInto, ReleaseStr, Retain, RetainDyn, RetainStr};
    matches!(rt, Retain | RetainStr | RetainDyn | Release | ReleaseInto | ReleaseStr | ReleaseDyn)
}

/// Whether `symbol` is of a function of the prelude's `List`, by its
/// parts: each is its length, then its letters.
pub fn of_list(symbol: &str) -> bool {
    let Some(mut rest) = symbol.strip_prefix("_DV") else { return false };
    loop {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let Ok(n) = rest[..digits].parse::<usize>() else { return false };
        let Some(part) = rest.get(digits..digits + n) else { return false };
        rest = &rest[digits + n..];
        if part == "List" {
            return rest.starts_with(|c: char| c.is_ascii_digit());
        }
    }
}

/// The blocks of `func` that call the runtime to count a reference, where
/// others change the count in place: a failure's way out, and what a long
/// function, or the one the program starts with (`once`), does outside its
/// loops. A count written in place is many times
/// the code of a call: with all of them in place, a server took half as
/// long again to optimize, and its machine code was 8 MB instead of 5.
pub fn seldom(func: &Function, once: bool) -> Vec<bool> {
    let n = func.blocks.len();
    let mut out = vec![true; n];
    let mut left = vec![0];
    while let Some(b) = left.pop() {
        if !std::mem::replace(&mut out[b], false) {
            continue;
        }
        match func.blocks[b].term {
            Terminator::Goto(t) => left.push(t.0 as usize),
            Terminator::Branch { then, els, .. } => left.extend([then.0 as usize, els.0 as usize]),
            _ => {}
        }
    }
    if once || func.blocks.iter().map(|b| b.stmts.len()).sum::<usize>() > LONG {
        let loops = loops(func);
        for (b, called) in out.iter_mut().enumerate() {
            *called |= !loops.iter().any(|(_, own)| own[b]);
        }
    }
    out
}

/// The loops of `func`: the block each starts at, and which blocks are in
/// it.
pub fn loops(func: &Function) -> Vec<(usize, Vec<bool>)> {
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
