// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy run --watch` (chapter 18.7): the program is built and started,
//! and built and started again whenever a file of it changes.
//!
//! - What is watched: every source file of the unit (the project's, its
//!   dependencies' and the standard library's), `dovy.toml`, and the
//!   files under `config/` and `migrations/`. Their dates and those of
//!   their folders are looked at twenty times a second, and all is read
//!   again when one changed, and every few seconds in any case.
//! - A change is built first. Only when the build succeeds is the running
//!   program asked to end (`SIGTERM`, which `os.awaitShutdown` hears,
//!   17.12), ended by force if it has not left after `GRACE`, and the new
//!   one started. When the build fails its errors are shown and the last
//!   build keeps running.
//! - A program that ends by itself is reported with its status, and
//!   started again at the next change.
//! - The program runs from a copy of its own beside the build's output,
//!   so that a build never writes the file a running program is (Windows
//!   refuses that).
//! - A Dovy-UI program keeps its windows' state across the restarts
//!   (live reload, 30.8): `DOVY_UI_STATE` names a file beside the build
//!   that the program saves its state to after each change and reads on
//!   its first frame; it is emptied when the watch starts.
//! - A change that the running program can take is loaded into it
//!   instead (30.8, [`crate::hot`]): a patch holding what changed is
//!   built, and not the program, and the program, told by the file
//!   `DOVY_UI_HOT` names, loads it and answers. A program that does not
//!   answer within `PATCHED` is restarted as above.
//! - An Android application is installed and started on a phone or an
//!   emulator instead, and takes its patches there ([`crate::phone`]).
//! - Ctrl-C reaches the program and `dovy` alike, through the terminal.
//!   A `SIGTERM` or `SIGINT` sent to `dovy` alone ends the program first.

use crate::{BuildArgs, Failure, build, deps_options, project, run_dir, targets, workspace_members};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitCode};
use std::time::{Duration, Instant};

/// How often the files are looked at.
const EVERY: Duration = Duration::from_millis(50);

/// How often they are read again although none looks changed.
const ANYWAY: Duration = Duration::from_secs(5);

/// How long a program asked to end has before it is ended by force.
const GRACE: Duration = Duration::from_secs(5);

/// How long a running program has to answer that it loaded a patch.
const PATCHED: Duration = Duration::from_secs(3);

/// What a change is told by: the unit's name, then each watched file with
/// its contents.
pub(crate) type Seen = Result<(String, Vec<(PathBuf, Vec<u8>)>), String>;

