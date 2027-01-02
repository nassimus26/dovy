// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live reload of changed functions (chapter 30.8): under `dovy run
//! --watch`, a change to the body of a function of a Dovy-UI program is
//! loaded into the running program, which runs its components again,
//! instead of restarting it; so are new functions and types. A change no
//! patch can carry restarts it. On Windows every change restarts it.

#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

const PROGRAM: &str = r#"import ui.{Window, Text, state}

@Foreign("getpid")
unsafe fun getpid(): c.Int

fun label(): String = "first"

fun Shown() {
    let runs = state(0)
    print("shown ${label()} in ${unsafe { getpid() }}")
    Text(label())
}

fun main() {
    let w = Window("hot") { Shown() }
    while true {
        let _ = w.takePatches()
        w.frame()
        sleep(50ms)
    }
}
"#;

/// The lines of the watch's output, from both of its streams, as they come.
fn lines(child: &mut std::process::Child) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let t2 = tx.clone();
    std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).for_each(|l| drop(tx.send(l))));
    std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).for_each(|l| drop(t2.send(l))));
    rx
}

/// The first line holding `what` since line `from` of `seen`, waiting for
/// it when it has not come yet: the program's output and the watch's
/// come in either order.
fn until(rx: &mpsc::Receiver<String>, what: &str, seen: &mut Vec<String>, from: usize) -> String {
    if let Some(line) = seen[from..].iter().find(|l| l.contains(what)) {
        return line.clone();
    }
    let end = Instant::now() + Duration::from_secs(300);
    while Instant::now() < end {
        if let Ok(line) = rx.recv_timeout(Duration::from_secs(1)) {
            seen.push(line.clone());
            if line.contains(what) {
                return line;
            }
        }
    }
    panic!("no line with {what:?}:\n{}", seen.join("\n"));
}

#[test]
#[cfg(not(windows))]
fn a_changed_function_is_loaded_into_the_running_program() {
    scenario(PROGRAM, None, &[]);
}

/// The same under Wine, for a Windows program linked by MinGW's
/// conventions: when this `dovy` carries the Windows runtime
/// (`DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu`) and Wine is installed.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_changed_function_is_loaded_into_a_windows_program_under_wine() {
    under_wine("windows-x64-gnu", "windows-gnu");
}

/// And for one linked by MSVC's conventions, whose patches reach the
/// program's data through pointers: with that runtime
/// (`x86_64-pc-windows-msvc`), and the Windows SDK's and the C runtime's
/// import libraries where `DOVY_SYSROOT_WINDOWS_X64` and `LIB` say.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_changed_function_is_loaded_into_a_program_linked_as_msvc_does_under_wine() {
    if std::env::var_os("DOVY_SYSROOT_WINDOWS_X64").is_none() {
        eprintln!("skipped: no MSVC libraries (DOVY_SYSROOT_WINDOWS_X64 names them)");
        return;
    }
    under_wine("windows-x64", "windows-msvc");
}

