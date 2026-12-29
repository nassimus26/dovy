// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Annotations (chapter 13): declaring them, checking where they are
//! written and with which arguments, and the meaning the compiler gives to
//! the built-in ones the prelude declares.
//!
//! Each argument of a use, and each default of a declaration, becomes a
//! constant without parameters: it is type-checked like any default value
//! and computed by the compile-time interpreter with the `const`s.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;
use dovy_syntax::ast::{self, AstNode};

use crate::collect::{Cx, Item, RetState, Source};
use crate::{
    AdtId, AnnId, AnnParam, Annotated, AnnotationDef, AnnotationUse, Body, Diagnostic, ExprId, ExprKind, FuncDef,
    FuncId, FuncKind, Hir, Lit, Reach, Span, Stmt, Target,
};

/// Built-in annotations whose meaning arrives in a later step: reported
/// as not compiled yet rather than as unknown.
const LATER: &[&str] = &["Convention", "Plugin", "FastMath", "MultiVersion"];

/// A declaration with annotations, read once every name is known.
pub(crate) struct Pending {
    file: usize,
    node: SyntaxNode,
    /// The annotations themselves, for a type argument: `node` holds those
    /// of its neighbours too.
    uses: Option<Vec<SyntaxNode>>,
    owner: Annotated,
    target: Target,
}

/// A composed annotation, `annotation Username = [Length(3..30), Email]`.
#[derive(Debug, Clone)]
pub(crate) struct Composed {
    file: usize,
    parts: Vec<SyntaxNode>,
    /// `@ReportAs("...")` on its declaration.
    report: Option<SyntaxNode>,
}

/// The use of a composed annotation that a part of it is read for.
pub(crate) struct Via<'a> {
    file: usize,
    range: dovy_syntax::TextRange,
    name: &'a str,
    /// The arguments its parameters stand for, each with its file.
    args: Vec<(String, Option<(usize, SyntaxNode)>)>,
}

fn has_annotations(node: &SyntaxNode) -> bool {
    node.children().any(|n| n.kind() == ANNOTATION)
}

/// What is written on each parameter of a function and in its result's
/// type, by place.
fn signature(node: &SyntaxNode) -> Vec<Vec<(u32, Vec<SyntaxNode>)>> {
    let list = node.children().find(|n| n.kind() == PARAM_LIST);
    let params = list.into_iter().flat_map(|l| l.children().filter(|n| n.kind() == PARAM).collect::<Vec<_>>());
    let result = node.children().find(|n| n.kind() == RET_TYPE);
    params.chain(result).map(|n| crate::signatures::written(&n)).collect()
}

/// Remember the annotations of `node`, and of its parameters for a
/// function.
pub(crate) fn note(cx: &mut Cx, file: usize, node: &SyntaxNode, owner: Annotated, target: Target) {
    let params = matches!(owner, Annotated::Func(_)) && !signature(node).iter().all(|w| w.is_empty())
        || node.children().find(|n| n.kind() == PARAM_LIST).is_some_and(|l| l.children().any(|p| has_annotations(&p)));
    if has_annotations(node) || params {
        cx.pending_annotations.push(Pending { file, node: node.clone(), uses: None, owner, target });
    }
    if let Annotated::Field(adt, index) = owner
        && let Some(ty) = crate::collect::written_type(node)
    {
        let mut found = Vec::new();
        places(&ty, 0, &mut found);
        for (place, uses) in found {
            let owner = Annotated::Place(adt, index, place);
            let uses = Some(uses);
            cx.pending_annotations.push(Pending {
                file,
                node: node.clone(),
                uses,
                owner,
                target: Target::TypeArgument,
            });
        }
    }
}

/// The type arguments a type has at most for its constraints to be found.
const WIDEST: u32 = 8;

/// The annotated type arguments inside the type `node`, which is at
/// `place`, with their annotations. The place of a field's own type is 0,
/// and that of the argument `k` of the type at `p` is `8p + k + 1`.
pub(crate) fn places(node: &SyntaxNode, place: u32, out: &mut Vec<(u32, Vec<SyntaxNode>)>) {
    if node.kind() == NULLABLE_TYPE {
        if let Some(t) = node.children().find(|n| crate::collect::is_type_node(n.kind())) {
            places(&t, place, out);
        }
        return;
    }
    let Some(args) = node.children().find(|n| node.kind() == PATH_TYPE && n.kind() == TYPE_ARGS) else { return };
    let mut uses = Vec::new();
    let mut k = 0;
    for a in args.children() {
        if a.kind() == ANNOTATION {
            uses.push(a);
            continue;
        }
        let at = place.saturating_mul(WIDEST).saturating_add(k + 1).min(LAYER - 1);
        if !uses.is_empty() {
            out.push((at, std::mem::take(&mut uses)));
        }
        places(&a, at, out);
        k += 1;
    }
}

/// A place also numbers what a composed annotation brings to it, apart
/// from what is written there: its layer, from 1, is kept above these bits.
const LAYER: u32 = 1 << 20;

/// What a composed annotation brings to a whole type is kept as the layers
/// of a field with this number, which no type has.
pub(crate) const WHOLE: usize = 65535;

/// The place without its layer, and the layer.
pub(crate) fn layer_of(place: u32) -> (u32, u32) {
    (place % LAYER, place / LAYER)
}

/// The type arguments that lead to `place` from the field's own type.
pub(crate) fn place_path(mut place: u32) -> Vec<usize> {
    let mut out = Vec::new();
    place %= LAYER;
    while place > 0 {
        out.push(((place - 1) % WIDEST) as usize);
        place = (place - 1) / WIDEST;
    }
    out.reverse();
    out
}

/// The type argument that holds the one at `place`, or the field's type.
pub(crate) fn outer_place(place: u32) -> u32 {
    (place % LAYER - 1) / WIDEST
}

/// The first annotation among the type arguments of the path type `node`,
/// when that type is not that of a field, or of a parameter or the result
/// of a function: nothing would check it.
pub(crate) fn stray(node: &SyntaxNode) -> Option<dovy_syntax::TextRange> {
    let args = node.children().find(|n| n.kind() == TYPE_ARGS)?;
    let first = args.children().find(|n| n.kind() == ANNOTATION)?;
    let mut at = node.parent();
    while let Some(n) = at.as_ref().filter(|n| matches!(n.kind(), NULLABLE_TYPE | TYPE_ARGS | PATH_TYPE)) {
        at = n.parent();
    }
    let field = at.is_some_and(|n| match n.kind() {
        BODY_FIELD => true,
        FIELD => n.parent().and_then(|h| h.parent()).is_some_and(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL)),
        PARAM => n.parent().and_then(|l| l.parent()).is_some_and(|d| d.kind() == FUN_DECL),
        RET_TYPE => n.parent().is_some_and(|d| d.kind() == FUN_DECL),
        _ => false,
    });
    (!field).then(|| first.text_range())
}

