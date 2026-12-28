// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy fix` and `dovy check --json` (chapter 18.2): the quick fixes the
//! editor offers, each `proven` (it keeps what the program does, so it is
//! applied alone) or `compiles` (it changes what the program does or
//! exposes, so someone chooses it), and every problem as JSON, grouped by
//! cause.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::Failure;
use crate::diag::line_col;
use crate::lsp::actions::{self, Action, Edit, FixClass, Problem};
use crate::lsp::analysis::Analysis;
use crate::lsp::trial::edited;

#[derive(clap::Args)]
pub struct FixArgs {
    /// A `.dovy` file, or a directory inside a project.
    pub path: Option<PathBuf>,
    /// Also apply a fix of class `compiles` when it is the only fix of
    /// its problem.
    #[arg(long)]
    pub compiles: bool,
    /// List the fixes without changing any file.
    #[arg(long)]
    pub dry_run: bool,
}

/// At most this many rounds: a fix can uncover another problem (removing
/// the last use of an import leaves the import unused).
const ROUNDS: usize = 8;

/// The quick fixes of problem `i`.
fn fixes_of(a: &Analysis, problems: &[Problem], i: usize) -> Vec<Action> {
    let p = &problems[i];
    actions::actions(a, problems, p.file, p.range)
        .into_iter()
        .filter(|x| x.problem == Some(i) && x.class.is_some())
        .collect()
}

/// The fix `dovy fix` applies to a problem, if any: its proven fix, or
/// with `--compiles` its only fix.
fn chosen(fixes: &[Action], compiles: bool) -> Option<&Action> {
    let proven = fixes.iter().find(|f| f.class == Some(FixClass::Proven));
    proven.or_else(|| (compiles && fixes.len() == 1).then(|| &fixes[0]))
}

fn location(a: &Analysis, file: usize, offset: usize) -> String {
    let f = &a.files[file];
    let (line, col) = line_col(&f.text, offset);
    format!("{}:{line}:{col}", f.display)
}

pub fn run(args: &FixArgs) -> Result<ExitCode, Failure> {
    let key = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    let mut applied = 0;
    let mut files_changed = BTreeMap::new();
    let mut left: Vec<String> = Vec::new();
    for round in 0..ROUNDS {
        let writable = |a: &Analysis, fix: &Action| {
            fix.edits.iter().all(|(f, _, _)| a.files[*f].user && a.files[*f].path.is_some())
        };
        let wanted = |a: &Analysis, problems: &[Problem], i: usize| {
            chosen(&fixes_of(a, problems, i), args.compiles).is_some_and(|fix| writable(a, fix))
        };
        let (a, problems, tests) =
            crate::lsp::analyze_without_tests(&key, !args.compiles, wanted).map_err(Failure::from)?;
        // Edits by file, in the order found; one problem's edits go in
        // whole or not at all, and never over another's.
        let mut edits: BTreeMap<usize, Vec<Edit>> = BTreeMap::new();
        let mut taken: Vec<Edit> = Vec::new();
        left.clear();
        let mut planned = 0;
        // The useless tests of a file go together, as they were tried.
        for (_, list) in &tests {
            for e in list {
                taken.push(e.clone());
                edits.entry(e.0).or_default().push(e.clone());
            }
        }
        for i in 0..problems.len() {
            let fixes = fixes_of(&a, &problems, i);
            let p = &problems[i];
            let is_test = tests.iter().any(|(found, _)| found.tests.contains(&i));
            if tests.iter().any(|(found, _)| found.needed.contains(&i)) {
                left.push(format!(
                    "{}: {}\n  kept: without this test, the compiler finds an error in the code after it",
                    location(&a, p.file, p.range.start().into()),
                    p.message
                ));
                continue;
            }
            let Some(fix) = chosen(&fixes, args.compiles) else {
                for f in &fixes {
                    left.push(format!(
                        "{}: {}\n  fix ({}): {}",
                        location(&a, p.file, p.range.start().into()),
                        p.message,
                        f.class.map_or("", FixClass::name),
                        f.title
                    ));
                }
                continue;
            };
            let clashes = fix.edits.iter().any(|(f, r, _)| {
                taken.iter().any(|(g, s, _)| f == g && (r.intersect(*s).is_some_and(|x| !x.is_empty()) || r == s))
            });
            // A test that cannot go with the others is for the next round.
            let waits = !is_test && p.code == Some("known-condition");
            if waits || !is_test && (!writable(&a, fix) || clashes) {
                continue;
            }
            println!(
                "{}: {} ({}: {})",
                location(&a, p.file, p.range.start().into()),
                fix.title,
                fix.class.map_or("", FixClass::name),
                p.message
            );
            planned += 1;
            for e in fix.edits.iter().filter(|_| !is_test) {
                taken.push(e.clone());
                edits.entry(e.0).or_default().push(e.clone());
            }
        }
        if planned == 0 || args.dry_run {
            applied += planned;
            break;
        }
        for (file, list) in edits {
            let f = &a.files[file];
            let mut text = f.text.clone();
            edited(&mut text, list);
            let path = f.path.clone().expect("only files on disk are fixed");
            std::fs::write(&path, text).map_err(|e| Failure::from(format!("cannot write {}: {e}", path.display())))?;
            files_changed.insert(path, ());
        }
        applied += planned;
        if round + 1 == ROUNDS {
            break;
        }
    }
    for l in &left {
        println!("{l}");
    }
    let verb = if args.dry_run { "would fix" } else { "fixed" };
    let files = if args.dry_run { String::new() } else { format!(" in {}", count(files_changed.len(), "file")) };
    let need = if left.len() == 1 { "needs" } else { "need" };
    eprintln!("{verb} {}{files}; {} {need} a choice", count(applied, "problem"), count(left.len(), "fix"));
    Ok(ExitCode::SUCCESS)
}

