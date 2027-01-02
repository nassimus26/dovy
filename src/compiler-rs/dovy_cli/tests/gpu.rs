// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions (chapter 27.7) without a GPU: the build compiles
//! each kernel of tests/conformance/run/gpu_kernels.dovy to PTX, which
//! `ptxas` accepts, and to Metal source, which a C++ compiler accepts with
//! a stand-in for Metal's library; and the GPU form of the kernels, run on
//! the CPU by a harness that plays the GPU's threads, gives what the CPU
//! fallback of the launchers gives. Each check needs its tool (`llc` or
//! `clang` with the NVPTX target, `ptxas`, `clang++`) and is skipped
//! without it. The mathematical functions of tests/conformance/run/
//! gpu_math.dovy are checked the same way, against the tolerances of
//! chapter 27.
//!
//! `DOVY_GPU_REQUIRED` names the backends whose tools a machine is known
//! to have (`vulkan`, `webgpu`, `amdgpu`, `ptx`, `metal`, `clang`, or `all`): there a
//! check that would be skipped fails instead, so CI says when a driver it
//! installs stops being found.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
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

/// Skip a check of `backend` because of `why`: a failure where
/// `DOVY_GPU_REQUIRED` says the backend's tools are installed.
fn skip(backend: &str, why: &str) {
    let required = std::env::var("DOVY_GPU_REQUIRED").unwrap_or_default();
    if required.split(',').map(str::trim).any(|b| b == backend || b == "all") {
        panic!("DOVY_GPU_REQUIRED expects {backend} here, but {why}");
    }
    // Not `eprintln!`, which a passing test's output keeps to itself: a run
    // must show what it did not check.
    let _ = writeln!(std::io::stderr(), "skipped ({backend}): {why}");
}

/// Whether `tool` runs here.
fn have(tool: &str, arg: &str) -> bool {
    Command::new(tool).arg(arg).output().is_ok_and(|o| o.status.success())
}

/// Whether clang reads Metal sources here, as C++ over the stand-in headers
/// of tests/gpu/metal. Not on Windows, whose `long` has 32 bits (Metal's
/// has 64) and whose standard library refuses the clang of CI's machines.
fn reads_metal() -> bool {
    !cfg!(windows) && have("clang++", "--version")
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
        skip("ptx", "ptxas, or a tool that writes PTX, is missing");
    }

    // Metal source, checked as C++ with a stand-in for its library.
    if reads_metal() {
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
        skip("metal", "clang++ is missing");
    }

    // The GPU form, run on the CPU by the harness, gives the CPU's results.
    if !have("clang", "--version") || cfg!(windows) {
        skip("clang", "clang is missing");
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

/// The kernels as AMD code objects, one per architecture, each an AMDGPU
/// ELF with the kernel's descriptor; and launched through ROCm: the build
/// embeds them, `Device.openRocm()` loads HIP (here the stand-in of
/// tests/gpu/hip/standin.c, which plays a gfx90a GPU), tries each code
/// object until one loads, and runs the kernels with the arguments packed
/// as for CUDA. The stand-in runs their host form, so the results are the
/// CPU's.
#[test]
fn kernels_compile_to_amd_code_objects_and_run_through_rocm() {
    let llc_amd = Command::new("llc").arg("--version").output().is_ok_and(|o| text(&o.stdout).contains("amdgcn"));
    if !llc_amd || !have("ld.lld", "--version") || !have("clang", "--version") || cfg!(windows) {
        skip("amdgpu", "llc with the AMDGPU target, ld.lld or clang is missing");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/gpu/hip/rocm.dovy");
    let exe = dir.path().join("rocm");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let kernels = ["saxpy", "collatz", "rowSums", "places", "outOfRange"];
    for k in kernels {
        for arch in ["gfx906", "gfx908", "gfx90a", "gfx942", "gfx1030", "gfx1100"] {
            let code = std::fs::read(emit.join(format!("{k}.{arch}.hsaco"))).expect("a code object");
            assert_eq!(&code[..4], b"\x7fELF", "{k} for {arch}");
            assert_eq!(u16::from_le_bytes([code[0x12], code[0x13]]), 224, "{k} for {arch} is not an AMDGPU ELF");
            let kd = format!("{k}.kd\0");
            assert!(code.windows(kd.len()).any(|w| w == kd.as_bytes()), "no `{k}.kd` in the code object for {arch}");
        }
    }
    // The stand-in HIP, with the kernels' host form.
    let lib = dir.path().join("libstandin.so");
    let mut c = Command::new("clang");
    c.args(["-O1", "-shared", "-fPIC", "-Wno-override-module"]).arg(root().join("tests/gpu/hip/standin.c"));
    for k in kernels {
        c.arg(emit.join(format!("{k}.host.ll")));
    }
    let o = c.arg("-o").arg(&lib).output().unwrap();
    assert!(o.status.success(), "the stand-in does not build:\n{}", text(&o.stderr));
    let run = Command::new(&exe).env("DOVY_HIP_LIBRARY", &lib).output().expect("the program runs");
    assert!(run.status.success(), "{}{}", text(&run.stdout), text(&run.stderr));
    assert_eq!(text(&run.stdout), std::fs::read_to_string(root().join("tests/gpu/hip/rocm.out")).unwrap());
    // Each launch went to the GPU, in blocks of the size asked.
    let log = text(&run.stderr);
    for line in ["saxpy over 3 blocks of 2", "collatz over 1 blocks of 256", "places over 3 blocks of 3"] {
        assert!(log.contains(&format!("stand-in: {line}")), "no `{line}` in:\n{log}");
    }
    // Without HIP, `openRocm` says so.
    let none = Command::new(&exe).env("DOVY_HIP_LIBRARY", dir.path().join("none.so")).output().unwrap();
    assert!(!none.status.success());
    assert!(text(&none.stderr).contains("no ROCm: libamdhip64 is not installed"), "{}", text(&none.stderr));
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

/// Whether `gpu` is `cpu` within `tolerance`, relative to the larger of 1
/// and `cpu`: NaN and the infinities alike.
fn close(gpu: f64, cpu: f64, tolerance: f64) -> bool {
    if cpu.is_nan() || cpu.is_infinite() {
        return gpu.to_bits() == cpu.to_bits() || (gpu.is_nan() && cpu.is_nan());
    }
    (gpu - cpu).abs() <= tolerance * cpu.abs().max(1.0)
}

#[test]
fn math_functions_in_kernels_compile_for_cuda_and_metal_and_match_the_c_library() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/conformance/run/gpu_math.dovy");
    let exe = dir.path().join("gpu_math");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    // Rounded, the same with every C library; whole, what the GPU form is
    // checked against below.
    let shown = text(&Command::new(&exe).output().expect("the program runs").stdout);
    assert_eq!(shown, std::fs::read_to_string(root().join("tests/conformance/run/gpu_math.out")).unwrap());
    let cpu = text(&Command::new(&exe).arg("exact").output().expect("the program runs").stdout);

    // CUDA: only the library functions a kernel calls go in its code.
    let ir = std::fs::read_to_string(emit.join("activations.ll")).unwrap();
    assert!(ir.contains("define internal float @dovy_gpu_erff("), "no erff in the kernel's IR");
    assert!(!ir.contains("@dovy_gpu_atan2("), "atan2, which `activations` never calls, is in its IR");
    let ptx: Vec<PathBuf> =
        ["activations", "science"].iter().map(|k| emit.join(format!("{k}.ptx"))).filter(|p| p.is_file()).collect();
    if ptx.len() == 2 && have("ptxas", "--version") {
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
    }
    for p in &ptx {
        assert!(!std::fs::read_to_string(p).unwrap().contains(".extern"), "{} calls outside itself", p.display());
    }

    // Metal: `f32` through its `precise` functions; `f64` has no Metal form.
    let why = std::fs::read_to_string(emit.join("science.metal.txt")).expect("the reason science has no Metal form");
    assert!(why.contains("f64"), "{why}");
    let metal = std::fs::read_to_string(emit.join("activations.metal")).expect("the Metal source of activations");
    for f in ["precise::exp(", "precise::tanh(", "precise::pow(", "dovy_erf(", "dovy_log1p("] {
        assert!(metal.contains(f), "the Metal source does not call {f}");
    }
    if reads_metal() {
        let o = Command::new("clang++")
            .args(["-std=c++17", "-fsyntax-only", "-Wall", "-Wno-unknown-attributes", "-Wno-unused-function"])
            .args(["-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-label"])
            .arg("-I")
            .arg(root().join("tests/gpu/metal"))
            .args(["-x", "c++"])
            .arg(emit.join("activations.metal"))
            .output()
            .unwrap();
        assert!(o.status.success(), "the Metal source of `activations` does not compile:\n{}", text(&o.stderr));
    }

    // The GPU form, run on the CPU by the harness, gives the C library's
    // results within the tolerances: 4e-7 relative for `f32`, 1e-13 for
    // `f64`, of the larger of 1 and the result.
    if !have("clang", "--version") || cfg!(windows) {
        skip("clang", "clang is missing");
        return;
    }
    let harness = dir.path().join("math_harness");
    let o = Command::new("clang")
        .arg("-O1")
        .arg("-Wno-override-module")
        .arg(root().join("tests/gpu/math_harness.c"))
        .arg(emit.join("activations.host.ll"))
        .arg(emit.join("science.host.ll"))
        .arg("-lm")
        .arg("-o")
        .arg(&harness)
        .output()
        .unwrap();
    assert!(o.status.success(), "the harness does not build:\n{}", text(&o.stderr));
    let gpu = text(&Command::new(&harness).output().unwrap().stdout);
    let gpu: Vec<&str> = gpu.lines().collect();
    let cpu: Vec<&str> = cpu.lines().collect();
    // macOS's C library is further from the exact results.
    let fine = if cfg!(target_os = "macos") { 1e-12 } else { 1e-13 };
    for (g, c, tolerance) in [(0, 1, 4e-7), (1, 3, fine)] {
        let (gs, cs) = (numbers(gpu[g]), numbers(cpu[c]));
        assert_eq!(gs.len(), cs.len());
        for (i, (a, b)) in gs.iter().zip(&cs).enumerate() {
            assert!(close(*a, *b, tolerance), "result {i}: GPU form {a}, CPU {b}");
        }
    }
    assert_eq!(gpu[2], "failed 0");
}

#[test]
fn a_kernel_calling_a_c_function_other_than_mathematics_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("main.dovy"),
        "import gpu.{Device, GpuSlice, Thread}\n\n\
         @Kernel\n\
         fun gammas(thread: Thread, out: GpuSlice<f64>) {\n    out[thread.global.x] = f64(thread.global.x + 1).gamma()\n}\n\n\
         fun main() {\n    let dev = Device.cpu()\n    let o = dev.allocate<f64>(2).orFail(\"no memory\")\n    launchGammas(o.slice, on = dev, threads = 2).orFail(\"failed\")\n}\n",
    )
    .unwrap();
    let out = dovy(dir.path(), &["build", "main.dovy", "-o", "main"], None);
    assert!(!out.status.success(), "a kernel calling tgamma was compiled");
    let err = text(&out.stderr);
    assert!(err.contains("kernel `gammas` cannot run on a GPU"), "{err}");
    assert!(err.contains("tgamma"), "the refusal names the C function: {err}");
}

