// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The C toolchain of a build (chapter 23.4): what compiles C for the
//! target, links the program and archives a library.
//!
//! A build for the machine the tool runs on uses the platform's own tools,
//! as before: `cc` and `ar`, or the MSVC tools on Windows. A build for any
//! other target uses LLVM's: `clang` for C and as the linker driver, with
//! `lld` as the linker and `llvm-ar`, all three targeting every
//! architecture from one install, and a sysroot holding the target's C
//! library. Toolchain components live in `~/.dovy/toolchains/`: the LLVM
//! tools in `llvm/bin` (used before the ones on `PATH`), and a target's
//! sysroot in `<target>/sysroot`. Where a target has none there, the
//! sysroots that system packages install are used (`/usr/aarch64-linux-gnu`
//! from `gcc-aarch64-linux-gnu`, `/usr/lib/musl` from `musl-tools`,
//! `/usr/x86_64-w64-mingw32` from `mingw-w64`), which `clang` finds by
//! itself.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The tools that build for one target.
#[derive(Debug, Clone)]
pub struct Toolchain {
    pub triple: String,
    /// Built with LLVM's tools for another machine.
    pub cross: bool,
    /// `clang` and its flags for the target, when cross.
    clang: Option<PathBuf>,
    sysroot: Option<PathBuf>,
}

/// Where toolchain components are kept.
pub fn home() -> PathBuf {
    dovy_pkg::resolve::dovy_home().join("toolchains")
}

/// The toolchain of the target this run builds for.
pub fn current() -> Result<Toolchain, String> {
    for_target(crate::targets::current())
}

pub fn for_target(triple: &str) -> Result<Toolchain, String> {
    let cross = triple != crate::targets::host_triple();
    if !cross {
        return Ok(Toolchain { triple: triple.to_string(), cross, clang: None, sysroot: None });
    }
    let name = crate::targets::name_of(triple);
    if crate::targets::wasm(triple) {
        let clang = tool("clang").ok_or_else(|| missing("clang", name))?;
        return Ok(Toolchain { triple: triple.to_string(), cross, clang: Some(clang), sysroot: wasi_libc(triple) });
    }
    if crate::targets::small(triple) {
        let clang = tool("clang").ok_or_else(|| missing("clang", name))?;
        return Ok(Toolchain { triple: triple.to_string(), cross, clang: Some(clang), sysroot: None });
    }
    if crate::targets::ios(triple) {
        return ios_toolchain(triple);
    }
    if crate::targets::android(triple) {
        return android_toolchain(triple);
    }
    let clang = tool("clang").ok_or_else(|| missing("clang", name))?;
    if tool(if crate::targets::msvc(triple) { "lld-link" } else { "ld.lld" }).is_none() && tool("lld").is_none() {
        return Err(missing("lld", name));
    }
    let sysroot = sysroot(triple)?;
    Ok(Toolchain { triple: triple.to_string(), cross, clang: Some(clang), sysroot })
}

/// An LLVM tool: from the toolchain component, else on `PATH`.
pub fn tool(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let bundled = home().join("llvm").join("bin").join(&exe);
    if bundled.is_file() {
        return Some(bundled);
    }
    if name == "clang"
        && let Ok(c) = dovy_codegen_llvm::find_clang()
    {
        return Some(c);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(&exe)).find(|p| p.is_file())
}

/// LLVM's linker for WebAssembly: `wasm-ld`.
pub fn wasm_ld() -> Result<Command, String> {
    small_ld("DOVY_WASM_LD", "wasm-ld", "wasm", "wasm32-web")
}

/// LLVM's linker for microcontrollers: `ld.lld`.
pub fn board_ld() -> Result<Command, String> {
    small_ld("DOVY_BOARD_LD", "ld.lld", "gnu", crate::targets::name_of(crate::targets::current()))
}

