// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The Python environments of the compiler written in Dovy
//! (`src/compiler/src/driver/pyenv.dovy`, roadmap Phase 4 step 5) against this
//! compiler's (`python.rs`): for a project with `[python-dependencies]`
//! from a local index and one with a pinned `[python] version` from a local
//! directory of interpreters, `dovyc unit` must write the same lock file,
//! the same environment under `target/python` (its marker and requirements
//! file, and the same files), unpack the same interpreter into `dovy`'s
//! cache and generate the same `python` package as `dovy unit`, and fail
//! with the same messages. A program built by `dovyc` finds the packages.
//! Skipped where no Python 3.12 or newer with `python3-config` is
//! installed.

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Whether Python 3.12 or newer with `python3-config` is installed.
fn python() -> bool {
    if cfg!(windows) {
        eprintln!("skipped: the environments are compared on Unix");
        return false;
    }
    let config = std::env::var("DOVY_PYTHON_CONFIG").unwrap_or_else(|_| "python3-config".into());
    let ok = Command::new(&config).arg("--ldflags").output().is_ok_and(|o| o.status.success())
        && Command::new(interpreter())
            .args(["-c", "import sys, venv; sys.exit(0 if sys.version_info >= (3, 12) else 1)"])
            .status()
            .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("skipped: no Python 3.12 or newer with python3-config");
    }
    ok
}

fn interpreter() -> String {
    std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into())
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    // Two builds of `src/compiler/` at once write the same objects.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let exe = dir.join("dovyc");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("src/compiler"))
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

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

/// The `error: ` lines a run printed, and what follows them.
fn message(out: &Output) -> String {
    let all = text(out);
    match all.find("error: ") {
        Some(i) => all[i..].trim_end().to_string(),
        None => all.trim_end().to_string(),
    }
}

/// Every path under `dir`, relative to it, with the text of the files
/// `read` names (by file name); pip's own packages and bytecode are left
/// out, which the two make alike.
fn listing(dir: &Path, read: &[&str]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(dir).unwrap().to_string_lossy().to_string();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "__pycache__" || rel.contains("/site-packages/pip") || rel.contains("/bin/") {
                continue;
            }
            let link = entry.file_type().is_ok_and(|t| t.is_symlink());
            if path.is_dir() && !link {
                todo.push(path);
                out.push((format!("{rel}/"), String::new()));
            } else {
                let body = if read.contains(&name.as_str()) {
                    std::fs::read_to_string(&path).unwrap_or_default()
                } else {
                    String::new()
                };
                out.push((rel, body));
            }
        }
    }
    out.sort();
    out
}

/// What one compiler did to a project: its output, the lock file, the
/// environment under `target/python`, `dovy`'s home and the unit's files.
#[derive(Debug, PartialEq)]
struct Run {
    ok: bool,
    message: String,
    lock: Option<String>,
    env: Vec<(String, String)>,
    home: Vec<(String, String)>,
    unit: Vec<(String, String)>,
}

/// Run `dovy unit` (`rust`) or `dovyc unit` on `project`, from the state
/// `prepare` leaves: each run starts with the same lock file and the same
/// `target/` and `dovy`'s home as `prepare` makes them.
fn run(exe: Option<&Path>, project: &Path, home: &Path, env: &[(&str, String)], out: &Path) -> Run {
    let _ = std::fs::remove_dir_all(out);
    let mut cmd = match exe {
        None => {
            let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
            c.arg("unit").arg(".").arg(out);
            c
        }
        Some(exe) => {
            let mut c = Command::new(exe);
            c.arg("unit").arg(root().join("src/std")).arg(".").arg(out);
            c
        }
    };
    cmd.current_dir(project).env("PWD", project).env("NO_COLOR", "1").env("DOVY_HOME", home);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let o = cmd.output().expect("runs the compiler");
    let unit = listing(&out.join("files"), &[])
        .into_iter()
        .map(|(rel, _)| {
            let body = std::fs::read_to_string(out.join("files").join(&rel)).unwrap_or_default();
            (rel, body)
        })
        .collect();
    Run {
        ok: o.status.success(),
        message: if o.status.success() { String::new() } else { message(&o) },
        lock: std::fs::read_to_string(project.join("dovy.lock")).ok(),
        env: listing(&project.join("target/python"), &["dovy-installed", "dovy-requirements.txt"]),
        home: listing(home, &[".dovy-unpacked"]),
        unit,
    }
}

/// Run both compilers from the same starting state, which `reset` makes,
/// and say how they differ.
fn compare(exe: &Path, project: &Path, home: &Path, env: &[(&str, String)], scratch: &Path, reset: &dyn Fn()) -> Run {
    reset();
    let rust = run(None, project, home, env, &scratch.join("rust"));
    reset();
    let dovy = run(Some(exe), project, home, env, &scratch.join("dovy"));
    if rust != dovy {
        let show = |name: &str, a: &dyn std::fmt::Debug, b: &dyn std::fmt::Debug| {
            let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
            if a != b {
                let line = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(0);
                eprintln!(
                    "{name} line {}:\n  rust: {}\n  dovy: {}",
                    line + 1,
                    a.lines().nth(line).unwrap_or("<end>"),
                    b.lines().nth(line).unwrap_or("<end>")
                );
            }
        };
        show("status", &(rust.ok, &rust.message), &(dovy.ok, &dovy.message));
        show("lock", &rust.lock, &dovy.lock);
        show("environment", &rust.env, &dovy.env);
        show("home", &rust.home, &dovy.home);
        show("unit", &rust.unit, &dovy.unit);
        panic!("dovy and dovyc differ on {}", project.display());
    }
    dovy
}

/// A wheel of one module, `greet`, in a directory pip reads as an index.
const MAKE_WHEEL: &str = r#"import zipfile, os, hashlib, base64, sys
root = sys.argv[1]
os.makedirs(os.path.join(root, "greet"), exist_ok=True)
files = {
    "greet/__init__.py": "def hello(name):\n    return 'hello ' + name\n__version__ = '1.0'\n",
    "greet-1.0.dist-info/METADATA": "Metadata-Version: 2.1\nName: greet\nVersion: 1.0\n",
    "greet-1.0.dist-info/WHEEL": "Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
}
rec = []
with zipfile.ZipFile(os.path.join(root, "greet", "greet-1.0-py3-none-any.whl"), "w") as z:
    for n, t in files.items():
        z.writestr(n, t)
        h = base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
        rec.append(f"{n},sha256={h},{len(t)}")
    rec.append("greet-1.0.dist-info/RECORD,,")
    z.writestr("greet-1.0.dist-info/RECORD", "\n".join(rec) + "\n")
"#;

/// The module reached both ways: through the `python` package, and
/// imported untyped with `import py`, as `dyn` (chapter 15.3).
const PROGRAM: &str = "import py \"greet\"\nimport python\n\nfun main(): Result<Unit> {\n    let module = python.module(\"greet\")?\n    let hello = module.attr(\"hello\")?\n    print(python.fromPython(hello.call(\"dovy\")?))\n    print(greet.hello(\"again\"))\n    return Ok(())\n}\n";

