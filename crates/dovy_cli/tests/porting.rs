// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The porting kit's pairs (16.12): each `tests/porting/<language>/x.py`
//! sits next to its Dovy translation `x.dovy`, and both must print the
//! same text, so a kit that falls behind the language fails the build.
//! Skipped where no Python 3 is installed.

use std::path::Path;
use std::process::Command;

fn python() -> Option<String> {
    let name = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into());
    Command::new(&name).arg("--version").output().ok().filter(|o| o.status.success()).map(|_| name)
}

#[test]
fn python_pairs_print_the_same() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/porting/python");
    let mut pairs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "py"))
        .collect();
    pairs.sort();
    assert!(!pairs.is_empty());
    for original in pairs {
        let translated = original.with_extension("dovy");
        assert!(translated.is_file(), "{} has no translation", original.display());
        let want = Command::new(&python).arg("-I").arg(&original).output().unwrap();
        assert!(want.status.success(), "{}: {}", original.display(), String::from_utf8_lossy(&want.stderr));
        let got =
            Command::new(env!("CARGO_BIN_EXE_dovy")).arg("run").arg(&translated).env("NO_COLOR", "1").output().unwrap();
        assert!(got.status.success(), "{}: {}", translated.display(), String::from_utf8_lossy(&got.stderr));
        let normalize = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
        assert_eq!(
            normalize(&got.stdout),
            normalize(&want.stdout),
            "{} and its translation differ",
            original.display()
        );
    }
}
