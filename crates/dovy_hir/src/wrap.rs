// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Annotations that act (chapter 13.6): `apply` that wraps a function with
//! `target.wrap { call -> ... }`, and `apply` that adds an entry to a
//! compile-time registry with `registry.add(entry)`.
//!
//! A wrap block becomes a function of the annotation's package, written by
//! the compiler, so the names it uses mean what they mean where it was
//! written. It is generic over the arguments (`target.argsType`) and the
//! result (`target.returnType`) of the function it wraps, and expanded for
//! each function like a reflective function (13.5), so it is checked again
//! with the real types, and `comptime if` can ask whether the result is a
//! `Result`. The annotated function keeps its name and signature; its body
//! moves to a function of its own, which the outermost annotation's block
//! reaches through `call.proceed()`, through the inner ones in turn. A
//! `lazy let` at the start of a wrap block is made once for each function
//! wrapped, such as the cache of `@Cached`.
//!
//! A registry, `comptime let jobs = Registry<Job>()`, becomes a `lazy let`
//! holding every entry the annotations added, in source order.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::ast::{self, AstNode};
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Item, RetState, Source, child, initializer, name_of, written_type};
use crate::{AnnId, Annotated, FuncId, FuncKind};

/// What an annotation's `apply` does.
#[derive(Debug, Clone)]
pub(crate) enum Act {
    /// `target.wrap { call -> ... }`: the lambda.
    Wrap { call: String, lambda: SyntaxNode },
    /// `registry.add(entry)`.
    Register { registry: String, entry: SyntaxNode },
    /// `apply(target: TypeDecl) { ... }` that reads the type through
    /// reflection and reports what it finds (13.9): the block.
    Check { block: SyntaxNode },
}

/// The methods a wrapping annotation written on a type applies to (13.6):
/// the `pub` ones, or all with `members = Members.All`, narrowed by
/// `only` and `except`, names or `*` patterns.
#[derive(Debug, Clone, Default)]
pub(crate) struct Choice {
    pub only: Option<Vec<String>>,
    pub except: Vec<String>,
    pub all: bool,
}

/// Whether `name` matches `pattern`, where `*` stands for any text.
fn matches_pattern(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let mut rest = name;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            match rest.strip_prefix(part) {
                Some(r) => rest = r,
                None => return false,
            }
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            match rest.find(part) {
                Some(at) => rest = &rest[at + part.len()..],
                None => return false,
            }
        }
    }
    true
}

/// The `extend` block the function `f` is written in, as an owner of
/// annotations.
fn block_of(cx: &Cx, f: FuncId) -> Option<Annotated> {
    let Source::Fun { file, node } = &cx.sources[f.0 as usize] else { return None };
    let block = node.parent()?.parent().filter(|b| b.kind() == EXTEND_DECL)?;
    Some(Annotated::Extend(*file as u32, u32::from(block.text_range().start())))
}

/// The functions the use `u` of a wrapping annotation on a type or an
/// `extend` block wraps: those written in its body, in the order declared.
fn chosen_methods(cx: &mut Cx, u: &crate::AnnotationUse) -> Vec<FuncId> {
    let choice = cx.type_wraps.get(&(u.owner, u.ann)).cloned().unwrap_or_default();
    let inside: Vec<(String, FuncId, bool)> = match u.owner {
        Annotated::Adt(adt) => cx.members[adt.0 as usize]
            .iter()
            .filter_map(|(name, m)| match m {
                crate::collect::Member::Method(f) => Some((name.clone(), *f)),
                _ => None,
            })
            .filter(|(_, f)| {
                matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { adt: a, .. } if a == adt)
                    && block_of(cx, *f).is_none()
            })
            .map(|(name, f)| {
                let open = cx.member_vis[adt.0 as usize].get(&name).is_none_or(|v| *v == crate::collect::Vis::Pub);
                (name, f, open)
            })
            .collect(),
        _ => (0..cx.hir.funcs.len() as u32)
            .map(FuncId)
            .filter(|f| {
                !matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Static { .. }) && block_of(cx, *f) == Some(u.owner)
            })
            .filter_map(|f| {
                let Source::Fun { node, .. } = &cx.sources[f.0 as usize] else { return None };
                // What implements a trait is as open as the trait.
                let block = node.parent().and_then(|b| b.parent());
                let open = block.is_some_and(|b| child(&b, PARENTS).is_some())
                    || matches!(crate::collect::vis_of(node), crate::collect::Vis::Pub);
                Some((name_of(node)?.0, f, open))
            })
            .collect(),
    };
    // What the type's annotation, or the method, leaves out by name.
    let mut left: Vec<(FuncId, AnnId, &'static str)> = Vec::new();
    for (name, f, open) in &inside {
        let written = !name.starts_with("__") && matches!(cx.sources[f.0 as usize], Source::Fun { .. });
        let why = if !written || !(choice.all || *open) {
            continue;
        } else if cx.unwrapped.get(f).is_some_and(|list| list.contains(&u.ann)) {
            "`@Unwrapped`"
        } else if choice.except.iter().any(|p| matches_pattern(p, name)) {
            "`except`"
        } else if choice.only.as_ref().is_some_and(|only| !only.iter().any(|p| matches_pattern(p, name))) {
            "`only`"
        } else {
            continue;
        };
        left.push((*f, u.ann, why));
    }
    left.sort_by_key(|(f, ..)| f.0);
    let mut found: Vec<FuncId> = inside
        .into_iter()
        .filter(|(name, f, open)| {
            !name.starts_with("__")
                && matches!(cx.sources[f.0 as usize], Source::Fun { .. })
                && (choice.all || *open)
                && choice.only.as_ref().is_none_or(|only| only.iter().any(|p| matches_pattern(p, name)))
                && !choice.except.iter().any(|p| matches_pattern(p, name))
                && !cx.unwrapped.get(f).is_some_and(|list| list.contains(&u.ann))
                && !crate::security::opts_out(cx, *f, u)
                && !cx.hir.annotations.iter().any(|o| o.owner == Annotated::Func(*f) && o.ann == u.ann)
        })
        .map(|(_, f, _)| f)
        .collect();
    found.sort_by_key(|f| f.0);
    cx.hir.exempt.extend(left);
    found
}

#[derive(Debug, Clone)]
pub(crate) struct Apply {
    pub ann: AnnId,
    pub file: usize,
    /// The name of `apply`'s parameter: `target`.
    pub target: String,
    /// The annotation's parameters, with their types as written.
    pub params: Vec<(String, String)>,
    pub act: Act,
    /// The functions made for it: the wrap block and the `lazy let`
    /// initializers of a wrap, made at the first use.
    made: Option<Made>,
}

/// `comptime fun finish(uses: List<Use<A, FunctionDecl>>) { ... }` of an
/// annotation (13.9): the name of its parameter, and its block.
#[derive(Debug, Clone)]
pub(crate) struct Finish {
    pub ann: AnnId,
    pub file: usize,
    pub uses: String,
    pub block: SyntaxNode,
}

#[derive(Debug, Clone)]
struct Made {
    template: FuncId,
    /// Each `lazy let` at the start of the block: its name and its
    /// initializer function.
    states: Vec<(String, FuncId)>,
    /// Whether the block asks for the arguments by name.
    shows: bool,
    /// Whether the block reads `call.site`: the wrapped function then
    /// takes the call's site as a hidden last parameter (13.2).
    sites: bool,
    /// Whether the block reads `target.declaringType` or `call.receiver`:
    /// the template takes their types, and the receiver, too.
    typed: bool,
}

/// The hidden parameter giving a wrapped function its call's site: filled
/// at each call like a `@CallSite` parameter, never written.
pub(crate) const SITE_PARAM: &str = "__dovy_site";