/// `annotation Name(params) on Targets`.
pub(crate) fn declare(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let Some(name_node) = decl.children().find(|n| n.kind() == NAME) else { return };
    let (name, range) = (name_node.text().to_string(), name_node.text_range());
    let parts = decl.children().find(|n| n.kind() == LIST_EXPR);
    let mut report = None;
    let mut switchable = None;
    let mut runtime = false;
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        let named = a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "ReportAs");
        if named && parts.is_some() {
            report = Some(a);
        } else if a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Switchable") {
            switchable = Some(a);
        } else if a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Runtime") {
            if a.children().any(|n| n.kind() == ARG_LIST) {
                cx.error(file, a.text_range(), "`@Runtime` takes no arguments".to_string(), None);
            }
            runtime = true;
        } else if named {
            cx.error(
                file,
                a.text_range(),
                "`@ReportAs` is written on a composed annotation, `annotation Name = [...]`",
                Some("a constraint with a rule of its own gives its `message()`".into()),
            );
        } else {
            cx.not_yet(file, a.text_range(), "an annotation on an annotation declaration");
        }
    }
    // Annotations have names of their own, kept as `@Name`: an annotation
    // and a type may share a name (`@Range` and `Range`).
    if !crate::collect::declare(cx, file, &format!("@{name}"), range) {
        return;
    }
    let mut params: Vec<AnnParam> = Vec::new();
    if let Some(header) = decl.children().find(|n| n.kind() == HEADER) {
        for f in header.children().filter(|n| n.kind() == FIELD) {
            let Some(n) = f.children().find(|n| n.kind() == NAME) else { continue };
            let (pname, prange) = (n.text().to_string(), n.text_range());
            if let Some(t) = f
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| matches!(t.kind(), VAR_KW | LET_KW | PUB_KW | INTERNAL_KW | PROTECTED_KW))
            {
                cx.error(
                    file,
                    t.text_range(),
                    format!("the parameters of an annotation are plain names, without `{}`", t.text()),
                    None,
                );
            }
            if params.iter().any(|p| p.name == pname) {
                cx.error(file, prange, format!("`{pname}` is declared twice in `{name}`"), None);
                continue;
            }
            let ty = match f.children().find(|n| crate::collect::is_type_node(n.kind())) {
                Some(t) => cx.resolve_type(file, &t, None),
                None => {
                    cx.error(file, prange, format!("the parameter `{pname}` needs a type: `{pname}: Type`"), None);
                    crate::Ty::Error
                }
            };
            let default = crate::collect::initializer(&f)
                .map(|expr| crate::collect::add_default(cx, file, &format!("@{name}"), &pname, ty, expr));
            params.push(AnnParam { name: pname, ty, default });
        }
    }
    let targets = decl.children().find(|n| n.kind() == ANNOTATION_TARGETS).map(|t| {
        let mut out = Vec::new();
        for tok in t.children_with_tokens().filter_map(|e| e.into_token()) {
            if tok.kind().is_trivia() || matches!(tok.kind(), ON_KW | COMMA) || tok.text() == "on" {
                continue;
            }
            match Target::ALL.iter().find(|x| x.name() == tok.text()) {
                Some(x) if out.contains(x) => {
                    cx.error(file, tok.text_range(), format!("`{}` is listed twice", tok.text()), None)
                }
                Some(x) => out.push(*x),
                None => {
                    let names: Vec<&str> = Target::ALL.iter().map(|x| x.name()).collect();
                    cx.error(
                        file,
                        tok.text_range(),
                        format!("`{}` is not a kind of declaration", tok.text()),
                        Some(format!("an annotation is used on {}", names.join(", "))),
                    );
                }
            }
        }
        out
    });
    let builtin = cx.pkgs.pkg_of(file) == cx.pkgs.prelude;
    let id = AnnId(cx.hir.annotation_defs.len() as u32);
    cx.hir.annotation_defs.push(AnnotationDef {
        runtime,
        name: name.clone(),
        span: Span { file, range },
        params,
        targets,
        builtin,
        rules: Vec::new(),
        codec: None,
        include: None,
        message: None,
        field: None,
        apply: None,
        switch: None,
        switch_names: Vec::new(),
    });
    cx.insert_item(file, format!("@{name}"), Item::Annotation(id));
    if let Some(list) = parts {
        let parts = list.children().filter(|n| n.kind() == ANNOTATION).collect();
        cx.composed.insert(id, Composed { file, parts, report });
    }
    if decl.children().any(|n| n.kind() == PARENTS) {
        crate::constraints::declare(cx, file, id, decl);
    } else if let Some(body) = decl.children().find(|n| n.kind() == BODY) {
        crate::wrap::read_apply(cx, file, id, decl, &body);
    }
    if let Some(node) = switchable {
        crate::switches::read(cx, file, id, &node);
    }
}

/// Keep that `node`, `Name` or `package.Name`, names `ann`, for editors.
pub(crate) fn named_at(cx: &mut Cx, file: usize, node: &SyntaxNode, ann: AnnId) {
    let last = node.descendants_with_tokens().filter_map(|e| e.into_token()).filter(|t| t.kind() == IDENT).last();
    if let Some(t) = last {
        cx.hir.annotation_names.push((Span { file, range: t.text_range() }, ann));
    }
}

/// Names the compiler reads after `@` before any annotation is known, only
/// where they are written.
const ALONE: &[&str] =
    &["When", "Layout", "Align", "Unwrapped", "Differentiable", "Derivative", "Checkpoint", "MemoryBudget", "Fused"];

fn refuse_part(cx: &mut Cx, file: usize, part: &SyntaxNode, name: &str) {
    cx.error(
        file,
        part.text_range(),
        format!("a composed annotation cannot list `@{name}`"),
        Some("write it on the declaration it is for".into()),
    );
}

/// The parts of each composed annotation are those it can bring, or others
/// composed of them.
fn check_composed(cx: &mut Cx) {
    let mut all: Vec<(AnnId, Composed)> = cx.composed.iter().map(|(k, v)| (*k, v.clone())).collect();
    all.sort_by_key(|(k, _)| k.0);
    for (id, c) in all {
        let name = cx.hir.annotation_defs[id.0 as usize].name.clone();
        for part in &c.parts {
            let Some(found) = part_of(cx, c.file, part) else {
                let name = part.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string().trim().to_string());
                if let Some(name) = name.filter(|n| ALONE.contains(&n.as_str())) {
                    refuse_part(cx, c.file, part, &name);
                }
                continue;
            };
            if let Some(path) = part.children().find(|n| n.kind() == PATH) {
                named_at(cx, c.file, &path, found);
            }
            let part_name = cx.hir.annotation_defs[found.0 as usize].name.clone();
            if found == id || (cx.composed.contains_key(&found) && lists(cx, found, id, 0)) {
                cx.error(c.file, part.text_range(), format!("`@{name}` lists itself"), None);
            } else if !cx.hir.is_constraint(found)
                && !cx.composed.contains_key(&found)
                && !is_serial(cx, found)
                && !is_brought(cx, found)
            {
                refuse_part(cx, c.file, part, &part_name);
            }
        }
    }
}

/// Whether an annotation says how a field or a type is encoded (24.2): a
/// composed one that lists it brings it to what it is written on.
fn is_serial(cx: &Cx, ann: AnnId) -> bool {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    def.codec.is_some()
        || def.include.is_some()
        || def.builtin && ["Skip", "SkipNull", "Name", "Naming", "Strict", "AsObject"].contains(&def.name.as_str())
}

/// The built-in annotations, besides constraints and those of
/// serialization, that a composed one can list: the compiler finds them by
/// the declaration they are on, never by the text written there.
const BROUGHT: &[&str] = &[
    "Data",
    "Builder",
    "Key",
    "RequestHeader",
    "Component",
    "Controller",
    "Named",
    "Order",
    "Primary",
    "Init",
    "Destroy",
    "Provides",
    "Get",
    "Post",
    "Put",
    "Patch",
    "Delete",
    "Produces",
    "GraphQL",
    "Mutation",
    "Subscription",
    "Field",
    "Batch",
    "Transactional",
    "Deprecated",
    "Experimental",
    "MustUse",
    "MustConsume",
    "NoAlloc",
    "NoCopy",
    "NoCount",
    "NoFail",
    "NoSuspend",
    "Inline",
    "NoInline",
    "Cold",
    "Hot",
];

