// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries (chapter 15.5): a project with `[lib] type = "java"`
//! builds a jar of generated classes over the Foreign Function and Memory
//! API, with its native library inside and its pom, and a Java program
//! calls the library's functions with numbers, strings, bytes, lists,
//! maps, nullable values and exported values, from many threads. Skipped
//! where no JDK 22 or newer is installed.

use std::path::Path;
use std::process::Command;

mod javacommon;

use javacommon::*;

#[test]
fn a_java_program_calls_a_dovy_library() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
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
    assert!(entries.contains("META-INF/native/") && entries.contains(&shared_library("textkit")), "{entries}");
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
        // A callback is a parameter, of plain types.
        ("@Export\npub fun make(): (Int) -> Int = { x -> x }\n", "`(Int) -> Int` does not cross to Java yet"),
        ("@Export\npub fun twice(f: ((Int) -> Int) -> Int): Int = 0\n", "a callback does not take or give functions"),
        ("@Export\npub shared class Box(f: (Int) -> Int)\n", "`(Int) -> Int` does not cross to Java yet"),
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
    let dir = canonical(tmp.path());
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
        assert!(
            entries.contains(&shared_library("textkit")) && entries.contains(&shared_library("textkit_jni")),
            "{entries}"
        );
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
    let dir = canonical(tmp.path());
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
    // It starts the line with a backslash when the name has one, as Windows'.
    let sha1 = Command::new("sha1sum").arg(at.join("textkit-1.2.0.jar")).output().unwrap();
    assert!(
        String::from_utf8_lossy(&sha1.stdout)
            .trim_start_matches('\\')
            .starts_with(&std::fs::read_to_string(at.join("textkit-1.2.0.jar.sha1")).unwrap())
    );
    let listing = Command::new(home.join("bin/jar"))
        .arg("--list")
        .arg("--file")
        .arg(at.join("textkit-1.2.0-sources.jar"))
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&listing.stdout).contains("com/acme/textkit/Textkit.java"));
    let listing = Command::new(home.join("bin/jar"))
        .arg("--list")
        .arg("--file")
        .arg(at.join("textkit-1.2.0-javadoc.jar"))
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&listing.stdout).contains("com/acme/textkit/Textkit.html"));
    let meta = std::fs::read_to_string(repo.join("com/acme/textkit/maven-metadata.xml")).unwrap();
    assert!(
        meta.contains("<latest>1.2.0</latest>") && meta.contains("<lastUpdated>20251222000000</lastUpdated>"),
        "{meta}"
    );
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
    if cfg!(windows) {
        // Git's gpg, the one CI's machines have, reads no `C:\` in GNUPGHOME.
        eprintln!("skipped signing: on Windows");
        return;
    }
    let gnupg = dir.join("gnupg");
    std::fs::create_dir_all(&gnupg).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gnupg, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let key = Command::new("gpg")
        .args([
            "--batch",
            "--passphrase",
            "",
            "--quick-gen-key",
            "dovy-test@example.invalid",
            "ed25519",
            "sign",
            "never",
        ])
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
    let dir = canonical(tmp.path());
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

#[test]
fn a_java_library_is_bundled_for_maven_central() {
    let Some(home) = jdk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let project = project(&dir);
    central_bundle(std::path::Path::new(env!("CARGO_BIN_EXE_dovy")), &dir, &project, &home);
}

