// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@NoAlloc` and `@NoFail` (chapter 11.6), proved on the lowered program.
//!
//! A function marked `@NoAlloc` must not allocate on Dovy's heap, through
//! any call it may make; one marked `@NoFail` must not fail. Both are
//! inferred over the MIR, after lowering, because that is where what a
//! function does is explicit: an allocation is a call of a runtime
//! function that makes a block (a string, a list's room, an instance, a
//! closure, a fiber), and a failure is a `fail`, a failed check (an
//! overflow, a division by zero, an index out of range, a lossy
//! conversion, a requirement or an assertion) or a runtime function that
//! raises one. Checks the lowering proved away (indices proven in range,
//! sums of elements proven not to overflow) are not in the MIR, so they
//! do not count.
//!
//! What is not known counts against the function: a call through a
//! function value or a method table may run anything. A C function
//! neither allocates on Dovy's heap nor fails; giving up a reference
//! frees memory and allocates nothing.
//!
//! The error names the path, as `@NoSuspend`'s does:
//! `` `mix` is `@NoFail`, but may fail: mix → scale → an integer overflow (main.dovy:12) ``.
//!
//! The compiler written in Dovy has the same pass (`compiler/src/mir/effects.dovy`).

use std::collections::{HashMap, HashSet};

use crate::{BinOp, Callee, Const, FuncId, Num, Operand, Program, RuntimeFn, Rvalue, Stmt, Terminator, TrapKind, UnOp};

/// The two effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    Alloc,
    Fail,
}

impl Effect {
    pub fn annotation(self) -> &'static str {
        match self {
            Effect::Alloc => "NoAlloc",
            Effect::Fail => "NoFail",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Effect::Alloc => "allocate",
            Effect::Fail => "fail",
        }
    }
}

/// A function that breaks its mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breach {
    pub func: FuncId,
    pub effect: Effect,
    /// `` `f` is `@NoAlloc`, but may allocate: f → g → ... ``
    pub message: String,
    pub help: String,
}

/// Why a function may have an effect: the first thing found.
#[derive(Debug, Clone)]
enum Why {
    Here(String),
    Via(FuncId),
}

/// The breaches of the program's marked functions, one per function and
/// effect, in the order of the functions. Instances of one generic
/// function share its position and are reported once.
pub fn check(program: &Program) -> Vec<Breach> {
    let mut out = Vec::new();
    for effect in [Effect::Alloc, Effect::Fail] {
        let marked: Vec<FuncId> = program
            .functions
            .iter()
            .enumerate()
            .filter(|(_, f)| match effect {
                Effect::Alloc => f.no_alloc,
                Effect::Fail => f.no_fail,
            })
            .map(|(i, _)| FuncId(i as u32))
            .collect();
        if marked.is_empty() {
            continue;
        }
        let why = solve(program, effect);
        for f in marked {
            if why.contains_key(&f) {
                let name = &program.functions[f.0 as usize].name;
                out.push(Breach {
                    func: f,
                    effect,
                    message: format!(
                        "`{name}` is `@{}`, but may {}: {}",
                        effect.annotation(),
                        effect.verb(),
                        path(program, &why, f)
                    ),
                    help: match effect {
                        Effect::Alloc => "move what allocates out of it, or remove `@NoAlloc`".to_string(),
                        Effect::Fail => "handle the case that fails (or use `wrappingAdd` and the like for arithmetic), or remove `@NoFail`".to_string(),
                    },
                });
            }
        }
    }
    out.sort_by_key(|b| (b.func.0, b.effect));
    // Instances of one generic function: one breach for each place.
    let mut seen = std::collections::HashSet::new();
    out.retain(|b| {
        let loc = program.functions[b.func.0 as usize].loc;
        seen.insert((loc.file, loc.line, loc.col, b.effect))
    });
    out
}

/// `f → g → what`.
fn path(program: &Program, why: &HashMap<FuncId, Why>, f: FuncId) -> String {
    let mut parts = vec![program.functions[f.0 as usize].name.clone()];
    let mut at = f;
    let mut seen = std::collections::HashSet::new();
    while seen.insert(at) {
        match &why[&at] {
            Why::Here(what) => {
                parts.push(what.clone());
                break;
            }
            Why::Via(g) => {
                parts.push(program.functions[g.0 as usize].name.clone());
                at = *g;
            }
        }
    }
    parts.join(" → ")
}