pub fn run(args: &BuildArgs, program_args: &[String]) -> Result<ExitCode, Failure> {
    // The member `-p` chooses is the unit that is watched.
    let mut one = args.clone();
    if one.package.is_some()
        && let Some(members) = workspace_members(one.path.as_deref(), None, one.package.as_deref())?
    {
        one.path = members.into_iter().next();
        one.package = None;
    }
    asked::listen();
    crate::hot::begin();
    // The files are read for the target the builds are for, from the first.
    if let Some(name) = &one.target {
        crate::select_target(&targets::resolve(name)?.0)?;
    }
    let mut last: Option<Seen> = None;
    let mut name = String::from("dovy");
    let mut running: Option<(Child, PathBuf)> = None;
    let mut ended = true;
    let mut round = 0usize;
    let mut dates = Dates::default();
    loop {
        if let Some(signal) = asked::heard() {
            if let Some((child, live)) = &mut running {
                stop(child);
                let _ = std::fs::remove_file(live);
            }
            let _ = std::fs::remove_dir_all(run_dir());
            return Ok(ExitCode::from(128 + signal as u8));
        }
        let now = if last.is_none() || dates.changed() {
            // What is being written is read once it is whole.
            while dates.moved() {
                dates.look();
                std::thread::sleep(Duration::from_millis(10));
            }
            let since = std::time::SystemTime::now();
            let now = seen(one.path.as_deref(), &deps_options());
            dates = Dates::of(&now, one.path.as_deref(), since);
            Some(now).filter(|now| last.as_ref() != Some(now))
        } else {
            None
        };
        if let Some(now) = now {
            if let Ok((n, _)) = &now {
                name.clone_from(n);
            }
            if last.is_some() {
                eprintln!("[{name}] change seen, building");
            }
            crate::hot::runs(running.is_some() && !ended);
            let built = match &now {
                Ok(_) => build(&one, true),
                Err(message) => Err(Failure::Message(message.clone())),
            };
            // A change the running program can take without a restart.
            let built = match built {
                Ok(outputs) if !ended && running.is_some() => match crate::hot::outcome() {
                    Some(crate::hot::Outcome::Nothing) => {
                        crate::hot::settled();
                        eprintln!("[{name}] nothing that runs changed");
                        last = Some(now);
                        continue;
                    }
                    Some(crate::hot::Outcome::Patch { lib, n, pairs }) => match patch(&outputs[0], &lib, n, &pairs) {
                        Ok(()) => {
                            crate::hot::settled();
                            let what = if pairs.len() == 1 { "function" } else { "functions" };
                            eprintln!("[{name}] reloaded: {} {what} replaced in the running program", pairs.len());
                            last = Some(now);
                            continue;
                        }
                        Err(why) => {
                            eprintln!("[{name}] not reloaded ({why}); restarting");
                            // Only the patch was built.
                            crate::hot::runs(false);
                            build(&one, true)
                        }
                    },
                    Some(crate::hot::Outcome::Restart(why)) => {
                        eprintln!("[{name}] not reloaded in place: {why}");
                        Ok(outputs)
                    }
                    None => Ok(outputs),
                },
                other => other,
            };
            match built {
                Ok(outputs) => {
                    crate::hot::settled();
                    if let Some((child, live)) = &mut running {
                        stop(child);
                        let _ = std::fs::remove_file(live);
                    }
                    round += 1;
                    match start(&outputs[0], round, program_args) {
                        Ok(started) => {
                            eprintln!("[{name}] {}", if last.is_some() { "restarted" } else { "started" });
                            running = Some(started);
                            ended = false;
                        }
                        Err(message) => {
                            eprintln!("error: {message}");
                            running = None;
                            ended = true;
                        }
                    }
                }
                Err(failure) => {
                    if let Failure::Message(message) = failure {
                        eprintln!("error: {message}");
                    }
                    if ended {
                        eprintln!("[{name}] not started: the build failed; waiting for a change");
                    } else {
                        eprintln!("[{name}] not restarted: the build failed; the last build keeps running");
                    }
                }
            }
            last = Some(now);
        }
        if !ended
            && let Some((child, _)) = &mut running
            && let Ok(Some(status)) = child.try_wait()
        {
            let how = match crate::signal_of(status) {
                Some(n) => crate::signal_name(n),
                None => format!("status {}", status.code().unwrap_or(1)),
            };
            eprintln!("[{name}] ended with {how}; waiting for a change");
            ended = true;
        }
        std::thread::sleep(EVERY);
    }
}

/// When each watched file, and each folder that holds one, was last
/// written, and its size.
struct Dates {
    of: Vec<(PathBuf, Option<(std::time::SystemTime, u64)>)>,
    read: Instant,
    /// Whether one was written while they were read.
    late: bool,
}

impl Default for Dates {
    fn default() -> Dates {
        Dates { of: Vec::new(), read: Instant::now(), late: false }
    }
}

fn date(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    // A folder's date says what came to it or left.
    Some((meta.modified().ok()?, if meta.is_dir() { 0 } else { meta.len() }))
}

impl Dates {
    fn of(seen: &Seen, path: Option<&Path>, since: std::time::SystemTime) -> Dates {
        let mut paths = std::collections::BTreeSet::new();
        // A unit that did not load is read again at each turn.
        let files = seen.as_ref().map(|(_, files)| files.as_slice()).unwrap_or_default();
        for (file, _) in files {
            paths.insert(file.clone());
            paths.extend(file.parent().map(Path::to_path_buf));
        }
        let root = path.unwrap_or(Path::new("."));
        paths.extend(["config", "migrations", "src", "dovy.toml"].map(|n| root.join(n)));
        let of: Vec<_> = if files.is_empty() {
            Vec::new()
        } else {
            paths.into_iter().map(|p| (date(&p), p)).map(|(d, p)| (p, d)).collect()
        };
        let now = std::time::SystemTime::now();
        let late = of.iter().any(|(_, d)| d.is_some_and(|(t, _)| t >= since && t <= now));
        Dates { of, read: Instant::now(), late }
    }

