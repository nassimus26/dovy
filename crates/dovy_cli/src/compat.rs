// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --compatibility TAG` (chapter 33.5): what changed in a
//! package's public API since a version, each difference with a verdict.
//! `dovy release` refuses what is breaking without the version it needs.
//!
//! Two things are compared. The signatures, read from the syntax by
//! `api.rs`, with the annotations that promise something apart from the
//! rest. And what the checker infers of each public function's body: that
//! it may park, the locks it takes, and the order it takes them in. For
//! that, each version is checked from its source by a `dovy` of its own,
//! the old one in a temporary directory.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use dovy_hir::conds::{Set, Subject, ranks};
use dovy_hir::contracts::compat::{Answer, Question, Shape, Whole, implied, predicates};

use crate::api::{Decl, Fun, Surface};
use crate::probes::Probe;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Breaking,
    NotDecided,
    Note,
    Compatible,
}

impl Verdict {
    fn word(self) -> &'static str {
        match self {
            Verdict::Breaking => "breaking",
            Verdict::NotDecided => "not decided",
            Verdict::Note => "note",
            Verdict::Compatible => "compatible",
        }
    }
}

/// One difference between two versions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Change {
    pub verdict: Verdict,
    /// The declaration, as the surface names it: `json/Parser.parse`.
    pub name: String,
    pub what: String,
    /// What it means for who uses the package.
    pub effect: String,
}

fn change(verdict: Verdict, name: &str, what: impl Into<String>, effect: impl Into<String>) -> Change {
    Change { verdict, name: name.to_string(), what: what.into(), effect: effect.into() }
}

/// The annotations before a declaration, and the rest of its signature.
fn annotations(signature: &str) -> (Vec<&str>, &str) {
    let mut out = Vec::new();
    let mut rest = signature;
    while rest.starts_with("@ ") {
        let bytes = rest.as_bytes();
        // The name, dotted or not, then its arguments if it has some.
        let word = |from: usize| rest[from..].find(' ').map_or(rest.len(), |n| from + n);
        let mut end = word(2);
        while rest[end..].starts_with(" . ") {
            end = word(end + 3);
        }
        if rest[end..].starts_with(" (") {
            let (mut depth, mut quoted) = (0, false);
            let mut i = end + 1;
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' if quoted => i += 1,
                    b'"' => quoted = !quoted,
                    b'(' if !quoted => depth += 1,
                    b')' if !quoted => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            end = (i + 1).min(rest.len());
        }
        out.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    (out, rest)
}

/// An annotation as it is written: `@NoAlloc`, `@Deprecated(...)`.
fn shown(annotation: &str) -> String {
    let name = annotation[2..].split(" (").next().unwrap_or_default().replace(' ', "");
    if annotation.contains(" (") { format!("@{name}(...)") } else { format!("@{name}") }
}

/// The words of a signature up to its name's parameters, such as `open`.
fn has_word(signature: &str, word: &str) -> bool {
    annotations(signature).1.split(" (").next().unwrap_or_default().split(' ').any(|w| w == word)
}

/// Whether the declaration `path` belongs to is a `kind` in `of`.
fn inside(of: &Surface, path: &str, kind: &str) -> bool {
    let Some((owner, _)) = path.rsplit_once('.') else { return false };
    if of.sealed.contains(owner) && kind == "trait" {
        return false;
    }
    of.get(owner).is_some_and(|d| d.iter().any(|d| has_word(&d.signature, kind)))
}

/// Whether the type `path` is a member of has the annotation `name`.
fn type_has(of: &Surface, path: &str, name: &str) -> bool {
    let Some((owner, _)) = path.rsplit_once('.') else { return false };
    let has = |d: &Decl| annotations(&d.signature).0.iter().any(|a| a[2..] == *name);
    of.get(owner).is_some_and(|d| d.iter().any(has))
}

/// Whether a member of the type `path` is one of has the annotation `name`.
fn sibling_has(of: &Surface, path: &str, name: &str) -> bool {
    let Some((owner, _)) = path.rsplit_once('.') else { return false };
    let prefix = format!("{owner}.");
    let has = |d: &Decl| annotations(&d.signature).0.iter().any(|a| a[2..] == *name);
    of.iter().any(|(p, d)| p.starts_with(&prefix) && d.iter().any(has))
}

/// The promises of 11.6 and 33.1: what a marked function never does.
const MARKS: [(&str, &str); 4] =
    [("NoFail", "fails"), ("NoAlloc", "allocates"), ("NoSuspend", "parks"), ("NoCopy", "copies a buffer")];

/// What an annotation added or removed changes for callers, or `None` for
/// one whose meaning this comparison does not know.
fn annotated(old: &Surface, new: &Surface, path: &str, rest: &str, annotation: &str, added: bool) -> Option<Change> {
    use Verdict::{Breaking, Compatible};
    let name = annotation[2..].split(' ').next().unwrap_or_default();
    let written = shown(annotation);
    let what = if added { format!("is now `{written}`") } else { format!("is no longer `{written}`") };
    let verdict = |v: Verdict, effect: String| Some(change(v, path, what.clone(), effect));
    if let Some((_, does)) = MARKS.iter().find(|(m, _)| *m == name) {
        if !added {
            return verdict(Breaking, format!("a caller marked `{written}` stops compiling"));
        }
        if has_word(rest, "open") || inside(new, path, "trait") {
            return verdict(Breaking, format!("what implements or replaces it must now be `{written}` too"));
        }
        let buffer = ["List", "Map", "Set", "String"].iter().any(|t| rest.contains(&format!(": inout {t}")));
        if name == "NoCopy" && buffer {
            return verdict(Breaking, "the copy it made of a shared buffer is now made by its callers".into());
        }
        return verdict(Compatible, format!("it promises that it never {does}"));
    }
    match (name, added) {
        ("Deprecated", true) => verdict(Compatible, "its callers get a warning".into()),
        ("Deprecated", false) | ("Suppress" | "Cold" | "Inline" | "NoInline", _) => verdict(Compatible, String::new()),
        ("Live", true) => verdict(Breaking, "a call after the object was closed is now refused".into()),
        ("Live", false) | ("MustConsume", false) => verdict(Compatible, "nothing that compiled is refused".into()),
        ("MustConsume", true) => verdict(Breaking, "a caller that drops one stops compiling".into()),
        ("Consumes", false) if type_has(old, path, "MustConsume") => {
            verdict(Breaking, "a caller that relied on it to finish the object stops compiling".into())
        }
        ("Consumes", true) if sibling_has(new, path, "Live") => {
            verdict(Breaking, "a `@Live` method called after it is now refused".into())
        }
        ("Consumes", _) => verdict(Compatible, "nothing that compiled is refused".into()),
        _ => None,
    }
}

/// The annotations of a declaration, and its signature without them and
/// without its contract.
fn bare(d: &Decl) -> (Vec<&str>, &str) {
    let (found, rest) = annotations(&d.signature);
    (found, rest.strip_suffix(d.fun.written.as_str()).unwrap_or(rest))
}

/// The new declaration each old one became: the same one, or the one that
/// differs only by its annotations and its contract.
fn pairs<'a>(old: &'a [Decl], new: &'a [Decl]) -> Vec<(&'a Decl, Option<&'a Decl>)> {
    let mut left: Vec<&Decl> = new.iter().collect();
    let mut take = |same: &dyn Fn(&Decl) -> bool| left.iter().position(|d| same(d)).map(|i| left.remove(i));
    let mut out: Vec<(&Decl, Option<&Decl>)> =
        old.iter().map(|d| (d, take(&|n: &Decl| n.signature == d.signature))).collect();
    for (d, now) in &mut out {
        if now.is_none() {
            *now = take(&|n: &Decl| bare(n).1 == bare(d).1);
        }
    }
    out
}

