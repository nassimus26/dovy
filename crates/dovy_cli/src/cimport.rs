// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import c "header.h" as name` (chapter 15.2): clang reads the header,
//! and its functions, enum constants, simple macros and the structs they
//! point to are written as an ordinary Dovy package of bindings, which the
//! import binds. The bindings are kept in `target/<profile>/c/` and made
//! again only when the header or a file it includes changes.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::manifest::{CDep, CSource};
use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// Changing how bindings are written makes every cached one stale.
const GENERATOR: &str = concat!("dovy-cimport 8 ", env!("CARGO_PKG_VERSION"));

/// What the C libraries of a project add to the compiler and the linker.
#[derive(Debug, Clone, Default)]
pub struct CLibs {
    /// `-I` and `-D` flags for clang.
    pub cflags: Vec<String>,
    /// `-L` and `-l` flags for the linker.
    pub link: Vec<String>,
    /// Libraries that pkg-config did not find, with their header: what to
    /// say when clang or the linker cannot find them.
    pub unverified: Vec<(Option<String>, String)>,
}

impl CLibs {
    /// Why the header, or with `None` any library, may be missing.
    pub fn hints(&self, header: Option<&str>) -> String {
        self.unverified
            .iter()
            .filter(|(h, _)| header.is_none() || h.as_deref() == header)
            .map(|(_, why)| format!("\nhelp: {why}"))
            .collect()
    }
}

/// Find the installed libraries of `[c-dependencies]`: through pkg-config
/// when it knows them, otherwise by their name. Libraries that `dovy`
/// builds itself are `cbuild`'s.
pub fn system_libs(deps: &[CDep]) -> Result<CLibs, String> {
    let mut out = CLibs::default();
    for d in deps {
        let CSource::System(lib) = &d.source else { continue };
        match pkg_config(lib, d.version.as_deref()) {
            PkgConfig::Found { cflags, libs } => {
                out.cflags.extend(cflags);
                out.link.extend(libs);
            }
            PkgConfig::TooOld(found) => {
                return Err(format!(
                    "C dependency `{}`: `{lib}` {found} is installed, but `{}` is required{}",
                    d.key,
                    d.version.as_deref().unwrap_or(""),
                    install_hint(d)
                ));
            }
            PkgConfig::Missing if crate::targets::msvc(crate::targets::current()) && windows_sdk(lib).is_some() => {
                // Windows ships it in its SDK, under its own name.
                out.link.push(format!("-l{}", windows_sdk(lib).unwrap_or(lib)));
            }
            PkgConfig::Missing => {
                // Not in pkg-config: a library the linker finds by name,
                // with Homebrew's prefix when it has one.
                if let Some(prefix) = brew_prefix(d) {
                    out.cflags.push(format!("-I{}", prefix.join("include").display()));
                    out.link.push(format!("-L{}", prefix.join("lib").display()));
                }
                out.link.push(format!("-l{}", lib.strip_prefix("lib").unwrap_or(lib)));
                out.unverified.push((
                    d.header.clone(),
                    format!("the C library `{lib}` of `{}` may not be installed{}", d.key, install_hint(d)),
                ));
            }
        }
    }
    Ok(out)
}

/// The name under which the Windows SDK ships a system library that
/// Windows itself carries: SQLite, as `winsqlite3`, since Windows 10. Its
/// functions have the same names and, on 64-bit Windows, the same calling
/// convention.
fn windows_sdk(lib: &str) -> Option<&'static str> {
    match lib.strip_prefix("lib").unwrap_or(lib) {
        "sqlite3" => Some("winsqlite3"),
        _ => None,
    }
}

/// How to install a missing library on this machine, from `install`.
pub fn install_hint(d: &CDep) -> String {
    let managers: &[&str] = if cfg!(target_os = "macos") {
        &["brew", "port"]
    } else if cfg!(windows) {
        &["winget", "choco", "scoop"]
    } else {
        &["apt", "dnf", "pacman", "zypper", "apk"]
    };
    for m in managers {
        let Some((_, pkg)) = d.install.iter().find(|(k, _)| k == m) else { continue };
        if !cfg!(target_os = "macos") && !cfg!(windows) && !on_path(m) {
            continue;
        }
        let cmd = match *m {
            "brew" => format!("brew install {pkg}"),
            "port" => format!("sudo port install {pkg}"),
            "apt" => format!("sudo apt install {pkg}"),
            "dnf" => format!("sudo dnf install {pkg}"),
            "pacman" => format!("sudo pacman -S {pkg}"),
            "zypper" => format!("sudo zypper install {pkg}"),
            "apk" => format!("sudo apk add {pkg}"),
            "winget" => format!("winget install {pkg}"),
            "choco" => format!("choco install {pkg}"),
            _ => format!("scoop install {pkg}"),
        };
        return format!("; install it with `{cmd}`");
    }
    String::new()
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

enum PkgConfig {
    Found { cflags: Vec<String>, libs: Vec<String> },
    TooOld(String),
    Missing,
}

fn pkg_config(lib: &str, version: Option<&str>) -> PkgConfig {
    let env = crate::toolchain::current().map(|t| t.pkg_config_env()).unwrap_or_default();
    let run = |args: &[&str]| Command::new("pkg-config").args(args).envs(env.iter().cloned()).output().ok();
    let Some(exists) = run(&["--exists", lib]) else { return PkgConfig::Missing };
    if !exists.status.success() {
        return PkgConfig::Missing;
    }
    if let Some(req) = version {
        let req = req.trim();
        let (flag, v) = match req.strip_prefix(">=").or_else(|| req.strip_prefix('^')) {
            Some(v) => ("--atleast-version", v),
            None => match req.strip_prefix('=') {
                Some(v) => ("--exact-version", v),
                None => ("--atleast-version", req),
            },
        };
        let ok = run(&[&format!("{flag}={}", v.trim()), lib]).is_some_and(|o| o.status.success());
        if !ok {
            let found = run(&["--modversion", lib])
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            return PkgConfig::TooOld(found);
        }
    }
    let words = |flag: &str| -> Vec<String> {
        run(&[flag, lib])
            .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().map(str::to_string).collect())
            .unwrap_or_default()
    };
    PkgConfig::Found { cflags: words("--cflags"), libs: words("--libs") }
}

fn brew_prefix(d: &CDep) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let formula = d.install.iter().find(|(k, _)| k == "brew").map(|(_, v)| v.as_str())?;
    let out = Command::new("brew").args(["--prefix", formula]).output().ok()?;
    let prefix = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    (out.status.success() && prefix.is_dir()).then_some(prefix)
}

