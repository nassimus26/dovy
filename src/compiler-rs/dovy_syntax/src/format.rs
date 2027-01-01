// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The formatter (chapter 18.3): one style, no options.
//!
//! It works on the lossless tree. Line breaks are the author's: the
//! formatter keeps every one (at most one blank line in a row), and adds
//! breaks only inside `()` and `[]`, where they never change meaning,
//! to bring a line under 100 columns. It sets indentation (four spaces
//! per open bracket line, one more for a continued line), normalizes the
//! spaces inside a line, puts a trailing comma after the last element of
//! a list whose closing bracket is on its own line and removes one from a
//! list on one line, and sorts each group of imports.
//!
//! The result is checked before it is returned: it must parse without
//! errors to the same tokens, apart from trailing commas and the order of
//! imports. A formatter bug is therefore an error, never a changed program.

use crate::SyntaxKind::{self, *};
use crate::{NodeOrToken, Parse, SyntaxNode};

/// The column limit.
pub const WIDTH: usize = 100;
const INDENT: &str = "    ";

/// Format a source file.
pub fn format(text: &str) -> Result<String, String> {
    format_with(text, crate::parse)
}

/// Format a snippet that mixes declarations and statements, as the REPL
/// and documentation examples do.
pub fn format_snippet(text: &str) -> Result<String, String> {
    format_with(text, crate::parse_snippet)
}

fn format_with(text: &str, parse: fn(&str) -> Parse) -> Result<String, String> {
    let first = parse(text);
    if let Some(e) = first.errors().first() {
        let line = text[..usize::from(e.range.start()).min(text.len())].matches('\n').count() + 1;
        return Err(format!("line {line}: {}; a file with syntax errors is not formatted", e.message));
    }
    let sorted = sort_imports(text, &first.syntax());
    let tree = parse(&sorted);
    let mut items = items(&tree.syntax());
    layout(&mut items);
    // Break the longest lines, outermost bracket first, until they fit or
    // nothing more can be broken.
    for _ in 0..1000 {
        for it in items.iter_mut() {
            it.pad = 0;
        }
        render(&mut items);
        align_arms(&mut items);
        let (out, long) = render(&mut items);
        let Some(line) = long else {
            return verify(&sorted, out, parse);
        };
        if !break_line(&mut items, line) {
            let (out, _) = render(&mut items);
            return verify(&sorted, out, parse);
        }
    }
    let (out, _) = render(&mut items);
    verify(&sorted, out, parse)
}

/// The output must mean what the input meant.
fn verify(input: &str, out: String, parse: fn(&str) -> Parse) -> Result<String, String> {
    let again = parse(&out);
    if let Some(e) = again.errors().first() {
        return Err(format!("internal formatter error: the result does not parse ({}); please report it", e.message));
    }
    if significant(&parse(input).syntax()) != significant(&again.syntax()) {
        return Err("internal formatter error: the result has different tokens; please report it".into());
    }
    Ok(out)
}

/// The significant tokens, without trailing commas.
fn significant(root: &SyntaxNode) -> Vec<(SyntaxKind, String)> {
    let toks: Vec<(SyntaxKind, String)> = root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| !t.kind().is_trivia())
        .map(|t| (t.kind(), t.text().to_string()))
        .collect();
    let mut out = Vec::with_capacity(toks.len());
    for (i, t) in toks.iter().enumerate() {
        let next = toks.get(i + 1).map(|t| t.0);
        if t.0 == COMMA && matches!(next, Some(R_PAREN | R_BRACK | R_BRACE)) {
            continue;
        }
        out.push(t.clone());
    }
    out
}

// --------------------------------------------------------------- imports

