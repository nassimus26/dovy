// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! GPU code generation in the compiler written in Dovy
//! (`src/compiler/src/gpucode/`, chapter 27.7) is checked against this one's
//! (`dovy_codegen_gpu`). Both compilers build programs with `@Kernel`
//! functions with `DOVY_EMIT_KERNELS=dir`, which writes each kernel in
//! every form it is compiled to; every file `dovyc` must make is compared
//! byte for byte with this compiler's: the LLVM IR for CUDA, for AMD GPUs
//! and for the host, the PTX, the AMD code objects (where LLVM has those
//! targets), the Metal source, the WGSL and the SPIR-V. The programs
//! `dovyc` builds must print what they print when this compiler builds
//! them, and a kernel a GPU cannot run must be refused with the same
//! message.
//!
//! This compiler makes SPIR-V with the naga crate; `dovyc` runs naga's
//! command-line tool of the same version (`cargo install naga-cli
//! --version 31.0.1`, or `DOVY_NAGA`). Without it the `.spv` files are not
//! compared, which `DOVY_GPU_REQUIRED=naga` turns into a failure. A few
//! programs are taken; `DOVY_SELFHOST_ALL=1` takes every GPU program of
//! the repository.

mod paths;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Whether naga's command-line tool is here, for `dovyc`'s SPIR-V.
fn has_naga() -> bool {
    let naga = std::env::var_os("DOVY_NAGA").unwrap_or_else(|| "naga".into());
    let here = Command::new(naga).arg("--version").output().is_ok_and(|o| o.status.success());
    if !here {
        let required = std::env::var("DOVY_GPU_REQUIRED").unwrap_or_default();
        if required.split(',').map(str::trim).any(|b| b == "naga" || b == "all") {
            panic!("DOVY_GPU_REQUIRED expects naga's tool here (cargo install naga-cli --version 31.0.1)");
        }
        eprintln!("skipped: the SPIR-V, without naga's command-line tool");
    }
    here
}

/// The programs compared.
const PROGRAMS: [&str; 12] = [
    "tests/conformance/run/tensor_chains.dovy",
    "tests/conformance/run/tensor_helpers.dovy",
    "tests/conformance/run/gpu_kernels.dovy",
    "tests/conformance/run/gpu_shared.dovy",
    "tests/conformance/run/gpu_math.dovy",
    "tests/conformance/run/gpu_kernel_variants.dovy",
    "tests/conformance/run/gpu_own_kernels.dovy",
    "tests/gpu/vulkan/vulkan.dovy",
    "tests/gpu/sources",
    "tests/gpu/compared.dovy",
    "tests/gpu/groups.dovy",
    "tests/conformance/run/gpu_variants_compared.dovy",
];

/// The others, with `DOVY_SELFHOST_ALL=1`: many kernels each.
const MORE_PROGRAMS: [&str; 6] = [
    "tests/conformance/run/gpu_attention.dovy",
    "tests/conformance/run/gpu_tensor.dovy",
    "tests/conformance/run/ml_device_kept.dovy",
    "tests/gpu/steps.dovy",
    "tests/gpu/hip/rocm.dovy",
    "tests/gpu/metal/metal.dovy",
];

fn root() -> PathBuf {
    paths::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The compiler written in Dovy, built once for the tests of this file.
fn dovyc() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let dir = tempfile::tempdir().unwrap().keep();
            let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
            let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
                .env("DOVY_VERIFY_MIR", "0")
                .current_dir(root())
                .arg("build")
                .arg(root().join("src/compiler"))
                .arg("-o")
                .arg(&exe)
                .output()
                .expect("runs dovy");
            assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}", text(&out.stderr));
            exe
        })
        .clone()
}

/// The directory of the runtime library `dovy build` writes, for `dovyc`
/// to link with.
fn runtime_dir() -> PathBuf {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let project = tempfile::tempdir().unwrap().keep();
        std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .arg("hello.dovy")
            .current_dir(&project)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "{}", text(&out.stderr));
        project.join(".dovy-build")
    })
    .clone()
}

