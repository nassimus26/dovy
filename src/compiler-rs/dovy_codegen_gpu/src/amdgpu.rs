// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as a code object for AMD GPUs (ROCm, through HIP): the LLVM IR
//! [`crate::ptx`] writes, moved to `amdgcn-amd-amdhsa`, compiled by LLVM's
//! AMDGPU target and linked by `ld.lld`, once for each architecture of
//! [`ARCHS`]. The IR is the CUDA kernel's but for what names the thread
//! and the block: AMD's work-item and work-group registers, the block's
//! size from the launch's dispatch packet, its barrier with the fences a
//! barrier of shared memory needs, local variables in the private address
//! space, and a value parameter in the kernel's argument segment. So the
//! kernel means on an AMD GPU what it means on CUDA and on the CPU.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

/// The architectures each kernel is compiled for: GCN 5 (MI50), CDNA 1 to
/// 3 (MI100, MI200, MI300) and RDNA 2 and 3. A device takes the first
/// whose code object loads on it.
pub const ARCHS: [&str; 6] = ["gfx906", "gfx908", "gfx90a", "gfx942", "gfx1030", "gfx1100"];

pub(crate) const DATALAYOUT: &str = "e-p:64:64-p1:64:64-p2:32:32-p3:32:32-p4:64:64-p5:32:32-p6:32:32-p7:160:256:256:32-p8:128:128-p9:192:256:256:32-i64:64-v16:16-v24:32-v32:32-v48:64-v96:128-v192:256-v256:256-v512:512-v1024:1024-v2048:2048-n32:64-S32-A5-G1-ni:7:8:9";

