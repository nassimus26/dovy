// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries (chapter 15.5) built by the compiler written in Dovy
//! (`compiler/src/driver/java.dovy`) against this compiler's (`java.rs`):
//! `dovyc unit` writes the same glue as `dovy unit`, and `dovyc build`
//! writes the same Java sources and pom and a jar that the Java program
//! calls with the same answers, in dev and release builds. Skipped where
//! no JDK 22 or newer is installed.

use std::path::{Path, PathBuf};
use std::process::Command;

mod javacommon;

use javacommon::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build `compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join("dovyc");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}", text(&out));
    exe
}

/// Every file under `dir`, by its path from `dir`, with its text.
fn listing(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                out.push((rel, std::fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_java_library_builds_the_same() {
    let Some(home) = jdk() else { return };
    if cfg!(windows) {
        eprintln!("skipped: the Java libraries are compared on Unix");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let exe = dovyc(&dir);
    let project = project(&dir);
    // The glue: the same files and layout from `unit`.
    let rust_unit = dir.join("unit-rust");
    let mine_unit = dir.join("unit-mine");
    let r = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("unit").arg(&project).arg(&rust_unit).output().unwrap();
    assert!(r.status.success(), "{}", text(&r));
    let m = Command::new(&exe).arg("unit").arg(root().join("std")).arg(&project).arg(&mine_unit).output().unwrap();
    assert!(m.status.success(), "{}", text(&m));
    assert_eq!(listing(&rust_unit.join("files")), listing(&mine_unit.join("files")), "the unit's files differ");
    assert_eq!(
        std::fs::read_to_string(rust_unit.join("layout.txt")).unwrap(),
        std::fs::read_to_string(mine_unit.join("layout.txt")).unwrap()
    );
    assert!(
        listing(&mine_unit.join("files")).iter().any(|(_, t)| t.contains("fun __java0(input: Ptr<u8>?, length: Int)")),
        "no glue in the unit"
    );
    let runtime = dir.join("runtime");
    write(&runtime.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg("hello.dovy").current_dir(&runtime).output().unwrap();
    assert!(built.status.success(), "{}", text(&built));
    builds_the_same(&dir, &exe, &project, &home, &runtime, "lib");
    // `publish --maven`: the same files and metadata from both compilers.
    let mut layouts = Vec::new();
    for (tag, program) in [("rust", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("mine", exe.clone())] {
        let repo = dir.join(format!("repo-{tag}"));
        let out = Command::new(&program)
            .args(["publish", "--maven", "--no-build", "--repository"])
            .arg(&repo)
            .current_dir(&project)
            .env("JAVA_HOME", &home)
            .env("SOURCE_DATE_EPOCH", "1766361600")
            .output()
            .unwrap();
        assert!(out.status.success(), "{tag}: {}", text(&out));
        assert!(text(&out).contains("Published com.acme:textkit:1.2.0"), "{tag}: {}", text(&out));
        let mut names: Vec<String> = std::fs::read_dir(repo.join("com/acme/textkit/1.2.0"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let meta = std::fs::read_to_string(repo.join("com/acme/textkit/maven-metadata.xml")).unwrap();
        let sha1 = std::fs::read_to_string(repo.join("com/acme/textkit/1.2.0/textkit-1.2.0.jar.sha1")).unwrap();
        layouts.push((names, meta, sha1));
    }
    assert_eq!(layouts[0], layouts[1]);
    // And over HTTP.
    let (port, seen) = maven_server();
    let out = publish_over_http(&exe, &project, &home, port);
    assert!(out.status.success(), "{}", text(&out));
    check_deployed(&seen.lock().unwrap(), &project);
    // Release 17: the classes call through JNI glue, the same C file.
    if let Some(old) = jdk_from(17) {
        let project = project_for(&dir.join("jni"), Some(17));
        builds_the_same(&dir, &exe, &project, &old, &runtime, "lib-jni");
        let glue = std::fs::read_to_string(dir.join("lib-jni/dev/java/textkit_jni.c")).unwrap();
        assert_eq!(glue, std::fs::read_to_string(project.join("target/dev/java/textkit_jni.c")).unwrap());
        assert!(glue.contains("Java_com_acme_textkit_TextkitNative_callNative"), "{glue}");
    }
}

/// `dovy` and dovyc build `project` alike, dev and release, and the Java
/// program passes on dovyc's jar.
fn builds_the_same(dir: &Path, exe: &Path, project: &Path, home: &Path, runtime: &Path, lib: &str) {
    for release in [false, true] {
        let mut rust = Command::new(env!("CARGO_BIN_EXE_dovy"));
        rust.arg("build").current_dir(&project).env("NO_COLOR", "1").env("JAVA_HOME", &home);
        let out = dir.join(lib).join(if release { "release" } else { "dev" });
        let mut mine = Command::new(exe);
        mine.arg("build")
            .arg(".")
            .arg("-o")
            .arg(&out)
            .current_dir(&project)
            .env("NO_COLOR", "1")
            .env("JAVA_HOME", &home);
        mine.arg("--std").arg(root().join("std")).arg("--prelude").arg(root().join("crates/dovy_hir/src"));
        mine.arg("--runtime").arg(runtime.join(".dovy-build"));
        if release {
            rust.arg("--release");
            mine.arg("--release");
        }
        let r = rust.output().unwrap();
        assert!(r.status.success(), "{}", text(&r));
        let m = mine.output().unwrap();
        assert!(m.status.success(), "{}", text(&m));
        let theirs = project.join(if release { "target/release" } else { "target/dev" }).join("java");
        let ours = out.join("java");
        assert_eq!(listing(&theirs.join("src")), listing(&ours.join("src")), "the Java sources differ");
        assert_eq!(
            std::fs::read_to_string(theirs.join("textkit-1.2.0.pom")).unwrap(),
            std::fs::read_to_string(ours.join("textkit-1.2.0.pom")).unwrap()
        );
        let tag = if release { "release" } else { "dev" };
        let run = run_program(home, &ours.join("textkit-1.2.0.jar"), &dir.join(format!("java-{lib}-{tag}")));
        assert!(run.status.success(), "{}", text(&run));
        assert_eq!(String::from_utf8_lossy(&run.stdout), EXPECTED);
    }
}