/// The parameters every component takes without declaring them (30.2),
/// each with the prelude function giving its default.
pub(crate) const VIEW_PARAMS: [(&str, &str); 3] =
    [("modifier", "__noViewModifier"), ("key", "__noViewKey"), ("ref", "__noViewRef")];

/// Whether a parameter is one of those a component takes without
/// declaring it: its default is one of the prelude's `__noView...`.
pub(crate) fn is_view_param(cx: &Cx, p: &crate::Param) -> bool {
    p.default.is_some_and(|d| cx.hir.funcs[d.0 as usize].name.starts_with("__noView"))
}

fn view_param_text(name: &str) -> &'static str {
    match name {
        "modifier" => "(any ViewModifier)?",
        "key" => "(any Hash)?",
        _ => "(any ViewRef)?",
    }
}

/// The type of a component's undeclared parameter, from the prelude.
fn view_param_type(cx: &mut Cx, file: usize, name: &str) -> Option<crate::Ty> {
    let tr = match name {
        "modifier" => "ViewModifier",
        "key" => "Hash",
        _ => "ViewRef",
    };
    let Some(Item::Trait(id)) = cx.lookup(file, tr) else { return None };
    let d = cx.hir.dyn_(crate::TraitRef { trait_: id, args: Vec::new() });
    Some(cx.hir.nullable(d))
}

/// `comptime let name = Registry<E>()`.
#[derive(Debug, Clone)]
pub(crate) struct RegistryDecl {
    pub file: usize,
    pub name: String,
    pub elem: String,
    pub public: bool,
    pub range: TextRange,
}

/// The block of `fun apply(...) { ... }`.
fn block_of_fun(fun: &SyntaxNode) -> Option<SyntaxNode> {
    child(fun, BLOCK).or_else(|| child(fun, FUN_BODY).and_then(|b| child(&b, BLOCK)))
}

/// Whether the statement `s` of an `apply` is one that another part of the
/// compiler runs: what generates code, wraps, gives a fact, implements a
/// trait or adds to a registry.
fn acts(s: &SyntaxNode, target: &str) -> bool {
    let call = if s.kind() == CALL_EXPR { Some(s.clone()) } else { child(s, CALL_EXPR) };
    call.and_then(|c| c.children().next()).is_some_and(|callee| {
        let text = callee.text().to_string();
        text == "emitResource"
            || ["addMethod", "addStaticMethod", "addNestedType", "addDeclaration", "wrap", "gives"]
                .iter()
                .any(|m| text == format!("{target}.{m}"))
            || callee.kind() == FIELD_EXPR && child(&callee, NAME_REF).is_some_and(|n| n.text() == "add")
    })
}

/// Whether the block of a function's `apply` reads the function: it has a
/// statement of its own, and not only names for what the others use.
fn checks(block: &SyntaxNode, target: &str) -> bool {
    block.children().any(|s| s.kind() != LOCAL_DECL && !acts(&s, target))
}

/// Read the body of `annotation Name(...) on ... { comptime fun apply(target: FunctionDecl) ... }`.
pub(crate) fn read_apply(cx: &mut Cx, file: usize, ann: AnnId, decl: &SyntaxNode, body: &SyntaxNode) {
    let named =
        |name: &str| body.descendants().find(|n| n.kind() == FUN_DECL && name_of(n).is_some_and(|(x, _)| x == name));
    let finish = named("finish");
    if let Some(fun) = &finish {
        let uses = child(fun, PARAM_LIST)
            .and_then(|l| l.children().find(|p| p.kind() == PARAM))
            .and_then(|p| name_of(&p))
            .map(|(n, _)| n);
        let block = child(fun, BLOCK).or_else(|| child(fun, FUN_BODY).and_then(|b| child(&b, BLOCK)));
        let (Some(uses), Some(block)) = (uses, block) else {
            cx.error(
                file,
                fun.text_range(),
                "`finish` takes every use, and has a block: `comptime fun finish(uses: List<Use<A, FunctionDecl>>) { ... }`"
                    .to_string(),
                None,
            );
            return;
        };
        cx.finishes.push(Finish { ann, file, uses, block });
    }
    let Some(fun) = named("apply") else {
        if finish.is_some() {
            return;
        }
        cx.error(
            file,
            body.text_range(),
            "an annotation's body declares `comptime fun apply(target: FunctionDecl)`".to_string(),
            None,
        );
        return;
    };
    let target = child(&fun, PARAM_LIST)
        .and_then(|l| l.children().find(|p| p.kind() == PARAM))
        .and_then(|p| name_of(&p))
        .map(|(n, _)| n);
    let Some(target) = target else {
        cx.error(
            file,
            fun.text_range(),
            "`apply` takes the declaration: `apply(target: FunctionDecl)`".to_string(),
            None,
        );
        return;
    };
    let mut params = Vec::new();
    if let Some(header) = decl.children().find(|n| n.kind() == HEADER) {
        for f in header.children().filter(|n| n.kind() == FIELD) {
            let (Some((pname, _)), Some(t)) =
                (name_of(&f), f.children().find(|n| crate::collect::is_type_node(n.kind())))
            else {
                continue;
            };
            params.push((pname, t.text().to_string()));
        }
    }
    let target_type = child(&fun, PARAM_LIST)
        .and_then(|l| l.children().find(|p| p.kind() == PARAM))
        .and_then(|p| written_type(&p))
        .map(|t| t.text().to_string());
    let calls: Vec<SyntaxNode> = fun.descendants().filter(|n| n.kind() == CALL_EXPR).collect();
    let gives = format!("{target}.gives");
    let mut given = false;
    for c in calls.iter().filter(|c| c.children().next().is_some_and(|f| f.text().to_string() == gives)) {
        let params = params.iter().map(|p| p.0.clone()).collect();
        cx.fact_gives.push(crate::named::Gives { ann, file, call: c.clone(), params });
        given = true;
    }
    let wrap =
        calls.iter().find(|c| c.children().next().is_some_and(|f| f.text().to_string() == format!("{target}.wrap")));
    // On a trait it has run whole, before anything was declared.
    if target_type.as_deref() == Some("TraitDecl") {
        return;
    }
    let of_type = target_type.as_deref() == Some("TypeDecl");
    // What a function's `apply` does besides wrapping, registering or
    // giving a fact reads the function, as that of a type does.
    if !of_type && let Some(block) = block_of_fun(&fun).filter(|b| checks(b, &target)) {
        let (target, params) = (target.clone(), params.clone());
        cx.applies.push(Apply { ann, file, target, params, act: Act::Check { block }, made: None });
        given = true;
    }
    let act = if let Some(c) = wrap {
        let Some(lambda) = c.descendants().find(|n| n.kind() == LAMBDA) else {
            cx.error(
                file,
                c.text_range(),
                "`target.wrap` takes a block: `target.wrap { call -> ... }`".to_string(),
                None,
            );
            return;
        };
        let call = child(&lambda, LAMBDA_PARAMS)
            .and_then(|ps| ps.children().find(|p| p.kind() == LAMBDA_PARAM))
            .map(|p| p.text().to_string().trim().to_string());
        let Some(call) = call else {
            cx.error(file, lambda.text_range(), "the wrap block names the call: `{ call -> ... }`".to_string(), None);
            return;
        };
        Act::Wrap { call, lambda }
    } else if of_type {
        let Some(block) = block_of_fun(&fun) else {
            cx.error(
                file,
                fun.text_range(),
                "`apply` on a type has a block: `comptime fun apply(target: TypeDecl) { ... }`".to_string(),
                None,
            );
            return;
        };
        Act::Check { block }
    } else {
        let add = calls.iter().find_map(|c| {
            let callee = c.children().next()?;
            if callee.kind() != FIELD_EXPR {
                return None;
            }
            let base = callee.children().next().filter(|b| b.kind() == PATH_EXPR)?;
            let name = callee.children().find(|n| n.kind() == NAME_REF)?;
            if name.text() != "add" {
                return None;
            }
            let entry = c.children().find_map(ast::ArgList::cast)?.args().next()?.expr()?;
            Some((base.text().to_string(), entry))
        });
        match add {
            Some((registry, entry)) => Act::Register { registry, entry },
            None if given => return,
            None => {
                cx.not_yet(
                    file,
                    fun.text_range(),
                    "an `apply` that neither reads the function, wraps it (`target.wrap { }`) nor adds it to a registry",
                );
                return;
            }
        }
    };
    cx.applies.push(Apply { ann, file, target, params, act, made: None });
}