    fn changed(&self) -> bool {
        self.of.is_empty() || self.late || self.read.elapsed() > ANYWAY || self.moved()
    }

    fn moved(&self) -> bool {
        self.of.iter().any(|(p, d)| date(p) != *d)
    }

    fn look(&mut self) {
        for (p, d) in &mut self.of {
            *d = date(p);
        }
        self.read = Instant::now();
    }
}

/// The unit's name and what it is made of, as it is on disk now.
pub(crate) fn seen(path: Option<&Path>, deps: &project::DepOptions) -> Seen {
    let unit = project::load(path, targets::current(), &std::env::temp_dir(), deps)?;
    let mut files: Vec<(PathBuf, Vec<u8>)> =
        unit.files.iter().map(|f| (f.path.clone(), f.text.clone().into_bytes())).collect();
    if let Some(root) = &unit.root {
        if let Ok(manifest) = std::fs::read(root.join("dovy.toml")) {
            files.push((root.join("dovy.toml"), manifest));
        }
        for dir in ["config", "migrations"] {
            read_under(&root.join(dir), &mut files);
        }
    }
    let name = unit.name.clone();
    crate::hot::keep(unit);
    Ok((name, files))
}

/// Every file under `dir`, in order, with its contents.
fn read_under(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            read_under(&path, out);
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.push((path, bytes));
        }
    }
}

/// Start the program built at `exe` from a copy of its own, so that the
/// next build does not write the file that runs.
fn start(exe: &Path, round: usize, args: &[String]) -> Result<(Child, PathBuf), String> {
    if crate::phone::chosen() {
        if !args.is_empty() {
            return Err("an application on a phone takes no arguments".into());
        }
        let child = crate::phone::start(exe, round)?;
        // The patches are linked with the library, which a build writes
        // again only to start the application again.
        crate::hot::started(exe);
        return Ok((child, exe.with_extension("apk")));
    }
    let mut name = exe.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(".run{round}"));
    // `hot.run1.exe` beside `hot.exe` (`set_extension` would replace
    // `.run1`, the copy then being the build's own file).
    if let Some(ext) = exe.extension() {
        name.push(".");
        name.push(ext);
    }
    let live = exe.with_file_name(name);
    std::fs::rename(exe, &live)
        .or_else(|_| std::fs::copy(exe, &live).map(|_| ()))
        .map_err(|e| format!("cannot write {}: {e}", live.display()))?;
    // A program built for another system runs under the program that runs
    // its tests there (19.12): Wine for Windows.
    let runner = match crate::STARTED_BY.get() {
        Some(words) => words.clone(),
        None => crate::test::runner_program(&[])?,
    };
    let mut command = match runner.split_first() {
        Some((program, words)) => {
            let mut c = std::process::Command::new(program);
            c.args(words).arg(&live);
            c
        }
        None => std::process::Command::new(&live),
    };
    // `dovy run` runs in the `dev` profile unless one is chosen (24.3).
    command.env("DOVY_PROFILE", dovy_hir::inject::profile().unwrap_or_else(|| "dev".into()));
    // Live reload (30.8): a Dovy-UI window saves its state to this file
    // after each change and the next build reads it back, so state lives
    // across restarts of one watch, never from one watch to the next.
    if std::env::var_os("DOVY_UI_STATE").is_none() {
        let state = ui_state(exe);
        if round == 1 {
            let _ = std::fs::remove_file(&state);
        }
        command.env("DOVY_UI_STATE", for_program(&state));
    }
    // Live reload of changed functions (30.8): the program loads the
    // patches this file names.
    if crate::hot::active() {
        let hot = ui_hot(exe);
        let _ = std::fs::remove_file(&hot);
        let _ = std::fs::remove_file(hot.with_extension("ui-hot-done"));
        command.env("DOVY_UI_HOT", for_program(&hot));
        crate::hot::started(&live);
    }
    let child = command.args(args).spawn().map_err(|e| format!("cannot run {}: {e}", live.display()))?;
    Ok((child, live))
}

