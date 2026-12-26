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
//! `hasDefault`, `default` and `isVar`, lists' `map`, `filter`, `count`
//! and `isEmpty`, `let` names before the call, and the annotation's
//! parameters, which hold the use's arguments.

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
    List(Vec<Val>),
    Type(Rc<TypeText>),
    /// `target.constructor`: its `params`, or the list itself.
    Ctor(Rc<TypeText>),
    Member(MemberDecl),
}

/// A field, a parameter or a method of the target, as written.
#[derive(Debug, Clone)]
pub(crate) struct MemberDecl {
    name: String,
    ty: String,
    default: Option<String>,
    is_var: bool,
}

pub(crate) struct Filler {
    pub vars: Vec<(String, Val)>,
    /// Why the template could not be filled in, reported once.
    pub failed: Option<(TextRange, String)>,
    /// What takes a position of the tree being read to the annotation's
    /// file: zero in the file's own tree, see `splice`.
    pub shift: u32,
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
    let on = TypeText::new(cx.hir.adts[adt.0 as usize].name.clone(), &node);
    let mut vars: Vec<(String, Val)> = vec![(target.to_string(), Val::Type(on))];
    for ((p, _), arg) in params.iter().zip(&u.args) {
        vars.push((p.clone(), argument(cx, *arg)));
    }
    let mut f = Filler { vars, failed: None, shift: 0 };
    let made = f.run(block, target, &["addMethod", "addStaticMethod"]);
    for m in made {
        add(cx, &mut f, (file, own), adt, u, &m);
    }
    if let Some((range, message)) = f.failed.take() {
        let ann = cx.hir.annotation_defs[u.ann.0 as usize].name.clone();
        cx.error(file, range, message, Some(format!("in `@{ann}`, for the declaration it is written on")));
    }
}

/// Code an annotation gives to `target.method(quote { ... })`: where the
/// call is, and where each byte of the code is written.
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
                })
            })
        };
        match what {
            "params" => header.iter().filter_map(field).collect(),
            "fields" => header.iter().chain(body.iter().filter(|n| n.kind() == BODY_FIELD)).filter_map(field).collect(),
            _ => body
                .iter()
                .filter(|n| n.kind() == FUN_DECL)
                .filter_map(|n| {
                    let ret = child(n, RET_TYPE)
                        .and_then(|r| r.children().find(|c| crate::collect::is_type_node(c.kind())))
                        .map(|t| t.text().to_string())
                        .unwrap_or_else(|| "Unit".into());
                    name_of(n).map(|(name, _)| Val::Member(MemberDecl { name, ty: ret, default: None, is_var: false }))
                })
                .collect(),
        }
    }

    fn eval(&mut self, e: &SyntaxNode) -> Option<Val> {
        match e.kind() {
            PATH_EXPR => {
                let name = e.text().to_string();
                match self.vars.iter().rev().find(|(n, _)| *n == name) {
                    Some((_, v)) => Some(v.clone()),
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
            FIELD_EXPR => {
                let base = self.eval(&e.children().next()?)?;
                let name = child(e, NAME_REF)?.text().to_string();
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
                    (AND_KW, Val::Bool(x), Val::Bool(y)) => Some(Val::Bool(*x && *y)),
                    (OR_KW, Val::Bool(x), Val::Bool(y)) => Some(Val::Bool(*x || *y)),
                    (EQ2, _, _) => Some(Val::Bool(text(&a)? == text(&b)?)),
                    (NEQ, _, _) => Some(Val::Bool(text(&a)? != text(&b)?)),
                    (PLUS, Val::Int(x), Val::Int(y)) => Some(Val::Int(x + y)),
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
                _ => "Enum".into(),
            }),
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
        let lambda = e.descendants().find(|n| n.kind() == LAMBDA)?;
        let param = child(&lambda, LAMBDA_PARAMS)
            .and_then(|ps| ps.children().find(|p| p.kind() == LAMBDA_PARAM))
            .map(|p| p.text().to_string().trim().to_string())
            .unwrap_or_else(|| "it".into());
        let body: Vec<SyntaxNode> = lambda.children().filter(|c| c.kind() != LAMBDA_PARAMS).collect();
        let Some(last) = body.last() else { return Some(Val::List(Vec::new())) };
        let last = if last.kind() == EXPR_STMT { last.children().next()? } else { last.clone() };
        let mut out = Vec::new();
        for x in items {
            self.vars.push((param.clone(), x.clone()));
            let v = self.eval(&last);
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
            Val::List(xs) => xs.iter().filter_map(|x| self.raw_text(x)).collect::<Vec<_>>().join(", "),
            Val::Type(t) | Val::Ctor(t) => t.name.clone(),
            Val::Member(m) => m.name.clone(),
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
    // through those lines (13.9, 20.2).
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
