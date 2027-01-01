// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for other targets (chapter 23.4): programs, `import c`, and C
//! libraries that `dovy` builds itself, for 64-bit Arm Linux (run under
//! `qemu-aarch64`), static x86-64 Linux with musl (run here), and Windows
//! with MinGW (run under Wine where it works).
//!
//! A target is tested only when this `dovy` carries its runtime (built
//! with `DOVY_RUNTIME_TARGETS`, as CI does on linux-x64) and its tools
//! are installed; otherwise the test says what it skipped. The targets
//! are the ones other than an x86-64 Linux host, so the tests run there:
//! on a 64-bit Arm Linux host, `linux-arm64` is the machine's own target
//! and `linux-x64-musl` cannot run without an emulator.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::path::Path;
use std::process::{Command, Output};

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn dovy(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_HOME", home)
        .output()
        .expect("dovy runs")
}

fn have(program: &str, arg: &str) -> bool {
    Command::new(program).arg(arg).output().is_ok_and(|o| o.status.success())
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

/// How each target's programs are run here, if they can be.
struct Target {
    name: &'static str,
    runner: Option<Vec<String>>,
    /// What the file starts with.
    magic: &'static [u8],
}

fn targets() -> Vec<Target> {
    let qemu = have("qemu-aarch64", "--version")
        .then(|| vec!["qemu-aarch64".to_string(), "-L".to_string(), "/usr/aarch64-linux-gnu".to_string()]);
    let wine = wine_works().then(|| vec!["wine".to_string()]);
    vec![
        Target { name: "linux-arm64", runner: qemu, magic: b"\x7fELF" },
        Target { name: "linux-x64-musl", runner: Some(Vec::new()), magic: b"\x7fELF" },
        Target { name: "windows-x64-gnu", runner: wine, magic: b"MZ" },
    ]
}

/// Whether Wine runs a Windows program on this machine (it does not in
/// some containers).
fn wine_works() -> bool {
    let probe = Path::new("/usr/lib/wine/wine64");
    probe.exists()
        && Command::new("wine")
            .args(["cmd", "/c", "echo", "ok"])
            .env("WINEDEBUG", "-all")
            .output()
            .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("ok"))
}

/// Run a program built for `t`, if this machine can: its output.
fn run(t: &Target, exe: &Path) -> Option<Output> {
    let runner = t.runner.as_ref()?;
    let mut cmd = match runner.split_first() {
        Some((first, rest)) => {
            let mut c = Command::new(first);
            c.args(rest).arg(exe);
            c
        }
        None => Command::new(exe),
    };
    Some(cmd.env("WINEDEBUG", "-all").output().unwrap())
}

/// Build `args` for `t`: None when this `dovy` or this machine cannot,
/// after saying why.
fn build(dir: &Path, home: &Path, t: &Target, args: &[&str]) -> Option<Output> {
    let mut all = vec!["build", "--target", t.name];
    all.extend_from_slice(args);
    let o = dovy(dir, home, &all);
    let e = stderr(&o);
    if !o.status.success()
        && (e.contains("carries the runtime for") || e.contains("needs LLVM") || e.contains("no sysroot"))
    {
        eprintln!("skipped {}: {}", t.name, e.trim());
        return None;
    }
    Some(o)
}

fn check_exe(t: &Target, exe: &Path, expected: &str) {
    let bytes = std::fs::read(exe).unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
    assert!(bytes.starts_with(t.magic), "{} is not a program for {}", exe.display(), t.name);
    match run(t, exe) {
        Some(o) => {
            assert!(o.status.success(), "{} on {}: {}", exe.display(), t.name, stderr(&o));
            assert_eq!(stdout(&o).replace('\r', ""), expected, "{}", t.name);
        }
        None => eprintln!("not run: nothing runs {} programs here", t.name),
    }
}