/// Ask the program built at `exe` to load patch `n`, the library `lib`
/// replacing each of `pairs`, and wait for its answer.
fn patch(exe: &Path, lib: &Path, n: u32, pairs: &[(String, String)]) -> Result<(), String> {
    if crate::phone::chosen() {
        return crate::phone::patch(lib, n, pairs);
    }
    let file = ui_hot(exe);
    let done = file.with_extension("ui-hot-done");
    // A window whose shell asks for patches says so when it first looks
    // (`0 ready`); any other program is restarted without waiting.
    if !done.exists() {
        return Err("the program does not load patches (its window's shell does not ask for them)".into());
    }
    let _ = std::fs::remove_file(&done);
    let mut text = format!("{n}\t{}\n", for_program(lib));
    for (old, new) in pairs {
        text.push_str(&format!("{old}\t{new}\n"));
    }
    // Written whole, then renamed: the program never reads half of it.
    let part = file.with_extension("ui-hot-part");
    std::fs::write(&part, text).map_err(|e| format!("cannot write {}: {e}", part.display()))?;
    std::fs::rename(&part, &file).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    let until = Instant::now() + PATCHED;
    while Instant::now() < until {
        if let Ok(answer) = std::fs::read_to_string(&done)
            && let Some(rest) = answer.strip_prefix(&format!("{n} "))
        {
            let rest = rest.trim();
            return if rest == "ok" { Ok(()) } else { Err(rest.to_string()) };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("the program did not answer; only a Dovy-UI program loads patches".into())
}

/// `path` as the program sees it: under Wine, a Windows program reaches
/// the host's files through drive `Z:`.
fn for_program(path: &Path) -> String {
    let text = path.display().to_string();
    if targets::current().contains("windows") && !cfg!(windows) && text.starts_with('/') {
        format!("Z:{}", text.replace('/', "\\"))
    } else {
        text
    }
}

/// The file that tells a program built at `exe` which patch to load.
pub(crate) fn ui_hot(exe: &Path) -> PathBuf {
    let mut name = exe.file_stem().unwrap_or_default().to_os_string();
    name.push(".ui-hot");
    exe.with_file_name(name)
}

/// The file a Dovy-UI program built at `exe` keeps its state in between
/// two builds of one watch.
pub(crate) fn ui_state(exe: &Path) -> PathBuf {
    let mut name = exe.file_stem().unwrap_or_default().to_os_string();
    name.push(".ui-state");
    exe.with_file_name(name)
}

/// Ask the program to end, and end it by force when it has not left
/// after `GRACE`. Windows has no such request: the program is ended.
fn stop(child: &mut Child) {
    if crate::phone::chosen() {
        return crate::phone::stop(child);
    }
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    if cfg!(unix) {
        let asked = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(child.id().to_string())
            .status()
            .is_ok_and(|s| s.success());
        let until = Instant::now() + GRACE;
        while asked && Instant::now() < until {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Whether `dovy` itself was asked to end.
#[cfg(unix)]
mod asked {
    use std::sync::atomic::{AtomicI32, Ordering};

    static SIGNAL: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" {
        fn signal(signal: i32, handler: usize) -> usize;
    }

    extern "C" fn on(signal: i32) {
        SIGNAL.store(signal, Ordering::SeqCst);
    }

    /// Hear `SIGINT` and `SIGTERM` instead of ending on them.
    pub fn listen() {
        // SAFETY: `on` is a signal handler, and only stores an integer.
        unsafe {
            signal(2, on as *const () as usize);
            signal(15, on as *const () as usize);
        }
    }

    pub fn heard() -> Option<i32> {
        match SIGNAL.load(Ordering::SeqCst) {
            0 => None,
            n => Some(n),
        }
    }
}

/// On Windows Ctrl-C ends every program of the console, `dovy` and the
/// program it runs.
#[cfg(not(unix))]
mod asked {
    pub fn listen() {}

    pub fn heard() -> Option<i32> {
        None
    }
}
