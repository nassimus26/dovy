// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lints the editor shows as you type (chapter 18.4), and the code
//! actions that fix a problem or reshape code (chapter 18.5).

use dovy_hir::facts_report::Condition;
use dovy_hir::{AdtKind, ExprKind, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxNode, TextRange, TextSize};

use super::analysis::{Analysis, Target, short};
use super::{create, known, proofs};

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

/// How far a quick fix can be trusted (chapter 18.2): a `Proven` one
/// keeps what the program does, so `dovy fix` applies it alone; a
/// `Compiles` one makes the error go away but changes what the program
/// does or exposes, so someone has to choose it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixClass {
    Proven,
    Compiles,
}

impl FixClass {
    pub fn name(self) -> &'static str {
        match self {
            FixClass::Proven => "proven",
            FixClass::Compiles => "compiles",
        }
    }
}

pub struct Action {
    pub title: String,
    /// `quickfix`, `refactor.extract`, `refactor.inline`, `refactor.rewrite`,
    /// `source.fixAll.dovy`, `source.organizeImports`.
    pub kind: &'static str,
    /// The problem it fixes.
    pub problem: Option<usize>,
    pub edits: Vec<Edit>,
    pub preferred: bool,
    /// A quick fix's class; refactorings have none.
    pub class: Option<FixClass>,
    /// The problems it removes the useless tests of: such an edit is tried
    /// before it is offered (`trial.rs`).
    pub tests: Vec<usize>,
}

/// Every problem of the program's files: the checker's, then the lints.
pub fn problems(a: &Analysis) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    let warnings = a.hir.warnings.iter().map(|d| (d, 2));
    // What is true and may be wanted as it is: only shown here.
    let hints = a.hir.hints.iter().map(|d| (d, 3));
    let checker = a.diags.iter().map(|d| (d, 1)).chain(warnings).chain(hints);
    for (d, severity) in checker {
        if a.files.get(d.file).is_some_and(|f| f.user) {
            let unnecessary =
                d.message.ends_with("is imported but never used") || d.message.starts_with("nothing from");
            // The checker's lints of chapter 18.4 that read more than one
            // file: an open class without fields that no code constructs,
            // and a test whose answer is known.
            let code = if d.message.ends_with("that is never constructed") {
                Some("open-class-could-be-trait")
            } else {
                ["known-condition", "unproved-condition"]
                    .into_iter()
                    .find(|l| d.message.strip_prefix(l).is_some_and(|rest| rest.starts_with(": ")))
            };
            out.push(Problem {
                file: d.file,
                range: d.range,
                message: d.message.clone(),
                help: d.help.clone(),
                severity,
                code,
                unnecessary,
            });
        }
    }
    let mut lints = Vec::new();
    let uses = ProgramUses::of(a);
    unused_bindings(a, &mut lints);
    large_tuples(a, &mut lints);
    classes_that_could_be_values(a, &uses, &mut lints);
    large_values_copied_in_loops(a, &mut lints);
    possible_cycles(a, &mut lints);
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

