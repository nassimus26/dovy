// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy.toml` (chapter 12.3): the package and its dependencies.

use std::path::{Path, PathBuf};

use crate::version::{Req, Version};

#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: Option<Version>,
    pub dependencies: Vec<Dep>,
    pub dev_dependencies: Vec<Dep>,
    /// `[patch]`: a package, by its identity, replaced everywhere.
    pub patches: Vec<(String, Source)>,
    /// `[c-dependencies]` (chapter 12.11).
    pub c_dependencies: Vec<CDep>,
    /// `[python]` (chapter 12.11): the interpreter.
    pub python: PythonConfig,
    /// `[python-dependencies]` (chapter 12.11): packages from PyPI.
    pub python_dependencies: Vec<PyDep>,
    /// `[lib] type` (chapter 12.5): `"c"` builds a C library.
    pub lib_type: Option<String>,
    /// `[lib.java]` (chapter 15.5): the Maven coordinates of a Java
    /// library, `[lib] type = "java"`.
    pub lib_java: Option<JavaConfig>,
    /// `[package] dovy = "0.1"`: the versions of the toolchain the project
    /// builds with (chapter 12.3), a requirement as for a dependency; the
    /// editors download a release that satisfies it (chapter 18.5).
    pub dovy: Option<Req>,
    /// `[package] migrated = true`: code `dovy migrate` produced, where
    /// `dyn` is expected and not warned about (chapter 2.15).
    pub migrated: bool,
    /// `[package] license`: an SPDX expression, listed in the bill of
    /// materials (chapter 18.12).
    pub license: Option<String>,
    /// `[profile.dev] deps = "release"` (chapter 21.8): dev builds compile
    /// dependencies and the standard library with the release backend.
    pub release_deps: bool,
    /// `[profile.release] size-budget = "600 KB"` (chapter 23.7): a
    /// release build larger than this many bytes fails.
    pub size_budget: Option<u64>,
    /// `[inject] profile` (chapter 24.4): the dependency-injection
    /// profile builds use when `--profile` names none.
    pub inject_profile: Option<String>,
    /// `[features]` (chapter 12.7): each feature with the features it
    /// enables, `default` among them.
    pub features: Vec<(String, Vec<String>)>,
    /// `[experimental] features = [...]` (chapter 26.5): the experimental
    /// features the package may use.
    pub experimental: Vec<String>,
    /// `[modules]` (chapter 12.3): each module, a package of the project
    /// with its sub-packages, and the packages of the project it may
    /// import.
    pub modules: Vec<(String, Vec<String>)>,
    /// `[lints] unproved-condition` (chapter 32.8): what is made of a
    /// condition that is checked at run time, `allow` when it is not given.
    pub unproved: Lint,
    /// `[test.recursive-comparison]` (chapter 19.3): what every
    /// `usingRecursiveComparison()` of the project's tests starts with, as
    /// the arguments of the prelude's `__comparedAs`; empty without one.
    pub compared: String,
    /// `[test] timeout`, the limit of a test with no `@Timeout`, and
    /// `grace`, what one past its limit has to stop in, in nanoseconds
    /// (19.12).
    pub test_timeout: i64,
    pub test_grace: i64,
    /// `[bench] regress`, in percent, and `forks` (19.14).
    pub bench_regress: String,
    pub bench_forks: u32,
    /// `[package] prefer-native = false` (15.10): Python packages are used
    /// even where a library of Dovy's own replaces them.
    pub prefer_native: bool,
    /// `[provides]` (15.10): the Python packages it replaces.
    pub provides: Vec<Provided>,
    /// `[build] embed-sbom = true` (chapter 18.12): the bill of materials
    /// is stored inside the executable as well.
    pub embed_sbom: bool,
    /// `[gpu]` (chapter 27.7): kernels in a vendor's own language.
    pub gpu: GpuConfig,
    /// `[package] description`, `repository` and `keywords`: what `dovy
    /// publish` writes into the registry index.
    pub description: Option<String>,
    pub repository: Option<String>,
    pub keywords: Vec<String>,
    /// `[registries]`: registries other than the default, by name, with
    /// the repository of each one's index.
    pub registries: Vec<(String, String)>,
    /// `[target.NAME] runner` (chapter 19.12): the program that runs the
    /// tests built for another target, with its arguments, by target.
    pub runners: Vec<(String, Vec<String>)>,
    /// `[target.NAME]` of a microcontroller (chapter 23.8): the chip and
    /// its stacks, by target.
    pub boards: Vec<(String, Board)>,
    /// `[profile] runtime` (chapter 23.8): what the program runs on, one
    /// of [`RUNTIMES`]; not given, the target says.
    pub runtime: Option<String>,
    /// `[profile] flight-recorder` (chapter 20.9), as every object of the
    /// program carries it: bit 0 when it is off, then in 7 bits the looks a
    /// second, then in 3 bits the size, 1 for 1 MB, 2 for 2 MB, 3 for 4 MB
    /// up to 7 for 64 MB; 0 for what is not given. Then
    /// [`MONITOR_OFF`], for `[profile] monitor = false`.
    pub recorder: u32,
    /// `[package] runtime = ["embedded", "hosted"]` (chapter 23.8): what
    /// the package can run on; not given, it says nothing.
    pub runtimes: Option<Vec<String>>,
    /// `[tasks]` (chapter 18.1): `dovy` commands by name, each the words
    /// after `dovy`.
    pub tasks: Vec<(String, Vec<String>)>,
}

/// What the compiler makes of what a lint finds (`[lints]`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lint {
    /// Nothing.
    #[default]
    Allow,
    /// A warning.
    Warn,
    /// An error.
    Deny,
}

/// `[python]`: which interpreter, and whether packages may be built from
/// source distributions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PythonConfig {
    /// `"3.13"`, or `None` for `"system"`, the installed one.
    pub version: Option<String>,
    pub allow_source: bool,
    /// `installer = "pip"`: the interpreter's own pip instead of uv.
    pub pip: bool,
}

/// `[lib.java]`: the Maven group and artifact of a Java library, which
/// name its jar and the Java package of its classes, and the Java release
/// its classes are compiled for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaConfig {
    pub group: Option<String>,
    pub artifact: Option<String>,
    pub release: u32,
    /// `repository`: where `dovy publish --maven` deploys, a URL or a
    /// directory; the local Maven repository when not given.
    pub repository: Option<String>,
    /// `targets`: the targets whose native libraries the jar carries, by
    /// Dovy's names (`linux-arm64`); the machine's own when empty.
    pub targets: Vec<String>,
}

/// A Python package: `numpy = ">=2.0"`, or
/// `torch = { version = ">=2.5", index = "https://..." }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyDep {
    pub name: String,
    /// The requirement as Python's packaging standards write it
    /// (`>=2.0`, `~=1.26`); a bare version `"1.26"` is `~=1.26`, and an
    /// empty one any version.
    pub version: String,
    /// An index other than PyPI.
    pub index: Option<String>,
    /// `targets = ["linux-x64", ...]`: the only targets it is locked and
    /// installed for (12.11); empty for every target.
    pub targets: Vec<String>,
    /// `native` (15.10): `"only"`, `"false"`, or the Dovy library that
    /// serves it.
    pub native: Option<String>,
    /// `typed = true` (15.3): `import py` binds Dovy's own typed package
    /// for it, `python.numpy`.
    pub typed: bool,
    /// `extras = ["sql"]`: the package's optional parts.
    pub extras: Vec<String>,
    /// `git = "github.com/owner/repo"`, with one of `tag`, `branch` and
    /// `rev`: the repository its wheel is built from.
    pub git: Option<(String, Select)>,
    /// The wheel built from `git`, as a `file://` URL, once it is.
    pub wheel: Option<String>,
}

/// A Python package the package replaces, from `[provides]` (15.10).
#[derive(Clone, Debug, PartialEq)]
pub struct Provided {
    /// The package's name on PyPI, normalized.
    pub package: String,
    /// The versions whose names it covers, empty when it does not say.
    pub versions: String,
    /// The module it is imported as.
    pub module: String,
    /// The package of its own that has the module's names, as `compat.x`;
    /// empty for its root package.
    pub facade: String,
}

/// `[provides] python`: a table, or a list of them.
fn parse_provides(value: Option<&toml::Value>) -> Result<Vec<Provided>, String> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let ctx = "[provides]";
    let shape = || {
        format!(
            "{ctx} says which Python packages it replaces, like `python = {{ package = \"python-slugify\", module = \"slugify\", facade = \"compat\" }}`"
        )
    };
    let t = value.as_table().ok_or_else(shape)?;
    if let Some(k) = t.keys().find(|k| *k != "python") {
        return Err(format!("{ctx}: unknown key `{k}`; it takes `python`"));
    }
    let entries: Vec<&toml::Value> = match t.get("python") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a.iter().collect(),
        Some(one) => vec![one],
    };
    let mut out: Vec<Provided> = Vec::new();
    for e in entries {
        let e = e.as_table().ok_or_else(shape)?;
        if let Some(k) = e.keys().find(|k| !["package", "versions", "module", "facade"].contains(&k.as_str())) {
            return Err(format!(
                "{ctx} python: unknown key `{k}`; it takes `package`, `versions`, `module` and `facade`"
            ));
        }
        let package = py_name(str_field(e, "package", "[provides] python")?.ok_or_else(shape)?);
        let module = str_field(e, "module", "[provides] python")?.unwrap_or(&package.replace('-', "_")).to_string();
        let facade = str_field(e, "facade", "[provides] python")?.unwrap_or("").to_string();
        let named =
            |s: &str| s.split('.').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        if !named(&module) || !(facade.is_empty() || named(&facade)) {
            return Err(format!("{ctx} python: `module` and `facade` are names with dots, like \"compat.slugify\""));
        }
        if out.iter().any(|o| o.package == package) {
            return Err(format!("{ctx} python: `{package}` is there twice"));
        }
        out.push(Provided {
            package,
            versions: str_field(e, "versions", "[provides] python")?.unwrap_or("").to_string(),
            module,
            facade,
        });
    }
    Ok(out)
}

/// The chip a program for a microcontroller is linked for, and the bytes of
/// the stacks of `main` and of each task, and of the heap (chapter 23.8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Board {
    pub chip: Option<String>,
    pub stack: Option<u32>,
    pub task_stack: Option<u32>,
    pub heap: Option<u32>,
    /// The size of the blocks of each pool, smallest first, and how many.
    pub pools: Vec<(u32, u32)>,
}

/// The most pools a program may have, which `dovy_runtime_web` has room for.
const POOLS: usize = 8;

/// What a program may run on: an operating system, or a microcontroller,
/// with a heap and tasks or without.
pub const RUNTIMES: [&str; 3] = ["hosted", "embedded", "freestanding"];

fn runtime_named(ctx: &str, v: &toml::Value) -> Result<String, String> {
    match v.as_str() {
        Some(s) if RUNTIMES.contains(&s) => Ok(s.to_string()),
        _ => Err(format!(
            "{ctx} = {v}: write \"hosted\", for programs on an operating system, \"embedded\", for microcontrollers, or \"freestanding\", for those with no heap and no tasks"
        )),
    }
}

/// In [`Manifest::recorder`], `[profile] monitor = false` (chapter 20.6):
/// the program is built without what answers `dovy monitor` and `dovy
/// profile`, and without the flight recorder.
pub const MONITOR_OFF: u32 = 1 << 11;

/// `[gpu]` (chapter 27.7): the files of CUDA C++ (`.cu`), HIP (`.hip`) and
/// Metal's language (`.metal`) built with the package, the folders their
/// `#include`s are looked for in, and what they are compiled for: the oldest
/// CUDA architecture, and each of AMD's.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GpuConfig {
    pub sources: Vec<String>,
    pub include: Vec<String>,
    pub cuda: String,
    pub rocm: Vec<String>,
}

/// The architectures of `[gpu]` when it names none, those of `@Kernel`.
const GPU_CUDA: &str = "sm_70";
const GPU_ROCM: [&str; 6] = ["gfx906", "gfx908", "gfx90a", "gfx942", "gfx1030", "gfx1100"];

