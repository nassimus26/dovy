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

/// Which functions a program rarely runs: those marked `@Cold`, and those
/// that nothing but them calls or names. A release compiles them for size.
pub fn rare(program: &Program) -> Vec<bool> {
    let cold = |f: FuncId| program.functions[f.0 as usize].inline == crate::Inline::Cold;
    if !program.functions.iter().any(|f| f.inline == crate::Inline::Cold) {
        return vec![false; program.functions.len()];
    }
    let often = walk(program, &|f| !cold(f)).parent;
    let ids = (0..program.functions.len()).map(|i| FuncId(i as u32));
    ids.map(|f| cold(f) || !often.contains_key(&f)).collect()
}

pub fn reach(program: &Program) -> Reach {
    walk(program, &|_| true)
}

/// What is reached through the functions that `through` lets pass: the
/// others are reached, and what only they name is not.
fn walk(program: &Program, through: &dyn Fn(FuncId) -> bool) -> Reach {
    let mut parent: HashMap<FuncId, Option<FuncId>> = HashMap::new();
    let mut runtime = HashMap::new();
    let mut foreigns = HashMap::new();
    let mut type_infos = HashSet::new();
    let mut queue = VecDeque::new();
    let roots = program.entry.into_iter().chain(program.exports.iter().map(|e| e.func));
    for r in roots {
        if parent.insert(r, None).is_none() {
            queue.push_back(r);
        }
    }
    while let Some(f) = queue.pop_front() {
        if !through(f) {
            continue;
        }
        let mut found: Vec<FuncId> = Vec::new();
        let mut foreign = |id: crate::ForeignId| {
            foreigns.entry(program.foreigns[id.0 as usize].symbol.clone()).or_insert(f);
        };
        let mut operand = |o: &Operand, found: &mut Vec<FuncId>| {
            if let Operand::Const(c) = o {
                match c {
                    Const::FuncAddr(g) => found.push(*g),
                    Const::ForeignAddr(id) => foreign(*id),
                    Const::VTable(v) => found.extend(program.vtables[v.0 as usize].funcs.iter().copied()),
                    Const::TypeInfo(t) => {
                        type_infos.insert(*t);
                        let info = &program.type_infos[t.0 as usize];
                        found.extend([info.drop, info.trace, info.close].into_iter().flatten());
                        for e in &info.methods {
                            match e {
                                crate::TableEntry::Func(g) => found.push(*g),
                                crate::TableEntry::VTable(v) => {
                                    found.extend(program.vtables[v.0 as usize].funcs.iter().copied())
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        };
        let mut called = Vec::new();
        for block in &program.functions[f.0 as usize].blocks {
            for s in &block.stmts {
                match &s.kind {
                    Stmt::Assign(_, rv) => match rv {
                        Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                            operand(o, &mut found)
                        }
                        Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                            operand(a, &mut found);
                            operand(b, &mut found);
                        }
                        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                            operand(a, &mut found);
                            operand(b, &mut found);
                            operand(c, &mut found);
                        }
                    },
                    Stmt::Copy { .. } => {}
                    Stmt::Call { callee, args, .. } => {
                        match callee {
                            Callee::Func(g) => found.push(*g),
                            Callee::Runtime(r) => {
                                runtime.entry(r.symbol()).or_insert(f);
                            }
                            Callee::Foreign(id) => {
                                let symbol = program.foreigns[id.0 as usize].symbol.clone();
                                called.push((symbol, f));
                            }
                            _ => {}
                        }
                        for a in args {
                            operand(a, &mut found);
                        }
                    }
                }
            }
            if let crate::Terminator::Branch { cond, .. } = &block.term {
                operand(cond, &mut found);
            }
        }
        for (symbol, f) in called {
            foreigns.entry(symbol).or_insert(f);
        }
        for g in found {
            if let std::collections::hash_map::Entry::Vacant(e) = parent.entry(g) {
                e.insert(Some(f));
                queue.push_back(g);
            }
        }
    }
    Reach { parent, runtime, foreigns, type_infos }
}
