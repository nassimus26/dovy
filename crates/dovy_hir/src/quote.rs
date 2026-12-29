// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Code an annotation generates beside its target (chapter 13.9):
//! `target.addMethod(quote { ... })` and `target.addStaticMethod(quote
//! { ... })` in an `apply(target: TypeDecl)`.
//!
//! A quote is a template of code. Its splices are filled in from the
//! declaration the annotation is written on, read from its syntax, before
//! any body is checked, so the members it makes are seen by every body of
//! the program like members written by hand:
//!
//! - `$name` and `${expr}` put in the value of a name or an expression:
//!   a declaration's name or type as written, a string as a literal, code
//!   as it is;
//! - `$(list)` puts in each element of a list, separated by commas inside
//!   brackets and by line breaks elsewhere;
//! - inside a string literal of the quote, `$name` and `${expr}` put in
//!   the text itself, so `"${f.name} is required"` names the field.
//!
//! The expressions are those of the declaration objects: `target.name`,
//! `target.asType`, `target.fields`, `target.constructor.params`,
//! `target.methods`, each field's or parameter's `name`, `type`,
//! `hasDefault`, `default`, `isVar` and `annotation<A>()`, a type's
//! `isNullable`, `isResult`, `inner` and `typeArgs`, lists' `map`,
//! `filter`, `count` and `isEmpty`, `if` with both branches, `let` names
//! before the call, and the annotation's parameters, which hold the use's
//! arguments.
//!
//! `finish(uses)` runs the same way, once per program: its statements are
//! `let`, `for`, `if`, `use.target.error(...)`, `use.target.warning(...)`
//! and `emitResource(path, text)`. So does an `apply(target: TraitDecl)`,
//! which also has `target.implement { method -> ... }`.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, SyntaxToken, TextRange};

use std::rc::Rc;

use crate::collect::{Cx, Source, child, initializer, name_of};
use crate::{AdtId, AnnotationUse};

/// A type the annotation is written on, as written.
#[derive(Debug)]
pub(crate) struct TypeText {
    pub name: String,
    pub generics: Vec<String>,
    pub node: SyntaxNode,
}

impl TypeText {
    /// The type `node` declares, called `name`.
    pub(crate) fn new(name: String, node: &SyntaxNode) -> Rc<TypeText> {
        let generics = child(node, TYPE_PARAMS)
            .map(|l| {
                l.children().filter(|p| p.kind() == TYPE_PARAM).filter_map(|p| name_of(&p)).map(|(n, _)| n).collect()
            })
            .unwrap_or_default();
        Rc::new(TypeText { name, generics, node: node.clone() })
    }

    /// The type with its own parameters: `Box<T>`.
    pub(crate) fn whole(&self) -> String {
        if self.generics.is_empty() {
            self.name.clone()
        } else {
            format!("{}<{}>", self.name, self.generics.join(", "))
        }
    }
}

/// A value while a template is filled in.
#[derive(Debug, Clone)]
pub(crate) enum Val {
    /// Code: a quote, an argument that is not a literal. With it, where
    /// each of its bytes is written in the annotation's file: a quote's
    /// own text, or the splice that put the byte in. Empty for code that
    /// comes from elsewhere.
    Code(String, Vec<u32>),
    /// Text put in as it is: a name, a type as written.
    Raw(String),
    /// A string: put in code as a literal.
    Str(String),
    Bool(bool),
    Int(i64),
    /// `null`: an annotation that is not written there.
    Null,
    List(Vec<Val>),
    Type(Rc<TypeText>),
    /// `target.constructor`: its `params`, or the list itself.
    Ctor(Rc<TypeText>),
    Member(MemberDecl),
    /// One use of the annotation, in `finish`; its `args`; its `target`.
    Use(Rc<UseText>),
    Args(Rc<UseText>),
    Target(Rc<UseText>),
}

/// A use of an annotation, as `finish` sees it.
#[derive(Debug)]
pub(crate) struct UseText {
    /// Its place among the uses given to `finish`.
    index: usize,
    args: Vec<(String, Val)>,
    /// The declaration it is written on.
    name: String,
    qualified: String,
    on: Option<Rc<TypeText>>,
}

/// A field, a parameter or a method of the target, as written.
#[derive(Debug, Clone)]
pub(crate) struct MemberDecl {
    name: String,
    ty: String,
    default: Option<String>,
    is_var: bool,
    node: SyntaxNode,
}

/// An annotation of the program, as `annotation<A>()` reads its uses: its
/// parameters with their defaults.
#[derive(Debug)]
pub(crate) struct AnnText {
    pub name: String,
    pub params: Vec<(String, Option<Val>)>,
}

/// What an `apply` on a trait does when its statements run.
#[derive(Debug, Default)]
pub(crate) struct TraitActs {
    /// The name of `apply`'s parameter.
    pub target: String,
    /// The class of each `target.implement { }`, and the code of each
    /// `target.addDeclaration(...)`.
    pub made: Vec<MadeCode>,
    /// What `error` and `warning` say, `true` for a warning, and where in
    /// the file of the trait.
    pub said: Vec<(TextRange, bool, String)>,
}

pub(crate) struct Filler {
    pub vars: Vec<(String, Val)>,
    /// Why the template could not be filled in, reported once.
    pub failed: Option<(TextRange, String)>,
    /// What takes a position of the tree being read to the annotation's
    /// file: zero in the file's own tree, see `splice`.
    pub shift: u32,
    /// What `finish` reports: the use, whether it is a warning, and the
    /// message.
    pub reports: Vec<(usize, bool, String)>,
    /// Each `emitResource(path, text)`, and where the call is.
    pub resources: Vec<(String, String, TextRange)>,
    /// The annotations `annotation<A>()` may name.
    pub annotations: Rc<Vec<AnnText>>,
    /// While the `apply` of an annotation on traits runs.
    pub acts: Option<TraitActs>,
}

impl Filler {
    pub(crate) fn new(vars: Vec<(String, Val)>) -> Filler {
        Filler {
            vars,
            failed: None,
            shift: 0,
            reports: Vec::new(),
            resources: Vec::new(),
            annotations: Rc::default(),
            acts: None,
        }
    }
}

/// The annotations of the program, when `block` asks for one.
fn annotation_texts(cx: &Cx, block: &SyntaxNode) -> Rc<Vec<AnnText>> {
    if !block.text().to_string().contains("annotation<") {
        return Rc::default();
    }
    let text = |d: &crate::AnnotationDef| AnnText {
        name: d.name.clone(),
        params: d.params.iter().map(|p| (p.name.clone(), p.default.map(|f| argument(cx, f)))).collect(),
    };
    Rc::new(cx.hir.annotation_defs.iter().map(text).collect())
}

/// Each `target.addMethod(quote { ... })` and `target.addStaticMethod(...)`
/// of the `apply` at `block`, for the use `u` on `adt`.
pub(crate) fn generate(
    cx: &mut Cx,
    file: usize,
    block: &SyntaxNode,
    target: &str,
    params: &[(String, String)],
    adt: AdtId,
    u: &AnnotationUse,
) {
    let Some((own, node)) = cx.adt_nodes.get(&adt).cloned() else { return };
    // The prelude's build a value or a class.
    if file == cx.hir.prelude_file && node.kind() == ENUM_DECL {
        return;
    }
    let on = TypeText::new(cx.hir.adts[adt.0 as usize].name.clone(), &node);
    let mut vars: Vec<(String, Val)> = vec![(target.to_string(), Val::Type(on))];
    for ((p, _), arg) in params.iter().zip(&u.args) {
        vars.push((p.clone(), argument(cx, *arg)));
    }
    let mut f = Filler::new(vars);
    f.annotations = annotation_texts(cx, block);
    let made = f.run(block, target, &["addMethod", "addStaticMethod"]);
    for m in made {
        add(cx, &mut f, (file, own), adt, u, &m);
    }
    resources(cx, file, &mut f);
    if let Some((range, message)) = f.failed.take() {
        let ann = cx.hir.annotation_defs[u.ann.0 as usize].name.clone();
        cx.error(file, range, message, Some(format!("in `@{ann}`, for the declaration it is written on")));
    }
}

