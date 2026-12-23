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

use dovy_mir::{Const, FuncId, Loc, MTy, Operand, Program, Rvalue, Stmt};

/// A kernel that cannot run on a GPU: why, and where.
pub struct Refused {
    pub message: String,
    pub loc: Loc,
}

fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Replace the text the stub function `stub` gives with `text`.
fn patch(program: &mut Program, stub: FuncId, placeholder: &str, text: &str) {
    let header = 16usize;
    let f = &mut program.functions[stub.0 as usize];
    let mut data = None;
    for b in &mut f.blocks {
        for s in &mut b.stmts {
            let Stmt::Assign(_, Rvalue::Use(Operand::Const(c))) = &mut s.kind else { continue };
            match c {
                Const::DataAt(d, _) => data = Some(*d),
                Const::Int(n, MTy::Ptr) if *n == placeholder.len() as i64 => *n = text.len() as i64,
                _ => {}
            }
        }
    }
    if let Some(d) = data {
        let blob = &mut program.data[d.0 as usize];
        blob.truncate(header);
        blob.extend_from_slice(text.as_bytes());
    }
}

/// A kernel's code, as the stubs of its program give it.
struct Code {
    ptx: String,
    msl: String,
    hsaco: String,
    spirv: String,
}

/// Compile kernel `id` of `program`, named `name`, for every backend; with
/// `emit`, also write each form there.
fn compile(program: &Program, id: FuncId, name: &str, emit: Option<&std::path::Path>) -> Result<Code, Refused> {
    let k = dovy_codegen_gpu::kernel(program, id, name).map_err(|r| Refused { message: r.message, loc: r.loc })?;
    let ir = dovy_codegen_gpu::ptx::llvm_ir(&k);
    let ptx = match dovy_codegen_gpu::ptx::compile(&ir, name) {
        Ok(p) => p.unwrap_or_default(),
        Err(e) => {
            return Err(Refused { message: e, loc: program.functions[id.0 as usize].loc });
        }
    };
    let msl = dovy_codegen_gpu::msl::write(&k);
    let amd_ir = dovy_codegen_gpu::amdgpu::llvm_ir(&ir);
    let hsaco = match dovy_codegen_gpu::amdgpu::compile(&amd_ir, name) {
        Ok(objects) => objects.unwrap_or_default(),
        Err(e) => {
            return Err(Refused { message: e, loc: program.functions[id.0 as usize].loc });
        }
    };
    // WGSL for WebGPU, and from it SPIR-V for Vulkan.
    let wgsl = dovy_codegen_gpu::wgsl::write(&k);
    let spirv = match &wgsl {
        Ok(text) => dovy_codegen_gpu::spirv::from_wgsl(text, name),
        Err(why) => Err(format!("kernel `{name}` has no Vulkan form (Vulkan runs its WGSL): {why}")),
    };
    if let Some(dir) = emit {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(format!("{name}.amdgpu.ll")), &amd_ir);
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
        let _ = std::fs::write(dir.join(format!("{name}.ll")), &ir);
        let _ = std::fs::write(dir.join(format!("{name}.host.ll")), dovy_codegen_gpu::ptx::host_ir(&ir));
        let _ = std::fs::write(dir.join(format!("{name}.ptx")), &ptx);
        match &msl {
            Ok(m) => {
                let _ = std::fs::write(dir.join(format!("{name}.metal")), m);
            }
            Err(why) => {
                let _ = std::fs::write(dir.join(format!("{name}.metal.txt")), format!("no Metal form: {why}\n"));
            }
        }
    }
    Ok(Code {
        ptx,
        msl: msl.unwrap_or_default(),
        hsaco: dovy_codegen_gpu::amdgpu::embedded(&hsaco),
        spirv: dovy_codegen_gpu::spirv::embedded(&spirv),
    })
}

/// Compile every kernel of `program` and put its code in the program. The
/// kernels are compiled on every core: each takes some runs of LLVM's tools.
pub fn embed(program: &mut Program) -> Vec<Refused> {
    let emit = std::env::var_os("DOVY_EMIT_KERNELS").map(std::path::PathBuf::from);
    let find = |program: &Program, wanted: &str| {
        program.functions.iter().position(|f| short(&f.name) == wanted).map(|i| FuncId(i as u32))
    };
    // Each stub of PTX, and its kernel.
    let kernels: Vec<(FuncId, FuncId, String)> = program
        .functions
        .iter()
        .enumerate()
        .filter_map(|(i, f)| short(&f.name).strip_prefix("__kernelPtx_").map(|k| (FuncId(i as u32), k.to_string())))
        .filter_map(|(stub, name)| {
            let launcher = find(program, &dovy_hir::kernel::launcher_name(&name))?;
            Some((stub, dovy_codegen_gpu::kernel_of(program, launcher)?, name))
        })
        .collect();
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
    let mut refused = Vec::new();
    for ((ptx_stub, _, name), code) in kernels.iter().zip(made) {
        let code = match code.into_inner().expect("every kernel was compiled") {
            Ok(c) => c,
            Err(r) => {
                refused.push(r);
                continue;
            }
        };
        patch(program, *ptx_stub, &dovy_hir::kernel::placeholder("ptx", name), &code.ptx);
        for (stub, what, text) in
            [("Msl", "msl", &code.msl), ("Hsaco", "hsaco", &code.hsaco), ("Spirv", "spirv", &code.spirv)]
        {
            if let Some(f) = find(program, &format!("__kernel{stub}_{name}")) {
                patch(program, f, &dovy_hir::kernel::placeholder(what, name), text);
            }
        }
    }
    refused
}
