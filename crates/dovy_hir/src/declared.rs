// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The declarations an annotation generates beside the type it is written
//! on (chapter 13.9): `target.addNestedType(quote { ... })`, a type inside
//! it, and `target.addDeclaration(quote { ... })`, one of its package.
//!
//! A type has to be known before any signature names it, so these are made
//! from the syntax of the files alone, before anything is declared: their
//! code is written after the file of the type, nested types in an `extend`
//! block, and is then read as the rest of the file is. A declaration of
//! the same name written by hand in the file replaces the generated one.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::collect::{child, initializer, name_of};
use crate::quote::{Filler, TypeText, Val, literal, unparsed};

/// What `dovy expand` shows of a generated declaration: the file, the
/// annotation, and the code as it is written after the file.
pub(crate) type Declared = (usize, String, String, String);

/// A problem of the generation: the file, the place and what is wrong.
type Problem = (usize, TextRange, String);

/// An annotation that generates declarations, or a composed one.
struct Maker {
    file: usize,
    name: String,
    /// Its parameters with their defaults.
    params: Vec<(String, Option<SyntaxNode>)>,
    act: Act,
}

enum Act {
    /// The name of `apply`'s parameter, and its block.
    Apply(String, SyntaxNode),
    /// `= [A(...), B]`: what each part is written as.
    Composed(Vec<SyntaxNode>),
}

const ACTIONS: [&str; 2] = ["addNestedType", "addDeclaration"];

/// The files with the declarations their annotations generate written
/// after them; nothing when none does.
pub(crate) fn with_declared(files: &[Parse]) -> (Option<Vec<Parse>>, Vec<Problem>, Vec<Declared>) {
    let (mut problems, mut declared) = (Vec::new(), Vec::new());
    if !files.iter().any(|p| ACTIONS.iter().any(|a| p.text().contains(a))) {
        return (None, problems, declared);
    }
    let makers = makers(files);
    if !makers.iter().any(|m| matches!(m.act, Act::Apply(..))) {
        return (None, problems, declared);
    }
    let mut out: Option<Vec<Parse>> = None;
    for (file, parse) in files.iter().enumerate() {
        let mut extra = String::new();
        for decl in parse.tree().decls().filter(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL | ENUM_DECL)) {
            let Some((name, _)) = name_of(&decl) else { continue };
            let on = TypeText::new(name, &decl);
            for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
                let mut from = Vec::new();
                uses(&makers, file, &a, &[], 0, &mut from);
                for (m, args) in from {
                    let Act::Apply(target, block) = &m.act else { continue };
                    let mut vars = vec![(target.clone(), Val::Type(on.clone()))];
                    vars.extend(args);
                    let mut f = Filler::new(vars);
                    let made = f.run(block, target, &ACTIONS);
                    // A problem elsewhere in the block is reported once the
                    // types are known, by `quote::generate`.
                    if let Some((range, message)) = f.failed.take()
                        && in_action(block, target, range)
                    {
                        problems.push((m.file, range, message));
                    }
                    for c in made {
                        let nested = c.method == ACTIONS[0];
                        let parsed = dovy_syntax::parse(&c.text);
                        if !parsed.errors().is_empty() {
                            problems.push((m.file, c.at, unparsed(&parsed, &c.text)));
                            continue;
                        }
                        let named: Vec<SyntaxNode> = parsed.tree().decls().collect();
                        let types = |k| matches!(k, VALUE_DECL | CLASS_DECL | ENUM_DECL);
                        if nested && !named.iter().all(|d| types(d.kind())) {
                            problems.push((
                                m.file,
                                c.at,
                                "`addNestedType` takes the declaration of a class, a value or an enum".into(),
                            ));
                            continue;
                        }
                        let written = |name: &str| {
                            let here = |d: &SyntaxNode| name_of(d).is_some_and(|(n, _)| n == name);
                            if nested {
                                child(&decl, BODY).is_some_and(|b| b.children().any(|d| types(d.kind()) && here(&d)))
                            } else {
                                parse.tree().decls().any(|d| child(&d, RECEIVER).is_none() && here(&d))
                            }
                        };
                        if named.iter().filter_map(name_of).any(|(n, _)| written(&n)) {
                            continue;
                        }
                        let code = if nested {
                            let lines: Vec<String> = c
                                .text
                                .lines()
                                .map(|l| if l.is_empty() { String::new() } else { format!("    {l}") })
                                .collect();
                            let own = params_text(&decl);
                            format!("extend{own} {} {{\n{}\n}}\n", on.whole(), lines.join("\n"))
                        } else {
                            format!("{}\n", c.text)
                        };
                        extra.push_str(&format!("\n{code}"));
                        declared.push((file, m.name.clone(), code, on.name.clone()));
                    }
                }
            }
        }
        if !extra.is_empty() {
            // The file may not end with a line break.
            let edited = parse.edited(&[], &format!("\n{extra}"));
            out.get_or_insert_with(|| files.to_vec())[file] = edited;
        }
    }
    (out, problems, declared)
}