fn count(n: usize, what: &str) -> String {
    match (n, what) {
        (1, _) => format!("1 {what}"),
        (_, "fix") => format!("{n} fixes"),
        _ => format!("{n} {what}s"),
    }
}

fn position(a: &Analysis, file: usize, offset: usize) -> Value {
    let (line, column) = line_col(&a.files[file].text, offset);
    json!({ "line": line, "column": column })
}

fn edit_json(a: &Analysis, (file, range, text): &Edit) -> Value {
    json!({
        "file": a.files[*file].display,
        "start": position(a, *file, range.start().into()),
        "end": position(a, *file, range.end().into()),
        "text": text,
    })
}

/// Every problem of the program as JSON, for tools: its place, message,
/// help and quick fixes with their class, and `cause`, the index of the
/// first problem with the same message and help, which the same change
/// fixes (a name missing at every use, an import missing in each file).
pub fn check_json(path: Option<&Path>) -> Result<ExitCode, Failure> {
    let key = path.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let (a, problems) = crate::lsp::analyze(&key).map_err(Failure::from)?;
    let mut causes: BTreeMap<(u32, &str, &str), usize> = BTreeMap::new();
    let mut out = Vec::new();
    let mut errors = 0;
    for (i, p) in problems.iter().enumerate() {
        let severity = match p.severity {
            1 => "error",
            2 => "warning",
            _ => "information",
        };
        if p.severity == 1 {
            errors += 1;
        }
        let cause = *causes.entry((p.severity, p.message.as_str(), p.help.as_deref().unwrap_or(""))).or_insert(i);
        let fixes: Vec<Value> = fixes_of(&a, &problems, i)
            .iter()
            .map(|f| {
                json!({
                    "title": f.title,
                    "class": f.class.map_or("", FixClass::name),
                    "edits": f.edits.iter().map(|e| edit_json(&a, e)).collect::<Vec<_>>(),
                })
            })
            .collect();
        out.push(json!({
            "severity": severity,
            "code": p.code,
            "file": a.files[p.file].display,
            "start": position(&a, p.file, p.range.start().into()),
            "end": position(&a, p.file, p.range.end().into()),
            "message": p.message,
            "help": p.help,
            "fixes": fixes,
            "cause": cause,
        }));
    }
    let causes = causes.len();
    println!("{}", json!({ "problems": out, "causes": causes }));
    Ok(if errors > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
}
