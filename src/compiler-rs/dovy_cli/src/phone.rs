// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy run --target android-x64` or `android-arm64`, with `--watch` or
//! without (chapter 30.8): a Dovy-UI application built, installed and
//! started on the emulator or the phone that is connected, through `adb`.
//!
//! - The package is the one of a Dovy-UI application for Android, a C
//!   library that uses the Android shell (`products/ui/shell-android`);
//!   the shell's `apk.sh` makes the APK of the library built here, one
//!   that may be debugged, so that `run-as` reaches the application's
//!   files.
//! - The application is named `cc.dovy.<name>`, or what
//!   `DOVY_ANDROID_APP` says. `ANDROID_SERIAL` chooses among several
//!   devices, as for `adb`.
//! - A process of `adb` stands for the application: it shows what the
//!   application prints, and ends with it.
//! - For live reload, the application's own folder holds what the build's
//!   folder holds on a computer: its state, the patches, the file that
//!   names the next one, and the answer.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an application has to start.
const STARTS: Duration = Duration::from_secs(60);

/// How long it has to answer that it loaded a patch: an emulator without
/// the processor's help is slow.
const PATCHED: Duration = Duration::from_secs(15);

/// The application of this run.
#[derive(Clone)]
struct App {
    /// `cc.dovy.hello`.
    id: String,
    /// The name of the library and of the package.
    name: String,
    /// The package's folder, and the shell's.
    root: PathBuf,
    shell: PathBuf,
}

static APP: Mutex<Option<App>> = Mutex::new(None);

/// Whether what is built runs on a phone, or an emulator of one.
pub(crate) fn chosen() -> bool {
    crate::targets::android(crate::targets::current())
}

/// What `unit` is as an application for a phone.
pub(crate) fn prepare(unit: &crate::project::Unit) -> Result<(), String> {
    let shell = unit
        .files
        .iter()
        .find(|f| f.package == "uishellandroid")
        .and_then(|f| f.path.parent()?.parent().map(Path::to_path_buf))
        .filter(|dir| dir.join("apk.sh").is_file());
    let (Some(shell), Some(root), true) = (shell, unit.root.clone(), unit.library) else {
        return Err(format!(
            "`{}` is not an application for Android: one is a package with `[lib] type = \"c\"` that uses \
             `uishellandroid`, as products/ui/examples/hello-android",
            unit.name
        ));
    };
    if cfg!(windows) {
        return Err("`dovy run` makes an Android application with a shell script, on Linux and macOS only".into());
    }
    let id = std::env::var("DOVY_ANDROID_APP").ok().filter(|v| !v.is_empty());
    let id = id.unwrap_or_else(|| format!("cc.dovy.{}", unit.name.replace('-', "_")));
    // It is part of commands the device's shell reads.
    if !id.contains('.') || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return Err(format!("`{id}` is not the name of an Android application, such as `cc.dovy.hello`"));
    }
    *APP.lock().unwrap() = Some(App { id, name: unit.name.clone(), root, shell });
    Ok(())
}

fn app() -> Result<App, String> {
    APP.lock().unwrap().clone().ok_or_else(|| "no application was built".into())
}

/// `adb`: `ADB`, an SDK's, else the one on the `PATH`.
fn adb() -> Command {
    if let Some(adb) = std::env::var_os("ADB").filter(|v| !v.is_empty()) {
        return Command::new(adb);
    }
    let found =
        crate::toolchain::android_sdks().into_iter().map(|s| s.join("platform-tools/adb")).find(|p| p.is_file());
    Command::new(found.unwrap_or_else(|| "adb".into()))
}

/// Runs `adb` with `args`, `input` on its standard input.
fn ask(args: &[&str], input: &[u8]) -> Result<Output, String> {
    use std::io::Write;
    let cannot = |e: std::io::Error| {
        format!("cannot run adb: {e}; it comes with the Android SDK's platform-tools (set ANDROID_HOME)")
    };
    let mut child = adb()
        .args(args)
        .stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    if let Some(mut to) = child.stdin.take() {
        to.write_all(input).map_err(cannot)?;
    }
    child.wait_with_output().map_err(cannot)
}

/// The same, which fails when `adb` or the device's command does.
fn tell(args: &[&str], input: &[u8]) -> Result<String, String> {
    let out = ask(args, input)?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        return Ok(text);
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(format!("adb {}: {}", args.first().unwrap_or(&""), if why.is_empty() { text } else { why }))
}

/// Writes `bytes` to `name` in the application's files, whole: under
/// another name first.
fn put(app: &App, name: &str, bytes: &[u8]) -> Result<(), String> {
    let command = format!(
        "run-as {} sh -c 'mkdir -p files && cat > files/{name}.part && mv files/{name}.part files/{name}'",
        app.id
    );
    tell(&["shell", "-T", &command], bytes).map(|_| ())
}

/// The application's files, as it names them.
fn files(app: &App) -> String {
    format!("/data/data/{}/files", app.id)
}

