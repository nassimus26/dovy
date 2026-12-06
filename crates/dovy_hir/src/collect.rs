// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The first pass: every declaration of the package and its signature.

use std::collections::HashMap;

use dovy_syntax::SyntaxKind::{self, *};
use dovy_syntax::ast::{AstNode, FunDecl};
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, SyntaxToken, TextRange};

use crate::{
    AdtDef, AdtId, AdtKind, Diagnostic, FieldDef, FuncDef, FuncId, FuncKind, GenericParam, Hir, Param, ParamId, Span,
    Ty, VariantDef,
};

/// Said when a feature parses but is not compiled yet.
pub(crate) const NOT_YET: &str = "this build compiles primitives, strings, functions, values, classes, enums, `match`, nullable types, generics and `Result`; the rest of the language arrives in the next steps of the roadmap";

/// A name at the top level of the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Func(FuncId),
    Adt(AdtId),
    /// A `const`: a function without parameters, called where it is used.
    Const(FuncId),
    /// A variant usable by its name alone everywhere: `Ok` and `Err`.
    Variant(AdtId, usize),
}

/// A name inside a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Member {
    Field(usize),
    Method(FuncId),
    Getter(FuncId),
    Static(FuncId),
    /// A variant of an enum, by index.
    Variant(usize),
}

/// Where a function's body comes from.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    /// A `fun` or a `get`.
    Fun {
        file: usize,
        node: SyntaxNode,
    },
    Const {
        file: usize,
        node: SyntaxNode,
    },
    /// The constructor of the type declared by `node`.
    Ctor {
        file: usize,
        node: SyntaxNode,
    },
    /// The default value of a parameter or header field.
    Default {
        file: usize,
        expr: SyntaxNode,
    },
}

/// Whether a function's result type is known yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetState {
    Known,
    /// An expression body without a written type: found by checking it.
    Infer,
    /// Being inferred now; asking again means the function calls itself.
    Inferring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Progress {
    NotStarted,
    Running,
    Done,
}

pub(crate) struct Cx {
    pub hir: Hir,
    pub diags: Vec<Diagnostic>,
    pub items: HashMap<String, Item>,
    pub members: Vec<HashMap<String, Member>>,
    pub sources: Vec<Source>,
    pub ret_state: Vec<RetState>,
    pub checked: Vec<Progress>,
    /// The type parameters whose names are in scope.
    pub scope: Vec<ParamId>,
}

impl Cx {
    pub fn error(&mut self, file: usize, range: TextRange, message: impl Into<String>, help: Option<String>) {
        self.diags.push(Diagnostic { file, range, message: message.into(), help });
    }

    pub fn not_yet(&mut self, file: usize, range: TextRange, what: &str) {
        self.error(file, range, format!("{what} is not compiled yet"), Some(NOT_YET.into()));
    }

    pub fn show(&self, ty: Ty) -> String {
        self.hir.show(ty)
    }

    fn add_func(&mut self, def: FuncDef, source: Source, ret: RetState) -> FuncId {
        let id = FuncId(self.hir.funcs.len() as u32);
        self.hir.funcs.push(def);
        self.sources.push(source);
        self.ret_state.push(ret);
        self.checked.push(Progress::NotStarted);
        id
    }

