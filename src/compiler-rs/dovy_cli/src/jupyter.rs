// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The Jupyter kernel (chapter 18.7): `dovy jupyter install` registers
//! Dovy with Jupyter. Its cells run in one process that stays between them,
//! each compiled alone into a library (`jupyter_live.rs`).
//!
//! Where a process cannot load cells, the kernel runs each through `dovy
//! jupyter cell`, which compiles it with Cranelift together with the cells
//! before it. The notebook is then one script. Imports go to its top; declarations
//! (functions, types, constants) are kept by name, so a cell that declares
//! `fun f` again replaces the earlier one; statements run in cell order,
//! each cell's inside the block of the cell before it, so a later cell may
//! bind a name again. The cells before the new one run again with their
//! output dropped: only what the new cell prints is shown. A cell whose
//! last statement is an expression shows its value through `jupyter.show`,
//! as a figure, a table or plain text. A cell that fails to compile or
//! fails while it runs is not kept.
//!
//! The transport (ZeroMQ and the messaging protocol) is `ipykernel`'s,
//! through a small kernel in Python that the install writes next to
//! `kernel.json` (`jupyter_kernel.py`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use dovy_syntax::{SyntaxKind, SyntaxNode};

const KERNEL: &str = include_str!("jupyter_kernel.py");
/// The line before the new cell's output: everything printed earlier is
/// the output of cells already shown.
const MARKER: &str = "\u{1e}dovy-cell";

#[derive(clap::Subcommand)]
pub enum JupyterAction {
    /// Register the Dovy kernel with Jupyter (needs `ipykernel`).
    Install {
        /// Install under `<prefix>/share/jupyter/kernels/dovy` (a virtual
        /// environment's prefix, say) instead of the user's Jupyter directory.
        #[arg(long)]
        prefix: Option<PathBuf>,
    },
    /// Run one cell, read from standard input, after the cells kept in
    /// `--state`; the kernel calls this for each cell.
    Cell {
        /// The notebook's directory of kept cells.
        #[arg(long)]
        state: PathBuf,
    },
    /// Build the process that a notebook's cells run in, and print its
    /// path. It fails where cells do not load into a running process; the
    /// kernel then runs each through `cell`.
    Host {
        #[arg(long)]
        state: PathBuf,
    },
    /// Compile one cell, read from standard input, for the process of
    /// `host`, and print the path of its library.
    Build {
        #[arg(long)]
        state: PathBuf,
    },
    /// Show the script the cells kept in `--state` and a new cell (from
    /// standard input) make, without running it.
    Script {
        #[arg(long)]
        state: PathBuf,
    },
    /// The script an editor sees while a cell (from standard input) is
    /// being written, for completion and inspection through `dovy lsp`:
    /// the first line is the place of `--cursor` in it, in characters,
    /// and the rest is the script. The cell may not parse yet.
    Compose {
        #[arg(long)]
        state: PathBuf,
        /// The cursor in the cell, in characters (Unicode code points).
        #[arg(long)]
        cursor: usize,
    },
}

pub fn run(action: &JupyterAction) -> Result<ExitCode, crate::Failure> {
    match action {
        JupyterAction::Install { prefix } => Ok(install(prefix.as_deref()).map(|()| ExitCode::SUCCESS)?),
        JupyterAction::Cell { state } => Ok(cell(state)?),
        JupyterAction::Host { state } => crate::jupyter_live::host(state),
        JupyterAction::Build { state } => crate::jupyter_live::build(state),
        JupyterAction::Script { state } => {
            let new = stdin()?;
            let cells = kept(state)?;
            let script = compose(&cells, &new)?;
            print!("{script}");
            Ok(ExitCode::SUCCESS)
        }
        JupyterAction::Compose { state, cursor } => {
            let new = stdin()?;
            let cells = kept(state)?;
            let (text, at) = editor_view(&cells, &new, *cursor)?;
            print!("{at}\n{text}");
            Ok(ExitCode::SUCCESS)
        }
    }
}

pub(crate) fn stdin() -> Result<String, String> {
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).map_err(|e| format!("cannot read the cell: {e}"))?;
    Ok(s)
}