/// Read every header the unit's files import with `import c`, and add its
/// bindings to the unit as a package of each project that imports it.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // (project, header) in the order first imported, with the file that
    // imports it first.
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("import") {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            let scope = unit.file_scope.get(i).copied();
            if imp.lang == "c" && !wanted.iter().any(|(s, h, _)| *s == scope && *h == imp.target) {
                wanted.push((scope, imp.target, i));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let dir = unit.out_dir.join("c");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut made: HashMap<String, (PathBuf, String)> = HashMap::new();
    for (scope, header, first) in wanted {
        let package =
            ForeignImport { lang: "c".into(), target: header.clone(), alias: None, target_range: Default::default() }
                .package();
        if !made.contains_key(&header) {
            // A cross build reads the target's headers, as the target's
            // compiler sees them.
            let toolchain = crate::toolchain::current()?;
            let mut flags = toolchain.target_flags();
            if crate::targets::wasm(crate::targets::current()) {
                // C's library is linked, whatever the header needs of it.
                toolchain
                    .wasi_link()
                    .map_err(|e| format!("{}: `import c \"{header}\"`: {e}", unit.files[first].display))?;
                unit.c_libs.link.push("-lc".into());
            }
            flags.extend(unit.c_libs.cflags.iter().cloned());
            if let Some(root) = &unit.root {
                flags.push(format!("-I{}", root.display()));
            }
            if let Some(parent) = unit.files[first].path.parent() {
                flags.push(format!("-I{}", parent.display()));
            }
            let (text, shims) = bindings(&dir, &package, &header, &flags).map_err(|e| {
                format!(
                    "{}: `import c \"{header}\"`: {e}{}",
                    unit.files[first].display,
                    unit.c_libs.hints(Some(&header))
                )
            })?;
            if let Some(o) = shims {
                unit.c_libs.link.push(o.display().to_string());
            }
            made.insert(header.clone(), (dir.join(format!("{package}.dovy")), text));
        }
        let (path, text) = made[&header].clone();
        let full = match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        };
        unit.files.push(File {
            display: format!("<c \"{header}\">"),
            path,
            text,
            package: full,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(s);
        }
    }
    let target = crate::targets::current();
    if target.contains("linux") && !unit.c_libs.link.iter().any(|l| l == "-lm") {
        // The C math library is separate from libc on Linux.
        unit.c_libs.link.push("-lm".into());
    }
    Ok(())
}

pub fn clang() -> String {
    if let Ok(c) = std::env::var("DOVY_CLANG") {
        return c;
    }
    if crate::targets::cross()
        && let Some(c) = crate::toolchain::tool("clang")
    {
        return c.display().to_string();
    }
    "clang".into()
}

pub fn no_clang(e: &std::io::Error) -> String {
    format!(
        "`import c` reads C headers with clang, which could not be run ({e}); install it: `xcode-select --install` on macOS, `sudo apt install clang` on Debian and Ubuntu, or from llvm.org"
    )
}

/// The bindings of `header`, from the cache in `dir` when nothing they
/// were made from has changed.
/// The bindings of a header, with the object of their shims when they
/// have any.
fn bindings(dir: &Path, package: &str, header: &str, flags: &[String]) -> Result<(String, Option<PathBuf>), String> {
    let out = dir.join(format!("{package}.dovy"));
    let shim_obj = dir.join(format!("{package}.shims.o"));
    let shim_of = |text: &str| text.contains("through a shim.").then(|| shim_obj.clone());
    let stamp = dir.join(format!("{package}.stamp"));
    let key = format!("{GENERATOR}\n{}\n{}\n{header}\n", clang(), flags.join(" "));
    if let (Ok(text), Ok(s)) = (std::fs::read_to_string(&out), std::fs::read_to_string(&stamp))
        && let Some(deps) = s.strip_prefix(&key)
        && deps.lines().all(|l| l.split_once('\t').is_some_and(|(t, p)| mtime(Path::new(p)) == t))
        && shim_of(&text).is_none_or(|o| o.exists())
    {
        let obj = shim_of(&text);
        return Ok((text, obj));
    }
    let source = dir.join(format!("{package}.c"));
    let depfile = dir.join(format!("{package}.d"));
    std::fs::write(&source, format!("#include \"{header}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", source.display()))?;
    // The system the bindings are for, whatever system builds them.
    let windows = crate::targets::current().contains("windows");
    let base = |cmd: &mut Command| {
        cmd.args(["-x", "c"]).args(flags).arg(&source);
        // The Universal CRT defines `printf` and the rest of its stdio
        // family as variadic inline functions, which no shim can forward;
        // without them inline it declares them, and
        // `legacy_stdio_definitions.lib` (linked with every program) has them.
        if windows {
            cmd.arg("-D_NO_CRT_STDIO_INLINE");
        }
    };
    let mut ast = Command::new(clang());
    ast.args(["-fsyntax-only", "-Xclang", "-ast-dump=json", "-MD", "-MF"]).arg(&depfile);
    base(&mut ast);
    let ast = ast.output().map_err(|e| no_clang(&e))?;
    if !ast.status.success() {
        return Err(format!("clang could not read the header:\n{}", String::from_utf8_lossy(&ast.stderr).trim_end()));
    }
    let mut macros = Command::new(clang());
    macros.args(["-E", "-dD"]);
    base(&mut macros);
    let macros = macros.output().map_err(|e| no_clang(&e))?;
    let tree: serde_json::Value = serde_json::from_slice(&ast.stdout)
        .map_err(|e| format!("clang's description of the header could not be read: {e}"))?;
    let (text, shims) = generate(header, package, &tree, &String::from_utf8_lossy(&macros.stdout));
    if !shims.is_empty() {
        let c = dir.join(format!("{package}.shims.c"));
        std::fs::write(&c, shims).map_err(|e| format!("cannot write {}: {e}", c.display()))?;
        let mut cc = Command::new(clang());
        cc.args(["-c", "-O2", "-w", "-x", "c"]).args(flags).arg(&c).arg("-o").arg(&shim_obj);
        if windows {
            cc.arg("-D_NO_CRT_STDIO_INLINE");
        }
        // Windows code is position-independent without it, and clang
        // refuses it for MSVC targets.
        if !windows {
            cc.arg("-fPIC");
        }
        let done = cc.output().map_err(|e| no_clang(&e))?;
        if !done.status.success() {
            return Err(format!(
                "clang could not compile the shims of the header's inline functions:\n{}",
                String::from_utf8_lossy(&done.stderr).trim_end()
            ));
        }
    }
    std::fs::write(&out, &text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    let mut s = key;
    for p in read_depfile(&depfile) {
        let _ = writeln!(s, "{}\t{}", mtime(&p), p.display());
    }
    let _ = std::fs::write(&stamp, s);
    let obj = shim_of(&text);
    Ok((text, obj))
}

pub(crate) fn mtime(p: &Path) -> String {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(|| "missing".into(), |d| d.as_nanos().to_string())
}

/// The files of a Make rule that clang wrote with `-MD`.
pub(crate) fn read_depfile(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let body = joined.split_once(": ").map_or("", |(_, b)| b);
    let mut out = Vec::new();
    let mut word = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&' ') => {
                word.push(' ');
                chars.next();
            }
            c if c.is_whitespace() => {
                if !word.is_empty() {
                    out.push(PathBuf::from(std::mem::take(&mut word)));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(PathBuf::from(word));
    }
    out
}

/// What a C type is, once its typedefs are followed.
#[derive(Debug, Clone, PartialEq)]
enum Base {
    Void,
    Char,
    /// A number or `Bool`: the Dovy type's name.
    Num(&'static str),
    /// A struct or union: a `@Layout(C)` value when its fields cross, or
    /// an opaque value used through pointers.
    Record(String),
    /// A C enum bound as a `@Layout(C)` enum.
    Enum(String),
}

/// One `*`: whether C says it is never null.
type Level = bool;

#[derive(Debug, Clone, PartialEq)]
struct CType {
    base: Base,
    /// `const` on the pointed-to type.
    konst: bool,
    /// Pointer levels, innermost first.
    ptrs: Vec<Level>,
}

/// Whether a type is a result or a parameter: both may be null unless C
/// says otherwise, which matters only for the result.
#[derive(Clone, Copy, PartialEq)]
enum Pos {
    Param,
    Result {
        nonnull: bool,
    },
    /// A field of a struct.
    Field,
}

struct Gen<'a> {
    typedefs: HashMap<&'a str, &'a str>,
    /// The name each struct's opaque value gets: a typedef's name when
    /// there is one, preferring one without a leading `_`.
    records: HashMap<String, String>,
    /// Opaque values to declare, in order.
    opaque: Vec<String>,
    /// The fields of each struct C defines, by its Dovy name: none when
    /// its layout is its own (packed, aligned, bit fields, arrays).
    fields: HashMap<String, Option<Vec<(String, String)>>>,
    /// Whether each struct is a `@Layout(C)` value: `None` while its
    /// fields are being read.
    bound: HashMap<String, Option<bool>>,
    /// The `@Layout(C)` values to declare, in order.
    structs: Vec<String>,
    /// What each C enum is, by its tag: the Dovy enum's name when it is
    /// bound as one, else the integer type that holds it.
    enums: HashMap<String, Base>,
    names: HashSet<String>,
    skipped: Vec<String>,
    /// The package's name, which prefixes the symbols of its shims.
    package: String,
    /// C functions that call the header's inline functions, which have
    /// no symbol of their own: compiled and linked with the program.
    shims: Vec<String>,
}

fn builtin(words: &str) -> Option<Base> {
    Some(match words {
        "void" => Base::Void,
        "char" => Base::Char,
        "signed char" => Base::Num("c.SChar"),
        "unsigned char" => Base::Num("c.UChar"),
        "short" | "short int" | "signed short" | "signed short int" => Base::Num("c.Short"),
        "unsigned short" | "unsigned short int" => Base::Num("c.UShort"),
        "int" | "signed" | "signed int" => Base::Num("c.Int"),
        "unsigned" | "unsigned int" => Base::Num("c.UInt"),
        "long" | "long int" | "signed long" | "signed long int" => Base::Num("c.Long"),
        "unsigned long" | "unsigned long int" => Base::Num("c.ULong"),
        "long long" | "long long int" | "signed long long" | "signed long long int" => Base::Num("c.LongLong"),
        "unsigned long long" | "unsigned long long int" => Base::Num("c.ULongLong"),
        "float" => Base::Num("c.Float"),
        "double" => Base::Num("c.Double"),
        "_Bool" | "bool" => Base::Num("c.Bool"),
        "size_t" | "__size_t" => Base::Num("c.Size"),
        "ssize_t" | "__signed_size_t" => Base::Num("c.SSize"),
        "intptr_t" => Base::Num("c.IntPtr"),
        "uintptr_t" => Base::Num("c.UIntPtr"),
        "ptrdiff_t" | "__ptrdiff_t" => Base::Num("c.PtrDiff"),
        "int8_t" => Base::Num("i8"),
        "int16_t" => Base::Num("i16"),
        "int32_t" => Base::Num("i32"),
        "int64_t" => Base::Num("i64"),
        "uint8_t" => Base::Num("u8"),
        "uint16_t" => Base::Num("u16"),
        "uint32_t" => Base::Num("u32"),
        "uint64_t" => Base::Num("u64"),
        _ => return None,
    })
}

/// Split a type as clang writes it, `const char *const _Nonnull`, into its
/// base words, whether the base is `const`, and its pointer levels.
fn split(ty: &str) -> Option<(String, bool, Vec<Level>)> {
    if ty.contains(['(', '[', '<', ':']) || ty.contains("__attribute__") {
        return None;
    }
    let spaced = ty.replace('*', " * ");
    let mut words = Vec::new();
    let mut konst = false;
    let mut ptrs: Vec<Level> = Vec::new();
    for w in spaced.split_whitespace() {
        match w {
            "*" => ptrs.push(false),
            "_Nonnull" => {
                if let Some(last) = ptrs.last_mut() {
                    *last = true;
                }
            }
            "const" if ptrs.is_empty() => konst = true,
            "const" | "volatile" | "restrict" | "__restrict" | "__restrict__" | "_Nullable" | "_Null_unspecified"
            | "__unaligned" => {}
            w if ptrs.is_empty() => words.push(w),
            // A word after a `*` that is not a qualifier.
            _ => return None,
        }
    }
    Some((words.join(" "), konst, ptrs))
}

impl<'a> Gen<'a> {
    /// Follow typedefs to what a C type is.
    fn resolve(&self, ty: &str, depth: usize) -> Option<CType> {
        let (words, konst, ptrs) = split(ty)?;
        if let Some(b) = builtin(&words) {
            return Some(CType { base: b, konst, ptrs });
        }
        if let Some(tag) = words.strip_prefix("struct ").or_else(|| words.strip_prefix("union ")) {
            let name = self.records.get(tag).cloned().unwrap_or_else(|| tag.to_string());
            return Some(CType { base: Base::Record(name), konst, ptrs });
        }
        if let Some(tag) = words.strip_prefix("enum ") {
            let base = self.enums.get(tag).cloned().unwrap_or(Base::Num("c.Int"));
            return Some(CType { base, konst, ptrs });
        }
        let under = self.typedefs.get(words.as_str())?;
        if depth > 32 {
            return None;
        }
        let mut t = self.resolve(under, depth + 1)?;
        t.konst |= konst;
        t.ptrs.extend(ptrs);
        Some(t)
    }

    /// A function pointer, `int (*)(const void *, const void *)`, maybe
    /// behind typedefs: its result, its parameters and whether C says it is
    /// never null.
    fn fn_ptr(&self, ty: &str) -> Option<(String, Vec<String>, bool)> {
        let mut t = ty.trim();
        for _ in 0..32 {
            if let Some(under) = self.typedefs.get(t) {
                t = under.trim();
            } else {
                break;
            }
        }
        // The C calling convention, which Windows' headers spell out, is
        // the one `@Convention(C)` means.
        let plain = t.replace(" __attribute__((cdecl))", "").replace("__attribute__((cdecl)) ", "");
        let t = plain.trim();
        let (ret, rest) = t.split_once("(*")?;
        let (quals, params) = rest.split_once(")(")?;
        let params = params.strip_suffix(')')?;
        if quals.contains(['*', '(', '[']) {
            return None;
        }
        let nonnull = quals.contains("_Nonnull");
        let mut list = Vec::new();
        let mut depth = 0;
        let mut start = 0;
        for (i, ch) in params.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    list.push(params[start..i].trim().to_string());
                    start = i + 1;
                }
                _ => {}
            }
        }
        list.push(params[start..].trim().to_string());
        if list == ["void"] || list == [""] {
            list.clear();
        }
        Some((ret.trim().to_string(), list, nonnull))
    }

    /// `@Convention(C) (A) -> R` for a function pointer C passes or takes.
    fn callback_type(&mut self, ty: &str, depth: usize) -> Result<Option<String>, String> {
        let Some((ret, params, nonnull)) = self.fn_ptr(ty) else { return Ok(None) };
        if depth > 0 || params.iter().any(|p| p == "...") {
            return Err("a function pointer that is variadic or nested".into());
        }
        let mut shown = Vec::new();
        for p in &params {
            shown.push(self.dovy_at(p, Pos::Param, depth + 1)?);
        }
        let ret = self.dovy_at(&ret, Pos::Result { nonnull: false }, depth + 1)?;
        let f = format!("@Convention(C) ({}) -> {ret}", shown.join(", "));
        Ok(Some(if nonnull { f } else { format!("({f})?") }))
    }

    /// The Dovy type of a C type at `pos`, or why it does not cross.
    fn dovy(&mut self, ty: &str, pos: Pos) -> Result<String, String> {
        self.dovy_at(ty, pos, 0)
    }

    fn dovy_at(&mut self, ty: &str, pos: Pos, depth: usize) -> Result<String, String> {
        if let Some(f) = self.callback_type(ty, depth)? {
            return Ok(f);
        }
        let t = self.resolve(ty, 0).ok_or_else(|| self.unbound(ty))?;
        let Some((&outer, inner)) = t.ptrs.split_last() else {
            return match t.base {
                Base::Void if matches!(pos, Pos::Result { .. }) => Ok("Unit".into()),
                Base::Void => Err("a `void` parameter or field".into()),
                Base::Char => Ok("c.Char".into()),
                Base::Num(n) => Ok(n.into()),
                Base::Record(r) if self.record(&r) == Some(true) => Ok(r),
                Base::Enum(e) => Ok(e),
                Base::Record(r) => Err(format!("the struct `{r}` by value")),
            };
        };
        let nonnull = outer || matches!(pos, Pos::Result { nonnull: true });
        let q = if nonnull { "" } else { "?" };
        if inner.is_empty() && t.base == Base::Char && t.konst {
            return Ok(format!("c.Str{q}"));
        }
        Ok(format!("Ptr<{}>{q}", self.pointee(&t.base, t.konst, inner)))
    }

    /// Why a type does not cross: a function pointer, maybe behind
    /// typedefs, or the type itself.
    fn unbound(&self, ty: &str) -> String {
        let mut t = ty;
        for _ in 0..32 {
            if t.contains("(*") {
                return "a function pointer".into();
            }
            match split(t).and_then(|(words, _, _)| self.typedefs.get(words.as_str()).copied()) {
                Some(under) => t = under,
                None => break,
            }
        }
        format!("`{}`", ty.trim())
    }

    /// What a pointer points to, with `levels` more pointers in between.
    fn pointee(&mut self, base: &Base, konst: bool, levels: &[Level]) -> String {
        if let Some((&outer, inner)) = levels.split_last() {
            let q = if outer { "" } else { "?" };
            if inner.is_empty() && *base == Base::Char && konst {
                return format!("c.Str{q}");
            }
            return format!("Ptr<{}>{q}", self.pointee(base, konst, inner));
        }
        match base {
            Base::Void => "Unit".into(),
            Base::Char => "c.Char".into(),
            Base::Num(n) => (*n).into(),
            Base::Enum(e) => e.clone(),
            Base::Record(r) => {
                if self.record(r) == Some(false) && !self.opaque.contains(r) {
                    self.opaque.push(r.clone());
                }
                r.clone()
            }
        }
    }

    /// Whether the struct `r` is bound as a `@Layout(C)` value, which its
    /// fields decide; `None` while they are read, as for `struct node
    /// { struct node *next; }`.
    fn record(&mut self, r: &str) -> Option<bool> {
        if let Some(b) = self.bound.get(r) {
            return *b;
        }
        let Some(Some(fields)) = self.fields.get(r).cloned() else {
            self.bound.insert(r.to_string(), Some(false));
            return Some(false);
        };
        self.bound.insert(r.to_string(), None);
        let mut shown = Vec::new();
        for (name, ty) in &fields {
            match self.dovy(ty, Pos::Field) {
                Ok(t) => shown.push(format!("pub {name}: {t}")),
                Err(_) => {
                    self.bound.insert(r.to_string(), Some(false));
                    return Some(false);
                }
            }
        }
        self.bound.insert(r.to_string(), Some(true));
        self.structs.push(format!("/// The C struct `{r}`.\n@Layout(C)\npub value {r}({})", shown.join(", ")));
        Some(true)
    }
}

