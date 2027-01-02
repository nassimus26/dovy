// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `[gpu] sources` (chapter 27.7): kernels written in a vendor's own
//! language, compiled as the program is built and put in it, where
//! `Device.built` finds them by the package and the file's name.
//!
//! A `.cu` file goes through `nvcc` (`DOVY_NVCC`, `CUDA_HOME`, `PATH`), or
//! without it through `clang`, which needs no CUDA toolkit for a kernel that
//! includes none of its headers; a `.hip` file through `clang` too, one code
//! object for each architecture of `[gpu] rocm`; a `.metal` file goes in as
//! it is, for the device's own compiler, checked first where Apple's is
//! installed. A machine without the vendor's compiler still builds the
//! program: why the file is not in it is what `Device.built` then answers.
//! A file the vendor's compiler refuses fails the build.
//!
//! Nothing is compiled for a program that never calls `Device.built`.
//! `DOVY_EMIT_KERNELS=dir` also writes what was made there, as
//! `package.name.cu.ptx` and so on.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_mir::{FuncId, Program};
use dovy_pkg::manifest::GpuConfig;

/// The function of `src/std/gpu/modules.dovy` whose text this replaces.
pub const STUB: &str = "__kernelSources";

/// The `[gpu]` of one package of the build.
#[derive(Clone)]
pub struct Sources {
    /// The package's name, as its dovy.toml gives it.
    pub package: String,
    pub root: PathBuf,
    pub config: GpuConfig,
}

/// What `clang` is given in place of the CUDA toolkit's and ROCm's headers.
const CUDA_WORDS: &str = include_str!("../../dovy_codegen_gpu/vendor/cuda.h");
const HIP_WORDS: &str = include_str!("../../dovy_codegen_gpu/vendor/hip.h");

/// The name a source is asked for by: its package and its file's, without
/// the extension.
fn name_of(package: &str, source: &str) -> String {
    let stem = Path::new(source).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{package}.{stem}")
}

/// What a source becomes: its code, or why this machine makes none.
type Made = Result<String, String>;

fn tool(var: &str, name: &str) -> PathBuf {
    std::env::var_os(var).filter(|v| !v.is_empty()).map_or_else(|| PathBuf::from(name), PathBuf::from)
}

fn there(program: &Path, arg: &str) -> bool {
    Command::new(program).arg(arg).output().is_ok_and(|o| o.status.success())
}

fn nvcc() -> Option<PathBuf> {
    let home = std::env::var_os("CUDA_HOME").or_else(|| std::env::var_os("CUDA_PATH"));
    let named = std::env::var_os("DOVY_NVCC").filter(|v| !v.is_empty()).map(PathBuf::from);
    let asked = named.into_iter().chain(home.map(|h| PathBuf::from(h).join("bin").join("nvcc")));
    asked.chain([PathBuf::from("nvcc")]).find(|p| there(p, "--version"))
}

/// Why `clang` makes nothing here for `target`, or `None`.
fn no_clang(clang: &Path, target: &str) -> Option<String> {
    let out = Command::new(clang).arg("-print-targets").output();
    match out {
        Ok(o) if String::from_utf8_lossy(&o.stdout).contains(target) => None,
        Ok(_) => Some(format!("the `{}` here has no {target} target", clang.display())),
        Err(_) => Some(format!("there is no `{}`", clang.display())),
    }
}

fn run(command: &mut Command) -> Result<(), String> {
    let out = command.output().map_err(|e| format!("cannot run {}: {e}", command.get_program().to_string_lossy()))?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim_end().to_string())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// The PTX of a `.cu` file. `Err` when its compiler refuses it.