fn gpu_of(table: &toml::Table) -> Result<GpuConfig, String> {
    let Some(t) = table.get("gpu") else { return Ok(GpuConfig::default()) };
    let t = t.as_table().ok_or("[gpu] must be a table")?;
    if let Some(k) = t.keys().find(|k| !["sources", "include", "cuda", "rocm"].contains(&k.as_str())) {
        return Err(format!("[gpu]: unknown key `{k}`; [gpu] takes `sources`, `include`, `cuda` and `rocm`"));
    }
    let list = |key: &str, what: &str| -> Result<Vec<String>, String> {
        let Some(v) = t.get(key) else { return Ok(Vec::new()) };
        let words = v.as_array().and_then(|a| a.iter().map(|w| w.as_str().map(str::to_string)).collect());
        words.ok_or_else(|| format!("[gpu] {key} lists {what}"))
    };
    let inside = |key: &str, path: &str| {
        if path.is_empty()
            || path.starts_with(['/', '\\'])
            || path.contains(':')
            || path.split(['/', '\\']).any(|p| p == "..")
        {
            return Err(format!("[gpu] {key}: `{path}` is not a path inside the package"));
        }
        Ok(())
    };
    let sources = list("sources", "the files of the kernels, like [\"kernels/attention.cu\"]")?;
    let mut seen: Vec<(String, String)> = Vec::new();
    for s in &sources {
        inside("sources", s)?;
        let file = s.rsplit('/').next().unwrap_or(s);
        let (stem, kind) = file.rsplit_once('.').unwrap_or((file, ""));
        if stem.is_empty() || !["cu", "hip", "metal"].contains(&kind) {
            return Err(format!("[gpu] sources: `{s}` is not a .cu, .hip or .metal file"));
        }
        let name = (stem.to_string(), kind.to_string());
        if seen.contains(&name) {
            return Err(format!("[gpu] sources has two files `{file}`, and a program asks for one by its name"));
        }
        seen.push(name);
    }
    let include = list("include", "the folders `#include` looks in, like [\"kernels/include\"]")?;
    for i in &include {
        inside("include", i)?;
    }
    let arch = |key: &str, a: &str, head: &str| {
        let good = a.strip_prefix(head).is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_alphanumeric()));
        if good { Ok(()) } else { Err(format!("[gpu] {key}: `{a}` is not an architecture, like \"{head}90a\"")) }
    };
    let cuda = match t.get("cuda") {
        None => GPU_CUDA.to_string(),
        Some(v) => v.as_str().ok_or("[gpu] cuda is the oldest architecture to run on, like \"sm_90a\"")?.to_string(),
    };
    arch("cuda", &cuda, "sm_")?;
    let mut rocm = list("rocm", "the architectures to build for, like [\"gfx90a\"]")?;
    if rocm.is_empty() {
        rocm = GPU_ROCM.map(String::from).to_vec();
    }
    for a in &rocm {
        arch("rocm", a, "gfx")?;
    }
    Ok(GpuConfig { sources, include, cuda, rocm })
}

/// `[profile] flight-recorder`: `false`, or a table with `rate` and `size`;
/// packed as [`Manifest::recorder`] says.
fn recorder_of(v: &toml::Value) -> Result<u32, String> {
    let t = match v {
        toml::Value::Boolean(on) => return Ok(u32::from(!on)),
        toml::Value::Table(t) => t,
        _ => return Err(format!("[profile] flight-recorder = {v}: write false, or a table with `rate` and `size`")),
    };
    if let Some(k) = t.keys().find(|k| *k != "rate" && *k != "size") {
        return Err(format!(
            "[profile.flight-recorder]: unknown key `{k}`; [profile.flight-recorder] takes `rate` and `size`"
        ));
    }
    let mut packed = 0;
    if let Some(v) = t.get("rate") {
        let rate = v.as_integer().filter(|n| (1..=100).contains(n));
        let rate = rate.ok_or_else(|| {
            format!("[profile.flight-recorder] rate = {v}: write how many times a second it looks at the stacks, from 1 to 100")
        })?;
        packed |= (rate as u32) << 1;
    }
    if let Some(v) = t.get("size") {
        let size = v.as_str().and_then(parse_size).filter(|n| n.is_power_of_two() && (1 << 20..=64 << 20).contains(n));
        let size = size.ok_or_else(|| {
            format!(
                "[profile.flight-recorder] size = {v}: write \"1 MB\", \"2 MB\", \"4 MB\" and so on up to \"64 MB\""
            )
        })?;
        packed |= (size.trailing_zeros() - 19) << 8;
    }
    Ok(packed)
}

/// `stack`, `task-stack` and `heap` of `[target.NAME]`: a multiple of `step`
/// between it and `most`.
fn stack_size(name: &str, key: &str, t: &toml::Table, step: u32, most: u32) -> Result<Option<u32>, String> {
    let Some(v) = t.get(key) else { return Ok(None) };
    let size = v.as_str().and_then(parse_size).and_then(|n| u32::try_from(n).ok());
    match size.filter(|n| (step..=most).contains(n) && n % step == 0) {
        Some(n) => Ok(Some(n)),
        None => Err(format!(
            "[target.{name}] {key} = {v}: write a multiple of {} KB up to {} KB, like \"8 KB\"",
            step >> 10,
            most >> 10
        )),
    }
}

/// `pools` of `[target.NAME]`: how many blocks there are of each size.
fn pools(name: &str, t: &toml::Table) -> Result<Vec<(u32, u32)>, String> {
    let Some(v) = t.get("pools") else { return Ok(Vec::new()) };
    let wrong = || {
        format!(
            "[target.{name}] pools: write how many blocks there are of each size, a multiple of 16 bytes up to 32768, \
             like `pools = {{ 32 = 64, 128 = 8 }}`, {POOLS} sizes at most"
        )
    };
    let mut out = Vec::new();
    for (key, count) in v.as_table().ok_or_else(wrong)? {
        let size = key.parse::<u32>().ok().filter(|n| (16..=32768).contains(n) && n % 16 == 0);
        let size = size.filter(|n| n.to_string() == *key);
        let count = count.as_integer().and_then(|n| u32::try_from(n).ok()).filter(|n| (1..=65535).contains(n));
        out.push(size.zip(count).ok_or_else(wrong)?);
    }
    out.sort_unstable();
    if out.len() > POOLS {
        return Err(wrong());
    }
    Ok(out)
}

/// 60 seconds, and 10 to stop in.
pub const TEST_TIMEOUT: i64 = 60_000_000_000;
pub const TEST_GRACE: i64 = 10_000_000_000;

/// `[test] timeout` or `grace`, in nanoseconds.
fn test_time(table: &toml::Table, key: &str, otherwise: i64) -> Result<i64, String> {
    let Some(v) = table.get("test").and_then(|t| t.get(key)) else { return Ok(otherwise) };
    let nanos = v.as_str().and_then(|x| {
        let unit = x.trim_start_matches(|c: char| c.is_ascii_digit());
        let scale: i64 = match unit {
            "ns" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            "s" => 1_000_000_000,
            "min" => 60_000_000_000,
            "h" => 3_600_000_000_000,
            _ => return None,
        };
        x[..x.len() - unit.len()].parse::<i64>().ok()?.checked_mul(scale)
    });
    nanos.filter(|n| *n > 0).ok_or_else(|| format!("[test] {key} is a duration, like \"30s\""))
}

/// `[bench]`: by how many percent `--check` lets a median rise, and how many
/// processes each benchmark runs in, 0 for one process that runs them all.
fn bench_of(table: &toml::Table) -> Result<(String, u32), String> {
    let (mut regress, mut forks) = ("5".to_string(), 0);
    let Some(bench) = table.get("bench") else { return Ok((regress, forks)) };
    for (k, v) in bench.as_table().ok_or("[bench] must be a table, like `regress = \"5%\"`")? {
        match k.as_str() {
            "regress" => {
                let given = v.as_str().filter(|x| {
                    let p = x.strip_suffix('%').unwrap_or(x);
                    p.starts_with(|c: char| c.is_ascii_digit()) && p.parse::<f64>().is_ok_and(f64::is_finite)
                });
                regress = given.ok_or("[bench] regress is a percentage, like \"5%\"")?.to_string();
            }
            "forks" => {
                let given = v.as_integer().filter(|n| (1..=1000).contains(n));
                forks = given.ok_or("[bench] forks is a number of processes from 1 to 1000")? as u32;
            }
            _ => return Err(format!("[bench]: unknown key `{k}`; [bench] takes `forks` and `regress`")),
        }
    }
    Ok((regress, forks))
}

/// `[test.recursive-comparison]` as the arguments of `__comparedAs`.
fn compared(test: &toml::Value) -> Result<String, String> {
    const AT: &str = "[test.recursive-comparison]";
    let test = test.as_table().ok_or("[test] must be a table")?;
    if let Some(k) = test.keys().find(|k| !["recursive-comparison", "timeout", "grace"].contains(&k.as_str())) {
        return Err(format!("[test]: unknown key `{k}`; [test] takes `recursive-comparison`, `timeout` and `grace`"));
    }
    let Some(t) = test.get("recursive-comparison") else { return Ok(String::new()) };
    let t = t.as_table().ok_or_else(|| format!("{AT} must be a table, like `ignore-types = [\"Instant\"]`"))?;
    let mut lists = [const { String::new() }; 3];
    let (mut any_order, mut strict) = (false, false);
    let (mut tolerance, mut time) = ("0.0".to_string(), "null".to_string());
    for (k, v) in t {
        let list = ["ignore-fields", "ignore-types", "ignore-fields-matching"].iter().position(|n| n == k);
        if let Some(i) = list {
            let texts = v.as_array().and_then(|l| l.iter().map(|x| x.as_str()).collect::<Option<Vec<_>>>());
            let texts = texts.ok_or_else(|| format!("{AT} {k} lists strings, like `{k} = []`"))?;
            lists[i] = texts.iter().map(|x| literal(x)).collect::<Vec<_>>().join(", ");
            continue;
        }
        match k.as_str() {
            "ignore-collection-order" | "strict-types" => {
                let on = v.as_bool().ok_or_else(|| format!("{AT} {k} is `true` or `false`"))?;
                if k == "strict-types" { strict = on } else { any_order = on }
            }
            "tolerance" => {
                let x =
                    v.as_float().or_else(|| v.as_integer().map(|n| n as f64)).filter(|x| *x >= 0.0 && x.is_finite());
                tolerance = format!("{:?}", x.ok_or_else(|| format!("{AT} tolerance is a number, like 0.001"))?);
            }
            "time-tolerance" => {
                let text = v.as_str().filter(|x| {
                    let unit = x.trim_start_matches(|c: char| c.is_ascii_digit());
                    unit.len() < x.len() && matches!(unit, "ns" | "us" | "ms" | "s" | "min" | "h")
                });
                time = text.ok_or_else(|| format!("{AT} time-tolerance is a duration, like \"1s\""))?.to_string();
            }
            _ => {
                return Err(format!(
                    "{AT}: unknown key `{k}`; it takes `ignore-fields`, `ignore-types`, `ignore-fields-matching`, \
                     `ignore-collection-order`, `strict-types`, `tolerance` and `time-tolerance`"
                ));
            }
        }
    }
    let [fields, types, matching] = lists;
    Ok(format!("[{fields}], [{types}], [{matching}], {any_order}, {strict}, {tolerance}, {time}"))
}

/// `text` as a string of Dovy source.
fn literal(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('\n', "\\n");
    format!("\"{text}\"")
}

impl Manifest {
    /// What it says of Dovy's own libraries in place of Python packages
    /// (15.10): `<package>=only`, `<package>=false`, and `*=false` for all;
    /// and `<package>=typed` for its typed bindings (15.3).
    pub fn native_choices(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .python_dependencies
            .iter()
            .filter_map(|d| match d.native.as_deref() {
                Some(n @ ("only" | "false")) => Some(format!("{}={n}", py_name(&d.name))),
                _ => None,
            })
            .collect();
        if !self.prefer_native {
            out.push("*=false".into());
        }
        out.extend(self.python_dependencies.iter().filter(|d| d.typed).map(|d| format!("{}=typed", py_name(&d.name))));
        out
    }
}