/// `dovyc build`, with the standard library, the prelude and the runtime
/// of this repository.
fn dovyc_build(dir: &Path, program: &Path, exe: &Path, emit: Option<&Path>) -> std::process::Output {
    dovyc_build_by(dir, program, exe, emit, None)
}

/// `dovyc_build` with `DOVY_KERNELS`, the way kernels take to LLVM IR.
fn dovyc_build_by(
    dir: &Path,
    program: &Path,
    exe: &Path,
    emit: Option<&Path>,
    by: Option<&str>,
) -> std::process::Output {
    let mut c = Command::new(dovyc());
    c.env("DOVY_RUNTIME_DIR", runtime_dir())
        .env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .env("NO_COLOR", "1")
        .current_dir(dir)
        .arg("build")
        .arg(program)
        .arg("-o")
        .arg(exe);
    if let Some(e) = emit {
        c.env("DOVY_EMIT_KERNELS", e);
    }
    if let Some(way) = by {
        c.env("DOVY_KERNELS", way);
    }
    c.output().expect("runs dovyc")
}

fn dovy_build(dir: &Path, program: &Path, exe: &Path, emit: Option<&Path>) -> std::process::Output {
    dovy_build_by(dir, program, exe, emit, None)
}

/// `dovy_build` with `DOVY_KERNELS`, the way kernels take to LLVM IR.
fn dovy_build_by(
    dir: &Path,
    program: &Path,
    exe: &Path,
    emit: Option<&Path>,
    by: Option<&str>,
) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.env("NO_COLOR", "1").current_dir(dir).arg("build").arg(program).arg("-o").arg(exe);
    if let Some(e) = emit {
        c.env("DOVY_EMIT_KERNELS", e);
    }
    if let Some(way) = by {
        c.env("DOVY_KERNELS", way);
    }
    c.output().expect("runs dovy")
}

fn files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn the_dovy_compiler_writes_the_kernels_this_one_writes() {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut programs: Vec<&str> = PROGRAMS.to_vec();
    if all {
        programs.extend(MORE_PROGRAMS);
    }
    writes_alike(&programs, None);
}

/// Through MLIR (21.8) too: the `dovy.kernel` dialect, what it is lowered
/// to, and what comes of that.
#[test]
fn the_dovy_compiler_writes_the_same_kernels_through_mlir() {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let few = ["tests/conformance/run/gpu_kernels.dovy", "tests/conformance/run/gpu_own_kernels.dovy"];
    let mut programs: Vec<&str> = if all { PROGRAMS.to_vec() } else { few.to_vec() };
    if all {
        programs.extend(MORE_PROGRAMS);
    }
    let dir = tempfile::tempdir().unwrap();
    // The messages name it as each system writes a path.
    let first = programs[0].split('/').fold(root(), |p, part| p.join(part));
    let out = dovy_build_by(dir.path(), &first, &dir.path().join("r"), None, Some("mlir"));
    if text(&out.stderr).contains("needs `mlir-opt` and `mlir-translate`") {
        let refused = dovyc_build_by(dir.path(), &first, &dir.path().join("d"), None, Some("mlir"));
        assert_eq!(text(&refused.stderr), text(&out.stderr));
        let required = std::env::var("DOVY_GPU_REQUIRED").unwrap_or_default();
        assert!(!required.split(',').map(str::trim).any(|b| b == "mlir" || b == "all"), "{}", text(&out.stderr));
        eprintln!("skipped: {}", text(&out.stderr).trim());
        return;
    }
    writes_alike(&programs, Some("mlir"));
}

