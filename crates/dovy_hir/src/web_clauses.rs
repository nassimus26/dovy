// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `requires` of a controller's route (chapters 24.5 and 32.6). Its call
//! is made for a request, so what breaks a clause is told in a 400, as what
//! breaks a constraint is, and the route is not called.

use dovy_syntax::{SyntaxKind::*, TextRange};

use crate::collect::{Cx, Source};
use crate::contracts::Given;
use crate::{AdtId, FuncId};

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
    let Source::Fun { node, .. } = &cx.sources[f.0 as usize] else { return None };
    // Those of a trait's member name its parameters: a call checks them.
    let mut written = node.children().filter(|n| n.kind() == CONTRACT);
    written.find(|n| n.first_token().is_some_and(|t| t.kind() == REQUIRES_KW))?;
    let clauses: Vec<_> = cx.hir.contracts.get(&f)?.iter().filter(|c| !c.ensures).cloned().collect();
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
        let said = c.text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
        tests += &format!(
            "    if not ({}) {{\n        return [{violation}(\"{path}\", \"must meet `{said}`\", \"requires\")]\n    }}\n",
            c.text
        );
    }
    let asks: Vec<String> = params.iter().map(|p| format!("{}: {}", p.name, cx.hir.show(p.ty))).collect();
    let method = format!("__asks_{name}");
    let text = format!("pub fun {method}({}): List<{violation}> {{\n{tests}    return []\n}}\n", asks.join(", "));
    crate::derive::add_member(cx, id, file, at, &method, &text, false);
    if met.is_empty() {
        return Some((method, name.into()));
    }
    let through = format!("__met_{name}");
    let ret = cx.hir.show(cx.hir.funcs[f.0 as usize].ret);
    let given: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let text =
        format!("fun {through}({}): {ret} {{\n{met}    return {name}({})\n}}\n", asks.join(", "), given.join(", "));
    crate::derive::add_member(cx, id, file, at, &through, &text, false);
    Some((method, through))
}