/// A Python package's name as its index compares names (PEP 503).
pub fn py_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if matches!(c, '-' | '_' | '.') { '-' } else { c.to_ascii_lowercase() };
        if !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out
}

impl PyDep {
    /// `numpy>=2.0`, as pip takes it.
    pub fn requirement(&self) -> String {
        let v = self.version.trim();
        let name = if self.extras.is_empty() {
            self.name.clone()
        } else {
            format!("{}[{}]", self.name, self.extras.join(","))
        };
        if let Some(w) = &self.wheel {
            return format!("{name} @ {w}");
        }
        if let Some((url, select)) = &self.git {
            return match select {
                Select::Newest | Select::Version(_) => format!("{name} @ git+{url}"),
                s => format!("{name} @ git+{url} {s}"),
            };
        }
        if v.is_empty() || v == "*" {
            name
        } else if v.starts_with(|c: char| c.is_ascii_digit()) {
            format!("{name}~={v}")
        } else {
            format!("{name}{v}")
        }
    }
}

/// A C library: `png = { system = "libpng", header = "png.h" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CDep {
    pub key: String,
    pub source: CSource,
    /// The header that `import c` names, when given.
    pub header: Option<String>,
    /// A version requirement: `">=1.6"`, `"1.6"` (at least) or `"=1.6.43"`.
    pub version: Option<String>,
    /// Install commands by package manager: `brew`, `apt`, `dnf`, ...
    pub install: Vec<(String, String)>,
    /// For a library built from source: `cmake`, `meson`, `make` or
    /// `configure`; found from the source's files when not given.
    pub build: Option<String>,
    /// Build options: CMake or Meson `-D` definitions, or `configure`
    /// flags, in order.
    pub options: Vec<(String, String)>,
    /// The libraries to link, by name (`zstd` for `libzstd.a`); every
    /// static library the build installs when not given.
    pub libs: Vec<String>,
    /// For vcpkg: the port's features to build.
    pub features: Vec<String>,
    /// The targets that link it (`windows-x64`, `linux-arm64`...): every
    /// target when empty. A build for another target leaves it out.
    pub targets: Vec<String>,
}

impl CDep {
    /// Whether a build for `target` (a name such as `linux-x64`) links it.
    pub fn for_target(&self, target: &str) -> bool {
        self.targets.is_empty() || self.targets.iter().any(|t| t == target)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CSource {
    /// An installed library, found with pkg-config or by its name.
    System(String),
    /// A Git repository, built by `dovy`: its URL to fetch, its identity
    /// and the commit to build.
    Git { url: String, id: String, select: Select },
    /// A vcpkg port, built in manifest mode inside `dovy`'s cache.
    Vcpkg(String),
    /// A Conan reference, `zstd/1.5.6`.
    Conan(String),
    /// A source archive over HTTPS, with the SHA-256 it must have.
    Archive { url: String, sha256: Option<String> },
}

impl CSource {
    /// How the lock file names the source.
    pub fn kind(&self) -> &'static str {
        match self {
            CSource::System(_) => "system",
            CSource::Git { .. } => "git",
            CSource::Vcpkg(_) => "vcpkg",
            CSource::Conan(_) => "conan",
            CSource::Archive { .. } => "archive",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    /// The key: the name the code imports.
    pub key: String,
    pub source: Source,
    /// The features of the dependency this project asks for (12.7).
    pub features: Vec<String>,
    /// Whether it asks for the dependency's `default` features too:
    /// `default-features = false` leaves them out.
    pub default_features: bool,
    /// `optional = true` (12.7): part of the build only when a feature
    /// of the package that declares it enables it.
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// `{ path = "../utils" }`, relative to the manifest's directory.
    Path(PathBuf),
    Git(Git),
    /// `http = "1.4"`: a package of a registry, which resolution turns into
    /// the Git repository the registry's index names.
    Registry(Registry),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    /// The package's name in the registry.
    pub package: String,
    /// The registry's name; `None` for the default one.
    pub registry: Option<String>,
    /// The repository of the registry's index, when the manifest that
    /// names the registry also declares it in `[registries]`.
    pub index: Option<String>,
    pub req: Req,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    /// The URL fetched from.
    pub url: String,
    /// The package's identity: its normalized URL and directory.
    pub id: String,
    /// The directory of the package's `dovy.toml` in the repository.
    pub dir: String,
    pub select: Select,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Select {
    Version(Req),
    Tag(String),
    Branch(String),
    Rev(String),
    /// None given: the newest version tag.
    Newest,
}

impl std::fmt::Display for Select {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Select::Version(r) => write!(f, "{r}"),
            Select::Tag(t) => write!(f, "tag {t}"),
            Select::Branch(b) => write!(f, "branch {b}"),
            Select::Rev(r) => write!(f, "commit {r}"),
            Select::Newest => write!(f, "the newest version"),
        }
    }
}

/// A repository URL as written, normalized: `github.com/owner/repo` is
/// `https://github.com/owner/repo`, `.git` and a trailing `/` go, an SSH
/// address stays SSH. Plain `http://` and `git://` are refused. Returns
/// the URL to fetch and the identity, which ignores the scheme, and the
/// case of GitHub paths.
pub fn normalize_url(raw: &str) -> Result<(String, String), String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.starts_with("http://") || raw.starts_with("git://") {
        return Err(format!("`{raw}` is not fetched: plain `http://` and `git://` are refused; use `https://` or SSH"));
    }
    let strip = |s: &str| s.strip_suffix(".git").unwrap_or(s).to_string();
    let (url, host_path) = if let Some(rest) = raw.strip_prefix("https://") {
        (format!("https://{}", strip(rest)), strip(rest))
    } else if let Some(rest) = raw.strip_prefix("ssh://") {
        let rest = rest.split_once('@').map_or(rest, |(_, r)| r);
        (raw.to_string(), strip(rest))
    } else if let Some(path) = raw.strip_prefix("file://") {
        (raw.to_string(), format!("file/{}", strip(path).trim_start_matches('/')))
    } else if let Some((user_host, path)) = raw.split_once(':').filter(|(h, _)| h.contains('@')) {
        // `git@github.com:acme/internal.git`
        let host = user_host.split_once('@').map_or(user_host, |(_, h)| h);
        (raw.to_string(), format!("{host}/{}", strip(path)))
    } else if raw.contains('/') && raw.split('/').next().is_some_and(|h| h.contains('.')) {
        (format!("https://{}", strip(raw)), strip(raw))
    } else {
        return Err(format!("`{raw}` is not a repository URL; write it like `github.com/owner/repo`"));
    };
    let (host, path) = host_path.split_once('/').unwrap_or((&host_path, ""));
    let host = host.to_ascii_lowercase();
    let path = if host == "github.com" { path.to_ascii_lowercase() } else { path.to_string() };
    Ok((url, format!("{host}/{path}")))
}

fn is_import_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn str_field<'t>(t: &'t toml::Table, key: &str, ctx: &str) -> Result<Option<&'t str>, String> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("{ctx}: `{key}` must be a string")),
    }
}

/// Whether `name` can name a feature: letters, digits, `_` and `-`,
/// starting with a letter.
pub fn is_feature_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One entry of `[dependencies]`, relative to `base`.
pub fn parse_dep(key: &str, value: &toml::Value, base: &Path) -> Result<Dep, String> {
    let ctx = format!("dependency `{key}`");
    if !is_import_name(key) {
        return Err(format!(
            "{ctx}: the key is the name the code imports, so it is a lowercase identifier (`http`, `my_utils`)"
        ));
    }
    let (features, default_features, optional) = match value {
        toml::Value::Table(t) => {
            let features = match t.get("features") {
                None => Vec::new(),
                Some(toml::Value::Array(a)) => a
                    .iter()
                    .map(|v| match v.as_str() {
                        Some(f) if is_feature_name(f) => Ok(f.to_string()),
                        Some(f) => Err(format!("{ctx}: `{f}` is not the name of a feature")),
                        None => Err(format!("{ctx}: `features` lists names as strings")),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(format!("{ctx}: `features` must be a list like `[\"tls\"]`")),
            };
            let default_features = match t.get("default-features") {
                None => true,
                Some(toml::Value::Boolean(b)) => *b,
                Some(_) => return Err(format!("{ctx}: `default-features` is `true` or `false`")),
            };
            let optional = match t.get("optional") {
                None => false,
                Some(toml::Value::Boolean(b)) => *b,
                Some(_) => return Err(format!("{ctx}: `optional` is `true` or `false`")),
            };
            (features, default_features, optional)
        }
        _ => (Vec::new(), true, false),
    };
    let source = match value {
        toml::Value::String(s) => {
            let (repo, req) = match s.rsplit_once('@') {
                Some((r, v)) if !r.contains(':') || r.contains('/') => (r, Some(v)),
                _ => (s.as_str(), None),
            };
            if !s.contains('/') {
                // A bare version: from the default registry.
                let req = Req::parse(s).map_err(|e| {
                    format!("{ctx}: {e}; write a version requirement such as \"1.4\", or a repository such as \"github.com/owner/{key}@1.4\"")
                })?;
                return Ok(Dep {
                    key: key.to_string(),
                    source: Source::Registry(Registry { package: key.to_string(), registry: None, index: None, req }),
                    features: Vec::new(),
                    default_features: true,
                    optional: false,
                });
            }
            let (url, id) = normalize_url(repo).map_err(|e| format!("{ctx}: {e}"))?;
            let select = match req {
                Some(r) => Select::Version(Req::parse(r).map_err(|e| format!("{ctx}: {e}"))?),
                None => Select::Newest,
            };
            Source::Git(Git { url, id, dir: String::new(), select })
        }
        toml::Value::Table(t) => {
            const KNOWN: [&str; 14] = [
                "git",
                "path",
                "version",
                "tag",
                "branch",
                "rev",
                "dir",
                "features",
                "default-features",
                "optional",
                "link",
                "load",
                "registry",
                "package",
            ];
            if let Some(k) = t.keys().find(|k| !KNOWN.contains(&k.as_str())) {
                return Err(format!("{ctx}: unknown field `{k}`"));
            }
            let registry = str_field(t, "registry", &ctx)?;
            let package = str_field(t, "package", &ctx)?;
            if (registry.is_some() || package.is_some())
                && ["git", "path", "tag", "branch", "rev", "dir"].iter().any(|k| t.contains_key(*k))
            {
                return Err(format!(
                    "{ctx}: a registry dependency takes `version`, and `registry` or `package`, but not `git`, `path`, `tag`, `branch`, `rev` or `dir`"
                ));
            }
            if !t.contains_key("git") && !t.contains_key("path") && t.contains_key("version") {
                let v = str_field(t, "version", &ctx)?.unwrap_or_default();
                let req = Req::parse(v).map_err(|e| format!("{ctx}: {e}"))?;
                let package = package.unwrap_or(key).to_string();
                if !is_import_name(&package) {
                    return Err(format!("{ctx}: `{package}` is not a package name"));
                }
                return Ok(Dep {
                    key: key.to_string(),
                    source: Source::Registry(Registry {
                        package,
                        registry: registry.map(str::to_string),
                        index: None,
                        req,
                    }),
                    features,
                    default_features,
                    optional,
                });
            }
            if registry.is_some() || package.is_some() {
                return Err(format!("{ctx}: a registry dependency needs a `version`"));
            }
            match (str_field(t, "git", &ctx)?, str_field(t, "path", &ctx)?) {
                (Some(_), Some(_)) => return Err(format!("{ctx}: give `git` or `path`, not both")),
                (None, Some(p)) => {
                    if ["version", "tag", "branch", "rev", "dir"].iter().any(|k| t.contains_key(*k)) {
                        return Err(format!("{ctx}: a `path` dependency is used as it is, without a version"));
                    }
                    Source::Path(base.join(p))
                }
                (Some(g), None) => {
                    let (url, id) = normalize_url(g).map_err(|e| format!("{ctx}: {e}"))?;
                    let picks: Vec<&str> =
                        ["version", "tag", "branch", "rev"].into_iter().filter(|k| t.contains_key(*k)).collect();
                    if picks.len() > 1 {
                        return Err(format!(
                            "{ctx}: give exactly one of `version`, `tag`, `branch` or `rev`, not `{}`",
                            picks.join("` and `")
                        ));
                    }
                    let select = match picks.first() {
                        None => Select::Newest,
                        Some(&k) => {
                            let v = str_field(t, k, &ctx)?.unwrap_or_default().to_string();
                            match k {
                                "version" => Select::Version(Req::parse(&v).map_err(|e| format!("{ctx}: {e}"))?),
                                "tag" => Select::Tag(v),
                                "branch" => Select::Branch(v),
                                _ => {
                                    if v.len() < 7 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                                        return Err(format!("{ctx}: `rev` is a commit hash, at least 7 hex digits"));
                                    }
                                    Select::Rev(v.to_ascii_lowercase())
                                }
                            }
                        }
                    };
                    let dir = str_field(t, "dir", &ctx)?.unwrap_or("").trim_matches('/').to_string();
                    let id = if dir.is_empty() { id } else { format!("{id}#{dir}") };
                    Source::Git(Git { url, id, dir, select })
                }
                (None, None) => return Err(format!("{ctx}: give `git = \"...\"` or `path = \"...\"`")),
            }
        }
        _ => return Err(format!("{ctx}: write a string such as \"github.com/owner/repo@1.0\", or a table")),
    };
    Ok(Dep { key: key.to_string(), source, features, default_features, optional })
}

/// Parse a manifest; `dir` is its directory, which `path` entries are
/// relative to.
/// The dependencies a script declares (chapter 18.7): the lines `//! dep:
/// KEY = VALUE` among the comments at its top, each with its line number
/// and what follows `dep:`. The top of a script is its `#!` line, blank
/// lines and comments, up to the first line of code; a `//! dep:` line
/// further down is an error, since it would silently declare nothing.
pub fn script_dependencies(text: &str) -> Result<Vec<(usize, String)>, String> {
    let mut out = Vec::new();
    let mut top = true;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        let dep = line.strip_prefix("//!").map(str::trim_start).and_then(|l| l.strip_prefix("dep:"));
        match dep {
            Some(rest) if top => out.push((i + 1, rest.trim().to_string())),
            Some(_) => {
                return Err(format!(
                    "line {}: a script declares its dependencies in the comments at its top, before its first line of code",
                    i + 1
                ));
            }
            None if line.is_empty() || line.starts_with("//") || (i == 0 && line.starts_with("#!")) => {}
            None => top = false,
        }
    }
    Ok(out)
}