/// The compiler written in Dovy accepts a program that uses what
/// `std.python` gives, as `dovy` does (`python.rs`), with no Python installed.
#[test]
fn a_program_that_uses_python_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let exe = dovyc(&base);
    write(&base.join("calls.dovy"), include_str!("python/calls.dovy"));
    let out = Command::new(exe)
        .args(["check", "calls.dovy"])
        .current_dir(&base)
        .env("PWD", &base)
        .env("NO_COLOR", "1")
        .env("DOVY_HOME", base.join("home"))
        .env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .output()
        .expect("dovyc runs");
    assert!(out.status.success(), "{}", text(&out));
}

#[test]
fn python_dependencies_make_the_same_environment() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let made =
        Command::new(interpreter()).arg("-I").arg("-c").arg(MAKE_WHEEL).arg(dir.join("wheels")).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels/greet").display());
    let project = dir.join("app");
    let home = dir.join("home");
    let manifest =
        |deps: &str| format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python-dependencies]\n{deps}");
    write(&project.join("dovy.toml"), &manifest(&format!("greet = {{ version = \"1.0\", index = \"{index}\" }}\n")));
    write(&project.join("src/main.dovy"), PROGRAM);
    let scratch = dir.join("out");
    let clean = || {
        let _ = std::fs::remove_dir_all(project.join("target"));
        let _ = std::fs::remove_file(project.join("dovy.lock"));
    };
    // Resolved, pinned in the lock file and installed.
    let first = compare(&exe, &project, &home, &[], &scratch, &clean);
    assert!(first.ok, "{}", first.message);
    let lock = first.lock.clone().unwrap();
    assert!(lock.contains("kind     = \"python\"") && lock.contains("greet-1.0-py3-none-any.whl"), "{lock}");
    assert!(first.env.iter().any(|(p, t)| p.ends_with("dovy-installed") && t.starts_with("greet==1.0 ")));
    // Installed again from the lock file, which does not change.
    let from_lock = || {
        let _ = std::fs::remove_dir_all(project.join("target"));
        std::fs::write(project.join("dovy.lock"), &lock).unwrap();
    };
    let again = compare(&exe, &project, &home, &[], &scratch, &from_lock);
    assert_eq!(again.lock.as_deref(), Some(lock.as_str()));
    // A program built by dovyc finds the package, and a release build
    // ships it beside the executable.
    let runtime = dir.join("runtime");
    write(&runtime.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg("hello.dovy").current_dir(&runtime).output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    for release in [false, true] {
        // `-o` into a directory that is not there: dovyc makes it, as `dovy build` does.
        let out = dir.join(if release { "release/app" } else { "dev/app" });
        assert!(!out.parent().unwrap().exists());
        let mut build = Command::new(&exe);
        build.arg("build").arg(".").arg("-o").arg(&out).current_dir(&project).env("DOVY_HOME", &home);
        build
            .arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"));
        build.arg("--runtime").arg(runtime.join(".dovy-build"));
        if release {
            build.arg("--release");
        }
        let b = build.output().unwrap();
        assert!(b.status.success(), "{}", text(&b));
        if release {
            assert!(dir.join("release/lib/python/greet/__init__.py").is_file());
            assert!(!dir.join("release/lib/python/pip").exists());
            std::fs::remove_dir_all(project.join("target/python")).unwrap();
        }
        let ran = Command::new(&out).output().unwrap();
        assert!(ran.status.success(), "{}", text(&ran));
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "hello dovy\nhello again\n");
    }
    // The same failures: a package the index does not have, a target that
    // does not exist, and bad entries.
    for deps in [
        format!(
            "greet = {{ version = \"1.0\", index = \"{index}\" }}\nmissing = {{ version = \"2.0\", index = \"{index}\" }}\n"
        ),
        format!("greet = {{ version = \"1.0\", index = \"{index}\", targets = [\"mars-x64\"] }}\n"),
        "greet = { version = \"1.0\", index = \"http://example.com\" }\n".to_string(),
        "greet = { version = \"1.0\", mirror = \"x\" }\n".to_string(),
        "greet = \">=1.0; python_version > '3'\"\n".to_string(),
        "\"gr eet\" = \"1.0\"\n".to_string(),
        "greet = 1\n".to_string(),
    ] {
        write(&project.join("dovy.toml"), &manifest(&deps));
        let failed = compare(&exe, &project, &home, &[], &scratch, &clean);
        assert!(!failed.ok, "{deps}");
        eprintln!("{}", failed.message);
    }
}

/// `add --python` and `remove --python`, by both compilers from the same
/// project: what they say, `dovy.toml` and `dovy.lock`; then the project's
/// own interpreter with `python`.
#[test]
fn both_compilers_add_and_remove_a_python_package() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let made =
        Command::new(interpreter()).arg("-I").arg("-c").arg(MAKE_WHEEL).arg(dir.join("wheels")).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels/greet").display());
    let manifest = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"system\"\n";
    let mut all = Vec::new();
    for (name, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let project = dir.join(name).join("app");
        write(&project.join("dovy.toml"), manifest);
        write(&project.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        write(&project.join("python/own.py"), "WORD = 'mine'\n");
        let run = |args: &[&str]| {
            Command::new(&program)
                .args(args)
                .current_dir(&project)
                .env("PWD", &project)
                .env("DOVY_HOME", dir.join("home"))
                .env("PYTHONPATH", "/nowhere")
                .output()
                .unwrap()
        };
        let state = || {
            let read = |f: &str| std::fs::read_to_string(project.join(f)).unwrap_or_default();
            (read("dovy.toml"), read("dovy.lock"))
        };
        let mut seen = Vec::new();
        let added = run(&["add", "--python", "Greet", "--index", &index]);
        assert!(added.status.success(), "{name}: {}", text(&added));
        assert!(text(&added).contains("use      import py \"greet\""), "{name}: {}", text(&added));
        assert!(state().0.contains("version = \">=1.0\""), "{name}: {}", state().0);
        seen.push((text(&added), state()));
        // The lock file already answers the entry `add` wrote.
        let code = "import greet, own, sys; print(greet.hello(own.WORD)); print('/nowhere' in sys.path); sys.exit(3)";
        let ran = run(&["python", "-c", code]);
        assert_eq!(ran.status.code(), Some(3), "{name}: {}", text(&ran));
        assert_eq!(text(&ran), "hello mine\nFalse\n", "{name}");
        assert_eq!(state(), seen[0].1, "{name}");
        // Twice, a package that is not there, and options of others: the
        // project stays as it was.
        for args in [
            &["add", "--python", "greet"][..],
            &["add", "py:missing@2.0", "--index", &index],
            &["add", "json", "--extras", "a"],
            &["remove", "--python", "missing"],
        ] {
            let failed = run(args);
            assert!(!failed.status.success(), "{name}: {args:?}");
            assert_eq!(state(), seen[0].1, "{name}: {args:?}");
            seen.push((message(&failed), state()));
        }
        let removed = run(&["remove", "--python", "greet"]);
        assert!(removed.status.success(), "{name}: {}", text(&removed));
        assert!(!state().1.contains("greet"), "{name}: {}", state().1);
        seen.push((text(&removed), state()));
        // A package that a library of Dovy's own replaces (15.10): the entry
        // says so, and nothing is fetched, in or out.
        let bare = state();
        for (spec, line) in [
            ("scikit-learn>=1.5", "scikit-learn = { version = \">=1.5\", native = \"learn\" }"),
            ("requests", "requests = { native = \"http\" }"),
        ] {
            let served = run(&["add", "--python", spec]);
            assert!(served.status.success(), "{name}: {}", text(&served));
            assert!(state().0.contains(line), "{name}: {}", state().0);
            assert_eq!(state().1, bare.1, "{name}");
            seen.push((text(&served), state()));
        }
        assert!(run(&["tree", "--native"]).status.success(), "{name}");
        assert!(!run(&["add", "--python", "requests"]).status.success(), "{name}");
        for package in ["scikit-learn", "requests"] {
            let gone = run(&["remove", "--python", package]);
            assert!(gone.status.success(), "{name}: {}", text(&gone));
            seen.push((text(&gone), state()));
        }
        assert_eq!(state().1, bare.1, "{name}");
        // Nor when asked for by itself, with `--no-native`: the package is
        // looked for, and is not in this index.
        let python = run(&["add", "--python", "requests", "--no-native", "--index", &index]);
        assert!(!python.status.success(), "{name}");
        seen.push((String::new(), state()));
        all.push(seen);
    }
    assert_eq!(all[0], all[1]);
}

