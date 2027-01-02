// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions in a build (chapter 27.7): once the program is
//! lowered, each kernel a launch reaches is compiled to PTX, to Metal
//! source, to AMD code objects and to SPIR-V for Vulkan (through WGSL)
//! (`dovy_codegen_gpu`), and the text replaces what the stubs
//! generated next to it (`dovy_hir::kernel`) give, so the binary carries
//! both. A kernel that a GPU cannot run is an error, at the line that
//! does what it cannot.
//!
//! `DOVY_EMIT_KERNELS=dir` also writes each kernel's LLVM IR, PTX and
//! Metal source there, as `name.ll`, `name.ptx` and `name.metal` (or
//! `name.metal.txt` with why it has none), its AMD IR and code objects,
//! `name.amdgpu.ll` and `name.gfx90a.hsaco` and so on, its WGSL,
//! `name.wgsl` (or `name.wgsl.txt` with why it has none) and its SPIR-V
//! for Vulkan, `name.spv`, and the IR made to run on the
//! building machine, `name.host.ll`, for tests without a GPU.
//!
//! LLVM's tools take most of a build of kernels that are nearly always the
//! same (the standard library's), so what they made is kept in
//! `~/.dovy/cache/kernels` by the hash of the kernel's IR and of the tools,
//! for thirty days after its last use. `DOVY_CACHE=0` turns that off.

use dovy_codegen_gpu::mlir::Form;
use dovy_mir::{Const, FuncId, Loc, MTy, Operand, Program, Rvalue, Stmt};

/// A kernel that cannot run on a GPU: why, and where.
pub struct Refused {
    pub message: String,
    pub loc: Loc,
}

fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Replace the text the stub function `stub` gives with `text`; whether it
/// gave a placeholder of `what`.
pub(crate) fn patch(program: &mut Program, stub: FuncId, what: &str, name: &str, text: &str) -> bool {
    let header = 16usize;
    let placeholder = dovy_hir::kernel::placeholder(what, name);
    // The text's address stays inside the constant, not one past its
    // end, which a linker may take for the start of its neighbour.
    let bytes: &[u8] = if text.is_empty() { &[0] } else { text.as_bytes() };
    let next = dovy_mir::DataId(program.data.len() as u32);
    let (mut data, mut sized) = (None, false);
    for b in &mut program.functions[stub.0 as usize].blocks {
        for s in &mut b.stmts {
            let Stmt::Assign(_, Rvalue::Use(Operand::Const(c))) = &mut s.kind else { continue };
            match c {
                Const::DataAt(d, _) => {
                    data = Some(*d);
                    // Kernels of one name in two packages give one
                    // placeholder: the first has replaced it.
                    if program.data[d.0 as usize].get(header..) != Some(placeholder.as_bytes()) {
                        *d = next;
                    }
                }
                Const::Int(n, MTy::Ptr) if *n == placeholder.len() as i64 => {
                    *n = text.len() as i64;
                    sized = true;
                }
                _ => {}
            }
        }
    }
    let Some(d) = data else { return false };
    let blob = &mut program.data[d.0 as usize];
    if blob.get(header..) == Some(placeholder.as_bytes()) {
        blob.truncate(header);
        blob.extend_from_slice(bytes);
    } else {
        let made = [&blob[..header], bytes].concat();
        program.data.push(made);
    }
    sized
}

/// A kernel's code, as the stubs of its program give it.
struct Code {
    ptx: String,
    msl: String,
    hsaco: String,
    spirv: String,
}

/// The kernels LLVM's tools made before.
mod kept {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    use std::time::{Duration, SystemTime};

    const DAYS: Duration = Duration::from_secs(30 * 24 * 60 * 60);

    pub struct Entry(PathBuf);

