// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the Java library tests share (`java.rs`, `selfhost_java.rs`): a
//! library with every kind of type that crosses, a Java program that calls
//! it, what it prints, and the JDK.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A JDK 22 or newer: `DOVY_JAVA_HOME`, `JAVA_HOME`, or one under
/// `/usr/lib/jvm`.
pub fn jdk() -> Option<PathBuf> {
    jdk_from(22)
}

/// A JDK of release `least` or newer, the oldest such first under
/// `/usr/lib/jvm` when `least` is below 22 (the JNI path is then tested
/// on a JDK without the Foreign Function and Memory API where one is
/// installed).
pub fn jdk_from(least: u32) -> Option<PathBuf> {
    let mut homes: Vec<PathBuf> =
        ["DOVY_JAVA_HOME", "JAVA_HOME"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if let Ok(dirs) = std::fs::read_dir("/usr/lib/jvm") {
        let mut found: Vec<PathBuf> = dirs.flatten().map(|e| e.path()).collect();
        found.sort();
        if least >= 22 {
            found.reverse();
        } else {
            homes.clear();
        }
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
        if major >= least {
            return Some(home);
        }
    }
    eprintln!("skipped: no JDK {least} or newer");
    None
}

pub fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).replace("\r\n", "\n")
}

pub fn write(path: &Path, text: &str) {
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

@Export
pub enum Color { Red, Green, Blue }

@Export
pub value Pixel(at: Span, color: Color)

@Export
pub fun next(c: Color): Color = match c {
    Color.Red -> Color.Green
    Color.Green -> Color.Blue
    Color.Blue -> Color.Red
}

@Export
pub fun paint(pixels: List<Pixel>, color: Color?): List<Pixel> {
    var out: List<Pixel> = []
    for p in pixels {
        out.add(Pixel(p.at, color ?? next(p.color)))
    }
    return out
}

@Export
pub shared class Counter(start: Int) {
    var n = start

    pub fun add(k: Int): Int {
        n += k
        return n
    }

    pub fun total(): Int = n

    pub fun label(prefix: String): Result<String> {
        if prefix == "" {
            return Err(Invalid("no prefix"))
        }
        return Ok("$prefix$n")
    }

    pub static fun zero(): Counter = Counter(0)

    pub fun visit(f: (Int) -> Unit) {
        f(n)
    }

    pub static fun sum(a: Counter, b: Counter): Counter = Counter(a.total() + b.total())

    fun hidden(): Int = n
}

@Export
pub fun sumAll(xs: List<Int>): Int {
    var t = 0
    for x in xs {
        t += x
    }
    return t
}

@Export
pub fun scale(xs: List<f64>, k: f64): List<f64> {
    var out: List<f64> = []
    for x in xs {
        out.add(x * k)
    }
    return out
}

@Export
pub fun squares(n: i32, small: List<i16>, f: List<f32>): List<i32> {
    var out: List<i32> = []
    for i in 0..<Int(n) {
        out.add(i32(i * i + small.count + f.count))
    }
    return out
}

@Export
pub fun keep(words: List<String>, test: (String) -> Bool): List<String> {
    var out: List<String> = []
    for w in words {
        if test(w) {
            out.add(w)
        }
    }
    return out
}

@Export
pub fun fold(n: Int, step: (Int, Span?) -> Int, done: () -> Unit): Int {
    var acc = 0
    for i in 0..<n {
        let s: Span? = if i % 2 == 0 then Span(i, i) else null
        acc = step(acc, s)
    }
    done()
    return acc
}

@Export
pub fun counters(n: Int): List<Counter> {
    var out: List<Counter> = []
    for i in 0..<n {
        out.add(Counter(i))
    }
    return out
}
"#;

/// The Java program of the tests.
pub const PROGRAM: &str = r#"import com.acme.textkit.*;
import java.util.*;

public class Main {
    // A virtual thread where Java has them, from 21 on.
    static Thread started(Runnable work, boolean virtual) throws Exception {
        if (virtual && Runtime.version().feature() >= 21) {
            return (Thread) Thread.class.getMethod("startVirtualThread", Runnable.class).invoke(null, work);
        }
        Thread t = new Thread(work);
        t.start();
        return t;
    }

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
        java.nio.ByteBuffer direct = java.nio.ByteBuffer.allocateDirect(8);
        direct.put(new byte[] {9, 1, 2, 3}).flip();
        direct.get();
        java.nio.ByteBuffer readOnly = java.nio.ByteBuffer.allocateDirect(2).put((byte) 7).flip().asReadOnlyBuffer();
        System.out.println(Arrays.toString(Textkit.reverse(direct)) + " " + Arrays.toString(Textkit.reverse(readOnly)) + " "
                + Arrays.toString(Textkit.reverse(java.nio.ByteBuffer.wrap(new byte[] {4, 5}).asReadOnlyBuffer())) + " " + direct.position());
        Textkit.nothing("ok");
        System.out.println(new String(Character.toChars(Textkit.letter('a'))) + " " + new String(Character.toChars(Textkit.letter('z'))));
        System.out.println(Textkit.tokenize("ünï cødé 😀"));
        System.out.println(Textkit.next(Color.Blue) + " " + Textkit.paint(List.of(new Pixel(new Span(1, 1), Color.Red)), null) + " " + Textkit.paint(List.of(new Pixel(new Span(2, 2), Color.Red)), Color.Blue));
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
            threads[i] = started(work, k % 2 == 0);
        }
        for (Thread th : threads) {
            th.join();
        }
        System.out.println(Arrays.toString(sums));
        System.out.println(Textkit.sumAll(new long[] {1, 2, 3}) + " " + Textkit.sumAll(List.of(4L, 5L)) + " " + Arrays.toString(Textkit.scaleArray(new double[] {1.5, 2}, 2.0)) + " " + Textkit.scale(List.of(1.0), 3.0));
        System.out.println(Arrays.toString(Textkit.squaresArray(4, new short[] {1}, new float[0])) + " " + Textkit.squares(2, List.of(), List.of(1.0f, 2.0f)));
        Counter c = new Counter(5);
        System.out.println(c.add(3) + " " + c.total() + " " + c.label("n=") + " " + Counter.sum(c, Counter.zero()).total());
        try {
            c.label("");
        } catch (TextkitException e) {
            System.out.println("Err: " + e.getMessage());
        }
        c.visit(v -> System.out.println("seen " + v));
        try (Counter last = Textkit.counters(3).get(2)) {
            System.out.println(last.total());
        }
        c.close();
        try {
            c.total();
        } catch (IllegalStateException e) {
            System.out.println(e.getMessage());
        }
        System.out.println(Textkit.keep(List.of("a", "bb", "ccc"), w -> w.length() > 1));
        StringBuilder log = new StringBuilder();
        System.out.println(Textkit.fold(4, (acc, s) -> acc + (s == null ? 100 : s.start()), () -> log.append("done")) + " " + log);
        try {
            Textkit.keep(List.of("x"), w -> {
                throw new IllegalArgumentException("no " + w);
            });
        } catch (IllegalArgumentException e) {
            System.out.println("threw: " + e.getMessage());
        }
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
[3, 2, 1] [7] [5, 4] 1
é z
[ünï, cødé, 😀]
Red [Pixel[at=Span[start=1, end=1], color=Green]] [Pixel[at=Span[start=2, end=2], color=Blue]]
[124750, 125250, 125750, 126250, 126750, 127250, 127750, 128250]
6 9 [3.0, 4.0] [3.0]
[1, 2, 5, 10] [2, 3]
8 8 n=8 8
Err: no prefix
seen 8
2
this Counter is closed
[bb, ccc]
202 done
threw: no x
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
    let mut run = Command::new(home.join("bin/java"))
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg("-Dstdout.encoding=UTF-8")
        // Its name before Java 19.
        .arg("-Dsun.stdout.encoding=UTF-8")
        .arg(format!("-Ddovy.cache={}", dir.join("cache").display()))
        .arg("-cp")
        .arg(format!("{}{sep}{}", jar.display(), classes.display()))
        .arg("Main")
        .output()
        .unwrap();
    // `println` ends a line as the system does.
    run.stdout = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n").into_bytes();
    run
}