    /// Resolve a written type. `self_adt` is what `Self` means.
    pub fn resolve_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        match node.kind() {
            PATH_TYPE => {
                let names: Vec<SyntaxNode> = node
                    .children()
                    .find(|n| n.kind() == PATH)
                    .map(|p| p.children().filter(|n| n.kind() == NAME_REF).collect())
                    .unwrap_or_default();
                let targs: Option<Vec<SyntaxNode>> = node.children().find(|n| n.kind() == TYPE_ARGS).map(|a| {
                    a.children()
                        .flat_map(|t| {
                            if is_type_node(t.kind()) {
                                vec![t]
                            } else {
                                t.children().filter(|c| is_type_node(c.kind())).collect()
                            }
                        })
                        .collect()
                });
                if names.len() != 1 {
                    self.not_yet(file, node.text_range(), "a qualified type name");
                    return Ty::Error;
                }
                let name = names[0].text().to_string();
                let plain = |cx: &mut Cx, ty: Ty| {
                    if targs.is_some() {
                        let t = cx.show(ty);
                        cx.error(file, node.text_range(), format!("`{t}` takes no type arguments"), None);
                    }
                    ty
                };
                if name == "Self" {
                    let t = self.self_type(file, node, self_adt);
                    return plain(self, t);
                }
                if let Some(p) = self.scope.iter().rev().find(|p| self.hir.params[p.0 as usize].name == name) {
                    return plain(self, Ty::Param(*p));
                }
                if let Some(ty) = Ty::primitive(&name) {
                    return plain(self, ty);
                }
                match self.items.get(&name) {
                    Some(Item::Adt(id)) => {
                        let id = *id;
                        let want = self.hir.adts[id.0 as usize].generics.len();
                        let given = targs.unwrap_or_default();
                        if given.len() != want {
                            let s = if want == 1 { "" } else { "s" };
                            self.error(
                                file,
                                node.text_range(),
                                format!(
                                    "`{name}` takes {want} type argument{s}, and {} {} given",
                                    given.len(),
                                    if given.len() == 1 { "is" } else { "are" }
                                ),
                                (want > 0 && given.is_empty()).then(|| {
                                    let ps: Vec<String> = self.hir.adts[id.0 as usize]
                                        .generics
                                        .iter()
                                        .map(|p| self.hir.params[p.0 as usize].name.clone())
                                        .collect();
                                    format!("write them: `{name}<{}>`", ps.join(", "))
                                }),
                            );
                            return Ty::Error;
                        }
                        let args: Vec<Ty> = given.iter().map(|t| self.resolve_type(file, t, self_adt)).collect();
                        if args.contains(&Ty::Error) {
                            return Ty::Error;
                        }
                        self.hir.app(id, args)
                    }
                    Some(_) => {
                        self.error(file, node.text_range(), format!("`{name}` is not a type"), None);
                        Ty::Error
                    }
                    None => {
                        let help = self.suggest_type(&name).map(|s| format!("did you mean `{s}`?"));
                        self.error(file, node.text_range(), format!("unknown type `{name}`"), help);
                        Ty::Error
                    }
                }
            }
            SELF_TYPE => self.self_type(file, node, self_adt),
            NULLABLE_TYPE => match node.children().find(|n| is_type_node(n.kind())) {
                Some(inner) => {
                    let t = self.resolve_type(file, &inner, self_adt);
                    self.hir.nullable(t)
                }
                None => Ty::Error,
            },
            TUPLE_TYPE if node.children().next().is_none() => Ty::Unit,
            TUPLE_TYPE => {
                self.not_yet(file, node.text_range(), "a tuple type");
                Ty::Error
            }
            FUN_TYPE => {
                self.not_yet(file, node.text_range(), "a function type");
                Ty::Error
            }
            _ => {
                self.not_yet(file, node.text_range(), "this kind of type");
                Ty::Error
            }
        }
    }

    fn self_type(&mut self, file: usize, node: &SyntaxNode, self_adt: Option<AdtId>) -> Ty {
        match self_adt {
            Some(id) => self.hir.self_ty(id),
            None => {
                self.error(file, node.text_range(), "`Self` means the enclosing type, and there is none here", None);
                Ty::Error
            }
        }
    }

    fn suggest_type(&self, name: &str) -> Option<String> {
        const PRIMS: [&str; 15] = [
            "Bool", "Char", "String", "Unit", "Never", "Int", "Float", "i8", "i16", "i32", "i64", "u8", "u16", "u32",
            "u64",
        ];
        let adts = self.items.iter().filter(|(_, i)| matches!(i, Item::Adt(_))).map(|(n, _)| n.as_str());
        crate::check::closest(name, PRIMS.iter().copied().chain(adts).chain(["f32", "f64"]))
    }
}

// --------------------------------------------------------------- tree access

pub(crate) fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|n| n.kind() == kind)
}

