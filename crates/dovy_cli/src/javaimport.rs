// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import java "org.apache.pdfbox.pdmodel"` (chapter 15.5). One program in
//! Java, which both compilers hold (`JavaBind.java`), does what needs Java:
//! it finds `[java-dependencies]` in Maven's repositories, reads the
//! classes and writes their bindings, packages over `javabridge`, and it
//! makes what the program runs with, beside its executable: a JVM's
//! configuration, a runtime of its own, or a library of Native Image. A
//! JDK runs it, which `dovy` fetches once. compiler/src/driver/
//! javaimport.dovy does the same for the compiler written in Dovy.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

const PROGRAM: &str = include_str!("../../../compiler/src/driver/JavaBind.java");

/// The JDKs `dovy` fetches, whose archives have these checksums: GraalVM's
/// community edition, which has Native Image, and Temurin for a program
/// that keeps a JVM.
const GRAAL: &str = "https://github.com/graalvm/graalvm-ce-builds/releases/download";
const GRAAL_ARCHIVES: &[(&str, &str, &str)] = &[
    (
        "linux-x64",
        "jdk-25.0.2/graalvm-community-jdk-25.0.2_linux-x64_bin.tar.gz",
        "e0be791c8fda4d03b6b0a0cb824fef3149736170057b3a515252b44419606af0",
    ),
    (
        "linux-arm64",
        "jdk-25.0.2/graalvm-community-jdk-25.0.2_linux-aarch64_bin.tar.gz",
        "b4580d9f223d0a4b3a1757e58b18ff4c1db950e67e105fc5cb741457d2384a71",
    ),
    (
        "macos-arm64",
        "jdk-25.0.2/graalvm-community-jdk-25.0.2_macos-aarch64_bin.tar.gz",
        "50201fb8e8e653e7a253d955877a6b6ad634b42e60c84f45df7e1bb51361635f",
    ),
    (
        "macos-x64",
        "jdk-25.0.1/graalvm-community-jdk-25.0.1_macos-x64_bin.tar.gz",
        "a3d895b4cd1c783badbd277ec70409806bd4102fca0d2a60dbaeb0bab41aec30",
    ),
    (
        "windows-x64",
        "jdk-25.0.2/graalvm-community-jdk-25.0.2_windows-x64_bin.zip",
        "72edc27ce2dd3c156332144a339c97995745cae291205ed2f9b5cc26aa9cb422",
    ),
];
const TEMURIN: &str = "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2";
const TEMURIN_ARCHIVES: &[(&str, &str, &str)] = &[
    (
        "linux-x64",
        "OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz",
        "760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0",
    ),
    (
        "linux-arm64",
        "OpenJDK25U-jdk_aarch64_linux_hotspot_25.0.5.1_2.tar.gz",
        "c37879e0d08eeb1baa69fcbb7758cd455b7b1c0ceab1e2a136ccb1713c530984",
    ),
    (
        "macos-arm64",
        "OpenJDK25U-jdk_aarch64_mac_hotspot_25.0.5.1_2.tar.gz",
        "248353ea41be39d5d2c1c67c7ce0ae4d1668966aacd0c5308464bc1be42f677b",
    ),
    (
        "macos-x64",
        "OpenJDK25U-jdk_x64_mac_hotspot_25.0.5.1_2.tar.gz",
        "b4b96fb7b9babd1b4faab1238e1835d0d7dd77b0690d220643c749a9ac00db36",
    ),
    (
        "windows-x64",
        "OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip",
        "849d380ab0a64d9098e7d3a2de28beb73841c3b255c8284f019ccd8748c5eb5b",
    ),
];

/// The oldest Java that can run the program: the class file API is final
/// since 24.
const OLDEST: u32 = 24;

/// The kind of Maven's packages in `dovy.lock`.
const KIND: &str = "maven";

/// `[java]` of a manifest.
#[derive(Clone, Default)]
struct Config {
    jdk: String,
    jvm: bool,
    options: Vec<String>,
    native: Vec<String>,
    repositories: Vec<String>,
}

