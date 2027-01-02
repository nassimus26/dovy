// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Completion (chapter 18.5): members after `.`, names in scope, and
//! what the place calls for: packages and their declarations in an
//! `import`, named arguments in a call, the arms a `match` is missing,
//! annotations and their arguments.

use std::collections::{BTreeSet, HashSet};

use dovy_hir::{AdtKind, FuncId, Ty};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextSize};

use super::actions::Edit;
use super::analysis::{Analysis, Member, Named, Target, short};
use super::packages::{Found, Packages};

/// One completion: what is shown, what it is, its type or signature, and
/// the text inserted when it differs from the label.
pub struct Item {
    pub label: String,
    pub kind: Member,
    pub detail: String,
    pub insert: Option<String>,
    /// The text inserted where the editor fills in arguments: `${1:name}`.
    pub snippet: Option<String>,
    /// Its documentation.
    pub docs: Option<String>,
    /// The import it needs.
    pub import: Option<Edit>,
}

impl Item {
    fn new(label: impl Into<String>, kind: Member, detail: impl Into<String>) -> Item {
        Item { label: label.into(), kind, detail: detail.into(), insert: None, snippet: None, docs: None, import: None }
    }

    fn inserting(mut self, text: impl Into<String>) -> Item {
        self.insert = Some(text.into());
        self
    }
}

/// The types of the language, and what each is.
const BUILT_IN: &[(&str, &str)] = &[
    ("Bool", "`true` or `false`."),
    ("Char", "A Unicode character."),
    ("String", "A text, which does not change."),
    ("Unit", "The type of what gives no value."),
    ("Never", "The type of what does not return."),
    ("Int", "A whole number of 64 bits, `i64`."),
    ("Float", "A number of 64 bits with a fraction, `f64`."),
    ("i8", "A whole number of 8 bits."),
    ("i16", "A whole number of 16 bits."),
    ("i32", "A whole number of 32 bits."),
    ("i64", "A whole number of 64 bits."),
    ("u8", "A whole number of 8 bits that is not negative."),
    ("u16", "A whole number of 16 bits that is not negative."),
    ("u32", "A whole number of 32 bits that is not negative."),
    ("u64", "A whole number of 64 bits that is not negative."),
    ("f16", "A number of 16 bits with a fraction."),
    ("bf16", "A number of 16 bits with a fraction, with the range of `f32`."),
    ("f32", "A number of 32 bits with a fraction."),
    ("f64", "A number of 64 bits with a fraction."),
];

/// The functions of the language that no file declares: their parameters
/// and what each does.
const BUILT_IN_FUNCTIONS: &[(&str, &str, &str, &str)] = &[
    ("print", "value", "fun print(value: T)", "Writes a value and a line break on the standard output."),
    ("require", "condition", "fun require(condition: Bool)", "Fails when the condition does not hold."),
    ("fail", "message", "fun fail(message: String): Never", "Stops the program, or the task, with the message."),
];

/// Where a word can stand.
const DECLARING: &[&str] = &["fun", "value", "class", "enum", "trait", "type", "const", "let", "open", "unsafe"];
const TOP: &[&str] = &["import", "pub", "internal", "extend", "annotation", "fact", "test", "bench", "lazy", "get"];
const INSIDE: &[&str] = &[
    "pub",
    "internal",
    "protected",
    "var",
    "get",
    "set",
    "init",
    "static",
    "override",
    "mut",
    "weak",
    "lazy",
    "shared",
];
const STATEMENT: &[&str] = &["let", "var", "use", "for", "while", "assert", "fun"];
const VALUE: &[&str] = &[
    "if", "match", "true", "false", "null", "not", "self", "super", "async", "await", "return", "break", "continue",
    "unsafe", "seq", "blocking", "comptime", "select",
];
const AFTER_VALUE: &[&str] = &["and", "or", "in", "is", "as", "then", "else"];
const TYPE_WORDS: &[&str] = &["any", "some", "dyn", "shared", "Self"];