/// The build backend of a package kept in its own repository, which needs
/// nothing from an index.
const BACKEND: &str = r#"import base64, hashlib, os, zipfile
def build_wheel(out, config_settings=None, metadata_directory=None):
    version = open("VERSION").read().strip()
    info = f"tidy-{version}.dist-info"
    files = {
        "tidy/__init__.py": open("tidy/__init__.py").read(),
        "tidy/py.typed": "",
        f"{info}/METADATA": f"Metadata-Version: 2.1\nName: tidy\nVersion: {version}\nRequires-Dist: greet\n",
        f"{info}/WHEEL": "Wheel-Version: 1.0\nGenerator: own\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
    }
    digest = lambda t: base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
    record = "".join(f"{n},sha256={digest(t)},{len(t)}\n" for n, t in files.items()) + f"{info}/RECORD,,\n"
    name = f"tidy-{version}-py3-none-any.whl"
    with zipfile.ZipFile(os.path.join(out, name), "w") as z:
        for n, t in {**files, f"{info}/RECORD": record}.items():
            z.writestr(n, t)
    return name
"#;

/// A package from a Git repository (15.3): built here, pinned by its commit,
/// and only when the project lets it run its build.
#[test]
fn both_compilers_take_a_python_package_from_git() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let made =
        Command::new(interpreter()).arg("-I").arg("-c").arg(MAKE_WHEEL).arg(dir.join("wheels")).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels/greet").display());
    let repo = dir.join("tidy.git");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let commit = |version: &str| {
        write(&repo.join("VERSION"), version);
        write(
            &repo.join("tidy/__init__.py"),
            &format!("import greet\ndef up(name: str) -> str:\n    return greet.hello(name) + ' {version}'\n"),
        );
        git(&["add", "."]);
        git(&["commit", "-qm", version]);
        git(&["rev-parse", "HEAD"])
    };
    write(
        &repo.join("pyproject.toml"),
        "[build-system]\nrequires = []\nbuild-backend = \"backend\"\nbackend-path = [\".\"]\n",
    );
    write(&repo.join("backend.py"), BACKEND);
    git(&["init", "-q"]);
    let first = commit("1.0");
    git(&["tag", "v1.0"]);
    let second = commit("1.1");
    let url = format!("file://{}", repo.display());
    let manifest = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"system\"\n";
    let program = "import py \"tidy\"\n\nfun main(): Result<Unit> {\n    let t: String = tidy.up(\"you\")?\n    print(t)\n    return Ok(())\n}\n";
    let mut all = Vec::new();
    for (name, tool) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let project = dir.join(name).join("app");
        write(&project.join("dovy.toml"), manifest);
        write(&project.join("src/main.dovy"), program);
        let run = |args: &[&str]| {
            Command::new(&tool)
                .args(args)
                .current_dir(&project)
                .env("PWD", &project)
                .env("DOVY_HOME", dir.join("home"))
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .output()
                .unwrap()
        };
        let read = |f: &str| std::fs::read_to_string(project.join(f)).unwrap_or_default();
        let mut seen = Vec::new();
        // Its build would run its code: refused until the project says so.
        let refused = run(&["add", "--python", "--git", &url, "--index", &index]);
        assert!(
            !refused.status.success() && text(&refused).contains("allow-source = true"),
            "{name}: {}",
            text(&refused)
        );
        assert_eq!(read("dovy.toml"), manifest, "{name}");
        seen.push(message(&refused));
        let open = format!("{manifest}allow-source = true\n");
        write(&project.join("dovy.toml"), &open);
        // The newest version tag, written down.
        let added = run(&["add", "--python", "--git", &url, "--index", &index]);
        assert!(added.status.success(), "{name}: {}", text(&added));
        assert!(read("dovy.toml").contains("tag = \"v1.0\""), "{name}: {}", read("dovy.toml"));
        let lock = read("dovy.lock");
        assert!(lock.contains(&first) && lock.contains("file = \"tidy-1.0-py3-none-any.whl\" }"), "{name}: {lock}");
        seen.extend([text(&added), read("dovy.toml"), lock.clone()]);
        // A fresh clone builds the same commit and leaves the lock file.
        std::fs::remove_dir_all(project.join("target")).unwrap();
        let ran = run(&["python", "-c", "import tidy; print(tidy.up('you'))"]);
        assert_eq!(text(&ran), "hello you 1.0\n", "{name}");
        assert_eq!(read("dovy.lock"), lock, "{name}");
        let checked = run(&["check", "."]);
        assert!(checked.status.success(), "{name}: {}", text(&checked));
        if name == "rust" {
            let ran = run(&["run", "."]);
            assert_eq!(String::from_utf8_lossy(&ran.stdout), "hello you 1.0\n", "{}", text(&ran));
        }
        // Another commit.
        write(&project.join("dovy.toml"), &read("dovy.toml").replace("tag = \"v1.0\"", "branch = \"main\""));
        let ran = run(&["python", "-c", "import tidy; print(tidy.up('you'))"]);
        assert_eq!(text(&ran), "hello you 1.1\n", "{name}");
        assert!(read("dovy.lock").contains(&second), "{name}: {}", read("dovy.lock"));
        seen.push(read("dovy.lock"));
        // By branch, from the command line.
        write(&project.join("dovy.toml"), &open);
        let added = run(&["add", "--python", "tidy", "--git", &url, "--branch", "main", "--index", &index]);
        assert!(added.status.success(), "{name}: {}", text(&added));
        assert!(read("dovy.toml").contains("branch = \"main\""), "{name}: {}", read("dovy.toml"));
        seen.extend([text(&added), read("dovy.toml")]);
        assert!(!run(&["add", "--python", "greet", "--tag", "v1.0"]).status.success(), "{name}");
        assert!(!run(&["add", "json", "--git", &url]).status.success(), "{name}");
        // What cannot be: a name that is not the package's, two sources.
        for (line, why) in [
            (format!("other = {{ git = \"{url}\", tag = \"v1.0\", index = \"{index}\" }}"), "is called `tidy`"),
            (format!("tidy = {{ git = \"{url}\", version = \"1.0\" }}"), "`version` or `git`, not both"),
            (
                "tidy = { version = \"1.0\", tag = \"v1.0\" }".to_string(),
                "`tag` is for a package from a Git repository",
            ),
        ] {
            write(&project.join("dovy.toml"), &format!("{open}\n[python-dependencies]\n{line}\n"));
            let failed = run(&["python", "-c", "print(1)"]);
            assert!(!failed.status.success() && text(&failed).contains(why), "{name}: {}", text(&failed));
            seen.push(message(&failed));
        }
        all.push(seen);
    }
    assert_eq!(all[0], all[1]);
}