/// `comptime let name = Registry<E>()` at the top of a file.
pub(crate) fn comptime_let(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let pat = decl.children().find(|n| n.kind() == BIND_PAT);
    let Some((name, range)) = pat.as_ref().and_then(name_of) else {
        cx.error(file, decl.text_range(), "a `comptime let` binds one name".to_string(), None);
        return;
    };
    let elem = initializer(decl).and_then(|e| {
        let text: String = e.text().to_string().chars().filter(|c| !c.is_whitespace()).collect();
        Some(text.strip_prefix("Registry<")?.strip_suffix(">()")?.to_string())
    });
    let Some(elem) = elem else {
        cx.not_yet(file, range, "a `comptime let` other than a registry, `Registry<Entry>()`,");
        return;
    };
    let public = decl.descendants_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == PUB_KW);
    cx.registries.push(RegistryDecl { file, name, elem, public, range });
}

/// Replace `target.argsType` and `target.returnType` by the type
/// parameters of the generated function, `target_argsType` and
/// `target_returnType`: names of the same length, so the code keeps its
/// positions.
fn types_named(text: &str, target: &str) -> String {
    let mut out = text.to_string();
    for from in ["argsType", "returnType", "declaringType"] {
        out = renamed(&out, target, from);
    }
    out
}

/// `target.from` written `target_from`, wherever it stands alone in `text`.
fn renamed(text: &str, target: &str, from: &str) -> String {
    let mut out = text.to_string();
    {
        let pat = format!("{target}.{from}");
        let mut result = String::new();
        let mut rest = out.as_str();
        while let Some(i) = rest.find(&pat) {
            let before = rest[..i].chars().last();
            let after = rest[i + pat.len()..].chars().next();
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            result.push_str(&rest[..i]);
            if word(before) || word(after) {
                result.push_str(&pat);
            } else {
                result.push_str(&format!("{target}_{from}"));
            }
            rest = &rest[i + pat.len()..];
        }
        result.push_str(rest);
        out = result;
    }
    out
}

/// A function made from code of the annotation's own file: `header`,
/// then `body` at the position it has in that file, so its errors point
/// at it. When the header does not fit before it, the function is placed
/// at the whole block instead.
pub(crate) fn placed_fun(
    cx: &mut Cx,
    file: usize,
    at: TextRange,
    name: &str,
    header: &str,
    offset: usize,
    body: &str,
) -> Option<FuncId> {
    let loose = format!("{header}\n{body}\n}}\n");
    if header.len() + 1 > offset {
        return generated_fun(cx, file, at, name, &loose);
    }
    let text = format!("{header}{}{body}\n}}\n", " ".repeat(offset - header.len()));
    let parse = dovy_syntax::parse(&text);
    if !parse.errors().is_empty() {
        return generated_fun(cx, file, at, name, &loose);
    }
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let f = crate::collect::fun_signature(cx, file, &node, name.to_string(), FuncKind::Free, None, false)?;
    cx.sources[f.0 as usize] = Source::Fun { file, node };
    cx.hir.funcs[f.0 as usize].span.range = at;
    Some(f)
}

/// Parse a generated function and declare it in `file`, its code placed
/// at `at`.
pub(crate) fn generated_fun(cx: &mut Cx, file: usize, at: TextRange, name: &str, text: &str) -> Option<FuncId> {
    let parse = dovy_syntax::parse(text);
    if !parse.errors().is_empty() {
        cx.not_yet(file, at, &format!("the code generated for this annotation, which is\n{text}\n"));
        return None;
    }
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let f = crate::collect::fun_signature(cx, file, &node, name.to_string(), FuncKind::Free, None, false)?;
    cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at };
    cx.hir.funcs[f.0 as usize].span.range = at;
    Some(f)
}

/// Make the functions of a wrap annotation, once.
fn make(cx: &mut Cx, k: usize) -> Option<Made> {
    if let Some(m) = &cx.applies[k].made {
        return Some(m.clone());
    }
    let a = cx.applies[k].clone();
    let Act::Wrap { call, lambda } = &a.act else { return None };
    let at = lambda.text_range();
    let n = a.ann.0;
    // The block's statements: leading `lazy let`s, then the rest.
    let stmts: Vec<SyntaxNode> = lambda.children().filter(|c| c.kind() != LAMBDA_PARAMS).collect();
    let is_lazy = |s: &SyntaxNode| {
        s.descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| !t.kind().is_trivia())
            .is_some_and(|t| t.text() == "lazy")
    };
    let leading = stmts.iter().take_while(|s| is_lazy(s)).count();
    let whole = lambda.text().to_string();
    let typed = whole.contains(&format!("{}.declaringType", a.target)) || renamed(&whole, call, "receiver") != whole;
    let tparams = if typed {
        format!("<{0}_argsType, {0}_returnType, {0}_declaringType, {0}_receiverType>", a.target)
    } else {
        format!("<{0}_argsType, {0}_returnType>", a.target)
    };
    let params: String = a.params.iter().map(|(p, t)| format!(", {p}: {}", types_named(t, &a.target))).collect();
    let mut states = Vec::new();
    let mut state_params = String::new();
    for (j, s) in stmts[..leading].iter().enumerate() {
        let name = s.descendants().find(|n| n.kind() == NAME).map(|n| n.text().to_string());
        let (Some(name), Some(ty), Some(init)) = (name, written_type(s), initializer(s)) else {
            cx.error(
                a.file,
                s.text_range(),
                "a `lazy let` of a wrap block names its type: `lazy let cache: Cache<target.argsType, target.returnType> = ...`"
                    .to_string(),
                None,
            );
            return None;
        };
        let ty = types_named(&ty.text().to_string(), &a.target);
        let offset = usize::from(init.text_range().start());
        let init = types_named(&init.text().to_string(), &a.target);
        let header = format!("fun __dovy_winit{n}_{j}{tparams}({}: WrapTarget{params}): {ty} {{ return", a.target);
        let label = format!("@{}.{name}", ann_name(cx, a.ann));
        let f = placed_fun(cx, a.file, s.text_range(), &label, &header, offset, &init)?;
        cx.reflect.reflective.insert(f);
        state_params.push_str(&format!(", {name}: {ty}"));
        states.push((name, f));
    }
    // The text after the arrow, or after the last `lazy let`.
    let start = match stmts[..leading].last() {
        Some(s) => s.text_range().end(),
        None => lambda
            .descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| t.kind() == ARROW)
            .map_or(at.start() + dovy_syntax::TextSize::from(1), |t| t.text_range().end()),
    };
    let end = lambda
        .children_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| t.kind() == R_BRACE)
        .last()
        .map_or(at.end(), |t| t.text_range().start());
    let base = at.start();
    let rest = &whole[usize::from(start - base)..usize::from(end - base)];
    let rest = renamed(&types_named(rest, &a.target), call, "receiver");
    let shows = rest.contains(&format!("{call}.argument("));
    let sites = rest.contains(&format!("{call}.site"));
    let receiver = if typed { format!(", {call}_receiver: {}_receiverType", a.target) } else { String::new() };
    let header = format!(
        "fun __dovy_wrap{n}{tparams}({0}: WrapTarget, {call}: WrappedCall<{0}_argsType, {0}_returnType>{receiver}{state_params}{params}): {0}_returnType {{",
        a.target
    );
    let label = format!("@{}", ann_name(cx, a.ann));
    let template = placed_fun(cx, a.file, at, &label, &header, usize::from(start), &rest)?;
    cx.reflect.reflective.insert(template);
    let made = Made { template, states, shows, sites, typed };
    cx.applies[k].made = Some(made.clone());
    Some(made)
}

