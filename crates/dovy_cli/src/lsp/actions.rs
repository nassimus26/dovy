// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lints the editor shows as you type (chapter 18.4), and the code
//! actions that fix a problem or reshape code (chapter 18.5).

use dovy_hir::{AdtKind, ExprKind, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxNode, TextRange, TextSize};

use super::analysis::{Analysis, Target, short};

/// A problem shown in the editor: an error or warning of the checker, or
/// a lint.
#[derive(Debug, Clone)]
pub struct Problem {
    pub file: usize,
    pub range: TextRange,
    pub message: String,
    pub help: Option<String>,
    /// 1 error, 2 warning, 3 information, as the protocol numbers them.
    pub severity: u32,
    /// The lint's name, which `@Suppress("name")` silences.
    pub code: Option<&'static str>,
    /// Code that does nothing, which editors fade.
    pub unnecessary: bool,
}

/// An edit of one file: the range replaced, and the new text.
pub type Edit = (usize, TextRange, String);

pub struct Action {
    pub title: String,
    /// `quickfix`, `refactor.extract`, `refactor.inline`, `refactor.rewrite`.
    pub kind: &'static str,
    /// The problem it fixes.
    pub problem: Option<usize>,
    pub edits: Vec<Edit>,
    pub preferred: bool,
}

/// Every problem of the program's files: the checker's, then the lints.
pub fn problems(a: &Analysis) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    let checker = a.diags.iter().map(|d| (d, 1)).chain(a.hir.warnings.iter().map(|d| (d, 2)));
    for (d, severity) in checker {
        if a.files.get(d.file).is_some_and(|f| f.user) {
            let unnecessary =
                d.message.ends_with("is imported but never used") || d.message.starts_with("nothing from");
            out.push(Problem {
                file: d.file,
                range: d.range,
                message: d.message.clone(),
                help: d.help.clone(),
                severity,
                code: None,
                unnecessary,
            });
        }
    }
    let mut lints = Vec::new();
    unused_bindings(a, &mut lints);
    large_tuples(a, &mut lints);
    classes_that_could_be_values(a, &mut lints);
    lints.retain(|p| !suppressed(a, p));
    out.extend(lints);
    out
}

/// Whether a `@Suppress("name")` on a declaration around the problem
/// silences it.
fn suppressed(a: &Analysis, p: &Problem) -> bool {
    let Some(code) = p.code else { return false };
    let Some(node) = node_at(a, p.file, p.range) else { return false };
    node.ancestors().any(|n| {
        n.children().any(|c| {
            c.kind() == ANNOTATION && {
                let t = c.text().to_string();
                t.contains("Suppress") && t.contains(&format!("\"{code}\""))
            }
        })
    })
}

fn node_at(a: &Analysis, file: usize, range: TextRange) -> Option<SyntaxNode> {
    let root = a.files[file].parse.syntax();
    if range.end() > root.text_range().end() {
        return None;
    }
    match root.covering_element(range) {
        NodeOrToken::Node(n) => Some(n),
        NodeOrToken::Token(t) => t.parent(),
    }
}

/// A binding nothing reads (chapter 18.4): a warning. A name starting with
/// `_` says it is unused on purpose; `use` bindings are closed, which is
/// their use.
fn unused_bindings(a: &Analysis, out: &mut Vec<Problem>) {
    for f in &a.hir.funcs {
        let file = f.span.file;
        if !a.files.get(file).is_some_and(|x| x.user) {
            continue;
        }
        let Some(body) = &f.body else { continue };
        let mut used = vec![false; body.locals.len()];
        for e in &body.exprs {
            if let ExprKind::Local(l) = e.kind {
                used[l.0 as usize] = true;
            }
        }
        for (i, l) in body.locals.iter().enumerate() {
            let Some(def) = l.def else { continue };
            if used[i] || l.name.starts_with('_') || a.text(file, def) != l.name {
                continue;
            }
            let in_use = node_at(a, file, def).is_some_and(|n| n.ancestors().take(3).any(|x| x.kind() == USE_STMT));
            if in_use {
                continue;
            }
            out.push(Problem {
                file,
                range: def,
                message: format!("`{}` is never used", l.name),
                help: Some(format!("remove it, or name it `_{}` if that is on purpose", l.name)),
                severity: 2,
                code: Some("unused-binding"),
                unnecessary: true,
            });
        }
    }
}

