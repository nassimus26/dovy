// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Calls on a `Remote<T>` (chapter 29.5): `remote.m(a, b)` is checked
//! against `T.m` and becomes `cluster.invokeRemote<T, R>(remote, "m",
//! [cluster.encodeArg(a), cluster.encodeArg(b)])`, a
//! `Result<R, RemoteError>`.

use super::infer::Infer;
use super::*;
use crate::collect::Item;
use crate::{Arm, Pat, PatId, PatKind};

impl BodyCk<'_> {
    /// The object type `T` of `ty` when it is the cluster's `Remote<T>`.
    pub(super) fn remote_target(&self, ty: Ty) -> Option<Ty> {
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster")?;
        let Some(Item::Adt(remote)) = self.cx.pkgs.items[pkg].get("Remote").copied() else { return None };
        match self.cx.hir.adt_of(ty) {
            Some((a, args)) if a == remote && args.len() == 1 => Some(args[0]),
            _ => None,
        }
    }

    /// `recv.name(args)` where `recv` is a `Remote<T>` and `name` is not a
    /// member of `Remote` itself.
    pub(super) fn remote_call(
        &mut self,
        recv: ExprId,
        target: Ty,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
    ) -> ExprId {
        if target == Ty::Error {
            return self.error_expr(range);
        }
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster");
        let items = pkg.map(|p| &self.cx.pkgs.items[p]);
        let (Some(Item::Func(invoke)), Some(Item::Func(invoke_unit)), Some(Item::Func(encode)), Some(Item::Adt(error))) = (
            items.and_then(|i| i.get("invokeRemote").copied()),
            items.and_then(|i| i.get("invokeRemoteUnit").copied()),
            items.and_then(|i| i.get("encodeArg").copied()),
            items.and_then(|i| i.get("RemoteError").copied()),
        ) else {
            return self.error_expr(range);
        };
        let shown = self.show(target);
        let Some((adt, _)) = self.cx.hir.adt_of(target) else {
            self.error(name_range, format!("`{shown}` cannot be published, so it has no remote methods"));
            return self.error_expr(range);
        };
        if !self.cx.members[adt.0 as usize].contains_key("__remoteCall") {
            self.error_help(
                name_range,
                format!("`{shown}` is not published, so `{name}` cannot be called on it remotely"),
                "declare it as a `shared class` without type parameters, in a file that imports `cluster`",
            );
            return self.error_expr(range);
        }
        if !self.cx.members[adt.0 as usize].contains_key(name) {
            self.error(name_range, format!("`{shown}` has no method `{name}`"));
            return self.error_expr(range);
        }
        let f = match crate::derive::remote_method(self.cx, adt, name) {
            Ok(f) => f,
            Err(why) => {
                self.error_help(
                    name_range,
                    format!("`{name}` of `{shown}` cannot be called remotely: {why}"),
                    "a remote call reaches public methods whose parameters and result can cross machines (29.3)",
                );
                return self.error_expr(range);
            }
        };
        let def = &self.cx.hir.funcs[f.0 as usize];
        let params: Vec<(String, Ty, bool)> = def.params.iter().map(|p| (p.name.clone(), p.ty, false)).collect();
        let ret = def.ret;
        let inout = vec![false; params.len()];
        let mut inf = Infer::new(&[]);
        let Some(mut written) = self.match_args(name, &params, args, range, &mut inf, &inout) else {
            return self.error_expr(range);
        };
        written.sort_by_key(|(i, _)| *i);
        let mut encoded = Vec::new();
        for (i, e) in written {
            let pt = params[i].1;
            let call = match self.expand(encode, &[pt], range) {
                Some(Some(x)) => ExprKind::Call {
                    func: x,
                    receiver: None,
                    args: vec![(0, e)],
                    defaults: Vec::new(),
                    targs: Vec::new(),
                },
                Some(None) => return self.error_expr(range),
                None => ExprKind::Call {
                    func: encode,
                    receiver: None,
                    args: vec![(0, e)],
                    defaults: Vec::new(),
                    targs: vec![pt],
                },
            };
            let bytes = self.cx.hir.funcs[encode.0 as usize].ret;
            encoded.push(self.alloc(call, bytes, range));
        }
        let Some(list) = self.cx.hir.list else { return self.error_expr(range) };
        let bytes = self.cx.hir.funcs[encode.0 as usize].ret;
        let list_ty = self.cx.hir.app(list, vec![bytes]);
        let list = self.alloc(ExprKind::ListLit(encoded), list_ty, range);
        let method = self.alloc(ExprKind::Lit(Lit::Str(name.to_string())), Ty::Str, range);
        let Some(result) = self.cx.hir.result else { return self.error_expr(range) };
        let ty = self.cx.hir.app(result, vec![ret, Ty::Adt(error)]);
        let args = vec![(0, recv), (1, method), (2, list)];
        // Nothing to decode from a method that returns nothing.
        let (invoke, targs) = if ret == Ty::Unit { (invoke_unit, vec![target]) } else { (invoke, vec![target, ret]) };
        let call = match self.expand(invoke, &targs, range) {
            Some(Some(x)) => ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func: invoke, receiver: None, args, defaults: Vec::new(), targs },
        };
        self.alloc(call, ty, range)
    }
}