    /// The tools a build of kernels runs, by where they are and when they
    /// were written: another LLVM makes other code.
    fn tools() -> &'static str {
        static TOOLS: OnceLock<String> = OnceLock::new();
        TOOLS.get_or_init(|| {
            let named = [("DOVY_LLC", "llc"), ("DOVY_OPT", "opt"), ("DOVY_CLANG", "clang"), ("DOVY_LLD", "ld.lld")];
            let mut out = String::from(env!("CARGO_PKG_VERSION"));
            for (var, name) in named {
                let tool = std::env::var_os(var).map_or_else(|| PathBuf::from(name), PathBuf::from);
                let path = std::env::var_os("PATH").unwrap_or_default();
                let found = std::env::split_paths(&path)
                    .map(|dir| dir.join(&tool))
                    .find_map(|p| std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m)));
                out.push_str(&match found {
                    Some((p, m)) => format!("\n{} {} {:?}", p.display(), m.len(), m.modified().ok()),
                    None => format!("\nno {}", tool.display()),
                });
            }
            out
        })
    }

    fn folder() -> Option<&'static Path> {
        static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
        FOLDER
            .get_or_init(|| {
                if std::env::var_os("DOVY_CACHE").is_some_and(|v| v == "0") {
                    return None;
                }
                let dir = dovy_pkg::resolve::dovy_home().join("cache").join("kernels");
                std::fs::create_dir_all(&dir).ok()?;
                // What nothing used for a while goes.
                for file in std::fs::read_dir(&dir).ok()?.flatten() {
                    let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                    if age.is_some_and(|a| a > DAYS) {
                        let _ = std::fs::remove_file(file.path());
                    }
                }
                Some(dir)
            })
            .as_deref()
    }

    impl Entry {
        /// The entry of a kernel's IR for CUDA and for AMD; none without a
        /// cache.
        pub fn of(ir: &str, amd_ir: &str) -> Option<Entry> {
            let dir = folder()?;
            let mut hash = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
            for part in [tools(), ir, amd_ir] {
                hash.update(&(part.len() as u64).to_le_bytes());
                hash.update(part.as_bytes());
            }
            let name: String = hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
            Some(Entry(dir.join(name)))
        }

        /// The PTX, and the code objects as a program holds them.
        pub fn read(&self) -> Option<(String, String)> {
            let made = serde_json::from_slice(&std::fs::read(&self.0).ok()?).ok()?;
            // Used today: kept for another thirty days.
            let old = std::fs::metadata(&self.0).and_then(|m| m.modified()).ok()?;
            if old.elapsed().is_ok_and(|a| a > DAYS / 30) {
                let _ =
                    std::fs::File::options().append(true).open(&self.0).and_then(|f| f.set_modified(SystemTime::now()));
            }
            Some(made)
        }

        /// Written beside and renamed, so that no build reads half of it.
        pub fn write(&self, made: &(String, String)) {
            let beside = self.0.with_extension(format!("{}.part", std::process::id()));
            let text = serde_json::to_vec(made).unwrap_or_default();
            if std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, &self.0)).is_err() {
                let _ = std::fs::remove_file(&beside);
            }
        }
    }
}

/// Whether kernels go through MLIR (`DOVY_KERNELS=mlir`) instead of
/// straight to LLVM IR.
fn through_mlir() -> bool {
    std::env::var_os("DOVY_KERNELS").is_some_and(|v| v == "mlir")
}

