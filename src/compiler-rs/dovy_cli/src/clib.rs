// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C libraries, `[lib] type = "c"` (chapter 15.2): the project's object
//! and the runtime, as a static archive and a shared library that export
//! only the `@Export` functions, with a generated C header.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What a C library build writes, archive first. A `hot` one exports all
/// its symbols, for the patches it loads (30.8).
#[allow(clippy::too_many_arguments)]
pub fn build(
    object: &Path,
    runtime: &Path,
    name: &str,
    program: &dovy_mir::Program,
    files: &[crate::project::File],
    out: &Path,
    libs: &[String],
    hot: bool,
) -> Result<Vec<PathBuf>, String> {
    let triple = crate::targets::current();
    let tc = crate::toolchain::current()?;
    let symbols: Vec<&str> =
        program.exports.iter().map(|e| program.functions[e.func.0 as usize].symbol.as_str()).collect();
    if symbols.is_empty() {
        eprintln!("warning: the C library `{name}` exports nothing; mark the functions C calls `@Export`");
    }
    std::fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let mut written = if crate::targets::msvc(triple) {
        if tc.cross {
            return Err("a C library for MSVC targets is built on Windows; from here, build for windows-x64-gnu".into());
        }
        msvc(object, runtime, name, &symbols, out, libs)?
    } else {
        unix(object, runtime, name, &symbols, out, libs, &tc, hot)?
    };
    let header = out.join("include").join(format!("{name}.h"));
    std::fs::create_dir_all(header.parent().unwrap()).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    write(&header, &header_text(name, program, files))?;
    written.push(header);
    Ok(written)
}

/// The archive and shared library with the C compiler driver and `ar`,
/// or LLVM's for another target: `.a` with `.so`, `.dylib`, or for
/// MinGW `.dll` with its import library `lib<name>.dll.a`.
#[allow(clippy::too_many_arguments)]
fn unix(
    object: &Path,
    runtime: &Path,
    name: &str,
    symbols: &[&str],
    out: &Path,
    libs: &[String],
    tc: &crate::toolchain::Toolchain,
    hot: bool,
) -> Result<Vec<PathBuf>, String> {
    let triple = tc.triple.as_str();
    // The static archive: the runtime's members, then the program's object.
    let archive = out.join(format!("lib{name}.a"));
    std::fs::copy(runtime, &archive).map_err(|e| format!("cannot write {}: {e}", archive.display()))?;
    let ar = tc.ar();
    run(
        Command::new(&ar).arg("rs").arg(&archive).arg(object).args(crate::link::others(object)),
        "archiving",
        &ar.display().to_string(),
    )?;

    // The shared library: only the exported symbols are visible.
    let apple = triple.contains("apple");
    let mingw = triple.ends_with("windows-gnu");
    let shared = out.join(if apple {
        format!("lib{name}.dylib")
    } else if mingw {
        format!("{name}.dll")
    } else {
        format!("lib{name}.so")
    });
    let mut cmd = tc.linker();
    let mut extra = Vec::new();
    if apple {
        let list = out.join(format!("{name}.exports"));
        let text: String = symbols.iter().map(|s| format!("_{s}\n")).collect();
        write(&list, &text)?;
        cmd.arg("-dynamiclib")
            .arg(format!("-Wl,-install_name,@rpath/lib{name}.dylib"))
            .arg(format!("-Wl,-exported_symbols_list,{}", list.display()))
            .arg("-Wl,-dead_strip");
    } else if mingw {
        // A module-definition file lists what the DLL exports.
        let def = out.join(format!("{name}.def"));
        let text: String = symbols.iter().map(|s| format!("    {s}\n")).collect();
        write(&def, &format!("LIBRARY {name}.dll\nEXPORTS\n{text}"))?;
        let implib = out.join(format!("lib{name}.dll.a"));
        cmd.arg("-shared").arg(&def).arg(format!("-Wl,--out-implib,{}", implib.display()));
        extra.push(implib);
    } else if hot {
        cmd.arg("-shared").arg(format!("-Wl,-soname,lib{name}.so"));
    } else {
        let list = out.join(format!("{name}.exports"));
        let globals: String = symbols.iter().map(|s| format!(" {s};")).collect();
        write(&list, &format!("{{\n  global:{globals}\n  local: *;\n}};\n"))?;
        cmd.arg("-shared").arg(format!("-Wl,--version-script={}", list.display())).arg("-Wl,--gc-sections");
    }
    cmd.arg(object).args(crate::link::others(object)).arg(runtime).arg("-o").arg(&shared).args(libs);
    if tc.cross {
        cmd.args(tc.system_libs());
    }
    run(&mut cmd, "linking the shared library", "a C compiler such as cc")?;
    let mut written = vec![archive, shared];
    written.extend(extra);
    Ok(written)
}