/// Each run of imports, a group separated from the next by a blank line,
/// sorted by path. A run with a comment in it stays as written.
fn sort_imports(text: &str, root: &SyntaxNode) -> String {
    let mut groups: Vec<Vec<SyntaxNode>> = Vec::new();
    let mut current: Vec<SyntaxNode> = Vec::new();
    let mut blank = false;
    let mut broken = false;
    let flush = |current: &mut Vec<SyntaxNode>, groups: &mut Vec<Vec<SyntaxNode>>, broken: bool| {
        if current.len() > 1 && !broken {
            groups.push(std::mem::take(current));
        }
        current.clear();
    };
    for e in root.children_with_tokens() {
        match e {
            NodeOrToken::Node(n) if n.kind() == IMPORT && n.descendants_with_tokens().all(|t| t.kind() != COMMENT) => {
                if blank {
                    flush(&mut current, &mut groups, broken);
                    broken = false;
                }
                current.push(n);
                blank = false;
            }
            NodeOrToken::Token(t) if t.kind() == WHITESPACE => {}
            NodeOrToken::Token(t) if t.kind() == NEWLINE => {
                if !current.is_empty() && t.text().matches('\n').count() > 1 {
                    blank = true;
                }
            }
            NodeOrToken::Token(t) if t.kind() == COMMENT && !current.is_empty() => {
                broken = true;
            }
            _ => {
                flush(&mut current, &mut groups, broken);
                broken = false;
                blank = false;
            }
        }
    }
    flush(&mut current, &mut groups, broken);
    // Blank lines arrive as one NEWLINE token per line break.
    let mut out = text.to_string();
    for g in groups.iter().rev() {
        let start = usize::from(g[0].text_range().start());
        let end = usize::from(g[g.len() - 1].text_range().end());
        let region = &text[start..end];
        if region.lines().filter(|l| l.trim().is_empty()).count() > 0 {
            continue;
        }
        let mut lines: Vec<String> = g.iter().map(|n| n.text().to_string().trim().to_string()).collect();
        lines.sort_by_key(|l| (l.trim_start_matches("pub ").to_string(), l.clone()));
        lines.dedup();
        out.replace_range(start..end, &lines.join("\n"));
    }
    out
}

// --------------------------------------------------------------- items

/// A token as the formatter places it.
#[derive(Debug, Clone)]
struct Item {
    kind: SyntaxKind,
    text: String,
    /// The kind of the node holding the token, and of the one above it.
    parent: SyntaxKind,
    grand: SyntaxKind,
    /// Line breaks before it: 0 on the same line, 1, or 2 for a blank line.
    breaks: usize,
    /// Some space separated it from the previous item in the input.
    spaced: bool,
    /// The spaces before it on its line in the input.
    gap: usize,
    /// For a bracket, the index of its partner.
    partner: Option<usize>,
    /// A bracket list broken by the formatter: one element per line.
    broken: bool,
    /// The match arm holding it, by the arm's offset; for the `->` of an
    /// arm, the offset of its arm list.
    arm: Option<u32>,
    list: Option<u32>,
    /// Extra spaces before it, which align the `->` of match arms.
    pad: usize,
    /// Where `render` put it: its line, and its column.
    line: usize,
    col: usize,
}

fn items(root: &SyntaxNode) -> Vec<Item> {
    let mut out = Vec::new();
    let mut breaks = 0;
    let mut spaced = 0usize;
    walk(root, &mut out, &mut breaks, &mut spaced, None);
    // Match brackets.
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..out.len() {
        match out[i].kind {
            L_PAREN | L_BRACK | L_BRACE | QUESTION_BRACK => stack.push(i),
            R_PAREN | R_BRACK | R_BRACE => {
                if let Some(o) = stack.pop() {
                    out[o].partner = Some(i);
                    out[i].partner = Some(o);
                }
            }
            _ => {}
        }
    }
    out
}

fn walk(node: &SyntaxNode, out: &mut Vec<Item>, breaks: &mut usize, spaced: &mut usize, arm: Option<u32>) {
    let arm = if node.kind() == MATCH_ARM { Some(u32::from(node.text_range().start())) } else { arm };
    let before = out.len();
    walk_children(node, out, breaks, spaced, arm);
    if node.kind() == MATCH_ARM {
        for it in &mut out[before..] {
            it.arm = it.arm.or(arm);
        }
    }
}