/// Whether a composed annotation can bring `ann` as if it were written
/// there: one that a package declares, or a built-in one found by its
/// declaration or by `brought`.
fn is_brought(cx: &Cx, ann: AnnId) -> bool {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    if def.builtin {
        let name = def.name.as_str();
        return BROUGHT.contains(&name) || crate::brought::READ.contains(&name);
    }
    true
}

/// The built-in annotations that leave the calls of their function as they
/// are: what is written there is checked at each (32.2). A route is called
/// by the code of its controller, which tests what a request gives first.
const PLAIN: &[&str] = &[
    "Get",
    "Post",
    "Put",
    "Patch",
    "Delete",
    "Produces",
    "Deprecated",
    "Experimental",
    "MustUse",
    "Suppress",
    "Inline",
    "NoInline",
    "Cold",
    "Hot",
    "NoSuspend",
    "NoAlloc",
    "NoCopy",
    "NoCount",
    "NoFail",
];

/// Whether every annotation written on the function `decl` leaves its calls
/// as they are.
pub(crate) fn all_plain(cx: &Cx, file: usize, decl: &SyntaxNode) -> bool {
    all_checked(cx, file, decl, false)
}

/// The same, or wraps the function, which is then called through a body
/// that the compiler writes, and that checks what goes in and out.
pub(crate) fn plain_or_wraps(cx: &Cx, file: usize, decl: &SyntaxNode) -> bool {
    all_checked(cx, file, decl, true)
}

fn all_checked(cx: &Cx, file: usize, decl: &SyntaxNode, wraps: bool) -> bool {
    decl.children().filter(|n| n.kind() == ANNOTATION).all(|a| {
        part_of(cx, file, &a).is_some_and(|ann| {
            if wraps && crate::wrap::wraps(cx, ann) {
                return true;
            }
            let def = &cx.hir.annotation_defs[ann.0 as usize];
            let rules = cx.pkgs.names[cx.pkgs.pkg_of(def.span.file)] == "std.security"
                && ["Auth", "Public", "Allow"].contains(&def.name.as_str());
            rules || def.builtin && PLAIN.contains(&def.name.as_str())
        })
    })
}

/// Whether `owner` has the serialization annotation `ann` more than once,
/// written there or brought by a composed one.
fn twice(cx: &Cx, owner: Annotated, ann: AnnId) -> bool {
    (is_serial(cx, ann) || is_brought(cx, ann)) && cx.hir.annotations_on(owner).filter(|u| u.ann == ann).count() > 1
}

/// Whether the composed annotation `a` lists `b`, itself or through others.
fn lists(cx: &Cx, a: AnnId, b: AnnId, depth: usize) -> bool {
    let Some(c) = cx.composed.get(&a).filter(|_| depth < 32) else { return false };
    c.parts.iter().filter_map(|p| part_of(cx, c.file, p)).any(|p| p == b || lists(cx, p, b, depth + 1))
}

/// The annotation a part of a composed one names.
fn part_of(cx: &Cx, file: usize, part: &SyntaxNode) -> Option<AnnId> {
    let path = part.children().find(|n| n.kind() == PATH)?;
    let names: Vec<String> = path.children().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
    let found = match names.as_slice() {
        [name] => cx.lookup(file, &format!("@{name}")),
        [pkg, name] => cx.pkgs.exported(cx.pkgs.alias(file, pkg)?, &format!("@{name}")),
        _ => None,
    };
    match found {
        Some(Item::Annotation(id)) => Some(id),
        _ => None,
    }
}