/// The manifest of a script named `name` with the dependency lines
/// [`script_dependencies`] found, whose paths start at `dir`. Each line
/// is one entry of a manifest's `[dependencies]`.
pub fn script_manifest(name: &str, lines: &[(usize, String)], dir: &Path) -> Result<Manifest, String> {
    let mut text = format!("[package]\nname = \"{name}\"\n\n[dependencies]\n");
    let mut keys: Vec<String> = Vec::new();
    for (at, line) in lines {
        let entry: Option<toml::Table> = line.parse().ok().filter(|t: &toml::Table| t.len() == 1);
        let Some(entry) = entry else {
            return Err(format!(
                "line {at}: `//! dep:` takes one dependency as dovy.toml writes it, such as `//! dep: http = \"2.1\"`, not `{line}`"
            ));
        };
        let (key, value) = entry.iter().next().expect("one entry");
        if keys.contains(key) {
            return Err(format!("line {at}: the dependency `{key}` is declared twice"));
        }
        let dep = parse_dep(key, value, dir).map_err(|e| format!("line {at}: {e}"))?;
        if dep.optional {
            return Err(format!(
                "line {at}: the dependency `{key}` is `optional`, which a script has no feature to enable; a project's dovy.toml declares optional dependencies"
            ));
        }
        keys.push(key.clone());
        text.push_str(line);
        text.push('\n');
    }
    parse(&text, dir)
}

