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
//!
//! The `apply(target: TraitDecl)` of an annotation on traits runs here
//! whole: what it reports, and the class `target.implement { method ->
//! ... }` makes, which gives the trait's methods the bodies they lack.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange, TextSize};

use crate::collect::{child, initializer, name_of, written_type};
use crate::quote::{AnnText, Filler, TraitActs, TypeText, Val, literal, type_params, unparsed};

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
    /// The same of an annotation on traits.
    OnTrait(String, SyntaxNode),
    /// `= [A(...), B]`: what each part is written as.
    Composed(Vec<SyntaxNode>),
}

const ACTIONS: [&str; 2] = ["addNestedType", "addDeclaration"];

/// What the annotations generate.
#[derive(Default)]
pub(crate) struct Made {
    /// The files with the declarations written after them; nothing when
    /// there are none.
    pub files: Option<Vec<Parse>>,
    pub problems: Vec<Problem>,
    pub warnings: Vec<Problem>,
    pub declared: Vec<Declared>,
    pub places: Vec<Place>,
    /// What the prelude's annotations declare beside a type, which has a
    /// text of its own: `@Builder`.
    pub beside: Vec<Beside>,
}

/// The type an annotation of the prelude declares beside the type `on` of
/// `file`, for its use at `used`.
pub(crate) struct Beside {
    pub file: usize,
    pub on: String,
    pub used: TextRange,
    pub node: SyntaxNode,
}

/// Where a generated declaration is written in the text of `file`, and the
/// use of the annotation it comes from.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    file: usize,
    code: TextRange,
    used: TextRange,
    from: String,
}