/// The cells kept so far, in order.
pub(crate) fn kept(state: &Path) -> Result<Vec<String>, String> {
    let mut files: Vec<PathBuf> = match std::fs::read_dir(state) {
        Ok(dir) => dir
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("cell-") && n.ends_with(".dovy"))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    files.iter().map(|p| std::fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display()))).collect()
}

fn cell(state: &Path) -> Result<ExitCode, String> {
    let new = stdin()?;
    if new.trim().is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let cells = kept(state)?;
    let script = match compose(&cells, &new) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    std::fs::create_dir_all(state).map_err(|e| format!("cannot create {}: {e}", state.display()))?;
    let file = state.join("notebook.dovy");
    std::fs::write(&file, &script).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    let exe = std::env::current_exe().map_err(|e| format!("cannot find dovy: {e}"))?;
    let mut child = Command::new(exe)
        .args(["run", "notebook.dovy"])
        .current_dir(state)
        .env("DOVY_JUPYTER", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("cannot run the cell: {e}"))?;
    // Only what follows the marker is this cell's: pass it on as it comes.
    let mut out = child.stdout.take().unwrap();
    let mut seen = String::new();
    let mut shown = false;
    let mut buf = [0u8; 8192];
    let stdout = std::io::stdout();
    loop {
        let n = out.read(&mut buf).map_err(|e| format!("cannot read the cell's output: {e}"))?;
        if n == 0 {
            break;
        }
        let chunk = String::from_utf8_lossy(&buf[..n]);
        let mut lock = stdout.lock();
        if shown {
            let _ = lock.write_all(chunk.as_bytes());
        } else {
            seen.push_str(&chunk);
            if let Some(at) = seen.find(MARKER) {
                let rest = seen[at + MARKER.len()..].strip_prefix('\n').unwrap_or(&seen[at + MARKER.len()..]);
                let _ = lock.write_all(rest.as_bytes());
                shown = true;
            }
        }
        let _ = lock.flush();
    }
    let status = child.wait().map_err(|e| format!("cannot run the cell: {e}"))?;
    if !status.success() {
        return Ok(ExitCode::FAILURE);
    }
    let next = state.join(format!("cell-{:05}.dovy", cells.len() + 1));
    std::fs::write(&next, &new).map_err(|e| format!("cannot keep the cell: {e}"))?;
    Ok(ExitCode::SUCCESS)
}

/// One cell, split.
#[derive(Default)]
pub(crate) struct Parts {
    pub imports: Vec<String>,
    /// Declarations with the key that a later one of the same name replaces.
    pub decls: Vec<(String, String)>,
    pub stmts: Vec<SyntaxNode>,
    /// Whether the last statement is an expression, whose value is shown.
    pub last_is_expr: bool,
}

pub(crate) fn split(cell: &str, number: usize) -> Result<Parts, String> {
    let parse = dovy_syntax::parse_snippet(cell);
    if let Some(e) = parse.errors().first() {
        let at: usize = e.range.start().into();
        let line = cell[..at.min(cell.len())].matches('\n').count() + 1;
        return Err(format!("error: {} (cell {number}, line {line})", e.message));
    }
    let mut parts = Parts::default();
    for node in parse.syntax().children() {
        let text = node.text().to_string();
        let kind = node.kind();
        use SyntaxKind::*;
        match kind {
            IMPORT => parts.imports.push(text.trim().to_string()),
            FUN_DECL | VALUE_DECL | CLASS_DECL | TRAIT_DECL | ENUM_DECL | TYPE_ALIAS | ANNOTATION_DECL | FACT_DECL
            | CONST_DECL | LET_DECL => {
                let key = name_of(&node).map_or_else(|| text.clone(), |n| format!("{kind:?} {n}"));
                parts.decls.push((key, text));
            }
            EXTEND_DECL | TEST_DECL | BENCH_DECL => parts.decls.push((text.clone(), text)),
            _ => {
                parts.last_is_expr = kind == EXPR_STMT;
                parts.stmts.push(node);
            }
        }
    }
    Ok(parts)
}