/// Every function that may have the effect, with why, to a fixed point
/// over the calls.
fn solve(program: &Program, effect: Effect) -> HashMap<FuncId, Why> {
    let mut why: HashMap<FuncId, Why> = HashMap::new();
    let mut calls: Vec<Vec<FuncId>> = Vec::with_capacity(program.functions.len());
    for (i, f) in program.functions.iter().enumerate() {
        let mut callees = Vec::new();
        let mut here: Option<String> = None;
        let steps = if effect == Effect::Fail { counted_steps(f) } else { HashSet::new() };
        for (b, block) in f.blocks.iter().enumerate() {
            for (k, s) in block.stmts.iter().enumerate() {
                let at = || at(program, s.loc);
                match &s.kind {
                    Stmt::Call { callee, .. } => match callee {
                        Callee::Func(g) => callees.push(*g),
                        Callee::Runtime(rt) => {
                            if here.is_none()
                                && let Some(what) = runtime(*rt, effect)
                            {
                                here = Some(format!("{what} ({})", at()));
                            }
                        }
                        Callee::Indirect(_) => {
                            if here.is_none() {
                                here = Some(format!("a call through a function value or method table ({})", at()));
                            }
                        }
                        Callee::IndirectC(_) | Callee::Foreign(_) | Callee::ForeignPtr(..) => {}
                    },
                    Stmt::Assign(_, rv) if effect == Effect::Fail && here.is_none() && !steps.contains(&(b, k)) => {
                        if let Some(what) = failing(rv) {
                            here = Some(format!("{what} ({})", at()));
                        }
                    }
                    _ => {}
                }
            }
            if effect == Effect::Fail && here.is_none() {
                match &block.term {
                    Terminator::Fail { .. } => here = Some(format!("`fail` ({})", at(program, block.term_loc))),
                    Terminator::Trap { kind, .. } => {
                        here = Some(format!("{} ({})", trap(*kind), at(program, block.term_loc)))
                    }
                    _ => {}
                }
            }
        }
        callees.sort_by_key(|g| g.0);
        callees.dedup();
        if let Some(w) = here {
            why.insert(FuncId(i as u32), Why::Here(w));
        }
        calls.push(callees);
    }
    loop {
        let mut changed = false;
        for (i, callees) in calls.iter().enumerate() {
            let f = FuncId(i as u32);
            if why.contains_key(&f) {
                continue;
            }
            if let Some(g) = callees.iter().find(|g| why.contains_key(g)) {
                why.insert(f, Why::Via(*g));
                changed = true;
            }
        }
        if !changed {
            return why;
        }
    }
}

/// `file:line` of a position.
fn at(program: &Program, loc: crate::Loc) -> String {
    let file = program.files.get(loc.file as usize).map_or("?", |f| f.display.as_str());
    format!("{file}:{}", loc.line)
}

fn trap(kind: TrapKind) -> &'static str {
    match kind {
        TrapKind::Overflow => "an integer overflow",
        TrapKind::DivideByZero => "a division by zero",
        TrapKind::ShiftOutOfRange => "a shift out of range",
        TrapKind::LossyConversion => "a lossy conversion",
        TrapKind::NegativeExponent => "a negative exponent",
        TrapKind::Requirement => "a failed `require`",
        TrapKind::Assertion => "a failed `assert`",
        TrapKind::IndexOutOfRange => "an index out of range",
    }
}

/// What an operation that may fail is.
fn failing(rv: &Rvalue) -> Option<&'static str> {
    match rv {
        Rvalue::Bin(op, Num::Int { .. }, ..) => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => Some("an integer overflow"),
            // A constant divisor other than 0 and -1 cannot fail, nor a
            // constant shift below the width.
            BinOp::Div | BinOp::Rem => match rv {
                Rvalue::Bin(_, _, _, Operand::Const(Const::Int(d, _)), _) if *d != 0 && *d != -1 => None,
                _ => Some("a division by zero or overflow"),
            },
            BinOp::Shl | BinOp::Shr => match rv {
                Rvalue::Bin(_, Num::Int { bits, .. }, _, Operand::Const(Const::Int(n, _)), _)
                    if *n >= 0 && *n < i64::from(*bits) =>
                {
                    None
                }
                _ => Some("a shift out of range"),
            },
            _ => None,
        },
        Rvalue::Un(UnOp::Neg, Num::Int { signed: true, .. }, ..) => Some("an integer overflow"),
        Rvalue::Cast { from, to, .. } => (!holds(*from, *to)).then_some("a lossy conversion"),
        _ => None,
    }
}