pub fn parse(text: &str, dir: &Path) -> Result<Manifest, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let package = table.get("package").and_then(|p| p.as_table()).ok_or("dovy.toml has no [package] table")?;
    let name = package.get("name").and_then(|n| n.as_str()).ok_or("dovy.toml has no [package] name")?.to_string();
    let version = match package.get("version") {
        None => None,
        Some(v) => {
            let s = v.as_str().ok_or("[package] version must be a string")?;
            Some(Version::parse(s).ok_or_else(|| format!("[package] version `{s}` is not a version like `1.4.2`"))?)
        }
    };
    let license = match package.get("license") {
        None => None,
        Some(toml::Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("[package] license is an SPDX expression, like \"MIT OR Apache-2.0\"".into()),
    };
    let text_field = |k: &str| -> Result<Option<String>, String> {
        match package.get(k) {
            None => Ok(None),
            Some(toml::Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("[package] {k} must be a string")),
        }
    };
    let description = text_field("description")?;
    let repository = text_field("repository")?;
    if let Some(r) = &repository {
        normalize_url(r).map_err(|e| format!("[package] repository: {e}"))?;
    }
    let keywords = match package.get("keywords") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or("[package] keywords lists strings"))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("[package] keywords lists strings, like [\"web\", \"http\"]".into()),
    };
    let mut registries = Vec::new();
    if let Some(t) = table.get("registries") {
        let t = t.as_table().ok_or("[registries] must be a table, like `acme = \"github.com/acme/dovy-index\"`")?;
        for (k, v) in t {
            let u = v.as_str().ok_or_else(|| format!("[registries] {k} is the repository of an index, as a string"))?;
            normalize_url(u).map_err(|e| format!("[registries] {k}: {e}"))?;
            registries.push((k.clone(), u.to_string()));
        }
    }
    let dovy = match package.get("dovy") {
        None => None,
        Some(toml::Value::String(r)) => Some(Req::parse(r).map_err(|e| format!("[package] dovy: {e}"))?),
        Some(_) => return Err("[package] dovy is a version requirement of the toolchain, like \"0.1\"".into()),
    };
    let migrated = match package.get("migrated") {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return Err("[package] migrated must be `true` or `false`".into()),
    };
    let provides = parse_provides(table.get("provides"))?;
    let prefer_native = match table.get("package").and_then(|p| p.get("prefer-native")) {
        None => true,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return Err("[package] prefer-native must be `true` or `false`".into()),
    };
    let inject_profile = match table.get("inject").and_then(|t| t.get("profile")) {
        None => None,
        Some(toml::Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("[inject] profile is the name of a profile, like \"prod\"".into()),
    };
    let mut features = Vec::new();
    if let Some(t) = table.get("features") {
        let t = t.as_table().ok_or("[features] must be a table of features, like `search = [\"json\"]`")?;
        for (k, v) in t {
            let list = v
                .as_array()
                .ok_or_else(|| format!("[features] {k} lists the features it enables, like `{k} = []`"))?
                .iter()
                .map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("[features] {k} lists names as strings")))
                .collect::<Result<Vec<_>, _>>()?;
            features.push((k.clone(), list));
        }
    }
    let mut experimental = Vec::new();
    if let Some(t) = table.get("experimental") {
        let list = t.as_table().and_then(|t| t.get("features")).and_then(|f| f.as_array());
        let list = list.ok_or("[experimental] lists the experimental features used, like `features = [\"simd\"]`")?;
        for x in list {
            let name = x.as_str().filter(|n| is_feature_name(n));
            experimental.push(name.ok_or("[experimental] features lists names of features")?.to_string());
        }
    }
    let mut modules = Vec::new();
    if let Some(t) = table.get("modules") {
        let t = t.as_table().ok_or("[modules] must be a table of modules, like `orders = [\"catalog\"]`")?;
        for (k, v) in t {
            let list = v
                .as_array()
                .ok_or_else(|| format!("[modules] {k} lists the packages it may import, like `{k} = []`"))?
                .iter()
                .map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("[modules] {k} lists names as strings")))
                .collect::<Result<Vec<_>, _>>()?;
            modules.push((k.clone(), list));
        }
        modules.sort();
    }
    let mut unproved = Lint::default();
    if let Some(t) = table.get("lints") {
        let t = t.as_table().ok_or("[lints] must be a table of lints, like `unproved-condition = \"deny\"`")?;
        if let Some(k) = t.keys().find(|k| *k != "unproved-condition") {
            return Err(format!("[lints]: unknown lint `{k}`; [lints] takes `unproved-condition`"));
        }
        unproved = match t.get("unproved-condition").map(|v| (v, v.as_str())) {
            None | Some((_, Some("allow"))) => Lint::Allow,
            Some((_, Some("warn"))) => Lint::Warn,
            Some((_, Some("deny"))) => Lint::Deny,
            Some((v, _)) => {
                return Err(format!("[lints] unproved-condition = {v}: write \"allow\", \"warn\" or \"deny\""));
            }
        };
    }
    let deps = |section: &str| -> Result<Vec<Dep>, String> {
        let Some(t) = table.get(section) else { return Ok(Vec::new()) };
        let t = t.as_table().ok_or_else(|| format!("[{section}] must be a table"))?;
        let mut out: Vec<Dep> = t.iter().map(|(k, v)| parse_dep(k, v, dir)).collect::<Result<_, _>>()?;
        out.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(out)
    };
    // A registry the manifest declares is found from the manifest, even
    // when it is a dependency of another project.
    let declare = |mut list: Vec<Dep>| -> Vec<Dep> {
        for d in &mut list {
            if let Source::Registry(r) = &mut d.source
                && let Some(name) = &r.registry
            {
                r.index = registries.iter().find(|(n, _)| n == name).map(|(_, u)| u.clone());
            }
        }
        list
    };
    let dependencies = declare(deps("dependencies")?);
    let dev_dependencies = declare(deps("dev-dependencies")?);
    if let Some(d) = dev_dependencies.iter().find(|d| dependencies.iter().any(|x| x.key == d.key)) {
        return Err(format!("`{}` is in both [dependencies] and [dev-dependencies]", d.key));
    }
    if let Some(d) = dev_dependencies.iter().find(|d| d.optional) {
        return Err(format!(
            "dependency `{}`: `optional` is for [dependencies]; a development dependency is already left out of what is not a test",
            d.key
        ));
    }
    // What a feature enables exists (12.7): a feature of this package,
    // the key of an optional dependency, which is a feature by that
    // name, or `key/feature` of one of its dependencies.
    for (name, list) in &features {
        for f in list {
            match f.split_once('/') {
                Some((key, theirs)) => {
                    if !is_feature_name(theirs) {
                        return Err(format!("[features] {name}: `{theirs}` in `{f}` is not the name of a feature"));
                    }
                    if !dependencies.iter().chain(&dev_dependencies).any(|d| d.key == key) {
                        return Err(format!(
                            "[features] {name}: `{f}` names a feature of `{key}`, which is not a dependency of this package"
                        ));
                    }
                }
                None if features.iter().any(|(k, _)| k == f) => {}
                None if dependencies.iter().any(|d| d.optional && d.key == *f) => {}
                None => {
                    return Err(format!(
                        "[features] {name}: `{f}` is not a feature of this package; declare it with `{f} = []`"
                    ));
                }
            }
        }
    }
    let mut patches = Vec::new();
    if let Some(t) = table.get("patch") {
        let t = t.as_table().ok_or("[patch] must be a table")?;
        for (k, v) in t {
            let (_, id) = normalize_url(k).map_err(|e| format!("[patch] \"{k}\": {e}"))?;
            let dep =
                parse_dep("patch", v, dir).map_err(|e| e.replace("dependency `patch`", &format!("[patch] \"{k}\"")))?;
            patches.push((id, dep.source));
        }
    }
    let c_dependencies = match table.get("c-dependencies") {
        None => Vec::new(),
        Some(t) => {
            let t = t.as_table().ok_or("[c-dependencies] must be a table")?;
            t.iter().map(|(k, v)| parse_c_dep(k, v)).collect::<Result<_, _>>()?
        }
    };
    let python = match table.get("python") {
        None => PythonConfig::default(),
        Some(t) => {
            let t = t.as_table().ok_or("[python] must be a table, like `[python]` then `version = \"3.13\"`")?;
            if let Some(k) = t.keys().find(|k| *k != "version" && *k != "allow-source" && *k != "installer") {
                return Err(format!(
                    "[python]: unknown key `{k}`; [python] takes `version`, `installer` and `allow-source`"
                ));
            }
            let version = match t.get("version") {
                None => None,
                Some(toml::Value::String(s)) if s == "system" => None,
                Some(toml::Value::String(s))
                    if s.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) =>
                {
                    Some(s.clone())
                }
                Some(v) => {
                    return Err(format!("[python] version = {v}: write a version like \"3.13\", or \"system\""));
                }
            };
            let allow_source = match t.get("allow-source") {
                None => false,
                Some(toml::Value::Boolean(b)) => *b,
                Some(v) => return Err(format!("[python] allow-source = {v}: write true or false")),
            };
            let pip = match t.get("installer").map(|v| v.as_str()) {
                None | Some(Some("uv")) => false,
                Some(Some("pip")) => true,
                Some(_) => return Err("[python] installer is \"uv\" or \"pip\"".into()),
            };
            PythonConfig { version, allow_source, pip }
        }
    };
    let python_dependencies = match table.get("python-dependencies") {
        None => Vec::new(),
        Some(t) => {
            let t = t.as_table().ok_or("[python-dependencies] must be a table, like `numpy = \">=2.0\"`")?;
            t.iter().map(|(k, v)| parse_py_dep(k, v)).collect::<Result<_, _>>()?
        }
    };
    let mut lib_java = None;
    let lib_type = match table.get("lib") {
        None => None,
        Some(t) => {
            let t = t.as_table().ok_or("[lib] must be a table, like `[lib]` then `type = \"c\"`")?;
            if let Some(k) = t.keys().find(|k| *k != "type" && *k != "go" && *k != "java") {
                return Err(format!("[lib]: unknown key `{k}`; [lib] takes `type`, `go` and `java`"));
            }
            // `go`: the Go module path of the package a C library writes
            // for Go programs (chapter 15.11).
            match t.get("go") {
                None => {}
                Some(toml::Value::String(_)) if t.get("type").and_then(|v| v.as_str()) == Some("c") => {}
                Some(toml::Value::String(_)) => {
                    return Err("[lib] go writes a Go package for a C library; it goes with type = \"c\"".into());
                }
                Some(_) => return Err("[lib] go is a Go module path, like \"example.com/mathlib\"".into()),
            }
            let kind = match t.get("type") {
                None => {
                    return Err("[lib] needs a `type`: \"c\", \"python\", \"java\", \"dynamic\" or \"plugin\"".into());
                }
                Some(toml::Value::String(s)) if ["c", "python", "java", "dynamic", "plugin"].contains(&s.as_str()) => {
                    s.clone()
                }
                Some(v) => {
                    return Err(format!(
                        "[lib] type = {v} is not a kind of library; write \"c\", \"python\", \"java\", \"dynamic\" or \"plugin\""
                    ));
                }
            };
            // `[lib.java]`: the Maven coordinates of a Java library
            // (chapter 15.5).
            match t.get("java") {
                None if kind == "java" => {
                    lib_java = Some(JavaConfig {
                        group: None,
                        artifact: None,
                        release: 22,
                        repository: None,
                        targets: Vec::new(),
                    })
                }
                None => {}
                Some(_) if kind != "java" => {
                    return Err("[lib.java] describes a Java library; it goes with type = \"java\"".into());
                }
                Some(v) => {
                    let j = v
                        .as_table()
                        .ok_or("[lib.java] must be a table, like `[lib.java]` then `group = \"com.acme\"`")?;
                    if let Some(k) = j
                        .keys()
                        .find(|k| !["group", "artifact", "release", "repository", "targets"].contains(&k.as_str()))
                    {
                        return Err(format!(
                            "[lib.java]: unknown key `{k}`; [lib.java] takes `group`, `artifact`, `release`, `repository` and `targets`"
                        ));
                    }
                    let text = |key: &str, what: &str| -> Result<Option<String>, String> {
                        match j.get(key) {
                            None => Ok(None),
                            Some(toml::Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
                            Some(_) => Err(format!("[lib.java] {key} is {what}")),
                        }
                    };
                    let group = text("group", "a Maven group, like \"com.acme\"")?;
                    let artifact = text("artifact", "a Maven artifact, like \"textkit\"")?;
                    let release = match j.get("release") {
                        None => 22,
                        Some(toml::Value::Integer(n)) if *n >= 17 && *n < 1000 => *n as u32,
                        Some(toml::Value::Integer(n)) if *n >= 8 && *n < 17 => {
                            return Err(format!(
                                "[lib.java] release = {n}: the classes use records, from Java 17 (below 22 they call through JNI)"
                            ));
                        }
                        Some(_) => return Err("[lib.java] release is a Java release, like 22".into()),
                    };
                    let repository = text("repository", "a Maven repository, a URL or a directory")?;
                    let targets = match j.get("targets") {
                        None => Vec::new(),
                        Some(toml::Value::Array(a)) => a
                            .iter()
                            .map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
                            .collect::<Option<Vec<_>>>()
                            .ok_or("[lib.java] targets lists target names, like [\"linux-x64\", \"linux-arm64\"]")?,
                        Some(_) => {
                            return Err(
                                "[lib.java] targets lists target names, like [\"linux-x64\", \"linux-arm64\"]".into()
                            );
                        }
                    };
                    lib_java = Some(JavaConfig { group, artifact, release, repository, targets });
                }
            }
            Some(kind)
        }
    };
    let mut runners = Vec::new();
    let mut boards = Vec::new();
    if let Some(t) = table.get("target") {
        let t = t.as_table().ok_or("[target] holds a table for each target, like `[target.linux-arm64]`")?;
        for (name, v) in t {
            let t = v.as_table().ok_or_else(|| {
                format!("[target] {name} must be a table, like `[target.{name}]` then `runner = \"...\"`")
            })?;
            if let Some(k) =
                t.keys().find(|k| !["runner", "chip", "stack", "task-stack", "heap", "pools"].contains(&k.as_str()))
            {
                return Err(format!(
                    "[target.{name}]: unknown key `{k}`; [target.{name}] takes `runner`, and for a microcontroller \
                     `chip`, `stack`, `task-stack`, `heap` and `pools`"
                ));
            }
            let chip = match t.get("chip") {
                None => None,
                Some(toml::Value::String(s)) => Some(s.clone()),
                Some(v) => {
                    return Err(format!("[target.{name}] chip = {v}: write the chip's name, like \"stm32f405\""));
                }
            };
            let board = Board {
                chip,
                stack: stack_size(name, "stack", t, 1 << 10, 1 << 20)?,
                task_stack: stack_size(name, "task-stack", t, 2 << 10, 64 << 10)?,
                heap: stack_size(name, "heap", t, 1 << 10, 16 << 20)?,
                pools: pools(name, t)?,
            };
            if board != Board::default() {
                boards.push((name.clone(), board));
            }
            let words: Option<Vec<String>> = match t.get("runner") {
                None => continue,
                Some(toml::Value::String(s)) => Some(s.split_whitespace().map(str::to_string).collect()),
                Some(toml::Value::Array(a)) => a.iter().map(|w| w.as_str().map(str::to_string)).collect(),
                Some(_) => None,
            };
            match words {
                Some(w) if !w.is_empty() => runners.push((name.clone(), w)),
                _ => {
                    return Err(format!(
                        "[target.{name}] runner is the program that runs what is built for {name}: \
                         a string such as \"qemu-aarch64\", or a list of the program and its arguments"
                    ));
                }
            }
        }
    }
    let embed_sbom = match table.get("build") {
        None => false,
        Some(t) => {
            let t = t.as_table().ok_or("[build] must be a table")?;
            if let Some(k) = t.keys().find(|k| *k != "embed-sbom") {
                return Err(format!("[build]: unknown key `{k}`; [build] takes `embed-sbom`"));
            }
            match t.get("embed-sbom") {
                None => false,
                Some(toml::Value::Boolean(b)) => *b,
                Some(v) => return Err(format!("[build] embed-sbom = {v}: write true or false")),
            }
        }
    };
    let runtimes = match package.get("runtime") {
        None => None,
        Some(toml::Value::Array(a)) if !a.is_empty() => {
            Some(a.iter().map(|v| runtime_named("[package] runtime", v)).collect::<Result<Vec<_>, _>>()?)
        }
        Some(_) => {
            return Err("[package] runtime lists what the package can run on, like [\"embedded\", \"hosted\"]".into());
        }
    };
    let mut runtime = None;
    let mut size_budget = None;
    let mut recorder = 0;
    let release_deps = match table.get("profile") {
        None => false,
        Some(t) => {
            let t = t.as_table().ok_or("[profile] must be a table, like `[profile.dev]`")?;
            if let Some(v) = t.get("runtime") {
                runtime = Some(runtime_named("[profile] runtime", v)?);
            }
            if let Some(v) = t.get("flight-recorder") {
                recorder = recorder_of(v)?;
            }
            match t.get("monitor") {
                None | Some(toml::Value::Boolean(true)) => {}
                Some(toml::Value::Boolean(false)) => recorder |= MONITOR_OFF,
                Some(v) => return Err(format!("[profile] monitor = {v}: write true or false")),
            }
            let known = ["dev", "release", "runtime", "flight-recorder", "monitor"];
            if let Some(k) = t.keys().find(|k| !known.contains(&k.as_str())) {
                return Err(format!("[profile.{k}]: unknown profile; the profiles are `dev` and `release`"));
            }
            if let Some(r) = t.get("release") {
                let r = r.as_table().ok_or("[profile.release] must be a table")?;
                if let Some(k) = r.keys().find(|k| *k != "size-budget") {
                    return Err(format!("[profile.release]: unknown key `{k}`; [profile.release] takes `size-budget`"));
                }
                if let Some(v) = r.get("size-budget") {
                    let text = v.as_str().ok_or("[profile.release] size-budget is a size, like \"600 KB\"")?;
                    size_budget = Some(parse_size(text).ok_or_else(|| {
                        format!("[profile.release] size-budget = {text:?}: write a size like \"600 KB\" or \"2 MB\"")
                    })?);
                }
            }
            match t.get("dev") {
                None => false,
                Some(d) => {
                    let d = d.as_table().ok_or("[profile.dev] must be a table")?;
                    if let Some(k) = d.keys().find(|k| *k != "deps") {
                        return Err(format!("[profile.dev]: unknown key `{k}`; [profile.dev] takes `deps`"));
                    }
                    match d.get("deps") {
                        None => false,
                        Some(toml::Value::String(s)) if s == "release" => true,
                        Some(toml::Value::String(s)) if s == "dev" => false,
                        Some(v) => {
                            return Err(format!(
                                "[profile.dev] deps = {v}: write \"release\" to compile dependencies with the release backend, or \"dev\""
                            ));
                        }
                    }
                }
            }
        }
    };
    let (bench_regress, bench_forks) = bench_of(&table)?;
    Ok(Manifest {
        prefer_native,
        provides,
        name,
        version,
        dependencies,
        dev_dependencies,
        patches,
        c_dependencies,
        python,
        python_dependencies,
        lib_type,
        lib_java,
        dovy,
        migrated,
        license,
        release_deps,
        size_budget,
        inject_profile,
        features,
        experimental,
        modules,
        unproved,
        compared: match table.get("test") {
            Some(t) => compared(t)?,
            None => String::new(),
        },
        test_timeout: test_time(&table, "timeout", TEST_TIMEOUT)?,
        test_grace: test_time(&table, "grace", TEST_GRACE)?,
        bench_regress,
        bench_forks,
        embed_sbom,
        gpu: gpu_of(&table)?,
        description,
        repository,
        keywords,
        registries,
        runners,
        boards,
        runtime,
        recorder,
        runtimes,
        tasks: tasks_of(&table)?,
    })
}

/// The tasks of a manifest's text (chapter 18.1), in the order of their
/// names: the manifest of a project or of a workspace.
pub fn tasks(text: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    tasks_of(&table)
}