/// What the composed annotation `id`, used on `owner`, brings there: its
/// parts, in a layer of their own.
fn compose(cx: &mut Cx, id: AnnId, owner: Annotated, target: Target, via: &Via<'_>, layer: Option<(Annotated, bool)>) {
    let c = cx.composed[&id].clone();
    let whole = matches!(owner, Annotated::Field(..) | Annotated::Place(..) | Annotated::Adt(_));
    let (layer, reported) = match layer {
        // Only a field and a type have layers: elsewhere a constraint is
        // refused where the annotation is used.
        _ if !whole => (owner, true),
        // A part with a message of its own reports apart, unless the whole
        // has one.
        Some((l, reported)) if reported || c.report.is_none() => (l, reported),
        _ => {
            let (adt, index, place) = match owner {
                Annotated::Field(adt, index) => (adt, index, 0),
                Annotated::Place(adt, index, place) => (adt, index, layer_of(place).0),
                Annotated::Adt(adt) => (adt, WHOLE, 0),
                _ => return,
            };
            let next = 1 + cx
                .hir
                .annotations
                .iter()
                .filter_map(|u| match u.owner {
                    Annotated::Place(a, i, p) if a == adt && i == index => Some(layer_of(p).1),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            cx.layers.insert((adt, index, next * LAYER + place), id);
            (Annotated::Place(adt, index, next * LAYER + place), c.report.is_some())
        }
    };
    if let Some(r) = c.report.as_ref().filter(|_| whole && !cx.hir.has_builtin(layer, "ReportAs")) {
        read_use(cx, c.file, r, layer, target, Some(via));
    }
    let mut seen: Vec<AnnId> = Vec::new();
    for part in &c.parts {
        let Some(found) = part_of(cx, c.file, part) else {
            // `@Codec`, `@EncodedAs` and `@Derive` are read by the compiler,
            // and are for the field or the type itself; any other name is
            // reported.
            let path = part.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string()).unwrap_or_default();
            let own = matches!(path.trim(), "Codec" | "EncodedAs" | "Derive");
            read_use(cx, c.file, part, if own { owner } else { layer }, target, Some(via));
            continue;
        };
        if seen.contains(&found) {
            let name = cx.hir.annotation_defs[found.0 as usize].name.clone();
            error_once(cx, c.file, part.text_range(), format!("`@{}` lists `@{name}` twice", via.name));
            continue;
        }
        seen.push(found);
        if cx.composed.contains_key(&found) {
            if lists(cx, found, id, 0) || found == id {
                continue;
            }
            let def = cx.hir.annotation_defs[found.0 as usize].clone();
            let Some(args) = forwarded(cx, c.file, part, &def, Some(via)) else { continue };
            let inner = Via { file: via.file, range: via.range, name: &def.name, args };
            compose(cx, found, owner, target, &inner, Some((layer, reported)));
        } else if cx.hir.is_constraint(found) {
            read_use(cx, c.file, part, layer, target, Some(via));
        } else if is_serial(cx, found) || is_brought(cx, found) {
            // On a parameter or a result only a constraint is of the
            // signature: the others are of the parameter itself.
            let (mut owner, mut target) = (owner, target);
            if let Annotated::Field(adt, index) = owner
                && let Some(f) = crate::signatures::function(cx, adt)
            {
                let name = cx.hir.annotation_defs[found.0 as usize].name.clone();
                if index >= cx.hir.funcs[f.0 as usize].params.len() {
                    let message = format!("`@{}` lists `@{name}`, which says nothing of a result", via.name);
                    cx.error(via.file, via.range, message, None);
                    continue;
                }
                (owner, target) = (Annotated::Param(f, index), Target::Parameter);
            }
            read_use(cx, c.file, part, owner, target, Some(via));
            if twice(cx, owner, found) {
                let name = cx.hir.annotation_defs[found.0 as usize].name.clone();
                cx.error(via.file, via.range, format!("`@{name}` is written twice here"), None);
            }
        }
    }
}

/// An error a composed annotation's declaration has, said once however
/// often it is used.
fn error_once(cx: &mut Cx, file: usize, range: dovy_syntax::TextRange, message: String) {
    if !cx.diags.iter().any(|d| d.file == file && d.range == range && d.message == message) {
        cx.error(file, range, message, None);
    }
}

/// The argument each parameter of the composed annotation `def` stands
/// for at the use `node`; `None` when they do not fit, which is reported.
fn forwarded(
    cx: &mut Cx,
    file: usize,
    node: &SyntaxNode,
    def: &AnnotationDef,
    via: Option<&Via<'_>>,
) -> Option<Vec<(String, Option<(usize, SyntaxNode)>)>> {
    let mut out: Vec<(String, Option<(usize, SyntaxNode)>)> =
        def.params.iter().map(|p| (p.name.clone(), None)).collect();
    let mut positional = 0;
    for a in node.children().find_map(ast::ArgList::cast).into_iter().flat_map(|l| l.args().collect::<Vec<_>>()) {
        let Some(expr) = a.expr() else { continue };
        let slot = match a.name() {
            Some(n) => out.iter().position(|(p, _)| *p == n.syntax().text().to_string()),
            None => {
                positional += 1;
                Some(positional - 1).filter(|k| *k < out.len())
            }
        };
        // Wrong arguments are reported where the annotation's own use is read.
        out[slot?].1 = Some(through(via, file, expr));
    }
    for (p, slot) in def.params.iter().zip(&mut out) {
        if slot.1.is_none()
            && let Some(d) = p.default
            && let Source::Default { file, expr } = &cx.sources[d.0 as usize]
        {
            slot.1 = Some((*file, expr.clone()));
        }
    }
    Some(out)
}

/// `expr`, or the argument it stands for when it names a parameter of the
/// composed annotation it is written in.
pub(crate) fn through(via: Option<&Via<'_>>, file: usize, expr: SyntaxNode) -> (usize, SyntaxNode) {
    let given = via.filter(|_| expr.kind() == PATH_EXPR).and_then(|v| {
        let name = expr.text().to_string();
        v.args.iter().find(|(p, _)| *p == name.trim())?.1.clone()
    });
    given.unwrap_or((file, expr))
}

/// Read the annotations of the parameters of `f`, declared by `node`, and
/// of its result: a constraint belongs to the signature.
fn read_signature(cx: &mut Cx, file: usize, node: &SyntaxNode, f: FuncId) {
    let params = cx.hir.funcs[f.0 as usize].params.len();
    for (i, written) in signature(node).into_iter().enumerate() {
        for (place, uses) in written {
            let mut seen: Vec<AnnId> = Vec::new();
            for a in uses {
                let constraint = place > 0
                    || i >= params
                    || part_of(cx, file, &a)
                        .is_some_and(|id| cx.hir.is_constraint(id) || cx.composed.contains_key(&id));
                let (owner, target) = match (constraint, place) {
                    (false, _) => (Annotated::Param(f, i), Target::Parameter),
                    (true, 0) => (Annotated::Field(crate::signatures::of(cx, file, f), i), Target::Field),
                    (true, p) => (Annotated::Place(crate::signatures::of(cx, file, f), i, p), Target::TypeArgument),
                };
                let Some(id) = read_use(cx, file, &a, owner, target, None) else { continue };
                let name = cx.hir.annotation_defs[id.0 as usize].name.clone();
                if seen.contains(&id) {
                    cx.error(file, a.text_range(), format!("`@{name}` is written twice here"), None);
                    let first = cx.hir.annotations.iter().rposition(|u| u.owner == owner && u.ann == id);
                    cx.hir.annotations.truncate(first.unwrap_or(cx.hir.annotations.len()));
                } else if i >= params && place == 0 && !cx.hir.is_constraint(id) && !cx.composed.contains_key(&id) {
                    cx.error(
                        file,
                        a.text_range(),
                        format!("`@{name}` is not a constraint, so it says nothing of a result"),
                        None,
                    );
                } else {
                    seen.push(id);
                }
            }
        }
        // `@Validated` names the group of a route's body.
        let owner = Annotated::Param(f, i);
        if let Some(u) = cx.hir.builtin_on(owner, "Validated").filter(|_| !cx.hir.has_builtin(owner, "Body")) {
            let span = u.span;
            cx.error(
                span.file,
                span.range,
                "`@Validated` on a parameter is for the `@Body` of a route",
                Some("elsewhere, call `validation.validate(x, [group])`".into()),
            );
        }
    }
}

/// Read every annotation written, now that every declaration is known.
pub(crate) fn resolve(cx: &mut Cx) {
    let saved = std::mem::take(&mut cx.scope);
    check_composed(cx);
    for p in std::mem::take(&mut cx.pending_annotations) {
        let mut seen: Vec<AnnId> = Vec::new();
        let own = p.node.children().filter(|n| n.kind() == ANNOTATION);
        for a in p.uses.clone().unwrap_or_else(|| own.collect()) {
            if let Annotated::Func(f) = p.owner
                && crate::named::member_needs(cx, p.file, &p.node, &a, f)
            {
                continue;
            }
            if let Some(id) = read_use(cx, p.file, &a, p.owner, p.target, None) {
                if seen.contains(&id) || twice(cx, p.owner, id) {
                    let name = cx.hir.annotation_defs[id.0 as usize].name.clone();
                    cx.error(p.file, a.text_range(), format!("`@{name}` is written twice here"), None);
                    let first = cx.hir.annotations.iter().rposition(|u| u.owner == p.owner && u.ann == id);
                    cx.hir.annotations.truncate(first.unwrap_or(cx.hir.annotations.len()));
                } else {
                    seen.push(id);
                }
            }
        }
        if let Annotated::Func(f) = p.owner {
            read_signature(cx, p.file, &p.node, f);
        }
    }
    cx.scope = saved;
    contradictions(cx);
}

/// One `@Name(args)`: the annotation, its target and its arguments.
/// `via` is the use of a composed annotation that lists it.
fn read_use(
    cx: &mut Cx,
    file: usize,
    node: &SyntaxNode,
    owner: Annotated,
    target: Target,
    via: Option<&Via<'_>>,
) -> Option<AnnId> {
    let range = node.text_range();
    let names: Vec<SyntaxNode> = node
        .children()
        .find(|n| n.kind() == PATH)
        .map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect())
        .unwrap_or_default();
    let last = names.last()?;
    let name = last.text().to_string();
    let key = format!("@{name}");
    let found = match names.len() {
        1 => cx.item(file, &key, last.text_range()).or_else(|| cx.lookup(file, &name)),
        2 => match cx.pkgs.alias(file, &names[0].text().to_string()) {
            Some(pkg) => match cx.pkgs.exported(pkg, &key) {
                Some(item) => Some(item),
                None => cx.qualified_item(file, pkg, &name, last.text_range()),
            },
            None => {
                let pkg = names[0].text().to_string();
                cx.error(file, names[0].text_range(), format!("no package `{pkg}` is imported here"), None);
                return None;
            }
        },
        _ => {
            cx.not_yet(file, range, "an annotation named by a path longer than `package.Name`");
            return None;
        }
    };
    if names.len() == 1 && name == "Derive" && !matches!(found, Some(Item::Annotation(_))) {
        derive(cx, file, node, owner, via);
        return None;
    }
    if names.len() == 1 && name == "EncodedAs" && !matches!(found, Some(Item::Annotation(_))) {
        crate::formats::encoded_as(cx, file, node, owner);
        return None;
    }
    if names.len() == 1 && name == "Codec" && !matches!(found, Some(Item::Annotation(_))) {
        crate::codecs::written(cx, file, node, owner, via);
        return None;
    }
    if names.len() == 1 && name == "Unwrapped" && !matches!(found, Some(Item::Annotation(_))) {
        unwrapped(cx, file, node, owner);
        return None;
    }
    let id = match found {
        Some(Item::Annotation(id)) => id,
        Some(_) => {
            cx.error(
                file,
                last.text_range(),
                format!("`{name}` is not an annotation"),
                Some(format!("declare one with `annotation {name}`")),
            );
            return None;
        }
        // Read with the type's declaration (`foreign::read_repr`).
        None if names.len() == 1 && ["Layout", "Align"].contains(&name.as_str()) => {
            if !matches!(owner, Annotated::Adt(_)) {
                cx.error(file, range, format!("`@{name}` is written on a `value` or `enum` declaration"), None);
            }
            return None;
        }
        // Read by `diff::with_derivatives`, which writes the derivatives, and
        // by `fused::with_kernels`.
        None if names.len() == 1
            && matches!(name.as_str(), "Differentiable" | "Derivative" | "Checkpoint" | "MemoryBudget" | "Fused") =>
        {
            if !matches!(target, Target::Function) {
                cx.error(file, range, format!("`@{name}` is written on a function"), None);
            }
            return None;
        }
        // Read before the first pass by `when::without_excluded`.
        None if names.len() == 1 && name == "When" => return None,
        None if names.len() == 1 && LATER.contains(&name.as_str()) => {
            cx.not_yet(file, range, &format!("`@{name}`"));
            return None;
        }
        None if names.len() == 1 => {
            cx.error(
                file,
                last.text_range(),
                format!("there is no annotation `{name}`"),
                Some(format!("declare it: `annotation {name}`, or import the package that does")),
            );
            return None;
        }
        None => return None,
    };
    named_at(cx, file, last, id);
    let def = cx.hir.annotation_defs[id.0 as usize].clone();
    // A wrapping annotation on a type wraps the type's methods (13.6).
    let type_wrap = matches!(owner, Annotated::Adt(_) | Annotated::Extend(..))
        && def.targets.as_ref().is_some_and(|t| t.contains(&Target::Function))
        && cx.applies.iter().any(|a| a.ann == id && matches!(a.act, crate::wrap::Act::Wrap { .. }));
    let mut choice = crate::wrap::Choice::default();
    let composed = cx.composed.contains_key(&id);
    if target == Target::Extend && !type_wrap && !composed {
        let message = match via {
            Some(v) => format!("`@{}` is not used on an `extend` block: it lists `@{name}`", v.name),
            None => format!("`@{name}` is not used on an `extend` block"),
        };
        let (file, range) = via.map_or((file, range), |v| (v.file, v.range));
        cx.error(file, range, message, Some("an annotation that wraps functions is, for each `pub` one in it".into()));
        return None;
    }
    if def.builtin && name == "ReportAs" && via.is_none() {
        cx.error(
            file,
            range,
            "`@ReportAs` is written on the declaration of a composed annotation",
            Some("`@ReportAs(\"...\") annotation Name = [...]`".into()),
        );
        return None;
    }
    if let Some(targets) = &def.targets
        && !targets.contains(&target)
        && !(target == Target::Trait && targets.contains(&Target::Type))
        && !type_wrap
    {
        if let Some(v) = via {
            let message = format!("`@{}` is not used on {}: it lists `@{name}`", v.name, target.describe());
            cx.error(v.file, v.range, message, None);
            return None;
        }
        let allowed: Vec<&str> = targets.iter().map(|t| t.describe()).collect();
        cx.error(
            file,
            range,
            format!("`@{name}` is not used on {}", target.describe()),
            Some(format!("it is declared for {}", join_or(&allowed))),
        );
        return None;
    }
    if target == Target::TypeArgument && via.is_none() && !composed && !cx.hir.is_constraint(id) {
        cx.error(
            file,
            range,
            format!("`@{name}` is not a constraint, and only constraints are written on a type argument"),
            None,
        );
        return None;
    }
    let mut given: Vec<Option<SyntaxNode>> = vec![None; def.params.len()];
    let mut ok = true;
    if let Some(message) = crate::constraints::misfit(cx, id, owner) {
        match via {
            Some(v) => cx.error(v.file, v.range, format!("in `@{}`: {message}", v.name), None),
            None => cx.error(file, range, message, None),
        }
        return None;
    }
    // `@OneOf("eur", "usd")` takes any number of constants, each an
    // argument of its own; `@Skip(Format.Json, on = Encode)` any number of
    // formats.
    let skip = def.builtin && name == "Skip";
    let listed = skip || def.builtin && name == "OneOf";
    let mut constants = Vec::new();
    if def.builtin
        && name == "SkipNull"
        && let Annotated::Field(adt, index) = owner
        && let ty = cx.hir.adts[adt.0 as usize].fields[index].ty
        && !matches!(ty, crate::Ty::Nullable(_) | crate::Ty::Error)
    {
        let shown = cx.hir.show(ty);
        cx.error(file, range, format!("`@SkipNull` is written on a nullable field, not on `{shown}`"), None);
        return None;
    }
    if listed && let Some(list) = node.children().find(|n| n.kind() == ARG_LIST) {
        let args: Vec<ast::Arg> = list.children().filter_map(ast::Arg::cast).collect();
        if skip {
            for a in &args {
                let Some(expr) = a.expr() else { continue };
                let on = a.name().map(|n| n.syntax().text().to_string());
                // Which formats and which direction is known without
                // running anything: they are named.
                let path = matches!(expr.kind(), PATH_EXPR | FIELD_EXPR);
                let last = expr.text().to_string().rsplit('.').next().unwrap_or("").trim().to_string();
                let of = if on.is_none() { "Format" } else { "Direction" };
                let known = matches!(cx.prelude_item(of), Some(Item::Adt(e))
                    if cx.hir.adts[e.0 as usize].variants.iter().any(|v| v.name == last));
                if a.is_spread() || !path || !known {
                    cx.error(
                        file,
                        a.syntax().text_range(),
                        "`@Skip` names the formats, and the direction",
                        Some("write `@Skip(Format.Json, Format.Xml)` or `@Skip(on = Encode)`".into()),
                    );
                    return None;
                }
                match on.as_deref() {
                    None => constants.push(expr),
                    Some("on") if given[1].is_none() => given[1] = Some(expr),
                    Some(n) => {
                        let message = match n {
                            "on" => "`on` is given twice".to_string(),
                            _ => format!("`@Skip` has no parameter named `{n}`"),
                        };
                        cx.error(file, a.syntax().text_range(), message, None);
                        return None;
                    }
                }
            }
        } else if let Some(a) = args.iter().find(|a| a.name().is_some() || a.is_spread()) {
            cx.error(
                file,
                a.syntax().text_range(),
                "`@OneOf` takes the constants themselves",
                Some("write `@OneOf(\"eur\", \"usd\")`".into()),
            );
            return None;
        }
        if !skip {
            constants = args.iter().filter_map(ast::Arg::expr).collect();
        }
    } else if let Some(list) = node.children().find_map(ast::ArgList::cast) {
        let mut positional = 0;
        let mut seen_named = false;
        for a in list.args() {
            let Some(expr) = a.expr() else { continue };
            if a.is_spread() {
                cx.error(file, a.syntax().text_range(), "an annotation takes no spread arguments", None);
                ok = false;
                continue;
            }
            // `@Length(3..30)`: an inclusive range fills `min` and `max`.
            let bounds =
                (def.params.iter().position(|p| p.name == "min"), def.params.iter().position(|p| p.name == "max"));
            if a.name().is_none()
                && !seen_named
                && positional == 0
                && expr.kind() == RANGE_EXPR
                && let (Some(lo), Some(hi)) = bounds
            {
                let ends: Vec<SyntaxNode> = expr.children().collect();
                let inclusive = expr.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == DOT2);
                if ends.len() != 2 || !inclusive {
                    cx.error(
                        file,
                        a.syntax().text_range(),
                        format!("`@{name}` takes an inclusive range with both ends, such as `3..30`"),
                        Some("for one bound, name it: `min = 3` or `max = 30`".into()),
                    );
                    ok = false;
                    continue;
                }
                positional = lo.max(hi) + 1;
                given[lo] = Some(ends[0].clone());
                given[hi] = Some(ends[1].clone());
                continue;
            }
            // `only`, `except` and `members` choose the methods a type's
            // wrap applies to.
            if type_wrap
                && let Some(n) = a.name()
                && matches!(n.syntax().text().to_string().as_str(), "only" | "except" | "members")
                && def.params.iter().all(|p| p.name != n.syntax().text().to_string())
            {
                seen_named = true;
                let which = n.syntax().text().to_string();
                if which == "members" {
                    match expr.text().to_string().as_str() {
                        "Members.All" => choice.all = true,
                        "Members.Pub" => choice.all = false,
                        _ => {
                            cx.error(file, expr.text_range(), "`members` is `Members.Pub` or `Members.All`", None);
                            ok = false;
                        }
                    }
                    continue;
                }
                let names: Option<Vec<String>> = (expr.kind() == LIST_EXPR)
                    .then(|| expr.children().map(|e| string_literal(&e)).collect::<Option<Vec<String>>>())
                    .flatten();
                match names {
                    Some(list) if which == "only" => choice.only = Some(list),
                    Some(list) => choice.except = list,
                    None => {
                        cx.error(
                            file,
                            expr.text_range(),
                            format!("`{which}` takes a list of method names or `*` patterns"),
                            Some(format!("write `{which} = [\"find*\", \"save\"]`")),
                        );
                        ok = false;
                    }
                }
                continue;
            }
            let index = match a.name() {
                Some(n) => {
                    seen_named = true;
                    let text = n.syntax().text().to_string();
                    match def.params.iter().position(|p| p.name == text) {
                        Some(i) => i,
                        None => {
                            cx.error(
                                file,
                                n.syntax().text_range(),
                                format!("`@{name}` has no parameter named `{text}`"),
                                None,
                            );
                            ok = false;
                            continue;
                        }
                    }
                }
                None if seen_named => {
                    cx.error(file, a.syntax().text_range(), "positional arguments come before named ones", None);
                    ok = false;
                    continue;
                }
                None => {
                    positional += 1;
                    if positional > def.params.len() {
                        let n = def.params.len();
                        let message = if n == 0 {
                            format!("`@{name}` takes no arguments")
                        } else {
                            format!("too many arguments: `@{name}` takes {n}")
                        };
                        cx.error(file, a.syntax().text_range(), message, None);
                        ok = false;
                        continue;
                    }
                    positional - 1
                }
            };
            if given[index].is_some() {
                let p = &def.params[index].name;
                cx.error(file, a.syntax().text_range(), format!("`{p}` is given twice"), None);
                ok = false;
                continue;
            }
            given[index] = Some(expr);
        }
    }
    let mut args = Vec::new();
    if listed {
        let list = crate::constraints::arg_ty(cx, &name, "values", owner).unwrap_or(def.params[0].ty);
        let elem = cx.hir.adt_of(list).and_then(|(_, x)| x.first().copied()).unwrap_or(crate::Ty::Error);
        if constants.is_empty() && !skip {
            cx.error(file, range, "`@OneOf` lists the constants it accepts: `@OneOf(\"eur\", \"usd\")`", None);
            ok = false;
        }
        for expr in constants {
            let (file, expr) = through(via, file, expr);
            let f = FuncDef {
                name: format!("@{name}.{}${}", def.params[0].name, cx.hir.funcs.len()),
                kind: FuncKind::Free,
                params: Vec::new(),
                ret: elem,
                body: None,
                span: Span { file, range: expr.text_range() },
                generics: Vec::new(),
            };
            args.push(cx.add_func(f, Source::Default { file, expr }, RetState::Known));
        }
    }
    let first = if skip { 1 } else { usize::from(listed) };
    for (p, expr) in def.params.iter().zip(given).skip(first) {
        let ty = if def.builtin { crate::constraints::arg_ty(cx, &name, &p.name, owner) } else { None };
        match (expr, p.default) {
            (Some(expr), _) => {
                let (file, expr) = through(via, file, expr);
                let f = FuncDef {
                    // Unique: each use has its own.
                    name: format!("@{name}.{}${}", p.name, cx.hir.funcs.len()),
                    kind: FuncKind::Free,
                    params: Vec::new(),
                    ret: ty.unwrap_or(p.ty),
                    body: None,
                    span: Span { file, range: expr.text_range() },
                    generics: Vec::new(),
                };
                args.push(cx.add_func(f, Source::Default { file, expr }, RetState::Known));
            }
            (None, Some(d)) => args.push(d),
            (None, None) => {
                cx.error(file, range, format!("`@{name}` needs a value for `{}`", p.name), None);
                ok = false;
            }
        }
    }
    if !ok {
        return None;
    }
    if type_wrap {
        cx.type_wraps.insert((owner, id), choice);
    }
    // What a composed annotation brings acts where that one is written.
    let brought = via.filter(|_| is_brought(cx, id));
    let span = brought.map_or(Span { file, range }, |v| Span { file: v.file, range: v.range });
    let part = brought.map(|_| node.text().to_string().trim().trim_start_matches('@').to_string());
    cx.hir.annotations.push(AnnotationUse { owner, ann: id, args, span, part });
    crate::codecs::annotated(cx, file, range, owner, id);
    if composed && let Some(args) = forwarded(cx, file, node, &def, None) {
        compose(cx, id, owner, target, &Via { file, range, name: &name, args }, None);
    }
    Some(id)
}

