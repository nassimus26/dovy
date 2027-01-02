// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! MIR lowering in the compiler written in Dovy (`src/compiler/src/lower/`,
//! roadmap Phase 4 step 3) is checked against this one. `dovyc mir-lower`
//! lowers a program from its checked bodies and writes it as `dovy
//! mir-text` does; with `DOVY_MIR_RAW=1` this compiler leaves a program as
//! lowering made it, and the two are compared function by function.
//!
//! The port is not whole yet. What `dovyc` does not lower it says: such a
//! function is written without blocks under the name `!unported NAME:
//! why`, and what only those reach is not made. So functions are matched
//! by their symbol, and the numbers that depend on how many were made
//! before (functions, layouts, data, type descriptions) are replaced by
//! what they stand for; the glue of a closure's block, whose symbol is such
//! a number, is named by what it does. Every function `dovyc` does lower must be the one
//! this compiler makes, line for line, and their number must not fall
//! below [`FLOOR`], which rises with the port.
//!
//! Lowering takes this compiler seconds in a test build, so one
//! conformance program in eight is taken; `DOVY_SELFHOST_ALL=1` takes
//! them all. A few programs that import packages are lowered with what
//! they import, from the unit `dovy unit` writes (`dovyc unit-mir-lower`).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The functions lowered identically in the programs compared, at least.
const FLOOR: usize = 1942;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn dovy() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dovy"));
    command.env("DOVY_VERIFY_MIR", "0").env("DOVY_MIR_RAW", "1").current_dir(root());
    command
}

/// Build `src/compiler/` with this compiler and give the executable. The
/// tests run in parallel and the build writes into `compiler/target`, so
/// it is built once, by whichever test asks first, and copied into `dir`.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let name = if cfg!(windows) { "dovyc.exe" } else { "dovyc" };
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-selfhost-lower-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join(name);
        let out = dovy().arg("build").arg(root().join("src/compiler")).arg("-o").arg(&exe).output().expect("runs dovy");
        assert!(
            out.status.success(),
            "the compiler written in Dovy does not build:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        *built = Some(exe);
    }
    let exe = dir.join(name);
    std::fs::copy(built.as_ref().unwrap(), &exe).unwrap();
    exe
}