/// The words of a condition, and those that begin one after the header of
/// a function.
const CONDITION_WORDS: &[&str] = &["and", "or", "not", "in", "is", "true", "false", "null"];
const CLAUSES: &[&str] = &["requires", "ensures"];

/// The completions of a place.
pub struct Completions {
    pub items: Vec<Item>,
    /// Whether typing more can bring others: what has to be imported is
    /// looked for by its first letter.
    pub more: bool,
    /// Whether the members of something nothing is known of are asked for.
    pub unknown: bool,
}

/// The completions at `offset` of `file`.
pub fn complete(a: &Analysis, file: usize, offset: usize) -> Completions {
    let text = &a.files[file].text;
    let start = name_start(text, offset);
    let before = text[..start].trim_end_matches([' ', '\t']);
    let whole = |items: Vec<Item>| Completions { more: false, unknown: is_member(before) && items.is_empty(), items };
    // The name of what is being declared is for the program to choose.
    let declared = token_before(a, file, start).is_some_and(|(t, _)| {
        matches!(t.kind(), LET_KW | VAR_KW | CONST_KW | CLASS_KW | ENUM_KW | TRAIT_KW | VALUE_KW | TYPE_KW)
    });
    if declared {
        return whole(Vec::new());
    }
    let mut out = offered(a, file, offset);
    let line = text[..start].rsplit('\n').next().unwrap_or("").trim_start();
    if line.starts_with("import ")
        || line.starts_with("pub import ")
        || is_member(before)
        || a.in_condition(file, start)
    {
        return whole(out);
    }
    let annotation = before.ends_with('@');
    let Some(letter) = text[start..offset].chars().next() else {
        return Completions { items: out, more: true, unknown: false };
    };
    let typed = is_type_place(a, file, start);
    // Only a declaration starts here.
    if !annotation && !typed && is_declaration_place(a, file, start) {
        return whole(out);
    }
    let scope: HashSet<String> = out.iter().filter(|i| i.import.is_none()).map(|i| i.label.clone()).collect();
    let starts = |n: &str| n.chars().next().is_some_and(|c| c.to_lowercase().eq(letter.to_lowercase()));
    let called = text[offset..].trim_start_matches(|c: char| c.is_alphanumeric() || c == '_').starts_with('(');
    for Found { path, what } in a.importable(file, &|n| starts(n) && !scope.contains(n)) {
        let Some(w) = what.filter(|w| w.annotation == annotation) else { continue };
        if typed && !matches!(w.kind, Member::Type | Member::Trait) {
            continue;
        }
        let mut item = Item::new(&w.name, w.kind, format!("import {path}"));
        item.docs = Some(w.docs).filter(|d| !d.is_empty());
        item.import = Some(a.add_import(file, &path));
        item.snippet = match w.call {
            _ if called => None,
            "()" => Some(format!("{}()", w.name)),
            "(" => Some(format!("{}($1)", w.name)),
            _ => None,
        };
        out.push(item);
    }
    whole(out)
}

/// Whether what follows `before` is a member: after a dot that is not the
/// second one of `0..n`.
fn is_member(before: &str) -> bool {
    before.ends_with('.') && !before.ends_with("..")
}

fn name_start(text: &str, offset: usize) -> usize {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    text[..offset].char_indices().rev().take_while(|(_, c)| part(*c)).last().map_or(offset, |(i, _)| i)
}

impl Item {
    /// What a name in scope is completed as: with its arguments to fill in
    /// where it is not `called` yet.
    fn named(n: Named, called: bool) -> Item {
        let mut item = Item::new(n.label, n.kind, n.detail);
        item.docs = n.docs;
        item.snippet = n.arguments.filter(|_| !called).map(|args| format!("{}{args}", item.label));
        item
    }
}