#[test]
fn shared_memory_and_sync_compile_for_cuda_and_metal_and_their_gpu_form_matches_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/conformance/run/gpu_shared.dovy");
    let exe = dir.path().join("gpu_shared");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let cpu = text(&Command::new(&exe).output().expect("the program runs").stdout);
    assert_eq!(cpu, std::fs::read_to_string(root().join("tests/conformance/run/gpu_shared.out")).unwrap());

    // CUDA: the arrays in shared memory, `sync` a barrier.
    let ir = std::fs::read_to_string(emit.join("blockSums.ll")).unwrap();
    assert!(ir.contains("@dovy_shared_0 = internal addrspace(3) global [256 x i8]"), "{ir}");
    assert!(ir.contains("call void @llvm.nvvm.barrier0()"));
    let kernels = ["blockSums", "reverseBlocks", "ownSlots"];
    let ptx: Vec<PathBuf> = kernels.iter().map(|k| emit.join(format!("{k}.ptx"))).filter(|p| p.is_file()).collect();
    if ptx.len() == kernels.len() && have("ptxas", "--version") {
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
    }

    // Metal: `threadgroup` arrays and barriers.
    let metal = std::fs::read_to_string(emit.join("reverseBlocks.metal")).unwrap();
    assert!(metal.contains("threadgroup float4 dovy_room_1[4];"), "{metal}");
    assert!(metal.contains("threadgroup_barrier(mem_flags::mem_threadgroup);"));
    if reads_metal() {
        for k in kernels {
            let o = Command::new("clang++")
                .args(["-std=c++17", "-fsyntax-only", "-Wall", "-Wno-unknown-attributes", "-Wno-unused-function"])
                .args(["-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-label"])
                .arg("-I")
                .arg(root().join("tests/gpu/metal"))
                .args(["-x", "c++"])
                .arg(emit.join(format!("{k}.metal")))
                .output()
                .unwrap();
            assert!(o.status.success(), "the Metal source of `{k}` does not compile:\n{}", text(&o.stderr));
        }
    }

    // The GPU form, each block's threads at once on POSIX threads, gives
    // the CPU's results.
    if !have("clang", "--version") || cfg!(windows) {
        skip("clang", "clang is missing");
        return;
    }
    let harness = dir.path().join("shared_harness");
    let mut c = Command::new("clang");
    c.arg("-O1").arg("-Wno-override-module").arg(root().join("tests/gpu/shared_harness.c"));
    for k in kernels {
        c.arg(emit.join(format!("{k}.host.ll")));
    }
    let o = c.args(["-lpthread", "-lm", "-o"]).arg(&harness).output().unwrap();
    assert!(o.status.success(), "the harness does not build:\n{}", text(&o.stderr));
    let gpu = text(&Command::new(&harness).output().unwrap().stdout);
    let gpu: Vec<&str> = gpu.lines().collect();
    let cpu: Vec<&str> = cpu.lines().collect();
    assert_eq!(gpu[0], cpu[0]);
    assert_eq!(gpu[1], cpu[2]);
    assert_eq!(gpu[2], cpu[3]);
    assert_eq!(gpu[3], "failed 0");
}

#[test]
fn the_gpu_package_own_kernels_compile_for_cuda_and_metal_and_their_gpu_form_matches_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/conformance/run/gpu_own_kernels.dovy");
    let exe = dir.path().join("gpu_own_kernels");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let cpu = text(&Command::new(&exe).output().expect("the program runs").stdout);
    assert_eq!(cpu, std::fs::read_to_string(root().join("tests/conformance/run/gpu_own_kernels.out")).unwrap());
    let kernels = ["matmulTiles", "softmaxRowTiles", "layerNormRowTiles"];
    for k in kernels {
        let ir = std::fs::read_to_string(emit.join(format!("{k}.ll"))).unwrap();
        assert!(ir.contains("addrspace(3) global") && ir.contains("@llvm.nvvm.barrier0()"), "{k}:\n{ir}");
        let p = emit.join(format!("{k}.ptx"));
        if p.is_file() && have("ptxas", "--version") {
            let o = Command::new("ptxas").arg("-arch=sm_70").arg(&p).arg("-o").arg(dir.path().join("k.cubin")).output();
            let o = o.unwrap();
            assert!(o.status.success(), "ptxas refuses {k}:\n{}", text(&o.stderr));
        }
        if reads_metal() {
            let o = Command::new("clang++")
                .args(["-std=c++17", "-fsyntax-only", "-Wall", "-Wno-unknown-attributes", "-Wno-unused-function"])
                .args(["-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-label"])
                .arg("-I")
                .arg(root().join("tests/gpu/metal"))
                .args(["-x", "c++"])
                .arg(emit.join(format!("{k}.metal")))
                .output()
                .unwrap();
            assert!(o.status.success(), "the Metal source of `{k}` does not compile:\n{}", text(&o.stderr));
        }
    }
    if !have("clang", "--version") || cfg!(windows) {
        skip("clang", "clang is missing");
        return;
    }
    let harness = dir.path().join("own_harness");
    let mut c = Command::new("clang");
    c.args(["-O1", "-Wno-override-module", "-I"])
        .arg(root().join("tests/gpu"))
        .arg(root().join("tests/gpu/own_harness.c"));
    for k in kernels {
        c.arg(emit.join(format!("{k}.host.ll")));
    }
    let o = c.args(["-lpthread", "-lm", "-o"]).arg(&harness).output().unwrap();
    assert!(o.status.success(), "the harness does not build:\n{}", text(&o.stderr));
    let gpu = text(&Command::new(&harness).output().unwrap().stdout);
    let gpu: Vec<&str> = gpu.lines().collect();
    let cpu: Vec<&str> = cpu.lines().collect();
    assert_eq!(gpu[..3], cpu[..3]);
    assert_eq!(gpu[3], "failed 0");
}