/// Say what is wrong in a generated declaration at the annotation that
/// asked for it, since its code is in no file.
pub(crate) fn placed(places: &[Place], diags: &mut Vec<crate::Diagnostic>) {
    if places.is_empty() {
        return;
    }
    for d in diags.iter_mut() {
        if let Some(p) = places.iter().find(|p| p.file == d.file && p.code.contains_range(d.range)) {
            d.range = p.used;
            d.help.get_or_insert_with(|| p.from.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    diags.retain(|d| {
        let from = places.iter().any(|p| p.file == d.file && p.used == d.range);
        !from || seen.insert((d.file, d.range, d.message.clone()))
    });
}

/// The type of the parameter of an `apply` that runs on traits.
const TRAIT_DECL_TYPE: &str = "TraitDecl";

/// The files with the declarations their annotations generate written
/// after them.
pub(crate) fn with_declared(files: &[Parse]) -> Made {
    let mut made = Made::default();
    // The prelude is the last file, and `@Builder` its one annotation that
    // declares.
    let Some((prelude, own)) = files.split_last() else { return made };
    let named = |t: &str| {
        t.contains(TRAIT_DECL_TYPE)
            || ACTIONS.iter().any(|a| t.contains(a))
            || t.contains("@Builder")
            || t.contains("annotation ") && t.contains("Builder")
    };
    if !own.iter().any(|p| named(p.text())) && !prelude.text().contains("\n@Builder") {
        return made;
    }
    let makers = makers(files);
    if makers.iter().all(|m| matches!(m.act, Act::Composed(_))) {
        return made;
    }
    let annotations = std::rc::Rc::new(annotations(files, &makers));
    let mut out: Option<Vec<Parse>> = None;
    for (file, parse) in files.iter().enumerate() {
        let mut extra = String::new();
        for decl in
            parse.tree().decls().filter(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL | ENUM_DECL | TRAIT_DECL))
        {
            let Some((name, _)) = name_of(&decl) else { continue };
            let on = TypeText::new(name, &decl);
            for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
                let mut from = Vec::new();
                uses(&makers, file, &a, &[], 0, &mut from);
                for (m, args) in from {
                    let (target, block, of_trait) = match &m.act {
                        Act::Apply(target, block) => (target, block, false),
                        Act::OnTrait(target, block) => (target, block, true),
                        Act::Composed(_) => continue,
                    };
                    let of_enum = m.file == own.len() && decl.kind() == ENUM_DECL;
                    if of_trait != (decl.kind() == TRAIT_DECL) || of_enum {
                        continue;
                    }
                    let mut vars = vec![(target.clone(), Val::Type(on.clone()))];
                    vars.extend(args);
                    let mut f = Filler::new(vars);
                    f.annotations = annotations.clone();
                    let codes = if of_trait {
                        f.acts = Some(TraitActs { target: target.clone(), ..TraitActs::default() });
                        f.statements(block);
                        let acts = f.acts.take().unwrap_or_default();
                        for (range, warning, message) in acts.said {
                            let list = if warning { &mut made.warnings } else { &mut made.problems };
                            list.push((file, range, message));
                        }
                        acts.made
                    } else {
                        f.run(block, target, &ACTIONS)
                    };
                    // On a type, a problem elsewhere in the block is
                    // reported once the types are known, by
                    // `quote::generate`.
                    if let Some((range, message)) = f.failed.take()
                        && (of_trait || in_action(block, target, range))
                    {
                        made.problems.push((m.file, range, message));
                    }
                    for c in codes {
                        let nested = c.method == ACTIONS[0];
                        let parsed = dovy_syntax::parse(&c.text);
                        if !parsed.errors().is_empty() {
                            made.problems.push((m.file, c.at, unparsed(&parsed, &c.text)));
                            continue;
                        }
                        let named: Vec<SyntaxNode> = parsed.tree().decls().collect();
                        if m.file == own.len() {
                            if let Some(node) = named.into_iter().next() {
                                let used = a.text_range();
                                made.beside.push(Beside { file, on: on.name.clone(), used, node });
                                made.declared.push((file, m.name.clone(), format!("{}\n", c.text), on.name.clone()));
                            }
                            continue;
                        }
                        let types = |k| matches!(k, VALUE_DECL | CLASS_DECL | ENUM_DECL);
                        if nested && !named.iter().all(|d| types(d.kind())) {
                            made.problems.push((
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
                            format!("extend{} {} {{\n{}\n}}\n", type_params(&decl), on.whole(), lines.join("\n"))
                        } else {
                            format!("{}\n", c.text)
                        };
                        // After the line break that ends the file's text.
                        let start = parse.text().len() + 1 + extra.len() + 1;
                        let size = |n: usize| TextSize::new(n as u32);
                        made.places.push(Place {
                            file,
                            code: TextRange::new(size(start), size(start + code.len())),
                            used: a.text_range(),
                            from: format!(
                                "in the code `@{}` generates for `{}`, which `dovy expand` shows",
                                m.name, on.name
                            ),
                        });
                        extra.push_str(&format!("\n{code}"));
                        made.declared.push((file, m.name.clone(), code, on.name.clone()));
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
    made.files = out;
    made
}

/// Every annotation of `files`, when one of `makers` asks for another.
fn annotations(files: &[Parse], makers: &[Maker]) -> Vec<AnnText> {
    let asks = |m: &Maker| match &m.act {
        Act::Apply(_, block) | Act::OnTrait(_, block) => block.text().to_string().contains("annotation<"),
        Act::Composed(_) => false,
    };
    if !makers.iter().any(asks) {
        return Vec::new();
    }
    let value = |e: SyntaxNode| literal(&e).unwrap_or_else(|| Val::Code(e.text().to_string(), Vec::new()));
    files
        .iter()
        .filter(|p| p.text().contains("annotation "))
        .flat_map(|p| p.tree().decls().filter(|d| d.kind() == ANNOTATION_DECL).collect::<Vec<_>>())
        .filter_map(|d| {
            let params = params(&d).into_iter().map(|(n, e)| (n, e.map(value))).collect();
            name_of(&d).map(|(name, _)| AnnText { name, params })
        })
        .collect()
}

/// The parameters of an annotation, with their defaults.
fn params(decl: &SyntaxNode) -> Vec<(String, Option<SyntaxNode>)> {
    let fields = child(decl, HEADER).map(|h| h.children().filter(|n| n.kind() == FIELD).collect::<Vec<_>>());
    fields.unwrap_or_default().iter().filter_map(|f| name_of(f).map(|(n, _)| (n, initializer(f)))).collect()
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
            let params = params(&decl);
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
            let param = child(&fun, PARAM_LIST).and_then(|l| l.children().find(|p| p.kind() == PARAM));
            let of_trait = param.as_ref().and_then(written_type).is_some_and(|t| t.text() == TRAIT_DECL_TYPE);
            if !of_trait && !ACTIONS.iter().any(|a| fun.text().to_string().contains(a)) {
                continue;
            }
            let target = param.and_then(|p| name_of(&p));
            // `apply(target: TraitDecl) = target.implement { ... }`.
            if of_trait
                && let (Some((target, _)), Some(body)) = (&target, child(&fun, FUN_BODY))
                && child(&body, BLOCK).is_none()
            {
                out.push(Maker { file, name, params, act: Act::OnTrait(target.clone(), body) });
                continue;
            }
            let block = fun
                .children()
                .find(|n| n.kind() == BLOCK)
                .or_else(|| child(&fun, FUN_BODY).and_then(|b| b.children().find(|n| n.kind() == BLOCK)));
            if let (Some((target, _)), Some(block)) = (target, block) {
                let act = if of_trait { Act::OnTrait(target, block) } else { Act::Apply(target, block) };
                out.push(Maker { file, name, params, act });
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
    let given: Vec<SyntaxNode> =
        child(written, ARG_LIST).map(|l| l.children().filter(|a| a.kind() == ARG).collect()).unwrap_or_default();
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
        if let Some(v) = expr.as_ref().map(value).or_else(|| default.as_ref().map(value)) {
            args.push((p.clone(), v));
        }
    }
    match &m.act {
        Act::Apply(..) | Act::OnTrait(..) => out.push((m, args)),
        // A composed annotation that lists itself is reported elsewhere.
        Act::Composed(parts) if depth < 8 => {
            for p in parts {
                uses(makers, m.file, p, &args, depth + 1, out);
            }
        }
        Act::Composed(_) => {}
    }
}
