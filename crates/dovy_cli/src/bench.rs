// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy bench-gate`: the benchmark gates of chapter 27.9.
//!
//! Reads `bench/manifest.toml`, builds each Dovy program in a release
//! build and its C reference, checks that both print the same results,
//! times both, and applies the targets of 27.2 by suite and the
//! regression thresholds of 27.9 against a saved earlier run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use serde_json::{Value, json};

#[derive(clap::Args)]
pub struct GateArgs {
    /// The directory holding `manifest.toml`.
    #[arg(long, default_value = "bench")]
    suite: PathBuf,
    /// Check every result with the small sizes and one run, without timing
    /// gates: the correctness check that runs with the tests.
    #[arg(long)]
    quick: bool,
    /// Only the benchmarks whose name contains this text.
    #[arg(long)]
    filter: Option<String>,
    /// Write the times of this run to a file, to compare later runs with.
    #[arg(long)]
    save: Option<PathBuf>,
    /// An earlier run saved with `--save`: report regressions against it.
    #[arg(long)]
    baseline: Option<PathBuf>,
    /// Fail when a gate fails. Without it, the report says which would.
    #[arg(long)]
    gate: bool,
    /// Build the Dovy programs with this compiler instead of this one: the
    /// compiler written in Dovy (`dovyc`), run as `COMPILER build main.dovy
    /// -o release/main --release` with the environment of this command
    /// (`DOVY_STD`, `DOVY_PRELUDE`, `DOVY_RUNTIME_DIR`).
    #[arg(long)]
    compiler: Option<PathBuf>,
}

struct Defaults {
    warmup: usize,
    runs: usize,
    cc: String,
    cflags: Vec<String>,
    libs: Vec<String>,
    machines: Vec<String>,
}

struct Suite {
    geomean: f64,
    single: f64,
}

struct Bench {
    name: String,
    suite: String,
    dir: PathBuf,
    size: i64,
    relative: f64,
    tolerance: f64,
    exception: Option<String>,
    /// Libraries the C reference links besides the defaults', such as
    /// OpenSSL's for the TLS handshakes.
    libs: Vec<String>,
}

struct Measured {
    name: String,
    suite: String,
    dovy: Vec<f64>,
    reference: Vec<f64>,
    hash: String,
}

/// Regression thresholds of 27.9, gate 2.
const SINGLE_REGRESSION: f64 = 0.05;
const SUITE_REGRESSION: f64 = 0.02;

