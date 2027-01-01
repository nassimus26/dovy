// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The MIR of the compiler written in Dovy (`src/compiler/src/mir/`, roadmap
//! Phase 4 step 3) is checked against this one. `dovy mir-text` writes a
//! lowered program as text with nothing left out; `dovyc mir` reads that
//! text into its own MIR and writes it back, and the two must be the same
//! byte for byte. Every pass ported to Dovy is then checked the same way:
//! this compiler writes the program before and after the pass, and the
//! one written in Dovy must turn the first text into the second. With
//! `DOVY_MIR_RAW=1` this compiler leaves a program as lowering made it;
//! `dovyc mir-optimized` then cancels the retain and release pairs
//! (`opt::moves`) and leaves out the unreached runtime components
//! (`opt::components`, over `reach`), and must give the program this
//! compiler gives without the switch.
//!
//! The verifier is checked on programs it must refuse. `dovy mir-verify
//! --mutant SEED` breaks one function of a program as the seed says,
//! writes the broken program and prints this compiler's report on that
//! function; `dovyc mir-verify` must print the same report on it, word
//! for word: the same refusal at the same statement, by the same path,
//! or the same number of states explored when the proof goes through.
//! Unbroken programs are compared too, state for state.
//!
//! Lowering a program takes this compiler seconds in a test build, so one
//! conformance program in eight is taken, with every benchmark;
//! `DOVY_SELFHOST_ALL=1` takes them all.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// This compiler. In a test build it verifies the MIR of everything it
/// lowers, the standard library included, which is checked elsewhere and
/// would take these tests many times longer: here it is turned off, and
/// `dovy mir-verify` verifies what it is asked to all the same.
fn dovy() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    command.env("DOVY_VERIFY_MIR", "0");
    command
}

/// Build `src/compiler/` with this compiler and give the executable. The
/// tests run in parallel and the build writes into `compiler/target`, so
/// it is built once, by whichever test asks first, and copied into `dir`.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let name = if cfg!(windows) { "dovyc.exe" } else { "dovyc" };
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-selfhost-mir-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join(name);
        let out = dovy().arg("build").arg(root().join("src/compiler")).arg("-o").arg(&exe).output().expect("runs dovy");
        assert!(
            out.status.success(),
            "the compiler written in Dovy does not build:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        *built = Some(exe);
    }
    let exe = dir.join(name);
    std::fs::copy(built.as_ref().unwrap(), &exe).unwrap();
    exe
}

/// The programs whose MIR is compared.
fn programs() -> Vec<PathBuf> {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut run: Vec<PathBuf> = std::fs::read_dir(root().join("tests/conformance/run"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .collect();
    run.sort();
    // Always taken: a program one of the verifiers once refused wrongly,
    // and the counts that closing a cycle keeps.
    let named = |p: &Path| p.ends_with("boxed_element.dovy") || p.ends_with("cycles_last_use.dovy");
    let mut out: Vec<PathBuf> =
        run.into_iter().enumerate().filter(|(i, p)| all || i % 8 == 0 || named(p)).map(|(_, p)| p).collect();
    let mut bench: Vec<PathBuf> = std::fs::read_dir(root().join("bench/general"))
        .unwrap()
        .flatten()
        .map(|e| e.path().join("main.dovy"))
        .filter(|p| p.is_file())
        .collect();
    bench.sort();
    out.extend(bench);
    out
}

#[test]
fn the_dovy_compiler_reads_and_writes_the_mir_of_the_rust_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let programs = programs();
    assert!(programs.len() > 40, "only {} programs found", programs.len());
    let text = dir.path().join("program.mir");
    let mut compared = 0;
    for program in &programs {
        let want = dovy().arg("mir-text").arg(program).output().expect("runs dovy");
        if !want.status.success() {
            // A program this compiler rejects on this platform has no MIR.
            continue;
        }
        std::fs::write(&text, &want.stdout).unwrap();
        let got = Command::new(&exe).arg("mir").arg(&text).output().expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc mir failed on {}:\n{}",
            program.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        if want.stdout != got.stdout {
            let want = String::from_utf8_lossy(&want.stdout);
            let got = String::from_utf8_lossy(&got.stdout);
            let line = want.lines().zip(got.lines()).position(|(a, b)| a != b);
            panic!(
                "{}: the MIR differs at line {:?}:\n  rust: {:?}\n  dovy: {:?}",
                program.display(),
                line.map(|n| n + 1),
                line.and_then(|n| want.lines().nth(n)),
                line.and_then(|n| got.lines().nth(n)),
            );
        }
        compared += 1;
    }
    assert!(compared > 20, "only {compared} programs compared");
}

/// The first line on which two texts differ, for a failure's message.
fn difference(program: &Path, want: &[u8], got: &[u8]) -> String {
    let want = String::from_utf8_lossy(want);
    let got = String::from_utf8_lossy(got);
    let line = want.lines().zip(got.lines()).position(|(a, b)| a != b);
    format!(
        "{}: the MIR differs at line {:?} ({} and {} lines):\n  rust: {:?}\n  dovy: {:?}",
        program.display(),
        line.map(|n| n + 1),
        want.lines().count(),
        got.lines().count(),
        line.and_then(|n| want.lines().nth(n)),
        line.and_then(|n| got.lines().nth(n)),
    )
}

#[test]
fn the_dovy_compiler_moves_references_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let text = dir.path().join("raw.mir");
    let mut compared = 0;
    let mut changed = 0;
    for program in &programs() {
        let lowered = |raw: bool| {
            let mut command = dovy();
            command.arg("mir-text").arg(program).env("DOVY_NO_KERNELS", "1");
            if raw {
                command.env("DOVY_MIR_RAW", "1");
            } else {
                command.env_remove("DOVY_MIR_RAW");
            }
            command.output().expect("runs dovy")
        };
        let want = lowered(false);
        if !want.status.success() {
            continue;
        }
        // The order of two locks of `locked` is settled with marks that the
        // text of a program doesn't hold: selfhost_llvm compares it.
        if String::from_utf8_lossy(&want.stdout).contains("dovy_rt_monitor_enter_order") {
            continue;
        }
        let raw = lowered(true);
        assert!(raw.status.success(), "dovy mir-text, unoptimized, failed on {}", program.display());
        std::fs::write(&text, &raw.stdout).unwrap();
        let got = Command::new(&exe).arg("mir-optimized").arg(&text).output().expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc mir-optimized failed on {}:\n{}",
            program.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        assert!(want.stdout == got.stdout, "{}", difference(program, &want.stdout, &got.stdout));
        compared += 1;
        changed += usize::from(raw.stdout != want.stdout);
    }
    assert!(compared > 40, "only {compared} programs compared");
    // The passes must have had something to do, or nothing was checked.
    assert!(changed * 2 > compared, "the passes changed only {changed} of {compared} programs");
}

