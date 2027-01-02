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
        if triple.contains("windows") && !triple.contains("msvc") {
            cmd.arg(format!("-Wl,--stack,{MAIN_STACK}"));
        }
        if triple.contains("msvc") {
            cmd.arg(format!("-Wl,/STACK:{MAIN_STACK},/SUBSYSTEM:CONSOLE"));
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
        // The prelude's float functions (`x.exp()`, 14.4) call the C math
        // library, separate from libc on Linux.
        if triple.contains("linux") && !libs.iter().any(|l| l == "-lm") {
            cmd.arg("-lm");
        }
        // On a musl host (Alpine), a program is static, as the
        // `linux-*-musl` targets are from any other host: it then runs on
        // any Linux and in an empty container image.
        if triple.ends_with("linux-musl") {
            cmd.arg("-static");
        }
    }
    let shown = format!("{cmd:?}");
    let mut result = cmd.output().map_err(|e| missing_linker(triple, &e.to_string()))?;
    if let Some(signal) = crashed(&result)
        && !crate::targets::cross()
        && !triple.contains("apple")
    {
        // The system's linker died, not refused: GNU ld 2.42 has been
        // seen to crash on large aarch64 programs. LLVM's lld links them,
        // when it is installed; otherwise the same linker is tried again.
        match lld() {
            Some(lld) => {
                eprintln!("warning: the linker crashed (signal {signal}); linking again with {}", lld.display());
                // `-fuse-ld=lld` looks for `ld.lld` on PATH, in GCC as in clang.
                let dir = lld.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
                let path = std::env::var_os("PATH").unwrap_or_default();
                let path =
                    std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(&path))).unwrap_or(path);
                cmd.arg("-fuse-ld=lld").env("PATH", path);
            }
            None => eprintln!("warning: the linker crashed (signal {signal}); linking again"),
        }
        result = cmd.output().map_err(|e| missing_linker(triple, &e.to_string()))?;
    }
    // Windows refuses to write an executable that is open, and a virus
    // scanner opens the one that the last build wrote: it is soon done. A
    // program that still runs is refused after the wait.
    let mut left = HELD_TRIES;
    while left > 0 && triple.contains("windows") && held(&result, output) {
        left -= 1;
        std::thread::sleep(HELD_WAIT);
        result = cmd.output().map_err(|e| missing_linker(triple, &e.to_string()))?;
    }
    if !result.status.success() {
        return Err(format!(
            "linking failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(())
}

/// How often a link, or a write, is tried again while another program holds
/// the file, and the wait before each.
const HELD_TRIES: u32 = 25;
const HELD_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

/// Whether Microsoft's linker failed to open `output` or a file it writes
/// beside it (`.map`, `.pdb`), in a directory that is there. Not whether the
/// file is: the linker deletes the old one first, and Windows says there is
/// none while a program still has it open.
fn held(out: &std::process::Output, output: &Path) -> bool {
    let stem = output.with_extension("");
    let written = |l: &str| l.contains("LNK1104") || l.contains("LNK1201");
    !out.status.success()
        && output.parent().is_some_and(|d| d.as_os_str().is_empty() || d.is_dir())
        && String::from_utf8_lossy(&out.stdout).lines().any(|l| written(l) && l.contains(&*stem.to_string_lossy()))
}

/// `write`, which replaces the file `path`, tried again for some seconds
/// while Windows refuses it because another program, such as a virus
/// scanner, has the old one open. A deleted file that is still open refuses
/// a new one of its name as if access were denied, and is not seen.
pub fn replacing<T>(path: &Path, mut write: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    let mut left = if cfg!(windows) { HELD_TRIES } else { 0 };
    loop {
        let result = write();
        let held = match result.as_ref().err().and_then(std::io::Error::raw_os_error) {
            Some(SHARING_VIOLATION) => true,
            Some(ACCESS_DENIED) => !path.exists(),
            _ => false,
        };
        if left == 0 || !held {
            return result;
        }
        left -= 1;
        std::thread::sleep(HELD_WAIT);
    }
}

/// The signal that ended the linker, when one did: the program run, or
/// the `ld` that GCC's driver ran (`collect2: fatal error: ld terminated
/// with signal 11`, the driver itself exiting with 1).
fn crashed(out: &std::process::Output) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = out.status.signal() {
            return Some(s);
        }
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let (_, rest) = err.split_once("terminated with signal ")?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// LLVM's `ld.lld`: on PATH, or beside the clang that builds release
/// code (`/usr/lib/llvm-18/bin` for `/usr/bin/clang-18`).
fn lld() -> Option<std::path::PathBuf> {
    if let Some(l) = crate::toolchain::tool("ld.lld") {
        return Some(l);
    }
    // A versioned `ld.lld-18` is not what `-fuse-ld=lld` finds; clang
    // knows the unversioned one in LLVM's own directory.
    let clang = dovy_codegen_llvm::find_clang().ok()?;
    let out = Command::new(clang).arg("-print-prog-name=ld.lld").output().ok()?;
    let p = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    (p.is_absolute() && p.is_file()).then_some(p)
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
        replacing(output, || std::fs::copy(objects[0], output))
            .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
        let list: String = objects[1..].iter().map(|o| format!("{}\n", o.display())).collect();
        let parts = parts_file(output);
        return replacing(&parts, || std::fs::write(&parts, &list))
            .map_err(|e| format!("cannot write {}: {e}", parts.display()));
    }
    let mut cmd = if crate::targets::ios(crate::targets::current()) {
        // Mach-O, which `ld.lld` does not read: Xcode's own linker.
        let mut c = crate::toolchain::current()?.linker();
        c.arg("-nostdlib");
        c
    } else if crate::targets::cross() {
        // `lld` itself: it reads objects of every architecture. Android's
        // NDK brings its own, beside its clang, and it is on no `PATH`.
        let lld = match crate::toolchain::tool("ld.lld") {
            Some(l) => l,
            None => crate::toolchain::current()?.llvm("ld.lld")?,
        };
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

/// The stack of the first thread, and of the threads the runtime starts,
/// on Windows: 8 MiB as on Linux and macOS, not Windows' 1 MiB, so that
/// a program recurses as deep on every system.
const MAIN_STACK: u32 = 8 * 1024 * 1024;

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
    // The map names the program's symbols for the size report, since
    // the program itself keeps none (chapter 23.7).
    let mut map = std::ffi::OsString::from("/MAP:");
    map.push(output.with_extension("map"));
    // `/DEBUG` gathers the objects' CodeView into a PDB beside the program.
    cmd.arg("/NOLOGO")
        .arg(map)
        .arg(format!("/STACK:{MAIN_STACK}"))
        .arg("/SUBSYSTEM:CONSOLE")
        .arg("/DEBUG")
        .arg("/INCREMENTAL:NO")
        .arg("/OPT:REF")
        .arg("/Brepro")
        .arg(out)
        .arg(object)
        .arg(runtime)
        .args([
            "kernel32.lib",
            "ws2_32.lib",
            "advapi32.lib",
            "bcrypt.lib",
            "winmm.lib",
            "msvcrt.lib",
            "ucrt.lib",
            "vcruntime.lib",
            // `printf` and the rest of stdio as functions, for C headers
            // read without the CRT's inline definitions.
            "legacy_stdio_definitions.lib",
        ]);
    Ok(cmd)
}