pub(crate) fn token(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == kind)
}

pub(crate) fn name_of(node: &SyntaxNode) -> Option<(String, TextRange)> {
    let n = child(node, NAME)?;
    Some((n.text().to_string(), n.text_range()))
}

pub(crate) fn is_type_node(kind: SyntaxKind) -> bool {
    matches!(kind, PATH_TYPE | NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE | DYN_TYPE | SELF_TYPE)
}

/// The type node written after `:` among `node`'s children.
pub(crate) fn written_type(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut after_colon = false;
    for e in node.children_with_tokens() {
        match e {
            NodeOrToken::Token(t) if t.kind() == COLON => after_colon = true,
            NodeOrToken::Token(t) if t.kind() == EQ => return None,
            NodeOrToken::Node(n) if after_colon && is_type_node(n.kind()) => return Some(n),
            _ => {}
        }
    }
    None
}

/// The expression written after `=` among `node`'s children.
pub(crate) fn initializer(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut after_eq = false;
    for e in node.children_with_tokens() {
        match e {
            NodeOrToken::Token(t) if t.kind() == EQ => after_eq = true,
            NodeOrToken::Node(n) if after_eq => return Some(n),
            _ => {}
        }
    }
    None
}

fn modifiers(node: &SyntaxNode) -> Vec<SyntaxToken> {
    child(node, MODIFIERS)
        .map(|m| m.children_with_tokens().filter_map(|e| e.into_token()).filter(|t| !t.kind().is_trivia()).collect())
        .unwrap_or_default()
}

fn describe(kind: SyntaxKind) -> &'static str {
    match kind {
        IMPORT => "an import",
        TRAIT_DECL => "a trait",
        ENUM_DECL => "an enum",
        EXTEND_DECL => "an `extend` block",
        TYPE_ALIAS => "a type alias",
        ANNOTATION_DECL => "an annotation declaration",
        LET_DECL => "a top-level `let`",
        TEST_DECL => "a test",
        BENCH_DECL => "a benchmark",
        SETTER => "a setter",
        PROPERTY => "a property",
        BODY_FIELD => "a body field",
        _ => "this declaration",
    }
}

// ------------------------------------------------------------------- collect

struct AdtSyntax {
    id: AdtId,
    file: usize,
    node: SyntaxNode,
}

pub(crate) fn collect(files: &[Parse]) -> Cx {
    let mut cx = Cx {
        hir: Hir::default(),
        diags: Vec::new(),
        items: HashMap::new(),
        members: Vec::new(),
        sources: Vec::new(),
        ret_state: Vec::new(),
        checked: Vec::new(),
        scope: Vec::new(),
    };
    for (file, parse) in files.iter().enumerate() {
        for e in parse.errors() {
            cx.error(file, e.range, e.message.clone(), None);
        }
    }

    builtin_result(&mut cx);

    // Types first, so that signatures can name types declared later.
    let mut adts = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        for decl in parse.tree().decls() {
            let kind = match decl.kind() {
                VALUE_DECL => AdtKind::Value,
                CLASS_DECL => AdtKind::Class,
                ENUM_DECL => AdtKind::Enum,
                _ => continue,
            };
            let Some((name, range)) = name_of(&decl) else { continue };
            if !declare(&mut cx, file, &name, range) {
                continue;
            }
            let id = AdtId(cx.hir.adts.len() as u32);
            let generics = type_params(&mut cx, file, &decl);
            cx.hir.adts.push(AdtDef {
                name: name.clone(),
                kind,
                fields: Vec::new(),
                variants: Vec::new(),
                ctor: FuncId(u32::MAX),
                generics,
            });
            cx.members.push(HashMap::new());
            cx.items.insert(name, Item::Adt(id));
            adts.push(AdtSyntax { id, file, node: decl });
        }
    }

    for (file, parse) in files.iter().enumerate() {
        for decl in parse.tree().decls() {
            match decl.kind() {
                VALUE_DECL | CLASS_DECL | ENUM_DECL => {}
                FUN_DECL => {
                    if reject_annotations(&mut cx, file, &decl) {
                        continue;
                    }
                    if let Some(m) = modifiers(&decl).first() {
                        cx.not_yet(file, m.text_range(), &format!("`{}` on a function", m.text()));
                        continue;
                    }
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    if let Some(id) = fun_signature(&mut cx, file, &decl, name.clone(), FuncKind::Free, None) {
                        cx.items.insert(name.clone(), Item::Func(id));
                        if name == "main" {
                            check_main(&mut cx, id);
                            cx.hir.entry = Some(id);
                        }
                    }
                }
                CONST_DECL => {
                    let Some((name, range)) = name_of(&decl) else { continue };
                    if !declare(&mut cx, file, &name, range) {
                        continue;
                    }
                    let (ret, state) = match written_type(&decl) {
                        Some(t) => (cx.resolve_type(file, &t, None), RetState::Known),
                        None => (Ty::Error, RetState::Infer),
                    };
                    let def = FuncDef {
                        name: name.clone(),
                        kind: FuncKind::Free,
                        params: Vec::new(),
                        ret,
                        body: None,
                        span: Span { file, range },
                        generics: Vec::new(),
                    };
                    let id = cx.add_func(def, Source::Const { file, node: decl.clone() }, state);
                    cx.items.insert(name, Item::Const(id));
                }
                kind => cx.not_yet(file, decl.text_range(), describe(kind)),
            }
        }
    }

    for adt in &adts {
        adt_members(&mut cx, adt);
    }
    check_value_cycles(&mut cx, &adts);
    cx
}