/// A signature without the condition of a type.
fn unconditioned(signature: &str) -> &str {
    annotations(signature).1.split(" where ").next().unwrap_or_default()
}

/// The numbers the type a conditioned type is made of can hold, `it.count`
/// being one from 0 up: what a value of either version can be. `None` for
/// a type whose numbers the surface does not say.
fn held(of: &Surface, path: &str, signature: &str, depth: usize) -> Option<Set> {
    let base = unconditioned(signature).split_once(" = ")?.1;
    let end = |bits: u32| 1i128 << bits;
    Some(match base {
        "Int" | "i64" => Set::all(),
        "u64" => Set::between(0, i128::MAX),
        "i8" => Set::between(-end(7), end(7) - 1),
        "i16" => Set::between(-end(15), end(15) - 1),
        "i32" => Set::between(-end(31), end(31) - 1),
        "u8" => Set::between(0, end(8) - 1),
        "u16" => Set::between(0, end(16) - 1),
        "u32" => Set::between(0, end(32) - 1),
        "f64" | "f32" => ranks(),
        "String" => Set::between(0, i128::MAX),
        _ if ["List <", "Map <", "Set <"].iter().any(|t| base.starts_with(t)) => Set::between(0, i128::MAX),
        // Another type of the package, with a condition of its own or not.
        _ => {
            let package = path.rsplit_once('/').map_or(String::new(), |(p, _)| format!("{p}/"));
            let name = format!("{package}{}", base.split(" <").next()?);
            let first = of.parts.get(&name)?.alias.as_ref()?;
            if depth > 20 {
                return None;
            }
            let all = held(of, &name, &first.signature, depth + 1)?;
            if first.cond.is_empty() {
                all
            } else {
                all.intersect(&dovy_hir::conds::written(&first.cond, written_base(&first.signature))?.1)
            }
        }
    })
}

/// What the alias declared by `signature` names, as it is written.
fn written_base(signature: &str) -> &str {
    unconditioned(signature).split_once(" = ").map_or("", |b| b.1).trim()
}

/// A type whose condition changed and nothing else, or `None`. Callers
/// build its values and read them, so both conditions must mean the same.
/// Each is a set of numbers, and the least one that only one of them holds
/// is the witness 33.5's search finds first.
fn condition(old: &Surface, new: &Surface, path: &str, was: &Decl, is: &Decl) -> Option<Change> {
    use Verdict::{Breaking, Compatible, NotDecided};
    let ((a, _), (b, _)) = (annotations(&was.signature), annotations(&is.signature));
    if a != b || !has_word(&was.signature, "type") || unconditioned(&was.signature) != unconditioned(&is.signature) {
        return None;
    }
    let what = match (was.cond.as_str(), is.cond.as_str()) {
        (before, now) if before == now => return None,
        ("", now) => {
            return Some(change(
                Breaking,
                path,
                format!("now has a condition: `{now}`"),
                "a caller may pass any value",
            ));
        }
        (before, "") => {
            let effect = "a caller that relied on it is no longer promised it";
            return Some(change(Breaking, path, format!("no longer has the condition `{before}`"), effect));
        }
        (before, now) => format!("the condition changed from `{before}` to `{now}`"),
    };
    if !predicates(&was.cond).is_empty() || !predicates(&is.cond).is_empty() {
        let it = |of: &Surface, d: &Decl| whole(of, path, "it", written_base(&d.signature));
        let params = vec![it(old, was)];
        let q = Question { old: vec![was.cond.clone()], new: vec![is.cond.clone()], params, ..Question::default() };
        return Some(match (implied(&q, false), implied(&q, true)) {
            (Answer::Implied, Answer::Implied) => change(Compatible, path, what, "the two hold the same values"),
            (Answer::Witness(v), _) => {
                change(Breaking, path, what, format!("a caller that passes one with {} is now refused", places(&v)))
            }
            (_, Answer::Witness(v)) => {
                change(Breaking, path, what, format!("a caller can now be given one with {}", places(&v)))
            }
            _ => change(NotDecided, path, what, "whether the two mean the same is not decided"),
        });
    }
    let read = |d: &Decl| dovy_hir::conds::written(&d.cond, written_base(&d.signature));
    let bases = held(old, path, &was.signature, 0).zip(held(new, path, &is.signature, 0));
    let (Some((s, before)), Some((t, now)), Some((p, q))) = (read(was), read(is), bases) else {
        return Some(change(NotDecided, path, what, "whether the two mean the same is not decided"));
    };
    let (before, now) = (before.intersect(&p), now.intersect(&q));
    if s != t || s == Subject::Float && before != now {
        return Some(change(NotDecided, path, what, "whether the two mean the same is not decided"));
    }
    let only = |a: &Set, b: &Set| {
        let least = a.intersect(&b.complement()).ends()?.0;
        let n = if Set::all().ends()?.0 == least { i128::from(i64::MIN) } else { least };
        Some(match s {
            Subject::Count => format!("a list whose `count` is {n}"),
            Subject::Bytes => format!("a string whose `byteCount` is {n}"),
            _ => n.to_string(),
        })
    };
    let effect = match (only(&before, &now), only(&now, &before)) {
        (Some(v), _) => format!("a caller that passes {v} compiled and is now refused"),
        (_, Some(v)) => format!("a caller can now be given {v}, which the old condition refused"),
        _ => return Some(change(Compatible, path, what, "the two hold the same values")),
    };
    Some(change(Breaking, path, what, effect))
}

/// The type written `ty` as a clause compares it: what it is made of, and
/// the conditions on the way there.
fn whole(of: &Surface, path: &str, name: &str, ty: &str) -> Whole {
    let (inout, ty) = ty.strip_prefix("inout ").map_or((false, ty), |ty| (true, ty));
    let mut out = Whole { name: name.into(), base: ty.into(), conds: Vec::new(), inout };
    let package = package(path);
    for _ in 0..20 {
        // `() -> Int ?` gives an `Int?`, and is not null itself.
        if out.base.ends_with(" ?") && !(out.base.starts_with('(') && out.base.contains("->")) {
            out.base = "?".into();
            break;
        }
        let head = out.base.split(" <").next().unwrap_or_default().to_string();
        let Some(alias) = of.parts.get(&format!("{package}{head}")).and_then(|p| p.alias.as_ref()) else {
            out.base = head;
            break;
        };
        if !alias.cond.is_empty() {
            out.conds.push(alias.cond.clone());
        }
        out.base = unconditioned(&alias.signature).split_once(" = ").map_or("", |b| b.1).to_string();
    }
    out
}

/// The package of a declaration, `json/` for `json/Point.x`.
fn package(path: &str) -> String {
    path.rsplit_once('/').map_or(String::new(), |(p, _)| format!("{p}/"))
}