pub(super) fn node_at(a: &Analysis, file: usize, range: TextRange) -> Option<SyntaxNode> {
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

/// What the lint about a class's kind must know of the whole program, read
/// from every body of the unit (its dependencies' too): the classes whose
/// identity some code uses (`===`, `!==`, a `weak` field), so that only "a
/// class that never uses identity" is offered as a `value` (chapter 2.3).
/// The checker itself reports open classes no code constructs.
struct ProgramUses {
    identity: Vec<bool>,
}

impl ProgramUses {
    fn of(a: &Analysis) -> ProgramUses {
        let hir = &a.hir;
        let n = hir.adts.len();
        let mut uses = ProgramUses { identity: vec![false; n] };
        let class_of = |ty: Ty| {
            let ty = hir.inner(ty).unwrap_or(ty);
            hir.adt_of(ty).map(|(d, _)| d.0 as usize).filter(|&d| hir.adts[d].kind == AdtKind::Class)
        };
        // A class and every class it extends: identity used on a subclass
        // instance is identity of its parents' instances too.
        let mark = |flags: &mut Vec<bool>, mut d: usize| {
            for _ in 0..n {
                flags[d] = true;
                match hir.adts[d].parent.and_then(|p| hir.adt_of(p)) {
                    Some((p, _)) => d = p.0 as usize,
                    None => break,
                }
            }
        };
        for def in &hir.adts {
            for f in def.fields.iter().filter(|f| f.weak) {
                if let Some(d) = class_of(f.ty) {
                    mark(&mut uses.identity, d);
                }
            }
        }
        for f in &hir.funcs {
            let Some(body) = &f.body else { continue };
            for e in &body.exprs {
                if let ExprKind::Binary(dovy_hir::BinOp::Identical | dovy_hir::BinOp::NotIdentical, l, r) = &e.kind {
                    for side in [*l, *r] {
                        if let Some(d) = class_of(body.expr(side).ty) {
                            mark(&mut uses.identity, d);
                        }
                    }
                }
            }
        }
        uses
    }
}

/// A class that nothing could tell from a value: no `var` or `weak` field,
/// not open, not extending another, not shared, not closed by `use`,
/// without annotations, and whose identity no code of the program uses
/// (`===`, `!==`, a `weak` reference to it) (chapter 18.4).
fn classes_that_could_be_values(a: &Analysis, uses: &ProgramUses, out: &mut Vec<Problem>) {
    let hir = &a.hir;
    for (i, def) in hir.adts.iter().enumerate() {
        if def.kind != AdtKind::Class || def.open || def.shared || def.parent.is_some() || uses.identity[i] {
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

/// The bytes a value of `ty` takes inline, roughly: fields side by side,
/// references as one word (chapter 10.2).
fn inline_size(a: &Analysis, ty: Ty, depth: usize) -> usize {
    let hir = &a.hir;
    match ty {
        Ty::Unit | Ty::Never | Ty::Null | Ty::Size(_) | Ty::Error => 0,
        Ty::Bool => 1,
        Ty::Char => 4,
        Ty::Int(i) => (i.bits() as usize).div_ceil(8),
        Ty::Float(f) => match f {
            dovy_hir::FloatTy::F64 => 8,
            dovy_hir::FloatTy::F32 => 4,
            _ => 2,
        },
        Ty::Str | Ty::Dyn(_) | Ty::Fn(_) => 16,
        Ty::Param(_) => 8,
        Ty::Nullable(_) => match hir.inner(ty) {
            Some(inner) => {
                let class = hir.adt_of(inner).is_some_and(|(d, _)| hir.adt(d).kind == AdtKind::Class);
                inline_size(a, inner, depth) + usize::from(!class)
            }
            None => 8,
        },
        Ty::Adt(_) | Ty::App(_) => {
            let Some((id, args)) = hir.adt_of(ty) else { return 8 };
            let def = hir.adt(id);
            if def.kind == AdtKind::Class || depth > 8 || [hir.list, hir.map, hir.set].contains(&Some(id)) {
                return 8;
            }
            let fields = |fs: &[dovy_hir::FieldDef]| -> usize {
                fs.iter()
                    .map(|f| {
                        let t = match f.ty {
                            Ty::Param(p) => {
                                def.generics.iter().position(|g| *g == p).and_then(|k| args.get(k).copied())
                            }
                            t => Some(t),
                        };
                        t.map_or(8, |t| inline_size(a, t, depth + 1))
                    })
                    .sum()
            };
            if def.kind == AdtKind::Enum {
                def.variants.iter().map(|v| fields(&v.fields)).max().unwrap_or(0) + 1
            } else {
                fields(&def.fields)
            }
        }
    }
}

/// A value larger than 64 bytes copied at each turn of a loop (chapter
/// 10.3): the loop's variable, or a `let` inside the loop that reads a
/// variable or a field.
fn large_values_copied_in_loops(a: &Analysis, out: &mut Vec<Problem>) {
    const LIMIT: usize = 64;
    for f in &a.hir.funcs {
        let file = f.span.file;
        if !a.files.get(file).is_some_and(|x| x.user) {
            continue;
        }
        let Some(body) = &f.body else { continue };
        let large = |ty: Ty| {
            a.hir.adt_of(ty).is_some_and(|(d, _)| a.hir.adt(d).kind != AdtKind::Class) && inline_size(a, ty, 0) > LIMIT
        };
        let mut report = |range: TextRange, ty: Ty, name: &str| {
            out.push(Problem {
                file,
                range,
                message: format!(
                    "`{name}` copies a `{}` of about {} bytes at each turn of the loop",
                    a.hir.show(ty),
                    inline_size(a, ty, 0)
                ),
                help: Some("read the fields you need where you use them, or make the type a `class`".into()),
                severity: 3,
                code: Some("large-copy-in-loop"),
                unnecessary: false,
            });
        };
        let mut loops: Vec<TextRange> = Vec::new();
        for e in &body.exprs {
            match e.kind {
                ExprKind::ForEach { var, body: b, .. } => {
                    loops.push(body.expr(b).span.range);
                    let l = body.local(var);
                    if let Some(def) = l.def
                        && large(l.ty)
                        && !l.name.starts_with('_')
                    {
                        report(def, l.ty, &l.name);
                    }
                }
                ExprKind::While { body: b, .. } | ExprKind::ForRange { body: b, .. } => {
                    loops.push(body.expr(b).span.range)
                }
                _ => {}
            }
        }
        for e in &body.exprs {
            let ExprKind::Block { stmts, .. } = &e.kind else { continue };
            if !loops.iter().any(|r| r.contains_range(e.span.range)) {
                continue;
            }
            for st in stmts {
                if let dovy_hir::Stmt::Let { local, init: Some(i) } = st {
                    let init = body.expr(*i);
                    let l = body.local(*local);
                    if matches!(init.kind, ExprKind::Local(_) | ExprKind::Field { .. })
                        && large(init.ty)
                        && let Some(def) = l.def
                    {
                        report(def, init.ty, &l.name);
                    }
                }
            }
        }
    }
}

/// The classes a value of `ty` references strongly, directly or not.
fn classes_reached(a: &Analysis, ty: Ty, seen: &mut Vec<dovy_hir::AdtId>, found: &mut Vec<dovy_hir::AdtId>) {
    let hir = &a.hir;
    match ty {
        Ty::Nullable(_) => {
            if let Some(i) = hir.inner(ty) {
                classes_reached(a, i, seen, found)
            }
        }
        Ty::Adt(_) | Ty::App(_) => {
            let Some((id, args)) = hir.adt_of(ty) else { return };
            for &t in args {
                classes_reached(a, t, seen, found);
            }
            if seen.contains(&id) {
                return;
            }
            seen.push(id);
            let def = hir.adt(id);
            if def.kind == AdtKind::Class {
                found.push(id);
            }
            for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter())) {
                if !f.weak {
                    classes_reached(a, f.ty, seen, found);
                }
            }
        }
        _ => {}
    }
}

/// A field of a class through which an instance can come to reference
/// itself (chapter 10.5): a `var` field, or a list, whose type leads back
/// to the class. Such a cycle is freed only by the cycle collector; a
/// back-pointer should be `weak`.
fn possible_cycles(a: &Analysis, out: &mut Vec<Problem>) {
    let hir = &a.hir;
    for (i, def) in hir.adts.iter().enumerate() {
        let id = dovy_hir::AdtId(i as u32);
        if def.kind != AdtKind::Class || !def.generics.is_empty() {
            continue;
        }
        for (k, field) in def.fields.iter().enumerate().skip(def.inherited) {
            if field.weak {
                continue;
            }
            let base = hir.inner(field.ty).unwrap_or(field.ty);
            let list = hir.adt_of(base).is_some_and(|(d, _)| Some(d) == hir.list);
            if !field.mutable && !list {
                continue;
            }
            let (mut seen, mut found) = (Vec::new(), Vec::new());
            classes_reached(a, field.ty, &mut seen, &mut found);
            if !found.contains(&id) {
                continue;
            }
            let Some((file, range)) = a.def_of(Target::Field(id, k)) else { continue };
            if !a.files[file].user {
                continue;
            }
            let back = matches!(
                field.name.as_str(),
                "parent" | "owner" | "prev" | "previous" | "back" | "up" | "container" | "outer"
            );
            let help = if back && !list {
                "a back-pointer should not keep its owner alive: make it `weak var`"
            } else {
                "such a cycle is freed only by the cycle collector; make the link that points back `weak var`"
            };
            out.push(Problem {
                file,
                range,
                message: format!(
                    "`{}` can close a reference cycle: a `{}` can come to reference itself through it",
                    field.name,
                    short(&def.name)
                ),
                help: Some(help.into()),
                severity: 3,
                code: Some("possible-cycle"),
                unnecessary: false,
            });
        }
    }
}

/// The actions for `range` of `file`: fixes for the problems there, then
/// the refactorings that apply.
pub fn actions(a: &Analysis, problems: &[Problem], file: usize, range: TextRange) -> Vec<Action> {
    let mut out = Vec::new();
    let mut on_known = None;
    for (i, p) in problems.iter().enumerate() {
        if p.file != file || !(p.range.intersect(range).is_some() || p.range.contains_range(range)) {
            continue;
        }
        let mut add = |title: String, edits: Vec<Edit>, preferred: bool, class: FixClass| {
            if !edits.is_empty() {
                let tests = if p.code == Some("known-condition") { vec![i] } else { Vec::new() };
                out.push(Action {
                    title,
                    kind: "quickfix",
                    problem: Some(i),
                    edits,
                    preferred,
                    class: Some(class),
                    tests,
                });
            }
        };
        let help = p.help.as_deref().unwrap_or("");
        if let Some(name) = between(help, "did you mean `", "`?") {
            add(format!("Change to `{name}`"), vec![(file, p.range, name.to_string())], true, FixClass::Compiles);
        }
        if help == "remove the import" {
            add("Remove the import".into(), remove_import(a, file, p.range), true, FixClass::Proven);
        }
        if p.message.starts_with("`match` does not handle every") {
            add("Add the missing arms".into(), missing_arms(a, file, p.range), true, FixClass::Compiles);
        }
        if p.message.contains(" does not implement the member") {
            let edits = create::missing_members(a, file, p.range, &p.message);
            add("Implement the missing members".into(), edits, true, FixClass::Compiles);
        }
        if let Some((name, annotation)) = unknown_name(a, p) {
            let text = &a.files[file].text[usize::from(p.range.end())..];
            let paths = a.imports_for(file, name, text.starts_with('.'), annotation);
            // One that is surely meant: nothing else has the name, and no
            // other is close to it.
            let sure = paths.len() == 1 && !help.starts_with("did you mean");
            for path in paths {
                add(format!("Import `{path}`"), vec![a.add_import(file, &path)], sure, FixClass::Compiles);
            }
            if let Some((name, edits)) = create::missing_function(a, file, p.range) {
                add(format!("Create the function `{name}`"), edits, false, FixClass::Compiles);
            }
        }
        if p.message.starts_with("the result of this call is dropped") {
            let at = TextRange::empty(p.range.start());
            add("Drop it with `let _ =`".into(), vec![(file, at, "let _ = ".into())], true, FixClass::Proven);
        }
        if help == "drop `.value`" && a.text(file, p.range).trim() == ".value" {
            add("Drop `.value`".into(), vec![(file, p.range, String::new())], true, FixClass::Proven);
        }
        if p.message.contains("is private to") && help.starts_with("mark it `pub`") {
            add("Make it `pub`".into(), make_pub(a, file, p.range), false, FixClass::Compiles);
        }
        // A value that is not known to meet the condition of a type (32.13).
        if p.code == Some("unproved-condition") || p.message.starts_with("this is not known to be a") {
            if let Some(typed) = between(help, "take it as `", "`") {
                add(
                    format!("Declare it `{typed}`"),
                    type_parameter(a, file, p.range, typed),
                    false,
                    FixClass::Compiles,
                );
            }
            if let Some(test) = between(help, "`if ", " { ... }`") {
                let edits = require_before(a, file, p.range, test, help.contains(NAMED), &[]);
                add(TEST_FIRST.into(), edits, true, FixClass::Compiles);
            }
        }
        match p.code {
            Some("unused-binding") => {
                let name = a.text(file, p.range);
                add(
                    format!("Rename to `_{name}`"),
                    rename_all(a, file, p.range, &format!("_{name}")),
                    false,
                    FixClass::Proven,
                );
            }
            Some("known-condition") => {
                if let Some(known::Cleaned { edits, same, .. }) = known::without(a, file, std::iter::once(p)) {
                    let what = if p.message.contains("this arm is never taken") { "arm" } else { "test" };
                    // One known from a value written for a `let` is kept
                    // until someone chooses.
                    let class = if same && p.severity == 2 { FixClass::Proven } else { FixClass::Compiles };
                    add(format!("Remove this {what}"), edits, true, class);
                }
                if p.severity == 2 {
                    on_known = on_known.or(Some(i));
                }
            }
            Some("possible-cycle") => {
                let field = node_at(a, file, p.range)
                    .and_then(|n| n.ancestors().find(|x| matches!(x.kind(), FIELD | BODY_FIELD)));
                let var = field.as_ref().and_then(|d| {
                    d.descendants_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == VAR_KW)
                });
                let nullable = field.is_some_and(|d| d.text().to_string().contains('?'));
                if let Some(var) = var.filter(|_| nullable) {
                    let at = TextRange::empty(var.text_range().start());
                    add("Make it `weak`".into(), vec![(file, at, "weak ".into())], false, FixClass::Compiles);
                }
            }
            Some("class-could-be-value") => {
                if let Some(kw) =
                    node_at(a, file, p.range).and_then(|n| n.ancestors().find(|x| x.kind() == CLASS_DECL)).and_then(
                        |d| d.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == CLASS_KW),
                    )
                {
                    add(
                        "Make it a `value`".into(),
                        vec![(file, kw.text_range(), "value".into())],
                        false,
                        FixClass::Compiles,
                    );
                }
            }
            _ => {}
        }
    }
    // All of them, where the cursor is on one, and for the whole file.
    let of_file = |p: &&Problem| p.file == file && p.severity == 2 && p.code == Some("known-condition");
    let tests = || problems.iter().filter(of_file);
    if tests().next().is_some()
        && let Some(known::Cleaned { edits, .. }) = known::without(a, file, tests())
    {
        let all: Vec<usize> = (0..problems.len()).filter(|&i| of_file(&&problems[i])).collect();
        let title = "Remove every useless test of this file".to_string();
        let action = |kind, problem| Action { title, kind, problem, edits, preferred: false, class: None, tests: all };
        // An editor shows a quick fix with the problem it is of.
        if on_known.is_some() && tests().nth(1).is_some() {
            out.push(action.clone()("quickfix", on_known));
        }
        out.push(action("source.fixAll.dovy", None));
    }
    if !out.iter().any(|x| x.title == TEST_FIRST) {
        out.extend(test_first(a, file, range));
    }
    out.extend(add_type(a, file, range));
    out.extend(extract_variable(a, file, range));
    out.extend(inline_variable(a, file, range));
    out.extend(extract_function(a, file, range));
    out.extend(inline_function(a, file, range));
    out.extend(change_signature(a, file, range));
    out.push(Action {
        title: "Organise the imports".into(),
        kind: "source.organizeImports",
        problem: None,
        edits: a.organised(file, problems),
        preferred: false,
        class: None,
        tests: Vec::new(),
    });
    out.retain(|x| !x.edits.is_empty());
    out
}