fn ann_name(cx: &Cx, a: AnnId) -> String {
    cx.hir.annotation_defs[a.0 as usize].name.clone()
}

/// The function a registry entry or a wrap names, by a name only
/// generated code uses.
fn bind(cx: &mut Cx, file: usize, name: String, f: FuncId) -> String {
    cx.insert_item(file, name.clone(), Item::Func(f));
    name
}

/// What a wrapped or registered function looks like to generated code.
struct Shape {
    file: usize,
    node: SyntaxNode,
    /// The class or value whose method it is.
    method: Option<crate::AdtId>,
    /// A `mut fun` of a value: the wrapper works on a copy of `self`
    /// and writes it back once the wrap returns.
    mutates: bool,
    /// As written: a method's own name, without its type's.
    name: String,
    qualified: String,
    params: Vec<(String, String)>,
    /// How each parameter takes its argument.
    modes: Vec<Mode>,
    ret: String,
    /// The type a static function is called on.
    on: Option<String>,
    /// Whether it is an extension: the next level is one too.
    extension: bool,
    /// The type it is declared in, or the receiver of an extension, as
    /// written; `Unit` for a function of a package.
    declaring: String,
    /// The type parameters a call of it gives, `<T, U>`.
    targs: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Plain,
    Inout,
    Lazy,
    Variadic,
}

impl Shape {
    /// The type of the arguments as one value: one parameter's type, a
    /// tuple of several, or `Unit`. A `T...` is the list of its values and
    /// a `lazy T` a function computing it.
    fn args_type(&self) -> String {
        let types: Vec<String> = self
            .params
            .iter()
            .zip(&self.modes)
            .map(|((_, t), m)| match m {
                Mode::Variadic => format!("List<{t}>"),
                Mode::Lazy => format!("(() -> {t})"),
                _ => t.clone(),
            })
            .collect();
        match types.len() {
            0 => "Unit".to_string(),
            1 => types[0].clone(),
            _ => format!("({})", types.join(", ")),
        }
    }
}

fn shape(cx: &mut Cx, f: FuncId, at: (usize, TextRange), wrap: bool) -> Option<Shape> {
    let def = cx.hir.funcs[f.0 as usize].clone();
    let Source::Fun { file, node } = cx.sources[f.0 as usize].clone() else {
        cx.not_yet(at.0, at.1, "an annotation that acts on a function the compiler wrote");
        return None;
    };
    let extension = matches!(def.kind, FuncKind::Extension { .. });
    let method = match def.kind {
        FuncKind::Extension { getter: false, .. } if wrap => None,
        FuncKind::Extension { .. } => {
            cx.not_yet(at.0, at.1, "an annotation that registers an extension");
            return None;
        }
        FuncKind::Static { .. } if wrap => None,
        FuncKind::Free => None,
        FuncKind::Method { adt, .. } if wrap => Some(adt),
        FuncKind::Method { .. } => {
            cx.not_yet(at.0, at.1, "an annotation that registers a method");
            return None;
        }
        _ => {
            let what = if matches!(def.kind, FuncKind::Static { .. }) {
                "registers a static function"
            } else {
                "acts on a trait member"
            };
            cx.not_yet(at.0, at.1, &format!("an annotation that {what}"));
            return None;
        }
    };
    if !wrap && !def.generics.is_empty() {
        cx.not_yet(at.0, at.1, "an annotation that registers a generic function");
        return None;
    }
    if !wrap && def.params.iter().any(|p| p.inout || p.lazy || p.variadic) {
        cx.not_yet(at.0, at.1, "an annotation that registers a function with `inout`, `lazy` or `...` parameters");
        return None;
    }
    let modes = def
        .params
        .iter()
        .map(|p| match p {
            _ if p.inout => Mode::Inout,
            _ if p.lazy => Mode::Lazy,
            _ if p.variadic => Mode::Variadic,
            _ => Mode::Plain,
        })
        .collect();
    let named = |cx: &Cx, ps: &[crate::ParamId]| -> String {
        let names: Vec<&str> = ps.iter().map(|p| cx.hir.params[p.0 as usize].name.as_str()).collect();
        if names.is_empty() { String::new() } else { format!("<{}>", names.join(", ")) }
    };
    // The type it is declared in, and the type parameters of its own.
    let (on, declaring, own) = match def.kind {
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => {
            let of = &cx.hir.adts[adt.0 as usize];
            let own: Vec<_> = def.generics.iter().copied().filter(|p| !of.generics.contains(p)).collect();
            let name = format!("{}{}", of.name, named(cx, &of.generics));
            (matches!(def.kind, FuncKind::Static { .. }).then(|| name.clone()), name, own)
        }
        FuncKind::Extension { recv, .. } => (None, cx.show(recv), def.generics.clone()),
        _ => (None, "Unit".to_string(), def.generics.clone()),
    };
    let targs = named(cx, &own);
    let mut params = Vec::new();
    for p in child(&node, PARAM_LIST)
        .map(|l| l.children().filter(|p| p.kind() == PARAM).collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let (Some((n, _)), Some(t)) = (name_of(&p), written_type(&p)) else { return None };
        params.push((n, t.text().to_string()));
    }
    let ret = match child(&node, RET_TYPE).and_then(|r| r.children().find(|n| crate::collect::is_type_node(n.kind()))) {
        Some(t) => t.text().to_string(),
        None if wrap && cx.ret_state[f.0 as usize] != RetState::Known => {
            cx.error(
                at.0,
                at.1,
                format!("`{}` is wrapped by an annotation, so its result type is written", def.name),
                Some(format!("write it after the parameters: `fun {}(...): Type = ...`", def.name)),
            );
            return None;
        }
        None => "Unit".into(),
    };
    let pkg = cx.pkgs.names[cx.pkgs.pkg_of(file)].clone();
    let qualified = if pkg.is_empty() { def.name.clone() } else { format!("{pkg}.{}", def.name) };
    let name = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
    let mutates = matches!(def.kind, FuncKind::Method { mutates: true, .. });
    Some(Shape { file, node, method, mutates, name, qualified, params, modes, ret, on, extension, declaring, targs })
}

fn target_text(s: &Shape) -> String {
    let names: Vec<String> = s.params.iter().map(|(n, _)| format!("{n:?}")).collect();
    format!("WrapTarget({:?}, {:?}, [{}])", s.name, s.qualified, names.join(", "))
}

/// The annotation's arguments, each a function of the use, called by
/// generated code in `file`.
pub(crate) fn args_text(cx: &mut Cx, file: usize, args: &[FuncId]) -> String {
    args.iter().map(|a| format!(", {}()", bind(cx, file, format!("__dovy_warg{}", a.0), *a))).collect()
}

/// Whether `ann` wraps the functions it is written on.
pub(crate) fn wraps(cx: &Cx, ann: AnnId) -> bool {
    cx.applies.iter().any(|a| a.ann == ann && matches!(a.act, Act::Wrap { .. }))
}

