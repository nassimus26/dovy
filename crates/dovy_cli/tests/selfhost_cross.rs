// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for another machine by the compiler written in Dovy
//! (`dovyc build --target`, chapter 23.4), against `dovy build --target`:
//! a program for 64-bit Arm Linux that says what it was built for, and a
//! project whose C libraries are built from Git and an archive with CMake,
//! Make and `configure` for the target and read through `import c`. Both
//! compilers give programs that print the same, say the same while
//! building, and write the same lock file.
//!
//! The test runs when this `dovy` carries the target's runtime (built
//! with `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu`) and clang, lld
//! and the target's sysroot are installed; the programs are run when
//! `qemu-aarch64` is there.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TARGET: &str = "linux-arm64";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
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

/// Build `compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    // Two builds of `compiler/` at once write the same objects.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let exe = dir.join("dovyc");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}{}", stdout(&out), stderr(&out));
    exe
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

/// A program built for the target by `dovy`, and the directory of the
/// target's runtime library beside its objects; None, after saying why,
/// when this `dovy` or this machine cannot build for the target.
fn hello(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let project = dir.join("hello");
    write_tree(
        &project,
        &[(
            "hello.dovy",
            "const OS: String = Target.os()\nconst ARCH: String = Target.arch()\n\nfun main() {\n    print(\"built for $OS $ARCH\")\n    print([3, 1, 2].sorted())\n    sleep(1ms)\n    comptime if Target.arch() == \"arm64\" {\n        print(\"arm\")\n    } else {\n        print(\"other\")\n    }\n}\n",
        )],
    );
    let o = dovy(&project, &dir.join("home"), &["build", "--target", TARGET, "hello.dovy"]);
    let e = stderr(&o);
    if !o.status.success()
        && (e.contains("carries the runtime for") || e.contains("needs LLVM") || e.contains("no sysroot"))
    {
        eprintln!("skipped {TARGET}: {}", e.trim());
        return None;
    }
    assert!(o.status.success(), "{e}");
    Some((project.join(TARGET).join("hello"), project.join(".dovy-build").join(TARGET)))
}

/// What a program for the target prints, when `qemu-aarch64` can run it.
fn run(exe: &Path) -> Option<String> {
    let bytes = std::fs::read(exe).unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
    assert!(bytes.starts_with(b"\x7fELF") && bytes[18] == 183, "{} is not a program for {TARGET}", exe.display());
    let qemu = ["qemu-aarch64", "qemu-aarch64-static"].into_iter().find(|q| have(q, "--version"))?;
    let o = Command::new(qemu).args(["-L", "/usr/aarch64-linux-gnu"]).arg(exe).output().unwrap();
    assert!(o.status.success(), "{}: {}", exe.display(), stderr(&o));
    Some(stdout(&o))
}

/// A program for another machine: what `Target.os()` and `Target.arch()`
/// say there, in constants and in `comptime if`, in a dev build and in a
/// release build; and the refusals for a target that does not exist or
/// that this compiler cannot build for.
#[test]
fn dovyc_builds_programs_for_another_machine_as_dovy_does() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let Some((by_dovy, runtime)) = hello(dir) else { return };
    let exe = dovyc(dir);
    let source = dir.join("hello/hello.dovy");
    let build = |extra: &[&str], out: &Path, target: &str| {
        Command::new(&exe)
            .arg("build")
            .arg(&source)
            .args(["--target", target])
            .args(extra)
            .arg("-o")
            .arg(out)
            .env("DOVY_STD", root().join("std"))
            .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"))
            .env("DOVY_RUNTIME_DIR", &runtime)
            .env("DOVY_HOME", dir.join("home-dovyc"))
            .output()
            .expect("runs dovyc")
    };
    let expected = run(&by_dovy);
    if let Some(e) = &expected {
        assert_eq!(e, "built for linux arm64\n[1, 2, 3]\narm\n");
    }
    for extra in [&[][..], &["--release"][..]] {
        let out = dir.join(format!("hello-dovyc{}", extra.len()));
        let o = build(extra, &out, TARGET);
        assert!(o.status.success(), "dovyc build --target {TARGET} {extra:?}: {}", stderr(&o));
        assert_eq!(run(&out), expected, "{extra:?}");
    }
    // The full triple names the target too.
    let out = dir.join("hello-triple");
    let o = build(&[], &out, "aarch64-unknown-linux-gnu");
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(run(&out), expected);
    let o = build(&[], &out, "plan9-x64");
    let by_dovy = dovy(&dir.join("hello"), &dir.join("home"), &["build", "--target", "plan9-x64", "hello.dovy"]);
    assert!(!o.status.success() && stderr(&o).contains("unknown target `plan9-x64`"), "{}", stderr(&o));
    assert_eq!(stderr(&o), stderr(&by_dovy));
    let o = build(&[], &out, "wasm32-wasi");
    assert!(!o.status.success() && stderr(&o).contains("WebAssembly targets"), "{}", stderr(&o));
}