#[test]
fn a_java_library_jar_carries_every_target() {
    // `[lib.java] targets`: each other target's library and JNI glue are
    // cross-built into the jar. Needs a dovy carrying linux-arm64's
    // runtime (DOVY_RUNTIME_TARGETS) and the system's cross packages.
    let Some(home) = jdk_from(17) else { return };
    let targets = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("targets").output().unwrap();
    let listing = String::from_utf8_lossy(&targets.stdout).into_owned();
    if !listing.lines().any(|l| l.starts_with("linux-arm64 ") && l.contains("ready")) || !cfg!(target_arch = "x86_64") {
        eprintln!("skipped: linux-arm64 is not ready here");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let project = dir.join("mt");
    write(
        &project.join("dovy.toml"),
        "[package]\nname = \"mt\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nrelease = 17\ntargets = [\"linux-x64\", \"linux-arm64\"]\n",
    );
    write(&project.join("src/lib.dovy"), "@Export\npub fun add(a: Int, b: Int): Int = a + b\n");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let jar = project.join("target/dev/java/mt-0.1.0.jar");
    let entries = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(&jar).output().unwrap();
    let entries = String::from_utf8_lossy(&entries.stdout).into_owned();
    for want in [
        "META-INF/native/linux-x64/libmt.so",
        "META-INF/native/linux-x64/libmt_jni.so",
        "META-INF/native/linux-arm64/libmt.so",
        "META-INF/native/linux-arm64/libmt_jni.so",
    ] {
        assert!(entries.contains(want), "{want} is not in the jar:\n{entries}");
    }
    // The Arm libraries are Arm's: e_machine 183.
    for f in ["libmt.so", "libmt_jni.so"] {
        let elf = std::fs::read(project.join("target/linux-arm64/dev").join(f)).unwrap();
        assert_eq!(u16::from_le_bytes([elf[18], elf[19]]), 183, "{f}");
    }
    // The Arm library answers through its wrapper, under qemu where it is installed.
    let caller = project.join("call.c");
    write(
        &caller,
        "#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\nextern uint8_t *dovy_java_mt_0(uint8_t *in, int64_t n);\nextern void dovy_java_mt_free(uint8_t *p);\nint main(void) {\n    uint8_t in[16];\n    int64_t a = 40, b = 2, n, v;\n    memcpy(in, &a, 8);\n    memcpy(in + 8, &b, 8);\n    uint8_t *out = dovy_java_mt_0(in, 16);\n    memcpy(&n, out, 8);\n    memcpy(&v, out + 9, 8);\n    printf(\"%lld %d %lld\\n\", (long long)n, out[8], (long long)v);\n    dovy_java_mt_free(out);\n    return 0;\n}\n",
    );
    let gcc = Command::new("aarch64-linux-gnu-gcc")
        .arg(&caller)
        .arg("-o")
        .arg(project.join("call"))
        .arg(format!("-L{}", project.join("target/linux-arm64/dev").display()))
        .arg("-lmt")
        .arg(format!("-Wl,-rpath,{}", project.join("target/linux-arm64/dev").display()))
        .output();
    let (Ok(gcc), true) = (gcc, Path::new("/usr/bin/qemu-aarch64").exists()) else {
        eprintln!("skipped running the Arm library: no aarch64-linux-gnu-gcc or qemu-aarch64");
        return;
    };
    assert!(gcc.status.success(), "{}", text(&gcc));
    let run = Command::new("qemu-aarch64")
        .arg("-L")
        .arg("/usr/aarch64-linux-gnu")
        .arg(project.join("call"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", text(&run));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "17 0 42\n");
}

#[test]
fn a_java_library_jar_carries_windows_natives() {
    // `[lib.java] targets = ["windows-x64-gnu"]` from Linux: the library
    // and its JNI glue as DLLs, the glue built against a `jni_md.h` for
    // Windows (the Linux JDK has only its own), and stored where the
    // generated loader looks on Windows. Needs a dovy carrying the
    // windows-x64-gnu runtime (DOVY_RUNTIME_TARGETS) and mingw-w64.
    let Some(home) = jdk_from(17) else { return };
    let targets = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("targets").output().unwrap();
    let listing = String::from_utf8_lossy(&targets.stdout).into_owned();
    if !listing.lines().any(|l| l.starts_with("windows-x64-gnu ") && l.contains("ready")) {
        eprintln!("skipped: windows-x64-gnu is not ready here");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let project = dir.join("mt");
    write(
        &project.join("dovy.toml"),
        "[package]\nname = \"mt\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nrelease = 17\ntargets = [\"linux-x64\", \"windows-x64-gnu\"]\n",
    );
    write(
        &project.join("src/lib.dovy"),
        "@Export\npub fun add(a: Int, b: Int): Int = a + b\n\n@Export\npub fun apply(n: Int, f: (Int) -> Int): Int = f(n) + 1\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let jar = project.join("target/dev/java/mt-0.1.0.jar");
    let entries = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(&jar).output().unwrap();
    let entries = String::from_utf8_lossy(&entries.stdout).into_owned();
    for want in ["META-INF/native/windows-x64-gnu/mt.dll", "META-INF/native/windows-x64-gnu/mt_jni.dll"] {
        assert!(entries.contains(want), "{want} is not in the jar:\n{entries}");
    }
    let has = |file: &str, what: &str| {
        let bytes = std::fs::read(project.join("target/windows-x64-gnu/dev").join(file)).unwrap();
        assert_eq!(&bytes[..2], b"MZ", "{file} is not a Windows library");
        assert!(bytes.windows(what.len()).any(|w| w == what.as_bytes()), "{file} does not export {what}");
    };
    has("mt.dll", "dovy_java_mt_dispatch");
    has("mt_jni.dll", "Java_com_acme_mt_MtNative_callNative");
    has("mt_jni.dll", "mt.dll");
    // The loader finds them on Windows, whose `os.name` maps to `windows-x64`.
    let sources = listing_of(&project.join("target/dev/java/src"));
    assert!(sources.contains("target() + \"-gnu/\" + file"), "the loader does not look for a GNU build");
}

/// Every file's text under `dir`, joined.
fn listing_of(dir: &Path) -> String {
    let mut out = String::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.push_str(&listing_of(&path));
        } else if let Ok(t) = std::fs::read_to_string(&path) {
            out.push_str(&t);
        }
    }
    out
}

#[test]
fn a_java_library_listing_android_targets_writes_an_aar() {
    // `[lib.java] targets = ["android-arm64"]`: an AAR with the classes, the
    // JNI glue and library under `jni/arm64-v8a/`. With no NDK here, a
    // stand-in one links with the system's clang against the Arm GNU
    // sysroot (Bionic's symbols stay undefined in a shared library); the
    // classes and the layout are what this checks. Needs a dovy carrying
    // android-arm64's runtime (DOVY_RUNTIME_TARGETS=aarch64-linux-android).
    let Some(home) = jdk() else { return };
    let listing = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("targets").output().unwrap();
    let listing = String::from_utf8_lossy(&listing.stdout).into_owned();
    let carried = listing.lines().any(|l| l.starts_with("android-arm64 ") && !l.contains("does not carry"));
    if !carried || !stand_in_ndk_works() {
        eprintln!("skipped: no android-arm64 runtime in this dovy, or no clang and Arm sysroot");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let ndk = stand_in_ndk(&dir, &home);
    let project = dir.join("mt");
    write(
        &project.join("dovy.toml"),
        "[package]\nname = \"mt\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\ntargets = [\"android-arm64\"]\n",
    );
    write(&project.join("src/lib.dovy"), "@Export\npub fun add(a: Int, b: Int): Int = a + b\n");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("JAVA_HOME", &home)
        .env("DOVY_ANDROID_NDK", &ndk)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    let list = |f: &Path| {
        let o = Command::new(home.join("bin/jar")).arg("--list").arg("--file").arg(f).output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let java = project.join("target/dev/java");
    let aar = list(&java.join("mt-0.1.0.aar"));
    for want in [
        "AndroidManifest.xml",
        "classes.jar",
        "R.txt",
        "proguard.txt",
        "jni/arm64-v8a/libmt.so",
        "jni/arm64-v8a/libmt_jni.so",
    ] {
        assert!(aar.lines().any(|l| l == want), "{want} is not in the AAR:\n{aar}");
    }
    // Listing Android makes the classes call through JNI everywhere: the
    // jar for the desktop carries the JNI glue, and the Kotlin interface
    // is beside it.
    let jar = list(&java.join("mt-0.1.0.jar"));
    assert!(jar.contains("META-INF/native/linux-x64/libmt_jni.so"), "{jar}");
    assert!(!jar.contains("android"), "{jar}");
    assert!(
        std::fs::read_to_string(java.join("kotlin/com/acme/mt/Mt.kt"))
            .unwrap()
            .contains("fun add(a: Long, b: Long): Long = Mt.add(a, b)")
    );
    let unpacked = dir.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    let x = Command::new(home.join("bin/jar"))
        .arg("--extract")
        .arg("--file")
        .arg(java.join("mt-0.1.0.aar"))
        .current_dir(&unpacked)
        .output()
        .unwrap();
    assert!(x.status.success());
    let classes = list(&unpacked.join("classes.jar"));
    assert!(classes.contains("com/acme/mt/MtNative.class") && !classes.contains("META-INF/native"), "{classes}");
    let elf = std::fs::read(unpacked.join("jni/arm64-v8a/libmt_jni.so")).unwrap();
    assert_eq!(u16::from_le_bytes([elf[18], elf[19]]), 183);
    let manifest = std::fs::read_to_string(unpacked.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("package=\"com.acme.mt\""), "{manifest}");
}