/// The conformance programs compared, by their path from the root.
fn programs() -> Vec<String> {
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut run: Vec<String> = std::fs::read_dir(root().join("tests/conformance/run"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        .filter(|p| std::fs::read_to_string(p).is_ok_and(|text| !text.lines().any(|l| l.starts_with("import "))))
        .map(|p| format!("tests/conformance/run/{}", p.file_name().unwrap().to_string_lossy()))
        .collect();
    run.sort();
    // One program in eight, chosen by its name, so that adding a program
    // does not change which of the others are compared.
    // `DOVY_LOWER_ONLY=contract_` compares those with that name instead.
    if let Ok(only) = std::env::var("DOVY_LOWER_ONLY") {
        return run.into_iter().filter(|p| p.contains(&only)).collect();
    }
    run.into_iter().filter(|p| all || picked(p)).collect()
}

/// Whether the FNV-1a hash of `path` falls in the eighth compared.
fn picked(path: &str) -> bool {
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    hash % 8 == 0
}

/// A word written in hexadecimal after `x`, as text.
fn decoded(word: &str) -> String {
    let hex = word.strip_prefix('x').unwrap_or(word);
    let bytes: Option<Vec<u8>> =
        (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    match bytes {
        Some(b) if hex.len().is_multiple_of(2) => String::from_utf8_lossy(&b).into_owned(),
        _ => word.to_string(),
    }
}

/// The symbol of a function, without what numbers the glue of a type:
/// `4drop$$17$$Point` and `4drop$$23$$Point` are the same function.
fn plain_symbol(symbol: &str) -> String {
    for glue in ["drop$$", "trace$$", "retain$$", "close$$", "eq$$", "hash$$"] {
        let Some(at) = symbol.find(glue) else { continue };
        let before = symbol[..at].trim_end_matches(|c: char| c.is_ascii_digit());
        let rest = &symbol[at + glue.len()..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && rest[digits..].starts_with("$$") {
            return format!("{before}{glue}{}", &rest[digits..]);
        }
    }
    symbol.to_string()
}

/// A program as text, taken apart.
#[derive(Default)]
struct Program {
    data: Vec<String>,
    layouts: Vec<String>,
    lists: Vec<String>,
    infos: Vec<String>,
    symbols: Vec<String>,
    /// Each method table: where the value is in its box, and its functions.
    vtables: Vec<(String, Vec<String>)>,
    /// Each function: its name, its symbol and its lines.
    functions: Vec<(String, String, Vec<String>)>,
}

impl Program {
    fn read(text: &str) -> Program {
        let mut p = Program::default();
        let mut current: Option<(String, String, Vec<String>)> = None;
        for line in text.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            match words[0] {
                "data" if current.is_none() => p.data.push(words.get(1).unwrap_or(&"").to_string()),
                "layout" if current.is_none() => p.layouts.push(words[1..words.len().min(5)].join("/")),
                "list" if current.is_none() => p.lists.push(words.get(1).unwrap_or(&"").to_string()),
                "typeinfo" if current.is_none() => p.infos.push(words.get(1).unwrap_or(&"").to_string()),
                // The number of the type and the key of the trait type
                // depend on what was made before.
                "vtable" if current.is_none() && words.len() > 3 => {
                    p.vtables.push((words[2].to_string(), words[4..].iter().map(|w| w.to_string()).collect()));
                }
                "fn" => {
                    let mut symbol = plain_symbol(&decoded(words[2]));
                    // The function a task's fiber starts in is numbered
                    // (`task$$41`): named by its task type instead.
                    if let Some(at) = symbol.rfind("task$$")
                        && symbol[at + 6..].bytes().all(|b| b.is_ascii_digit())
                        && at + 6 < symbol.len()
                    {
                        let before = symbol[..at].trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                        symbol = format!("{before}task$${}", decoded(words[1]));
                    }
                    let mut words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
                    words[2] = symbol.clone();
                    p.symbols.push(symbol.clone());
                    current = Some((decoded(&words[1]), symbol, vec![words.join(" ")]));
                }
                _ => {
                    if let Some(f) = &mut current {
                        f.2.push(line.to_string());
                        if words[0] == "end" {
                            p.functions.push(current.take().unwrap());
                        }
                    }
                }
            }
        }
        p.name_closure_glue();
        p
    }

    /// The drop and trace functions of a closure's block are numbered by
    /// the functions made before them (`drop$$env$$56`): each is named by
    /// what it does instead, so two programs give the same glue one name.
    fn name_closure_glue(&mut self) {
        for i in 0..self.functions.len() {
            let symbol = self.functions[i].1.clone();
            let Some(at) = ["drop$$env$$", "trace$$env$$"].iter().find_map(|g| Some(symbol.find(g)? + g.len())) else {
                continue;
            };
            if !symbol[at..].bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let glue = if symbol[..at].ends_with("drop$$env$$") { "drop$$env$$" } else { "trace$$env$$" };
            let before = symbol[..at - glue.len()].trim_end_matches(|c: char| c.is_ascii_digit());
            let body = self.plain(&self.functions[i].2[1..]).join("|");
            let named = format!("{before}{glue}{body}");
            let mut words: Vec<String> = self.functions[i].2[0].split(' ').map(|w| w.to_string()).collect();
            words[2] = named.clone();
            self.functions[i].2[0] = words.join(" ");
            self.functions[i].1 = named.clone();
            self.symbols[i] = named;
        }
    }

    fn numbered<'a>(&'a self, list: &'a [String], n: &str) -> &'a str {
        n.parse::<usize>().ok().and_then(|i| list.get(i)).map_or("?", |s| s.as_str())
    }

    /// `agg12`, `value12` and `class12` inside a word, as their layouts, and
    /// `list12` as its type.
    fn layouts_named(&self, word: &str) -> String {
        let mut out = String::new();
        let mut rest = word;
        'outer: while !rest.is_empty() {
            for kind in ["agg", "value", "class", "list"] {
                if let Some(after) = rest.strip_prefix(kind) {
                    let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                    let boundary = out.chars().last().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                    let ends = after[digits..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                    let named = if kind == "list" { &self.lists } else { &self.layouts };
                    if digits > 0 && boundary && ends {
                        out.push_str(&format!("{kind}<{}>", self.numbered(named, &after[..digits])));
                        rest = &after[digits..];
                        continue 'outer;
                    }
                }
            }
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        out
    }

    fn word(&self, word: &str) -> String {
        let w = self.layouts_named(word);
        let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if let Some(n) = w.strip_prefix("data.").filter(|n| number(n)) {
            return format!("data<{}>", self.numbered(&self.data, n));
        }
        if let Some((n, offset)) = w.strip_prefix("dataat.").and_then(|r| r.split_once('.'))
            && number(n)
            && number(offset)
        {
            return format!("dataat<{}>.{offset}", self.numbered(&self.data, n));
        }
        if let Some(n) = w.strip_prefix("typeinfo.").filter(|n| number(n)) {
            return format!("typeinfo<{}>", self.numbered(&self.infos, n));
        }
        if let Some(n) = w.strip_prefix("func.").filter(|n| number(n)) {
            return format!("func<{}>", self.numbered(&self.symbols, n));
        }
        if let Some(table) =
            w.strip_prefix("vtable.").filter(|n| number(n)).and_then(|n| self.vtables.get(n.parse::<usize>().ok()?))
        {
            let funcs: Vec<&str> = table.1.iter().map(|f| self.numbered(&self.symbols, f)).collect();
            return format!("vtable<{};{}>", table.0, funcs.join(";"));
        }
        w
    }

    /// The lines of a function with every number that depends on the rest
    /// of the program replaced by what it stands for.
    fn plain(&self, lines: &[String]) -> Vec<String> {
        self.plain_with_types(lines).0
    }

    /// [`Program::plain`], and the numbers of the types the function tests
    /// a trait object for, in order. Such a number depends on what was made
    /// before, so the lines say `typeid` and the caller checks that one
    /// number stands for one number through the program.
    fn plain_with_types(&self, lines: &[String]) -> (Vec<String>, Vec<String>) {
        let mut out = Vec::new();
        let mut types = Vec::new();
        // The cell of a `lazy let` is numbered by the getters made before:
        // in a function, cells are named in the order they are met.
        let mut cells: Vec<String> = Vec::new();
        for line in lines {
            let mut words: Vec<String> = line.split(' ').map(|w| w.to_string()).collect();
            for w in &mut words {
                if w.strip_prefix("global.").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                    let at = cells.iter().position(|c| c == w).unwrap_or_else(|| {
                        cells.push(w.clone());
                        cells.len() - 1
                    });
                    *w = format!("global<{at}>");
                }
            }
            let site = |w: &str| format!("site<{}>", self.numbered(&self.data, w));
            let last = words.len() - 1;
            if words[0] == "vcall" && words.len() > 2 {
                // The key of the trait type.
                words[2] = "_".to_string();
            }
            if words[0] == "s" && words.len() > 8 {
                if words[5] == "assign" && ["bin", "un", "cast"].contains(&words[7].as_str()) {
                    words[last] = site(&words[last]);
                }
                if words[5] == "assign"
                    && words.len() > 11
                    && words[7..10] == ["bin", "Eq", "u64"]
                    && words[last] == "site<x>"
                    && words[10].strip_prefix("=d").is_some_and(|r| r.ends_with(".0.ptr"))
                    && let Some(n) = words[last - 1].strip_prefix("int.").and_then(|r| r.strip_suffix(".ptr"))
                    && n.bytes().all(|b| b.is_ascii_digit())
                {
                    types.push(n.to_string());
                    words[last - 1] = "typeid".to_string();
                }
                if words[5] == "call" && words[7] == "func" {
                    words[8] = format!("<{}>", self.numbered(&self.symbols, &words[8]));
                }
            } else if words[0] == "term" && words.len() > 1 && (words[1] == "fail" || words[1] == "trap") {
                words[last] = site(&words[last]);
            }
            out.push(words.iter().map(|w| self.word(w)).collect::<Vec<_>>().join(" "));
        }
        (out, types)
    }
}

/// The functions of `program` that `dovyc` lowered as this compiler did
/// and how many this compiler made; what differs is added to
/// `differences`.
fn compared(program: &str, want: &[u8], got: &[u8], differences: &mut Vec<String>) -> (usize, usize) {
    let want = Program::read(&String::from_utf8_lossy(want));
    let got = Program::read(&String::from_utf8_lossy(got));
    let mut same = 0;
    let total = want.functions.len();
    let (mut types, mut back) = (std::collections::HashMap::new(), std::collections::HashMap::new());
    for (name, symbol, _) in &got.functions {
        if symbol.contains("$$env$$") && !want.functions.iter().any(|f| f.1 == *symbol) {
            differences.push(format!("{program}: `{name}` is not a function the Rust compiler makes: {symbol}"));
        }
    }
    // Two types of one name, in two packages, give glue of one symbol:
    // each function of `dovyc` answers for one of this compiler's.
    let mut taken = vec![false; got.functions.len()];
    for (_, symbol, lines) in &want.functions {
        let (a, ta) = want.plain_with_types(lines);
        let named: Vec<usize> = (0..got.functions.len()).filter(|&i| got.functions[i].1 == *symbol).collect();
        let free: Vec<usize> = named.iter().copied().filter(|&i| !taken[i]).collect();
        let candidates = if free.is_empty() { named } else { free };
        let Some(&first) = candidates.first() else { continue };
        let at = candidates.iter().copied().find(|&i| got.plain(&got.functions[i].2) == a).unwrap_or(first);
        taken[at] = true;
        let (name, _, mine) = &got.functions[at];
        if name.starts_with("!unported") {
            continue;
        }
        // A kernel's GPU code (PTX, Metal source, AMD code objects) is
        // put in at build time, after lowering, which `mir-lower` stops
        // at (see selfhost_gpu.rs), so the placeholder stays.
        let short = name.rsplit('.').next().unwrap_or(name);
        if ["__kernelPtx_", "__kernelMsl_", "__kernelHsaco_", "__kernelSpirv_"].iter().any(|p| short.starts_with(p)) {
            same += 1;
            continue;
        }
        let (b, tb) = got.plain_with_types(mine);
        let clash = a == b
            && ta.iter().zip(&tb).any(|(x, y)| {
                types.entry(x.clone()).or_insert_with(|| y.clone()) != y
                    || back.entry(y.clone()).or_insert_with(|| x.clone()) != x
            });
        if clash {
            differences.push(format!("{program}: `{name}` tests for other types: {ta:?} against {tb:?}"));
        } else if a == b {
            same += 1;
        } else {
            let line = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            differences.push(format!(
                "{program}: `{name}` differs at line {line}:\n  rust: {:?}\n  dovy: {:?}",
                a.get(line),
                b.get(line)
            ));
        }
    }
    (same, total)
}

#[test]
fn the_dovy_compiler_lowers_functions_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let programs = programs();
    let some = std::env::var_os("DOVY_LOWER_ONLY").is_some();
    assert!(programs.len() > 15 || some, "only {} programs found", programs.len());
    let mut same = 0;
    let mut total = 0;
    let mut differences = Vec::new();
    for program in &programs {
        let want = dovy().arg("mir-text").arg(program).output().expect("runs dovy");
        if !want.status.success() {
            // A program this compiler rejects on this platform has no MIR.
            continue;
        }
        let name = Path::new(program).file_stem().unwrap().to_string_lossy().into_owned();
        let got = Command::new(&exe)
            .current_dir(root())
            .arg("mir-lower")
            .arg("src/compiler-rs/dovy_hir/src")
            .arg(program)
            .arg(&name)
            .output()
            .expect("runs dovyc");
        assert!(got.status.success(), "dovyc mir-lower failed on {program}:\n{}", String::from_utf8_lossy(&got.stderr));
        let (s, t) = compared(program, &want.stdout, &got.stdout, &mut differences);
        same += s;
        total += t;
    }
    assert!(differences.is_empty(), "{} functions differ:\n{}", differences.len(), differences.join("\n"));
    assert!(some || same >= FLOOR, "only {same} of {total} functions are lowered identically; the floor is {FLOOR}");
    println!("{same} of {total} functions lowered identically");
}

/// Programs that import packages, lowered with what they import: C calls
/// and callbacks, handlers registered by an annotation, a wrapped method,
/// a parser of the standard library, the launchers of `@Kernel` functions.
const WITH_IMPORTS: [&str; 7] =
    ["c_callbacks", "c_structs", "compress_levels", "events_on", "gpu_kernels", "json", "transactional"];

/// The functions of the programs of [`WITH_IMPORTS`] that `dovyc` does not
/// lower yet, at most. A count of those lowered identically would not do:
/// what the programs import differs between systems (2312 functions on
/// Linux, 2298 on Windows), while every one of them is lowered on each.
const UNPORTED_WITH_IMPORTS: usize = 0;

#[test]
fn the_dovy_compiler_lowers_programs_with_what_they_import() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut same = 0;
    let mut total = 0;
    let mut differences = Vec::new();
    for name in WITH_IMPORTS {
        let program = format!("tests/conformance/run/{name}.dovy");
        let want = dovy().arg("mir-text").arg(&program).output().expect("runs dovy");
        if !want.status.success() {
            // A program this compiler rejects on this platform has no MIR.
            continue;
        }
        let unit = dir.path().join(name);
        let out = dovy().arg("unit").arg(&program).arg(&unit).output().expect("runs dovy");
        assert!(out.status.success(), "dovy unit failed on {program}:\n{}", String::from_utf8_lossy(&out.stderr));
        let got = Command::new(&exe)
            .current_dir(root())
            .arg("unit-mir-lower")
            .arg("src/compiler-rs/dovy_hir/src")
            .arg(&unit)
            .arg(name)
            .output()
            .expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc unit-mir-lower failed on {program}:\n{}",
            String::from_utf8_lossy(&got.stderr)
        );
        let (s, t) = compared(&program, &want.stdout, &got.stdout, &mut differences);
        same += s;
        total += t;
    }
    assert!(differences.is_empty(), "{} functions differ:\n{}", differences.len(), differences.join("\n"));
    assert!(
        same + UNPORTED_WITH_IMPORTS >= total,
        "only {same} of {total} functions are lowered identically; at most {UNPORTED_WITH_IMPORTS} may be left unported"
    );
    println!("{same} of {total} functions lowered identically");
}