/// The fields of a struct's declaration, or none when its layout is not
/// plain C's: a union, packed, aligned, bit fields, arrays.
fn record_fields(d: &serde_json::Value) -> Option<Vec<(String, String)>> {
    if d.get("tagUsed").and_then(|t| t.as_str()) != Some("struct") {
        return None;
    }
    let empty = Vec::new();
    let mut fields = Vec::new();
    for f in d.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty) {
        match f.get("kind").and_then(|k| k.as_str()) {
            Some("FieldDecl") => {
                let name = f.get("name").and_then(|n| n.as_str())?;
                let ty = qual_type(f)?;
                if !is_name(name) || f.get("isBitfield").and_then(|b| b.as_bool()) == Some(true) || ty.contains('[') {
                    return None;
                }
                fields.push((name.to_string(), ty.to_string()));
            }
            Some(k) if k.ends_with("Attr") => return None,
            // A nested declaration, such as a struct defined inside.
            _ => return None,
        }
    }
    Some(fields)
}

/// Whether `s` is a C identifier.
fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_name(s: &str) -> bool {
    is_ident(s)
        && dovy_syntax::SyntaxKind::from_keyword(s).is_none()
        && !s.starts_with("__")
        && !matches!(s, "print" | "require" | "fail" | "f32" | "f64")
        && !s.strip_prefix(['i', 'u']).is_some_and(|n| ["8", "16", "32", "64", "128"].contains(&n))
}