fn cuda(source: &Path, config: &GpuConfig, includes: &[PathBuf], dir: &Path) -> Result<Made, String> {
    let output = dir.join("kernels.ptx");
    let arch = &config.cuda;
    let told = |c: &mut Command| {
        for i in includes {
            c.arg("-I").arg(i);
        }
    };
    if let Some(nvcc) = nvcc() {
        let mut c = Command::new(nvcc);
        c.args(["-ptx", "-O3", &format!("-arch={arch}")]);
        told(&mut c);
        run(c.arg("-o").arg(&output).arg(source))?;
    } else {
        let clang = tool("DOVY_CLANG", "clang");
        if let Some(why) = no_clang(&clang, "nvptx64") {
            return Ok(Err(format!("the build found no `nvcc`, and {why}")));
        }
        let words = dir.join("words.h");
        std::fs::write(&words, CUDA_WORDS).map_err(|e| e.to_string())?;
        let mut c = Command::new(clang);
        c.args(["-x", "cuda", "--cuda-device-only", &format!("--cuda-gpu-arch={arch}"), "-nocudainc", "-nocudalib"]);
        // LLVM 22 takes the PTX version of a toolkit it does not find, and
        // refuses it for the chip: told the chip, it takes the chip's.
        c.arg(format!("--cuda-feature=+{arch}"));
        c.args(["-O3", "-S", "-include"]).arg(words);
        told(&mut c);
        if let Err(said) = run(c.arg("-o").arg(&output).arg(source)) {
            return toolkit(said, &["cuda", "cuda_runtime.h"], "the CUDA toolkit's `nvcc`");
        }
    }
    Ok(Ok(String::from_utf8_lossy(&read(&output)?).into_owned()))
}

/// The code objects of a `.hip` file, as a kernel's are kept
/// (`dovy_codegen_gpu::amdgpu::embedded`).
fn hip(source: &Path, config: &GpuConfig, includes: &[PathBuf], dir: &Path) -> Result<Made, String> {
    let clang = tool("DOVY_CLANG", "clang");
    if let Some(why) = no_clang(&clang, "amdgcn") {
        return Ok(Err(format!("for a .hip file {why}")));
    }
    let words = dir.join("words.h");
    std::fs::write(&words, HIP_WORDS).map_err(|e| e.to_string())?;
    let mut objects: Vec<(&str, Vec<u8>)> = Vec::new();
    for arch in &config.rocm {
        let output = dir.join(format!("kernels.{arch}.hsaco"));
        let mut c = Command::new(&clang);
        c.args(["-x", "hip", "--cuda-device-only", "--no-gpu-bundle-output", "-nogpuinc", "-nogpulib"]);
        // Without the number clang makes from the folder it works in, so
        // that the same source gives the same code.
        c.args(["-fuse-cuid=none", "-fdeclspec", "-O3", &format!("--offload-arch={arch}"), "-include"]).arg(&words);
        for i in includes {
            c.arg("-I").arg(i);
        }
        if let Err(said) = run(c.arg("-o").arg(&output).arg(source)) {
            return toolkit(said, &["hip/", "rocm"], "ROCm's headers");
        }
        objects.push((arch, read(&output)?));
    }
    Ok(Ok(dovy_codegen_gpu::amdgpu::embedded(&objects)))
}

/// What `clang` said of a source: a header of the vendor's that is not here
/// is a machine without its toolkit, anything else a mistake.
fn toolkit(said: String, headers: &[&str], needs: &str) -> Result<Made, String> {
    let missing = said.lines().find(|l| {
        l.contains("file not found")
            && headers.iter().any(|h| l.contains(&format!("'{h}")) || l.contains(&format!("<{h}")))
    });
    match missing {
        Some(l) => Ok(Err(format!("it needs {needs}: {}", l.split("error: ").last().unwrap_or(l)))),
        None => Err(said),
    }
}

/// The text of a `.metal` file, which the device's compiler takes.
fn metal(source: &Path, dir: &Path) -> Result<Made, String> {
    let text = String::from_utf8(read(source)?).map_err(|_| format!("{} is not UTF-8", source.display()))?;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_start();
        if line.strip_prefix('#').is_some_and(|l| l.trim_start().starts_with("include") && l.contains('"')) {
            return Err(format!(
                "{}:{}: a .metal file is compiled on the device, where only Metal's own headers are: {line}",
                source.display(),
                i + 1
            ));
        }
    }
    if cfg!(target_os = "macos")
        && Command::new("xcrun").args(["metal", "--version"]).output().is_ok_and(|o| o.status.success())
    {
        run(Command::new("xcrun").args(["metal", "-c", "-o"]).arg(dir.join("kernels.air")).arg(source))?;
    }
    Ok(Ok(text))
}