/// The types of the package with fields that a clause reaches from these.
fn shapes<'a>(of: &Surface, path: &str, from: impl Iterator<Item = &'a Whole>) -> Vec<Shape> {
    let mut left: Vec<String> = from.map(|w| w.base.clone()).collect();
    let mut out: Vec<Shape> = Vec::new();
    while let Some(name) = left.pop() {
        let part = of.parts.get(&format!("{}{name}", package(path)));
        let Some(part) = part.filter(|p| !p.fields.is_empty() && !out.iter().any(|s| s.name == name)) else {
            continue;
        };
        let fields: Vec<Whole> = part.fields.iter().map(|(n, t)| whole(of, path, n, t)).collect();
        left.extend(fields.iter().map(|w| w.base.clone()));
        out.push(Shape { name, fields });
    }
    out
}

/// The object of a method or an extension, which a clause names as `self`.
fn object(of: &Surface, path: &str, d: &Decl) -> Option<Whole> {
    let (owner, _) = path.rsplit_once('/').map_or(path, |(_, p)| p).rsplit_once('.')?;
    let ty = owner.replace('<', " <");
    (!inside(of, path, "trait")).then(|| Whole { inout: has_word(bare(d).1, "mut"), ..whole(of, path, "self", &ty) })
}

/// What each place of a witness holds.
fn places(found: &[(String, String)]) -> String {
    let all: Vec<String> = found.iter().map(|(p, v)| format!("`{p}` = {v}")).collect();
    if all.is_empty() { "any values".to_string() } else { all.join(" and ") }
}

/// What a changed `requires` or `ensures` means (33.5).
fn contracts(old: &Surface, new: &Surface, path: &str, was: &Decl, is: &Decl) -> Vec<Change> {
    use Verdict::{Breaking, Compatible, NotDecided};
    let mut out = Vec::new();
    // Those who implement or replace it must meet it as well.
    let held = has_word(bare(was).1, "open") || inside(old, path, "trait");
    for ensures in [false, true] {
        let clauses = |f: &Fun| if ensures { f.ensures.clone() } else { f.requires.clone() };
        let (before, now) = (clauses(&was.fun), clauses(&is.fun));
        if before == now {
            continue;
        }
        let verb = if ensures { "ensures" } else { "requires" };
        let shown = |all: &[String]| all.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ");
        let what = match (before.as_slice(), now.as_slice()) {
            ([], now) => format!("now {verb} {}", shown(now)),
            (before, []) => format!("no longer {verb} {}", shown(before)),
            (before, now) => format!("what it {verb} changed from {} to {}", shown(before), shown(now)),
        };
        let params: Vec<Whole> = was.fun.params.iter().map(|(n, t)| whole(old, path, n, t)).collect();
        let params: Vec<Whole> = params.into_iter().chain(object(old, path, was)).collect();
        let result = ensures.then(|| whole(new, path, "result", &is.fun.ret));
        let question = Question {
            old: before,
            new: now,
            assumed: if ensures { was.fun.requires.clone() } else { Vec::new() },
            shapes: shapes(old, path, params.iter().chain(&result)),
            params,
            ensures,
            result,
        };
        let at = places;
        // Callers rely on the old `requires` and `ensures`.
        let callers = implied(&question, ensures);
        let (verdict, effect) = match (&callers, held.then(|| implied(&question, !ensures))) {
            (Answer::Witness(v), _) if ensures => {
                (Breaking, format!("a caller can now see {}, which it ruled out", at(v)))
            }
            (Answer::Witness(v), _) => (Breaking, format!("a call with {} was accepted and is now refused", at(v))),
            (_, Some(Answer::Witness(v))) if ensures => {
                (Breaking, format!("what implements or replaces it could give {}, and no longer can", at(&v)))
            }
            (_, Some(Answer::Witness(v))) => {
                (Breaking, format!("what implements or replaces it can now be called with {}", at(&v)))
            }
            (Answer::Implied, None | Some(Answer::Implied)) if ensures => {
                (Compatible, "everything it promised still holds".into())
            }
            (Answer::Implied, None | Some(Answer::Implied)) => {
                (Compatible, "every call it accepted is still accepted".into())
            }
            _ if ensures => (NotDecided, "whether everything it promised still holds is not decided".into()),
            _ => (NotDecided, "whether every call it accepted is still accepted is not decided".into()),
        };
        out.push(change(verdict, path, what, effect));
    }
    out
}

/// The type and the trait of an implementation in an `extend` block, which
/// the surface names `json/Point: Show`.
fn implements(path: &str) -> Option<(&str, &str)> {
    path.split_once(": ")
}

/// The aliases that are not public and that a public declaration names, or
/// another of them does: a caller passes and is given their values. And the
/// predicates (32.7) of the conditions and of the contracts a caller meets.
fn reached(of: &Surface) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut aliases, mut called) = (BTreeSet::new(), BTreeSet::new());
    let mut left: Vec<(String, &Decl)> =
        of.iter().flat_map(|(path, all)| all.iter().map(move |d| (package(path), d))).collect();
    while let Some((package, d)) = left.pop() {
        let words: Vec<&str> = d.signature.split(' ').collect();
        for (i, w) in words.iter().enumerate().filter(|(i, _)| *i == 0 || words[i - 1] != ".") {
            let path = format!("{package}{w}");
            let alias = of.parts.get(&path).and_then(|p| p.alias.as_ref());
            if let Some(alias) = alias.filter(|_| i > 0 && !of.contains_key(&path) && aliases.insert(path.clone())) {
                left.push((package.clone(), alias));
            }
        }
        let clauses = d.fun.requires.iter().chain(&d.fun.ensures).chain((!d.cond.is_empty()).then_some(&d.cond));
        for name in clauses.flat_map(|c| predicates(c)) {
            let path = if name.contains('.') { name.replace('.', "/") } else { format!("{package}{name}") };
            called.extend(of.parts.contains_key(&path).then_some(path));
        }
    }
    (aliases, called)
}

/// The words of the function `path` and of those of its package it names.
fn written(of: &Surface, path: &str) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let mut left = vec![path.to_string()];
    while let Some(path) = left.pop() {
        let Some(part) = of.parts.get(&path).filter(|p| !p.words.is_empty() && !out.contains_key(&path)) else {
            continue;
        };
        left.extend(part.words.iter().map(|w| format!("{}{w}", package(&path))));
        out.insert(path, part.words.clone());
    }
    out
}

/// What changed in what the public declarations are made from.
fn behind(old: &Surface, new: &Surface) -> Vec<Change> {
    let mut out = Vec::new();
    let ((a, p), (b, q)) = (reached(old), reached(new));
    for path in &a {
        let alias = |of: &Surface| of.parts.get(path).and_then(|p| p.alias.clone());
        // One that was made public is as reached as before.
        let (Some(was), Some(is)) = (alias(old), alias(new).filter(|_| b.contains(path) || new.contains_key(path)))
        else {
            continue;
        };
        if was.signature != is.signature {
            let changed = || {
                let what = format!("`{}` is now `{}`", was.signature, is.signature);
                change(Verdict::Breaking, path, what, "")
            };
            out.push(condition(old, new, path, &was, &is).unwrap_or_else(changed));
        }
    }
    for path in p.intersection(&q).filter(|p| written(old, p) != written(new, p)) {
        let effect = "whether the condition still means the same is not decided";
        out.push(change(Verdict::NotDecided, path, "a condition calls it, and what it does may have changed", effect));
    }
    out
}

/// A type that is not public, found from a declaration that names it.
struct Behind {
    /// Its key in [`Surface::types`].
    key: (String, String),
    /// The public declaration it is reached through.
    through: String,
    /// A trait that types of other packages implement: a public trait
    /// extends it.
    implemented: bool,
}

