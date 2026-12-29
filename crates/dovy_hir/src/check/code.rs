// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What an annotation's check reads besides the declaration it is written
//! on (chapter 13.9): the body of a function, as the list of its
//! statements and expressions with their types and the functions they
//! call, and the declarations of a package. Both are read only.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

use super::reflect::Meta;
use super::{BodyCk, child, ensure_body};
use crate::collect::{Item, Source};
use crate::{ExprKind, FuncId, FuncKind, Lit, Ty};

/// A statement or an expression of a body, by where it is written.
#[derive(Debug, Clone, Copy)]
pub(super) struct Code {
    /// The function whose body it is in, as written.
    pub func: FuncId,
    pub range: TextRange,
    pub kind: SyntaxKind,
}

/// The `CodeKind` of a node; `None` for one a body does not list.
fn kind_name(kind: SyntaxKind) -> Option<&'static str> {
    Some(match kind {
        CALL_EXPR => "Call",
        LITERAL | STRING_LIT => "Literal",
        PATH_EXPR | SELF_EXPR | SUPER_EXPR => "Name",
        FIELD_EXPR => "Field",
        INDEX_EXPR => "Index",
        BIN_EXPR | PREFIX_EXPR | RANGE_EXPR | CAST_EXPR | IS_EXPR => "Operator",
        LAMBDA => "Lambda",
        ASYNC_EXPR => "Async",
        AWAIT_EXPR => "Await",
        TRY_EXPR => "Try",
        FOR_STMT | WHILE_STMT => "Loop",
        IF_EXPR => "If",
        MATCH_EXPR => "Match",
        RETURN_EXPR => "Return",
        BREAK_EXPR | CONTINUE_EXPR => "Jump",
        LOCAL_DECL | USE_STMT => "Let",
        ASSIGN_STMT => "Assign",
        UNSAFE_EXPR => "Unsafe",
        _ => return None,
    })
}

/// What a call names: `f` in `f(x)`, `a.f` in `a.f<T>(x)`.
fn callee(call: &SyntaxNode) -> Option<SyntaxNode> {
    let first = call.children().next()?;
    if first.kind() == GENERIC_EXPR { first.children().next() } else { Some(first) }
}

/// Whether `node` only names what a call around it calls.
fn is_callee(node: &SyntaxNode) -> bool {
    let up = |n: &SyntaxNode, k| n.parent().filter(|p| p.kind() == k && p.children().next().as_ref() == Some(n));
    matches!(node.kind(), PATH_EXPR | FIELD_EXPR)
        && (up(node, CALL_EXPR).is_some() || up(node, GENERIC_EXPR).is_some_and(|g| up(&g, CALL_EXPR).is_some()))
}

