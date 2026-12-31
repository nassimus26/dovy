// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a program reaches from its entry points: functions, runtime
//! functions and type information. The size report (chapter 23.7) says
//! why each part is there from it, and [`crate::opt::components`] leaves
//! out the runtime components nothing reaches.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::{Callee, Const, FuncId, Operand, Program, Rvalue, Stmt, TypeInfoId};

/// The reachability of the program's functions, from its entry points:
/// for each one reached, the function that first reached it.
pub struct Reach {
    pub parent: HashMap<FuncId, Option<FuncId>>,
    /// The first function to call each runtime symbol.
    pub runtime: HashMap<&'static str, FuncId>,
    /// As `runtime`, for the foreign functions, by their symbols.
    pub foreigns: HashMap<String, FuncId>,
    /// The type information the reached code names: the types of the
    /// blocks it can make.
    pub type_infos: HashSet<TypeInfoId>,
}

impl Reach {
    /// The functions from an entry point to the first that uses `symbol`,
    /// a function of the runtime or a foreign one.
    pub fn path_to(&self, symbol: &str) -> Option<Vec<FuncId>> {
        let user = self.runtime.get(symbol).or_else(|| self.foreigns.get(symbol))?;
        Some(self.path(*user))
    }

    /// The functions from an entry point to `f`.
    pub fn path(&self, f: FuncId) -> Vec<FuncId> {
        let mut at = Some(f);
        let mut path = Vec::new();
        while let Some(f) = at {
            path.push(f);
            at = self.parent.get(&f).copied().flatten();
        }
        path.reverse();
        path
    }
}

/// The files of the standard library through which every use of an
/// operating system's files, network and programs goes.
const OF_A_SYSTEM: [(&str, &str); 3] = [
    ("<std>/fs/disk.dovy", "files"),
    ("<std>/net/net.dovy", "the network"),
    ("<std>/os/process.dovy", "other programs"),
];

/// The ways from an entry point to what only an operating system has, with
/// what that is, in the order of the functions (chapter 23.8).
pub fn of_a_system(program: &Program) -> Vec<(Vec<FuncId>, String)> {
    let reached = reach(program);
    let mut out = Vec::new();
    for (i, f) in program.functions.iter().enumerate() {
        let id = FuncId(i as u32);
        let Some(file) = program.files.get(f.loc.file as usize) else { continue };
        let Some((_, what)) = OF_A_SYSTEM.iter().find(|(name, _)| *name == file.display) else { continue };
        let asks = |s: &crate::Statement| match &s.kind {
            Stmt::Call { callee: Callee::Func(g), .. } => {
                matches!(program.functions[g.0 as usize].name.as_str(), "__fs" | "__fsNow")
            }
            Stmt::Call { callee: Callee::Runtime(r), .. } => *r == crate::RuntimeFn::Fs,
            _ => false,
        };
        if reached.parent.contains_key(&id) && f.blocks.iter().flat_map(|b| &b.stmts).any(asks) {
            out.push((reached.path(id), what.to_string()));
        }
    }
    out
}

pub fn reach(program: &Program) -> Reach {
    reach_from(program, roots(program))
}

/// [`reach`], from the functions `roots`.
pub fn reach_from(program: &Program, roots: impl Iterator<Item = FuncId>) -> Reach {
    let mut parent: HashMap<FuncId, Option<FuncId>> = HashMap::new();
    let mut runtime = HashMap::new();
    let mut foreigns = HashMap::new();
    let mut type_infos = HashSet::new();
    let mut queue = VecDeque::new();
    for r in roots {
        if parent.insert(r, None).is_none() {
            queue.push_back(r);
        }
    }
    while let Some(f) = queue.pop_front() {
        let mut found: Vec<FuncId> = Vec::new();
        named_in(program, f, &mut |n| match n {
            Named::Func(g) => found.push(g),
            Named::Runtime(symbol) => {
                runtime.entry(symbol).or_insert(f);
            }
            Named::Foreign(id) => {
                foreigns.entry(program.foreigns[id.0 as usize].symbol.clone()).or_insert(f);
            }
            Named::Type(t) => {
                type_infos.insert(t);
            }
        });
        for g in found {
            if let std::collections::hash_map::Entry::Vacant(e) = parent.entry(g) {
                e.insert(Some(f));
                queue.push_back(g);
            }
        }
    }
    Reach { parent, runtime, foreigns, type_infos }
}