impl BodyCk<'_> {
    /// Whether `ty` is the cluster's `Cluster`.
    pub(super) fn is_cluster(&self, ty: Ty) -> bool {
        let Some(pkg) = self.cx.pkgs.names.iter().position(|n| n == "std.cluster") else { return false };
        let Some(Item::Adt(c)) = self.cx.pkgs.items[pkg].get("Cluster").copied() else { return false };
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| a == c)
    }

    /// `on.run(node) { body }` (chapter 29.4): the block becomes an entry
    /// point of its own, the same on every node of the build, that decodes
    /// what the block captures, runs it and encodes its value; the call
    /// sends the captured values to `node` and parks until the reply, a
    /// `Result<T, RemoteError>`.
    /// `lazy let key = ContextKey<T>()` in a program that uses the cluster
    /// (chapter 29.4): a key of a transferable `T`, declared outside the
    /// standard library, goes with remote tasks under its package and
    /// name, as `cluster.travelling<T>(name)` makes it.
    pub(super) fn travelling_key(&mut self, root: ExprId, expr: &SyntaxNode, init: FuncId) -> ExprId {
        let Some(&pkg) = self.cx.pkgs.file_pkg.get(self.file) else { return root };
        if pkg == self.cx.pkgs.prelude || self.cx.pkgs.names[pkg].starts_with("std.") {
            return root;
        }
        let text = expr.text().to_string();
        let text = text.trim();
        if !(text.starts_with("ContextKey<") && text.ends_with(">()")) {
            return root;
        }
        let ty = self.ty(root);
        let (Some(Item::Adt(key)), Some((adt, targs))) = (self.cx.prelude_item("ContextKey"), self.cx.hir.adt_of(ty))
        else {
            return root;
        };
        let Some(&t) = targs.first() else { return root };
        if adt != key || !crate::derive::transferable(&self.cx.hir, t) {
            return root;
        }
        let Some(cluster) = self.cx.pkgs.names.iter().position(|n| n == "std.cluster") else { return root };
        let Some(Item::Func(travelling)) = self.cx.pkgs.items[cluster].get("travelling").copied() else {
            return root;
        };
        let name = self.cx.hir.funcs[init.0 as usize].name.trim_end_matches(".init").to_string();
        let range = self.body.exprs[root.0 as usize].span.range;
        let lit = self.alloc(ExprKind::Lit(Lit::Str(format!("{}.{name}", self.cx.pkgs.names[pkg]))), Ty::Str, range);
        let kind = match self.expand(travelling, &[t], range) {
            Some(Some(x)) => ExprKind::Call {
                func: x,
                receiver: None,
                args: vec![(0, lit)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            Some(None) => return root,
            None => ExprKind::Call {
                func: travelling,
                receiver: None,
                args: vec![(0, lit)],
                defaults: Vec::new(),
                targs: vec![t],
            },
        };
        self.alloc(kind, ty, range)
    }

    /// `scope.spawn(on = placement) { body }` (chapter 29.4): the remote
    /// task of `Cluster.spawnIn`, sent by the node the caller runs on
    /// (`cluster.here()`, or the node the program joined) and owned by
    /// `scope`.
    pub(super) fn spawn_placed(
        &mut self,
        scope: ExprId,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster");
        let items = pkg.map(|p| &self.cx.pkgs.items[p]);
        let (Some(Item::Func(node)), Some(Item::Adt(cluster))) =
            (items.and_then(|i| i.get("placingNode").copied()), items.and_then(|i| i.get("Cluster").copied()))
        else {
            self.error_help(
                name_range,
                "`spawn(on = ...)` starts a remote task, which needs the `cluster` package",
                "add `import cluster` to this file",
            );
            return self.error_expr(range);
        };
        let Some(Member::Method(f)) = self.cx.members[cluster.0 as usize].get("spawnIn").copied() else {
            return self.error_expr(range);
        };
        let ty = self.cx.hir.funcs[node.0 as usize].ret;
        let recv = self.alloc(
            ExprKind::Call { func: node, receiver: None, args: Vec::new(), defaults: Vec::new(), targs: Vec::new() },
            ty,
            range,
        );
        self.placed_scope = Some(scope);
        let out = self.remote_task(recv, f, name_range, args, range, expect);
        self.placed_scope = None;
        out
    }

    pub(super) fn remote_task(
        &mut self,
        recv: ExprId,
        f: FuncId,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let placed = self.placed_scope.take();
        let written = self.extra_arg.clone();
        let reported = self.cx.diags.len();
        let call = self.finish_call(f, Some(recv), args, range, expect);
        if self.cx.diags.len() > reported {
            return self.error_expr(range);
        }
        let ExprKind::Call { args: cargs, .. } = self.kind(call).clone() else { return call };
        // `run` and `spawn` take the node, `race` the nodes, `parMap` the
        // items and the placement; the block comes last.
        let method = self.cx.hir.funcs[f.0 as usize].name.rsplit('.').next().unwrap_or("").to_string();
        let mapped = method == "parMap";
        let last = if mapped { 2 } else { 1 };
        let given: Vec<ExprId> = (0..last).filter_map(|k| cargs.iter().find(|(i, _)| *i == k).map(|x| x.1)).collect();
        let (true, Some(mut block)) = (given.len() == last, cargs.iter().find(|(i, _)| *i == last).map(|x| x.1)) else {
            return call;
        };
        while let ExprKind::Lift(e) | ExprKind::Upcast(e) = self.kind(block) {
            block = *e;
        }
        let (Some(text), ExprKind::Lambda { params, captures, .. }) = (written, self.kind(block).clone()) else {
            self.error_help(
                name_range,
                "the work of a remote task is written at the call",
                "give it as a trailing block: `on.run(node) { ... }`",
            );
            return self.error_expr(range);
        };
        if params.len() != usize::from(mapped) {
            let want = if mapped {
                "a `parMap` block takes one parameter, the item"
            } else {
                "a remote task's block takes no parameters"
            };
            self.error(text.text_range(), want);
            return self.error_expr(range);
        }
        // `spawn` starts the task and lets its value go.
        let detached = method == "spawn" || method == "spawnIn";
        let Some((block_params, block_ret)) = self.cx.hir.fn_of(self.ty(block)).map(|(p, r)| (p.to_vec(), r)) else {
            return self.error_expr(range);
        };
        let item = block_params.first().copied();
        let ret = if detached { Ty::Unit } else { block_ret };
        if ret == Ty::Error || block_ret == Ty::Error {
            return self.error_expr(range);
        }
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster");
        let items = pkg.map(|p| &self.cx.pkgs.items[p]);
        let (
            Some(Item::Func(run)),
            Some(Item::Func(run_unit)),
            Some(Item::Func(spawn)),
            Some(Item::Func(encode)),
            Some(Item::Func(par_map)),
            Some(Item::Func(race)),
        ) = (
            items.and_then(|i| i.get("runRemote").copied()),
            items.and_then(|i| i.get("runRemoteUnit").copied()),
            items.and_then(|i| i.get("spawnRemote").copied()),
            items.and_then(|i| i.get("encodeArg").copied()),
            items.and_then(|i| i.get("parMapRemote").copied()),
            items.and_then(|i| i.get("raceRemote").copied()),
        )
        else {
            return self.error_expr(range);
        };
        let Some(Item::Func(spawn_placed)) = items.and_then(|i| i.get("spawnPlaced").copied()) else {
            return self.error_expr(range);
        };
        let Some(bind) = crate::web::alias(self.cx, self.file, "std.cluster") else {
            self.error_help(
                range,
                "a remote task needs the `cluster` package itself",
                "add `import cluster` to this file",
            );
            return self.error_expr(range);
        };
        let mut ok = true;
        let mut decls = String::new();
        let mut sent = Vec::new();
        for (i, c) in captures.iter().enumerate() {
            let local = self.body.locals[c.0 as usize].clone();
            if local.is_self || !crate::derive::transferable(&self.cx.hir, local.ty) {
                let what = if local.is_self { "`self`".to_string() } else { format!("`{}`", local.name) };
                self.error_help(
                    text.text_range(),
                    format!("a remote task cannot capture {what}: its type cannot cross machines"),
                    "a remote task copies what it captures to the other node: capture values of the types of 29.3",
                );
                ok = false;
                continue;
            }
            if local.mutable {
                self.error_help(
                    text.text_range(),
                    format!("a remote task cannot capture `{}`, a `var`", local.name),
                    format!(
                        "the task gets a copy, which the `var` would not follow: `let copy = {}` first",
                        local.name
                    ),
                );
                ok = false;
                continue;
            }
            let t = self.show(local.ty);
            decls.push_str(&format!("    let {}: {t} = {bind}.decodeArg<{t}>(__args[{i}])?\n", local.name));
            sent.push((*c, local.ty));
        }
        if let Some(t) = item
            && !crate::derive::transferable(&self.cx.hir, t)
        {
            let shown = self.show(t);
            self.error_help(
                text.text_range(),
                format!("a `parMap` across machines cannot send `{shown}` items: they cannot cross machines"),
                "map over values of the types of 29.3",
            );
            ok = false;
        }
        if !crate::derive::transferable(&self.cx.hir, ret) {
            let shown = self.show(ret);
            self.error_help(
                text.text_range(),
                format!("a remote task cannot return `{shown}`: it cannot cross machines"),
                "return a value of the types of 29.3",
            );
            ok = false;
        }
        if !ok {
            return self.error_expr(range);
        }
        let key = format!("t{}", self.cx.remote_tasks.len());
        let r = self.show(ret);
        let n = sent.len();
        let r = if detached { self.show(block_ret) } else { r };
        // A `parMap` task gets its item after the captured values.
        let (sig, call_body, takes) = match item {
            Some(t) => {
                let t = self.show(t);
                (format!("({t}) -> {r}"), format!("__body({bind}.decodeArg<{t}>(__args[{n}])?)"), n + 1)
            }
            None => (format!("() -> {r}"), "__body()".to_string(), n),
        };
        let finish = if ret == Ty::Unit {
            format!("    _ = {call_body}\n    return Ok(Bytes.empty())\n")
        } else {
            format!("    return Ok({bind}.encodeArg({call_body}))\n")
        };
        let source = format!(
            "fun __remoteTask_{key}(__args: List<Bytes>): Result<Bytes, String> {{\n    if __args.count != {takes} {{\n        return Err(\"incompatible: the task takes {takes} values\")\n    }}\n{decls}    let __body: {sig} = {}\n{finish}}}\n",
            text.text()
        );
        let parse = dovy_syntax::parse(&source);
        let Some(decl) = parse.tree().decls().find(|d| d.kind() == dovy_syntax::SyntaxKind::FUN_DECL) else {
            return self.error_expr(range);
        };
        let scope = std::mem::take(&mut self.cx.scope);
        let entry = crate::collect::fun_signature(
            self.cx,
            self.file,
            &decl,
            format!("__remoteTask_{key}"),
            crate::FuncKind::Free,
            None,
            false,
        );
        self.cx.scope = scope;
        let Some(entry) = entry else { return self.error_expr(range) };
        self.cx.sources[entry.0 as usize] =
            crate::collect::Source::Generated { file: self.file, node: decl, at: range };
        self.cx.hir.funcs[entry.0 as usize].span.range = range;
        self.cx.remote_tasks.push((key.clone(), entry));
        let captured = sent.iter().map(|(c, t)| (self.body.locals[c.0 as usize].name.clone(), *t)).collect();
        let span = crate::Span { file: self.file, range };
        self.cx.hir.remote_tasks.push(crate::RemoteTask { key: key.clone(), entry, captures: captured, ret, span });
        let before = self.cx.diags.len();
        super::ensure_body(self.cx, entry);
        if self.cx.diags.len() > before {
            return self.error_expr(range);
        }
        // The caller's side: the captured values, encoded.
        let bytes = self.cx.hir.funcs[encode.0 as usize].ret;
        let mut encoded = Vec::new();
        for (c, ty) in sent {
            let e = self.alloc(ExprKind::Local(c), ty, range);
            let call = match self.expand(encode, &[ty], range) {
                Some(Some(x)) => ExprKind::Call {
                    func: x,
                    receiver: None,
                    args: vec![(0, e)],
                    defaults: Vec::new(),
                    targs: Vec::new(),
                },
                Some(None) => return self.error_expr(range),
                None => ExprKind::Call {
                    func: encode,
                    receiver: None,
                    args: vec![(0, e)],
                    defaults: Vec::new(),
                    targs: vec![ty],
                },
            };
            encoded.push(self.alloc(call, bytes, range));
        }
        let Some(list) = self.cx.hir.list else { return self.error_expr(range) };
        let list_ty = self.cx.hir.app(list, vec![bytes]);
        let list = self.alloc(ExprKind::ListLit(encoded), list_ty, range);
        let key = self.alloc(ExprKind::Lit(Lit::Str(key)), Ty::Str, range);
        let ty = self.ty(call);
        let mut args = vec![(0, recv)];
        for (k, e) in given.iter().enumerate() {
            args.push((k + 1, *e));
        }
        args.push((args.len(), key));
        args.push((args.len(), list));
        if let Some(scope) = placed {
            args.push((args.len(), scope));
        }
        let (func, targs) = if placed.is_some() {
            (spawn_placed, Vec::new())
        } else if let Some(t) = item {
            (par_map, vec![t, ret])
        } else if method == "race" {
            (race, vec![ret])
        } else if detached {
            (spawn, Vec::new())
        } else if ret == Ty::Unit {
            (run_unit, Vec::new())
        } else {
            (run, vec![ret])
        };
        let kind = match self.expand(func, &targs, range) {
            Some(Some(x)) => ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs },
        };
        self.alloc(kind, ty, range)
    }
}

