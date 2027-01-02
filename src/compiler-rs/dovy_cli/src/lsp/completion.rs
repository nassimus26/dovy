// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Completion (chapter 18.5): members after `.`, names in scope, and
//! what the place calls for: packages and their declarations in an
//! `import`, named arguments in a call, the arms a `match` is missing,
//! annotations and their arguments.

use std::collections::BTreeSet;

use dovy_hir::{AdtKind, FuncId, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextSize};

use super::analysis::{Analysis, Member, Target, short};

/// One completion: what is shown, what it is, its type or signature, and
/// the text inserted when it differs from the label.
pub struct Item {
    pub label: String,
    pub kind: Member,
    pub detail: String,
    pub insert: Option<String>,
}

impl Item {
    fn new(label: impl Into<String>, kind: Member, detail: impl Into<String>) -> Item {
        Item { label: label.into(), kind, detail: detail.into(), insert: None }
    }

    fn inserting(mut self, text: impl Into<String>) -> Item {
        self.insert = Some(text.into());
        self
    }
}

const KEYWORDS: &[&str] = &[
    "fun", "let", "var", "if", "else", "match", "for", "in", "while", "return", "break", "continue", "value", "class",
    "enum", "trait", "import", "pub", "true", "false", "null", "self", "async", "await", "is", "as", "use",
];

/// The words of a condition, and those that begin one after the header of
/// a function.
const CONDITION_WORDS: &[&str] = &["and", "or", "not", "in", "is", "true", "false", "null"];
const CLAUSES: &[&str] = &["requires", "ensures"];

/// The completions at `offset` of `file`.
pub fn complete(a: &Analysis, file: usize, offset: usize) -> Vec<Item> {
    let text = &a.files[file].text;
    // The name being typed, and what comes before it.
    let start = text[..offset].rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..start];
    let before = text[..start].trim_end_matches([' ', '\t']);

    if let Some(rest) =
        line.trim_start().strip_prefix("import ").or_else(|| line.trim_start().strip_prefix("pub import "))
    {
        return imports(a, rest);
    }
    if before.ends_with('@') {
        return annotations(a);
    }
    if let Some(receiver) = before.strip_suffix('.') {
        let receiver = receiver.strip_suffix('?').unwrap_or(receiver);
        let ty = a.receiver_type(file, receiver.len());
        let ty = ty.or_else(|| a.type_in_condition(file, receiver.len())).or_else(|| {
            // In code that does not check yet: a local by its name.
            let name_start = receiver.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
            let name = &receiver[name_start..];
            let f = a.func_at(file, offset)?;
            let body = a.hir.func(f).body.as_ref()?;
            body.locals.iter().rev().find(|l| l.name == name).map(|l| l.ty)
        });
        if let Some(t) = ty {
            return a.members(t).into_iter().map(|(l, k, d)| Item::new(l, k, d)).collect();
        }
        // `Color.` names a type: its variants and static functions.
        let name_start = receiver.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
        return statics(a, &receiver[name_start..]);
    }
    let mut out = Vec::new();
    if let Some(args) = annotation_args(a, file, offset) {
        out.extend(args);
    }
    if let Some(arms) = match_arms(a, file, start) {
        out.extend(arms);
    }
    if let Some((_, args, func)) = call_at(a, file, offset) {
        let written = named_in(&args);
        // Arguments given by position fill the first parameters.
        let at = TextSize::from(offset as u32);
        let positional = args
            .children()
            .filter(|c| c.kind() == ARG && c.text_range().end() <= at && !c.children().any(|n| n.kind() == NAME))
            .count();
        let params = a.hir.func(func).params.iter().filter(|p| p.name != "self").skip(positional);
        for p in params.filter(|p| !written.contains(&p.name)) {
            let detail = a.hir.show(p.ty);
            out.push(Item::new(format!("{} =", p.name), Member::Local, detail).inserting(format!("{} = ", p.name)));
        }
    }
    out.extend(a.name_of_condition(file, before.len()).map(|(l, d)| Item::new(l, Member::Local, d)));
    let in_condition = a.in_condition(file, start);
    // A condition names no constant (32.16).
    let named = |d: &str| !in_condition || !d.starts_with("const ");
    out.extend(a.names_at(file, offset).into_iter().filter(|x| named(&x.2)).map(|(l, k, d)| Item::new(l, k, d)));
    let clauses = a.clauses_allowed(file, start);
    let words = if in_condition { CONDITION_WORDS } else { KEYWORDS };
    out.extend(clauses.iter().chain(words).map(|k| Item::new(*k, Member::Keyword, "")));
    out
}

