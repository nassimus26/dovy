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
    ("SPEC.md", include_str!("../../../../SPEC.md")),
    ("spec/00-tour.md", include_str!("../../../../spec/00-tour.md")),
    ("spec/01-lexical.md", include_str!("../../../../spec/01-lexical.md")),
    ("spec/02-types.md", include_str!("../../../../spec/02-types.md")),
    ("spec/03-bindings-and-functions.md", include_str!("../../../../spec/03-bindings-and-functions.md")),
    ("spec/04-type-members.md", include_str!("../../../../spec/04-type-members.md")),
    ("spec/05-traits-and-inheritance.md", include_str!("../../../../spec/05-traits-and-inheritance.md")),
    ("spec/06-visibility.md", include_str!("../../../../spec/06-visibility.md")),
    ("spec/07-expressions.md", include_str!("../../../../spec/07-expressions.md")),
    ("spec/08-control-flow.md", include_str!("../../../../spec/08-control-flow.md")),
    ("spec/09-errors.md", include_str!("../../../../spec/09-errors.md")),
    ("spec/10-memory.md", include_str!("../../../../spec/10-memory.md")),
    ("spec/11-concurrency.md", include_str!("../../../../spec/11-concurrency.md")),
    ("spec/12-modules-and-packages.md", include_str!("../../../../spec/12-modules-and-packages.md")),
    ("spec/13-annotations-and-comptime.md", include_str!("../../../../spec/13-annotations-and-comptime.md")),
    ("spec/14-numerics-and-ai.md", include_str!("../../../../spec/14-numerics-and-ai.md")),
    ("spec/15-interop.md", include_str!("../../../../spec/15-interop.md")),
    ("spec/16-migration.md", include_str!("../../../../spec/16-migration.md")),
    ("spec/17-standard-library.md", include_str!("../../../../spec/17-standard-library.md")),
    ("spec/18-tooling.md", include_str!("../../../../spec/18-tooling.md")),
    ("spec/19-testing.md", include_str!("../../../../spec/19-testing.md")),
    ("spec/20-debugging.md", include_str!("../../../../spec/20-debugging.md")),
    ("spec/21-implementation.md", include_str!("../../../../spec/21-implementation.md")),
    ("spec/22-grammar.md", include_str!("../../../../spec/22-grammar.md")),
    ("spec/23-targets-and-execution.md", include_str!("../../../../spec/23-targets-and-execution.md")),
    ("spec/24-conveniences.md", include_str!("../../../../spec/24-conveniences.md")),
    ("spec/25-semantics.md", include_str!("../../../../spec/25-semantics.md")),
    ("spec/26-evolution.md", include_str!("../../../../spec/26-evolution.md")),
    ("spec/27-performance.md", include_str!("../../../../spec/27-performance.md")),
    ("spec/28-collections-and-streams.md", include_str!("../../../../spec/28-collections-and-streams.md")),
    ("spec/29-distributed-execution.md", include_str!("../../../../spec/29-distributed-execution.md")),
    ("spec/30-user-interfaces.md", include_str!("../../../../spec/30-user-interfaces.md")),
    ("spec/31-scripting.md", include_str!("../../../../spec/31-scripting.md")),
    ("spec/32-facts.md", include_str!("../../../../spec/32-facts.md")),
    ("spec/33-costs-states-compatibility.md", include_str!("../../../../spec/33-costs-states-compatibility.md")),
    ("spec/34-effects.md", include_str!("../../../../spec/34-effects.md")),
    ("docs/05-dovy-for-python-developers.md", include_str!("../../../../docs/05-dovy-for-python-developers.md")),
    ("compat/py.dovy", include_str!("../../../std/compat/py.dovy")),
    ("compat/pyformat.dovy", include_str!("../../../std/compat/pyformat.dovy")),
    ("compat/pybig.dovy", include_str!("../../../std/compat/pybig.dovy")),
    ("compat/pylist.dovy", include_str!("../../../std/compat/pylist.dovy")),
    ("compat/pystr.dovy", include_str!("../../../std/compat/pystr.dovy")),
    ("compat/pyobject.dovy", include_str!("../../../std/compat/pyobject.dovy")),
    ("pairs/bigints.dovy", include_str!("../../../../tests/porting/python/bigints.dovy")),
    ("pairs/bigints.py", include_str!("../../../../tests/porting/python/bigints.py")),
    ("pairs/classes.dovy", include_str!("../../../../tests/porting/python/classes.dovy")),
    ("pairs/classes.py", include_str!("../../../../tests/porting/python/classes.py")),
    ("pairs/collections.dovy", include_str!("../../../../tests/porting/python/collections.dovy")),
    ("pairs/collections.py", include_str!("../../../../tests/porting/python/collections.py")),
    ("pairs/commandline.dovy", include_str!("../../../../tests/porting/python/commandline.dovy")),
    ("pairs/commandline.py", include_str!("../../../../tests/porting/python/commandline.py")),
    ("pairs/comprehensions.dovy", include_str!("../../../../tests/porting/python/comprehensions.dovy")),
    ("pairs/comprehensions.py", include_str!("../../../../tests/porting/python/comprehensions.py")),
    ("pairs/closures.dovy", include_str!("../../../../tests/porting/python/closures.dovy")),
    ("pairs/closures.py", include_str!("../../../../tests/porting/python/closures.py")),
    ("pairs/dunders.dovy", include_str!("../../../../tests/porting/python/dunders.dovy")),
    ("pairs/dunders.py", include_str!("../../../../tests/porting/python/dunders.py")),
    ("pairs/protocols.dovy", include_str!("../../../../tests/porting/python/protocols.dovy")),
    ("pairs/protocols.py", include_str!("../../../../tests/porting/python/protocols.py")),
    ("pairs/tasks.dovy", include_str!("../../../../tests/porting/python/tasks.dovy")),
    ("pairs/tasks.py", include_str!("../../../../tests/porting/python/tasks.py")),
    ("pairs/jsondata.dovy", include_str!("../../../../tests/porting/python/jsondata.dovy")),
    ("pairs/jsondata.py", include_str!("../../../../tests/porting/python/jsondata.py")),
    ("pairs/generics.dovy", include_str!("../../../../tests/porting/python/generics.dovy")),
    ("pairs/generics.py", include_str!("../../../../tests/porting/python/generics.py")),
    ("pairs/pipelines.dovy", include_str!("../../../../tests/porting/python/pipelines.dovy")),
    ("pairs/pipelines.py", include_str!("../../../../tests/porting/python/pipelines.py")),
    ("pairs/sklearn.dovy", include_str!("../../../../tests/porting/python/sklearn.dovy")),
    ("pairs/sklearn.py", include_str!("../../../../tests/porting/python/sklearn.py")),
    ("pairs/dates.dovy", include_str!("../../../../tests/porting/python/dates.dovy")),
    ("pairs/dates.py", include_str!("../../../../tests/porting/python/dates.py")),
    ("pairs/patterns.dovy", include_str!("../../../../tests/porting/python/patterns.dovy")),
    ("pairs/patterns.py", include_str!("../../../../tests/porting/python/patterns.py")),
    ("pairs/counting.dovy", include_str!("../../../../tests/porting/python/counting.dovy")),
    ("pairs/counting.py", include_str!("../../../../tests/porting/python/counting.py")),
    ("pairs/files.dovy", include_str!("../../../../tests/porting/python/files.dovy")),
    ("pairs/files.py", include_str!("../../../../tests/porting/python/files.py")),
    ("pairs/logs.dovy", include_str!("../../../../tests/porting/python/logs.dovy")),
    ("pairs/logs.py", include_str!("../../../../tests/porting/python/logs.py")),
    ("pairs/errors.dovy", include_str!("../../../../tests/porting/python/errors.dovy")),
    ("pairs/errors.py", include_str!("../../../../tests/porting/python/errors.py")),
    ("pairs/formatting.dovy", include_str!("../../../../tests/porting/python/formatting.dovy")),
    ("pairs/formatting.py", include_str!("../../../../tests/porting/python/formatting.py")),
    ("pairs/iteration.dovy", include_str!("../../../../tests/porting/python/iteration.dovy")),
    ("pairs/iteration.py", include_str!("../../../../tests/porting/python/iteration.py")),
    ("pairs/numbers.dovy", include_str!("../../../../tests/porting/python/numbers.dovy")),
    ("pairs/numbers.py", include_str!("../../../../tests/porting/python/numbers.py")),
    ("pairs/records.dovy", include_str!("../../../../tests/porting/python/records.dovy")),
    ("pairs/records.py", include_str!("../../../../tests/porting/python/records.py")),
    ("pairs/resources.dovy", include_str!("../../../../tests/porting/python/resources.dovy")),
    ("pairs/resources.py", include_str!("../../../../tests/porting/python/resources.py")),
    ("pairs/sharing.dovy", include_str!("../../../../tests/porting/python/sharing.dovy")),
    ("pairs/sharing.py", include_str!("../../../../tests/porting/python/sharing.py")),
    ("pairs/strings.dovy", include_str!("../../../../tests/porting/python/strings.dovy")),
    ("pairs/strings.py", include_str!("../../../../tests/porting/python/strings.py")),
    ("pairs/text.dovy", include_str!("../../../../tests/porting/python/text.dovy")),
    ("pairs/text.py", include_str!("../../../../tests/porting/python/text.py")),
];