/// The body of `cluster.runTask`, which runs a remote task sent to this
/// node by its key: an arm for each entry point made in the build, before
/// the arm that answers `gone`.
pub(crate) fn remote_dispatch(cx: &mut crate::collect::Cx) {
    let Some(pkg) = cx.pkgs.names.iter().position(|n| n == "std.cluster") else { return };
    // `cluster.buildManifest()` gives the build's manifest (29.8), which
    // nodes compare before they call each other.
    if let Some(Item::Func(m)) = cx.pkgs.items[pkg].get("buildManifest").copied() {
        let text = crate::manifest::cluster_manifest(&cx.hir);
        if let Some(body) = cx.hir.funcs[m.0 as usize].body.as_mut() {
            for e in &mut body.exprs {
                if let ExprKind::Lit(Lit::Str(s)) = &mut e.kind
                    && s.is_empty()
                {
                    *s = text.clone();
                }
            }
        }
    }
    if cx.remote_tasks.is_empty() {
        return;
    }
    let Some(Item::Func(run)) = cx.pkgs.items[pkg].get("runTask").copied() else { return };
    let tasks = cx.remote_tasks.clone();
    let result_ty = cx.hir.funcs[run.0 as usize].ret;
    let Some(body) = cx.hir.funcs[run.0 as usize].body.as_mut() else { return };
    let (Some(&args), Some(root)) = (body.params.get(1), body.root) else { return };
    // The `match id { ... }` the body ends with.
    let mut at = root;
    loop {
        match &body.exprs[at.0 as usize].kind {
            ExprKind::Match { .. } => break,
            ExprKind::Block { tail: Some(t), .. } => at = *t,
            ExprKind::Return(Some(e)) => at = *e,
            _ => return,
        }
    }
    let span = body.exprs[at.0 as usize].span;
    let args_ty = body.locals[args.0 as usize].ty;
    let mut arms = Vec::new();
    for (key, f) in tasks {
        let pat = PatId(body.pats.len() as u32);
        body.pats.push(Pat { kind: PatKind::Lit(Lit::Str(key)), ty: Ty::Str, span });
        let a = ExprId(body.exprs.len() as u32);
        body.exprs.push(Expr { kind: ExprKind::Local(args), ty: args_ty, span });
        let call = ExprId(body.exprs.len() as u32);
        body.exprs.push(Expr {
            kind: ExprKind::Call {
                func: f,
                receiver: None,
                args: vec![(0, a)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            ty: result_ty,
            span,
        });
        arms.push(Arm { pat: Some(pat), guard: None, body: call });
    }
    if let ExprKind::Match { arms: existing, .. } = &mut body.exprs[at.0 as usize].kind {
        arms.append(existing);
        *existing = arms;
    }
}