/// Four packages and two of types: `shapes` has `py.typed`, `plain` only
/// annotations, `bare` nothing but typeshed's stubs, and what is published
/// as the types of `loud` would run code.
const MAKE_TYPED: &str = r#"import zipfile, os, hashlib, base64, sys
root = sys.argv[1]
os.makedirs(root, exist_ok=True)
SHAPES = """from .parts import Shape as _Shape, area
from .parts import *
from . import parts
VERSION: str = "2"

class Square(_Shape):
    side: int

    def __init__(self, side: int, name: str = "square") -> None:
        super().__init__(name)
        self.side = side

    def grow(self, by: int = 1) -> int:
        self.side += by
        return self.side
"""
PARTS = """__all__ = ["area", "double"]

class Shape:
    def __init__(self, name: str) -> None:
        self.name: str = name

    @property
    def label(self) -> str:
        return "<" + self.name + ">"

def area(w: float, h: float) -> float:
    return w * h

def double(xs: list[int]) -> list[int]:
    return [2 * x for x in xs]

def hidden() -> int:
    return 0
"""
PLAIN = """class Thing:
    def __init__(self):
        self.made = "thing"

def shout(text: str, loud=False) -> str:
    return text.upper() if loud else text

def any_of(*args, **kwargs):
    return len(args) + len(kwargs)

def scale(x, by=2):
    '''Scales.

    Parameters
    ----------
    x : int
    '''
    return x * by
"""
packages = {
    "shapes": {"shapes/__init__.py": SHAPES, "shapes/parts.py": PARTS, "shapes/py.typed": ""},
    "plain": {"plain/__init__.py": PLAIN},
    "bare": {
        "bare/__init__.py": "from ._impl import twice, Pair\n",
        "bare/_impl.py": "class Pair:\n    def __init__(self, a):\n        self.a = a\ndef twice(n):\n    return n * 2\n",
    },
    "types_bare": {
        "bare-stubs/__init__.pyi": "import os\nfrom ._impl import twice as twice, Pair as Pair\n",
        "bare-stubs/_impl.pyi": "class Pair:\n    a: int\n    def __init__(self, a: int) -> None: ...\ndef twice(n: int) -> int: ...\n",
        "bare-stubs/METADATA.toml": "",
    },
    "loud": {"loud/__init__.py": "def cry():\n    return 'loud'\n"},
    "types_loud": {"loud-stubs/__init__.pyi": "def cry() -> int: ...\n", "loud_types.pth": "import os\n"},
}
for name, files in packages.items():
    info = f"{name}-1.0.dist-info"
    files = dict(files)
    files[f"{info}/METADATA"] = f"Metadata-Version: 2.1\nName: {name.replace('_', '-')}\nVersion: 1.0\n"
    files[f"{info}/WHEEL"] = "Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: py3-none-any\n"
    rec = []
    with zipfile.ZipFile(os.path.join(root, f"{name}-1.0-py3-none-any.whl"), "w") as z:
        for n, t in files.items():
            z.writestr(n, t)
            h = base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
            rec.append(f"{n},sha256={h},{len(t)}")
        rec.append(f"{info}/RECORD,,")
        z.writestr(f"{info}/RECORD", "\n".join(rec) + "\n")
"#;

const TYPED_PROGRAM: &str = r#"import py "shapes"
import py "plain"
import py "bare"
import py "loud"

fun main(): Result<Unit> {
    let s: shapes.Square = shapes.Square(3)?
    let side: Int = s.grow(by = 2)?
    let label: String = s.label
    print("$side $label ${s.name} ${shapes.VERSION}")
    let a: f64 = shapes.area(1.5, 4.0)?
    let xs: List<Int> = shapes.double([1, 2])?
    print("$a $xs")
    let t: String = plain.shout("hey", loud = true)?
    print(t)
    print(plain.Thing().made)
    print(plain.any_of(1, 2, more = 3))
    print(plain.scale(1.5))
    let n: Int = bare.twice(21)?
    let pair: bare.Pair = bare.Pair(1)?
    print(n + pair.a)
    print(loud.cry())
    return Ok(())
}
"#;

/// What `--python-types` says of `TYPED_PROGRAM` with a module of Python's
/// own and a typed module as `dyn`.
const PYTHON_TYPES: &str = "loud, typed from target/python/stubs/loud/__init__.pyi
    cry  src/main.dovy:23:11 and 1 more
    to type them: copy that stub to stubs/loud/__init__.pyi and say more there
plain, typed from target/python/stubs/plain/__init__.pyi
    Thing  src/main.dovy:17:11
    any_of  src/main.dovy:18:11
    scale  src/main.dovy:19:11
    to type them: copy that stub to stubs/plain/__init__.pyi and say more there
shapes, typed from target/python/stubs/shapes/__init__.pyi
    parts  src/main.dovy:26:11
    to type them: copy that stub to stubs/shapes/__init__.pyi and say more there
statistics has no types: it is Python's own, or outside the project's environment
    median  src/main.dovy:25:11
    to type them: write stubs/statistics/__init__.pyi
";

