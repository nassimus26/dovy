// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `requires` of an `@Export` function (chapters 15.2 and 32.6). No call
//! written in the program passes what C gives it, so C calls a function made
//! here, its gate, whose call to the function checks the clauses. An `@On`
//! handler whose `requires` calls a predicate has one too (24.9): the topic
//! is given the gate, which tests the predicate.

use dovy_syntax::{SyntaxKind::*, SyntaxNode, TextRange};

use crate::collect::{Cx, RetState, Source, child};
use crate::{FuncDef, FuncId};

/// What an annotation that registers the function `f`, declared by `decl`,
/// is given: its gate when a `requires` calls a predicate, or `f`.
pub(crate) fn registered(cx: &mut Cx, f: FuncId, file: usize, decl: &SyntaxNode) -> FuncId {
    let asks = cx.hir.contracts.get(&f).is_some_and(|all| all.iter().any(|c| !c.ensures && !c.calls.is_empty()));
    if asks && !cx.hir.gates.contains_key(&f) {
        let at = child(decl, NAME).map_or(decl.text_range(), |n| n.text_range());
        add(cx, f, file, decl, at);
    }
    cx.hir.gates.get(&f).copied().unwrap_or(f)
}

/// Makes the gate of the exported function `f`, declared by `decl` with its
/// name at `at`, when it has a `requires`.
pub(crate) fn add(cx: &mut Cx, f: FuncId, file: usize, decl: &SyntaxNode, at: TextRange) {
    let Some(clauses) = cx.hir.contracts.get(&f).filter(|all| all.iter().any(|c| !c.ensures)) else { return };
    // A call counts on a predicate that was tested just before it.
    let met: String = clauses
        .iter()
        .filter(|c| !c.ensures && !c.calls.is_empty())
        .map(|c| format!("    require({})\n", c.text))
        .collect();
    let def = cx.hir.funcs[f.0 as usize].clone();
    if cx.ret_state[f.0 as usize] != RetState::Known {
        let what = format!(
            "`{}` has a `requires`, and a function that the compiler writes calls it, so its result type is written",
            def.name
        );
        cx.error(file, at, what, Some("write it after the parameters, `: Unit` when it gives nothing".into()));
        return;
    }
    let names: Vec<&str> = def.params.iter().map(|p| p.name.as_str()).collect();
    let mut call = format!("{}({})", def.name, names.join(", "));
    let marks = decl.children().filter(|n| n.kind() == MODIFIERS);
    if marks.flat_map(|m| m.children_with_tokens()).any(|t| t.kind() == UNSAFE_KW) {
        call = format!("unsafe {{ {call} }}");
    }
    let back = if def.ret == crate::Ty::Unit { "" } else { "return " };
    let name = format!("__entry_{}", def.name);
    // Its types are those of `f`, given below.
    let header: Vec<String> = names.iter().map(|n| format!("{n}: Int")).collect();
    let text = format!("fun {name}({}) {{\n{met}    {back}{call}\n}}\n", header.join(", "));
    let parse = dovy_syntax::parse(&text);
    assert!(parse.errors().is_empty(), "the gate of `{}` parses:\n{text}\n{:?}", def.name, parse.errors());
    let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return };
    let gate = FuncDef { name, ..def };
    let gate = cx.add_func(gate, Source::Generated { file, node, at }, RetState::Known);
    cx.hir.funcs[gate.0 as usize].span.range = at;
    cx.hir.gates.insert(f, gate);
}