/// The C libraries of a project, built from Git with CMake, from an
/// archive with Make and with `configure`, all for the target, with the
/// project's `import c` reading the target's headers: the same build
/// messages, lock file and program as `dovy` gives.
#[test]
fn dovyc_builds_c_libraries_for_another_machine_as_dovy_does() {
    if !have("git", "--version") || !have("cmake", "--version") || !have("make", "--version") {
        eprintln!("skipped: git, cmake and make are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root_dir = std::fs::canonicalize(tmp.path()).unwrap();
    let dir = root_dir.as_path();
    let Some((_, runtime)) = hello(dir) else { return };
    let exe = dovyc(dir);
    let git = |at: &Path, args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(at)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
    };
    write_tree(
        dir,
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
        ],
    );
    let configure = dir.join("neg/configure");
    let mut perms = std::fs::metadata(&configure).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&configure, perms).unwrap();
    for repo in ["adder", "neg"] {
        git(&dir.join(repo), &["init", "-q"]);
        git(&dir.join(repo), &["add", "-A"]);
        git(&dir.join(repo), &["commit", "-qm", "first"]);
        git(&dir.join(repo), &["tag", "v1.0.0"]);
    }
    let o = Command::new("tar").args(["czf", "mul-1.0.tar.gz", "mul-1.0"]).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let url = |p: &str| format!("file://{}", dir.join(p).display());
    let manifest = format!(
        "[package]\nname = \"app\"\n\n[c-dependencies]\nadder = {{ git = \"{}\", tag = \"v1.0.0\", header = \"adder.h\" }}\nmul = {{ url = \"{}\", header = \"mul.h\" }}\nneg = {{ git = \"{}\", tag = \"v1.0.0\", header = \"neg.h\" }}\n",
        url("adder"),
        url("mul-1.0.tar.gz"),
        url("neg")
    );
    let main = "import c \"adder.h\"\nimport c \"mul.h\"\nimport c \"neg.h\"\n\nfun main() {\n    unsafe {\n        print(adder.adder_add(1, 2))\n        print(mul.mul(6, 7))\n        print(neg.neg(5))\n    }\n}\n";
    let mut results = Vec::new();
    for who in ["rust", "dovy"] {
        let app = dir.join(format!("app-{who}"));
        write_tree(&app, &[("dovy.toml", manifest.as_str()), ("src/main.dovy", main)]);
        let home = dir.join(format!("home-{who}"));
        let out = app.join("target").join(TARGET).join("dev").join("app");
        let o = if who == "rust" {
            dovy(&app, &home, &["build", "--target", TARGET])
        } else {
            Command::new(&exe)
                .args(["build", ".", "--target", TARGET, "-o"])
                .arg(&out)
                .current_dir(&app)
                .env("PWD", &app)
                .env("DOVY_HOME", &home)
                .env("DOVY_STD", root().join("std"))
                .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", &runtime)
                .output()
                .expect("runs dovyc")
        };
        assert!(o.status.success(), "{who}: {}", stderr(&o));
        let text = stderr(&o);
        let said: Vec<String> = text.lines().filter(|l| l.contains("Building C library")).map(str::to_string).collect();
        let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap_or_default();
        results.push((said, lock, run(&out)));
    }
    assert_eq!(results[0], results[1], "`dovy` (left) and `dovyc` (right) differ");
    let (said, lock, printed) = &results[0];
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said.iter().all(|l| l.ends_with(&format!(", for {TARGET})"))), "{said:?}");
    assert!(lock.contains("name   = \"adder\"") || lock.contains("adder"), "{lock}");
    if let Some(p) = printed {
        // A pointer and `long` have 8 bytes each on the target.
        assert_eq!(p, "19\n42\n-5\n");
    }
}
