// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy-script-worker`: the full engine of `std/script` (chapter 31.10) as
//! a program of its own. It is `dovy script-worker` without the rest of
//! `dovy`: the compiler's front end, the embedded standard library and the
//! reference MIR interpreter, and no code generator, runtime library or
//! package tooling, which a script run never reaches. A host with little
//! room (shared hosting, 31.11) ships it beside its server; a host looks
//! for it there before it looks for `dovy`.
//!
//! The worker itself, its confinement, the in-process code it makes and
//! the standard library are the same source files as `dovy`'s
//! (`crates/dovy_cli/src`), so a script is checked and run the same way by
//! both. What differs is how a script's file becomes a checked program
//! ([`frontend`]): a script is one file with the standard library, so
//! nothing of a project is read (no manifest, dependencies, foreign code,
//! configuration files or `@Kernel` functions, all of which a script is
//! refused before it gets here).

// The shared files hold what only `dovy` calls (`dovy check` of a folder
// of scripts, the choices of a project's packages).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../../dovy_cli/src/confine.rs"]
mod confine;
#[path = "../../dovy_cli/src/diag.rs"]
mod diag;
mod packed;
#[path = "../../dovy_cli/src/script_inline.rs"]
mod script_inline;
#[path = "../../dovy_cli/src/script_machine.rs"]
mod script_machine;
#[path = "../../dovy_cli/src/script_worker.rs"]
mod script_worker;
/// `dovy`'s `stdlib.rs` with each file packed (`build.rs`).
mod stdlib {
    include!(concat!(env!("OUT_DIR"), "/stdlib.rs"));
}

/// What `stdlib` and the check need of a program's files: `dovy`'s own
/// `project` module without the project.
mod project {
    use std::path::PathBuf;

    #[derive(Clone)]
    pub struct File {
        /// The path shown in diagnostics.
        pub display: String,
        pub path: PathBuf,
        pub text: String,
        /// Its package: `""` for the script, `std.<package>` for the
        /// standard library's.
        pub package: String,
        /// Written by `dovy`: its warnings are not shown.
        pub generated: bool,
        /// Its statements at the top, if any, are the program.
        pub script: bool,
    }

    pub struct Unit {
        pub name: String,
        pub files: Vec<File>,
        /// For each file, the index of its project in `scopes`.
        pub file_scope: Vec<usize>,
        pub scopes: Vec<dovy_hir::ProjectScope>,
        /// Its tests are recorded: never those of a script.
        pub recorded: bool,
    }

    impl Unit {
        pub fn parses(&self) -> Vec<dovy_syntax::Parse> {
            dovy_hir::parse_files(&self.files.iter().map(|f| (f.text.as_str(), f.script)).collect::<Vec<_>>())
        }

        /// The text of file `i` as the scans for imports read it: without
        /// what `@When` leaves out (12.7).
        pub fn scan_text(&self, i: usize) -> std::borrow::Cow<'_, str> {
            let text = &self.files[i].text;
            let features = match self.file_scope.get(i).filter(|s| **s > 0).and_then(|s| self.scopes.get(*s)) {
                Some(scope) => scope.features.clone(),
                None => dovy_hir::facts::features(),
            };
            match dovy_hir::when::settled(text, &features) {
                Some(left) => std::borrow::Cow::Owned(left),
                None => std::borrow::Cow::Borrowed(text),
            }
        }
    }
}

/// Faster than the system's for the many small blocks of a check.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PRELUDE_NAME: &str = "<prelude>";

/// The errors of one check that are printed, as `dovy` prints them.
const SHOWN_ERRORS: usize = 200;

/// The compiler's thread, as `dovy`'s: deep syntax trees and types are
/// walked recursively.
const COMPILER_STACK: usize = 1 << 30;

/// A name that is a package's, from a file's.
fn package_name(raw: &str) -> String {
    let mut name: String = raw.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    if name.chars().next().is_none_or(|c| c.is_numeric()) {
        name.insert(0, '_');
    }
    name
}

/// The byte offset of a line and column (both from 1, the column in
/// characters) of `text`.
fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let start: usize = text.split_inclusive('\n').take(line.saturating_sub(1)).map(str::len).sum();
    let rest = &text[start.min(text.len())..];
    start + rest.char_indices().nth(col.saturating_sub(1)).map_or(rest.len(), |(i, _)| i)
}