fn qual_type(node: &serde_json::Value) -> Option<&str> {
    node.get("type")?.get("qualType")?.as_str()
}

/// Write the bindings of a header from clang's AST and its `-E -dD`
/// output, with the C source of the shims they call.
fn generate(header: &str, package: &str, tree: &serde_json::Value, macros: &str) -> (String, String) {
    let empty = Vec::new();
    let decls = tree.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty);
    let mut g = Gen {
        typedefs: HashMap::new(),
        records: HashMap::new(),
        opaque: Vec::new(),
        fields: HashMap::new(),
        bound: HashMap::new(),
        structs: Vec::new(),
        enums: HashMap::new(),
        names: HashSet::new(),
        skipped: Vec::new(),
        package: package.to_string(),
        shims: Vec::new(),
    };
    for d in decls {
        if d.get("kind").and_then(|k| k.as_str()) != Some("TypedefDecl") {
            continue;
        }
        let (Some(name), Some(ty)) = (d.get("name").and_then(|n| n.as_str()), qual_type(d)) else { continue };
        g.typedefs.entry(name).or_insert(ty);
        if let Some(tag) = ty.strip_prefix("struct ").or_else(|| ty.strip_prefix("union "))
            && is_ident(tag)
            && is_name(name)
        {
            let better = g.records.get(tag).is_none_or(|old| old.starts_with('_') && !name.starts_with('_'));
            if better {
                g.records.insert(tag.to_string(), name.to_string());
            }
        }
    }

    // Each struct's fields, by the name its value gets. A struct without
    // a tag takes the name of the typedef that follows it.
    for (i, d) in decls.iter().enumerate() {
        if d.get("kind").and_then(|k| k.as_str()) != Some("RecordDecl")
            || d.get("completeDefinition").and_then(|b| b.as_bool()) != Some(true)
        {
            continue;
        }
        let tag = match d.get("name").and_then(|n| n.as_str()) {
            Some(t) => t.to_string(),
            None => match decls.get(i + 1).and_then(qual_type).and_then(|t| t.strip_prefix("struct ")) {
                Some(t) if decls[i + 1].get("kind").and_then(|k| k.as_str()) == Some("TypedefDecl") => t.to_string(),
                _ => continue,
            },
        };
        let name = g.records.get(&tag).cloned().unwrap_or(tag);
        g.fields.insert(name, record_fields(d));
    }

    // Each enum with a name, from its tag or the typedef that follows it,
    // is a `@Layout(C)` enum when its values make one.
    for (i, d) in decls.iter().enumerate() {
        if d.get("kind").and_then(|k| k.as_str()) != Some("EnumDecl") {
            continue;
        }
        let typedef = decls
            .get(i + 1)
            .filter(|t| t.get("kind").and_then(|k| k.as_str()) == Some("TypedefDecl"))
            .and_then(|t| Some((t.get("name")?.as_str()?, qual_type(t)?.strip_prefix("enum ")?)));
        let (tag, name) = match d.get("name").and_then(|n| n.as_str()) {
            Some(t) => match typedef {
                Some((name, of)) if of == t && is_name(name) && !name.starts_with('_') => (t, name),
                _ => (t, t),
            },
            None => match typedef {
                Some((name, of)) => (of, name),
                None => continue,
            },
        };
        let Some((ty, variants)) = enum_values(d) else { continue };
        let free =
            !g.fields.contains_key(name) && !g.typedefs.contains_key(name) || typedef.is_some_and(|(n, _)| n == name);
        let base = if is_name(name) && free && distinct(&variants) && g.names.insert(name.to_string()) {
            let mut seen = HashSet::new();
            let body: Vec<String> =
                variants.iter().filter(|(_, v)| seen.insert(*v)).map(|(n, v)| format!("    {n} = {v}")).collect();
            g.structs.push(format!(
                "/// The C enum `{tag}`.\n@Layout(C)\npub enum {name}: {ty} {{\n{}\n}}",
                body.join("\n")
            ));
            Base::Enum(name.to_string())
        } else {
            Base::Num(ty)
        };
        g.enums.insert(tag.to_string(), base);
    }

    let mut consts = String::new();
    let mut funcs = String::new();
    for d in decls {
        match d.get("kind").and_then(|k| k.as_str()) {
            Some("EnumDecl") => enum_consts(&mut g, d, &mut consts),
            Some("FunctionDecl") => function(&mut g, d, &mut funcs),
            _ => {}
        }
    }
    let macro_consts = macro_consts(&mut g, macros);

    let mut out = format!(
        "// The bindings of the C header \"{header}\", written by `dovy` with clang\n// (chapter 15.2). They are made again when the header changes.\n"
    );
    for st in &g.structs {
        out.push('\n');
        out.push_str(st);
        out.push('\n');
    }
    if !g.opaque.is_empty() {
        out.push('\n');
        for r in &g.opaque {
            let _ = writeln!(out, "/// The C struct `{r}`, used through `Ptr<{r}>`.\npub(read) value {r}()");
        }
    }
    for part in [&consts, &macro_consts, &funcs] {
        if !part.is_empty() {
            out.push('\n');
            out.push_str(part);
        }
    }
    if !g.skipped.is_empty() {
        out.push_str("\n// Not bound yet:\n");
        for s in &g.skipped {
            let _ = writeln!(out, "// - {s}");
        }
    }
    let shims = if g.shims.is_empty() {
        String::new()
    } else {
        format!(
            "// Shims for the inline functions of \"{header}\", written by `dovy`.\n#include \"{header}\"\n\n{}",
            g.shims.join("\n")
        )
    };
    (out, shims)
}