/// A tuple of more than three elements is easier to read as a `value`
/// with named fields (chapter 18.4).
fn large_tuples(a: &Analysis, out: &mut Vec<Problem>) {
    for (fi, file) in a.files.iter().enumerate().filter(|(_, f)| f.user) {
        for n in file.parse.syntax().descendants() {
            if !matches!(n.kind(), TUPLE_EXPR | TUPLE_TYPE) {
                continue;
            }
            let count = n.children().count();
            if count > 3 {
                out.push(Problem {
                    file: fi,
                    range: n.text_range(),
                    message: format!("a tuple of {count} elements is hard to read"),
                    help: Some("declare a `value` with named fields".into()),
                    severity: 3,
                    code: Some("large-tuple"),
                    unnecessary: false,
                });
            }
        }
    }
}

/// A class that nothing could tell from a value: no `var` or `weak` field,
/// not open, not extending another, not shared, not closed by `use`, and
/// without annotations (chapter 18.4).
fn classes_that_could_be_values(a: &Analysis, out: &mut Vec<Problem>) {
    let hir = &a.hir;
    for (i, def) in hir.adts.iter().enumerate() {
        if def.kind != AdtKind::Class || def.open || def.shared || def.parent.is_some() {
            continue;
        }
        if def.fields.iter().any(|f| f.mutable || f.weak) {
            continue;
        }
        if hir.closeable.is_some_and(|c| def.impls.iter().any(|imp| imp.trait_ref.trait_ == c)) {
            continue;
        }
        if hir.adts.iter().any(|other| other.parent.and_then(|p| hir.adt_of(p)).is_some_and(|(p, _)| p.0 as usize == i))
        {
            continue;
        }
        let Some((file, name)) = a.def_of(Target::Adt(dovy_hir::AdtId(i as u32))) else { continue };
        if !a.files[file].user {
            continue;
        }
        let Some(decl) = node_at(a, file, name).and_then(|n| n.ancestors().find(|x| x.kind() == CLASS_DECL)) else {
            continue;
        };
        if decl.children().any(|c| c.kind() == ANNOTATION) {
            continue;
        }
        out.push(Problem {
            file,
            range: name,
            message: format!("`{}` could be a `value`: nothing in it changes", def.name),
            help: Some("a value is stored inline and copied; write `value` instead of `class`".into()),
            severity: 3,
            code: Some("class-could-be-value"),
            unnecessary: false,
        });
    }
}

/// The actions for `range` of `file`: fixes for the problems there, then
/// the refactorings that apply.
pub fn actions(a: &Analysis, problems: &[Problem], file: usize, range: TextRange) -> Vec<Action> {
    let mut out = Vec::new();
    for (i, p) in problems.iter().enumerate() {
        if p.file != file || !(p.range.intersect(range).is_some() || p.range.contains_range(range)) {
            continue;
        }
        let mut add = |title: String, edits: Vec<Edit>, preferred: bool| {
            if !edits.is_empty() {
                out.push(Action { title, kind: "quickfix", problem: Some(i), edits, preferred });
            }
        };
        let help = p.help.as_deref().unwrap_or("");
        if let Some(name) = between(help, "did you mean `", "`?") {
            add(format!("Change to `{name}`"), vec![(file, p.range, name.to_string())], true);
        }
        if help == "remove the import" {
            add("Remove the import".into(), remove_import(a, file, p.range), true);
        }
        if p.message.starts_with("`match` does not handle every") {
            add("Add the missing arms".into(), missing_arms(a, file, p.range), true);
        }
        if p.message.contains("is private to") && help.starts_with("mark it `pub`") {
            add("Make it `pub`".into(), make_pub(a, file, p.range), false);
        }
        match p.code {
            Some("unused-binding") => {
                let name = a.text(file, p.range);
                add(format!("Rename to `_{name}`"), rename_all(a, file, p.range, &format!("_{name}")), false);
            }
            Some("class-could-be-value") => {
                if let Some(kw) =
                    node_at(a, file, p.range).and_then(|n| n.ancestors().find(|x| x.kind() == CLASS_DECL)).and_then(
                        |d| d.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == CLASS_KW),
                    )
                {
                    add("Make it a `value`".into(), vec![(file, kw.text_range(), "value".into())], false);
                }
            }
            _ => {}
        }
    }
    out.extend(add_type(a, file, range));
    out.extend(extract_variable(a, file, range));
    out.extend(inline_variable(a, file, range));
    out.extend(extract_function(a, file, range));
    out
}

