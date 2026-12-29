// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C libraries built from source by `dovyc build`
//! (`compiler/src/driver/cbuild.dovy`, roadmap Phase 4 step 5) are checked
//! against `dovy build` (`crates/dovy_cli/src/cbuild.rs`): a project whose
//! `[c-dependencies]` name two Git repositories (CMake with options, and
//! Make) and a source archive (Make). Both compilers must print the same,
//! write the same lock file, build into the same cache directories with
//! the same commands, give programs that print the same, and refuse an
//! archive whose checksum changed with the same message. Either compiler
//! reuses the libraries the other built. A Conan reference and a vcpkg
//! port are compared the same way, where those tools are installed.

#![cfg(unix)]

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build `compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    // One build of `compiler/` at a time: they share its target directory.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let exe = dir.join("dovyc");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .current_dir(root())
        .arg("build")
        .arg(root().join("compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// The runtime library `dovy build` writes beside its objects, for
/// `dovyc` to link with: the directory that holds it.
fn runtime_dir(dir: &Path) -> PathBuf {
    let project = dir.join("runtime");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg("hello.dovy")
        .current_dir(&project)
        .output()
        .expect("runs dovy");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    project.join(".dovy-build")
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn have(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Every path under `dir`, relative, sorted.
fn tree(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            out.push(e.path().strip_prefix(base).unwrap().display().to_string());
            if e.path().is_dir() && !e.path().is_symlink() {
                walk(base, &e.path(), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The build logs of a cache, by directory, with the home directory and
/// CMake's timings taken out.
fn logs(home: &Path) -> Vec<(String, String)> {
    let c = home.join("cache/c");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&c)
        .unwrap()
        .flatten()
        .map(|e| {
            let text = std::fs::read_to_string(e.path().join("build.log")).unwrap_or_default();
            let text: String = text
                .replace(&*home.to_string_lossy(), "HOME")
                .lines()
                .map(|l| match l.find(" done (") {
                    Some(at) => format!("{}\n", &l[..at]),
                    None => format!("{l}\n"),
                })
                .collect();
            (e.file_name().to_string_lossy().into_owned(), text)
        })
        .collect();
    out.sort();
    out
}

/// The C libraries of an optional dependency (chapter 12.7) are built
/// and linked only when a feature brings the dependency in; once pinned,
/// they stay in the lock file whatever the features of a build.
#[test]
fn both_compilers_leave_out_the_c_libraries_of_an_optional_dependency() {
    if !have("git") || !have("make") {
        eprintln!("skipped: git and make are needed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    write_tree(
        &base,
        &[
            ("mul/mul.h", "long mul(long a, long b);\n"),
            ("mul/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            (
                "mul/Makefile",
                "all: libmul.a\nlibmul.a: mul.o\n\tar rcs libmul.a mul.o\nmul.o: mul.c\n\t$(CC) $(CFLAGS) -c mul.c -o mul.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libmul.a $(PREFIX)/lib/\n\tcp mul.h $(PREFIX)/include/\n",
            ),
        ],
    );
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "first"], &["tag", "v1.0.0"]] {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(base.join("mul"))
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
    }
    for side in ["rust", "dovy"] {
        write_tree(
            &base.join(side),
            &[
                (
                    "app/dovy.toml",
                    "[package]\nname = \"app\"\n\n[dependencies]\nopt = { path = \"../opt\", optional = true }\n",
                ),
                (
                    "app/src/main.dovy",
                    "@When(feature = \"opt\")\nimport opt.product\n\n@When(feature = \"opt\")\nfun shown(): String = product()\n\n\
                     @When(not feature(\"opt\"))\nfun shown(): String = \"without\"\n\nfun main() {\n    print(shown())\n}\n",
                ),
                (
                    "opt/dovy.toml",
                    &format!(
                        "[package]\nname = \"opt\"\n\n[c-dependencies]\nmul = {{ git = \"file://{}/mul\", header = \"mul.h\" }}\n",
                        base.display()
                    ),
                ),
                (
                    "opt/src/lib.dovy",
                    "import c \"mul.h\"\n\npub fun product(): String {\n    unsafe {\n        return \"${mul.mul(6, 7)}\"\n    }\n}\n",
                ),
            ],
        );
    }
    // Each compiler builds its project with `features`; what it said,
    // what the program prints and the lock file it leaves.
    let build = |side: &str, features: &[&str]| -> (String, String, String) {
        let exe = base.join(format!("app-{side}"));
        let mut cmd = if side == "rust" {
            let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
            c.args(["build", "-o"]).arg(&exe);
            c
        } else {
            let mut c = Command::new(&dovyc);
            c.args(["build", ".", "-o"])
                .arg(&exe)
                .arg("--std")
                .arg(root().join("std"))
                .arg("--prelude")
                .arg(root().join("crates/dovy_hir/src"))
                .arg("--runtime")
                .arg(&runtime);
            c
        };
        let o = cmd
            .args(features)
            .current_dir(base.join(side).join("app"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join(format!("home-{side}")))
            .output()
            .expect("the compiler runs");
        assert!(o.status.success(), "{side} {features:?}: {}", stderr(&o));
        let said: String = stderr(&o).lines().filter(|l| !l.starts_with("Built ")).map(|l| format!("{l}\n")).collect();
        let ran = Command::new(&exe).output().unwrap();
        let lock = std::fs::read_to_string(base.join(side).join("app/dovy.lock")).unwrap_or_default();
        (said, String::from_utf8_lossy(&ran.stdout).into_owned(), lock)
    };
    let both = |features: &[&str]| -> (String, String, String) {
        let (rust, dovy) = (build("rust", features), build("dovy", features));
        assert_eq!(rust, dovy, "{features:?}: dovy, then dovyc");
        dovy
    };
    // Left out: the library is neither fetched nor built, and not pinned.
    let (said, printed, lock) = both(&[]);
    assert!(
        !said.contains("C library") && printed == "without\n" && !lock.contains("\"mul\""),
        "{said}{printed}{lock}"
    );
    assert!(!base.join("home-dovy/cache/c").exists());
    // Brought in by its feature: built, linked and pinned.
    let (said, printed, pinned) = both(&["--features", "opt"]);
    assert!(said.contains("   Building C library mul (make"), "{said}");
    assert_eq!(printed, "42\n");
    assert!(pinned.contains("kind     = \"c\"\nname     = \"mul\""), "{pinned}");
    // Left out again: the pin stays, and nothing is built.
    let (said, printed, lock) = both(&[]);
    assert!(!said.contains("C library") && printed == "without\n", "{said}{printed}");
    assert_eq!(lock, pinned);
}

#[test]
fn the_dovy_compiler_builds_c_libraries_from_source_as_the_rust_one_does() {
    if !have("git") || !have("cmake") || !have("make") || !have("tar") {
        eprintln!("skipped: git, cmake, make and tar are needed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let makefile = |name: &str| {
        format!(
            "all: lib{name}.a\nlib{name}.a: {name}.o\n\tar rcs lib{name}.a {name}.o\n{name}.o: {name}.c\n\t$(CC) $(CFLAGS) -c {name}.c -o {name}.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp lib{name}.a $(PREFIX)/lib/\n\tcp {name}.h $(PREFIX)/include/\n"
        )
    };
    write_tree(
        &base,
        &[
            (
                "adder/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.10)\nproject(adder C)\nadd_library(adder adder.c)\ntarget_compile_definitions(adder PRIVATE OFFSET=${ADDER_OFFSET})\ninstall(TARGETS adder ARCHIVE DESTINATION lib)\ninstall(FILES adder.h DESTINATION include)\n",
            ),
            ("adder/adder.h", "int adder_add(int a, int b);\n"),
            ("adder/adder.c", "#include \"adder.h\"\nint adder_add(int a, int b) { return a + b + OFFSET; }\n"),
            ("mul/mul.h", "long mul(long a, long b);\n"),
            ("mul/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            ("mul/Makefile", &makefile("mul")),
            ("archive/div-1.0/div.h", "long divide(long a, long b);\n"),
            ("archive/div-1.0/div.c", "#include \"div.h\"\nlong divide(long a, long b) { return a / b; }\n"),
            ("archive/div-1.0/Makefile", &makefile("div")),
        ],
    );
    let git = |dir: &Path, args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
    };
    // `mul` is taken at its newest version tag.
    for (name, tags) in [("adder", &["v1.0.0"][..]), ("mul", &["v0.1.0", "v0.3.0-beta"])] {
        let d = base.join(name);
        git(&d, &["init", "-q"]);
        git(&d, &["add", "-A"]);
        git(&d, &["commit", "-qm", "first"]);
        for t in tags {
            git(&d, &["tag", t]);
        }
    }
    let o = Command::new("tar")
        .args(["czf", "../div-1.0.tar.gz", "div-1.0"])
        .current_dir(base.join("archive"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let manifest = |sum: &str| {
        format!(
            "[package]\nname = \"app\"\n\n[c-dependencies]\nadder = {{ git = \"file://{0}/adder\", tag = \"v1.0.0\", header = \"adder.h\", options = {{ ZLEVEL = true, ADDER_OFFSET = 100 }} }}\nmul = {{ git = \"file://{0}/mul\", header = \"mul.h\" }}\ndiv = {{ url = \"file://{0}/div-1.0.tar.gz\", header = \"div.h\"{sum} }}\n",
            base.display()
        )
    };
    let main = "import c \"adder.h\"\nimport c \"mul.h\"\nimport c \"div.h\"\n\nfun main() {\n    unsafe {\n        print(adder.adder_add(1, 2))\n        print(mul.mul(6, 7))\n        print(div.divide(84, 2))\n    }\n}\n";
    for side in ["rust", "dovy"] {
        write_tree(&base.join(side), &[("dovy.toml", &manifest("")), ("src/main.dovy", main)]);
    }
    let (rust_home, dovy_home) = (base.join("home-rust"), base.join("home-dovy"));
    let with_rust = |home: &Path| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "-o"])
            .arg(base.join("app-rust"))
            .current_dir(base.join("rust"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", home)
            .output()
            .expect("runs dovy")
    };
    let with_dovy = |home: &Path| {
        Command::new(&dovyc)
            .args(["build", ".", "-o"])
            .arg(base.join("app-dovy"))
            .arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(&runtime)
            .current_dir(base.join("dovy"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", home)
            .output()
            .expect("runs dovyc")
    };
    // `dovy build` names what it built; `dovyc build` does not.
    let shown = |o: &Output| -> String {
        stderr(o).lines().filter(|l| !l.starts_with("Built ")).map(|l| format!("{l}\n")).collect()
    };
    let run = |exe: &str| {
        let o = Command::new(base.join(exe)).output().unwrap();
        assert!(o.status.success(), "{exe}: {}", stderr(&o));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };

    let want = with_rust(&rust_home);
    assert!(want.status.success(), "{}", stderr(&want));
    let got = with_dovy(&dovy_home);
    assert!(got.status.success(), "{}", stderr(&got));
    assert_eq!(shown(&want), shown(&got));
    for name in ["adder (cmake", "mul (make", "div (make"] {
        assert!(stderr(&got).contains(&format!("   Building C library {name}, ")), "{}", stderr(&got));
    }
    assert_eq!(run("app-rust"), "103\n42\n42\n");
    assert_eq!(run("app-dovy"), "103\n42\n42\n");
    let lock = std::fs::read_to_string(base.join("dovy/dovy.lock")).unwrap();
    assert_eq!(std::fs::read_to_string(base.join("rust/dovy.lock")).unwrap(), lock);
    assert!(lock.contains("name     = \"mul\"\nsource   = \"git+file://"), "{lock}");
    assert!(lock.contains("tag      = \"v0.1.0\""), "{lock}");
    assert!(lock.contains("source   = \"archive+file://"), "{lock}");
    // The same directories, files and commands.
    assert_eq!(tree(&rust_home.join("cache/c")), tree(&dovy_home.join("cache/c")));
    assert_eq!(tree(&rust_home.join("cache/archives")), tree(&dovy_home.join("cache/archives")));
    assert_eq!(logs(&rust_home), logs(&dovy_home));

    // Pinned by the lock file and cached: nothing is built again, by
    // either compiler, in either cache.
    for (o, what) in [
        (with_dovy(&dovy_home), "dovyc, its own cache"),
        (with_dovy(&rust_home), "dovyc, the Rust compiler's cache"),
        (with_rust(&dovy_home), "dovy, the cache of dovyc"),
    ] {
        assert!(o.status.success(), "{what}: {}", stderr(&o));
        assert!(!stderr(&o).contains("Building"), "{what}: {}", stderr(&o));
    }
    assert_eq!(run("app-dovy"), "103\n42\n42\n");
    assert_eq!(std::fs::read_to_string(base.join("dovy/dovy.lock")).unwrap(), lock);

    // An archive that is not the one required.
    for side in ["rust", "dovy"] {
        let sum = format!(", sha256 = \"{}\"", "0".repeat(64));
        std::fs::write(base.join(side).join("dovy.toml"), manifest(&sum)).unwrap();
    }
    let want = with_rust(&rust_home);
    let got = with_dovy(&dovy_home);
    assert!(!got.status.success());
    assert!(stderr(&got).contains("the archive changed"), "{}", stderr(&got));
    assert_eq!(shown(&want), shown(&got));
    assert_eq!(want.status.code(), got.status.code());
}

/// Build the project in `base/rust` with `dovy` and the same one in
/// `base/dovy` with `dovyc`, each with its own `DOVY_HOME` and then with
/// the other's: the same messages, lock file, cache directories and
/// program, and nothing built twice.
fn compare(base: &Path, envs: &[(&str, PathBuf)], expect: &str, building: &str, pinned: &str) {
    let dovyc = dovyc(base);
    let runtime = runtime_dir(base);
    let (rust_home, dovy_home) = (base.join("home-rust"), base.join("home-dovy"));
    let with_rust = |home: &Path| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "-o"])
            .arg(base.join("app-rust"))
            .current_dir(base.join("rust"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", home)
            .env_remove("CONAN_HOME")
            .envs(envs.iter().map(|(k, v)| (k, v)))
            .output()
            .expect("runs dovy")
    };
    let with_dovy = |home: &Path| {
        Command::new(&dovyc)
            .args(["build", ".", "-o"])
            .arg(base.join("app-dovy"))
            .arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(&runtime)
            .current_dir(base.join("dovy"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", home)
            .env_remove("CONAN_HOME")
            .envs(envs.iter().map(|(k, v)| (k, v)))
            .output()
            .expect("runs dovyc")
    };
    let shown = |o: &Output| -> String {
        stderr(o).lines().filter(|l| !l.starts_with("Built ")).map(|l| format!("{l}\n")).collect()
    };
    let run = |exe: &str| {
        let o = Command::new(base.join(exe)).output().unwrap();
        assert!(o.status.success(), "{exe}: {}", stderr(&o));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let want = with_rust(&rust_home);
    assert!(want.status.success(), "{}", stderr(&want));
    let got = with_dovy(&dovy_home);
    assert!(got.status.success(), "{}", stderr(&got));
    assert_eq!(shown(&want), shown(&got));
    assert!(stderr(&got).contains(building), "{}", stderr(&got));
    assert_eq!(run("app-rust"), expect);
    assert_eq!(run("app-dovy"), expect);
    let lock = std::fs::read_to_string(base.join("dovy/dovy.lock")).unwrap();
    assert_eq!(std::fs::read_to_string(base.join("rust/dovy.lock")).unwrap(), lock);
    assert!(lock.contains(pinned), "{lock}");
    // The same directories of the cache, by their keys.
    let dirs = |home: &Path| -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(home.join("cache/c"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        out.sort();
        out
    };
    assert_eq!(dirs(&rust_home), dirs(&dovy_home));
    for (o, what) in [
        (with_dovy(&dovy_home), "dovyc, its own cache"),
        (with_dovy(&rust_home), "dovyc, the Rust compiler's cache"),
        (with_rust(&dovy_home), "dovy, the cache of dovyc"),
    ] {
        assert!(o.status.success(), "{what}: {}", stderr(&o));
        assert!(!stderr(&o).contains("Building"), "{what}: {}", stderr(&o));
        assert!(!stderr(&o).contains("Unpacking"), "{what}: {}", stderr(&o));
    }
    assert_eq!(run("app-dovy"), expect);
    assert_eq!(std::fs::read_to_string(base.join("dovy/dovy.lock")).unwrap(), lock);
}

const MAIN: &str = "import c \"greet.h\"\n\nfun main() {\n    unsafe {\n        print(greet.greet_level())\n    }\n}\n";

const FAR: &str = "# Generated by `dovy`: the exact version of every dependency. Commit it.\n\n[[foreign]]\nkind     = \"c\"\nname     = \"far\"\nsource   = \"archive+file:///far.zip\"\nsha256   = \"sha256:0000\"\n";

/// Archives of a built library (`build = "none"`, chapter 12.11), as
/// `.tar.xz` and `.zip`: unpacked, and nothing is built.
#[test]
fn both_compilers_take_c_libraries_that_are_built() {
    if !have("cc") || !have("ar") || !have("tar") || !have("xz") || Command::new("zip").arg("-v").output().is_err() {
        eprintln!("skipped: cc, ar, tar, xz and zip are needed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let mut lines = String::new();
    for (name, pack) in [("mul", ["tar", "cJf", "../mul-1.0.tar.xz"]), ("add", ["zip", "-qr", "../add-1.0.zip"])] {
        let at = base.join("made").join(format!("{name}-1.0"));
        let sign = if name == "mul" { "*" } else { "+" };
        write_tree(
            &at,
            &[
                (&format!("include/{name}.h"), &format!("long {name}_of(long a, long b);\n")),
                ("lib/README", "The library.\n"),
                (&format!("{name}.c"), &format!("long {name}_of(long a, long b) {{ return a {sign} b; }}\n")),
            ],
        );
        let run = |program: &str, args: &[&str], dir: &Path| {
            let o = Command::new(program).args(args).current_dir(dir).output().unwrap();
            assert!(o.status.success(), "{program}: {}", stderr(&o));
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        run("cc", &["-c", "-fPIC", &format!("{name}.c"), "-o", "x.o"], &at);
        run("ar", &["rcs", &format!("lib/lib{name}.a"), "x.o"], &at);
        run(pack[0], &[pack[1], pack[2], &format!("{name}-1.0")], &base.join("made"));
        let file = base.join(pack[2].trim_start_matches("../"));
        let sum = run("shasum", &["-a", "256", file.to_str().unwrap()], &base);
        lines += &format!(
            "{name} = {{ url = \"file://{}\", sha256 = \"{}\", header = \"{name}.h\", build = \"none\" }}\n",
            file.display(),
            &sum[..64]
        );
    }
    let main = "import c \"mul.h\"\nimport c \"add.h\"\n\nfun main() {\n    unsafe {\n        print(mul.mul_of(6, 7))\n        print(add.add_of(6, 7))\n    }\n}\n";
    for side in ["rust", "dovy"] {
        // One for a system that this is not, whose pin stays.
        let other =
            "far = { url = \"file:///far.zip\", sha256 = \"0\", build = \"none\", targets = [\"android-arm64\"] }\n"
                .replace("\"0\"", &format!("\"{}\"", "0".repeat(64)));
        let manifest = format!("[package]\nname = \"app\"\n\n[c-dependencies]\n{lines}{other}");
        write_tree(&base.join(side), &[("dovy.toml", &manifest), ("src/main.dovy", main), ("dovy.lock", FAR)]);
    }
    compare(&base, &[], "42\n13\n", "   Unpacking C library mul (", FAR.split_once("[[foreign]]\n").unwrap().1);
    let lock = std::fs::read_to_string(base.join("dovy/dovy.lock")).unwrap();
    assert!(lock.contains("name     = \"mul\"\nsource   = \"archive+file://"), "{lock}");
    // What may be damaged is not taken without its checksum.
    for side in ["rust", "dovy"] {
        let manifest =
            "[package]\nname = \"app\"\n\n[c-dependencies]\nmul = { url = \"file:///mul.zip\", build = \"none\" }\n";
        std::fs::write(base.join(side).join("dovy.toml"), manifest).unwrap();
    }
    let o = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").current_dir(base.join("rust")).output().unwrap();
    assert!(
        stderr(&o).contains("is for an archive of a built library, given by `url` and its `sha256`"),
        "{}",
        stderr(&o)
    );
}

/// A Conan reference (chapter 12.11): a recipe exported into the cache
/// each compiler gives Conan, with an option, pinned by its revision.
#[test]
fn the_dovy_compiler_takes_c_libraries_from_conan_as_the_rust_one_does() {
    if !have("conan") || !have("cmake") {
        eprintln!("skipped: conan and cmake are needed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    write_tree(
        &base,
        &[
            (
                "recipe/conanfile.py",
                "from conan import ConanFile\nfrom conan.tools.cmake import CMake, cmake_layout\n\nclass Greet(ConanFile):\n    name = \"greet\"\n    version = \"1.2.0\"\n    settings = \"os\", \"arch\", \"compiler\", \"build_type\"\n    options = {\"shared\": [True, False], \"fPIC\": [True, False], \"excited\": [True, False]}\n    default_options = {\"shared\": False, \"fPIC\": True, \"excited\": False}\n    exports_sources = \"CMakeLists.txt\", \"src/*\"\n    generators = \"CMakeToolchain\"\n\n    def configure(self):\n        self.settings.rm_safe(\"compiler.libcxx\")\n        self.settings.rm_safe(\"compiler.cppstd\")\n\n    def layout(self):\n        cmake_layout(self)\n\n    def build(self):\n        cmake = CMake(self)\n        cmake.configure(variables={\"EXCITED\": \"1\" if self.options.excited else \"0\"})\n        cmake.build()\n\n    def package(self):\n        CMake(self).install()\n\n    def package_info(self):\n        self.cpp_info.libs = [\"greet\"]\n",
            ),
            (
                "recipe/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.15)\nproject(greet C)\nadd_library(greet src/greet.c)\ntarget_compile_definitions(greet PRIVATE EXCITED=${EXCITED})\ninstall(TARGETS greet ARCHIVE DESTINATION lib)\ninstall(FILES src/greet.h DESTINATION include)\n",
            ),
            ("recipe/src/greet.h", "int greet_level(void);\n"),
            ("recipe/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return EXCITED ? 11 : 1; }\n"),
        ],
    );
    let manifest = "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { conan = \"greet/1.2.0\", header = \"greet.h\", options = { excited = true } }\n";
    for side in ["rust", "dovy"] {
        write_tree(&base.join(side), &[("dovy.toml", manifest), ("src/main.dovy", MAIN)]);
    }
    // Exported once and copied, so that both caches hold the recipe with
    // the same time, which is part of what pins it.
    let conan_home = base.join("home-rust/cache/conan");
    for args in [&["profile", "detect"][..], &["remote", "disable", "*"], &["export", "."]] {
        let o = Command::new("conan")
            .args(args)
            .current_dir(base.join("recipe"))
            .env("CONAN_HOME", &conan_home)
            .output()
            .unwrap();
        assert!(o.status.success(), "conan {args:?}: {}", stderr(&o));
    }
    std::fs::create_dir_all(base.join("home-dovy/cache")).unwrap();
    let o = Command::new("cp").arg("-R").arg(&conan_home).arg(base.join("home-dovy/cache/conan")).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    compare(
        &base,
        &[],
        "11\n",
        "   Building C library greet (Conan, greet/1.2.0)",
        "source   = \"conan\"\nversion  = \"1.2.0\"\nrequires = [\n    \"greet/1.2.0#",
    );
}

/// A vcpkg port (chapter 12.11): an overlay port with its sources beside
/// it, pinned by the registry's baseline. Runs where `VCPKG_ROOT` names a
/// bootstrapped vcpkg.
#[test]
fn the_dovy_compiler_takes_c_libraries_from_vcpkg_as_the_rust_one_does() {
    let Some(vcpkg) = std::env::var_os("VCPKG_ROOT").map(PathBuf::from).filter(|r| r.join("vcpkg").is_file()) else {
        eprintln!("skipped: VCPKG_ROOT does not name a bootstrapped vcpkg");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    write_tree(
        &base,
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
            ("ports/greet/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return 7; }\n"),
        ],
    );
    let manifest =
        "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { vcpkg = \"greet\", header = \"greet.h\" }\n";
    for side in ["rust", "dovy"] {
        write_tree(&base.join(side), &[("dovy.toml", manifest), ("src/main.dovy", MAIN)]);
    }
    compare(
        &base,
        &[("VCPKG_ROOT", vcpkg), ("VCPKG_OVERLAY_PORTS", base.join("ports"))],
        "7\n",
        "   Building C library greet (vcpkg, greet)",
        "source   = \"vcpkg\"\nversion  = \"1.2.0\"\nbaseline = \"",
    );
}

/// Archives over `https://` are downloaded by `dovyc` with the standard
/// library's HTTP client, as `dovy` downloads them: the same bytes (a
/// release file reached through a redirect, refused for its checksum with
/// the same message) and the same refusal of a missing file. Skipped
/// without the network.
#[test]
fn archives_download_over_https_as_dovy_does() {
    let reachable = Command::new("curl")
        .args(["-sfI", "--max-time", "10", "https://github.com"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !reachable {
        eprintln!("skipped: github.com cannot be reached");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let release = "https://github.com/astral-sh/python-build-standalone/releases/download/20241016";
    for (case, url) in
        [("redirected", format!("{release}/SHA256SUMS")), ("missing", format!("{release}/no-such-file.tar.gz"))]
    {
        let manifest = format!(
            "[package]\nname = \"app\"\n\n[c-dependencies]\nlib = {{ url = \"{url}\", header = \"lib.h\", sha256 = \"{}\" }}\n",
            "0".repeat(64)
        );
        for side in ["rust", "dovy"] {
            write_tree(
                &base.join(case).join(side),
                &[("dovy.toml", &manifest), ("src/main.dovy", "fun main() {\n}\n")],
            );
        }
        let want = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "-o"])
            .arg(base.join("app-rust"))
            .current_dir(base.join(case).join("rust"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join("home-rust"))
            .output()
            .unwrap();
        let got = Command::new(&dovyc)
            .args(["build", ".", "-o"])
            .arg(base.join("app-dovy"))
            .arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(&runtime)
            .current_dir(base.join(case).join("dovy"))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join("home-dovy"))
            .output()
            .unwrap();
        assert!(!got.status.success(), "{case}");
        assert_eq!(stderr(&want), stderr(&got), "{case}");
        let expected = if case == "missing" { "the server answered 404 Not Found" } else { "the archive changed" };
        assert!(stderr(&got).contains(expected), "{case}: {}", stderr(&got));
    }
    // The same bytes in the same place of each cache.
    assert_eq!(tree(&base.join("home-rust/cache/archives")), tree(&base.join("home-dovy/cache/archives")));
}

/// `dovy add --c` and `dovy remove --c` (12.4): an installed library found
/// through pkg-config, one built from Git, and what cannot be added, which
/// leaves the project as it was.
#[test]
fn both_compilers_add_and_remove_a_c_library() {
    if !have("git") || !have("make") || !have("clang") || !have("pkg-config") {
        eprintln!("skipped: git, make, clang and pkg-config are needed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let exe = dovyc(&base);
    let pc = format!(
        "prefix={}/wave\nName: wave\nDescription: waves\nVersion: 1.4\nCflags: -I${{prefix}}/include\nLibs: -L${{prefix}}/lib -lwave\n",
        base.display()
    );
    write_tree(
        &base,
        &[
            ("wave/pc/libwave.pc", pc.as_str()),
            ("wave/include/wave.h", "int wave(void);\n"),
            ("mul/mul.h", "long mul(long a, long b);\n"),
            ("mul/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            (
                "mul/Makefile",
                "libmul.a: mul.c\n\t$(CC) $(CFLAGS) -c mul.c -o mul.o\n\tar rcs libmul.a mul.o\ninstall: libmul.a\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libmul.a $(PREFIX)/lib/\n\tcp mul.h $(PREFIX)/include/\n",
            ),
        ],
    );
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "first"], &["tag", "v0.2.0"]] {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(base.join("mul"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", stderr(&o));
    }
    let url = format!("file://{}/mul", base.display());
    let mut all = Vec::new();
    for (side, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let app = base.join(side);
        let manifest = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n";
        write_tree(&app, &[("dovy.toml", manifest), ("src/main.dovy", "fun main() {\n    print(1)\n}\n")]);
        let read = |f: &str| std::fs::read_to_string(app.join(f)).unwrap_or_default();
        let mut seen = Vec::new();
        let mut step = |args: &[&str]| {
            let o = Command::new(&program)
                .args(args)
                .current_dir(&app)
                .env("PWD", &app)
                .env("NO_COLOR", "1")
                .env("DOVY_HOME", base.join(format!("home-{side}")))
                .env("PKG_CONFIG_PATH", base.join("wave/pc"))
                .output()
                .unwrap();
            seen.push((args.join(" "), o.status.success(), stderr(&o), read("dovy.toml"), read("dovy.lock")));
            (o.status.success(), stderr(&o))
        };
        let wave = step(&["add", "--c", "libwave@1.2"]);
        assert!(wave.0 && wave.1.contains("use      import c \"wave.h\""), "{side}: {wave:?}");
        let line = "libwave = { system = \"libwave\", version = \"1.2\", header = \"wave.h\" }";
        assert!(read("dovy.toml").contains(line), "{side}: {}", read("dovy.toml"));
        let mul = step(&["add", "--c", "--git", &url]);
        assert!(mul.0 && mul.1.contains("Added c mul, from Git, v0.2.0"), "{side}: {mul:?}");
        assert!(read("dovy.lock").contains("commit"), "{side}: {}", read("dovy.lock"));
        let before = (read("dovy.toml"), read("dovy.lock"));
        for args in [
            &["add", "--c", "libwave"][..],
            &["add", "c:nosuchlib"],
            &["add", "--c", "zstd/1.5.6", "--vcpkg"],
            &["add", "--c", "wave2@1", "--vcpkg"],
            &["add", "--c", "math", "--header", "nosuch.h"],
            &["add", "json", "--vcpkg"],
            &["remove", "--c", "other"],
        ] {
            let failed = step(args);
            assert!(!failed.0, "{side}: {args:?} {}", failed.1);
            assert_eq!((read("dovy.toml"), read("dovy.lock")), before, "{side}: {args:?}");
        }
        assert!(step(&["remove", "--c", "mul"]).0 && !read("dovy.lock").contains("mul"), "{side}");
        assert!(step(&["remove", "--c", "libwave"]).0 && !read("dovy.toml").contains("wave"), "{side}");
        all.push(seen);
    }
    for (a, b) in all[0].iter().zip(&all[1]) {
        assert_eq!(a, b);
    }
}