/// The kit's own index, which tells a model how to use the rest.
const PYTHON_README: &str = "\
# Dovy porting kit: Python

Written by `dovy migrate kit --from python` for `dovy` {version}. It teaches a model to translate Python into Dovy that behaves the same (spec 16.1).

Read in this order:

1. `docs/05-dovy-for-python-developers.md`: the language from a Python developer's side, and the forms whose results differ.
2. `spec/16-migration.md`: the pipeline, the compatibility table (16.4), the construct mapping (16.5) and the library mappings, with PyTorch to `ml` (16.6). Follow these tables; a translation that departs from them must say why.
3. `compat/`: the source of `compat.py` (`import dovy.compat.py`), which keeps Python's behaviour where Dovy's own forms differ.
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
/// original saw, and expects the result it gave; a method is called on the
/// receiver it saw, and the fields the call changed are checked after. Returns the text and the
/// number of tests.
pub(crate) fn recorded_tests(profile: &serde_json::Value) -> (String, usize) {
    let mut out = String::from(
        "// Recorded by `dovy migrate profile`: each test calls a translated function\n\
         // with arguments a run of the original saw, and expects its result (16.1).\n",
    );
    let mut n = 0;
    for f in profile["functions"].as_array().into_iter().flatten() {
        let qualified = f["name"].as_str().unwrap_or("_");
        // A method, `Class.method`, is called on the receiver it saw.
        let method = qualified.split_once('.').map(|(class, m)| (class.to_string(), camel(m)));
        let name = match &method {
            Some((class, m)) => format!("{class}.{m}"),
            None => camel(qualified),
        };
        // Only `None` ever returned: the translation returns `Unit`.
        let unit = f["returns"].as_array().is_some_and(|r| !r.is_empty() && r.iter().all(|t| t["t"] == "none"));
        for (i, e) in f["examples"].as_array().into_iter().flatten().enumerate() {
            let mut args: Vec<String> =
                e["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
            let result = e["result"].as_str().unwrap_or("null");
            let mut body = String::new();
            // An argument the call changed is the caller's variable, passed
            // `&` to an `inout` parameter and checked after the call.
            let mut after = Vec::new();
            for c in e["inout"].as_array().into_iter().flatten() {
                let Some(k) = c[0].as_u64().map(|k| k as usize).filter(|&k| k < args.len()) else { continue };
                let param = &f["params"][k];
                let var = camel(param["name"].as_str().unwrap_or("arg"));
                let ty = dovy_type(param["seen"].as_array().map(Vec::as_slice).unwrap_or(&[]));
                body.push_str(&format!("    var {var}: {ty} = {}\n", args[k]));
                args[k] = format!("&{var}");
                after.push(format!("    assert {var} == {}\n", c[1].as_str().unwrap_or("null")));
            }
            let call = match &method {
                Some((_, m)) => {
                    if args.is_empty() {
                        continue;
                    }
                    body.push_str(&format!("    let receiver = {}\n", args.remove(0)));
                    format!("receiver.{m}({})", args.join(", "))
                }
                None => format!("{name}({})", args.join(", ")),
            };
            if unit {
                body.push_str(&format!("    {call}\n"));
            } else if result == "null" {
                body.push_str(&format!("    assert {call} == null\n"));
            } else if e["text"].as_bool() == Some(true) {
                body.push_str(&format!("    assert \"${{{call}}}\" == \"${{{result}}}\"\n"));
            } else {
                body.push_str(&format!("    assert {call} == {result}\n"));
            }
            for c in e["changed"].as_array().into_iter().flatten() {
                let field = camel(c[0].as_str().unwrap_or("_"));
                body.push_str(&format!("    assert receiver.{field} == {}\n", c[1].as_str().unwrap_or("null")));
            }
            body.extend(after);
            out.push_str(&format!(
                "\ntest \"{name}, {}:{}, call {}\" {{\n{body}}}\n",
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
            // A recorded call changed the argument in place.
            let changed = f["examples"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|e| e["inout"].as_array().into_iter().flatten())
                .any(|c| c[0].as_u64() == Some(i as u64));
            params.push(format!("{}: {}{t}", camel(pname), if changed { "inout " } else { "" }));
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

/// `dovy migrate --from python FILES...` (16.2, step 4): translates the
/// program unit by unit, in dependency order, by a model, and checks the
/// result.
#[derive(clap::Args, Default)]
pub struct MigrateArgs {
    /// The source language: `python`.
    #[arg(long)]
    from: Option<String>,
    /// The Python files or directories to migrate; the first file's
    /// module-level code becomes `main`.
    paths: Vec<PathBuf>,
    /// The Dovy project to write; the default is `dovy-migrated`.
    #[arg(long)]
    out: Option<PathBuf>,
    /// The model, as a command that reads a prompt on standard input and
    /// prints Dovy code, such as a model's command-line client
    /// (`DOVY_MIGRATE_MODEL` by default).
    #[arg(long)]
    model_command: Option<String>,
    /// The types `dovy migrate profile` recorded (`dovy-profile.json`),
    /// which guide each unit.
    #[arg(long)]
    types: Option<PathBuf>,
    /// Recorded tests from `dovy migrate profile --tests`, run against the
    /// translation.
    #[arg(long)]
    tests: Option<PathBuf>,
    /// Write each unit's prompt to `prompts/` and call no model.
    #[arg(long)]
    dry_run: bool,
    /// How many times a unit that fails to compile or fails its recorded
    /// tests is translated again, with the failure in its prompt.
    #[arg(long, default_value_t = 2)]
    retries: usize,
    /// Also run the first file with Python and the translation with
    /// `dovy run`, with no input, and require the same output (16.1).
    #[arg(long)]
    compare: bool,
    /// Fail when a unit still fails after its retries, instead of keeping
    /// that function in Python, called over the bridge (16.2, step 6).
    #[arg(long)]
    strict: bool,
}

/// The units splitter, run by the user's Python.
const PY_UNITS: &str = include_str!("py_units.py");

/// A unit of translation: a top-level function or class, or a module's
/// remaining statements.
struct Unit {
    file: usize,
    name: String,
    kind: String,
    start: u64,
    end: u64,
    source: String,
    uses: Vec<String>,
    /// What the analyses of 16.3 found: `check`, `text`, and for some a `name`.
    facts: Vec<serde_json::Value>,
    /// A function's parameters, with their defaults as Dovy source (`?`
    /// when not a constant).
    params: Vec<(String, Option<String>)>,
}

pub fn migrate(args: &MigrateArgs) -> Result<(), String> {
    match args.from.as_deref().map(str::to_lowercase).as_deref() {
        Some("python" | "py") => {}
        Some(other) => return Err(format!("`dovy migrate --from {other}` is not written yet; Python is")),
        None => return Err("say which language to migrate from: `dovy migrate --from python FILES...`".into()),
    }
    let files = python_files(&args.paths)?;
    if files.is_empty() {
        return Err("no Python files to migrate".into());
    }
    let model = match (&args.model_command, args.dry_run) {
        (Some(m), _) => Some(m.clone()),
        (None, true) => None,
        (None, false) => Some(std::env::var("DOVY_MIGRATE_MODEL").map_err(|_| {
            "give the model with --model-command (a command that reads a prompt on stdin and prints Dovy code) \
             or DOVY_MIGRATE_MODEL, or write the prompts with --dry-run"
                .to_string()
        })?),
    };
    let (names, units, statements, imports) = split_units(&files)?;
    let order = dependency_order(&units);
    let out = args.out.clone().unwrap_or_else(|| PathBuf::from("dovy-migrated"));
    let profile = match &args.types {
        Some(p) => {
            Some(std::fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display())).and_then(|t| {
                serde_json::from_str::<serde_json::Value>(&t).map_err(|e| format!("{}: {e}", p.display()))
            })?)
        }
        None => None,
    };
    std::fs::create_dir_all(out.join("src")).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let package = out
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect())
        .unwrap_or_else(|| "migrated".to_string());
    std::fs::write(
        out.join("dovy.toml"),
        format!("[package]\nname = \"{package}\"\nversion = \"0.1.0\"\nedition = \"2027\"\nmigrated = true\n"),
    )
    .map_err(|e| format!("cannot write the manifest: {e}"))?;
    let guide = PYTHON.iter().find(|(p, _)| p.starts_with("docs/")).map(|(_, t)| *t).unwrap_or("");
    let mut translated: Vec<Option<String>> = vec![None; units.len()];
    let mut prompts: Vec<String> = vec![String::new(); units.len()];
    for (step, &u) in order.iter().enumerate() {
        let unit = &units[u];
        let deps: Vec<String> = unit
            .uses
            .iter()
            .filter_map(|n| units.iter().position(|o| &o.name == n))
            .filter_map(|d| translated[d].clone())
            .collect();
        let prompt = prompt(unit, &names[unit.file], u == first_module(&units), guide, profile.as_ref(), &deps);
        prompts[u] = prompt.clone();
        match &model {
            None => {
                let dir = out.join("prompts");
                std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
                let name = format!("{:03}-{}.txt", step + 1, unit.name.trim_matches(|c| c == '<' || c == '>'));
                std::fs::write(dir.join(name), &prompt).map_err(|e| format!("cannot write a prompt: {e}"))?;
            }
            Some(command) => {
                eprintln!("translating {}:{} ({} {})", names[unit.file], unit.start, unit.kind, unit.name);
                translated[u] = Some(ask_model(command, &prompt)?);
            }
        }
    }
    if model.is_none() {
        println!("wrote {} prompts to {}, in dependency order", units.len(), out.join("prompts").display());
        return Ok(());
    }
    if let Some(tests) = &args.tests {
        let text = std::fs::read_to_string(tests).map_err(|e| format!("cannot read {}: {e}", tests.display()))?;
        std::fs::write(out.join("src").join("recorded_test.dovy"), text)
            .map_err(|e| format!("cannot write the recorded tests: {e}"))?;
    }
    let dovy = std::env::current_exe().map_err(|e| format!("cannot find dovy itself: {e}"))?;
    let command = model.as_deref().unwrap_or("");
    let mut retried = 0;
    let mut second: Vec<usize> = Vec::new();
    let mut passed: Option<usize> = None;
    // The line coverage of the translation by the recorded tests.
    let mut covered: Option<String> = None;
    let mut bridged: Vec<usize> = Vec::new();
    // Steps 5 and 6: a unit that does not compile, or whose recorded tests
    // fail, is translated again with the failure in hand, up to
    // `--retries` times; the units it uses go first.
    loop {
        let spans = assemble(&out, &files, &names, &units, &order, &translated)?;
        let check = std::process::Command::new(&dovy)
            .arg("check")
            .current_dir(&out)
            .env("NO_COLOR", "1")
            .output()
            .map_err(|e| format!("cannot run dovy check: {e}"))?;
        let mut failures: Vec<(usize, String)> = Vec::new();
        let report;
        if !check.status.success() {
            report = String::from_utf8_lossy(&check.stderr).into_owned();
            for block in diagnostics(&report) {
                if let Some(u) = located(&block, &spans) {
                    failures.push((u, block));
                }
            }
        } else if args.tests.is_some() {
            let test = std::process::Command::new(&dovy)
                .args(["test", "--coverage"])
                .current_dir(&out)
                .env("NO_COLOR", "1")
                .output()
                .map_err(|e| format!("cannot run dovy test: {e}"))?;
            if test.status.success() {
                let out = String::from_utf8_lossy(&test.stdout).into_owned() + &String::from_utf8_lossy(&test.stderr);
                passed = out.lines().find_map(|l| l.strip_prefix("test result: ok. ")?.split(' ').next()?.parse().ok());
                covered = out.lines().find_map(|l| l.strip_prefix("coverage: ")).map(str::to_string);
                report = String::new();
            } else {
                report = String::from_utf8_lossy(&test.stdout).into_owned() + &String::from_utf8_lossy(&test.stderr);
            }
            for block in report.split("\n\n").filter(|b| b.starts_with("FAIL test \"")) {
                let name = block.trim_start_matches("FAIL test \"").split(',').next().unwrap_or("");
                if let Some(u) = units.iter().position(|o| camel(&o.name) == name) {
                    failures.push((u, block.to_string()));
                }
            }
        } else {
            report = String::new();
        }
        // Step 4 of 16.2: a translation that departs from what the analyses
        // found is wrong too, unless it says why.
        let mut report = report;
        for &u in order.iter().filter(|u| !bridged.contains(u)) {
            for d in departures(&units[u], translated[u].as_deref().unwrap_or("")) {
                report.push_str(&format!("{}: {d}\n", units[u].name));
                failures.push((u, d));
            }
        }
        if failures.is_empty() && report.is_empty() {
            break;
        }
        let failing: Vec<usize> = {
            let mut f: Vec<usize> = failures.iter().map(|x| x.0).collect();
            f.sort();
            f.dedup();
            // Only the units none of whose dependencies fail too.
            f.iter()
                .copied()
                .filter(|&u| !units[u].uses.iter().any(|n| f.iter().any(|&o| &units[o].name == n)))
                .collect()
        };
        // Each round bridges what newly fails; a bridged unit that still
        // fails ends the migration.
        if retried >= args.retries
            && !failing.is_empty()
            && !args.strict
            && failing.iter().all(|u| !bridged.contains(u))
        {
            // Step 6: what still fails stays in Python, over the bridge.
            if let Some(stubs) = bridge(&out, &names, &units, &imports, &failing, profile.as_ref()) {
                for (u, stub) in stubs {
                    eprintln!(
                        "keeping {}:{} ({} {}) in Python, called over the bridge",
                        names[units[u].file], units[u].start, units[u].kind, units[u].name
                    );
                    translated[u] = Some(stub);
                    bridged.push(u);
                }
                continue;
            }
        }
        if retried >= args.retries || failing.is_empty() {
            eprint!("{report}");
            let what = if !check.status.success() {
                "does not compile"
            } else if report.contains("departs from the analyses") {
                "departs from the analyses"
            } else {
                "compiles, but recorded tests fail"
            };
            return Err(format!("the translation in {} {what} (above)", out.display()));
        }
        retried += 1;
        second.extend(failing.iter().copied());
        for u in failing {
            let errors: Vec<&str> = failures.iter().filter(|x| x.0 == u).map(|x| x.1.as_str()).collect();
            eprintln!(
                "translating {}:{} ({} {}) again",
                names[units[u].file], units[u].start, units[u].kind, units[u].name
            );
            let again = format!(
                "{}\n\nYour previous answer for this unit was:\n{}\n\nIt failed:\n{}\n\nAnswer with the corrected unit, Dovy code only.\n",
                prompts[u],
                translated[u].as_deref().unwrap_or(""),
                errors.join("\n\n")
            );
            translated[u] = Some(ask_model(command, &again)?);
        }
    }
    if args.compare {
        let python = std::process::Command::new(crate::python::interpreter())
            .arg("-I")
            .arg(&files[0])
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("cannot run Python: {e}"))?;
        let ours = std::process::Command::new(&dovy)
            .arg("run")
            .current_dir(&out)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("cannot run the translation: {e}"))?;
        let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
        if text(&python.stdout) != text(&ours.stdout) || python.status.success() != ours.status.success() {
            return Err(format!(
                "the translation's output differs from the original's\n--- {}\n{}--- {}\n{}",
                files[0].display(),
                text(&python.stdout),
                out.display(),
                text(&ours.stdout)
            ));
        }
    }
    // The performance section: the original under Python against the
    // translation built for release, each run three times without input.
    let mut timing = None;
    if args.compare {
        let built = std::process::Command::new(&dovy)
            .args(["build", "--release"])
            .current_dir(&out)
            .output()
            .map_err(|e| format!("cannot run dovy build: {e}"))?;
        let binary = out.join("target/release").join(format!("{package}{}", std::env::consts::EXE_SUFFIX));
        if built.status.success() {
            let python = crate::python::interpreter();
            let before = measure(&[python.as_ref(), "-I".as_ref(), files[0].as_os_str()]);
            let after = measure(&[binary.as_os_str()]);
            timing = before.zip(after);
        }
    }
    second.sort();
    second.dedup();
    let assumptions = profile.as_ref().map(|p| {
        let text = signatures(p);
        text.lines()
            .filter(|l| l.starts_with("fun ") || l.starts_with("class "))
            .map(|l| l.matches(": ").count())
            .sum::<usize>()
    });
    let compat = translated.iter().flatten().map(|t| t.matches("py.").count()).sum::<usize>();
    let percent = |n: usize| if units.is_empty() { 0.0 } else { 100.0 * n as f64 / units.len() as f64 };
    let row = |label: &str, value: String| format!("{label:<26}{value}\n");
    let mut report =
        format!("Migration report: {} (Python)\n\n", out.file_name().and_then(|n| n.to_str()).unwrap_or("?"));
    report.push_str(&row("Files migrated", format!("{} of {}", names.len(), names.len())));
    report.push_str(&row("Units", format!("{}", units.len())));
    report.push_str(&row("Model", format!("`{command}`")));
    report.push_str(&row(
        "Translated",
        format!(
            "{:.1} %   (all checked; {:.1} % on a later attempt)",
            100.0 - percent(bridged.len()),
            percent(second.iter().filter(|u| !bridged.contains(u)).count())
        ),
    ));
    if !bridged.is_empty() {
        let mut which: Vec<&str> = bridged.iter().map(|&u| units[u].name.as_str()).collect();
        which.sort();
        report.push_str(&row(
            "Left on the Python bridge",
            format!("{:.1} %    ({})", percent(bridged.len()), which.join(", ")),
        ));
    }
    report.push_str(&row(
        "Recorded tests",
        match (args.tests.is_some(), passed) {
            (true, Some(n)) => format!("{n} of {n} passing"),
            (true, None) => "passing".to_string(),
            (false, _) => "none given (dovy migrate profile --tests)".to_string(),
        },
    ));
    if let Some(c) = &covered {
        report.push_str(&row("Translation covered", format!("{c}, by the recorded tests")));
    }
    report.push_str(&row(
        "Same output",
        if args.compare { "yes, run without input".to_string() } else { "not compared (--compare)".to_string() },
    ));
    report.push_str(&row(
        "Unverified assumptions",
        match assumptions {
            Some(n) => format!("{n}          (types seen only in the profile)"),
            None => "no profile given (--types)".to_string(),
        },
    ));
    report.push_str(&row("compat.py uses", format!("{compat}          (forms kept for Python's behaviour)")));
    if let Some(lines) = profile.as_ref().and_then(|p| p["lines"].as_object()) {
        let (mut ran, mut all) = (0usize, 0usize);
        for (name, stmts) in names.iter().zip(&statements) {
            let seen: Vec<u64> = lines
                .iter()
                .filter(|(k, _)| Path::new(k.as_str()).file_name().and_then(|n| n.to_str()) == Some(name.as_str()))
                .flat_map(|(_, v)| v.as_array().into_iter().flatten().filter_map(|l| l.as_u64()))
                .collect();
            all += stmts.len();
            ran += stmts.iter().filter(|l| seen.contains(l)).count();
        }
        if all > 0 {
            report.push_str(&row(
                "Lines executed",
                format!(
                    "{:.1} %     of the original's statements, in the profiled run",
                    100.0 * ran as f64 / all as f64
                ),
            ));
        }
    }
    let code: String = translated.iter().flatten().map(|t| format!("{t}\n")).collect();
    let declared = |kind: &str| {
        code.lines()
            .filter(|l| {
                let l = l.trim_start_matches("internal ").trim_start_matches("pub ");
                l.strip_prefix(&format!("{kind} ")).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))
            })
            .count()
    };
    let shared = declared("shared class");
    report.push_str(&format!(
        "\nTypes   value {}   class {}   shared class {shared}   trait {}   enum {}\n",
        declared("value"),
        declared("class"),
        declared("trait"),
        declared("enum")
    ));
    if let Some(((t0, m0), (t1, m1))) = timing {
        let mb = |m: Option<u64>| m.map(|k| format!("{:.1} MB", k as f64 / 1024.0)).unwrap_or_else(|| "?".into());
        report.push_str(&format!("\n{:<20}{:<12}{}\n", "", "before", "after"));
        let (t0, t1) = (format!("{t0:.3} s"), format!("{t1:.3} s"));
        report.push_str(&format!("{:<20}{t0:<12}{t1}\n", "Run time"));
        report.push_str(&format!("{:<20}{:<12}{}\n", "Peak memory", mb(m0), mb(m1)));
    }
    std::fs::write(out.join("migration-report.txt"), &report).map_err(|e| format!("cannot write the report: {e}"))?;
    println!("{report}");
    println!(
        "migrated {} units from {} file{} to {}{}{}",
        units.len(),
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        out.display(),
        if args.tests.is_some() { "; the recorded tests pass" } else { "" },
        if args.compare { "; it prints what the original prints" } else { "" }
    );
    Ok(())
}