fn between<'s>(text: &'s str, open: &str, close: &str) -> Option<&'s str> {
    let start = text.find(open)? + open.len();
    let len = text[start..].find(close)?;
    Some(&text[start..start + len])
}

/// The range of `node` with its line, when nothing else is on it.
fn whole_lines(text: &str, r: TextRange) -> TextRange {
    let (start, end): (usize, usize) = (r.start().into(), r.end().into());
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i + 1);
    let alone = text[line_start..start].trim().is_empty() && text[end..line_end].trim().is_empty();
    if alone { TextRange::new(TextSize::from(line_start as u32), TextSize::from(line_end as u32)) } else { r }
}

fn remove_import(a: &Analysis, file: usize, range: TextRange) -> Vec<Edit> {
    let Some(import) = node_at(a, file, range).and_then(|n| n.ancestors().find(|x| x.kind() == IMPORT)) else {
        return Vec::new();
    };
    // `import a.{B, C}` with only `B` unused: remove `B` alone.
    let names = import.descendants().find(|n| n.kind() == IMPORT_NAMES);
    if let Some(names) = names {
        let items: Vec<SyntaxNode> = names.children().collect();
        if items.len() > 1
            && let Some(item) = items.iter().find(|n| n.text_range().contains_range(range))
        {
            // The item and the comma after it (or before it, for the last).
            let next = item.next_sibling_or_token();
            let mut r = item.text_range();
            let comma = std::iter::successors(next, |e| e.next_sibling_or_token())
                .take_while(|e| e.kind() == COMMA || e.kind().is_trivia())
                .last();
            if let Some(c) = comma.filter(|_| item.next_sibling().is_some()) {
                r = TextRange::new(r.start(), c.text_range().end());
            } else if let Some(prev) = item.prev_sibling() {
                r = TextRange::new(prev.text_range().end(), r.end());
            }
            return vec![(file, r, String::new())];
        }
    }
    vec![(file, whole_lines(&a.files[file].text, import.text_range()), String::new())]
}

/// One arm per variant (or value) the `match` at `range` misses, failing
/// until written.
fn missing_arms(a: &Analysis, file: usize, range: TextRange) -> Vec<Edit> {
    let Some(m) = node_at(a, file, range).and_then(|n| n.ancestors().find(|x| x.kind() == MATCH_EXPR)) else {
        return Vec::new();
    };
    let Some(list) = m.children().find(|c| c.kind() == MATCH_ARM_LIST) else { return Vec::new() };
    let arms: Vec<SyntaxNode> = list.children().filter(|c| c.kind() == MATCH_ARM).collect();
    // The last name of each arm's pattern, and of each `|` alternative.
    let written: Vec<String> = arms
        .iter()
        .flat_map(|arm| arm.children().next().into_iter())
        .flat_map(|p| {
            let alts: Vec<SyntaxNode> = if p.kind() == OR_PAT { p.children().collect() } else { vec![p] };
            alts.into_iter().map(|q| {
                let path = q.descendants().find(|d| d.kind() == PATH).map(|d| d.text().to_string());
                let last = path.unwrap_or_else(|| q.text().to_string());
                last.rsplit('.').next().unwrap_or("").trim().to_string()
            })
        })
        .collect();
    let ty = a.expr_with_range(file, range);
    let mut wanted: Vec<String> = Vec::new();
    if let Some(ty) = ty {
        let hir = &a.hir;
        let inner = hir.inner(ty);
        let base = inner.unwrap_or(ty);
        if inner.is_some() && !written.iter().any(|w| w == "null") {
            wanted.push("null".into());
        }
        if let Some((adt, _)) = hir.adt_of(base)
            && hir.adt(adt).kind == AdtKind::Enum
        {
            let def = hir.adt(adt);
            for v in &def.variants {
                if written.contains(&v.name) {
                    continue;
                }
                let fields = if v.fields.is_empty() {
                    String::new()
                } else {
                    format!("({})", vec!["_"; v.fields.len()].join(", "))
                };
                wanted.push(format!("{}.{}{fields}", short(&def.name), v.name));
            }
        } else if base == Ty::Bool {
            wanted.extend(["true", "false"].iter().filter(|b| !written.iter().any(|w| w == *b)).map(|b| b.to_string()));
        }
    }
    if wanted.is_empty() {
        let message = a.diags.iter().find(|d| d.file == file && d.range == range).map(|d| d.message.clone());
        match message.as_deref().and_then(|m| between(m, ": `", "` is missing")) {
            Some(w) => wanted.push(w.to_string()),
            None => wanted.push("else".into()),
        }
    }
    let text = &a.files[file].text;
    let close = list.last_token().filter(|t| t.kind() == R_BRACE);
    let Some(close) = close else { return Vec::new() };
    let at: usize = close.text_range().start().into();
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let indent = match arms.first() {
        Some(arm) => {
            let s: usize = arm.text_range().start().into();
            let ls = text[..s].rfind('\n').map_or(0, |i| i + 1);
            text[ls..s].to_string()
        }
        None => format!("{}    ", &text[line_start..at]),
    };
    let body: String = wanted.iter().map(|w| format!("{indent}{w} -> fail(\"not handled yet\")\n")).collect();
    if text[line_start..at].trim().is_empty() {
        let pos = TextSize::from(line_start as u32);
        vec![(file, TextRange::empty(pos), body)]
    } else {
        vec![(file, TextRange::empty(close.text_range().start()), format!("\n{body}"))]
    }
}

