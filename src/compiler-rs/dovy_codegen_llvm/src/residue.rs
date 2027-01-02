// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the optimizer left inside loops (chapter 27.4): the checks,
//! reference-count operations and allocations of the optimized module that
//! still run on every iteration, by source line.
//!
//! Each of them is a call in the optimized IR: a check's failure path calls
//! `dovy_rt_trap_value`, a count's slow path calls the runtime, and an
//! allocation is a runtime call. A block is in a loop when it is part of a
//! cycle of its function's control flow; a check's failure block leaves the
//! loop, so it counts when the branch into it is in one. Where in the
//! source a call comes from is its debug location, which names the
//! functions it was inlined through: the innermost one of the program's
//! own files is where it is reported, and a `@Hot` function anywhere on
//! that chain makes it a `perf-hot-loop` warning.

use std::collections::HashMap;

/// What kind of cost is left in a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Check,
    Count,
    Alloc,
}

/// One cost left in a loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Residue {
    pub kind: Kind,
    /// What it is, such as "overflow check" or "release".
    pub what: String,
    /// The program's file and line, as the debug information names them.
    pub file: String,
    pub line: u32,
    /// The program's function it is in, by symbol.
    pub function: String,
    /// The library function it was inlined from, by its Dovy name, when the
    /// innermost location is not the program's.
    pub via: Option<String>,
    /// Every function of the program on its inlining chain, by symbol,
    /// innermost first.
    pub chain: Vec<String>,
    /// Whether the profile says the loop is hot.
    pub hot_in_profile: bool,
}

/// What a call costs in a loop, by its callee; `None` for calls that are
/// not reported.
fn classify(callee: &str, first_arg: Option<i64>) -> Option<(Kind, String)> {
    let count = |w: &str| Some((Kind::Count, w.to_string()));
    match callee {
        "dovy_rt_trap_value" => {
            let what = match first_arg {
                Some(1) => "overflow check",
                Some(2) => "division-by-zero check",
                Some(3) => "shift range check",
                Some(4) => "conversion check",
                Some(5) => "negative exponent check",
                Some(6) => "`require` check",
                Some(7) => "`assert` check",
                Some(8) => "index check",
                _ => "check",
            };
            Some((Kind::Check, what.to_string()))
        }
        "dovy_rt_retain" | "dovy.rc.retain" | "dovy.rc.retain_own" | "dovy_rt_retain_str" | "dovy.rc.retain_str"
        | "dovy_rt_retain_dyn" => count("retain"),
        "dovy_rt_release"
        | "dovy.rc.release"
        | "dovy.rc.release_own"
        | "dovy_rt_release_into"
        | "dovy.rc.release_into"
        | "dovy.rc.release_into_own"
        | "dovy_rt_release_str"
        | "dovy.rc.release_str"
        | "dovy_rt_release_dyn" => count("release"),
        "dovy_rt_weak_retain" => count("weak retain"),
        "dovy_rt_weak_release" => count("weak release"),
        "dovy_rt_alloc" | "dovy_rt_alloc_class" => Some((Kind::Alloc, "allocation".to_string())),
        "dovy_rt_list_reserve"
        | "dovy.list.reserve"
        | "dovy.list.grow"
        | "dovy_rt_append_text"
        | "dovy_rt_append_int"
        | "dovy_rt_append_text_to"
        | "dovy.list.append_text" => Some((Kind::Alloc, "list growth, which may allocate".to_string())),
        "dovy_rt_concat" | "dovy_rt_from_c" => Some((Kind::Alloc, "a new string".to_string())),
        c if c.starts_with("dovy_rt_fmt_") => Some((Kind::Alloc, "a new string".to_string())),
        _ => None,
    }
}

/// A name of the IR: `%x`, `@x`, or `%"x y"`, without its sigil.
fn ident(s: &str) -> (&str, &str) {
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        (&rest[..end], &rest[(end + 1).min(rest.len())..])
    } else {
        let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || "._$-".contains(c))).unwrap_or(s.len());
        (&s[..end], &s[end..])
    }
}

