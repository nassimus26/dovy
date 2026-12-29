// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import java` (chapter 15.5): a program uses a Java library through its
//! classes, enums, interfaces, functions and collections, in a development
//! build, in a release with its own Java runtime and in one compiled by
//! Native Image; packages come from a Maven repository, here a folder, and
//! are locked. The compiler written in Dovy gives the same bindings, lock
//! file and answers. Skipped where no JDK 24 or newer is installed.

use std::path::{Path, PathBuf};
use std::process::Command;

mod javacommon;

use javacommon::*;

const EXPECTED: &str = "shapes
[a: 2, b: 1]
12 Circle 12.0 48
36
[Circle 3.0, Ring 9.0]
42
java.io.IOException: no text
`Shapes.nulls` threw java.lang.NullPointerException
`Shapes.forever` threw java.lang.StackOverflowError
null
yes
[10, 20, 30]
started one
Ok(true)
[[1, 0], [0, 2]]
Long
Color
BLUE
A
Ok(21)
cba
null
2026-02-28
a3<4>
closed 1
";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The Rust compiler, or the one written in Dovy.
struct Compiler {
    exe: PathBuf,
    home: PathBuf,
    /// Where the one in Dovy finds the runtime.
    runtime: Option<PathBuf>,
}

impl Compiler {
    fn run(&self, dir: &Path, args: &[&str]) -> (bool, String) {
        let mut c = Command::new(&self.exe);
        c.args(args).current_dir(dir).env("NO_COLOR", "1").env("DOVY_JAVA_HOME", &self.home);
        if let Some(at) = &self.runtime {
            c.env("DOVY_RUNTIME_DIR", at)
                .env("DOVY_STD", root().join("std"))
                .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"));
        }
        let out = c.output().unwrap();
        (out.status.success(), text(&out))
    }

    fn done(&self, dir: &Path, args: &[&str]) -> String {
        let (ok, said) = self.run(dir, args);
        assert!(ok, "{args:?}: {said}");
        said
    }
}

fn rust(home: &Path) -> Compiler {
    Compiler { exe: env!("CARGO_BIN_EXE_dovy").into(), home: home.into(), runtime: None }
}

fn printed(program: &Path) -> String {
    let out = Command::new(program).env("NO_COLOR", "1").output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

fn program(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.into() }
}

/// Compile the Java files under `src` to `to`, as a jar when it says so.
fn compile(home: &Path, src: &[PathBuf], classpath: Option<&Path>, to: &Path) {
    let classes = if to.extension().is_some_and(|e| e == "jar") { to.with_extension("classes") } else { to.into() };
    std::fs::create_dir_all(&classes).unwrap();
    let mut c = Command::new(home.join("bin/javac"));
    c.args(["-nowarn", "-proc:none", "-parameters", "-d"]).arg(&classes);
    if let Some(p) = classpath {
        c.arg("-cp").arg(p);
    }
    let out = c.args(src).output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    if classes != to {
        let mut jar = Command::new(home.join("bin/jar"));
        let out = jar.arg("--create").arg("--file").arg(to).arg("-C").arg(&classes).arg(".").output().unwrap();
        assert!(out.status.success(), "{}", text(&out));
        std::fs::remove_dir_all(&classes).unwrap();
    }
}

/// A project that uses `Shapes.java`, compiled beside it.
fn shapes(home: &Path, dir: &Path, more: &str) -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/javacommon");
    compile(home, &[own.join("Shapes.java")], None, &dir.join("lib/shapes.jar"));
    let project = dir.join("draw");
    let toml = format!(
        "[package]\nname = \"draw\"\nversion = \"0.1.0\"\nedition = \"2026\"\n\n[java]\n{more}\n[java-dependencies]\nshapes = {{ path = \"../lib/shapes.jar\" }}\n"
    );
    write(&project.join("dovy.toml"), &toml);
    write(&project.join("src/main.dovy"), &std::fs::read_to_string(own.join("shapes.dovy")).unwrap());
    project
}