/// Run `finish` of each annotation that declares one and is used, with
/// every use of it in the program (13.9).
pub(crate) fn finish(cx: &mut Cx) {
    for x in cx.finishes.clone() {
        let uses: Vec<AnnotationUse> = cx.hir.annotations.iter().filter(|u| u.ann == x.ann).cloned().collect();
        if uses.is_empty() {
            continue;
        }
        let params: Vec<String> =
            cx.hir.annotation_defs[x.ann.0 as usize].params.iter().map(|p| p.name.clone()).collect();
        let shown: Vec<Val> = uses
            .iter()
            .enumerate()
            .map(|(index, u)| {
                let (written, on) = written_on(cx, u.owner);
                let pkg = cx.pkgs.names[cx.pkgs.pkg_of(u.span.file)].clone();
                let qualified = if pkg.is_empty() { written.clone() } else { format!("{pkg}.{written}") };
                let args = params.iter().cloned().zip(u.args.iter().map(|a| argument(cx, *a))).collect();
                let name = written.rsplit('.').next().unwrap_or_default().to_string();
                Val::Use(Rc::new(UseText { index, args, name, qualified, on }))
            })
            .collect();
        let mut f = Filler::new(vec![(x.uses.clone(), Val::List(shown))]);
        f.annotations = annotation_texts(cx, &x.block);
        f.statements(&x.block);
        let ann = cx.hir.annotation_defs[x.ann.0 as usize].name.clone();
        for (i, warning, message) in std::mem::take(&mut f.reports) {
            let (span, help) =
                (uses[i].span, Some(format!("found by `finish` of `@{ann}`, which sees every use of it")));
            if warning {
                cx.hir.warnings.push(crate::Diagnostic { file: span.file, range: span.range, message, help });
            } else {
                cx.error(span.file, span.range, message, help);
            }
        }
        resources(cx, x.file, &mut f);
        if let Some((range, message)) = f.failed.take() {
            cx.error(x.file, range, message, Some(format!("in `finish` of `@{ann}`")));
        }
    }
}

/// The declaration `owner` as written, `Type.member` for a member, and the
/// type it is, if it is one.
fn written_on(cx: &Cx, owner: crate::Annotated) -> (String, Option<Rc<TypeText>>) {
    use crate::Annotated::*;
    let adt = |a: AdtId| cx.hir.adts[a.0 as usize].name.clone();
    let func = |f: crate::FuncId| cx.hir.funcs[f.0 as usize].name.clone();
    match owner {
        Func(f) => (func(f), None),
        Adt(a) => (adt(a), cx.adt_nodes.get(&a).map(|(_, node)| TypeText::new(adt(a), node))),
        Trait(t) => (cx.hir.trait_def(t).name.clone(), None),
        Field(a, i) | Place(a, i, _) => match cx.hir.adts[a.0 as usize].fields.get(i) {
            Some(f) => (format!("{}.{}", adt(a), f.name), None),
            // A type argument of the type itself.
            None => (adt(a), None),
        },
        Variant(a, i) => (format!("{}.{}", adt(a), cx.hir.adts[a.0 as usize].variants[i].name), None),
        Param(f, i) => {
            let name = cx.hir.funcs[f.0 as usize].params.get(i).map(|p| p.name.clone()).unwrap_or_default();
            (format!("{}.{name}", func(f)), None)
        }
        Extend(..) => ("extend".into(), None),
    }
}

/// Keep the files `f` emitted from the annotation of `file`, under its
/// package's name: a path inside the output folder, written once.
fn resources(cx: &mut Cx, file: usize, f: &mut Filler) {
    let package = cx.pkgs.names[cx.pkgs.pkg_of(file)].clone();
    for (path, text, at) in std::mem::take(&mut f.resources) {
        let inside =
            !path.contains(['\\', ':', '\0', '\n']) && path.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
        if !inside {
            cx.error(
                file,
                at,
                format!("`emitResource` writes inside the build's output, and `{path}` is not a path there"),
                Some("give a relative path without `..`, such as `routes/index.txt`".into()),
            );
            continue;
        }
        match cx.hir.resources.iter().find(|r| r.package == package && r.path == path) {
            Some(r) if r.text != text => cx.error(
                file,
                at,
                format!("`{path}` is emitted twice with different texts"),
                Some("give each its own path, or emit it once from `finish`".into()),
            ),
            Some(_) => {}
            None => cx.hir.resources.push(crate::Resource { package: package.clone(), path, text }),
        }
    }
}

/// Code an annotation gives to `target.method(quote { ... })`: where the
/// call is, and where each byte of the code is written.
#[derive(Debug)]
pub(crate) struct MadeCode {
    pub method: String,
    pub text: String,
    pub origin: Vec<u32>,
    pub at: TextRange,
}

/// An annotation's argument: a literal as its value, other code as code.
fn argument(cx: &Cx, f: crate::FuncId) -> Val {
    let expr = match &cx.sources[f.0 as usize] {
        Source::Default { expr, .. } => expr.clone(),
        Source::Const { node, .. } | Source::Fun { node, .. } => match initializer(node) {
            Some(e) => e,
            None => return Val::Code(node.text().to_string(), Vec::new()),
        },
        _ => return Val::Code(String::new(), Vec::new()),
    };
    literal(&expr).unwrap_or_else(|| Val::Code(expr.text().to_string(), Vec::new()))
}