/// The types that are not public and whose values a caller can hold: what a
/// public function gives, a public field holds or a public type extends,
/// and what those give in turn. By their paths.
fn hidden(of: &Surface) -> BTreeMap<String, Behind> {
    let mut out: BTreeMap<String, Behind> = BTreeMap::new();
    let mut left: Vec<(String, &Decl, String, bool)> = Vec::new();
    for (path, d) in of.iter().flat_map(|(path, all)| all.iter().map(move |d| (path, d))) {
        left.push((path.clone(), d, path.clone(), has_word(&d.signature, "trait")));
    }
    left.reverse();
    while let Some((path, d, through, extends)) = left.pop() {
        for (i, w) in d.given.iter().enumerate().filter(|(i, _)| *i == 0 || d.given[i - 1] != ".") {
            // `json/Outer.Inner.f` sees the types of `Inner`, of `Outer` and
            // of the package.
            let mut scope = path.as_str();
            let key = loop {
                let (outer, dot) = match scope.rfind(['.', '/']) {
                    Some(at) => (&scope[..at], &scope[at..=at]),
                    None => ("", ""),
                };
                let name = format!("{outer}{dot}{w}");
                let own = (name.clone(), d.file.clone());
                let other = || of.types.keys().find(|(p, _)| *p == name).cloned();
                if let Some(key) = of.types.contains_key(&own).then_some(own).or_else(other) {
                    break Some(key);
                }
                if dot != "." {
                    break None;
                }
                scope = outer;
            };
            let Some(key) = key.filter(|(p, _)| !of.contains_key(p)) else { continue };
            // The first word of an alias is `type`, and its name the second.
            if key.0 == path && i < 3 {
                continue;
            }
            let known = out.get(&key.0);
            if known.is_some_and(|k| k.implemented || !extends) {
                continue;
            }
            let all = &of.types[&key];
            for (p, d) in all {
                left.push((p.clone(), d, through.clone(), extends && *p == key.0));
            }
            out.insert(key.0.clone(), Behind { key, through: through.clone(), implemented: extends });
        }
    }
    out
}

/// The two surfaces with, in each, the types that are not public and that a
/// caller of the old one holds, and what each of those is reached through.
pub fn whole_surfaces(old: &Surface, new: &Surface) -> (Surface, Surface, BTreeMap<String, String>) {
    let (mut a, mut b, mut through) = (old.clone(), new.clone(), BTreeMap::new());
    let now = hidden(new);
    for (path, found) in hidden(old) {
        // One that is no longer reached was told where it was named.
        let key = match now.get(&path) {
            Some(b) => b.key.clone(),
            None if new.contains_key(&path) => match new.types.keys().find(|(p, _)| *p == path) {
                Some(key) => key.clone(),
                None => continue,
            },
            None => continue,
        };
        let open = found.implemented && now.get(&path).is_none_or(|n| n.implemented);
        for (surface, all) in [(&mut a, &old.types[&found.key]), (&mut b, &new.types[&key])] {
            surface.retain(|p, _| *p != path && !p.strip_prefix(&path).is_some_and(|rest| rest.starts_with('.')));
            for (p, d) in all {
                let is_trait = has_word(&all[0].1.signature, "trait");
                let required = d.required && open;
                surface.entry(p.clone()).or_default().push(Decl { required, ..d.clone() });
                if is_trait && !open {
                    surface.sealed.insert(path.clone());
                }
            }
        }
        through.insert(path, found.through);
    }
    for all in a.values_mut().chain(b.values_mut()) {
        all.sort();
    }
    (a, b, through)
}

/// The differences of the signatures.
pub fn signatures(old: &Surface, new: &Surface) -> Vec<Change> {
    let (a, b, through) = whole_surfaces(old, new);
    let mut out = declared(&a, &b);
    for c in out.iter_mut().filter(|c| c.effect.is_empty() && c.verdict != Verdict::Compatible) {
        let mut at = c.name.as_str();
        while let Some((owner, _)) = at.rsplit_once('.').filter(|_| !through.contains_key(at)) {
            at = owner;
        }
        if let Some(from) = through.get(at) {
            c.effect = format!("callers have it through `{from}`");
        }
    }
    out
}

fn declared(old: &Surface, new: &Surface) -> Vec<Change> {
    use Verdict::{Breaking, Compatible, Note};
    let mut out = behind(old, new);
    let gone = |o: &str, of: &Surface, from: &Surface| from.contains_key(o) && !of.contains_key(o);
    let owner_gone = |path: &str, of: &Surface, from: &Surface| match implements(path) {
        // An implementation goes with its type and with its trait.
        Some((ty, tr)) => {
            let package = ty.rsplit_once('/').map_or(String::new(), |(p, _)| format!("{p}/"));
            let head = |t: &str| t.split('<').next().unwrap_or_default().to_string();
            gone(&head(ty), of, from) || gone(&format!("{package}{}", head(tr)), of, from)
        }
        None => path.rsplit_once('.').is_some_and(|(o, _)| gone(o, of, from)),
    };
    for (path, decls) in old.iter() {
        let Some(now) = new.get(path) else {
            // The members of a removed type go with it.
            if !owner_gone(path, new, old) {
                out.push(match implements(path) {
                    Some((ty, tr)) => change(
                        Breaking,
                        ty,
                        format!("no longer implements `{tr}`"),
                        format!("what uses one as `{tr}` stops compiling"),
                    ),
                    None => change(Breaking, path, "removed", ""),
                });
            }
            continue;
        };
        for (was, is) in pairs(decls, now) {
            let changed = || {
                let is = if now.len() == 1 { format!(" is now `{}`", now[0].signature) } else { " is gone".into() };
                change(Breaking, path, format!("`{}`{is}", was.signature), "")
            };
            let Some(is) = is else {
                let one = (decls.len() == 1 && now.len() == 1).then(|| condition(old, new, path, was, &now[0]));
                out.push(one.flatten().unwrap_or_else(changed));
                continue;
            };
            let ((a, rest), (b, _)) = (bare(was), bare(is));
            let gone = a.iter().filter(|x| !b.contains(x)).map(|x| (*x, false));
            let come = b.iter().filter(|x| !a.contains(x)).map(|x| (*x, true));
            let found: Option<Vec<Change>> =
                gone.chain(come).map(|(x, added)| annotated(old, new, path, rest, x, added)).collect();
            out.extend(found.unwrap_or_else(|| vec![changed()]));
            if is.required && !was.required {
                out.push(change(Breaking, path, "no longer has a body", "what implements the trait must now have it"));
            }
            if was.required && !is.required {
                out.push(change(
                    Breaking,
                    path,
                    "now has a body",
                    "what implements the trait must now write `override`",
                ));
            }
            out.extend(contracts(old, new, path, was, is));
        }
    }
    for (path, decls) in new.iter() {
        if owner_gone(path, old, new) {
            continue;
        }
        let before = old.get(path).map_or(&[][..], Vec::as_slice);
        // One that took the place of a changed declaration was told there.
        let known: Vec<&Decl> = pairs(before, decls).into_iter().filter_map(|(_, n)| n).collect();
        if before.len() > known.len() && decls.len() == 1 {
            continue;
        }
        for d in decls.iter().filter(|d| !known.iter().any(|k| std::ptr::eq(*k, *d))) {
            out.push(if let Some((ty, tr)) = implements(path) {
                change(Compatible, ty, format!("now implements `{tr}`"), "")
            } else if d.required {
                change(Breaking, path, "added to a trait, with no body", "what implements the trait must now have it")
            } else if inside(new, path, "enum") && !has_word(&d.signature, "fun") {
                change(Note, path, "added", "a `match` that names every case, with no `else`, stops compiling")
            } else {
                change(Compatible, path, "added", "")
            });
        }
    }
    out
}

