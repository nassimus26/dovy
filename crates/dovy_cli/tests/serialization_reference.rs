// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Protocol Buffers and Avro held against the implementations of Google and
//! of Apache (24.2): their Python packages, `protobuf` and `avro`, and a Dovy
//! program exchange random data, whose bytes must be the same. Each is skipped
//! where its package is not installed.

use std::path::Path;
use std::process::Command;

/// A Python that can run `check`: `DOVY_PYTHON`, or the ones usually found.
fn python(check: &str) -> Option<String> {
    let named = std::env::var("DOVY_PYTHON").ok();
    let known = ["python3", "/usr/bin/python3", "python"].map(String::from);
    named
        .into_iter()
        .chain(known)
        .find(|p| Command::new(p).args(["-c", check]).output().is_ok_and(|o| o.status.success()))
}

/// Builds `program` of `tests/serialization` and gives it to `script`, once
/// for each of `runs`: its last argument, and what it must say.
fn exchange(python: &str, program: &str, script: &str, runs: &[(Option<&str>, &str)]) {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/serialization");
    let tmp = tempfile::tempdir().unwrap();
    let built = tmp.path().join("reference");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .arg(sources.join(program))
        .arg("-o")
        .arg(&built)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    for (what, expected) in runs {
        let out = Command::new(python).arg(sources.join(script)).arg(&built).args(*what).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains(expected), "{said}{}", String::from_utf8_lossy(&out.stderr));
        eprint!("{said}");
    }
}

#[test]
fn protocol_buffers_are_those_of_googles_library() {
    let check = "from google.protobuf import message_factory; message_factory.GetMessageClass";
    let Some(python) = python(check) else {
        eprintln!("the Python package `protobuf` is not installed: skipped");
        return;
    };
    let runs = [(None, "400 messages the same both ways"), (Some("speed"), "MB/s")];
    exchange(&python, "reference.dovy", "reference.py", &runs);
}

#[test]
fn avro_is_that_of_apaches_library() {
    let Some(python) = python("import avro.io; avro.schema.Schema.canonical_form") else {
        eprintln!("the Python package `avro` is not installed: skipped");
        return;
    };
    exchange(&python, "avro.dovy", "avro_reference.py", &[(None, "400 data the same both ways")]);
}