fn tasks_of(table: &toml::Table) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut tasks = Vec::new();
    let Some(t) = table.get("tasks") else { return Ok(tasks) };
    let t = t.as_table().ok_or("[tasks] must be a table of tasks, like `dev = \"run --watch\"`")?;
    for (name, v) in t {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')) {
            return Err(format!(
                "[tasks] `{name}` is not a task's name: letters, digits, `-`, `_`, `.` and `:` make one"
            ));
        }
        let words: Option<Vec<String>> = match v {
            toml::Value::String(s) => Some(s.split_whitespace().map(str::to_string).collect()),
            toml::Value::Array(a) => a.iter().map(|w| w.as_str().map(str::to_string)).collect(),
            _ => None,
        };
        match words {
            Some(w) if !w.is_empty() => tasks.push((name.clone(), w)),
            _ => {
                return Err(format!(
                    "[tasks] {name} is a `dovy` command: a string such as \"run --watch\", \
                     or a list of its words when one holds a blank"
                ));
            }
        }
    }
    tasks.sort();
    Ok(tasks)
}

/// `"600 KB"`, `"2 MB"`, `"512 B"`: bytes, with KB and MB of 1024.
pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let (n, unit) = t.split_at(split);
    let n: f64 = n.parse().ok()?;
    let scale = match unit.trim().to_ascii_uppercase().as_str() {
        "B" | "" => 1.0,
        "KB" | "K" | "KIB" => 1024.0,
        "MB" | "M" | "MIB" => 1024.0 * 1024.0,
        _ => return None,
    };
    (n >= 0.0).then_some((n * scale) as u64)
}

/// One entry of `[c-dependencies]`.
/// A package of `[python-dependencies]`.
pub fn parse_py_dep(key: &str, value: &toml::Value) -> Result<PyDep, String> {
    let ctx = format!("Python dependency `{key}`");
    let valid = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !valid {
        return Err(format!("{ctx}: a Python package's name has letters, digits, `-`, `_` and `.`"));
    }
    let checked = |v: &str| -> Result<String, String> {
        if v.chars().any(|c| c == ';' || c == '@' || c.is_control()) {
            return Err(format!("{ctx}: write a version requirement, like \">=2.0\" or \"1.26\""));
        }
        Ok(v.to_string())
    };
    match value {
        toml::Value::String(v) => Ok(PyDep {
            name: key.to_string(),
            version: checked(v)?,
            index: None,
            targets: Vec::new(),
            extras: Vec::new(),
            native: None,
            typed: false,
            git: None,
            wheel: None,
        }),
        toml::Value::Table(t) => {
            let known = [
                "version",
                "index",
                "targets",
                "extras",
                "generate-stubs",
                "native",
                "typed",
                "git",
                "tag",
                "branch",
                "rev",
            ];
            if let Some(k) = t.keys().find(|k| !known.contains(&k.as_str())) {
                return Err(format!(
                    "{ctx}: unknown key `{k}`; a Python dependency takes `version`, `git`, `tag`, `branch`, `rev`, `extras`, `index`, `targets`, `generate-stubs`, `typed` and `native`"
                ));
            }
            let git = if t.contains_key("git") {
                if t.contains_key("version") {
                    return Err(format!(
                        "{ctx}: give `version` or `git`, not both; `tag` names a version of a repository"
                    ));
                }
                let (url, _, select) = git_source(t, &ctx)?;
                Some((url, select))
            } else {
                if let Some(k) = ["tag", "branch", "rev"].iter().find(|k| t.contains_key(**k)) {
                    return Err(format!("{ctx}: `{k}` is for a package from a Git repository, `git = \"...\"`"));
                }
                None
            };
            let targets = match t.get("targets") {
                None => Vec::new(),
                Some(toml::Value::Array(a)) => a
                    .iter()
                    .map(|v| v.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("{ctx}: `targets` is a list of target names, like [\"linux-x64\"]"))?,
                Some(_) => return Err(format!("{ctx}: `targets` is a list of target names, like [\"linux-x64\"]")),
            };
            let named = |e: &str| !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            let wrong_extras = || format!("{ctx}: `extras` is a list of names, like [\"sql\"]");
            let extras = match t.get("extras") {
                None => Vec::new(),
                Some(v) => v
                    .as_array()
                    .and_then(|a| {
                        a.iter()
                            .map(|v| v.as_str().filter(|e| named(e)).map(str::to_string))
                            .collect::<Option<Vec<_>>>()
                    })
                    .ok_or_else(wrong_extras)?,
            };
            // Read where the stubs are made (`pystubs_gen.py`).
            if t.get("generate-stubs").is_some_and(|v| !v.is_bool()) {
                return Err(format!("{ctx}: `generate-stubs` is `true` or `false`"));
            }
            let typed = match t.get("typed") {
                None => false,
                Some(v) => v.as_bool().ok_or_else(|| format!("{ctx}: `typed` is `true` or `false`"))?,
            };
            let version = checked(str_field(t, "version", &ctx)?.unwrap_or(""))?;
            let index = str_field(t, "index", &ctx)?.map(str::to_string);
            if index.as_ref().is_some_and(|i| !i.starts_with("https://") && !i.starts_with("file://")) {
                return Err(format!("{ctx}: an index is read over `https://`"));
            }
            let native = match t.get("native") {
                None => None,
                Some(toml::Value::Boolean(false)) => Some("false".to_string()),
                Some(toml::Value::String(s)) => Some(s.clone()),
                Some(_) => {
                    return Err(format!(
                        "{ctx}: `native` is \"only\", false, or the Dovy library that serves the package, like \"learn\""
                    ));
                }
            };
            Ok(PyDep { name: key.to_string(), version, index, targets, extras, native, typed, git, wheel: None })
        }
        _ => Err(format!("{ctx}: write a version requirement, like `{key} = \">=2.0\"`")),
    }
}

/// `git`, with one of `tag`, `branch` and `rev`: the URL, the repository's
/// identity and what is taken of it.
fn git_source(t: &toml::Table, ctx: &str) -> Result<(String, String, Select), String> {
    let (url, id) = normalize_url(str_field(t, "git", ctx)?.unwrap_or_default()).map_err(|e| format!("{ctx}: {e}"))?;
    let picks: Vec<&str> = ["tag", "branch", "rev"].into_iter().filter(|k| t.contains_key(*k)).collect();
    let select = match picks.as_slice() {
        [] => Select::Newest,
        ["tag"] => Select::Tag(str_field(t, "tag", ctx)?.unwrap_or_default().to_string()),
        ["branch"] => Select::Branch(str_field(t, "branch", ctx)?.unwrap_or_default().to_string()),
        ["rev"] => Select::Rev(str_field(t, "rev", ctx)?.unwrap_or_default().to_string()),
        _ => return Err(format!("{ctx}: give one of `tag`, `branch` and `rev`")),
    };
    Ok((url, id, select))
}

