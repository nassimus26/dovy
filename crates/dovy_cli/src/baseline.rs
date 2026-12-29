// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `dovy bench` saves of a run and compares with a saved one (19.14):
//! a file of `target/bench/` for each name, with a line for each `measure`,
//! its fields between tabs. `compiler/src/baseline.dovy` does the same.

use crate::test::duration_text;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// The options of `dovy bench` about saved runs.
#[derive(clap::Args, Clone, Default)]
pub struct Against {
    /// Save the results under this name, in `target/bench/`.
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
    /// Show what changed since the results saved under this name.
    #[arg(long, value_name = "NAME")]
    pub compare: Option<String>,
    /// Fail when a benchmark got slower than the saved results, beyond
    /// noise, or allocates more: those of `--compare`, or `baseline`.
    #[arg(long)]
    pub check: bool,
    /// By how many percent a median may rise before `--check` fails: 5, or
    /// what `[bench] regress` of `dovy.toml` says.
    #[arg(long, value_name = "PERCENT")]
    pub regress: Option<String>,
}

/// One `measure`: times in nanoseconds, and allocations per run.
struct Row {
    key: String,
    samples: f64,
    median: i64,
    mean: f64,
    spread: f64,
    allocations: i64,
}

impl Against {
    /// The name of the results to compare with, if any.
    fn name(&self) -> Option<&str> {
        self.compare.as_deref().or(self.check.then_some("baseline"))
    }

    fn percent(&self) -> Result<f64, String> {
        let given = self.regress.as_deref().unwrap_or("5");
        let text = given.strip_suffix('%').unwrap_or(given);
        text.parse::<f64>()
            .ok()
            .filter(|p| *p >= 0.0 && p.is_finite())
            .ok_or(format!("--regress takes a percentage such as 5, not `{given}`"))
    }

    /// Reads the saved results before anything is built, so that a wrong
    /// name is said at once.
    pub fn ready(&self, root: &Path) -> Result<Option<String>, String> {
        self.percent()?;
        if let Some(name) = &self.save {
            file(root, name)?;
        }
        let Some(name) = self.name() else { return Ok(None) };
        std::fs::read_to_string(file(root, name)?)
            .map(Some)
            .map_err(|_| format!("no results are saved as `{name}`: `dovy bench --save {name}` saves them"))
    }

    /// Compares `results` with `before`, then saves them; what is printed,
    /// and whether `--check` passes.
    pub fn finish(&self, root: &Path, before: Option<&str>, results: &str) -> Result<(String, bool), String> {
        let mut out = String::new();
        let mut worse = 0;
        if let (Some(name), Some(before)) = (self.name(), before) {
            (out, worse) = compared(name, before, results, self.percent()?);
        }
        if let Some(name) = &self.save {
            let at = file(root, name)?;
            std::fs::create_dir_all(at.parent().unwrap_or(root))
                .and_then(|()| std::fs::write(&at, results))
                .map_err(|e| format!("cannot write {}: {e}", at.display()))?;
        }
        if self.check && worse > 0 {
            let s = if worse == 1 { "" } else { "s" };
            writeln!(out, "\n{worse} measurement{s} worse than `{}`", self.name().unwrap_or("")).unwrap();
        }
        Ok((out, !self.check || worse == 0))
    }
}

/// The file of the results saved as `name`.
fn file(root: &Path, name: &str) -> Result<PathBuf, String> {
    let fits = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !fits {
        return Err(format!("`{name}` is no name for saved results: letters, digits, `-` and `_`"));
    }
    Ok(root.join("target").join("bench").join(format!("{name}.tsv")))
}

/// The line kept of a `measure`: the benchmark's file and name, the label,
/// then the fields the runner printed after it.
pub fn line(file: &str, bench: &str, label: &str, fields: &[&str]) -> String {
    format!("{file}\t{}\t{label}\t{}\n", bench.replace('\t', " "), fields.join("\t"))
}

fn rows(text: &str) -> Vec<Row> {
    let mut out = Vec::new();
    for line in text.lines() {
        // file, benchmark, label, runs, median, mean, spread, p99,
        // allocations, bytes, samples
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 11 {
            continue;
        }
        let n = |i: usize| f[i].parse::<i64>().unwrap_or(0);
        out.push(Row {
            key: format!("{}: {}", f[1], f[2]),
            samples: n(10).max(1) as f64,
            median: n(4),
            mean: n(5) as f64,
            spread: n(6) as f64,
            allocations: n(8),
        });
    }
    out
}

/// The table of what changed, and how many rows got worse: a median that
/// rose by more than `percent` with means further apart than twice their
/// standard error, or one more allocation.
fn compared(name: &str, before: &str, after: &str, percent: f64) -> (String, usize) {
    let old: HashMap<String, Row> = rows(before).into_iter().map(|r| (r.key.clone(), r)).collect();
    let mut table = vec![[String::new(), "before".into(), "after".into(), "change".into(), String::new()]];
    let mut worse = 0;
    for r in rows(after) {
        let now = duration_text(r.median);
        let Some(o) = old.get(&r.key) else {
            table.push([r.key, String::new(), now, String::new(), "new".into()]);
            continue;
        };
        let change = 100.0 * (r.median - o.median) as f64 / o.median.max(1) as f64;
        let error = (r.spread * r.spread / r.samples + o.spread * o.spread / o.samples).sqrt();
        let apart = (r.mean - o.mean).abs() > 2.0 * error;
        let verdict = if r.allocations > o.allocations {
            worse += 1;
            format!("allocates {} per run, not {}", r.allocations, o.allocations)
        } else if apart && change > percent {
            worse += 1;
            "slower".into()
        } else if apart && change < -percent {
            "faster".into()
        } else {
            "same".into()
        };
        table.push([r.key, duration_text(o.median), now, format!("{change:+.1}%"), verdict]);
    }
    let widths: Vec<usize> = (0..4).map(|c| table.iter().map(|r| r[c].chars().count()).max().unwrap_or(0)).collect();
    let mut out = format!("\nagainst `{name}`\n");
    for r in &table {
        let mut line = format!("  {}{}", r[0], " ".repeat(widths[0] - r[0].chars().count()));
        for c in 1..4 {
            write!(line, "  {}{}", " ".repeat(widths[c] - r[c].chars().count()), r[c]).unwrap();
        }
        writeln!(out, "{}", format!("{line}  {}", r[4]).trim_end()).unwrap();
    }
    (out, worse)
}