/// What the checker infers of a function's body.
#[derive(Debug, Default, Clone)]
pub struct Summary {
    /// The path to what parks, if it may.
    parks: Option<String>,
    /// The parameters it parks as.
    params: BTreeSet<String>,
    /// Each class whose lock it takes, with the path.
    locks: BTreeMap<String, String>,
    /// What is said of allocating and of failing, where the program holds
    /// code of the function, and of copying a buffer: `may fail: PATH`,
    /// `fails as `f` does`, `never fails`. In the order of [`DOES`].
    does: [Option<String>; 3],
}

/// The marks that refuse each thing of `Summary::does`, and how a line
/// about it starts.
const DOES: [(&str, [&str; 3]); 3] = [
    ("NoAlloc", ["may allocate", "never allocates", "allocates "]),
    ("NoFail", ["may fail", "never fails", "fails "]),
    ("NoCopy", ["may copy", "never copies", "copies "]),
];

/// The summaries of a package: its functions, by file and by where their
/// names start, and the locks taken while another is held.
#[derive(Debug, Default)]
pub struct Summaries {
    funcs: BTreeMap<(String, usize), Summary>,
    /// What each probe that compiled does, by its number.
    probes: BTreeMap<usize, Summary>,
    /// The probes could not be asked.
    unasked: bool,
    orders: BTreeMap<(String, String), String>,
}

impl Summaries {
    /// What `dovy check --summaries` prints.
    pub fn read(text: &str) -> Summaries {
        let mut out = Summaries::default();
        let mut at = Summary::default();
        let mut key = None;
        let mut probe = None;
        for line in text.lines() {
            let words: Vec<&str> = line.split('\t').collect();
            match words[..] {
                ["probe", n] => {
                    out.keep(key.take(), probe.take(), std::mem::take(&mut at));
                    probe = n.parse().ok();
                }
                ["fun", file, start] => {
                    out.keep(key.take(), probe.take(), std::mem::take(&mut at));
                    key = Some((file.to_string(), start.parse().unwrap_or(0)));
                }
                ["parks", path] => at.parks = Some(path.to_string()),
                ["as", param] => {
                    at.params.insert(param.to_string());
                }
                ["lock", class, path] => {
                    at.locks.insert(class.to_string(), path.to_string());
                }
                ["does", said] => {
                    let starts = |w: &&str| said.starts_with(*w);
                    let of = DOES.iter().position(|(_, words)| words.iter().any(starts));
                    if let Some(of) = of {
                        at.does[of] = Some(said.to_string());
                    }
                }
                ["order", from, to, how] => {
                    out.orders.entry((from.to_string(), to.to_string())).or_insert_with(|| how.to_string());
                }
                _ => {}
            }
        }
        out.keep(key, probe, at);
        out
    }

    /// Several functions start at one name: a class and what is made for it.
    fn keep(&mut self, key: Option<(String, usize)>, probe: Option<usize>, one: Summary) {
        let all = match (key, probe) {
            (Some(key), _) => self.funcs.entry(key).or_default(),
            (None, Some(n)) => self.probes.entry(n).or_default(),
            (None, None) => return,
        };
        all.parks = all.parks.take().or(one.parks);
        all.params.extend(one.params);
        for (class, path) in one.locks {
            all.locks.entry(class).or_insert(path);
        }
        for (to, said) in all.does.iter_mut().zip(one.does) {
            if to.is_none() || said.as_ref().is_some_and(|s| s.starts_with("may ")) {
                *to = said.or(to.take());
            }
        }
    }

    fn of(&self, d: &Decl) -> Option<&Summary> {
        self.funcs.get(&(d.file.clone(), d.start))
    }

    fn classes(&self) -> BTreeSet<&str> {
        let locks = self.funcs.values().flat_map(|s| s.locks.keys());
        locks.chain(self.orders.keys().flat_map(|(a, b)| [a, b])).map(String::as_str).collect()
    }
}

/// The differences of what the public functions do.
pub fn inferred(old: (&Surface, &Summaries), new: (&Surface, &Summaries)) -> Vec<Change> {
    use Verdict::{Breaking, Compatible, Note};
    let mut out = Vec::new();
    for (path, decls) in old.0.iter() {
        let Some(now) = new.0.get(path) else { continue };
        for (was, is) in pairs(decls, now) {
            let marked = |m: &str| annotations(&was.signature).0.iter().any(|a| a[2..] == *m);
            let Some((was, is)) = is.and_then(|is| Some((old.1.of(was)?, new.1.of(is)?))) else { continue };
            let held = "a caller that holds a lock, or is marked `@NoSuspend`, stops compiling";
            match (&was.parks, &is.parks) {
                (None, Some(by)) => out.push(change(Breaking, path, format!("may now park: {by}"), held)),
                (Some(_), None) => out.push(change(Compatible, path, "no longer parks by itself", "")),
                (None, None) => {
                    for p in is.params.difference(&was.params) {
                        out.push(change(Breaking, path, format!("now parks as `{p}` does"), held));
                    }
                }
                _ => {}
            }
            for (class, by) in is.locks.iter().filter(|(c, _)| !was.locks.contains_key(*c)) {
                let what = format!("now takes the lock of `{class}`: {by}");
                out.push(change(Breaking, path, what, "a caller's own locks can now form a cycle with it"));
            }
            for class in was.locks.keys().filter(|c| !is.locks.contains_key(*c)) {
                out.push(change(Compatible, path, format!("no longer takes the lock of `{class}`"), ""));
            }
            // A mark that is gone was told with the annotations.
            for (((mark, _), before), after) in DOES.iter().zip(&was.does).zip(&is.does) {
                let (Some(before), Some(after)) = (before, after) else { continue };
                let more = |s: &str| if s.starts_with("may ") { 2 } else { usize::from(!s.starts_with("never ")) };
                if more(after) > more(before) && !marked(mark) {
                    let what = after.strip_prefix("may ").map_or(format!("now {after}"), |s| format!("may now {s}"));
                    out.push(change(Note, path, what, format!("a caller marked `@{mark}` stops compiling")));
                }
            }
        }
    }
    // Between two locks the old version had: a new lock was told above.
    let had = old.1.classes();
    for ((from, to), how) in &new.1.orders {
        if !old.1.orders.contains_key(&(from.clone(), to.clone()))
            && had.contains(from.as_str())
            && had.contains(to.as_str())
        {
            out.push(change(
                Breaking,
                to,
                format!("its lock is now taken while that of `{from}` is held: {how}"),
                "a caller that takes them the other way round now has a cycle",
            ));
        }
    }
    out
}

