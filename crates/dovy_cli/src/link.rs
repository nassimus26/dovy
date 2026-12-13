// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Linking the program's object file with the runtime into one executable.
//!
//! A build for the machine the tool runs on uses the platform's own
//! linker: the C compiler driver on macOS and Linux, and the MSVC linker
//! on Windows. A build for another target links with LLVM's `lld` through
//! `clang`, against the target's sysroot (chapter 23.4, [`crate::toolchain`]).

use std::path::Path;
use std::process::Command;

/// `libs` are `-L` and `-l` flags for C libraries (chapter 12.11). With
/// `recording`, the program is instrumented for profile-guided
/// optimization and links LLVM's profile runtime, which writes the
/// profile when the program exits: `clang` is the linker then, since it
/// knows where that runtime is.
pub fn link(
    object: &Path,
    extra: &[&Path],
    runtime: &Path,
    output: &Path,
    triple: &str,
    libs: &[String],
    recording: bool,
) -> Result<(), String> {
    let mut cmd = if recording {
        if cfg!(windows) {
            return Err("`--pgo record` is not supported on Windows yet".into());
        }
        let linker = match std::env::var_os("DOVY_LINKER") {
            Some(l) => std::path::PathBuf::from(l),
            None => dovy_codegen_llvm::find_clang().map_err(|e| e.to_string())?,
        };
        let mut cmd = Command::new(linker);
        cmd.arg("-fprofile-generate").arg(object).arg(runtime).arg("-o").arg(output);
        cmd
    } else if crate::targets::cross() {
        let tc = crate::toolchain::current()?;
        let mut cmd = tc.linker();
        cmd.arg(object).arg(runtime).arg("-o").arg(output);
        if !triple.contains("apple") && !triple.contains("windows") {
            cmd.arg("-Wl,--gc-sections");
        }
        cmd.args(libs).args(tc.system_libs());
        cmd
    } else {
        linker_command(object, runtime, output, triple)?
    };
    cmd.args(others(object));
    cmd.args(extra);
    if !crate::targets::cross() {
        add_libs(&mut cmd, libs);
    }
    let shown = format!("{cmd:?}");
    let result = cmd.output().map_err(|e| missing_linker(triple, &e.to_string()))?;
    if !result.status.success() {
        return Err(format!(
            "linking failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn add_libs(cmd: &mut Command, libs: &[String]) {
    cmd.args(libs);
}

/// MSVC's linker spells `-L dir` and `-l name` as `/LIBPATH:dir` and
/// `name.lib`.
#[cfg(windows)]
fn add_libs(cmd: &mut Command, libs: &[String]) {
    for l in libs {
        if let Some(dir) = l.strip_prefix("-L") {
            cmd.arg(format!("/LIBPATH:{dir}"));
        } else if let Some(name) = l.strip_prefix("-l") {
            cmd.arg(format!("{name}.lib"));
        } else {
            cmd.arg(l);
        }
    }
}

fn missing_linker(triple: &str, why: &str) -> String {
    let install = if triple.contains("apple") {
        "install the Xcode command line tools: `xcode-select --install`"
    } else if triple.contains("windows") {
        "install Visual Studio Build Tools with the \"Desktop development with C++\" workload"
    } else {
        "install a C toolchain, for example `build-essential` or `gcc`"
    };
    format!("no linker found ({why}); {install}, or set DOVY_LINKER")
}

/// Where a Windows build in parts lists its other objects. COFF has no
/// relocatable link (`link.exe` and `lld-link` have none, and a MinGW
/// `ld -r` leaves a reference to its own runtime in the result), so the
/// first part stands for the program and the linker is given the rest by
/// name.
fn parts_file(object: &Path) -> std::path::PathBuf {
    object.with_extension("parts")
}

/// The other objects of `object`, when it was built in parts for Windows.
pub fn others(object: &Path) -> Vec<std::path::PathBuf> {
    match std::fs::read_to_string(parts_file(object)) {
        Ok(text) => text.lines().filter(|l| !l.is_empty()).map(std::path::PathBuf::from).collect(),
        Err(_) => Vec::new(),
    }
}

/// `object` is the whole program: a list of parts left by an earlier
/// build is removed.
pub fn whole(object: &Path) {
    let _ = std::fs::remove_file(parts_file(object));
}

/// Combine object files into one relocatable object (`cc -r`), for the
/// two halves of a mixed build and the parts of a release build.
pub fn combine(objects: &[&Path], output: &Path) -> Result<(), String> {
    // `DOVY_LINK_PARTS` asks for the list on any system, which is how the
    // tests of the other systems cover it.
    if crate::targets::current().contains("windows") || std::env::var_os("DOVY_LINK_PARTS").is_some() {
        std::fs::copy(objects[0], output).map_err(|e| format!("cannot write {}: {e}", output.display()))?;
        let list: String = objects[1..].iter().map(|o| format!("{}\n", o.display())).collect();
        return std::fs::write(parts_file(output), list)
            .map_err(|e| format!("cannot write {}: {e}", parts_file(output).display()));
    }
    let mut cmd = if crate::targets::cross() {
        // `lld` itself: it reads objects of every architecture.
        let lld = crate::toolchain::tool("ld.lld").ok_or("combining the objects of a mixed build needs `ld.lld`")?;
        Command::new(lld)
    } else {
        let mut c = Command::new(std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".to_string()));
        c.arg("-nostdlib");
        c
    };
    let linker = format!("{:?}", cmd.get_program());
    let out =
        cmd.arg("-r").args(objects).arg("-o").arg(output).output().map_err(|e| format!("cannot run {linker}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "combining the objects of a mixed build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn linker_command(object: &Path, runtime: &Path, output: &Path, triple: &str) -> Result<Command, String> {
    let linker = std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".to_string());
    let mut cmd = Command::new(linker);
    cmd.arg(object).arg(runtime).arg("-o").arg(output);
    if triple.contains("apple") {
        cmd.arg("-Wl,-dead_strip");
    } else {
        cmd.arg("-Wl,--gc-sections");
    }
    Ok(cmd)
}

#[cfg(windows)]
fn linker_command(object: &Path, runtime: &Path, output: &Path, triple: &str) -> Result<Command, String> {
    let mut cmd = match std::env::var_os("DOVY_LINKER") {
        Some(linker) => Command::new(linker),
        None => cc::windows_registry::find_tool(triple, "link.exe")
            .ok_or_else(|| missing_linker(triple, "link.exe was not found"))?
            .to_command(),
    };
    let mut out = std::ffi::OsString::from("/OUT:");
    out.push(output);
    // `/DEBUG` gathers the objects' CodeView into a PDB beside the program.
    cmd.arg("/NOLOGO")
        .arg("/SUBSYSTEM:CONSOLE")
        .arg("/DEBUG")
        .arg("/INCREMENTAL:NO")
        .arg("/OPT:REF")
        .arg(out)
        .arg(object)
        .arg(runtime)
        .args(["kernel32.lib", "ws2_32.lib", "advapi32.lib", "bcrypt.lib", "msvcrt.lib", "ucrt.lib", "vcruntime.lib"]);
    Ok(cmd)
}
