// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The Python environments of the compiler written in Dovy
//! (`compiler/src/driver/pyenv.dovy`, roadmap Phase 3 step 5) against this
//! compiler's (`python.rs`): for a project with `[python-dependencies]`
//! from a local index and one with a pinned `[python] version` from a local
//! directory of interpreters, `dovyc unit` must write the same lock file,
//! the same environment under `target/python` (its marker and requirements
//! file, and the same files), unpack the same interpreter into `dovy`'s
//! cache and generate the same `python` package as `dovy unit`, and fail
//! with the same messages. A program built by `dovyc` finds the packages.
//! Skipped where no Python 3.12 or newer with `python3-config` is
//! installed.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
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
            c.arg("unit").arg(root().join("std")).arg(".").arg(out);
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

#[test]
fn python_dependencies_make_the_same_environment() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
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
        build.arg("--std").arg(root().join("std")).arg("--prelude").arg(root().join("crates/dovy_hir/src"));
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
    let dir = tmp.path().canonicalize().unwrap();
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