#[test]
fn programs_build_for_other_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let home = dir.join("home");
    write_tree(
        dir,
        &[(
            "hello.dovy",
            "class Node(pub let next: Node?, pub let v: Int)\n\nconst ON: String = \"${Target.os()} ${Target.arch()}\"\n\nfun main() {\n    var n: Node? = null\n    for i in 0..<1000 {\n        n = Node(n, i)\n    }\n    let a = async { 6 * 7 }\n    print(\"hello from ${await a} ${n?.v ?? 0} on $ON\")\n}\n",
        )],
    );
    for t in targets() {
        for release in [false, true] {
            let mut args = vec!["hello.dovy"];
            if release {
                args.push("--release");
            }
            let Some(o) = build(dir, &home, &t, &args) else { break };
            assert!(o.status.success(), "{} {args:?}: {}", t.name, stderr(&o));
            let exe_name = if t.name.starts_with("windows") { "hello.exe" } else { "hello" };
            let mut exe = dir.join(t.name);
            if release {
                exe = exe.join("release");
            }
            // `Target.os()` and `Target.arch()` name the target, not the host.
            let (os, arch) = (t.name.split('-').next().unwrap(), t.name.split('-').nth(1).unwrap());
            check_exe(&t, &exe.join(exe_name), &format!("hello from 42 999 on {os} {arch}\n"));
        }
    }
    // `dovy run` is for this machine.
    let o = dovy(dir, &home, &["run", "--target", "linux-arm64", "hello.dovy"]);
    assert!(!o.status.success());
}

/// A frame of more bytes than the guard pages under a task's stack: the
/// function touches every page on its way down, so the system gives each
/// one memory whatever it keeps under the page last touched. Development
/// builds for Windows touched one address every 64 KB, and under Wine,
/// which keeps one guard page, the second step was outside the stack's
/// memory: a segmentation fault.
#[test]
fn frames_larger_than_the_guard_pages_run_in_tasks_on_other_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let home = dir.join("home");
    write_tree(
        dir,
        &[(
            "pages.dovy",
            "value R(a: Int = 0, b: Int = 0, c: Int = 0, d: Int = 0, e: Int = 0, f: Int = 0, g: Int = 0)\n\nclass Page {\n    var at: Array<R, 1024> = Array.filled(R())\n\n    pub fun sum(): Int {\n        var n = 0\n        for i in 0..<1024 {\n            n += at[i].a + i\n        }\n        n\n    }\n}\n\nfun main() {\n    let task = async { Page().sum() }\n    print(await task)\n    print(Page().sum())\n}\n",
        )],
    );
    for t in targets() {
        for release in [false, true] {
            let mut args = vec!["pages.dovy"];
            if release {
                args.push("--release");
            }
            let Some(o) = build(dir, &home, &t, &args) else { break };
            assert!(o.status.success(), "{} {args:?}: {}", t.name, stderr(&o));
            let exe_name = if t.name.starts_with("windows") { "pages.exe" } else { "pages" };
            let mut exe = dir.join(t.name);
            if release {
                exe = exe.join("release");
            }
            check_exe(&t, &exe.join(exe_name), "523776\n523776\n");
        }
    }
}

#[test]
fn unknown_or_uncarried_targets_say_why() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("a.dovy"), "fun main() {\n    print(1)\n}\n").unwrap();
    let o = dovy(dir, &dir.join("home"), &["build", "--target", "plan9-x64", "a.dovy"]);
    assert!(stderr(&o).contains("unknown target `plan9-x64`"), "{}", stderr(&o));
    let o = dovy(dir, &dir.join("home"), &["build", "--target", "wasm32-wasi", "a.dovy"]);
    // CI's `dovy` carries that runtime.
    assert!(o.status.success() || stderr(&o).contains("wasm32-wasi"), "{}", stderr(&o));
}