/// The kernels as WGSL, run for real on WebGPU in headless Chromium
/// (SwiftShader where there is no GPU) by tests/gpu/webgpu/run.js, give
/// what the CPU fallback gives, and an `Int` past 32 bits fails the
/// thread; the kernels WebGPU cannot run (`f64`, `thread.sync()`) say why
/// instead. Skipped without node and Playwright.
#[test]
fn kernels_compile_to_wgsl_and_run_on_webgpu_as_on_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let mut cpu = Vec::new();
    for program in ["gpu_kernels", "gpu_shared"] {
        let source = root().join(format!("tests/conformance/run/{program}.dovy"));
        let exe = dir.path().join(program);
        let out = dovy(dir.path(), &["build", source.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
        assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
        cpu.push(text(&Command::new(&exe).output().expect("the program runs").stdout));
    }
    for (k, why) in [("rowSums", "f64"), ("blockSums", "thread.sync()"), ("reverseBlocks", "thread.sync()")] {
        let reason = std::fs::read_to_string(emit.join(format!("{k}.wgsl.txt"))).expect("why it has no WGSL");
        assert!(reason.contains(why), "{k}: {reason}");
    }
    let npm_root = Command::new("npm").args(["root", "-g"]).output().ok().map(|o| text(&o.stdout).trim().to_string());
    let node = |args: &[&std::ffi::OsStr]| {
        let mut c = Command::new("node");
        c.args(args);
        if let Some(r) = &npm_root {
            c.env("NODE_PATH", r);
        }
        c.output()
    };
    if !node(&["-e".as_ref(), "require('playwright')".as_ref()]).is_ok_and(|o| o.status.success()) {
        skip("webgpu", "node with Playwright is missing");
        return;
    }
    let run = node(&[root().join("tests/gpu/webgpu/run.js").as_os_str(), emit.as_os_str()]).unwrap();
    let gpu = text(&run.stdout);
    assert!(run.status.success(), "{gpu}{}", text(&run.stderr));
    let lines: Vec<&str> = gpu.lines().collect();
    if lines.first().is_some_and(|l| l.starts_with("error: ") && l.contains("requestAdapter")) {
        skip("webgpu", "this Chromium has no WebGPU");
        return;
    }
    let kernels: Vec<&str> = cpu[0].lines().collect();
    let shared: Vec<&str> = cpu[1].lines().collect();
    let want = [
        format!("saxpy: {}", kernels[1]),
        format!("collatz: {}", kernels[3]),
        format!("affine: {}", kernels[4]),
        format!("places: {}", kernels[6]),
        "kernel `outOfRange` failed in thread 2".to_string(),
        format!("outOfRange: {}", kernels[8]),
        // An `Int` past 32 bits fails the thread on WebGPU.
        "kernel `collatz` failed in thread 0".to_string(),
        "collatz: [0]".to_string(),
        format!("ownSlots: {}", shared[3]),
    ];
    assert_eq!(&lines[1..], &want.iter().map(String::as_str).collect::<Vec<_>>()[..], "WebGPU:\n{gpu}");
    assert!(kernels[7].starts_with(&want[4]), "{}", kernels[7]);
}

/// The kernels as SPIR-V for Vulkan (their WGSL translated by naga), which
/// `spirv-val` accepts, run on the first Vulkan device by
/// tests/gpu/vulkan/run.c (lavapipe where there is no GPU), give what the
/// CPU fallback gives, as on WebGPU. Skipped without a C compiler and the
/// Vulkan loader's headers, or without a Vulkan device.
#[test]
fn kernels_compile_to_spirv_and_run_on_vulkan_as_on_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let mut cpu = Vec::new();
    for program in ["gpu_kernels", "gpu_shared"] {
        let source = root().join(format!("tests/conformance/run/{program}.dovy"));
        let exe = dir.path().join(program);
        let out = dovy(dir.path(), &["build", source.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
        assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
        cpu.push(text(&Command::new(&exe).output().expect("the program runs").stdout));
    }
    let kernels = ["saxpy", "collatz", "affine", "places", "outOfRange", "ownSlots"];
    for k in kernels {
        let spv = emit.join(format!("{k}.spv"));
        let words = std::fs::read(&spv).unwrap_or_else(|_| panic!("no SPIR-V for `{k}`"));
        assert_eq!(&words[..4], &[0x03, 0x02, 0x23, 0x07], "{k}: not SPIR-V");
        if !have("spirv-val", "--version") {
            skip("vulkan", "spirv-val is missing");
        } else {
            let o = Command::new("spirv-val").args(["--target-env", "vulkan1.1"]).arg(&spv).output().unwrap();
            assert!(o.status.success(), "spirv-val refuses `{k}`:\n{}", text(&o.stderr));
        }
    }
    if cfg!(windows) || !have("cc", "--version") {
        skip("vulkan", "no C compiler");
        return;
    }
    let runner = dir.path().join("vulkan_run");
    let o = Command::new("cc")
        .arg("-O1")
        .arg(root().join("tests/gpu/vulkan/run.c"))
        .arg("-o")
        .arg(&runner)
        .args(["-lvulkan", "-lm"])
        .output()
        .unwrap();
    if !o.status.success() {
        skip("vulkan", &format!("the Vulkan runner does not build (no Vulkan headers?):\n{}", text(&o.stderr)));
        return;
    }
    let run = Command::new(&runner).arg(&emit).output().unwrap();
    let got = text(&run.stdout);
    assert!(run.status.success(), "{got}{}", text(&run.stderr));
    let lines: Vec<&str> = got.lines().collect();
    if lines.first().is_some_and(|l| l.starts_with("error: no Vulkan")) {
        skip("vulkan", lines[0]);
        return;
    }
    let out: Vec<&str> = cpu[0].lines().collect();
    let shared: Vec<&str> = cpu[1].lines().collect();
    let want = [
        format!("saxpy: {}", out[1]),
        format!("collatz: {}", out[3]),
        format!("affine: {}", out[4]),
        format!("places: {}", out[6]),
        "kernel `outOfRange` failed in thread 2".to_string(),
        format!("outOfRange: {}", out[8]),
        "kernel `collatz` failed in thread 0".to_string(),
        "collatz: [0]".to_string(),
        format!("ownSlots: {}", shared[3]),
    ];
    assert_eq!(&lines[1..], &want.iter().map(String::as_str).collect::<Vec<_>>()[..], "Vulkan:\n{got}");
}

/// A program launches its kernels on Vulkan itself (`Device.openVulkan`):
/// the SPIR-V the build embeds runs on the first Vulkan device (lavapipe
/// where there is no GPU) with the CPU's results, through buffers that
/// live in one mapped heap; `f64` and an `Int` past 32 bits say why they
/// do not run. Skipped without a Vulkan device.
#[test]
fn a_program_runs_its_kernels_on_vulkan() {
    if cfg!(windows) || cfg!(target_os = "macos") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let program = root().join("tests/gpu/vulkan/vulkan.dovy");
    let exe = dir.path().join("vulkan");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], None);
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let run = Command::new(&exe).output().expect("the program runs");
    let (stdout, stderr) = (text(&run.stdout), text(&run.stderr));
    if !run.status.success() && (stdout + &stderr).contains("no Vulkan") {
        skip("vulkan", text(&run.stderr).trim());
        return;
    }
    assert!(run.status.success(), "{}{}", text(&run.stdout), text(&run.stderr));
    let got = text(&run.stdout);
    let (device, rest) = got.split_once('\n').unwrap();
    assert!(!device.is_empty());
    assert_eq!(rest, std::fs::read_to_string(root().join("tests/gpu/vulkan/vulkan.out")).unwrap(), "on {device}");
    // With no driver the loader finds no device, and `openVulkan` says so.
    let none = Command::new(&exe)
        .env("VK_ICD_FILENAMES", dir.path().join("none.json"))
        .env("VK_DRIVER_FILES", dir.path().join("none.json"))
        .output()
        .unwrap();
    assert!(!none.status.success());
    assert!((text(&none.stdout) + &text(&none.stderr)).contains("Vulkan"), "{}", text(&none.stderr));
}

/// A kernel with a long line of checks (each index is one, and each sum of
/// it) runs on Vulkan as on the CPU: a branch out for each was more than
/// Mesa's CPU driver takes.
#[test]
fn a_kernel_of_many_checks_runs_on_vulkan() {
    if cfg!(windows) || cfg!(target_os = "macos") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let lines: String = (0..60).map(|k| format!("    y[{k} * n + i] = x[i] + {k}.0\n")).collect();
    let source = format!(
        "import gpu.{{Device, GpuSlice, Thread}}\n\n@Kernel\n\
         fun many(thread: Thread, x: GpuSlice<f32>, y: GpuSlice<f32>, n: Int) {{\n    let i = thread.global.x\n{lines}}}\n\n\
         fun main(): Result<Unit> {{\n    let dev = Device.openVulkan()?\n\
         \x20   let x = dev.upload([f32(1), f32(2), f32(3)])?\n    let y = dev.upload(List.generate(180) {{ _ -> f32(0) }})?\n\
         \x20   launchMany(x.slice, y.slice, 3, on = dev, threads = 3)?\n\
         \x20   print(y.read(0, 180)? == List.generate(180) {{ f32(it % 3 + 1 + it / 3) }})\n\
         \x20   print(launchMany(x.slice, y.slice, 3, on = dev, threads = 4) is Err)\n    Ok(Unit)\n}}\n"
    );
    let program = dir.path().join("many.dovy");
    std::fs::write(&program, source).unwrap();
    let exe = dir.path().join("many");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], None);
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let run = Command::new(&exe).output().expect("the program runs");
    if !run.status.success() && text(&run.stderr).contains("no Vulkan") {
        skip(if text(&run.stderr).contains("no Metal") { "metal" } else { "vulkan" }, text(&run.stderr).trim());
        return;
    }
    assert_eq!(text(&run.stdout), "true\ntrue\n", "{}", text(&run.stderr));
}