/// The value of `key: ` in a metadata node's fields.
fn field<'a>(node: &'a str, key: &str) -> Option<&'a str> {
    let at = node.find(&format!("{key}: "))? + key.len() + 2;
    let rest = &node[at..];
    if let Some(q) = rest.strip_prefix('"') {
        return Some(&q[..q.find('"')?]);
    }
    let end = rest.find([',', ')']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

/// A metadata string with LLVM's `\XX` escapes undone: a Windows path's
/// backslashes are written `\5C`.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        // LLVM 21 and later write a backslash as `\\`.
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'\\') {
            out.push(b'\\');
            i += 2;
            continue;
        }
        if b[i] == b'\\'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path as it is compared with another: on Windows without the `\\?\`
/// of verbatim paths, with `/` for `\\`, in lower case, as the system
/// takes them.
pub(crate) fn path_key(path: &str) -> String {
    if !cfg!(windows) {
        return path.to_string();
    }
    let p = path
        .strip_prefix(r"\\?\UNC\")
        .map_or_else(|| path.strip_prefix(r"\\?\").unwrap_or(path).to_string(), |p| format!(r"\\{p}"));
    p.replace('\\', "/").to_lowercase()
}

/// `!N` as a number.
fn node_id(s: &str) -> Option<u32> {
    s.strip_prefix('!')?.parse().ok()
}

/// The debug locations, subprograms and files of the module.
#[derive(Default)]
struct Debug {
    /// Location: (line, scope, inlined at).
    locs: HashMap<u32, (u32, u32, Option<u32>)>,
    /// Subprogram: (Dovy name, symbol, file).
    subs: HashMap<u32, (String, String, u32)>,
    files: HashMap<u32, String>,
    /// Profile counts at or above this are hot; `None` without a profile.
    hot_count: Option<u64>,
}

impl Debug {
    fn read(ir: &str) -> Debug {
        let mut d = Debug::default();
        let mut nodes: HashMap<u32, &str> = HashMap::new();
        // Code of a subprogram written in another file: (node, subprogram, file).
        let mut file_scopes: Vec<(u32, u32, u32)> = Vec::new();
        for line in ir.lines() {
            let Some((id, body)) = line.split_once(" = ") else { continue };
            let Some(id) = node_id(id) else { continue };
            let body = body.trim_start_matches("distinct ");
            nodes.insert(id, body);
            if body.starts_with("!DILocation(") {
                let line = field(body, "line").and_then(|l| l.parse().ok()).unwrap_or(0);
                let Some(scope) = field(body, "scope").and_then(node_id) else { continue };
                d.locs.insert(id, (line, scope, field(body, "inlinedAt").and_then(node_id)));
            } else if body.starts_with("!DISubprogram(") {
                let name = field(body, "name").unwrap_or("").to_string();
                let symbol = field(body, "linkageName").unwrap_or(&name).to_string();
                let file = field(body, "file").and_then(node_id).unwrap_or(0);
                d.subs.insert(id, (name, symbol, file));
            } else if body.starts_with("!DIFile(") {
                d.files.insert(id, unescape(field(body, "filename").unwrap_or("")));
            } else if body.starts_with("!DILexicalBlockFile(") {
                let scope = field(body, "scope").and_then(node_id);
                let file = field(body, "file").and_then(node_id);
                if let (Some(scope), Some(file)) = (scope, file) {
                    file_scopes.push((id, scope, file));
                }
            }
        }
        // Such code is its subprogram's, in that file.
        for (id, scope, file) in file_scopes {
            if let Some((name, symbol, _)) = d.subs.get(&scope).cloned() {
                d.subs.insert(id, (name, symbol, file));
            }
        }
        // The profile summary: `!{!"DetailedSummary", !N}`, whose entries
        // are `!{i32 cutoff, i64 min count, i32 count}`; the hot threshold
        // is the minimum count at LLVM's hot cutoff, 99%.
        for body in nodes.values() {
            if let Some(rest) = body.strip_prefix("!{!\"DetailedSummary\", ") {
                let Some(list) = rest.trim_end_matches('}').trim().strip_prefix('!').and_then(|n| n.parse().ok())
                else {
                    continue;
                };
                let Some(list) = nodes.get(&list) else { continue };
                for entry in list.trim_start_matches("!{").trim_end_matches('}').split(", ") {
                    let Some(entry) = node_id(entry).and_then(|e| nodes.get(&e)) else { continue };
                    let parts: Vec<&str> = entry.trim_start_matches("!{").trim_end_matches('}').split(", ").collect();
                    if parts.len() >= 2 && parts[0] == "i32 990000" {
                        d.hot_count = parts[1].strip_prefix("i64 ").and_then(|c| c.parse().ok());
                    }
                }
            }
        }
        d
    }

    /// The frames of a location, innermost first: (subprogram, line).
    fn frames(&self, mut loc: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        while let Some(&(line, scope, at)) = self.locs.get(&loc) {
            out.push((scope, line));
            match at {
                Some(a) if out.len() < 256 => loc = a,
                _ => break,
            }
        }
        out
    }
}

/// One function of the module, as blocks.
#[derive(Default)]
struct Block {
    succs: Vec<String>,
    /// (callee, first integer argument, debug location).
    calls: Vec<(String, Option<i64>, Option<u32>)>,
    /// How often it ran, by the weights of its terminator's branch.
    weight: u64,
}

/// The branch-weight node of a terminator: `!prof !N`.
fn weights(ir_nodes: &HashMap<u32, u64>, line: &str) -> u64 {
    line.split_once("!prof ")
        .and_then(|(_, r)| node_id(r.split([',', ' ']).next()?))
        .and_then(|n| ir_nodes.get(&n))
        .copied()
        .unwrap_or(0)
}

/// For each block on a cycle, its loop nest: Tarjan's strongly connected
/// components, iteratively. `None` for a block on no cycle.
fn cyclic(blocks: &[Block], index: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    let n = blocks.len();
    let succs: Vec<Vec<usize>> =
        blocks.iter().map(|b| b.succs.iter().filter_map(|s| index.get(s.as_str()).copied()).collect()).collect();
    let mut on: Vec<Option<usize>> = vec![None; n];
    let mut idx = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut next = 0usize;
    for root in 0..n {
        if idx[root] != usize::MAX {
            continue;
        }
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        idx[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        let mut in_stack = vec![false; n];
        in_stack[root] = true;
        while let Some(&mut (v, ref mut i)) = work.last_mut() {
            if *i < succs[v].len() {
                let w = succs[v][*i];
                *i += 1;
                if idx[w] == usize::MAX {
                    idx[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    in_stack[w] = true;
                    work.push((w, 0));
                } else if in_stack[w] {
                    low[v] = low[v].min(idx[w]);
                }
            } else {
                work.pop();
                if let Some(&(u, _)) = work.last() {
                    low[u] = low[u].min(low[v]);
                }
                if low[v] == idx[v] {
                    let mut members = Vec::new();
                    while let Some(w) = stack.pop() {
                        in_stack[w] = false;
                        members.push(w);
                        if w == v {
                            break;
                        }
                    }
                    let looped = members.len() > 1 || succs[v].contains(&v);
                    for m in members {
                        on[m] = looped.then_some(v);
                    }
                }
            }
        }
    }
    on
}

/// Every check, count and allocation left in a loop of the optimized
/// module `ir`. `program_file` says whether a file is the program's own.
/// With a sample profile, `seen` are the lines where the time went, by their
/// function's symbol: weights would not tell, since those the code came
/// with stay.
pub(crate) fn find(
    ir: &str,
    program_file: &dyn Fn(&str) -> bool,
    seen: Option<&std::collections::BTreeSet<(String, u32)>>,
) -> Vec<Residue> {
    let debug = Debug::read(ir);
    // Branch-weight nodes: `!N = !{!"branch_weights", i32 a, i32 b}`.
    let mut prof: HashMap<u32, u64> = HashMap::new();
    for line in ir.lines() {
        let Some((id, body)) = line.split_once(" = !{!\"branch_weights\"") else { continue };
        let Some(id) = node_id(id) else { continue };
        // The weights of a branch add up to how often its block ran.
        let total = body
            .split(", ")
            .filter_map(|p| p.trim_end_matches('}').split_whitespace().nth(1)?.parse::<u64>().ok())
            .sum();
        prof.insert(id, total);
    }
    let mut out: Vec<Residue> = Vec::new();
    let mut lines = ir.lines();
    while let Some(line) = lines.next() {
        if !line.starts_with("define ") || !line.trim_end().ends_with('{') {
            continue;
        }
        let mut names: Vec<String> = vec![String::new()];
        let mut blocks: Vec<Block> = vec![Block::default()];
        for l in lines.by_ref() {
            if l.starts_with('}') {
                break;
            }
            if !l.starts_with(' ') && !l.is_empty() {
                if let Some((label, _)) = l.split_once(':') {
                    let label = label.trim_matches('"').to_string();
                    if blocks.len() == 1
                        && blocks[0].calls.is_empty()
                        && blocks[0].succs.is_empty()
                        && names[0].is_empty()
                    {
                        // A named first block.
                        names[0] = label;
                    } else {
                        names.push(label);
                        blocks.push(Block::default());
                    }
                }
                continue;
            }
            let b = blocks.last_mut().expect("a block");
            let mut rest = l;
            while let Some(at) = rest.find("label %") {
                let (name, after) = ident(&rest[at + 7..]);
                b.succs.push(name.to_string());
                rest = after;
            }
            if l.trim_start().starts_with("br ") || l.trim_start().starts_with("switch ") {
                b.weight = b.weight.max(weights(&prof, l));
            }
            if let Some(at) = l.find("call ").or_else(|| l.find("invoke ")) {
                let tail = &l[at..];
                // The callee: the first global name followed by its arguments.
                let mut callee = None;
                let mut scan = tail;
                while let Some(p) = scan.find('@') {
                    let (name, after) = ident(&scan[p + 1..]);
                    if after.starts_with('(') {
                        callee = Some((name.to_string(), after));
                        break;
                    }
                    scan = after;
                }
                let Some((callee, args)) = callee else { continue };
                let first = args[1..]
                    .split([',', ')'])
                    .next()
                    .and_then(|a| a.split_whitespace().last())
                    .and_then(|v| v.parse::<i64>().ok());
                let loc = l.rsplit_once("!dbg ").and_then(|(_, r)| node_id(r.split([',', ' ']).next()?));
                b.calls.push((callee, first, loc));
            }
        }
        let index: HashMap<&str, usize> =
            names.iter().enumerate().filter(|(_, n)| !n.is_empty()).map(|(i, n)| (n.as_str(), i)).collect();
        let on = cyclic(&blocks, &index);
        if on.iter().all(Option::is_none) {
            continue;
        }
        // Predecessors on a cycle, for a check's failure block.
        let mut pred_on: Vec<Option<usize>> = vec![None; blocks.len()];
        for (i, b) in blocks.iter().enumerate() {
            for s in &b.succs {
                if let (Some(&j), Some(nest)) = (index.get(s.as_str()), on[i]) {
                    pred_on[j] = Some(nest);
                }
            }
        }
        // How often a loop nest ran: the most any of its blocks did.
        let mut nest_weight: HashMap<usize, u64> = HashMap::new();
        for (b, nest) in blocks.iter().zip(&on) {
            if let Some(nest) = nest {
                let w = nest_weight.entry(*nest).or_default();
                *w = (*w).max(b.weight);
            }
        }
        for (i, b) in blocks.iter().enumerate() {
            for (callee, first, loc) in &b.calls {
                let Some((kind, what)) = classify(callee, *first) else { continue };
                let nest = if kind == Kind::Check { on[i].or(pred_on[i]) } else { on[i] };
                let Some(nest) = nest else { continue };
                let Some(loc) = loc else { continue };
                let frames = debug.frames(*loc);
                let mut via = None;
                let mut chain = Vec::new();
                let mut place: Option<(String, u32, String)> = None;
                for &(scope, line) in &frames {
                    let Some((name, symbol, file)) = debug.subs.get(&scope) else { continue };
                    let file = debug.files.get(file).map(String::as_str).unwrap_or("");
                    if program_file(file) {
                        chain.push(symbol.clone());
                        if place.is_none() {
                            place = Some((file.to_string(), line, symbol.clone()));
                        }
                    } else if place.is_none() && via.is_none() && file != "<generated>" {
                        via = Some(name.clone());
                    }
                }
                let Some((file, line, function)) = place else { continue };
                let hot_in_profile = match seen {
                    Some(seen) => frames.first().is_some_and(|(scope, line)| {
                        debug.subs.get(scope).is_some_and(|(_, symbol, _)| seen.contains(&(symbol.clone(), *line)))
                    }),
                    None => debug.hot_count.is_some_and(|h| h > 0 && nest_weight.get(&nest).copied().unwrap_or(0) >= h),
                };
                out.push(Residue { kind, what, file, line, function, via, chain, hot_in_profile });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_paths_are_unescaped() {
        assert_eq!(unescape(r"C:\5Cx\5Cmain.dovy"), r"C:\x\main.dovy");
        assert_eq!(unescape(r"a\22b\"), "a\"b\\");
        assert_eq!(unescape("plain/path"), "plain/path");
        assert_eq!(unescape(r"C:\\Users\\a.dovy"), r"C:\Users\a.dovy");
    }

    const IR: &str = r#"define void @"f"(ptr %p) !dbg !4 {
entry:
  br label %loop
loop:                                    ; preds = %entry, %next
  %c = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 1, i64 2), !dbg !8
  br i1 %o, label %trap, label %next, !prof !9
trap:                                    ; preds = %loop
  %t = call ptr @dovy_rt_trap_value(i32 1, ptr nonnull @.d1, i64 0, ptr null, i32 7), !dbg !10
  ret void
next:                                    ; preds = %loop
  call void @dovy_rt_retain(ptr %p), !dbg !8
  br i1 %d, label %loop, label %exit
exit:
  call void @dovy_rt_release(ptr %p), !dbg !8
  ret void
}
!1 = !DIFile(filename: "/p/a.dovy", directory: "")
!4 = distinct !DISubprogram(name: "f", linkageName: "f", scope: !1, file: !1, line: 1, type: !6, unit: !0)
!5 = !DIFile(filename: "<prelude>", directory: "")
!7 = distinct !DISubprogram(name: "List.get<Int>", linkageName: "g", scope: !5, file: !5, line: 9, type: !6, unit: !0)
!8 = !DILocation(line: 3, column: 2, scope: !4)
!9 = !{!"branch_weights", i32 1, i32 2000}
!10 = !DILocation(line: 9, column: 1, scope: !7, inlinedAt: !11)
!11 = distinct !DILocation(line: 4, column: 5, scope: !4)
"#;

    #[test]
    fn finds_what_is_left_in_loops() {
        let r = find(IR, &|f| f.ends_with(".dovy"), None);
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!((r[0].kind, r[0].what.as_str(), r[0].line), (Kind::Check, "overflow check", 4));
        assert_eq!(r[0].via.as_deref(), Some("List.get<Int>"));
        assert_eq!((r[1].kind, r[1].what.as_str(), r[1].line), (Kind::Count, "retain", 3));
        assert!(r.iter().all(|x| x.function == "f" && !x.hot_in_profile));
    }

    #[test]
    fn the_profile_says_which_loops_are_hot() {
        let summary = "!20 = !{!\"DetailedSummary\", !21}\n!21 = !{!22, !23}\n!22 = !{i32 10000, i64 900, i32 1}\n!23 = !{i32 990000, i64 500, i32 3}\n";
        let hot = IR.replace("i32 1, i32 2000}", "i32 1, i32 600}") + summary;
        assert!(find(&hot, &|f| f.ends_with(".dovy"), None).iter().all(|r| r.hot_in_profile));
        let cold = IR.replace("i32 1, i32 2000}", "i32 1, i32 400}") + summary;
        assert!(find(&cold, &|f| f.ends_with(".dovy"), None).iter().all(|r| !r.hot_in_profile));
    }

    #[test]
    fn a_loop_on_itself_is_a_cycle() {
        let ir = "define void @\"f\"() {\nentry:\n  br label %l\nl:\n  call void @dovy_rt_alloc(ptr null, ptr null), !dbg !8\n  br i1 %c, label %l, label %e\ne:\n  ret void\n}\n!1 = !DIFile(filename: \"a.dovy\", directory: \"\")\n!4 = distinct !DISubprogram(name: \"f\", linkageName: \"f\", file: !1, line: 1)\n!8 = !DILocation(line: 2, column: 1, scope: !4)\n";
        let r = find(ir, &|f| f.ends_with(".dovy"), None);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, Kind::Alloc);
    }
}