/// The static library `<name>.lib` with `lib.exe`, and `<name>.dll` with
/// its import library `<name>.dll.lib` with `link.exe`, exporting what a
/// module-definition file lists.
fn msvc(
    object: &Path,
    runtime: &Path,
    name: &str,
    symbols: &[&str],
    out: &Path,
    libs: &[String],
) -> Result<Vec<PathBuf>, String> {
    let triple = crate::targets::current();
    let tool = |exe: &str| -> Result<Command, String> {
        if let Some(l) = std::env::var_os(if exe == "lib.exe" { "DOVY_AR" } else { "DOVY_LINKER" }) {
            return Ok(Command::new(l));
        }
        find_msvc_tool(triple, exe)
    };
    let archive = out.join(format!("{name}.lib"));
    let mut lib = tool("lib.exe")?;
    lib.arg("/NOLOGO")
        .arg(format!("/OUT:{}", archive.display()))
        .arg(runtime)
        .arg(object)
        .args(crate::link::others(object));
    run(&mut lib, "archiving", "lib.exe")?;

    let def = out.join(format!("{name}.def"));
    let text: String = symbols.iter().map(|s| format!("    {s}\n")).collect();
    write(&def, &format!("LIBRARY {name}.dll\nEXPORTS\n{text}"))?;
    let dll = out.join(format!("{name}.dll"));
    let implib = out.join(format!("{name}.dll.lib"));
    let mut link = tool("link.exe")?;
    link.args(["/NOLOGO", "/DLL", "/DEBUG", "/INCREMENTAL:NO", "/OPT:REF"])
        .arg(format!("/DEF:{}", def.display()))
        .arg(format!("/OUT:{}", dll.display()))
        .arg(format!("/IMPLIB:{}", implib.display()))
        .arg(object)
        .args(crate::link::others(object))
        .arg(runtime)
        .args(MSVC_SYSTEM_LIBS);
    for l in libs {
        if let Some(dir) = l.strip_prefix("-L") {
            link.arg(format!("/LIBPATH:{dir}"));
        } else if let Some(n) = l.strip_prefix("-l") {
            link.arg(format!("{n}.lib"));
        } else {
            link.arg(l);
        }
    }
    run(&mut link, "linking the DLL", "link.exe")?;
    Ok(vec![archive, dll, implib])
}

/// What a DLL links besides its own code: the C runtime, and what the
/// Dovy runtime calls in Windows.
pub(crate) const MSVC_SYSTEM_LIBS: &[&str] = &[
    "kernel32.lib",
    "msvcrt.lib",
    "ucrt.lib",
    "vcruntime.lib",
    "legacy_stdio_definitions.lib",
    "ws2_32.lib",
    "userenv.lib",
    "ntdll.lib",
    "bcrypt.lib",
    "advapi32.lib",
    "synchronization.lib",
    "winmm.lib",
];