/// What LLVM made of a kernel is kept and used by the next build that has
/// the kernel, whatever else the program became; an entry that is damaged
/// is made again, and `DOVY_CACHE=0` keeps nothing.
#[test]
fn compiled_kernels_are_kept_for_the_next_build() {
    if !Command::new("llc").arg("--version").output().is_ok_and(|o| text(&o.stdout).contains("nvptx64")) {
        skip("ptx", "no LLVM with the NVPTX target");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let kept = home.join("cache").join("kernels");
    let program = dir.path().join("twice.dovy");
    let build = |last: &str, cache: &str| {
        let source = "import gpu.{Device, GpuSlice, Thread}\n\n@Kernel\nfun twice(thread: Thread, x: GpuSlice<f32>) {\n    \
             x[thread.global.x] *= 2.0\n}\n\nfun main(): Result<Unit> {\n    let dev = Device.cpu()\n    \
             let x = dev.upload([f32(1), f32(2)])?\n    launchTwice(x.slice, on = dev, threads = 2)?\n    ";
        std::fs::write(&program, format!("{source}{last}\n    Ok(Unit)\n}}\n")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", program.to_str().unwrap(), "-o", dir.path().join("twice").to_str().unwrap()])
            .env("DOVY_HOME", &home)
            .env("DOVY_CACHE", cache)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
        let run = Command::new(dir.path().join("twice")).output().unwrap();
        text(&run.stdout)
    };
    assert_eq!(build("print(x.read(0, 2)?)", "0"), "[2, 4]\n");
    assert!(!kept.exists());
    let files = || -> Vec<_> { std::fs::read_dir(&kept).unwrap().map(|f| f.unwrap().path()).collect() };
    assert_eq!(build("print(x.read(0, 1)?)", "1"), "[2]\n");
    let first = files();
    assert_eq!(first.len(), 1, "{first:?}");
    let made = std::fs::read(&first[0]).unwrap();
    std::fs::write(&first[0], &made[..made.len() / 2]).unwrap();
    assert_eq!(build("print(x.read(1, 1)?)", "1"), "[4]\n");
    assert_eq!(files(), first);
    assert_eq!(std::fs::read(&first[0]).unwrap(), made);
}

/// Fused attention, forward and backward, compiles for CUDA and Metal
/// within a threadgroup's memory, and its GPU form, run by a harness that
/// plays a block's threads, gives the CPU's results.
#[test]
fn fused_attention_compiles_for_cuda_and_metal_and_its_gpu_form_matches_the_formulas() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let program = root().join("tests/conformance/run/gpu_attention.dovy");
    let exe = dir.path().join("gpu_attention");
    let out = dovy(dir.path(), &["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], Some(&emit));
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    let cpu = text(&Command::new(&exe).output().expect("the program runs").stdout);
    assert_eq!(cpu, std::fs::read_to_string(root().join("tests/conformance/run/gpu_attention.out")).unwrap());
    let kernels = ["attentionRows", "attentionGradRows", "attentionGradKeys"];
    for k in kernels {
        let ir = std::fs::read_to_string(emit.join(format!("{k}.ll"))).unwrap();
        assert!(ir.contains("addrspace(3) global") && ir.contains("@llvm.nvvm.barrier0()"), "{k}");
        let p = emit.join(format!("{k}.ptx"));
        if p.is_file() && have("ptxas", "--version") {
            let o = Command::new("ptxas").arg("-arch=sm_70").arg(&p).arg("-o").arg(dir.path().join("k.cubin")).output();
            let o = o.unwrap();
            assert!(o.status.success(), "ptxas refuses {k}:\n{}", text(&o.stderr));
        }
        // Metal gives a threadgroup 32 KB.
        let metal = std::fs::read_to_string(emit.join(format!("{k}.metal"))).unwrap();
        let bytes: usize = metal
            .lines()
            .filter_map(|l| l.trim().strip_prefix("threadgroup float4 dovy_room_"))
            .filter_map(|l| l.split(['[', ']']).nth(1)?.parse::<usize>().ok())
            .map(|n| n * 16)
            .sum();
        assert!(bytes > 0 && bytes <= 32 * 1024, "{k} uses {bytes} bytes of threadgroup memory");
        if reads_metal() {
            let o = Command::new("clang++")
                .args(["-std=c++17", "-fsyntax-only", "-Wno-unknown-attributes", "-Wno-implicitly-unsigned-literal"])
                .arg("-I")
                .arg(root().join("tests/gpu/metal"))
                .args(["-x", "c++"])
                .arg(emit.join(format!("{k}.metal")))
                .output()
                .unwrap();
            assert!(o.status.success(), "the Metal source of `{k}` does not compile:\n{}", text(&o.stderr));
        }
    }
    if !have("clang", "--version") || cfg!(windows) {
        skip("clang", "clang is missing");
        return;
    }
    let harness = dir.path().join("attention_harness");
    let mut c = Command::new("clang");
    c.args(["-O1", "-Wno-override-module", "-I"])
        .arg(root().join("tests/gpu"))
        .arg(root().join("tests/gpu/attention_harness.c"));
    for k in kernels {
        let ll = emit.join(format!("{k}.host.ll"));
        if cfg!(target_arch = "aarch64") {
            // C hands a large struct over by its address there, and `byval` is not that.
            let ir = std::fs::read_to_string(&ll).unwrap();
            let mut parts = ir.split("ptr byval([");
            let mut plain = parts.next().unwrap().to_string();
            for p in parts {
                plain.push_str("ptr ");
                plain.push_str(p.split_once(" align 8 ").expect("an alignment after `byval`").1);
            }
            std::fs::write(&ll, plain).unwrap();
        }
        c.arg(ll);
    }
    let o = c.args(["-lpthread", "-lm", "-o"]).arg(&harness).output().unwrap();
    assert!(o.status.success(), "the harness does not build:\n{}", text(&o.stderr));
    let gpu = text(&Command::new(&harness).output().unwrap().stdout);
    let gpu: Vec<&str> = gpu.lines().collect();
    let cpu: Vec<&str> = cpu.lines().collect();
    assert_eq!(gpu[..3], cpu[..3]);
    assert_eq!(gpu[3], "failed 0");
}

/// Compiles `program` into `dir`.
fn built(dir: &Path, program: &str, emit: Option<&Path>) -> PathBuf {
    let exe = dir.join("program");
    let out = dovy(dir, &["build", root().join(program).to_str().unwrap(), "-o", exe.to_str().unwrap()], emit);
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    exe
}

/// What `exe`, given the device to run on in `DOVY_TEST_DEVICE`, prints on
/// Metal: on a Mac with Apple silicon its GPU, elsewhere the stand-in of
/// tests/gpu/metal/standin.cpp, which runs the kernels' Metal source on the
/// CPU. `None` where there is neither (no clang++). On the stand-in the
/// second text names each launch, and kernels run when they are committed
/// if `eager`, else as late as they may.
fn on_metal(dir: &Path, exe: &Path, eager: bool) -> Option<(String, String)> {
    on_metal_with(dir, exe, eager, &[])
}

/// `on_metal` with the variables `set`: `DOVY_METAL_REFUSE` names what the
/// stand-in refuses.
fn on_metal_with(dir: &Path, exe: &Path, eager: bool, set: &[(&str, &str)]) -> Option<(String, String)> {
    let mac = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    if !mac && (cfg!(windows) || cfg!(target_os = "macos") || !have("clang++", "--version")) {
        skip("metal", "no Metal, and no clang++ for its stand-in");
        return None;
    }
    let mut run = Command::new(exe);
    run.env("DOVY_TEST_DEVICE", "metal")
        .env("DOVY_METAL_EAGER", if eager { "1" } else { "" })
        .envs(set.iter().copied());
    if !mac {
        let lib = dir.join("libmetal.so");
        let o = Command::new("clang++")
            .args(["-std=c++17", "-O2", "-shared", "-fPIC", "-o"])
            .arg(&lib)
            .arg(root().join("tests/gpu/metal/standin.cpp"))
            .arg("-ldl")
            .output()
            .unwrap();
        assert!(o.status.success(), "the stand-in does not build:\n{}", text(&o.stderr));
        run.env("DOVY_METAL_LIBRARY", &lib).env("DOVY_METAL_HEADERS", root().join("tests/gpu/metal"));
        run.env("TMPDIR", dir).env("DOVY_METAL_LOG", "1");
    }
    let run = run.output().expect("the program runs");
    if mac && text(&run.stderr).contains("no Metal") {
        skip(if text(&run.stderr).contains("no Metal") { "metal" } else { "vulkan" }, text(&run.stderr).trim());
        return None;
    }
    assert!(run.status.success(), "{}{}", text(&run.stdout), text(&run.stderr));
    if mac {
        // A program goes on with a portable kernel, so its results alone
        // would not show that Apple's compiler refuses one.
        assert!(!text(&run.stderr).contains("did not compile on Metal"), "{}", text(&run.stderr));
    }
    Some((text(&run.stdout), text(&run.stderr)))
}

/// `Device.openMetal()` launches kernels: their arguments bound as the
/// Metal source reads them, waited for or queued, with the CPU's results.
#[test]
fn a_program_runs_its_kernels_on_metal() {
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/gpu/metal/metal.dovy", None);
    let Some((got, _)) = on_metal(dir.path(), &exe, false) else { return };
    let (device, rest) = got.split_once('\n').unwrap();
    assert!(!device.is_empty());
    assert_eq!(rest, std::fs::read_to_string(root().join("tests/gpu/metal/metal.out")).unwrap(), "on {device}");
}

/// The text a kernel's stubs give until the build puts its code there.
const PLACEHOLDER: &[u8] = b"@@dovy-kernel:";

/// Every variant a launcher can choose is compiled, for the device it is
/// for or not, and no built program keeps a placeholder a driver would
/// read as code. Needs no GPU.
#[test]
fn every_kernel_variant_is_compiled_into_the_program() {
    for (program, kernels, cpu_only) in [
        (
            "tests/conformance/run/gpu_kernel_variants.dovy",
            &["scale", "scaleCuda", "scaleHopper", "scaleMetal"][..],
            &["scaleCpu"][..],
        ),
        ("tests/gpu/variants", &["scale", "scaleMetal", "scaleHopper", "shift"], &["scaleCpu", "shiftCpu"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let emit = dir.path().join("kernels");
        let exe = std::fs::read(built(dir.path(), program, Some(&emit))).unwrap();
        for k in kernels {
            assert!(emit.join(format!("{k}.ll")).is_file(), "{program}: no code for `{k}`");
            let source = std::fs::read(emit.join(format!("{k}.metal"))).expect("Metal source");
            // Two packages of tests/gpu/variants write files of one name.
            assert!(
                program == "tests/gpu/variants" || exe.windows(source.len()).any(|w| w == source),
                "{program}: `{k}` is not in the program"
            );
        }
        for k in cpu_only {
            assert!(!emit.join(format!("{k}.ll")).exists(), "{program}: `{k}`, for the CPU, was compiled for GPUs");
        }
        assert!(!exe.windows(PLACEHOLDER.len()).any(|w| w == PLACEHOLDER), "{program} keeps a placeholder");
    }
}

/// With `DOVY_COMPARE_VARIANTS` a launch compares each variant the device can run with the portable
/// kernel, and says where one differs; a device that has none for it runs the portable kernel.
#[test]
fn kernel_variants_are_compared_with_the_portable_kernel() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/gpu/compared.dovy", Some(&emit));
    let compare = [("DOVY_COMPARE_VARIANTS", "0.001")];
    let agreed = "agreed\nagreed\n[20, 30, 40]\n";
    if let Some((got, _)) = on_metal_with(dir.path(), &exe, false, &compare) {
        let said = "variant `scaleMetal` of kernel `scale` on Metal: xs[2] is 0, and the portable kernel gives 9\n";
        assert_eq!(got, format!("{said}{agreed}"));
    }
    let kernels = ["scale", "scaleCuda", "scaleVolta", "shift", "shiftCuda"].map(String::from);
    for (device, made, said) in [
        (
            "cuda",
            "scale.ptx",
            "variant `scaleCuda` of kernel `scale` on Cuda: xs[0] is 4, and the portable kernel gives 3 (4 of 4 elements differ)\n",
        ),
        ("rocm", "scale.gfx90a.hsaco", "agreed\n"),
    ] {
        if !std::fs::metadata(emit.join(made)).is_ok_and(|m| m.len() > 0) {
            skip(if device == "cuda" { "ptx" } else { "amdgpu" }, "no LLVM target for the stand-in");
            continue;
        }
        let Some((got, _)) = on_cuda_with(dir.path(), &exe, &emit, &kernels, device, false, &compare) else { return };
        assert_eq!(got, format!("{said}{agreed}"), "on {device}");
        // Without it the launch takes the most specific variant alone.
        let Some((got, _)) = on_cuda_with(dir.path(), &exe, &emit, &kernels, device, false, &[]) else { return };
        assert_eq!(got, format!("agreed\n{agreed}"), "on {device}");
    }
}

/// What tests/gpu/variants prints on `device`.
fn variants_on(device: &str) -> String {
    std::fs::read_to_string(root().join(format!("tests/gpu/variants/{device}.out"))).unwrap()
}

/// On Metal its variants run, the portable kernel where it has none, and
/// each of two packages its own kernels of one name, on one device.
#[test]
fn kernel_variants_run_on_metal() {
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/gpu/variants", None);
    assert_eq!(text(&Command::new(&exe).output().unwrap().stdout), variants_on("cpu"));
    let Some((got, _)) = on_metal(dir.path(), &exe, false) else { return };
    assert_eq!(got, variants_on("metal"));
}

/// What only one backend has (`gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan`, `gpu.webgpu`): a
/// kernel that calls it is compiled for that backend alone, to the GPU's instructions, and computes
/// what the portable kernel does: on Metal and Vulkan where there is a device, and for CUDA and
/// ROCm on threads of this machine that read each other as those of a warp or a wave do.
#[test]
fn what_one_backend_has_computes_what_the_portable_kernel_does() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/gpu/groups.dovy", Some(&emit));
    let cpu = text(&Command::new(&exe).output().unwrap().stdout);
    let figures = cpu.strip_suffix("the portable kernel: 0\n").unwrap();
    assert_eq!(figures.lines().count(), 5, "{cpu}");
    let read = |file: &str| std::fs::read_to_string(emit.join(file)).unwrap_or_default();
    for (kernel, form) in [
        ("figuresCuda", "ll"),
        ("figuresRocm", "amdgpu.ll"),
        ("figuresMetal", "metal"),
        ("lanesMetal", "metal"),
        ("lanesVulkan", "spv"),
        ("lanesWebGpu", "wgsl"),
    ] {
        for other in ["ll", "amdgpu.ll", "metal", "spv"] {
            assert_eq!(emit.join(format!("{kernel}.{other}")).is_file(), other == form, "{kernel}.{other}");
        }
    }
    assert!(read("lanesWebGpu.wgsl").starts_with("enable subgroups;\n"));
    let ptx = read("figuresCuda.ptx");
    if ptx.is_empty() {
        skip("ptx", "no llc for the PTX");
    } else {
        for i in ["shfl.sync.bfly.b32", "vote.sync.any", "vote.sync.all", "vote.sync.ballot", "%laneid", "%warpid"] {
            assert!(ptx.contains(i), "no `{i}` in the PTX of figuresCuda");
        }
    }
    if emit.join("figures.gfx90a.hsaco").is_file() {
        for arch in ["gfx906", "gfx90a", "gfx1030", "gfx1100"] {
            assert!(emit.join(format!("figuresRocm.{arch}.hsaco")).is_file(), "no code for {arch}");
        }
    }
    if cfg!(windows) || !have("clang", "--version") {
        skip("clang", "no clang for the threads of a warp");
    } else {
        for (kernel, width) in [("figuresCuda", 32), ("figuresRocm", 32), ("figuresRocm", 64)] {
            let harness = dir.path().join(format!("{kernel}{width}"));
            let o = Command::new("clang")
                .args(["-O1", "-Wno-override-module", "-pthread"])
                .args([format!("-DKERNEL={kernel}"), format!("-DWIDTH={width}")])
                .arg(root().join("tests/gpu/groups_harness.c"))
                .arg(emit.join(format!("{kernel}.host.ll")))
                .args(["-lm", "-o"])
                .arg(&harness)
                .output()
                .unwrap();
            assert!(o.status.success(), "{kernel}:\n{}", text(&o.stderr));
            let got = text(&Command::new(&harness).output().unwrap().stdout);
            assert_eq!(got, format!("{figures}failed 0\n"), "{kernel} in groups of {width}");
        }
    }
    let all = format!("{figures}320 of 320 lanes right\n");
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        if let Some((got, _)) = on_metal(dir.path(), &exe, false) {
            assert_eq!(got, all, "on Metal");
        }
    }
    if cfg!(windows) || cfg!(target_os = "macos") {
        return;
    }
    let run = Command::new(&exe).env("DOVY_TEST_DEVICE", "vulkan").output().expect("the program runs");
    if !run.status.success() && text(&run.stderr).contains("no Vulkan") {
        return skip("vulkan", text(&run.stderr).trim());
    }
    assert_eq!(text(&run.stdout), all, "on Vulkan: {}", text(&run.stderr));
}

/// Vulkan, which has no variant there, runs the portable kernels, and each
/// of two packages its own of one name, on one device.
#[test]
fn kernels_of_one_name_in_two_packages_run_on_vulkan() {
    if cfg!(windows) || cfg!(target_os = "macos") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/gpu/variants", None);
    let run = Command::new(&exe).env("DOVY_TEST_DEVICE", "vulkan").output().expect("the program runs");
    if !run.status.success() && text(&run.stderr).contains("no Vulkan") {
        return skip("vulkan", text(&run.stderr).trim());
    }
    assert_eq!(text(&run.stdout), variants_on("vulkan"), "{}", text(&run.stderr));
}

/// Every product that Metal Performance Shaders takes goes to it, in the
/// order of the launches around it, and the results are the CPU's; one that
/// it does not take, or a system without it, leaves products to the kernels.
#[test]
fn products_run_on_metal_performance_shaders() {
    for name in ["gpu_tensor", "ml_device"] {
        let dir = tempfile::tempdir().unwrap();
        let exe = built(dir.path(), &format!("tests/conformance/run/{name}.dovy"), None);
        let want = std::fs::read_to_string(root().join(format!("tests/conformance/run/{name}.out"))).unwrap();
        // The last timing each launch, which sends it to the GPU alone.
        for (eager, refused, off, profile) in [
            (false, "", "", ""),
            (true, "", "", ""),
            (false, "MPS", "", ""),
            (false, "", "0", ""),
            (false, "", "", "1"),
        ] {
            let set = [
                ("DOVY_METAL_MPS_WORK", "1"),
                ("DOVY_METAL_REFUSE", refused),
                ("DOVY_METAL_MPS", off),
                ("DOVY_METAL_PROFILE", profile),
            ];
            let Some((got, log)) = on_metal_with(dir.path(), &exe, eager, &set) else { return };
            assert_eq!(got, want, "{name}, {set:?}");
            if log.contains("stand-in Metal") {
                assert_eq!(log.contains("MPS of"), refused.is_empty() && off.is_empty(), "{name}, {set:?}:\n{log}");
            }
        }
    }
}

/// What `exe` prints on CUDA or ROCm (`device`), played by tests/gpu/cuda/standin.c with the
/// host form of the kernels in `emit`, with the vendor's library of products or without: `None` where
/// there is no clang.
fn on_cuda(
    dir: &Path,
    exe: &Path,
    emit: &Path,
    kernels: &[String],
    device: &str,
    blas: bool,
) -> Option<(String, String)> {
    on_cuda_with(dir, exe, emit, kernels, device, blas, &[])
}

/// `on_cuda` with the variables `set`: `DOVY_STANDIN_GPUS` is how many GPUs the machine has.
fn on_cuda_with(
    dir: &Path,
    exe: &Path,
    emit: &Path,
    kernels: &[String],
    device: &str,
    blas: bool,
    set: &[(&str, &str)],
) -> Option<(String, String)> {
    if cfg!(windows) || !have("clang", "--version") {
        skip("clang", "no clang for the stand-in CUDA");
        return None;
    }
    // Each kernel called from its arguments packed, in LLVM's IR, as the kernels are: C has no way
    // to say on every processor how an argument by value is passed there.
    let mut called = String::new();
    let (mut calls, mut sizes, mut syncs) = (String::new(), String::new(), String::new());
    for k in kernels {
        let ir = std::fs::read_to_string(emit.join(format!("{k}.host.ll"))).unwrap();
        let line = ir.lines().find(|l| l.starts_with(&format!("define void @\"{k}\"("))).expect("the kernel's entry");
        let params = &line[line.find('(').unwrap() + 1..line.rfind(')').unwrap()];
        let (mut types, mut loads, mut passed, mut sized) = (Vec::new(), String::new(), Vec::new(), String::new());
        for (i, p) in params.split(", ").enumerate() {
            // The type and its attributes, without the name.
            let ty = p.rsplit_once(" %").expect("a named parameter").0;
            let size = match ty.split(' ').next().unwrap() {
                "ptr" if ty.contains("byval([") => {
                    let n: usize = ty[ty.find('[').unwrap() + 1..ty.find(" x i8").unwrap()].parse().unwrap();
                    assert!(n.is_multiple_of(8), "{k}: {p}");
                    n
                }
                "ptr" | "i64" | "double" => 8,
                "i32" | "float" => 4,
                other => panic!("{k}: a parameter of type {other}"),
            };
            loads += &format!("  %s{i} = getelementptr ptr, ptr %a, i64 {i}\n  %p{i} = load ptr, ptr %s{i}\n");
            if ty.contains("byval([") {
                passed.push(format!("{ty} %p{i}"));
            } else {
                loads += &format!("  %v{i} = load {}, ptr %p{i}\n", ty.split(' ').next().unwrap());
                passed.push(format!("{ty} %v{i}"));
            }
            types.push(ty);
            sized += &format!("out[{i}] = {size}; ");
        }
        called += &format!(
            "declare void @\"{k}\"({})\ndefine void @\"call_{k}\"(ptr %a) {{\n{loads}  call void @\"{k}\"({})\n  ret void\n}}\n",
            types.join(", "),
            passed.join(", ")
        );
        calls += &format!("    if (!strcmp(name, \"{k}\")) {{ void call_{k}(void **); call_{k}(a); return 1; }}\n");
        sizes += &format!("    if (!strcmp(name, \"{k}\")) {{ {sized}return {}; }}\n", types.len());
        if ir.contains("call void @dovy_barrier") {
            syncs += &format!("    if (!strcmp(name, \"{k}\")) return 1;\n");
        }
    }
    let header = format!(
        "static int dispatch(const char *name, void **a) {{\n{calls}    return 0;\n}}\n\
         static int sizes(const char *name, size_t *out) {{\n{sizes}    return -1;\n}}\n\
         static int syncs(const char *name) {{\n{syncs}    return 0;\n}}\n"
    );
    std::fs::write(dir.join("dispatch.h"), header).unwrap();
    std::fs::write(dir.join("calls.ll"), called).unwrap();
    let mut c = Command::new("clang");
    c.args(["-O1", "-shared", "-fPIC", "-Wno-override-module", "-I"]).arg(dir);
    if cfg!(target_os = "macos") {
        // For `makecontext`.
        c.args(["-D_XOPEN_SOURCE=700", "-D_DARWIN_C_SOURCE", "-Wno-deprecated-declarations"]);
    }
    c.arg(root().join("tests/gpu/cuda/standin.c")).arg(dir.join("calls.ll"));
    for k in kernels {
        c.arg(emit.join(format!("{k}.host.ll")));
    }
    let o = c.args(["-lm", "-o"]).arg(dir.join("libcuda.so.1")).output().unwrap();
    assert!(o.status.success(), "the stand-in CUDA does not build:\n{}", text(&o.stderr));
    // The library of products is the stand-in too, or nothing.
    let library = if blas { dir.join("libcuda.so.1") } else { dir.join("none.so") };
    let collective = set.iter().any(|(k, _)| *k == "DOVY_STANDIN_SUMS");
    let run = Command::new(exe)
        .env("DOVY_TEST_DEVICE", device)
        .env("DOVY_CUDA_LIBRARY", dir.join("libcuda.so.1"))
        .env("DOVY_HIP_LIBRARY", dir.join("libcuda.so.1"))
        .env("DOVY_CUBLAS_LIBRARY", &library)
        .env("DOVY_ROCBLAS_LIBRARY", &library)
        // So is the one of sums over several GPUs, when `set` asks for it.
        .env("DOVY_NCCL_LIBRARY", dir.join(if collective { "libcuda.so.1" } else { "none.so" }))
        .env("DOVY_RCCL_LIBRARY", dir.join(if collective { "libcuda.so.1" } else { "none.so" }))
        .env("DOVY_CUDA_LOG", "1")
        .envs(set.iter().copied())
        .output()
        .expect("the program runs");
    assert!(run.status.success(), "{}{}", text(&run.stdout), text(&run.stderr));
    Some((text(&run.stdout), text(&run.stderr)))
}

/// The kernels a program of `gpu.tensor` launches have a form for every
/// backend (the ones in tiles, which sync, for CUDA, ROCm and Metal only),
/// and the program prints on CUDA, ROCm, Metal and Vulkan what it does on
/// the CPU.
fn runs_on_every_device(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), &format!("tests/conformance/run/{name}.dovy"), Some(&emit));
    let want = std::fs::read_to_string(root().join(format!("tests/conformance/run/{name}.out"))).unwrap();
    let nvptx = Command::new("llc").arg("--version").output().is_ok_and(|o| text(&o.stdout).contains("nvptx64"));
    let mut kernels = Vec::new();
    for file in std::fs::read_dir(&emit).unwrap() {
        let file = file.unwrap().path();
        let Some(k) = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".host.ll")) else {
            continue;
        };
        kernels.push(k.to_string());
        let ptx = emit.join(format!("{k}.ptx"));
        assert!(!nvptx || std::fs::metadata(&ptx).is_ok_and(|m| m.len() > 0), "no PTX for `{k}`");
        if nvptx && have("ptxas", "--version") {
            let o =
                Command::new("ptxas").arg("-arch=sm_70").arg(&ptx).arg("-o").arg(dir.path().join("k.cubin")).output();
            let o = o.unwrap();
            assert!(o.status.success(), "ptxas refuses `{k}`:\n{}", text(&o.stderr));
        }
        let syncs = k.ends_with("Tiles") || k.starts_with("attention");
        assert_eq!(emit.join(format!("{k}.spv")).is_file(), !syncs, "the SPIR-V of `{k}`");
        let metal = emit.join(format!("{k}.metal"));
        assert!(metal.is_file(), "no Metal source for `{k}`");
        if reads_metal() {
            let o = Command::new("clang++")
                .args(["-std=c++17", "-fsyntax-only", "-Wno-unknown-attributes", "-Wno-implicitly-unsigned-literal"])
                .arg("-I")
                .arg(root().join("tests/gpu/metal"))
                .args(["-x", "c++"])
                .arg(&metal)
                .output()
                .unwrap();
            assert!(o.status.success(), "the Metal source of `{k}` does not compile:\n{}", text(&o.stderr));
        }
    }
    // Every tensor program has many kernels; one of chains has theirs.
    let chains = kernels.iter().filter(|k| k.starts_with("chain_")).count();
    let joined = match name {
        "tensor_chains" => Some("chain_x0_x1_mul"),
        // Two calls of a function and what is around them, in one kernel.
        "tensor_helpers" => Some("chain_x0_k0_mul_sigmoid_x1_mul_x1_k1_mul_sigmoid_x0_mul_add"),
        _ => None,
    };
    assert!(if joined.is_some() { chains > 0 } else { kernels.len() > 10 }, "{kernels:?}");
    let amd = nvptx && emit.join(format!("{}.gfx90a.hsaco", kernels[0])).is_file();
    for (device, blas, product) in [
        ("cuda", false, "dtProductTiles over"),
        ("cuda", true, "cublas of"),
        ("rocm", false, "dtProductTiles over"),
        ("rocm", true, "cublas of"),
    ] {
        if !nvptx || device == "rocm" && !amd {
            continue;
        }
        if let Some((got, log)) = on_cuda(dir.path(), &exe, &emit, &kernels, device, blas) {
            assert_eq!(got, want, "on {device}, with its library of products {blas}");
            let product = joined.unwrap_or(product);
            assert!(log.contains(product), "{device}: no `{product}`:\n{log}");
        }
    }
    if cfg!(windows) || cfg!(target_os = "macos") {
        return;
    }
    let run = Command::new(&exe).env("DOVY_TEST_DEVICE", "vulkan").output().expect("the program runs");
    if !run.status.success() && text(&run.stderr).contains("no Vulkan") {
        skip(if text(&run.stderr).contains("no Metal") { "metal" } else { "vulkan" }, text(&run.stderr).trim());
        return;
    }
    assert!(run.status.success(), "{}{}", text(&run.stdout), text(&run.stderr));
    assert_eq!(text(&run.stdout), want, "on Vulkan");
}

