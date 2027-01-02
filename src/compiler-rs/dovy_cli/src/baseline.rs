// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `dovy bench` saves of a run and compares with a saved one (19.14):
//! a file of `target/bench/` for each name, with a line for each `measure`,
//! its fields between tabs. `src/compiler/src/baseline.dovy` does the same.

use crate::test::duration_text;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The options of `dovy bench` about saved runs.
#[derive(clap::Args, Clone, Default)]
pub struct Against {
    /// Save the results under this name, in `target/bench/`.
    #[arg(long, value_name = "NAME")]
    pub save: Option<String>,
    /// Show what changed since the results saved under this name, or since
    /// this branch or commit, whose benchmarks are then built and run first.
    #[arg(long, value_name = "NAME")]
    pub compare: Option<String>,
    /// Fail when a benchmark got slower than the saved results, beyond
    /// noise, or allocates more: those of `--compare`, or `baseline`.
    #[arg(long)]
    pub check: bool,
    /// By how many percent a median may rise before `--check` fails: 5, or
    /// `[bench] regress` of dovy.toml.
    #[arg(long, value_name = "PERCENT")]
    pub regress: Option<String>,
}

/// One `measure`: times in nanoseconds, and allocations per run.
struct Row {
    key: String,
    median: i64,
    mean: f64,
    /// Half of the 95% confidence interval of the mean.
    half: f64,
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
    /// name is said at once. Without any under the name of `--compare`, a
    /// branch or a commit of that name runs its benchmarks, with `run`, the
    /// arguments of this command.
    pub fn ready(&self, root: &Path, run: &[String]) -> Result<Option<String>, String> {
        self.percent()?;
        if let Some(name) = &self.save {
            file(root, name)?;
        }
        let Some(name) = self.name() else { return Ok(None) };
        let at = file(root, name);
        if let Ok(text) = at.as_ref().map_err(|_| ()).and_then(|at| std::fs::read_to_string(at).map_err(|_| ())) {
            return Ok(Some(text));
        }
        let compared = self.compare.is_some() && !name.starts_with('-');
        let commit = format!("{name}^{{commit}}");
        if compared && let Some(commit) = git(root, &["rev-parse", "--verify", "--quiet", &commit]) {
            return measured_at(root, name, &commit, run).map(Some);
        }
        at?;
        let no_branch = if self.compare.is_some() { ", and no branch or commit has that name" } else { "" };
        Err(format!("no results are saved as `{name}`: `dovy bench --save {name}` saves them{no_branch}"))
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

/// What `git` answers in `dir`, without the line's end; `None` when it fails.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).current_dir(dir).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end_matches(['\n', '\r']).to_string())
}

/// The results of the benchmarks of `commit`, which `name` stands for: they
/// are built and run in a working tree of their own under `target/`, which
/// is removed after.
fn measured_at(root: &Path, name: &str, commit: &str, run: &[String]) -> Result<String, String> {
    let short: String = commit.chars().take(12).collect();
    eprintln!("Measuring `{name}` ({short})");
    let tree = root.join("target").join("bench").join(format!("tree-{short}-{}", std::process::id()));
    let inside = git(root, &["rev-parse", "--show-prefix"]).unwrap_or_default();
    std::fs::create_dir_all(tree.parent().unwrap_or(root))
        .map_err(|e| format!("cannot write {}: {e}", tree.display()))?;
    let at = tree.to_string_lossy();
    // No hook of the repository runs for a tree of a moment.
    let hooks = "core.hooksPath=/dev/null";
    git(root, &["-c", hooks, "worktree", "add", "--quiet", "--detach", "--force", &at, commit])
        .ok_or_else(|| format!("git cannot make a working tree of `{name}` in {at}"))?;
    let project = tree.join(inside);
    let result = std::env::current_exe().map_err(|e| e.to_string()).and_then(|dovy| {
        let status = Command::new(dovy)
            .args(run)
            .args(["--save", "measured"])
            .current_dir(&project)
            .stdout(std::process::Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        let results = file(&project, "measured").and_then(|f| std::fs::read_to_string(f).map_err(|e| e.to_string()));
        if status.success() { results } else { Err(format!("its benchmarks ended with {status}")) }
    });
    if git(root, &["worktree", "remove", "--force", &at]).is_none() {
        let _ = std::fs::remove_dir_all(&tree);
        let _ = git(root, &["worktree", "prune"]);
    }
    result.map_err(|e| format!("cannot compare with `{name}`: {e}"))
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
/// then its figures.
pub fn line(file: &str, bench: &str, label: &str, fields: &[String]) -> String {
    format!("{file}\t{}\t{label}\t{}\n", bench.replace('\t', " "), fields.join("\t"))
}

fn rows(text: &str) -> Vec<Row> {
    let mut out = Vec::new();
    for line in text.lines() {
        // file, benchmark, label, runs, median, mean, spread, p99,
        // allocations, bytes, samples, lock waits, their time, the time of
        // the cycle collector, half of the interval, and what the
        // processor counted for a run: instructions, cycles, cache misses,
        // mispredicted branches; 0.5.8 wrote none of the last eight
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 11 {
            continue;
        }
        let n = |i: usize| f[i].parse::<i64>().unwrap_or(0);
        let half = f.get(14).and_then(|h| h.parse::<f64>().ok());
        out.push(Row {
            key: format!("{}: {}", f[1], f[2]),
            median: n(4),
            mean: n(5) as f64,
            half: half.unwrap_or(2.0 * n(6) as f64 / (n(10).max(1) as f64).sqrt()),
            allocations: n(8),
        });
    }
    out
}

/// The table of what changed, and how many rows got worse: a median that
/// rose by more than `percent` when the 95% confidence interval of the
/// mean's change is above zero, or one more allocation.
fn compared(name: &str, before: &str, after: &str, percent: f64) -> (String, usize) {
    let old: HashMap<String, Row> = rows(before).into_iter().map(|r| (r.key.clone(), r)).collect();
    let mut table = vec![[
        String::new(),
        "before".into(),
        "after".into(),
        "change".into(),
        "95% of the mean".into(),
        String::new(),
    ]];
    let mut worse = 0;
    for r in rows(after) {
        let now = duration_text(r.median);
        let Some(o) = old.get(&r.key) else {
            table.push([r.key, String::new(), now, String::new(), String::new(), "new".into()]);
            continue;
        };
        let change = 100.0 * (r.median - o.median) as f64 / o.median.max(1) as f64;
        let half = (r.half * r.half + o.half * o.half).sqrt();
        let apart = (r.mean - o.mean).abs() > half;
        let of = |change: f64| 100.0 * change / o.mean.max(1.0);
        let interval = format!("{:+.1}% to {:+.1}%", of(r.mean - o.mean - half), of(r.mean - o.mean + half));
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
        table.push([r.key, duration_text(o.median), now, format!("{change:+.1}%"), interval, verdict]);
    }
    let widths: Vec<usize> = (0..5).map(|c| table.iter().map(|r| r[c].chars().count()).max().unwrap_or(0)).collect();
    let mut out = format!("\nagainst `{name}`\n");
    for r in &table {
        let mut line = format!("  {}{}", r[0], " ".repeat(widths[0] - r[0].chars().count()));
        for c in 1..5 {
            write!(line, "  {}{}", " ".repeat(widths[c] - r[c].chars().count()), r[c]).unwrap();
        }
        writeln!(out, "{}", format!("{line}  {}", r[5]).trim_end()).unwrap();
    }
    (out, worse)
}