impl Analysis {
    /// The clauses that can begin at `start`: after the header of a function
    /// or one of its clauses, `where` after the type of an alias.
    fn clauses_allowed(&self, file: usize, start: usize) -> &'static [&'static str] {
        let root = self.files[file].parse.syntax();
        let before = self.files[file].text[..start].trim_end();
        let Some(last) = root.token_at_offset(TextSize::of(before)).left_biased() else { return &[] };
        let end = last.text_range().end();
        let is = |k| move |n: &SyntaxNode| n.kind() == k;
        let of = |n: &SyntaxNode, k| n.children().find(is(k));
        if let Some(d) = last.parent_ancestors().find(is(TYPE_ALIAS)) {
            let typed = d.children().any(|c| c.kind() == PATH_TYPE && c.text_range().end() == end);
            return if typed && of(&d, WHERE_CLAUSE).is_none() { &["where"] } else { &[] };
        }
        let Some(d) = last.parent_ancestors().find(is(FUN_DECL)) else { return &[] };
        let after = of(&d, PARAM_LIST).is_some_and(|p| p.text_range().end() <= end);
        let header = of(&d, FUN_BODY).is_none_or(|b| end <= b.text_range().start());
        let in_clause = last.parent_ancestors().any(|n| n.kind() == CONTRACT);
        let whole = match last.kind() {
            IDENT | R_PAREN | R_BRACK => true,
            GT | QUESTION => !in_clause,
            INT_NUMBER | FLOAT_NUMBER | TRUE_KW | FALSE_KW | NULL_KW => in_clause,
            _ => false,
        };
        if after && header && whole { CLAUSES } else { &[] }
    }
}

/// The names given to arguments already in a call's list.
fn named_in(args: &SyntaxNode) -> Vec<String> {
    args.children()
        .filter(|c| c.kind() == ARG)
        .filter_map(|c| c.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()))
        .collect()
}

/// The innermost call whose argument list holds `offset`: the call, its
/// argument list, and the function it calls.
pub fn call_at(a: &Analysis, file: usize, offset: usize) -> Option<(SyntaxNode, SyntaxNode, FuncId)> {
    let root = a.files[file].parse.syntax();
    let at = TextSize::from(offset as u32);
    let token = root.token_at_offset(at).left_biased()?;
    let (call, args) = token.parent_ancestors().find_map(|n| {
        if n.kind() != CALL_EXPR {
            return None;
        }
        let args = n.children().find(|c| c.kind() == ARG_LIST)?;
        let r = args.text_range();
        let closed = args.last_token().is_some_and(|t| t.kind() == R_PAREN);
        (r.start() < at && (at < r.end() || (!closed && at <= r.end()))).then_some((n, args))
    })?;
    let callee_name = call.first_child().and_then(|c| {
        c.descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .filter(|t| t.kind() == IDENT)
            .last()
            .map(|t| t.text_range())
    });
    let func = a.callee(file, call.text_range(), callee_name)?;
    Some((call, args, func))
}