/// Whether every value of `from` converts to `to` without failing.
fn holds(from: Num, to: Num) -> bool {
    match (from, to) {
        (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
            (fs == ts && tb >= fb) || (!fs && ts && tb > fb)
        }
        // An integer of up to 64 bits is never too large for a float of
        // 32 bits or more; a float only for a float at least as wide.
        (Num::Int { .. }, Num::Float { .. }) => true,
        (Num::Float { bits: fb }, Num::Float { bits: tb }) => tb >= fb,
        (Num::Half { .. }, Num::Float { .. }) => true,
        (Num::Half { brain: a }, Num::Half { brain: b }) => a == b,
        _ => false,
    }
}

/// What a runtime function does that has the effect, or `None` when it
/// cannot. Functions not known to be free of it count as having it.
fn runtime(rt: RuntimeFn, effect: Effect) -> Option<&'static str> {
    use RuntimeFn::*;
    match effect {
        Effect::Alloc => match rt {
            Print | FmtI64In | FmtU64In | FfiCall | CMark | BufferHold | BufferRelease | DedicatedEnter
            | DedicatedLeave | CRelease | CallbackEnter | CallbackLeave | CallbackFailed | F16ToF32 | Bf16ToF32
            | F32ToF16 | F32ToBf16 | F64ToF16 | F64ToBf16 | StrEq | StrCmp | StrCount | StrFind | StrAsciiState
            | SortStrs | CompareBytes | AppendWords | AddBytes | Crc32c | Prefetch | OrderStrs | StrCuts
            | SplitInto | Rehash | StrToFloat | CopyBytes | RemF64 | RemF32 | Retain | Release | ReleaseInto
            | ReleaseExact | RetainStr | ReleaseStr | RetainDyn | ReleaseDyn | HashMix | HashStr | HashF64
            | HashSeed | HashFinish | WeakRelease | WeakLoad | CatchEnter | CatchLeave | MonitorEnter | MonitorExit
            | MonitorEnterPair | MonitorExitPair | Rethrow | CheckCancelled | IsTimeout | Now | WallNow | CpuNow
            | ArgCount | SetExitStatus | PrintError | ErrStart | ErrPass | FsStatus | ContextGet | FiberScopeGet
            | IsA | Poll | MainEnd | Cover | AtomicLoad | AtomicStore | AtomicSwap | AtomicCas | AtomicAdd
            | EpochEnter | EpochLeave | Stripe | OnceBegin | OnceDone | OnceFailed | OnceValue => None,
            Concat | ConcatGrow | ConcatGrow4 | Concat3 | Concat4 | FmtI64 | FmtU64 | FmtHex | FmtF64 | FmtF32
            | FmtF16 | FmtBf16 | FmtBool | FmtChar | StrSlice | StrFromBytes | StrAsciiCase | ToC | FromC => {
                Some("a new string")
            }
            Alloc => Some("a new block"),
            ListReserve | AppendBytes => Some("a list's room growing"),
            FiberStart => Some("a new task"),
            _ => Some("a runtime function that allocates"),
        },
        // The runtime functions that raise a failure: a failure raised
        // again, and a cancellation seen while parked.
        Effect::Fail => match rt {
            Rethrow => Some("a failure raised again"),
            _ if rt.raises() => Some("a cancellation"),
            _ => None,
        },
    }
}