/// The types of `import py` (15.3): from the source of a package, from
/// typeshed's stubs, which `dovy add` takes, and never from a package that
/// holds more than stubs.
#[test]
fn both_compilers_type_python_packages_the_same() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let made =
        Command::new(interpreter()).arg("-I").arg("-c").arg(MAKE_TYPED).arg(dir.join("wheels")).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels").display());
    let mut all = Vec::new();
    for (name, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let project = dir.join(name).join("app");
        write(
            &project.join("dovy.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"system\"\n",
        );
        write(&project.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        let run = |args: &[&str]| {
            Command::new(&program)
                .args(args)
                .current_dir(&project)
                .env("PWD", &project)
                .env("DOVY_HOME", dir.join("home"))
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .output()
                .unwrap()
        };
        let mut seen = Vec::new();
        for (package, types) in [
            ("shapes", "types    its own"),
            ("plain", "types    read from its source, where it can be"),
            ("bare", "types    types-bare, from typeshed"),
            ("loud", "types    read from its source, where it can be"),
        ] {
            let added = run(&["add", "--python", package, "--index", &index]);
            assert!(added.status.success() && text(&added).contains(types), "{name}: {}", text(&added));
            seen.push(text(&added));
        }
        let read = |f: &str| std::fs::read_to_string(project.join(f)).unwrap_or_default();
        assert!(read("dovy.toml").contains("types-bare") && !read("dovy.lock").contains("types-loud"), "{name}");
        write(&project.join("src/main.dovy"), TYPED_PROGRAM);
        let checked = run(&["check", "."]);
        assert!(checked.status.success(), "{name}: {}", text(&checked));
        for module in ["shapes", "plain", "loud"] {
            seen.push(read(&format!("target/python/stubs/{module}/__init__.pyi")));
        }
        assert!(seen[4].contains("class Square:") && !seen[4].contains("hidden"), "{name}: {}", seen[4]);
        // What the types refuse is refused before the program runs.
        write(&project.join("src/main.dovy"), &TYPED_PROGRAM.replace("bare.twice(21)", "bare.twice(\"21\")"));
        let wrong = run(&["check", "."]);
        assert!(!wrong.status.success() && text(&wrong).contains("expected `Int`"), "{name}: {}", text(&wrong));
        seen.push(message(&wrong));
        // The names used through `dyn`, and where their types would come from.
        write(
            &project.join("src/main.dovy"),
            &TYPED_PROGRAM.replace(
                "    return Ok(())\n",
                "    print(\"${loud.cry()}\")\n    print(statistics.median([1]))\n    print(shapes.pyModule.parts)\n    return Ok(())\n",
            )
            .replace("import py \"loud\"\n", "import py \"loud\"\nimport py \"statistics\"\n"),
        );
        let untyped = run(&["check", ".", "--python-types"]);
        assert!(untyped.status.success(), "{name}: {}", text(&untyped));
        assert_eq!(String::from_utf8_lossy(&untyped.stdout), PYTHON_TYPES, "{name}");
        // The stub it asks for gives the name its type.
        let one = "import py \"loud\"\n\nfun main(): Result<Unit> {\n    let t: String = loud.cry()?\n    print(t)\n    return Ok(())\n}\n";
        write(&project.join("src/main.dovy"), one);
        write(&project.join("stubs/loud/__init__.pyi"), "def cry() -> str: ...\n");
        let stubbed = run(&["check", ".", "--python-types"]);
        let whole = "every name the program takes from Python modules has a type\n";
        assert_eq!(String::from_utf8_lossy(&stubbed.stdout), whole, "{name}: {}", text(&stubbed));
        std::fs::remove_dir_all(project.join("stubs")).unwrap();
        write(&project.join("src/main.dovy"), TYPED_PROGRAM);
        // `generate-stubs = false` leaves a package untyped.
        let manifest = read("dovy.toml");
        let line = manifest.lines().find(|l| l.starts_with("plain")).unwrap();
        write(&project.join("dovy.toml"), &manifest.replace(line, &line.replace(" }", ", generate-stubs = false }")));
        run(&["check", "."]);
        assert!(!project.join("target/python/stubs/plain").exists(), "{name}");
        write(&project.join("dovy.toml"), &manifest);
        write(&project.join("src/main.dovy"), TYPED_PROGRAM);
        if name == "rust" {
            let ran = run(&["run", "."]);
            let expected = "5 <square> square 2\n6 [2, 4]\nHEY\nthing\n3\n3\n43\nloud\n";
            assert_eq!(String::from_utf8_lossy(&ran.stdout), expected, "{}", text(&ran));
        }
        let removed = run(&["remove", "--python", "bare"]);
        assert!(removed.status.success() && !read("dovy.toml").contains("bare"), "{name}: {}", text(&removed));
        seen.push(text(&removed));
        all.push(seen);
    }
    assert_eq!(all[0], all[1]);
}

/// A package whose functions are in a compiled module: `area` and `label`
/// say their signature as CPython's own do, `half` as Cython does, `plain`
/// says nothing, and `count` is also another type's method.
const NATIVE: &str = r#"#include <Python.h>
static PyObject *area(PyObject *m, PyObject *a) {
    double w, h = 2;
    return PyArg_ParseTuple(a, "d|d", &w, &h) ? PyFloat_FromDouble(w * h) : NULL;
}
static PyObject *label(PyObject *m, PyObject *a, PyObject *k) {
    static char *names[] = {"text", "loud", NULL};
    const char *t;
    int loud = 0;
    if (!PyArg_ParseTupleAndKeywords(a, k, "s|p", names, &t, &loud)) return NULL;
    return PyUnicode_FromFormat("%s%s", t, loud ? "!" : "");
}
static PyMethodDef methods[] = {
    {"half", area, METH_VARARGS, "half(double w, double h=0.5)\nHalf of it."},
    {"label", (PyCFunction)label, METH_VARARGS | METH_KEYWORDS,
     "label($module, /, text, loud=False)\n--\n\nNames it.\n\nParameters\n----------\ntext : str\n    The text.\n"},
    {"plain", area, METH_VARARGS, "plain(w, h)\n--\n\nSays no type."},
    {"count", area, METH_VARARGS, "count(double w)\nOne."},
    {"count_", area, METH_VARARGS, "count(str text, int n)\nTwo."},
    {NULL},
};
static struct PyModuleDef module = {PyModuleDef_HEAD_INIT, "_native", NULL, -1, methods};
PyMODINIT_FUNC PyInit__native(void) { return PyModule_Create(&module); }
"#;

/// The functions of a compiled module have the types its file gives
/// (15.3), read without loading it.
#[test]
fn both_compilers_type_compiled_python_functions_the_same() {
    let include = Command::new(interpreter())
        .args(["-c", "import sysconfig; print(sysconfig.get_path('include'))"])
        .output()
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    let Some(include) = include.ok().filter(|i| i.join("Python.h").is_file() && !cfg!(windows)) else {
        eprintln!("skipped: no Python headers");
        return;
    };
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    write(&dir.join("native.c"), NATIVE);
    let mut cc = Command::new("cc");
    cc.args(["-shared", "-fPIC", "-w", "native.c", "-o", "_native.so", "-I"]).arg(&include).current_dir(&dir);
    if cfg!(target_os = "macos") {
        cc.args(["-undefined", "dynamic_lookup"]);
    }
    let built = cc.output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    let program = "import py \"fast\"\n\nfun main(): Result<Unit> {\n    let a = fast.half(4.0)?\n    print(\"$a ${fast.label(\"x\", loud = true)?} ${fast.plain(3.0, 2.0)} ${fast.count(1.5)}\")\n    return Ok(())\n}\n";
    let mut all = Vec::new();
    for (name, compiler) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        // A stub of the project's environment is made from what is there.
        let project = dir.join(name).join("app");
        let wheel = MAKE_WHEEL
            .replace("greet", "fast")
            .replace("\"def hello(name):\\n    return 'hello ' + name\\n__version__ = '1.0'\\n\"", "\"from ._native import half, label, plain, count\\n\"")
            .replace("rec = []", "rec = []\nnative = open(sys.argv[2], 'rb').read()")
            .replace("    rec.append(\"fast-1.0", "    z.writestr(\"fast/_native.so\", native)\n    rec.append(\"fast/_native.so,,\")\n    rec.append(\"fast-1.0");
        let made = Command::new(interpreter())
            .args(["-I", "-c", &wheel])
            .args([dir.join("wheels"), dir.join("_native.so")])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", text(&made));
        write(
            &project.join("dovy.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"system\"\n",
        );
        write(&project.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        let run = |args: &[&str]| {
            Command::new(&compiler)
                .args(args)
                .current_dir(&project)
                .env("PWD", &project)
                .env("DOVY_HOME", dir.join("home"))
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .output()
                .unwrap()
        };
        let index = format!("file://{}", dir.join("wheels/fast").display());
        let added = run(&["add", "--python", "fast", "--index", &index]);
        assert!(added.status.success(), "{name}: {}", text(&added));
        write(&project.join("src/main.dovy"), program);
        let checked = run(&["check", "."]);
        assert!(checked.status.success(), "{name}: {}", text(&checked));
        let stub = std::fs::read_to_string(project.join("target/python/stubs/fast/__init__.pyi")).unwrap();
        assert_eq!(
            stub,
            "count: Any\ndef half(w: float, h: float = ...) -> Any: ...\ndef label(text: str, loud: bool = ...) -> Any: ...\nplain: Any\n",
            "{name}"
        );
        write(&project.join("src/main.dovy"), &program.replace("half(4.0)", "half(\"4\")"));
        let wrong = run(&["check", "."]);
        assert!(!wrong.status.success() && text(&wrong).contains("expected `f64`"), "{name}: {}", text(&wrong));
        if name == "rust" {
            write(&project.join("src/main.dovy"), program);
            let ran = run(&["run", "."]);
            assert_eq!(String::from_utf8_lossy(&ran.stdout), "8 x! 6 3\n", "{}", text(&ran));
        }
        all.push(message(&wrong));
    }
    assert_eq!(all[0], all[1]);
}

/// A stand-in for NumPy: what `python.numpy` asks of it here.
const NUMPY: &str = "class ndarray:\n    def __init__(self, shape, v):\n        self.shape, self.v = tuple(shape), v\n    def tolist(self):\n        return [self.v] * self.shape[0]\n\ndef ones(shape, dtype='float64'):\n    return ndarray(shape, 1.0)\n\ndef median(a):\n    return a.v if isinstance(a, ndarray) else sorted(a)[len(a) // 2]\n";

/// `typed = true` (15.3): `import py "numpy"` binds `python.numpy`, a name
/// it lacks comes from Python, and a project that does not ask keeps `dyn`.
#[test]
fn both_compilers_bind_the_typed_package_a_project_asks_for() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let make = MAKE_WHEEL
        .replace("greet", "numpy")
        .replace("\"def hello(name):\\n    return 'hello ' + name\\n__version__ = '1.0'\\n\"", "sys.argv[2]");
    assert!(make.contains("sys.argv[2]"));
    let made =
        Command::new(interpreter()).args(["-I", "-c", &make]).arg(dir.join("wheels")).arg(NUMPY).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels/numpy").display());
    let base = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"system\"\n";
    let typed = "import py \"numpy\" as np\n\nfun main() {\n    let a = np.ones([2, 3])\n    let shape: List<Int> = a.shape\n    print(\"$shape ${np.median(a.py)} ${np.median([3, 1, 2])}\")\n    let b: np.NdArray = a\n    print(b.py.tolist())\n}\n";
    let untyped =
        "import py \"numpy\" as np\n\nfun main() {\n    let a: dyn = np.ones([2, 3])\n    print(a.tolist())\n}\n";
    // The runtime `dovyc run` links.
    let runtime = dir.join("runtime");
    write(&runtime.join("hello.dovy"), "fun main() {\n    print(1)\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", "hello.dovy"]).current_dir(&runtime).output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    let mut all = Vec::new();
    for (name, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let project = dir.join(name).join("app");
        write(&project.join("dovy.toml"), base);
        write(&project.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        let run = |args: &[&str]| {
            Command::new(&program)
                .args(args)
                .current_dir(&project)
                .env("PWD", &project)
                .env("DOVY_HOME", dir.join("home"))
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", runtime.join(".dovy-build"))
                .output()
                .unwrap()
        };
        let read = |f: &str| std::fs::read_to_string(project.join(f)).unwrap_or_default();
        let mut seen = Vec::new();
        // Not asked for: a `dyn`, as before, and `add` says what there is.
        let plain = run(&["add", "--python", "numpy", "--index", &index]);
        assert!(text(&plain).contains("`typed = true` on its line takes python.numpy"), "{name}: {}", text(&plain));
        seen.extend([text(&plain), read("dovy.toml")]);
        write(&project.join("src/main.dovy"), untyped);
        let ran = run(&["run", "."]);
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "[1.0, 1.0]\n", "{name}: {}", text(&ran));
        // Asked for.
        write(&project.join("dovy.toml"), base);
        write(&project.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        let added = run(&["add", "--python", "numpy", "--index", &index, "--typed"]);
        assert!(text(&added).contains("types    python.numpy, Dovy's typed binding"), "{name}: {}", text(&added));
        assert!(read("dovy.toml").contains("typed = true }"), "{name}: {}", read("dovy.toml"));
        seen.extend([text(&added), read("dovy.toml")]);
        write(&project.join("src/main.dovy"), typed);
        let ran = run(&["run", "."]);
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "[2, 3] 1 2\n[1.0, 1.0]\n", "{name}: {}", text(&ran));
        assert!(!text(&ran).contains("warning"), "{name}: {}", text(&ran));
        let listed = run(&["check", ".", "--python-types"]);
        assert!(text(&listed).contains("median") && !text(&listed).contains("ones"), "{name}: {}", text(&listed));
        seen.push(String::from_utf8_lossy(&listed.stdout).to_string());
        // Its types are checked.
        write(&project.join("src/main.dovy"), &typed.replace("np.ones([2, 3])", "np.ones(\"2\")"));
        let wrong = run(&["check", "."]);
        assert!(!wrong.status.success() && text(&wrong).contains("expected `List<Int>`"), "{name}: {}", text(&wrong));
        seen.push(message(&wrong));
        // Packages it says nothing of.
        for line in ["greet = { typed = true }", "scikit-learn = { typed = true }", "numpy = { typed = 1 }"] {
            write(&project.join("dovy.toml"), &format!("{base}\n[python-dependencies]\n{line}\n"));
            let failed = run(&["tree", "--native"]);
            assert!(!failed.status.success(), "{name}: {line}");
            seen.push(message(&failed));
        }
        all.push(seen);
    }
    assert_eq!(all[0], all[1]);
}

