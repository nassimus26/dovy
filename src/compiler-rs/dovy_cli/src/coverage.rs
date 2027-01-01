// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Line coverage for `dovy test --coverage` (chapter 19): the statements
//! of a project's own files, from their syntax, and the lines the test
//! binary recorded through `dovy_rt_cover`.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use dovy_syntax::{SyntaxKind, SyntaxNode};

/// One source file measured: what failures show, and its text.
pub struct Measured<'a> {
    pub display: &'a str,
    pub text: &'a str,
}

/// The statements of one file: first and last line of each.
pub fn statements(text: &str) -> Vec<(u32, u32)> {
    let parse = dovy_syntax::parse(text);
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line = |offset: usize| starts.partition_point(|&s| s <= offset) as u32;
    let mut out = Vec::new();
    for node in parse.syntax().descendants() {
        if !is_statement(&node) || !in_code(&node) {
            continue;
        }
        // The first and last token that are not trivia.
        let range = node.text_range();
        let text_of = &text[usize::from(range.start())..usize::from(range.end())];
        let lead = text_of.len() - text_of.trim_start().len();
        let trail = text_of.len() - text_of.trim_end().len();
        let from = line(usize::from(range.start()) + lead);
        let to = line((usize::from(range.end()) - trail).max(usize::from(range.start()) + lead + 1) - 1);
        out.push((from, to.max(from)));
    }
    out.sort();
    out.dedup();
    out
}

fn is_statement(node: &SyntaxNode) -> bool {
    use SyntaxKind::*;
    matches!(node.kind(), LOCAL_DECL | USE_STMT | ASSIGN_STMT | FOR_STMT | WHILE_STMT | ASSERT_STMT | EXPR_STMT)
        || node.kind() == FUN_BODY && !node.children().any(|c| c.kind() == BLOCK)
}

/// Inside a function, an `init` block or a property, and not in a test
/// or a benchmark, which are not the code measured.
fn in_code(node: &SyntaxNode) -> bool {
    use SyntaxKind::*;
    let mut code = false;
    for a in node.ancestors().skip(1) {
        match a.kind() {
            TEST_DECL | BENCH_DECL => return false,
            FUN_DECL | INIT_BLOCK | PROPERTY | SETTER => code = true,
            _ => {}
        }
    }
    code
}

/// What a run covered, per file and in all.
pub struct Coverage {
    pub text: String,
    pub lcov: String,
    pub percent: f64,
}

/// `seen` holds the lines recorded by the test binary, per file; a
/// statement counts as run when any line it spans ran.
pub fn measure(files: &[Measured<'_>], seen: &[HashSet<u32>]) -> Coverage {
    let (mut ran_all, mut all) = (0usize, 0usize);
    let mut rows = Vec::new();
    let mut lcov = String::new();
    for (f, lines) in files.iter().zip(seen) {
        let stmts = statements(f.text);
        if stmts.is_empty() {
            continue;
        }
        // Per first line: whether any statement starting there ran.
        let mut by_line: BTreeMap<u32, bool> = BTreeMap::new();
        for &(from, to) in &stmts {
            let ran = (from..=to).any(|l| lines.contains(&l));
            *by_line.entry(from).or_default() |= ran;
        }
        let ran = by_line.values().filter(|r| **r).count();
        ran_all += ran;
        all += by_line.len();
        let missed: Vec<u32> = by_line.iter().filter(|(_, r)| !**r).map(|(l, _)| *l).collect();
        rows.push((f.display.to_string(), 100.0 * ran as f64 / by_line.len() as f64, ranges(&missed)));
        writeln!(lcov, "SF:{}", f.display).unwrap();
        for (l, r) in &by_line {
            writeln!(lcov, "DA:{l},{}", u32::from(*r)).unwrap();
        }
        writeln!(lcov, "LF:{}\nLH:{ran}\nend_of_record", by_line.len()).unwrap();
    }
    let percent = if all == 0 { 100.0 } else { 100.0 * ran_all as f64 / all as f64 };
    let mut text = format!("coverage: {percent:.1}% of lines ({ran_all} of {all})\n");
    let width = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
    for (name, p, missed) in rows {
        write!(text, "  {name:<width$}  {p:>5.1}%").unwrap();
        if !missed.is_empty() {
            write!(text, "  not run: {missed}").unwrap();
        }
        text.push('\n');
    }
    Coverage { text, lcov, percent }
}

/// `3, 7-9, 12` for the lines 3, 7, 8, 9 and 12, where consecutive lines
/// with no statement between them also join a range.
fn ranges(lines: &[u32]) -> String {
    let mut parts: Vec<(u32, u32)> = Vec::new();
    for &l in lines {
        match parts.last_mut() {
            Some((_, end)) if *end + 1 == l => *end = l,
            _ => parts.push((l, l)),
        }
    }
    parts.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(", ")
}

/// The keys `dovy_rt_cover` wrote, one per line: file index in the high
/// 32 bits, line in the low.
pub fn read_keys(text: &str) -> Vec<(u32, u32)> {
    text.lines().filter_map(|l| l.trim().parse::<u64>().ok()).map(|k| ((k >> 32) as u32, k as u32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_found_in_code_only() {
        let src = "fun f(x: Int): Int {\n    let y = x + 1\n    if y > 2 {\n        return y\n    }\n    return 0\n}\n\nfun g() = 3\n\ntest \"t\" {\n    let z = 1\n}\n";
        let s = statements(src);
        assert_eq!(s, vec![(2, 2), (3, 5), (4, 4), (6, 6), (9, 9)]);
    }

    #[test]
    fn missed_lines_join_into_ranges() {
        assert_eq!(ranges(&[3, 7, 8, 9, 12]), "3, 7-9, 12");
    }
}
