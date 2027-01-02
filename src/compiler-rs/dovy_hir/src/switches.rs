// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The switches of annotations (13.6): `@Switchable` on the declaration of
//! a wrapping annotation lets `[annotations]` of the configuration of the
//! program being built turn every use of it off or on. It is read at
//! compile time: a use that is off leaves nothing in the program.

use std::sync::Mutex;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use crate::AnnId;
use crate::collect::Cx;

/// One key of `[annotations]`, for the profile of the build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    /// The annotation, with its package: `cache.Cached`.
    pub name: String,
    pub on: bool,
    /// The file that sets it, from the project's root.
    pub file: String,
    /// The profile the file is of; empty for a base file.
    pub profile: String,
}

static SWITCHES: Mutex<Vec<Switch>> = Mutex::new(Vec::new());

/// Set by the command from the configuration of the root package: a
/// dependency's is never read.
pub fn set_switches(list: Vec<Switch>) {
    *SWITCHES.lock().unwrap_or_else(|e| e.into_inner()) = list;
}

pub fn switches() -> Vec<Switch> {
    SWITCHES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The names configuration may give the annotation: as an import writes its
/// package, without the `std` of the standard library's, and for one of the
/// project's own with the project's name first too.
fn switch_names(cx: &Cx, ann: AnnId) -> Vec<String> {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    let file = def.span.file;
    let pkg = &cx.pkgs.names[cx.pkgs.pkg_of(file)];
    let pkg = pkg.strip_prefix("std.").unwrap_or(pkg);
    let known = if pkg.is_empty() { def.name.clone() } else { format!("{pkg}.{}", def.name) };
    let project = cx.pkgs.file_scope.get(file).and_then(|s| cx.pkgs.scopes.get(*s));
    let whole = project.filter(|p| p.prefix.is_empty() && !p.name.is_empty()).map(|p| format!("{}.{known}", p.name));
    [Some(known), whole].into_iter().flatten().collect()
}

/// Read `@Switchable` or `@Switchable(default = false)`, written as `node`
/// on the declaration of `ann`.
pub(crate) fn read(cx: &mut Cx, file: usize, ann: AnnId, node: &SyntaxNode) {
    let args: Vec<String> = node
        .descendants()
        .filter(|n| n.kind() == ARG)
        .map(|a| a.text().to_string().split_whitespace().collect::<String>())
        .collect();
    let default = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["default=true"] | ["true"] => true,
        ["default=false"] | ["false"] => false,
        _ => {
            cx.error(
                file,
                node.text_range(),
                "`@Switchable` takes `default = true` or `default = false`".to_string(),
                None,
            );
            return;
        }
    };
    if !crate::wrap::wraps(cx, ann) {
        cx.error(
            file,
            node.text_range(),
            "`@Switchable` is written on an annotation that wraps functions".to_string(),
            Some("what an annotation checks, generates or registers does not depend on the configuration".into()),
        );
        return;
    }
    let names = switch_names(cx, ann);
    let def = &mut cx.hir.annotation_defs[ann.0 as usize];
    def.switch = Some(default);
    def.switch_names = names;
}

/// Why the uses of `ann` are off in this build; `None` when they are on.
pub(crate) fn off(cx: &Cx, ann: AnnId) -> Option<String> {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    let default = def.switch?;
    match switches().into_iter().rev().find(|s| def.switch_names.contains(&s.name)) {
        Some(s) if s.on => None,
        Some(s) => Some(format!("off: {}", s.file)),
        None if default => None,
        None => Some("off by default".into()),
    }
}

/// The keys of `[annotations]` that name no annotation of the program, or
/// one that has no switch.
pub(crate) fn check(cx: &mut Cx) {
    for s in switches() {
        let found =
            (0..cx.hir.annotation_defs.len() as u32).map(AnnId).find(|a| switch_names(cx, *a).contains(&s.name));
        let problem = match found {
            Some(a) if cx.hir.annotation_defs[a.0 as usize].switch.is_some() => continue,
            Some(_) => format!(
                "{}: `[annotations]` cannot switch `@{}`: its declaration is not marked `@Switchable`",
                s.file, s.name
            ),
            None => {
                format!("{}: `[annotations]` names `{}`, which is not an annotation of the program", s.file, s.name)
            }
        };
        if !cx.hir.switch_problems.contains(&problem) {
            cx.hir.switch_problems.push(problem);
        }
    }
}

/// `dovy explain annotations` (13.6): the annotations of the program that
/// have the name of a standard one, with the files that use them; the
/// switches, with their value in each profile of the configuration; and the
/// methods left out of an annotation of their type. `shown` are the files'
/// names, `mine` which are the project's own, and `all` every switch of
/// the configuration, the base files' first.
pub fn annotation_list(hir: &crate::Hir, shown: &[&str], mine: &[bool], all: &[Switch]) -> String {
    let own = |file: usize| mine.get(file) == Some(&true);
    let standard = |file: usize| shown.get(file).is_none_or(|_| hir.std_files.contains(&file));
    let mut out = String::new();
    let mut section = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push_str(&format!("{title}:\n"));
            lines.iter().for_each(|l| out.push_str(&format!("  {l}\n")));
        }
    };
    let mut lines = Vec::new();
    for (k, def) in hir.annotation_defs.iter().enumerate() {
        if standard(def.span.file) || !hir.annotation_defs.iter().any(|d| d.name == def.name && standard(d.span.file)) {
            continue;
        }
        let mut files: Vec<&str> = hir
            .annotations
            .iter()
            .filter(|u| u.ann.0 as usize == k && own(u.span.file))
            .map(|u| shown[u.span.file])
            .collect();
        files.sort_unstable();
        files.dedup();
        if !files.is_empty() {
            lines.push(format!("@{} of {}: {}", def.name, shown[def.span.file], files.join(", ")));
        }
    }
    section("in place of a standard annotation", lines);
    let mut lines = Vec::new();
    for def in &hir.annotation_defs {
        let (Some(default), Some(name)) = (def.switch, def.switch_names.first()) else { continue };
        let word = |on: bool| if on { "on" } else { "off" };
        let mut line = format!("{name}: {} by default", word(default));
        // The last file of a profile wins.
        let mut set: Vec<&Switch> = Vec::new();
        for s in all.iter().filter(|s| def.switch_names.contains(&s.name)) {
            set.retain(|o| o.profile != s.profile);
            set.push(s);
        }
        for s in set {
            let place = if s.profile.is_empty() { String::new() } else { format!(" in {}", s.profile) };
            line.push_str(&format!(", {}{place} ({})", word(s.on), s.file));
        }
        lines.push(line);
    }
    section("switches", lines);
    let left = hir.exempt.iter().filter(|(f, ..)| own(hir.funcs[f.0 as usize].span.file));
    let lines = left.map(|(f, a, why)| {
        format!("{}: @{} ({why})", hir.funcs[f.0 as usize].name, hir.annotation_defs[a.0 as usize].name)
    });
    section("left out", lines.collect());
    out
}