#[test]
fn device_tensors_compute_the_same_on_every_device() {
    runs_on_every_device("gpu_tensor");
}

/// A chain of operations a program writes is one kernel (27.6).
#[test]
fn chains_of_operations_are_one_kernel_on_every_device() {
    runs_on_every_device("tensor_chains");
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/conformance/run/tensor_chains.dovy", None);
    let want = std::fs::read_to_string(root().join("tests/conformance/run/tensor_chains.out")).unwrap();
    if let Some((got, log)) = on_metal(dir.path(), &exe, false) {
        assert_eq!(got, want, "on Metal");
        // Only the stand-in names the launches.
        assert!(cfg!(target_os = "macos") || log.contains("chain_x0_x1_mul"), "{log}");
    }
}

/// A function that is one expression of operations joins them to those
/// around its call (27.6).
#[test]
fn functions_of_operations_join_the_kernel_of_their_call() {
    runs_on_every_device("tensor_helpers");
}

#[test]
fn a_tapes_operations_compute_the_same_on_every_device() {
    runs_on_every_device("gpu_tape");
}

/// Two trainings at once, on two devices, on one and in fibers with a device
/// each, are as each is alone.
#[test]
fn trainings_at_once_keep_apart_on_every_device() {
    runs_on_every_device("gpu_two_devices");
}