/// The completions of what is in scope.
fn offered(a: &Analysis, file: usize, offset: usize) -> Vec<Item> {
    let text = &a.files[file].text;
    // The name being typed, and what comes before it.
    let start = name_start(text, offset);
    let called = text[offset..].trim_start_matches(|c: char| c.is_alphanumeric() || c == '_').starts_with('(');
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..start];
    let before = text[..start].trim_end_matches([' ', '\t']);

    if let Some(rest) =
        line.trim_start().strip_prefix("import ").or_else(|| line.trim_start().strip_prefix("pub import "))
    {
        return imports(a, rest);
    }
    if before.ends_with('@') {
        return annotations(a, file);
    }
    if let Some(receiver) = before.strip_suffix('.').filter(|_| is_member(before)) {
        let receiver = receiver.strip_suffix('?').unwrap_or(receiver);
        let ty = a.receiver_type(file, receiver.len());
        let ty = ty.or_else(|| a.type_in_condition(file, receiver.len())).or_else(|| {
            // In code that does not check yet: a local by its name.
            let name = &receiver[name_start(receiver, receiver.len())..];
            let f = a.func_at(file, offset)?;
            let body = a.hir.func(f).body.as_ref()?;
            body.locals.iter().rev().find(|l| l.name == name).map(|l| l.ty)
        });
        if let Some(t) = ty {
            return a.members(t).into_iter().map(|n| Item::named(n, called)).collect();
        }
        // `Color.` names a type: its variants and static functions; `json.`
        // a package, when the file imports it whole.
        let name = &receiver[name_start(receiver, receiver.len())..];
        let mut out = statics(a, file, name, called);
        if out.is_empty()
            && let Some((_, path, files)) = a.packages_named(file).into_iter().find(|(l, _, _)| l == name)
        {
            out = declared(a, &path, &files);
        }
        return out;
    }
    let typed = is_type_place(a, file, start);
    let in_condition = a.in_condition(file, start);
    let words = if in_condition { CONDITION_WORDS.to_vec() } else { words(a, file, start, typed) };
    let word = |k: &&'static str| Item::new(*k, Member::Keyword, "");
    if !typed && !in_condition && is_declaration_place(a, file, start) {
        return a.clauses_allowed(file, start).iter().chain(&words).map(word).collect();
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
    // A condition names no constant (32.16).
    let named = |d: &str| !in_condition || !d.starts_with("const ");
    let fits = |n: &Named| named(&n.detail) && (!typed || matches!(n.kind, Member::Type | Member::Trait));
    out.extend(type_parameters(a, file, start).into_iter().map(|n| Item::new(n, Member::Type, "")));
    out.extend(a.names_at(file, offset).into_iter().filter(fits).map(|n| Item::named(n, called)));
    for (name, what) in BUILT_IN {
        let mut item = Item::new(*name, Member::Type, "");
        item.docs = Some(what.to_string());
        out.push(item);
    }
    if !typed && !in_condition {
        for (name, param, shown, what) in BUILT_IN_FUNCTIONS {
            let mut item = Item::new(*name, Member::Function, *shown);
            item.docs = Some(what.to_string());
            item.snippet = (!called).then(|| format!("{name}(${{1:{param}}})"));
            out.push(item);
        }
        let packages = a.packages_named(file);
        out.extend(packages.into_iter().map(|(l, path, _)| Item::new(l, Member::Module, path)));
    }
    let clauses = a.clauses_allowed(file, start);
    out.extend(clauses.iter().chain(&words).map(word));
    out
}

/// The last token before `start` that is not a blank, and whether a line
/// ends between the two.
fn token_before(a: &Analysis, file: usize, start: usize) -> Option<(SyntaxToken, bool)> {
    let root = a.files[file].parse.syntax();
    let mut t = root.token_at_offset(TextSize::from(start as u32)).left_biased()?;
    let mut broken = false;
    while t.kind().is_trivia() || t.text_range().is_empty() {
        broken |= t.kind() == NEWLINE;
        t = t.prev_token()?;
    }
    Some((t, broken))
}