/// The text of a string literal without interpolation.
fn string_literal(e: &SyntaxNode) -> Option<String> {
    if e.kind() != STRING_LIT {
        return None;
    }
    let mut out = String::new();
    for t in e.descendants_with_tokens().filter_map(|t| t.into_token()) {
        match t.kind() {
            STR_TEXT => out.push_str(t.text()),
            STR_DOLLAR | INTERP_OPEN => return None,
            _ => {}
        }
    }
    Some(out)
}

/// `@Unwrapped(A, B)` on a method: the type's wraps it opts out of (13.6).
fn unwrapped(cx: &mut Cx, file: usize, node: &SyntaxNode, owner: Annotated) {
    let range = node.text_range();
    let Annotated::Func(f) = owner else {
        cx.error(file, range, "`@Unwrapped` is written on a method".to_string(), None);
        return;
    };
    let mut names = Vec::new();
    let mut written = false;
    if let Some(list) = node.children().find_map(ast::ArgList::cast) {
        for a in list.args() {
            let Some(expr) = a.expr() else { continue };
            written = true;
            if a.name().is_some() || expr.kind() != PATH_EXPR {
                cx.error(file, expr.text_range(), "`@Unwrapped` lists annotations by name: `@Unwrapped(Timed)`", None);
                continue;
            }
            let name = expr.text().to_string();
            match cx.item(file, &format!("@{name}"), expr.text_range()) {
                Some(Item::Annotation(id)) => {
                    named_at(cx, file, &expr, id);
                    names.push(id)
                }
                _ => cx.error(file, expr.text_range(), format!("there is no annotation `{name}`"), None),
            }
        }
    }
    if !written {
        cx.error(file, range, "`@Unwrapped` names the annotations to leave out: `@Unwrapped(Timed)`", None);
        return;
    }
    cx.unwrapped.entry(f).or_default().extend(names);
}