/// A literal written in code: a string without interpolation, a number, a
/// boolean.
pub(crate) fn literal(e: &SyntaxNode) -> Option<Val> {
    match e.kind() {
        STRING_LIT => {
            let tokens: Vec<SyntaxToken> =
                e.descendants_with_tokens().filter_map(|t| t.into_token()).filter(|t| !t.kind().is_trivia()).collect();
            if tokens.iter().any(|t| matches!(t.kind(), INTERP_OPEN | STR_DOLLAR)) {
                return None;
            }
            let text: String = tokens.iter().filter(|t| t.kind() == STR_TEXT).map(|t| t.text()).collect();
            Some(Val::Str(unescape(&text)))
        }
        LITERAL => {
            let t = e.text().to_string();
            match t.as_str() {
                "true" => Some(Val::Bool(true)),
                "false" => Some(Val::Bool(false)),
                "null" => Some(Val::Null),
                _ => t.replace('_', "").parse().ok().map(Val::Int),
            }
        }
        _ => None,
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// A string as a Dovy literal.
fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The expression written in `text`, parsed.
fn parse_expr(text: &str) -> Option<SyntaxNode> {
    let parse = dovy_syntax::parse(&format!("{SPLICE_PREFIX}{text}\n"));
    if !parse.errors().is_empty() {
        return None;
    }
    let decl = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let body = child(&decl, FUN_BODY)?;
    body.children().last()
}

impl Filler {
    /// Run the statements of the block of an `apply`: its `let`s, and what
    /// each call of `target.name(quote { ... })`, one of `names`, is given.
    /// Stops at the first that fails.
    pub(crate) fn run(&mut self, block: &SyntaxNode, target: &str, names: &[&str]) -> Vec<MadeCode> {
        let mut out = Vec::new();
        for s in block.children() {
            if self.failed.is_some() {
                break;
            }
            match s.kind() {
                LOCAL_DECL => {
                    let name = s.children().find(|n| n.kind() == BIND_PAT).and_then(|p| name_of(&p)).map(|(n, _)| n);
                    let value = initializer(&s).and_then(|e| self.eval(&e));
                    if let (Some(name), Some(v)) = (name, value) {
                        self.vars.push((name, v));
                    }
                }
                EXPR_STMT | CALL_EXPR => {
                    let call = if s.kind() == CALL_EXPR { Some(s.clone()) } else { child(&s, CALL_EXPR) };
                    let Some(call) = call else { continue };
                    if self.emits(&call) {
                        continue;
                    }
                    let Some(callee) = call.children().next().filter(|c| c.kind() == FIELD_EXPR) else { continue };
                    let method = child(&callee, NAME_REF).map(|n| n.text().to_string()).unwrap_or_default();
                    let on = callee.children().next().map(|b| b.text().to_string()).unwrap_or_default();
                    if on != target || !names.contains(&method.as_str()) {
                        continue;
                    }
                    let arg = child(&call, ARG_LIST).and_then(|l| l.children().find(|a| a.kind() == ARG));
                    match arg.and_then(|a| a.children().next()).and_then(|e| self.eval(&e)) {
                        Some(Val::Code(text, origin)) => {
                            out.push(MadeCode { method, text, origin, at: call.text_range() })
                        }
                        Some(_) => self.fail(call.text_range(), format!("`{method}` takes code: `quote {{ ... }}`")),
                        None => {}
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The statements of `finish` or of an `apply` on a trait, or of a
    /// block in it.
    pub(crate) fn statements(&mut self, block: &SyntaxNode) {
        let outer = self.vars.len();
        for s in block.children() {
            if self.failed.is_some() {
                break;
            }
            self.statement(s);
        }
        self.vars.truncate(outer);
    }

    fn statement(&mut self, s: SyntaxNode) {
        let s = if s.kind() == EXPR_STMT { s.children().next().unwrap_or(s) } else { s };
        match s.kind() {
            LOCAL_DECL => {
                let name = s.children().find(|n| n.kind() == BIND_PAT).and_then(|p| name_of(&p)).map(|(n, _)| n);
                let value = initializer(&s).and_then(|e| self.eval(&e));
                if let (Some(name), Some(v)) = (name, value) {
                    self.vars.push((name, v));
                }
            }
            FOR_STMT => self.for_each(&s),
            IF_EXPR => self.if_else(&s),
            CALL_EXPR if self.emits(&s) => {}
            CALL_EXPR if self.on_trait(&s) => {}
            CALL_EXPR if self.reported(&s) => {}
            _ => {
                let place = if self.acts.is_some() { "an `apply` on a trait" } else { "`finish`" };
                self.fail(s.text_range(), format!("this statement is not known in {place}"));
            }
        }
    }

    /// What the statements `list` of a block give: the last is its value.
    /// Nothing when that one only reports.
    fn value_of(&mut self, list: &[SyntaxNode]) -> Option<Val> {
        let outer = self.vars.len();
        let (last, before) = list.split_last()?;
        for s in before {
            self.statement(s.clone());
            if self.failed.is_some() {
                return None;
            }
        }
        let e = if last.kind() == EXPR_STMT { last.children().next()? } else { last.clone() };
        let v = if e.kind() == CALL_EXPR && self.reported(&e) { None } else { self.eval(&e) };
        self.vars.truncate(outer);
        v
    }

    /// `if c { a } else { b }` as a value.
    fn if_value(&mut self, e: &SyntaxNode) -> Option<Val> {
        let cond = e.children().next()?;
        let taken = match self.eval(&cond)? {
            Val::Bool(b) => b,
            _ => {
                self.fail(cond.text_range(), "`if` takes a condition".into());
                return None;
            }
        };
        let branch = if taken { child(e, BLOCK) } else { child(e, ELSE_BRANCH).and_then(|e| e.children().next()) };
        match branch {
            Some(b) if b.kind() == BLOCK => self.value_of(&b.children().collect::<Vec<_>>()),
            Some(b) => self.eval(&b),
            None => {
                self.fail(e.text_range(), "this `if` gives nothing here: write both its branches in braces".into());
                None
            }
        }
    }

    /// Whether `call` is `target.implement { }` or `addDeclaration` of an
    /// `apply` on a trait, which it then runs.
    fn on_trait(&mut self, call: &SyntaxNode) -> bool {
        let Some(target) = self.acts.as_ref().map(|a| a.target.clone()) else { return false };
        let Some(callee) = call.children().next().map(|c| c.text().to_string()) else { return false };
        if callee == format!("{target}.implement") {
            self.implement(call, &target);
        } else if callee == format!("{target}.addDeclaration") {
            match self.arguments(call).pop() {
                Some(Some(Val::Code(text, origin))) => {
                    let made = MadeCode { method: "addDeclaration".into(), text, origin, at: call.text_range() };
                    self.acts.get_or_insert_default().made.push(made);
                }
                Some(None) => {}
                _ => self.fail(call.text_range(), "`addDeclaration` takes code: `quote { ... }`".into()),
            }
        } else {
            return false;
        }
        true
    }

    /// `target.implement(fields = quote { ... }, component = true) { method
    /// -> ... }`: the class that implements the trait, with the code the
    /// block gives for each method that has no body.
    fn implement(&mut self, call: &SyntaxNode, target: &str) {
        let Some(on) = self.vars.iter().find_map(|(n, v)| match v {
            Val::Type(t) if n == target => Some(t.clone()),
            _ => None,
        }) else {
            return;
        };
        let (mut fields, mut component) = (String::new(), false);
        let given: Vec<SyntaxNode> =
            child(call, ARG_LIST).map(|l| l.children().filter(|a| a.kind() == ARG).collect()).unwrap_or_default();
        for a in given {
            let name = child(&a, NAME).map(|n| n.text().to_string()).unwrap_or_default();
            let Some(v) = a.children().last().and_then(|e| self.eval(&e)) else { return };
            match (name.as_str(), v) {
                ("fields", Val::Code(text, _)) => fields = text,
                ("component", Val::Bool(b)) => component = b,
                _ => {
                    let want = "`implement` takes `fields = quote { ... }`, `component = true` and a block";
                    return self.fail(a.text_range(), want.into());
                }
            }
        }
        let Some(lambda) = child(call, LAMBDA) else {
            let want = "`implement` takes a block that gives the code of each method: `{ method -> quote { ... } }`";
            return self.fail(call.text_range(), want.into());
        };
        let param = lambda_param(&lambda);
        let body: Vec<SyntaxNode> = lambda.children().filter(|c| c.kind() != LAMBDA_PARAMS).collect();
        let mut members = Vec::new();
        for m in child(&on.node, BODY).map(|b| b.children().collect::<Vec<_>>()).unwrap_or_default() {
            let has_body = child(&m, FUN_BODY).is_some() || child(&m, BLOCK).is_some();
            if m.kind() == PROPERTY && !has_body && initializer(&m).is_none() {
                if let Some((name, at)) = name_of(&m) {
                    let text =
                        format!("`implement` gives a body to methods, and `{name}` is a property: make it a method");
                    self.acts.get_or_insert_default().said.push((at, false, text));
                    let ty = crate::collect::written_type(&m).map(|t| t.text().to_string()).unwrap_or_default();
                    members.push(format!("    pub get {name}: {} = fail(\"not made\")\n", ty.trim()));
                }
                continue;
            }
            if m.kind() != FUN_DECL || has_body {
                continue;
            }
            let Some(method) = method_of(&m) else { continue };
            let said = self.acts.as_ref().map_or(0, |a| a.said.len());
            self.vars.push((param.clone(), Val::Member(method.clone())));
            let v = self.value_of(&body);
            self.vars.pop();
            let code = match v {
                _ if self.failed.is_some() => return,
                Some(Val::Code(text, _)) => text,
                // What it said is why; the class is made all the same.
                None if self.acts.as_ref().is_some_and(|a| a.said.len() > said) => "fail(\"not made\")".to_string(),
                _ => {
                    let want = format!("the block gives no code for `{}`: end it with `quote {{ ... }}`", method.name);
                    return self.fail(lambda.text_range(), want);
                }
            };
            let code: Vec<String> =
                code.lines().map(|l| if l.is_empty() { String::new() } else { format!("        {l}") }).collect();
            members.push(format!("    pub {} {{\n{}\n    }}\n", signature_of(&m), code.join("\n")));
        }
        let mut text = String::new();
        if component {
            text.push_str("@Component\n");
        }
        let fields = if fields.contains('\n') {
            let lines: Vec<String> = fields.lines().map(|l| format!("    {l}")).collect();
            format!("\n{}\n", lines.join("\n"))
        } else {
            fields
        };
        text.push_str(&format!(
            "{}class {}Impl{}({fields}) : {} {{\n{}}}",
            visibility_of(&on.node),
            on.name,
            type_params(&on.node),
            on.whole(),
            members.join("\n")
        ));
        let made = MadeCode { method: "implement".into(), text, origin: Vec::new(), at: call.text_range() };
        self.acts.get_or_insert_default().made.push(made);
    }

    /// `for x in list { }` and `for (a, b) in list.pairs() { }`.
    fn for_each(&mut self, s: &SyntaxNode) {
        let parts: Vec<SyntaxNode> = s.children().collect();
        let [pattern, list, block] = parts.as_slice() else { return };
        let names: Vec<String> = match pattern.kind() {
            TUPLE_PAT => pattern.children().map(|p| p.text().to_string().trim().to_string()).collect(),
            _ => vec![pattern.text().to_string().trim().to_string()],
        };
        let items = match self.eval(list) {
            Some(Val::List(xs)) => xs,
            Some(_) => return self.fail(list.text_range(), "`for` goes over a list in `finish`".into()),
            None => return,
        };
        for x in items {
            let outer = self.vars.len();
            match (pattern.kind(), x) {
                (TUPLE_PAT, Val::List(xs)) if xs.len() == names.len() => {
                    self.vars.extend(names.iter().cloned().zip(xs));
                }
                (TUPLE_PAT, _) => {
                    return self.fail(pattern.text_range(), "the elements of this list are not pairs".into());
                }
                (_, x) => self.vars.push((names[0].clone(), x)),
            }
            self.statements(block);
            self.vars.truncate(outer);
            if self.failed.is_some() {
                return;
            }
        }
    }

    fn if_else(&mut self, s: &SyntaxNode) {
        let Some(cond) = s.children().next() else { return };
        let taken = match self.eval(&cond) {
            Some(Val::Bool(b)) => b,
            Some(_) => return self.fail(cond.text_range(), "`if` takes a condition".into()),
            None => return,
        };
        if taken {
            if let Some(b) = child(s, BLOCK) {
                self.statements(&b);
            }
        } else if let Some(e) = child(s, ELSE_BRANCH).and_then(|e| e.children().next()) {
            match e.kind() {
                IF_EXPR => self.if_else(&e),
                _ => self.statements(&e),
            }
        }
    }

    /// The arguments a call writes, in order.
    fn arguments(&mut self, call: &SyntaxNode) -> Vec<Option<Val>> {
        let args: Vec<SyntaxNode> = child(call, ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).filter_map(|a| a.children().last()).collect())
            .unwrap_or_default();
        args.iter().map(|x| self.eval(x)).collect()
    }

    /// Whether `call` is `emitResource(path, text)`, which it then runs.
    fn emits(&mut self, call: &SyntaxNode) -> bool {
        if call.children().next().is_none_or(|c| c.kind() != PATH_EXPR || c.text() != "emitResource") {
            return false;
        }
        let args = self.arguments(call);
        match args.as_slice() {
            [Some(path), Some(text)] => {
                if let (Some(path), Some(text)) = (self.raw_text(path), self.raw_text(text)) {
                    self.resources.push((path, text, call.text_range()));
                }
            }
            _ => self.fail(call.text_range(), "`emitResource` takes a path and a text".into()),
        }
        true
    }

    /// Whether `call` is `use.target.error(message)` or `warning`, which it
    /// then runs.
    fn reported(&mut self, call: &SyntaxNode) -> bool {
        let Some(callee) = call.children().next().filter(|c| c.kind() == FIELD_EXPR) else { return false };
        let name = child(&callee, NAME_REF).map(|n| n.text().to_string()).unwrap_or_default();
        if name != "error" && name != "warning" {
            return false;
        }
        match callee.children().next().and_then(|b| self.eval(&b)) {
            Some(Val::Target(u) | Val::Use(u)) => match self.arguments(call).as_slice() {
                [Some(m)] => {
                    if let Some(m) = self.raw_text(m) {
                        self.reports.push((u.index, name == "warning", m));
                    }
                }
                _ => self.fail(call.text_range(), format!("`{name}` takes a message")),
            },
            Some(v) if self.acts.is_some() => {
                let node = match &v {
                    Val::Type(t) => t.node.clone(),
                    Val::Member(m) => m.node.clone(),
                    _ => {
                        self.fail(call.text_range(), format!("`{name}` is called on a declaration"));
                        return true;
                    }
                };
                let at = name_of(&node).map_or(node.text_range(), |(_, r)| r);
                match self.arguments(call).as_slice() {
                    [Some(m)] => {
                        if let Some(m) = self.raw_text(m) {
                            self.acts.get_or_insert_default().said.push((at, name == "warning", m));
                        }
                    }
                    _ => self.fail(call.text_range(), format!("`{name}` takes a message")),
                }
            }
            Some(_) => self.fail(call.text_range(), format!("`{name}` is called on the target of a use")),
            None => {}
        }
        true
    }

    fn fail(&mut self, range: TextRange, message: String) {
        if self.failed.is_none() {
            self.failed = Some((range, message));
        }
    }

    fn members_of(&self, on: &TypeText, what: &str) -> Vec<Val> {
        let node = &on.node;
        let typed = |n: &SyntaxNode| {
            n.children()
                .find(|c| crate::collect::is_type_node(c.kind()))
                .map(|t| t.text().to_string().trim().to_string())
                .unwrap_or_default()
        };
        let var =
            |n: &SyntaxNode| n.descendants_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == VAR_KW);
        let header: Vec<SyntaxNode> =
            child(node, HEADER).map(|h| h.children().filter(|n| n.kind() == FIELD).collect()).unwrap_or_default();
        let body: Vec<SyntaxNode> = child(node, BODY).map(|b| b.children().collect()).unwrap_or_default();
        let field = |n: &SyntaxNode| {
            name_of(n).map(|(name, _)| {
                Val::Member(MemberDecl {
                    name,
                    ty: typed(n),
                    default: initializer(n).map(|e| e.text().to_string()),
                    is_var: var(n),
                    node: n.clone(),
                })
            })
        };
        match what {
            "params" => header.iter().filter_map(field).collect(),
            "fields" => header.iter().chain(body.iter().filter(|n| n.kind() == BODY_FIELD)).filter_map(field).collect(),
            _ => body.iter().filter(|n| n.kind() == FUN_DECL).filter_map(|n| method_of(n).map(Val::Member)).collect(),
        }
    }

    /// `declaration.annotation<A>()`: its arguments by name, or null when
    /// `A` is not written on the declaration `node`.
    fn annotation(&mut self, node: &SyntaxNode, call: &SyntaxNode) -> Option<Val> {
        let named = child(call, TYPE_ARGS).and_then(|a| a.children().find(|n| n.kind() == PATH_TYPE));
        let Some(named) = named.map(|n| n.text().to_string().trim().to_string()) else {
            self.fail(
                call.text_range(),
                "`annotation` needs the annotation, as a type argument: `field.annotation<Name>()`".into(),
            );
            return None;
        };
        let last = |t: &str| t.trim().rsplit('.').next().unwrap_or_default().to_string();
        let name = last(&named);
        let known = self.annotations.clone();
        let Some(def) = known.iter().find(|a| a.name == name) else {
            self.fail(call.text_range(), format!("`{named}` is not an annotation"));
            return None;
        };
        let written = node
            .children()
            .filter(|n| n.kind() == ANNOTATION)
            .find(|a| child(a, PATH).is_some_and(|p| last(&p.text().to_string()) == name));
        let Some(written) = written else { return Some(Val::Null) };
        let given: Vec<SyntaxNode> =
            child(&written, ARG_LIST).map(|l| l.children().filter(|a| a.kind() == ARG).collect()).unwrap_or_default();
        let mut args = Vec::new();
        for (i, (p, default)) in def.params.iter().enumerate() {
            let by_name = given.iter().find(|a| child(a, NAME).is_some_and(|n| n.text() == p.as_str()));
            let by_place = given.get(i).filter(|a| child(a, NAME).is_none());
            let expr = by_name.or(by_place).and_then(|a| a.children().filter(|c| c.kind() != NAME).last());
            let value = expr.map(|e| literal(&e).unwrap_or_else(|| Val::Code(e.text().to_string(), Vec::new())));
            if let Some(v) = value.or_else(|| default.clone()) {
                args.push((p.clone(), v));
            }
        }
        Some(Val::Args(Rc::new(UseText { index: 0, args, name, qualified: String::new(), on: None })))
    }

    fn eval(&mut self, e: &SyntaxNode) -> Option<Val> {
        match e.kind() {
            PATH_EXPR => {
                let name = e.text().to_string();
                match self.vars.iter().rev().find(|(n, _)| *n == name) {
                    Some((_, v)) => Some(v.clone()),
                    None if matches!(name.as_str(), "Value" | "Class" | "Enum" | "Trait") => Some(Val::Raw(name)),
                    None => {
                        self.fail(e.text_range(), format!("`{name}` is not known while the annotation generates code"));
                        None
                    }
                }
            }
            PAREN_EXPR => self.eval(&e.children().next()?),
            STRING_LIT => {
                if let Some(v) = literal(e) {
                    return Some(v);
                }
                Some(Val::Str(self.fill_string(e)?))
            }
            LITERAL => literal(e),
            QUOTE_EXPR => {
                let (text, origin) = self.fill(e)?;
                let (text, origin) = dedent(&text, &origin);
                Some(Val::Code(text, origin))
            }
            IF_EXPR => self.if_value(e),
            FIELD_EXPR => {
                let base = e.children().next()?;
                let name = child(e, NAME_REF)?.text().to_string();
                if base.kind() == PATH_EXPR
                    && base.text() == "Visibility"
                    && let Some(v) = visibility_named(&name)
                {
                    return Some(Val::Raw(v.trim().to_string()));
                }
                let base = self.eval(&base)?;
                if matches!(base, Val::Null) && e.children_with_tokens().any(|t| t.kind() == QUESTION_DOT) {
                    return Some(Val::Null);
                }
                self.member(base, &name, e.text_range())
            }
            PREFIX_EXPR if e.children_with_tokens().any(|t| t.kind() == NOT_KW) => {
                match self.eval(&e.children().next()?)? {
                    Val::Bool(b) => Some(Val::Bool(!b)),
                    _ => None,
                }
            }
            BIN_EXPR => {
                let parts: Vec<SyntaxNode> = e.children().collect();
                let op = e
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !t.kind().is_trivia())
                    .map(|t| t.kind())?;
                let (a, b) = (self.eval(parts.first()?)?, self.eval(parts.get(1)?)?);
                let text = |v: &Val| match v {
                    Val::Raw(s) | Val::Str(s) | Val::Code(s, _) => Some(s.clone()),
                    Val::Int(i) => Some(i.to_string()),
                    Val::Bool(b) => Some(b.to_string()),
                    _ => None,
                };
                match (op, &a, &b) {
                    (QUESTION2, Val::Null, _) => Some(b),
                    (QUESTION2, _, _) => Some(a),
                    (EQ2 | NEQ, Val::Null, _) | (EQ2 | NEQ, _, Val::Null) => {
                        Some(Val::Bool((matches!(a, Val::Null) && matches!(b, Val::Null)) == (op == EQ2)))
                    }
                    (AND_KW, Val::Bool(x), Val::Bool(y)) => Some(Val::Bool(*x && *y)),
                    (OR_KW, Val::Bool(x), Val::Bool(y)) => Some(Val::Bool(*x || *y)),
                    (EQ2, _, _) => Some(Val::Bool(text(&a)? == text(&b)?)),
                    (NEQ, _, _) => Some(Val::Bool(text(&a)? != text(&b)?)),
                    (PLUS, Val::Int(x), Val::Int(y)) => Some(Val::Int(x + y)),
                    (PLUS, Val::Str(x), _) => Some(Val::Str(format!("{x}{}", self.raw_text(&b)?))),
                    (LT, Val::Int(x), Val::Int(y)) => Some(Val::Bool(x < y)),
                    (GT, Val::Int(x), Val::Int(y)) => Some(Val::Bool(x > y)),
                    (LTEQ, Val::Int(x), Val::Int(y)) => Some(Val::Bool(x <= y)),
                    (GTEQ, Val::Int(x), Val::Int(y)) => Some(Val::Bool(x >= y)),
                    _ => {
                        self.fail(
                            e.text_range(),
                            "this operation is not known while the annotation generates code".into(),
                        );
                        None
                    }
                }
            }
            CALL_EXPR => self.call(e),
            _ => {
                self.fail(e.text_range(), "this expression is not known while the annotation generates code".into());
                None
            }
        }
    }

    fn member(&mut self, base: Val, name: &str, range: TextRange) -> Option<Val> {
        let v = match (&base, name) {
            (Val::Type(t), "name") => Val::Raw(t.name.clone()),
            (Val::Type(t), "asType") => Val::Raw(t.whole()),
            (Val::Type(t), "kind") => Val::Raw(match t.node.kind() {
                VALUE_DECL => "Value".into(),
                CLASS_DECL => "Class".into(),
                TRAIT_DECL => "Trait".into(),
                _ => "Enum".into(),
            }),
            (Val::Type(t), "typeParams") => Val::Raw(type_params(&t.node)),
            (Val::Type(t), "visibility") => Val::Raw(visibility_of(&t.node).trim().to_string()),
            (Val::Member(m), "visibility") => Val::Raw(visibility_of(&m.node).trim().to_string()),
            (Val::Member(m), "params") if m.node.kind() == FUN_DECL => {
                let params = child(&m.node, PARAM_LIST).map(|l| l.children().collect::<Vec<_>>()).unwrap_or_default();
                Val::List(params.iter().filter(|p| p.kind() == PARAM).filter_map(param_of).map(Val::Member).collect())
            }
            (Val::Type(t), "typeArgs") => Val::List(t.generics.iter().cloned().map(Val::Raw).collect()),
            // The constructor of a `pub(read)` type is its file's.
            (Val::Ctor(t), "visibility") => {
                let read = crate::collect::vis_of(&t.node) == crate::collect::Vis::PubRead;
                Val::Raw(if read { String::new() } else { visibility_of(&t.node).trim().to_string() })
            }
            (Val::Raw(t), "isNullable") => Val::Bool(is_nullable(t)),
            (Val::Raw(t), "orNull") => Val::Raw(match t {
                _ if is_nullable(t) => t.clone(),
                _ if t.contains("->") => format!("({t})?"),
                _ => format!("{t}?"),
            }),
            (Val::Raw(t), "isResult") => Val::Bool(t == "Result" || t.starts_with("Result<") && t.ends_with('>')),
            (Val::Raw(t), "inner") if is_nullable(t) => Val::Raw(t[..t.len() - 1].trim().to_string()),
            (Val::Raw(t), "typeArgs") => Val::List(type_args(t).into_iter().map(Val::Raw).collect()),
            (Val::Type(t), "fields") => Val::List(self.members_of(t, "fields")),
            (Val::Type(t), "methods") => Val::List(self.members_of(t, "methods")),
            (Val::Type(t), "constructor") => Val::Ctor(t.clone()),
            (Val::Ctor(t), "params") => Val::List(self.members_of(t, "params")),
            (Val::Member(m), "name") => Val::Raw(m.name.clone()),
            (Val::Member(m), "type" | "returnType") => Val::Raw(m.ty.clone()),
            (Val::Member(m), "hasDefault") => Val::Bool(m.default.is_some()),
            (Val::Member(m), "default") => Val::Code(m.default.clone().unwrap_or_default(), Vec::new()),
            (Val::Member(m), "isVar") => Val::Bool(m.is_var),
            (Val::Ctor(t) | Val::Type(t), "count" | "isEmpty") => {
                let n = self.members_of(t, "params").len();
                if name == "count" { Val::Int(n as i64) } else { Val::Bool(n == 0) }
            }
            (Val::Use(u), "args") => Val::Args(u.clone()),
            (Val::Use(u), "target") => Val::Target(u.clone()),
            (Val::Args(u), _) if u.args.iter().any(|(n, _)| n == name) => {
                u.args.iter().find(|(n, _)| n == name)?.1.clone()
            }
            (Val::Target(u), "name") => Val::Raw(u.name.clone()),
            (Val::Target(u), "qualifiedName") => Val::Str(u.qualified.clone()),
            (Val::Target(u), _) if u.on.is_some() => return self.member(Val::Type(u.on.clone()?), name, range),
            (Val::List(xs), "count") => Val::Int(xs.len() as i64),
            (Val::List(xs), "isEmpty") => Val::Bool(xs.is_empty()),
            _ => {
                self.fail(range, format!("`{name}` is not known while the annotation generates code"));
                return None;
            }
        };
        Some(v)
    }

    /// `list.map { x -> ... }`, `list.filter { x -> ... }`, `list.join(sep)`.
    fn call(&mut self, e: &SyntaxNode) -> Option<Val> {
        let callee = e.children().next()?;
        let range = e.text_range();
        if callee.kind() != FIELD_EXPR {
            self.fail(range, "only `map`, `filter` and `join` are called while the annotation generates code".into());
            return None;
        }
        let name = child(&callee, NAME_REF)?.text().to_string();
        let base = self.eval(&callee.children().next()?)?;
        if name == "annotation"
            && let Some(node) = match &base {
                Val::Type(t) => Some(t.node.clone()),
                Val::Member(m) => Some(m.node.clone()),
                Val::Target(u) => u.on.as_ref().map(|t| t.node.clone()),
                _ => None,
            }
        {
            return self.annotation(&node, e);
        }
        if name == "pairs"
            && let Val::List(xs) = &base
        {
            let pair = |i: usize| xs[i + 1..].iter().map(move |b| Val::List(vec![xs[i].clone(), b.clone()]));
            return Some(Val::List((0..xs.len()).flat_map(pair).collect()));
        }
        if matches!(name.as_str(), "startsWith" | "endsWith" | "contains")
            && let Val::Str(s) | Val::Raw(s) = &base
        {
            let s = s.clone();
            let args = self.arguments(e);
            let [Some(x)] = args.as_slice() else { return None };
            let x = self.raw_text(x)?;
            return Some(Val::Bool(match name.as_str() {
                "startsWith" => s.starts_with(&x),
                "endsWith" => s.ends_with(&x),
                _ => s.contains(&x),
            }));
        }
        let items = match base {
            Val::List(xs) => xs,
            Val::Ctor(t) => self.members_of(&t, "params"),
            _ => {
                self.fail(range, format!("`{name}` is called on a list while the annotation generates code"));
                return None;
            }
        };
        if name == "join" {
            let sep = child(e, ARG_LIST)
                .and_then(|l| l.children().find(|a| a.kind() == ARG))
                .and_then(|a| a.children().next())
                .and_then(|x| self.eval(&x));
            let sep = match sep {
                Some(Val::Str(s)) => s,
                _ => ", ".into(),
            };
            let parts: Vec<String> = items.iter().filter_map(|v| self.raw_text(v)).collect();
            // Pieces of code joined are code: `quote`s with ` and ` between.
            let code = !items.is_empty() && items.iter().all(|v| matches!(v, Val::Code(..)));
            let joined = parts.join(&sep);
            if !code {
                return Some(Val::Str(joined));
            }
            // Each piece keeps its place; a separator has none of its own.
            let mut origin = Vec::with_capacity(joined.len());
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    origin.resize(origin.len() + sep.len(), NOWHERE);
                }
                if let Val::Code(s, at) = v {
                    origin.extend(placed(s, at));
                }
            }
            return Some(Val::Code(joined, origin));
        }
        // Its own, not one of the calls before it: `xs.filter { }.map { }`.
        let within =
            child(e, ARG_LIST).and_then(|l| l.children().filter(|a| a.kind() == ARG).find_map(|a| child(&a, LAMBDA)));
        let lambda = child(e, LAMBDA).or(within)?;
        let param = lambda_param(&lambda);
        let body: Vec<SyntaxNode> = lambda.children().filter(|c| c.kind() != LAMBDA_PARAMS).collect();
        if body.is_empty() {
            return Some(Val::List(Vec::new()));
        }
        if name == "any" || name == "all" {
            for x in items {
                self.vars.push((param.clone(), x));
                let v = self.value_of(&body);
                self.vars.pop();
                if matches!(v?, Val::Bool(true)) == (name == "any") {
                    return Some(Val::Bool(name == "any"));
                }
            }
            return Some(Val::Bool(name == "all"));
        }
        let mut out = Vec::new();
        for x in items {
            self.vars.push((param.clone(), x.clone()));
            let v = self.value_of(&body);
            self.vars.pop();
            let v = v?;
            match name.as_str() {
                "map" => out.push(v),
                "filter" => {
                    if matches!(v, Val::Bool(true)) {
                        out.push(x);
                    }
                }
                _ => {
                    self.fail(range, format!("`{name}` is not known while the annotation generates code"));
                    return None;
                }
            }
        }
        Some(Val::List(out))
    }

    /// A value put in code, and where each byte of it is written
    /// (`NOWHERE` for those the value does not place).
    fn code_text(&mut self, v: &Val, sep: &str) -> Option<(String, Vec<u32>)> {
        let text = match v {
            Val::Code(s, at) => return Some((s.clone(), placed(s, at))),
            Val::Raw(s) => s.clone(),
            Val::Str(s) => quoted(s),
            Val::Int(i) => i.to_string(),
            Val::Bool(b) => b.to_string(),
            Val::Null => "null".into(),
            Val::List(xs) => {
                let (mut text, mut origin) = (String::new(), Vec::new());
                for (i, x) in xs.iter().enumerate() {
                    if i > 0 {
                        text.push_str(sep);
                        origin.resize(text.len(), NOWHERE);
                    }
                    let (t, at) = self.code_text(x, sep)?;
                    text.push_str(&t);
                    origin.extend(at);
                }
                return Some((text, origin));
            }
            Val::Type(t) | Val::Ctor(t) => t.name.clone(),
            Val::Member(m) => m.name.clone(),
            Val::Use(u) | Val::Args(u) | Val::Target(u) => u.name.clone(),
        };
        let origin = vec![NOWHERE; text.len()];
        Some((text, origin))
    }

    /// A value put in text.
    fn raw_text(&self, v: &Val) -> Option<String> {
        Some(match v {
            Val::Code(s, _) | Val::Raw(s) | Val::Str(s) => s.clone(),
            Val::Int(i) => i.to_string(),
            Val::Bool(b) => b.to_string(),
            Val::Null => "null".into(),
            Val::List(xs) => xs.iter().filter_map(|x| self.raw_text(x)).collect::<Vec<_>>().join(", "),
            Val::Type(t) | Val::Ctor(t) => t.name.clone(),
            Val::Member(m) => m.name.clone(),
            Val::Use(u) | Val::Args(u) | Val::Target(u) => u.name.clone(),
        })
    }

    /// The value of the splice whose expression is `text`.
    ///
    /// `from` is where `text` starts in the tree being read. The expression
    /// is parsed again in a tree of its own, so while it is evaluated
    /// `shift` takes a position of that tree to the annotation's file: a
    /// quote inside the splice keeps the places of its lines.
    fn splice(&mut self, text: &str, range: TextRange, from: u32) -> Option<Val> {
        let Some(e) = parse_expr(text) else {
            self.fail(range, format!("`{text}` is not an expression"));
            return None;
        };
        let failed = self.failed.is_some();
        let outer = self.shift;
        self.shift = outer.wrapping_add(from).wrapping_sub(SPLICE_PREFIX.len() as u32);
        let v = self.eval(&e);
        self.shift = outer;
        // The expression was parsed again: point at the splice.
        if !failed && let Some((r, _)) = &mut self.failed {
            *r = range;
        }
        v
    }

    /// A string literal of the template whose splices make text.
    fn fill_string(&mut self, s: &SyntaxNode) -> Option<String> {
        let tokens: Vec<SyntaxToken> = s.descendants_with_tokens().filter_map(|t| t.into_token()).collect();
        let mut out = String::new();
        let mut i = 0;
        while i < tokens.len() {
            let t = &tokens[i];
            match t.kind() {
                STR_TEXT => out.push_str(&unescape(t.text())),
                STR_DOLLAR => {
                    let name = tokens.get(i + 1)?.text().to_string();
                    let v = self.splice(&name, t.text_range(), start_of(&tokens, i + 1))?;
                    out.push_str(&self.raw_text(&v)?);
                    i += 1;
                }
                INTERP_OPEN => {
                    let (text, next) = until_close(&tokens, i + 1, INTERP_OPEN, INTERP_CLOSE);
                    let v = self.splice(&text, t.text_range(), start_of(&tokens, i + 1))?;
                    out.push_str(&self.raw_text(&v)?);
                    i = next;
                }
                _ => {}
            }
            i += 1;
        }
        Some(out)
    }

    /// The template `q`, its splices filled in, and where each byte of
    /// the result is written: a token of the template at its own place,
    /// what a splice puts in at the splice, unless it is a quote itself.
    fn fill(&mut self, q: &SyntaxNode) -> Option<(String, Vec<u32>)> {
        let tokens: Vec<SyntaxToken> = q.descendants_with_tokens().filter_map(|t| t.into_token()).collect();
        // Between the outer braces.
        let open = tokens.iter().position(|t| t.kind() == L_BRACE)?;
        let close = tokens.iter().rposition(|t| t.kind() == R_BRACE)?;
        let mut out = String::new();
        let mut origin: Vec<u32> = Vec::new();
        let mut brackets: Vec<dovy_syntax::SyntaxKind> = Vec::new();
        let mut i = open + 1;
        while i < close {
            let t = &tokens[i];
            let here = self.shift.wrapping_add(u32::from(t.text_range().start()));
            let next = tokens[i + 1..close].iter().position(|t| !t.kind().is_trivia()).map(|j| i + 1 + j);
            match t.kind() {
                DOLLAR if next.is_some_and(|j| tokens[j].kind() == IDENT) => {
                    let j = next?;
                    let v = self.splice(tokens[j].text(), t.text_range(), start_of(&tokens, j))?;
                    let (text, at) = self.code_text(&v, "\n")?;
                    let (text, at) = indented(&out, text, at);
                    out.push_str(&text);
                    origin.extend(at.iter().map(|&o| if o == NOWHERE { here } else { o }));
                    i = j;
                }
                DOLLAR if next.is_some_and(|j| matches!(tokens[j].kind(), L_BRACE | L_PAREN)) => {
                    let j = next?;
                    let (o, c) = if tokens[j].kind() == L_BRACE { (L_BRACE, R_BRACE) } else { (L_PAREN, R_PAREN) };
                    let (text, end) = until_close(&tokens, j + 1, o, c);
                    let v = self.splice(&text, t.text_range(), start_of(&tokens, j + 1))?;
                    let sep = match brackets.last() {
                        Some(L_PAREN | L_BRACK) => ", ",
                        _ => "\n",
                    };
                    let (text, at) = self.code_text(&v, sep)?;
                    let (text, at) = indented(&out, text, at);
                    out.push_str(&text);
                    origin.extend(at.iter().map(|&o| if o == NOWHERE { here } else { o }));
                    i = end;
                }
                STR_DOLLAR => {
                    let name = tokens.get(i + 1)?.text().to_string();
                    let v = self.splice(&name, t.text_range(), start_of(&tokens, i + 1))?;
                    out.push_str(&escaped(&self.raw_text(&v)?));
                    origin.resize(out.len(), here);
                    i += 1;
                }
                INTERP_OPEN => {
                    let (text, end) = until_close(&tokens, i + 1, INTERP_OPEN, INTERP_CLOSE);
                    let v = self.splice(&text, t.text_range(), start_of(&tokens, i + 1))?;
                    out.push_str(&escaped(&self.raw_text(&v)?));
                    origin.resize(out.len(), here);
                    i = end;
                }
                k => {
                    match k {
                        L_PAREN | L_BRACK | L_BRACE => brackets.push(k),
                        R_PAREN | R_BRACK | R_BRACE => {
                            brackets.pop();
                        }
                        _ => {}
                    }
                    out.push_str(t.text());
                    origin.extend(here..here + t.text().len() as u32);
                }
            }
            i += 1;
        }
        Some((out, origin))
    }
}

/// The name a block gives to what it is called with, or `it`.
fn lambda_param(lambda: &SyntaxNode) -> String {
    child(lambda, LAMBDA_PARAMS)
        .and_then(|ps| ps.children().find(|p| p.kind() == LAMBDA_PARAM))
        .map_or_else(|| "it".into(), |p| p.text().to_string().trim().to_string())
}

/// The method `node` declares, whose `type` is its result.
fn method_of(node: &SyntaxNode) -> Option<MemberDecl> {
    let ty = child(node, RET_TYPE)
        .and_then(|r| r.children().find(|c| crate::collect::is_type_node(c.kind())))
        .map_or_else(|| "Unit".into(), |t| t.text().to_string().trim().to_string());
    name_of(node).map(|(name, _)| MemberDecl { name, ty, default: None, is_var: false, node: node.clone() })
}

fn param_of(node: &SyntaxNode) -> Option<MemberDecl> {
    let ty = crate::collect::written_type(node).map(|t| t.text().to_string().trim().to_string()).unwrap_or_default();
    let default = initializer(node).map(|e| e.text().to_string());
    name_of(node).map(|(name, _)| MemberDecl { name, ty, default, is_var: false, node: node.clone() })
}

/// The type parameters of `decl` as written, `<T: Eq>`, or nothing.
pub(crate) fn type_params(decl: &SyntaxNode) -> String {
    child(decl, TYPE_PARAMS).map(|p| p.text().to_string().trim().to_string()).unwrap_or_default()
}

/// The visibility a declaration written beside `decl` has to be as
/// visible, with a space after it, or nothing.
fn visibility_of(decl: &SyntaxNode) -> &'static str {
    match crate::collect::vis_of(decl) {
        crate::collect::Vis::Pub | crate::collect::Vis::PubRead => "pub ",
        crate::collect::Vis::Internal => "internal ",
        crate::collect::Vis::Protected => "protected ",
        _ => "",
    }
}

fn visibility_named(name: &str) -> Option<&'static str> {
    Some(match name {
        "Pub" => "pub",
        "Internal" => "internal",
        "Protected" => "protected",
        "Private" => "",
        _ => return None,
    })
}

