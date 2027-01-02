// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Code written from what a program already says: the members a type lacks
//! for a trait, and the function that a call names and nothing declares.
//! Each fails until someone writes it.

use dovy_hir::Ty;
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxKind, SyntaxNode, TextRange};

use super::actions::{Edit, node_at};
use super::analysis::Analysis;
use super::completion;

const BODY_OF_NEW: &str = "fail(\"not written yet\")";

fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

/// What `text` has between backquotes.
fn quoted(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The members that the type around `range` lacks, as `message` lists them:
/// `` `Sq` does not implement the members `area`, `name` that `Shape`
/// requires ``.
pub fn missing_members(a: &Analysis, file: usize, range: TextRange, message: &str) -> Vec<Edit> {
    let Some((_, listed)) = message.split_once(" does not implement the member") else { return Vec::new() };
    let mut names = quoted(listed);
    let Some(of) = names.pop() else { return Vec::new() };
    let here = node_at(a, file, range);
    let is = |n: &SyntaxNode| matches!(n.kind(), VALUE_DECL | CLASS_DECL | ENUM_DECL | EXTEND_DECL);
    let Some(decl) = here.as_ref().and_then(|n| n.ancestors().find(is)) else { return Vec::new() };
    let has = |t: &&dovy_hir::TraitDef| t.name == of && names.iter().all(|n| t.members.iter().any(|m| m.name == *n));
    let Some(def) = a.hir.traits.iter().find(has) else { return Vec::new() };
    // `Source<Port>`: what the trait's parameters are here.
    let args = here.iter().flat_map(|n| n.descendants()).find(|n| n.kind() == TYPE_ARGS);
    let args: Vec<String> = args.iter().flat_map(|n| n.children()).map(|n| n.text().to_string()).collect();
    let params = def.generics.iter().map(|g| a.hir.params[g.0 as usize].name.clone());
    let given: Vec<(String, String)> = params.zip(args).collect();

    let text = &a.files[file].text;
    let start: usize = decl.text_range().start().into();
    let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = text[line..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let shown = decl.kind() == EXTEND_DECL || child(&decl, VISIBILITY).is_some_and(|v| v.text() == "pub");
    let mut code = Vec::new();
    for m in def.members.iter().filter(|m| names.contains(&m.name.as_str())) {
        let span = a.hir.func(m.func).span;
        let Some(header) = a.decl_node(span.file, span.range).and_then(|d| header_of(&d, &given)) else {
            return Vec::new();
        };
        let words = [(shown, "pub "), (m.is_static, "static "), (m.mutates, "mut ")];
        let words: String = words.iter().filter(|w| w.0).map(|w| w.1).collect();
        code.push(format!("{indent}    {words}{header} {{\n{indent}        {BODY_OF_NEW}\n{indent}    }}\n"));
    }
    let code = code.join("\n");
    let Some(body) = child(&decl, BODY) else {
        let end = decl.last_token().map_or(decl.text_range().end(), |t| t.text_range().end());
        return vec![(file, TextRange::empty(end), format!(" {{\n{code}{indent}}}"))];
    };
    let Some(close) = body.last_token().filter(|t| t.kind() == R_BRACE) else { return Vec::new() };
    let at: usize = close.text_range().start().into();
    let close_line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    if text[close_line..at].trim().is_empty() {
        let empty = body.children().all(|c| c.text_range().is_empty());
        let before = if empty { "" } else { "\n" };
        return vec![(file, TextRange::empty((close_line as u32).into()), format!("{before}{code}"))];
    }
    vec![(file, TextRange::empty(close.text_range().start()), format!("\n{code}{indent}"))]
}

/// The header of a member, `fun next(): T?`, with the trait's parameters as
/// `given`.
fn header_of(decl: &SyntaxNode, given: &[(String, String)]) -> Option<String> {
    let mut out = String::new();
    let mut started = false;
    for e in decl.children_with_tokens() {
        started |= matches!(e.kind(), FUN_KW | GET_KW);
        if matches!(e.kind(), FUN_BODY | CONTRACT) {
            break;
        }
        if !started {
            continue;
        }
        let tokens: Vec<_> = match e {
            NodeOrToken::Token(t) => vec![t],
            NodeOrToken::Node(n) => n.descendants_with_tokens().filter_map(NodeOrToken::into_token).collect(),
        };
        for t in tokens.iter().filter(|t| !matches!(t.kind(), COMMENT | DOC_COMMENT)) {
            let of = given.iter().find(|(p, _)| t.kind() == IDENT && p == t.text());
            out.push_str(of.map_or(t.text(), |(_, to)| to));
        }
    }
    started.then(|| out.trim_end().to_string())
}

/// The name that `message` says nothing has, when it is called at `range`,
/// and the function it would be: its parameters are of the types of what
/// it is given.
pub fn missing_function(a: &Analysis, file: usize, range: TextRange) -> Option<(String, Vec<Edit>)> {
    let path = node_at(a, file, range)?.ancestors().find(|n| n.kind() == PATH_EXPR && n.text_range() == range)?;
    let call = path.parent().filter(|n| n.kind() == CALL_EXPR && n.first_child().as_ref() == Some(&path))?;
    let name = path.text().to_string();
    let mut params: Vec<(String, String)> = Vec::new();
    for arg in child(&call, ARG_LIST)?.children().filter(|n| n.kind() == ARG) {
        let value = arg.children().last()?;
        let ty = type_of(a, file, &value)?;
        let written = child(&arg, NAME).or_else(|| last_name(&value));
        let base = written.map_or("value".to_string(), |n| n.text().to_string());
        let mut own = base.clone();
        let mut i = 2;
        while params.iter().any(|p| p.0 == own) {
            own = format!("{base}{i}");
            i += 1;
        }
        params.push((own, ty));
    }
    // A function given after the parentheses.
    if call.children().any(|n| n.kind() == LAMBDA) {
        return None;
    }
    let params: Vec<String> = params.into_iter().map(|(n, t)| format!("{n}: {t}")).collect();
    let gives = wanted(a, file, &call).filter(|t| t != "Unit").map(|t| format!(": {t}")).unwrap_or_default();
    let item = call.ancestors().take_while(|n| n.kind() != SOURCE_FILE).last()?;
    let code = format!("\n\nfun {name}({}){gives} {{\n    {BODY_OF_NEW}\n}}", params.join(", "));
    Some((name, vec![(file, TextRange::empty(item.text_range().end()), code)]))
}

/// The name that `a.b.c` or `c` ends with.
fn last_name(value: &SyntaxNode) -> Option<SyntaxNode> {
    matches!(value.kind(), PATH_EXPR | FIELD_EXPR)
        .then(|| value.descendants().filter(|n| n.kind() == NAME_REF).last())
        .flatten()
}

/// The type of an expression, as it is written: none for one that the
/// declaration of a function cannot name alone.
fn type_of(a: &Analysis, file: usize, value: &SyntaxNode) -> Option<String> {
    let range = value.text_range();
    let of_local = || {
        let f = a.func_at(file, range.start().into())?;
        let name = value.text().to_string();
        a.hir.func(f).body.as_ref()?.locals.iter().rev().find(|l| l.name == name).map(|l| l.ty)
    };
    let known = a.expr_with_range(file, range).or_else(|| of_local().filter(|_| value.kind() == PATH_EXPR));
    if let Some(ty) = known {
        let shown = a.hir.show(ty);
        // One that names a parameter of the function around means nothing in
        // another.
        let plain = !matches!(ty, Ty::Error | Ty::Never) && !shown.contains('{');
        return (plain && !type_parameters(value).iter().any(|p| names(&shown, p))).then_some(shown);
    }
    let token = value.first_token()?.kind();
    let literal = match (value.kind(), token) {
        (STRING_LIT, _) | (LITERAL, STR_OPEN | RAW_STRING) => "String",
        (LITERAL, INT_NUMBER) => "Int",
        (LITERAL, FLOAT_NUMBER) => "f64",
        (LITERAL, CHAR) => "Char",
        (LITERAL, TRUE_KW | FALSE_KW) => "Bool",
        _ => return None,
    };
    Some(literal.to_string())
}

fn names(shown: &str, name: &str) -> bool {
    shown.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == name)
}

fn type_parameters(at: &SyntaxNode) -> Vec<String> {
    let lists = at.ancestors().filter_map(|n| child(&n, TYPE_PARAMS));
    let params = lists.flat_map(|l| l.children().filter(|c| c.kind() == TYPE_PARAM).collect::<Vec<_>>());
    params.filter_map(|p| child(&p, NAME)).map(|n| n.text().to_string()).collect()
}

/// The type that the place of `call` wants, where it says one.
fn wanted(a: &Analysis, file: usize, call: &SyntaxNode) -> Option<String> {
    let parent = call.parent()?;
    let first = parent.first_child().as_ref() == Some(call);
    let result = || {
        let decl = call.ancestors().find(|n| matches!(n.kind(), FUN_DECL | LAMBDA))?;
        child(&decl, RET_TYPE)?.children().last().map(|t| t.text().to_string())
    };
    match parent.kind() {
        PAREN_EXPR => wanted(a, file, &parent),
        LOCAL_DECL => {
            let of_type = |k| matches!(k, PATH_TYPE | NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE);
            parent.children().find(|n| of_type(n.kind())).map(|t| t.text().to_string())
        }
        RETURN_EXPR => result(),
        FUN_BODY => result(),
        // The last one of a function's block is its result.
        EXPR_STMT => {
            let block = parent.parent().filter(|b| b.children().last().as_ref() == Some(&parent))?;
            block.parent().filter(|b| b.kind() == FUN_BODY).and_then(|_| result())
        }
        IF_EXPR | WHILE_STMT if first => Some("Bool".into()),
        ASSERT_STMT => Some("Bool".into()),
        PREFIX_EXPR if parent.first_token().is_some_and(|t| t.kind() == NOT_KW) => Some("Bool".into()),
        BIN_EXPR => {
            if parent.children_with_tokens().any(|e| matches!(e.kind(), AND_KW | OR_KW)) {
                return Some("Bool".into());
            }
            type_of(a, file, &parent.children().find(|n| n != call)?)
        }
        ARG => {
            let list = parent.parent()?;
            let outer = list.parent()?;
            if outer.first_child().is_some_and(|c| c.text() == "print") {
                return Some("String".into());
            }
            let (_, args, func) = completion::call_at(a, file, usize::from(list.text_range().start()) + 1)?;
            let params: Vec<_> = a.hir.func(func).params.iter().filter(|p| p.name != "self").collect();
            let named = child(&parent, NAME).map(|n| n.text().to_string());
            let at = args.children().filter(|n| n.kind() == ARG).position(|n| n == parent)?;
            let param = match named {
                Some(n) => params.into_iter().find(|p| p.name == n)?,
                None => *params.get(at)?,
            };
            (!matches!(param.ty, Ty::Param(_))).then(|| a.hir.show(param.ty))
        }
        _ => None,
    }
}