/// The name that the problem says nothing has, and whether it is an
/// annotation's.
fn unknown_name<'p>(a: &Analysis, p: &'p Problem) -> Option<(&'p str, bool)> {
    let of = |open| p.message.strip_prefix(open).and_then(|m| m.strip_suffix('`'));
    let (name, annotation) = match of("there is no annotation `") {
        Some(n) => (n, true),
        None => (of("cannot find `").or(of("unknown type `")).or(of("cannot find the type `"))?, false),
    };
    // `T`, a part of a longer path, is not what the import would name.
    (!name.contains('.') && a.text(p.file, p.range).contains(name)).then_some((name, annotation))
}

fn between<'s>(text: &'s str, open: &str, close: &str) -> Option<&'s str> {
    let start = text.find(open)? + open.len();
    let len = text[start..].find(close)?;
    Some(&text[start..start + len])
}

/// The range of `node` with its line, when nothing else is on it.
pub(super) fn whole_lines(text: &str, r: TextRange) -> TextRange {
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

const TEST_FIRST: &str = "Test it first with `require`";
const NAMED: &str = "put it in a `let`";

/// The name that `fix`, of the problem `p`, gives a value, and its edits
/// with a name that is not one of `used`; none when it names no value.
pub fn named_apart(a: &Analysis, p: &Problem, fix: &Action, used: &[String]) -> Option<(String, Vec<Edit>)> {
    let help = p.help.as_deref().filter(|h| fix.title == TEST_FIRST && h.contains(NAMED))?;
    let test = between(help, "`if ", " { ... }`")?;
    let edits = require_before(a, p.file, p.range, test, true, used);
    Some((edits.last()?.2.clone(), edits))
}

/// `require(test)` before the statement that `range` is in, where all of
/// that statement runs. With `named`, the value has no name yet: it is put
/// in a `let` first, called as `test` calls it, or with a number after it
/// where a local of the function or `used` has that name.
fn require_before(a: &Analysis, file: usize, range: TextRange, test: &str, named: bool, used: &[String]) -> Vec<Edit> {
    let Some((name, ty)) = test.split_once(" is ") else { return Vec::new() };
    let Some((before, indent)) = before_statement(a, file, range) else { return Vec::new() };
    if !named {
        return vec![(file, before, format!("{indent}require({test})\n"))];
    }
    let taken: Vec<&str> = a
        .func_at(file, range.start().into())
        .and_then(|f| a.hir.func(f).body.as_ref())
        .map(|b| b.locals.iter().map(|l| l.name.as_str()).collect())
        .unwrap_or_default();
    let mut own = name.to_string();
    let mut i = 2;
    while taken.contains(&own.as_str()) || used.contains(&own) {
        own = format!("{name}{i}");
        i += 1;
    }
    let value = a.text(file, range);
    vec![(file, before, format!("{indent}let {own} = {value}\n{indent}require({own} is {ty})\n")), (file, range, own)]
}

/// `require(...)` of the condition that the call, the index or the division
/// at `range` needs and that is not proved there.
fn test_first(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    let of = |c: &Condition| matches!(c.kind, "requires" | "index" | "division");
    let found = proofs::at(a, file, range.start().into());
    let (before, mut edit) = (found.iter().find(|c| of(c) && !c.proved)?.range, String::new());
    let (at, indent) = before_statement(a, file, before)?;
    for c in found.iter().filter(|c| of(c) && !c.proved) {
        edit += &format!("{indent}require({})\n", proofs::test_of(a, c)?);
    }
    Some(Action {
        title: TEST_FIRST.into(),
        // Of no problem: an editor may show a quick fix with one only.
        kind: "refactor.rewrite",
        problem: None,
        edits: vec![(file, at, edit)],
        preferred: false,
        class: Some(FixClass::Compiles),
        tests: Vec::new(),
    })
}

/// The place before the statement that `range` is in, where all of that
/// statement runs and nothing else is on its line, and its indentation.
fn before_statement(a: &Analysis, file: usize, range: TextRange) -> Option<(TextRange, &str)> {
    let mut at = node_at(a, file, range);
    let mut from: Option<SyntaxNode> = None;
    let stmt = loop {
        let n = at?;
        let has = |k| n.children_with_tokens().any(|e| e.kind() == k);
        let may_skip = matches!(
            n.kind(),
            IF_EXPR | MATCH_EXPR | LAMBDA | FOR_STMT | WHILE_STMT | SELECT_EXPR | COMPTIME_EXPR | BLOCK | FUN_DECL
        ) || n.kind() == BIN_EXPR && (has(AND_KW) || has(OR_KW) || has(QUESTION));
        // What an `if` or a `match` tests always runs.
        let tested = matches!(n.kind(), IF_EXPR | MATCH_EXPR) && from.is_some() && n.first_child() == from;
        if may_skip && !tested {
            return None;
        }
        from = Some(n.clone());
        let up = n.parent();
        if up.as_ref().is_some_and(|p| p.kind() == BLOCK) {
            break n;
        }
        at = up;
    };
    let text = &a.files[file].text;
    let s: usize = stmt.text_range().start().into();
    let line_start = text[..s].rfind('\n').map_or(0, |i| i + 1);
    let indent = &text[line_start..s];
    indent.trim().is_empty().then(|| (TextRange::empty(TextSize::from(line_start as u32)), indent))
}

/// `typed`, `port: Port`, as the declaration of the parameter it names, of
/// the function around `range`.
fn type_parameter(a: &Analysis, file: usize, range: TextRange, typed: &str) -> Vec<Edit> {
    let Some((name, ty)) = typed.split_once(": ") else { return Vec::new() };
    let decl = node_at(a, file, range).and_then(|n| n.ancestors().find(|x| x.kind() == FUN_DECL));
    let Some(list) = decl.and_then(|d| d.children().find(|c| c.kind() == PARAM_LIST)) else { return Vec::new() };
    let is_it = |p: &SyntaxNode| {
        p.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == IDENT && t.text() == name)
    };
    let param = list.children().find(|p| p.kind() == PARAM && is_it(p));
    let written = param.and_then(|p| p.children().find(|c| c.kind() == PATH_TYPE));
    written.map(|t| vec![(file, t.text_range(), ty.to_string())]).unwrap_or_default()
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
    let (at, label, _) = a.inlay_hints(file, bind).into_iter().find(|h| h.2 && h.1.starts_with(':'))?;
    Some(Action {
        title: format!("Write the type `{}`", label.trim_start_matches(": ")),
        kind: "refactor.rewrite",
        problem: None,
        edits: vec![(file, TextRange::empty(at), label)],
        preferred: false,
        class: None,
        tests: Vec::new(),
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
        class: None,
        tests: Vec::new(),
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
        class: None,
        tests: Vec::new(),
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
            && matches!(e.kind, ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue(_))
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
        class: None,
        tests: Vec::new(),
    })
}