/// Line coverage (`opt::cover`, for `dovy test --coverage`): `dovyc
/// mir-covered` adds the calls this compiler adds with `--cover`, in the
/// program's own file and in the one after it.
#[test]
fn the_dovy_compiler_records_coverage_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let text = dir.path().join("plain.mir");
    let mut compared = 0;
    for program in &programs() {
        let plain = dovy().arg("mir-text").arg(program).output().expect("runs dovy");
        if !plain.status.success() {
            continue;
        }
        let want = dovy().arg("mir-text").arg("--cover").arg("0,1").arg(program).output().expect("runs dovy");
        assert!(want.status.success(), "dovy mir-text --cover failed on {}", program.display());
        assert!(want.stdout != plain.stdout, "nothing is covered in {}", program.display());
        std::fs::write(&text, &plain.stdout).unwrap();
        let got = Command::new(&exe).arg("mir-covered").arg(&text).arg("0,1").output().expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc mir-covered failed on {}:\n{}",
            program.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        assert!(want.stdout == got.stdout, "{}", difference(program, &want.stdout, &got.stdout));
        compared += 1;
    }
    assert!(compared > 40, "only {compared} programs compared");
}

#[test]
fn the_dovy_verifier_refuses_what_the_rust_verifier_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let text = dir.path().join("mutant.mir");
    let mut refused = 0;
    let mut compared = 0;
    for (i, program) in programs().iter().enumerate() {
        for seed in 0..4u64 {
            let seed = i as u64 * 4 + seed + 1;
            let want = dovy()
                .arg("mir-verify")
                .arg(program)
                .arg("--mutant")
                .arg(seed.to_string())
                .arg("--out")
                .arg(&text)
                .output()
                .expect("runs dovy");
            if !want.status.success() {
                break;
            }
            let want = String::from_utf8(want.stdout).unwrap();
            let (function, report) = want.split_once('\n').unwrap();
            let Some(function) = function.strip_prefix("function ").filter(|f| *f != "-") else { continue };
            let got = Command::new(&exe).arg("mir-verify").arg(&text).arg(function).output().expect("runs dovyc");
            assert!(
                got.status.success(),
                "dovyc mir-verify failed on {} with seed {seed}:\n{}",
                program.display(),
                String::from_utf8_lossy(&got.stderr)
            );
            let got = String::from_utf8(got.stdout).unwrap();
            assert!(
                report == got,
                "{} with seed {seed}: the reports differ\n  rust: {report}\n  dovy: {got}",
                program.display()
            );
            compared += 1;
            refused += usize::from(report.starts_with("MIR verifier"));
        }
    }
    assert!(compared > 150, "only {compared} broken programs compared");
    // The seeds must break enough of them, or nothing was checked.
    assert!(refused * 4 > compared, "only {refused} of {compared} broken programs were refused");
}

/// On the programs as they are lowered, the ownership proof written in
/// Dovy explores the states the one written in Rust explores, and like it
/// finds nothing to refuse.
#[test]
fn the_dovy_verifier_proves_what_the_rust_verifier_proves() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let text = dir.path().join("program.mir");
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut compared = 0;
    for program in &programs() {
        let run = |command: &str| dovy().arg(command).arg(program).output().expect("runs dovy");
        let lowered = run("mir-text");
        if !lowered.status.success() {
            continue;
        }
        // The proof written in Dovy is some three times slower than the
        // one written in Rust, for now: the largest programs are left to
        // `DOVY_SELFHOST_ALL=1`.
        if lowered.stdout.len() > 2_500_000 && !all {
            continue;
        }
        std::fs::write(&text, &lowered.stdout).unwrap();
        let want = String::from_utf8(run("mir-verify").stdout).unwrap();
        let got = Command::new(&exe).arg("mir-verify").arg(&text).output().expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc mir-verify failed on {}:\n{}",
            program.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        let got = String::from_utf8(got.stdout).unwrap();
        assert!(want == got, "{}: the reports differ\n  rust: {want}\n  dovy: {got}", program.display());
        assert!(!want.starts_with("MIR verifier"), "{}: {want}", program.display());
        compared += 1;
    }
    assert!(compared > 20, "only {compared} programs compared");
}