/// The NVPTX IR of a kernel (`ptx::llvm_ir`) as IR for `amdgcn-amd-amdhsa`.
pub fn llvm_ir(ptx_ir: &str) -> String {
    let mut out = String::new();
    // The value parameters, read from the argument segment: cast to the
    // generic address space at the entry.
    let mut byref: Vec<String> = Vec::new();
    for line in ptx_ir.lines() {
        if line.starts_with("target datalayout") || line.starts_with("!nvvm") || line.starts_with("!0 = ") {
            continue;
        }
        if line.starts_with("target triple") {
            let _ = writeln!(out, "target datalayout = \"{DATALAYOUT}\"\ntarget triple = \"amdgcn-amd-amdhsa\"");
            continue;
        }
        if line.starts_with("declare") && line.contains("@llvm.nvvm.") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("define void @") {
            let mut l = format!("define amdgpu_kernel void @{rest}");
            while let Some(at) = l.find("ptr byval(") {
                // `ptr byval([8 x i8]) align 8 %p0`
                let tail = &l[at + "ptr byval(".len()..];
                let close = tail.find(')').unwrap_or(0);
                let t = tail[..close].to_string();
                let after = &tail[close + 1..];
                let name_at = after.find('%').unwrap_or(0);
                let name_end = after[name_at..].find([',', ')']).map_or(after.len(), |e| name_at + e);
                let align = after[..name_at].trim().to_string();
                let name = after[name_at..name_end].to_string();
                byref.push(name.clone());
                l = format!("{}ptr addrspace(4) byref({t}) {align} {name}.k{}", &l[..at], &after[name_end..]);
            }
            out.push_str(&l);
            out.push('\n');
            continue;
        }
        if line == "entry:" {
            out.push_str("entry:\n");
            for n in byref.drain(..) {
                let _ = writeln!(out, "  {n} = addrspacecast ptr addrspace(4) {n}.k to ptr");
            }
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(eq) = trimmed.find(" = alloca ")
            && trimmed.starts_with('%')
        {
            let indent = &line[..line.len() - trimmed.len()];
            let name = &trimmed[..eq];
            let rest = &trimmed[eq + " = alloca ".len()..];
            let _ = writeln!(out, "{indent}{name}.a = alloca {rest}, addrspace(5)");
            let _ = writeln!(out, "{indent}{name} = addrspacecast ptr addrspace(5) {name}.a to ptr");
            continue;
        }
        let mut l = line.replace("@llvm.nvvm.barrier0()", "@dovy_amd_barrier()");
        while let Some(at) = l.find("@llvm.nvvm.read.ptx.sreg.") {
            let rest = &l[at + "@llvm.nvvm.read.ptx.sreg.".len()..];
            let end = rest.find('(').unwrap_or(rest.len());
            let (reg, axis) = rest[..end].split_once('.').unwrap_or((&rest[..end], "x"));
            let f = match reg {
                "tid" => format!("@llvm.amdgcn.workitem.id.{axis}"),
                "ctaid" => format!("@llvm.amdgcn.workgroup.id.{axis}"),
                "ntid" => format!("@dovy_amd_ntid_{axis}"),
                _ => format!("@dovy_amd_nctaid_{axis}"),
            };
            l = format!("{}{f}{}", &l[..at], &rest[end..]);
        }
        out.push_str(&l);
        out.push('\n');
    }
    out.push_str(HELPERS);
    out
}

/// The functions MLIR's `rocdl` dialect asks a block's and a grid's size
/// of, AMD's device library's, from [`HELPERS`].
pub(crate) fn sizes() -> String {
    let at = |f: &str, axes: [&str; 3]| {
        let calls: String = (0..3)
            .map(|i| format!("  %v{i} = call i32 @dovy_amd_{f}_{}()\n  %w{i} = zext i32 %v{i} to i64\n", axes[i]))
            .collect();
        format!(
            "{calls}  %y = icmp eq i32 %axis, 1\n  %z = icmp eq i32 %axis, 2\n  %a = select i1 %y, i64 %w1, i64 %w0\n  %b = select i1 %z, i64 %w2, i64 %a\n  ret i64 %b\n}}\n"
        )
    };
    let axes = ["x", "y", "z"];
    format!(
        "{HELPERS}\ndefine internal i64 @__ockl_get_local_size(i32 %axis) alwaysinline {{\n{}\ndefine internal i64 @__ockl_get_num_groups(i32 %axis) alwaysinline {{\n{}",
        at("ntid", axes),
        at("nctaid", axes)
    )
}

/// What the NVPTX registers become. The dispatch packet (`hsa_kernel_
/// dispatch_packet_t`) holds the block's size as 16-bit numbers at bytes
/// 4, 6 and 8, and the grid's in threads as 32-bit ones at 12, 16, 20.
const HELPERS: &str = r#"
declare i32 @llvm.amdgcn.workitem.id.x()
declare i32 @llvm.amdgcn.workitem.id.y()
declare i32 @llvm.amdgcn.workitem.id.z()
declare i32 @llvm.amdgcn.workgroup.id.x()
declare i32 @llvm.amdgcn.workgroup.id.y()
declare i32 @llvm.amdgcn.workgroup.id.z()
declare ptr addrspace(4) @llvm.amdgcn.dispatch.ptr()
declare void @llvm.amdgcn.s.barrier()

define internal i32 @dovy_amd_ntid_at(i64 %at) alwaysinline {
  %p = call ptr addrspace(4) @llvm.amdgcn.dispatch.ptr()
  %q = getelementptr i8, ptr addrspace(4) %p, i64 %at
  %s = load i16, ptr addrspace(4) %q, align 2
  %v = zext i16 %s to i32
  ret i32 %v
}

define internal i32 @dovy_amd_nctaid_at(i64 %at, i64 %size) alwaysinline {
  %p = call ptr addrspace(4) @llvm.amdgcn.dispatch.ptr()
  %q = getelementptr i8, ptr addrspace(4) %p, i64 %at
  %g = load i32, ptr addrspace(4) %q, align 4
  %n = call i32 @dovy_amd_ntid_at(i64 %size)
  %v = udiv i32 %g, %n
  ret i32 %v
}

define internal i32 @dovy_amd_ntid_x() alwaysinline {
  %v = call i32 @dovy_amd_ntid_at(i64 4)
  ret i32 %v
}
define internal i32 @dovy_amd_ntid_y() alwaysinline {
  %v = call i32 @dovy_amd_ntid_at(i64 6)
  ret i32 %v
}
define internal i32 @dovy_amd_ntid_z() alwaysinline {
  %v = call i32 @dovy_amd_ntid_at(i64 8)
  ret i32 %v
}
define internal i32 @dovy_amd_nctaid_x() alwaysinline {
  %v = call i32 @dovy_amd_nctaid_at(i64 12, i64 4)
  ret i32 %v
}
define internal i32 @dovy_amd_nctaid_y() alwaysinline {
  %v = call i32 @dovy_amd_nctaid_at(i64 16, i64 6)
  ret i32 %v
}
define internal i32 @dovy_amd_nctaid_z() alwaysinline {
  %v = call i32 @dovy_amd_nctaid_at(i64 20, i64 8)
  ret i32 %v
}

define internal void @dovy_amd_barrier() alwaysinline {
  fence syncscope("workgroup") release
  call void @llvm.amdgcn.s.barrier()
  fence syncscope("workgroup") acquire
  ret void
}
"#;

/// `llc` (or `DOVY_LLC`) when it has the AMDGPU target, and `ld.lld`
/// (or `DOVY_LLD`).
fn tools() -> Option<(PathBuf, PathBuf)> {
    let llc = std::env::var_os("DOVY_LLC").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("llc"));
    let has = Command::new(&llc)
        .arg("--version")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("amdgcn"));
    if !has {
        return None;
    }
    let lld = std::env::var_os("DOVY_LLD").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("ld.lld"));
    if Command::new(&lld).arg("--version").output().is_err() {
        return None;
    }
    Some((llc, lld))
}