/// The script at `path`, checked with the standard library and lowered to
/// MIR, its diagnostics printed on the standard error as `dovy check`
/// prints them (the worker reads them back from there).
fn frontend(path: Option<&Path>, _out: &Path) -> Result<((), dovy_mir::Program), ()> {
    let path = path.ok_or(())?;
    let text = std::fs::read_to_string(path).map_err(|e| eprintln!("error: cannot read {}: {e}", path.display()))?;
    let name = package_name(&path.file_stem().unwrap_or_default().to_string_lossy());
    let mut unit = project::Unit {
        name,
        files: vec![project::File {
            display: path.display().to_string(),
            path: path.to_path_buf(),
            text,
            package: String::new(),
            generated: false,
            script: true,
        }],
        file_scope: Vec::new(),
        scopes: Vec::new(),
        recorded: false,
    };
    stdlib::add(&mut unit);

    // The prelude comes after the files.
    let mut sources: Vec<diag::Source> =
        unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
    sources.push(diag::Source { path: PRELUDE_NAME, text: dovy_hir::PRELUDE });
    let parses = unit.parses();
    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    // A script has no migrations and embeds no file, and the code written
    // for its annotations keeps its place in the script.
    dovy_hir::schema::set_migrations(Vec::new());
    dovy_hir::embed::set_embeds(Default::default());
    dovy_hir::GENERATED_FILE.store(false, std::sync::atomic::Ordering::Relaxed);
    let (hir, diags) = dovy_hir::check_view(&parses, &packages, &unit.file_scope, &unit.scopes, None, false);

    let could_not = |errors: usize| {
        eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
    };
    if !diags.is_empty() {
        for d in diags.iter().take(SHOWN_ERRORS) {
            eprint!(
                "{}",
                diag::render(&diag::Diagnostic {
                    source: &sources[d.file],
                    range: d.range,
                    message: &d.message,
                    help: d.help.as_deref()
                })
            );
        }
        if diags.len() > SHOWN_ERRORS {
            eprintln!("... and {} more", diags.len() - SHOWN_ERRORS);
        }
        could_not(diags.len());
        return Err(());
    }
    if !hir.switch_problems.is_empty() {
        eprintln!("error: {}", hir.switch_problems.join("\nerror: "));
        return Err(());
    }
    for d in hir.warnings.iter().filter(|d| !unit.files.get(d.file).is_some_and(|f| f.generated)) {
        eprint!(
            "{}",
            diag::render_warning(&diag::Diagnostic {
                source: &sources[d.file],
                range: d.range,
                message: &d.message,
                help: d.help.as_deref()
            })
        );
    }

    let lines: Vec<diag::Lines> = sources.iter().map(|s| diag::Lines::new(s.text)).collect();
    let locate = |span: dovy_hir::Span| {
        let (line, col) = lines[span.file].line_col(sources[span.file].text, span.range.start().into());
        dovy_mir::Loc { file: span.file as u32, line: line as u32, col: col as u32 }
    };
    let files = unit
        .files
        .iter()
        .map(|f| dovy_mir::SourceFile { display: f.display.clone(), path: f.path.display().to_string() })
        .chain([dovy_mir::SourceFile { display: PRELUDE_NAME.into(), path: PRELUDE_NAME.into() }])
        .collect();
    let mut program = dovy_mir::lower::lower_for(&hir, &[unit.name.as_str()], 8, files, &locate, None);

    // The name of the function at `loc`, where its position is.
    let named = |loc: &dovy_mir::Loc, name: &str| {
        let file = (loc.file as usize).min(sources.len() - 1);
        let text = sources[file].text;
        let start = offset_of(text, loc.line as usize, loc.col as usize);
        let short = name.rsplit('.').next().unwrap_or(name);
        let end = (start + short.len()).min(text.len());
        let end = if text.get(start..end) == Some(short) { end } else { start };
        (file, dovy_syntax::TextRange::new((start as u32).into(), (end as u32).into()), short.to_string())
    };
    // A generic function called with types that grow without end (2.13).
    if let Some(e) = &program.endless {
        let (file, range, short) = named(&e.loc, &e.name);
        eprint!(
            "{}",
            diag::render(&diag::Diagnostic {
                source: &sources[file],
                range,
                message: &format!("`{short}` is called with types that grow without end: `{}`", e.ty),
                help: Some(
                    "a generic function is compiled once for each type it is called with, so one that calls itself with a larger type each time has no last copy"
                ),
            })
        );
        could_not(1);
        return Err(());
    }
    // `@NoAlloc` and `@NoFail` (11.6), proved on the lowered program.
    let mut breaches = dovy_mir::effects::check(&mut program, dovy_hir::facts::bare_main());
    for b in &breaches {
        let f = &program.functions[b.func.0 as usize];
        // The function's name, or the call in it that is at fault.
        let (file, range, _) = match &b.at {
            Some(at) => named(at, "\0"),
            None => named(&f.loc, &f.name),
        };
        let d = diag::Diagnostic { source: &sources[file], range, message: &b.message, help: Some(&b.help) };
        eprint!("{}", if b.possible { diag::render_warning(&d) } else { diag::render(&d) });
    }
    breaches.retain(|b| !b.possible);
    if !breaches.is_empty() {
        could_not(breaches.len());
        return Err(());
    }
    Ok(((), program))
}

fn start() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = || {
        eprintln!(
            "dovy-script-worker {}: the full engine of Dovy scripts, started by a program that imports `script`\nusage: dovy-script-worker script-worker [--cache DIR]",
            env!("CARGO_PKG_VERSION")
        );
        ExitCode::from(2)
    };
    // The same words as `dovy script-worker`, so a host starts either.
    let cache: Option<PathBuf> = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["script-worker"] => None,
        ["script-worker", "--cache", dir] => Some(PathBuf::from(dir)),
        _ => return usage(),
    };
    dovy_hir::inject::set_profile(None);
    dovy_hir::facts::ask(Vec::new(), false);
    match script_worker::run(cache.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let compiler = std::thread::Builder::new().name("dovy".into()).stack_size(COMPILER_STACK);
    match compiler.spawn(start) {
        Ok(handle) => handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(e) => {
            eprintln!("error: cannot start the worker's thread: {e}");
            ExitCode::from(1)
        }
    }
}