#[cfg(windows)]
pub(crate) fn find_msvc_tool(triple: &str, exe: &str) -> Result<Command, String> {
    cc::windows_registry::find_tool(triple, exe).map(|t| t.to_command()).ok_or_else(|| {
        format!(
            "{exe} was not found; install Visual Studio Build Tools with the \"Desktop development with C++\" workload"
        )
    })
}

#[cfg(not(windows))]
pub(crate) fn find_msvc_tool(_triple: &str, exe: &str) -> Result<Command, String> {
    Err(format!("{exe} is the MSVC toolchain's, which runs on Windows"))
}

/// The C header of a library: the structs its functions use, then one
/// declaration for each `@Export`. A struct from a header that `import c`
/// read is that header's: it is included rather than declared again.
pub fn header_text(name: &str, program: &dovy_mir::Program, files: &[crate::project::File]) -> String {
    let guard: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    let mut s = format!(
        "/* {name}.h: the C interface of the Dovy library `{name}`, generated by dovy\n * from its `@Export` functions. Do not edit: it is written again at each build. */\n\
         #ifndef DOVY_{guard}_H\n#define DOVY_{guard}_H\n\n#include <stdbool.h>\n#include <stdint.h>\n\n\
         #ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n"
    );
    let mut included = Vec::new();
    for st in &program.c_struct_decls {
        match files.get(st.file as usize).filter(|f| f.generated).and_then(|f| bound_header(&f.text)) {
            Some(h) if !included.contains(&h) => {
                s.push_str(&format!("#include \"{h}\"\n"));
                included.push(h);
            }
            Some(_) => {}
            None if st.values.is_some() => {
                let (int, values) = st.values.as_ref().unwrap();
                let n = &st.name;
                let items: String = values.iter().map(|(v, x)| format!("    {n}_{v} = {x},\n")).collect();
                // C before C23 cannot fix an enum's type, so only an
                // `int32_t` one is a C enum; the others are their integer.
                if int == "int32_t" {
                    s.push_str(&format!("typedef enum {n} {{\n{items}}} {n};\n\n"));
                } else {
                    s.push_str(&format!("typedef {int} {n};\nenum {{\n{items}}};\n\n"));
                }
            }
            None => {
                let fields: String = st.fields.iter().map(|(ty, n)| format!("    {};\n", declare(ty, n))).collect();
                s.push_str(&format!("typedef struct {n} {{\n{fields}}} {n};\n\n", n = st.name));
            }
        }
    }
    if !included.is_empty() {
        s.push('\n');
    }
    for (e, p) in program.exports.iter().zip(&program.prototypes) {
        let symbol = &program.functions[e.func.0 as usize].symbol;
        let params = if p.params.is_empty() {
            "void".to_string()
        } else {
            p.params.iter().map(|(ty, n)| declare(ty, n)).collect::<Vec<_>>().join(", ")
        };
        s.push_str(&format!("{} {symbol}({params});\n", p.ret));
    }
    s.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n#endif\n");
    s
}

/// The header a file of `import c` bindings was written from.
fn bound_header(text: &str) -> Option<String> {
    let rest = text.lines().next()?.strip_prefix("// The bindings of the C header \"")?;
    Some(rest.split_once('"')?.0.to_string())
}

/// `ty name`, with a function pointer's name inside its parentheses.
fn declare(ty: &str, name: &str) -> String {
    match ty.split_once("(*)") {
        Some((a, b)) => format!("{a}(*{name}){b}"),
        None if ty.ends_with('*') => format!("{ty}{name}"),
        None => format!("{ty} {name}"),
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn run(cmd: &mut Command, what: &str, tool: &str) -> Result<(), String> {
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("{what} failed: cannot run {tool} ({e})"))?;
    if !out.status.success() {
        return Err(format!(
            "{what} failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::declare;

    #[test]
    fn declarations_place_the_name() {
        assert_eq!(declare("int64_t", "n"), "int64_t n");
        assert_eq!(declare("const char *", "s"), "const char *s");
        assert_eq!(declare("void (*)(void)", "f"), "void (*f)(void)");
    }
}