/// A relocatable interpreter's archive, as python-build-standalone names
/// them, made of links into the installed Python.
const MAKE_INTERPRETER: &str = r#"import os, sys, sysconfig, tarfile
out, triple = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
v = "%d.%d" % sys.version_info[:2]
links = {
    "python/bin/python3": os.path.realpath(sys.executable),
    f"python/lib/python{v}": sysconfig.get_paths()["stdlib"],
    f"python/include/python{v}": sysconfig.get_paths()["include"],
}
for patch in [1, 7]:
    name = f"cpython-{v}.{patch}+20990101-{triple}-install_only.tar.gz"
    with tarfile.open(os.path.join(out, name), "w:gz") as t:
        for path, target in links.items():
            info = tarfile.TarInfo(path)
            info.type = tarfile.SYMTYPE
            info.linkname = target
            t.addfile(info)
print(v)
"#;

#[test]
fn a_pinned_interpreter_is_fetched_and_locked_the_same() {
    if !python() {
        return;
    }
    let triple = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        _ => {
            eprintln!("skipped: no relocatable interpreter for this machine");
            return;
        }
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let source = dir.join("interpreters");
    let made = Command::new(interpreter())
        .arg("-I")
        .arg("-c")
        .arg(MAKE_INTERPRETER)
        .arg(&source)
        .arg(triple)
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", text(&made));
    let version = String::from_utf8_lossy(&made.stdout).trim().to_string();
    let project = dir.join("app");
    let home = dir.join("home");
    let manifest = |v: &str| format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\nversion = \"{v}\"\n");
    write(&project.join("dovy.toml"), &manifest(&version));
    write(&project.join("src/main.dovy"), "import python\n\nfun main() {\n    print(python.freeThreaded())\n}\n");
    let env = [("DOVY_PYTHON_SOURCE", format!("file://{}", source.display()))];
    let scratch = dir.join("out");
    let clean = || {
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_file(project.join("dovy.lock"));
    };
    // The newest patch is unpacked into the cache and locked with its hash.
    let first = compare(&exe, &project, &home, &env, &scratch, &clean);
    assert!(first.ok, "{}", first.message);
    let lock = first.lock.clone().unwrap();
    assert!(lock.contains(&format!("version  = \"{version}.7\"")), "{lock}");
    assert!(first.unit.iter().any(|(_, t)| t.contains(&format!("cpython-{version}.7+20990101"))));
    // From the lock file, with an empty cache; then with the archive
    // changed, which is refused.
    let from_lock = || {
        let _ = std::fs::remove_dir_all(&home);
        std::fs::write(project.join("dovy.lock"), &lock).unwrap();
    };
    let again = compare(&exe, &project, &home, &env, &scratch, &from_lock);
    assert_eq!(again.lock.as_deref(), Some(lock.as_str()));
    let archive = source.join(format!("cpython-{version}.7+20990101-{triple}-install_only.tar.gz"));
    let keep = std::fs::read(&archive).unwrap();
    std::fs::write(&archive, b"changed").unwrap();
    let changed = compare(&exe, &project, &home, &env, &scratch, &from_lock);
    assert!(!changed.ok && changed.message.contains("checksum"), "{}", changed.message);
    std::fs::write(&archive, keep).unwrap();
    // Versions that are not there, and bad `[python]` tables.
    for (python, env) in [
        ("version = \"3.1\"", &env[..]),
        ("version = \"3.8\"", &[][..]),
        ("version = \"three\"", &env[..]),
        ("version = \"system\"\nallow-source = \"yes\"", &env[..]),
        ("versions = \"3.13\"", &env[..]),
    ] {
        write(
            &project.join("dovy.toml"),
            &format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python]\n{python}\n"),
        );
        let failed = compare(&exe, &project, &home, env, &scratch, &clean);
        assert!(!failed.ok, "{python}");
        eprintln!("{}", failed.message);
    }
}

