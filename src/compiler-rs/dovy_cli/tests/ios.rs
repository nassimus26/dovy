// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for iOS (chapter 23.2, `ios-arm64` and `ios-arm64-sim`): a
//! program linked by Xcode's clang against the iPhoneSimulator SDK, its
//! Mach-O marked for the iOS Simulator, `@When(os = "ios")` taken, and the
//! program run inside a simulator with `xcrun simctl spawn`.
//!
//! Tested only on an Arm Mac whose `dovy` carries the iOS runtimes (built
//! with `DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim,aarch64-apple-ios`,
//! and `DOVY_RUNTIME_CARGO` naming a cargo whose toolchain has them) and
//! has Xcode; otherwise the test says what it skipped. It runs the program
//! in a simulator already booted, or boots one when `DOVY_TEST_SIMULATOR=1`
//! (and shuts it down after), so a plain `cargo test` boots nothing.

#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::path::Path;
use std::process::{Command, Output};

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

// The first booted simulator, or one booted for this test (true when it
// must be shut down after).
fn simulator() -> Option<(String, bool)> {
    let out = Command::new("xcrun").args(["simctl", "list", "devices", "booted"]).output().ok()?;
    let listing = text(&out.stdout);
    if let Some(id) = listing.lines().find(|l| l.contains("(Booted)")).and_then(uuid) {
        return Some((id, false));
    }
    if std::env::var("DOVY_TEST_SIMULATOR").as_deref() != Ok("1") {
        return None;
    }
    let out = Command::new("xcrun").args(["simctl", "list", "devices", "available"]).output().ok()?;
    let id = text(&out.stdout).lines().find(|l| l.contains("iPhone")).and_then(uuid)?;
    let booted = Command::new("xcrun").args(["simctl", "boot", &id]).status().ok()?.success();
    booted.then_some((id, true))
}

// The device id in a `simctl list` line: `iPhone 17 (UUID) (Booted)`.
fn uuid(line: &str) -> Option<String> {
    line.split(['(', ')']).map(str::trim).find(|p| p.len() == 36 && p.matches('-').count() == 4).map(String::from)
}

#[test]
fn hello_world_builds_for_the_ios_simulator_and_runs_there() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("dovy.toml"), "[package]\nname = \"hi\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/main.dovy"),
        "@When(os = \"ios\")\nfun place(): String = \"ios\"\n\n@When(os != \"ios\")\nfun place(): String = \"elsewhere\"\n\nfun main() {\n    print(\"hello from ${place()}\")\n}\n",
    )
    .unwrap();
    let built = dovy(dir.path(), &["build", "--target", "ios-arm64-sim"]);
    let err = text(&built.stderr);
    if err.contains("carries the runtime") || err.contains("needs Xcode") {
        eprintln!("skipped: {}", err.trim());
        return;
    }
    assert!(built.status.success(), "build failed:\n{err}");
    let exe = dir.path().join("target/ios-arm64-sim/dev/hi");
    assert!(exe.is_file(), "no program at {}", exe.display());
    let build = Command::new("vtool").arg("-show-build").arg(&exe).output().expect("vtool runs");
    assert!(text(&build.stdout).contains("IOSSIMULATOR"), "not an iOS Simulator program:\n{}", text(&build.stdout));
    // The release build beside the dev one, where `bundle.sh` takes it.
    let built = dovy(dir.path(), &["build", "--release", "--target", "ios-arm64-sim"]);
    assert!(built.status.success(), "the release build failed:\n{}", text(&built.stderr));
    let release = dir.path().join("target/ios-arm64-sim/release/hi");
    assert!(release.is_file(), "no program at {}:\n{}", release.display(), text(&built.stderr));
    let Some((sim, ours)) = simulator() else {
        eprintln!("skipped running it: no booted simulator (DOVY_TEST_SIMULATOR=1 boots one)");
        return;
    };
    let ran = Command::new("xcrun").args(["simctl", "spawn", &sim]).arg(&exe).output().expect("simctl runs");
    if ours {
        let _ = Command::new("xcrun").args(["simctl", "shutdown", &sim]).status();
    }
    assert!(ran.status.success(), "the program failed in the simulator:\n{}", text(&ran.stderr));
    assert_eq!(text(&ran.stdout).trim(), "hello from ios");
}