/// In an `import`: the packages, or after `pkg.` the declarations of the
/// package. What Dovy publishes is proposed by its official name, under the
/// root `dovy` (17.2); a path written without it is completed all the same.
fn imports(a: &Analysis, rest: &str) -> Vec<Item> {
    let path = rest.trim().trim_end_matches(['{', ' ']).trim_end_matches('.');
    let path = path.split(',').next().unwrap_or(path).trim();
    let written_dot = rest.contains('.');
    let packages: BTreeSet<&str> = a.hir.file_packages.iter().filter(|p| !p.is_empty()).map(String::as_str).collect();
    // How the program names each package: `time` for `std.time`.
    let named = |p: &str| p.strip_prefix("std.").unwrap_or(p).to_string();
    let first = |p: &str| p.split('.').next().unwrap_or(p).to_string();
    // The project's own packages and its dependencies, which come before
    // the standard library's; one named `dovy` leaves no root.
    let mut others: BTreeSet<String> = packages.iter().filter(|p| !p.starts_with("std.")).map(|p| first(p)).collect();
    others.extend(a.deps.iter().cloned());
    let official = |p: &str| {
        let own = named(p);
        if others.contains("dovy") {
            return own;
        }
        if !p.starts_with("std.") {
            return if a.deps.contains(&first(p)) { dovy_hir::official_package(p).unwrap_or(own) } else { own };
        }
        let name = dovy_hir::official_name(&own);
        let under = first(name.strip_prefix("dovy.").unwrap_or(&name));
        if others.contains(dovy_hir::root_name(&under)) { own } else { name }
    };
    let mut known: BTreeSet<String> = packages.iter().map(|p| official(p)).collect();
    known.extend(crate::stdlib::modules().into_iter().map(|m| official(&format!("std.{m}"))));
    if written_dot {
        let files: Vec<usize> = (0..a.files.len())
            .filter(|f| {
                a.hir.file_packages.get(*f).is_some_and(|p| !p.is_empty() && (named(p) == path || official(p) == path))
            })
            .collect();
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for f in files {
            for d in a.decls[f].iter().filter(|d| d.parent.is_none()) {
                let kind = match d.kind {
                    FUN_DECL => Member::Function,
                    TRAIT_DECL => Member::Trait,
                    CONST_DECL | LET_DECL => Member::Local,
                    _ => Member::Type,
                };
                if !d.name.starts_with("test ") && !d.name.starts_with("extend ") && seen.insert(d.name.clone()) {
                    out.push(Item::new(d.name.clone(), kind, ""));
                }
            }
        }
        // Subpackages: `orders.` offers the next part of `orders.pricing`.
        known.extend(packages.iter().map(|p| named(p)));
        for p in &known {
            if let Some(sub) = p.strip_prefix(&format!("{path}.")) {
                let part = first(sub);
                if seen.insert(part.clone()) {
                    out.push(Item::new(part, Member::Module, ""));
                }
            }
        }
        return out;
    }
    known.into_iter().map(|n| Item::new(n, Member::Module, "")).collect()
}

/// After `Type.`: its variants and static functions.
fn statics(a: &Analysis, name: &str) -> Vec<Item> {
    let hir = &a.hir;
    let mut out = Vec::new();
    for (i, def) in hir.adts.iter().enumerate() {
        if short(&def.name) != name {
            continue;
        }
        for v in &def.variants {
            out.push(Item::new(v.name.clone(), Member::Variant, format!("{name}.{}", v.name)));
        }
        for (k, f) in hir.funcs.iter().enumerate() {
            if f.kind == (dovy_hir::FuncKind::Static { adt: dovy_hir::AdtId(i as u32) })
                && !short(&f.name).starts_with("__")
            {
                out.push(Item::new(short(&f.name), Member::Method, a.signature(FuncId(k as u32))));
            }
        }
    }
    out
}

/// After `@`: the annotations declared, the built-in ones included.
fn annotations(a: &Analysis) -> Vec<Item> {
    a.hir
        .annotation_defs
        .iter()
        .filter(|d| !d.name.starts_with("__"))
        .map(|d| {
            let params: Vec<String> = d.params.iter().map(|p| format!("{}: {}", p.name, a.hir.show(p.ty))).collect();
            let detail =
                if params.is_empty() { format!("@{}", d.name) } else { format!("@{}({})", d.name, params.join(", ")) };
            Item::new(d.name.clone(), Member::Type, detail)
        })
        .collect()
}