fn claim(g: &mut Gen<'_>, name: &str) -> bool {
    is_name(name)
        && !g.opaque.iter().any(|o| o == name)
        && !g.bound.contains_key(name)
        && g.names.insert(name.to_string())
}

/// An enum's integer type and its constants' values, in order.
fn enum_values(d: &serde_json::Value) -> Option<(&'static str, Vec<(String, i128)>)> {
    let empty = Vec::new();
    let mut next: i128 = 0;
    let mut out = Vec::new();
    for c in d.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty) {
        if c.get("kind").and_then(|k| k.as_str()) != Some("EnumConstantDecl") {
            continue;
        }
        let explicit = c
            .get("inner")
            .and_then(|i| i.as_array())
            .and_then(|i| i.first())
            .and_then(|e| e.get("value"))
            .and_then(|v| v.as_str())
            .and_then(|v| v.parse::<i128>().ok());
        let value = explicit.unwrap_or(next);
        next = value + 1;
        out.push((c.get("name")?.as_str()?.to_string(), value));
    }
    if out.is_empty() {
        return None;
    }
    let ty = match d.get("fixedUnderlyingType").and_then(|t| t.get("qualType")).and_then(|t| t.as_str()) {
        Some(t) => match builtin(t)? {
            Base::Num(n) if n != "c.Bool" && !n.starts_with("c.Float") && n != "c.Double" => n,
            Base::Char => "c.Char",
            _ => return None,
        },
        // C's rule: `int` when every value fits, else `unsigned int`.
        None if out.iter().all(|(_, v)| fits("c.Int", *v)) => "c.Int",
        None if out.iter().all(|(_, v)| fits("c.UInt", *v)) => "c.UInt",
        // Beyond both, gcc and clang widen to 64 bits; MSVC does not.
        None if crate::targets::current().contains("windows") => return None,
        None => "c.LongLong",
    };
    out.iter().all(|(_, v)| fits(ty, *v)).then_some((ty, out))
}