/// `dovy test --device` runs the tests once on each device named, which is the one `Device.best()`
/// opens; one the machine does not have is said to be skipped, and a run on none fails.
#[test]
fn tests_run_once_on_each_device_named() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let at = dir.path().join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    };
    write("dovy.toml", "[package]\nname = \"devices\"\nversion = \"0.1.0\"\n");
    write(
        "src/main.dovy",
        "import gpu.{Device}\nimport gpu.tensor.{to}\nimport tensor.{Tensor, tensor}\n\n\
         fun main() {}\n\n\
         test \"a sum on the device\" {\n    let on = Device.best().orFail(\"a device\")\n    \
         print(\"tested on ${on.backend}\")\n    let x: Tensor<f32> = tensor([1.0, 2.0], [2])\n    \
         assert (x.to(on) + x.to(on)).toList() == [2.0, 4.0], \"wrong on ${on.backend}\"\n    \
         assert on.backend.show() == \"Cpu\", \"on ${on.backend}\"\n}\n",
    );
    let run = |devices: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.args(["test", "--device", devices]).current_dir(dir.path()).env("NO_COLOR", "1");
        c.env_remove("DOVY_HIP_LIBRARY").env_remove("DOVY_METAL_LIBRARY");
        let o = c.output().unwrap();
        (o.status.success(), text(&o.stdout) + &text(&o.stderr))
    };
    let (ok, said) = run("cpu,rocm");
    if !Path::new("/opt/rocm").exists() {
        assert!(ok, "{said}");
        assert!(said.contains("skipped on rocm: libamdhip64"), "{said}");
        let (ok, said) = run("rocm");
        assert!(!ok && said.contains("no test ran"), "{said}");
    }
    assert!(said.contains("on cpu:") && said.contains("1 passed, 0 failed"), "{said}");
    let (ok, said) = run("cpu,metal");
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        // The test wants the CPU: it runs, and fails, on the other.
        assert!(!ok && said.contains("1 passed, 0 failed") && said.contains("on Metal"), "{said}");
    } else {
        assert!(ok && said.contains("skipped on metal: it needs a Mac"), "{said}");
    }
    let (ok, said) = run("gpu");
    assert!(!ok && said.contains("`--device` takes"), "{said}");
    // A variant that gives something else than the portable kernel fails its test there.
    write(
        "src/main.dovy",
        "import gpu.{Device, GpuSlice, Thread}\n\n\
         @Kernel\nfun twice(thread: Thread, xs: GpuSlice<Int>) {\n    xs[thread.global.x] *= 2\n}\n\n\
         @Kernel(variantOf = \"twice\", on = \"Cpu\")\nfun twiceCpu(thread: Thread, xs: GpuSlice<Int>) {\n    \
         xs[thread.global.x] = 7\n}\n\nfun main() {}\n\n\
         test \"a launch\" {\n    let on = Device.best().orFail(\"a device\")\n    \
         let xs = on.upload<Int>([1, 2]).orFail(\"xs\")\n    \
         launchTwice(xs.slice, on = on, threads = 2).orFail(\"launch\")\n}\n",
    );
    let (ok, said) = run("cpu");
    assert!(!ok && said.contains("variant `twiceCpu` of kernel `twice` on Cpu: xs[0] is not what"), "{said}");
    let plain = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("test").current_dir(dir.path()).output().unwrap();
    assert!(plain.status.success(), "{}", text(&plain.stderr));
}