pub fn run(args: &GateArgs) -> Result<ExitCode, String> {
    let manifest_path = args.suite.join("manifest.toml");
    let text =
        std::fs::read_to_string(&manifest_path).map_err(|e| format!("cannot read {}: {e}", manifest_path.display()))?;
    let table: toml::Table = text.parse().map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let (defaults, suites, benches) = parse(&table, args.quick)?;
    let scratch = std::env::temp_dir().join(format!("dovy-bench-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).map_err(|e| format!("cannot create {}: {e}", scratch.display()))?;
    let machine = machine();
    let gated = defaults.machines.contains(&machine);
    let mut measured = Vec::new();
    let mut wrong = Vec::new();
    for b in &benches {
        if args.filter.as_ref().is_some_and(|f| !b.name.contains(f.as_str())) {
            continue;
        }
        if cfg!(windows) && posix_only(&args.suite.join(&b.dir).join("reference.c")) {
            // Windows has no POSIX headers such as `regex.h` to build the
            // reference with.
            eprintln!("{}: skipped, its C reference needs POSIX headers", b.name);
            continue;
        }
        if !b.libs.is_empty() && !links(&defaults.cc, &b.libs, &scratch) {
            // A library the reference links, such as OpenSSL, is not
            // installed here.
            eprintln!("{}: skipped, its C reference needs {}", b.name, b.libs.join(" "));
            continue;
        }
        eprintln!("{}: building", b.name);
        let work = scratch.join(&b.name);
        let (dovy, reference, hash) = build(&args.suite, b, &defaults, &work, args.compiler.as_deref())?;
        let (want, _) = time_once(&reference, b.size)?;
        let (got, _) = time_once(&dovy, b.size)?;
        if let Err(why) = same_results(&want, &got, b.relative) {
            eprintln!("{}: WRONG RESULT: {why}", b.name);
            wrong.push(b.name.clone());
            continue;
        }
        if args.quick {
            eprintln!("{}: results agree", b.name);
            continue;
        }
        let (mut td, mut tr) = (Vec::new(), Vec::new());
        for _ in 0..defaults.warmup {
            time_once(&dovy, b.size)?;
            time_once(&reference, b.size)?;
        }
        // Alternated, so a drift of the machine affects both alike.
        for _ in 0..defaults.runs {
            td.push(time_once(&dovy, b.size)?.1);
            tr.push(time_once(&reference, b.size)?.1);
        }
        eprintln!("{}: dovy {:.4} s, reference {:.4} s", b.name, median(&td), median(&tr));
        measured.push(Measured { name: b.name.clone(), suite: b.suite.clone(), dovy: td, reference: tr, hash });
    }
    let _ = std::fs::remove_dir_all(&scratch);
    if args.quick {
        return if wrong.is_empty() {
            println!("{} benchmarks give the reference results", benches.len());
            Ok(ExitCode::SUCCESS)
        } else {
            println!("wrong results: {}", wrong.join(", "));
            Ok(ExitCode::from(1))
        };
    }
    let baseline = match &args.baseline {
        Some(p) => Some(load(p)?),
        None => None,
    };
    let failed = report(&measured, &suites, &benches, baseline.as_ref(), &wrong, &machine, gated);
    if let Some(path) = &args.save {
        let saved = save(&measured, &machine);
        std::fs::write(path, serde_json::to_string_pretty(&saved).unwrap())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(if failed && args.gate { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn parse(table: &toml::Table, quick: bool) -> Result<(Defaults, BTreeMap<String, Suite>, Vec<Bench>), String> {
    let d = table.get("defaults").and_then(|v| v.as_table()).ok_or("the manifest has no [defaults]")?;
    let int = |t: &toml::Table, k: &str| t.get(k).and_then(|v| v.as_integer());
    let float = |t: &toml::Table, k: &str| t.get(k).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64)));
    let strings = |t: &toml::Table, k: &str| -> Vec<String> {
        t.get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };
    let runs = int(d, "runs").unwrap_or(10) as usize;
    if runs < 10 && !quick {
        return Err(format!("`runs` is {runs}, and a gate needs at least 10 (27.9)"));
    }
    let defaults = Defaults {
        warmup: if quick { 0 } else { int(d, "warmup").unwrap_or(2) as usize },
        runs: if quick { 1 } else { runs },
        cc: d.get("cc").and_then(|v| v.as_str()).unwrap_or("cc").to_string(),
        cflags: strings(d, "cflags"),
        libs: strings(d, "libs"),
        machines: strings(d, "machines"),
    };
    let mut suites = BTreeMap::new();
    if let Some(s) = table.get("suites").and_then(|v| v.as_table()) {
        for (name, v) in s {
            let t = v.as_table().ok_or_else(|| format!("[suites.{name}] is not a table"))?;
            let geomean = float(t, "geomean").ok_or_else(|| format!("[suites.{name}] has no `geomean`"))?;
            let single = float(t, "single").unwrap_or(geomean);
            suites.insert(name.clone(), Suite { geomean, single });
        }
    }
    let mut benches = Vec::new();
    for entry in table.get("bench").and_then(|v| v.as_array()).ok_or("the manifest has no [[bench]] entry")? {
        let t = entry.as_table().ok_or("a [[bench]] entry is not a table")?;
        let s = |k: &str| t.get(k).and_then(|v| v.as_str()).map(String::from);
        let name = s("name").ok_or("a [[bench]] entry has no `name`")?;
        let suite = s("suite").ok_or_else(|| format!("`{name}` has no `suite`"))?;
        if !suites.contains_key(&suite) {
            return Err(format!("`{name}` is in the suite `{suite}`, which [suites] does not define"));
        }
        for k in ["metric", "unit", "precision"] {
            if !t.contains_key(k) {
                return Err(format!("`{name}` has no `{k}` (27.9)"));
            }
        }
        let size = if quick { int(t, "quick_size").or(int(t, "size")) } else { int(t, "size") };
        let relative = t.get("precision").and_then(|v| v.as_table()).and_then(|p| float(p, "relative")).unwrap_or(0.0);
        benches.push(Bench {
            dir: PathBuf::from(s("dir").ok_or_else(|| format!("`{name}` has no `dir`"))?),
            size: size.ok_or_else(|| format!("`{name}` has no `size`"))?,
            tolerance: float(t, "tolerance").unwrap_or(SINGLE_REGRESSION),
            exception: s("exception"),
            libs: strings(t, "libs"),
            name,
            suite,
            relative,
        });
    }
    Ok((defaults, suites, benches))
}

/// Whether a C reference includes headers only POSIX systems have.
fn posix_only(reference: &Path) -> bool {
    let text = std::fs::read_to_string(reference).unwrap_or_default();
    ["<regex.h>", "<unistd.h>", "<pthread.h>", "<sys/time.h>", "<ucontext.h>"]
        .iter()
        .any(|h| text.contains(&format!("#include {h}")))
}

/// Whether a program linking `libs` builds here.
fn links(cc: &str, libs: &[String], scratch: &Path) -> bool {
    let _ = std::fs::create_dir_all(scratch);
    let src = scratch.join("links.c");
    if std::fs::write(&src, "int main(void) { return 0; }\n").is_err() {
        return false;
    }
    Command::new(cc)
        .arg(&src)
        .arg("-o")
        .arg(scratch.join("links"))
        .args(libs)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Build the Dovy program with its size written in, and the reference.
fn build(
    root: &Path,
    b: &Bench,
    d: &Defaults,
    work: &Path,
    compiler: Option<&Path>,
) -> Result<(PathBuf, PathBuf, String), String> {
    let dir = root.join(&b.dir);
    std::fs::create_dir_all(work).map_err(|e| format!("cannot create {}: {e}", work.display()))?;
    let source = std::fs::read_to_string(dir.join("main.dovy"))
        .map_err(|e| format!("cannot read {}: {e}", dir.join("main.dovy").display()))?;
    let hash = format!("{:016x}", fnv(source.as_bytes()));
    let mut lines: Vec<String> = source.lines().map(String::from).collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("const SIZE: Int ="))
        .ok_or_else(|| format!("{}/main.dovy declares no `const SIZE: Int`", dir.display()))?;
    lines[at] = format!("const SIZE: Int = {}", b.size);
    std::fs::write(work.join("main.dovy"), lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    let exe = if cfg!(windows) { "main.exe" } else { "main" };
    let dovy = work.join("release").join(exe);
    let me = match compiler {
        Some(c) => c.to_path_buf(),
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let mut command = Command::new(&me);
    if compiler.is_some() {
        std::fs::create_dir_all(work.join("release")).map_err(|e| e.to_string())?;
        command.args(["build", "main.dovy", "-o"]).arg(&dovy).arg("--release");
    } else {
        command.args(["build", "--release", "main.dovy"]);
    }
    let out = command.current_dir(work).output().map_err(|e| format!("cannot run {}: {e}", me.display()))?;
    if !out.status.success() {
        return Err(format!("{}: the release build failed:\n{}", b.name, String::from_utf8_lossy(&out.stderr)));
    }
    let reference = work.join(if cfg!(windows) { "reference.exe" } else { "reference" });
    let out = Command::new(&d.cc)
        .args(&d.cflags)
        .arg(dir.join("reference.c"))
        .arg("-o")
        .arg(&reference)
        // Windows has the math functions in its C runtime and no `libm`.
        .args(d.libs.iter().filter(|l| !(cfg!(windows) && l.as_str() == "-lm")))
        .args(&b.libs)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", d.cc))?;
    if !out.status.success() {
        return Err(format!("{}: the reference does not compile:\n{}", b.name, String::from_utf8_lossy(&out.stderr)));
    }
    Ok((dovy, reference, hash))
}

/// Run once: the output and the wall time in seconds.
fn time_once(exe: &Path, size: i64) -> Result<(String, f64), String> {
    let start = Instant::now();
    let out = Command::new(exe).arg(size.to_string()).output().map_err(|e| format!("{}: {e}", exe.display()))?;
    let secs = start.elapsed().as_secs_f64();
    if !out.status.success() {
        return Err(format!("{} failed:\n{}", exe.display(), String::from_utf8_lossy(&out.stderr)));
    }
    // C's stdio writes CRLF on Windows and Dovy writes LF: compare lines.
    Ok((String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), secs))
}

/// Whether two outputs agree: the same text around the numbers, and each
/// number within `relative` of the other's (exactly when 0).
pub fn same_results(want: &str, got: &str, relative: f64) -> Result<(), String> {
    let (wt, wn) = split_numbers(want);
    let (gt, gn) = split_numbers(got);
    if wt != gt || wn.len() != gn.len() {
        return Err(format!("expected\n{want}\nbut got\n{got}"));
    }
    for (a, b) in wn.iter().zip(&gn) {
        let scale = a.abs().max(b.abs()).max(f64::MIN_POSITIVE);
        if (a - b).abs() / scale > relative && a != b {
            return Err(format!("{b} differs from the reference's {a} by more than {relative:e}"));
        }
    }
    Ok(())
}

/// The text with each number replaced by `#`, and the numbers.
fn split_numbers(s: &str) -> (String, Vec<f64>) {
    let mut text = String::new();
    let mut nums = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_digit()
            || (b[i] == b'-'
                && b.get(i + 1).is_some_and(u8::is_ascii_digit)
                && (i == 0 || !b[i - 1].is_ascii_alphanumeric()));
        if !starts {
            text.push(b[i] as char);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len()
            && (b[j].is_ascii_digit()
                || b[j] == b'.'
                || b[j] == b'e'
                || b[j] == b'E'
                || ((b[j] == b'-' || b[j] == b'+') && matches!(b[j - 1], b'e' | b'E')))
        {
            j += 1;
        }
        match s[i..j].parse::<f64>() {
            Ok(v) => {
                nums.push(v);
                text.push('#');
            }
            Err(_) => text.push_str(&s[i..j]),
        }
        i = j;
    }
    (text, nums)
}

pub fn median(xs: &[f64]) -> f64 {
    let mut v = xs.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return f64::NAN;
    }
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

fn geomean(xs: &[f64]) -> f64 {
    (xs.iter().map(|x| x.ln()).sum::<f64>() / xs.len() as f64).exp()
}

/// The two-sided p-value of the Mann-Whitney U test that `a` and `b` come
/// from the same distribution, by the normal approximation with the tie
/// correction (good from about 8 runs on each side).
pub fn mann_whitney(a: &[f64], b: &[f64]) -> f64 {
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    if a.is_empty() || b.is_empty() {
        return 1.0;
    }
    let mut all: Vec<(f64, usize)> = a.iter().map(|x| (*x, 0)).chain(b.iter().map(|x| (*x, 1))).collect();
    all.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut ranks = vec![0.0; all.len()];
    let mut ties = 0.0;
    let mut i = 0;
    while i < all.len() {
        let mut j = i;
        while j + 1 < all.len() && all[j + 1].0 == all[i].0 {
            j += 1;
        }
        let r = (i + j) as f64 / 2.0 + 1.0;
        ranks[i..=j].fill(r);
        let t = (j - i + 1) as f64;
        ties += t * t * t - t;
        i = j + 1;
    }
    let r1: f64 = all.iter().zip(&ranks).filter(|(x, _)| x.1 == 0).map(|(_, r)| r).sum();
    let u = r1 - n1 * (n1 + 1.0) / 2.0;
    let n = n1 + n2;
    let mean = n1 * n2 / 2.0;
    let var = n1 * n2 / 12.0 * ((n + 1.0) - ties / (n * (n - 1.0)));
    if var <= 0.0 {
        return 1.0;
    }
    let z = ((u - mean).abs() - 0.5).max(0.0) / var.sqrt();
    (2.0 * (1.0 - normal_cdf(z))).min(1.0)
}

fn normal_cdf(z: f64) -> f64 {
    0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2))
}

/// The error function, to about 1e-7 (Abramowitz and Stegun 7.1.26).
fn erf(x: f64) -> f64 {
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592)
            * t
            * (-x * x).exp();
    s * y
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

fn machine() -> String {
    let os = match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        a => a,
    };
    format!("{os}-{arch}")
}

fn save(measured: &[Measured], machine: &str) -> Value {
    let benches: serde_json::Map<String, Value> = measured
        .iter()
        .map(|m| {
            (m.name.clone(), json!({ "suite": m.suite, "program": m.hash, "dovy": m.dovy, "reference": m.reference }))
        })
        .collect();
    json!({ "machine": machine, "benches": benches })
}

/// The Dovy times of each benchmark in a saved run.
fn load(path: &Path) -> Result<BTreeMap<String, Vec<f64>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = BTreeMap::new();
    if let Some(b) = v.get("benches").and_then(|b| b.as_object()) {
        for (name, e) in b {
            let times: Vec<f64> =
                e.get("dovy").and_then(|t| t.as_array()).into_iter().flatten().filter_map(|x| x.as_f64()).collect();
            out.insert(name.clone(), times);
        }
    }
    Ok(out)
}

