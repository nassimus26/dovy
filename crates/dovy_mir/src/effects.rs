// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@NoAlloc` and `@NoFail` (chapter 11.6), and `@NoCount` (chapter
//! 10.15), proved on the lowered program.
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
//! function value or a method table may run anything. A function value a
//! parameter gives is known where the function is called: `apply { it + 1 }`
//! does what that lambda does. A C function
//! neither allocates on Dovy's heap nor fails; giving up a reference
//! frees memory and allocates nothing.
//!
//! A `@NoCount` function must not raise a reference count. The counts are
//! in the MIR too: lowering lends and moves where it can, in every
//! function, and what is left is a call of a runtime function that counts.
//! Making a list's block unshared copies it when something else holds it,
//! and the copy counts the elements that are references: that is refused
//! unless the list is one the function made itself, or the function is
//! `@NoCopy`, which the checker proves.
//!
//! The error names the path, as `@NoSuspend`'s does:
//! `` `mix` is `@NoFail`, but may fail: mix → scale → an integer overflow (main.dovy:12) ``.
//!
//! The compiler written in Dovy has the same pass (`compiler/src/mir/effects.dovy`).

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::{
    Base, BinOp, Callee, Const, FuncId, LocalId, Num, Operand, Place, Program, RuntimeFn, Rvalue, Stmt, Terminator,
    TrapKind, UnOp,
};

/// The effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    Alloc,
    Fail,
    Count,
}

