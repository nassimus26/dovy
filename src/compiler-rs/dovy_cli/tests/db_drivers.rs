// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The drivers of the `db-drivers` module (docs/03-building-by-module.md):
//! each check in `src/packages/drivers/<driver>/checks/` is a program built as a
//! project that depends on its driver by path, as a user's would. A check
//! with a `.out` file runs and prints it (on its `.in` file when there is
//! one); a check with an `.err` file must not compile, and reports it.
//! With `DOVY_BLESS` set, the expected files are written. `DOVY_MODULES`
//! without `db-drivers` skips them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn drivers() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/drivers").canonicalize().unwrap()
}

fn selected() -> bool {
    match std::env::var("DOVY_MODULES") {
        Ok(list) => list.split(',').any(|m| m.trim() == "db-drivers" || m.trim() == "all"),
        Err(_) => true,
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// A project in a temporary directory holding `program`, as `src/main.dovy`
/// when it runs and as `src/<name>.dovy` when it is only checked, that
/// depends on `driver`, and on the other packages of `db-drivers` a line
/// `// with: sqlite, postgres` of the program names.
fn project(driver: &Path, program: &Path, runs: bool) -> tempfile::TempDir {
    let name = program.file_stem().unwrap().to_str().unwrap();
    let key = driver.file_name().unwrap().to_str().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dep = |p: &Path| p.display().to_string().replace('\\', "/");
    let mut deps = format!("{key} = {{ path = \"{}\" }}\n", dep(driver));
    let source = std::fs::read_to_string(program).unwrap_or_default();
    for line in source.lines().filter_map(|l| l.strip_prefix("// with:")) {
        for other in line.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            deps.push_str(&format!("{other} = {{ path = \"{}\" }}\n", dep(&drivers().join(other))));
        }
    }
    std::fs::write(
        tmp.path().join("dovy.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{deps}"),
    )
    .unwrap();
    std::fs::create_dir(tmp.path().join("src")).unwrap();
    let file = if runs { "main.dovy".to_string() } else { format!("{name}.dovy") };
    std::fs::copy(program, tmp.path().join("src").join(file)).unwrap();
    tmp
}

fn dovy(dir: &Path, args: &[&str], input: Option<Vec<u8>>) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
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

/// Compare with the expected file, or write it when blessing.
fn expect(path: &Path, actual: &str) -> Option<String> {
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(path, actual).unwrap();
        return None;
    }
    let expected = std::fs::read_to_string(path).map(|s| s.replace("\r\n", "\n")).unwrap_or_default();
    (expected != actual).then(|| format!("{}:\n--- expected\n{expected}--- actual\n{actual}", path.display()))
}

/// The checks of every driver, or of the drivers named in
/// `DOVY_DRIVERS` (`postgres,mysql`).
fn checks() -> Vec<(PathBuf, PathBuf)> {
    let only = std::env::var("DOVY_DRIVERS").unwrap_or_default();
    let mut out = Vec::new();
    for driver in std::fs::read_dir(drivers()).unwrap().flatten().map(|e| e.path()) {
        let name = driver.file_name().unwrap().to_string_lossy().to_string();
        if !only.is_empty() && !only.split(',').any(|d| d.trim() == name) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(driver.join("checks")) else { continue };
        for p in entries.flatten().map(|e| e.path()) {
            if p.extension().is_some_and(|e| e == "dovy") {
                out.push((driver.clone(), p));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn the_database_drivers_pass_their_checks() {
    if !selected() {
        return;
    }
    let mut failures = Vec::new();
    for (driver, program) in checks() {
        let name = program.file_name().unwrap().to_string_lossy().to_string();
        let err = program.with_extension("err");
        if err.exists() {
            let tmp = project(&driver, &program, false);
            let out = dovy(tmp.path(), &["check"], None);
            if out.status.success() {
                failures.push(format!("{name}: compiled, but must not"));
                continue;
            }
            failures.extend(expect(&err, &text(&out.stderr)));
            continue;
        }
        let tmp = project(&driver, &program, true);
        let input = std::fs::read(program.with_extension("in")).ok();
        let out = dovy(tmp.path(), &["run"], input);
        if !out.status.success() {
            failures.push(format!("{name}: failed with {:?}\n{}", out.status.code(), text(&out.stderr)));
            continue;
        }
        failures.extend(expect(&program.with_extension("out"), &text(&out.stdout)));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
