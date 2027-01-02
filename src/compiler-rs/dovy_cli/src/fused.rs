// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The kernels of `@Fused` functions (chapters 27.6 and 21.8): each
//! function's `linalg` lowering, from `dovy_hir::fused`, compiled by
//! `mlir-opt`, `mlir-translate` and clang into an object the build links.
//! Without MLIR's tools, or when building for another machine, a stub
//! object says the kernel is missing and the function runs its loop
//! written in Dovy, which gives the same results.
//!
//! The compiler written in Dovy does the same in
//! `src/compiler/src/driver/fused.dovy`.

use crate::project::Unit;
use std::path::{Path, PathBuf};
use std::process::Command;

/// MLIR's lowering, from `linalg` on buffers to the LLVM dialect. The
/// kernels call the C library's math functions, as the prelude does.
const PASSES: [&str; 10] = [
    "--convert-linalg-to-loops",
    "--expand-strided-metadata",
    "--lower-affine",
    "--convert-scf-to-cf",
    "--arith-expand",
    "--convert-arith-to-llvm",
    "--finalize-memref-to-llvm",
    "--convert-func-to-llvm",
    "--convert-cf-to-llvm",
    "--reconcile-unrealized-casts",
];

/// `mlir-opt` and `mlir-translate`: from `DOVY_MLIR` (their directory),
/// the toolchain component of this version (`dovy toolchain mlir`), LLVM's
/// tools or `PATH`, or beside clang.
pub(crate) fn tools() -> Option<(PathBuf, PathBuf)> {
    let pair = |dir: &Path| {
        let (o, t) = (dir.join(crate::toolchains::MLIR_OPT), dir.join(crate::toolchains::MLIR_TRANSLATE));
        (o.is_file() && t.is_file()).then_some((o, t))
    };
    if let Some(dir) = std::env::var_os("DOVY_MLIR") {
        return pair(Path::new(&dir));
    }
    if let Some(component) = pair(&crate::toolchains::mlir_dir().join("bin")) {
        return Some(component);
    }
    if let (Some(o), Some(t)) = (crate::toolchain::tool("mlir-opt"), crate::toolchain::tool("mlir-translate")) {
        return Some((o, t));
    }
    let mut clang = crate::toolchain::tool("clang")?;
    // `clang` alone is looked for on `PATH`, to find its directory.
    if !clang.is_absolute() {
        let path = std::env::var_os("PATH")?;
        clang = std::env::split_paths(&path).map(|d| d.join(&clang)).find(|p| p.is_file())?;
    }
    let real = std::fs::canonicalize(&clang).ok()?;
    pair(real.parent()?)
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("cannot run {what}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{what} failed:\n{}", String::from_utf8_lossy(&out.stderr).trim_end()));
    }
    Ok(())
}

/// Compiles the kernels of the unit's `@Fused` functions: the objects to
/// link. `cpu` is the processor of a release build's `--cpu`, which they
/// are compiled for like the rest of the program.
pub fn objects(unit: &Unit, cpu: Option<&str>) -> Result<Vec<String>, String> {
    let parses: Vec<dovy_syntax::Parse> = (0..unit.files.len())
        .filter(|&i| !unit.files[i].generated && unit.files[i].text.contains("@Fused"))
        .map(|i| unit.scan_parse(i))
        .collect();
    let kernels = dovy_hir::fused::kernels(&parses);
    if kernels.is_empty() {
        return Ok(Vec::new());
    }
    let mut objects = Vec::new();
    let dir = unit.out_dir.join("mlir");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let clang = crate::toolchain::tool("clang").unwrap_or_else(|| PathBuf::from("clang"));
    let native = !crate::toolchain::current()?.cross;
    // Windows code is position-independent without it, and clang refuses
    // it for MSVC targets.
    let pic: &[&str] = if crate::targets::current().contains("windows") { &[] } else { &["-fPIC"] };
    let tools = if native && std::env::var_os("DOVY_NO_MLIR").is_none() { tools() } else { None };
    let cpu = dovy_codegen_llvm::cpu_flag(cpu, &crate::targets::current_parsed());
    for k in kernels {
        let base = dir.join(&k.symbol);
        let write = |ext: &str, text: &str| {
            let p = base.with_extension(ext);
            std::fs::write(&p, text).map(|_| p).map_err(|e| format!("cannot write {}: {e}", base.display()))
        };
        write("tensor.mlir", &k.tensor)?;
        let object = base.with_extension("o");
        match &tools {
            Some((opt, translate)) => {
                let linalg = write("mlir", &k.linalg)?;
                let llvm = base.with_extension("llvm.mlir");
                let ir = base.with_extension("ll");
                run(Command::new(opt).arg(&linalg).args(PASSES).arg("-o").arg(&llvm), "mlir-opt")?;
                run(Command::new(translate).arg("--mlir-to-llvmir").arg(&llvm).arg("-o").arg(&ir), "mlir-translate")?;
                // Contraction to fused multiply-adds is off, as in Dovy's
                // own code (25), so the kernel rounds as the loop does.
                run(
                    Command::new(&clang)
                        .args(["-O3", "-ffp-contract=off", "-Wno-override-module", "-c"])
                        .args(&cpu)
                        .args(pic)
                        .arg(&ir)
                        .arg("-o")
                        .arg(&object),
                    "clang",
                )?;
            }
            None => {
                let c = write(
                    "c",
                    &format!(
                        "/* No MLIR tools: the @Fused function runs its loop. */\nlong {s}_ready(void) {{ return 0; }}\nvoid {s}_kernel(void) {{}}\n",
                        s = k.symbol
                    ),
                )?;
                let mut cmd = Command::new(&clang);
                cmd.args(crate::toolchain::current()?.target_flags())
                    .args(["-O2", "-c"])
                    .args(pic)
                    .arg(&c)
                    .arg("-o")
                    .arg(&object);
                run(&mut cmd, "clang")?;
            }
        }
        objects.push(object.display().to_string());
    }
    Ok(objects)
}
