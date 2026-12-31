// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `--explain` (chapter 27.3): what the release build did to the program,
//! by source line. LLVM writes an optimization record (YAML) as it
//! optimizes: each remark names its pass, where in the source it applies,
//! and a message made of arguments, some of them functions. This module
//! reads the record, keeps what a reader can act on (calls inlined or not,
//! loops vectorized or unrolled or not, and why), names functions as the
//! source does, and writes a report grouped by file and line.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use dovy_mir::Program;

use crate::residue::{Kind, Residue};

/// One remark of the record.
#[derive(Default, Debug)]
struct Remark {
    kind: String,
    pass: String,
    name: String,
    file: String,
    line: u32,
    function: String,
    /// The message's parts, in order: (key, value).
    args: Vec<(String, String)>,
}

/// The passes whose remarks are reported.
const PASSES: [&str; 4] = ["inline", "loop-vectorize", "slp-vectorizer", "loop-unroll"];

fn unquote(v: &str) -> String {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else if let Some(inner) = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        inner.replace("\\\"", "\"")
    } else {
        v.to_string()
    }
}

/// `{ File: 'x', Line: 3, Column: 7 }`: the file and line.
fn debug_loc(v: &str) -> Option<(String, u32)> {
    let inner = v.trim().strip_prefix('{')?.strip_suffix('}')?;
    let (mut file, mut line) = (None, None);
    // The file is quoted and may hold commas: take it first.
    if let Some(rest) = inner.trim_start().strip_prefix("File:") {
        let rest = rest.trim_start();
        let q = rest.chars().next()?;
        let end = rest[1..].find(q)? + 1;
        file = Some(rest[1..end].to_string());
        for part in rest[end + 1..].split(',') {
            if let Some(l) = part.trim().strip_prefix("Line:") {
                line = l.trim().parse().ok();
            }
        }
    }
    Some((file?, line?))
}

/// Whether `text` leaves a flow mapping or a quoted scalar open.
fn open(text: &str) -> bool {
    let (mut braces, mut single, mut double) = (0i32, false, false);
    let mut prev = ' ';
    for c in text.chars() {
        match c {
            '\'' if !double => single = !single,
            '"' if !single && prev != '\\' => double = !double,
            '{' if !single && !double => braces += 1,
            '}' if !single && !double => braces -= 1,
            _ => {}
        }
        prev = c;
    }
    braces > 0 || single || double
}

/// The record's lines with LLVM's folding undone: the writer wraps long
/// values (a `DebugLoc` with a long path, a long message) onto indented
/// lines, which belong to the line before.
fn unfold(record: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in record.lines() {
        let trimmed = line.trim_start();
        let continues = out.last().is_some_and(|last| {
            let indented = line.len() > trimmed.len();
            let new_item = trimmed.starts_with("- ")
                || trimmed
                    .split_once(':')
                    .is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric()));
            open(last) || (indented && !new_item)
        });
        match out.last_mut() {
            Some(last) if continues => {
                last.push(' ');
                last.push_str(trimmed.trim_end());
            }
            _ => out.push(line.trim_end().to_string()),
        }
    }
    out
}