impl BodyCk<'_> {
    /// The function written, of `f` as its callers call it: under what
    /// annotations wrap around it, or the transaction it runs in.
    pub(super) fn as_written(&self, f: FuncId) -> FuncId {
        let mut f = self.cx.reflect.written(f);
        while let Some(&inside) = self.cx.wrapped_as.get(&f) {
            f = inside;
        }
        f
    }

    /// The block or the expression that is the body of `func`, and its file.
    fn body_node(&self, func: FuncId) -> Option<(usize, SyntaxNode)> {
        let Source::Fun { file, node } = &self.cx.sources[func.0 as usize] else { return None };
        let body = child(node, FUN_BODY).or_else(|| child(node, BLOCK))?;
        Some((*file, body))
    }

    /// The syntax of `code`.
    fn code_node(&self, code: Code) -> Option<SyntaxNode> {
        let (_, body) = self.body_node(code.func)?;
        let mut at = body;
        loop {
            if at.kind() == code.kind && at.text_range() == code.range {
                return Some(at);
            }
            let next = at.children().find(|c| c.text_range().contains_range(code.range))?;
            at = next;
        }
    }

    fn code_of(func: FuncId, node: &SyntaxNode) -> Meta {
        Meta::Code(Code { func, range: node.text_range(), kind: node.kind() })
    }

    /// The statements and expressions of the body of `func`, each before
    /// what it is made of, in the order written; its calls alone.
    fn body_codes(&mut self, func: FuncId, calls: bool) -> Vec<Meta> {
        self.reads_beside();
        let Some((_, body)) = self.body_node(func) else { return Vec::new() };
        body.descendants()
            .filter(|n| if calls { n.kind() == CALL_EXPR } else { kind_name(n.kind()).is_some() && !is_callee(n) })
            .map(|n| Self::code_of(func, &n))
            .collect()
    }

    /// The function a call calls, with the type it is called on; `None` for
    /// one that calls a value, or something the compiler makes itself.
    fn called(&mut self, code: Code) -> Option<Meta> {
        if code.kind != CALL_EXPR {
            return None;
        }
        self.read_body(code.func);
        let body = self.cx.hir.funcs[code.func.0 as usize].body.as_ref()?;
        let (func, receiver) = body.exprs.iter().find_map(|e| match &e.kind {
            ExprKind::Call { func, receiver, .. } if e.span.range == code.range => Some((*func, *receiver)),
            _ => None,
        })?;
        let on = receiver.map(|r| body.exprs[r.0 as usize].ty);
        let owner = match self.cx.hir.funcs[func.0 as usize].kind {
            FuncKind::Method { adt, .. } => match on {
                Some(t) if self.cx.hir.adt_of(t).is_some() => t,
                _ => self.cx.hir.self_ty(adt),
            },
            FuncKind::Static { adt } | FuncKind::Ctor { adt } => self.cx.hir.self_ty(adt),
            _ => Ty::Unit,
        };
        Some(Meta::Method { owner, func })
    }

    /// The type of `code`: `Unit` for a statement.
    pub(super) fn code_ty(&mut self, code: Code) -> Ty {
        self.read_body(code.func);
        let Some(body) = self.cx.hir.funcs[code.func.0 as usize].body.as_ref() else { return Ty::Unit };
        // The last made of it is the whole of it, but for what gives it the
        // type expected there.
        let given = |k: &ExprKind| matches!(k, ExprKind::Lift(_) | ExprKind::ToDyn(_) | ExprKind::Upcast(_));
        body.exprs.iter().rev().find(|e| e.span.range == code.range && !given(&e.kind)).map_or(Ty::Unit, |e| e.ty)
    }

    /// An edit elsewhere may change what this check finds: the functions
    /// being checked are checked again next time.
    pub(super) fn reads_beside(&mut self) {
        let running: Vec<FuncId> = self.cx.incr.running.iter().map(|(f, _)| *f).collect();
        self.cx.incr.unsettled.extend(running);
    }

    /// Have the body of `func` checked, so that its types are known. The
    /// checks of annotations are the last functions of a program, so what
    /// is wrong in it is already told.
    fn read_body(&mut self, func: FuncId) {
        self.reads_beside();
        if !self.cx.reflect.is_template(func) {
            ensure_body(self.cx, func);
        }
    }

    /// `method.body`, `call.function`, `call.receiver`, `code.type`,
    /// `method.declaringType` and `decl.package`.
    pub(super) fn code_part(&mut self, base: Meta, name: &str) -> Option<Meta> {
        match (base, name) {
            (Meta::Method { func, .. }, "body") => Some(Meta::Body { func: self.as_written(func) }),
            (Meta::Method { owner, .. }, "declaringType") if owner != Ty::Unit => Some(Meta::Type(owner)),
            (Meta::Method { func, .. }, "package") => {
                let file = self.cx.hir.funcs[self.as_written(func).0 as usize].span.file;
                Some(Meta::Package { pkg: self.cx.pkgs.pkg_of(file) })
            }
            (Meta::Type(t), "package") => {
                let (adt, _) = self.cx.hir.adt_of(t)?;
                Some(Meta::Package { pkg: self.cx.adt_pkg[adt.0 as usize] })
            }
            (Meta::Code(code), "function") => self.called(code),
            (Meta::Code(code), "receiver") => {
                let on = callee(&self.code_node(code)?).filter(|c| code.kind == CALL_EXPR && c.kind() == FIELD_EXPR)?;
                Some(Self::code_of(code.func, &on.children().next()?))
            }
            (Meta::Code(code), "type") => Some(Meta::Type(self.code_ty(code))),
            _ => None,
        }
    }

    /// `body.nodes`, `body.calls`, `call.args`, `package.types` and
    /// `package.functions`.
    pub(super) fn code_list(&mut self, base: Meta, name: &str) -> Option<Vec<Meta>> {
        if matches!(base, Meta::Package { .. }) {
            self.reads_beside();
        }
        match (base, name) {
            (Meta::Body { func }, "nodes" | "calls") => Some(self.body_codes(func, name == "calls")),
            (Meta::Code(code), "args") => {
                let list = self.code_node(code).and_then(|n| child(&n, ARG_LIST));
                let given = list.iter().flat_map(|l| l.children()).filter(|a| a.kind() == ARG);
                Some(
                    given
                        .filter_map(|a| a.children().filter(|c| c.kind() != NAME).last())
                        .map(|e| Self::code_of(code.func, &e))
                        .collect(),
                )
            }
            (Meta::Package { pkg }, "types") => {
                let all: Vec<_> = (0..self.cx.hir.adts.len() as u32).map(crate::AdtId).collect();
                let here = all.into_iter().filter(|a| {
                    self.cx.adt_pkg[a.0 as usize] == pkg
                        && self.cx.adt_nodes.contains_key(a)
                        && !self.cx.hir.adts[a.0 as usize].name.starts_with("__")
                });
                let here: Vec<_> = here.collect();
                Some(here.into_iter().map(|a| Meta::Type(self.cx.hir.self_ty(a))).collect())
            }
            (Meta::Package { pkg }, "functions") => {
                let all = (0..self.cx.hir.funcs.len() as u32).map(FuncId);
                let here = all.filter(|f| {
                    let def = &self.cx.hir.funcs[f.0 as usize];
                    def.kind == FuncKind::Free
                        && self.cx.pkgs.pkg_of(def.span.file) == pkg
                        && !def.name.starts_with("__")
                        && !def.name.contains('$')
                        && matches!(self.cx.sources[self.as_written(*f).0 as usize], Source::Fun { .. })
                });
                Some(here.map(|func| Meta::Method { owner: Ty::Unit, func }).collect())
            }
            _ => None,
        }
    }

    /// The members of a body, of what it is made of and of a package that
    /// are data.
    pub(super) fn code_member(&mut self, meta: Meta, name: &SyntaxNode, range: TextRange) -> crate::ExprId {
        let text = name.text().to_string();
        let word = |ck: &mut Self, s: String| ck.alloc(ExprKind::Lit(Lit::Str(s)), Ty::Str, range);
        let yes = |ck: &mut Self, b: bool| ck.alloc(ExprKind::Lit(Lit::Bool(b)), Ty::Bool, range);
        match (meta, text.as_str()) {
            (Meta::Package { pkg }, "name") => {
                let n = self.cx.pkgs.names[pkg].clone();
                return word(self, n);
            }
            (Meta::Code(code), "kind") => {
                let Some(Item::Adt(of)) = self.cx.prelude_item("CodeKind") else { return self.error_expr(range) };
                let shown = kind_name(code.kind).unwrap_or("Operator");
                let variant = self.cx.hir.adts[of.0 as usize].variants.iter().position(|v| v.name == shown);
                let made = ExprKind::Variant { adt: of, variant: variant.unwrap_or(0), fields: Vec::new() };
                return self.alloc(made, Ty::Adt(of), range);
            }
            (Meta::Code(code), "text") => {
                let t = self.code_node(code).map(|n| n.text().to_string().trim().to_string()).unwrap_or_default();
                return word(self, t);
            }
            (Meta::Code(code), "literal") => {
                let t = match self.code_node(code).as_ref().and_then(crate::quote::literal) {
                    Some(crate::quote::Val::Str(s)) => s,
                    _ => String::new(),
                };
                return word(self, t);
            }
            (Meta::Code(code), "name") => {
                let node = self.code_node(code);
                let named = match code.kind {
                    CALL_EXPR => node.as_ref().and_then(callee),
                    _ => node,
                };
                let n = match named {
                    Some(n) if n.kind() == FIELD_EXPR => child(&n, NAME_REF).map(|r| r.text().to_string()),
                    Some(n) if n.kind() == PATH_EXPR => {
                        Some(n.text().to_string().rsplit('.').next().unwrap_or_default().trim().to_string())
                    }
                    Some(n) => crate::collect::name_of(&n)
                        .or_else(|| child(&n, BIND_PAT).as_ref().and_then(crate::collect::name_of))
                        .map(|(s, _)| s),
                    None => None,
                };
                return word(self, n.unwrap_or_default());
            }
            (Meta::Code(code), "hasFunction") => {
                let known = self.called(code).is_some();
                return yes(self, known);
            }
            (Meta::Code(_), "hasReceiver") => {
                let has = self.code_part(meta, "receiver").is_some();
                return yes(self, has);
            }
            (Meta::Code(code), "inLoop" | "inLambda" | "inAsync") => {
                let wanted: &[SyntaxKind] = match text.as_str() {
                    "inLoop" => &[FOR_STMT, WHILE_STMT],
                    "inLambda" => &[LAMBDA],
                    _ => &[ASYNC_EXPR],
                };
                let end = self.body_node(code.func).map(|(_, b)| b);
                let inside = self.code_node(code).is_some_and(|n| {
                    n.ancestors().skip(1).take_while(|a| Some(a) != end.as_ref()).any(|a| wanted.contains(&a.kind()))
                });
                return yes(self, inside);
            }
            _ => {}
        }
        let (what, help) = match meta {
            Meta::Package { .. } => ("a package", "a package gives `name`, `types` and `functions`"),
            Meta::Body { .. } => {
                ("a body", "a body gives `nodes`, its statements and expressions, and `calls`, the calls among them")
            }
            Meta::Code(_) if text == "function" || text == "receiver" => {
                self.error_help(
                    name.text_range(),
                    format!("this code has no `{text}`"),
                    if text == "function" {
                        "ask first with `if c.hasFunction`"
                    } else {
                        "ask first with `if c.hasReceiver`"
                    },
                );
                return self.error_expr(range);
            }
            _ => (
                "a piece of code",
                "it gives `kind`, `text`, `name`, `literal`, `type`, `inLoop`, `inLambda` and `inAsync`, and a call `args`, `hasFunction`, `function`, `hasReceiver` and `receiver`",
            ),
        };
        self.error_help(name.text_range(), format!("{what} has no `{text}` at compile time"), help);
        self.error_expr(range)
    }

    /// Where `m`, of a body or a package, is written.
    pub(super) fn code_location(&self, m: Meta) -> Option<(usize, TextRange)> {
        match m {
            Meta::Code(code) => Some((self.body_node(code.func)?.0, code.range)),
            Meta::Body { func } => {
                let (file, node) = self.body_node(func)?;
                Some((file, node.text_range()))
            }
            _ => None,
        }
    }

    /// What `target` is in the check of a function (13.9): the function,
    /// whose number is what the check is expanded for.
    pub(super) fn checked_function(&mut self, n: u32) -> Option<Meta> {
        if !self.in_check() {
            return None;
        }
        let func = FuncId(n);
        let owner = match self.cx.hir.funcs[func.0 as usize].kind {
            FuncKind::Method { adt, .. } | FuncKind::Static { adt } => self.cx.hir.self_ty(adt),
            FuncKind::Extension { recv, .. } => recv,
            _ => Ty::Unit,
        };
        Some(Meta::Method { owner, func })
    }
}
