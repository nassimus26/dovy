// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check` on a folder of scripts (31.7): its `script.toml` names the
//! host's API file, and every script is checked against it as the full
//! engine checks one.

use std::process::Command;

const API: &str = "// script: crm 2\n\npub value Deal(pub id: String, pub amount: Int)\npub enum Stage { Lead, Won }\n\npub trait crm {\n    /// The deal, or null.\n    fun deal(id: String): Deal?\n    fun tag(id: String, label: String)\n}\n";

fn check(dir: &std::path::Path) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("check").arg(dir).output().expect("runs dovy");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_script_folder_is_checked_against_its_api_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("crm-v2.dovyi"), API).unwrap();
    std::fs::write(dir.path().join("script.toml"), "[script]\napi = \"crm-v2.dovyi\"\nallow = [\"text\"]\n").unwrap();
    std::fs::write(
        dir.path().join("good.dovy"),
        "import crm\nfun onDeal(id: String): Int {\n    let d = crm.deal(id) ?? return 0\n    crm.tag(d.id, \"seen\")\n    return d.amount\n}\n",
    )
    .unwrap();
    let (ok, out, err) = check(dir.path());
    assert!(ok, "{out}{err}");
    assert_eq!(out.trim(), "1 script checked against crm-v2.dovyi");

    std::fs::write(
        dir.path().join("bad.dovy"),
        "import crm\nimport os\nfun onDeal(id: String): Int {\n    crm.tag(id)\n    return 0\n}\n",
    )
    .unwrap();
    let (ok, _, err) = check(dir.path());
    assert!(!ok);
    assert!(err.contains("bad.dovy:2:1"), "{err}");
    assert!(err.contains("a script cannot import `os`"), "{err}");

    std::fs::write(
        dir.path().join("bad.dovy"),
        "import crm\nfun onDeal(id: String): Int {\n    crm.tag(id)\n    return crm.deals(id).amount\n}\n",
    )
    .unwrap();
    let (ok, _, err) = check(dir.path());
    assert!(!ok);
    assert!(err.contains("missing argument `label` for `crm.tag`"), "{err}");
    assert!(err.contains("did you mean `deal`?"), "{err}");
    assert!(!err.contains("good.dovy"), "{err}");
}