/// Generate every wrap and registry, once every annotation is read.
pub(crate) fn generate(cx: &mut Cx) {
    crate::switches::check(cx);
    cx.hir.std_files = (0..cx.pkgs.file_pkg.len())
        .filter(|f| {
            let pkg = cx.pkgs.pkg_of(*f);
            let name = &cx.pkgs.names[pkg];
            pkg == cx.pkgs.prelude || name.starts_with("std.") || name.contains(".std.")
        })
        .collect();
    if cx.applies.is_empty() && cx.registries.is_empty() {
        return;
    }
    let uses: Vec<crate::AnnotationUse> = cx.hir.annotations.clone();
    // Wraps: the uses on each function, in the order written.
    let mut wrapped: Vec<(FuncId, Vec<(usize, crate::AnnotationUse)>)> = Vec::new();
    // A type's wraps come first, outside the method's own, in the order
    // written (13.6).
    for u in &uses {
        if !cx.type_wraps.contains_key(&(u.owner, u.ann)) {
            continue;
        }
        let Some(k) = cx.applies.iter().position(|a| a.ann == u.ann && matches!(a.act, Act::Wrap { .. })) else {
            continue;
        };
        for f in chosen_methods(cx, u) {
            match wrapped.iter_mut().find(|(g, _)| *g == f) {
                Some((_, list)) => list.push((k, u.clone())),
                None => wrapped.push((f, vec![(k, u.clone())])),
            }
        }
    }
    for u in &uses {
        let Annotated::Func(f) = u.owner else { continue };
        let Some(k) = cx.applies.iter().position(|a| a.ann == u.ann && matches!(a.act, Act::Wrap { .. })) else {
            continue;
        };
        match wrapped.iter_mut().find(|(g, _)| *g == f) {
            Some((_, list)) => list.push((k, u.clone())),
            None => wrapped.push((f, vec![(k, u.clone())])),
        }
    }
    for (f, list) in &wrapped {
        let from = |u: &crate::AnnotationUse| {
            let part = u.part.as_ref().map(|p| format!(": @{p}")).unwrap_or_default();
            let place = match u.owner {
                Annotated::Adt(_) => " (from the type)",
                Annotated::Extend(..) => " (from the `extend` block)",
                _ => "",
            };
            let off = crate::switches::off(cx, u.ann).map(|why| format!(" ({why})")).unwrap_or_default();
            format!("{part}{place}{off}")
        };
        let shown = list.iter().map(|(_, u)| (u.span, from(u))).collect();
        cx.hir.wrappers.push((*f, shown));
    }
    let checked = wrapped.clone();
    for (f, mut list) in wrapped {
        // A use whose annotation is switched off is shown, and does nothing.
        list.retain(|(_, u)| crate::switches::off(cx, u.ann).is_none());
        if list.is_empty() {
            cx.hir.switched_off.push(f);
        } else {
            if cx.hir.contracts.get(&f).is_some_and(|all| all.iter().any(|c| !c.calls.is_empty())) {
                let def = &cx.hir.funcs[f.0 as usize];
                let (span, name) = (def.span, def.name.clone());
                cx.error(
                    span.file,
                    span.range,
                    format!("`{name}` is wrapped by an annotation, and its `requires` or `ensures` calls a predicate, which is not checked yet"),
                    Some("write `require(...)` in the body (32.16)".into()),
                );
            } else if !crate::conds::wrappable(cx, f) {
                let def = &cx.hir.funcs[f.0 as usize];
                let (span, name) = (def.span, def.name.clone());
                cx.error(
                    span.file,
                    span.range,
                    format!(
                        "`{name}` is wrapped by an annotation, and a condition in its types is not checked there yet"
                    ),
                    Some("a wrap checks a plain parameter or a result whose type compares with constants: write the others without a condition, and test the values in the body (32.16)".into()),
                );
                crate::conds::asks_nothing(cx, f);
            }
            wrap_function(cx, f, &list);
        }
    }
    // Checks: each use on a type or a function, in the order written.
    for u in &uses {
        let Some(k) = cx.applies.iter().position(|a| a.ann == u.ann && matches!(a.act, Act::Check { .. })) else {
            continue;
        };
        if wraps(cx, u.ann) && cx.type_wraps.contains_key(&(u.owner, u.ann)) {
            // The methods it wraps, each of them.
            for (f, _) in
                checked.iter().filter(|(_, list)| list.iter().any(|(_, w)| w.ann == u.ann && w.owner == u.owner))
            {
                check_function(cx, k, *f, u);
            }
            continue;
        }
        let adt = match u.owner {
            Annotated::Adt(adt) => adt,
            Annotated::Func(f) => {
                check_function(cx, k, f, u);
                continue;
            }
            _ => continue,
        };
        let a = cx.applies[k].clone();
        if let Act::Check { block } = &a.act {
            crate::quote::generate(cx, a.file, block, &a.target, &a.params, adt, u);
        }
        check_type(cx, k, adt, u);
    }
    for r in cx.registries.clone() {
        registry(cx, &r, &uses);
    }
}

/// The function made from a check's block, once: generic over the type
/// it checks, named as `apply`'s parameter, so `target.fields` is
/// reflection on it (13.5), and expanded for each type it is used on.
/// That of a function has a number instead, the function's own.
fn make_check(cx: &mut Cx, k: usize, of_function: bool) -> Option<FuncId> {
    if let Some(m) = &cx.applies[k].made {
        return Some(m.template);
    }
    let a = cx.applies[k].clone();
    let Act::Check { block } = &a.act else { return None };
    let at = block.text_range();
    let n = a.ann.0;
    let tokens: Vec<_> = block.children_with_tokens().filter_map(|e| e.into_token()).collect();
    let start = tokens.iter().find(|t| t.kind() == L_BRACE).map_or(at.start(), |t| t.text_range().end());
    let end = tokens.iter().rev().find(|t| t.kind() == R_BRACE).map_or(at.end(), |t| t.text_range().start());
    let whole = block.text().to_string();
    let rest = &whole[usize::from(start - at.start())..usize::from(end - at.start())];
    let rest = &without_generation(block, &a.target, usize::from(start), rest);
    let params: Vec<String> = a.params.iter().map(|(p, t)| format!("{p}: {t}")).collect();
    let size = if of_function { ": Int" } else { "" };
    let header = format!("fun __dovy_check{n}<{}{size}>({}): Unit {{", a.target, params.join(", "));
    let label = format!("@{}", ann_name(cx, a.ann));
    let template = placed_fun(cx, a.file, at, &label, &header, usize::from(start), rest)?;
    cx.reflect.reflective.insert(template);
    cx.check_templates.insert(template);
    cx.applies[k].made = Some(Made { template, states: Vec::new(), shows: false, sites: false, typed: false });
    Some(template)
}

