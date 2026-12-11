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
    ("compat/pyobject.dovy", include_str!("../../../std/compat/pyobject.dovy")),
    ("pairs/classes.dovy", include_str!("../../../tests/porting/python/classes.dovy")),
    ("pairs/classes.py", include_str!("../../../tests/porting/python/classes.py")),
    ("pairs/collections.dovy", include_str!("../../../tests/porting/python/collections.dovy")),
    ("pairs/collections.py", include_str!("../../../tests/porting/python/collections.py")),
    ("pairs/errors.dovy", include_str!("../../../tests/porting/python/errors.dovy")),
    ("pairs/errors.py", include_str!("../../../tests/porting/python/errors.py")),
    ("pairs/numbers.dovy", include_str!("../../../tests/porting/python/numbers.dovy")),
    ("pairs/numbers.py", include_str!("../../../tests/porting/python/numbers.py")),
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
    }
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