/// Whether an enum's constants can be a Dovy enum's variants: names that
/// are Dovy names and not the members every enum has. A constant that
/// repeats an earlier value is left to its `const`.
fn distinct(variants: &[(String, i128)]) -> bool {
    let mut names = HashSet::new();
    variants.iter().all(|(n, _)| {
        is_name(n) && !matches!(n.as_str(), "name" | "parse" | "all" | "raw" | "fromRaw") && names.insert(n.as_str())
    })
}

fn enum_consts(g: &mut Gen<'_>, d: &serde_json::Value, out: &mut String) {
    let empty = Vec::new();
    let mut next: i128 = 0;
    for c in d.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty) {
        if c.get("kind").and_then(|k| k.as_str()) != Some("EnumConstantDecl") {
            continue;
        }
        let explicit = c
            .get("inner")
            .and_then(|i| i.as_array())
            .and_then(|i| i.first())
            .and_then(|e| e.get("value"))
            .and_then(|v| v.as_str())
            .and_then(|v| v.parse::<i128>().ok());
        let value = explicit.unwrap_or(next);
        next = value + 1;
        let Some(name) = c.get("name").and_then(|n| n.as_str()) else { continue };
        let ty = qual_type(c).and_then(builtin).and_then(|b| match b {
            Base::Num(n) => Some(n),
            _ => None,
        });
        let ty = ty.unwrap_or("c.Int");
        if fits(ty, value) && claim(g, name) {
            let _ = writeln!(out, "pub const {name}: {ty} = {value}");
        }
    }
}

/// Whether `value` is in range of the integer type `ty`.
fn fits(ty: &str, value: i128) -> bool {
    let (lo, hi): (i128, i128) = match ty {
        "c.SChar" | "i8" => (i8::MIN.into(), i8::MAX.into()),
        "c.UChar" | "u8" => (0, u8::MAX.into()),
        "c.Short" | "i16" => (i16::MIN.into(), i16::MAX.into()),
        "c.UShort" | "u16" => (0, u16::MAX.into()),
        "c.Int" | "i32" => (i32::MIN.into(), i32::MAX.into()),
        "c.UInt" | "u32" => (0, u32::MAX.into()),
        "c.Long" if crate::targets::current().contains("windows") => (i32::MIN.into(), i32::MAX.into()),
        "c.ULong" if crate::targets::current().contains("windows") => (0, u32::MAX.into()),
        "c.ULong" | "c.ULongLong" | "c.Size" | "u64" => (0, u64::MAX.into()),
        _ => (i64::MIN.into(), i64::MAX.into()),
    };
    (lo..=hi).contains(&value)
}

fn function(g: &mut Gen<'_>, d: &serde_json::Value, out: &mut String) {
    let Some(name) = d.get("name").and_then(|n| n.as_str()) else { return };
    if d.get("isImplicit").and_then(|b| b.as_bool()) == Some(true) || !is_name(name) || g.names.contains(name) {
        return;
    }
    let empty = Vec::new();
    let inner = d.get("inner").and_then(|i| i.as_array()).unwrap_or(&empty);
    let kind = |n: &serde_json::Value| n.get("kind").and_then(|k| k.as_str()).map(str::to_string);
    // Defined in the header, or `static`: an inline function, which may
    // have no symbol. A shim compiled with the program calls it.
    let inline = d.get("storageClass").and_then(|s| s.as_str()) == Some("static")
        || inner.iter().any(|n| kind(n).as_deref() == Some("CompoundStmt"));
    let Some(fn_ty) = qual_type(d) else { return };
    let ret_ty = fn_ty.split_once('(').map_or("", |(r, _)| r).trim();
    let nonnull = inner.iter().any(|n| kind(n).as_deref() == Some("ReturnsNonNullAttr"));
    let mut params = Vec::new();
    let mut c_params = Vec::new();
    let mut used = HashSet::new();
    for (i, p) in inner.iter().filter(|n| kind(n).as_deref() == Some("ParmVarDecl")).enumerate() {
        let ty = match qual_type(p).map(|t| g.dovy(t, Pos::Param)) {
            Some(Ok(t)) => t,
            Some(Err(why)) => {
                g.skipped.push(format!("`{name}`: {why} as parameter {}", i + 1));
                g.names.insert(name.to_string());
                return;
            }
            None => return,
        };
        // glibc names parameters `__nptr`: the name without the
        // underscores reads better.
        let pname = p
            .get("name")
            .and_then(|n| n.as_str())
            .map(|n| n.trim_start_matches('_'))
            .filter(|n| is_name(n) && !used.contains(*n))
            .map_or_else(|| format!("arg{}", i + 1), str::to_string);
        used.insert(pname.clone());
        c_params.push((qual_type(p).unwrap_or("").to_string(), pname.clone()));
        params.push(format!("{pname}: {ty}"));
    }
    // C's `...` (chapter 15.2).
    if d.get("variadic").and_then(|b| b.as_bool()) == Some(true) {
        let rest = ["args", "rest", "varargs"].into_iter().find(|n| !used.contains(*n)).unwrap_or("more");
        params.push(format!("{rest}: c.Arg..."));
    }
    let ret = match g.dovy(ret_ty, Pos::Result { nonnull }) {
        Ok(t) => t,
        Err(why) => {
            g.skipped.push(format!("`{name}`: {why} as its result"));
            g.names.insert(name.to_string());
            return;
        }
    };
    if inline {
        let variadic = d.get("variadic").and_then(|b| b.as_bool()) == Some(true);
        // A type that needs a declarator around its name (a function
        // pointer, an array) is not written by the shim yet.
        let plain = |t: &str| !t.contains(['(', '[']) && !t.is_empty();
        if variadic || !plain(ret_ty) || !c_params.iter().all(|(t, _)| plain(t)) {
            g.skipped.push(format!("`{name}`: an inline function whose shim needs a C declarator"));
            g.names.insert(name.to_string());
            return;
        }
        if !claim(g, name) {
            return;
        }
        let symbol = format!("dovy_{}_{name}", g.package.trim_start_matches('_'));
        let args: Vec<&str> = c_params.iter().map(|(_, n)| n.as_str()).collect();
        let decl: Vec<String> = c_params.iter().map(|(t, n)| format!("{t} {n}")).collect();
        let decl = if decl.is_empty() { "void".to_string() } else { decl.join(", ") };
        let call = format!("{name}({})", args.join(", "));
        let body = if ret_ty == "void" { format!("{call};") } else { format!("return {call};") };
        g.shims.push(format!("{ret_ty} {symbol}({decl}) {{ {body} }}\n"));
        let _ = writeln!(
            out,
            "@Foreign\nunsafe fun {symbol}({}): {ret}\n/// `{name}`, an inline function of the header, called through a shim.\npub unsafe fun {name}({}): {ret} = unsafe {{ {symbol}({}) }}",
            params.join(", "),
            params.join(", "),
            args.join(", ")
        );
        return;
    }
    if !claim(g, name) {
        return;
    }
    let _ = writeln!(out, "@Foreign\npub unsafe fun {name}({}): {ret}", params.join(", "));
}