/// `Device.load` takes the files a vendor's tools make and launches their kernels by name.
#[test]
fn kernels_of_a_vendor_file_are_launched_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/gpu/modules/modules.dovy", Some(&emit));
    let want = |files: usize| {
        "[12.5, 25, 37.5, 50]\nno such kernel: true, no blocks: true\n".repeat(files)
            + &["none.metal", "none.ptx", "none.hsaco", "none.txt", "none"]
                .map(|f| format!("{f} refused: true\n"))
                .concat()
    };
    let source = root().join("tests/gpu/modules/axpy.metal");
    let mut files = vec![source.to_str().unwrap().to_string()];
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let library = dir.path().join("axpy.metallib");
        let made = Command::new("xcrun").args(["metal", "-o"]).arg(&library).arg(&source).output();
        if made.is_ok_and(|o| o.status.success()) {
            files.push(library.to_str().unwrap().to_string());
        } else {
            skip("metallib", "no Metal compiler for a .metallib");
        }
    }
    if let Some((got, _)) = on_metal_with(dir.path(), &exe, false, &[("DOVY_TEST_MODULES", &files.join(":"))]) {
        assert_eq!(got, want(files.len()), "on Metal, {files:?}");
    }
    for (device, file) in [("cuda", "axpy.ptx"), ("rocm", "axpy.gfx90a.hsaco")] {
        let file = emit.join(file);
        if !std::fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
            // The backend whose LLVM target is missing, as the other checks name it: `clang`
            // is the compiler of the stand-ins, which a machine has without these targets.
            skip(if device == "cuda" { "ptx" } else { "amdgpu" }, "no LLVM target for the stand-in");
            continue;
        }
        let set = [("DOVY_TEST_MODULES", file.to_str().unwrap())];
        let kernels = ["axpy".to_string()];
        let Some((got, _)) = on_cuda_with(dir.path(), &exe, &emit, &kernels, device, false, &set) else { return };
        assert_eq!(got, want(1), "on {device}");
    }
}

/// `[gpu] sources`: CUDA C++, HIP and Metal's language are compiled with the program, which finds
/// each by its name on the device it is for.
#[test]
fn a_vendors_sources_are_built_with_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/gpu/sources", Some(&emit));
    let none = "no source sources.axpi under [gpu] sources in dovy.toml: there are sources.axpy, sources.only_metal\n";
    let cpu = text(&Command::new(&exe).output().unwrap().stdout);
    let for_gpus = "sources.axpy is built for Cuda, Rocm, Metal, not for Cpu\nsources.only_metal is built for Metal, not for Cpu\n";
    assert_eq!(cpu, format!("{none}{for_gpus}"));
    let want = format!("{none}[12.5, 25, 37.5, 50]\n");
    if let Some((got, _)) = on_metal(dir.path(), &exe, false) {
        assert_eq!(got, want, "on Metal");
    }
    let targets = Command::new("clang").arg("-print-targets").output().map(|o| text(&o.stdout)).unwrap_or_default();
    for (device, target, made, holds) in [
        ("cuda", "nvptx64", "sources.axpy.cu.ptx", ".param .align 8 .b8 axpy_param_1[16]"),
        ("rocm", "amdgcn", "sources.axpy.hip.hsaco.txt", ";gfx1100:"),
    ] {
        if !targets.contains(target) || !std::fs::metadata(emit.join("axpy.ptx")).is_ok_and(|m| m.len() > 0) {
            skip(if device == "cuda" { "ptx" } else { "amdgpu" }, "no LLVM target for the vendor's source");
            continue;
        }
        let code = std::fs::read_to_string(emit.join(made)).unwrap();
        assert!(code.contains(holds), "{made}:\n{code}");
        let exe_bytes = std::fs::read(&exe).unwrap();
        assert!(exe_bytes.windows(code.len()).any(|w| w == code.as_bytes()), "{made} is not in the program");
        let Some((got, _)) = on_cuda_with(dir.path(), &exe, &emit, &["axpy".to_string()], device, false, &[]) else {
            return;
        };
        assert_eq!(got, want, "on {device}");
    }
}

/// A vendor's source is compiled again when it, or a file beside it or in an include folder, changes;
/// one that is wrong fails the build, and one this machine has no compiler for does not.
#[test]
fn a_vendors_source_that_changes_or_is_wrong_is_seen() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir_all(at("src")).unwrap();
    std::fs::create_dir_all(at("k/inc")).unwrap();
    let manifest = |sources: &str| {
        let toml = format!(
            "[package]\nname = \"vendor\"\nversion = \"0.1.0\"\n\n[gpu]\nsources = [{sources}]\ninclude = [\"k/inc\"]\n"
        );
        std::fs::write(at("dovy.toml"), toml).unwrap();
    };
    std::fs::write(
        at("src/main.dovy"),
        "import gpu.{Backend, Device}\n\nfun main() {\n    let on = Device.planned(Backend.Cuda)\n    \
         match on.built(\"vendor.scale\") {\n        Ok(_)  -> print(\"built\")\n        \
         Err(e) -> print(e.message)\n    }\n}\n",
    )
    .unwrap();
    let build = |set: &[(&str, &str)]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.args(["build", "-o", "program"]).current_dir(dir.path()).env("NO_COLOR", "1").envs(set.iter().copied());
        let o = c.output().unwrap();
        let said = text(&o.stdout) + &text(&o.stderr);
        let run = Command::new(at("program")).output().map(|o| text(&o.stdout)).unwrap_or_default();
        (o.status.success(), said, run)
    };
    let factor = |f: &str| std::fs::write(at("k/inc/factor.h"), format!("#define FACTOR {f}\n")).unwrap();
    factor("2.0f");
    let kernel = "#include \"factor.h\"\nextern \"C\" __global__ void scale(float *x) { x[threadIdx.x] *= FACTOR; }\n";
    std::fs::write(at("k/scale.cu"), kernel).unwrap();
    manifest("\"k/scale.cu\"");
    // No compiler for it: the program says so when it asks.
    let nothing = [("DOVY_NVCC", "no-nvcc"), ("DOVY_CLANG", "no-clang")];
    let has_nvcc = have("nvcc", "--version");
    if !has_nvcc {
        let (ok, said, run) = build(&nothing);
        assert!(ok, "{said}");
        assert_eq!(run, "k/scale.cu was not compiled: the build found no `nvcc`, and there is no `no-clang`\n");
    }
    let targets = Command::new("clang").arg("-print-targets").output().map(|o| text(&o.stdout)).unwrap_or_default();
    if !has_nvcc && !targets.contains("nvptx64") {
        return skip("ptx", "no compiler of CUDA C++");
    }
    let (ok, said, run) = build(&[]);
    assert!(ok && run == "built\n", "{said}{run}");
    let first = std::fs::read(at("program")).unwrap();
    factor("3.0f");
    assert!(build(&[]).0);
    assert_ne!(std::fs::read(at("program")).unwrap(), first, "the header that changed was not seen");
    factor("nothing_of_the_kind");
    let (ok, said, _) = build(&[]);
    assert!(!ok && said.contains("`k/scale.cu` of [gpu] sources does not compile"), "{said}");
    assert!(said.contains("nothing_of_the_kind"), "{said}");
    if !has_nvcc {
        // The toolkit's own headers are not here: not a mistake of the program's.
        std::fs::write(at("k/scale.cu"), format!("#include <cuda_runtime.h>\n{kernel}")).unwrap();
        let (ok, said, run) = build(&[]);
        assert!(
            ok && run.contains("it needs the CUDA toolkit's `nvcc`: 'cuda_runtime.h' file not found"),
            "{said}{run}"
        );
    }
    manifest("\"k/missing.cu\"");
    let (ok, said, _) = build(&[]);
    assert!(!ok && said.contains("[gpu] sources names `k/missing.cu`, which is not in"), "{said}");
    std::fs::write(at("k/own.metal"), "#include <metal_stdlib>\n#include \"factor.h\"\n").unwrap();
    manifest("\"k/own.metal\"");
    let (ok, said, _) = build(&[]);
    assert!(!ok && said.contains("own.metal:2: a .metal file is compiled on the device"), "{said}");
}