/// The declared name of a declaration node; a `lazy let`'s is in its
/// pattern.
fn name_of(node: &SyntaxNode) -> Option<String> {
    let pattern = node.children().find(|c| node.kind() == SyntaxKind::LET_DECL && c.kind() == SyntaxKind::BIND_PAT);
    let node = pattern.as_ref().unwrap_or(node);
    node.children().find(|c| c.kind() == SyntaxKind::NAME).map(|n| n.text().to_string())
}

/// What an import line of a cell imports: the kernel's own `import jupyter`
/// and a cell's `import dovy.jupyter` are one.
pub(crate) fn import_key(line: &str) -> String {
    static STANDARD: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let standard = STANDARD.get_or_init(|| crate::stdlib::modules().into_iter().map(|m| m.to_string()).collect());
    dovy_hir::import_key(line, |m| standard.iter().any(|s| s == m))
}

/// The script of the kept cells and a new one.
fn compose(cells: &[String], new: &str) -> Result<String, String> {
    let mut imports: Vec<String> = vec!["import jupyter".to_string()];
    let mut decls: Vec<(String, String)> = Vec::new();
    let mut bodies: Vec<String> = Vec::new();
    let count = cells.len() + 1;
    for (i, text) in cells.iter().map(String::as_str).chain(std::iter::once(new)).enumerate() {
        let parts = split(text, i + 1)?;
        for import in parts.imports {
            if !imports.iter().any(|i| import_key(i) == import_key(&import)) {
                imports.push(import);
            }
        }
        for (key, text) in parts.decls {
            match decls.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = text,
                None => decls.push((key, text)),
            }
        }
        let last = i + 1 == count;
        let mut body = String::new();
        if last {
            body.push_str(&format!("print(\"{}\")\n", MARKER.replace('\u{1e}', "\\u{1e}")));
        }
        let n = parts.stmts.len();
        for (k, stmt) in parts.stmts.iter().enumerate() {
            let stmt = stmt.text().to_string();
            if last && k + 1 == n && parts.last_is_expr {
                body.push_str(&format!("jupyter.show(\n{}\n)\n", stmt.trim()));
            } else {
                body.push_str(stmt.trim());
                body.push('\n');
            }
        }
        bodies.push(body);
    }
    let mut out = String::new();
    for import in &imports {
        out.push_str(import);
        out.push('\n');
    }
    out.push('\n');
    for (_, text) in &decls {
        out.push_str(text.trim());
        out.push_str("\n\n");
    }
    // Each cell's statements inside the block of the one before, so a
    // later cell may bind a name again.
    for (i, body) in bodies.iter().enumerate() {
        if i > 0 {
            out.push_str("if true {\n");
        }
        out.push_str(body);
    }
    for _ in 1..bodies.len() {
        out.push_str("}\n");
    }
    Ok(out)
}

/// The kept cells as they run, and the cell being written placed as typed
/// in the block of the last one, its `import` lines moved to the top; with
/// the place of `cursor` (characters into `new`) in that text, in
/// characters.
fn editor_view(cells: &[String], new: &str, cursor: usize) -> Result<(String, usize), String> {
    let base = compose(cells, "")?;
    let marker = format!("print(\"{}\")\n", MARKER.replace('\u{1e}', "\\u{1e}"));
    let base = base.replacen(&marker, "", 1);
    let closing = "}\n".repeat(cells.len());
    let prefix = base.strip_suffix(&closing).unwrap_or(&base);
    let at = new.char_indices().nth(cursor).map_or(new.len(), |(i, _)| i);
    let mut hoisted = String::new();
    let mut body = String::new();
    // Where the cursor lands: in the moved lines or in the body, and where.
    let mut place: Option<(bool, usize)> = None;
    let mut start = 0;
    for line in new.split_inclusive('\n') {
        let end = start + line.len();
        let import = line.trim_start().starts_with("import ");
        let target = if import { &mut hoisted } else { &mut body };
        if place.is_none() && at >= start && (at < end || (at == end && !line.ends_with('\n'))) {
            place = Some((import, target.len() + at - start));
        }
        target.push_str(line);
        if import && !line.ends_with('\n') {
            hoisted.push('\n');
        }
        start = end;
    }
    let (in_imports, within) = place.unwrap_or((false, body.len()));
    let text = format!("{hoisted}{prefix}{body}\n{closing}");
    let byte = if in_imports { within } else { hoisted.len() + prefix.len() + within };
    Ok((text.clone(), text[..byte].chars().count()))
}