/// `#define NAME value` with a number or a string as its value.
fn macro_consts(g: &mut Gen<'_>, text: &str) -> String {
    let mut out = String::new();
    let mut builtin_file = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# ") {
            let file = rest.split('"').nth(1).unwrap_or("");
            builtin_file = file.starts_with('<');
            continue;
        }
        let Some(def) = line.strip_prefix("#define ") else { continue };
        if builtin_file {
            continue;
        }
        let (name, value) = def.split_once(' ').unwrap_or((def, ""));
        let (name, params) = match name.split_once('(') {
            Some((n, _)) => (n, true),
            None => (name, false),
        };
        if name.starts_with('_') || g.names.contains(name) || !is_name(name) {
            continue;
        }
        let lit = if params { None } else { literal(value) };
        let Some((ty, lit)) = lit else {
            // An include guard or a flag defined empty says nothing.
            if !value.trim().is_empty() {
                let why = if params { "a macro with parameters" } else { "a macro that is not a plain constant" };
                g.skipped.push(format!("`{name}`: {why}"));
                g.names.insert(name.to_string());
            }
            continue;
        };
        if claim(g, name) {
            let _ = writeln!(out, "pub const {name}: {ty} = {lit}");
        }
    }
    out
}

/// A C constant expression that is a plain literal: its Dovy type and text.
fn literal(value: &str) -> Option<(&'static str, String)> {
    let mut v = value.trim();
    while let Some(inner) = v.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        v = inner.trim();
    }
    if v.is_empty() {
        return None;
    }
    if let Some(s) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return string(s).map(|s| ("String", s));
    }
    let (neg, digits) = match v.strip_prefix('-') {
        Some(d) => (true, d.trim()),
        None => (false, v),
    };
    let lower = digits.to_ascii_lowercase();
    let body = lower.trim_end_matches(['u', 'l']);
    let suffix = &lower[body.len()..];
    let parsed = if let Some(h) = body.strip_prefix("0x") {
        u128::from_str_radix(h, 16).ok()
    } else if let Some(b) = body.strip_prefix("0b") {
        u128::from_str_radix(b, 2).ok()
    } else if body.len() > 1 && body.starts_with('0') && body.bytes().all(|c| c.is_ascii_digit()) {
        u128::from_str_radix(&body[1..], 8).ok()
    } else if body.bytes().all(|c| c.is_ascii_digit()) {
        body.parse().ok()
    } else {
        None
    };
    if let Some(n) = parsed {
        let n = i128::try_from(n).ok()?;
        let n = if neg { -n } else { n };
        let unsigned = suffix.contains('u');
        let ty = if unsigned && !suffix.contains('l') && fits("c.UInt", n) {
            "c.UInt"
        } else if unsigned {
            "c.ULongLong"
        } else if !suffix.contains('l') && fits("c.Int", n) {
            "c.Int"
        } else {
            "c.LongLong"
        };
        return fits(ty, n).then(|| (ty, n.to_string()));
    }
    let float = lower.trim_end_matches(['f', 'l']);
    if float.contains(['.', 'e']) && !float.starts_with("0x") {
        let f: f64 = float.parse().ok()?;
        if f.is_finite() {
            let text = format!("{f:?}");
            let text = if text.contains(['.', 'e']) { text } else { format!("{text}.0") };
            return Some(("f64", if neg { format!("-{text}") } else { text }));
        }
    }
    None
}

/// A C string literal's body as a Dovy literal, when its escapes are
/// simple.
fn string(body: &str) -> Option<String> {
    let mut out = String::from("\"");
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push_str("\\n"),
                't' => out.push_str("\\t"),
                'r' => out.push_str("\\r"),
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\'' => out.push('\''),
                _ => return None,
            },
            '"' => return None,
            '$' => out.push_str("\\$"),
            c if c.is_control() => return None,
            c => out.push(c),
        }
    }
    out.push('"');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_split_into_base_and_pointers() {
        assert_eq!(split("const char *"), Some(("char".into(), true, vec![false])));
        assert_eq!(split("char *const _Nonnull"), Some(("char".into(), false, vec![true])));
        assert_eq!(split("struct db **"), Some(("struct db".into(), false, vec![false, false])));
        assert_eq!(split("void (*)(int)"), None);
    }

    #[test]
    fn function_pointers_become_c_function_types() {
        let mut g = Gen {
            typedefs: HashMap::from([("cmp_t", "int (*)(const void *, const void *)")]),
            records: HashMap::new(),
            opaque: Vec::new(),
            fields: HashMap::new(),
            bound: HashMap::new(),
            structs: Vec::new(),
            enums: HashMap::new(),
            names: HashSet::new(),
            skipped: Vec::new(),
            package: "__c_test".into(),
            shims: Vec::new(),
        };
        assert_eq!(g.dovy("cmp_t", Pos::Param).unwrap(), "(@Convention(C) (Ptr<Unit>?, Ptr<Unit>?) -> c.Int)?");
        assert_eq!(g.dovy("void (* _Nonnull)(void)", Pos::Param).unwrap(), "@Convention(C) () -> Unit");
        assert!(g.dovy("void (*)(int, ...)", Pos::Param).is_err());
        // As Windows' `stdlib.h` declares `qsort`'s comparison.
        assert_eq!(
            g.dovy("int (*)(const void *, const void *) __attribute__((cdecl))", Pos::Param).unwrap(),
            g.dovy("int (*)(const void *, const void *)", Pos::Param).unwrap()
        );
        assert!(g.dovy("void (*)(void (*)(int))", Pos::Param).is_err());
    }

    #[test]
    fn literals_become_constants() {
        assert_eq!(literal("42"), Some(("c.Int", "42".into())));
        assert_eq!(literal("(-1)"), Some(("c.Int", "-1".into())));
        assert_eq!(literal("0xFFu"), Some(("c.UInt", "255".into())));
        assert_eq!(literal("0x7fffffffffffffffL"), Some(("c.LongLong", "9223372036854775807".into())));
        assert_eq!(literal("010"), Some(("c.Int", "8".into())));
        assert_eq!(literal("3.5f"), Some(("f64", "3.5".into())));
        assert_eq!(literal("1e3"), Some(("f64", "1000.0".into())));
        assert_eq!(literal("\"a\\n$b\""), Some(("String", "\"a\\n\\$b\"".into())));
        assert_eq!(literal("((void*)0)"), None);
        assert_eq!(literal("FOO"), None);
    }

    #[test]
    fn depfiles_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.d");
        std::fs::write(&p, "x.o: /a/x.c /usr/include/a\\ b.h \\\n  /usr/include/c.h\n").unwrap();
        let files = read_depfile(&p);
        assert_eq!(
            files,
            vec![PathBuf::from("/a/x.c"), PathBuf::from("/usr/include/a b.h"), PathBuf::from("/usr/include/c.h")]
        );
    }
}