/// Projects of the repository, lowered as `dovy build` takes them, with
/// the projects and packages they depend on: a library with C calls, a
/// model of Dovy-DB over two others, and the compiler written in Dovy
/// itself. Every other project of the repository joins them with
/// `DOVY_SELFHOST_ALL=1`.
const PROJECTS: [&str; 3] = ["src/packages/kafka", "products/db/sql", "src/compiler"];

/// The rest of the repository's projects that build.
const MORE_PROJECTS: [&str; 22] = [
    "src/packages/keystore-java",
    "src/packages/drivers/mongo",
    "src/packages/drivers/mysql",
    "src/packages/drivers/postgres",
    "src/packages/drivers/sqlite",
    "products/db/core",
    "products/db/documents",
    "products/db/geo",
    "products/db/graph",
    "products/db/hybrid",
    "products/db/search",
    "products/db/timeseries",
    "products/db/vectors",
    "products/db/s3",
    "products/db/replica",
    "products/db/cluster",
    "products/db/server",
    "products/db/bench",
    "tests/features",
    "tutorials/code/01-hello-dovy/hello",
    "tutorials/code/09-projects-packages-and-tests/shop",
    "tutorials/code/10-dependencies/app",
];

/// The name a project's `dovy.toml` gives it.
fn project_name(project: &str) -> String {
    let text = std::fs::read_to_string(root().join(project).join("dovy.toml")).unwrap();
    let line = text.lines().find(|l| l.starts_with("name")).expect("a project has a name");
    line.split('"').nth(1).expect("the name is a string").to_string()
}