/// The summaries the checker wrote, with each file's number replaced by its
/// path under `src/`. Tests are left out.
pub fn with_paths(text: &str, unit: &crate::project::Unit) -> String {
    let src = unit.root.as_ref().map(|r| std::path::absolute(r.join("src")).unwrap_or_else(|_| r.join("src")));
    let path = |n: &str, start: &str| {
        let file = unit.files.get(n.parse::<usize>().ok()?)?;
        // What is made for an enum stands at its name.
        if file.text.get(..start.parse().ok()?)?.trim_end().ends_with("enum") {
            return None;
        }
        Some(file.path.strip_prefix(src.as_ref()?).ok()?.to_string_lossy().replace('\\', "/"))
    };
    let mut out = String::new();
    let mut kept = true;
    for line in text.lines() {
        let words: Vec<&str> = line.split('\t').collect();
        if let ["fun", file, start] = words[..] {
            let path = path(file, start);
            kept = path.is_some();
            if let Some(path) = path {
                out += &format!("fun\t{path}\t{start}\n");
            }
        } else if words[0] == "probe" {
            kept = true;
            out += &format!("{line}\n");
        } else if kept || words[0] == "order" {
            out += &format!("{line}\n");
        }
    }
    out
}

/// The summaries of the project at `root`, from a `dovy` that checks it
/// with `probes`: those that do not compile are left out, then tried again
/// without them.
fn summaries(root: &Path, files: &[(String, String)], probes: &[Probe]) -> Result<Summaries, String> {
    let mut left: Vec<usize> = (0..probes.len()).collect();
    // The checker finds what is wrong in rounds, the types first.
    for _ in 0..8 {
        if left.is_empty() {
            break;
        }
        let (dir, lines) = crate::probes::write(files, probes, &left)?;
        let refused = match checked(root, Some(dir.path()))? {
            Ok(found) => return Ok(found),
            Err(said) => crate::probes::refused(&said, &lines),
        };
        if refused.is_empty() {
            break;
        }
        left.retain(|n| !refused.contains(n));
    }
    let unasked = !left.is_empty();
    checked(root, None)?.map(|found| Summaries { unasked, ..found }).map_err(|said| {
        said.lines().find_map(|l| l.strip_prefix("error: ")).unwrap_or("`dovy check` failed").to_string()
    })
}

/// What `dovy check --summaries` says, or its errors.
fn checked(root: &Path, probes: Option<&Path>) -> Result<Result<Summaries, String>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the running `dovy`: {e}"))?;
    let mut run = Command::new(exe);
    if crate::OFFLINE.get() == Some(&true) {
        run.arg("--offline");
    }
    match probes {
        Some(dir) => run.env(crate::probes::PLACE, dir),
        None => run.env_remove(crate::probes::PLACE),
    };
    let out = run.args(["check", "--summaries"]).env("NO_COLOR", "1").current_dir(root).output();
    let out = out.map_err(|e| format!("cannot run `dovy check`: {e}"))?;
    Ok(if out.status.success() {
        Ok(Summaries::read(&String::from_utf8_lossy(&out.stdout)))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    })
}

/// The differences of what a caller can do with the values it holds, and of
/// what each of these does where no call is written: letting go of one,
/// showing one, comparing two.
fn holding(probes: &[Probe], old: &Summaries, new: &Summaries) -> Vec<Change> {
    use Verdict::{Breaking, Note};
    let mut out: Vec<Change> = Vec::new();
    // What letting go of a type runs is told once, at the type.
    let mut told: BTreeSet<String> = BTreeSet::new();
    let tail = |by: &str| by.split_once(" → ").map_or(by, |(_, rest)| rest).to_string();
    for (n, p) in probes.iter().enumerate() {
        let Some(was) = old.probes.get(&n) else { continue };
        let Some(is) = new.probes.get(&n) else {
            out.push(change(Breaking, &p.name, p.kind.refused(), "a caller that does it stops compiling"));
            continue;
        };
        let does = p.does();
        let held = "a caller that holds a lock, or is marked `@NoSuspend`, stops compiling";
        if let (None, Some(by)) = (&was.parks, &is.parks)
            && told.insert(tail(by))
        {
            out.push(change(Breaking, &p.name, format!("{does} may now park: {}", tail(by)), held));
        }
        for (class, by) in is.locks.iter().filter(|(c, _)| !was.locks.contains_key(*c)) {
            let what = format!("{does} now takes the lock of `{class}`: {}", tail(by));
            out.push(change(Breaking, &p.name, what, "a caller's own locks can now form a cycle with it"));
        }
        // Whether it copies is known of what is written alone.
        for (((mark, _), before), after) in DOES.iter().zip(&was.does).zip(&is.does).take(2) {
            let may = |s: &Option<String>| s.as_ref().and_then(|s| s.strip_prefix("may ").map(str::to_string));
            if let (false, Some(what)) = (may(before).is_some(), may(after)) {
                let (verb, by) = what.split_once(": ").unwrap_or((&what, ""));
                if told.insert(format!("{verb}: {}", tail(by))) {
                    let what = format!("{does} may now {verb}: {}", tail(by));
                    out.push(change(Note, &p.name, what, format!("a caller marked `@{mark}` stops compiling")));
                }
            }
        }
    }
    out
}