fn parse(record: &str) -> Vec<Remark> {
    let mut out = Vec::new();
    let mut cur: Option<Remark> = None;
    let mut in_args = false;
    for line in unfold(record) {
        let line = line.as_str();
        if let Some(kind) = line.strip_prefix("--- !") {
            if let Some(r) = cur.take() {
                out.push(r);
            }
            cur = Some(Remark { kind: kind.trim().to_string(), ..Remark::default() });
            in_args = false;
            continue;
        }
        let Some(r) = cur.as_mut() else { continue };
        if line == "..." {
            out.push(cur.take().unwrap());
            continue;
        }
        if in_args {
            // `  - Key: value`; nested lines (a DebugLoc of an argument) are
            // indented further.
            if let Some(item) = line.strip_prefix("  - ") {
                if let Some((k, v)) = item.split_once(':') {
                    r.args.push((k.trim().to_string(), unquote(v)));
                }
                continue;
            }
            if line.starts_with("    ") {
                continue;
            }
            in_args = false;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        match key {
            "Pass" => r.pass = unquote(value),
            "Name" => r.name = unquote(value),
            "Function" => r.function = unquote(value),
            "DebugLoc" => {
                if let Some((f, l)) = debug_loc(value) {
                    r.file = f;
                    r.line = l;
                }
            }
            "Args" => in_args = true,
            _ => {}
        }
    }
    out.extend(cur);
    out
}

/// The report for `record`, an LLVM optimization record of `program`.
pub(crate) fn report(program: &Program, record: &str, residues: &[Residue], module: &str) -> String {
    let names: HashMap<&str, &str> = program.functions.iter().map(|f| (f.symbol.as_str(), f.name.as_str())).collect();
    let name_of = |s: &str| -> String {
        let s = s.strip_prefix('_').filter(|t| names.contains_key(t)).unwrap_or(s);
        match names.get(s) {
            Some(n) => n.to_string(),
            None => {
                // A clone LLVM made: `f.constprop.0` is `f`.
                let base = s.split('.').next().unwrap_or(s);
                names.get(base).map_or_else(|| s.to_string(), |n| n.to_string())
            }
        }
    };
    let display: HashMap<&str, &str> = program.files.iter().map(|f| (f.path.as_str(), f.display.as_str())).collect();
    // By file and line: the function, then each message once.
    let mut by_line: BTreeMap<(String, u32), (String, Vec<String>)> = BTreeMap::new();
    let (mut inlined, mut vectorized) = (0usize, 0usize);
    // Loops LLVM vectorized and gave no source line, by function: a loop
    // the compiler wrote itself, such as a checked sum's, has none. They
    // count as the others do.
    let mut unplaced: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Of a function compiled twice (see [`super::wide`]) the report tells
    // about the second code, under the function's own name, and nothing of
    // the choice between the two.
    let twice = |s: &str, form: &str| {
        let own = s.strip_suffix(form).filter(|f| names.contains_key(f.trim_start_matches('_')));
        own.map(str::to_string)
    };
    for mut r in parse(record) {
        let chosen = |(k, v): &(String, String)| k == "Callee" && (twice(v, ".base").or(twice(v, ".wide"))).is_some();
        if twice(&r.function, ".base").is_some() || r.args.iter().any(chosen) {
            continue;
        }
        if let Some(own) = twice(&r.function, ".wide") {
            r.function = own;
        }
        let known = |f: &str| display.contains_key(f) || program.files.iter().any(|p| p.display == f);
        if r.kind == "Passed"
            && matches!(r.pass.as_str(), "loop-vectorize" | "slp-vectorizer")
            && (r.line == 0 || !known(r.file.as_str()))
        {
            // `main` inlined into the generated `dovy_entry` takes its
            // loops there.
            let entry = r.function == "dovy_entry";
            if entry
                || names.contains_key(r.function.trim_start_matches('_'))
                || names.contains_key(r.function.as_str())
            {
                vectorized += 1;
                let mut message = String::from("vectorized: ");
                for (k, v) in &r.args {
                    match k.as_str() {
                        "Callee" | "Caller" => message += &format!("`{}`", name_of(v)),
                        _ => message += v,
                    }
                }
                let function = if entry { "main".to_string() } else { name_of(&r.function) };
                let listed = unplaced.entry(function).or_default();
                if !listed.contains(&message) {
                    listed.push(message);
                }
            }
            continue;
        }
        // Analysis remarks are the vectorizer's reasons; the others' are noise.
        if (r.kind == "Analysis" && r.pass != "loop-vectorize") || !PASSES.contains(&r.pass.as_str()) || r.line == 0 {
            continue;
        }
        let Some(file) = display
            .get(r.file.as_str())
            .copied()
            .or_else(|| program.files.iter().find(|f| f.display == r.file).map(|f| f.display.as_str()))
        else {
            continue;
        };
        if file == "<prelude>" {
            continue;
        }
        // The runtime's and C's functions have no body to inline: saying so
        // on every call is noise.
        if r.name == "NoDefinition" {
            continue;
        }
        // `dovy_entry` is generated: what LLVM did to it is not the program's.
        if !names.contains_key(r.function.trim_start_matches('_')) && !names.contains_key(r.function.as_str()) {
            continue;
        }
        let message = if r.pass == "inline" {
            let arg = |key: &str| r.args.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
            let (Some(callee), Some(caller)) = (arg("Callee"), arg("Caller")) else { continue };
            // The backend's own fast paths (`dovy.rc.retain` and the like)
            // are always inlined, and are not the program's calls.
            if callee.starts_with("dovy.") {
                continue;
            }
            let (callee, caller) = (name_of(callee), name_of(caller));
            if r.kind == "Passed" {
                inlined += 1;
                format!("inlined `{callee}` into `{caller}`")
            } else {
                // The reason is the text after "because", up to the cost.
                let text: String =
                    r.args.iter().filter(|(k, _)| k == "String").map(|(_, v)| v.as_str()).collect::<Vec<_>>().join("");
                let reason = text
                    .split_once("because ")
                    .map(|(_, r)| r.split("(cost=").next().unwrap_or(r).trim().trim_matches('\'').trim().to_string())
                    .unwrap_or_default();
                let mut m = format!("did not inline `{callee}` into `{caller}`");
                if !reason.is_empty() {
                    m += &format!(": {reason}");
                }
                if let (Some(cost), Some(limit)) = (arg("Cost"), arg("Threshold")) {
                    m += &format!(" (cost {cost}, limit {limit})");
                }
                m
            }
        } else {
            let mut message = String::new();
            for (k, v) in &r.args {
                match k.as_str() {
                    "Callee" | "Caller" => message += &format!("`{}`", name_of(v)),
                    _ => message += v,
                }
            }
            match (r.kind.as_str(), r.pass.as_str()) {
                ("Passed", "loop-vectorize" | "slp-vectorizer") => {
                    vectorized += 1;
                    format!("vectorized: {message}")
                }
                ("Passed", _) => message,
                (_, _) => format!("missed: {message}"),
            }
        };
        let entry = by_line.entry((file.to_string(), r.line)).or_insert_with(|| (name_of(&r.function), Vec::new()));
        if !entry.1.contains(&message) {
            entry.1.push(message);
        }
    }
    // What is left in loops (chapter 27.4), each once per line.
    let mut left = [0usize; 3];
    for r in residues {
        let Some(file) = display.get(r.file.as_str()).copied() else { continue };
        let mut m = format!("left in a loop: {}", r.what);
        if let Some(via) = &r.via {
            m += &format!(" (in `{via}`)");
        }
        let entry = by_line.entry((file.to_string(), r.line)).or_insert_with(|| (name_of(&r.function), Vec::new()));
        if !entry.1.contains(&m) {
            entry.1.push(m);
            left[r.kind as usize] += 1;
        }
    }
    let mut out = String::new();
    let _ = writeln!(out, "What the optimizer did to `{module}`, by source line (chapter 27.3).");
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let _ = writeln!(
        out,
        "{} inlined, {} vectorized.",
        plural(inlined, "call", "calls"),
        plural(vectorized, "loop or block", "loops or blocks")
    );
    let _ = writeln!(
        out,
        "Left in loops: {}, {}, {}.\n",
        plural(left[Kind::Check as usize], "check", "checks"),
        plural(left[Kind::Count as usize], "reference-count operation", "reference-count operations"),
        plural(left[Kind::Alloc as usize], "allocation", "allocations")
    );
    for ((file, line), (function, messages)) in &by_line {
        let _ = writeln!(out, "{file}:{line}  in {function}");
        for m in messages {
            let _ = writeln!(out, "    {m}");
        }
    }
    for (function, messages) in &unplaced {
        let _ = writeln!(out, "(no source line)  in {function}");
        for m in messages {
            let _ = writeln!(out, "    {m}");
        }
    }
    out
}

/// The lint `perf-hot-loop` (chapter 27.4): each check, count and
/// allocation left in a loop of a `@Hot` function, or of a loop the profile
/// says is hot, is a warning, once per line and kind.
pub(crate) fn hot_loop_warnings(program: &Program, residues: &[Residue]) {
    let by_symbol: HashMap<&str, &dovy_mir::Function> =
        program.functions.iter().map(|f| (f.symbol.as_str(), f)).collect();
    let display: HashMap<&str, &str> = program.files.iter().map(|f| (f.path.as_str(), f.display.as_str())).collect();
    let mut seen = std::collections::HashSet::new();
    for r in residues {
        let hot = r.chain.iter().filter_map(|s| by_symbol.get(s.as_str())).find(|f| f.hot);
        let why = match hot {
            Some(f) => format!("`{}` is `@Hot`", f.name),
            None if r.hot_in_profile => "the profile says this loop is hot".to_string(),
            None => continue,
        };
        let file = display.get(r.file.as_str()).copied().unwrap_or(r.file.as_str());
        if !seen.insert((file.to_string(), r.line, r.what.clone())) {
            continue;
        }
        let via = r.via.as_ref().map(|v| format!(" (in `{v}`)")).unwrap_or_default();
        eprintln!(
            "warning: {}{via} left in a loop, and {why} [perf-hot-loop]\n  --> {file}:{}\n   = help: `--explain` lists what the optimizer left in every loop\n",
            r.what, r.line
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_remarks() {
        let record = "--- !Passed\nPass:            inline\nName:            Inlined\nDebugLoc:        { File: '/p/a.dovy', Line: 13, Column: 12 }\nFunction:        _DVa5price\nArgs:\n  - String:          ''''\n  - Callee:          _DVa8discount\n    DebugLoc:        { File: '/p/a.dovy', Line: 5, Column: 0 }\n  - String:          ''' inlined into '''\n  - Caller:          _DVa5price\n...\n";
        let r = parse(record);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].pass.as_str(), r[0].line, r[0].file.as_str()), ("inline", 13, "/p/a.dovy"));
        assert_eq!(r[0].args.len(), 4);
        assert_eq!(r[0].args[1], ("Callee".to_string(), "_DVa8discount".to_string()));
    }

    #[test]
    fn reads_folded_remarks() {
        let record = "--- !Missed\nPass:            inline\nName:            TooCostly\nDebugLoc:        { File: '/a/very/long/path/hot.dovy', Line: 2, \n                   Column: 5 }\nFunction:        _DVa4main\nArgs:\n  - Callee:          _DVa5heavy\n    DebugLoc:        { File: '/a/very/long/path/hot.dovy', \n                       Line: 2, Column: 0 }\n  - String:          ' because too costly\n      to inline '\n  - String:          value that could not be identified\n      as reduction\n...\n";
        let r = parse(record);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].line, r[0].file.as_str()), (2, "/a/very/long/path/hot.dovy"));
        assert_eq!(r[0].args[1].1, " because too costly to inline ");
        assert_eq!(r[0].args[2].1, "value that could not be identified as reduction");
        assert_eq!(r[0].args.len(), 3);
    }
}