/// Inside `@Name(...)`: the annotation's parameters not given yet.
fn annotation_args(a: &Analysis, file: usize, offset: usize) -> Option<Vec<Item>> {
    let root = a.files[file].parse.syntax();
    let token = root.token_at_offset(TextSize::from(offset as u32)).left_biased()?;
    let ann = token.parent_ancestors().find(|n| n.kind() == ANNOTATION)?;
    let args = ann.children().find(|c| c.kind() == ARG_LIST)?;
    if args.text_range().start() >= TextSize::from(offset as u32) {
        return None;
    }
    let name = ann
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .take_while(|t| t.kind() != L_PAREN)
        .filter(|t| t.kind() == IDENT)
        .last()?;
    // The one the name refers to; by name while the program does not say.
    let found = match a.occ_at(file, name.text_range().start().into()).map(|o| o.target) {
        Some(Target::Annotation(id)) => Some(&a.hir.annotation_defs[id.0 as usize]),
        _ => None,
    };
    let def = found.or_else(|| a.hir.annotation_defs.iter().find(|d| d.name == name.text()))?;
    let written = named_in(&args);
    Some(
        def.params
            .iter()
            .filter(|p| !written.contains(&p.name))
            .map(|p| {
                Item::new(format!("{} =", p.name), Member::Local, a.hir.show(p.ty)).inserting(format!("{} = ", p.name))
            })
            .collect(),
    )
}

/// At the start of an arm: the cases the `match` does not handle yet.
fn match_arms(a: &Analysis, file: usize, start: usize) -> Option<Vec<Item>> {
    let root = a.files[file].parse.syntax();
    let token = root.token_at_offset(TextSize::from(start as u32)).left_biased()?;
    let list = token.parent_ancestors().find(|n| n.kind() == MATCH_ARM_LIST)?;
    // Only where an arm begins: nothing but blanks before it on its line.
    let text = &a.files[file].text;
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    if !text[line_start..start].trim().is_empty() {
        return None;
    }
    let m = list.parent()?;
    let subject = m.children().find(|c| c.kind() != MATCH_ARM_LIST)?;
    let ty = a.expr_with_range(file, subject.text_range())?;
    let ty = a.hir.inner(ty).unwrap_or(ty);
    let written: Vec<String> = list
        .children()
        .filter(|c| c.kind() == MATCH_ARM)
        .filter_map(|arm| arm.children().next())
        .flat_map(|p| p.descendants().filter(|d| d.kind() == PATH).map(|d| d.text().to_string()).collect::<Vec<_>>())
        .map(|p| p.rsplit('.').next().unwrap_or("").trim().to_string())
        .collect();
    let mut out = Vec::new();
    if let Some((adt, _)) = a.hir.adt_of(ty)
        && a.hir.adt(adt).kind == AdtKind::Enum
    {
        let def = a.hir.adt(adt);
        let enum_name = short(&def.name);
        for v in def.variants.iter().filter(|v| !written.contains(&v.name)) {
            let fields = if v.fields.is_empty() {
                String::new()
            } else if v.named {
                format!("({})", v.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", "))
            } else {
                format!("({})", vec!["_"; v.fields.len()].join(", "))
            };
            let pattern = format!("{enum_name}.{}{fields}", v.name);
            out.push(Item::new(pattern.clone(), Member::Variant, "").inserting(format!("{pattern} -> ")));
        }
    } else if ty == Ty::Bool {
        for b in ["true", "false"].iter().filter(|b| !written.iter().any(|w| w == *b)) {
            out.push(Item::new(*b, Member::Variant, "").inserting(format!("{b} -> ")));
        }
    }
    out.push(Item::new("else", Member::Keyword, "").inserting("else -> "));
    Some(out)
}