fn walk_children(node: &SyntaxNode, out: &mut Vec<Item>, breaks: &mut usize, spaced: &mut usize, arm: Option<u32>) {
    for e in node.children_with_tokens() {
        match e {
            NodeOrToken::Node(n) if n.kind() == STRING_LIT || n.kind() == QUOTE_EXPR => {
                // A string is kept exactly, interpolations included, and so
                // is a quote, a template of code (13.9).
                push(out, STRING_LIT, n.text().to_string(), &n, breaks, spaced);
            }
            NodeOrToken::Node(n) => walk(&n, out, breaks, spaced, arm),
            NodeOrToken::Token(t) => match t.kind() {
                WHITESPACE => *spaced = t.text().chars().map(|c| if c == '\t' { 4 } else { 1 }).sum(),
                NEWLINE => {
                    *breaks += t.text().matches('\n').count();
                    *spaced = 1;
                }
                k => {
                    let parent = t.parent().expect("tokens have parents");
                    let text = if is_comment(k) { t.text().trim_end().to_string() } else { t.text().to_string() };
                    push_token(out, k, text, &parent, breaks, spaced);
                }
            },
        }
    }
}

fn push(
    out: &mut Vec<Item>,
    kind: SyntaxKind,
    text: String,
    node: &SyntaxNode,
    breaks: &mut usize,
    spaced: &mut usize,
) {
    let parent = node.parent().map_or(SOURCE_FILE, |p| p.kind());
    let grand = node.parent().and_then(|p| p.parent()).map_or(SOURCE_FILE, |p| p.kind());
    out.push(Item {
        kind,
        text,
        parent,
        grand,
        breaks: *breaks,
        spaced: *spaced > 0,
        gap: *spaced,
        partner: None,
        broken: false,
        arm: None,
        list: None,
        pad: 0,
        line: 0,
        col: 0,
    });
    *breaks = 0;
    *spaced = 0;
}

fn push_token(
    out: &mut Vec<Item>,
    kind: SyntaxKind,
    text: String,
    parent: &SyntaxNode,
    breaks: &mut usize,
    spaced: &mut usize,
) {
    let grand = parent.parent().map_or(SOURCE_FILE, |p| p.kind());
    let list = (kind == ARROW && parent.kind() == MATCH_ARM)
        .then(|| parent.parent().map(|l| u32::from(l.text_range().start())))
        .flatten();
    out.push(Item {
        kind,
        text,
        parent: parent.kind(),
        grand,
        breaks: *breaks,
        spaced: *spaced > 0,
        gap: *spaced,
        partner: None,
        broken: false,
        arm: None,
        list,
        pad: 0,
        line: 0,
        col: 0,
    });
    *breaks = 0;
    *spaced = 0;
}

// --------------------------------------------------------------- layout

