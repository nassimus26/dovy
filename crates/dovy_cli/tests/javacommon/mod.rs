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
            threads[i] = k % 2 == 0 ? Thread.ofVirtual().start(work) : Thread.ofPlatform().start(work);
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
        try (Counter last = Textkit.counters(3).get(2)) {
            System.out.println(last.total());
        }
        c.close();
        try {
            c.total();
        } catch (IllegalStateException e) {
            System.out.println(e.getMessage());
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
é z
[ünï, cødé, 😀]
Red [Pixel[at=Span[start=1, end=1], color=Green]] [Pixel[at=Span[start=2, end=2], color=Blue]]
[124750, 125250, 125750, 126250, 126750, 127250, 127750, 128250]
6 9 [3.0, 4.0] [3.0]
[1, 2, 5, 10] [2, 3]
8 8 n=8 8
Err: no prefix
2
this Counter is closed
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
    project_for(dir, None)
}

/// The project of the tests, its classes for `release` when given.
pub fn project_for(dir: &Path, release: Option<u32>) -> PathBuf {
    let project = dir.join("textkit");
    let release = release.map(|r| format!("release = {r}\n")).unwrap_or_default();
    write(
        &project.join("dovy.toml"),
        &format!("[package]\nname = \"textkit\"\nversion = \"1.2.0\"\n\n[lib]\ntype = \"java\"\n\n[lib.java]\ngroup = \"com.acme\"\nartifact = \"textkit\"\n{release}"),
    );
    write(&project.join("src/lib.dovy"), LIBRARY);
    project
}