/// The C libraries of a project, built from Git with CMake, from an
/// archive with Make and with `configure`, all for the target, with the
/// project's `import c` reading the target's headers.
#[test]
fn c_libraries_build_for_other_targets() {
    if !have("git", "--version") || !have("cmake", "--version") || !have("make", "--version") {
        eprintln!("skipped: git, cmake and make are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let git = |dir: &Path, args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
    };
    write_tree(
        root,
        &[
            (
                "adder/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.10)\nproject(adder C)\nadd_library(adder adder.c)\ninstall(TARGETS adder ARCHIVE DESTINATION lib)\ninstall(FILES adder.h DESTINATION include)\n",
            ),
            ("adder/adder.h", "int adder_add(int a, int b);\n"),
            // The size of a pointer and of `long` come from the target.
            (
                "adder/adder.c",
                "#include \"adder.h\"\nint adder_add(int a, int b) { return a + b + (int)sizeof(void *) + (int)sizeof(long); }\n",
            ),
            ("mul-1.0/mul.h", "long mul(long a, long b);\n"),
            ("mul-1.0/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            (
                "mul-1.0/Makefile",
                "CC = gcc\nall: libmul.a\nlibmul.a: mul.o\n\t$(AR) rcs libmul.a mul.o\nmul.o: mul.c\n\t$(CC) $(CFLAGS) -c mul.c -o mul.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libmul.a $(PREFIX)/lib/\n\tcp mul.h $(PREFIX)/include/\n",
            ),
            ("neg/neg.h", "int neg(int a);\n"),
            ("neg/neg.c", "#include \"neg.h\"\nint neg(int a) { return -a; }\n"),
            (
                "neg/configure",
                "#!/bin/sh\n# A tiny configure script: it records the prefix and the host.\nprefix=/usr/local\nhost=\nfor a in \"$@\"; do case $a in --prefix=*) prefix=${a#--prefix=};; --host=*) host=${a#--host=};; esac; done\nsrc=$(dirname \"$0\")\nprintf 'PREFIX=%s\\nSRC=%s\\nHOST=%s\\n' \"$prefix\" \"$src\" \"$host\" > config.mk\ncat \"$src/Makefile.in\" >> config.mk\nmv config.mk Makefile\n",
            ),
            (
                "neg/Makefile.in",
                "all: libneg.a\nlibneg.a: neg.o\n\t$(AR) rcs libneg.a neg.o\nneg.o: $(SRC)/neg.c\n\t$(CC) $(CFLAGS) -c $(SRC)/neg.c -o neg.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libneg.a $(PREFIX)/lib/\n\tcp $(SRC)/neg.h $(PREFIX)/include/\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"adder.h\"\nimport c \"mul.h\"\nimport c \"neg.h\"\n\nfun main() {\n    unsafe {\n        print(adder.adder_add(1, 2))\n        print(mul.mul(6, 7))\n        print(neg.neg(5))\n    }\n}\n",
            ),
        ],
    );
    let configure = root.join("neg/configure");
    let mut perms = std::fs::metadata(&configure).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&configure, perms).unwrap();
    git(&root.join("adder"), &["init", "-q"]);
    git(&root.join("adder"), &["add", "-A"]);
    git(&root.join("adder"), &["commit", "-qm", "first"]);
    git(&root.join("adder"), &["tag", "v1.0.0"]);
    git(&root.join("neg"), &["init", "-q"]);
    git(&root.join("neg"), &["add", "-A"]);
    git(&root.join("neg"), &["commit", "-qm", "first"]);
    git(&root.join("neg"), &["tag", "v1.0.0"]);
    let o = Command::new("tar").args(["czf", "mul-1.0.tar.gz", "mul-1.0"]).current_dir(root).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let url = |p: &str| format!("file://{}", root.join(p).display());
    write_tree(
        root,
        &[(
            "app/dovy.toml",
            &format!(
                "[package]\nname = \"app\"\n\n[c-dependencies]\nadder = {{ git = \"{}\", tag = \"v1.0.0\", header = \"adder.h\" }}\nmul = {{ url = \"{}\", header = \"mul.h\" }}\nneg = {{ git = \"{}\", tag = \"v1.0.0\", header = \"neg.h\" }}\n",
                url("adder"),
                url("mul-1.0.tar.gz"),
                url("neg")
            ),
        )],
    );
    let app = root.join("app");
    let home = root.join("home");
    for t in targets() {
        let Some(o) = build(&app, &home, &t, &[]) else { continue };
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        assert!(stderr(&o).contains(&"Building C library adder (cmake".to_string()), "{}", stderr(&o));
        assert!(stderr(&o).contains(&format!(", for {})", t.name)), "{}", stderr(&o));
        // `long` has 32 bits on Windows and 64 elsewhere.
        let sizes = if t.name.starts_with("windows") { 12 } else { 16 };
        let exe = app.join("target").join(t.name).join("dev").join(if t.name.starts_with("windows") {
            "app.exe"
        } else {
            "app"
        });
        check_exe(&t, &exe, &format!("{}\n42\n-5\n", 3 + sizes));
    }
    // The host's build is kept apart from the others.
    let host = dovy(&app, &home, &["run"]);
    assert!(host.status.success(), "{}", stderr(&host));
    assert_eq!(stdout(&host), "19\n42\n-5\n");
}