/// The program's functions in the order their code is laid out: each one
/// followed by those it names, in the order it names them, from the entry
/// points on, then what nothing names. What runs together lies together, so
/// a program that uses a part of its code reads that part of its file.
pub fn layout(program: &Program) -> Vec<usize> {
    let n = program.functions.len();
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut stack: Vec<usize> = Vec::new();
    let firsts: Vec<usize> = roots(program).map(|f| f.0 as usize).chain(0..n).collect();
    for first in firsts {
        stack.push(first);
        while let Some(f) = stack.pop() {
            if std::mem::replace(&mut seen[f], true) {
                continue;
            }
            order.push(f);
            let from = stack.len();
            named_in(program, FuncId(f as u32), &mut |n| {
                if let Named::Func(g) = n
                    && !seen[g.0 as usize]
                {
                    stack.push(g.0 as usize);
                }
            });
            stack[from..].reverse();
        }
    }
    order
}

/// The entry points: `main`, then the exported functions.
fn roots(program: &Program) -> impl Iterator<Item = FuncId> {
    program.entry.into_iter().chain(program.exports.iter().map(|e| e.func))
}

/// What the code of a function names.
enum Named {
    Func(FuncId),
    Runtime(&'static str),
    Foreign(crate::ForeignId),
    Type(TypeInfoId),
}

/// Everything the code of `f` names, in order: what it calls, and what the
/// constants it uses hold.
fn named_in(program: &Program, f: FuncId, out: &mut dyn FnMut(Named)) {
    let operand = |o: &Operand, out: &mut dyn FnMut(Named)| {
        let table = |v: crate::VTableId, out: &mut dyn FnMut(Named)| {
            program.vtables[v.0 as usize].funcs.iter().for_each(|g| out(Named::Func(*g)));
        };
        let Operand::Const(c) = o else { return };
        match c {
            Const::FuncAddr(g) => out(Named::Func(*g)),
            Const::ForeignAddr(id) => out(Named::Foreign(*id)),
            Const::VTable(v) => table(*v, out),
            Const::TypeInfo(t) => {
                out(Named::Type(*t));
                let info = &program.type_infos[t.0 as usize];
                [info.drop, info.trace, info.close].into_iter().flatten().for_each(|g| out(Named::Func(g)));
                for e in &info.methods {
                    match e {
                        crate::TableEntry::Func(g) => out(Named::Func(*g)),
                        crate::TableEntry::VTable(v) => table(*v, out),
                    }
                }
            }
            _ => {}
        }
    };
    for block in &program.functions[f.0 as usize].blocks {
        for s in &block.stmts {
            match &s.kind {
                Stmt::Assign(_, rv) => match rv {
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                        operand(o, out)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => [a, b].iter().for_each(|o| operand(o, out)),
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        [a, b, c].iter().for_each(|o| operand(o, out))
                    }
                },
                Stmt::Copy { .. } => {}
                Stmt::Call { callee, args, .. } => {
                    match callee {
                        Callee::Func(g) => out(Named::Func(*g)),
                        Callee::Runtime(r) => out(Named::Runtime(r.symbol())),
                        Callee::Foreign(id) => out(Named::Foreign(*id)),
                        _ => {}
                    }
                    args.iter().for_each(|a| operand(a, out));
                }
            }
        }
        if let crate::Terminator::Branch { cond, .. } = &block.term {
            operand(cond, out);
        }
    }
}