/// Whether the type written `t` may be null: `T?`, and not a function
/// that gives one, `(A) -> T?`.
fn is_nullable(t: &str) -> bool {
    let (mut depth, mut before) = (0, ' ');
    for c in t.chars() {
        match c {
            '>' if before == '-' && depth == 0 => return false,
            '>' if before == '-' => {}
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ => {}
        }
        before = c;
    }
    t.ends_with('?')
}

/// The type arguments of the type written `t`: `A` and `B` of `Map<A, B>`.
fn type_args(t: &str) -> Vec<String> {
    let t = t.strip_suffix('?').unwrap_or(t);
    let Some((_, list)) = t.strip_suffix('>').and_then(|t| t.split_once('<')) else { return Vec::new() };
    let (mut out, mut depth, mut from) = (Vec::new(), 0, 0);
    let mut before = ' ';
    for (i, c) in list.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            // Not the arrow of a function type.
            '>' if before == '-' => {}
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(list[from..i].trim().to_string());
                from = i + 1;
            }
            _ => {}
        }
        before = c;
    }
    out.push(list[from..].trim().to_string());
    out
}

/// The head of the method `node` of a trait, as the class that implements
/// it writes it: without what is written on it, and without `mut`, which a
/// method of a class never has.
fn signature_of(node: &SyntaxNode) -> String {
    let has = |k| node.children_with_tokens().any(|t| t.kind() == k);
    let part = |k| child(node, k).map(|n| n.text().to_string().trim().to_string()).unwrap_or_default();
    let ret = part(RET_TYPE);
    format!(
        "{}{}fun {}{}{}{}",
        if has(STATIC_KW) { "static " } else { "" },
        if has(UNSAFE_KW) { "unsafe " } else { "" },
        part(NAME),
        part(TYPE_PARAMS),
        part(PARAM_LIST),
        if ret.is_empty() || ret.starts_with(':') { ret } else { format!(": {ret}") }
    )
}