/// The best of three runs of a program without input: seconds, and the
/// peak resident memory in KiB where the platform reports it (through
/// Python's `resource`, which every Unix has).
fn measure(command: &[&std::ffi::OsStr]) -> Option<(f64, Option<u64>)> {
    const HARNESS: &str = "import subprocess, sys, time\n\
        try:\n    import resource\nexcept ImportError:\n    resource = None\n\
        t = time.perf_counter()\n\
        r = subprocess.run(sys.argv[1:], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)\n\
        t = time.perf_counter() - t\n\
        m = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss if resource else -1\n\
        m = m // 1024 if sys.platform == 'darwin' and m > 0 else m\n\
        print(t, m, r.returncode)\n";
    let mut best: Option<(f64, Option<u64>)> = None;
    for _ in 0..3 {
        let output = std::process::Command::new(crate::python::interpreter())
            .args(["-I", "-c", HARNESS])
            .args(command)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let mut parts = text.split_whitespace();
        let t: f64 = parts.next()?.parse().ok()?;
        let m: i64 = parts.next()?.parse().ok()?;
        let memory = u64::try_from(m).ok().filter(|&m| m > 0);
        best = Some(match best {
            Some((bt, bm)) => (bt.min(t), bm.max(memory)),
            None => (t, memory),
        });
    }
    best
}

