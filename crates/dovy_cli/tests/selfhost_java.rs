// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries (chapter 15.5) built by the compiler written in Dovy
//! (`compiler/src/driver/java.dovy`) against this compiler's (`java.rs`):
//! `dovyc unit` writes the same glue as `dovy unit`, and `dovyc build`
//! writes the same Java sources and pom and a jar that the Java program
//! calls with the same answers, in dev and release builds. Skipped where
//! no JDK 22 or newer is installed.

mod paths;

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
    let dir = paths::real(tmp.path());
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
    // Maven Central's bundle holds the same files and the same pom.
    let theirs = central_bundle(Path::new(env!("CARGO_BIN_EXE_dovy")), &dir, &project, &home);
    let mine = central_bundle(&exe, &dir, &project, &home);
    assert_eq!(theirs, mine);
    // `[lib.java] targets`: dovyc cross-builds linux-arm64's library and glue
    // into the jar too, where this dovy carries that target's runtime.
    let targets = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("targets").output().unwrap();
    if String::from_utf8_lossy(&targets.stdout).lines().any(|l| l.starts_with("linux-arm64 ") && l.contains("ready"))
        && cfg!(target_arch = "x86_64")
    {
        let cross = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "--target", "linux-arm64", "hello.dovy"])
            .current_dir(&runtime)
            .output()
            .unwrap();
        assert!(cross.status.success(), "{}", text(&cross));
        let old = jdk_from(17).unwrap();
        let mt = dir.join("mt");
        write(
            &mt.join("dovy.toml"),
            "[package]\nname = \"mt\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nrelease = 17\ntargets = [\"linux-x64\", \"linux-arm64\"]\n",
        );
        write(&mt.join("src/lib.dovy"), "@Export\npub fun add(a: Int, b: Int): Int = a + b\n");
        let out = dir.join("mt-out");
        let m = Command::new(&exe)
            .arg("build")
            .arg(".")
            .arg("-o")
            .arg(&out)
            .args(["--std"])
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(runtime.join(".dovy-build"))
            .current_dir(&mt)
            .env("JAVA_HOME", &old)
            .output()
            .unwrap();
        assert!(m.status.success(), "{}", text(&m));
        let entries = Command::new(old.join("bin/jar"))
            .arg("--list")
            .arg("--file")
            .arg(out.join("java/mt-0.1.0.jar"))
            .output()
            .unwrap();
        let entries = String::from_utf8_lossy(&entries.stdout).into_owned();
        for want in ["linux-x64/libmt.so", "linux-x64/libmt_jni.so", "linux-arm64/libmt.so", "linux-arm64/libmt_jni.so"]
        {
            assert!(entries.contains(&format!("META-INF/native/{want}")), "{want} is not in dovyc's jar:\n{entries}");
        }
        let elf = std::fs::read(out.join("targets/linux-arm64/libmt.so")).unwrap();
        assert_eq!(u16::from_le_bytes([elf[18], elf[19]]), 183);
    } else {
        eprintln!("skipped the jar of every target: linux-arm64 is not ready here");
    }
    // An Android target: dovyc writes the AAR as dovy does, linked by a
    // stand-in NDK, where this dovy carries android-arm64's runtime.
    let listing_out = String::from_utf8_lossy(&targets.stdout).into_owned();
    if listing_out.lines().any(|l| l.starts_with("android-arm64 ") && !l.contains("does not carry"))
        && stand_in_ndk_works()
    {
        let ndk = stand_in_ndk(&dir, &home);
        let cross = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "--target", "android-arm64", "hello.dovy"])
            .current_dir(&runtime)
            .env("DOVY_ANDROID_NDK", &ndk)
            .output()
            .unwrap();
        // The program does not link against the stand-in (Bionic's symbols
        // are missing); the runtime it extracted first is what dovyc needs.
        let archive = runtime.join(".dovy-build/android-arm64/libdovy_runtime.a");
        assert!(archive.is_file(), "{}", text(&cross));
        let ma = dir.join("ma");
        write(
            &ma.join("dovy.toml"),
            "[package]\nname = \"ma\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\ntargets = [\"android-arm64\"]\n",
        );
        write(&ma.join("src/lib.dovy"), "@Export\npub fun add(a: Int, b: Int): Int = a + b\n");
        let theirs = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .current_dir(&ma)
            .env("JAVA_HOME", &home)
            .env("DOVY_ANDROID_NDK", &ndk)
            .output()
            .unwrap();
        assert!(theirs.status.success(), "{}", text(&theirs));
        let out = dir.join("ma-out");
        let m = Command::new(&exe)
            .arg("build")
            .arg(".")
            .arg("-o")
            .arg(&out)
            .arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(runtime.join(".dovy-build"))
            .current_dir(&ma)
            .env("JAVA_HOME", &home)
            .env("DOVY_ANDROID_NDK", &ndk)
            .output()
            .unwrap();
        assert!(m.status.success(), "{}", text(&m));
        let list = |f: &Path| {
            let o = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(f).output().unwrap();
            let mut v: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect();
            v.sort();
            v
        };
        let a = list(&ma.join("target/dev/java/ma-0.1.0.aar"));
        assert!(a.contains(&"jni/arm64-v8a/libma_jni.so".to_string()), "{a:?}");
        assert_eq!(a, list(&out.join("java/ma-0.1.0.aar")), "the AARs differ");
        for f in ["AndroidManifest.xml", "proguard.txt"] {
            assert_eq!(
                std::fs::read_to_string(ma.join("target/dev/java/aar").join(f)).unwrap(),
                std::fs::read_to_string(out.join("java/aar").join(f)).unwrap(),
                "{f}"
            );
        }
    } else {
        eprintln!("skipped the AAR: no android-arm64 runtime here, or no stand-in NDK");
    }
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
        rust.arg("build").current_dir(project).env("NO_COLOR", "1").env("JAVA_HOME", home);
        let out = dir.join(lib).join(if release { "release" } else { "dev" });
        let mut mine = Command::new(exe);
        mine.arg("build").arg(".").arg("-o").arg(&out).current_dir(project).env("NO_COLOR", "1").env("JAVA_HOME", home);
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
        let kotlin = listing(&theirs.join("kotlin"));
        assert!(kotlin.iter().any(|(_, t)| t.contains("@file:JvmName(\"TextkitKotlin\")")), "{kotlin:?}");
        assert_eq!(kotlin, listing(&ours.join("kotlin")), "the Kotlin interfaces differ");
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