pub fn parse_c_dep(key: &str, value: &toml::Value) -> Result<CDep, String> {
    let ctx = format!("C dependency `{key}`");
    let t = value.as_table().ok_or_else(|| {
        format!("{ctx}: write it as a table, like `{key} = {{ system = \"{key}\", header = \"{key}.h\" }}`")
    })?;
    for k in t.keys() {
        if ![
            "system", "vcpkg", "conan", "git", "build", "tag", "branch", "rev", "version", "header", "install",
            "targets", "options", "libs", "features", "url", "sha256",
        ]
        .contains(&k.as_str())
        {
            return Err(format!("{ctx}: unknown key `{k}`"));
        }
    }
    let sources: Vec<&str> =
        ["system", "vcpkg", "conan", "git", "url"].into_iter().filter(|k| t.contains_key(*k)).collect();
    let source = match sources.as_slice() {
        [] => return Err(format!("{ctx}: say where it comes from: `system`, `vcpkg`, `conan`, `git` or `url`")),
        [_, b, ..] => return Err(format!("{ctx}: give `{}` or `{b}`, not both", sources[0])),
        ["system"] => CSource::System(str_field(t, "system", &ctx)?.unwrap_or_default().to_string()),
        ["vcpkg"] => CSource::Vcpkg(str_field(t, "vcpkg", &ctx)?.unwrap_or_default().to_string()),
        ["url"] => {
            let url = str_field(t, "url", &ctx)?.unwrap_or_default();
            if !url.starts_with("https://") && !url.starts_with("file://") {
                return Err(format!("{ctx}: an archive is fetched over `https://`"));
            }
            let sha256 = str_field(t, "sha256", &ctx)?.map(|s| s.trim_start_matches("sha256:").to_ascii_lowercase());
            if sha256.as_ref().is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit())) {
                return Err(format!("{ctx}: `sha256` is 64 hexadecimal digits"));
            }
            CSource::Archive { url: url.to_string(), sha256 }
        }
        ["conan"] => {
            let r = str_field(t, "conan", &ctx)?.unwrap_or_default();
            if !r.contains('/') {
                return Err(format!("{ctx}: a Conan reference names its version: `{r}/1.2.3`"));
            }
            CSource::Conan(r.to_string())
        }
        _ => {
            let (url, id, select) = git_source(t, &ctx)?;
            CSource::Git { url, id, select }
        }
    };
    if !matches!(source, CSource::Git { .. }) {
        for k in ["tag", "branch", "rev"] {
            if t.contains_key(k) {
                return Err(format!("{ctx}: `{k}` is for a library built from a Git repository"));
            }
        }
    }
    if !matches!(source, CSource::Git { .. } | CSource::Archive { .. }) && t.contains_key("build") {
        return Err(format!("{ctx}: `build` is for a library built from a Git repository or an archive"));
    }
    if !matches!(source, CSource::Archive { .. }) && t.contains_key("sha256") {
        return Err(format!("{ctx}: `sha256` is for an archive given by `url`"));
    }
    let build = str_field(t, "build", &ctx)?.map(str::to_string);
    if let Some(b) = &build
        && !["cmake", "meson", "make", "configure"].contains(&b.as_str())
    {
        return Err(format!("{ctx}: `build` is `cmake`, `meson`, `make` or `configure`, not `{b}`"));
    }
    let options = match t.get("options") {
        None => Vec::new(),
        Some(toml::Value::Table(o)) => o
            .iter()
            .map(|(k, v)| match v {
                toml::Value::String(s) => Ok((k.clone(), s.clone())),
                toml::Value::Boolean(b) => Ok((k.clone(), if *b { "ON" } else { "OFF" }.to_string())),
                toml::Value::Integer(i) => Ok((k.clone(), i.to_string())),
                _ => Err(format!("{ctx}: `options.{k}` must be a string, a number or a boolean")),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{ctx}: `options` must be a table like `{{ BUILD_TESTING = false }}`")),
    };
    let features = match t.get("features") {
        None => Vec::new(),
        Some(_) if !matches!(source, CSource::Vcpkg(_)) => {
            return Err(format!("{ctx}: `features` are a vcpkg port's"));
        }
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{ctx}: `features` lists names as strings")))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{ctx}: `features` must be a list like `[\"zstd\"]`")),
    };
    let libs = match t.get("libs") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{ctx}: `libs` lists names as strings")))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{ctx}: `libs` must be a list like `[\"zstd\"]`")),
    };
    let targets = match t.get("targets") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{ctx}: `targets` lists names as strings")))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{ctx}: `targets` must be a list like `[\"windows-x64\"]`")),
    };
    let install = match t.get("install") {
        None => Vec::new(),
        Some(toml::Value::Table(i)) => i
            .iter()
            .map(|(k, v)| match v {
                toml::Value::String(s) => Ok((k.clone(), s.clone())),
                _ => Err(format!("{ctx}: `install.{k}` must be a string")),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{ctx}: `install` must be a table like `{{ brew = \"...\", apt = \"...\" }}`")),
    };
    Ok(CDep {
        key: key.to_string(),
        source,
        header: str_field(t, "header", &ctx)?.map(str::to_string),
        version: str_field(t, "version", &ctx)?.map(str::to_string),
        install,
        build,
        options,
        libs,
        features,
        targets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dep(key: &str, toml_value: &str) -> Result<Dep, String> {
        let t: toml::Table = format!("x = {toml_value}").parse().unwrap();
        parse_dep(key, &t["x"], Path::new("/p"))
    }

    #[test]
    fn features_of_dependencies_parse() {
        let d = dep("pg", "{ path = \"../pg\", features = [\"tls\", \"pool-2\"], default-features = false }").unwrap();
        assert_eq!(d.features, ["tls", "pool-2"]);
        assert!(!d.default_features);
        assert!(dep("pg", "{ path = \"../pg\" }").unwrap().default_features);
        assert!(dep("pg", "{ path = \"../pg\", features = \"tls\" }").unwrap_err().contains("must be a list"));
        assert!(
            dep("pg", "{ path = \"../pg\", features = [\"2x\"] }").unwrap_err().contains("not the name of a feature")
        );
        assert!(
            dep("pg", "{ path = \"../pg\", default-features = \"no\" }").unwrap_err().contains("`true` or `false`")
        );
        let with = |features: &str| {
            parse(
                &format!(
                    "[package]\nname = \"a\"\n[features]\n{features}\n[dev-dependencies]\npg = {{ path = \"../pg\" }}\n"
                ),
                Path::new("/p"),
            )
            .map(|m| m.features)
        };
        assert_eq!(with("fast = [\"pg/tls\", \"quick\"]\nquick = []").unwrap().len(), 2);
        assert!(with("fast = [\"db/tls\"]").unwrap_err().contains("`db`, which is not a dependency of this package"));
        assert!(with("fast = [\"quick\"]").unwrap_err().contains("`quick` is not a feature of this package"));
        assert!(with("fast = [\"pg/\"]").unwrap_err().contains("is not the name of a feature"));
        assert!(dep("pg", "{ path = \"../pg\", optional = true }").unwrap().optional);
        assert!(dep("pg", "{ path = \"../pg\", optional = \"yes\" }").unwrap_err().contains("`true` or `false`"));
        let optional = |features: &str, section: &str| {
            parse(
                &format!("[package]\nname = \"a\"\n[features]\n{features}\n[{section}]\npg = {{ path = \"../pg\", optional = true }}\n"),
                Path::new("/p"),
            )
            .map(|m| m.features.len())
        };
        assert_eq!(optional("sql = [\"pg\"]\nfast = [\"pg/tls\"]", "dependencies"), Ok(2));
        assert!(optional("", "dev-dependencies").unwrap_err().contains("`optional` is for [dependencies]"));
    }

    #[test]
    fn python_dependencies_parse() {
        let m = parse(
            "[package]\nname = \"a\"\n[python]\nversion = \"3.13\"\n[python-dependencies]\nnumpy = \">=2.0\"\nrich = \"13.7\"\ntorch = { version = \">=2.5\", index = \"https://download.pytorch.org/whl/cpu\" }\n",
            Path::new("/p"),
        )
        .unwrap();
        assert_eq!(m.python.version.as_deref(), Some("3.13"));
        let reqs: Vec<String> = m.python_dependencies.iter().map(PyDep::requirement).collect();
        assert_eq!(reqs, ["numpy>=2.0", "rich~=13.7", "torch>=2.5"]);
        assert_eq!(m.python_dependencies[2].index.as_deref(), Some("https://download.pytorch.org/whl/cpu"));
        let system = parse("[package]\nname = \"a\"\n[python]\nversion = \"system\"\n", Path::new("/p")).unwrap();
        assert_eq!(system.python.version, None);
        assert!(
            parse("[package]\nname = \"a\"\n[python-dependencies]\nx = \"1; os_name == 'nt'\"\n", Path::new("/p"))
                .is_err()
        );
        assert!(parse("[package]\nname = \"a\"\n[python]\nversion = \"latest\"\n", Path::new("/p")).is_err());
    }

    #[test]
    fn c_dependencies_parse() {
        let m = parse(
            "[package]\nname = \"a\"\n[c-dependencies]\npng = { system = \"libpng\", version = \">=1.6\", header = \"png.h\", install = { brew = \"libpng\" } }\nzstd = { conan = \"zstd/1.5.6\" }\n",
            Path::new("/p"),
        )
        .unwrap();
        assert_eq!(m.c_dependencies[0].source, CSource::System("libpng".into()));
        assert_eq!(m.c_dependencies[0].header.as_deref(), Some("png.h"));
        assert_eq!(m.c_dependencies[0].install, vec![("brew".to_string(), "libpng".to_string())]);
        assert_eq!(m.c_dependencies[1].source, CSource::Conan("zstd/1.5.6".into()));
        let g = parse(
            "[package]\nname = \"a\"\n[c-dependencies]\nz = { git = \"github.com/madler/zlib\", tag = \"v1.3.1\", build = \"cmake\", options = { ZLIB_BUILD_EXAMPLES = false }, libs = [\"z\"] }\n",
            Path::new("/p"),
        )
        .unwrap();
        let z = &g.c_dependencies[0];
        assert_eq!(
            z.source,
            CSource::Git {
                url: "https://github.com/madler/zlib".into(),
                id: "github.com/madler/zlib".into(),
                select: Select::Tag("v1.3.1".into())
            }
        );
        assert_eq!(z.options, vec![("ZLIB_BUILD_EXAMPLES".to_string(), "OFF".to_string())]);
        assert_eq!(z.libs, vec!["z".to_string()]);
        let bad =
            |s: &str| parse(&format!("[package]\nname = \"a\"\n[c-dependencies]\n{s}\n"), Path::new("/p")).unwrap_err();
        assert!(bad("x = \"1\"").contains("table"));
        assert!(bad("x = { header = \"x.h\" }").contains("where it comes from"));
        assert!(bad("x = { system = \"x\", colour = 1 }").contains("unknown key"));
        assert!(bad("x = { system = \"x\", vcpkg = \"x\" }").contains("not both"));
        assert!(bad("x = { vcpkg = \"x\", tag = \"v1\" }").contains("Git repository"));
        assert!(bad("x = { git = \"github.com/a/b\", build = \"bazel\" }").contains("`cmake`"));
        assert!(bad("x = { conan = \"zstd\" }").contains("names its version"));
        assert!(bad("x = { conan = \"zstd/1.5.6\", features = [\"a\"] }").contains("vcpkg port's"));
    }

    #[test]
    fn profile_dev_deps_parses() {
        let m = |extra: &str| parse(&format!("[package]\nname = \"x\"\n{extra}"), Path::new("/p"));
        assert!(m("[profile.dev]\ndeps = \"release\"").unwrap().release_deps);
        assert!(!m("[profile.dev]\ndeps = \"dev\"").unwrap().release_deps);
        assert!(!m("").unwrap().release_deps);
        assert!(m("[profile.dev]\ndeps = \"fast\"").unwrap_err().contains("deps"));
        assert!(m("[profile.dev]\nopt = 3").unwrap_err().contains("unknown key"));
        assert_eq!(m("[profile.release]\nsize-budget = \"600 KB\"").unwrap().size_budget, Some(600 * 1024));
        assert_eq!(m("[profile.release]\nsize-budget = \"1.5 MB\"").unwrap().size_budget, Some(1572864));
        assert!(m("[profile.release]\nsize-budget = \"big\"").unwrap_err().contains("size-budget"));
    }

    #[test]
    fn script_dependencies_are_read_from_the_top() {
        let text = "#!/usr/bin/env dovy run\n// A tool.\n\n//! dep: http = \"2.1\"\n  //!dep: utils = { path = \"../utils\" }\n//! other\nprint(1)\n";
        let lines = script_dependencies(text).unwrap();
        assert_eq!(lines, [(4, "http = \"2.1\"".to_string()), (5, "utils = { path = \"../utils\" }".to_string())]);
        let manifest = script_manifest("tool", &lines, Path::new("/work")).unwrap();
        assert_eq!(manifest.name, "tool");
        let keys: Vec<&str> = manifest.dependencies.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys, ["http", "utils"]);
        assert!(script_dependencies("print(1)\n").unwrap().is_empty());
        assert!(script_dependencies("print(1)\n#!x\n").unwrap().is_empty());
        let late = script_dependencies("let x = 1\n//! dep: http = \"2.1\"\n").unwrap_err();
        assert!(late.starts_with("line 2: a script declares its dependencies in the comments at its top"), "{late}");
        for (line, problem) in [
            ("http", "takes one dependency"),
            ("a = \"1\"\nb = \"2\"", "takes one dependency"),
            ("Http = \"1\"", "the key is the name"),
        ] {
            let e = script_manifest("tool", &[(3, line.to_string())], Path::new("/work")).unwrap_err();
            assert!(e.starts_with("line 3: ") && e.contains(problem), "{e}");
        }
        let twice = [(1, "a = \"1\"".to_string()), (2, "a = \"2\"".to_string())];
        assert_eq!(
            script_manifest("tool", &twice, Path::new("/work")).unwrap_err(),
            "line 2: the dependency `a` is declared twice"
        );
    }

    #[test]
    fn the_settings_of_benchmarks_parse() {
        let m = |extra: &str| parse(&format!("[package]\nname = \"a\"\n{extra}"), Path::new("/p"));
        let given = m("[bench]\nregress = \"2.5%\"\nforks = 3").unwrap();
        assert_eq!((given.bench_regress.as_str(), given.bench_forks), ("2.5%", 3));
        let none = m("").unwrap();
        assert_eq!((none.bench_regress.as_str(), none.bench_forks), ("5", 0));
        for (bad, says) in [
            ("regress = 5", "regress is a percentage"),
            ("regress = \"-5%\"", "regress is a percentage"),
            ("regress = \"fast\"", "regress is a percentage"),
            ("forks = 0", "forks is a number of processes"),
            ("warmup = \"1s\"", "unknown key `warmup`"),
        ] {
            let e = m(&format!("[bench]\n{bad}")).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }

    #[test]
    fn the_time_limits_of_tests_parse() {
        let m = |extra: &str| parse(&format!("[package]\nname = \"a\"\n{extra}"), Path::new("/p"));
        let given = m("[test]\ntimeout = \"2min\"\ngrace = \"500ms\"").unwrap();
        assert_eq!((given.test_timeout, given.test_grace), (120_000_000_000, 500_000_000));
        let none = m("").unwrap();
        assert_eq!((none.test_timeout, none.test_grace), (TEST_TIMEOUT, TEST_GRACE));
        for bad in ["5", "\"\"", "\"5\"", "\"0s\"", "\"-1s\"", "\"9999999999h\""] {
            let e = m(&format!("[test]\ntimeout = {bad}")).unwrap_err();
            assert_eq!(e.split_once("[test] ").map(|x| x.1), Some("timeout is a duration, like \"30s\""), "{e}");
        }
        assert!(m("[test]\nlimit = \"1s\"").unwrap_err().contains("unknown key `limit`"));
    }

    #[test]
    fn tasks_parse() {
        let m = |extra: &str| parse(&format!("[package]\nname = \"a\"\n{extra}"), Path::new("/p"));
        let both =
            m("[tasks]\nseed = [\"run\", \"tools/seed.dovy\", \"--\", \"two words\"]\ndev = \"run  --watch\"").unwrap();
        assert_eq!(
            both.tasks,
            vec![
                ("dev".to_string(), vec!["run".to_string(), "--watch".to_string()]),
                ("seed".to_string(), ["run", "tools/seed.dovy", "--", "two words"].map(str::to_string).to_vec()),
            ]
        );
        assert!(m("").unwrap().tasks.is_empty());
        assert_eq!(tasks("[workspace]\nmembers = []\n[tasks]\nall = \"test\"").unwrap().len(), 1);
        assert!(m("[tasks]\ndev = 3").unwrap_err().contains("[tasks] dev is a `dovy` command"));
        assert!(m("[tasks]\ndev = \"\"").unwrap_err().contains("[tasks] dev is a `dovy` command"));
        assert!(m("[tasks]\n\"a b\" = \"run\"").unwrap_err().contains("is not a task's name"));
        assert!(tasks("tasks = 1").is_err());
    }

    #[test]
    fn target_runners_parse() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p"));
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let both = m("[target.linux-arm64]\nrunner = \"qemu-aarch64  -L /usr/aarch64-linux-gnu\"\n[target.windows-x64]\nrunner = [\"wine64\"]").unwrap();
        assert_eq!(
            both.runners,
            vec![
                ("linux-arm64".to_string(), words(&["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"])),
                ("windows-x64".to_string(), words(&["wine64"])),
            ]
        );
        assert!(m("").unwrap().runners.is_empty());
        assert!(m("[target.linux-arm64]").unwrap().runners.is_empty());
        for bad in ["runner = 5", "runner = \"\"", "runner = []", "runner = [\"qemu\", 1]"] {
            let e = m(&format!("[target.linux-arm64]\n{bad}")).unwrap_err();
            assert!(e.contains("[target.linux-arm64] runner is the program that runs"), "{bad}: {e}");
        }
        assert!(m("[target.linux-arm64]\nlinker = \"ld\"").unwrap_err().contains("unknown key `linker`"));
        assert!(m("[target]\nlinux-arm64 = 1").unwrap_err().contains("[target] linux-arm64 must be a table"));
    }

    #[test]
    fn kernels_of_a_vendor_are_listed() {
        let m = |text: &str| parse(&format!("[package]\nname = \"a\"\n{text}"), Path::new("/p")).map(|m| m.gpu);
        assert_eq!(m("").unwrap(), GpuConfig::default());
        let g = m("[gpu]\nsources = [\"k/a.cu\", \"k/a.metal\"]\ninclude = [\"k/inc\"]\ncuda = \"sm_90a\"").unwrap();
        assert_eq!((g.sources.len(), g.include.len(), g.cuda.as_str(), g.rocm.len()), (2, 1, "sm_90a", 6));
        for (text, said) in [
            ("sources = \"a.cu\"", "lists the files of the kernels"),
            ("sources = [\"a.cpp\"]", "`a.cpp` is not a .cu, .hip or .metal file"),
            ("sources = [\"../a.cu\"]", "is not a path inside the package"),
            ("sources = [\"a/k.cu\", \"b/k.cu\"]", "has two files `k.cu`"),
            ("cuda = \"90\"", "cuda: `90` is not an architecture"),
            ("rocm = [\"gfx9-x\"]", "rocm: `gfx9-x` is not an architecture"),
            ("source = []", "unknown key `source`"),
        ] {
            let e = m(&format!("[gpu]\n{text}")).unwrap_err();
            assert!(e.contains(said), "{text}: {e}");
        }
    }

    #[test]
    fn the_flight_recorder_has_settings() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p")).map(|m| m.recorder);
        assert_eq!(m(""), Ok(0));
        assert_eq!(m("[profile]\nflight-recorder = true"), Ok(0));
        assert_eq!(m("[profile]\nflight-recorder = false"), Ok(1));
        assert_eq!(m("[profile]\nmonitor = true"), Ok(0));
        assert_eq!(m("[profile]\nmonitor = false\nflight-recorder = { rate = 5 }"), Ok(5 << 1 | MONITOR_OFF));
        assert!(m("[profile]\nmonitor = 0").unwrap_err().contains("monitor = 0: write true or false"));
        assert_eq!(m("[profile.flight-recorder]\nrate = 50"), Ok(50 << 1));
        assert_eq!(m("[profile]\nflight-recorder = { rate = 5, size = \"8 MB\" }"), Ok(5 << 1 | 4 << 8));
        for (bad, says) in [
            ("[profile]\nflight-recorder = 3", "write false, or a table"),
            ("[profile.flight-recorder]\nrate = 101", "rate = 101: write how many times"),
            ("[profile.flight-recorder]\nsize = \"3 MB\"", "size = \"3 MB\": write \"1 MB\""),
            ("[profile.flight-recorder]\nspeed = 3", "unknown key `speed`"),
        ] {
            let e = m(bad).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }

    #[test]
    fn a_microcontroller_program_is_described() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p"));
        let all = "runtime = [\"embedded\", \"hosted\"]\n[profile]\nruntime = \"embedded\"\n[target.thumbv7em-none]\n\
                   chip = \"stm32f405\"\nstack = \"4 KB\"\ntask-stack = \"2 KB\"\nheap = \"32 KB\"\n\
                   pools = { 128 = 8, 32 = 64 }";
        let got = m(all).unwrap();
        assert_eq!(got.runtime.as_deref(), Some("embedded"));
        assert_eq!(got.runtimes, Some(vec!["embedded".to_string(), "hosted".to_string()]));
        let board = Board {
            chip: Some("stm32f405".into()),
            stack: Some(4096),
            task_stack: Some(2048),
            heap: Some(32768),
            pools: vec![(32, 64), (128, 8)],
        };
        assert_eq!(got.boards, vec![("thumbv7em-none".to_string(), board)]);
        assert!(got.runners.is_empty());
        let plain = m("").unwrap();
        assert!(plain.runtime.is_none() && plain.runtimes.is_none() && plain.boards.is_empty());
        for (bad, says) in [
            ("runtime = \"embedded\"", "lists what the package can run on"),
            ("runtime = [\"board\"]", "[package] runtime = \"board\""),
            ("[profile]\nruntime = \"board\"", "[profile] runtime = \"board\""),
            ("[target.thumbv7em-none]\nchip = 4", "write the chip's name"),
            ("[target.thumbv7em-none]\nstack = \"100 B\"", "a multiple of 1 KB up to 1024 KB"),
            ("[target.thumbv7em-none]\ntask-stack = \"3 KB\"", "a multiple of 2 KB up to 64 KB"),
            ("[target.thumbv7em-none]\nheap = \"0 KB\"", "a multiple of 1 KB up to 16384 KB"),
            ("[target.thumbv7em-none]\ntask-stack = 4096", "a multiple of 2 KB up to 64 KB"),
            ("[target.thumbv7em-none]\npools = 4", "how many blocks there are of each size"),
            ("[target.thumbv7em-none]\npools = { 20 = 4 }", "a multiple of 16 bytes"),
            ("[target.thumbv7em-none]\npools = { 32 = 0 }", "how many blocks there are of each size"),
            ("[target.thumbv7em-none]\npools = { 0x20 = 1 }", "how many blocks there are of each size"),
        ] {
            let e = m(bad).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }

    #[test]
    fn lib_type_parses() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p"));
        assert_eq!(m("[lib]\ntype = \"c\"").unwrap().lib_type.as_deref(), Some("c"));
        assert_eq!(m("").unwrap().lib_type, None);
        assert!(m("").is_ok_and(|m| !m.migrated));
        assert!(m("[lib]\ntype = \"elf\"").unwrap_err().contains("not a kind of library"));
        assert!(m("[lib]\nkind = \"c\"").unwrap_err().contains("unknown key"));
        let java = m("[lib]\ntype = \"java\"\n[lib.java]\ngroup = \"com.acme\"\nartifact = \"textkit\"").unwrap();
        assert_eq!(
            java.lib_java,
            Some(JavaConfig {
                group: Some("com.acme".into()),
                artifact: Some("textkit".into()),
                release: 22,
                repository: None,
                targets: Vec::new()
            })
        );
        assert_eq!(
            m("[lib]\ntype = \"java\"\n[lib.java]\ntargets = [\"linux-x64\", \"linux-arm64\"]")
                .unwrap()
                .lib_java
                .unwrap()
                .targets,
            ["linux-x64", "linux-arm64"]
        );
        assert!(
            m("[lib]\ntype = \"java\"\n[lib.java]\ntargets = \"linux-x64\"")
                .unwrap_err()
                .contains("lists target names")
        );
        assert_eq!(m("[lib]\ntype = \"java\"").unwrap().lib_java.map(|j| j.release), Some(22));
        assert!(m("[lib]\ntype = \"c\"\n[lib.java]\ngroup = \"g\"").unwrap_err().contains("goes with type = \"java\""));
        assert!(m("[lib]\ntype = \"java\"\n[lib.java]\nrelease = 11").unwrap_err().contains("below 22"));
        assert!(m("[lib]\ntype = \"java\"\n[lib.java]\nname = \"x\"").unwrap_err().contains("unknown key"));
    }

    #[test]
    fn the_lint_of_unproved_conditions_parses() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p"));
        assert_eq!(m("").unwrap().unproved, Lint::Allow);
        for (text, level) in [("allow", Lint::Allow), ("warn", Lint::Warn), ("deny", Lint::Deny)] {
            assert_eq!(m(&format!("[lints]\nunproved-condition = \"{text}\"")).unwrap().unproved, level);
        }
        assert!(m("[lints]\nunproved-condition = true").unwrap_err().contains("write \"allow\", \"warn\" or \"deny\""));
        assert!(m("[lints]\nother = \"warn\"").unwrap_err().contains("unknown lint `other`"));
    }

    #[test]
    fn the_toolchain_requirement_parses() {
        let m = |s: &str| parse(&format!("[package]\nname = \"a\"\n{s}\n"), Path::new("/p"));
        let req = m("dovy = \"0.1\"").unwrap().dovy.unwrap();
        assert!(req.matches(&Version::parse("0.1.7").unwrap()));
        assert!(!req.matches(&Version::parse("0.2.0").unwrap()));
        assert!(m("").unwrap().dovy.is_none());
        assert!(m("dovy = 1").unwrap_err().contains("[package] dovy is a version requirement"));
        assert!(m("dovy = \"soon\"").unwrap_err().starts_with("[package] dovy: "));
    }

    #[test]
    fn urls_are_normalized_to_one_identity() {
        let id = |s: &str| normalize_url(s).unwrap().1;
        assert_eq!(id("github.com/Acme/ORM.git"), id("https://github.com/acme/orm"));
        assert_eq!(normalize_url("github.com/acme/orm").unwrap().0, "https://github.com/acme/orm");
        assert_eq!(id("git@github.com:acme/internal.git"), "github.com/acme/internal");
        assert_eq!(id("https://gitlab.example.com/Ops/Metrics"), "gitlab.example.com/Ops/Metrics");
        assert!(normalize_url("http://github.com/a/b").is_err());
        assert!(normalize_url("git://github.com/a/b").is_err());
    }

    #[test]
    fn every_form_of_dependency_parses() {
        let git = |d: Dep| match d.source {
            Source::Git(g) => g,
            _ => panic!("not git"),
        };
        let g = git(dep("http", "\"github.com/dovy-lang/http@1.4\"").unwrap());
        assert_eq!(g.url, "https://github.com/dovy-lang/http");
        assert!(matches!(g.select, Select::Version(_)));
        assert_eq!(git(dep("http", "\"github.com/dovy-lang/http\"").unwrap()).select, Select::Newest);
        let g =
            git(dep("core", "{ git = \"github.com/acme/platform\", dir = \"packages/core\", version = \"2\" }")
                .unwrap());
        assert_eq!((g.dir.as_str(), g.id.as_str()), ("packages/core", "github.com/acme/platform#packages/core"));
        assert_eq!(
            git(dep("t", "{ git = \"github.com/a/t\", branch = \"main\" }").unwrap()).select,
            Select::Branch("main".into())
        );
        assert_eq!(dep("u", "{ path = \"../utils\" }").unwrap().source, Source::Path(PathBuf::from("/p/../utils")));
        assert!(
            dep("x", "{ git = \"github.com/a/x\", tag = \"v1\", branch = \"main\" }")
                .unwrap_err()
                .contains("exactly one")
        );
        let reg = |d: Dep| match d.source {
            Source::Registry(r) => r,
            _ => panic!("not from a registry"),
        };
        let r = reg(dep("http", "\"1.4\"").unwrap());
        assert_eq!((r.package.as_str(), r.registry.as_deref(), r.req.text()), ("http", None, "1.4"));
        let r = reg(dep("serde", "{ registry = \"acme\", package = \"json\", version = \"2\" }").unwrap());
        assert_eq!((r.package.as_str(), r.registry.as_deref()), ("json", Some("acme")));
        assert!(dep("x", "{ registry = \"acme\" }").unwrap_err().contains("needs a `version`"));
        assert!(dep("x", "{ registry = \"acme\", git = \"github.com/a/x\", version = \"1\" }").is_err());
        assert!(dep("x", "\"latest\"").is_err());
        assert!(dep("Http", "\"github.com/a/http\"").unwrap_err().contains("lowercase"));
        assert!(dep("x", "{ git = \"github.com/a/x\", rev = \"zz\" }").is_err());
    }
}
