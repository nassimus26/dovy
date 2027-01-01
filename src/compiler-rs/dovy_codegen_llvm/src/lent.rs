// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Values larger than a register, given to a function by address. A value
//! is its own: what the function reads must not change when the caller's
//! variable does, or the element of a list it came from. One copy is
//! enough for that, and none where nothing can change it: a function that
//! only reads such a parameter reads it where the caller has it, and each
//! caller gives it a value that nothing changes until the call returns, a
//! copy only where it can't tell.

use dovy_mir::{Abi, Base, Callee, Const, FuncId, Function, Operand, Place, Program, RuntimeFn, Rvalue, Stmt};

/// Every operand of `func` but the arguments of its calls, and those with
/// the call and their number.
fn each_operand(func: &Function, mut f: impl FnMut(&Operand, Option<(&Callee, usize)>)) {
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        operands(&s.kind, &mut f);
    }
}

/// [`each_operand`] of one statement.
fn operands(stmt: &Stmt, mut f: impl FnMut(&Operand, Option<(&Callee, usize)>)) {
    match stmt {
        Stmt::Assign(_, rv) => match rv {
            Rvalue::Use(a) | Rvalue::Splat(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => f(a, None),
            Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                f(a, None);
                f(b, None);
            }
            Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                f(a, None);
                f(b, None);
                f(c, None);
            }
        },
        Stmt::Copy { .. } => {}
        Stmt::Call { callee, args, .. } => {
            for (i, a) in args.iter().enumerate() {
                f(a, Some((callee, i)));
            }
        }
    }
}

/// Whether the argument `i` of a call of `g` is a value given by address,
/// and not the address of what `g` changes.
fn by_value(program: &Program, g: FuncId, i: usize) -> bool {
    let g = program.function(g);
    g.params.get(i).is_some_and(|p| g.locals[p.0 as usize].is_agg())
}

/// The parameters of each function of `program`, by number, that it reads
/// where the caller has them. None of a function whose address the
/// program takes: a caller through the address does not know it.
pub fn params(program: &Program) -> Vec<Vec<bool>> {
    let mut named = vec![false; program.functions.len()];
    let mut name = |g: FuncId| named[g.0 as usize] = true;
    program.entry.into_iter().chain(program.exports.iter().map(|e| e.func)).for_each(&mut name);
    program.vtables.iter().flat_map(|v| &v.funcs).copied().for_each(&mut name);
    for t in &program.type_infos {
        [t.drop, t.trace, t.close].into_iter().flatten().for_each(&mut name);
        for m in &t.methods {
            if let dovy_mir::TableEntry::Func(g) = m {
                name(*g);
            }
        }
    }
    for f in &program.functions {
        each_operand(f, |o, _| {
            if let Operand::Const(Const::FuncAddr(g)) = o {
                name(*g);
            }
        });
    }
    let of = |(i, f): (usize, &Function)| {
        let mut kept: Vec<bool> = f.params.iter().map(|p| f.locals[p.0 as usize].is_agg()).collect();
        if named[i] || f.abi != Abi::Dovy || f.idiom.is_some() || !kept.contains(&true) {
            return Vec::new();
        }
        let only_read = only_read(program, f);
        for (k, p) in kept.iter_mut().zip(&f.params) {
            *k &= only_read[p.0 as usize];
        }
        kept
    };
    program.functions.iter().enumerate().map(of).collect()
}

/// The locals of `func` that it never writes, nor gives to what could.
fn only_read(program: &Program, func: &Function) -> Vec<bool> {
    let mut kept = vec![true; func.locals.len()];
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        let dst = match &s.kind {
            Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => Some(dst),
            Stmt::Call { dest, .. } => dest.as_ref(),
        };
        if let Some(Base::Local(l)) = dst.map(|d| d.base) {
            kept[l.0 as usize] = false;
        }
    }
    each_operand(func, |o, call| {
        if let Operand::Addr(p) = o
            && let Base::Local(l) = p.base
            && !matches!(call, Some((Callee::Func(g), i)) if by_value(program, *g, i))
            && !matches!(call, Some((Callee::Runtime(rt), i)) if reads_text(*rt, i))
        {
            kept[l.0 as usize] = false;
        }
    });
    kept
}

