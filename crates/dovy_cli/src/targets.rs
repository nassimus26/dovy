// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dovy's target names (chapter 23.2), the triples behind them, and the
//! target this run of the tool builds for.

use dovy_codegen_cranelift::Triple;
use std::str::FromStr;
use std::sync::OnceLock;

/// Every target name, with the triple it builds for.
pub const TARGETS: &[(&str, &str)] = &[
    ("macos-arm64", "aarch64-apple-darwin"),
    ("macos-x64", "x86_64-apple-darwin"),
    ("ios-arm64", "aarch64-apple-ios"),
    ("ios-arm64-sim", "aarch64-apple-ios-sim"),
    ("android-arm64", "aarch64-linux-android"),
    ("android-x64", "x86_64-linux-android"),
    ("linux-x64", "x86_64-unknown-linux-gnu"),
    ("linux-arm64", "aarch64-unknown-linux-gnu"),
    ("windows-x64", "x86_64-pc-windows-msvc"),
    ("windows-arm64", "aarch64-pc-windows-msvc"),
    ("windows-x64-gnu", "x86_64-pc-windows-gnu"),
    ("linux-x64-musl", "x86_64-unknown-linux-musl"),
    ("linux-arm64-musl", "aarch64-unknown-linux-musl"),
    ("wasm32-wasi", "wasm32-wasip2"),
    ("wasm32-web", "wasm32-unknown-unknown"),
    ("thumbv6m-none", "thumbv6m-none-eabi"),
    ("thumbv7m-none", "thumbv7m-none-eabi"),
    ("thumbv7em-none", "thumbv7em-none-eabi"),
    ("thumbv8m-none", "thumbv8m.main-none-eabi"),
    ("riscv32imac-none", "riscv32imac-unknown-none-elf"),
    ("riscv32imc-none", "riscv32imc-unknown-none-elf"),
];

/// The runtime library built for each target this `dovy` carries: the
/// host's always, and those named in `DOVY_RUNTIME_TARGETS` when the tool
/// was built (chapter 23.4).
static RUNTIMES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/runtimes.rs"));

/// The target the `dovy` tool itself was built for.
pub fn host_triple() -> &'static str {
    env!("DOVY_HOST_TARGET")
}

pub fn host_name() -> &'static str {
    name_of(host_triple())
}

/// The Dovy name of a triple, or the triple when it has none.
pub fn name_of(triple: &str) -> &str {
    TARGETS.iter().find(|(_, t)| *t == triple).map_or(triple, |(n, _)| n)
}

static CURRENT: OnceLock<String> = OnceLock::new();

/// Build for `triple` from now on: `--target`. Only the first choice
/// counts, as one run of the tool builds for one target.
pub fn select(triple: &str) {
    let _ = CURRENT.set(triple.to_string());
}

/// The target this run builds for: the one `--target` chose, or the host.
pub fn current() -> &'static str {
    CURRENT.get().map_or(host_triple(), String::as_str)
}

/// Whether this run builds for another machine than the one it runs on.
pub fn cross() -> bool {
    current() != host_triple()
}

/// The parsed form of [`current`], for the backends.
pub fn current_parsed() -> Triple {
    Triple::from_str(current()).unwrap_or_else(|_| Triple::host())
}

/// The host's runtime with the `crypto` package's operations and AWS-LC
/// linked in, for programs that use `crypto` or `tls`.
static CRYPTO_RUNTIME: &[u8] = include_bytes!(env!("DOVY_RUNTIME_CRYPTO_LIB"));

/// WebAssembly's, when a clang was there to compile AWS-LC for it.
static CRYPTO_RUNTIMES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/crypto_runtimes.rs"));

/// The runtime for `triple` with cryptography (chapter 17.8), if this `dovy`
/// carries one.
pub fn crypto_runtime(triple: &str) -> Result<&'static [u8], String> {
    if let Some((_, bytes)) = CRYPTO_RUNTIMES.iter().find(|(t, _)| *t == triple) {
        return Ok(bytes);
    }
    if triple != host_triple() || CRYPTO_RUNTIME.is_empty() {
        return Err(format!(
            "the `crypto` and `tls` packages are available when building for the machine dovy runs on \
             and for WebAssembly, not yet for {}",
            name_of(triple)
        ));
    }
    Ok(CRYPTO_RUNTIME)
}

/// Whether this `dovy` carries `triple`'s runtime with cryptography.
pub fn carries_crypto(triple: &str) -> bool {
    CRYPTO_RUNTIMES.iter().any(|(t, _)| *t == triple)
}

/// Whether `triple` is a page's (`wasm32-web`, chapter 23.5).
pub fn web(triple: &str) -> bool {
    triple == "wasm32-unknown-unknown"
}

/// Whether `triple` is WebAssembly for a host with a system interface
/// (`wasm32-wasi`).
pub fn wasi(triple: &str) -> bool {
    triple.starts_with("wasm32-wasi")
}

/// Whether `triple` is one of WebAssembly's.
pub fn wasm(triple: &str) -> bool {
    triple.starts_with("wasm32")
}

/// Whether `triple` is a microcontroller's, with no operating system
/// (chapter 23.8).
pub fn board(triple: &str) -> bool {
    triple.contains("-none-eabi") || triple.starts_with("riscv32") && triple.ends_with("-none-elf")
}

/// Whether `triple` has 32-bit addresses: LLVM alone writes its code, and
/// its runtime is `dovy_runtime_web`.
pub fn small(triple: &str) -> bool {
    wasm(triple) || board(triple)
}

/// The runtime library for `triple`, if this `dovy` carries one.
pub fn runtime(triple: &str) -> Result<&'static [u8], String> {
    RUNTIMES.iter().find(|(t, _)| *t == triple).map(|(_, bytes)| *bytes).ok_or_else(|| {
        let carried: Vec<&str> = RUNTIMES.iter().map(|(t, _)| name_of(t)).collect();
        format!(
            "this dovy carries the runtime for {} only, not for {}; a release of dovy carries every native target's, \
             and a dovy built from source gets more with DOVY_RUNTIME_TARGETS (chapter 23.4)",
            carried.join(", "),
            name_of(triple)
        )
    })
}

/// The targets whose runtime this `dovy` carries.
pub fn carried() -> Vec<&'static str> {
    RUNTIMES.iter().map(|(t, _)| *t).collect()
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

/// Whether programs for `triple` use the MSVC conventions: `.obj`, `.lib`
/// and the MSVC linker.
pub fn msvc(triple: &str) -> bool {
    triple.contains("windows-msvc")
}

/// Whether `triple` is iOS or iPadOS, on a device or in the Simulator:
/// linked by Xcode's clang against the iPhoneOS or iPhoneSimulator SDK.
pub fn ios(triple: &str) -> bool {
    triple.contains("apple-ios")
}

/// The Xcode SDK of an iOS triple: `iphonesimulator` or `iphoneos`.
pub fn ios_sdk(triple: &str) -> &'static str {
    if triple.ends_with("-sim") { "iphonesimulator" } else { "iphoneos" }
}

/// Whether `triple` is Android, on a device (`aarch64`) or in the emulator
/// (`x86_64`): linked by the NDK's clang against its sysroot.
pub fn android(triple: &str) -> bool {
    triple.contains("-linux-android")
}

/// The oldest Android release a program for it runs on, as an API level:
/// 26 (Android 8.0), the first with what Dovy-UI uses everywhere (Vulkan
/// 1.0 with `VK_KHR_android_surface`, `AHardwareBuffer`, `AChoreographer`).
pub const ANDROID_API: u32 = 26;