/// A Python extension module (`[lib] type = "python"`, chapter 15.3):
/// `dovyc build` writes the same C code as `dovy build` and links a module
/// that Python imports and that answers as the one `dovy build` makes, in
/// dev and release builds; `-o` names a directory that is made.
#[test]
fn a_python_extension_module_builds_the_same() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let project = dir.join("fasttext");
    write(&project.join("dovy.toml"), "[package]\nname = \"fasttext\"\n\n[lib]\ntype = \"python\"\n");
    write(
        &project.join("src/lib.dovy"),
        r#"@Export
pub fun tokenize(text: String): List<String> = text.split(" ")

@Export
pub fun add(a: Int, b: Int): Int = a + b

@Export
pub value Span(start: Int, end: Int)

@Export
pub fun widen(s: Span, by: Int): Span = Span(s.start - by, s.end + by)

@Export("first")
pub fun firstOf(items: List<Int>): Int = items[0]

@Export
pub fun halve(x: f64): Result<f64> {
    if x < 0.0 {
        return Err(Invalid("negative"))
    }
    return Ok(x / 2.0)
}

value Invalid(pub message: String) : Error

@Export
pub fun greet(name: String, greeting: String = "Hello", times: Int = 1, end: String? = "!"): String {
    var s = ""
    for i in 0..<times {
        s = s + "$greeting, $name${end ?? ""} "
    }
    return s.trim()
}
"#,
    );
    let script = r#"
import fasttext as f
print(f.tokenize("a b c"))
print(f.add(2, b=3))
s = f.Span(1, 4)
print(f.widen(s, 2), f.widen(s, 2) == f.Span(-1, 6), hash(s) == hash(f.Span(1, 4)), repr(s))
print(f.first([7, 8]), f.halve(3))
print(f.greet("Ada"), "|", f.greet("Ada", "Hi"), "|", f.greet("Ada", times=2), "|", f.greet(name="Bo", end=None))
for call in [lambda: f.halve(-1.0), lambda: f.add("x", 1), lambda: f.add(1), lambda: f.first([]), lambda: f.greet()]:
    try:
        call()
    except Exception as e:
        print(type(e).__name__, str(e).splitlines()[0])