/// Compiles the sources of every package of the build and puts them in
/// `program`, if it has a use for them. `Err` with what the vendor's compiler
/// said of a file it refuses.
pub fn embed(program: &mut Program, packages: &[Sources]) -> Result<(), String> {
    if std::env::var_os("DOVY_NO_KERNELS").is_some_and(|v| v == "1") {
        return Ok(());
    }
    let stub = program.functions.iter().position(|f| f.name.rsplit('.').next() == Some(STUB));
    let Some(stub) = stub.map(|i| FuncId(i as u32)) else { return Ok(()) };
    let emit = std::env::var_os("DOVY_EMIT_KERNELS").map(PathBuf::from);
    let mut entries: Vec<String> = Vec::new();
    for p in packages {
        let includes: Vec<PathBuf> = p.config.include.iter().map(|i| p.root.join(i)).collect();
        for source in &p.config.sources {
            let path = p.root.join(source);
            if !path.is_file() {
                return Err(format!("[gpu] sources names `{source}`, which is not in {}", p.root.display()));
            }
            let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
            let (backend, kind, made) = match path.extension().and_then(|e| e.to_str()) {
                Some("cu") => ("Cuda", "cu.ptx", cuda(&path, &p.config, &includes, dir.path())),
                Some("hip") => ("Rocm", "hip.hsaco.txt", hip(&path, &p.config, &includes, dir.path())),
                _ => ("Metal", "metal", metal(&path, dir.path())),
            };
            let made = made.map_err(|said| format!("`{source}` of [gpu] sources does not compile:\n{said}"))?;
            let name = name_of(&p.package, source);
            let text = made.unwrap_or_else(|why| format!("!{source} was not compiled: {why}"));
            if let Some(emit) = &emit {
                let _ = std::fs::create_dir_all(emit);
                let _ = std::fs::write(emit.join(format!("{name}.{kind}")), &text);
            }
            entries.push(format!("{backend}\u{2}{name}\u{2}{text}"));
        }
    }
    if !crate::kernels::patch(program, stub, "sources", "", &entries.join("\u{1}")) {
        return Err("internal compiler error: the sources of [gpu] have no place in the program".into());
    }
    Ok(())
}

/// What a build's fingerprint takes of them: each source, and the files
/// beside it and in the include folders, which it may include.
pub fn fingerprint(packages: &[Sources], bytes: &mut Vec<u8>) {
    for p in packages.iter().filter(|p| !p.config.sources.is_empty()) {
        bytes.extend_from_slice(format!("\ngpu {} {:?} {:?}\n", p.package, p.config.cuda, p.config.rocm).as_bytes());
        for (_, file) in files_read(p) {
            bytes.extend_from_slice(format!("\ngpu source {}\n", file.display()).as_bytes());
            bytes.extend_from_slice(&std::fs::read(&file).unwrap_or_default());
        }
        bytes.extend_from_slice(format!("nvcc {:?}\n", nvcc()).as_bytes());
    }
}

fn files_read(p: &Sources) -> Vec<(usize, PathBuf)> {
    let mut dirs: Vec<PathBuf> = p.config.include.iter().map(|i| p.root.join(i)).collect();
    dirs.extend(p.config.sources.iter().filter_map(|s| p.root.join(s).parent().map(Path::to_path_buf)));
    dirs.sort();
    dirs.dedup();
    let mut files = Vec::new();
    for (i, dir) in dirs.iter().enumerate() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let of_gpu = |f: &PathBuf| {
            let kind = f.extension().and_then(|e| e.to_str()).unwrap_or_default();
            f.is_file() && ["cu", "hip", "metal", "h", "hpp", "cuh", "inl", "inc"].contains(&kind)
        };
        files.extend(entries.flatten().map(|e| e.path()).filter(of_gpu).map(|f| (i, f)));
    }
    files.sort();
    files
}