/// `dir` in full, without the `\\?\` Windows starts it with: Java 17's
/// `jar` finds nothing at such a path.
pub fn canonical(dir: &Path) -> PathBuf {
    let full = dir.canonicalize().unwrap();
    PathBuf::from(full.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// The file name of the shared library `name` on this system.
pub fn shared_library(name: &str) -> String {
    format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

/// The project of the tests.
pub fn project(dir: &Path) -> PathBuf {
    project_for(dir, None)
}

/// The project of the tests, its classes for `release` when given.
pub fn project_for(dir: &Path, release: Option<u32>) -> PathBuf {
    let project = dir.join("textkit");
    let release = release.map(|r| format!("release = {r}\n")).unwrap_or_default();
    write(
        &project.join("dovy.toml"),
        &format!(
            "[package]\nname = \"textkit\"\nversion = \"1.2.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nartifact = \"textkit\"\n{release}"
        ),
    );
    write(&project.join("src/lib.dovy"), LIBRARY);
    project
}

/// What a request to [`maven_server`] was: method, path, body length and
/// `Authorization`.
pub type Seen = std::sync::Arc<std::sync::Mutex<Vec<(String, String, usize, String)>>>;

/// A Maven repository on a local port that answers 404 to reads and
/// accepts every write, noting each request.
#[allow(dead_code)]
pub fn maven_server() -> (u16, Seen) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String, usize, String)>::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 65536];
            let (head, body_len) = loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break (String::new(), 0);
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..i]).into_owned();
                    let len = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    while buf.len() < i + 4 + len {
                        let n = s.read(&mut chunk).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    break (head, len);
                }
            };
            let mut words = head.split_whitespace();
            let method = words.next().unwrap_or("").to_string();
            let path = words.next().unwrap_or("").to_string();
            let auth = head
                .lines()
                .find_map(|l| l.strip_prefix("authorization: ").or_else(|| l.strip_prefix("Authorization: ")))
                .unwrap_or("")
                .to_string();
            log.lock().unwrap().push((method.clone(), path, body_len, auth));
            let answer: &[u8] = if method == "GET" {
                b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            } else {
                b"HTTP/1.1 201 Created\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            };
            let _ = s.write_all(answer);
        }
    });
    (port, seen)
}