/// Blank lines: none at the start, at most one in a row, none just inside
/// braces.
fn layout(items: &mut [Item]) {
    // A list with an element on a line of its own has every element on a
    // line of its own.
    for i in 0..items.len() {
        let Some(close) = items[i].partner else { continue };
        if !matches!(items[i].kind, L_PAREN | L_BRACK) || close < i || !comma_list(items[close].parent) {
            continue;
        }
        let mut depth = 0usize;
        let mut split = false;
        for k in i + 1..close {
            let starts = k == i + 1 || items[k - 1].kind == COMMA && depth == 0;
            if starts && items[k].breaks > 0 && !is_comment(items[k].kind) {
                split = true;
            }
            match nesting(&items[k]) {
                1 => depth += 1,
                -1 => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if split {
            break_list(items, i, close);
        }
    }
    for i in 0..items.len() {
        let b = items[i].breaks.min(2);
        items[i].breaks = if i == 0 {
            0
        } else if items[i - 1].kind == L_BRACE || items[i].kind == R_BRACE {
            b.min(1)
        } else {
            b
        };
    }
}

fn is_opener(k: SyntaxKind) -> bool {
    matches!(k, L_PAREN | L_BRACK | L_BRACE | QUESTION_BRACK)
}

fn is_closer(k: SyntaxKind) -> bool {
    matches!(k, R_PAREN | R_BRACK | R_BRACE)
}

fn is_comment(k: SyntaxKind) -> bool {
    matches!(k, COMMENT | DOC_COMMENT)
}

fn binary_op(k: SyntaxKind) -> bool {
    matches!(
        k,
        PLUS | MINUS
            | STAR
            | STAR2
            | SLASH
            | PERCENT
            | AMP
            | PIPE
            | CARET
            | LT
            | GT
            | LTEQ
            | GTEQ
            | SHL
            | SHR
            | EQ2
            | EQ3
            | NEQ
            | NEQ2
            | QUESTION2
            | AT
    )
}

fn assign_op(k: SyntaxKind) -> bool {
    matches!(
        k,
        EQ | PLUS_EQ
            | MINUS_EQ
            | STAR_EQ
            | STAR2_EQ
            | SLASH_EQ
            | PERCENT_EQ
            | AT_EQ
            | AMP_EQ
            | PIPE_EQ
            | CARET_EQ
            | SHL_EQ
            | SHR_EQ
            | QUESTION2_EQ
    )
}

fn is_type_angle(it: &Item) -> bool {
    matches!(it.kind, LT | GT) && matches!(it.parent, TYPE_ARGS | TYPE_PARAMS)
}

fn word(k: SyntaxKind) -> bool {
    matches!(k, IDENT | INT_NUMBER | FLOAT_NUMBER | DURATION | CHAR | RAW_STRING | STRING_LIT)
        || k.is_keyword()
        || k.is_contextual_keyword()
}

/// Pairs the parser glues into one operator when nothing separates them
/// (`>` `>` is `>>`, `?` `.` is `?.`): never joined or split.
fn glues(a: SyntaxKind, b: SyntaxKind) -> bool {
    matches!(
        (a, b),
        (GT, GT | EQ | GTEQ | SHR | SHR_EQ)
            | (QUESTION, DOT | L_BRACK | QUESTION | QUESTION2 | EQ | QUESTION2_EQ | QUESTION_DOT | QUESTION_BRACK)
    )
}

/// Punctuation the lexer could read as one token if written together.
fn punct(k: SyntaxKind) -> bool {
    !word(k) && !is_opener(k) && !is_closer(k) && !matches!(k, COMMA | COLON) && !is_comment(k)
}

/// Whether one space separates `p` and `t` on a line.
fn space(p: &Item, t: &Item) -> bool {
    if glues(p.kind, t.kind) {
        return t.spaced;
    }
    let want = rule(p, t).unwrap_or(t.spaced);
    if !want && t.spaced && punct(p.kind) && punct(t.kind) {
        // `- -x` must not become `--x`.
        return true;
    }
    want
}

/// The style's rule for `p` followed by `t`; `None` keeps what the author
/// wrote.
fn rule(p: &Item, t: &Item) -> Option<bool> {
    if is_comment(t.kind) {
        return Some(true);
    }
    match (p.kind, t.kind) {
        (L_BRACE, R_BRACE) => return Some(false),
        (L_BRACE, _) if p.parent == IMPORT_NAMES => return Some(false),
        (_, R_BRACE) if t.parent == IMPORT_NAMES => return Some(false),
        (L_BRACE, _) => return Some(true),
        (_, R_BRACE) => return Some(true),
        (L_PAREN | L_BRACK | QUESTION_BRACK, _) => return Some(false),
        (_, R_PAREN | R_BRACK) => return Some(false),
        (_, COMMA) => return Some(false),
        (COMMA, _) => return Some(true),
        (_, DOT | QUESTION_DOT | QUESTION_BRACK | DOT2 | DOT2_LT) => return Some(false),
        (DOT | QUESTION_DOT | DOT2 | DOT2_LT, _) => return Some(false),
        (AT, _) if p.parent != BIN_EXPR => return Some(false),
        // `class Car(...) : Drivable`, as Kotlin writes a parent list.
        (_, COLON) => return Some(t.parent == PARENTS),
        (COLON, _) => return Some(true),
        (_, QUESTION) => return Some(false),
        _ => {}
    }
    if is_type_angle(t) {
        return Some(false);
    }
    if is_type_angle(p) {
        return if p.kind == LT || t.kind == L_PAREN { Some(false) } else { None };
    }
    if p.parent == PREFIX_EXPR && matches!(p.kind, MINUS | PLUS | TILDE | AMP) {
        return Some(false);
    }
    let op = |i: &Item| {
        (binary_op(i.kind) && matches!(i.parent, BIN_EXPR | OR_PAT))
            || assign_op(i.kind)
            || matches!(i.kind, ARROW | AND_KW | OR_KW)
    };
    if op(p) || op(t) {
        return Some(true);
    }
    if t.kind == L_PAREN {
        // `@Convention(C) (A) -> R`: the annotation, then the type.
        if t.parent == FUN_TYPE && matches!(p.kind, IDENT | R_PAREN) {
            return Some(true);
        }
        if matches!(p.kind, IDENT | R_PAREN | R_BRACK | QUESTION) || is_type_angle(p) {
            return Some(false);
        }
        return None;
    }
    if t.kind == L_BRACK && t.parent == INDEX_EXPR {
        return Some(false);
    }
    if t.kind == L_BRACE {
        return Some(true);
    }
    // `@Range(0..9) Int`, the annotation of a type argument.
    if word(t.kind) && (word(p.kind) || (p.kind == R_PAREN && p.grand == ANNOTATION)) {
        return Some(true);
    }
    None
}

/// A line that goes on from the previous one gets one more level.
fn continues(prev: &Item, t: &Item, in_list: bool) -> bool {
    if is_closer(t.kind) || t.kind == ELSE_KW || is_comment(t.kind) {
        return false;
    }
    if in_list {
        return !matches!(prev.kind, COMMA | L_PAREN | L_BRACK | QUESTION_BRACK) && !is_comment(prev.kind);
    }
    t.kind.continues_previous_line() && t.kind != R_BRACE
        || matches!(t.kind, WHERE_KW | REQUIRES_KW | ENSURES_KW)
        || assign_op(prev.kind)
        || (binary_op(prev.kind) && prev.parent == BIN_EXPR)
        || matches!(prev.kind, DOT | QUESTION_DOT | AND_KW | OR_KW)
}

/// Whether the list a closer ends takes a trailing comma.
fn comma_list(parent: SyntaxKind) -> bool {
    matches!(parent, ARG_LIST | PARAM_LIST | LIST_EXPR | MAP_EXPR | HEADER | TYPE_PARAMS | IMPORT_NAMES)
}

/// Write the items out; also the first line over the limit, by the index
/// of its first item.
fn render(items: &mut Vec<Item>) -> (String, Option<usize>) {
    fix_commas(items);
    let mut out = String::new();
    // Per open bracket: the indent of the line it was opened on.
    let mut stack: Vec<(SyntaxKind, usize)> = Vec::new();
    let mut line_indent = 0usize;
    let mut line_start_item = 0usize;
    let mut line_start_byte = 0usize;
    let mut long: Option<usize> = None;
    let mut prev_sig: Option<usize> = None;
    // The width of the line's code, without a comment at its end.
    let mut code_end = 0usize;
    // The previous line's base indent, extra indent, and whether it began
    // with `.`.
    let mut last: Option<(usize, usize, bool)> = None;
    for i in 0..items.len() {
        let t = &items[i];
        if i > 0 && t.breaks > 0 {
            // End the line, checking its width.
            if long.is_none() && code_end > WIDTH {
                long = Some(line_start_item);
            }
            for _ in 0..t.breaks {
                out.push('\n');
            }
            let base =
                if is_closer(t.kind) { stack.last().map_or(0, |s| s.1) } else { stack.last().map_or(0, |s| s.1 + 1) };
            let in_list = matches!(stack.last(), Some((L_PAREN | L_BRACK | QUESTION_BRACK, _)));
            let goes_on = prev_sig.is_some_and(|p| continues(&items[p], t, in_list));
            let dot = matches!(t.kind, DOT | QUESTION_DOT);
            // A chain under a continued line indents once more than its
            // start; the links of one chain line up.
            let extra = match last {
                Some((b, e, d)) if goes_on && dot && b == base && e > 0 => {
                    if d {
                        e
                    } else {
                        e + 1
                    }
                }
                _ => goes_on as usize,
            };
            last = Some((base, extra, dot));
            line_indent = base + extra;
            line_start_byte = out.len();
            line_start_item = i;
            for _ in 0..line_indent {
                out.push_str(INDENT);
            }
        } else if i > 0 {
            let p = &items[i - 1];
            if is_comment(t.kind) {
                // A comment after code keeps the author's spacing, which
                // often lines comments up.
                for _ in 0..t.gap.max(1) {
                    out.push(' ');
                }
            } else if space(p, t) {
                out.push(' ');
            }
            for _ in 0..t.pad {
                out.push(' ');
            }
        }
        let col = width(&out[line_start_byte..]);
        let line = out.matches('\n').count();
        let t = &mut items[i];
        t.col = col;
        t.line = line;
        let t = &items[i];
        out.push_str(&t.text);
        if t.breaks > 0 {
            code_end = 0;
        }
        if !is_comment(t.kind) {
            code_end = width(&out[line_start_byte..]);
        }
        if let Some(nl) = t.text.rfind('\n') {
            // A multi-line string or comment: the width counts from its end.
            line_start_byte = out.len() - (t.text.len() - nl - 1);
        }
        if is_opener(t.kind) {
            stack.push((t.kind, line_indent));
        } else if is_closer(t.kind) {
            stack.pop();
        }
        if !is_comment(t.kind) {
            prev_sig = Some(i);
        }
    }
    if long.is_none() && code_end > WIDTH {
        long = Some(line_start_item);
    }
    // One line break at the end.
    let mut text = out;
    if !text.is_empty() {
        text.push('\n');
    }
    (text, long)
}

fn width(line: &str) -> usize {
    line.split('\n').next().unwrap_or("").chars().count()
}

/// A trailing comma after the last element of a list whose closing bracket
/// is on its own line; none on a list written on one line.
fn fix_commas(items: &mut Vec<Item>) {
    let mut i = 0;
    while i < items.len() {
        let t = &items[i];
        if matches!(t.kind, R_PAREN | R_BRACK | R_BRACE) && comma_list(t.parent) {
            let Some(open) = t.partner else {
                i += 1;
                continue;
            };
            // The last significant item before the closer.
            let mut last = i - 1;
            while last > open && is_comment(items[last].kind) {
                last -= 1;
            }
            if last == open {
                i += 1;
                continue;
            }
            let own_line = t.breaks > 0;
            if own_line && items[last].kind != COMMA {
                let comma = Item {
                    kind: COMMA,
                    text: ",".into(),
                    parent: t.parent,
                    grand: t.grand,
                    breaks: 0,
                    spaced: false,
                    gap: 0,
                    partner: None,
                    broken: false,
                    arm: None,
                    list: None,
                    pad: 0,
                    line: 0,
                    col: 0,
                };
                items.insert(last + 1, comma);
                shift_partners(items, last + 1, 1);
                i += 2;
                continue;
            }
            if !own_line && items[last].kind == COMMA && (last + 1..i).all(|k| !is_comment(items[k].kind)) {
                // Keep the comma of a one-element tuple-like list `(x,)`.
                let elements = (open + 1..last).filter(|k| items[*k].kind == COMMA).count();
                if elements > 0 || t.parent != HEADER {
                    let breaks = items[last].breaks;
                    items.remove(last);
                    if let Some(next) = items.get_mut(last) {
                        next.breaks = next.breaks.max(breaks);
                    }
                    shift_partners(items, last, -1);
                    i -= 1;
                }
            }
        }
        i += 1;
    }
}

fn shift_partners(items: &mut [Item], at: usize, by: isize) {
    for it in items.iter_mut() {
        if let Some(p) = it.partner.as_mut()
            && *p >= at
        {
            *p = (*p as isize + by) as usize;
        }
    }
}

/// Align the `->` of consecutive one-line match arms, as the examples of
/// the specification do. A blank line, or an arm whose pattern spans lines,
/// ends a group.
fn align_arms(items: &mut [Item]) {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut open: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for a in 0..items.len() {
        let Some(list) = items[a].list else { continue };
        let arm = items[a].arm;
        let mut f = a;
        while f > 0 && items[f - 1].arm == arm {
            f -= 1;
        }
        let one_line = (f + 1..=a).all(|k| items[k].breaks == 0) && (f == 0 || items[f].breaks > 0);
        let joins = one_line && items[f].breaks == 1;
        match open.get(&list) {
            Some(g) if joins => groups[*g].push(a),
            _ if one_line => {
                groups.push(vec![a]);
                open.insert(list, groups.len() - 1);
            }
            _ => {
                open.remove(&list);
            }
        }
    }
    for g in groups.into_iter().filter(|g| g.len() > 1) {
        let target = g.iter().map(|a| items[*a].col).max().unwrap_or(0);
        for a in g {
            items[a].pad = target - items[a].col;
        }
    }
}

/// Shorten the line starting at item `start`: after its `=` when the rest
/// then fits, else by breaking its longest `()` or `[]` list (one element
/// per line), else after its `=` anyway. False when nothing can be broken.
fn break_line(items: &mut [Item], start: usize) -> bool {
    let mut end = start + 1;
    while end < items.len() && items[end].breaks == 0 {
        end += 1;
    }
    let mut last = end - 1;
    while last > start && is_comment(items[last].kind) {
        last -= 1;
    }
    let line_end = items[last].col + items[last].text.chars().count();
    let indent = items[start].col;
    let eq = (start..end).find(|k| {
        items[*k].kind == EQ
            && matches!(items[*k].parent, FUN_BODY | LOCAL_DECL | CONST_DECL | LET_DECL | PROPERTY | BODY_FIELD)
            && *k + 1 < end
            && !is_comment(items[*k + 1].kind)
    });
    if let Some(k) = eq {
        let rest = line_end - items[k + 1].col;
        if indent + INDENT.len() + rest <= WIDTH {
            items[k + 1].breaks = 1;
            return true;
        }
    }
    let best = (start..end)
        .filter(|i| matches!(items[*i].kind, L_PAREN | L_BRACK) && !items[*i].broken)
        .filter_map(|i| {
            let close = items[i].partner?;
            if close == i + 1 {
                return None;
            }
            let span = if close < end { items[close].col - items[i].col } else { line_end - items[i].col };
            // A list shorter than the excess would not make the line fit.
            (span >= line_end.saturating_sub(WIDTH)).then_some((span, std::cmp::Reverse(i), close))
        })
        .max();
    if let Some((_, std::cmp::Reverse(i), close)) = best {
        break_list(items, i, close);
        return true;
    }
    if let Some(k) = eq {
        items[k + 1].breaks = 1;
        return true;
    }
    false
}

/// Whether an item opens (1) or closes (-1) a nested list: brackets, and
/// the angle brackets of type arguments and parameters, so the commas of
/// `Map<String, Int>` are not those of the list around it.
fn nesting(item: &Item) -> i32 {
    match item.kind {
        L_PAREN | L_BRACK | L_BRACE | QUESTION_BRACK => 1,
        R_PAREN | R_BRACK | R_BRACE => -1,
        LT if matches!(item.parent, TYPE_ARGS | TYPE_PARAMS) => 1,
        GT if matches!(item.parent, TYPE_ARGS | TYPE_PARAMS) => -1,
        _ => 0,
    }
}

fn break_list(items: &mut [Item], i: usize, close: usize) {
    items[i].broken = true;
    items[i + 1].breaks = items[i + 1].breaks.max(1);
    items[close].breaks = items[close].breaks.max(1);
    let mut depth = 0usize;
    for k in i + 1..close {
        match nesting(&items[k]) {
            1 => depth += 1,
            -1 => depth = depth.saturating_sub(1),
            _ if items[k].kind == COMMA && depth == 0 && k + 1 < close => {
                // A comment after the comma stays on its line.
                let next = if is_comment(items[k + 1].kind) && items[k + 1].breaks == 0 { k + 2 } else { k + 1 };
                if next < close {
                    items[next].breaks = items[next].breaks.max(1);
                }
            }
            _ => {}
        }
    }
}
