// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The packages that sign people in with LDAP, SAML and Kerberos (chapter
//! 24.12): each package's own tests, under both compilers. The live tests,
//! `src/packages/security-*/live/run.sh`, need Docker and are run by hand.

mod paths;

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    paths::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
}

/// Whether MIT Kerberos, which `security_kerberos` links with, is here.
fn has_kerberos() -> bool {
    let known =
        Command::new("pkg-config").args(["--exists", "mit-krb5-gssapi"]).output().is_ok_and(|o| o.status.success());
    let brewed = Command::new("brew").args(["--prefix", "krb5"]).output().is_ok_and(|o| {
        o.status.success() && Path::new(String::from_utf8_lossy(&o.stdout).trim()).join("include/gssapi").is_dir()
    });
    known || brewed
}

/// A copy of each package without its live test, in `dir`.
fn packages(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["security-ldap", "security-saml", "security-kerberos"] {
        if name == "security-kerberos" && !has_kerberos() {
            eprintln!("skipped: {name} needs MIT Kerberos (`brew install krb5`, `apt install libkrb5-dev`)");
            continue;
        }
        let (from, to) = (root().join("src/packages").join(name), dir.join(name));
        std::fs::create_dir_all(to.join("src")).unwrap();
        std::fs::copy(from.join("dovy.toml"), to.join("dovy.toml")).unwrap();
        for f in std::fs::read_dir(from.join("src")).unwrap() {
            let f = f.unwrap().path();
            std::fs::copy(&f, to.join("src").join(f.file_name().unwrap())).unwrap();
        }
        out.push(to);
    }
    out
}

fn passes(package: &Path, mut command: Command) {
    let t = command.arg("test").current_dir(package).output().expect("runs the tests");
    let said = format!("{}{}", String::from_utf8_lossy(&t.stdout), String::from_utf8_lossy(&t.stderr));
    assert!(t.status.success() && said.contains("test result: ok. "), "{}: {said}", package.display());
    assert!(!said.contains("test result: ok. 0 passed"), "{}: no test ran: {said}", package.display());
    assert!(!said.contains("warning: "), "{}: {said}", package.display());
}

#[test]
fn the_sign_in_packages_pass_their_tests() {
    let dir = tempfile::tempdir().unwrap();
    for p in packages(dir.path()) {
        passes(&p, Command::new(env!("CARGO_BIN_EXE_dovy")));
    }
}

#[test]
fn the_sign_in_packages_pass_their_tests_under_the_dovy_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .current_dir(root())
        .output()
        .expect("runs dovy");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // The runtime library with `crypto`, which a build leaves beside its
    // objects.
    let program = dir.path().join("digest.dovy");
    std::fs::write(&program, "import crypto\n\nfun main() {\n    print(crypto.sha256(\"a\".bytes()).count)\n}\n")
        .unwrap();
    let runtime = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "digest.dovy"])
        .current_dir(dir.path())
        .output()
        .expect("runs dovy");
    assert!(runtime.status.success(), "{}", String::from_utf8_lossy(&runtime.stderr));
    for p in packages(dir.path()) {
        let mut c = Command::new(&exe);
        c.env("DOVY_STD", root().join("src/std"))
            .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
            .env("DOVY_RUNTIME_DIR", dir.path().join(".dovy-build"));
        passes(&p, c);
    }
}