#[test]
fn a_program_uses_a_java_library() {
    let Some(home) = jdk_from(24) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dovy = rust(&home);
    let project = shapes(&home, &canonical(tmp.path()), "");
    dovy.done(&project, &["build"]);
    let exe = project.join("target/dev").join(program("draw"));
    assert_eq!(printed(&exe), EXPECTED);
    // A release with a Java runtime of its own runs without the JDK.
    let toml = std::fs::read_to_string(project.join("dovy.toml")).unwrap();
    write(&project.join("dovy.toml"), &toml.replace("[java]\n", "[java]\nmode = \"jvm\"\n"));
    dovy.done(&project, &["build", "--release"]);
    let shipped = canonical(tmp.path()).join("shipped");
    std::fs::rename(project.join("target/release"), &shipped).unwrap();
    std::fs::remove_dir_all(project.parent().unwrap().join("lib")).unwrap();
    assert!(shipped.join("lib/java/draw/java.conf").is_file());
    assert_eq!(printed(&shipped.join(program("draw"))), EXPECTED);
}

/// About two minutes: run with `--ignored`, and `DOVY_JAVA_HOME` a GraalVM.
#[test]
#[ignore = "needs a JDK with Native Image, and minutes"]
fn a_release_compiles_its_java_libraries() {
    let home = jdk_from(24).expect("a JDK");
    let tmp = tempfile::tempdir().unwrap();
    let project = shapes(&home, &canonical(tmp.path()), "");
    rust(&home).done(&project, &["build", "--release"]);
    let shipped = canonical(tmp.path()).join("shipped");
    std::fs::rename(project.join("target/release"), &shipped).unwrap();
    assert_eq!(printed(&shipped.join(program("draw"))), EXPECTED);
}

fn pom(of: &str, body: &str) -> String {
    let p: Vec<&str> = of.split(':').collect();
    format!(
        "<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><modelVersion>4.0.0</modelVersion>\n<groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version>\n{body}\n</project>\n",
        p[0], p[1], p[2]
    )
}

/// A Maven repository in a folder: `geo` 1.0 and 1.2, whose parent gives
/// the version of `units` as a range, with a test library that is nowhere.
fn repository(home: &Path, dir: &Path) -> PathBuf {
    let repo = dir.join("repo");
    let src = dir.join("sources");
    for v in ["1.0", "1.5", "2.0"] {
        write(
            &src.join("Units.java"),
            &format!(
                "package com.acme.units;\npublic class Units {{ public static String unit() {{ return \"m{v}\"; }} }}\n"
            ),
        );
        let at = repo.join("com/acme/units").join(v);
        compile(home, &[src.join("Units.java")], None, &at.join(format!("units-{v}.jar")));
        write(
            &at.join(format!("units-{v}.pom")),
            &pom(&format!("com.acme:units:{v}"), "<licenses><license><name>MIT</name></license></licenses>"),
        );
    }
    let versions = |name: &str, all: &[&str], latest: &str| {
        let list: String = all.iter().map(|v| format!("<version>{v}</version>")).collect();
        write(
            &repo.join("com/acme").join(name).join("maven-metadata.xml"),
            &format!(
                "<metadata><groupId>com.acme</groupId><artifactId>{name}</artifactId><versioning><release>{latest}</release><versions>{list}</versions></versioning></metadata>\n"
            ),
        );
    };
    versions("units", &["1.0", "1.5", "2.0"], "2.0");
    versions("geo", &["1.0", "1.2"], "1.2");
    write(
        &repo.join("com/acme/parent/7/parent-7.pom"),
        &pom(
            "com.acme:parent:7",
            "<packaging>pom</packaging><properties><units.range>[1.0,2.0)</units.range></properties><dependencyManagement><dependencies><dependency><groupId>com.acme</groupId><artifactId>units</artifactId><version>${units.range}</version></dependency></dependencies></dependencyManagement>",
        ),
    );
    for v in ["1.0", "1.2"] {
        write(
            &src.join("Geo.java"),
            &format!(
                "package com.acme.geo;\npublic class Geo {{\n  /** The distance, with its unit. */\n  public static String distance(int from, int to) {{ return (to - from) + com.acme.units.Units.unit() + \" by {v}\"; }}\n}}\n"
            ),
        );
        let at = repo.join("com/acme/geo").join(v);
        compile(
            home,
            &[src.join("Geo.java")],
            Some(&repo.join("com/acme/units/1.0/units-1.0.jar")),
            &at.join(format!("geo-{v}.jar")),
        );
        write(
            &at.join(format!("geo-{v}.pom")),
            &pom(
                &format!("com.acme:geo:{v}"),
                "<parent><groupId>com.acme</groupId><artifactId>parent</artifactId><version>7</version></parent><dependencies><dependency><groupId>com.acme</groupId><artifactId>units</artifactId></dependency><dependency><groupId>com.acme</groupId><artifactId>nowhere</artifactId><version>1</version><scope>test</scope></dependency></dependencies>",
            ),
        );
    }
    repo
}