/// Whether `expr`, in the list of a `@Derive`, is `Reflect` or
/// `Reflect(...)`, with the options given; a trait of the program's own by
/// that name is not.
fn reflect_entry(cx: &Cx, file: usize, expr: &SyntaxNode) -> Option<Option<SyntaxNode>> {
    let (name, options) = match expr.kind() {
        PATH_EXPR => (expr.clone(), None),
        CALL_EXPR => (expr.children().next()?, expr.children().find(|n| n.kind() == ARG_LIST)),
        _ => return None,
    };
    (name.kind() == PATH_EXPR && name.text() == "Reflect" && cx.lookup(file, "Reflect").is_none()).then_some(options)
}

/// The members `Reflect(include = ...)` reaches.
fn reflect_reach(options: &SyntaxNode) -> Option<Reach> {
    let list = ast::ArgList::cast(options.clone())?;
    let args: Vec<_> = list.args().collect();
    let [a] = args.as_slice() else { return None };
    if a.name().is_none_or(|n| n.text() != "include") {
        return None;
    }
    match a.expr()?.text().to_string().as_str() {
        "Pub" => Some(Reach::Pub),
        "Internal" => Some(Reach::Internal),
        "All" => Some(Reach::All),
        _ => None,
    }
}

/// `@Derive(Trait, ...)` on a type (chapter 13.7).
///
/// The traits are named where it is written, which for one that a composed
/// annotation lists is there; what is wrong for this type is said at `via`.
fn derive(cx: &mut Cx, file: usize, node: &SyntaxNode, owner: Annotated, via: Option<&Via<'_>>) {
    let range = node.text_range();
    let used = |at: dovy_syntax::TextRange| via.map_or((file, at), |v| (v.file, v.range));
    let Annotated::Adt(adt) = owner else {
        let (file, range) = used(range);
        cx.error(file, range, "`@Derive` is used on a type: a value, a class or an enum".to_string(), None);
        return;
    };
    let Some(list) = node.children().find_map(ast::ArgList::cast) else {
        cx.error(file, range, "`@Derive` lists the traits to implement: `@Derive(Eq, Hash)`".to_string(), None);
        return;
    };
    for a in list.args() {
        let Some(expr) = a.expr() else { continue };
        let arange = expr.text_range();
        let (at_file, at) = used(arange);
        // Run-time reflection (13.5): the name needs no import, and says
        // which members it reaches.
        if a.name().is_none()
            && let Some(options) = reflect_entry(cx, file, &expr)
        {
            let reach = match options {
                None => Some(Reach::Pub),
                Some(list) => reflect_reach(&list),
            };
            match reach {
                None => cx.error(
                    file,
                    arange,
                    "`Reflect` takes `include`, the members it reaches: `Pub`, `Internal` or `All`".to_string(),
                    Some("write `@Derive(Reflect)` for the `pub` members, or `@Derive(Reflect(include = All))` for every member".into()),
                ),
                Some(_) if cx.hir.reflected.iter().any(|(a, _)| *a == adt) => {
                    cx.error(at_file, at, "`Reflect` is listed twice".to_string(), None)
                }
                Some(reach) => cx.hir.reflected.push((adt, reach)),
            }
            continue;
        }
        if a.name().is_some() || expr.kind() != PATH_EXPR {
            cx.not_yet(file, arange, "a derived trait with options");
            continue;
        }
        let tname = expr.text().to_string();
        let found = if tname.contains('.') { None } else { cx.item(file, &tname, arange) };
        // `Default` has a static function, which a trait cannot declare
        // yet: the type gets `static fun default()` (chapter 4.8).
        if tname == "Default" && found.is_none() {
            if cx.hir.derive_default.iter().any(|(a, _)| *a == adt) {
                cx.error(at_file, at, "`Default` is listed twice".to_string(), None);
            } else {
                cx.hir.derive_default.push((adt, Span { file: at_file, range: at }));
            }
            continue;
        }
        // A data format: the format's package reads and writes any type
        // by reflection, and deriving it lets it see every field.
        if found.is_none()
            && matches!(
                tname.as_str(),
                "Json" | "Toml" | "Yaml" | "Csv" | "Xml" | "Config" | "Args" | "Binary" | "Avro" | "Proto"
            )
        {
            if cx.hir.derive_formats.iter().any(|(a, n)| *a == adt && *n == tname) {
                cx.error(at_file, at, format!("`{tname}` is listed twice"), None);
            } else {
                if let Some(format) = crate::formats::Format::named(&tname) {
                    let span = Span { file: at_file, range: at };
                    cx.derived_formats.push(crate::formats::Derived { adt, format, span });
                }
                cx.hir.derive_formats.push((adt, tname));
            }
            continue;
        }
        let Some(Item::Trait(t)) = found else {
            match found {
                Some(_) => cx.error(file, arange, format!("`{tname}` is not a trait"), None),
                None if matches!(tname.as_str(), "Proto" | "Row") => {
                    cx.not_yet(file, arange, &format!("`@Derive({tname})`"))
                }
                None => cx.error(file, arange, format!("there is no trait `{tname}`"), None),
            }
            continue;
        };
        if cx.hir.derives.iter().any(|d| d.adt == adt && d.trait_ == t) {
            cx.error(at_file, at, format!("`{tname}` is listed twice"), None);
            continue;
        }
        let known = [cx.hir.show_trait, cx.hir.eq_trait, cx.hir.hash_trait, cx.hir.ord_trait];
        if !known.contains(&Some(t)) {
            cx.not_yet(file, arange, &format!("`@Derive({tname})`"));
            continue;
        }
        cx.hir.derives.push(crate::Derived { adt, trait_: t, span: Span { file: at_file, range: at } });
    }
}