/// `enum Result<T, E> { Ok(value: T)  Err(error: E) }` (chapter 9.3), with
/// `Ok` and `Err` usable by name everywhere.
fn builtin_result(cx: &mut Cx) {
    let id = AdtId(cx.hir.adts.len() as u32);
    let mut generics = Vec::new();
    for name in ["T", "E"] {
        generics.push(ParamId(cx.hir.params.len() as u32));
        cx.hir.params.push(GenericParam { name: name.into() });
    }
    let variant = |name: &str, field: &str, p: ParamId| VariantDef {
        name: name.into(),
        fields: vec![FieldDef { name: field.into(), ty: Ty::Param(p), mutable: true }],
        named: true,
    };
    cx.hir.adts.push(AdtDef {
        name: "Result".into(),
        kind: AdtKind::Enum,
        fields: Vec::new(),
        variants: vec![variant("Ok", "value", generics[0]), variant("Err", "error", generics[1])],
        ctor: FuncId(u32::MAX),
        generics,
    });
    cx.hir.result = Some(id);
    cx.members.push(HashMap::from([("Ok".to_string(), Member::Variant(0)), ("Err".to_string(), Member::Variant(1))]));
    cx.items.insert("Result".into(), Item::Adt(id));
    cx.items.insert("Ok".into(), Item::Variant(id, 0));
    cx.items.insert("Err".into(), Item::Variant(id, 1));
}