/// The requests of `publish --maven --repository http://.../releases/` for
/// the test project, with `ci:secret` as Basic authentication.
#[allow(dead_code)]
pub fn check_deployed(seen: &[(String, String, usize, String)], project: &Path) {
    let puts: Vec<&str> = seen.iter().filter(|s| s.0 == "PUT").map(|s| s.1.as_str()).collect();
    for want in [
        "/releases/com/acme/textkit/1.2.0/textkit-1.2.0.jar",
        "/releases/com/acme/textkit/1.2.0/textkit-1.2.0.jar.sha1",
        "/releases/com/acme/textkit/1.2.0/textkit-1.2.0.pom",
        "/releases/com/acme/textkit/1.2.0/textkit-1.2.0-sources.jar",
        "/releases/com/acme/textkit/1.2.0/textkit-1.2.0-javadoc.jar.md5",
        "/releases/com/acme/textkit/maven-metadata.xml",
        "/releases/com/acme/textkit/maven-metadata.xml.sha1",
    ] {
        assert!(puts.contains(&want), "{want} was not written: {puts:?}");
    }
    assert!(seen.iter().any(|s| s.0 == "GET" && s.1 == "/releases/com/acme/textkit/maven-metadata.xml"), "{seen:?}");
    assert!(seen.iter().filter(|s| s.0 == "PUT").all(|s| s.3 == "Basic Y2k6c2VjcmV0"), "{seen:?}");
    let jar = seen.iter().find(|s| s.1.ends_with("textkit-1.2.0.jar")).unwrap();
    assert_eq!(jar.2 as u64, std::fs::metadata(project.join("target/release/java/textkit-1.2.0.jar")).unwrap().len());
}

/// `publish --maven` to the repository on `port`, as `ci:secret`.
#[allow(dead_code)]
pub fn publish_over_http(program: &Path, project: &Path, home: &Path, port: u16) -> Output {
    Command::new(program)
        .args(["publish", "--maven", "--no-build", "--repository"])
        .arg(format!("http://127.0.0.1:{port}/releases/"))
        .current_dir(project)
        .env("JAVA_HOME", home)
        .env("DOVY_MAVEN_USERNAME", "ci")
        .env("DOVY_MAVEN_PASSWORD", "secret")
        .env_remove("DOVY_MAVEN_TOKEN")
        .env_remove("HTTP_PROXY")
        .env_remove("http_proxy")
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .output()
        .unwrap()
}

/// Whether [`stand_in_ndk`] can link here: the system's clang and the
/// Arm GNU cross sysroot.
pub fn stand_in_ndk_works() -> bool {
    Path::new("/usr/bin/clang").exists() && Path::new("/usr/aarch64-linux-gnu/lib").is_dir()
}

/// A stand-in for the Android NDK, for hosts without one: its clang links
/// for android-arm64 with the system's clang against the Arm GNU sysroot
/// (Bionic's own symbols stay undefined in a shared library, so nothing
/// it links runs on Android), and its sysroot has the JDK's `jni.h`. The
/// build steps and the layout of what they write are what it checks.
pub fn stand_in_ndk(dir: &Path, home: &Path) -> PathBuf {
    let llvm = dir.join("ndk/toolchains/llvm/prebuilt/linux-x86_64");
    write(&dir.join("ndk/source.properties"), "Pkg.Revision = 27.0.0\n");
    let include = llvm.join("sysroot/usr/include");
    std::fs::create_dir_all(&include).unwrap();
    std::fs::copy(home.join("include/jni.h"), include.join("jni.h")).unwrap();
    std::fs::copy(home.join("include/linux/jni_md.h"), include.join("jni_md.h")).unwrap();
    let clang = llvm.join("bin/clang");
    write(
        &clang,
        &format!(
            "#!/bin/sh\nargs=\"\"\nfor a in \"$@\"; do\n  case \"$a\" in\n    --target=aarch64-linux-android*) a=\"--target=aarch64-linux-gnu\" ;;\n    --sysroot=*|-llog|-landroid) continue ;;\n  esac\n  args=\"$args '$(printf %s \"$a\" | sed \"s/'/'\\\\\\\\''/g\")'\"\ndone\neval exec /usr/bin/clang -isystem '{}' $args\n",
            include.display()
        ),
    );
    // Windows has no such bit, and never gets here (`stand_in_ndk_works`).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&clang, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir.join("ndk")
}