/// The text `rest` of a check's block, which starts at `start`, with the
/// statements that generate code blanked out: `target.addMethod(...)` and
/// the like, which `quote` runs before the bodies are checked, and the
/// `let` names only they use. The positions of the rest are kept.
fn without_generation(block: &SyntaxNode, target: &str, start: usize, rest: &str) -> String {
    let mut out: Vec<u8> = rest.as_bytes().to_vec();
    let blank = |out: &mut Vec<u8>, r: TextRange| {
        for i in usize::from(r.start())..usize::from(r.end()) {
            if let Some(b) = i.checked_sub(start).and_then(|j| out.get_mut(j))
                && *b != b'\n'
            {
                *b = b' ';
            }
        }
    };
    let stmts: Vec<SyntaxNode> = block.children().collect();
    for s in &stmts {
        if acts(s, target) {
            blank(&mut out, s.text_range());
        }
    }
    for s in stmts.iter().rev().filter(|s| s.kind() == LOCAL_DECL) {
        let Some(name) = s.children().find(|n| n.kind() == BIND_PAT).and_then(|p| name_of(&p)).map(|(n, _)| n) else {
            continue;
        };
        let after = usize::from(s.text_range().end()).saturating_sub(start).min(out.len());
        let tail = String::from_utf8_lossy(&out[after..]).to_string();
        let used = tail.match_indices(&name).any(|(i, _)| {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            !tail[..i].chars().next_back().is_some_and(word) && !tail[i + name.len()..].chars().next().is_some_and(word)
        });
        if !used {
            blank(&mut out, s.text_range());
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| rest.to_string())
}

/// The type parameters of `decl` as a function declares them (without
/// `in`, `out` and defaults), their names, and the `where` clause.
fn own_params(decl: &SyntaxNode) -> (String, Vec<String>, String) {
    let params: Vec<(String, String)> = child(decl, TYPE_PARAMS)
        .map(|l| {
            let each = l.children().filter(|p| p.kind() == TYPE_PARAM);
            each.filter_map(|p| {
                let (name, _) = name_of(&p)?;
                let bound = child(&p, BOUND).map(|b| format!(": {}", b.text().to_string().trim())).unwrap_or_default();
                Some((name.clone(), format!("{name}{bound}")))
            })
            .collect()
        })
        .unwrap_or_default();
    if params.is_empty() {
        return Default::default();
    }
    let rules = child(decl, WHERE_CLAUSE).map(|w| format!(" {}", w.text().to_string().trim())).unwrap_or_default();
    let (names, written): (Vec<_>, Vec<_>) = params.into_iter().unzip();
    (format!("<{}>", written.join(", ")), names, rules)
}

/// A check on the type `adt`: a function of the type's file, which the
/// program never calls, asks for the check's expansion for the type, so
/// what the check reports is reported when the program is checked.
fn check_type(cx: &mut Cx, k: usize, adt: crate::AdtId, u: &crate::AnnotationUse) {
    let at = (u.span.file, u.span.range);
    let Some((file, decl)) = cx.adt_nodes.get(&adt).cloned() else {
        cx.not_yet(at.0, at.1, "an annotation that checks this kind of type");
        return;
    };
    // A nested type that uses its outer type's parameters.
    let (own, given, rules) = own_params(&decl);
    if given.len() != cx.hir.adts[adt.0 as usize].generics.len() {
        cx.not_yet(at.0, at.1, "an annotation that checks a type nested in a generic one");
        return;
    }
    let Some(template) = make_check(cx, k, false) else { return };
    let n = cx.applies[k].ann.0;
    let names: Vec<String> = cx.applies[k].params.iter().map(|(p, _)| p.clone()).collect();
    cx.check_args.insert((template, Annotated::Adt(adt)), names.into_iter().zip(u.args.iter().copied()).collect());
    let name = bind(cx, file, format!("__dovy_check{n}"), template);
    let args = args_text(cx, file, &u.args);
    let args = args.strip_prefix(", ").unwrap_or(&args);
    // A generic type is checked with its own parameters for its types.
    let mut tname = cx.hir.adts[adt.0 as usize].name.clone();
    if !given.is_empty() {
        tname = format!("{tname}<{}>", given.join(", "));
    }
    let text = format!("fun __dovy_checked{n}_{}{own}(){rules} {{\n    {name}<{tname}>({args})\n}}\n", adt.0);
    let label = format!("@{}", ann_name(cx, cx.applies[k].ann));
    generated_fun(cx, file, u.span.range, &label, &text);
}

/// A check on the function `f`, asked for in the same way.
fn check_function(cx: &mut Cx, k: usize, f: FuncId, u: &crate::AnnotationUse) {
    let written = cx.wrapped_as.get(&f).copied().unwrap_or(f);
    let Source::Fun { file, .. } = cx.sources[cx.reflect.written(written).0 as usize].clone() else {
        cx.not_yet(u.span.file, u.span.range, "an annotation that checks a function the compiler wrote");
        return;
    };
    let Some(template) = make_check(cx, k, true) else { return };
    let n = cx.applies[k].ann.0;
    let names: Vec<String> = cx.applies[k].params.iter().map(|(p, _)| p.clone()).collect();
    cx.check_args.insert((template, Annotated::Func(f)), names.into_iter().zip(u.args.iter().copied()).collect());
    let name = bind(cx, file, format!("__dovy_check{n}"), template);
    let args = args_text(cx, file, &u.args);
    let args = args.strip_prefix(", ").unwrap_or(&args);
    let text = format!("fun __dovy_checked{n}_f{}() {{\n    {name}<{}>({args})\n}}\n", f.0, f.0);
    let label = format!("@{}", ann_name(cx, cx.applies[k].ann));
    generated_fun(cx, file, u.span.range, &label, &text);
}

fn wrap_function(cx: &mut Cx, f: FuncId, list: &[(usize, crate::AnnotationUse)]) {
    let first = &list[0].1;
    let Some(s) = shape(cx, f, (first.span.file, first.span.range), true) else { return };
    let mut made = Vec::new();
    for (k, _) in list {
        match make(cx, *k) {
            Some(m) => made.push(m),
            None => return,
        }
    }
    // What a test puts in the place of each (13.6), by its name: nothing
    // for `disabling`, or another annotation.
    let mut others: Vec<Vec<(String, Option<(usize, Made)>)>> = Vec::new();
    for (_, u) in list {
        let mut found = Vec::new();
        for by in cx.swaps.get(&u.ann).cloned().unwrap_or_default() {
            let Some(b) = by else {
                found.push((String::new(), None));
                continue;
            };
            let k = cx.applies.iter().position(|a| a.ann == b && matches!(a.act, Act::Wrap { .. }));
            let Some(k) = k else { continue };
            let Some(m) = make(cx, k) else { return };
            found.push((crate::swaps::key(cx, b), Some((k, m))));
        }
        others.push(found);
    }
    let uf = s.file;
    let def = cx.hir.funcs[f.0 as usize].clone();
    for ((_, u), m) in list.iter().zip(&made) {
        if !def.generics.is_empty() && !m.states.is_empty() {
            let name = ann_name(cx, u.ann);
            cx.error(
                u.span.file,
                u.span.range,
                format!("`@{name}` keeps a value for the function it wraps, and `{}` is generic", def.name),
                Some("write the annotation on a function that calls it with the types it is used with".into()),
            );
            return;
        }
    }
    if !def.generics.is_empty() {
        for ((_, u), o) in list.iter().zip(&others) {
            if let Some((by, _)) = o.iter().find(|(_, o)| o.as_ref().is_some_and(|(_, m)| !m.states.is_empty())) {
                let (name, by) = (ann_name(cx, u.ann), by.rsplit('.').next().unwrap_or(by));
                cx.error(
                    u.span.file,
                    u.span.range,
                    format!("a test replaces `@{name}` with `@{by}`, which keeps a value for the function it wraps, and `{}` is generic", def.name),
                    Some("replace it with an annotation that keeps no value".into()),
                );
                return;
            }
        }
    }
    let state = cx.ret_state[f.0 as usize];
    // The body as written, under a name of its own.
    let mut orig = def.clone();
    orig.name = format!("{}$body", def.name);
    // A component's `expose { }` block: its body is checked with the block
    // opened into it and the handle made at its end (30.2).
    let mut body_node = s.node.clone();
    let view = cx.view_types.contains_key(&(cx.pkgs.pkg_of(uf), s.name.clone()));
    if let Some(e) = crate::collect::exposed_of(&s.node).filter(|_| view && s.method.is_none())
        && let Some(text) = crate::collect::exposed_body(&s.node, &s.name, &e)
    {
        let parse = dovy_syntax::parse(&text);
        if let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) {
            body_node = node;
        }
    }
    let mut next = cx.add_func(orig, Source::Fun { file: uf, node: body_node }, state);
    cx.wrapped_as.insert(f, next);
    // The body has the clauses too: what is around it may give it other
    // arguments, or give another result.
    if let Some(all) = cx.hir.contracts.get(&f).filter(|all| all.iter().all(|c| c.calls.is_empty())).cloned() {
        cx.hir.contracts.insert(next, all);
    }
    crate::conds::asks_too(cx, f, next);
    let names: Vec<&str> = s.params.iter().map(|(n, _)| n.as_str()).collect();
    let header: Vec<String> = s
        .params
        .iter()
        .zip(&s.modes)
        .map(|((n, t), m)| match m {
            Mode::Plain => format!("{n}: {t}"),
            Mode::Inout => format!("{n}: inout {t}"),
            Mode::Lazy => format!("{n}: lazy {t}"),
            Mode::Variadic => format!("{n}: {t}..."),
        })
        .collect();
    let atext = s.args_type();
    let values: Vec<String> = names
        .iter()
        .zip(&s.modes)
        .map(|(n, m)| if *m == Mode::Lazy { format!("{{ -> {n} }}") } else { n.to_string() })
        .collect();
    let args_value = if values.len() == 1 { values[0].clone() } else { format!("({})", values.join(", ")) };
    // What calling the next level passes, from the arguments as one value;
    // an `inout` goes through a variable, written back once the wrap returns.
    let mut sets = String::new();
    let mut back = String::new();
    let mut passed = Vec::new();
    for (i, (n, m)) in names.iter().zip(&s.modes).enumerate() {
        let e = if names.len() == 1 { "__dovy_a".to_string() } else { format!("__dovy_a.{i}") };
        match m {
            Mode::Plain => passed.push(e),
            Mode::Lazy => passed.push(format!("({e})()")),
            Mode::Variadic => passed.push(format!("...{e}")),
            Mode::Inout => {
                sets.push_str(&format!("\n        var __dovy_q_{n} = {e}"));
                back.push_str(&format!("\n        __dovy_p_{n} = __dovy_q_{n}"));
                passed.push(format!("&__dovy_q_{n}"));
            }
        }
    }
    let taken = if names.is_empty() { "_" } else { "__dovy_a" };
    let hidden: Vec<bool> = (0..s.params.len())
        .map(|i| {
            cx.hir
                .annotations
                .iter()
                .any(|u| u.owner == Annotated::Param(f, i) && cx.hir.annotation_defs[u.ann.0 as usize].name == "Hidden")
        })
        .collect();
    let target = target_text(&s);
    // The outermost annotation reading `call.site`: the function takes
    // its call's site as a hidden last parameter.
    let sited = made[0].sites || others[0].iter().any(|(_, o)| o.as_ref().is_some_and(|(_, m)| m.sites));
    // A component takes `modifier`, `key` and `ref` without declaring
    // them (30.2): optional parameters before the site, handed to the
    // wrap through `__withView`.
    let mut extras: Vec<(&str, bool)> = Vec::new();
    if view && s.method.is_none() {
        for (name, fallback) in VIEW_PARAMS {
            let declared = s.params.iter().any(|(n, _)| n == name);
            let ty = view_param_type(cx, uf, name);
            let default = match cx.lookup(uf, fallback) {
                Some(Item::Func(d)) => Some(d),
                _ => None,
            };
            let (Some(ty), Some(default)) = (ty, default) else { break };
            if !declared {
                cx.hir.funcs[f.0 as usize].params.push(crate::Param {
                    name: name.to_string(),
                    ty,
                    default: Some(default),
                    inout: false,
                    lazy: false,
                    variadic: false,
                });
            }
            extras.push((name, !declared));
        }
    }
    if sited {
        cx.hir.funcs[f.0 as usize].params.push(crate::Param {
            name: SITE_PARAM.to_string(),
            ty: crate::Ty::INT,
            default: None,
            inout: false,
            lazy: false,
            variadic: false,
        });
    }
    for (level, ((k, u), m)) in list.iter().zip(&made).enumerate().rev() {
        let at = u.span.range;
        let inner = match s.method {
            // A method calls the next level as a method of its own type,
            // under a name only generated code uses.
            Some(adt) => {
                let name = format!("__dovy_next{}_{level}", f.0);
                cx.members[adt.0 as usize].insert(name.clone(), crate::collect::Member::Method(next));
                cx.member_vis[adt.0 as usize].insert(name.clone(), crate::collect::Vis::Private);
                if s.mutates { format!("__dovy_self.{name}") } else { format!("self.{name}") }
            }
            // So does an extension, as an extension.
            None if s.extension => {
                let name = format!("__dovy_next{}_{level}", f.0);
                let next = crate::collect::Extension { func: next, file: uf, public: false, exported: false };
                cx.extensions.entry(name.clone()).or_default().push(next);
                format!("self.{name}")
            }
            None if s.on.is_some() => {
                let name = format!("__dovy_next{}_{level}", f.0);
                if let FuncKind::Static { adt } = def.kind {
                    cx.members[adt.0 as usize].insert(name.clone(), crate::collect::Member::Static(next));
                    cx.member_vis[adt.0 as usize].insert(name.clone(), crate::collect::Vis::Private);
                }
                format!("{}.{name}", s.on.as_deref().unwrap_or_default())
            }
            None => bind(cx, uf, format!("__dovy_next{}_{level}", f.0), next),
        };
        let receiver = if s.method.is_some() || s.extension { "self" } else { "()" };
        let rtext = if s.method.is_some() || s.extension { s.declaring.as_str() } else { "Unit" };
        let shown_text = {
            let values: Vec<String> = names
                .iter()
                .zip(&hidden)
                .map(|(n, h)| if *h { "null".to_string() } else { format!("\"${{{n}}}\"") })
                .collect();
            let quoted: Vec<String> = names.iter().map(|n| format!("{n:?}")).collect();
            format!(", names = [{}], shown = {{ -> [{}] }}", quoted.join(", "), values.join(", "))
        };
        let site = if level == 0 && sited { format!(", site = {SITE_PARAM}") } else { String::new() };
        let inside = format!("{inner}{}({})", s.targs, passed.join(", "));
        let inside = if back.is_empty() {
            format!(" {inside}")
        } else {
            format!("{sets}\n        let __dovy_r = {inside}{back}\n        __dovy_r\n   ")
        };
        // The function under one annotation: its own, or in a test the one
        // that takes its place (13.6).
        let around = |cx: &mut Cx, k: usize, m: &Made, given: &[FuncId], tag: &str| -> Option<String> {
            let template = bind(cx, uf, format!("__dovy_wrap{}", cx.applies[k].ann.0), m.template);
            let types = if m.typed { format!("<{atext}, {}, {}, {rtext}>", s.ret, s.declaring) } else { String::new() };
            let received = if m.typed { format!(", {receiver}") } else { String::new() };
            let annargs = args_text(cx, uf, given);
            let mut states = String::new();
            for (j, (sname, init)) in m.states.iter().enumerate() {
                let init = bind(cx, uf, format!("__dovy_winit{}_{j}", cx.applies[k].ann.0), *init);
                let gname = format!("__dovy_wstate{}_{level}{tag}_{j}", f.0);
                let targs = if m.typed { types.clone() } else { format!("<{atext}, {}>", s.ret) };
                let text = format!("lazy let {gname} = {init}{targs}({target}{annargs})\n");
                let parse = dovy_syntax::parse(&text);
                let decl = parse.tree().decls().find(|d| d.kind() == LET_DECL)?;
                if !parse.errors().is_empty() {
                    cx.not_yet(uf, at, &format!("the state `{sname}` generated for this annotation"));
                    return None;
                }
                crate::collect::lazy_let(cx, uf, &decl);
                if let Some(Item::Const(getter)) = cx.lookup(uf, &gname) {
                    cx.synthetic.insert(getter, at);
                    if let Some(init) = cx.hir.lazy_lets.get(&getter).copied() {
                        cx.synthetic.insert(init, at);
                    }
                }
                states.push_str(&format!(", {gname}"));
            }
            let shown = if m.shows { shown_text.as_str() } else { "" };
            Some(format!(
                "{template}{types}({target}, WrappedCall({args_value}{shown}{site}) {{ {taken} ->{inside} }}{received}{states}{annargs})",
            ))
        };
        let Some(mut call) = around(cx, *k, m, &u.args, "") else { return };
        for (i, (by, other)) in others[level].iter().enumerate() {
            let instead = match other {
                Some((k, m)) => {
                    let args = crate::swaps::arguments(cx, u.ann, &u.args, cx.applies[*k].ann);
                    let Some(text) = around(cx, *k, m, &args, &format!("r{i}")) else { return };
                    text
                }
                None => {
                    format!("WrappedCall<{atext}, {}>({args_value}{site}) {{ {taken} ->{inside} }}.proceed()", s.ret)
                }
            };
            let of = crate::swaps::key(cx, u.ann);
            call = format!("if __annotationSwapped({of:?}, {by:?}) {{ {instead} }} else {{ {call} }}");
        }
        let mut header = header.clone();
        if level == 0 && extras.len() == VIEW_PARAMS.len() {
            let given: Vec<&str> = extras.iter().map(|(n, added)| if *added { *n } else { "null" }).collect();
            call = format!("__withView<{}>({}) {{ {call} }}", s.ret, given.join(", "));
            for (name, added) in &extras {
                if *added {
                    header.push(format!("{name}: {}", view_param_text(name)));
                }
            }
        }
        if level == 0 && sited {
            header.push(format!("{SITE_PARAM}: Int"));
        }
        // A `mut fun` hands the wrap a lambda changing a copy of `self`,
        // which is written back once the wrap returns; so is an `inout`.
        let changed: Vec<&str> =
            names.iter().zip(&s.modes).filter(|(_, m)| **m == Mode::Inout).map(|(n, _)| *n).collect();
        let text = if s.mutates || !changed.is_empty() {
            let mut before = String::new();
            let mut after = String::new();
            if s.mutates {
                before.push_str("    var __dovy_self = self\n");
                after.push_str("    self = __dovy_self\n");
            }
            for n in changed {
                before.push_str(&format!("    var __dovy_p_{n} = {n}\n"));
                after.push_str(&format!("    {n} = __dovy_p_{n}\n"));
            }
            format!(
                "fun {}({}): {} {{\n{before}    let __dovy_result = {call}\n{after}    return __dovy_result\n}}\n",
                s.name,
                header.join(", "),
                s.ret
            )
        } else {
            format!("fun {}({}): {} = {call}\n", s.name, header.join(", "), s.ret)
        };
        let parse = dovy_syntax::parse(&text);
        if !parse.errors().is_empty() {
            cx.not_yet(uf, at, &format!("the code generated for this annotation, which is\n{text}"));
            return;
        }
        let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return };
        let source = Source::Generated { file: uf, node, at };
        let id = if level == 0 {
            cx.sources[f.0 as usize] = source;
            f
        } else {
            let mut d = def.clone();
            d.name = format!("{}$wrap{level}", def.name);
            cx.add_func(d, source, state)
        };
        cx.wrap_bodies.insert(id);
        // The wrap is expanded for the types it is called with, so a
        // generic function around it is too.
        if !def.generics.is_empty() {
            cx.reflect.reflective.insert(id);
        }
        next = id;
    }
}