/// Writes the project's files from the units' Dovy, in dependency order
/// within each file and with imports first, and returns where each unit
/// landed: the unit, its file under `src/`, and its first and last lines.
/// Each part is preceded by its source map (16.8), `// FILE:FIRST-LAST`,
/// FILE being the original's path from the project's directory, which the
/// language server follows to show the original beside the translation.
fn assemble(
    out: &Path,
    sources: &[PathBuf],
    names: &[String],
    units: &[Unit],
    order: &[usize],
    translated: &[Option<String>],
) -> Result<Vec<(usize, String, usize, usize)>, String> {
    let mut spans = Vec::new();
    let standard = crate::stdlib::modules();
    for (f, name) in names.iter().enumerate() {
        // The first file holds `main`, so it is the package's main file.
        let file = format!("{}.dovy", if f == 0 { "main".to_string() } else { dovy_file_name(name) });
        let mut imports: Vec<String> = Vec::new();
        let mut parts: Vec<(usize, String)> = Vec::new();
        for &u in order {
            if units[u].file != f {
                continue;
            }
            let mut code = Vec::new();
            for line in translated[u].as_deref().unwrap_or("").lines() {
                if line.starts_with("import ") {
                    // Under the official name (17.2), whichever one it was written with.
                    let line = dovy_hir::official_import(line, |m| standard.contains(m));
                    if !imports.contains(&line) {
                        imports.push(line);
                    }
                } else {
                    code.push(line);
                }
            }
            parts.push((u, code.join("\n").trim_matches('\n').to_string()));
        }
        let mut text = format!("// Translated by `dovy migrate` from {name}; each part names its original lines.\n");
        if !imports.is_empty() {
            text.push('\n');
            text.push_str(&imports.join("\n"));
            text.push('\n');
        }
        let original = sources.get(f).map(|p| relative_path(out, p)).unwrap_or_else(|| name.clone());
        for (u, code) in parts {
            text.push_str(&format!("\n// {original}:{}-{}\n", units[u].start, units[u].end));
            let first = text.lines().count() + 1;
            text.push_str(&code);
            text.push('\n');
            spans.push((u, file.clone(), first, text.lines().count()));
        }
        let dest = out.join("src").join(&file);
        std::fs::write(&dest, text).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    }
    Ok(spans)
}