/// The linker `name`, which Homebrew keeps out of `PATH` (`lld@22`), or the
/// copy that comes with a Rust toolchain.
fn small_ld(variable: &str, name: &str, flavor: &str, target: &str) -> Result<Command, String> {
    if let Some(l) = std::env::var_os(variable) {
        return Ok(Command::new(l));
    }
    if let Some(l) = tool(name) {
        return Ok(Command::new(l));
    }
    let found = |dir: &str, inside: &str| -> Option<PathBuf> {
        let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("ll"))
            .map(|e| e.path().join(inside))
            .filter(|p| p.is_file())
            .collect();
        all.sort();
        all.pop()
    };
    let inside = format!("bin/{name}");
    for dir in ["/opt/homebrew/opt", "/usr/local/opt", "/usr/lib"] {
        if let Some(l) = found(dir, &inside) {
            return Ok(Command::new(l));
        }
    }
    if let Ok(out) = Command::new("rustc").args(["--print", "target-libdir"]).output()
        && let Some(bin) =
            Path::new(String::from_utf8_lossy(&out.stdout).trim()).parent().map(|p| p.join("bin/rust-lld"))
        && bin.is_file()
    {
        let mut c = Command::new(bin);
        c.args(["-flavor", flavor]);
        return Ok(c);
    }
    Err(missing(name, target))
}

/// iOS and iPadOS: Xcode's clang and the iPhoneOS or iPhoneSimulator SDK,
/// found through `xcrun`. Only on a Mac, as Apple's licence allows.
fn ios_toolchain(triple: &str) -> Result<Toolchain, String> {
    let name = crate::targets::name_of(triple);
    if !cfg!(target_os = "macos") {
        return Err(format!("building for {name} needs Xcode, which only runs on macOS"));
    }
    let sdk = crate::targets::ios_sdk(triple);
    let xcrun = |args: &[&str]| -> Option<String> {
        let out = Command::new("xcrun").args(args).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !s.is_empty()).then_some(s)
    };
    let clang = xcrun(&["--sdk", sdk, "-f", "clang"])
        .ok_or_else(|| format!("building for {name} needs Xcode's clang (`xcode-select --install`, then Xcode)"))?;
    let sysroot = xcrun(&["--sdk", sdk, "--show-sdk-path"])
        .ok_or_else(|| format!("building for {name} needs Xcode's {sdk} SDK; install Xcode and its iOS platform"))?;
    Ok(Toolchain {
        triple: triple.to_string(),
        cross: true,
        clang: Some(PathBuf::from(clang)),
        sysroot: Some(PathBuf::from(sysroot)),
    })
}

/// Android: the NDK's clang (it links with its own lld) and its sysroot,
/// which holds Bionic's headers and the stubs of the system's libraries.
fn android_toolchain(triple: &str) -> Result<Toolchain, String> {
    let name = crate::targets::name_of(triple);
    let ndk = android_ndk().ok_or_else(|| {
        format!(
            "building for {name} needs the Android NDK (r26 or later): install it with Android Studio's SDK Manager \
             or `sdkmanager \"ndk;27.2.12479018\"`, then set ANDROID_NDK_HOME, or ANDROID_HOME to the SDK that holds it"
        )
    })?;
    let llvm = ndk.join("toolchains/llvm/prebuilt").join(ndk_host());
    let exe = if cfg!(windows) { "clang.exe" } else { "clang" };
    Ok(Toolchain {
        triple: triple.to_string(),
        cross: true,
        clang: Some(llvm.join("bin").join(exe)),
        sysroot: Some(llvm.join("sysroot")),
    })
}

/// The folder of the NDK's prebuilt tools for the machine `dovy` runs on.
fn ndk_host() -> &'static str {
    if cfg!(windows) {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        // One universal build serves Intel and Arm Macs.
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    }
}