/// Whether the name at `start` is that of a type: what comes before it, or
/// what the tree makes of it, says so.
fn is_type_place(a: &Analysis, file: usize, start: usize) -> bool {
    let root = a.files[file].parse.syntax();
    let here = root.token_at_offset(TextSize::from(start as u32)).right_biased();
    let is_type = |k: SyntaxKind| matches!(k, PATH_TYPE | NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE | DYN_TYPE);
    if let Some(t) = here.filter(|t| t.kind() == IDENT && usize::from(t.text_range().start()) == start) {
        let mut up = t.parent_ancestors().skip_while(|n| matches!(n.kind(), NAME_REF | PATH));
        if up.next().is_some_and(|n| is_type(n.kind()) || n.kind() == TYPE_PAT) {
            return true;
        }
    }
    let Some((before, _)) = token_before(a, file, start) else { return false };
    let Some(around) = before.parent() else { return false };
    let in_types = |n: &SyntaxNode| matches!(n.kind(), TYPE_ARGS | TUPLE_TYPE | FUN_TYPE | PARENTS | BOUND);
    match before.kind() {
        IS_KW | AS_KW => around.kind() != IMPORT_ALIAS,
        // `["a": 1]`, and the `:` of a format, are no type's.
        COLON => !matches!(around.kind(), MAP_EXPR | MAP_ENTRY | FORMAT | INTERP),
        LT | COMMA | L_PAREN => in_types(&around),
        ARROW => around.kind() == FUN_TYPE,
        _ => false,
    }
}

/// The type parameters of the declarations around `start`.
fn type_parameters(a: &Analysis, file: usize, start: usize) -> Vec<String> {
    let Some((t, _)) = token_before(a, file, start) else { return Vec::new() };
    let lists = t.parent_ancestors().flat_map(|n| n.children().filter(|c| c.kind() == TYPE_PARAMS));
    let params = lists.flat_map(|l| l.children().filter(|c| c.kind() == TYPE_PARAM));
    params.filter_map(|p| p.children().find(|c| c.kind() == NAME)).map(|n| n.text().to_string()).collect()
}

/// What is around a place.
struct Place {
    /// The block, the body of a type or the arms it is in; none at the top.
    around: Option<SyntaxKind>,
    /// Whether nothing but what marks a declaration, `pub open`, is before
    /// it on its line, and whether something is.
    starts: bool,
    marked: bool,
}

const MARKS: &[&str] = &[
    "pub",
    "internal",
    "protected",
    "static",
    "override",
    "mut",
    "unsafe",
    "weak",
    "open",
    "comptime",
    "lazy",
    "shared",
];

fn place_of(a: &Analysis, file: usize, start: usize) -> Place {
    let text = &a.files[file].text;
    let line = &text[text[..start].rfind('\n').map_or(0, |i| i + 1)..start];
    let root = a.files[file].parse.syntax();
    let here = root.token_at_offset(TextSize::from(start as u32)).left_biased();
    let holds = |n: &SyntaxNode| {
        let r = n.text_range();
        let closed = n.last_token().is_some_and(|t| t.kind() == R_BRACE);
        usize::from(r.start()) < start && (start < usize::from(r.end()) || !closed)
    };
    let blocks = |n: &SyntaxNode| matches!(n.kind(), BLOCK | LAMBDA | BODY | MATCH_ARM_LIST | SELECT_EXPR);
    Place {
        around: here.and_then(|t| t.parent_ancestors().find(|n| blocks(n) && holds(n))).map(|n| n.kind()),
        starts: line.split_whitespace().all(|w| w.starts_with('@') || MARKS.contains(&w)),
        marked: !line.trim().is_empty(),
    }
}

/// Whether a declaration, and nothing else, starts at `start`.
fn is_declaration_place(a: &Analysis, file: usize, start: usize) -> bool {
    let Place { around, starts, .. } = place_of(a, file, start);
    // In the arguments of an annotation.
    let inside = |n: SyntaxNode| n.kind() == ANNOTATION && usize::from(n.text_range().end()) > start;
    if token_before(a, file, start).is_some_and(|(t, _)| t.parent_ancestors().any(inside)) {
        return false;
    }
    starts && (around == Some(BODY) || around.is_none() && !a.files[file].script)
}