/// The differences between the package at `root`, named `name`, and its
/// version at `tag` in the repository at `work`, the worst first.
pub fn compare(root: &Path, work: &Path, dir: &str, tag: &str, name: &str) -> Result<Vec<Change>, String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("cannot make a temporary directory: {e}"))?;
    crate::publish::extract(work, tag, tmp.path())?;
    let before = tmp.path().join("work").join(dir);
    if !before.join("dovy.toml").is_file() {
        let place = if dir.is_empty() { String::new() } else { format!(" in `{dir}`") };
        return Err(format!("`{tag}` has no dovy.toml{place}"));
    }
    let sources = |root: &Path| crate::publish::local_sources(&root.join("src"));
    let (first, last) = (sources(&before)?, sources(root)?);
    let (old, new) = (crate::api::surface(&first), crate::api::surface(&last));
    let mut out = signatures(&old, &new);
    let (old, new, _) = whole_surfaces(&old, &new);
    let (a, b) = crate::probes::of(&old, &new);
    let (was, is) = std::thread::scope(|s| {
        let was = s.spawn(|| summaries(&before, &first, &a));
        let is = summaries(root, &last, &b);
        (was.join().unwrap_or_else(|_| Err("the check stopped".into())), is)
    });
    let is = is.map_err(|e| format!("the project does not compile, so what it does cannot be compared: {e}"))?;
    match was {
        Ok(was) => {
            out.extend(inferred((&old, &was), (&new, &is)));
            if was.unasked || is.unasked {
                let what = "whether what a caller does with its values changed: this could not be asked";
                out.push(change(Verdict::NotDecided, name, what, ""));
            } else {
                out.extend(holding(&a, &was, &is));
            }
        }
        Err(e) => out.push(change(
            Verdict::NotDecided,
            name,
            format!("whether its functions newly park or take a lock: {tag} does not compile here"),
            e,
        )),
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// A change as the report shows it.
pub fn line(c: &Change) -> String {
    let effect = if c.effect.is_empty() { String::new() } else { format!("\n{:13}{}", "", c.effect) };
    format!("{:<13}{}: {}{effect}\n", c.verdict.word(), c.name, c.what)
}

/// The whole report. `last` is the version compared with, when the tag
/// names one.
pub fn report(changes: &[Change], tag: &str, last: Option<&dovy_pkg::version::Version>) -> String {
    let mut out: String = changes.iter().map(line).collect();
    let count = |v: Verdict| changes.iter().filter(|c| c.verdict == v).count();
    let many = |n: usize| if n == 1 { "1 breaking change".to_string() } else { format!("{n} breaking changes") };
    let next = last.map(|l| format!(": the next version is {}", crate::api::next_breaking(l))).unwrap_or_default();
    out += &match count(Verdict::Breaking) {
        0 => format!("no breaking change since {tag}\n"),
        n => format!("{}{next}\n", many(n)),
    };
    if count(Verdict::NotDecided) > 0 {
        out += "what is not decided counts as breaking, unless `dovy release` is given `--compatible NAME`\n";
    }
    out + "compared: signatures, annotations, contracts, and which functions park, take a lock, allocate, fail or copy a buffer; not what they compute\n"
}

/// `dovy check --compatibility TAG`.
pub fn check(path: Option<&Path>, tag: &str) -> Result<(), String> {
    let root = crate::project::find_root(path.unwrap_or(Path::new(".")))?;
    let (work, dir, name) = crate::publish::place(&root)?;
    let tag = crate::publish::known_tag(&work, &dir, tag)?;
    let changes = compare(&root, &work, &dir, &tag, &name)?;
    let last = dovy_pkg::version::Version::from_tag(&tag, &dir);
    print!("{}", report(&changes, &tag, last.as_ref()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Surface {
        crate::api::surface(&[("json/lib.dovy".to_string(), text.to_string())])
    }

    /// The report of two versions of one file, its last line left out.
    fn told(old: &str, new: &str) -> Vec<String> {
        let mut all = signatures(&of(old), &of(new));
        all.sort();
        all.iter().map(|c| format!("{} {}: {}", c.verdict.word(), c.name, c.what)).collect()
    }

    #[test]
    fn annotations_are_read_apart_from_the_rest() {
        let s = "@ NoFail @ Deprecated ( \" use ) f \" , replacement = \" g ( ) \" ) @ a . B pub fun f ( )";
        let (found, rest) = annotations(s);
        assert_eq!(rest, "pub fun f ( )");
        assert_eq!(found.iter().map(|a| shown(a)).collect::<Vec<_>>(), ["@NoFail", "@Deprecated(...)", "@a.B"]);
    }

    #[test]
    fn a_changed_condition_names_the_value_that_shows_it() {
        let effect = |from: &str, to: &str| {
            let all = signatures(&of(&format!("{from}\n")), &of(&format!("{to}\n")));
            all.iter().map(|c| format!("{}: {}", c.verdict.word(), c.effect)).collect::<Vec<_>>()
        };
        let port = |c: &str| format!("pub type Port = Int where {c}");
        let passes = |n: &str| [format!("breaking: a caller that passes {n} compiled and is now refused")];
        let same = ["compatible: the two hold the same values"];
        assert_eq!(effect(&port("it in 1..65535"), &port("it in 1024..65535")), passes("1"));
        let given = ["breaking: a caller can now be given 0, which the old condition refused"];
        assert_eq!(effect(&port("it in 1..9"), &port("it in 0..9")), given);
        assert_eq!(effect(&port("it in 1..9"), &port("1 <= it and it < 10")), same);
        assert_eq!(effect(&port("it < 5"), &port("it in 0..<5")), passes("-9223372036854775808"));
        assert_eq!(effect("pub type D = u8 where it < 10", "pub type D = u8 where it in 0..9"), same);
        let some = |c: &str| format!("pub type Some<T> = List<T> where it.count {c}");
        assert_eq!(effect(&some("> 0"), &some(">= 3")), passes("a list whose `count` is 1"));
        let low = |c: &str| format!("pub type Port = Int where it >= 0\npub type Low = Port where {c}");
        assert_eq!(effect(&low("it < 5"), &low("it in 0..4")), same);
        assert_eq!(effect("pub type Port = Int", &port("it > 0")), ["breaking: a caller may pass any value"]);
        let relied = ["breaking: a caller that relied on it is no longer promised it"];
        assert_eq!(effect(&port("it > 0"), "pub type Port = Int"), relied);
        let unknown = ["not decided: whether the two mean the same is not decided"];
        assert_eq!(effect("pub type P = Other where it > 0", "pub type P = Other where it > 1"), unknown);
    }

    /// `tests/facts/contracts.txt`, which the compiler written in Dovy
    /// reads too. `DOVY_BLESS=1` writes what each case is told.
    #[test]
    fn a_changed_contract_names_the_call_that_shows_it() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/facts/contracts.txt");
        let text = std::fs::read_to_string(&file).unwrap();
        let mut told = Vec::new();
        for case in text.trim_end().split("\n\n") {
            let given: Vec<&str> = case.lines().filter(|l| !l.starts_with("= ")).collect();
            let version = |mark: &str| {
                let lines = given.iter().filter_map(|l| l.strip_prefix("  ").or_else(|| l.strip_prefix(mark)));
                lines.map(|l| format!("{l}\n")).collect::<String>()
            };
            let mut all = signatures(&of(&version("- ")), &of(&version("+ ")));
            all.sort();
            let mut lines: Vec<String> = given.iter().map(|l| l.to_string()).collect();
            for c in all {
                lines.push(format!("= {} {}: {}", c.verdict.word(), c.name, c.what));
                if !c.effect.is_empty() {
                    lines.push(format!("=     {}", c.effect));
                }
            }
            told.push(lines.join("\n"));
        }
        let told = told.join("\n\n") + "\n";
        if std::env::var_os("DOVY_BLESS").is_some() {
            std::fs::write(&file, &told).unwrap();
        }
        assert!(told.contains("\n= "));
        assert_eq!(told, if std::env::var_os("DOVY_BLESS").is_some() { told.clone() } else { text });
    }

    #[test]
    fn an_implementation_that_is_gone_breaks() {
        let point = "pub class Point(pub let x: Int)\npub trait Show {\n    fun show(): String\n}\npub trait Area {}\n";
        let ext = |head: &str| format!("{point}extend{head} {{\n    fun show(): String = \"\"\n}}\n");
        let lost = ["breaking json/Point: no longer implements `Show`"];
        assert_eq!(told(&ext(" Point: Show"), point), lost);
        assert_eq!(told(&ext(" Point: Area, Show"), &ext(" Point: Area")), lost);
        assert_eq!(told(point, &ext(" Point: Show")), ["compatible json/Point: now implements `Show`"]);
        assert!(told(&ext(" Point: Area, Show"), &ext(" Point: Show, Area")).is_empty());
        assert!(told(&ext(" Point: Show by a"), &ext(" Point: Show by b")).is_empty());
        assert_eq!(told(&ext(" List<Int>: Show"), point), ["breaking json/List<Int>: no longer implements `Show`"]);
        let held = "breaking json/List<T>: Show: `extend < T > List < T > : Show` is now `extend < T : Ord > List < T > : Show`";
        assert_eq!(told(&ext("<T> List<T>: Show"), &ext("<T: Ord> List<T>: Show")), [held]);
        // It goes with its type and its trait, and counts only for callers
        // who can name both.
        assert_eq!(
            told(&ext(" Point: Show"), &point.replace("pub class Point(pub let x: Int)\n", "")),
            ["breaking json/Point: removed"]
        );
        let private = point.replace("pub trait Area", "trait Area");
        assert!(told(&format!("{private}extend Point: Area {{}}\n"), &private).is_empty());
        assert_eq!(told(&format!("{private}extend Point: geo.Area {{}}\n"), &private).len(), 1);
    }

    /// The table of 33.5, row by row.
    #[test]
    fn each_annotation_has_its_verdict() {
        let f = "pub fun f(n: Int): Int = n\n";
        for mark in ["NoFail", "NoAlloc", "NoSuspend", "NoCopy"] {
            let marked = format!("@{mark}\n{f}");
            assert_eq!(told(f, &marked), [format!("compatible json/f: is now `@{mark}`")]);
            assert_eq!(told(&marked, f), [format!("breaking json/f: is no longer `@{mark}`")]);
            // What others implement or replace must now meet it.
            let t = |m: &str| format!("pub trait T {{\n    {m}fun g(): Int\n}}\n");
            assert_eq!(told(&t(""), &t(&format!("@{mark} "))), [format!("breaking json/T.g: is now `@{mark}`")]);
            let c = |m: &str| format!("pub open class C {{\n    {m}pub open fun g(): Int = 1\n}}\n");
            assert_eq!(told(&c(""), &c(&format!("@{mark} "))), [format!("breaking json/C.g: is now `@{mark}`")]);
        }
        let g = "pub fun g(xs: inout List<Int>) { xs.add(1) }\n";
        assert_eq!(told(g, &format!("@NoCopy\n{g}")), ["breaking json/g: is now `@NoCopy`"]);
        assert_eq!(told(g, &format!("@NoAlloc\n{g}")), ["compatible json/g: is now `@NoAlloc`"]);
        let old = format!("@Deprecated(\"use g\")\n{f}");
        assert_eq!(told(f, &old), ["compatible json/f: is now `@Deprecated(...)`"]);
        assert_eq!(told(f, &format!("@Cold\n{f}")), ["compatible json/f: is now `@Cold`"]);

        let tx = |on: &str, end: &str, live: &str| {
            format!("{on}pub class Tx {{\n    {live}pub fun q() {{}}\n    {end}pub fun end() {{}}\n}}\n")
        };
        let must = "@MustConsume\n";
        let ends = "@Consumes ";
        assert_eq!(told(&tx("", "", ""), &tx(must, "", "")), ["breaking json/Tx: is now `@MustConsume`"]);
        assert_eq!(told(&tx(must, "", ""), &tx("", "", "")), ["compatible json/Tx: is no longer `@MustConsume`"]);
        assert_eq!(told(&tx(must, ends, ""), &tx(must, "", "")), ["breaking json/Tx.end: is no longer `@Consumes`"]);
        assert_eq!(told(&tx(must, "", ""), &tx(must, ends, "")), ["compatible json/Tx.end: is now `@Consumes`"]);
        let live = "@Live ";
        assert_eq!(told(&tx(must, "", live), &tx(must, ends, live)), ["breaking json/Tx.end: is now `@Consumes`"]);
        assert_eq!(told(&tx(must, ends, ""), &tx(must, ends, live)), ["breaking json/Tx.q: is now `@Live`"]);
        assert_eq!(told(&tx(must, ends, live), &tx(must, ends, "")), ["compatible json/Tx.q: is no longer `@Live`"]);
        // One whose meaning is not known here is a changed signature.
        assert_eq!(
            told(f, &format!("@Timed\n{f}")),
            ["breaking json/f: `pub fun f ( n : Int ) : Int` is now `@ Timed pub fun f ( n : Int ) : Int`"]
        );
    }

    /// Types that are not public, which a caller holds all the same.
    #[test]
    fn a_private_type_counts_where_a_caller_has_it() {
        let shape = |body: &str, rest: &str| format!("open class Shape {{\n{body}}}\n{rest}\n");
        let sides = "    pub fun sides(): Int = 0\n    fun own() {}\n";
        let gone = ["breaking json/Shape.sides: removed"];
        for with in [
            "pub class Circle : Shape() {}",
            "pub fun make(): List<Shape> = []",
            "pub fun each(f: (Shape) -> Unit) {}",
            "pub class Page(pub let first: Shape)",
            "pub class Page {\n    pub var first: Shape? = null\n}",
            "pub value Page(first: Shape)",
            "class Near : Shape() {}\npub fun near(): Near = Near()",
            "type Shapes = List<Shape>\npub fun all(): Shapes = []",
        ] {
            assert_eq!(told(&shape(sides, with), &shape("", with)), gone, "{with}");
        }
        // What no caller is given is the package's own affair.
        for without in [
            "pub fun draw(s: Shape) {}",
            "pub class Page(let first: Shape)",
            "pub class Page {\n    var first: Shape? = null\n}",
            "fun make(): Shape = Shape()",
        ] {
            assert!(told(&shape(sides, without), &shape("", without)).is_empty(), "{without}");
        }
        // Its constructor is out of reach, and its other fields too.
        let row = |head: &str| format!("class Row({head})\npub fun row(): Row = made()\n");
        assert!(told(&row("pub let n: Int"), &row("pub let n: Int, let m: Int")).is_empty());
        assert_eq!(told(&row("pub let n: Int"), &row("let n: Int")), ["breaking json/Row.n: removed"]);
        // The parent of a public trait is implemented elsewhere, and a
        // trait that is only given is not.
        let sized = |body: &str, rest: &str| format!("trait Sized {{\n    fun size(): Int{body}\n}}\n{rest}\n");
        let parent = "pub trait Shape : Sized {}";
        assert_eq!(
            told(&sized(" = 1", parent), &sized("", parent)),
            ["breaking json/Sized.size: no longer has a body"]
        );
        let given = "pub fun one(): any Sized = made()";
        assert!(told(&sized(" = 1", given), &sized("", given)).is_empty());
        // Where a caller has it from is said.
        let old = shape(sides, "pub class Circle : Shape() {}");
        let all = signatures(&of(&old), &of(&shape("", "pub class Circle : Shape() {}")));
        assert_eq!(all[0].effect, "callers have it through `json/Circle`");
    }

    #[test]
    fn what_is_added_or_removed() {
        let old = "pub trait T { fun a(): Int }\npub enum E { A }\npub class C { pub fun m() {} }\n";
        let new = "pub trait T {\n    fun a(): Int\n    fun b(): Int\n    fun c(): Int = 1\n}\npub enum E { A, B }\n\
                   pub fun f() {}\npub trait U { fun d() }\n";
        assert_eq!(
            told(old, new),
            [
                "breaking json/C: removed",
                "breaking json/T.b: added to a trait, with no body",
                "note json/E.B: added",
                "compatible json/T.c: added",
                "compatible json/U: added",
                "compatible json/f: added",
            ]
        );
        // A body gone from a trait's member, and one it gains.
        let with = "pub trait T {\n    fun a(): Int = 4\n    fun b(): Int\n}\n";
        let without = "pub trait T {\n    fun a(): Int\n    fun b(): Int = 4\n}\n";
        let both = |gone: &str, come: &str| {
            let mut all = [
                format!("breaking json/T.{gone}: no longer has a body"),
                format!("breaking json/T.{come}: now has a body"),
            ];
            all.sort();
            all
        };
        assert_eq!(told(with, without), both("a", "b"));
        assert_eq!(told(without, with), both("b", "a"));
        // An overload more, and one that changes.
        let one = "pub fun f(n: Int) {}\n";
        let two = "pub fun f(n: Int) {}\npub fun f(s: String) {}\n";
        assert_eq!(told(one, two), ["compatible json/f: added"]);
        assert_eq!(told(two, one), ["breaking json/f: `pub fun f ( s : String )` is now `pub fun f ( n : Int )`"]);
        assert_eq!(
            told(one, "pub fun f(n: Int, m: Int) {}\n"),
            ["breaking json/f: `pub fun f ( n : Int )` is now `pub fun f ( n : Int , m : Int )`"]
        );
    }
}