#[test]
fn the_dovy_compiler_lowers_the_projects_of_the_repository() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let all = std::env::var_os("DOVY_SELFHOST_ALL").is_some_and(|v| v == "1");
    let mut same = 0;
    let mut total = 0;
    let mut differences = Vec::new();
    for (i, project) in PROJECTS.iter().chain(MORE_PROJECTS.iter().filter(|_| all)).enumerate() {
        assert!(root().join(project).join("dovy.toml").is_file(), "{project} is not a project of the repository");
        let want = dovy().arg("mir-text").arg(project).output().expect("runs dovy");
        if !want.status.success() {
            // A project this compiler rejects on this platform has no MIR.
            continue;
        }
        // Without the project's tests and dev-dependencies, which a build
        // does not read.
        let unit = dir.path().join(format!("project{i}"));
        let out = dovy().arg("unit").arg("--build").arg(project).arg(&unit).output().expect("runs dovy");
        assert!(out.status.success(), "dovy unit failed on {project}:\n{}", String::from_utf8_lossy(&out.stderr));
        let got = Command::new(&exe)
            .current_dir(root())
            .arg("unit-mir-lower")
            .arg("src/compiler-rs/dovy_hir/src")
            .arg(&unit)
            .arg(project_name(project))
            .output()
            .expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc unit-mir-lower failed on {project}:\n{}",
            String::from_utf8_lossy(&got.stderr)
        );
        let (s, t) = compared(project, &want.stdout, &got.stdout, &mut differences);
        same += s;
        total += t;
    }
    assert!(differences.is_empty(), "{} functions differ:\n{}", differences.len(), differences.join("\n"));
    assert!(total > 0 && same == total, "only {same} of {total} functions are lowered identically");
    println!("{same} of {total} functions lowered identically");
}

