// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries (chapter 15.5): a project with `[lib] type = "java"`
//! builds a jar of generated classes over the Foreign Function and Memory
//! API, with its native library inside and its pom, and a Java program
//! calls the library's functions with numbers, strings, bytes, lists,
//! maps, nullable values and exported values, from many threads. Skipped
//! where no JDK 22 or newer is installed.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A JDK 22 or newer: `DOVY_JAVA_HOME`, `JAVA_HOME`, or one under
/// `/usr/lib/jvm`.
fn jdk() -> Option<PathBuf> {
    let mut homes: Vec<PathBuf> =
        ["DOVY_JAVA_HOME", "JAVA_HOME"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if let Ok(dirs) = std::fs::read_dir("/usr/lib/jvm") {
        let mut found: Vec<PathBuf> = dirs.flatten().map(|e| e.path()).collect();
        found.sort();
        found.reverse();
        homes.extend(found);
    }
    for home in homes {
        let javac = home.join("bin").join(if cfg!(windows) { "javac.exe" } else { "javac" });
        let Ok(out) = Command::new(&javac).arg("-version").output() else { continue };
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let major = text
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.split(['.', '-', '+']).next())
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        if major >= 22 {
            return Some(home);
        }
    }
    eprintln!("skipped: no JDK 22 or newer");
    None
}

fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).replace("\r\n", "\n")
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The library of the tests: every kind of type that crosses.
pub const LIBRARY: &str = r#"@Export
pub fun add(a: Int, b: Int): Int = a + b

@Export
pub fun tokenize(text: String): List<String> = text.split(" ")

@Export
pub value Span(start: Int, end: Int)

@Export
pub value Tagged(name: String, span: Span, tags: List<String>, weight: f64?)

@Export
pub fun widen(s: Span, by: Int): Result<Span> {
    if by < 0 {
        return Err(Invalid("negative width $by"))
    }
    return Ok(Span(s.start - by, s.end + by))
}

value Invalid(pub message: String) : Error

@Export("mix")
pub fun mixNumbers(x: f64, f: f32, small: i32, short: i16, tiny: i8, b: u8, w: u16, big: u32, flag: Bool): f64 =
    x * f64(f) + f64(small) + f64(short) + f64(tiny) + f64(b) + f64(w) + f64(big) + (if flag { 1.0 } else { 0.0 })

@Export
pub fun lookup(m: Map<String, Int>, key: String): Int? = m[key]

@Export
pub fun counts(words: List<String>): Map<String, Int> {
    var out: Map<String, Int> = [:]
    for w in words {
        out[w] = (out[w] ?? 0) + 1
    }
    return out
}

@Export
pub fun retag(t: Tagged, extra: String?): Tagged {
    var tags = t.tags
    if extra != null {
        tags.add(extra)
    }
    return Tagged(t.name.upper(), t.span, tags, t.weight)
}

@Export
pub fun spans(n: Int): List<Span> {
    var out: List<Span> = []
    for i in 0..<n {
        out.add(Span(i, i * i))
    }
    return out
}

@Export
pub fun boom(n: Int): Int {
    if n > 0 {
        fail("boom $n")
    }
    return n
}

@Export
pub fun reverse(data: Bytes): Bytes {
    var out = ByteBuffer()
    var i = data.count - 1
    while i >= 0 {
        _ = out.add(u8(data.readU8(i)))
        i -= 1
    }
    return out.toBytes()
}

@Export
pub fun nothing(note: String) {
    _ = note
}

@Export
pub fun letter(c: Char): Char = if c == 'a' { 'é' } else { c }
"#;

/// The Java program of the tests.
pub const PROGRAM: &str = r#"import com.acme.textkit.*;
import java.util.*;