fn join_or(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Built-ins that cannot be written together.
fn contradictions(cx: &mut Cx) {
    let mut errors = Vec::new();
    for u in &cx.hir.annotations {
        if cx.hir.builtin_name(u.ann) == Some("NoInline") && cx.hir.has_builtin(u.owner, "Inline") {
            errors.push((u.span, "a function cannot be both `@Inline` and `@NoInline`"));
        }
    }
    for (span, message) in errors {
        cx.error(span.file, span.range, message.to_string(), None);
    }
}

impl Hir {
    /// The annotations written on `owner`.
    pub fn annotations_on(&self, owner: Annotated) -> impl Iterator<Item = &AnnotationUse> {
        self.annotations.iter().filter(move |u| u.owner == owner)
    }

    /// The name of a prelude annotation, for the uses of it.
    pub fn builtin_name_of(&self, ann: AnnId) -> Option<&str> {
        self.builtin_name(ann)
    }

    pub(crate) fn builtin_name(&self, ann: AnnId) -> Option<&str> {
        let d = &self.annotation_defs[ann.0 as usize];
        d.builtin.then_some(d.name.as_str())
    }

    /// The use of the prelude's annotation `name` on `owner`, if written.
    pub fn builtin_on(&self, owner: Annotated, name: &str) -> Option<&AnnotationUse> {
        self.annotations_on(owner).find(|u| self.builtin_name(u.ann) == Some(name))
    }

    pub fn has_builtin(&self, owner: Annotated, name: &str) -> bool {
        self.builtin_on(owner, name).is_some()
    }

    /// Whether `@Suppress("lint")` is written on the function or on its
    /// type, once constants are computed.
    pub(crate) fn lint_suppressed(&self, f: FuncId, lint: &str) -> bool {
        let on = |owner: Annotated| {
            self.annotations_on(owner).any(|u| {
                self.builtin_name(u.ann) == Some("Suppress") && self.annotation_str(u, 0).as_deref() == Some(lint)
            })
        };
        on(Annotated::Func(f)) || self.func_adt(f).is_some_and(|a| on(Annotated::Adt(a)))
    }

    /// The computed value of a string argument, once constants are
    /// computed.
    pub fn annotation_str(&self, u: &AnnotationUse, index: usize) -> Option<String> {
        let f = *u.args.get(index)?;
        let body = self.funcs[f.0 as usize].body.as_ref()?;
        match &body.expr(body.root?).kind {
            ExprKind::Lit(Lit::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// Where a function belongs, for annotations written on the type.
    pub(crate) fn func_adt(&self, f: FuncId) -> Option<AdtId> {
        match self.funcs[f.0 as usize].kind {
            FuncKind::Method { adt, .. } | FuncKind::Static { adt } | FuncKind::Ctor { adt } => Some(adt),
            _ => None,
        }
    }
}

/// `@MustUse`: a call whose result is dropped as a statement, to a
/// function or returning a type marked with it, is an error (chapter 13.2).
pub(crate) fn must_use(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    for def in &hir.funcs {
        let Some(body) = &def.body else { continue };
        for e in &body.exprs {
            let ExprKind::Block { stmts, .. } = &e.kind else { continue };
            for s in stmts {
                let Stmt::Expr(x) = s else { continue };
                if body.discarded.contains(x) {
                    continue;
                }
                let x = body.expr(*x);
                let ExprKind::Call { func, .. } = &x.kind else { continue };
                let name = &hir.funcs[func.0 as usize].name;
                let by_type = hir.adt_of(x.ty).is_some_and(|(adt, _)| hir.has_builtin(Annotated::Adt(adt), "MustUse"));
                if hir.has_builtin(Annotated::Func(*func), "MustUse") || by_type {
                    let what = if by_type {
                        format!("its result, a `{}`, is marked `@MustUse`", hir.show(x.ty))
                    } else {
                        format!("`{name}` is marked `@MustUse`")
                    };
                    diags.push(Diagnostic {
                        file: x.span.file,
                        range: x.span.range,
                        message: format!("the result of this call is dropped, but {what}"),
                        help: Some("use it, or drop it on purpose with `let _ = ...`".into()),
                    });
                }
            }
        }
    }
}

/// What a body uses that an annotation may be about: the functions it
/// calls, with the types they belong to, the variants and the fields; each
/// as messages name it, and where.
fn uses_in(hir: &Hir, body: &Body) -> Vec<(Annotated, String, ExprId)> {
    let mut out = Vec::new();
    for (k, e) in body.exprs.iter().enumerate() {
        let at = ExprId(k as u32);
        match &e.kind {
            ExprKind::Call { func, .. } => {
                let f = &hir.funcs[func.0 as usize];
                if f.name.contains('$') || f.name.starts_with('@') {
                    continue;
                }
                out.push((Annotated::Func(*func), format!("`{}`", f.name), at));
                if let Some(adt) = hir.func_adt(*func) {
                    out.push((Annotated::Adt(adt), format!("`{}`", hir.adts[adt.0 as usize].name), at));
                }
            }
            ExprKind::Variant { adt, variant, .. } => {
                let d = &hir.adts[adt.0 as usize];
                out.push((Annotated::Adt(*adt), format!("`{}`", d.name), at));
                let v = format!("`{}.{}`", d.name, d.variants[*variant].name);
                out.push((Annotated::Variant(*adt, *variant), v, at));
            }
            ExprKind::Field { base, index } => {
                if let Some((adt, _)) = hir.adt_of(body.expr(*base).ty) {
                    let d = &hir.adts[adt.0 as usize];
                    if let Some(f) = d.fields.get(*index) {
                        out.push((Annotated::Field(adt, *index), format!("`{}.{}`", d.name, f.name), at));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// What `[experimental] features` of a manifest puts before each name in
/// the features of its package: no feature of `[features]` has a colon.
pub const EXPERIMENTAL: &str = "experimental:";

/// `@Experimental("name")` (chapter 26.5): using the declaration is an
/// error, except in the project that declares it, in a package whose
/// `dovy.toml` lists `name` in `[experimental] features`, and inside a
/// declaration that is experimental itself.
pub(crate) fn experimental(cx: &Cx, diags: &mut Vec<Diagnostic>) {
    let hir = &cx.hir;
    if !hir.annotations.iter().any(|u| hir.builtin_name(u.ann) == Some("Experimental")) {
        return;
    }
    let in_std = |file: usize| {
        let pkg = cx.pkgs.pkg_of(file);
        let name = &cx.pkgs.names[pkg];
        pkg == cx.pkgs.prelude || name.starts_with("std.") || name.contains(".std.")
    };
    let marked = |owner: Annotated| hir.builtin_on(owner, "Experimental");
    for (i, def) in hir.funcs.iter().enumerate() {
        let here = FuncId(i as u32);
        let Some(body) = &def.body else { continue };
        let file = def.span.file;
        if in_std(file)
            || marked(Annotated::Func(here)).is_some()
            || hir.func_adt(here).is_some_and(|a| marked(Annotated::Adt(a)).is_some())
        {
            continue;
        }
        let mut found: Vec<dovy_syntax::TextRange> = Vec::new();
        for (owner, what, at) in uses_in(hir, body) {
            let Some(u) = marked(owner) else { continue };
            if !in_std(u.span.file) && cx.pkgs.file_scope.get(file) == cx.pkgs.file_scope.get(u.span.file) {
                continue;
            }
            let name = hir.annotation_str(u, 0).unwrap_or_default();
            if crate::facts::feature_in(file, &format!("{EXPERIMENTAL}{name}")) {
                continue;
            }
            let range = body.expr(at).span.range;
            if found.contains(&range) {
                continue;
            }
            found.push(range);
            diags.push(Diagnostic {
                file,
                range,
                message: format!("{what} is experimental: it may change or go in any minor release"),
                help: Some(format!(
                    "to use it anyway, add `{name}` to `[experimental] features = [...]` of dovy.toml, or mark what uses it `@Experimental(\"{name}\")`"
                )),
            });
        }
    }
}

/// `@Deprecated`: a warning at every use in code, except inside the
/// deprecated declaration itself and where `@Suppress("deprecation")`
/// says otherwise.
pub(crate) fn deprecations(hir: &Hir) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    if !hir.annotations.iter().any(|u| hir.builtin_name(u.ann) == Some("Deprecated")) {
        return out;
    }
    let deprecated = |owner: Annotated| hir.builtin_on(owner, "Deprecated");
    for (i, def) in hir.funcs.iter().enumerate() {
        let here = FuncId(i as u32);
        let Some(body) = &def.body else { continue };
        let home = hir.func_adt(here);
        if hir.lint_suppressed(here, "deprecation") {
            continue;
        }
        let inside = |owner: Annotated| match owner {
            Annotated::Func(f) => f == here,
            Annotated::Adt(a) | Annotated::Field(a, _) | Annotated::Place(a, ..) | Annotated::Variant(a, _) => {
                home == Some(a)
            }
            _ => false,
        };
        let mut warn = |owner: Annotated, what: String, at: ExprId, body: &Body| {
            if inside(owner) {
                return;
            }
            let Some(u) = deprecated(owner) else { return };
            let span = body.expr(at).span;
            let message = match hir.annotation_str(u, 0).filter(|m| !m.is_empty()) {
                Some(m) => format!("{what} is deprecated: {m}"),
                None => format!("{what} is deprecated"),
            };
            if !out.iter().any(|d| d.file == span.file && d.range == span.range) {
                out.push(Diagnostic {
                    file: span.file,
                    range: span.range,
                    message,
                    help: Some("write `@Suppress(\"deprecation\")` on the function to keep using it".into()),
                });
            }
        };
        for (owner, what, at) in uses_in(hir, body) {
            warn(owner, what, at, body);
        }
    }
    out.sort_by_key(|d| (d.file, d.range.start()));
    out
}
