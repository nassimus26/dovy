// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Build the runtime library for the target the `dovy` tool runs on and
//! embed it, so the tool is one file with nothing to install beside it
//! (chapter 18.1).
//!
//! The runtime has its own Cargo workspace (it is freestanding and aborts
//! on panic), so it is built by a nested `cargo` into this build's output
//! directory.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let runtime = manifest_dir.join("../dovy_runtime");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target = std::env::var("TARGET").unwrap();
    let cargo = std::env::var("CARGO").unwrap();

    println!("cargo:rerun-if-changed={}", runtime.join("src").display());
    println!("cargo:rerun-if-changed={}", runtime.join("Cargo.toml").display());
    println!("cargo:rerun-if-changed={}", manifest_dir.join("../dovy_runtime_web/src").display());
    println!("cargo:rerun-if-changed={}", manifest_dir.join("../dovy_runtime_web/Cargo.toml").display());
    println!("cargo:rerun-if-changed={}", manifest_dir.join("../dovy_runtime_web/build.rs").display());

    // The host's runtime, then one for each other target named in
    // DOVY_RUNTIME_TARGETS (Rust triples, comma-separated): a release of
    // the tool lists every native target, so that any host builds for any
    // of them (chapter 23.4).
    println!("cargo:rerun-if-env-changed=DOVY_RUNTIME_TARGETS");
    let mut targets = vec![target.clone()];
    for t in std::env::var("DOVY_RUNTIME_TARGETS").unwrap_or_default().split(',') {
        let t = t.trim();
        if !t.is_empty() && !targets.iter().any(|x| x == t) {
            targets.push(t.to_string());
        }
    }
    let target_dir = out.join("runtime");
    let mut table = String::from("&[\n");
    // The other targets' standard libraries may live in another toolchain
    // than the one building the tool (Homebrew's Rust has only the host's;
    // rustup's has what `rustup target add` added): DOVY_RUNTIME_CARGO
    // names its cargo.
    println!("cargo:rerun-if-env-changed=DOVY_RUNTIME_CARGO");
    let other_cargo = std::env::var("DOVY_RUNTIME_CARGO").unwrap_or_else(|_| cargo.clone());
    for t in &targets {
        let with = if *t == target { &cargo } else { &other_cargo };
        // A page and a microcontroller have a runtime of their own
        // (chapters 23.5 and 23.8).
        let web = manifest_dir.join("../dovy_runtime_web");
        let source = if t.starts_with("wasm32") || t.contains("-none-") { &web } else { &runtime };
        let lib = build_runtime(with, source, &target_dir, t);
        table.push_str(&format!("    ({t:?}, include_bytes!({:?}) as &[u8]),\n", lib.display().to_string()));
        if *t == target {
            println!("cargo:rustc-env=DOVY_RUNTIME_LIB={}", lib.display());
        }
    }
    table.push_str("]\n");
    std::fs::write(out.join("runtimes.rs"), table).unwrap();
    crypto_runtime(&cargo, &runtime, &out, &target);
    components(&runtime.join("src"), &out);
    println!("cargo:rustc-env=DOVY_HOST_TARGET={target}");
}

/// The host's runtime with the `crypto` package's operations, and AWS-LC's
/// `libcrypto` in the same archive, for programs that use `crypto` or
/// `tls` (chapter 17.8). Other targets do not have it yet.
fn crypto_runtime(cargo: &str, runtime: &std::path::Path, out: &std::path::Path, target: &str) {
    let lib = build_runtime_with(cargo, runtime, &out.join("runtime-crypto"), target, &["--features", "crypto"]);
    let combined = out.join("libdovy_runtime_crypto.a");
    let crypto = std::env::var("DEP_AWS_LC_0_47_0_LIBCRYPTO_PATH").ok().map(PathBuf::from).filter(|p| p.is_file());
    println!("cargo:rerun-if-env-changed=DEP_AWS_LC_0_47_0_LIBCRYPTO_PATH");
    let merged = crypto.is_some_and(|crypto| merge_archives(&lib, &crypto, &combined, &out.join("crypto-objects")));
    if merged {
        println!("cargo:rustc-env=DOVY_RUNTIME_CRYPTO_LIB={}", combined.display());
    } else {
        // No AWS-LC for this host: programs using `crypto` are refused.
        std::fs::write(&combined, b"").unwrap();
        println!("cargo:rustc-env=DOVY_RUNTIME_CRYPTO_LIB={}", combined.display());
    }
}

/// `first`'s members then `second`'s in `out`, with the system's `ar`.
fn merge_archives(
    first: &std::path::Path,
    second: &std::path::Path,
    out: &std::path::Path,
    scratch: &std::path::Path,
) -> bool {
    if cfg!(windows) {
        return merge_with_lib_exe(first, second, out);
    }
    let _ = std::fs::remove_dir_all(scratch);
    std::fs::create_dir_all(scratch).unwrap();
    std::fs::copy(first, out).unwrap();
    let ok = Command::new("ar").arg("x").arg(second).current_dir(scratch).status().is_ok_and(|s| s.success());
    if !ok {
        return false;
    }
    let mut objects: Vec<PathBuf> = std::fs::read_dir(scratch)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "o"))
        .collect();
    objects.sort();
    let ok = Command::new("ar").arg("rs").arg(out).args(&objects).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_dir_all(scratch);
    ok
}

