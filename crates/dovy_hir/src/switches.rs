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

/// The name configuration gives the annotation: its package's, without the
/// `std` of the standard library's, then its own.
pub(crate) fn switch_name(cx: &Cx, ann: AnnId) -> String {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    let pkg = &cx.pkgs.names[cx.pkgs.pkg_of(def.span.file)];
    let pkg = pkg.strip_prefix("std.").unwrap_or(pkg);
    if pkg.is_empty() { def.name.clone() } else { format!("{pkg}.{}", def.name) }
}

/// Whether the key `name` is the annotation `ann`: the name as an import
/// writes its package, so one of the project's own may also start with the
/// project's name.
fn names(cx: &Cx, ann: AnnId, name: &str) -> bool {
    let known = switch_name(cx, ann);
    if known == name {
        return true;
    }
    let file = cx.hir.annotation_defs[ann.0 as usize].span.file;
    let project = cx.pkgs.file_scope.get(file).and_then(|s| cx.pkgs.scopes.get(*s));
    project.is_some_and(|p| {
        p.prefix.is_empty() && !p.name.is_empty() && name.strip_prefix(&format!("{}.", p.name)) == Some(known.as_str())
    })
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
    cx.hir.annotation_defs[ann.0 as usize].switch = Some(default);
}

/// Why the uses of `ann` are off in this build; `None` when they are on.
pub(crate) fn off(cx: &Cx, ann: AnnId) -> Option<String> {
    let default = cx.hir.annotation_defs[ann.0 as usize].switch?;
    match switches().into_iter().rev().find(|s| names(cx, ann, &s.name)) {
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
        let found = (0..cx.hir.annotation_defs.len() as u32).map(AnnId).find(|a| names(cx, *a, &s.name));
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