/// Add, build, bill, update and remove: what each step leaves, for the
/// other compiler to compare.
fn maven(dovy: &Compiler, dir: &Path, repo: &Path) -> Vec<String> {
    let mut left = Vec::new();
    let project = dir.join("walk");
    let url = format!("file:{}{}", if cfg!(windows) { "/" } else { "" }, repo.display().to_string().replace('\\', "/"));
    write(
        &project.join("dovy.toml"),
        &format!(
            "[package]\nname = \"walk\"\nversion = \"0.1.0\"\nedition = \"2026\"\n\n[java]\nrepositories = [\"{url}\"]\n"
        ),
    );
    write(
        &project.join("src/main.dovy"),
        "import java \"com.acme.geo\"\n\nfun main() {\n    print(geo.Geo.distance(3, 10))\n}\n",
    );
    let kept = |name: &str| std::fs::read_to_string(project.join(name)).unwrap_or_default();
    let said = dovy.done(&project, &["add", "--java", "com.acme:geo"]);
    assert!(said.contains("Added java geo com.acme:geo:1.2\n  use  import java \"com.acme.geo\""), "{said}");
    let lock = kept("dovy.lock");
    assert!(lock.contains("com.acme:geo") && lock.contains("com.acme:units") && lock.contains("1.5"), "{lock}");
    left.extend([said, kept("dovy.toml"), lock.clone()]);
    let (ok, said) = dovy.run(&project, &["add", "--java", "com.acme:geo:1.0"]);
    assert!(!ok && said.contains("`geo` is already a Java dependency"), "{said}");
    let (ok, said) = dovy.run(&project, &["add", "--java", "com.acme:units:9", "--offline"]);
    assert!(!ok, "{said}");
    assert_eq!(kept("dovy.lock"), lock);
    dovy.done(&project, &["build"]);
    assert_eq!(printed(&project.join("target/dev").join(program("walk"))), "7m1.5 by 1.2\n");
    let bindings: String = kept("target/dev/java/__java_com_acme_geo.dovy");
    assert!(bindings.contains("The distance") || bindings.contains("pub static fun distance"), "{bindings}");
    left.push(bindings);
    let bill = dovy.done(&project, &["build", "--sbom"]);
    let sbom = kept(&format!("target/dev/{}.sbom.json", program("walk")));
    assert!(sbom.contains("pkg:maven/com.acme/units@1.5") && sbom.contains("MIT"), "{bill}{sbom}");
    // A version that the lock file pins stays when a newer one appears.
    write(&project.join("dovy.toml"), &kept("dovy.toml").replace("geo:1.2", "geo:[1.0,)"));
    dovy.done(&project, &["build"]);
    assert_eq!(kept("dovy.lock"), lock);
    // A jar that changed is refused.
    write(&project.join("dovy.lock"), &lock.replace("sha256   = \"", "sha256   = \"0"));
    let (ok, said) = dovy.run(&project, &["build"]);
    assert!(!ok && said.contains("com.acme:"), "{said}");
    write(&project.join("dovy.lock"), &lock);
    // What is not there says so.
    write(&project.join("src/main.dovy"), "import java \"com.acme.gone\"\n\nfun main() {\n    gone.x()\n}\n");
    let (ok, said) = dovy.run(&project, &["build"]);
    assert!(!ok && said.contains("src/main.dovy: `import java`: ") && said.contains("com.acme.gone"), "{said}");
    left.push(said);
    let said = dovy.done(&project, &["remove", "--java", "geo"]);
    assert!(said.contains("Removed java geo"), "{said}");
    assert!(!kept("dovy.lock").contains("com.acme"), "{}", kept("dovy.lock"));
    left.push(kept("dovy.toml"));
    left
}

