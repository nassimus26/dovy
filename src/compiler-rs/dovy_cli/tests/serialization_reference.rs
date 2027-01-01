// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Protocol Buffers held against Google's own implementation (24.2): the
//! Python package `protobuf` and a Dovy program exchange random messages,
//! whose bytes must be the same. Skipped where the package is not installed.

use std::path::Path;
use std::process::Command;

/// A Python that has the package `protobuf`: `DOVY_PYTHON`, or the ones
/// usually found.
fn python() -> Option<String> {
    let named = std::env::var("DOVY_PYTHON").ok();
    let known = ["python3", "/usr/bin/python3", "python"].map(String::from);
    named.into_iter().chain(known).find(|p| {
        Command::new(p)
            .args(["-c", "from google.protobuf import message_factory; message_factory.GetMessageClass"])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

#[test]
fn protocol_buffers_are_those_of_googles_library() {
    let Some(python) = python() else {
        eprintln!("the Python package `protobuf` is not installed: skipped");
        return;
    };
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/serialization");
    let tmp = tempfile::tempdir().unwrap();
    let program = tmp.path().join("reference");
    let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .arg(sources.join("reference.dovy"))
        .arg("-o")
        .arg(&program)
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for (what, expected) in [(None, "400 messages the same both ways"), (Some("speed"), "MB/s")] {
        let out = Command::new(&python).arg(sources.join("reference.py")).arg(&program).args(what).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains(expected), "{said}{}", String::from_utf8_lossy(&out.stderr));
        eprint!("{said}");
    }
}