/// `pub` on the declaration of what the problem at `range` names.
fn make_pub(a: &Analysis, file: usize, range: TextRange) -> Vec<Edit> {
    let Some(occ) = a.occ_at(file, range.start().into()) else { return Vec::new() };
    let Some((df, name)) = a.def_of(occ.target) else { return Vec::new() };
    if !a.files[df].user || a.files[df].path.is_none() {
        return Vec::new();
    }
    let decl = node_at(a, df, name).and_then(|n| {
        n.ancestors().find(|x| {
            matches!(
                x.kind(),
                FUN_DECL
                    | FIELD
                    | BODY_FIELD
                    | PROPERTY
                    | CONST_DECL
                    | LET_DECL
                    | VALUE_DECL
                    | CLASS_DECL
                    | ENUM_DECL
                    | TRAIT_DECL
            )
        })
    });
    let Some(decl) = decl else { return Vec::new() };
    if let Some(vis) = decl
        .descendants()
        .find(|n| n.kind() == VISIBILITY && n.parent().is_some_and(|p| p == decl || p.kind() == MODIFIERS))
    {
        return vec![(df, vis.text_range(), "pub".into())];
    }
    let first = decl
        .children_with_tokens()
        .find(|e| e.kind() != ANNOTATION && !e.kind().is_trivia())
        .map(|e| e.text_range().start());
    first.map(|at| vec![(df, TextRange::empty(at), "pub ".into())]).unwrap_or_default()
}

/// Rename what is declared at `range` everywhere.
fn rename_all(a: &Analysis, file: usize, range: TextRange, new: &str) -> Vec<Edit> {
    let Some(occ) = a.occ_at(file, range.start().into()) else { return Vec::new() };
    a.references(occ.target).map(|o| (o.file, o.range, new.to_string())).collect()
}

/// The `let` around `range` whose type is inferred: write it.
fn add_type(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    let bind = binding_line(a, file, range)?;
    let (at, label, _) = a.inlay_hints(file, bind).into_iter().find(|h| h.2)?;
    Some(Action {
        title: format!("Write the type `{}`", label.trim_start_matches(": ")),
        kind: "refactor.rewrite",
        problem: None,
        edits: vec![(file, TextRange::empty(at), label)],
        preferred: false,
    })
}

/// The binding (`let`, lambda parameter) the cursor is on.
fn binding_line(a: &Analysis, file: usize, range: TextRange) -> Option<TextRange> {
    let n = node_at(a, file, range)?;
    n.ancestors()
        .find(|x| matches!(x.kind(), LOCAL_DECL | LAMBDA_PARAM))
        .and_then(|d| d.children().find(|c| c.kind() == BIND_PAT).map(|b| b.text_range()))
}