/// What a build of a program with Java libraries keeps for its link.
#[derive(Clone, Default)]
pub struct Java {
    /// Where the bindings are; empty without `import java`.
    dir: PathBuf,
    config: Config,
    /// `java-config` beside the manifest.
    reflected: PathBuf,
    /// The packages of Maven: `group:artifact`, version, checksum, license.
    pub packages: Vec<(String, String, String, String)>,
}

fn read(dir: &Path) -> Result<toml::Table, String> {
    let path = dir.join("dovy.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(toml::Table::new()) };
    text.parse().map_err(|e| format!("{}: {e}", path.display()))
}

fn config(dir: &Path) -> Result<Config, String> {
    let doc = read(dir)?;
    let path = dir.join("dovy.toml");
    let mut out = Config { jdk: "25".into(), ..Default::default() };
    let Some(java) = doc.get("java") else { return Ok(out) };
    let java =
        java.as_table().ok_or_else(|| format!("{}: [java] must be a table, like `jdk = \"25\"`", path.display()))?;
    for (key, v) in java {
        let list = || -> Result<Vec<String>, String> {
            let bad = || format!("{}: [java] {key} must be a list of strings", path.display());
            v.as_array().ok_or_else(bad)?.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(bad)).collect()
        };
        match (key.as_str(), v.as_str()) {
            ("jdk", Some(s)) => out.jdk = s.into(),
            ("mode", Some("native")) => out.jvm = false,
            ("mode", Some("jvm")) => out.jvm = true,
            ("mode", _) => {
                return Err(format!("{}: [java] mode is \"native\", the default, or \"jvm\"", path.display()));
            }
            ("options", _) => out.options = list()?,
            ("native-options", _) => out.native = list()?,
            ("repositories", _) => out.repositories = list()?,
            _ => {
                return Err(format!(
                    "{}: [java] takes `jdk`, `mode`, `options`, `native-options` and `repositories`, not `{key}`",
                    path.display()
                ));
            }
        }
    }
    Ok(out)
}