#[test]
fn packages_come_from_a_maven_repository() {
    let Some(home) = jdk_from(24) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let repo = repository(&home, &dir);
    maven(&rust(&home), &dir, &repo);
}

#[test]
fn a_library_and_webassembly_refuse_java() {
    let Some(home) = jdk_from(24) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let project = shapes(&home, &dir, "");
    let (ok, said) = rust(&home).run(&project, &["build", "--target", "wasm32-wasi"]);
    // A compiler built without WebAssembly's runtime says that first.
    assert!(
        !ok && (said.contains("Java libraries do not run on `wasm32-wasi") || said.contains("DOVY_RUNTIME_TARGETS")),
        "{said}"
    );
    let toml = std::fs::read_to_string(project.join("dovy.toml")).unwrap();
    write(&project.join("dovy.toml"), &format!("{toml}\n[lib]\ntype = \"c\"\n"));
    std::fs::rename(project.join("src/main.dovy"), project.join("src/lib.dovy")).unwrap();
    let (ok, said) = rust(&home).run(&project, &["build"]);
    assert!(!ok && said.contains("import them in a program"), "{said}");
}

#[test]
fn the_compiler_in_dovy_does_the_same() {
    let Some(home) = jdk_from(24) else { return };
    if cfg!(windows) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = canonical(tmp.path());
    let first = rust(&home);
    let exe = dir.join("dovyc");
    first.done(&dir, &["build", root().join("compiler").to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    let project = shapes(&home, &dir, "");
    let kept = dir.join("runtime");
    let of = |c: &Compiler| {
        c.done(&project, &["build"]);
        assert_eq!(printed(&project.join("target/dev/draw")), EXPECTED);
        let bindings = std::fs::read_to_string(project.join("target/dev/java/__java_org_shapes.dovy")).unwrap();
        if c.runtime.is_none() {
            std::fs::create_dir_all(&kept).unwrap();
            std::fs::copy(project.join("target/dev/libdovy_runtime.a"), kept.join("libdovy_runtime.a")).unwrap();
        }
        std::fs::remove_dir_all(project.join("target")).unwrap();
        bindings
    };
    let expected = of(&first);
    let second = Compiler { exe, home: home.clone(), runtime: Some(kept.clone()) };
    assert!(of(&second) == expected, "the bindings differ");
    let toml = std::fs::read_to_string(project.join("dovy.toml")).unwrap();
    write(&project.join("dovy.toml"), &toml.replace("[java]\n", "[java]\nmode = \"jvm\"\n"));
    second.done(&project, &["build", "--release"]);
    assert_eq!(printed(&project.join("target/release/draw")), EXPECTED);
    let repo = repository(&home, &dir);
    let a = maven(&first, &dir.join("a"), &repo);
    let b = maven(&second, &dir.join("b"), &repo);
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.trim(), y.trim());
    }
}