/// Both compilers write the kernels of `programs` alike, by the way `by`.
fn writes_alike(programs: &[&str], by: Option<&str>) {
    let dir = tempfile::tempdir().unwrap();
    let mut differences = Vec::new();
    let mut compared = 0;
    let naga = has_naga();
    for program in programs {
        let name = Path::new(program).file_stem().unwrap().to_string_lossy().into_owned();
        let path = root().join(program);
        let work = dir.path().join(&name);
        let (want, got) = (work.join("rust"), work.join("dovyc"));
        std::fs::create_dir_all(&work).unwrap();
        let out = dovy_build_by(&work, &path, &work.join("r"), Some(&want), by);
        assert!(out.status.success(), "dovy build failed on {program}:\n{}", text(&out.stderr));
        let out = dovyc_build_by(&work, &path, &work.join("d"), Some(&got), by);
        assert!(out.status.success(), "dovyc build failed on {program}:\n{}", text(&out.stderr));
        let made = files(&got);
        for f in files(&want) {
            if !naga && f.ends_with(".spv") {
                continue;
            }
            if !made.contains(&f) {
                differences.push(format!("{program}: dovyc does not write {f}"));
            } else if std::fs::read(want.join(&f)).unwrap() != std::fs::read(got.join(&f)).unwrap() {
                differences.push(format!("{program}: {f} differs"));
            } else {
                compared += 1;
            }
        }
        for f in &made {
            if !want.join(f).exists() && !(!naga && f.ends_with(".spv.txt")) {
                differences.push(format!("{program}: dovyc writes {f}, which this compiler does not"));
            }
        }
        // What the program prints, where the repository says.
        let expected = path.with_extension("out");
        if program.starts_with("tests/conformance/") && expected.exists() {
            let run = Command::new(work.join("d")).current_dir(&work).output().expect("runs the program");
            let want = if cfg!(target_os = "macos") {
                // macOS's C library rounds some last digits another way:
                // there, what the program built by this compiler prints.
                text(&Command::new(work.join("r")).current_dir(&work).output().expect("runs the program").stdout)
            } else {
                std::fs::read_to_string(&expected).unwrap()
            };
            if text(&run.stdout) != want {
                differences.push(format!("{program}: built by dovyc, it prints\n{}", text(&run.stdout)));
            }
        }
    }
    assert!(differences.is_empty(), "{} differences:\n{}", differences.len(), differences.join("\n"));
    assert!(compared > 0, "no kernel was compared");
    println!("{compared} kernel files written identically");
}

#[test]
fn the_dovy_compiler_refuses_the_kernels_this_one_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        (
            "strings.dovy",
            "import gpu.{Device, GpuSlice, Thread}\n\n\
             fun label(i: Int): String = \"item $i\"\n\n\
             @Kernel\n\
             fun named(thread: Thread, out: GpuSlice<Int>) {\n    out[thread.global.x] = label(thread.global.x).byteCount\n}\n\n\
             fun main() {\n    let dev = Device.cpu()\n    let o = dev.allocate<Int>(2).orFail(\"no memory\")\n    launchNamed(o.slice, on = dev, threads = 2).orFail(\"failed\")\n}\n",
        ),
        (
            "gamma.dovy",
            "import gpu.{Device, GpuSlice, Thread}\n\n\
             @Kernel\n\
             fun gammas(thread: Thread, out: GpuSlice<f64>) {\n    out[thread.global.x] = f64(thread.global.x + 1).gamma()\n}\n\n\
             fun main() {\n    let dev = Device.cpu()\n    let o = dev.allocate<f64>(2).orFail(\"no memory\")\n    launchGammas(o.slice, on = dev, threads = 2).orFail(\"failed\")\n}\n",
        ),
    ];
    for (file, source) in cases {
        std::fs::write(dir.path().join(file), source).unwrap();
        let want = dovy_build(dir.path(), Path::new(file), &dir.path().join("r"), None);
        let got = dovyc_build(dir.path(), Path::new(file), &dir.path().join("d"), None);
        assert!(!want.status.success() && !got.status.success(), "{file} was compiled");
        assert_eq!(text(&got.stderr), text(&want.stderr), "{file}");
        assert!(text(&want.stderr).contains("cannot run on a GPU"), "{}", text(&want.stderr));
    }
}

