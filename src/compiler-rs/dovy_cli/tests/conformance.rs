// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conformance suite in `tests/conformance`: see its README.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard};

fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance")
}

fn dovy(dir: &Path, args: &[&str]) -> Output {
    dovy_with_input(dir, args, None, &[])
}

/// Run `dovy`, with `input` as its standard input when given, and the
/// program on `threads` carriers when given.
fn dovy_with_input(dir: &Path, args: &[&str], input: Option<Vec<u8>>, env: &[(&str, &str)]) -> Output {
    execute(Path::new(env!("CARGO_BIN_EXE_dovy")), dir, args, input, env)
}

/// Run `exe` in `dir`, as [`dovy_with_input`] runs `dovy`.
fn execute(exe: &Path, dir: &Path, args: &[&str], input: Option<Vec<u8>>, env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(exe);
    command.envs(env.iter().copied());
    let mut child = command
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        // The full engine of `script` (chapter 31.10) runs scripts in this
        // `dovy`.
        .env("DOVY_SCRIPT_WORKER", env!("CARGO_BIN_EXE_dovy"))
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("dovy runs");
    if let Some(bytes) = input {
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || stdin.write_all(&bytes));
    }
    child.wait_with_output().expect("dovy runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// The suite's programs in `dir`; with `DOVY_CONFORMANCE_ONLY` set to
/// name prefixes separated by commas, only the programs whose names start
/// with one (the Windows sockets job runs the networking programs so).
fn programs(dir: &Path) -> Vec<PathBuf> {
    let only = std::env::var("DOVY_CONFORMANCE_ONLY").unwrap_or_default();
    let prefixes: Vec<&str> = only.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            prefixes.is_empty() || prefixes.iter().any(|pre| name.starts_with(pre))
        })
        .collect();
    out.sort();
    // `DOVY_CONFORMANCE_SHARD=i/n`: every n-th program from the i-th, so
    // that n jobs run the suite between them, each with its share of the
    // slow programs (those of one package sort together).
    if let Ok(shard) = std::env::var("DOVY_CONFORMANCE_SHARD")
        && let Some((i, n)) = shard.split_once('/')
    {
        let (i, n): (usize, usize) = (i.trim().parse().expect("shard index"), n.trim().parse().expect("shard count"));
        assert!(n > 0 && i < n, "DOVY_CONFORMANCE_SHARD={shard}: the index is below the count");
        out = out.into_iter().enumerate().filter(|(k, _)| k % n == i).map(|(_, p)| p).collect();
    }
    out
}

fn bless() -> bool {
    std::env::var_os("DOVY_BLESS").is_some()
}

/// Compare with the expected file, or write it when blessing. Returns a
/// description of the difference.
fn expect(path: &Path, actual: &str) -> Option<String> {
    if bless() {
        std::fs::write(path, actual).unwrap();
        return None;
    }
    let expected = std::fs::read_to_string(path).map(|s| s.replace("\r\n", "\n")).unwrap_or_default();
    (expected != actual).then(|| format!("{}:\n--- expected\n{expected}--- actual\n{actual}", path.display()))
}

#[test]
fn programs_run_as_specified() {
    run_suite(Mode::Dev);
}

/// How the suite builds the programs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Dev,
    Release,
    /// Dev builds with the standard library compiled by LLVM and the
    /// program by Cranelift, linked together (chapter 21.8).
    Mixed,
}

/// Release builds go through LLVM (chapter 21.8) and must behave exactly
/// as dev builds: the same output, status, failures and stack traces.
#[test]
fn release_builds_run_as_specified() {
    if !clang_available("release") {
        return;
    }
    run_suite(Mode::Release);
}

/// Whether the LLVM backend can run. Without clang the release and mixed
/// suites are skipped, and say so; with `DOVY_CONFORMANCE=required` a
/// missing clang fails them instead, so that a run claiming conformance
/// has executed every build mode (chapter 25.10).
fn clang_available(mode: &str) -> bool {
    match dovy_codegen_llvm::find_clang() {
        Ok(_) => true,
        Err(e) if required() => {
            panic!("{mode} builds are required by DOVY_CONFORMANCE=required, but clang is missing: {e}")
        }
        Err(_) => {
            eprintln!("conformance ({mode}): SKIPPED, all programs: release builds need clang 15 or later");
            false
        }
    }
}

fn required() -> bool {
    std::env::var("DOVY_CONFORMANCE").is_ok_and(|v| v == "required")
}

/// Mixed builds call between code of both backends in both directions:
/// the program's code calls the standard library's, which calls back
/// through lambdas, method tables and the runtime's glue.
#[test]
fn mixed_builds_run_as_specified() {
    if !clang_available("mixed") {
        return;
    }
    run_suite(Mode::Mixed);
}