/// The kernel's code object for each architecture of [`ARCHS`], or `None`
/// when no LLVM here has the AMDGPU target. `Err` when LLVM refused the
/// IR, which is a bug of this crate.
pub fn compile(ir: &str, name: &str) -> Result<Option<Vec<(&'static str, Vec<u8>)>>, String> {
    let Some((llc, lld)) = tools() else { return Ok(None) };
    let dir = crate::ptx::fresh_dir("amdgpu", name)?;
    let input = dir.join("kernel.ll");
    std::fs::write(&input, ir).map_err(|e| format!("cannot write {}: {e}", input.display()))?;
    // Each architecture on its own thread: LLVM takes a while on the large
    // kernels the mathematical functions make.
    let made: Vec<Result<(&'static str, Vec<u8>), String>> = std::thread::scope(|scope| {
        let jobs: Vec<_> = ARCHS
            .iter()
            .map(|&arch| {
                let (llc, lld, dir, input) = (&llc, &lld, &dir, &input);
                scope.spawn(move || -> Result<(&'static str, Vec<u8>), String> {
                    let object = dir.join(format!("{arch}.o"));
                    let code = dir.join(format!("{arch}.hsaco"));
                    let optimized = dir.join(format!("{arch}.opt.ll"));
                    let ready = crate::ptx::optimize(input, &optimized, "amdgcn-amd-amdhsa", arch);
                    let generate = |input: &std::path::Path| {
                        Command::new(llc)
                            .args([
                                "-mtriple=amdgcn-amd-amdhsa",
                                &format!("-mcpu={arch}"),
                                "-O3",
                                "-filetype=obj",
                                "-o",
                            ])
                            .arg(&object)
                            .arg(input)
                            .output()
                            .map_err(|e| format!("cannot run {}: {e}", llc.display()))
                    };
                    let mut run = generate(if ready { &optimized } else { input })?;
                    if ready && !run.status.success() {
                        // An `opt` of another version than `llc`.
                        run = generate(input)?;
                    }
                    if !run.status.success() {
                        return Err(format!(
                            "{} refused kernel `{name}` for {arch}:\n{}",
                            llc.display(),
                            String::from_utf8_lossy(&run.stderr)
                        ));
                    }
                    let link = Command::new(lld)
                        .arg("-shared")
                        .arg(&object)
                        .arg("-o")
                        .arg(&code)
                        .output()
                        .map_err(|e| format!("cannot run {}: {e}", lld.display()))?;
                    if !link.status.success() {
                        return Err(format!(
                            "{} refused kernel `{name}` for {arch}:\n{}",
                            lld.display(),
                            String::from_utf8_lossy(&link.stderr)
                        ));
                    }
                    let bytes = std::fs::read(&code).map_err(|e| format!("cannot read {}: {e}", code.display()))?;
                    Ok((arch, bytes))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("an LLVM thread panicked".into()))).collect()
    });
    let result: Result<Vec<_>, String> = made.into_iter().collect();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(Some)
}

/// The code objects as the program embeds them: `arch:base64` for each,
/// separated by `;`, which `gpu.Rocm` tries in turn.
pub fn embedded(objects: &[(&str, Vec<u8>)]) -> String {
    objects.iter().map(|(a, b)| format!("{a}:{}", base64(b))).collect::<Vec<_>>().join(";")
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n =
            (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_the_standard_alphabet_with_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[0xff, 0xfe, 0x00, 0x01]), "//4AAQ==");
    }

    #[test]
    fn the_registers_become_amds() {
        let ir = "target datalayout = \"x\"\ntarget triple = \"nvptx64-nvidia-cuda\"\ndefine void @\"k\"(ptr byval([8 x i8]) align 8 %p0, i64 %threads, ptr %failed) {\nentry:\n  %l0 = alloca i64\n  %v1 = call i32 @llvm.nvvm.read.ptx.sreg.ntid.y()\n  call void @llvm.nvvm.barrier0()\n}\ndeclare void @llvm.nvvm.barrier0()\n!nvvm.annotations = !{!0}\n!0 = !{ptr @\"k\", !\"kernel\", i32 1}\n";
        let out = llvm_ir(ir);
        assert!(out.contains("target triple = \"amdgcn-amd-amdhsa\""), "{out}");
        assert!(out.contains("define amdgpu_kernel void @\"k\"(ptr addrspace(4) byref([8 x i8]) align 8 %p0.k, i64 %threads, ptr %failed) {"), "{out}");
        assert!(out.contains("entry:\n  %p0 = addrspacecast ptr addrspace(4) %p0.k to ptr\n"), "{out}");
        assert!(
            out.contains("%l0.a = alloca i64, addrspace(5)\n  %l0 = addrspacecast ptr addrspace(5) %l0.a to ptr"),
            "{out}"
        );
        assert!(out.contains("call i32 @dovy_amd_ntid_y()"), "{out}");
        assert!(out.contains("call void @dovy_amd_barrier()"), "{out}");
        assert!(!out.contains("nvvm"), "{out}");
    }
}