#[cfg(test)]
mod struct_tests {
    use super::*;

    /// Structs with plain C fields become `@Layout(C)` values; packed ones,
    /// unions and structs with arrays stay opaque.
    #[test]
    fn structs_become_layout_c_values() {
        let tree = serde_json::json!({ "inner": [
            { "kind": "RecordDecl", "tagUsed": "struct", "completeDefinition": true, "inner": [
                { "kind": "FieldDecl", "name": "a", "type": { "qualType": "int" } },
                { "kind": "FieldDecl", "name": "next", "type": { "qualType": "P8 *" } } ] },
            { "kind": "TypedefDecl", "name": "P8", "type": { "qualType": "struct P8" } },
            { "kind": "RecordDecl", "name": "packed_s", "tagUsed": "struct", "completeDefinition": true, "inner": [
                { "kind": "PackedAttr" },
                { "kind": "FieldDecl", "name": "c", "type": { "qualType": "char" } } ] },
            { "kind": "RecordDecl", "name": "arr", "tagUsed": "struct", "completeDefinition": true, "inner": [
                { "kind": "FieldDecl", "name": "v", "type": { "qualType": "int[4]" } } ] },
            { "kind": "FunctionDecl", "name": "mk", "type": { "qualType": "P8 (int)" }, "inner": [
                { "kind": "ParmVarDecl", "name": "a", "type": { "qualType": "int" } } ] },
            { "kind": "FunctionDecl", "name": "pk", "type": { "qualType": "struct packed_s (struct arr *)" }, "inner": [
                { "kind": "ParmVarDecl", "name": "p", "type": { "qualType": "struct arr *" } } ] },
        ]});
        let (out, _) = generate("s.h", "__c_test", &tree, "");
        assert!(out.contains("@Layout(C)\npub value P8(pub a: c.Int, pub next: Ptr<P8>?)"), "{out}");
        assert!(out.contains("pub unsafe fun mk(a: c.Int): P8"), "{out}");
        assert!(out.contains("`pk`: the struct `packed_s` by value as its result"), "{out}");
        assert!(out.contains("pub(read) value arr()"), "{out}");
    }
}

#[cfg(test)]
mod enum_tests {
    use super::*;

    /// Named C enums become `@Layout(C)` enums backed by their integer
    /// type; their constants stay as `const`s too.
    #[test]
    fn enums_become_layout_c_enums() {
        let value = |v: &str| serde_json::json!([{ "kind": "ConstantExpr", "value": v }]);
        let tree = serde_json::json!({ "inner": [
            { "kind": "EnumDecl", "inner": [
                { "kind": "EnumConstantDecl", "name": "RED", "type": { "qualType": "int" } },
                { "kind": "EnumConstantDecl", "name": "GREEN", "type": { "qualType": "int" }, "inner": value("5") },
                { "kind": "EnumConstantDecl", "name": "BLUE", "type": { "qualType": "int" } } ] },
            { "kind": "TypedefDecl", "name": "color", "type": { "qualType": "enum color" } },
            { "kind": "EnumDecl", "name": "small", "fixedUnderlyingType": { "qualType": "unsigned char" }, "inner": [
                { "kind": "EnumConstantDecl", "name": "S1", "type": { "qualType": "unsigned char" } },
                { "kind": "EnumConstantDecl", "name": "S_FIRST", "type": { "qualType": "unsigned char" }, "inner": value("0") } ] },
            { "kind": "EnumDecl", "name": "wide", "inner": [
                { "kind": "EnumConstantDecl", "name": "W1", "type": { "qualType": "long long" }, "inner": value("-1") },
                { "kind": "EnumConstantDecl", "name": "W2", "type": { "qualType": "long long" }, "inner": value("3000000000") } ] },
            { "kind": "FunctionDecl", "name": "pick", "type": { "qualType": "color (enum small, enum wide, color *)" }, "inner": [
                { "kind": "ParmVarDecl", "name": "s", "type": { "qualType": "enum small" } },
                { "kind": "ParmVarDecl", "name": "w", "type": { "qualType": "enum wide" } },
                { "kind": "ParmVarDecl", "name": "out", "type": { "qualType": "color *" } } ] },
        ]});
        let (out, _) = generate("e.h", "__c_test", &tree, "");
        assert!(
            out.contains("@Layout(C)\npub enum color: c.Int {\n    RED = 0\n    GREEN = 5\n    BLUE = 6\n}"),
            "{out}"
        );
        assert!(out.contains("pub enum small: c.UChar {\n    S1 = 0\n}"), "{out}");
        if crate::targets::current().contains("windows") {
            // MSVC keeps an enum `int` past its range, so `wide` stays
            // constants and its parameter an `int`.
            assert!(!out.contains("pub enum wide"), "{out}");
            assert!(out.contains("pub unsafe fun pick(s: small, w: c.Int, out: Ptr<color>?): color"), "{out}");
        } else {
            assert!(out.contains("pub enum wide: c.LongLong {\n    W1 = -1\n    W2 = 3000000000\n}"), "{out}");
            assert!(out.contains("pub unsafe fun pick(s: small, w: wide, out: Ptr<color>?): color"), "{out}");
        }
        assert!(out.contains("pub const GREEN: c.Int = 5"), "{out}");
    }
}

#[cfg(test)]
mod variadic_tests {
    use super::*;

    /// C's `...` becomes `args: c.Arg...`.
    #[test]
    fn variadic_functions_take_c_args() {
        let tree = serde_json::json!({ "inner": [
            { "kind": "FunctionDecl", "name": "printf", "variadic": true, "type": { "qualType": "int (const char *, ...)" }, "inner": [
                { "kind": "ParmVarDecl", "name": "__format", "type": { "qualType": "const char *" } } ] },
            { "kind": "FunctionDecl", "name": "pick", "variadic": true, "type": { "qualType": "int (int, ...)" }, "inner": [
                { "kind": "ParmVarDecl", "name": "args", "type": { "qualType": "int" } } ] },
        ]});
        let (out, _) = generate("v.h", "__c_test", &tree, "");
        assert!(out.contains("pub unsafe fun printf(format: c.Str?, args: c.Arg...): c.Int"), "{out}");
        assert!(out.contains("pub unsafe fun pick(args: c.Int, rest: c.Arg...): c.Int"), "{out}");
    }
}
