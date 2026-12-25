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

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TARGET: &str = "linux-arm64";

fn root() -> PathBuf {
    paths::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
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

/// `text` without the times of a test run and with `side` named `SIDE`.
fn plain(text: &str, side: &Path) -> String {
    let text = text.replace(&*side.to_string_lossy(), "SIDE");
    let mut out = String::new();
    for line in text.lines() {
        let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
        for i in 0..words.len() {
            let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || c == '.');
            let next = words.get(i + 1).map(|w| w.trim_end_matches([',', ')']).to_string());
            if digits(&words[i]) && matches!(next.as_deref(), Some("ms" | "s")) {
                words[i] = "N".into();
            }
        }
        out.push_str(&words.join(" "));
        out.push('\n');
    }
    out
}

/// `dovy test --target` (19.12): the tests of a project built for another
/// machine and run through its runner program, which is the environment's,
/// the manifest's or qemu found on the `PATH`; `--no-run` builds them
/// only. The two compilers give the same reports.
#[test]
fn tests_are_built_and_run_for_another_machine() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let Some((_, runtime)) = hello(dir) else { return };
    let exe = dovyc(dir);
    let manifest = "[package]\nname = \"calc\"\nversion = \"0.1.0\"\n";
    let files = [
        (
            "src/main.dovy",
            "const MACHINE: String = Target.os() + \"-\" + Target.arch()\n\npub fun twice(x: Int): Int = x * 2\n\npub fun machine(): String = MACHINE\n\nfun main() {\n    print(twice(21))\n}\n",
        ),
        (
            "src/calc_test.dovy",
            "test \"twice doubles\" {\n    assert twice(2) == 4\n}\n\ntest \"the tests run for the target\" {\n    assert machine() == \"linux-arm64\"\n}\n\ntest \"one fails\" {\n    print(\"built for ${machine()}\")\n    assert twice(2) == 5\n}\n",
        ),
    ];
    let sides = [dir.join("by-dovy"), dir.join("by-dovyc")];
    for side in &sides {
        write_tree(side, &files);
    }
    // One run of each compiler with the same manifest, arguments and
    // environment: the reports, without times and directories.
    let both = |toml: &str, args: &[&str], env: &[(&str, &str)]| -> (bool, String, String) {
        let mut reports = Vec::new();
        for (i, side) in sides.iter().enumerate() {
            std::fs::write(side.join("dovy.toml"), toml).unwrap();
            let mut c = if i == 0 { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&exe) };
            c.arg("test").args(args).current_dir(side).env("NO_COLOR", "1").env("DOVY_HOME", dir.join("home"));
            if i == 1 {
                c.env("DOVY_STD", root().join("std"))
                    .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"))
                    .env("DOVY_RUNTIME_DIR", &runtime);
            }
            c.env_remove("DOVY_TEST_RUNNER");
            for (k, v) in env {
                c.env(k, v);
            }
            let o = c.output().expect("the compiler runs");
            reports.push((o.status.success(), plain(&stdout(&o), side), plain(&stderr(&o), side)));
        }
        assert_eq!(reports[0], reports[1], "`test {args:?}` differs between dovy and dovyc");
        reports.remove(0)
    };
    let target = ["--target", TARGET];

    // Built only: a program for the target, and no runner program needed.
    let (ok, _, err) = both(manifest, &["--target", TARGET, "--no-run"], &[("DOVY_TEST_RUNNER", "")]);
    assert!(ok, "{err}");
    assert_eq!(err.trim_end().lines().last(), Some("Built SIDE/target/test/linux-arm64/calc_test"), "{err}");
    let built = sides[0].join("target/test/linux-arm64/calc_test");
    let bytes = std::fs::read(&built).unwrap();
    assert!(bytes.starts_with(b"\x7fELF") && bytes[18] == 183, "{} is not a program for {TARGET}", built.display());

    // The manifest names the program that runs them, which gets the
    // runner's path last. One that runs no test fails the run.
    let fake = "[target.linux-arm64]\nrunner = [\"sh\", \"-c\", \"echo through $0 ${1##*/}\", \"the-runner\"]\n";
    let (ok, out, err) = both(&format!("{manifest}\n{fake}"), &target, &[]);
    assert!(!ok && out.is_empty(), "{out}{err}");
    assert!(err.contains("output of the tests:\nthrough the-runner calc_test\n"), "{err}");
    assert!(
        err.contains("before finishing: \"twice doubles\", \"the tests run for the target\", \"one fails\""),
        "{err}"
    );
    // The environment's comes before the manifest's.
    let (ok, _, err) =
        both(&format!("{manifest}\n{fake}"), &target, &[("DOVY_TEST_RUNNER", "echo from the environment")]);
    assert!(!ok && err.contains("from the environment SIDE/target/test/linux-arm64/calc_test"), "{err}");
    // A runner that is not written as one, and a key that is not one.
    let (ok, _, err) = both(&format!("{manifest}\n[target.linux-arm64]\nrunner = 5\n"), &target, &[]);
    assert!(!ok && err.contains("[target.linux-arm64] runner is the program that runs what is built for"), "{err}");
    let (ok, _, err) = both(&format!("{manifest}\n[target.linux-arm64]\nlinker = \"ld\"\n"), &target, &[]);
    assert!(!ok && err.contains("[target.linux-arm64]: unknown key `linker`"), "{err}");
    // No runner program at all: said before anything is built.
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        // A `PATH` with every program of this one but qemu.
        let without = dir.join("without-qemu");
        std::fs::create_dir_all(&without).unwrap();
        for d in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let name = e.file_name();
                if !name.to_string_lossy().starts_with("qemu-aarch64") && !without.join(&name).exists() {
                    let _ = std::os::unix::fs::symlink(e.path(), without.join(&name));
                }
            }
        }
        let (ok, _, err) = both(manifest, &target, &[("PATH", without.to_str().unwrap())]);
        assert!(!ok, "{err}");
        assert!(
            err.contains("the tests built for linux-arm64 do not run on this machine (linux-x64)")
                && err.contains("(qemu-aarch64 or qemu-aarch64-static is not installed)")
                && err.contains("`[target.linux-arm64]` then `runner = \"...\"`"),
            "{err}"
        );
    }

    // Under qemu, found on the `PATH`: the target's tests really run.
    if !["qemu-aarch64", "qemu-aarch64-static"].into_iter().any(|q| have(q, "--version")) {
        eprintln!("the tests for {TARGET} were not run: no qemu-aarch64 here");
        return;
    }
    for extra in [&[][..], &["--release"][..]] {
        let mut args = target.to_vec();
        args.extend_from_slice(extra);
        let (ok, out, err) = both(manifest, &args, &[]);
        assert!(!ok && out.is_empty(), "{out}{err}");
        assert!(err.contains("FAIL test \"one fails\" (src/calc_test.dovy,"), "{err}");
        assert!(err.contains("output of the tests:\nbuilt for linux-arm64\n"), "{err}");
        assert!(err.contains("test result: FAILED. 2 passed, 1 failed; N s"), "{err}");
    }
    let junit = std::fs::read_to_string(sides[1].join("target/test/linux-arm64/junit.xml")).unwrap();
    assert!(junit.contains("tests=\"3\"") && junit.contains("failures=\"1\""), "{junit}");
    let (ok, _, err) = both(manifest, &["--target", TARGET, "twice doubles", "--coverage"], &[]);
    assert!(ok && err.contains("test result: ok. 1 passed, 0 failed, 2 filtered out"), "{err}");
    assert!(sides[1].join("target/test/linux-arm64/lcov.info").is_file());
}