/// An expression that needs no parentheses wherever it goes.
fn is_operand(n: &SyntaxNode) -> bool {
    matches!(
        n.kind(),
        LITERAL | STRING_LIT | PATH_EXPR | CALL_EXPR | FIELD_EXPR | PAREN_EXPR | LIST_EXPR | INDEX_EXPR | SELF_EXPR
    )
}

/// The call whose callee is the name at `occ`, and its arguments; `None`
/// when the name is not called there, or the call passes a trailing
/// lambda.
fn call_of(a: &Analysis, file: usize, name: TextRange) -> Option<(SyntaxNode, Vec<SyntaxNode>)> {
    let n = node_at(a, file, name)?;
    let call = n.ancestors().find(|x| x.kind() == CALL_EXPR)?;
    let callee = call.children().next()?;
    // `f(...)` or `x.f(...)`: the callee ends with the name.
    if callee.text_range().end() != name.end() || callee.kind() == ARG_LIST {
        return None;
    }
    let list = call.children().find(|c| c.kind() == ARG_LIST)?;
    if call.children().any(|c| c.kind() == LAMBDA) {
        return None;
    }
    Some((list.clone(), list.children().filter(|c| c.kind() == ARG).collect()))
}

/// The name of a named argument, `name = value`.
fn arg_name(arg: &SyntaxNode) -> Option<String> {
    arg.children().find(|c| c.kind() == NAME).map(|n| n.text().to_string())
}

