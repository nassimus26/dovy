// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `match` and patterns (chapter 8.2).

use super::*;
use crate::conds::{LEAST, MOST};
use crate::{Arm, Pat, PatId, PatKind};

/// The names a pattern binds. Inside the second and later alternatives of
/// `a | b`, `first` holds what the first alternative bound, and each name
/// must reuse its local.
#[derive(Default)]
pub(super) struct Binds {
    list: Vec<(String, LocalId, Ty)>,
    first: Option<Vec<(String, LocalId, Ty)>>,
    /// `...rest` bindings: the rest's local, the list's, and how many
    /// elements the pattern takes from the front and from the back.
    pub(super) rests: Vec<(LocalId, LocalId, usize, usize)>,
}

impl Binds {
    /// The first name the pattern binds.
    pub(super) fn first_bound(&self) -> Option<&(String, LocalId, Ty)> {
        self.list.first()
    }
}

fn is_pattern(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        WILDCARD_PAT
            | LITERAL_PAT
            | RANGE_PAT
            | BIND_PAT
            | TYPE_PAT
            | PATH_PAT
            | CTOR_PAT
            | TUPLE_PAT
            | LIST_PAT
            | OR_PAT
    )
}

impl BodyCk<'_> {
    pub(super) fn match_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let subject = node.children().find(|n| n.kind() != MATCH_ARM_LIST);
        let scrutinee = subject.as_ref().map(|n| self.expr(n, Expect::Infer));
        let sty = scrutinee.map(|e| self.ty(e));
        let mut arms = Vec::new();
        let mut result: Option<Ty> = None;
        let mut bodies = Vec::new();
        let mut has_else = false;
        // Arms whose pattern had an error: left out of the reachability check.
        let mut bad: Vec<usize> = Vec::new();
        // An unguarded `null` arm came before: a binding then gets the `T`.
        let mut null_seen = false;
        // Arms whose body is an empty literal, typed after the others.
        let mut deferred: Vec<(usize, SyntaxNode)> = Vec::new();
        let arm_nodes: Vec<SyntaxNode> = child(node, MATCH_ARM_LIST)
            .map(|l| l.children().filter(|n| n.kind() == MATCH_ARM).collect())
            .unwrap_or_default();
        // `is T` narrows a subject that is a `let` local or a parameter.
        let subject_local = scrutinee.and_then(|e| match *self.kind(e) {
            ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable => Some(l),
            _ => None,
        });
        // The variable matched, while no guard could have changed it.
        let mut subject_var = scrutinee.and_then(|e| match *self.kind(e) {
            ExprKind::Local(l) => Some(l),
            _ => None,
        });
        for arm in &arm_nodes {
            self.scopes.push();
            let narrowed = self.narrow.len();
            let kids: Vec<SyntaxNode> = arm.children().collect();
            let mut next = 0;
            let mut pat = None;
            let mut guard = None;
            let mut tests = Vec::new();
            if token(arm, ELSE_KW).is_some() {
                has_else = true;
                if let Some(t) = sty {
                    pat = Some(self.alloc_pat(PatKind::Wild, t, arm.text_range()));
                }
            } else if let Some(t) = sty {
                if let Some(p) = kids.first().filter(|n| is_pattern(n.kind())) {
                    let errors = self.cx.diags.len();
                    self.arm_tests = Some(Vec::new());
                    let top = self.top_pattern(p, t, null_seen);
                    tests = self.arm_tests.take().unwrap_or_default();
                    if let Some(s) = scrutinee {
                        let t = self.tags_of(s);
                        self.tag_pattern(top, &t);
                    }
                    pat = Some(top);
                    if self.cx.diags.len() > errors {
                        bad.push(arms.len());
                    }
                    next = 1;
                }
                if let (Some(l), Some(p)) = (subject_local, pat)
                    && let PatKind::Type { target, .. } = self.body.pat(p).kind
                {
                    self.narrow.push((l, target));
                }
                if let Some(g) = kids.get(next).filter(|n| n.kind() == MATCH_GUARD) {
                    let start = self.body.exprs.len();
                    guard = g.children().next().map(|e| self.expr(&e, Expect::Ty(Ty::Bool)));
                    next += 1;
                    // The rest of a list is made for the arm's body, and for
                    // its guard too when the guard reads it.
                    let rests: Vec<LocalId> = self.arm_rests.iter().map(|r| r.0).collect();
                    let reads_rest = (start..self.body.exprs.len())
                        .any(|i| matches!(self.body.exprs[i].kind, ExprKind::Local(l) if rests.contains(&l)));
                    if reads_rest && let Some(g) = guard {
                        let span = self.range(g);
                        let all = self.arm_rests.clone();
                        let stmts = self.rest_lets(&all, span);
                        guard = Some(self.alloc(ExprKind::Block { stmts, tail: Some(g) }, Ty::Bool, span));
                    }
                }
                if let Some(p) = pat {
                    let written = guard;
                    guard = self.arm_guard(tests, p, subject_var, written);
                    if written.is_some() && subject_local.is_none() {
                        subject_var = None;
                    }
                }
                if guard.is_none() && pat.is_some_and(|p| self.matches_null(p)) {
                    null_seen = true;
                }
            } else if let Some(c) = kids.first().filter(|n| n.kind() == EXPR_PAT) {
                guard = c.children().next().map(|e| self.expr(&e, Expect::Ty(Ty::Bool)));
                next = 1;
            }
            let rests = std::mem::take(&mut self.arm_rests);
            let body = match kids.get(next) {
                // `[]` or `[:]` before any arm gave the type: typed from the
                // arms after it, once they are checked (it reads no binding).
                Some(b)
                    if matches!(expect, Expect::Infer) && result.is_none() && rests.is_empty() && empty_literal(b) =>
                {
                    deferred.push((arms.len(), b.clone()));
                    self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, b.text_range())
                }
                Some(b) => match expect {
                    Expect::Discard | Expect::Ty(_) => self.expr(b, expect),
                    _ => {
                        let e = match result {
                            Some(t) if t != Ty::Error => self.expr(b, Expect::Hint(t)),
                            _ => self.expr(b, expect),
                        };
                        let t = self.ty(e);
                        match result {
                            _ if t == Ty::Never => {}
                            None => result = Some(t),
                            Some(r) if r == t || r == Ty::Error || t == Ty::Error => {}
                            Some(r) if let Some(u) = self.lub(r, t) => result = Some(u),
                            Some(r) => {
                                let (a, b) = (self.show(r), self.show(t));
                                self.error_help(
                                    self.range(e),
                                    format!("the arms of this `match` have different types: `{a}` and `{b}`"),
                                    "every arm must give a value of the same type",
                                );
                                result = Some(Ty::Error);
                            }
                        }
                        e
                    }
                },
                None => self.error_expr(arm.text_range()),
            };
            let body = if rests.is_empty() {
                body
            } else {
                let span = self.range(body);
                let stmts = self.rest_lets(&rests, span);
                let ty = self.ty(body);
                self.alloc(ExprKind::Block { stmts, tail: Some(body) }, ty, span)
            };
            self.narrow.truncate(narrowed);
            self.scopes.pop();
            bodies.push(body);
            arms.push(Arm { pat, guard, body });
        }
        for (i, b) in deferred {
            let e = match result {
                Some(t) if t != Ty::Error => self.expr(&b, Expect::Hint(t)),
                _ => self.expr(&b, expect),
            };
            if result.is_none() {
                result = Some(self.ty(e));
            }
            bodies[i] = e;
            arms[i].body = e;
        }
        if let (Some(r), Expect::Infer | Expect::Hint(_)) = (result, expect) {
            for b in bodies {
                self.coerce(b, r);
            }
        }
        let all_never = !arms.is_empty() && arms.iter().all(|a| self.ty(a.body) == Ty::Never);
        let ty = match expect {
            _ if all_never => Ty::Never,
            Expect::Discard => Ty::Unit,
            Expect::Ty(t) => t,
            _ => result.unwrap_or(Ty::Never),
        };
        match (scrutinee, sty) {
            (None, _) if !has_else => self.error_help(
                range,
                "a `match` without a subject needs an `else` arm",
                "add `else -> ...` as the last arm",
            ),
            (Some(s), Some(t)) if t != Ty::Error && t != Ty::Never => {
                let mut before: Vec<PatId> = Vec::new();
                for (i, a) in arms.iter().enumerate() {
                    let Some(p) = a.pat else { continue };
                    if bad.contains(&i) {
                        continue;
                    }
                    if !crate::exhaust::reachable(&mut self.cx.hir, &self.body, t, &before, p) {
                        let prange = self.body.pat(p).span.range;
                        self.error_help(
                            prange,
                            "this arm never matches: the arms above it cover every value it would",
                            "remove it, or move it above the arm that covers it",
                        );
                    }
                    if a.guard.is_none() {
                        before.push(p);
                    }
                }
                let rows: Vec<PatId> = arms.iter().filter(|a| a.guard.is_none()).filter_map(|a| a.pat).collect();
                if let Some(missing) = crate::exhaust::missing(&mut self.cx.hir, &self.body, t, &rows) {
                    let srange = self.range(s);
                    match missing {
                        Some(w) => self.error_help(
                            srange,
                            format!("`match` does not handle every case: `{w}` is missing"),
                            "add an arm for it, or end with `else -> ...`",
                        ),
                        None => self.error_help(
                            srange,
                            format!("`match` on `{}` does not handle every value", self.show(t)),
                            "end it with `else -> ...`",
                        ),
                    }
                }
            }
            _ => {}
        }
        self.alloc(ExprKind::Match { scrutinee, arms }, ty, range)
    }

    pub(super) fn alloc_pat(&mut self, kind: PatKind, ty: Ty, range: TextRange) -> PatId {
        let id = PatId(self.body.pats.len() as u32);
        self.body.pats.push(Pat { kind, ty, span: self.span(range) });
        id
    }

    fn matches_null(&self, p: PatId) -> bool {
        match &self.body.pat(p).kind {
            PatKind::Null => true,
            PatKind::Or(alts) => alts.iter().any(|a| self.matches_null(*a)),
            _ => false,
        }
    }

    /// A whole pattern; the names it binds come into scope. After a `null`
    /// arm, a plain name matching a `T?` binds the `T`.
    fn top_pattern(&mut self, node: &SyntaxNode, ty: Ty, null_seen: bool) -> PatId {
        let mut binds = Binds::default();
        let p = match self.cx.hir.inner(ty) {
            Some(inner) if null_seen && node.kind() == BIND_PAT && !self.names_variant(node, inner) => {
                let sub = self.pattern(node, inner, &mut binds);
                self.alloc_pat(PatKind::Some(sub), ty, node.text_range())
            }
            _ => self.pattern(node, ty, &mut binds),
        };
        for (name, l, _) in binds.list {
            self.scopes.add(name, l);
        }
        self.arm_rests = binds.rests;
        p
    }

    /// `node` is a name pattern that names a variant (or looks like one).
    fn names_variant(&self, node: &SyntaxNode, ty: Ty) -> bool {
        let Some((name, _)) = name_of(node) else { return false };
        if name.starts_with(char::is_uppercase) {
            return true;
        }
        let Some(adt) = self.enum_of(self.strip(ty)) else { return false };
        matches!(self.cx.members[adt.0 as usize].get(&name), Some(Member::Variant(_)))
    }

    /// Whether a pattern is an uppercase name that names a type rather
    /// than a variant of `ty`.
    fn names_type(&self, node: &SyntaxNode, ty: Ty) -> bool {
        let Some((name, _)) = name_of(node) else { return false };
        if !name.starts_with(char::is_uppercase) {
            return false;
        }
        if let Some(adt) = self.enum_of(self.strip(ty))
            && self.cx.members[adt.0 as usize].contains_key(&name)
        {
            return false;
        }
        matches!(self.cx.lookup(self.file, &name), Some(Item::Adt(_)))
            || (self.cx.lookup(self.file, &name).is_none() && Ty::primitive(&name).is_some())
    }

    pub(super) fn pattern(&mut self, node: &SyntaxNode, ty: Ty, binds: &mut Binds) -> PatId {
        let range = node.text_range();
        if let Some(inner) = self.cx.hir.inner(ty) {
            let is_null = node.kind() == LITERAL_PAT
                && node.children().next().and_then(|c| c.first_token()).is_some_and(|t| t.kind() == NULL_KW);
            let plain = match node.kind() {
                WILDCARD_PAT | OR_PAT => true,
                // A type test sees the nullable value whole: `is T` holds
                // only when it is not null.
                BIND_PAT if token(node, IS_KW).is_some() || self.names_type(node, inner) => true,
                TYPE_PAT => true,
                BIND_PAT => !self.names_variant(node, inner),
                // `(p)` only groups: `p` decides.
                TUPLE_PAT => {
                    node.children().filter(|n| is_pattern(n.kind())).count() == 1 && token(node, COMMA).is_none()
                }
                _ => false,
            };
            if is_null {
                return self.alloc_pat(PatKind::Null, ty, range);
            }
            if !plain {
                let sub = self.pattern(node, inner, binds);
                return self.alloc_pat(PatKind::Some(sub), ty, range);
            }
        }
        let kind = match node.kind() {
            WILDCARD_PAT => PatKind::Wild,
            OR_PAT => {
                let alts: Vec<SyntaxNode> = node.children().filter(|n| is_pattern(n.kind())).collect();
                let start = binds.list.len();
                let mut out = Vec::new();
                // A name meets a condition when each alternative says so.
                let before = self.met.len();
                let mut common = Vec::new();
                // No guard tests one alternative alone.
                let tests = self.arm_tests.take();
                for (i, alt) in alts.iter().enumerate() {
                    if i == 0 {
                        out.push(self.pattern(alt, ty, binds));
                        common = self.met.split_off(before);
                        continue;
                    }
                    let first = binds.list[start..].to_vec();
                    let mut b = Binds { list: Vec::new(), first: Some(first.clone()), rests: binds.rests.clone() };
                    out.push(self.pattern(alt, ty, &mut b));
                    let met = self.met.split_off(before);
                    common.retain(|m| met.contains(m));
                    for (name, ..) in first.iter().filter(|(n, ..)| !b.list.iter().any(|(m, ..)| m == n)) {
                        self.error_help(
                            alt.text_range(),
                            format!("`{name}` is bound in the first alternative but not in this one"),
                            "every alternative of `|` binds the same names",
                        );
                    }
                }
                self.arm_tests = tests;
                self.met.append(&mut common);
                PatKind::Or(out)
            }
            BIND_PAT => {
                if token(node, IS_KW).is_some() {
                    let target = node.children().find(|n| crate::collect::is_type_node(n.kind()));
                    let Some(target) = target else { return self.alloc_pat(PatKind::Wild, Ty::Error, range) };
                    let (to, cond) = match self.arm_tests {
                        Some(_) => self.cx.resolve_with_cond(self.file, &target, self.self_adt),
                        None => (self.cx.resolve_type(self.file, &target, self.self_adt), None),
                    };
                    if let Some(c) = cond {
                        return self.condition_arm(node, (ty, to, c), binds);
                    }
                    if !self.testable(ty, to, range) {
                        return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                    }
                    let bind = name_of(node).map(|(name, nrange)| match self.bind(name, to, nrange, binds) {
                        PatKind::Bind(l) => Some(l),
                        _ => None,
                    });
                    return self.alloc_pat(PatKind::Type { target: to, bind: bind.flatten() }, ty, range);
                }
                let Some((name, nrange)) = name_of(node) else {
                    return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                };
                // Case decides, never scope: a lowercase name binds; an
                // uppercase one names a variant, constant or type (8.2).
                if !name.starts_with(char::is_uppercase) {
                    return {
                        let kind = self.bind(name, ty, nrange, binds);
                        self.alloc_pat(kind, ty, range)
                    };
                }
                let named = if self.arm_tests.is_some() { self.condition_named_of(&name) } else { None };
                match self.enum_of(ty) {
                    Some(adt) if named.is_none() || self.cx.members[adt.0 as usize].contains_key(&name) => {
                        match self.cx.members[adt.0 as usize].get(&name) {
                            Some(Member::Variant(v)) => PatKind::Variant { adt, variant: *v, fields: Vec::new() },
                            _ => {
                                self.unknown_variant(adt, &name, nrange);
                                PatKind::Wild
                            }
                        }
                    }
                    _ => {
                        match self.cx.lookup(self.file, &name) {
                            Some(Item::Const(f)) => {
                                if let Some(lit) = self.const_pattern(f, &name, ty, nrange) {
                                    return self.alloc_pat(PatKind::Lit(lit), ty, range);
                                }
                            }
                            Some(Item::Adt(id)) => {
                                let to = self.named_type(id, nrange);
                                if to != Ty::Error && self.testable(ty, to, nrange) {
                                    return self.alloc_pat(PatKind::Type { target: to, bind: None }, ty, range);
                                }
                            }
                            None if let Some(to) = Ty::primitive(&name) => {
                                if self.testable(ty, to, nrange) {
                                    return self.alloc_pat(PatKind::Type { target: to, bind: None }, ty, range);
                                }
                            }
                            Some(Item::Alias(id))
                                if {
                                    self.cx.alias_type(id);
                                    self.cx.aliases[id].cond.is_some()
                                } =>
                            {
                                if !self.cx.aliases[id].generics.is_empty() {
                                    self.error_help(
                                        nrange,
                                        format!("`{name}` takes type arguments, so the test names them"),
                                        format!("in a `match` arm: `is {name}<...>`"),
                                    );
                                    return self.alloc_pat(PatKind::Wild, ty, range);
                                }
                                let to = self.cx.alias_type(id);
                                if let Some(c) = self.cx.aliases[id].cond {
                                    let kind = match self.condition_pattern((ty, to, c), nrange) {
                                        Some(kind) => Some(kind),
                                        None => self.arm_condition((ty, to, c), None, nrange),
                                    };
                                    if let Some(kind) = kind {
                                        return self.alloc_pat(kind, ty, range);
                                    }
                                }
                                self.error_help(
                                    nrange,
                                    format!("`{name}` has a condition, which is not checked here yet"),
                                    crate::conds::UNCHECKED,
                                )
                            }
                            Some(Item::Trait(_)) => self.error_help(
                                nrange,
                                format!("`{name}` is a trait: a value is tested for a type, not for a trait"),
                                "test for the types that implement it",
                            ),
                            _ if ty == Ty::Error => {}
                            _ => self.error_help(
                                nrange,
                                format!("`{name}` is not a variant, constant or type of `{}`", self.show(ty)),
                                "a name that binds the value starts with a lowercase letter",
                            ),
                        }
                        PatKind::Wild
                    }
                }
            }
            LITERAL_PAT => match node.children().next().and_then(|c| self.pattern_lit(&c, ty)) {
                Some(lit) => PatKind::Lit(lit),
                None => PatKind::Wild,
            },
            RANGE_PAT => {
                let Some(op) = token(node, DOT2).or_else(|| token(node, DOT2_LT)) else {
                    return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                };
                let inclusive = op.kind() == DOT2;
                let at = op.text_range().start();
                let lo_node = node.children().find(|c| c.text_range().end() <= at);
                let hi_node = node.children().find(|c| c.text_range().start() >= at);
                // The ends of the type stand for a bound that is not written.
                let (min, max) = match ty {
                    Ty::Int(t) => (Lit::Int(t.min()), Lit::Int(t.max())),
                    Ty::Char => (Lit::Char('\0'), Lit::Char(char::MAX)),
                    _ => {
                        if ty != Ty::Error {
                            self.error(range, "a range pattern needs integers or characters");
                        }
                        return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                    }
                };
                if lo_node.is_none() && hi_node.is_none() {
                    return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                }
                let lo = match &lo_node {
                    Some(c) => self.pattern_lit(c, ty),
                    None => Some(min),
                };
                let (hi, inclusive) = match &hi_node {
                    Some(c) => (self.pattern_lit(c, ty), inclusive),
                    None if inclusive => (Some(max), true),
                    None => {
                        self.error_help(
                            range,
                            "`..<` needs an upper bound",
                            "write `..` for a range with no upper bound",
                        );
                        (None, true)
                    }
                };
                match (lo, hi) {
                    (Some(lo), Some(hi)) => {
                        let empty = match (&lo, &hi) {
                            (Lit::Int(a), Lit::Int(b)) => a > b || (!inclusive && a == b),
                            (Lit::Char(a), Lit::Char(b)) => a > b || (!inclusive && a == b),
                            _ => {
                                if ty != Ty::Error {
                                    self.error(range, "a range pattern needs integers or characters");
                                }
                                return self.alloc_pat(PatKind::Wild, Ty::Error, range);
                            }
                        };
                        if empty {
                            self.error(range, "this range is empty, so the arm never matches");
                        }
                        PatKind::Range { lo, hi, inclusive }
                    }
                    _ => PatKind::Wild,
                }
            }
            PATH_PAT | CTOR_PAT => return self.ctor_pattern(node, ty, binds),
            TUPLE_PAT => {
                let inner: Vec<SyntaxNode> = node.children().filter(|n| is_pattern(n.kind())).collect();
                if inner.len() == 1 && token(node, COMMA).is_none() {
                    return self.pattern(&inner[0], ty, binds);
                }
                self.tuple_pattern(node, ty, binds)
            }
            LIST_PAT => return self.list_pattern(node, ty, binds),
            TYPE_PAT => {
                let target = node.children().find(|n| crate::collect::is_type_node(n.kind()));
                let (to, cond) = match target {
                    Some(t) if self.arm_tests.is_some() => self.cx.resolve_with_cond(self.file, &t, self.self_adt),
                    Some(t) => (self.cx.resolve_type(self.file, &t, self.self_adt), None),
                    None => (Ty::Error, None),
                };
                if let Some(c) = cond {
                    return self.condition_arm(node, (ty, to, c), binds);
                }
                if to != Ty::Error && self.testable(ty, to, range) {
                    PatKind::Type { target: to, bind: None }
                } else {
                    PatKind::Wild
                }
            }
            _ => PatKind::Wild,
        };
        self.alloc_pat(kind, ty, range)
    }

    /// The condition of the alias `name`, when it has one and no type
    /// parameters.
    fn condition_named_of(&mut self, name: &str) -> Option<u32> {
        let Some(Item::Alias(id)) = self.cx.lookup(self.file, name) else { return None };
        self.cx.alias_type(id);
        self.cx.aliases[id].cond.filter(|_| self.cx.aliases[id].generics.is_empty())
    }

    /// `is Sorted ->` or `ys is Sorted ->`, a condition `c` of the type
    /// `to`, in the arm of a value of the type `ty`.
    fn condition_arm(&mut self, node: &SyntaxNode, (ty, to, c): (Ty, Ty, u32), binds: &mut Binds) -> PatId {
        let range = node.text_range();
        if let Some(inner) = self.cx.hir.inner(ty) {
            let sub = self.condition_arm(node, (inner, to, c), binds);
            return self.alloc_pat(PatKind::Some(sub), ty, range);
        }
        let bound = match name_of(node) {
            Some((name, nrange)) => match self.bind(name, to, nrange, binds) {
                PatKind::Bind(l) => Some(l),
                _ => return self.alloc_pat(PatKind::Wild, ty, range),
            },
            None => None,
        };
        let ranges = if bound.is_none() { self.condition_pattern((ty, to, c), range) } else { None };
        let kind = ranges.or_else(|| self.arm_condition((ty, to, c), bound, range)).unwrap_or(PatKind::Wild);
        self.alloc_pat(kind, ty, range)
    }

    /// `Port ->` in a `match` of an integer: the ranges of its condition.
    fn condition_pattern(&mut self, (ty, to, c): (Ty, Ty, u32), range: TextRange) -> Option<PatKind> {
        let cond = self.cx.hir.conds[c as usize].clone();
        let Ty::Int(t) = to else { return None };
        if !cond.opaque.is_empty() || !cond.sums.is_empty() {
            return None;
        }
        if !self.condition_fits(ty, to, c, range) {
            return Some(PatKind::Wild);
        }
        let mut parts = Vec::new();
        for &(lo, hi) in &cond.set.0 {
            // An open end is the type's own.
            let lo = if lo <= LEAST { t.min() } else { lo.max(t.min()) };
            let hi = if hi >= MOST { t.max() } else { hi.min(t.max()) };
            let kind = match lo.cmp(&hi) {
                std::cmp::Ordering::Greater => continue,
                std::cmp::Ordering::Equal => PatKind::Lit(Lit::Int(lo)),
                std::cmp::Ordering::Less => PatKind::Range { lo: Lit::Int(lo), hi: Lit::Int(hi), inclusive: true },
            };
            parts.push(self.alloc_pat(kind, ty, range));
        }
        Some(match parts.as_slice() {
            [one] => self.body.pat(*one).kind.clone(),
            _ => PatKind::Or(parts),
        })
    }

    fn enum_of(&self, ty: Ty) -> Option<AdtId> {
        match ty {
            t if let Some((id, _)) = self.cx.hir.adt_of(t)
                && self.cx.hir.adts[id.0 as usize].kind == AdtKind::Enum =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    fn unknown_variant(&mut self, adt: AdtId, name: &str, range: TextRange) {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let adt_name = def.name.clone();
        let help = closest(name, def.variants.iter().map(|v| v.name.as_str())).map(|s| format!("did you mean `{s}`?"));
        self.cx.error(self.file, range, format!("`{name}` is not a variant of `{adt_name}`"), help);
    }

    fn bind(&mut self, name: String, ty: Ty, range: TextRange, binds: &mut Binds) -> PatKind {
        if binds.list.iter().any(|(n, ..)| *n == name) {
            self.error(range, format!("`{name}` is bound twice in this pattern"));
            return PatKind::Wild;
        }
        let local = match &binds.first {
            Some(first) => match first.iter().find(|(n, ..)| *n == name) {
                Some((_, l, t)) => {
                    if !fits(ty, *t) && !fits(*t, ty) {
                        let (a, b) = (self.show(ty), self.show(*t));
                        self.error(range, format!("`{name}` is a `{a}` here and a `{b}` in the first alternative"));
                    }
                    *l
                }
                None => {
                    self.error_help(
                        range,
                        format!("`{name}` is not bound in the first alternative"),
                        "every alternative of `|` binds the same names",
                    );
                    return PatKind::Wild;
                }
            },
            None => {
                let id = LocalId(self.body.locals.len() as u32);
                self.body.locals.push(LocalDef {
                    name: name.clone(),
                    ty,
                    mutable: false,
                    is_self: false,
                    boxed: false,
                    inout: false,
                    def: Some(range),
                });
                id
            }
        };
        binds.list.push((name, local, ty));
        PatKind::Bind(local)
    }

    /// `[]`, `[only]`, `[first, ...rest]`, `[...init, last]`.
    fn list_pattern(&mut self, node: &SyntaxNode, ty: Ty, binds: &mut Binds) -> PatId {
        let range = node.text_range();
        let elem = match self.cx.hir.adt_of(self.strip(ty)) {
            Some((a, args)) if Some(a) == self.cx.hir.list => args[0],
            _ => {
                if ty != Ty::Error {
                    let shown = self.show(ty);
                    self.error(range, format!("a list pattern matches a `List`, and this value is {}", a(&shown)));
                }
                for c in node.children().filter(|n| is_pattern(n.kind())) {
                    self.pattern(&c, Ty::Error, binds);
                }
                return self.alloc_pat(PatKind::Wild, Ty::Error, range);
            }
        };
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut rest: Option<(Option<(String, TextRange)>, TextRange)> = None;
        for c in node.children() {
            if c.kind() == REST_PAT {
                if rest.is_some() {
                    self.error(c.text_range(), "a list pattern has at most one `...`");
                    continue;
                }
                rest = Some((name_of(&c), c.text_range()));
            } else if is_pattern(c.kind()) {
                let p = self.pattern(&c, elem, binds);
                if rest.is_some() { after.push(p) } else { before.push(p) }
            }
        }
        let mut whole = None;
        if let Some((Some((name, nrange)), _)) = &rest {
            if binds.first.is_some() {
                // A later alternative of `|`: the rest is the first
                // alternative's, cut from the same places of the list.
                if let PatKind::Bind(r) = self.bind(name.clone(), ty, *nrange, binds) {
                    match binds.rests.iter().find(|x| x.0 == r).copied() {
                        Some((_, w, front, back)) if front == before.len() && back == after.len() => whole = Some(w),
                        Some(_) => self.error_help(
                            *nrange,
                            format!("`...{name}` leaves out other elements here than in the first alternative"),
                            "give each alternative as many elements before and after the `...`",
                        ),
                        None => self.error(*nrange, format!("`{name}` is not a `...` in the first alternative")),
                    }
                }
            } else if let PatKind::Bind(r) = self.bind(name.clone(), ty, *nrange, binds) {
                let l = LocalId(self.body.locals.len() as u32);
                self.body.locals.push(LocalDef {
                    name: String::new(),
                    ty,
                    mutable: false,
                    is_self: false,
                    boxed: false,
                    inout: false,
                    def: None,
                });
                whole = Some(l);
                binds.rests.push((r, l, before.len(), after.len()));
            }
        }
        let kind = PatKind::List { before, after, rest: rest.is_some(), whole };
        self.alloc_pat(kind, ty, range)
    }

    /// The statement that gives each `...rest` of an arm its list.
    pub(super) fn rest_lets(&mut self, rests: &[(LocalId, LocalId, usize, usize)], span: TextRange) -> Vec<Stmt> {
        let Some(f) = self.cx.hir.sublist else { return Vec::new() };
        rests
            .iter()
            .map(|&(r, whole, front, back)| {
                let ty = self.body.locals[r.0 as usize].ty;
                let list = self.alloc(ExprKind::Local(whole), ty, span);
                let front = self.alloc(ExprKind::Lit(Lit::Int(front as i128)), Ty::Int(IntTy::I64), span);
                let back = self.alloc(ExprKind::Lit(Lit::Int(back as i128)), Ty::Int(IntTy::I64), span);
                let elem = match self.cx.hir.adt_of(ty) {
                    Some((_, args)) => args[0],
                    None => Ty::Error,
                };
                let call = self.alloc(
                    ExprKind::Call {
                        func: f,
                        receiver: None,
                        args: vec![(0, list), (1, front), (2, back)],
                        defaults: Vec::new(),
                        targs: vec![elem],
                    },
                    ty,
                    span,
                );
                Stmt::Let { local: r, init: Some(call) }
            })
            .collect()
    }

    /// The value of a literal in a pattern, checked against the type matched.
    fn pattern_lit(&mut self, node: &SyntaxNode, ty: Ty) -> Option<Lit> {
        // A constant, as the bound of a range: its value (8.2).
        if node.kind() == PATH {
            let segs: Vec<SyntaxNode> = node.children().filter(|n| n.kind() == NAME_REF).collect();
            if let [seg] = segs.as_slice() {
                let name = seg.text().to_string();
                if let Some(Item::Const(f)) = self.cx.lookup(self.file, &name) {
                    return self.const_pattern(f, &name, ty, seg.text_range());
                }
            }
        }
        let e = self.expr(node, Expect::Hint(ty));
        let got = self.ty(e);
        let lit = match self.kind(e) {
            ExprKind::Lit(l) => l.clone(),
            ExprKind::Interp(_) => {
                self.error(node.text_range(), "a pattern cannot interpolate");
                return None;
            }
            _ => return None,
        };
        if !fits(got, ty) {
            let (g, w) = (self.show(got), self.show(ty));
            self.error(
                node.text_range(),
                format!("this pattern is {}, but the value matched is {}", a(g.as_str()), a(w.as_str())),
            );
            return None;
        }
        Some(lit)
    }

    /// `Circle(r)`, `Shape.Empty`, `Point(0, y)`.
    fn ctor_pattern(&mut self, node: &SyntaxNode, ty: Ty, binds: &mut Binds) -> PatId {
        let range = node.text_range();
        let segs: Vec<(String, TextRange)> = child(node, PATH)
            .map(|p| {
                p.children().filter(|n| n.kind() == NAME_REF).map(|n| (n.text().to_string(), n.text_range())).collect()
            })
            .unwrap_or_default();
        let field_nodes: Vec<SyntaxNode> = node.children().filter(|n| n.kind() == FIELD_PAT).collect();
        let target = self.resolve_ctor(&segs, ty);
        let Some((adt, variant)) = target else {
            // Check the fields anyway, so their names are bound.
            for f in &field_nodes {
                if let Some(p) = f.children().find(|n| is_pattern(n.kind())) {
                    self.pattern(&p, Ty::Error, binds);
                }
            }
            return self.alloc_pat(PatKind::Wild, Ty::Error, range);
        };
        super::note_fields(self.cx, adt);
        let def = &self.cx.hir.adts[adt.0 as usize];
        let (cname, fields, named) = match variant {
            Some(v) => {
                let vd = &def.variants[v];
                (vd.name.clone(), vd.fields.iter().map(|f| (f.name.clone(), f.ty)).collect::<Vec<_>>(), vd.named)
            }
            None => (def.name.clone(), def.fields.iter().map(|f| (f.name.clone(), f.ty)).collect(), true),
        };
        // A class is taken apart by the fields its constructor's header
        // declares, in their order (8.2).
        let header: Option<Vec<usize>> = (variant.is_none() && def.kind == AdtKind::Class).then(|| {
            let ctor = &self.cx.hir.funcs[def.ctor.0 as usize];
            ctor.params.iter().filter_map(|p| def.fields.iter().position(|f| f.name == p.name)).collect()
        });
        let fields: Vec<(String, Ty)> = match &header {
            Some(h) => h.iter().map(|&i| fields[i].clone()).collect(),
            None => fields,
        };
        let subst = self.cx.hir.adt_subst(ty);
        let fields: Vec<(String, Ty)> = fields.into_iter().map(|(n, t)| (n, self.cx.hir.subst(t, &subst))).collect();
        let mut out: Vec<(usize, PatId)> = Vec::new();
        let mut seen_named = false;
        let mut positional = 0;
        for f in &field_nodes {
            let Some(p) = f.children().find(|n| is_pattern(n.kind())) else { continue };
            let index = match name_of(f) {
                Some((n, nrange)) => {
                    seen_named = true;
                    if !named {
                        self.error(nrange, format!("the fields of `{cname}` have no names; match them in order"));
                        self.pattern(&p, Ty::Error, binds);
                        continue;
                    }
                    match fields.iter().position(|(fname, _)| *fname == n) {
                        Some(i) => i,
                        None => {
                            let help = closest(&n, fields.iter().map(|(f, _)| f.as_str()))
                                .map(|s| format!("did you mean `{s}`?"));
                            self.cx.error(self.file, nrange, format!("`{cname}` has no field `{n}`"), help);
                            self.pattern(&p, Ty::Error, binds);
                            continue;
                        }
                    }
                }
                None => {
                    if seen_named {
                        self.error(f.text_range(), "fields by position come before fields by name");
                        self.pattern(&p, Ty::Error, binds);
                        continue;
                    }
                    positional += 1;
                    if positional > fields.len() {
                        self.pattern(&p, Ty::Error, binds);
                        continue;
                    }
                    positional - 1
                }
            };
            let sub = self.pattern(&p, fields[index].1, binds);
            let fname = fields[index].0.clone();
            let index = match &header {
                Some(h) => {
                    // `_` does not read the field.
                    if p.kind() != WILDCARD_PAT {
                        self.check_vis(adt, &fname, f.text_range());
                    }
                    h[index]
                }
                None => index,
            };
            if out.iter().any(|(i, _)| *i == index) {
                self.error(f.text_range(), format!("`{fname}` is matched twice"));
                continue;
            }
            self.part_meets(sub, adt, variant, index);
            out.push((index, sub));
        }
        let given_all = seen_named || field_nodes.is_empty() || positional == fields.len();
        if !given_all {
            let n = fields.len();
            let s = if n == 1 { "" } else { "s" };
            let help = if named && n > 0 {
                format!(
                    "match the fields you need by name, as in `{cname}({} = x)`, or use `_` for the others",
                    fields[0].0
                )
            } else {
                "use `_` for the fields you do not need".to_string()
            };
            self.error_help(range, format!("`{cname}` has {n} field{s}, and this pattern gives {positional}"), help);
        }
        let kind = match variant {
            Some(variant) => PatKind::Variant { adt, variant, fields: out },
            None => PatKind::Fields { adt, fields: out },
        };
        self.alloc_pat(kind, ty, range)
    }

    /// What `segs` names in a pattern matching a `ty`: a variant, or (with
    /// `None`) the value type itself.
    fn resolve_ctor(&mut self, segs: &[(String, TextRange)], ty: Ty) -> Option<(AdtId, Option<usize>)> {
        match segs {
            [(name, range)] => {
                if let Some(adt) = self.enum_of(ty)
                    && let Some(Member::Variant(v)) = self.cx.members[adt.0 as usize].get(name).copied()
                {
                    return Some((adt, Some(v)));
                }
                match self.cx.lookup_scoped(self.file, name, self.self_adt) {
                    Some(Item::Adt(id)) => {
                        let kind = self.cx.hir.adts[id.0 as usize].kind;
                        if self.cx.hir.adt_of(ty).map(|(a, _)| a) != Some(id) {
                            self.pattern_mismatch(ty, id, *range);
                            None
                        } else if matches!(kind, AdtKind::Value | AdtKind::Class) {
                            Some((id, None))
                        } else {
                            self.error_help(*range, format!("`{name}` is an enum"), "match one of its variants");
                            None
                        }
                    }
                    _ => {
                        match self.enum_of(ty) {
                            Some(adt) => self.unknown_variant(adt, name, *range),
                            None if ty != Ty::Error => {
                                self.error(*range, format!("cannot find `{name}`"));
                            }
                            None => {}
                        }
                        None
                    }
                }
            }
            [(pname, prange), (tname, trange), (vname, vrange)] if self.cx.pkgs.alias(self.file, pname).is_some() => {
                let pkg = self.cx.pkgs.alias(self.file, pname)?;
                let Some(Item::Adt(id)) = self.cx.qualified_item(self.file, pkg, tname, *trange) else {
                    return None;
                };
                self.variant_of(ty, id, (tname, prange.cover(*trange)), (vname, *vrange))
            }
            // `Outer.Inner.Variant` (4.6), and deeper.
            [(oname, orange), (second, _), .., (vname, vrange)]
                if let Some(outer @ (Item::Adt(_) | Item::Trait(_))) =
                    self.cx.lookup_scoped(self.file, oname, self.self_adt)
                    && self.cx.nested_of(outer, second).is_some() =>
            {
                let mut at = outer;
                for (name, range) in &segs[1..segs.len() - 1] {
                    at = self.cx.nested_item_path(self.file, at, name, *range, self.self_adt)?;
                }
                let Item::Adt(id) = at else { return None };
                let (tname, trange) = &segs[segs.len() - 2];
                self.variant_of(ty, id, (tname, orange.cover(*trange)), (vname, *vrange))
            }
            [(tname, trange), (vname, vrange)] => {
                let Some(Item::Adt(id)) = self.cx.lookup_scoped(self.file, tname, self.self_adt) else {
                    self.error(*trange, format!("cannot find the type `{tname}`"));
                    return None;
                };
                self.variant_of(ty, id, (tname, *trange), (vname, *vrange))
            }
            [] => None,
            [.., (_, last)] => {
                self.not_yet(*last, "a path to a type in another module");
                None
            }
        }
    }

    /// The variant `vname` of `id`, the type a pattern names, which must
    /// be the type matched.
    fn variant_of(
        &mut self,
        ty: Ty,
        id: AdtId,
        (tname, trange): (&str, TextRange),
        (vname, vrange): (&str, TextRange),
    ) -> Option<(AdtId, Option<usize>)> {
        let Some(Member::Variant(v)) = self.cx.members[id.0 as usize].get(vname).copied() else {
            if self.cx.hir.adts[id.0 as usize].kind == AdtKind::Enum {
                self.unknown_variant(id, vname, vrange);
            } else {
                self.error(vrange, format!("`{tname}` is not an enum, so `{vname}` is not a variant"));
            }
            return None;
        };
        if self.cx.hir.adt_of(ty).map(|(a, _)| a) != Some(id) {
            self.pattern_mismatch(ty, id, trange.cover(vrange));
            return None;
        }
        Some((id, Some(v)))
    }

    fn pattern_mismatch(&mut self, ty: Ty, found: AdtId, range: TextRange) {
        if ty != Ty::Error {
            let (g, w) = (self.show(Ty::Adt(found)), self.show(ty));
            self.error(range, format!("this pattern is {}, but the value matched is {}", a(g.as_str()), a(w.as_str())));
        }
    }
}

impl BodyCk<'_> {
    /// `let (x, y) = ...`, `let Point(px, py) = ...` and the pattern of a
    /// `for`: the names `node` binds, each set from its part of `src`. The
    /// pattern must always match (chapter 3.1).
    pub(super) fn let_pattern(&mut self, node: &SyntaxNode, ty: Ty, src: LocalId, mutable: bool) -> Vec<Stmt> {
        let mut binds = Binds::default();
        let before = self.met.len();
        let p = self.pattern(node, ty, &mut binds);
        if mutable {
            // A `var` is of the base type: it may take any value of it.
            self.met.truncate(before);
        }
        for (name, l, _) in binds.list {
            if self.scopes.in_last(&name) {
                let range =
                    self.body.pats.iter().find(|q| matches!(q.kind, PatKind::Bind(b) if b == l)).map(|q| q.span.range);
                self.error_help(
                    range.unwrap_or(node.text_range()),
                    format!("`{name}` is already declared in this block"),
                    "give it another name",
                );
            }
            self.body.locals[l.0 as usize].mutable = mutable;
            self.scopes.add(name, l);
        }
        let mut out = Vec::new();
        if let Some(range) = self.refutable(p) {
            self.error_help(
                range,
                "this pattern can fail to match, and a binding needs one that always does",
                "test it with `if x is ...` or `match`",
            );
            return out;
        }
        self.bind_parts(p, src, &mut Vec::new(), &mut out);
        self.tag_lets(&out);
        out
    }

    /// Where `p` can fail to match, if it can.
    fn refutable(&self, p: PatId) -> Option<TextRange> {
        let pat = self.body.pat(p);
        match &pat.kind {
            PatKind::Wild | PatKind::Bind(_) => None,
            PatKind::Fields { fields, .. } => fields.iter().find_map(|(_, f)| self.refutable(*f)),
            _ if pat.ty == Ty::Error => None,
            _ => Some(pat.span.range),
        }
    }

    fn bind_parts(&mut self, p: PatId, src: LocalId, path: &mut Vec<(usize, Ty)>, out: &mut Vec<Stmt>) {
        let pat = self.body.pat(p).clone();
        match pat.kind {
            PatKind::Bind(local) => {
                let init = self.place(src, path, pat.span.range);
                out.push(Stmt::Let { local, init: Some(init) });
            }
            PatKind::Fields { fields, .. } => {
                for (i, f) in fields {
                    let ty = self.body.pat(f).ty;
                    path.push((i, ty));
                    self.bind_parts(f, src, path, out);
                    path.pop();
                }
            }
            _ => {}
        }
    }

    /// `(a, b)` in a pattern: the elements of a tuple, or the fields of a
    /// value in order.
    fn tuple_pattern(&mut self, node: &SyntaxNode, ty: Ty, binds: &mut Binds) -> PatKind {
        let range = node.text_range();
        let inner: Vec<SyntaxNode> = node.children().filter(|n| is_pattern(n.kind())).collect();
        let parts = self.parts_of(ty);
        let Some((adt, fields)) = parts else {
            if ty != Ty::Error {
                let shown = self.show(ty);
                let class =
                    self.cx.hir.adt_of(ty).filter(|(a, _)| self.cx.hir.adts[a.0 as usize].kind == AdtKind::Class);
                let help = match class {
                    Some((a, _)) => format!(
                        "a class is taken apart by its header fields with `@Data` on `{}`",
                        self.cx.hir.adts[a.0 as usize].name
                    ),
                    None => "a tuple pattern matches a tuple or a value, by position".to_string(),
                };
                self.error_help(range, format!("`{shown}` cannot be taken apart into {} parts", inner.len()), help);
            }
            for p in &inner {
                self.pattern(p, Ty::Error, binds);
            }
            return PatKind::Wild;
        };
        if fields.len() != inner.len() {
            let shown = self.show(ty);
            let n = fields.len();
            let s = if n == 1 { "" } else { "s" };
            self.error_help(
                range,
                format!("`{shown}` has {n} part{s}, and this pattern gives {}", inner.len()),
                "use `_` for the parts you do not need",
            );
            for p in &inner {
                self.pattern(p, Ty::Error, binds);
            }
            return PatKind::Wild;
        }
        super::note_fields(self.cx, adt);
        let mut out = Vec::new();
        for (i, p) in inner.iter().enumerate() {
            let sub = self.pattern(p, fields[i], binds);
            self.part_meets(sub, adt, None, i);
            out.push((i, sub));
        }
        PatKind::Fields { adt, fields: out }
    }

    /// The name that `p` binds to the field `index` meets the condition of
    /// the field's type (32.2).
    fn part_meets(&mut self, p: PatId, adt: AdtId, variant: Option<usize>, index: usize) {
        let PatKind::Bind(l) = self.body.pat(p).kind else { return };
        let def = &self.cx.hir.adts[adt.0 as usize];
        let fields = variant.map_or(&def.fields, |v| &def.variants[v].fields);
        if let Some(c) = fields.get(index).and_then(|f| f.cond) {
            self.meets(l, c);
        }
    }

    /// The parts a tuple pattern takes apart: a tuple's elements, a value's
    /// fields, or the header fields of a `@Data` class.
    fn parts_of(&mut self, ty: Ty) -> Option<(AdtId, Vec<Ty>)> {
        let (adt, args) = self.cx.hir.adt_of(ty)?;
        // `let (r, g, b) = rgb` on an `Array<u8, 3>`.
        if Some(adt) == self.cx.hir.array {
            return match args[1] {
                Ty::Size(n) => Some((adt, vec![args[0]; n as usize])),
                _ => None,
            };
        }
        let def = &self.cx.hir.adts[adt.0 as usize];
        let indexes: Vec<usize> = match def.kind {
            AdtKind::Value => (0..def.fields.len()).collect(),
            AdtKind::Class if self.cx.hir.builtin_on(crate::Annotated::Adt(adt), "Data").is_some() => {
                self.cx.hir.eq_fields(adt)
            }
            _ => return None,
        };
        if indexes.iter().enumerate().any(|(i, f)| i != *f) {
            return None;
        }
        let subst = self.cx.hir.adt_subst(ty);
        let tys = indexes
            .iter()
            .map(|i| {
                let raw = self.cx.hir.adts[adt.0 as usize].fields[*i].ty;
                self.cx.hir.subst(raw, &subst)
            })
            .collect();
        Some((adt, tys))
    }
}