/// Declare the generated member `m` of `adt`, for the use `u` of the
/// annotation of the file `files.0` on the type of the file `files.1`,
/// unless a member of its name is written by hand.
fn add(cx: &mut Cx, f: &mut Filler, files: (usize, usize), adt: AdtId, u: &AnnotationUse, m: &MadeCode) {
    let parse = dovy_syntax::parse(&m.text);
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL);
    let (Some(node), true) = (node, parse.errors().is_empty()) else {
        f.fail(m.at, unparsed(&parse, &m.text));
        return;
    };
    let Some((name, _)) = name_of(&node) else { return };
    // A member written by hand replaces the generated one (4.8).
    if cx.members[adt.0 as usize].contains_key(&name) {
        return;
    }
    let is_static = m.method == "addStaticMethod";
    let ann = cx.hir.annotation_defs[u.ann.0 as usize].name.clone();
    cx.hir.quoted.push((adt, ann, is_static, m.text.clone()));
    let made = crate::derive::add_member(cx, adt, files.1, u.span.range, &name, &m.text, is_static);
    // Its code is written in the annotation's quote: a debugger steps
    // through those lines (13.9, 20.2), but for the prelude's.
    if files.0 == cx.hir.prelude_file {
        return;
    }
    if let (Some(made), Some(first)) = (made, m.origin.iter().copied().find(|&o| o != NOWHERE)) {
        // A byte without a place takes the one before it.
        let mut last = first;
        let origin = m
            .origin
            .iter()
            .map(|&o| {
                if o != NOWHERE {
                    last = o;
                }
                last
            })
            .collect();
        cx.quoted_at.insert(made, (files.0, origin));
    }
}