impl Effect {
    pub fn annotation(self) -> &'static str {
        match self {
            Effect::Alloc => "NoAlloc",
            Effect::Fail => "NoFail",
            Effect::Count => "NoCount",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Effect::Alloc => "allocate",
            Effect::Fail => "fail",
            Effect::Count => "count a reference",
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
    /// A call of the function, which calls a function value it is given:
    /// what that one is is not known here.
    Open(FuncId),
}

/// What a call gives for a parameter, as far as calling it goes.
enum Given {
    /// One of these functions.
    Known(Vec<FuncId>),
    /// The caller's own parameter, by its place among them.
    Param(usize),
    Any,
}

/// The functions that call a function value a parameter gives them: which
/// parameters, and the first such call.
type Open = HashMap<FuncId, (BTreeSet<usize>, Why)>;

/// The breaches of the program's marked functions, one per function and
/// effect, in the order of the functions. Instances of one generic
/// function share its position and are reported once. With `bare`, the
/// program has no heap (`freestanding`, chapter 23.8): its `main` is held
/// to `@NoAlloc` too.
pub fn check(program: &Program, bare: bool) -> Vec<Breach> {
    let mut out = Vec::new();
    for effect in [Effect::Alloc, Effect::Fail, Effect::Count] {
        let marked: Vec<FuncId> = program
            .functions
            .iter()
            .enumerate()
            .filter(|(i, f)| match effect {
                Effect::Alloc => f.no_alloc || (bare && program.entry == Some(FuncId(*i as u32))),
                Effect::Fail => f.no_fail,
                Effect::Count => f.no_count,
            })
            .map(|(i, _)| FuncId(i as u32))
            .collect();
        if marked.is_empty() {
            continue;
        }
        // What a `@NoCopy` function runs copies no buffer, so there making a
        // list's block unshared counts nothing.
        let held = (effect == Effect::Count).then(|| solve(program, effect, false, None));
        let (all, all_open) = solve(program, effect, true, held.as_ref());
        for f in marked {
            let (why, open) = match &held {
                Some((why, open)) if program.functions[f.0 as usize].no_copy => (why, open),
                _ => (&all, &all_open),
            };
            if why.contains_key(&f) || open.contains_key(&f) {
                let name = &program.functions[f.0 as usize].name;
                if effect == Effect::Alloc && !program.functions[f.0 as usize].no_alloc {
                    out.push(Breach {
                        func: f,
                        effect,
                        message: format!(
                            "a `freestanding` program has no heap, but `{name}` may allocate: {}",
                            path(program, why, open, f)
                        ),
                        help: "move what allocates out of it, or write `runtime = \"embedded\"` under `[profile]` to have a heap"
                            .to_string(),
                    });
                    continue;
                }
                let path = path(program, why, open, f);
                let path = match effect {
                    // What is counted in the function itself says it all.
                    Effect::Count => path.strip_prefix(&format!("{name} → it ")).map_or(path.clone(), |p| format!("it {p}")),
                    _ => path,
                };
                // A copy of a list, or code not known, only may count.
                let must = if path.contains("it gives ") || path.contains("it keeps ") { "must" } else { "may" };
                out.push(Breach {
                    func: f,
                    effect,
                    message: format!("`{name}` is `@{}`, but {must} {}: {path}", effect.annotation(), effect.verb()),
                    help: match effect {
                        Effect::Alloc => "move what allocates out of it, or remove `@NoAlloc`".to_string(),
                        Effect::Fail => "handle the case that fails (or use `wrappingAdd` and the like for arithmetic), or remove `@NoFail`".to_string(),
                        Effect::Count => "make the object where it is kept, or give it away at its last use, or remove `@NoCount`".to_string(),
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
fn path(program: &Program, why: &HashMap<FuncId, Why>, open: &Open, f: FuncId) -> String {
    let mut parts = vec![program.functions[f.0 as usize].name.clone()];
    let mut at = f;
    let mut given = !why.contains_key(&f);
    let mut seen = HashSet::new();
    while seen.insert((at, given)) {
        match if given { &open[&at].1 } else { &why[&at] } {
            Why::Here(what) => {
                parts.push(what.clone());
                break;
            }
            Why::Via(g) => at = *g,
            Why::Open(g) => (at, given) = (*g, true),
        }
        parts.push(program.functions[at.0 as usize].name.clone());
    }
    parts.join(" → ")
}

/// What `f` holds in each local whose address, or first word, is that of a
/// function: known when nothing else is ever stored there.
fn held(program: &Program, f: &crate::Function) -> HashMap<LocalId, Given> {
    let mut out: HashMap<LocalId, Given> = HashMap::new();
    for (i, p) in f.params.iter().enumerate() {
        out.insert(*p, if f.by_ref.contains_key(p) { Given::Any } else { Given::Param(i) });
    }
    let lost = |out: &mut HashMap<LocalId, Given>, p: &Place| {
        if let Base::Local(l) = p.base {
            out.insert(l, Given::Any);
        }
    };
    for s in f.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(p, Rvalue::Use(Operand::Const(Const::FuncAddr(g)))) if p.offset == 0 => {
                if let Base::Local(l) = p.base {
                    match out.entry(l).or_insert_with(|| Given::Known(Vec::new())) {
                        Given::Known(all) => all.push(*g),
                        other => *other = Given::Any,
                    }
                }
            }
            Stmt::Assign(p, rv) => {
                if p.offset == 0 {
                    lost(&mut out, p);
                }
                if let Rvalue::Use(Operand::Addr(q)) = rv {
                    lost(&mut out, q);
                }
            }
            Stmt::Copy { dst, .. } => lost(&mut out, dst),
            Stmt::Call { dest, callee, args } => {
                if let Some(d) = dest {
                    lost(&mut out, d);
                }
                for (i, a) in args.iter().enumerate() {
                    let Operand::Addr(q) = a else { continue };
                    // A function copies an aggregate it is given, unless
                    // the parameter is the caller's storage.
                    let copied = match callee {
                        Callee::Func(g) => {
                            let g = &program.functions[g.0 as usize];
                            g.params.get(i).is_some_and(|p| !g.by_ref.contains_key(p))
                        }
                        _ => false,
                    };
                    if !copied {
                        lost(&mut out, q);
                    }
                }
            }
        }
    }
    out
}

/// What the call argument `a` gives, from [`held`].
fn given(held: &HashMap<LocalId, Given>, a: &Operand) -> Given {
    match a {
        Operand::Const(Const::FuncAddr(g)) => Given::Known(vec![*g]),
        Operand::Addr(Place { base: Base::Local(l), offset: 0, .. })
        | Operand::Copy(Place { base: Base::Local(l), offset: 0, .. }) => match held.get(l) {
            Some(Given::Known(all)) => Given::Known(all.clone()),
            Some(Given::Param(i)) => Given::Param(*i),
            _ => Given::Any,
        },
        _ => Given::Any,
    }
}

type Solved = (HashMap<FuncId, Why>, Open);

/// Every function that may have the effect, with why, to a fixed point
/// over the calls. With `copies`, making a list's block unshared may copy
/// it, except in what `held` answers for: the `@NoCopy` functions.
fn solve(program: &Program, effect: Effect, copies: bool, held_once: Option<&Solved>) -> Solved {
    let mut why: HashMap<FuncId, Why> = HashMap::new();
    let mut open: Open = HashMap::new();
    // The calls of each function that give it something to call.
    let mut gives: Vec<Vec<(FuncId, Vec<Given>)>> = Vec::with_capacity(program.functions.len());
    let mut calls: Vec<Vec<FuncId>> = Vec::with_capacity(program.functions.len());
    for (me, f) in program.functions.iter().enumerate() {
        let me = me as u32;
        if f.no_copy
            && let Some((known, called)) = held_once
        {
            why.extend(known.get(&FuncId(me)).map(|w| (FuncId(me), w.clone())));
            open.extend(called.get(&FuncId(me)).map(|o| (FuncId(me), o.clone())));
            calls.push(Vec::new());
            gives.push(Vec::new());
            continue;
        }
        let mut callees = Vec::new();
        let mut here: Option<String> = None;
        let held = held(program, f);
        let mut giving = Vec::new();
        let steps = if effect == Effect::Fail { counted_steps(f) } else { HashSet::new() };
        for (b, block) in f.blocks.iter().enumerate() {
            for (k, s) in block.stmts.iter().enumerate() {
                let at = || at(program, s.loc);
                match &s.kind {
                    Stmt::Call { callee, args, .. } => match callee {
                        Callee::Func(g) => {
                            callees.push(*g);
                            giving.push((*g, args.iter().map(|a| given(&held, a)).collect()));
                        }
                        // A cleanup on the way of a failure raises it again:
                        // what failed is counted already.
                        Callee::Runtime(RuntimeFn::Rethrow) if matches!(args[..], [Operand::Copy(Place { base: Base::Local(l), .. })] if Some(l) == f.exn) =>
                            {}
                        Callee::Runtime(rt) => {
                            if here.is_none()
                                && let Some(what) = match effect {
                                    Effect::Count => counts(f, *rt, args, block.stmts.get(k + 1), copies),
                                    _ => runtime(*rt, effect).map(str::to_string),
                                }
                            {
                                here = Some(format!("{what} ({})", at()));
                            }
                        }
                        Callee::Indirect(p) => {
                            let text = || format!("a call through a function value or method table ({})", at());
                            match given(&held, &Operand::Copy(*p)) {
                                Given::Known(all) => callees.extend(all),
                                Given::Param(i) => {
                                    let first = || (BTreeSet::new(), Why::Here(text()));
                                    open.entry(FuncId(me)).or_insert_with(first).0.insert(i);
                                }
                                Given::Any if here.is_none() => here = Some(text()),
                                Given::Any => {}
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
        if let Some(w) = here {
            why.insert(FuncId(me), Why::Here(w));
        }
        calls.push(callees);
        gives.push(giving);
    }
    // Which parameters each function calls, itself or by giving them to
    // another, to a fixed point; then what each call makes it run.
    loop {
        let mut changed = false;
        for (i, giving) in gives.iter().enumerate() {
            let f = FuncId(i as u32);
            for (g, args) in giving {
                let Some((called, _)) = open.get(g) else { continue };
                for k in called.clone() {
                    if let Some(Given::Param(p)) = args.get(k) {
                        changed |= open.entry(f).or_insert_with(|| (BTreeSet::new(), Why::Open(*g))).0.insert(*p);
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (i, giving) in gives.iter().enumerate() {
        let f = FuncId(i as u32);
        for (g, args) in giving {
            let Some((called, _)) = open.get(g) else { continue };
            for k in called {
                match args.get(*k) {
                    Some(Given::Known(all)) => calls[i].extend(all),
                    Some(Given::Param(_)) => {}
                    Some(Given::Any) | None => {
                        why.entry(f).or_insert(Why::Open(*g));
                    }
                }
            }
        }
        calls[i].sort_by_key(|g| g.0);
        calls[i].dedup();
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
            return (why, open);
        }
    }
}

/// What a runtime function called in `f` with `args` counts, or `None` when
/// it counts nothing; `next` is the statement after it. `copies`: see
/// [`solve`].
fn counts(
    f: &crate::Function,
    rt: RuntimeFn,
    args: &[Operand],
    next: Option<&crate::Statement>,
    copies: bool,
) -> Option<String> {
    use RuntimeFn::*;
    match rt {
        Retain | RetainStr | RetainDyn => {
            let l = match args.first() {
                Some(Operand::Copy(p) | Operand::Addr(p)) => match p.base {
                    Base::Local(l) | Base::Deref(l) => Some(l),
                },
                _ => None,
            };
            let given = matches!(next.map(|s| &s.kind),
                Some(Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. }) if f.ret_local.is_some_and(|r| d.base == Base::Local(r)));
            let verb = if given { "gives" } else { "keeps" };
            Some(match l.and_then(|l| f.kept.get(&l)) {
                Some(crate::Kept { text, again: Some(loc) }) => {
                    format!("it {verb} `{text}`, which is read again on line {}", loc.line)
                }
                Some(crate::Kept { text, again: None }) => {
                    format!("it {verb} `{text}`, which something else still holds")
                }
                None => format!("it {verb} a reference that something else still holds"),
            })
        }
        // The function that counts the elements is null when they hold none.
        ListReserve if matches!(args.get(3), Some(Operand::Const(Const::Int(..)))) => None,
        ListReserve if !copies => None,
        ListReserve => {
            let own = matches!(args.first(), Some(Operand::Addr(Place { base: Base::Local(l), offset: 0, .. })) if made_here(f, *l));
            (!own).then(|| "it changes a list that something else may hold, whose copy counts its elements".to_string())
        }
        WeakLoad => Some("it reads a `weak` reference".to_string()),
        WeakRetain => Some("it keeps a `weak` reference".to_string()),
        FiberStart | HandOver | ContextGet | ContextSwap | FiberScopeGet | FiberScopeSwap | BufferHold
        | TaskWait | FiberWait | FiberJoin | TaskFailed | TaskFailure | OnceFailure | WordOf | WordRef => {
            Some("it shares a reference with another fiber or the runtime".to_string())
        }
        // The rest count nothing. A string added to in place has two
        // holders only until the one it replaces is let go.
        _ => None,
    }
}

/// Whether nothing else holds the block of the list `l`: a local that only
/// takes lists made here, whose address nothing but the runtime is given.
/// A second holder would have been counted, and is found where it is.
fn made_here(f: &crate::Function, l: LocalId) -> bool {
    let mut seen = HashSet::from([l]);
    let mut queue = vec![l];
    while let Some(l) = queue.pop() {
        if f.params.contains(&l) || f.locals[l.0 as usize] != crate::MTy::Ptr {
            return false;
        }
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            let ours = |p: &Place| p.base == Base::Local(l);
            match &s.kind {
                Stmt::Assign(d, rv) => {
                    if let Rvalue::Use(Operand::Addr(p)) = rv
                        && ours(p)
                    {
                        return false;
                    }
                    if !ours(d) {
                        continue;
                    }
                    match rv {
                        Rvalue::Use(Operand::Const(_)) => {}
                        Rvalue::Use(Operand::Copy(Place { base: Base::Local(m), offset: 0, .. })) => {
                            if seen.insert(*m) {
                                queue.push(*m);
                            }
                        }
                        _ => return false,
                    }
                }
                Stmt::Copy { dst, .. } if ours(dst) => return false,
                Stmt::Copy { .. } => {}
                Stmt::Call { dest, callee, args } => {
                    let made = matches!(callee, Callee::Runtime(RuntimeFn::Alloc));
                    if dest.as_ref().is_some_and(ours) && !made {
                        return false;
                    }
                    let lent = args.iter().any(|a| matches!(a, Operand::Addr(p) if ours(p)));
                    if lent && !matches!(callee, Callee::Runtime(_)) {
                        return false;
                    }
                }
            }
        }
    }
    true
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
            Print | FmtI64In | FmtU64In | FfiCall | FfiRecorded | CMark | BufferHold | BufferRelease
            | DedicatedEnter | DedicatedLeave | CRelease | CallbackEnter | CallbackLeave | CallbackFailed
            | F16ToF32 | Bf16ToF32 | F32ToF16 | F32ToBf16 | F64ToF16 | F64ToBf16 | StrEq | StrCmp | StrCount
            | StrFind | StrAsciiState | SortStrs | CompareBytes | AppendWords | AddBytes | Crc32c | Prefetch
            | OrderStrs | StrCuts | SplitInto | Rehash | StrToFloat | CopyBytes | RemF64 | RemF32 | Retain
            | Release | ReleaseInto | ReleaseExact | RetainStr | ReleaseStr | RetainDyn | ReleaseDyn | HashMix
            | HashStr | HashF64 | HashSeed | HashFinish | WeakRelease | WeakLoad | CatchEnter | CatchLeave
            | TasksFailing | MonitorEnter | MonitorExit | MonitorEnterPair | MonitorExitPair | Rethrow
            | CheckCancelled | IsTimeout | Now | WallNow | CpuNow | ArgCount | SetExitStatus | PrintError
            | ErrStart | ErrPass | FsStatus | ContextGet | FiberScopeGet | IsA | Poll | MainEnd | Cover
            | AtomicLoad | AtomicStore | AtomicSwap | AtomicCas | AtomicAdd | EpochEnter | EpochLeave | Stripe
            | OnceBegin | OnceDone | OnceFailed | OnceValue => None,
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
        // See `counts`.
        Effect::Count => None,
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
