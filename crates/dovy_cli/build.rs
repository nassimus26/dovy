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
    for t in &targets {
        let lib = build_runtime(&cargo, &runtime, &target_dir, t);
        table.push_str(&format!("    ({t:?}, include_bytes!({:?}) as &[u8]),\n", lib.display().to_string()));
        if *t == target {
            println!("cargo:rustc-env=DOVY_RUNTIME_LIB={}", lib.display());
        }
    }
    table.push_str("]\n");
    std::fs::write(out.join("runtimes.rs"), table).unwrap();
    components(&runtime.join("src"), &out);
    println!("cargo:rustc-env=DOVY_HOST_TARGET={target}");
}

/// Build the runtime for one target: the path of its static library.
fn build_runtime(cargo: &str, runtime: &std::path::Path, target_dir: &std::path::Path, target: &str) -> PathBuf {
    let status = Command::new(cargo)
        .arg("build")
        .arg("--release")
        .arg("--manifest-path")
        .arg(runtime.join("Cargo.toml"))
        .arg("--target")
        .arg(target)
        .arg("--target-dir")
        .arg(target_dir)
        // The outer build's flags (coverage, sanitizers) are not meant for
        // the runtime that ships inside every Dovy program.
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .expect("could not run cargo to build the Dovy runtime");
    assert!(status.success(), "building the Dovy runtime for {target} failed");
    let file = if target.contains("msvc") { "dovy_runtime.lib" } else { "libdovy_runtime.a" };
    let lib = target_dir.join(target).join("release").join(file);
    assert!(lib.exists(), "the runtime library was not produced at {}", lib.display());
    lib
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