/// Makes the APK of the library `lib`, installs it and starts it: the
/// process that stands for it.
pub(crate) fn start(lib: &Path, round: usize) -> Result<Child, String> {
    let app = app()?;
    let abi = crate::java::android_abi(crate::targets::name_of(crate::targets::current()));
    let has = tell(&["shell", "getprop ro.product.cpu.abilist"], b"").map_err(|e| {
        format!("{e}\nstart an emulator, or connect a phone with USB debugging on, then `dovy run` again")
    })?;
    if !has.split(',').any(|a| a.trim() == abi) {
        let other = if abi == "x86_64" { "android-arm64" } else { "android-x64" };
        return Err(format!("the device runs {has}, not {abi}: use `--target {other}`"));
    }
    let apk = lib.with_extension("apk");
    let made = Command::new("sh")
        .arg(app.shell.join("apk.sh"))
        .args(["-d", "-p", &app.id, "-a", abi, "-L"])
        .arg(lib)
        .arg("-o")
        .arg(&apk)
        .arg(&app.root)
        .envs(crate::toolchain::android_ndk().map(|ndk| ("DOVY_ANDROID_NDK", ndk)))
        .envs(
            crate::toolchain::android_sdks()
                .into_iter()
                .find(|s| s.join("platforms").is_dir())
                .map(|s| ("ANDROID_HOME", s)),
        )
        .output()
        .map_err(|e| format!("cannot run apk.sh: {e}"))?;
    if !made.status.success() {
        return Err(format!("the APK was not made:\n{}", String::from_utf8_lossy(&made.stderr).trim()));
    }
    tell(&["install", "-r", "-t", &apk.display().to_string()], b"")?;
    let _ = tell(&["shell", &format!("am force-stop {}", app.id)], b"");
    let mut old = vec!["ui-hot", "ui-hot-done"];
    if round == 1 {
        old.push("ui-state");
    }
    let old: Vec<String> = old.iter().map(|e| format!("files/{}.{e}", app.name)).collect();
    tell(&["shell", &format!("run-as {} sh -c 'rm -f {} files/{}.hot*.so'", app.id, old.join(" "), app.name)], b"")?;
    let (dir, name) = (files(&app), &app.name);
    let mut env = Vec::new();
    if crate::hot::watching() {
        env.push(format!("DOVY_UI_STATE={dir}/{name}.ui-state"));
    }
    if crate::hot::active() {
        env.push(format!("DOVY_UI_HOT={dir}/{name}.ui-hot"));
    }
    env.extend(
        ["DOVY_UI_RENDERER", "DOVY_UI_TEST"].iter().filter_map(|v| Some(format!("{v}={}", std::env::var(v).ok()?))),
    );
    let started = tell(
        &["shell", &format!("am start -W -n {}/cc.dovy.ui.DovyActivity --es dovy.env '{}'", app.id, env.join(";"))],
        b"",
    )?;
    if started.contains("Error") {
        return Err(format!("the application did not start: {started}"));
    }
    let until = Instant::now() + STARTS;
    let pid = loop {
        if let Ok(pid) = tell(&["shell", &format!("pidof {}", app.id)], b"")
            && let Ok(pid) = pid.parse::<u32>()
        {
            break pid;
        }
        if Instant::now() > until {
            return Err("the application ended as it started; `adb logcat` says why".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    // Its output, for as long as it lives.
    let follow = format!(
        "logcat -v raw --pid={pid} -s dovy:* AndroidRuntime:E DEBUG:F & l=$!; while [ -d /proc/{pid} ]; do sleep 1; done; sleep 1; kill $l"
    );
    adb().args(["shell", "-T", &follow]).stdin(Stdio::null()).spawn().map_err(|e| format!("cannot run adb: {e}"))
}

/// Ends the application `child` stands for.
pub(crate) fn stop(child: &mut Child) {
    if let Ok(app) = app() {
        let _ = ask(&["shell", &format!("am force-stop {}", app.id)], b"");
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Hands patch `n`, the library `lib`, to the application and waits for
/// its answer.
pub(crate) fn patch(lib: &Path, n: u32, pairs: &[(String, String)]) -> Result<(), String> {
    let app = app()?;
    let done = format!("run-as {} cat files/{}.ui-hot-done", app.id, app.name);
    if tell(&["shell", &done], b"").is_err() {
        return Err("the application has not shown its first frame yet".into());
    }
    let bytes = std::fs::read(lib).map_err(|e| format!("cannot read {}: {e}", lib.display()))?;
    let name = lib.file_name().and_then(|n| n.to_str()).ok_or("the patch's name is not text")?;
    put(&app, name, &bytes)?;
    let mut text = format!("{n}\t{}/{name}\n", files(&app));
    for (old, new) in pairs {
        text.push_str(&format!("{old}\t{new}\n"));
    }
    put(&app, &format!("{}.ui-hot", app.name), text.as_bytes())?;
    let until = Instant::now() + PATCHED;
    while Instant::now() < until {
        if let Ok(answer) = tell(&["shell", &done], b"")
            && let Some(rest) = answer.strip_prefix(&format!("{n} "))
        {
            return if rest.trim() == "ok" { Ok(()) } else { Err(rest.trim().to_string()) };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("the application did not answer: it is not on the screen".into())
}