/// Projects as `dovy test` lowers them, without the runner it generates:
/// with their test code and dev-dependencies, each `test` block a
/// function named by what the test is called.
#[test]
fn the_dovy_compiler_lowers_the_tests_of_projects() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut same = 0;
    let mut total = 0;
    let mut differences = Vec::new();
    for (i, project) in ["tutorials/code/09-projects-packages-and-tests/shop", "products/db/sql"].iter().enumerate() {
        let want = dovy().arg("mir-text").arg("--tests").arg(project).output().expect("runs dovy");
        if !want.status.success() {
            continue;
        }
        let unit = dir.path().join(format!("tests{i}"));
        let out = dovy().arg("unit").arg(project).arg(&unit).output().expect("runs dovy");
        assert!(out.status.success(), "dovy unit failed on {project}:\n{}", String::from_utf8_lossy(&out.stderr));
        let got = Command::new(&exe)
            .current_dir(root())
            .arg("unit-test-mir-lower")
            .arg("src/compiler-rs/dovy_hir/src")
            .arg(&unit)
            .arg(project_name(project))
            .output()
            .expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc unit-test-mir-lower failed on {project}:\n{}",
            String::from_utf8_lossy(&got.stderr)
        );
        assert!(String::from_utf8_lossy(&want.stdout).contains(&hex("test \"")), "{project} has no test");
        let (s, t) = compared(project, &want.stdout, &got.stdout, &mut differences);
        same += s;
        total += t;
    }
    assert!(differences.is_empty(), "{} functions differ:\n{}", differences.len(), differences.join("\n"));
    assert!(total > 0 && same == total, "only {same} of {total} functions are lowered identically");
    println!("{same} of {total} functions lowered identically");
}

/// `text` as the MIR's text writes it, in hexadecimal.
fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}
