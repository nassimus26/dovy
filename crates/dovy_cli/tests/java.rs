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
        "com/acme/textkit/Counter.class",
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
    // An exported class is a `shared class`, and has no method named as the Java class's own.
    for (source, want) in [
        ("@Export\npub class Box(v: Int)\n", "an exported class is a `shared class`"),
        (
            "@Export\npub shared class Box(v: Int) {\n    pub fun close() {}\n}\n",
            "the Java class of an exported class has its own `close`",
        ),
    ] {
        write(&project.join("src/lib.dovy"), source);
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .current_dir(&project)
            .env("NO_COLOR", "1")
            .env("JAVA_HOME", &home)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(text(&out).contains(want), "{}", text(&out));
    }
}

#[test]
fn a_java_library_for_an_older_release_calls_through_jni() {
    // Release 17: the classes call through JNI glue, built beside the
    // library and carried in the jar, on the oldest JDK installed.
    let Some(home) = jdk_from(17) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let project = project_for(&dir, Some(17));
    for (profile, flags) in [("dev", &[][..]), ("release", &["--release"][..])] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .args(flags)
            .current_dir(&project)
            .env("NO_COLOR", "1")
            .env("JAVA_HOME", &home)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out));
        let jar = project.join(format!("target/{profile}/java/textkit-1.2.0.jar"));
        let listing = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(&jar).output().unwrap();
        let entries = String::from_utf8_lossy(&listing.stdout).into_owned();
        assert!(entries.contains("libtextkit.") && entries.contains("libtextkit_jni."), "{entries}");
        let pom = std::fs::read_to_string(project.join(format!("target/{profile}/java/textkit-1.2.0.pom"))).unwrap();
        assert!(pom.contains("called through JNI") && pom.contains("<maven.compiler.release>17<"), "{pom}");
        let run = run_program(&home, &jar, &dir.join(format!("java-{profile}")));
        assert!(run.status.success(), "{}", text(&run));
        assert_eq!(String::from_utf8_lossy(&run.stdout), EXPECTED);
    }
}