/// The bytes of a parameter without references, such as a point, that is
/// copied when its function starts, if a loop reads it: its parts then stay in registers, where the loop would
/// load them at each turn, two at once from where the caller has just
/// stored them one by one, which the processor waits for.
pub const SHORT: u32 = 32;

/// The locals that a loop of `func` reads, or gives to a function by
/// address.
pub fn looped(func: &Function) -> Vec<bool> {
    let mut out = vec![false; func.locals.len()];
    let loops = super::wide::loops(func);
    let mut read = |o: &Operand| {
        if let Operand::Copy(p) | Operand::Addr(p) = o
            && let Base::Local(l) = p.base
        {
            out[l.0 as usize] = true;
        }
    };
    for (_, b) in func.blocks.iter().enumerate().filter(|(i, _)| loops.iter().any(|(_, own)| own[*i])) {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Copy { src, .. } => read(&Operand::Copy(*src)),
                _ => operands(&s.kind, |o, _| read(o)),
            }
        }
    }
    out
}

/// Whether argument `i` of the runtime function `rt` is a text it only
/// reads: a function that gives its own parameter there needs no copy of
/// it. One made for the call was often stored a word at a time just before,
/// and a copy that reads both words at once waits until they have left the
/// store buffer.
fn reads_text(rt: RuntimeFn, i: usize) -> bool {
    use RuntimeFn as R;
    match rt {
        R::Print | R::PrintError | R::StrCount | R::StrAsciiState | R::StrToFloat | R::HashStr => i == 0,
        R::StrEq | R::StrCmp | R::StrFind | R::StrCuts | R::StrHasAt => i < 2,
        R::AppendText | R::StrSlice | R::StrAsciiCase => i == 1,
        R::Concat | R::Concat3 | R::Concat4 | R::ConcatGrow | R::ConcatGrow4 => i > 0,
        _ => false,
    }
}

/// Whether the runtime function `rt`, which makes, joins, compares or
/// writes texts, or gives a list room, keeps no address it is given.
fn forgets(rt: RuntimeFn) -> bool {
    use RuntimeFn as R;
    matches!(
        rt,
        R::ListReserve
            | R::Print
            | R::PrintError
            | R::Concat
            | R::Concat3
            | R::Concat4
            | R::ConcatGrow
            | R::ConcatGrow4
            | R::FmtI64
            | R::FmtU64
            | R::FmtI64In
            | R::FmtU64In
            | R::FmtHex
            | R::FmtF64
            | R::FmtF32
            | R::FmtBool
            | R::FmtChar
            | R::StrEq
            | R::StrCmp
            | R::StrCount
            | R::StrSlice
            | R::StrFind
            | R::StrFromBytes
            | R::StrToFloat
            | R::HashStr
            | R::AppendText
            | R::StrCuts
            | R::StrHasAt
            | R::StrAsciiState
            | R::StrAsciiCase
    )
}

/// The locals of `func` that only it changes, and the functions it gives
/// their addresses to, until they return: nothing keeps the address.
pub fn own(func: &Function) -> Vec<bool> {
    let mut own = vec![true; func.locals.len()];
    each_operand(func, |o, call| {
        if let Operand::Addr(p) = o
            && let Base::Local(l) = p.base
            && !matches!(call, Some((Callee::Func(_), _)))
            && !matches!(call, Some((Callee::Runtime(rt), _)) if forgets(*rt))
        {
            own[l.0 as usize] = false;
        }
    });
    own
}

/// Whether nothing can change the value that the call gives as argument
/// `i` before it returns: it is in a local of the caller's own, which the
/// call neither changes nor writes its result to.
pub fn still(program: &Program, own: &[bool], callee: FuncId, dest: Option<Place>, args: &[Operand], i: usize) -> bool {
    let local = |o: &Operand| match o {
        Operand::Addr(p) => match p.base {
            Base::Local(l) => Some(l),
            Base::Deref(_) => None,
        },
        _ => None,
    };
    let Some(l) = local(&args[i]) else { return false };
    own[l.0 as usize]
        && dest.is_none_or(|d| d.base != Base::Local(l))
        && args.iter().enumerate().all(|(j, a)| local(a) != Some(l) || by_value(program, callee, j))
}
