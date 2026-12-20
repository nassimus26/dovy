// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries (chapter 15.5): a project with `[lib] type = "java"`
//! builds a jar of generated classes over the Foreign Function and Memory
//! API, with its native library inside and its pom, and a Java program
//! calls the library's functions with numbers, strings, bytes, lists,
//! maps, nullable values and exported values, from many threads. Skipped
//! where no JDK 22 or newer is installed.

use std::process::Command;

mod javacommon;

use javacommon::*;

#[test]
fn a_java_program_calls_a_dovy_library() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let project = project(&dir);
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let jar = project.join("target/dev/java/textkit-1.2.0.jar");
    assert!(jar.is_file(), "{}", text(&out));
    let pom = std::fs::read_to_string(project.join("target/dev/java/textkit-1.2.0.pom")).unwrap();
    assert!(pom.contains("<groupId>com.acme</groupId>") && pom.contains("<artifactId>textkit</artifactId>"), "{pom}");
    assert!(pom.contains("<version>1.2.0</version>"), "{pom}");
    // The jar holds the classes, the native library and the pom.
    let listing = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(&jar).output().unwrap();
    let entries = String::from_utf8_lossy(&listing.stdout).into_owned();
    for want in [
        "com/acme/textkit/Textkit.class",
        "com/acme/textkit/Span.class",
        "com/acme/textkit/Color.class",
        "com/acme/textkit/TextkitException.class",
        "com/acme/textkit/TextkitFailure.class",
        "META-INF/maven/com.acme/textkit/pom.xml",
    ] {
        assert!(entries.contains(want), "{want} is not in the jar:\n{entries}");
    }
    assert!(entries.contains("META-INF/native/") && entries.contains("libtextkit."), "{entries}");
    let run = run_program(&home, &jar, &dir.join("java"));
    assert!(run.status.success(), "{}", text(&run));
    assert_eq!(String::from_utf8_lossy(&run.stdout), EXPECTED);
    // A release build makes the same jar's API.
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let run = run_program(&home, &project.join("target/release/java/textkit-1.2.0.jar"), &dir.join("java-release"));
    assert!(run.status.success(), "{}", text(&run));
    assert_eq!(String::from_utf8_lossy(&run.stdout), EXPECTED);
}

#[test]
fn a_java_library_reports_what_does_not_cross() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("bad");
    write(&project.join("dovy.toml"), "[package]\nname = \"bad\"\n\n[lib]\ntype = \"java\"\n");
    write(&project.join("src/lib.dovy"), "@Export\npub fun each(xs: Set<Int>): Int = xs.count\n");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(text(&out).contains("`Set<Int>` does not cross to Java yet"), "{}", text(&out));
}