/// Held while `name` runs: the suites of the three modes run side by side,
/// and a program names its files in the temporary directory after the clock,
/// which two runs started at once can read alike. One would then delete the
/// files of the other.
fn turn(name: &str) -> MutexGuard<'static, ()> {
    static TURNS: Mutex<BTreeMap<String, &'static Mutex<()>>> = Mutex::new(BTreeMap::new());
    let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let turn = *turns.entry(name.to_string()).or_insert_with(|| Box::leak(Box::default()));
    drop(turns);
    turn.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_suite(mode: Mode) {
    let release = mode == Mode::Release;
    // Mixed builds run beside the others: their programs are built in a
    // directory of their own, so two builds of one program never share
    // the files `dovy run` writes.
    let mixed_tmp = std::env::temp_dir().join("dovy-mixed");
    std::fs::create_dir_all(&mixed_tmp).expect("a temporary directory");
    let mixed_tmp = mixed_tmp.to_string_lossy().into_owned();
    let mixed: [(&str, &str); 2] = [("DOVY_MIXED", "deps"), ("TMPDIR", &mixed_tmp)];
    let env: &[(&str, &str)] = if mode == Mode::Mixed { &mixed } else { &[] };
    // Without `..` in it: a program's failures name its file relative to
    // the directory it was built in.
    let dir = suite().join("run").canonicalize().expect("the suite's directory");
    // Windows gives a canonical path as `\\?\C:\...`, which `dovy` does not need.
    let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\").to_string());
    let work_dir = tempfile::tempdir().expect("a temporary directory");
    let work = work_dir.path().to_path_buf();
    let mut failures = Vec::new();
    let all = programs(&dir);
    let label = match mode {
        Mode::Dev => "dev",
        Mode::Release => "release",
        Mode::Mixed => "mixed",
    };
    eprintln!(
        "conformance ({label}): {} programs executed, 0 skipped, each on the default carriers and on one",
        all.len()
    );
    // A run narrowed by `DOVY_CONFORMANCE_ONLY` says which program it is
    // on, so that a slow or stuck one shows in the log.
    let narrowed =
        std::env::var_os("DOVY_CONFORMANCE_ONLY").is_some() || std::env::var_os("DOVY_CONFORMANCE_SHARD").is_some();
    let started = std::time::Instant::now();
    for program in all {
        let name = program.file_name().unwrap().to_str().unwrap();
        if narrowed {
            eprintln!("conformance ({label}): {name} at {:.0?}", started.elapsed());
        }
        let input = std::fs::read(program.with_extension("in")).ok();
        // `name.args`: the program's command line, one argument a line.
        let extra = std::fs::read_to_string(program.with_extension("args")).unwrap_or_default();
        // Built once, as `dovy run` builds it, and run twice: `dovy run`
        // would build it again for the second run, which doubled the
        // suite's time. The build goes to a directory of this mode's.
        let exe = work.join(format!("{}{}", name.trim_end_matches(".dovy"), std::env::consts::EXE_SUFFIX));
        let mut build =
            vec!["build".to_string(), program.display().to_string(), "-o".into(), exe.display().to_string()];
        if release {
            build.push("--release".into());
        }
        let build: Vec<&str> = build.iter().map(String::as_str).collect();
        let built = dovy_with_input(&dir, &build, None, env);
        // What `dovy run` would show of the build: its warnings, not the
        // line naming the executable, nor that the system's linker crashed
        // and another linked the program (GNU ld on the Arm runner), nor
        // that the MIR verifier, which only some builds run, gave up on a
        // large function.
        let build_err: String = text(&built.stderr)
            .lines()
            .filter(|l| {
                !["Built ", "warning: the linker crashed (signal ", "warning: the MIR verifier stopped after "]
                    .iter()
                    .any(|note| l.starts_with(note))
            })
            .map(|l| format!("{l}\n"))
            .collect();
        let args: Vec<&str> = extra.lines().collect();
        // `dovy run` runs programs in the `dev` profile (24.3).
        let run_env = [("DOVY_PROFILE", "dev")];
        let linked = built.status.success();
        let _turn = turn(name);
        let out = if linked {
            let mut out = execute(&exe, &dir, &args, input.clone(), &run_env);
            out.stderr = [build_err.as_bytes(), &out.stderr].concat();
            out
        } else {
            built
        };
        let fail_file = program.with_extension("fail");
        // On a single carrier too: fibers that never park must still let
        // the others run, through preemption (chapter 11.1).
        if !bless() && linked {
            let one = execute(&exe, &dir, &args, input, &[("DOVY_PROFILE", "dev"), ("DOVY_THREADS", "1")]);
            if one.status.code() != out.status.code() || one.stdout != out.stdout {
                failures.push(format!(
                    "{name}: on one carrier, exited with {:?} and printed\n{}{}",
                    one.status.code(),
                    text(&one.stdout),
                    text(&one.stderr)
                ));
            }
        }
        drop(running);
        let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
        // `name.status`: the exit status `main` gives, with what it wrote
        // on the standard error in `name.stderr`.
        if let Ok(status) = std::fs::read_to_string(program.with_extension("status")) {
            let want: i32 = status.trim().parse().expect("a `.status` file holds a number");
            if out.status.code() != Some(want) {
                failures.push(format!("{name}: expected status {want}, got {:?}\n{stderr}", out.status.code()));
                continue;
            }
            failures.extend(expect(&program.with_extension("stderr"), &stderr));
            failures.extend(expect(&program.with_extension("out"), &stdout));
            continue;
        }
        if fail_file.exists() || (bless() && out.status.code() == Some(70)) {
            if out.status.code() != Some(70) {
                failures.push(format!("{name}: expected a failure (status 70), got {:?}\n{stderr}", out.status.code()));
                continue;
            }
            failures.extend(expect(&fail_file, &stderr));
        } else if !out.status.success() {
            failures.push(format!("{name}: failed with {:?}\n{stderr}", out.status.code()));
            continue;
        }
        failures.extend(expect(&program.with_extension("out"), &stdout));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn errors_are_reported_as_specified() {
    let dir = suite().join("errors");
    let mut failures = Vec::new();
    let all = programs(&dir);
    eprintln!("conformance (errors): {} programs checked, 0 skipped", all.len());
    for program in all {
        let name = program.file_name().unwrap().to_str().unwrap();
        let out = dovy(&dir, &["check", name]);
        if out.status.success() {
            failures.push(format!("{name}: compiled, but must not"));
            continue;
        }
        failures.extend(expect(&program.with_extension("err"), &text(&out.stderr)));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The sections of the specification that each program names in its
/// leading comment, written in parentheses, `(9.4)`, or after `chapter`
/// or `section`. A program that names a section the specification does
/// not have fails. With `DOVY_BLESS`, the rule-to-test inventory,
/// `tests/conformance/INVENTORY.md`, is written: every numbered section,
/// with the programs that name it (chapter 25.10).
#[test]
fn programs_name_existing_sections() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../spec");
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&spec)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    for file in files {
        for line in std::fs::read_to_string(&file).unwrap().lines() {
            let heading = line.trim_start_matches('#');
            if heading.len() == line.len() || !heading.starts_with(' ') || line.len() - heading.len() > 4 {
                continue;
            }
            let heading = heading.trim();
            let number = heading.split(' ').next().unwrap();
            if section_number(number) {
                sections.push((number.to_string(), heading[number.len()..].trim().to_string()));
            }
        }
    }
    let known: std::collections::HashSet<&str> = sections.iter().map(|(n, _)| n.as_str()).collect();
    let mut named: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut failures = Vec::new();
    let mut unnamed = 0;
    for kind in ["run", "errors"] {
        for program in programs(&suite().join(kind)) {
            let refs = named_sections(&std::fs::read_to_string(&program).unwrap());
            if refs.is_empty() {
                unnamed += 1;
            }
            let name = format!("{kind}/{}", program.file_name().unwrap().to_str().unwrap());
            for r in refs {
                if !known.contains(r.as_str()) {
                    failures.push(format!("{name} names section {r}, which the specification does not have"));
                }
                named.entry(r).or_default().push(name.clone());
            }
        }
    }
    let covered = sections.iter().filter(|(n, _)| named.contains_key(n)).count();
    eprintln!(
        "conformance inventory: {covered} of {} numbered sections are named by a program; {unnamed} programs name no section",
        sections.len()
    );
    if bless() {
        let mut out = String::from(
            "# Conformance inventory\n\nGenerated by `DOVY_BLESS=1 cargo test --test conformance`: each numbered\nsection of the specification, with the programs that name it. A section\nwith no program is a gap of the suite (chapter 25.10).\n\n| Section | Programs |\n|---|---|\n",
        );
        for (number, title) in &sections {
            let progs = named.get(number).map(|p| p.join(", ")).unwrap_or_else(|| "none".into());
            out.push_str(&format!("| {number} {title} | {progs} |\n"));
        }
        out.push_str(&format!(
            "\n{covered} of {} sections named; {unnamed} programs name no section.\n",
            sections.len()
        ));
        std::fs::write(suite().join("INVENTORY.md"), out).unwrap();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn section_number(s: &str) -> bool {
    let mut parts = s.split('.');
    let ok = |p: Option<&str>| p.is_some_and(|p| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// The section numbers named in a program's leading comment.
fn named_sections(source: &str) -> std::collections::BTreeSet<String> {
    let mut comment = String::new();
    for line in source.lines().skip(2) {
        match line.strip_prefix("//") {
            Some(text) => {
                comment.push_str(text);
                comment.push(' ');
            }
            None if line.trim().is_empty() && comment.is_empty() => {}
            None => break,
        }
    }
    let mut places: Vec<&str> = Vec::new();
    let mut rest = comment.as_str();
    while let Some(open) = rest.find('(') {
        let inner = &rest[open + 1..];
        let close = inner.find(')').unwrap_or(inner.len());
        places.push(&inner[..close]);
        rest = &inner[close..];
    }
    for word in ["chapter ", "chapters ", "section ", "sections "] {
        for (at, _) in comment.match_indices(word) {
            let after = &comment[at + word.len()..];
            let end = after.find(|c: char| !(c.is_ascii_digit() || " .,and".contains(c))).unwrap_or(after.len());
            places.push(&after[..end]);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for place in places {
        for token in place.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
            let token = token.trim_end_matches('.');
            if section_number(token) {
                out.insert(token.to_string());
            }
        }
    }
    out
}