/// Print the report; whether a gate fails.
fn report(
    measured: &[Measured],
    suites: &BTreeMap<String, Suite>,
    benches: &[Bench],
    baseline: Option<&BTreeMap<String, Vec<f64>>>,
    wrong: &[String],
    machine: &str,
    gated: bool,
) -> bool {
    let mut failed = !wrong.is_empty();
    println!("Benchmark gates (27.9) on {machine}{}", if gated { "" } else { ", not a gate machine: reported only" });
    println!();
    println!("{:<16} {:<8} {:>10} {:>10} {:>7}  verdict", "benchmark", "suite", "dovy s", "ref s", "ratio");
    let mut by_suite: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for m in measured {
        let ratio = median(&m.dovy) / median(&m.reference);
        by_suite.entry(m.suite.as_str()).or_default().push(ratio);
        let s = &suites[&m.suite];
        let exception = benches.iter().find(|b| b.name == m.name).and_then(|b| b.exception.clone());
        let verdict = if ratio <= s.single {
            "meets the target".to_string()
        } else if let Some(e) = &exception {
            format!("misses the target of {:.2}x, allowed by {e}", s.single)
        } else {
            if gated {
                failed = true;
            }
            format!("MISSES the target of {:.2}x", s.single)
        };
        println!(
            "{:<16} {:<8} {:>10.4} {:>10.4} {:>6.2}x  {verdict}",
            m.name,
            m.suite,
            median(&m.dovy),
            median(&m.reference),
            ratio
        );
    }
    for name in wrong {
        println!("{name:<16} WRONG RESULT: fails whatever its speed");
    }
    println!();
    for (suite, ratios) in &by_suite {
        let g = geomean(ratios);
        let s = &suites[*suite];
        let ok = g <= s.geomean;
        if !ok && gated {
            failed = true;
        }
        println!(
            "suite {suite}: geometric mean {g:.2}x, target {:.2}x: {}",
            s.geomean,
            if ok { "met" } else { "MISSED" }
        );
    }
    if let Some(base) = baseline {
        println!();
        let mut suite_changes: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for m in measured {
            let Some(before) = base.get(&m.name).filter(|b| !b.is_empty()) else { continue };
            let change = median(&m.dovy) / median(before) - 1.0;
            suite_changes.entry(m.suite.as_str()).or_default().push(1.0 + change);
            let p = mann_whitney(&m.dovy, before);
            let tolerance = benches.iter().find(|b| b.name == m.name).map_or(SINGLE_REGRESSION, |b| b.tolerance);
            let regressed = change > tolerance && p < 0.01;
            if regressed {
                failed = true;
            }
            println!(
                "{:<16} {:+.1}% against the baseline (p = {p:.3}){}",
                m.name,
                change * 100.0,
                if regressed { ": REGRESSION" } else { "" }
            );
        }
        for (suite, changes) in suite_changes {
            let g = geomean(&changes) - 1.0;
            if g > SUITE_REGRESSION {
                failed = true;
            }
            println!(
                "suite {suite}: {:+.1}% against the baseline{}",
                g * 100.0,
                if g > SUITE_REGRESSION { ": REGRESSION" } else { "" }
            );
        }
    }
    println!();
    println!("{}", if failed { "gates: FAILED" } else { "gates: passed" });
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_agree_within_the_precision() {
        assert!(same_results("-0.16907516382852447\n", "-0.169075163828524\n", 1e-9).is_ok());
        assert!(same_results("1.5\n", "1.6\n", 1e-9).is_err());
        assert!(same_results("check: 4\n", "check: 4\n", 0.0).is_ok());
        assert!(same_results("check: 4\n", "total: 4\n", 0.0).is_err());
        assert!(same_results("149975\n", "1.49975e5\n", 0.0).is_ok());
    }

    #[test]
    fn mann_whitney_separates_distinct_samples() {
        let a: Vec<f64> = (0..10).map(|i| 1.0 + f64::from(i) * 0.001).collect();
        let b: Vec<f64> = (0..10).map(|i| 1.2 + f64::from(i) * 0.001).collect();
        assert!(mann_whitney(&a, &b) < 0.01);
        let c: Vec<f64> = (0..10).map(|i| 1.0 + f64::from((i * 7) % 10) * 0.001).collect();
        assert!(mann_whitney(&a, &c) > 0.5);
    }
}
