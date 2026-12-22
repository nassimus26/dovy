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

#[test]
fn a_java_library_is_published_to_a_maven_repository() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let project = project(&dir);
    let repo = dir.join("repo");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["publish", "--maven", "--repository"])
        .arg(&repo)
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .env("JAVA_HOME", &home)
        .env("SOURCE_DATE_EPOCH", "1766361600")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Published com.acme:textkit:1.2.0"), "{}", text(&out));
    let at = repo.join("com/acme/textkit/1.2.0");
    for f in ["textkit-1.2.0.jar", "textkit-1.2.0.pom", "textkit-1.2.0-sources.jar", "textkit-1.2.0-javadoc.jar"] {
        let bytes = std::fs::read(at.join(f)).unwrap_or_else(|_| panic!("{f} was not deployed"));
        let sha1 = std::fs::read_to_string(at.join(format!("{f}.sha1"))).unwrap();
        let md5 = std::fs::read_to_string(at.join(format!("{f}.md5"))).unwrap();
        assert_eq!(sha1.len(), 40, "{f}.sha1: {sha1}");
        assert_eq!(md5.len(), 32, "{f}.md5: {md5}");
        assert!(!bytes.is_empty());
    }
    let sha1 = Command::new("sha1sum").arg(at.join("textkit-1.2.0.jar")).output().unwrap();
    assert!(String::from_utf8_lossy(&sha1.stdout).starts_with(&std::fs::read_to_string(at.join("textkit-1.2.0.jar.sha1")).unwrap()));
    let listing = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(at.join("textkit-1.2.0-sources.jar")).output().unwrap();
    assert!(String::from_utf8_lossy(&listing.stdout).contains("com/acme/textkit/Textkit.java"));
    let listing = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(at.join("textkit-1.2.0-javadoc.jar")).output().unwrap();
    assert!(String::from_utf8_lossy(&listing.stdout).contains("com/acme/textkit/Textkit.html"));
    let meta = std::fs::read_to_string(repo.join("com/acme/textkit/maven-metadata.xml")).unwrap();
    assert!(meta.contains("<latest>1.2.0</latest>") && meta.contains("<lastUpdated>20251222000000</lastUpdated>"), "{meta}");
    assert!(repo.join("com/acme/textkit/maven-metadata.xml.sha1").is_file());
    // The program runs on the deployed jar.
    let run = run_program(&home, &at.join("textkit-1.2.0.jar"), &dir.join("java"));
    assert!(run.status.success(), "{}", text(&run));
    assert_eq!(String::from_utf8_lossy(&run.stdout), EXPECTED);
    // A second version joins the first in the metadata.
    let toml = std::fs::read_to_string(project.join("dovy.toml")).unwrap().replace("1.2.0", "1.10.0");
    write(&project.join("dovy.toml"), &toml);
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["publish", "--maven", "--repository"])
        .arg(&repo)
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let meta = std::fs::read_to_string(repo.join("com/acme/textkit/maven-metadata.xml")).unwrap();
    assert!(meta.contains("<latest>1.10.0</latest>") && meta.contains("<version>1.2.0</version>"), "{meta}");
    // Signed with gpg, as Maven Central requires, where gpg is installed.
    let gnupg = dir.join("gnupg");
    std::fs::create_dir_all(&gnupg).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gnupg, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let key = Command::new("gpg")
        .args(["--batch", "--passphrase", "", "--quick-gen-key", "dovy-test@example.invalid", "ed25519", "sign", "never"])
        .env("GNUPGHOME", &gnupg)
        .output();
    let Ok(key) = key else {
        eprintln!("skipped signing: no gpg");
        return;
    };
    assert!(key.status.success(), "{}", text(&key));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["publish", "--maven", "--no-build", "--sign", "--repository"])
        .arg(dir.join("signed"))
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .env("GNUPGHOME", &gnupg)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let at = dir.join("signed/com/acme/textkit/1.10.0");
    for f in ["textkit-1.10.0.jar", "textkit-1.10.0.pom", "textkit-1.10.0-sources.jar", "textkit-1.10.0-javadoc.jar"] {
        let verify = Command::new("gpg")
            .arg("--verify")
            .arg(at.join(format!("{f}.asc")))
            .arg(at.join(f))
            .env("GNUPGHOME", &gnupg)
            .output()
            .unwrap();
        assert!(verify.status.success(), "{f}: {}", text(&verify));
    }
}

#[test]
fn a_java_library_is_published_over_http() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let project = project(&dir);
    let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", text(&built));
    let (port, seen) = maven_server();
    let out = publish_over_http(std::path::Path::new(env!("CARGO_BIN_EXE_dovy")), &project, &home, port);
    assert!(out.status.success(), "{}", text(&out));
    check_deployed(&seen.lock().unwrap(), &project);
}
