// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dovy's target names (chapter 23.2) and the triples behind them.

use dovy_codegen_cranelift::Triple;
use std::str::FromStr;

/// Every target name, with the triple it builds for.
pub const TARGETS: &[(&str, &str)] = &[
    ("macos-arm64", "aarch64-apple-darwin"),
    ("macos-x64", "x86_64-apple-darwin"),
    ("linux-x64", "x86_64-unknown-linux-gnu"),
    ("linux-arm64", "aarch64-unknown-linux-gnu"),
    ("windows-x64", "x86_64-pc-windows-msvc"),
    ("windows-arm64", "aarch64-pc-windows-msvc"),
    ("linux-x64-musl", "x86_64-unknown-linux-musl"),
    ("linux-arm64-musl", "aarch64-unknown-linux-musl"),
    ("wasm32-wasi", "wasm32-wasip2"),
    ("wasm32-web", "wasm32-unknown-unknown"),
];

/// The target the `dovy` tool itself was built for, which is the target of
/// the runtime embedded in it.
pub fn host_triple() -> &'static str {
    env!("DOVY_HOST_TARGET")
}

pub fn host_name() -> &'static str {
    TARGETS.iter().find(|(_, t)| *t == host_triple()).map_or(host_triple(), |(n, _)| n)
}

/// Resolve a `--target` value: a Dovy target name or a full triple.
pub fn resolve(name: &str) -> Result<(String, Triple), String> {
    let triple = TARGETS.iter().find(|(n, _)| *n == name).map_or(name, |(_, t)| t);
    let parsed = Triple::from_str(triple).map_err(|_| {
        let names: Vec<_> = TARGETS.iter().map(|(n, _)| *n).collect();
        format!("unknown target `{name}`; the targets are {}", names.join(", "))
    })?;
    Ok((triple.to_string(), parsed))
}