/// Whether the argument is `...spread` or `&inout`.
fn arg_special(arg: &SyntaxNode) -> bool {
    arg.children_with_tokens().any(|e| matches!(e.kind(), DOT3 | AMP))
}

/// The range that removes item `i` of a comma-separated list, with the
/// comma after it, or before it for the last.
fn without_item(items: &[SyntaxNode], i: usize) -> TextRange {
    let item = &items[i];
    let mut r = item.text_range();
    if let Some(next) = items.get(i + 1) {
        r = TextRange::new(r.start(), next.text_range().start());
    } else if i > 0 {
        r = TextRange::new(items[i - 1].text_range().end(), r.end());
    }
    r
}

/// The function a declaration names, with its parameters as written.
fn fun_decl(a: &Analysis, f: dovy_hir::FuncId) -> Option<(usize, SyntaxNode, Vec<SyntaxNode>)> {
    let (df, name) = a.def_of(Target::Func(f))?;
    let decl = node_at(a, df, name)?.ancestors().find(|x| x.kind() == FUN_DECL)?;
    let params = decl
        .children()
        .find(|c| c.kind() == PARAM_LIST)
        .map(|l| l.children().filter(|c| c.kind() == PARAM).collect())
        .unwrap_or_default();
    Some((df, decl, params))
}