/// The type parameters of `decl` as written, `<T: Eq>`, or nothing.
fn params_text(decl: &SyntaxNode) -> String {
    child(decl, TYPE_PARAMS).map(|p| p.text().to_string().trim().to_string()).unwrap_or_default()
}

/// Whether `range` is inside a call of one of the actions here.
fn in_action(block: &SyntaxNode, target: &str, range: TextRange) -> bool {
    block.descendants().filter(|n| n.kind() == CALL_EXPR).any(|c| {
        c.text_range().contains_range(range)
            && c.children().next().is_some_and(|f| {
                let text = f.text().to_string();
                ACTIONS.iter().any(|a| text == format!("{target}.{a}"))
            })
    })
}

/// The annotations of `files` whose `apply` generates declarations, and
/// the composed ones, which may list them.
fn makers(files: &[Parse]) -> Vec<Maker> {
    let mut out = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        if !parse.text().contains("annotation ") {
            continue;
        }
        for decl in parse.tree().decls().filter(|d| d.kind() == ANNOTATION_DECL) {
            let Some((name, _)) = name_of(&decl) else { continue };
            let params = child(&decl, HEADER)
                .map(|h| {
                    let fields = h.children().filter(|n| n.kind() == FIELD);
                    fields.filter_map(|f| name_of(&f).map(|(n, _)| (n, initializer(&f)))).collect()
                })
                .unwrap_or_default();
            if let Some(list) = child(&decl, LIST_EXPR) {
                let parts = list.children().filter(|n| n.kind() == ANNOTATION).collect();
                out.push(Maker { file, name, params, act: Act::Composed(parts) });
                continue;
            }
            let Some(fun) =
                decl.descendants().find(|n| n.kind() == FUN_DECL && name_of(n).is_some_and(|(x, _)| x == "apply"))
            else {
                continue;
            };
            if !ACTIONS.iter().any(|a| fun.text().to_string().contains(a)) {
                continue;
            }
            let target = child(&fun, PARAM_LIST)
                .and_then(|l| l.children().find(|p| p.kind() == PARAM))
                .and_then(|p| name_of(&p));
            let block = fun
                .children()
                .find(|n| n.kind() == BLOCK)
                .or_else(|| child(&fun, FUN_BODY).and_then(|b| b.children().find(|n| n.kind() == BLOCK)));
            if let (Some((target, _)), Some(block)) = (target, block) {
                out.push(Maker { file, name, params, act: Act::Apply(target, block) });
            }
        }
    }
    out
}

/// The annotations that generate, reached from `written` (a use, or a part
/// of a composed annotation whose arguments are `outer`) in `file`, each
/// with the values of its parameters.
fn uses<'a>(
    makers: &'a [Maker],
    file: usize,
    written: &SyntaxNode,
    outer: &[(String, Val)],
    depth: usize,
    out: &mut Vec<(&'a Maker, Vec<(String, Val)>)>,
) {
    let Some(path) = child(written, PATH) else { return };
    let text = path.text().to_string();
    let name = text.trim().rsplit('.').next().unwrap_or("").to_string();
    // One of the file itself first: two packages may use the same name.
    let named: Vec<&Maker> = makers.iter().filter(|m| m.name == name).collect();
    let Some(m) = named.iter().find(|m| m.file == file).or(named.first()).copied() else { return };
    let given: Vec<SyntaxNode> = child(written, ARG_LIST)
        .map(|l| l.children().filter(|a| a.kind() == ARG).collect())
        .unwrap_or_default();
    let value = |e: &SyntaxNode| {
        literal(e).unwrap_or_else(|| {
            let text = e.text().to_string();
            // A parameter of the composed annotation, passed on.
            match outer.iter().find(|(n, _)| *n == text) {
                Some((_, v)) => v.clone(),
                None => Val::Code(text, Vec::new()),
            }
        })
    };
    let mut args = Vec::new();
    for (i, (p, default)) in m.params.iter().enumerate() {
        let by_name = given.iter().find(|a| child(a, NAME).is_some_and(|n| n.text() == p.as_str()));
        let by_place = given.get(i).filter(|a| child(a, NAME).is_none());
        let expr = by_name.or(by_place).and_then(|a| a.children().filter(|c| c.kind() != NAME).last());
        if let Some(v) = expr.as_ref().map(&value).or_else(|| default.as_ref().map(&value)) {
            args.push((p.clone(), v));
        }
    }
    match &m.act {
        Act::Apply(..) => out.push((m, args)),
        // A composed annotation that lists itself is reported elsewhere.
        Act::Composed(parts) if depth < 8 => {
            for p in parts {
                uses(makers, m.file, p, &args, depth + 1, out);
            }
        }
        Act::Composed(_) => {}
    }
}