/// The words that can stand at `start`.
fn words(a: &Analysis, file: usize, start: usize, typed: bool) -> Vec<&'static str> {
    let before = token_before(a, file, start);
    if typed {
        let mut out = TYPE_WORDS.to_vec();
        if before.is_some_and(|(t, _)| t.kind() == COLON && t.parent().is_some_and(|p| p.kind() == PARAM)) {
            out.extend(["inout", "lazy"]);
        }
        return out;
    }
    let Place { around, starts, marked } = place_of(a, file, start);
    let declares = match around {
        None => Some(TOP),
        Some(BODY) => Some(INSIDE),
        _ => None,
    };
    if let Some(own) = declares.filter(|_| starts) {
        let mut out = DECLARING.to_vec();
        out.extend(own.iter().filter(|w| !marked || !matches!(**w, "pub" | "internal" | "protected" | "import")));
        if around.is_none() && !marked && a.files[file].script {
            out.extend(STATEMENT.iter().chain(VALUE));
        }
        let mut seen = HashSet::new();
        out.retain(|w| seen.insert(*w));
        return out;
    }
    let ends = |k: SyntaxKind| {
        matches!(k, IDENT | INT_NUMBER | FLOAT_NUMBER | DURATION | CHAR | RAW_STRING | STR_CLOSE | SELF_KW)
            || matches!(k, R_PAREN | R_BRACK | R_BRACE | TRUE_KW | FALSE_KW | NULL_KW)
    };
    if let Some((t, broken)) = &before
        && !broken
        && ends(t.kind())
    {
        let mut out = AFTER_VALUE.to_vec();
        if around == Some(SELECT_EXPR) {
            out.push("from");
        }
        // `fun f<T>(x: T) wh`.
        let header =
            t.parent_ancestors().find(|n| matches!(n.kind(), FUN_DECL | VALUE_DECL | CLASS_DECL | EXTEND_DECL));
        let generic = header.is_some_and(|d| {
            let body = d.children().find(|c| matches!(c.kind(), FUN_BODY | BODY));
            d.children().any(|c| c.kind() == TYPE_PARAMS)
                && body.is_none_or(|b| usize::from(b.text_range().start()) >= start)
        });
        if generic {
            out.push("where");
        }
        return out;
    }
    let mut out = VALUE.to_vec();
    if !marked && matches!(around, Some(BLOCK | LAMBDA)) {
        out.extend(STATEMENT);
        // `} else`: the line after an `if`.
        if before.is_some_and(|(t, _)| t.kind() == R_BRACE) {
            out.push("else");
        }
    }
    if around == Some(SELECT_EXPR) {
        out.push("after");
    }
    if before_is(a, file, start, &[L_BRACE, ARROW]) || around == Some(LAMBDA) {
        out.extend(STATEMENT);
    }
    let mut seen = HashSet::new();
    out.retain(|w| seen.insert(*w));
    out
}

fn before_is(a: &Analysis, file: usize, start: usize, kinds: &[SyntaxKind]) -> bool {
    token_before(a, file, start).is_some_and(|(t, _)| kinds.contains(&t.kind()))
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
    let packages = Packages::of(a);
    let mut known: BTreeSet<String> = packages.loaded().into_iter().map(|p| packages.official(p)).collect();
    known.extend(crate::stdlib::modules().into_iter().map(|m| packages.official(&format!("std.{m}"))));
    if written_dot {
        let of = a.hir.file_packages.iter().enumerate().filter(|(_, p)| packages.is(p, path));
        let files: Vec<usize> = of.map(|(f, _)| f).collect();
        let mut out = declared(a, "", &files);
        let mut seen: BTreeSet<String> = out.iter().map(|i| i.label.clone()).collect();
        // Subpackages: `orders.` offers the next part of `orders.pricing`.
        known.extend(packages.loaded().into_iter().map(|p| p.strip_prefix("std.").unwrap_or(p).to_string()));
        for p in &known {
            if let Some(sub) = p.strip_prefix(&format!("{path}.")) {
                let part = sub.split('.').next().unwrap_or(sub);
                if seen.insert(part.to_string()) {
                    out.push(Item::new(part, Member::Module, ""));
                }
            }
        }
        return out;
    }
    known.into_iter().map(|n| Item::new(n, Member::Module, "")).collect()
}