/// The Android NDK: `DOVY_ANDROID_NDK`, `ANDROID_NDK_HOME`,
/// `ANDROID_NDK_ROOT` or `ANDROID_NDK`, else the newest one in an SDK's
/// `ndk` folder (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, the folder Android
/// Studio uses, or the toolchain component `~/.dovy/toolchains/android-sdk`),
/// else the component `~/.dovy/toolchains/android-ndk`.
pub fn android_ndk() -> Option<PathBuf> {
    let usable = |p: &Path| p.join("toolchains/llvm/prebuilt").join(ndk_host()).join("bin").is_dir();
    for var in ["DOVY_ANDROID_NDK", "ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK"] {
        if let Some(p) = std::env::var_os(var).map(PathBuf::from).filter(|p| usable(p)) {
            return Some(p);
        }
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut sdks: Vec<PathBuf> =
        ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if let Some(h) = &home {
        sdks.push(h.join(if cfg!(target_os = "macos") { "Library/Android/sdk" } else { "Android/Sdk" }));
    }
    sdks.push(self::home().join("android-sdk"));
    for sdk in sdks {
        let mut found: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(sdk.join("ndk"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| usable(p))
            .map(|p| (ndk_version(&p), p))
            .collect();
        found.sort();
        if let Some((_, p)) = found.pop() {
            return Some(p);
        }
        if usable(&sdk.join("ndk-bundle")) {
            return Some(sdk.join("ndk-bundle"));
        }
    }
    Some(self::home().join("android-ndk")).filter(|p| usable(p))
}

/// The numbers of an NDK folder's name (`27.2.12479018`), to find the newest.
fn ndk_version(p: &Path) -> Vec<u64> {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

fn missing(tool: &str, target: &str) -> String {
    format!(
        "building for {target} needs LLVM's `{tool}`; put LLVM 15 or later in {} or on PATH \
         (`apt install clang lld llvm`, `brew install llvm`, or the LLVM installer on Windows)",
        home().join("llvm").display()
    )
}

/// The sysroot of `triple`: `DOVY_SYSROOT_<TARGET>`, the toolchain
/// component, or none when the system's own cross packages are there for
/// `clang` to find.
fn sysroot(triple: &str) -> Result<Option<PathBuf>, String> {
    let name = crate::targets::name_of(triple);
    let var = format!("DOVY_SYSROOT_{}", name.to_ascii_uppercase().replace('-', "_"));
    if let Some(p) = std::env::var_os(&var) {
        return Ok(Some(PathBuf::from(p)));
    }
    let component = home().join(name).join("sysroot");
    if component.is_dir() {
        return Ok(Some(component));
    }
    let arch = triple.split('-').next().unwrap_or("");
    let system: Option<PathBuf> = if triple.ends_with("linux-gnu") {
        let p = PathBuf::from(format!("/usr/{arch}-linux-gnu"));
        // The system's own sysroot is the host's.
        (p.join("lib").is_dir() || triple.starts_with(std::env::consts::ARCH)).then_some(p)
    } else if triple.ends_with("linux-musl") {
        // Debian's `musl-dev` puts musl beside glibc, in multiarch folders:
        // a sysroot of two links makes it whole.
        let lib = PathBuf::from(format!("/usr/lib/{arch}-linux-musl"));
        let include = PathBuf::from(format!("/usr/include/{arch}-linux-musl"));
        if lib.join("crt1.o").is_file() && include.is_dir() {
            let _toolchains = crate::cachelock::hold();
            let usr = component.join("usr");
            std::fs::create_dir_all(&usr).map_err(|e| format!("cannot create {}: {e}", usr.display()))?;
            link_dir(&include, &usr.join("include"))?;
            link_dir(&lib, &usr.join("lib"))?;
            return Ok(Some(component));
        }
        None
    } else if triple.ends_with("windows-gnu") {
        Some(PathBuf::from(format!("/usr/{arch}-w64-mingw32"))).filter(|p| p.join("lib").is_dir())
    } else {
        None
    };
    match system {
        Some(_) => Ok(None),
        None => Err(format!(
            "no sysroot for {name}: put the target's C library and headers in {}, or point {var} at them{}",
            component.display(),
            hint(triple)
        )),
    }
}

/// The C library of WebAssembly, wasi-libc, for the pages' target and
/// WASI's: only C code needs it, and only once there is some. From
/// `DOVY_SYSROOT_<TARGET>`, the toolchain component `wasm32-wasi`, or
/// Debian's package. Its folders are beside this machine's own headers, so
/// a sysroot of two links keeps those out.
fn wasi_libc(triple: &str) -> Option<PathBuf> {
    let own = |t: &str| std::env::var_os(format!("DOVY_SYSROOT_{t}")).map(PathBuf::from);
    let web = crate::targets::web(triple).then(|| own("WASM32_WEB")).flatten();
    web.or_else(|| own("WASM32_WASI")).or_else(|| {
        let component = home().join("wasm32-wasi").join("sysroot");
        let folders = ["include", "lib"].map(|d| Path::new("/usr").join(d).join("wasm32-wasi"));
        if !component.is_dir() && folders.iter().all(|f| f.is_dir()) {
            let _toolchains = crate::cachelock::hold();
            for (d, f) in ["include", "lib"].iter().zip(&folders) {
                std::fs::create_dir_all(component.join(d)).ok()?;
                link_dir(f, &component.join(d).join("wasm32-wasi")).ok()?;
            }
        }
        Some(component).filter(|p| p.is_dir())
    })
}

/// The name of the folders of `sysroot` for WASI's preview 1, which newer
/// releases of wasi-libc spell with its version.
fn wasi_dir(sysroot: &Path) -> &'static str {
    ["wasm32-wasip1", "wasm32-wasi"]
        .into_iter()
        .find(|d| sysroot.join("lib").join(d).join("libc.a").is_file())
        .unwrap_or("wasm32-wasi")
}

/// What C for WebAssembly needs and is not here.
pub fn no_wasi_libc() -> String {
    format!(
        "C code for WebAssembly needs wasi-libc: put the `sysroot` of wasi-sdk in {}, or point DOVY_SYSROOT_WASM32_WASI \
         at it; on Debian and Ubuntu, `apt install wasi-libc` provides one",
        home().join("wasm32-wasi").join("sysroot").display()
    )
}

#[cfg(unix)]
fn link_dir(to: &Path, at: &Path) -> Result<(), String> {
    if at.exists() {
        return Ok(());
    }
    std::os::unix::fs::symlink(to, at).map_err(|e| format!("cannot link {} to {}: {e}", at.display(), to.display()))
}

#[cfg(not(unix))]
fn link_dir(to: &Path, _at: &Path) -> Result<(), String> {
    Err(format!("{} is a Debian layout, which only Linux has", to.display()))
}

/// Where a sysroot for `triple` can come from.
fn hint(triple: &str) -> String {
    let arch = triple.split('-').next().unwrap_or("");
    let package = if triple.ends_with("linux-gnu") {
        format!("gcc-{}-linux-gnu", arch.replace('_', "-"))
    } else if triple.ends_with("linux-musl") {
        if arch == "x86_64" { "musl-tools".into() } else { return String::new() }
    } else if triple.ends_with("windows-gnu") {
        "mingw-w64".into()
    } else if crate::targets::android(triple) {
        return "; the NDK's sysroot is used, found with ANDROID_NDK_HOME or ANDROID_HOME".into();
    } else if triple.contains("apple") {
        return "; Apple's SDK comes with Xcode, and its licence allows it only on Apple machines".into();
    } else if crate::targets::msvc(triple) {
        return "; the Windows SDK and the MSVC libraries come with Visual Studio Build Tools \
                (copy their `lib` and `include` folders into the sysroot), or build for windows-x64-gnu"
            .into();
    } else {
        return String::new();
    };
    format!("; on Debian and Ubuntu, `apt install {package}` provides one")
}

impl Toolchain {
    /// The `--target` and `--sysroot` flags of `clang`, when cross.
    pub fn target_flags(&self) -> Vec<String> {
        if !self.cross {
            return Vec::new();
        }
        if crate::targets::wasm(&self.triple) {
            let mut flags = vec![format!("--target={}", self.clang_triple())];
            flags.extend(self.sysroot.as_ref().map(|s| format!("--sysroot={}", s.display())));
            return flags;
        }
        let mut flags = vec![format!("--target={}", clang_triple(&self.triple))];
        if let Some(s) = &self.sysroot {
            // Apple's clang takes an SDK as `-isysroot`.
            if self.triple.contains("apple") {
                flags.push("-isysroot".into());
                flags.push(s.display().to_string());
            } else {
                flags.push(format!("--sysroot={}", s.display()));
            }
        }
        flags
    }

    /// The triple of [`clang_triple`], or the one wasi-libc is here for.
    fn clang_triple(&self) -> String {
        match &self.sysroot {
            _ if !crate::targets::wasm(&self.triple) => clang_triple(&self.triple),
            Some(s) => wasi_dir(s).into(),
            None => "wasm32-wasi".into(),
        }
    }

    /// The command that links objects into a program or shared library,
    /// for every target but the host's MSVC: a C compiler driver.
    pub fn linker(&self) -> Command {
        if let Some(l) = std::env::var_os("DOVY_LINKER") {
            return Command::new(l);
        }
        match &self.clang {
            Some(c) => {
                let mut cmd = Command::new(c);
                cmd.args(self.target_flags()).args(self.link_flags());
                cmd
            }
            None => Command::new("cc"),
        }
    }

    /// The flags that link for the target, after [`Self::target_flags`]:
    /// `lld`, and for musl a static program (it runs on any Linux, which
    /// is what the target is for) with LLVM's builtins standing in for
    /// GCC's support library, which a musl sysroot does not have.
    pub fn link_flags(&self) -> Vec<String> {
        if !self.cross || self.triple.contains("apple") || crate::targets::wasm(&self.triple) {
            // Apple's own linker, from Xcode, links for Apple's systems,
            // and clang's own choice for WebAssembly is LLVM's.
            return Vec::new();
        }
        let mut flags = vec!["-fuse-ld=lld".to_string()];
        if crate::targets::android(&self.triple) {
            // Pages of 16 KiB, which Android 15 devices may have and Google
            // Play asks every native library to allow.
            flags.push("-Wl,-z,max-page-size=16384".into());
        }
        if self.triple.ends_with("linux-musl") {
            flags.push("-static".into());
            if self.has_builtins() {
                flags.push("-rtlib=compiler-rt".into());
            }
            // Clang still asks for GCC's unwinder, `libgcc_eh`, with LLVM's
            // builtins, and for `libgcc` too without them, and the musl
            // sysroot has neither: the host GCC's static ones serve, as they
            // do for `musl-gcc`.
            if let Some(dir) = self.host_libgcc_dir() {
                flags.push(format!("-L{}", dir.display()));
            }
        }
        flags
    }

    /// The directory of the host GCC's static support libraries, when the
    /// target has the host's architecture and GCC has `libgcc_eh.a`.
    fn host_libgcc_dir(&self) -> Option<PathBuf> {
        let arch = self.triple.split('-').next()?;
        if !cfg!(target_os = "linux") || arch != std::env::consts::ARCH {
            return None;
        }
        let out = Command::new("gcc").arg("-print-libgcc-file-name").output().ok()?;
        let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()).parent()?.to_path_buf();
        dir.join("libgcc_eh.a").is_file().then_some(dir)
    }

    /// Whether clang has LLVM's builtins library for the target.
    fn has_builtins(&self) -> bool {
        let Some(clang) = &self.clang else { return false };
        Command::new(clang)
            .args(self.target_flags())
            .args(["-rtlib=compiler-rt", "-print-libgcc-file-name"])
            .output()
            .ok()
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
            .is_some_and(|p| p.is_file())
    }

    /// An LLVM tool for the target: the one beside its `clang`, as in the
    /// Android NDK, else [`tool`].
    pub fn llvm(&self, name: &str) -> Result<PathBuf, String> {
        let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        self.clang
            .as_ref()
            .map(|c| c.with_file_name(exe))
            .filter(|p| p.is_file())
            .or_else(|| tool(name))
            .ok_or_else(|| missing(name, crate::targets::name_of(&self.triple)))
    }

    /// What links the C library of WebAssembly, after what uses it.
    pub fn wasi_link(&self) -> Result<Vec<String>, String> {
        let s = self.sysroot.as_ref().ok_or_else(no_wasi_libc)?;
        Ok(vec![format!("-L{}", s.join("lib").join(wasi_dir(s)).display()), "-lc".into()])
    }

    /// The archiver: `ar` for the host, `llvm-ar` otherwise.
    pub fn ar(&self) -> PathBuf {
        if let Some(a) = std::env::var_os("DOVY_AR") {
            return PathBuf::from(a);
        }
        if self.cross
            && let Some(a) = tool("llvm-ar")
        {
            return a;
        }
        PathBuf::from("ar")
    }

    /// The system libraries every program for the target links: those the
    /// runtime needs.
    pub fn system_libs(&self) -> Vec<String> {
        if self.triple.ends_with("windows-gnu") {
            ["-lws2_32", "-luserenv", "-lntdll", "-lbcrypt", "-lkernel32", "-ladvapi32", "-lsynchronization", "-lwinmm"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else if crate::targets::android(&self.triple) {
            // Bionic's threads are in its libc; `liblog` is Android's log.
            ["-ldl", "-lm", "-llog"].iter().map(|s| s.to_string()).collect()
        } else if self.triple.contains("linux") {
            ["-lpthread", "-ldl", "-lm"].iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        }
    }

    /// The environment that makes a C build system build for the target:
    /// `CC`, `CXX`, `AR` and the flags, when cross.
    pub fn build_env(&self) -> Vec<(String, String)> {
        let Some(clang) = &self.clang else { return Vec::new() };
        let flags = self.target_flags().join(" ");
        let clangxx = clang.with_file_name(if cfg!(windows) { "clang++.exe" } else { "clang++" });
        let cxx = if clangxx.is_file() { clangxx } else { clang.clone() };
        vec![
            ("CC".into(), format!("{} {flags}", clang.display())),
            ("CXX".into(), format!("{} {flags}", cxx.display())),
            ("AR".into(), self.ar().display().to_string()),
            ("LDFLAGS".into(), self.link_flags().join(" ")),
        ]
    }

    /// The CMake definitions that build for the target, when cross.
    pub fn cmake_defines(&self) -> Vec<String> {
        let Some(clang) = &self.clang else { return Vec::new() };
        let t = self.clang_triple();
        let clangxx = clang.with_file_name(if cfg!(windows) { "clang++.exe" } else { "clang++" });
        let mut d = vec![
            format!("-DCMAKE_SYSTEM_NAME={}", system_name(&self.triple)),
            format!("-DCMAKE_SYSTEM_PROCESSOR={}", self.triple.split('-').next().unwrap_or("")),
            format!("-DCMAKE_C_COMPILER={}", clang.display()),
            format!("-DCMAKE_CXX_COMPILER={}", if clangxx.is_file() { clangxx } else { clang.clone() }.display()),
            format!("-DCMAKE_C_COMPILER_TARGET={t}"),
            format!("-DCMAKE_CXX_COMPILER_TARGET={t}"),
            format!("-DCMAKE_AR={}", self.ar().display()),
            format!("-DCMAKE_EXE_LINKER_FLAGS={}", self.link_flags().join(" ")),
            "-DCMAKE_SHARED_LINKER_FLAGS=-fuse-ld=lld".into(),
            "-DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY".into(),
            "-DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER".into(),
        ];
        if let Some(s) = &self.sysroot {
            d.push(format!("-DCMAKE_SYSROOT={}", s.display()));
        }
        if let Some(rc) = tool("llvm-rc").filter(|_| self.triple.contains("windows")) {
            d.push(format!("-DCMAKE_RC_COMPILER={}", rc.display()));
        }
        d
    }

    /// A Meson cross file for the target, written into `dir`, when cross.
    pub fn meson_cross_file(&self, dir: &Path) -> Result<Option<PathBuf>, String> {
        let Some(clang) = &self.clang else { return Ok(None) };
        let flags: Vec<String> = self.target_flags().iter().map(|f| format!("'{f}'")).collect();
        let arch = self.triple.split('-').next().unwrap_or("");
        let family = arch;
        let link: Vec<String> = self.link_flags().iter().map(|f| format!("'{f}'")).collect();
        let link = link.join(", ");
        let text = format!(
            "[binaries]\nc = ['{clang}', {flags}]\ncpp = ['{clang}', {flags}]\nar = '{ar}'\nstrip = 'llvm-strip'\n\n\
             [built-in options]\nc_link_args = [{link}]\ncpp_link_args = [{link}]\n\n\
             [host_machine]\nsystem = '{system}'\ncpu_family = '{family}'\ncpu = '{arch}'\nendian = 'little'\n",
            clang = clang.display(),
            flags = flags.join(", "),
            ar = self.ar().display(),
            system = system_name(&self.triple).to_ascii_lowercase(),
        );
        let path = dir.join("cross.ini");
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(Some(path))
    }

    /// What makes `pkg-config` describe the target's system libraries
    /// rather than the host's, when cross: the sysroot's `.pc` files, or
    /// on Debian and Ubuntu the multiarch directory that `libfoo-dev:arm64`
    /// fills.
    pub fn pkg_config_env(&self) -> Vec<(String, String)> {
        if !self.cross {
            return Vec::new();
        }
        let multiarch = self.clang_triple();
        match &self.sysroot {
            Some(s) => {
                let dirs = [
                    s.join("usr/lib/pkgconfig"),
                    s.join(format!("usr/lib/{multiarch}/pkgconfig")),
                    s.join("usr/share/pkgconfig"),
                    s.join("lib/pkgconfig"),
                ];
                let joined =
                    std::env::join_paths(dirs.iter()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                vec![
                    ("PKG_CONFIG_SYSROOT_DIR".into(), s.display().to_string()),
                    ("PKG_CONFIG_LIBDIR".into(), joined),
                    ("PKG_CONFIG_PATH".into(), String::new()),
                ]
            }
            None => vec![
                ("PKG_CONFIG_LIBDIR".into(), format!("/usr/lib/{multiarch}/pkgconfig:/usr/{multiarch}/lib/pkgconfig")),
                ("PKG_CONFIG_PATH".into(), String::new()),
            ],
        }
    }

    /// The settings and configuration of Conan's host profile that build
    /// for the target, when cross: its operating system and architecture,
    /// and `clang` with the target's flags as the compiler.
    pub fn conan_host_args(&self) -> Vec<String> {
        let Some(clang) = &self.clang else { return Vec::new() };
        let os = match system_name(&self.triple) {
            "Darwin" => "Macos",
            other => other,
        };
        let arch = if self.triple.starts_with("aarch64") { "armv8" } else { "x86_64" };
        let version = Command::new(clang)
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| {
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                let at = text.find("version ")? + "version ".len();
                text[at..].split('.').next().map(str::to_string)
            })
            .unwrap_or_else(|| "18".into());
        let clangxx = clang.with_file_name(if cfg!(windows) { "clang++.exe" } else { "clang++" });
        let flags: Vec<String> = self.target_flags().iter().map(|f| format!("'{f}'")).collect();
        let mut args = vec![
            format!("-s:h=os={os}"),
            format!("-s:h=arch={arch}"),
            "-s:h=compiler=clang".into(),
            format!("-s:h=compiler.version={version}"),
            "-s:h=compiler.libcxx=libstdc++11".into(),
            format!(
                "-c:h=tools.build:compiler_executables={{'c': '{}', 'cpp': '{}'}}",
                clang.display(),
                if clangxx.is_file() { clangxx } else { clang.clone() }.display()
            ),
            format!("-c:h=tools.build:cflags=[{}]", flags.join(", ")),
            format!("-c:h=tools.build:cxxflags=[{}]", flags.join(", ")),
            format!(
                "-c:h=tools.build:exelinkflags=[{}]",
                self.link_flags().iter().map(|f| format!("'{f}'")).collect::<Vec<_>>().join(", ")
            ),
            "-c:h=tools.build:sharedlinkflags=['-fuse-ld=lld']".into(),
        ];
        if let Some(s) = &self.sysroot {
            args.push(format!("-c:h=tools.build:sysroot={}", s.display()));
        }
        args
    }

    /// `--host` for a `configure` script, when cross.
    pub fn configure_host(&self) -> Option<String> {
        self.cross.then(|| self.clang_triple())
    }
}

/// The triple `clang` and GNU tools know the target by.
pub fn clang_triple(triple: &str) -> String {
    let arch = triple.split('-').next().unwrap_or("");
    if triple.ends_with("linux-gnu") {
        format!("{arch}-linux-gnu")
    } else if triple.ends_with("linux-musl") {
        format!("{arch}-linux-musl")
    } else if triple.ends_with("windows-gnu") {
        format!("{arch}-w64-mingw32")
    } else if crate::targets::android(triple) {
        // The NDK's clang takes the oldest release as part of the triple.
        format!("{arch}-linux-android{}", crate::targets::ANDROID_API)
    } else if crate::targets::ios(triple) {
        // iOS 16 is the oldest with what Dovy-UI uses (Metal families,
        // CADisplayLink frame-rate ranges are checked at run time).
        if triple.ends_with("-sim") { "arm64-apple-ios16.0-simulator".into() } else { "arm64-apple-ios16.0".into() }
    } else if triple.contains("apple") {
        if arch == "aarch64" { "arm64-apple-macos11".into() } else { "x86_64-apple-macos10.13".into() }
    } else {
        triple.to_string()
    }
}

/// CMake's name of the target's operating system.
fn system_name(triple: &str) -> &'static str {
    if crate::targets::android(triple) {
        "Android"
    } else if triple.contains("linux") {
        "Linux"
    } else if triple.contains("windows") {
        "Windows"
    } else if triple.contains("apple") {
        "Darwin"
    } else {
        "Generic"
    }
}

/// `dovy targets`: each target, and whether this `dovy` can build for it
/// here, or what it still needs.
pub fn report() -> String {
    let carried = crate::targets::carried();
    let mut out = String::from("target              status\n");
    for (name, triple) in crate::targets::TARGETS {
        let status = if !carried.contains(triple) {
            "this dovy does not carry its runtime".to_string()
        } else if *triple == crate::targets::host_triple() {
            "ready (this machine)".to_string()
        } else {
            match for_target(triple) {
                Ok(tc) if crate::targets::wasm(triple) => match &tc.sysroot {
                    Some(s) => format!("ready (C from {})", s.display()),
                    None => "ready (without C libraries, which need wasi-libc)".to_string(),
                },
                Ok(tc) => match &tc.sysroot {
                    Some(s) => format!("ready (sysroot {})", s.display()),
                    None => "ready (the system's cross packages)".to_string(),
                },
                Err(e) => e,
            }
        };
        out.push_str(&format!("{name:<19} {status}\n"));
    }
    out
}

/// A command that runs `line` through the system's shell: `sh -c` or, on
/// Windows, `cmd /C`, which takes the line as written (Rust's quoting of
/// an argument would turn `"python" x.py` into `\"python\" x.py`).
pub fn shell(line: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("cmd");
        cmd.arg("/C").raw_arg(line);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", line]);
        cmd
    }
}