/// The expression selected, moved into a `let` before its statement.
fn extract_variable(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    if range.is_empty() {
        return None;
    }
    let ty = a.expr_with_range(file, range)?;
    if ty == Ty::Unit || ty == Ty::Never {
        return None;
    }
    let n = node_at(a, file, range)?;
    // The statement it is in, inside a block.
    let stmt = n.ancestors().find(|x| x.parent().is_some_and(|p| p.kind() == BLOCK) && x.kind() != L_BRACE)?;
    let text = &a.files[file].text;
    let s: usize = stmt.text_range().start().into();
    let line_start = text[..s].rfind('\n').map_or(0, |i| i + 1);
    let indent = &text[line_start..s];
    if !indent.trim().is_empty() {
        return None;
    }
    // A name no local of the function has.
    let taken: Vec<&str> = a
        .func_at(file, range.start().into())
        .and_then(|f| a.hir.func(f).body.as_ref())
        .map(|b| b.locals.iter().map(|l| l.name.as_str()).collect())
        .unwrap_or_default();
    let name = (1..)
        .map(|i| if i == 1 { "extracted".to_string() } else { format!("extracted{i}") })
        .find(|n| !taken.contains(&n.as_str()))?;
    let name = name.as_str();
    let expr = a.text(file, range);
    Some(Action {
        title: "Extract into a variable".into(),
        kind: "refactor.extract",
        problem: None,
        edits: vec![
            (file, TextRange::empty(TextSize::from(line_start as u32)), format!("{indent}let {name} = {expr}\n")),
            (file, range, name.into()),
        ],
        preferred: false,
    })
}

/// A `let` replaced by its value where it is read, when it is read.
fn inline_variable(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    let occ = a.occ_at(file, range.start().into())?;
    let Target::Local(f, l) = occ.target else { return None };
    let (_, def) = a.def_of(occ.target)?;
    let decl = node_at(a, file, def)?.ancestors().find(|x| x.kind() == LOCAL_DECL)?;
    if decl.children_with_tokens().any(|e| e.kind() == VAR_KW) {
        return None;
    }
    // `let x = init`, with a plain name.
    let pat = decl.children().find(|c| c.kind() == BIND_PAT)?;
    if pat.text_range() != def {
        return None;
    }
    let body = a.hir.func(f).body.as_ref()?;
    let init = body.exprs.iter().find_map(|e| match &e.kind {
        ExprKind::Block { stmts, .. } => stmts.iter().find_map(|s| match s {
            dovy_hir::Stmt::Let { local, init: Some(i) } if *local == l => Some(*i),
            _ => None,
        }),
        _ => None,
    })?;
    let init_range = body.expr(init).span.range;
    let init_text = a.text(file, init_range).to_string();
    if init_text.is_empty() {
        return None;
    }
    // An operand needs no parentheses wherever it goes.
    let simple = node_at(a, file, init_range).is_some_and(|n| {
        n.text_range() == init_range
            && matches!(
                n.kind(),
                LITERAL
                    | STRING_LIT
                    | PATH_EXPR
                    | CALL_EXPR
                    | FIELD_EXPR
                    | PAREN_EXPR
                    | LIST_EXPR
                    | INDEX_EXPR
                    | SELF_EXPR
            )
    });
    let value = if simple { init_text } else { format!("({init_text})") };
    let mut edits: Vec<Edit> =
        a.references(occ.target).filter(|o| !o.def).map(|o| (o.file, o.range, value.clone())).collect();
    if edits.is_empty() {
        return None;
    }
    edits.push((file, whole_lines(&a.files[file].text, decl.text_range()), String::new()));
    Some(Action {
        title: format!("Inline `{}`", body.local(l).name),
        kind: "refactor.inline",
        problem: None,
        edits,
        preferred: false,
    })
}