public class Main {
    public static void main(String[] args) throws Exception {
        System.out.println(Textkit.add(2, 3));
        System.out.println(Textkit.tokenize("one import away"));
        System.out.println(Textkit.widen(new Span(4, 9), 2));
        try {
            Textkit.widen(new Span(4, 9), -1);
        } catch (TextkitException e) {
            System.out.println("Err: " + e.getMessage());
        }
        System.out.println(Textkit.mix(1.5, 2.0f, -3, (short) -4, (byte) -5, (short) 200, 60000, 70000L, true));
        System.out.println(Textkit.lookup(Map.of("a", 1L), "a") + " " + Textkit.lookup(Map.of("a", 1L), "b"));
        System.out.println(Textkit.counts(List.of("a", "b", "a")));
        Tagged t = new Tagged("ada", new Span(1, 2), List.of("x"), null);
        System.out.println(Textkit.retag(t, "y"));
        System.out.println(Textkit.retag(new Tagged("bo", new Span(0, 0), List.of(), 2.5), null));
        System.out.println(Textkit.spans(3));
        try {
            Textkit.boom(1);
        } catch (TextkitFailure e) {
            System.out.println("Failure: " + e.getMessage().lines().findFirst().get());
        }
        System.out.println(Textkit.boom(0));
        System.out.println(Arrays.toString(Textkit.reverse(new byte[] {1, 2, (byte) 255})));
        Textkit.nothing("ok");
        System.out.println(new String(Character.toChars(Textkit.letter('a'))) + " " + new String(Character.toChars(Textkit.letter('z'))));
        System.out.println(Textkit.tokenize("ünï cødé 😀"));
        long[] sums = new long[8];
        Thread[] threads = new Thread[8];
        for (int i = 0; i < 8; i++) {
            final int k = i;
            Runnable work = () -> {
                long s = 0;
                for (int j = 0; j < 500; j++) {
                    s += Textkit.add(k, j);
                }
                sums[k] = s;
            };
            threads[i] = k % 2 == 0 ? Thread.ofVirtual().start(work) : Thread.ofPlatform().start(work);
        }
        for (Thread th : threads) {
            th.join();
        }
        System.out.println(Arrays.toString(sums));
    }
}
"#;

/// What the program prints.
pub const EXPECTED: &str = "5
[one, import, away]
Span[start=2, end=11]
Err: negative width -1
130192.0
1 null
{a=2, b=1}
Tagged[name=ADA, span=Span[start=1, end=2], tags=[x, y], weight=null]
Tagged[name=BO, span=Span[start=0, end=0], tags=[], weight=2.5]
[Span[start=0, end=0], Span[start=1, end=1], Span[start=2, end=4]]
Failure: boom 1
0
[-1, 2, 1]
é z
[ünï, cødé, 😀]
[124750, 125250, 125750, 126250, 126750, 127250, 127750, 128250]
";

/// Compile `PROGRAM` against `jar` and run it.
pub fn run_program(home: &Path, jar: &Path, dir: &Path) -> Output {
    let src = dir.join("Main.java");
    write(&src, PROGRAM);
    let classes = dir.join("classes");
    let javac = Command::new(home.join("bin/javac"))
        .args(["-encoding", "UTF-8"])
        .arg("-cp")
        .arg(jar)
        .arg("-d")
        .arg(&classes)
        .arg(&src)
        .output()
        .unwrap();
    assert!(javac.status.success(), "{}", text(&javac));
    let sep = if cfg!(windows) { ";" } else { ":" };
    Command::new(home.join("bin/java"))
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg("-Dstdout.encoding=UTF-8")
        .arg(format!("-Ddovy.cache={}", dir.join("cache").display()))
        .arg("-cp")
        .arg(format!("{}{sep}{}", jar.display(), classes.display()))
        .arg("Main")
        .output()
        .unwrap()
}

/// The project of the tests.
pub fn project(dir: &Path) -> PathBuf {
    let project = dir.join("textkit");
    write(
        &project.join("dovy.toml"),
        "[package]\nname = \"textkit\"\nversion = \"1.2.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nartifact = \"textkit\"\n",
    );
    write(&project.join("src/lib.dovy"), LIBRARY);
    project
}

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