/// `to` as a path from the directory `from`, with `/` between its parts
/// (`../app/shop.py`); absolute when the two share no root.
fn relative_path(from: &Path, to: &Path) -> String {
    let (Ok(from), Ok(to)) = (std::fs::canonicalize(from), std::fs::canonicalize(to)) else {
        return to.to_string_lossy().replace('\\', "/");
    };
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = vec!["..".to_string(); a.len() - common];
    parts.extend(b[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    parts.join("/")
}

/// The errors of `dovy check`'s output, one block each.
fn diagnostics(output: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    for line in output.lines() {
        if line.starts_with("error") || line.starts_with("warning") {
            blocks.push(String::new());
        }
        if let Some(b) = blocks.last_mut() {
            b.push_str(line);
            b.push('\n');
        }
    }
    blocks.into_iter().filter(|b| b.starts_with("error") && b.contains("-->")).collect()
}

/// The unit a diagnostic points into, from its `--> src/file.dovy:line`.
fn located(block: &str, spans: &[(usize, String, usize, usize)]) -> Option<usize> {
    let at = block.lines().find_map(|l| l.trim_start().strip_prefix("--> "))?;
    let mut parts = at.rsplitn(3, ':');
    let (_col, line, path) = (parts.next()?, parts.next()?.parse::<usize>().ok()?, parts.next()?);
    let file = Path::new(path).file_name()?.to_str()?;
    spans.iter().find(|s| s.1 == file && s.2 <= line && line <= s.3).map(|s| s.0)
}

/// Keeps failing functions in Python (16.2, step 6): writes each file's
/// imports and functions and classes to `python/<file>_original.py`, which
/// the program finds (chapter 15), and gives each failing function a Dovy
/// stub with the profiled signature, or `dyn` where none was seen, that
/// calls the original. `None` when a failing unit cannot be bridged: the
/// module's code, a class, or a function that changes an argument in place,
/// whose change a converted argument would not carry back.
fn bridge(
    out: &Path,
    names: &[String],
    units: &[Unit],
    imports: &[String],
    failing: &[usize],
    profile: Option<&serde_json::Value>,
) -> Option<Vec<(usize, String)>> {
    if failing.iter().any(|&u| units[u].kind != "function" || units[u].facts.iter().any(|f| f["check"] == "inout")) {
        return None;
    }
    let dir = out.join("python");
    std::fs::create_dir_all(&dir).ok()?;
    let module = |f: usize| format!("{}_original", dovy_file_name(&names[f]).trim_end_matches('_'));
    let mut files: Vec<usize> = failing.iter().map(|&u| units[u].file).collect();
    files.sort();
    files.dedup();
    for &f in &files {
        let mut text = format!("# The original {}, kept for what `dovy migrate` left in Python.\n", names[f]);
        text.push_str(&imports[f]);
        for u in units.iter().filter(|u| u.file == f && u.kind != "module") {
            text.push_str("\n\n");
            text.push_str(u.source.trim_end());
            text.push('\n');
        }
        std::fs::write(dir.join(format!("{}.py", module(f))), text).ok()?;
    }
    let seen = profile.map(signatures).unwrap_or_default();
    let mut stubs = Vec::new();
    for &u in failing {
        let unit = &units[u];
        let name = camel(&unit.name);
        // The profiled signature, `fun name(a: A, b: B): R`, if any.
        let signature = seen.lines().find(|l| l.starts_with(&format!("fun {name}(")));
        let (types, result) = match signature {
            Some(l) => {
                let inner = &l[l.find('(')? + 1..l.rfind(')')?];
                let types: Vec<String> = split_params(inner)
                    .iter()
                    .map(|p| p.split_once(": ").map(|x| x.1).unwrap_or("dyn").to_string())
                    .collect();
                let result = l[l.rfind(')')? + 1..].trim().strip_prefix(':').map(|r| r.trim().to_string());
                (types, result)
            }
            None => (vec!["dyn".to_string(); unit.params.len()], Some("dyn".to_string())),
        };
        if types.len() != unit.params.len() || unit.params.iter().any(|p| p.1.as_deref() == Some("?")) {
            return None;
        }
        let params: Vec<String> = unit
            .params
            .iter()
            .zip(&types)
            .map(|((p, d), t)| match d {
                Some(d) => format!("{}: {t} = {d}", camel(p)),
                None => format!("{}: {t}", camel(p)),
            })
            .collect();
        let args: Vec<String> = unit.params.iter().map(|p| camel(&p.0)).collect();
        let alias = camel(&module(unit.file));
        let call = format!("{alias}.{}({})", unit.name, args.join(", "));
        let body = match &result {
            Some(r) if r == "dyn" => format!(": dyn = {call}"),
            Some(r) => format!(": {r} = {call} as {r}"),
            None => format!(" {{\n    {call}\n}}"),
        };
        stubs.push((
            u,
            format!(
                "import py \"{}\" as {alias}\n\n// Left in Python by `dovy migrate`: it failed every translation (16.2, step 6).\ninternal fun {name}({}){body}",
                module(unit.file),
                params.join(", ")
            ),
        ));
    }
    Some(stubs)
}

/// The parameters of a signature's list, split at its top-level commas.
fn split_params(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !text[start..].trim().is_empty() {
        out.push(text[start..].trim());
    }
    out
}

/// The facts of 16.3 a unit's Dovy departs from, each with the reason:
/// a nullable parameter or result written without `?`, a parameter changed
/// in place written without `inout`, a value written as
/// a class or the reverse, a class that locks written without `shared`.
/// A `// departs:` comment that names the fact's subject lets it be.
fn departures(unit: &Unit, code: &str) -> Vec<String> {
    let justified = |subject: &str| code.lines().any(|l| l.contains("// departs:") && l.contains(subject));
    let declares = |word: &str, name: &str| {
        code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .collect::<Vec<_>>()
            .windows(2)
            .any(|w| w[0] == word && w[1] == name)
    };
    let mut out = Vec::new();
    for fact in &unit.facts {
        let text = fact["text"].as_str().unwrap_or("");
        let (subject, kept) = match fact["check"].as_str().unwrap_or("") {
            "nullable" => {
                let name = camel(fact["name"].as_str().unwrap_or(""));
                // Every `name: Type` of the code; one must be nullable.
                let types: Vec<&str> = code
                    .match_indices(&format!("{name}:"))
                    .filter(|(i, _)| !code[..*i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
                    .map(|(i, m)| {
                        let rest = &code[i + m.len()..];
                        &rest[..rest.find([',', ')', '=', '\n']).unwrap_or(rest.len())]
                    })
                    .collect();
                (name, types.is_empty() || types.iter().any(|t| t.contains('?')))
            }
            "nullable_result" => {
                let name = camel(&unit.name);
                let kept = code.find(&format!("fun {name}(")).is_none_or(|at| {
                    let rest = &code[at..];
                    // The result type sits between the parameters' `)` and
                    // the body's `{` or `=`.
                    let mut depth = 0;
                    let close = rest.char_indices().find(|&(_, c)| {
                        match c {
                            '(' => depth += 1,
                            ')' => depth -= 1,
                            _ => {}
                        }
                        c == ')' && depth == 0
                    });
                    close.is_none_or(|(i, _)| {
                        let after = &rest[i + 1..];
                        after[..after.find(['{', '=']).unwrap_or(after.len())].contains('?')
                    })
                });
                (name, kept)
            }
            "inout" => {
                let name = camel(fact["name"].as_str().unwrap_or(""));
                (name.clone(), code.contains(&format!("{name}: inout ")))
            }
            "value" => (unit.name.clone(), declares("value", &unit.name)),
            "class" => (unit.name.clone(), declares("class", &unit.name) && !declares("value", &unit.name)),
            "shared" => (unit.name.clone(), code.contains(&format!("shared class {}", unit.name))),
            _ => continue,
        };
        if !kept && !justified(&subject) {
            out.push(format!(
                "the translation departs from the analyses: {text} Keep it, or say why in a `// departs:` comment naming `{subject}`."
            ));
        }
    }
    out
}

/// The `.py` files among `paths`, directories searched in name order.
fn python_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
                .map_err(|e| format!("cannot read {}: {e}", p.display()))?
                .flatten()
                .map(|e| e.path())
                .filter(|e| {
                    let name = e.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    !name.starts_with('.') && !matches!(name, "venv" | "__pycache__" | "node_modules")
                })
                .collect();
            entries.sort();
            out.extend(python_files(&entries)?);
        } else if p.extension().is_some_and(|e| e == "py") {
            out.push(p.clone());
        } else if !p.exists() {
            return Err(format!("{} does not exist", p.display()));
        }
    }
    Ok(out)
}

/// What the splitter gives: the files' names, the units, the lines where
/// each file's statements start, and each file's top-level imports.
type Split = (Vec<String>, Vec<Unit>, Vec<Vec<u64>>, Vec<String>);

/// The units of every file, by the Python splitter, and the files' names
/// as the prompts and source maps give them.
fn split_units(files: &[PathBuf]) -> Result<Split, String> {
    let script = std::env::temp_dir().join(format!("dovy-py-units-{}.py", std::process::id()));
    std::fs::write(&script, PY_UNITS).map_err(|e| format!("cannot write {}: {e}", script.display()))?;
    let output = std::process::Command::new(crate::python::interpreter()).arg("-I").arg(&script).args(files).output();
    let _ = std::fs::remove_file(&script);
    let output = output.map_err(|e| format!("cannot run Python: {e}; install Python 3, or set DOVY_PYTHON"))?;
    if !output.status.success() {
        return Err(format!("Python could not read the files: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("the units splitter gave no JSON: {e}"))?;
    let mut names = Vec::new();
    let mut units = Vec::new();
    let mut statements = Vec::new();
    let mut imports = Vec::new();
    for (i, f) in json["files"].as_array().into_iter().flatten().enumerate() {
        imports.push(f["imports"].as_str().unwrap_or("").to_string());
        statements.push(f["statements"].as_array().into_iter().flatten().filter_map(|l| l.as_u64()).collect());
        let path = f["file"].as_str().unwrap_or("?");
        names.push(Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path).to_string());
        for u in f["units"].as_array().into_iter().flatten() {
            units.push(Unit {
                file: i,
                name: u["name"].as_str().unwrap_or("?").to_string(),
                kind: u["kind"].as_str().unwrap_or("?").to_string(),
                start: u["start"].as_u64().unwrap_or(0),
                end: u["end"].as_u64().unwrap_or(0),
                source: u["source"].as_str().unwrap_or("").to_string(),
                uses: u["uses"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect(),
                facts: u["facts"].as_array().cloned().unwrap_or_default(),
                params: u["params"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| (p["name"].as_str().unwrap_or("_").to_string(), p["default"].as_str().map(String::from)))
                    .collect(),
            });
        }
    }
    Ok((names, units, statements, imports))
}

/// The units with each after the units it uses (16.2: dependency order);
/// units that use each other come in source order.
fn dependency_order(units: &[Unit]) -> Vec<usize> {
    fn visit(u: usize, units: &[Unit], state: &mut [u8], out: &mut Vec<usize>) {
        if state[u] != 0 {
            return;
        }
        state[u] = 1;
        for name in &units[u].uses {
            if let Some(d) = units.iter().position(|o| &o.name == name) {
                visit(d, units, state, out);
            }
        }
        state[u] = 2;
        out.push(u);
    }
    let mut state = vec![0u8; units.len()];
    let mut out = Vec::new();
    for u in 0..units.len() {
        visit(u, units, &mut state, &mut out);
    }
    out
}

/// The first file's module-level unit, which becomes `main`.
fn first_module(units: &[Unit]) -> usize {
    units.iter().position(|u| u.file == 0 && u.kind == "module").unwrap_or(usize::MAX)
}

/// `shop_items.py` as `shop_items`, a name a Dovy file can have, and not
/// `main`, which the first file takes.
fn dovy_file_name(python: &str) -> String {
    let stem = python.strip_suffix(".py").unwrap_or(python);
    if stem == "main" {
        return "main_module".to_string();
    }
    let name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    // `_test.dovy` files are tests, left out of builds.
    if name.ends_with("_test") { format!("{name}_") } else { name }
}

/// The prompt for one unit: what the model must do, the guide, the types
/// a run saw, the Dovy of what the unit uses, and the Python itself.
fn prompt(
    unit: &Unit,
    file: &str,
    is_main: bool,
    guide: &str,
    profile: Option<&serde_json::Value>,
    deps: &[String],
) -> String {
    let mut p = String::from(
        "Translate one unit of a Python program into Dovy, keeping its behaviour exactly (spec 16.1).\n\
         Answer with Dovy code only: no explanations and no Markdown fences.\n\n\
         Rules:\n\
         - Follow the guide below, and its section 9: where Python and Dovy differ, use the `compat.py` form unless the operands make them agree.\n\
         - Mark top-level functions, classes and values `internal`, so the other files of the package can use them.\n\
         - Name functions and parameters in camelCase, keep class names.\n\
         - Give every parameter and result a type; use the profiled types below when there are some, and `dyn` only for values whose type changes.\n",
    );
    if unit.kind == "module" {
        if is_main {
            p.push_str("- This unit is the program's top-level code: put its statements, in order, in `fun main()`.\n");
        } else {
            p.push_str("- This unit is a module's top-level code: write its constants as `internal const`, and other statements as an `internal fun init()`.\n");
        }
    }
    p.push_str(&format!("\nUnit: {file}:{}-{} ({} {})\n", unit.start, unit.end, unit.kind, unit.name));
    if let Some(profile) = profile {
        let seen: Vec<String> = signatures(profile)
            .split("\n\n")
            .filter(|block| {
                block.lines().next().is_some_and(|l| {
                    l.starts_with(&format!("// {file}:"))
                        && (l.contains(&format!(", in {}", unit.name))
                            || block
                                .lines()
                                .nth(1)
                                .is_some_and(|s| s.starts_with(&format!("fun {}(", camel(&unit.name)))))
                }) || block.starts_with(&format!("class {}(", unit.name))
            })
            .map(String::from)
            .collect();
        if !seen.is_empty() {
            p.push_str("\nTypes seen when the original ran (`dovy migrate profile`):\n");
            p.push_str(&seen.join("\n\n"));
            p.push('\n');
        }
    }
    if !unit.facts.is_empty() {
        p.push_str("\nFacts from the analyses (16.3), which the translation must keep; to depart from one, say why in a `// departs:` comment naming it:\n");
        for f in &unit.facts {
            p.push_str(&format!("- {}\n", f["text"].as_str().unwrap_or("")));
        }
    }
    if !deps.is_empty() {
        p.push_str("\nDovy already written for the units it uses:\n");
        p.push_str(&deps.join("\n\n"));
        p.push('\n');
    }
    p.push_str("\nPython:\n");
    p.push_str(&unit.source);
    p.push_str("\n\nThe guide, Dovy for Python developers:\n\n");
    p.push_str(guide);
    p
}

/// Runs the model command with the prompt on standard input; its output,
/// without Markdown fences, is the unit's Dovy.
fn ask_model(command: &str, prompt: &str) -> Result<String, String> {
    use std::io::Write;
    let mut child = crate::toolchain::shell(command)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run the model command `{command}`: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(prompt.as_bytes()).map_err(|e| format!("cannot send the prompt to the model: {e}"))?;
    }
    let output = child.wait_with_output().map_err(|e| format!("the model command failed: {e}"))?;
    if !output.status.success() {
        return Err(format!("the model command `{command}` ended with {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let code: Vec<&str> = text.lines().filter(|l| !l.trim_start().starts_with("```")).collect();
    Ok(code.join("\n").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(name: &str, facts: serde_json::Value) -> Unit {
        Unit {
            file: 0,
            name: name.into(),
            kind: "function".into(),
            start: 1,
            end: 1,
            source: String::new(),
            uses: Vec::new(),
            facts: facts.as_array().cloned().unwrap_or_default(),
            params: Vec::new(),
        }
    }

    #[test]
    fn departures_from_the_analyses_are_found_unless_justified() {
        let find = unit(
            "find_item",
            serde_json::json!([
                {"check": "nullable", "name": "default_value", "text": "a"},
                {"check": "nullable_result", "text": "b"},
                {"check": "raises", "name": "KeyError", "text": "c"}
            ]),
        );
        let kept = "internal fun findItem(key: String, defaultValue: Int? = null): Int? { null }";
        assert!(departures(&find, kept).is_empty());
        let restock = unit("restock", serde_json::json!([{"check": "inout", "name": "stock", "text": "g"}]));
        assert_eq!(departures(&restock, "internal fun restock(stock: Map<String, Int>) {}").len(), 1);
        assert!(departures(&restock, "internal fun restock(stock: inout Map<String, Int>) {}").is_empty());
        let both = "internal fun findItem(key: String, defaultValue: Int = 0): Int { 0 }";
        assert_eq!(departures(&find, both).len(), 2);
        let justified = "// departs: `defaultValue` is never None at a call\n\
                         internal fun findItem(key: String, defaultValue: Int = 0): Int? { null }";
        assert!(departures(&find, justified).is_empty());
        let counter = unit("Counter", serde_json::json!([{"check": "shared", "text": "d"}]));
        assert_eq!(departures(&counter, "internal class Counter(var n: Int)").len(), 1);
        assert!(departures(&counter, "internal shared class Counter(var n: Int)").is_empty());
        let point = unit("Point", serde_json::json!([{"check": "value", "text": "e"}]));
        assert_eq!(departures(&point, "internal class Point(pub x: Int)").len(), 1);
        let account = unit("Account", serde_json::json!([{"check": "class", "text": "f"}]));
        assert_eq!(departures(&account, "internal value Account(pub x: Int)").len(), 1);
        assert!(departures(&account, "internal class Account(var x: Int)").is_empty());
    }

    #[test]
    fn a_translation_imports_by_the_official_names_once() {
        let standard = crate::stdlib::modules();
        let official = |l: &str| dovy_hir::official_import(l, |m| standard.contains(m));
        let pairs = [
            ("import json", "import dovy.format.json"),
            ("import json.{encode}", "import dovy.format.json.{encode}"),
            ("import cache.{Cached}", "import dovy.caching.{Cached}"),
            ("import cache", "import dovy.caching"),
            ("import compat.py", "import dovy.compat.py"),
            ("import math.BigInt", "import dovy.math.BigInt"),
            ("import math.*", "import dovy.math.*"),
            ("import format.json as j", "import dovy.format.json as j"),
            ("import golang", "import dovy.interop.go as golang"),
            ("import golang.{GoError}", "import dovy.interop.go.{GoError}"),
            ("import golang as g // the bridge", "import dovy.interop.go as g // the bridge"),
            ("import python.numpy as np", "import dovy.interop.python.numpy as np"),
            ("import dovy.format.json", "import dovy.format.json"),
            ("import foo.{Bar}", "import foo.{Bar}"),
            ("import py \"math\"", "import py \"math\""),
            ("import c \"fs.h\" as fs", "import c \"fs.h\" as fs"),
        ];
        for (written, wanted) in pairs {
            assert_eq!(official(written), wanted);
            // A second time changes nothing.
            assert_eq!(official(wanted), wanted);
        }
        // Two units that import one package, in the two forms: one import.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        let units = [unit("a", serde_json::json!([])), unit("b", serde_json::json!([]))];
        let code = [
            Some("import json\n\ninternal fun a(): String = json.encode(1)".to_string()),
            Some("import dovy.format.json\n\ninternal fun b(): String = json.encode(2)".to_string()),
        ];
        assemble(dir.path(), &[], &["app.py".to_string()], &units, &[0, 1], &code).unwrap();
        let text = std::fs::read_to_string(dir.path().join("src/main.dovy")).unwrap();
        assert_eq!(text.matches("import ").count(), 1, "{text}");
        assert!(text.contains("\nimport dovy.format.json\n"), "{text}");
    }
}