/// Linked by Microsoft's linker, on Windows, the program starts, and
/// starts again after a change.
#[test]
#[cfg(windows)]
fn a_changed_program_is_started_again_on_windows() {
    let program = for_windows();
    let Watched { dir, main, mut child, rx } = watch(&program, None, &[]);
    let mut seen = Vec::new();
    let first = until(&rx, "shown first", &mut seen, 0);
    let from = seen.len();
    std::fs::write(&main, program.replace("\"first\"", "\"second\"")).unwrap();
    let second = until(&rx, "shown second", &mut seen, from);
    assert_ne!(second.rsplit(' ').next(), first.rsplit(' ').next(), "another process: {}", seen.join("\n"));
    // The watch and the program it runs.
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID"]).arg(child.id().to_string()).output();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The program, which asks Windows for its process's number.
#[cfg(any(windows, all(target_os = "linux", target_arch = "x86_64")))]
fn for_windows() -> String {
    PROGRAM.replace(
        "@Foreign(\"getpid\")\nunsafe fun getpid(): c.Int",
        "@Foreign(\"GetCurrentProcessId\")\nunsafe fun getpid(): u32",
    )
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn under_wine(target: &str, runtime: &str) {
    let wine = "/usr/lib/wine/wine64";
    if !option_env!("DOVY_RUNTIME_TARGETS").unwrap_or("").contains(runtime) || !std::path::Path::new(wine).is_file() {
        eprintln!("skipped: needs the runtime of {target} in this dovy and {wine}");
        return;
    }
    let program = for_windows();
    let prefix = std::env::temp_dir().join(format!("dovy-hot-wine-{target}-{}", std::process::id()));
    // Wine 9 aborts at start when TMPDIR is set.
    let runner = format!("env -u TMPDIR WINEDEBUG=-all WINEPREFIX={} {wine}", prefix.display());
    scenario(&program, Some(target), &[("DOVY_TEST_RUNNER", runner.as_str())]);
    let _ = std::fs::remove_dir_all(&prefix);
}

/// A watch of a project that runs the program.
struct Watched {
    dir: PathBuf,
    /// The program's source, for the changes.
    main: PathBuf,
    child: std::process::Child,
    rx: mpsc::Receiver<String>,
}

fn watch(program: &str, target: Option<&str>, env: &[(&str, &str)]) -> Watched {
    let dir = std::env::temp_dir().join(format!("dovy-hot-{}-{}", std::process::id(), target.unwrap_or("host")));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let ui = root().join("products/ui/core");
    std::fs::write(
        dir.join("dovy.toml"),
        format!("[package]\nname = \"hot\"\nversion = \"0.1.0\"\n\n[dependencies]\nui = {{ path = {:?} }}\n", ui),
    )
    .unwrap();
    let main = dir.join("src/main.dovy");
    std::fs::write(&main, program).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dovy"));
    cmd.args(["run", "--watch"]);
    if let Some(t) = target {
        cmd.args(["--target", t]);
    }
    cmd.envs(env.iter().copied());
    let mut child = cmd
        .current_dir(&dir)
        .env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let rx = lines(&mut child);
    Watched { dir, main, child, rx }
}

#[cfg(not(windows))]
fn scenario(program: &str, target: Option<&str>, env: &[(&str, &str)]) {
    let Watched { dir, main, mut child, rx } = watch(program, target, env);
    let mut seen = Vec::new();
    let first = until(&rx, "shown first", &mut seen, 0);
    let pid = first.rsplit(' ').next().unwrap().to_string();

    // The body of a function: loaded in place, the components run again.
    let from = seen.len();
    std::fs::write(&main, program.replace("\"first\"", "\"second\"")).unwrap();
    let reloaded = until(&rx, "reloaded", &mut seen, from);
    assert!(reloaded.contains("1 function replaced"), "{reloaded}");
    let second = until(&rx, "shown second", &mut seen, from);
    assert_eq!(second.rsplit(' ').next().unwrap(), pid, "the same process: {}", seen.join("\n"));

    // A new function, called from a changed one.
    let third = program
        .replace("fun label(): String = \"first\"", "fun label(): String = word()\n\nfun word(): String = \"third\"");
    let from = seen.len();
    std::fs::write(&main, &third).unwrap();
    let again = until(&rx, "shown third", &mut seen, from);
    assert_eq!(again.rsplit(' ').next().unwrap(), pid, "{}", seen.join("\n"));

    // New types behind a trait, a new generic instance and a closure that
    // captures: in place too.
    let fourth = third.replace(
        "fun word(): String = \"third\"",
        "trait Says { fun say(): String }\n\n\
         class Word(pub w: String) : Says {\n    fun say(): String = w\n}\n\n\
         value Loud(w: String) : Says {\n    fun say(): String = \"$w!\"\n}\n\n\
         fun word(): String {\n    let all: List<any Says> = [Word(\"fourth\"), Loud(\"so\")]\n    \
         let sep = \"-\"\n    return all.map { s -> s.say() + sep }.join(\"\")\n}",
    );
    let from = seen.len();
    std::fs::write(&main, &fourth).unwrap();
    let again = until(&rx, "shown fourth-so!-", &mut seen, from);
    assert_eq!(again.rsplit(' ').next().unwrap(), pid, "{}", seen.join("\n"));

    // A state before the others, of another type, and another class of the
    // types the last patch brought, tested for.
    let fifth = fourth
        .replace("    let runs = state(0)\n", "    let mode = state(\"fifth\")\n    let runs = state(0)\n")
        .replace("shown ${label()}", "shown ${mode.value} ${label()}")
        .replace("Loud(\"so\")]", "Loud(\"so\"), Word(\"on\")]")
        .replace("s.say() + sep", "(if s is Word then \"w:\" else \"\") + s.say() + sep");
    let from = seen.len();
    std::fs::write(&main, &fifth).unwrap();
    let again = until(&rx, "shown fifth w:fourth-so!-w:on-", &mut seen, from);
    assert_eq!(again.rsplit(' ').next().unwrap(), pid, "{}", seen.join("\n"));

    // A type of the running program with another field: its values are laid
    // out otherwise, so the program starts again.
    let from = seen.len();
    std::fs::write(&main, fifth.replace("class Word(pub w: String)", "class Word(pub w: String, pub n: Int = 6)"))
        .unwrap();
    let why = until(&rx, "not reloaded in place", &mut seen, from);
    assert!(why.contains("the type `Word` changed"), "{why}");
    let sixth = until(&rx, "shown fifth", &mut seen, from);
    let pid = sixth.rsplit(' ').next().unwrap().to_string();
    assert_ne!(pid, again.rsplit(' ').next().unwrap(), "{}", seen.join("\n"));

    // What `main` did when it started is done: it starts again for that.
    let from = seen.len();
    std::fs::write(&main, fifth.replace("Window(\"hot\")", "Window(\"hotter\")")).unwrap();
    let why = until(&rx, "not reloaded in place", &mut seen, from);
    assert!(why.contains("changed"), "{why}");

    let _ = Command::new("kill").arg("-TERM").arg(child.id().to_string()).status();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
