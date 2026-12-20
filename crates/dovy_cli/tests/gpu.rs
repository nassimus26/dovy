// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions (chapter 27.7) without a GPU: the build compiles
//! each kernel of tests/conformance/run/gpu_kernels.dovy to PTX, which
//! `ptxas` accepts, and to Metal source, which a C++ compiler accepts with
//! a stand-in for Metal's library; and the GPU form of the kernels, run on
//! the CPU by a harness that plays the GPU's threads, gives what the CPU
//! fallback of the launchers gives. Each check needs its tool (`llc` or
//! `clang` with the NVPTX target, `ptxas`, `clang++`) and is skipped
//! without it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dovy(dir: &Path, args: &[&str], emit: Option<&Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.args(args).current_dir(dir).env("NO_COLOR", "1");
    if let Some(e) = emit {
        c.env("DOVY_EMIT_KERNELS", e);
    }
    c.output().expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n")
}

/// Whether `tool` runs here.
fn have(tool: &str, arg: &str) -> bool {
    Command::new(tool).arg(arg).output().is_ok_and(|o| o.status.success())
}

/// The numbers of a printed list, `[1, 2.5]`.
fn numbers(line: &str) -> Vec<f64> {
    line.trim().trim_start_matches('[').trim_end_matches(']').split(", ").map(|n| n.parse().unwrap()).collect()
}

const KERNELS: [&str; 6] = ["saxpy", "collatz", "affine", "rowSums", "places", "outOfRange"];

#[test]
fn kernels_compile_to_ptx_and_metal_and_their_gpu_form_matches_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/conformance/run/gpu_kernels.dovy");
    let exe = dir.path().join("gpu_kernels");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let run = Command::new(&exe).output().expect("the program runs");
    let cpu = text(&run.stdout);
    assert_eq!(cpu, std::fs::read_to_string(root().join("tests/conformance/run/gpu_kernels.out")).unwrap());

    for k in KERNELS {
        assert!(emit.join(format!("{k}.ll")).is_file(), "no LLVM IR for `{k}`");
    }
    // f64 has no Metal form; the reason is written instead.
    let why = std::fs::read_to_string(emit.join("rowSums.metal.txt")).expect("the reason rowSums has no Metal form");
    assert!(why.contains("f64"), "{why}");

    // PTX, when this machine can write it.
    let ptx: Vec<PathBuf> = KERNELS.iter().map(|k| emit.join(format!("{k}.ptx"))).filter(|p| p.is_file()).collect();
    if ptx.len() == KERNELS.len() && have("ptxas", "--version") {
        for p in &ptx {
            let o = Command::new("ptxas")
                .arg("-arch=sm_70")
                .arg(p)
                .arg("-o")
                .arg(dir.path().join("k.cubin"))
                .output()
                .unwrap();
            assert!(o.status.success(), "ptxas refuses {}:\n{}", p.display(), text(&o.stderr));
        }
    } else {
        eprintln!("skipped: ptxas, or a tool that writes PTX, is missing");
    }

    // Metal source, checked as C++ with a stand-in for its library.
    if have("clang++", "--version") {
        let shim = root().join("tests/gpu/metal");
        for k in KERNELS.iter().filter(|k| **k != "rowSums") {
            let file = emit.join(format!("{k}.metal"));
            assert!(file.is_file(), "no Metal source for `{k}`");
            let o = Command::new("clang++")
                .args(["-std=c++17", "-fsyntax-only", "-Wall", "-Wno-unknown-attributes", "-Wno-unused-function"])
                .args(["-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-label"])
                .arg("-I")
                .arg(&shim)
                .args(["-x", "c++"])
                .arg(&file)
                .output()
                .unwrap();
            assert!(o.status.success(), "the Metal source of `{k}` does not compile:\n{}", text(&o.stderr));
        }
    } else {
        eprintln!("skipped: clang++ is missing");
    }

    // The GPU form, run on the CPU by the harness, gives the CPU's results.
    if !have("clang", "--version") || cfg!(windows) {
        eprintln!("skipped: clang is missing");
        return;
    }
    let mut c = Command::new("clang");
    c.arg("-O1").arg("-Wno-override-module").arg(root().join("tests/gpu/harness.c"));
    for k in ["saxpy", "collatz", "rowSums", "places", "outOfRange"] {
        c.arg(emit.join(format!("{k}.host.ll")));
    }
    let harness = dir.path().join("harness");
    let o = c.arg("-o").arg(&harness).output().unwrap();
    assert!(o.status.success(), "the harness does not build:\n{}", text(&o.stderr));
    let gpu = text(&Command::new(&harness).output().unwrap().stdout);
    let gpu: Vec<&str> = gpu.lines().collect();
    let cpu: Vec<&str> = cpu.lines().collect();
    // saxpy, collatz, rowSums, places: the same numbers.
    for (g, c) in [(0, 1), (1, 3), (2, 5), (3, 6)] {
        assert_eq!(numbers(gpu[g]), numbers(cpu[c]), "GPU form: {}, CPU: {}", gpu[g], cpu[c]);
    }
    assert_eq!(gpu[4], "failed 0");
    // The first failing thread is the one told, and the threads before it
    // wrote what they could.
    assert!(cpu[7].starts_with(gpu[5]), "GPU form: {}, CPU: {}", gpu[5], cpu[7]);
    assert_eq!(gpu[6], cpu[8]);
}

#[test]
fn a_kernel_that_needs_the_runtime_is_refused_at_its_call() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("main.dovy"),
        "import gpu.{Device, GpuSlice, Thread}\n\n\
         fun label(i: Int): String = \"item $i\"\n\n\
         @Kernel\n\
         fun named(thread: Thread, out: GpuSlice<Int>) {\n    out[thread.global.x] = label(thread.global.x).byteCount\n}\n\n\
         fun main() {\n    let dev = Device.cpu()\n    let o = dev.allocate<Int>(2).orFail(\"no memory\")\n    launchNamed(o.slice, on = dev, threads = 2).orFail(\"failed\")\n}\n",
    )
    .unwrap();
    let out = dovy(dir.path(), &["build", "main.dovy", "-o", "main"], None);
    assert!(!out.status.success(), "a kernel that builds strings was compiled");
    let err = text(&out.stderr);
    assert!(err.contains("kernel `named` cannot run on a GPU: `label`, which it calls,"), "{err}");
    assert!(err.contains("main.dovy:3:"), "the refusal is told where `label` builds its string: {err}");
}