/// The code of every variant is in what `dovyc` builds, and no placeholder:
/// on a Mac's GPU each gives its own result (gpu.rs has the stand-in).
#[test]
fn the_dovy_compiler_compiles_every_kernel_variant() {
    for program in ["tests/conformance/run/gpu_kernel_variants.dovy", "tests/gpu/variants"] {
        let dir = tempfile::tempdir().unwrap();
        let (exe, emit) = (dir.path().join("d"), dir.path().join("kernels"));
        let out = dovyc_build(dir.path(), &root().join(program), &exe, Some(&emit));
        assert!(out.status.success(), "dovyc build failed on {program}:\n{}", text(&out.stderr));
        for k in ["scale", "scaleMetal", "scaleHopper"] {
            assert!(emit.join(format!("{k}.ll")).is_file(), "{program}: no code for `{k}`");
        }
        assert!(!emit.join("scaleCpu.ll").exists(), "{program}: the variant for the CPU was compiled for GPUs");
        let built = std::fs::read(&exe).unwrap();
        let placeholder = b"@@dovy-kernel:";
        assert!(!built.windows(placeholder.len()).any(|w| w == placeholder), "{program} keeps a placeholder");
        if program == "tests/gpu/variants" && cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            let run = Command::new(&exe).env("DOVY_TEST_DEVICE", "metal").output().expect("runs the program");
            if text(&run.stderr).contains("no Metal") {
                eprintln!("skipped: {}", text(&run.stderr).trim());
                continue;
            }
            let want = std::fs::read_to_string(root().join("tests/gpu/variants/metal.out")).unwrap();
            assert_eq!(text(&run.stdout), want, "{}", text(&run.stderr));
        }
    }
}

/// What is wrong with a vendor's source, or why this machine makes nothing of it, is told alike.
#[test]
fn the_dovy_compiler_says_what_this_one_says_of_a_vendors_source() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir_all(at("src")).unwrap();
    std::fs::create_dir_all(at("k")).unwrap();
    std::fs::write(
        at("src/main.dovy"),
        "import gpu.{Backend, Device}\n\nfun main() {\n    for b in [Backend.Cuda, Backend.Rocm] {\n        \
         match Device.planned(b).built(\"vendor.k\") {\n            Ok(_)  -> print(\"built\")\n            \
         Err(e) -> print(e.message)\n        }\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(at("k/k.cu"), "#include <cuda_runtime.h>\n").unwrap();
    std::fs::write(at("k/k.hip"), "#include <hip/hip_runtime.h>\n").unwrap();
    std::fs::write(at("k/wrong.cu"), "extern \"C\" __global__ void k() { nothing(); }\n").unwrap();
    std::fs::write(at("k/own.metal"), "\n  # include \"k.h\"\n").unwrap();
    for (sources, built) in [
        ("\"k/k.cu\", \"k/k.hip\"", true),
        ("\"k/wrong.cu\"", false),
        ("\"k/own.metal\"", false),
        ("\"k/none.cu\"", false),
        ("\"k/k.cpp\"", false),
        ("\"../k.cu\"", false),
        ("\"k/k.cu\", \"src/k.cu\"", false),
        ("3", false),
    ] {
        let toml = format!("[package]\nname = \"vendor\"\nversion = \"0.1.0\"\n\n[gpu]\nsources = [{sources}]\n");
        std::fs::write(at("dovy.toml"), toml).unwrap();
        let want = dovy_build(dir.path(), Path::new("."), &at("r"), None);
        let got = dovyc_build(dir.path(), Path::new("."), &at("d"), None);
        if sources.contains("wrong") && want.status.success() {
            // No compiler of CUDA C++ here.
            continue;
        }
        assert_eq!(want.status.success(), built, "{sources}:\n{}", text(&want.stderr));
        assert_eq!(got.status.success(), built, "{sources}:\n{}", text(&got.stderr));
        if built {
            let ran = |exe: &str| text(&Command::new(at(exe)).output().unwrap().stdout);
            assert_eq!(ran("d"), ran("r"), "{sources}");
        } else {
            // The words each compiler gives clang are in a folder of its own.
            // On Windows, Dovy joins a path with `/` and Rust with `\`.
            let said = |out: &std::process::Output| text(&out.stderr).replace('\\', "/");
            assert_eq!(said(&got), said(&want), "{sources}");
        }
    }
}