/// Replicas of one model on several devices hold the same parameters and take one device's steps; on
/// a machine with two GPUs and with three, whose memories are apart, their gradients go from one to
/// the other, or through the program where the driver cannot.
#[test]
fn replicas_on_several_devices_train_as_one() {
    runs_on_every_device("ml_device_replicas");
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/conformance/run/ml_device_replicas.dovy", Some(&emit));
    let want = std::fs::read_to_string(root().join("tests/conformance/run/ml_device_replicas.out")).unwrap();
    let mut kernels: Vec<String> = Vec::new();
    for file in std::fs::read_dir(&emit).unwrap() {
        let file = file.unwrap().file_name().into_string().unwrap();
        kernels.extend(file.strip_suffix(".host.ll").map(str::to_string));
    }
    // Without LLVM's targets the kernels have no code for the stand-in to take.
    let has = |file: String| std::fs::metadata(emit.join(file)).is_ok_and(|m| m.len() > 0);
    for (device, there) in
        [("cuda", has(format!("{}.ptx", kernels[0]))), ("rocm", has(format!("{}.gfx90a.hsaco", kernels[0])))]
    {
        for set in [
            &[("DOVY_STANDIN_GPUS", "2")][..],
            &[("DOVY_STANDIN_GPUS", "3"), ("DOVY_STANDIN_NO_PEER", "1")],
            &[("DOVY_STANDIN_GPUS", "3"), ("DOVY_STANDIN_SUMS", "1")],
        ] {
            if !there {
                skip(if device == "cuda" { "ptx" } else { "amdgpu" }, "no LLVM target for the stand-in");
                continue;
            }
            let Some((got, log)) = on_cuda_with(dir.path(), &exe, &emit, &kernels, device, false, set) else { return };
            assert_eq!(got, want, "on {device} with {set:?}");
            assert!(!log.contains("with memory of GPU"), "{device}, {set:?}:\n{log}");
            // Three GPUs joined by NCCL or RCCL: the program copies no gradients itself. The ones
            // of fewer replicas than GPUs, and the copies the program asks for, go as they did.
            let sums = set.iter().any(|(k, _)| *k == "DOVY_STANDIN_SUMS");
            assert_eq!(log.contains("over 3 GPUs"), sums, "{device}, {set:?}:\n{log}");
            let apart = set.iter().any(|(k, _)| *k == "DOVY_STANDIN_NO_PEER");
            assert_eq!(log.contains("bytes from GPU 1 to GPU 0"), !apart && !sums, "{device}, {set:?}:\n{log}");
        }
    }
}

#[test]
fn models_train_the_same_on_every_device() {
    runs_on_every_device("ml_device");
}

/// What a backward pass reads kept in `bf16`: the same numbers, and less
/// memory, wherever the program runs.
#[test]
fn layers_keep_tensors_in_bf16_on_every_device() {
    runs_on_every_device("ml_device_kept");
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/conformance/run/ml_device_kept.dovy", None);
    let want = std::fs::read_to_string(root().join("tests/conformance/run/ml_device_kept.out")).unwrap();
    if let Some((got, _)) = on_metal(dir.path(), &exe, false) {
        assert_eq!(got, want, "on Metal");
    }
}

#[test]
fn every_layer_computes_the_same_on_every_device() {
    runs_on_every_device("ml_device_layers");
}

#[test]
fn models_of_several_parts_compute_the_same_on_every_device() {
    runs_on_every_device("ml_device_parts");
}

/// Once a training loop has begun, a step of it launches kernels and does
/// nothing else: the memory it needs is what the steps before left, and it
/// never waits for the device.
#[test]
fn a_training_step_neither_allocates_nor_waits() {
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = built(dir.path(), "tests/gpu/steps.dovy", Some(&emit));
    let mut said = Vec::new();
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        said.extend(on_metal(dir.path(), &exe, true).map(|(got, _)| ("Metal", got)));
    }
    let nvptx = Command::new("llc").arg("--version").output().is_ok_and(|o| text(&o.stdout).contains("nvptx64"));
    if nvptx {
        let kernels: Vec<String> = std::fs::read_dir(&emit)
            .unwrap()
            .filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".host.ll").map(str::to_string))
            .collect();
        said.extend(on_cuda(dir.path(), &exe, &emit, &kernels, "cuda", false).map(|(got, _)| ("CUDA", got)));
    }
    for (on, got) in said {
        // On Metal attention is products and a softmax, and the gradient of a
        // convolution's weights one kernel fewer: 26 there would say that the
        // kernels of windows.dovy were refused.
        let (transformer, convolutions) = if on == "Metal" { (85, 25) } else { (69, 26) };
        let want = [
            ("transformer", transformer),
            ("GRU of 10 steps", 57),
            ("LSTM of 10 steps, both ways", 114),
            ("convolutions", convolutions),
        ]
        .map(|(what, n)| format!("{what}: launches a step: {n}, allocations: 0, waits: 0, it learns true\n"))
        .concat();
        assert_eq!(got, want, "on {on}");
    }
}

/// A kernel in tiles that the device's compiler refuses gives way to the
/// portable one, and says why once, with where its source is.
#[test]
fn a_kernel_metal_refuses_gives_way_to_the_portable_one() {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "tests/conformance/run/gpu_tensor.dovy", None);
    // The stand-in refuses what it has no words for.
    let refused = "dtProductSimd dtProductTiles attentionRows dtLayerNormRows dtLayerNormTiles";
    let Some((got, log)) = on_metal_with(dir.path(), &exe, false, &[("DOVY_METAL_REFUSE", refused)]) else { return };
    assert_eq!(got, std::fs::read_to_string(root().join("tests/conformance/run/gpu_tensor.out")).unwrap());
    for k in ["dtProductTiles", "attentionRows", "dtLayerNormTiles"] {
        let said =
            format!("a slower kernel takes over: kernel `{k}` did not compile on Metal (Metal stand-in): refused");
        assert_eq!(log.matches(&said).count(), 1, "{k}:\n{log}");
        assert!(dir.path().join(format!("dovy-{k}.metal")).is_file(), "no source of {k}");
    }
}

/// `mlir-opt`, when MLIR's tools and LLVM's with the NVPTX target are here.
fn mlir_opt() -> Option<PathBuf> {
    let named = std::env::var_os("DOVY_MLIR").map(|d| PathBuf::from(d).join("mlir-opt"));
    let clang = Command::new("clang").arg("-print-prog-name=mlir-opt").output().ok();
    let beside = clang.map(|o| PathBuf::from(text(&o.stdout).trim()));
    let opt = [named, Some("mlir-opt".into()), beside]
        .into_iter()
        .flatten()
        .find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()));
    if opt.is_none() || !have("clang", "--version") {
        skip("mlir", "mlir-opt or clang is missing");
        return None;
    }
    opt
}

/// With `DOVY_KERNELS=mlir` a kernel is written in the `dovy.kernel`
/// dialect and lowered by MLIR (21.8), and computes what it does by the
/// direct path: its shared memory, its barriers, its failures, values by
/// their bytes, mathematics, tensors.
#[test]
fn kernels_through_mlir_compute_the_same() {
    if mlir_opt().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let emit = dir.path().join("kernels");
    let exe = dir.path().join("program");
    let program = root().join("tests/conformance/run/gpu_tape.dovy");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()])
        .current_dir(dir.path())
        .env("NO_COLOR", "1")
        .env("DOVY_KERNELS", "mlir")
        .env("DOVY_EMIT_KERNELS", &emit)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    let mut kernels = Vec::new();
    for file in std::fs::read_dir(&emit).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        if let Some(k) = name.strip_suffix(".host.ll") {
            assert!(emit.join(format!("{k}.kernel.mlir")).is_file(), "`{k}` was not written in the dialect");
            kernels.push(k.to_string());
        }
    }
    let want = std::fs::read_to_string(root().join("tests/conformance/run/gpu_tape.out")).unwrap();
    let nvptx = Command::new("llc").arg("--version").output().is_ok_and(|o| text(&o.stdout).contains("nvptx64"));
    for device in ["cuda", "rocm"] {
        if !nvptx || device == "rocm" && !emit.join(format!("{}.gfx90a.hsaco", kernels[0])).is_file() {
            continue;
        }
        if let Some((got, _)) = on_cuda(dir.path(), &exe, &emit, &kernels, device, false) {
            assert_eq!(got, want, "on {device}");
        }
    }
}

/// The dialect is declared to MLIR: a kernel whose operations do not fit
/// together is refused by `mlir-opt`.
#[test]
fn the_kernel_dialect_refuses_what_does_not_fit() {
    let Some(opt) = mlir_opt() else { return };
    let dir = tempfile::tempdir().unwrap();
    let said = Command::new(&opt).arg("--version").output().unwrap();
    let version = dovy_codegen_gpu::mlir::version(&text(&said.stdout)).expect("a version");
    let dialect = dir.path().join("dialect.mlir");
    std::fs::write(&dialect, dovy_codegen_gpu::mlir::dialect(version)).unwrap();
    let check = |op: &str| {
        let file = dir.path().join("kernel.mlir");
        let module = format!(
            "func.func @k(%p: !dovy.ref, %i: i64, %f: f32) attributes {{dovy.kernel}} {{\n  {op}\n  func.return\n}}\n"
        );
        std::fs::write(&file, module).unwrap();
        let o = Command::new(&opt).arg(format!("--irdl-file={}", dialect.display())).arg(&file).output().unwrap();
        (o.status.success(), text(&o.stderr))
    };
    for good in [
        r#"%0 = "dovy.kernel_arith"(%i, %i) {op = "add", type = "i64"} : (i64, i64) -> i64"#,
        r#"%0 = "dovy.kernel_load"(%p) : (!dovy.ref) -> f32"#,
        r#""dovy.kernel_sync"() : () -> ()"#,
    ] {
        let (ok, said) = check(good);
        assert!(ok, "{good}\n{said}");
    }
    for (bad, why) in [
        (
            r#"%0 = "dovy.kernel_arith"(%i, %f) {op = "add", type = "i64"} : (i64, f32) -> i64"#,
            "expected 'i64' but got 'f32'",
        ),
        (r#"%0 = "dovy.kernel_load"(%i) : (i64) -> f32"#, "expected base type 'dovy.ref'"),
        (r#"%0 = "dovy.kernel_arith"(%i, %i) {type = "i64"} : (i64, i64) -> i64"#, "op"),
        (r#""dovy.kernel_launch"() : () -> ()"#, "unregistered operation"),
    ] {
        let (ok, said) = check(bad);
        assert!(!ok && said.contains(why), "{bad}\n{said}");
    }
}
