// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The formatter of the compiler written in Dovy
//! (`src/compiler/src/syntax/format.dovy`, `dovyc fmt`; roadmap Phase 4 step
//! 5) is checked against this one (`dovy fmt`). Both format copies of the
//! same files: Dovy files of the repository as they are, and three
//! damaged copies of each, which give the formatter work (indentation
//! taken away; lists joined onto one line, which then is too long; spaces
//! and blank lines added). The files they leave must be the same byte for
//! byte, with the same messages, and `--check` must list the same files.
//!
//! One file in eight is taken, chosen by its path, and files over 40 KB
//! are left out, which take this formatter minutes; `DOVY_SELFHOST_ALL=1`
//! takes every file.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .current_dir(root())
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// The Dovy files under `dir`, by their path from the root.
fn dovy_files(dir: &Path, from: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                dovy_files(&p, from, out);
            }
        } else if name.ends_with(".dovy") {
            out.push(p.strip_prefix(from).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Whether the FNV-1a hash of `path` falls in the eighth compared.
fn picked(path: &str) -> bool {
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    hash % 8 == 0
}

/// `text` with the line breaks and spaces after `(` and `,` taken out, and
/// those before `)`.
fn joined(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            // A break before `)` goes, with the comma before it.
            let mut ahead = chars.clone();
            while ahead.peek().is_some_and(|c| c.is_whitespace()) {
                ahead.next();
            }
            if ahead.peek() == Some(&')') {
                if out.ends_with(',') {
                    out.pop();
                }
                chars = ahead;
                continue;
            }
        }
        out.push(c);
        if (c == '(' || c == ',') && chars.peek() == Some(&'\n') {
            while chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
        }
    }
    out
}

/// The copies of a file to format, by the directory each goes in.
fn copies(text: &str) -> [(&'static str, String); 4] {
    let flat: Vec<&str> = text.split('\n').map(str::trim_start).collect();
    let loose = text.replace(" = ", "  =   ").replacen('\n', "\n\n\n", 5).replace('(', "( ").replace(',', " ,");
    [("orig", text.to_string()), ("flat", flat.join("\n")), ("joined", joined(text)), ("loose", loose)]
}

fn run(exe: &Path, dir: &Path, args: &[&str]) -> Output {
    Command::new(exe).args(args).current_dir(dir).env("NO_COLOR", "1").output().expect("runs the formatter")
}

/// The files under `dir` with their contents, sorted.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut names = Vec::new();
    dovy_files(dir, dir, &mut names);
    names.sort();
    names.into_iter().map(|n| (n.clone(), std::fs::read(dir.join(&n)).unwrap())).collect()
}

#[test]
fn the_dovy_formatter_formats_as_the_rust_formatter_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut files = Vec::new();
    dovy_files(&root(), &root(), &mut files);
    files.sort();
    let sides = [dir.path().join("rust"), dir.path().join("dovy")];
    let mut written = 0;
    for f in &files {
        let Ok(text) = std::fs::read_to_string(root().join(f)) else { continue };
        if !all && (!picked(f) || text.len() > 40_000) {
            continue;
        }
        for (kind, copy) in copies(&text) {
            for side in &sides {
                let at = side.join(kind).join(f);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, &copy).unwrap();
            }
            written += 1;
        }
    }
    assert!(written > 300, "only {written} files to format");
    let kinds = ["orig", "flat", "joined", "loose"];
    let rust = Path::new(env!("CARGO_BIN_EXE_dovy"));
    // What is not formatted, listed and left alone.
    let mut check = vec!["fmt", "--check"];
    check.extend(kinds);
    let (want, got) = (run(rust, &sides[0], &check), run(&exe, &sides[1], &check));
    // Paths under each side's directory are told apart only by its name.
    let shown = |bytes: &[u8], side: &Path| String::from_utf8_lossy(bytes).replace(&*side.to_string_lossy(), "SIDE");
    let same = |want: &Output, got: &Output, what: &str| {
        assert_eq!(shown(&want.stdout, &sides[0]), shown(&got.stdout, &sides[1]), "{what}: what is printed");
        assert_eq!(shown(&want.stderr, &sides[0]), shown(&got.stderr, &sides[1]), "{what}: the messages");
        assert_eq!(want.status.code(), got.status.code(), "{what}: the status");
    };
    same(&want, &got, "fmt --check");
    assert!(want.stdout.len() > 1000, "nothing to format:\n{}", String::from_utf8_lossy(&want.stdout));
    assert!(tree(&sides[0]) == tree(&sides[1]), "`fmt --check` changed a file");
    // Formatted in place.
    let mut format = vec!["fmt"];
    format.extend(kinds);
    let (want, got) = (run(rust, &sides[0], &format), run(&exe, &sides[1], &format));
    same(&want, &got, "fmt");
    let (a, b) = (tree(&sides[0]), tree(&sides[1]));
    assert_eq!(a.len(), b.len());
    for ((name, x), (_, y)) in a.iter().zip(&b) {
        assert!(
            x == y,
            "{name} is formatted differently:\n--- dovy fmt\n{}\n--- dovyc fmt\n{}",
            String::from_utf8_lossy(x),
            String::from_utf8_lossy(y)
        );
    }
    // Formatting again changes nothing.
    let (want, got) = (run(rust, &sides[0], &check), run(&exe, &sides[1], &check));
    same(&want, &got, "fmt --check, formatted");
    // A path that is not there, and a project's `src/` and `tests/` by default.
    let missing = ["fmt", "nowhere/file.dovy"];
    same(&run(rust, &sides[0], &missing), &run(&exe, &sides[1], &missing), "a missing file");
    for side in &sides {
        let project = side.join("project");
        std::fs::create_dir_all(project.join("src/inner")).unwrap();
        std::fs::create_dir_all(project.join("tests")).unwrap();
        std::fs::write(project.join("dovy.toml"), "[package]\nname = \"project\"\n").unwrap();
        std::fs::write(project.join("src/main.dovy"), "import b.x\nimport a.y\nfun main( ) {print( 1 )}\n").unwrap();
        std::fs::write(project.join("src/inner/more.dovy"), "pub fun  more( ):Int=2\n").unwrap();
        std::fs::write(project.join("tests/it.dovy"), "test \"it\" {\nassert( true )\n}\n").unwrap();
    }
    let (p0, p1) = (sides[0].join("project/src/inner"), sides[1].join("project/src/inner"));
    same(&run(rust, &p0, &["fmt", "--check"]), &run(&exe, &p1, &["fmt", "--check"]), "a project, checked");
    same(&run(rust, &p0, &["fmt"]), &run(&exe, &p1, &["fmt"]), "a project");
    assert!(tree(&sides[0].join("project")) == tree(&sides[1].join("project")), "a project is formatted differently");
    same(&run(rust, dir.path(), &["fmt"]), &run(&exe, dir.path(), &["fmt"]), "outside a project");
}