/// A C library written in Dovy (`[lib] type = "c"`), built for each
/// target: its archive linked into a C program for that target, and its
/// shared library (a DLL with its import library for Windows).
#[test]
fn dovy_c_libraries_build_for_other_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"mathlib\"\n\n[lib]\ntype = \"c\"\n"),
            (
                "src/lib.dovy",
                "@Export\nfun add(a: Int, b: Int): Int = a + b\n\n// Parks, so the runtime's fibers run on the target too.\n@Export\nfun total(n: Int): Int {\n    var sum = 0\n    for i in 0..<n {\n        sum = sum + i\n    }\n    sleep(1ms)\n    return sum\n}\n",
            ),
            (
                "main.c",
                "#include <stdio.h>\n#include \"mathlib.h\"\n\nint main(void) {\n    printf(\"%lld %lld\\n\", (long long)mathlib_add(40, 2), (long long)mathlib_total(100));\n    return 0;\n}\n",
            ),
        ],
    );
    let home = root.join("home");
    let clang = Command::new("clang").arg("--version").output().is_ok_and(|o| o.status.success());
    for t in targets() {
        let Some(o) = build(root, &home, &t, &[]) else { continue };
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        let out = root.join("target").join(t.name).join("dev");
        let windows = t.name.starts_with("windows");
        let shared: &[&str] = if windows { &["mathlib.dll", "libmathlib.dll.a"] } else { &["libmathlib.so"] };
        for f in shared {
            assert!(out.join(f).is_file(), "{}: no {f}", t.name);
        }
        if !clang {
            continue;
        }
        let triple = match t.name {
            "linux-arm64" => "aarch64-linux-gnu",
            "linux-x64-musl" => "x86_64-linux-musl",
            _ => "x86_64-w64-mingw32",
        };
        let exe = root.join(format!("main-{}{}", t.name, if windows { ".exe" } else { "" }));
        let mut cc = Command::new("clang");
        cc.arg(format!("--target={triple}")).arg("-fuse-ld=lld");
        if t.name.ends_with("musl") {
            let sysroot = home.join("toolchains/linux-x64-musl/sysroot");
            cc.arg(format!("--sysroot={}", sysroot.display())).args(["-static", "-rtlib=compiler-rt"]);
        }
        cc.arg(root.join("main.c"))
            .arg(format!("-I{}", out.join("include").display()))
            .arg(out.join("libmathlib.a"))
            .arg("-o")
            .arg(&exe);
        if windows {
            cc.args(["-lws2_32", "-luserenv", "-lntdll", "-lbcrypt", "-ladvapi32", "-lsynchronization", "-lwinmm"]);
        } else {
            cc.args(["-lpthread", "-ldl", "-lm"]);
        }
        let linked = cc.output().unwrap();
        assert!(linked.status.success(), "{}: {}", t.name, stderr(&linked));
        check_exe(&t, &exe, "42 4950\n");
    }
}