/// Writes the kernel spec where Jupyter finds it.
fn install(prefix: Option<&Path>) -> Result<(), String> {
    let python =
        std::env::var("DOVY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into());
    let base = match prefix {
        Some(p) => p.join("share").join("jupyter"),
        None => {
            let out = Command::new(&python)
                .args(["-c", "import jupyter_core.paths as p; print(p.jupyter_data_dir())"])
                .output()
                .map_err(|e| format!("cannot run {python}: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "Jupyter is not installed for {python}: `{python} -m pip install jupyterlab` (or set DOVY_PYTHON)"
                ));
            }
            PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())
        }
    };
    let dir = base.join("kernels").join("dovy");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let script = dir.join("jupyter_kernel.py");
    std::fs::write(&script, KERNEL).map_err(|e| format!("cannot write {}: {e}", script.display()))?;
    let exe = std::env::current_exe().map_err(|e| format!("cannot find dovy: {e}"))?;
    let spec = format!(
        "{{\n  \"argv\": [{}, {}, \"-f\", \"{{connection_file}}\"],\n  \"display_name\": \"Dovy\",\n  \"language\": \"dovy\",\n  \"env\": {{\"DOVY_EXE\": {}}}\n}}\n",
        json(&python),
        json(&script.display().to_string()),
        json(&exe.display().to_string())
    );
    std::fs::write(dir.join("kernel.json"), spec).map_err(|e| format!("cannot write kernel.json: {e}"))?;
    println!("Installed the Dovy kernel in {}", dir.display());
    Ok(())
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_nest_and_declarations_are_replaced() {
        let cells = vec![
            "import python.numpy\nlet x = 1\nfun f(): Int = 1\n".to_string(),
            "let x = x + 1\nprint(x)\n".to_string(),
        ];
        let s = compose(&cells, "fun f(): Int = 2\nimport python.numpy\nx + f()\n").unwrap();
        assert_eq!(s.matches("import python.numpy").count(), 1);
        assert!(s.contains("fun f(): Int = 2") && !s.contains("fun f(): Int = 1"));
        assert!(s.contains("jupyter.show(\nx + f()\n)"));
        assert_eq!(s.matches("if true {").count(), 2);
        // One import, by whichever of its names each cell writes it.
        let cells = vec!["import dovy.jupyter\nimport dovy.json\nimport cache\n".to_string()];
        let s =
            compose(&cells, "import json\nimport dovy.format.json\nimport dovy.cache\nimport dovy.caching\n").unwrap();
        assert!(s.starts_with("import jupyter\nimport dovy.json\nimport cache\nimport dovy.cache\n\n"), "{s}");
        assert!(split("let = \n", 1).is_err());
        // A package imported with its root in one cell and without in another.
        let s = compose(&["import dovy.fs\n".to_string()], "import fs\nimport dovy.jupyter\nimport dovy.math as m\n")
            .unwrap();
        assert!(s.starts_with("import jupyter\nimport dovy.fs\nimport dovy.math as m\n\n"), "{s}");
    }

    #[test]
    fn the_editor_sees_the_cell_being_written_after_the_kept_ones() {
        let cells = vec!["let xs = [1, 2]\n".to_string()];
        let (text, at) = editor_view(&cells, "import math\nxs.", 15).unwrap();
        assert!(text.starts_with("import math\nimport jupyter\n"), "{text}");
        assert!(text.contains("let xs = [1, 2]\nif true {\nxs.\n}\n"), "{text}");
        assert!(!text.contains("dovy-cell"), "{text}");
        assert_eq!(&text[..at], text.split("xs.\n").next().unwrap().to_string() + "xs.");
        let (text, at) = editor_view(&[], "import ma", 9).unwrap();
        assert_eq!(&text[..at], "import ma");
        let (text, at) = editor_view(&[], "é.l", 3).unwrap();
        assert_eq!(text.chars().take(at).collect::<String>().chars().last(), Some('l'));
    }
}