/// The kernel's LLVM IR through MLIR (21.8): written in the `dovy.kernel`
/// dialect, which `mlir-opt` checks, and lowered from it.
fn mlir(
    k: &dovy_codegen_gpu::Kernel,
    form: Form,
    name: &str,
    emit: Option<&std::path::Path>,
) -> Result<String, String> {
    let Some((opt, translate)) = crate::fused::tools() else {
        return Err("`DOVY_KERNELS=mlir` needs `mlir-opt` and `mlir-translate`: name their directory in `DOVY_MLIR`, or put them on `PATH`".into());
    };
    let dir = dovy_codegen_gpu::ptx::fresh_dir("mlir", name)?;
    let made = (|| {
        let write = |file: &str, text: &str| {
            let p = dir.join(file);
            std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
            if let Some(emit) = emit {
                let _ = std::fs::create_dir_all(emit);
                let _ = std::fs::write(emit.join(format!("{name}.{file}")), text);
            }
            Ok::<_, String>(p)
        };
        let run = |cmd: &mut std::process::Command, what: &str| {
            let out = cmd.output().map_err(|e| format!("cannot run {what}: {e}"))?;
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
            }
            Err(format!("{what} refused kernel `{name}`:\n{}", String::from_utf8_lossy(&out.stderr).trim_end()))
        };
        if form == Form::Cuda {
            let said = run(std::process::Command::new(&opt).arg("--version"), "mlir-opt")?;
            let version = dovy_codegen_gpu::mlir::version(&said).unwrap_or(0);
            if version < dovy_codegen_gpu::mlir::OLDEST {
                let has = if version == 0 { "an unknown version".into() } else { format!("LLVM {version}") };
                return Err(format!(
                    "`DOVY_KERNELS=mlir` needs the `mlir-opt` of LLVM {} or later, and {} is of {has}",
                    dovy_codegen_gpu::mlir::OLDEST,
                    opt.display()
                ));
            }
            let dialect = dir.join("dialect.mlir");
            std::fs::write(&dialect, dovy_codegen_gpu::mlir::dialect(version))
                .map_err(|e| format!("cannot write {}: {e}", dialect.display()))?;
            let kernel = write("kernel.mlir", &dovy_codegen_gpu::mlir::write(k, Form::Dialect))?;
            run(
                std::process::Command::new(&opt).arg(format!("--irdl-file={}", dialect.display())).arg(&kernel),
                "mlir-opt",
            )?;
        }
        let what = if form == Form::Rocm { "rocm.mlir" } else { "cuda.mlir" };
        let lowered = write(what, &dovy_codegen_gpu::mlir::write(k, form))?;
        let llvm = run(std::process::Command::new(&opt).arg(&lowered).arg(form.passes()), "mlir-opt")?;
        let llvm = dovy_codegen_gpu::mlir::inner(&llvm, form)
            .ok_or_else(|| format!("mlir-opt gave no module for kernel `{name}`"))?;
        let input = dir.join("llvm.mlir");
        std::fs::write(&input, llvm).map_err(|e| format!("cannot write {}: {e}", input.display()))?;
        let ir = run(std::process::Command::new(&translate).arg("--mlir-to-llvmir").arg(&input), "mlir-translate")?;
        Ok(dovy_codegen_gpu::mlir::finish(k, form, &ir))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    made
}

/// Compile kernel `id` of `program`, named `name`, for every backend; with
/// `emit`, also write each form there.
fn compile(program: &Program, id: FuncId, name: &str, emit: Option<&std::path::Path>) -> Result<Code, Refused> {
    let k = dovy_codegen_gpu::kernel(program, id, name).map_err(|r| Refused { message: r.message, loc: r.loc })?;
    let refused = |message: String| Refused { message, loc: program.functions[id.0 as usize].loc };
    let own = dovy_codegen_gpu::own::backend(&k.flat);
    let (ir, amd_ir) = if let Some(backend) = own {
        // What one backend has: code for it, and for no other.
        let ir = dovy_codegen_gpu::ptx::llvm_ir(&k);
        let with = |ir: String| ir + &dovy_codegen_gpu::own::definitions(&k.flat, backend);
        match backend {
            "cuda" => (with(ir), String::new()),
            "rocm" => (String::new(), with(dovy_codegen_gpu::amdgpu::llvm_ir(&ir))),
            _ => Default::default(),
        }
    } else if through_mlir() {
        let made = [Form::Cuda, Form::Rocm].map(|form| mlir(&k, form, name, emit).map_err(refused));
        let [cuda, rocm] = made;
        (cuda?, rocm?)
    } else {
        let ir = dovy_codegen_gpu::ptx::llvm_ir(&k);
        let amd_ir = dovy_codegen_gpu::amdgpu::llvm_ir(&ir);
        (ir, amd_ir)
    };
    let msl = dovy_codegen_gpu::msl::write(&k);
    let kept = if emit.is_none() { kept::Entry::of(&ir, &amd_ir) } else { None };
    let mut hsaco = Vec::new();
    let (ptx, amd) = match kept.as_ref().and_then(kept::Entry::read) {
        Some(made) => made,
        None => {
            let mut ptx = String::new();
            if !ir.is_empty() {
                ptx = dovy_codegen_gpu::ptx::compile(&ir, name).map_err(refused)?.unwrap_or_default();
            }
            if !amd_ir.is_empty() {
                hsaco = dovy_codegen_gpu::amdgpu::compile(&amd_ir, name).map_err(refused)?.unwrap_or_default();
            }
            let made = (ptx, dovy_codegen_gpu::amdgpu::embedded(&hsaco));
            if let Some(entry) = &kept {
                entry.write(&made);
            }
            made
        }
    };
    // WGSL for WebGPU, and from it SPIR-V for Vulkan.
    let wgsl = dovy_codegen_gpu::wgsl::write(&k);
    let spirv = match &wgsl {
        Ok(_) if own == Some("webgpu") => Err(format!("kernel `{name}` is for WebGPU alone")),
        Ok(text) => dovy_codegen_gpu::spirv::from_wgsl(text, name),
        Err(why) => Err(format!("kernel `{name}` has no Vulkan form (Vulkan runs its WGSL): {why}")),
    };
    if let Some(dir) = emit {
        let _ = std::fs::create_dir_all(dir);
        if !amd_ir.is_empty() {
            let _ = std::fs::write(dir.join(format!("{name}.amdgpu.ll")), &amd_ir);
        }
        match &wgsl {
            Ok(text) => {
                let _ = std::fs::write(dir.join(format!("{name}.wgsl")), text);
            }
            Err(why) => {
                let _ = std::fs::write(dir.join(format!("{name}.wgsl.txt")), format!("no WebGPU form: {why}\n"));
            }
        }
        match &spirv {
            Ok(words) => {
                let _ = std::fs::write(dir.join(format!("{name}.spv")), dovy_codegen_gpu::spirv::bytes(words));
            }
            Err(why) => {
                let _ = std::fs::write(dir.join(format!("{name}.spv.txt")), format!("{why}\n"));
            }
        }
        for (arch, bytes) in &hsaco {
            let _ = std::fs::write(dir.join(format!("{name}.{arch}.hsaco")), bytes);
        }
        if !ir.is_empty() {
            let _ = std::fs::write(dir.join(format!("{name}.ll")), &ir);
            let _ = std::fs::write(dir.join(format!("{name}.ptx")), &ptx);
        }
        let host = match own {
            None => dovy_codegen_gpu::ptx::host_ir(&ir),
            Some("cuda" | "rocm") => {
                let ir = dovy_codegen_gpu::ptx::host_ir(&dovy_codegen_gpu::ptx::llvm_ir(&k));
                ir + &dovy_codegen_gpu::own::declarations(&k.flat)
            }
            Some(_) => String::new(),
        };
        if !host.is_empty() {
            let _ = std::fs::write(dir.join(format!("{name}.host.ll")), host);
        }
        match &msl {
            Ok(m) => {
                let _ = std::fs::write(dir.join(format!("{name}.metal")), m);
            }
            Err(why) => {
                let _ = std::fs::write(dir.join(format!("{name}.metal.txt")), format!("no Metal form: {why}\n"));
            }
        }
    }
    Ok(Code { ptx, msl: msl.unwrap_or_default(), hsaco: amd, spirv: dovy_codegen_gpu::spirv::embedded(&spirv) })
}

/// Compile every kernel of `program` and put its code in the program. The
/// kernels are compiled on every core: each takes some runs of LLVM's tools.
/// `DOVY_NO_KERNELS=1` leaves their places empty: `selfhost_mir` compares a
/// program before and after the MIR passes, and a kernel's code follows the
/// MIR it was made from.
pub fn embed(program: &mut Program) -> Vec<Refused> {
    if std::env::var_os("DOVY_NO_KERNELS").is_some_and(|v| v == "1") {
        return Vec::new();
    }
    let emit = std::env::var_os("DOVY_EMIT_KERNELS").map(std::path::PathBuf::from);
    let mut refused = Vec::new();
    // A stub that keeps its placeholder would have a driver read that as a
    // kernel's code.
    let unmade = |program: &Program, stub: FuncId, name: &str| Refused {
        message: format!("internal compiler error: no code was made for kernel `{name}`"),
        loc: program.functions[stub.0 as usize].loc,
    };
    // Each stub of PTX, and its kernel.
    let mut kernels: Vec<(FuncId, FuncId, String)> = Vec::new();
    for (i, f) in program.functions.iter().enumerate() {
        let Some(name) = short(&f.name).strip_prefix("__kernelPtx_") else { continue };
        let stub = FuncId(i as u32);
        match dovy_codegen_gpu::kernel_of(program, stub, name) {
            Some(id) => kernels.push((stub, id, name.to_string())),
            None => refused.push(unmade(program, stub, name)),
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let made: Vec<std::sync::OnceLock<Result<Code, Refused>>> = kernels.iter().map(|_| Default::default()).collect();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(kernels.len());
    let read: &Program = program;
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((_, id, name)) = kernels.get(i) else { break };
                    let _ = made[i].set(compile(read, *id, name, emit.as_deref()));
                }
            });
        }
    });
    for ((ptx_stub, _, name), code) in kernels.iter().zip(made) {
        let code = match code.into_inner().expect("every kernel was compiled") {
            Ok(c) => c,
            Err(r) => {
                refused.push(r);
                continue;
            }
        };
        let file = program.functions[ptx_stub.0 as usize].loc.file;
        for (stub, what, text) in [
            ("Ptx", "ptx", &code.ptx),
            ("Msl", "msl", &code.msl),
            ("Hsaco", "hsaco", &code.hsaco),
            ("Spirv", "spirv", &code.spirv),
        ] {
            let wanted = format!("__kernel{stub}_{name}");
            let found = program.functions.iter().position(|f| f.loc.file == file && short(&f.name) == wanted);
            let Some(f) = found.map(|i| FuncId(i as u32)) else { continue };
            if !patch(program, f, what, name, text) {
                refused.push(unmade(program, f, name));
            }
        }
    }
    refused
}