/// A C library built with Meson, for each target through a cross file.
#[test]
fn meson_libraries_build_for_other_targets() {
    if !have("git", "--version") || !have("meson", "--version") || !have("ninja", "--version") {
        eprintln!("skipped: git, meson and ninja are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "sq/meson.build",
                "project('sq', 'c')\nlib = static_library('sq', 'sq.c', install: true)\ninstall_headers('sq.h')\n",
            ),
            ("sq/sq.h", "long sq(long a);\n"),
            ("sq/sq.c", "#include \"sq.h\"\nlong sq(long a) { return a * a + (long)sizeof(long); }\n"),
            (
                "app/src/main.dovy",
                "import c \"sq.h\"\n\nfun main() {\n    unsafe {\n        print(sq.sq(6))\n    }\n}\n",
            ),
        ],
    );
    let sq = root.join("sq");
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "first"], &["tag", "v1.0.0"]] {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&sq)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", stderr(&o));
    }
    write_tree(
        root,
        &[(
            "app/dovy.toml",
            &format!(
                "[package]\nname = \"app\"\n\n[c-dependencies]\nsq = {{ git = \"file://{}\", tag = \"v1.0.0\", header = \"sq.h\" }}\n",
                sq.display()
            ),
        )],
    );
    let app = root.join("app");
    let home = root.join("home");
    for t in targets() {
        let Some(o) = build(&app, &home, &t, &[]) else { continue };
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        assert!(stderr(&o).contains("Building C library sq (meson"), "{}", stderr(&o));
        let windows = t.name.starts_with("windows");
        let exe = app.join("target").join(t.name).join("dev").join(if windows { "app.exe" } else { "app" });
        check_exe(&t, &exe, if windows { "40\n" } else { "44\n" });
    }
}

/// A C library from vcpkg, built with the target's triplet.
#[test]
fn vcpkg_libraries_build_for_other_targets() {
    let Some(vcpkg) = std::env::var_os("VCPKG_ROOT").filter(|r| Path::new(r).join("vcpkg").is_file()) else {
        eprintln!("skipped: VCPKG_ROOT does not name a bootstrapped vcpkg");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "ports/greet/vcpkg.json",
                "{ \"name\": \"greet\", \"version\": \"1.2.0\", \"dependencies\": [{ \"name\": \"vcpkg-cmake\", \"host\": true }] }\n",
            ),
            (
                "ports/greet/portfile.cmake",
                "vcpkg_cmake_configure(SOURCE_PATH \"${CMAKE_CURRENT_LIST_DIR}/src\")\nvcpkg_cmake_install()\nfile(INSTALL \"${CMAKE_CURRENT_LIST_DIR}/src/greet.h\" DESTINATION \"${CURRENT_PACKAGES_DIR}/include\")\nfile(WRITE \"${CURRENT_PACKAGES_DIR}/share/${PORT}/copyright\" \"MIT\")\n",
            ),
            (
                "ports/greet/src/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.15)\nproject(greet C)\nadd_library(greet greet.c)\ninstall(TARGETS greet ARCHIVE DESTINATION lib)\n",
            ),
            ("ports/greet/src/greet.h", "int greet_level(void);\n"),
            ("ports/greet/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return (int)sizeof(long); }\n"),
            (
                "app/dovy.toml",
                "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { vcpkg = \"greet\", header = \"greet.h\" }\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"greet.h\"\n\nfun main() {\n    unsafe {\n        print(greet.greet_level())\n    }\n}\n",
            ),
        ],
    );
    let app = root.join("app");
    let home = root.join("home");
    for t in targets().into_iter().filter(|t| t.name != "linux-x64-musl") {
        let o = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "--target", t.name])
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .env("VCPKG_ROOT", &vcpkg)
            .env("VCPKG_OVERLAY_PORTS", root.join("ports"))
            .output()
            .unwrap();
        if stderr(&o).contains("carries the runtime for") {
            eprintln!("skipped {}", t.name);
            continue;
        }
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        let windows = t.name.starts_with("windows");
        let exe = app.join("target").join(t.name).join("dev").join(if windows { "app.exe" } else { "app" });
        check_exe(&t, &exe, if windows { "4\n" } else { "8\n" });
    }
}