fn param_name(p: &SyntaxNode) -> Option<String> {
    p.children().find(|c| c.kind() == NAME).map(|n| n.text().to_string())
}

/// The expression a function returns, when its body is only that.
fn only_expression(decl: &SyntaxNode) -> Option<SyntaxNode> {
    let body = decl.children().find(|c| c.kind() == FUN_BODY)?;
    let first = body.children().next()?;
    if first.kind() != BLOCK {
        return Some(first);
    }
    let inner: Vec<SyntaxNode> = first.children().collect();
    let [only] = inner.as_slice() else { return None };
    let e = if only.kind() == EXPR_STMT { only.children().next()? } else { only.clone() };
    if e.kind() == RETURN_EXPR {
        return e.children().next();
    }
    if matches!(e.kind(), LOCAL_DECL | USE_STMT | ASSIGN_STMT | FOR_STMT | WHILE_STMT | ASSERT_STMT) {
        return None;
    }
    Some(e)
}

/// A call replaced by the body of the function it calls, when the body
/// is one expression: each parameter becomes its argument (chapter 18.5).
fn inline_function(a: &Analysis, file: usize, range: TextRange) -> Option<Action> {
    let occ = a.occ_at(file, range.start().into())?;
    let Target::Func(f) = occ.target else { return None };
    if occ.def {
        return None;
    }
    let def = a.hir.func(f);
    if def.kind != dovy_hir::FuncKind::Free || !def.generics.is_empty() {
        return None;
    }
    let (df, decl, params) = fun_decl(a, f)?;
    if !a.files[df].user || decl.children().any(|c| c.kind() == ANNOTATION) {
        return None;
    }
    // The expression alone would lose what the function checks.
    if decl.children().any(|c| c.kind() == CONTRACT) {
        return None;
    }
    let expr = only_expression(&decl)?;
    let body = def.body.as_ref()?;
    if body.params.len() != params.len() {
        return None;
    }
    let (_, args) = call_of(a, file, occ.range)?;
    // The text each parameter takes: its argument, or its default.
    let mut values: Vec<Option<(String, bool)>> = vec![None; params.len()];
    let mut positional = 0;
    for arg in &args {
        if arg_special(arg) {
            return None;
        }
        let value = arg.children().filter(|c| c.kind() != NAME).last()?;
        let k = match arg_name(arg) {
            Some(n) => params.iter().position(|p| param_name(p).as_deref() == Some(n.as_str()))?,
            None => {
                positional += 1;
                positional - 1
            }
        };
        *values.get_mut(k)? = Some((value.text().to_string(), is_operand(&value)));
    }
    for (k, p) in params.iter().enumerate() {
        if values[k].is_none() {
            let default = p.children_with_tokens().skip_while(|e| e.kind() != EQ).find_map(|e| e.into_node())?;
            values[k] = Some((default.text().to_string(), is_operand(&default)));
        }
    }
    // Each use of a parameter inside the expression, from the end.
    let er = expr.text_range();
    let mut uses: Vec<(TextRange, usize)> = Vec::new();
    for o in a.occs.iter().filter(|o| o.file == df && er.contains_range(o.range) && !o.def) {
        if let Target::Local(g, l) = o.target
            && g == f
            && let Some(k) = body.params.iter().position(|p| *p == l)
        {
            uses.push((o.range, k));
        }
    }
    for (k, value) in values.iter().enumerate() {
        let (_, simple) = value.as_ref()?;
        if !simple && uses.iter().filter(|u| u.1 == k).count() > 1 {
            return None;
        }
    }
    uses.sort_by_key(|u| std::cmp::Reverse(u.0.start()));
    let mut text = expr.text().to_string();
    let base: usize = er.start().into();
    for (r, k) in uses {
        let (v, simple) = values[k].as_ref()?;
        let v = if *simple { v.clone() } else { format!("({v})") };
        let (s, e) = (usize::from(r.start()) - base, usize::from(r.end()) - base);
        text.replace_range(s..e, &v);
    }
    if !is_operand(&expr) {
        text = format!("({text})");
    }
    let call = node_at(a, file, occ.range)?.ancestors().find(|x| x.kind() == CALL_EXPR)?;
    Some(Action {
        title: format!("Inline the call of `{}`", short(&def.name)),
        kind: "refactor.inline",
        problem: None,
        edits: vec![(file, call.text_range(), text)],
        preferred: false,
        class: None,
        tests: Vec::new(),
    })
}

