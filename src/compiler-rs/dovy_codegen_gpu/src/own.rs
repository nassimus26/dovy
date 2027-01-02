// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What one backend has and no other (chapter 27.7): the functions of the
//! packages `gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan` and
//! `gpu.webgpu` that are an instruction of the GPU, from `math/own.txt`. A
//! kernel that calls one has code for that backend alone.

use crate::{FStmt, Flat};
use std::fmt::Write;
use std::sync::OnceLock;

/// The backends with a package, and what its name is in a symbol.
const PACKAGES: [(&str, &str); 5] = [
    ("cuda", "3gpu4cuda"),
    ("rocm", "3gpu4rocm"),
    ("metal", "3gpu5metal"),
    ("vulkan", "3gpu6vulkan"),
    ("webgpu", "3gpu6webgpu"),
];

/// A function of `math/own.txt`.
#[derive(Debug)]
pub struct Own {
    /// The backend whose code this is: `wgsl` for Vulkan and WebGPU.
    form: &'static str,
    name: &'static str,
    /// Its parameters' types and its result's, in `f`, `i` and `b`.
    pub args: &'static str,
    pub ret: char,
    code: String,
}

fn table() -> &'static [Own] {
    static TABLE: OnceLock<Vec<Own>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut all: Vec<Own> = Vec::new();
        for line in include_str!("../math/own.txt").lines() {
            if let Some(code) = line.strip_prefix("  ") {
                if let Some(last) = all.last_mut() {
                    last.code.push_str(code);
                    last.code.push('\n');
                }
            } else if !line.is_empty() && !line.starts_with('#') {
                let (name, types) = line.split_once(' ').unwrap_or((line, ">"));
                let (form, name) = name.split_once('.').unwrap_or((name, ""));
                let (args, ret) = types.split_once('>').unwrap_or((types, ""));
                all.push(Own { form, name, args, ret: ret.chars().next().unwrap_or(' '), code: String::new() });
            }
        }
        all
    })
}

/// The package's function named `name` whose symbol is `symbol`, with the
/// backend that runs it.
pub(crate) fn find(symbol: &str, name: &str) -> Option<(&'static str, &'static Own)> {
    let (backend, _) = PACKAGES.iter().find(|(_, p)| symbol.contains(p))?;
    let form = if matches!(*backend, "vulkan" | "webgpu") { "wgsl" } else { backend };
    table().iter().find(|o| o.form == form && o.name == name).map(|o| (*backend, o))
}

impl Own {
    /// The call in Metal's language or in WGSL, of these operands.
    pub(crate) fn expression(&self, args: &[String]) -> String {
        let mut out = self.code.trim_end().to_string();
        for (name, arg) in ["$a", "$b"].iter().zip(args) {
            out = out.replace(name, arg);
        }
        out
    }

    /// The type of a value in LLVM IR.
    pub(crate) fn llvm(c: char) -> &'static str {
        match c {
            'f' => "float",
            'i' => "i64",
            _ => "i8",
        }
    }

    /// The LLVM function that holds it.
    pub(crate) fn symbol(&self) -> String {
        format!("dovy_own_{}", self.name)
    }
}

/// The backend whose functions the kernel calls, when it calls one.
pub fn backend(flat: &Flat) -> Option<&'static str> {
    flat.blocks.iter().flat_map(|b| &b.stmts).find_map(|s| match s {
        FStmt::Own { backend, .. } => Some(*backend),
        _ => None,
    })
}

/// Why a kernel has no form for a backend other than its own.
pub(crate) fn elsewhere(backend: &str) -> String {
    format!("it calls what only the package `gpu.{backend}` has")
}

/// The functions the kernel calls, for a harness to define: what goes after
/// its IR made to run on the building machine ([`crate::ptx::host_ir`]).
pub fn declarations(flat: &Flat) -> String {
    let mut out = String::new();
    for s in flat.blocks.iter().flat_map(|b| &b.stmts) {
        if let FStmt::Own { own, .. } = s {
            let params: Vec<&str> = own.args.chars().map(Own::llvm).collect();
            let line = format!("declare {} @{}({})\n", Own::llvm(own.ret), own.symbol(), params.join(", "));
            if !out.contains(&line) {
                out.push_str(&line);
            }
        }
    }
    out
}

/// The LLVM functions of `form` the kernel calls, to go after its IR.
pub fn definitions(flat: &Flat, form: &str) -> String {
    let mut called: Vec<&Own> = Vec::new();
    for s in flat.blocks.iter().flat_map(|b| &b.stmts) {
        if let FStmt::Own { own, .. } = s
            && own.form == form
            && !called.iter().any(|o| o.name == own.name)
        {
            called.push(own);
        }
    }
    let mut out = String::new();
    if called.is_empty() {
        return out;
    }
    for own in &called {
        let params: Vec<String> =
            own.args.chars().zip(["%a", "%b"]).map(|(c, n)| format!("{} {n}", Own::llvm(c))).collect();
        // `convergent`: the threads of a group meet in it, so a branch that
        // depends on the thread is not moved around it.
        let _ = writeln!(
            out,
            "\ndefine internal {} @{}({}) alwaysinline convergent nounwind {{",
            Own::llvm(own.ret),
            own.symbol(),
            params.join(", ")
        );
        for line in own.code.lines() {
            let _ = writeln!(out, "  {line}");
        }
        out.push_str("}\n");
    }
    let bodies = out.clone();
    out.push('\n');
    for line in table().iter().filter(|o| o.form == form && o.name == "declare").flat_map(|o| o.code.lines()) {
        let name = line.find('@').map_or("", |at| &line[at..]).split_inclusive('(').next().unwrap_or("");
        if bodies.contains(name) {
            let _ = writeln!(out, "{line}");
        }
    }
    out
}