/// The statements of `f` that add one to a counter just tested to be
/// below something, `i = i + 1` after `i < n` held, on the same type:
/// the sum is at most the largest value, so the check cannot fail. The
/// loops the compiler writes over ranges, lists and strings step so.
///
/// Facts `i < something` flow forward over the blocks, kept where every
/// path into a block has them; an assignment to `i` ends its fact. Only
/// locals whose address is never taken qualify, so nothing else writes
/// them. A block a failure enters starts with no facts.
fn counted_steps(f: &crate::Function) -> HashSet<(usize, usize)> {
    use crate::{Base, LocalId, Place};
    type Facts = Vec<(LocalId, Num)>;
    let scalar = |p: &Place| match p.base {
        Base::Local(l) if p.offset == 0 => Some(l),
        _ => None,
    };
    let mut taken: HashSet<LocalId> = HashSet::new();
    let mut note = |o: &Operand| {
        if let Operand::Addr(p) = o
            && let Base::Local(l) = p.base
        {
            taken.insert(l);
        }
    };
    let mut handlers: HashSet<usize> = HashSet::new();
    for block in &f.blocks {
        handlers.extend(block.unwind.map(|b| b.0 as usize));
        for s in &block.stmts {
            handlers.extend(s.unwind.map(|b| b.0 as usize));
            match &s.kind {
                Stmt::Assign(_, rv) => match rv {
                    Rvalue::Use(a) | Rvalue::Splat(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => {
                        note(a)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                        note(a);
                        note(b);
                    }
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        note(a);
                        note(b);
                        note(c);
                    }
                },
                Stmt::Call { args, .. } => args.iter().for_each(&mut note),
                Stmt::Copy { .. } => {}
            }
        }
        if let Terminator::Branch { cond, .. } = &block.term {
            note(cond);
        }
    }
    // A step `i = i + 1` on `num`: the counter.
    let step = |s: &Stmt| match s {
        Stmt::Assign(
            dst,
            Rvalue::Bin(BinOp::Add, num @ Num::Int { .. }, Operand::Copy(a), Operand::Const(Const::Int(1, _)), _),
        ) if scalar(dst).is_some() && scalar(dst) == scalar(a) => scalar(dst).map(|l| (l, *num)),
        _ => None,
    };
    // The block's statements under the facts at its start: the steps
    // proven, and the facts at its end with the condition the branch
    // tests, when it is a test `i < n` made in the block.
    let walk = |b: usize, mut facts: Facts, proven: &mut Vec<usize>| -> (Facts, Option<(LocalId, Num)>) {
        let mut tests: Vec<(LocalId, (LocalId, Num))> = Vec::new();
        for (k, s) in f.blocks[b].stmts.iter().enumerate() {
            if let Some(fact) = step(&s.kind)
                && facts.contains(&fact)
            {
                proven.push(k);
            }
            let written = match &s.kind {
                Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => Some(dst.base),
                Stmt::Call { dest, .. } => dest.map(|d| d.base),
            };
            if let Some(Base::Local(l)) = written {
                facts.retain(|(i, _)| *i != l);
                tests.retain(|(c, (i, _))| *c != l && *i != l);
            }
            if let Stmt::Assign(dst, Rvalue::Bin(BinOp::Lt, num @ Num::Int { .. }, Operand::Copy(a), _, _)) = &s.kind
                && let (Some(c), Some(i)) = (scalar(dst), scalar(a))
                && !taken.contains(&i)
            {
                tests.push((c, (i, *num)));
            }
        }
        let tested = match &f.blocks[b].term {
            Terminator::Branch { cond: Operand::Copy(p), .. } => {
                scalar(p).and_then(|c| tests.iter().find(|(t, _)| *t == c).map(|(_, fact)| *fact))
            }
            _ => None,
        };
        (facts, tested)
    };
    let n = f.blocks.len();
    let mut at_start: Vec<Option<Facts>> = vec![None; n];
    if n > 0 {
        at_start[0] = Some(Vec::new());
    }
    for h in &handlers {
        if *h < n {
            at_start[*h] = Some(Vec::new());
        }
    }
    let mut queue: Vec<usize> = (0..n).filter(|b| at_start[*b].is_some()).collect();
    while let Some(b) = queue.pop() {
        let Some(facts) = at_start[b].clone() else { continue };
        let (out, tested) = walk(b, facts, &mut Vec::new());
        let mut edges: Vec<(usize, Facts)> = Vec::new();
        match &f.blocks[b].term {
            Terminator::Goto(t) => edges.push((t.0 as usize, out)),
            Terminator::Branch { then, els, .. } => {
                let mut yes = out.clone();
                if let Some(fact) = tested
                    && !yes.contains(&fact)
                {
                    yes.push(fact);
                }
                edges.push((then.0 as usize, yes));
                edges.push((els.0 as usize, out));
            }
            _ => {}
        }
        for (t, facts) in edges {
            if t >= n || handlers.contains(&t) {
                continue;
            }
            let merged = match &at_start[t] {
                None => facts,
                Some(old) => old.iter().filter(|x| facts.contains(x)).copied().collect(),
            };
            if at_start[t].as_ref().is_none_or(|old| old.len() != merged.len()) {
                at_start[t] = Some(merged);
                queue.push(t);
            }
        }
    }
    let mut out = HashSet::new();
    for (b, facts) in at_start.into_iter().enumerate() {
        let Some(facts) = facts else { continue };
        let mut proven = Vec::new();
        walk(b, facts, &mut proven);
        out.extend(proven.into_iter().map(|k| (b, k)));
    }
    out
}