/// The lines of a request for `[java-dependencies]` of the project at `dir`.
fn dependencies(dir: &Path) -> Result<Vec<String>, String> {
    let doc = read(dir)?;
    let path = dir.join("dovy.toml");
    let Some(deps) = doc.get("java-dependencies") else { return Ok(Vec::new()) };
    let deps = deps.as_table().ok_or_else(|| {
        format!(
            "{}: [java-dependencies] must be a table, like `pdfbox = \"org.apache.pdfbox:pdfbox:3.0.3\"`",
            path.display()
        )
    })?;
    let mut out = Vec::new();
    for (key, v) in deps {
        match (v.as_str(), v.get("path").and_then(|p| p.as_str())) {
            (Some(s), _) => out.push(format!("dep\t{key}\t{s}")),
            (None, Some(p)) => {
                let jar = crate::project::absolute(&dir.join(p));
                out.push(format!("jar\t{}\t{}", jar.display(), state(&jar)));
            }
            _ => {
                return Err(format!(
                    "{}: Java dependency `{key}` must be \"group:artifact:version\", or a table with the `path` of a jar",
                    path.display()
                ));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What changes when a jar, or a folder of classes, does.
fn state(path: &Path) -> String {
    let Ok(m) = std::fs::metadata(path) else { return "none".into() };
    if m.is_dir() {
        let mut all: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        let all: String = all.iter().map(|p| state(p) + " ").collect();
        return hash(&all);
    }
    let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{} {}", m.len(), time.map_or(0, |d| d.as_nanos()))
}

fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn offline() -> bool {
    crate::OFFLINE.get().copied().unwrap_or(false)
}

/// The JDK that `[java] jdk` names: `DOVY_JAVA_HOME`, the machine's own for
/// `"system"`, a folder, or the one that `dovy` fetches.
fn home(config: &Config) -> Result<PathBuf, String> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let named = std::env::var_os("DOVY_JAVA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = match (named, config.jdk.as_str()) {
        (Some(p), _) => p,
        (None, "system") => {
            let own = std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
            let found = || {
                let path = std::env::var_os("PATH")?;
                let java = std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file())?;
                Some(std::fs::canonicalize(java).ok()?.parent()?.parent()?.to_path_buf())
            };
            own.or_else(found).ok_or(
                "no JDK was found: set JAVA_HOME, or let dovy fetch one with `jdk = \"25\"` in [java] of dovy.toml",
            )?
        }
        (None, "25") => fetched(config)?,
        (None, p) if p.contains(['/', '\\']) => PathBuf::from(p),
        (None, other) => {
            return Err(format!(
                "[java] jdk = \"{other}\": dovy fetches \"25\"; \"system\" is the machine's own, and a path names another"
            ));
        }
    };
    let home = if home.join("Contents/Home").is_dir() { home.join("Contents/Home") } else { home };
    if !home.join("bin").join(exe).is_file() {
        return Err(format!("there is no JDK at {}", home.display()));
    }
    let release = std::fs::read_to_string(home.join("release")).unwrap_or_default();
    let version = release.lines().find_map(|l| l.strip_prefix("JAVA_VERSION=")).unwrap_or("").trim_matches('"');
    let major: u32 = version.split(['.', '-', '+']).next().and_then(|v| v.parse().ok()).unwrap_or(OLDEST);
    if major < OLDEST {
        return Err(format!(
            "`import java` needs Java {OLDEST} or newer, and {} is Java {version}; `jdk = \"25\"` in [java] has dovy fetch one",
            home.display()
        ));
    }
    Ok(home)
}

fn fetched(config: &Config) -> Result<PathBuf, String> {
    let host = crate::targets::host_name();
    let (base, archives) = if config.jvm { (TEMURIN, TEMURIN_ARCHIVES) } else { (GRAAL, GRAAL_ARCHIVES) };
    let Some((_, name, sha)) = archives.iter().find(|(t, _, _)| *t == host) else {
        return Err(format!(
            "dovy has no JDK to fetch for {host}: install one, and write `jdk = \"system\"` in [java] of dovy.toml"
        ));
    };
    let _cache = crate::cachelock::hold();
    let cache = dovy_pkg::resolve::dovy_home().join("cache");
    let file = name.rsplit('/').next().unwrap_or(name);
    let dir = cache.join("tools").join(file.trim_end_matches(".tar.gz").trim_end_matches(".zip"));
    // The archive holds one folder, whose name is the JDK's.
    let inside = |dir: &Path| {
        let mut all: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        all.sort();
        if dir.join("bin").is_dir() || dir.join("Contents").is_dir() {
            return Some(dir.to_path_buf());
        }
        all.into_iter().next()
    };
    if let Some(home) = inside(&dir) {
        return Ok(home);
    }
    if offline() {
        return Err("the JDK is not in the cache, and --offline keeps the network out".into());
    }
    eprintln!("Fetching a JDK for the program's Java libraries, once: {file}");
    let url = format!("{base}/{name}");
    let (bytes, sum) = dovy_pkg::archive::fetch(&url, &cache, false)?;
    if sum != format!("sha256:{sha}") {
        dovy_pkg::archive::forget(&url, &cache);
        return Err(format!("{url} has the checksum {sum}, but dovy expects sha256:{sha}"));
    }
    if cfg!(windows) {
        crate::python::unzip(&url, &bytes, &dir)?;
    } else {
        dovy_pkg::archive::unpack(&url, &bytes, &dir)?;
    }
    dovy_pkg::archive::forget(&url, &cache);
    inside(&dir).ok_or_else(|| format!("{url} holds no JDK"))
}

/// Run the program with a request, and give its answer.
fn ask(home: &Path, dir: &Path, lines: &[String]) -> Result<String, String> {
    let bin = |name: &str| home.join("bin").join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let run = |cmd: &mut Command, what: &str| -> Result<String, String> {
        let out = cmd.output().map_err(|e| format!("{}: {e}", home.display()))?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        // A JVM says there which options the environment gave it.
        let said = String::from_utf8_lossy(&out.stderr);
        let said: Vec<&str> = said.lines().filter(|l| !l.starts_with("Picked up ")).collect();
        Err(format!("{what}{}", said.join("\n")))
    };
    let tools = dovy_pkg::resolve::dovy_home().join("tools");
    let classes = tools.join(format!("javabind-{}", hash(&format!("{PROGRAM}{}", home.display()))));
    if !classes.is_dir() {
        let work = tools.join(format!("javabind-{}.tmp", std::process::id()));
        std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display()))?;
        let source = work.join("JavaBind.java");
        std::fs::write(&source, PROGRAM).map_err(|e| format!("cannot write {}: {e}", source.display()))?;
        run(
            Command::new(bin("javac"))
                .args(["-proc:none", "-nowarn", "-encoding", "UTF-8", "-d"])
                .arg(&work)
                .arg(&source),
            "cannot compile what reads Java's classes:\n",
        )?;
        if std::fs::rename(&work, &classes).is_err() {
            let _ = std::fs::remove_dir_all(&work);
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let request = dir.join("request");
    std::fs::write(&request, text(lines)).map_err(|e| format!("cannot write {}: {e}", request.display()))?;
    run(
        Command::new(bin("java"))
            .args(["-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xshare:auto", "-cp"])
            .arg(&classes)
            .arg("JavaBind")
            .arg(&request),
        "",
    )
}

fn text(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// The lines of a request that say where packages come from and are kept.
fn sources(config: &Config) -> Vec<String> {
    let mut out = vec![format!("cache\t{}", dovy_pkg::resolve::dovy_home().join("cache").join("maven").display())];
    out.extend(config.repositories.iter().map(|r| format!("repo\t{r}")));
    if offline() {
        out.push("offline\tyes".into());
    }
    out
}

/// The lines of `answer` that start with `word`, without it.
fn said<'a>(answer: &'a str, word: &'a str) -> impl Iterator<Item = Vec<&'a str>> {
    answer.lines().map(|l| l.split('\t').collect::<Vec<_>>()).filter(move |w| w[0] == word).map(|w| w[1..].to_vec())
}

fn locked(root: &Path, update: Option<&[String]>) -> Result<Vec<String>, String> {
    let old = crate::lockfile::read(root).unwrap_or_default();
    Ok(dovy_pkg::lock::parse_foreign(&old)?
        .into_iter()
        .filter(|f| f.kind == KIND && update.is_none_or(|names| !names.is_empty() && !named(names, &f.name)))
        .map(|f| format!("lock\t{}\t{}\t{}", f.name, f.version.unwrap_or_default(), f.sha256.unwrap_or_default()))
        .collect())
}

/// Whether `dovy update` names the package, by `group:artifact` or by the
/// artifact alone.
fn named(names: &[String], package: &str) -> bool {
    names.iter().any(|n| n == package || package.rsplit(':').next() == Some(n))
}

/// Keep in `dovy.lock` what the answer says of each package.
fn lock(root: &Path, answer: &str) -> Result<(), String> {
    let old = crate::lockfile::read(root).unwrap_or_else(|| dovy_pkg::lock::HEADER.to_string());
    let mut foreign: Vec<_> = dovy_pkg::lock::parse_foreign(&old)?.into_iter().filter(|f| f.kind != KIND).collect();
    let mut own: Vec<_> = said(answer, "lock")
        .map(|w| dovy_pkg::lock::Foreign {
            kind: KIND.into(),
            name: w[0].into(),
            source: "maven".into(),
            version: Some(w[1].into()),
            sha256: Some(w[2].into()),
            ..Default::default()
        })
        .collect();
    own.sort_by(|a, b| a.name.cmp(&b.name));
    foreign.extend(own);
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        crate::lockfile::write(root, &new)?;
    }
    Ok(())
}

/// Bind every Java package that the unit's files import.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // (scope, package, file that imports it first).
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("java") || f.generated {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl).filter(|imp| imp.lang == "java") else { continue };
            let scope = unit.file_scope.get(i).copied();
            if !wanted.iter().any(|(s, t, _)| *s == scope && *t == imp.target) {
                wanted.push((scope, imp.target, i));
            }
        }
    }
    let Some(&(_, _, first)) = wanted.first() else { return Ok(()) };
    let shown = unit.files[first].display.clone();
    let wrap = |e: String| format!("{shown}: `import java`: {e}");
    if unit.library {
        return Err(wrap(
            "a library for other languages does not carry Java libraries; import them in a program".into(),
        ));
    }
    let triple = crate::targets::current();
    if crate::targets::small(triple) {
        return Err(wrap(format!("Java libraries do not run on `{triple}`")));
    }
    if crate::targets::cross() {
        return Err(wrap(format!(
            "a program with Java libraries is built on the machine it is for: this one is not `{triple}`"
        )));
    }
    let project = |i: usize| {
        let file = std::path::absolute(&unit.files[i].path).unwrap_or_else(|_| unit.files[i].path.clone());
        let own = file.parent().map(Path::to_path_buf).unwrap_or_default();
        own.ancestors().find(|d| d.join("dovy.toml").is_file()).map(Path::to_path_buf).unwrap_or(own)
    };
    let root = unit.root.clone().unwrap_or_else(|| project(first));
    let config = config(&root).map_err(wrap)?;
    let mut lines = vec!["do\tbind".to_string()];
    lines.extend(sources(&config));
    let mut from = vec![root.clone()];
    from.extend(wanted.iter().map(|w| project(w.2)));
    for (n, dir) in from.iter().enumerate() {
        if !from[..n].contains(dir) {
            lines.extend(dependencies(dir).map_err(wrap)?);
        }
    }
    if unit.root.is_some() {
        lines.extend(locked(&root, None).map_err(wrap)?);
    }
    let name = |scope: Option<usize>, target: &str| {
        let package =
            ForeignImport { lang: "java".into(), target: target.into(), alias: None, target_range: Default::default() }
                .package();
        match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        }
    };
    lines.extend(wanted.iter().map(|(s, t, _)| format!("import\t{t}\t{}", name(*s, t))));
    let mut dir = std::path::absolute(unit.out_dir.join("java")).map_err(|e| e.to_string())?;
    let mut texts = String::new();
    if dovy_hir::facts::release() {
        // Only the members whose names are in the program.
        dir.push("release");
        for f in unit.files.iter().filter(|f| !f.generated && !f.display.starts_with('<')) {
            let path = std::path::absolute(&f.path).map_err(|e| e.to_string())?;
            lines.push(format!("uses\t{}", path.display()));
            texts.push_str(&f.text);
        }
    }
    lines.push(format!("out\t{}", dir.display()));
    // Nothing runs again while what was asked is the same.
    let stamp = format!("{}{}\n{}\n", text(&lines), hash(PROGRAM), hash(&texts));
    let (asked, kept) = (dir.join("asked"), dir.join("answer"));
    let same = std::fs::read_to_string(&asked).is_ok_and(|t| t == stamp)
        && std::fs::read_to_string(dir.join("classpath")).is_ok_and(|t| t.lines().all(|jar| Path::new(jar).exists()));
    let answer = match std::fs::read_to_string(&kept).ok().filter(|_| same) {
        Some(a) => a,
        None => {
            let _ = std::fs::remove_file(&asked);
            let a = home(&config).and_then(|h| ask(&h, &dir, &lines)).map_err(wrap)?;
            std::fs::write(&kept, &a)
                .and_then(|()| std::fs::write(&asked, &stamp))
                .map_err(|e| format!("cannot write {}: {e}", kept.display()))?;
            a
        }
    };
    if unit.root.is_some() {
        lock(&root, &answer).map_err(wrap)?;
    }
    let packages = said(&answer, "lock").map(|w| (w[0].into(), w[1].into(), w[2].into(), w[3].into())).collect();
    for (scope, target, _) in &wanted {
        let package = name(*scope, target);
        let path = dir.join(format!("{package}.dovy"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        unit.files.push(File {
            display: format!("<java \"{target}\">"),
            path,
            text,
            package,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(*s);
        }
    }
    unit.java = Java { dir, config, reflected: root.join("java-config"), packages };
    Ok(())
}

/// Make what the program at `exe` runs its Java libraries with, beside it.
pub fn build(unit: &Unit, exe: &Path, release: bool) -> Result<(), String> {
    let java = &unit.java;
    if java.dir.as_os_str().is_empty() {
        return Ok(());
    }
    let exe = std::path::absolute(exe).map_err(|e| e.to_string())?;
    let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("program");
    let to = exe.with_file_name("lib").join("java").join(name.trim_end_matches(".exe"));
    let kind = if !release {
        "dev"
    } else if java.config.jvm {
        "jvm"
    } else {
        "native"
    };
    let mut lines = vec!["do\tbuild".to_string(), format!("kind\t{kind}"), format!("out\t{}", java.dir.display())];
    lines.push(format!("to\t{}", to.display()));
    if java.reflected.is_dir() {
        lines.push(format!("config\t{}", java.reflected.display()));
    }
    lines.extend(java.config.options.iter().map(|o| format!("option\t{o}")));
    if kind == "native" {
        lines.extend(java.config.native.iter().map(|o| format!("native\t{o}")));
    }
    ask(&home(&java.config)?, &java.dir.join("build"), &lines).map(|_| ())
}

/// `[java-dependencies]` resolved and locked outside a build; `update`
/// names packages to resolve again, all when it is empty. What the answer
/// says of the packages.
pub fn install(root: &Path, update: Option<&[String]>) -> Result<String, String> {
    let deps = dependencies(root)?;
    let old = locked(root, None)?;
    if deps.is_empty() && old.is_empty() {
        return Ok(String::new());
    }
    let mut answer = String::new();
    if !deps.is_empty() {
        let config = config(root)?;
        let mut lines = vec!["do\tresolve".to_string()];
        lines.extend(sources(&config));
        lines.extend(deps);
        lines.extend(locked(root, update)?);
        let dir = root.join("target").join("java");
        answer = ask(&home(&config)?, &dir, &lines)?;
    }
    lock(root, &answer)?;
    Ok(answer)
}

/// `dovy add --java org.apache.pdfbox:pdfbox[:3.0.3]`, or `--java --path
/// libs/geo.jar`: what to write into `[java-dependencies]`, its key and its
/// value.
pub fn entry(root: &Path, name: Option<&str>, path: Option<&str>) -> Result<(String, toml_edit::Item), String> {
    if let Some(p) = path {
        if !root.join(p).exists() {
            return Err(format!("there is no {p}"));
        }
        let stem = Path::new(p).file_stem().and_then(|s| s.to_str()).unwrap_or(p);
        let mut t = toml_edit::InlineTable::new();
        t.insert("path", p.into());
        return Ok((name.unwrap_or(stem).to_string(), toml_edit::value(t)));
    }
    let name = name.unwrap_or_default();
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 2 || parts.len() > 4 || parts.iter().any(|p| p.is_empty()) {
        return Err("name a package of Maven's, such as `dovy add --java org.apache.pdfbox:pdfbox`".into());
    }
    let mut whole = name.to_string();
    if parts.len() == 2 {
        let config = config(root)?;
        let mut lines = vec!["do\tfind".to_string(), format!("name\t{name}")];
        lines.extend(sources(&config));
        let dir = root.join("target").join("java");
        let answer = ask(&home(&config)?, &dir, &lines)?;
        let version = said(&answer, "version").next().ok_or("no version was found")?;
        whole = format!("{name}:{}", version[0]);
    }
    Ok((parts[1].to_string(), toml_edit::value(whole)))
}

/// The Java packages that the answer to a request says to import.
pub fn main_packages(answer: &str, key: &str) -> Vec<String> {
    said(answer, "package").filter(|w| w[0].contains(key)).map(|w| w[1].to_string()).collect()
}