/// The type parameters a declaration introduces: `<T, U>`.
fn type_params(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> Vec<ParamId> {
    let Some(list) = child(decl, TYPE_PARAMS) else { return Vec::new() };
    let mut out: Vec<ParamId> = Vec::new();
    for tp in list.children().filter(|n| n.kind() == TYPE_PARAM) {
        let Some((name, range)) = name_of(&tp) else { continue };
        if let Some(b) = tp.children().find(|n| n.kind() != NAME) {
            cx.not_yet(file, b.text_range(), "a bound or default on a type parameter");
        }
        if tp.first_token().is_some_and(|t| t.kind() == IN_KW || t.text() == "out") {
            cx.not_yet(file, tp.text_range(), "variance on a type parameter");
        }
        if out.iter().any(|p| cx.hir.params[p.0 as usize].name == name) {
            cx.error(file, range, format!("there are two type parameters named `{name}`"), None);
            continue;
        }
        if Ty::primitive(&name).is_some() || cx.items.contains_key(&name) {
            cx.error(file, range, format!("`{name}` already names a type; give the type parameter another name"), None);
        }
        let id = ParamId(cx.hir.params.len() as u32);
        cx.hir.params.push(GenericParam { name });
        out.push(id);
    }
    out
}

/// Record a top-level name, or report that it is taken.
fn declare(cx: &mut Cx, file: usize, name: &str, range: TextRange) -> bool {
    if cx.items.contains_key(name) {
        cx.error(file, range, format!("`{name}` is declared twice in this package"), None);
        return false;
    }
    if Ty::primitive(name).is_some() || matches!(name, "f32" | "f64" | "print" | "require" | "fail") {
        cx.error(file, range, format!("`{name}` is a built-in name and cannot be declared again"), None);
        return false;
    }
    true
}

fn reject_annotations(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> bool {
    if let Some(a) = child(decl, ANNOTATION) {
        cx.not_yet(file, a.text_range(), "an annotation");
        return true;
    }
    false
}

fn check_main(cx: &mut Cx, id: FuncId) {
    let f = &cx.hir.funcs[id.0 as usize];
    let span = f.span;
    if !f.params.is_empty() {
        cx.not_yet(span.file, span.range, "`main` with parameters");
    } else if !f.generics.is_empty() {
        cx.error(span.file, span.range, "`main` cannot be generic", None);
    } else if cx.ret_state[id.0 as usize] == RetState::Known && f.ret != Ty::Unit {
        cx.not_yet(span.file, span.range, "`main` returning a value");
    }
}

/// The signature of a `fun` declaration. Its body is checked later.
fn fun_signature(
    cx: &mut Cx,
    file: usize,
    decl: &SyntaxNode,
    name: String,
    kind: FuncKind,
    self_adt: Option<AdtId>,
) -> Option<FuncId> {
    let fun = FunDecl::cast(decl.clone())?;
    let (_, range) = name_of(decl)?;
    if fun.has_receiver() {
        cx.not_yet(file, decl.text_range(), "an extension function");
        return None;
    }
    let own = type_params(cx, file, decl);
    let outer = cx.scope.len();
    cx.scope.extend(&own);
    let generics = cx.scope.clone();
    let mut params = Vec::new();
    let param_nodes: Vec<SyntaxNode> =
        fun.param_list().map(|l| l.params().map(|p| p.syntax().clone()).collect()).unwrap_or_default();
    for p in param_nodes {
        let Some((pname, prange)) = name_of(&p) else { continue };
        if token(&p, INOUT_KW).is_some() || token(&p, LAZY_KW).is_some() || token(&p, DOT3).is_some() {
            cx.not_yet(file, p.text_range(), "an `inout`, `lazy` or variable-arguments parameter");
        }
        if params.iter().any(|q: &Param| q.name == pname) {
            cx.error(file, prange, format!("there are two parameters named `{pname}`"), None);
        }
        let ty = match written_type(&p) {
            Some(t) => cx.resolve_type(file, &t, self_adt),
            None => {
                cx.error(file, prange, format!("the parameter `{pname}` needs a type: `{pname}: Type`"), None);
                Ty::Error
            }
        };
        let default = initializer(&p).map(|expr| add_default(cx, file, &name, &pname, ty, expr));
        params.push(Param { name: pname, ty, default });
    }
    let body = fun.body();
    let expression_body = body.as_ref().is_some_and(|b| b.expr().is_some());
    let (ret, state) = match fun.ret_type().and_then(|r| r.syntax().children().find(|n| is_type_node(n.kind()))) {
        Some(t) => (cx.resolve_type(file, &t, self_adt), RetState::Known),
        None if expression_body => (Ty::Error, RetState::Infer),
        None => (Ty::Unit, RetState::Known),
    };
    if body.is_none() {
        cx.error(file, range, format!("the function `{name}` has no body"), None);
    }
    cx.scope.truncate(outer);
    let def = FuncDef { name, kind, params, ret, body: None, span: Span { file, range }, generics };
    Some(cx.add_func(def, Source::Fun { file, node: decl.clone() }, state))
}

/// A default value becomes a function without parameters, called for each
/// call that leaves the parameter out.
fn add_default(cx: &mut Cx, file: usize, owner: &str, param: &str, ty: Ty, expr: SyntaxNode) -> FuncId {
    let def = FuncDef {
        name: format!("{owner}.{param}$default"),
        kind: FuncKind::Free,
        params: Vec::new(),
        ret: ty,
        body: None,
        span: Span { file, range: expr.text_range() },
        generics: cx.scope.clone(),
    };
    cx.add_func(def, Source::Default { file, expr }, RetState::Known)
}

fn adt_members(cx: &mut Cx, adt: &AdtSyntax) {
    let AdtSyntax { id, file, ref node } = *adt;
    let kind = cx.hir.adts[id.0 as usize].kind;
    let adt_name = cx.hir.adts[id.0 as usize].name.clone();

    reject_annotations(cx, file, node);
    for m in modifiers(node) {
        cx.not_yet(file, m.text_range(), &format!("a `{}` class", m.text()));
    }
    let parents_label = if kind == AdtKind::Enum { "a backing type or a trait" } else { "a parent type or trait" };
    cx.scope = cx.hir.adts[id.0 as usize].generics.clone();
    for (k, label) in [(PARENTS, parents_label), (WHERE_CLAUSE, "a `where` clause")] {
        if let Some(n) = child(node, k) {
            cx.not_yet(file, n.text_range(), label);
        }
    }

    let mut fields = Vec::new();
    let mut params = Vec::new();
    let mut names: HashMap<String, Member> = HashMap::new();
    if let Some(header) = child(node, HEADER) {
        for f in header.children().filter(|n| n.kind() == FIELD) {
            reject_annotations(cx, file, &f);
            let Some((fname, frange)) = name_of(&f) else { continue };
            let var = token(&f, VAR_KW);
            if let Some(v) = var.as_ref().filter(|_| kind == AdtKind::Value) {
                cx.error(
                    file,
                    v.text_range(),
                    "the fields of a value are not declared `var`",
                    Some("they are mutable exactly when the binding holding the value is `var`".into()),
                );
            }
            let ty = match written_type(&f) {
                Some(t) => cx.resolve_type(file, &t, Some(id)),
                None => {
                    cx.error(file, frange, format!("the field `{fname}` needs a type: `{fname}: Type`"), None);
                    Ty::Error
                }
            };
            if names.contains_key(&fname) {
                cx.error(file, frange, format!("`{fname}` is declared twice in `{adt_name}`"), None);
                continue;
            }
            let default = initializer(&f).map(|expr| add_default(cx, file, &adt_name, &fname, ty, expr));
            names.insert(fname.clone(), Member::Field(fields.len()));
            fields.push(FieldDef { name: fname.clone(), ty, mutable: kind == AdtKind::Value || var.is_some() });
            params.push(Param { name: fname, ty, default });
        }
    } else if kind == AdtKind::Value {
        // The parser reported it.
    }

    let mut variants = Vec::new();
    let mut methods = Vec::new();
    if let Some(body) = child(node, BODY) {
        for m in body.children() {
            match m.kind() {
                VARIANT_LIST => {
                    for v in m.children().filter(|n| n.kind() == VARIANT) {
                        if reject_annotations(cx, file, &v) {
                            continue;
                        }
                        let Some((vname, vrange)) = name_of(&v) else { continue };
                        if let Some(e) = initializer(&v) {
                            cx.not_yet(file, e.text_range(), "a backing value of a variant");
                        }
                        if is_taken(cx, file, &names, &vname, vrange, &adt_name) {
                            continue;
                        }
                        let mut vfields: Vec<FieldDef> = Vec::new();
                        let mut named = false;
                        for (i, f) in v.children().filter(|n| n.kind() == VARIANT_FIELD).enumerate() {
                            let fname = match name_of(&f) {
                                Some((n, r)) => {
                                    named = true;
                                    if vfields.iter().any(|x| x.name == n) {
                                        cx.error(file, r, format!("`{n}` is declared twice in `{vname}`"), None);
                                    }
                                    n
                                }
                                None => i.to_string(),
                            };
                            let ty = match f.children().find(|n| is_type_node(n.kind())) {
                                Some(t) => cx.resolve_type(file, &t, Some(id)),
                                None => Ty::Error,
                            };
                            vfields.push(FieldDef { name: fname, ty, mutable: true });
                        }
                        names.insert(vname.clone(), Member::Variant(variants.len()));
                        variants.push(VariantDef { name: vname, fields: vfields, named });
                    }
                }
                FUN_DECL => {
                    if reject_annotations(cx, file, &m) {
                        continue;
                    }
                    let Some((mname, mrange)) = name_of(&m) else { continue };
                    let mut is_static = false;
                    let mut mutates = false;
                    let mut ok = true;
                    for t in modifiers(&m) {
                        match t.kind() {
                            STATIC_KW => is_static = true,
                            MUT_KW if kind.is_value() => mutates = true,
                            MUT_KW => {
                                cx.error(
                                    file,
                                    t.text_range(),
                                    "only methods of a value are declared `mut fun`",
                                    Some("methods of a class may change its `var` fields freely".into()),
                                );
                            }
                            _ => {
                                cx.not_yet(file, t.text_range(), &format!("`{}` on a method", t.text()));
                                ok = false;
                            }
                        }
                    }
                    if !ok || is_taken(cx, file, &names, &mname, mrange, &adt_name) {
                        continue;
                    }
                    let fkind =
                        if is_static { FuncKind::Static { adt: id } } else { FuncKind::Method { adt: id, mutates } };
                    if is_static && mutates {
                        cx.error(file, mrange, "a static function has no `self` to change; remove `mut`", None);
                    }
                    let full = format!("{adt_name}.{mname}");
                    if let Some(fid) = fun_signature(cx, file, &m, full, fkind, Some(id)) {
                        names.insert(mname, if is_static { Member::Static(fid) } else { Member::Method(fid) });
                        methods.push(fid);
                    }
                }
                PROPERTY => {
                    let Some((pname, prange)) = name_of(&m) else { continue };
                    if child(&m, RECEIVER).is_some() {
                        cx.not_yet(file, m.text_range(), "an extension property");
                        continue;
                    }
                    if is_taken(cx, file, &names, &pname, prange, &adt_name) {
                        continue;
                    }
                    let body = child(&m, FUN_BODY);
                    let expression_body = body.as_ref().is_some_and(|b| token(b, EQ).is_some());
                    let (ret, state) = match written_type(&m) {
                        Some(t) => (cx.resolve_type(file, &t, Some(id)), RetState::Known),
                        None if expression_body => (Ty::Error, RetState::Infer),
                        None => {
                            cx.error(
                                file,
                                prange,
                                format!("the property `{pname}` needs a type: `get {pname}: Type {{ ... }}`"),
                                None,
                            );
                            (Ty::Error, RetState::Known)
                        }
                    };
                    if body.is_none() {
                        cx.error(file, prange, format!("the property `{pname}` has no body"), None);
                    }
                    let def = FuncDef {
                        name: format!("{adt_name}.{pname}"),
                        kind: FuncKind::Method { adt: id, mutates: false },
                        params: Vec::new(),
                        ret,
                        body: None,
                        span: Span { file, range: prange },
                        generics: cx.scope.clone(),
                    };
                    let fid = cx.add_func(def, Source::Fun { file, node: m.clone() }, state);
                    names.insert(pname, Member::Getter(fid));
                }
                BODY_FIELD if kind == AdtKind::Enum => {
                    cx.error(
                        file,
                        m.text_range(),
                        "an enum keeps its data in its variants",
                        Some("give the variants fields: `Circle(radius: f64)`".into()),
                    );
                }
                BODY_FIELD if kind == AdtKind::Value => {
                    cx.error(
                        file,
                        m.text_range(),
                        "a value declares all its fields in its header",
                        Some("so its layout, `copy` and equality are visible in one place".into()),
                    );
                }
                BODY_FIELD => {
                    let Some((fname, frange)) = name_of(&m) else { continue };
                    if let Some(t) = modifiers(&m).first() {
                        cx.not_yet(file, t.text_range(), &format!("a `{}` field", t.text()));
                        continue;
                    }
                    if is_taken(cx, file, &names, &fname, frange, &adt_name) {
                        continue;
                    }
                    if initializer(&m).is_none() {
                        cx.error(file, frange, format!("the field `{fname}` needs an initial value"), None);
                    }
                    let ty = match written_type(&m) {
                        Some(t) => cx.resolve_type(file, &t, Some(id)),
                        // Found when the constructor is checked.
                        None => Ty::Error,
                    };
                    names.insert(fname.clone(), Member::Field(fields.len()));
                    fields.push(FieldDef { name: fname, ty, mutable: token(&m, VAR_KW).is_some() });
                }
                INIT_BLOCK => {}
                ERROR => {}
                k => cx.not_yet(file, m.text_range(), describe(k)),
            }
        }
    }

    if kind == AdtKind::Enum {
        if variants.is_empty() {
            let (_, range) = name_of(node).unwrap();
            cx.not_yet(file, range, "an enum without variants");
        }
        cx.hir.adts[id.0 as usize].variants = variants;
        cx.members[id.0 as usize] = names;
        cx.scope.clear();
        return;
    }
    let (_, range) = name_of(node).unwrap();
    let ret = cx.hir.self_ty(id);
    let ctor = FuncDef {
        name: adt_name.clone(),
        kind: FuncKind::Ctor { adt: id },
        params,
        ret,
        body: None,
        span: Span { file, range },
        generics: cx.scope.clone(),
    };
    let ctor = cx.add_func(ctor, Source::Ctor { file, node: node.clone() }, RetState::Known);
    let def = &mut cx.hir.adts[id.0 as usize];
    def.fields = fields;
    def.ctor = ctor;
    cx.members[id.0 as usize] = names;
    cx.scope.clear();
}

fn is_taken(
    cx: &mut Cx,
    file: usize,
    names: &HashMap<String, Member>,
    name: &str,
    range: TextRange,
    adt: &str,
) -> bool {
    if names.contains_key(name) {
        cx.error(file, range, format!("`{name}` is declared twice in `{adt}`"), None);
        return true;
    }
    false
}

/// A value is stored inline, so it cannot contain itself.
fn check_value_cycles(cx: &mut Cx, adts: &[AdtSyntax]) {
    fn visit(cx: &Cx, id: AdtId, target: AdtId, seen: &mut Vec<AdtId>) -> bool {
        let def = &cx.hir.adts[id.0 as usize];
        for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields)) {
            if let Ty::Adt(inner) = f.ty {
                if !cx.hir.adts[inner.0 as usize].kind.is_value() {
                    continue;
                }
                if inner == target {
                    return true;
                }
                if !seen.contains(&inner) {
                    seen.push(inner);
                    if visit(cx, inner, target, seen) {
                        return true;
                    }
                }
            }
        }
        false
    }
    for adt in adts {
        let kind = cx.hir.adts[adt.id.0 as usize].kind;
        if !kind.is_value() {
            continue;
        }
        if visit(cx, adt.id, adt.id, &mut Vec::new()) {
            let name = cx.hir.adts[adt.id.0 as usize].name.clone();
            let (_, range) = name_of(&adt.node).unwrap();
            if kind == AdtKind::Enum {
                cx.not_yet(adt.file, range, "a recursive enum");
            } else {
                cx.error(
                    adt.file,
                    range,
                    format!("the value `{name}` contains itself, so it would have no size"),
                    Some("a value is stored inline; hold the inner one in a class, a `Box` or a collection".into()),
                );
            }
            // Break the cycle so later passes terminate.
            let def = &mut cx.hir.adts[adt.id.0 as usize];
            for f in def.fields.iter_mut().chain(def.variants.iter_mut().flat_map(|v| v.fields.iter_mut())) {
                if matches!(f.ty, Ty::Adt(_)) {
                    f.ty = Ty::Error;
                }
            }
        }
    }
}
