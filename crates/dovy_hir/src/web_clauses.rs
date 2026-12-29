// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `requires` of a controller's route (chapters 24.5 and 32.6). Its call
//! is made for a request, so what breaks a clause is told in a 400, as what
//! breaks a constraint is, and the route is not called. A field of a
//! `@GraphQL` class answers with an error at its path in the same way.

use dovy_syntax::{SyntaxKind::*, TextRange};

use crate::collect::{Cx, Source};
use crate::contracts::{Clause, Given};
use crate::{AdtId, FuncId};

/// The `requires` that `f` writes.
fn asked(cx: &Cx, f: FuncId) -> Option<Vec<Clause>> {
    let Source::Fun { node, .. } = &cx.sources[f.0 as usize] else { return None };
    // Those of a trait's member name its parameters: a call checks them.
    let mut written = node.children().filter(|n| n.kind() == CONTRACT);
    written.find(|n| n.first_token().is_some_and(|t| t.kind() == REQUIRES_KW))?;
    Some(cx.hir.contracts.get(&f)?.iter().filter(|c| !c.ensures).cloned().collect())
}

/// The text of `c`, inside a string of the code that is written.
fn quoted(c: &Clause) -> String {
    c.text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")
}

/// The parameters of `f` as its method that tests them has them.
fn header(cx: &Cx, f: FuncId) -> String {
    let params = &cx.hir.funcs[f.0 as usize].params;
    params.iter().map(|p| format!("{}: {}", p.name, cx.hir.show(p.ty))).collect::<Vec<_>>().join(", ")
}

/// Gives the `@GraphQL` class `id` a method that says which `requires` of
/// its field `name`, the method `f`, the arguments of a request break: the
/// first, since one may rest on those before it. The method's name.
pub(crate) fn of_field(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    at: TextRange,
    name: &str,
    f: FuncId,
    gql: &str,
) -> Option<String> {
    let mut tests = String::new();
    for c in asked(cx, f)? {
        tests += &format!(
            "    if not ({}) {{\n        return {gql}.GraphQLFailure(\"must meet `{}`\", __path)\n    }}\n",
            c.text,
            quoted(&c)
        );
    }
    let method = format!("__gql_asks_{name}");
    let params = header(cx, f);
    let sep = if params.is_empty() { "" } else { ", " };
    let text =
        format!("fun {method}({params}{sep}__path: String): {gql}.GraphQLFailure? {{\n{tests}    return null\n}}\n");
    crate::derive::add_member(cx, id, file, at, &method, &text, false);
    Some(method)
}

/// Gives the controller `id` a method that says which `requires` of the
/// route `f`, its method `name`, the values read from a request break: the
/// first, since one may rest on those before it. The method's name, and
/// that of the method which calls the route.
pub(crate) fn add(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    at: TextRange,
    name: &str,
    f: FuncId,
) -> Option<(String, String)> {
    let clauses = asked(cx, f)?;
    let params = cx.hir.funcs[f.0 as usize].params.clone();
    let violation = crate::signatures::validation_call(cx, file, "Violation")?;
    let mut tests = String::new();
    let mut met = String::new();
    for c in &clauses {
        // A call counts on a predicate that was tested just before it.
        if !c.calls.is_empty() {
            met += &format!("    require({})\n", c.text);
        }
        // A clause on one parameter is told of it.
        let mut of: Vec<usize> = c.named.iter().filter_map(|n| n.param).collect();
        of.extend(c.calls.iter().flat_map(|c| &c.args).filter_map(|a| match a {
            Given::Param(i) => Some(*i),
            _ => None,
        }));
        of.sort();
        of.dedup();
        let path = match of.as_slice() {
            [one] => params.get(*one).map_or("", |p| &p.name),
            _ => "",
        };
        let said = quoted(c);
        tests += &format!(
            "    if not ({}) {{\n        return [{violation}(\"{path}\", \"must meet `{said}`\", \"requires\")]\n    }}\n",
            c.text
        );
    }
    let asks = header(cx, f);
    let method = format!("__asks_{name}");
    let text = format!("pub fun {method}({}): List<{violation}> {{\n{tests}    return []\n}}\n", asks);
    crate::derive::add_member(cx, id, file, at, &method, &text, false);
    if met.is_empty() {
        return Some((method, name.into()));
    }
    let through = format!("__met_{name}");
    let ret = cx.hir.show(cx.hir.funcs[f.0 as usize].ret);
    let given: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let text = format!("fun {through}({}): {ret} {{\n{met}    return {name}({})\n}}\n", asks, given.join(", "));
    crate::derive::add_member(cx, id, file, at, &through, &text, false);
    Some((method, through))
}