/// A C library from Conan, built with a host profile for the target.
#[test]
fn conan_libraries_build_for_other_targets() {
    if !have("conan", "--version") || !have("cmake", "--version") {
        eprintln!("skipped: conan and cmake are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "recipe/conanfile.py",
                "from conan import ConanFile\nfrom conan.tools.cmake import CMake, cmake_layout\n\nclass Greet(ConanFile):\n    name = \"greet\"\n    version = \"1.2.0\"\n    settings = \"os\", \"arch\", \"compiler\", \"build_type\"\n    options = {\"shared\": [True, False], \"fPIC\": [True, False]}\n    default_options = {\"shared\": False, \"fPIC\": True}\n    exports_sources = \"CMakeLists.txt\", \"src/*\"\n    generators = \"CMakeToolchain\"\n\n    def configure(self):\n        self.settings.rm_safe(\"compiler.libcxx\")\n        self.settings.rm_safe(\"compiler.cppstd\")\n        if self.settings.os == \"Windows\":\n            self.options.rm_safe(\"fPIC\")\n\n    def layout(self):\n        cmake_layout(self)\n\n    def build(self):\n        cmake = CMake(self)\n        cmake.configure()\n        cmake.build()\n\n    def package(self):\n        CMake(self).install()\n\n    def package_info(self):\n        self.cpp_info.libs = [\"greet\"]\n",
            ),
            (
                "recipe/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.15)\nproject(greet C)\nadd_library(greet src/greet.c)\ninstall(TARGETS greet ARCHIVE DESTINATION lib)\ninstall(FILES src/greet.h DESTINATION include)\n",
            ),
            ("recipe/src/greet.h", "int greet_level(void);\n"),
            ("recipe/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return (int)sizeof(long); }\n"),
            (
                "app/dovy.toml",
                "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { conan = \"greet/1.2.0\", header = \"greet.h\" }\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"greet.h\"\n\nfun main() {\n    unsafe {\n        print(greet.greet_level())\n    }\n}\n",
            ),
        ],
    );
    let home = root.join("home");
    let conan_home = home.join("cache/conan");
    let conan = |args: &[&str]| {
        let o = Command::new("conan")
            .args(args)
            .current_dir(root.join("recipe"))
            .env("CONAN_HOME", &conan_home)
            .output()
            .unwrap();
        assert!(o.status.success(), "conan {args:?}: {}", stderr(&o));
    };
    conan(&["profile", "detect"]);
    conan(&["remote", "disable", "*"]);
    conan(&["export", "."]);
    let app = root.join("app");
    for t in targets() {
        let o = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "--target", t.name])
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .env_remove("CONAN_HOME")
            .output()
            .unwrap();
        if stderr(&o).contains("carries the runtime for") {
            eprintln!("skipped {}", t.name);
            continue;
        }
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        let windows = t.name.starts_with("windows");
        let exe = app.join("target").join(t.name).join("dev").join(if windows { "app.exe" } else { "app" });
        check_exe(&t, &exe, if windows { "4\n" } else { "8\n" });
    }
}