/// What `files` of a package declare: in an import, or after the `package`
/// that a file imports whole.
fn declared(a: &Analysis, package: &str, files: &[usize]) -> Vec<Item> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for &f in files {
        for d in a.decls[f].iter().filter(|d| d.parent.is_none()) {
            let kind = match d.kind {
                FUN_DECL => Member::Function,
                TRAIT_DECL => Member::Trait,
                CONST_DECL | LET_DECL => Member::Local,
                _ => Member::Type,
            };
            let named = !d.name.starts_with("test ") && !d.name.starts_with("extend ");
            if named && a.is_pub(f, d.name_range) && seen.insert(&d.name) {
                let mut item = Item::new(&d.name, kind, package);
                item.docs = a.docs(f, d.name_range).filter(|d| !d.is_empty());
                out.push(item);
            }
        }
    }
    out
}

/// After `Type.`: its variants and static functions.
fn statics(a: &Analysis, file: usize, name: &str, called: bool) -> Vec<Item> {
    let hir = &a.hir;
    let mut out = Vec::new();
    for adt in a.types_called(file, name) {
        let def = hir.adt(adt);
        for (k, v) in def.variants.iter().enumerate() {
            let mut item = Item::new(v.name.clone(), Member::Variant, format!("{name}.{}", v.name));
            item.docs = a.def_of(Target::Variant(adt, k)).and_then(|(f, r)| a.docs(f, r)).filter(|d| !d.is_empty());
            // `Circle(${1:radius})`, `Square($1)`.
            let fields: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| if v.named { format!("${{{}:{}}}", i + 1, f.name) } else { format!("${}", i + 1) })
                .collect();
            if !fields.is_empty() && !called {
                item.snippet = Some(format!("{}({})", v.name, fields.join(", ")));
            }
            out.push(item);
        }
        for (k, f) in hir.funcs.iter().enumerate() {
            if f.kind == (dovy_hir::FuncKind::Static { adt }) && !short(&f.name).starts_with("__") {
                let f = FuncId(k as u32);
                let named = a.named(short(&a.hir.func(f).name), Member::Method, a.signature(f), Target::Func(f));
                out.push(Item::named(named, called));
            }
        }
    }
    out
}

/// After `@`: the annotations declared, the built-in ones included.
fn annotations(a: &Analysis, file: usize) -> Vec<Item> {
    let scope = a.scope_of(file);
    let packages = Packages::of(a);
    a.hir
        .annotation_defs
        .iter()
        .filter(|d| !d.name.starts_with("__"))
        .map(|d| {
            let params: Vec<String> = d.params.iter().map(|p| format!("{}: {}", p.name, a.hir.show(p.ty))).collect();
            let detail =
                if params.is_empty() { format!("@{}", d.name) } else { format!("@{}({})", d.name, params.join(", ")) };
            let mut item = Item::new(d.name.clone(), Member::Type, detail);
            let (f, r) = (d.span.file, d.span.range);
            if f < a.files.len() {
                item.docs = a.docs(f, r).filter(|d| !d.is_empty());
                let package = a.hir.file_packages.get(f).filter(|p| !p.is_empty() && f != a.hir.prelude_file);
                if let Some(p) = package.filter(|_| scope.label(a, f, r, &d.name).is_none()) {
                    item.import = Some(a.add_import(file, &format!("{}.{}", packages.official(p), d.name)));
                }
            }
            item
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
