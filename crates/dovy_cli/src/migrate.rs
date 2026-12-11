// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy migrate` (chapter 16). `dovy migrate kit --from python` writes the
//! porting kit of 16.12 to a directory, for any tool that drives a model:
//! the specification, the guide for the source language's developers, the
//! compatibility library and the pairs of original and translated code.
//! The files are compiled into `dovy`, so a kit always matches the
//! compiler that wrote it.

use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub enum MigrateAction {
    /// Write the porting kit for a source language to a directory (16.12).
    Kit {
        /// The source language: `python`.
        #[arg(long)]
        from: String,
        /// The directory to write; the default is `dovy-kit-<language>`.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run a program under a tracer and record the types its functions and
    /// fields actually had (16.2, step 2), then print the Dovy signatures
    /// they suggest.
    Profile {
        /// The source language: `python`.
        #[arg(long)]
        from: String,
        /// Where to write the recorded types as JSON; the default is
        /// `dovy-profile.json`.
        #[arg(long)]
        out: Option<PathBuf>,
        /// The directory whose files are profiled; the default is the
        /// script's directory.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Also write Dovy tests to this file: each calls a function with
        /// arguments a run saw and expects the result the original gave.
        #[arg(long)]
        tests: Option<PathBuf>,
        /// The script to run.
        script: PathBuf,
        /// Arguments for the script, after `--`.
        #[arg(last = true)]
        args: Vec<String>,
    },
}

/// The Python kit: its path in the kit, and its text.
pub(crate) const PYTHON: &[(&str, &str)] = &[
    ("SPEC.md", include_str!("../../../SPEC.md")),
    ("spec/00-tour.md", include_str!("../../../spec/00-tour.md")),
    ("spec/01-lexical.md", include_str!("../../../spec/01-lexical.md")),
    ("spec/02-types.md", include_str!("../../../spec/02-types.md")),
    ("spec/03-bindings-and-functions.md", include_str!("../../../spec/03-bindings-and-functions.md")),
    ("spec/04-type-members.md", include_str!("../../../spec/04-type-members.md")),
    ("spec/05-traits-and-inheritance.md", include_str!("../../../spec/05-traits-and-inheritance.md")),
    ("spec/06-visibility.md", include_str!("../../../spec/06-visibility.md")),
    ("spec/07-expressions.md", include_str!("../../../spec/07-expressions.md")),
    ("spec/08-control-flow.md", include_str!("../../../spec/08-control-flow.md")),
    ("spec/09-errors.md", include_str!("../../../spec/09-errors.md")),
    ("spec/10-memory.md", include_str!("../../../spec/10-memory.md")),
    ("spec/11-concurrency.md", include_str!("../../../spec/11-concurrency.md")),
    ("spec/12-modules-and-packages.md", include_str!("../../../spec/12-modules-and-packages.md")),
    ("spec/13-annotations-and-comptime.md", include_str!("../../../spec/13-annotations-and-comptime.md")),
    ("spec/14-numerics-and-ai.md", include_str!("../../../spec/14-numerics-and-ai.md")),
    ("spec/15-interop.md", include_str!("../../../spec/15-interop.md")),
    ("spec/16-migration.md", include_str!("../../../spec/16-migration.md")),
    ("spec/17-standard-library.md", include_str!("../../../spec/17-standard-library.md")),
    ("spec/18-tooling.md", include_str!("../../../spec/18-tooling.md")),
    ("spec/19-testing.md", include_str!("../../../spec/19-testing.md")),
    ("spec/20-debugging.md", include_str!("../../../spec/20-debugging.md")),
    ("spec/21-implementation.md", include_str!("../../../spec/21-implementation.md")),
    ("spec/22-grammar.md", include_str!("../../../spec/22-grammar.md")),
    ("spec/23-targets-and-execution.md", include_str!("../../../spec/23-targets-and-execution.md")),
    ("spec/24-conveniences.md", include_str!("../../../spec/24-conveniences.md")),
    ("spec/25-semantics.md", include_str!("../../../spec/25-semantics.md")),
    ("spec/26-evolution.md", include_str!("../../../spec/26-evolution.md")),
    ("spec/27-performance.md", include_str!("../../../spec/27-performance.md")),
    ("spec/28-collections-and-streams.md", include_str!("../../../spec/28-collections-and-streams.md")),
    ("spec/29-distributed-execution.md", include_str!("../../../spec/29-distributed-execution.md")),
    ("spec/30-user-interfaces.md", include_str!("../../../spec/30-user-interfaces.md")),
    ("docs/05-dovy-for-python-developers.md", include_str!("../../../docs/05-dovy-for-python-developers.md")),
    ("compat/py.dovy", include_str!("../../../std/compat/py.dovy")),
    ("compat/pyformat.dovy", include_str!("../../../std/compat/pyformat.dovy")),
    ("compat/pyobject.dovy", include_str!("../../../std/compat/pyobject.dovy")),
    ("pairs/classes.dovy", include_str!("../../../tests/porting/python/classes.dovy")),
    ("pairs/classes.py", include_str!("../../../tests/porting/python/classes.py")),
    ("pairs/collections.dovy", include_str!("../../../tests/porting/python/collections.dovy")),
    ("pairs/collections.py", include_str!("../../../tests/porting/python/collections.py")),
    ("pairs/errors.dovy", include_str!("../../../tests/porting/python/errors.dovy")),
    ("pairs/errors.py", include_str!("../../../tests/porting/python/errors.py")),
    ("pairs/formatting.dovy", include_str!("../../../tests/porting/python/formatting.dovy")),
    ("pairs/formatting.py", include_str!("../../../tests/porting/python/formatting.py")),
    ("pairs/iteration.dovy", include_str!("../../../tests/porting/python/iteration.dovy")),
    ("pairs/iteration.py", include_str!("../../../tests/porting/python/iteration.py")),
    ("pairs/numbers.dovy", include_str!("../../../tests/porting/python/numbers.dovy")),
    ("pairs/numbers.py", include_str!("../../../tests/porting/python/numbers.py")),
    ("pairs/records.dovy", include_str!("../../../tests/porting/python/records.dovy")),
    ("pairs/records.py", include_str!("../../../tests/porting/python/records.py")),
    ("pairs/strings.dovy", include_str!("../../../tests/porting/python/strings.dovy")),
    ("pairs/strings.py", include_str!("../../../tests/porting/python/strings.py")),
];

/// The kit's own index, which tells a model how to use the rest.
const PYTHON_README: &str = "\
# Dovy porting kit: Python

Written by `dovy migrate kit --from python` for `dovy` {version}. It teaches a model to translate Python into Dovy that behaves the same (spec 16.1).

Read in this order:

1. `docs/05-dovy-for-python-developers.md`: the language from a Python developer's side, and the forms whose results differ.
2. `spec/16-migration.md`: the pipeline, the compatibility table (16.4), the construct mapping (16.5) and the library mappings, with PyTorch to `ml` (16.6). Follow these tables; a translation that departs from them must say why.
3. `compat/`: the source of `compat.py` (`import compat.py`), which keeps Python's behaviour where Dovy's own forms differ.
4. `pairs/`: each `x.py` beside its translation `x.dovy`. Both print the same; the Dovy test suite checks it on every release.
5. `SPEC.md` and `spec/`: the full specification, with the grammar in chapter 22.

Rules for a translation:

- Translate one unit at a time, in dependency order, and give a source map from each Dovy line to the Python lines it comes from.
- Keep Python's behaviour: use a `compat.py` form wherever Dovy's own form could give a different result, and a native form only where the operands make the two agree.
- Type every function's parameters and results; use `dyn` only for values whose type changes at run time.
";

pub fn run(action: &MigrateAction) -> Result<(), String> {
    match action {
        MigrateAction::Kit { from, out } => {
            let files = kit(from)?;
            let out = out.clone().unwrap_or_else(|| PathBuf::from(format!("dovy-kit-{}", from.to_lowercase())));
            write(&out, &files)?;
            println!("wrote the {} porting kit ({} files) to {}", from.to_lowercase(), files.len(), out.display());
            Ok(())
        }
        MigrateAction::Profile { from, out, root, tests, script, args } => {
            if !matches!(from.to_lowercase().as_str(), "python" | "py") {
                return Err(format!(
                    "profiling is for Python (and PHP, later); `{from}` is typed already or not supported"
                ));
            }
            let out = out.clone().unwrap_or_else(|| PathBuf::from("dovy-profile.json"));
            let root = match root {
                Some(r) => r.clone(),
                None => script.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf(),
            };
            let tracer = std::env::temp_dir().join(format!("dovy-py-profile-{}.py", std::process::id()));
            std::fs::write(&tracer, PY_PROFILER).map_err(|e| format!("cannot write {}: {e}", tracer.display()))?;
            let status = std::process::Command::new(crate::python::interpreter())
                .arg("-I")
                .arg(&tracer)
                .arg(&out)
                .arg(&root)
                .arg(script)
                .args(args)
                .status();
            let _ = std::fs::remove_file(&tracer);
            let status = status
                .map_err(|e| format!("cannot run Python: {e}; install Python 3.12 or newer, or set DOVY_PYTHON"))?;
            let text = std::fs::read_to_string(&out).map_err(|_| {
                format!("the profiled program wrote no profile ({status}); Python 3.12 or newer is needed")
            })?;
            let profile: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", out.display()))?;
            print!("{}", signatures(&profile));
            if let Some(path) = tests {
                let (text, n) = recorded_tests(&profile);
                std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                eprintln!("wrote {n} recorded test{} to {}", if n == 1 { "" } else { "s" }, path.display());
            }
            eprintln!("recorded types in {}", out.display());
            if !status.success() {
                return Err(format!("the profiled program ended with {status}"));
            }
            Ok(())
        }
    }
}

/// The tracer, run by the user's Python.
const PY_PROFILER: &str = include_str!("py_profile.py");

/// Python's `snake_case` as Dovy's `camelCase`; dunder names stay.
fn camel(name: &str) -> String {
    if name.starts_with("__") || !name.contains('_') {
        return name.to_string();
    }
    let mut out = String::new();
    for (i, part) in name.trim_start_matches('_').split('_').filter(|p| !p.is_empty()).enumerate() {
        let mut chars = part.chars();
        match (i, chars.next()) {
            (0, Some(c)) => out.extend(std::iter::once(c).chain(chars)),
            (_, Some(c)) => out.extend(c.to_uppercase().chain(chars)),
            _ => {}
        }
    }
    out
}

/// The Dovy type for the union of types a value was seen with: one type
/// gives itself, `int` with `float` gives `f64`, `None` makes it nullable,
/// and anything else is `dyn`.
fn dovy_type(seen: &[serde_json::Value]) -> String {
    let kind = |n: &serde_json::Value| n["t"].as_str().unwrap_or("").to_string();
    let nullable = seen.iter().any(|n| kind(n) == "none");
    let rest: Vec<&serde_json::Value> = seen.iter().filter(|n| kind(n) != "none").collect();
    let ty = match rest.as_slice() {
        [] => "dyn".to_string(),
        [one] => single(one),
        many if many.iter().all(|n| matches!(kind(n).as_str(), "int" | "float")) => "f64".to_string(),
        _ => "dyn".to_string(),
    };
    if nullable && ty != "dyn" { format!("{ty}?") } else { ty }
}

fn single(n: &serde_json::Value) -> String {
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    match n["t"].as_str().unwrap_or("") {
        "bool" => "Bool".into(),
        "int" if n["big"].as_bool() == Some(true) => "BigInt".into(),
        "int" => "Int".into(),
        "float" => "f64".into(),
        "str" => "String".into(),
        "bytes" => "Bytes".into(),
        "list" => format!("List<{}>", dovy_type(&list(&n["of"]))),
        "set" => format!("Set<{}>", dovy_type(&list(&n["of"]))),
        "dict" => format!("Map<{}, {}>", dovy_type(&list(&n["k"])), dovy_type(&list(&n["v"]))),
        "tuple" => {
            let items: Vec<String> = list(&n["items"]).iter().map(|i| dovy_type(&list(i))).collect();
            format!("({})", items.join(", "))
        }
        "class" if n["module"].as_str() != Some("builtins") => {
            n["name"].as_str().unwrap_or("dyn").rsplit('.').next().unwrap_or("dyn").to_string()
        }
        _ => "dyn".into(),
    }
}

/// Dovy tests from the calls a profile recorded (16.1): each calls the
/// translated function, by its `camelCase` name, with arguments the
/// original saw, and expects the result it gave. Returns the text and the
/// number of tests.
pub(crate) fn recorded_tests(profile: &serde_json::Value) -> (String, usize) {
    let mut out = String::from(
        "// Recorded by `dovy migrate profile`: each test calls a translated function\n\
         // with arguments a run of the original saw, and expects its result (16.1).\n",
    );
    let mut n = 0;
    for f in profile["functions"].as_array().into_iter().flatten() {
        let name = camel(f["name"].as_str().unwrap_or("_"));
        for (i, e) in f["examples"].as_array().into_iter().flatten().enumerate() {
            let args: Vec<&str> = e["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
            let result = e["result"].as_str().unwrap_or("null");
            let call = format!("{name}({})", args.join(", "));
            let check = if result == "null" {
                format!("{call} == null")
            } else if e["text"].as_bool() == Some(true) {
                format!("\"${{{call}}}\" == \"${{{result}}}\"")
            } else {
                format!("{call} == {result}")
            };
            out.push_str(&format!(
                "\ntest \"{name}, {}:{}, call {}\" {{\n    assert {check}\n}}\n",
                f["file"].as_str().unwrap_or("?"),
                f["line"],
                i + 1
            ));
            n += 1;
        }
    }
    (out, n)
}

/// The signatures a profile suggests, as Dovy text with the source line
/// and call count of each, and a last line counting what stayed `dyn`.
pub(crate) fn signatures(profile: &serde_json::Value) -> String {
    let mut out = String::new();
    let (mut typed, mut dynamic) = (0, 0);
    let mut count = |t: &str| {
        if t.starts_with("dyn") {
            dynamic += 1;
        } else {
            typed += 1;
        }
    };
    for class in profile["classes"].as_array().into_iter().flatten() {
        let fields: Vec<String> = class["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| {
                let t = dovy_type(f["seen"].as_array().map(Vec::as_slice).unwrap_or(&[]));
                count(&t);
                format!("var {}: {t}", camel(f["name"].as_str().unwrap_or("_")))
            })
            .collect();
        out.push_str(&format!("class {}({})\n\n", class["name"].as_str().unwrap_or("_"), fields.join(", ")));
    }
    for f in profile["functions"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("_");
        let (owner, short) = match name.rsplit_once('.') {
            Some((o, s)) => (Some(o), s),
            None => (None, name),
        };
        let mut params = Vec::new();
        for (i, p) in f["params"].as_array().into_iter().flatten().enumerate() {
            let pname = p["name"].as_str().unwrap_or("_");
            if i == 0 && owner.is_some() && (pname == "self" || pname == "cls") {
                continue;
            }
            let t = dovy_type(p["seen"].as_array().map(Vec::as_slice).unwrap_or(&[]));
            count(&t);
            params.push(format!("{}: {t}", camel(pname)));
        }
        let result = if f["generator"].as_bool() == Some(true) {
            let t = dovy_type(f["yields"].as_array().map(Vec::as_slice).unwrap_or(&[]));
            count(&t);
            format!(": Seq<{t}>")
        } else {
            let seen = f["returns"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if seen.iter().all(|n| n["t"] == "none") {
                String::new()
            } else {
                let t = dovy_type(seen);
                count(&t);
                format!(": {t}")
            }
        };
        let place = format!(
            "// {}:{}, {} call{}{}",
            f["file"].as_str().unwrap_or("?"),
            f["line"],
            f["calls"],
            if f["calls"] == 1 { "" } else { "s" },
            owner.map(|o| format!(", in {o}")).unwrap_or_default()
        );
        out.push_str(&format!("{place}\nfun {}({}){result}\n\n", camel(short), params.join(", ")));
    }
    out.push_str(&format!(
        "// {typed} types seen as one static type, {dynamic} left `dyn`; types seen only in profiles are assumptions for the report (16.1)\n"
    ));
    out
}

/// The files of a language's kit, with its index first.
pub(crate) fn kit(language: &str) -> Result<Vec<(String, String)>, String> {
    match language.to_lowercase().as_str() {
        "python" | "py" => {
            let mut files =
                vec![("README.md".to_string(), PYTHON_README.replace("{version}", env!("CARGO_PKG_VERSION")))];
            files.extend(PYTHON.iter().map(|(p, t)| (p.to_string(), t.to_string())));
            Ok(files)
        }
        "java" | "php" | "rust" => Err(format!(
            "the porting kit for {language} is not written yet; it arrives with that language's migration (spec/roadmap.md)"
        )),
        _ => Err(format!("no porting kit for `{language}`: the source languages are python, java, php and rust")),
    }
}

fn write(out: &Path, files: &[(String, String)]) -> Result<(), String> {
    for (path, text) in files {
        let dest = out.join(path);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        std::fs::write(&dest, text).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    }
    Ok(())
}