/// A Python extension module for 64-bit Arm Linux, built against the
/// headers of the interpreter `[python] version` pins for that target, and
/// imported by that interpreter under qemu.
#[test]
fn python_extension_modules_build_for_other_targets() {
    let Some(t) = targets().into_iter().find(|t| t.name == "linux-arm64") else { return };
    if std::env::var_os("DOVY_SKIP_NETWORK").is_some() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let project = tmp.path().join("spans");
    write_tree(
        &project,
        &[
            ("dovy.toml", "[package]\nname = \"spans\"\n\n[lib]\ntype = \"python\"\n\n[python]\nversion = \"3.13\"\n"),
            (
                "src/lib.dovy",
                "@Export\npub fun add(a: Int, b: Int = 1): Int = a + b\n\n@Export\npub fun words(text: String): List<String> = text.split(\" \")\n",
            ),
        ],
    );
    let Some(o) = build(&project, &home, &t, &[]) else { return };
    assert!(o.status.success(), "{}", stderr(&o));
    let out = project.join("target").join("linux-arm64").join("dev");
    let module = out.join("spans.cpython-313-aarch64-linux-gnu.so");
    let bytes = std::fs::read(&module).unwrap_or_else(|e| panic!("{}: {e}\n{}", module.display(), stderr(&o)));
    assert!(bytes.starts_with(b"\x7fELF") && bytes[18] == 183, "{} is not an Arm64 ELF", module.display());
    // The target's interpreter, from the cache, imports it.
    let python = std::fs::read_dir(home.join("cache").join("python"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("bin").join("python3"))
        .find(|p| p.is_file() && std::fs::read(p).is_ok_and(|b| b.len() > 18 && b[18] == 183));
    let (Some(runner), Some(python)) = (t.runner.as_ref(), python) else {
        eprintln!("not run: no qemu or no unpacked Arm64 interpreter");
        return;
    };
    let o = Command::new(&runner[0])
        .args(&runner[1..])
        .arg(&python)
        .args(["-c", "import spans; print(spans.add(2), spans.add(2, b=5), spans.words('a b'))"])
        .env("PYTHONPATH", &out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "3 7 ['a', 'b']\n");
}

/// `import go` for other targets (chapter 15.11): the Go archive is built
/// with the target's GOOS and GOARCH and clang for it, and the program
/// runs where this machine can run it, callbacks from goroutines, channels,
/// errors and panics included. musl targets are refused with the reason.
#[test]
fn go_programs_build_for_other_targets() {
    if !have("go", "version") {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let home = dir.join("home");
    write_tree(
        dir,
        &[
            (
                "dovy.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go-dependencies]\n\"example.com/twice\" = { path = \"go/twice\" }\n",
            ),
            ("go/twice/go.mod", "module example.com/twice\n\ngo 1.22\n"),
            (
                "go/twice/twice.go",
                "// Package twice calls back.\npackage twice\n\nimport (\n\t\"errors\"\n\t\"runtime\"\n\t\"sync\"\n)\n\n// Each calls f from n goroutines and sums.\nfunc Each(n int, f func(int) int) int {\n\tvar wg sync.WaitGroup\n\tvar mu sync.Mutex\n\tt := 0\n\tfor i := 0; i < n; i++ {\n\t\twg.Add(1)\n\t\tgo func() {\n\t\t\tdefer wg.Done()\n\t\t\tv := f(i)\n\t\t\tmu.Lock()\n\t\t\tt += v\n\t\t\tmu.Unlock()\n\t\t}()\n\t}\n\twg.Wait()\n\treturn t\n}\n\n// Count sends 1..n.\nfunc Count(n int) <-chan int {\n\tch := make(chan int)\n\tgo func() {\n\t\tfor i := 1; i <= n; i++ {\n\t\t\tch <- i\n\t\t}\n\t\tclose(ch)\n\t}()\n\treturn ch\n}\n\n// Where names the platform.\nfunc Where() string { return runtime.GOOS + \"/\" + runtime.GOARCH }\n\n// Fail fails.\nfunc Fail() error { return errors.New(\"no\") }\n\n// Boom panics.\nfunc Boom() { panic(\"boom\") }\n",
            ),
            (
                "src/main.dovy",
                "import go \"example.com/twice\"\n\nfun main() {\n    print(twice.Where())\n    print(twice.Each(10) { it * 2 })\n    var t = 0\n    for v in twice.Count(4) {\n        t += v\n    }\n    print(t)\n    match twice.Fail() {\n        Ok(_) -> print(\"ok\")\n        Err(e) -> print(e.message)\n    }\n    print(catchFailure({ twice.Boom() }).isErr())\n}\n",
            ),
        ],
    );
    for t in targets() {
        let exe_name = if t.name.starts_with("windows") { "app.exe" } else { "app" };
        let exe = dir.join(format!("out-{}", t.name)).join(exe_name);
        let Some(o) = build(dir, &home, &t, &[".", "-o", exe.to_str().unwrap()]) else { continue };
        if t.name.ends_with("-musl") {
            assert!(!o.status.success() && stderr(&o).contains("musl does not pass"), "{}: {}", t.name, stderr(&o));
            continue;
        }
        assert!(o.status.success(), "{}: {}", t.name, stderr(&o));
        let (os, arch) = match t.name {
            "linux-arm64" => ("linux", "arm64"),
            "windows-x64-gnu" => ("windows", "amd64"),
            other => panic!("no Go platform for {other}"),
        };
        check_exe(&t, &exe, &format!("{os}/{arch}\n90\n10\nno\ntrue\n"));
    }
}