fn registry(cx: &mut Cx, r: &RegistryDecl, uses: &[crate::AnnotationUse]) {
    let pkg = cx.pkgs.pkg_of(r.file);
    let mut entries = Vec::new();
    for u in uses {
        let Annotated::Func(f) = u.owner else { continue };
        let Some(a) = cx
            .applies
            .iter()
            .find(|a| {
                a.ann == u.ann
                    && matches!(&a.act, Act::Register { registry, .. } if *registry == r.name)
                    && cx.pkgs.pkg_of(a.file) == pkg
            })
            .cloned()
        else {
            continue;
        };
        let Act::Register { entry, .. } = &a.act else { continue };
        let Some(s) = shape(cx, f, (u.span.file, u.span.range), false) else { continue };
        let given = crate::gates::registered(cx, f, s.file, &s.node);
        let reference = bind(cx, a.file, format!("__dovy_ref{}", f.0), given);
        let text = entry.text().to_string();
        // The function as a value: a lambda calling it.
        let names: Vec<&str> = s.params.iter().map(|(n, _)| n.as_str()).collect();
        let lambda = if names.is_empty() {
            format!("{{ -> {reference}() }}")
        } else {
            format!("{{ {0} -> {reference}({0}) }}", names.join(", "))
        };
        let text = text.replace(&format!("{}.reference", a.target), &lambda);
        // The arguments' type, as in a wrap: one parameter's type, a tuple
        // of several, or `Unit`.
        let atext = match s.params.len() {
            0 => "Unit".to_string(),
            1 => s.params[0].1.clone(),
            _ => format!("({})", s.params.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(", ")),
        };
        let typed = text.contains(&format!("{}.argsType", a.target));
        let params: String = a.params.iter().map(|(p, t)| format!(", {p}: {t}")).collect();
        let n = cx.hir.annotations.iter().position(|x| x.span == u.span && x.ann == u.ann).unwrap_or(0);
        let fname = format!("__dovy_entry{n}");
        let label = format!("@{}", ann_name(cx, a.ann));
        if !typed {
            let ftext = format!("fun {fname}({}: WrapTarget{params}): {} = {text}\n", a.target, r.elem);
            let Some(ef) = generated_fun(cx, a.file, entry.text_range(), &label, &ftext) else { continue };
            let call = bind(cx, r.file, fname, ef);
            let annargs = args_text(cx, r.file, &u.args);
            entries.push(format!("{call}({}{annargs})", target_text(&s)));
            continue;
        }
        // An entry naming the function's argument types: generic over them,
        // expanded for the function, and called from the function's file,
        // where the types have their names.
        let text = text.replace(&format!("{}.argsType", a.target), &format!("{}_argsType", a.target));
        let ftext = format!("fun {fname}<{0}_argsType>({0}: WrapTarget{params}): {1} = {text}\n", a.target, r.elem);
        let Some(ef) = generated_fun(cx, a.file, entry.text_range(), &label, &ftext) else { continue };
        cx.reflect.reflective.insert(ef);
        let entry_name = bind(cx, s.file, fname.clone(), ef);
        let annargs = args_text(cx, s.file, &u.args);
        let cname = format!("__dovy_entrycall{n}");
        let ctext = format!("fun {cname}() = {entry_name}<{atext}>({}{annargs})\n", target_text(&s));
        let Some(cf) = generated_fun(cx, s.file, u.span.range, &label, &ctext) else { continue };
        let call = bind(cx, r.file, cname, cf);
        entries.push(format!("{call}()"));
    }
    let list = format!("fun __dovy_registry_{}(): List<{}> = [{}]\n", r.name, r.elem, entries.join(", "));
    let Some(all) = generated_fun(cx, r.file, r.range, &format!("{}.all", r.name), &list) else { return };
    let all = bind(cx, r.file, format!("__dovy_registry_{}", r.name), all);
    let vis = if r.public { "pub " } else { "" };
    let text = format!("{vis}lazy let {}: Registry<{}> = Registry({all}())\n", r.name, r.elem);
    let parse = dovy_syntax::parse(&text);
    let Some(decl) = parse.tree().decls().find(|d| d.kind() == LET_DECL) else { return };
    crate::collect::lazy_let(cx, r.file, &decl);
    if let Some(Item::Const(getter)) = cx.lookup(r.file, &r.name) {
        cx.synthetic.insert(getter, r.range);
        if let Some(init) = cx.hir.lazy_lets.get(&getter).copied() {
            cx.synthetic.insert(init, r.range);
        }
    }
}