/// On Windows, `lib.exe` makes one library of two.
#[cfg(windows)]
fn merge_with_lib_exe(first: &std::path::Path, second: &std::path::Path, out: &std::path::Path) -> bool {
    let target = std::env::var("TARGET").unwrap_or_default();
    let Some(tool) = cc::windows_registry::find_tool(&target, "lib.exe") else { return false };
    let mut out_arg = std::ffi::OsString::from("/OUT:");
    out_arg.push(out);
    tool.to_command().arg("/NOLOGO").arg(out_arg).arg(first).arg(second).status().is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn merge_with_lib_exe(_: &std::path::Path, _: &std::path::Path, _: &std::path::Path) -> bool {
    false
}

/// Build the runtime for one target: the path of its static library.
fn build_runtime(cargo: &str, runtime: &std::path::Path, target_dir: &std::path::Path, target: &str) -> PathBuf {
    build_runtime_with(cargo, runtime, target_dir, target, &[])
}

fn build_runtime_with(
    cargo: &str,
    runtime: &std::path::Path,
    target_dir: &std::path::Path,
    target: &str,
    extra: &[&str],
) -> PathBuf {
    let mut command = Command::new(cargo);
    // Another toolchain's cargo uses its own rustc, not the outer build's.
    if std::env::var("DOVY_RUNTIME_CARGO").is_ok_and(|c| c == cargo) {
        command
            .env("RUSTC", std::path::Path::new(cargo).with_file_name("rustc"))
            .env_remove("RUSTC_WRAPPER")
            .env_remove("RUSTC_WORKSPACE_WRAPPER");
    }
    // The outer build's flags (coverage, sanitizers) are not meant for the
    // runtime that ships inside every Dovy program.
    command.env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS").env_remove("CARGO_BUILD_RUSTFLAGS");
    if target.contains("linux") {
        // The profiler finds the Dovy function that called the runtime by
        // its frame record. Rust writes none on Linux unless told to, and
        // an allocation would then count for that function's caller.
        command.env("RUSTFLAGS", "-C force-frame-pointers=yes");
    }
    let status = command
        .arg("build")
        .arg("--release")
        .args(extra)
        .arg("--manifest-path")
        .arg(runtime.join("Cargo.toml"))
        .arg("--target")
        .arg(target)
        .arg("--target-dir")
        .arg(target_dir)
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .expect("could not run cargo to build the Dovy runtime");
    assert!(status.success(), "building the Dovy runtime for {target} failed");
    let file = if target.contains("msvc") { "dovy_runtime.lib" } else { "libdovy_runtime.a" };
    let lib = target_dir.join(target).join("release").join(file);
    assert!(lib.exists(), "the runtime library was not produced at {}", lib.display());
    without_debug_info(&lib, target)
}

/// `lib` without the debug information of Rust's own libraries, which the
/// linker would copy into every Dovy program (about 1 MB) where the format
/// keeps it in the program: ELF, and DWARF in a Windows program. With
/// `rust-objcopy`, which comes with Rust; `lib` as it is without it.
fn without_debug_info(lib: &std::path::Path, target: &str) -> PathBuf {
    if !target.contains("linux") && !target.ends_with("windows-gnu") {
        return lib.to_path_buf();
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let Ok(sysroot) = Command::new(rustc).args(["--print", "sysroot"]).output() else { return lib.to_path_buf() };
    let sysroot = PathBuf::from(String::from_utf8_lossy(&sysroot.stdout).trim());
    let host = std::env::var("HOST").unwrap();
    let tool = sysroot.join("lib/rustlib").join(host).join("bin/rust-objcopy");
    let small = lib.with_file_name("dovy_runtime_small.a");
    // Beside the program itself is not where it looks for Rust's LLVM.
    let done = Command::new(tool)
        .env("LD_LIBRARY_PATH", sysroot.join("lib"))
        .arg("--strip-debug")
        .arg(lib)
        .arg(&small)
        .output()
        .is_ok_and(|o| o.status.success());
    if done { small } else { lib.to_path_buf() }
}

/// Which runtime component (source module) defines each exported
/// `dovy_rt_*` function, for `dovy build --size-report` (chapter 23.7): the
/// exported names carry no module path of their own.
fn components(src: &std::path::Path, out: &std::path::Path) {
    let mut table = String::from("&[\n");
    let mut files: Vec<_> = std::fs::read_dir(src).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    for file in files {
        let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else { continue };
        let component = if stem == "lib" { "core" } else { stem };
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for line in text.lines() {
            let Some(at) = line.find("fn dovy_rt_") else { continue };
            if !line.contains("extern \"C\"") {
                continue;
            }
            let name: String = line[at + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            table.push_str(&format!("    ({name:?}, {component:?}),\n"));
        }
    }
    table.push_str("]\n");
    std::fs::write(out.join("runtime_components.rs"), table).unwrap();
}