try:
    s.start = 2
except AttributeError:
    print("immutable")
"#;
    let runtime = dir.join("runtime");
    write(&runtime.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg("hello.dovy").current_dir(&runtime).output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    // A run killed by a signal is run again: the runtime's fiber workers
    // sometimes crash in `park_locked` inside an extension module, built
    // by either compiler (a runtime bug, not the compilers' difference).
    let imported = |at: &Path| {
        let mut tries = 0;
        loop {
            let run = Command::new(interpreter()).args(["-c", script]).env("PYTHONPATH", at).output().unwrap();
            tries += 1;
            if run.status.code().is_none() && tries < 5 {
                continue;
            }
            assert!(run.status.success(), "python with {}: {:?}\n{}", at.display(), run.status, text(&run));
            return String::from_utf8_lossy(&run.stdout).into_owned();
        }
    };
    for release in [false, true] {
        let mut rust = Command::new(env!("CARGO_BIN_EXE_dovy"));
        rust.arg("build").current_dir(&project).env("NO_COLOR", "1");
        let mut mine = Command::new(&exe);
        // A directory that is not there yet.
        let out = dir.join(if release { "module/release" } else { "module/dev" });
        mine.arg("build").arg(".").arg("-o").arg(&out).current_dir(&project).env("NO_COLOR", "1");
        mine.arg("--std").arg(root().join("src/std")).arg("--prelude").arg(root().join("src/compiler-rs/dovy_hir/src"));
        mine.arg("--runtime").arg(runtime.join(".dovy-build"));
        if release {
            rust.arg("--release");
            mine.arg("--release");
        }
        let r = rust.output().unwrap();
        assert!(r.status.success(), "{}", text(&r));
        let m = mine.output().unwrap();
        assert!(m.status.success(), "{}", text(&m));
        let theirs = project.join(if release { "target/release" } else { "target/dev" });
        let c = "fasttext-python.c";
        assert_eq!(
            std::fs::read_to_string(theirs.join(c)).unwrap(),
            std::fs::read_to_string(out.join(c)).unwrap(),
            "the C code differs"
        );
        let modules = |d: &Path| -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(d)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("fasttext.") && !n.ends_with(".exports") && !n.ends_with(".o"))
                .collect();
            names.sort();
            names
        };
        assert_eq!(modules(&theirs), modules(&out));
        let want = imported(&theirs);
        assert!(want.contains("Span(start=-1, end=6) True True"), "{want}");
        assert_eq!(want, imported(&out));
    }
}

/// `dovyc fetch --target` locks and installs the Python packages of other
/// targets as `dovy fetch --target` does: the same lock file, the same
/// `target/python/<version>-<target>/site`, the same messages; offline,
/// what is installed is kept and the same refusal is given otherwise.
#[test]
fn python_packages_for_other_targets_are_fetched_the_same() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = paths::real(tmp.path());
    let exe = dovyc(&dir);
    let made =
        Command::new(interpreter()).arg("-I").arg("-c").arg(MAKE_WHEEL).arg(dir.join("wheels")).status().unwrap();
    assert!(made.success());
    let index = format!("file://{}", dir.join("wheels/greet").display());
    let manifest = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[python-dependencies]\ngreet = {{ version = \"1.0\", index = \"{index}\" }}\n"
    );
    let home = dir.join("home");
    for side in ["rust", "dovy"] {
        write(&dir.join(side).join("dovy.toml"), &manifest);
        write(&dir.join(side).join("src/main.dovy"), PROGRAM);
    }
    let fetch = |side: &str, args: &[&str]| {
        let mut cmd = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&exe) };
        cmd.args(args).current_dir(dir.join(side)).env("NO_COLOR", "1").env("DOVY_HOME", &home);
        let o = cmd.output().expect("runs the compiler");
        let env = listing(&dir.join(side).join("target/python"), &["dovy-installed", "dovy-requirements.txt"]);
        let lock = std::fs::read_to_string(dir.join(side).join("dovy.lock")).ok();
        (o.status.code(), text(&o), lock, env)
    };
    let host = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("macos", _) => "macos-x64",
        ("linux", "aarch64") => "linux-arm64",
        _ => "linux-x64",
    };
    let other = if host == "linux-x64" { "linux-arm64" } else { "linux-x64" };
    for args in [
        vec!["fetch", "--target", other],
        vec!["fetch"],
        vec!["fetch", "--target", other, "--target", "windows-x64"],
        vec!["--offline", "fetch", "--target", other],
    ] {
        let (want, got) = (fetch("rust", &args), fetch("dovy", &args));
        assert_eq!(want, got, "{args:?}");
        assert_eq!(want.0, Some(0), "{args:?}: {}", want.1);
    }
    let (_, out, _, env) = fetch("dovy", &["fetch", "--target", other]);
    assert!(out.contains(&format!("Installed the Python packages for {other}")), "{out}");
    assert!(env.iter().any(|(p, _)| p.contains(&format!("-{other}/site/greet/"))), "{env:?}");
    // Offline, a target whose packages are not locked is refused alike.
    let args = ["--offline", "fetch", "--target", "macos-x64"];
    if host != "macos-x64" {
        let (want, got) = (fetch("rust", &args), fetch("dovy", &args));
        assert_eq!(want, got);
    }
}

/// uv on Windows (15.3): fetched as a `.zip`, unpacked, and used by both
/// compilers to resolve and install a package from PyPI. The other tests
/// compare the environments on Unix, with pip and a local index.
#[test]
fn uv_installs_packages_on_windows() {
    if !cfg!(windows) {
        eprintln!("skipped: for Windows");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let exe = dovyc(&base);
    let mut locks = Vec::new();
    for (side, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovy", exe)] {
        let app = base.join(side);
        let home = base.join(format!("home-{side}"));
        write(&app.join("dovy.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n");
        write(&app.join("src/main.dovy"), "fun main() {\n    print(1)\n}\n");
        let step = |args: &[&str]| {
            let o = Command::new(&program)
                .args(args)
                .current_dir(&app)
                .env("DOVY_HOME", &home)
                .env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("NO_COLOR", "1")
                .output()
                .unwrap();
            assert!(o.status.success(), "{side}: {args:?}\n{}", text(&o));
            text(&o)
        };
        step(&["add", "--python", "six==1.17.0"]);
        let tools: Vec<PathBuf> =
            std::fs::read_dir(home.join("cache/tools")).unwrap().map(|e| e.unwrap().path().join("uv.exe")).collect();
        assert!(tools.iter().any(|t| t.is_file()), "{side}: {tools:?}");
        assert_eq!(step(&["python", "-c", "import six; print(six.__version__)"]).trim(), "1.17.0", "{side}");
        locks.push(std::fs::read_to_string(app.join("dovy.lock")).unwrap());
    }
    assert_eq!(locks[0], locks[1]);
}