/// On a parameter of a function: move it left or right, or remove it when
/// the body never reads it, with every call changed to match (chapter
/// 18.5). Calls that name their arguments keep them.
fn change_signature(a: &Analysis, file: usize, range: TextRange) -> Vec<Action> {
    let mut out = Vec::new();
    let root = a.files[file].parse.syntax();
    if range.start() >= root.text_range().end() {
        return out;
    }
    let token = root.token_at_offset(range.start()).right_biased();
    let Some(param) = token.and_then(|t| t.parent_ancestors().find(|x| x.kind() == PARAM)) else {
        return out;
    };
    let Some(decl) = param.ancestors().find(|x| x.kind() == FUN_DECL) else { return out };
    let Some(name) = decl.children().find(|c| c.kind() == NAME) else { return out };
    let Some(occ) = a.occ_at(file, name.text_range().start().into()) else { return out };
    let Target::Func(f) = occ.target else { return out };
    let Some((_, _, params)) = fun_decl(a, f) else { return out };
    let Some(i) = params.iter().position(|p| p.text_range() == param.text_range()) else { return out };
    let Some(pname) = param_name(&param) else { return out };
    // Every call, with its arguments; a use that is not a call (the
    // function passed as a value) cannot follow a new signature.
    let mut calls: Vec<(usize, Vec<SyntaxNode>)> = Vec::new();
    for o in a.references(Target::Func(f)).filter(|o| !o.def) {
        if !a.files[o.file].user {
            return out;
        }
        match call_of(a, o.file, o.range) {
            Some((_, args)) if !args.iter().any(arg_special) => calls.push((o.file, args)),
            _ => return out,
        }
    }
    // A method may implement a trait or be overridden, whose signatures
    // would have to follow: only functions and static functions change.
    let def = a.hir.func(f);
    if !matches!(def.kind, dovy_hir::FuncKind::Free | dovy_hir::FuncKind::Static { .. }) {
        return out;
    }
    let positional = |args: &[SyntaxNode]| args.iter().take_while(|x| arg_name(x).is_none()).count();
    for (j, title) in [(i.wrapping_sub(1), "left"), (i + 1, "right")] {
        let Some(other) = params.get(j) else { continue };
        let (lo, hi) = (i.min(j), i.max(j));
        let mut edits: Vec<Edit> = vec![
            (file, param.text_range(), other.text().to_string()),
            (file, other.text_range(), param.text().to_string()),
        ];
        let mut ok = true;
        for (cf, args) in &calls {
            let n = positional(args);
            if hi < n {
                edits.push((*cf, args[lo].text_range(), args[hi].text().to_string()));
                edits.push((*cf, args[hi].text_range(), args[lo].text().to_string()));
            } else if lo < n {
                // Only the first is passed by position: name it.
                ok = false;
            }
        }
        if ok {
            out.push(Action {
                title: format!("Move the parameter `{pname}` {title}"),
                kind: "refactor.rewrite",
                problem: None,
                edits,
                preferred: false,
                class: None,
                tests: Vec::new(),
            });
        }
    }
    let read = def.body.as_ref().and_then(|b| {
        let k = i + usize::from(b.params.len() > params.len());
        b.params.get(k).copied()
    });
    let unused = read.is_some_and(|l| a.references(Target::Local(f, l)).all(|o| o.def));
    if unused {
        let mut edits: Vec<Edit> = vec![(file, without_item(&params, i), String::new())];
        for (cf, args) in &calls {
            let n = positional(args);
            let at =
                if i < n { Some(i) } else { args.iter().position(|x| arg_name(x).as_deref() == Some(pname.as_str())) };
            if let Some(k) = at {
                edits.push((*cf, without_item(args, k), String::new()));
            }
        }
        out.push(Action {
            title: format!("Remove the unused parameter `{pname}`"),
            kind: "refactor.rewrite",
            problem: None,
            edits,
            preferred: false,
            class: None,
            tests: Vec::new(),
        });
    }
    out
}

/// `range` without the blanks at its ends.
fn trim(text: &str, range: TextRange) -> TextRange {
    let (s, e): (usize, usize) = (range.start().into(), range.end().into());
    let piece = &text[s..e];
    let start = s + (piece.len() - piece.trim_start().len());
    let end = e - (piece.len() - piece.trim_end().len());
    TextRange::new(TextSize::from(start as u32), TextSize::from(end.max(start) as u32))
}