/// The selection (an expression, or whole statements of one block) moved
/// into a function of its own, declared after the one it came from, with
/// a parameter for each local it reads from outside.
fn extract_function(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    if range.is_empty() {
        return None;
    }
    let text = &a.files[file].text;
    let range = trim(text, range);
    let f = a.func_at(file, range.start().into())?;
    let def = a.hir.func(f);
    let body = def.body.as_ref()?;
    let decl = a.decl_node(def.span.file, def.span.range)?;
    if decl.kind() != FUN_DECL || !decl.text_range().contains_range(range) {
        return None;
    }
    // An expression, or statements that start and end with the selection.
    let expr_ty = a.expr_with_range(file, range);
    if expr_ty.is_none() {
        {
            let node = node_at(a, file, range)?;
            let block = node.ancestors().find(|n| n.kind() == BLOCK)?;
            let inside: Vec<SyntaxNode> = block.children().filter(|c| range.contains_range(c.text_range())).collect();
            let first = inside.first()?;
            let last = inside.last()?;
            if first.text_range().start() != range.start() || last.text_range().end() != range.end() {
                return None;
            }
        }
    }
    if expr_ty.is_some_and(|t| matches!(t, Ty::Never)) {
        return None;
    }
    // Leaving the function from inside the selection cannot move.
    if body.exprs.iter().any(|e| {
        range.contains_range(e.span.range)
            && matches!(e.kind, ExprKind::Return(_) | ExprKind::Break | ExprKind::Continue)
    }) {
        return None;
    }
    let inside = |r: TextRange| range.contains_range(r);
    let def_of_local = |l: dovy_hir::LocalId| a.def_of(Target::Local(f, l)).map(|(_, r)| r);
    // The locals read inside and bound outside become parameters.
    let mut params: Vec<dovy_hir::LocalId> = Vec::new();
    for e in &body.exprs {
        if let ExprKind::Local(l) = e.kind
            && inside(e.span.range)
            && !body.local(l).is_self
            && !body.local(l).name.starts_with('<')
            && def_of_local(l).is_none_or(|d| !inside(d))
            && !params.contains(&l)
        {
            params.push(l);
        }
    }
    for l in &params {
        let local = body.local(*l);
        if a.hir.has_params(local.ty) || local.ty == Ty::Error {
            return None;
        }
    }
    // A local assigned inside but bound outside would need `inout`; one
    // bound inside and read after cannot leave.
    for e in &body.exprs {
        if let ExprKind::Block { stmts: block, .. } = &e.kind {
            for st in block {
                if let dovy_hir::Stmt::Assign { target, .. } | dovy_hir::Stmt::CompoundAssign { target, .. } = st
                    && let ExprKind::Local(l) = body.expr(*target).kind
                    && inside(body.expr(*target).span.range)
                    && params.contains(&l)
                {
                    return None;
                }
            }
        }
        if let ExprKind::Local(l) = e.kind
            && e.span.range.start() >= range.end()
            && def_of_local(l).is_some_and(inside)
        {
            return None;
        }
    }
    let taken: Vec<&str> = a.hir.funcs.iter().map(|g| short(&g.name)).collect();
    let name = (1..)
        .map(|i| if i == 1 { "extracted".to_string() } else { format!("extracted{i}") })
        .find(|n| !taken.contains(&n.as_str()))?;
    let decl_start: usize = decl.text_range().start().into();
    let decl_line = text[..decl_start].rfind('\n').map_or(0, |i| i + 1);
    let indent = &text[decl_line..decl_start];
    let declared: Vec<String> =
        params.iter().map(|l| format!("{}: {}", body.local(*l).name, a.hir.show(body.local(*l).ty))).collect();
    let args: Vec<&str> = params.iter().map(|l| body.local(*l).name.as_str()).collect();
    let call = format!("{name}({})", args.join(", "));
    let selected = &text[std::ops::Range::<usize>::from(range)];
    let (header_ret, inner) = match expr_ty {
        Some(t) if t != Ty::Unit => (format!(": {}", a.hir.show(t)), format!("{indent}    {selected}\n")),
        _ => {
            // The statements, moved to the new function's indentation.
            let start: usize = range.start().into();
            let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
            let old = &text[line..start];
            let lines: Vec<String> = text[line..usize::from(range.end())]
                .lines()
                .map(|l| {
                    let rest = l.strip_prefix(old).unwrap_or(l.trim_start());
                    if rest.is_empty() { String::new() } else { format!("{indent}    {rest}") }
                })
                .collect();
            (String::new(), format!("{}\n", lines.join("\n")))
        }
    };
    let new_fun = format!("\n\n{indent}fun {name}({}){header_ret} {{\n{inner}{indent}}}", declared.join(", "));
    Some(Action {
        title: "Extract into a function".into(),
        kind: "refactor.extract",
        problem: None,
        edits: vec![(file, range, call), (file, TextRange::empty(decl.text_range().end()), new_fun)],
        preferred: false,
    })
}

/// `range` without the blanks at its ends.
fn trim(text: &str, range: TextRange) -> TextRange {
    let (s, e): (usize, usize) = (range.start().into(), range.end().into());
    let piece = &text[s..e];
    let start = s + (piece.len() - piece.trim_start().len());
    let end = e - (piece.len() - piece.trim_end().len());
    TextRange::new(TextSize::from(start as u32), TextSize::from(end.max(start) as u32))
}