/// What is said of generated code that is not Dovy.
pub(crate) fn unparsed(parse: &dovy_syntax::Parse, text: &str) -> String {
    let first = parse.errors().first().map(|e| e.message.clone()).unwrap_or_default();
    format!("the generated code does not parse ({first}):\n{text}")
}

/// The text of the tokens from `start` to the one closing `open`, and the
/// position of that one.
fn until_close(
    tokens: &[SyntaxToken],
    start: usize,
    open: dovy_syntax::SyntaxKind,
    close: dovy_syntax::SyntaxKind,
) -> (String, usize) {
    let mut depth = 1;
    let mut text = String::new();
    let mut i = start;
    while i < tokens.len() {
        let k = tokens[i].kind();
        if k == open {
            depth += 1;
        } else if k == close {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        text.push_str(tokens[i].text());
        i += 1;
    }
    (text, i)
}

/// `text`, put after `out`, with its other lines indented as the one it
/// starts, when it starts one.
fn indented(out: &str, text: String, at: Vec<u32>) -> (String, Vec<u32>) {
    let line = &out[out.rfind('\n').map_or(0, |i| i + 1)..];
    if line.is_empty() || !line.trim().is_empty() || !text.contains('\n') {
        return (text, at);
    }
    let (mut made, mut places) = (String::new(), Vec::new());
    let mut from = 0;
    for l in text.split_inclusive('\n') {
        if from > 0 && l != "\n" {
            made.push_str(line);
            places.resize(made.len(), NOWHERE);
        }
        made.push_str(l);
        places.extend(&at[from..from + l.len()]);
        from += l.len();
    }
    (made, places)
}

/// Text put inside a string literal of the generated code.
fn escaped(s: &str) -> String {
    let q = quoted(s);
    q[1..q.len() - 1].to_string()
}

/// A quote's code without the indentation it had in its block, and
/// without blank lines around it; `origin` follows the bytes kept.
fn dedent(text: &str, origin: &[u32]) -> (String, Vec<u32>) {
    // Each line with where it starts in `text`.
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut start = 0;
    for l in text.split_inclusive('\n') {
        let line = l.strip_suffix('\n').unwrap_or(l);
        lines.push((start, line.strip_suffix('\r').unwrap_or(line)));
        start += l.len();
    }
    let first = lines.iter().position(|(_, l)| !l.trim().is_empty());
    let last = lines.iter().rposition(|(_, l)| !l.trim().is_empty());
    let (Some(first), Some(last)) = (first, last) else { return (String::new(), Vec::new()) };
    let lines = &lines[first..=last];
    let indent = if lines.len() == 1 {
        usize::MAX
    } else {
        lines
            .iter()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(_, l)| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0)
    };
    let (mut out, mut at) = (String::new(), Vec::new());
    for (i, (start, l)) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            at.push(NOWHERE);
        }
        let skip = if l.is_char_boundary(indent) { indent } else { l.len() - l.trim_start().len() };
        let kept = l[skip..].trim_end();
        out.push_str(kept);
        at.extend(placed(kept, origin.get(start + skip..start + skip + kept.len()).unwrap_or(&[])));
    }
    (out, at)
}

/// What a splice's expression is parsed after, to be read alone.
const SPLICE_PREFIX: &str = "fun __quoted() = ";

/// Where the token `i` of `tokens` starts, in its tree.
fn start_of(tokens: &[SyntaxToken], i: usize) -> u32 {
    tokens.get(i).map_or(0, |t| u32::from(t.text_range().start()))
}

/// No place: a byte that no token of the annotation's file wrote.
const NOWHERE: u32 = u32::MAX;

/// A place for each byte of `text`: `origin`, or nowhere when it has none.
fn placed(text: &str, origin: &[u32]) -> Vec<u32> {
    if origin.len() == text.len() { origin.to_vec() } else { vec![NOWHERE; text.len()] }
}
