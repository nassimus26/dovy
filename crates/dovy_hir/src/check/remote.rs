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

    /// Whether `ty` is `Workers`, whose tasks are compiled as the
    /// cluster's (chapter 23.5).
    pub(super) fn is_workers(&self, ty: Ty) -> bool {
        let Some(pkg) = self.cx.pkgs.names.iter().position(|n| n == "std.workers") else { return false };
        let Some(Item::Adt(c)) = self.cx.pkgs.items[pkg].get("Workers").copied() else { return false };
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| a == c)
    }

    /// `on.run(node) { body }` (chapter 29.4): the block becomes an entry
    /// point of its own, the same on every node of the build, that decodes
    /// what the block captures, runs it and encodes its value; the call
    /// sends the captured values to `node` and parks until the reply, a
    /// `Result<T, RemoteError>`.
    /// `lazy let key = ContextKey<T>()`: the key learns the name it is
    /// declared under, for `require` to say (chapter 11.9).
    fn name_key(&mut self, root: ExprId, init: FuncId) {
        let ExprKind::Call { func, receiver: None, args, .. } = &self.body.expr(root).kind else { return };
        let def = &self.cx.hir.funcs[func.0 as usize];
        if !args.is_empty() || def.params.last().is_none_or(|p| p.name != "name") {
            return;
        }
        let (at, range) = (def.params.len() - 1, self.body.expr(root).span.range);
        let name = self.cx.hir.funcs[init.0 as usize].name.trim_end_matches(".init").to_string();
        let lit = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        if let ExprKind::Call { args, defaults, .. } = &mut self.body.exprs[root.0 as usize].kind {
            args.push((at, lit));
            defaults.retain(|d| *d != at);
        }
    }

    /// `lazy let key = ContextKey<T>()` in a program that uses the cluster
    /// (chapter 29.4): a key of a transferable `T`, declared outside the
    /// standard library, goes with remote tasks under its package and
    /// name, as `cluster.travelling<T>(name)` makes it.
    pub(super) fn travelling_key(&mut self, root: ExprId, expr: &SyntaxNode, init: FuncId) -> ExprId {
        let Some(&pkg) = self.cx.pkgs.file_pkg.get(self.file) else { return root };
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
        if adt != key {
            return root;
        }
        self.name_key(root, init);
        if pkg == self.cx.pkgs.prelude
            || self.cx.pkgs.names[pkg].starts_with("std.")
            || !crate::derive::transferable(&self.cx.hir, t)
        {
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
        // items and the placement; the block comes last. Those of `Workers`
        // take neither node nor placement.
        let method = self.cx.hir.funcs[f.0 as usize].name.rsplit('.').next().unwrap_or("").to_string();
        let mapped = method == "parMap";
        let worker = self.is_workers(self.ty(recv));
        let (home, import, example, what) = if worker {
            (WORKERS, "workers", "pool.run { ... }", "a worker's task")
        } else {
            (CLUSTER, "cluster", "on.run(node) { ... }", "a remote task")
        };
        let last = usize::from(mapped) + usize::from(!worker);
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
                format!("the work of {what} is written at the call"),
                format!("give it as a trailing block: `{example}`"),
            );
            return self.error_expr(range);
        };
        if params.len() != usize::from(mapped) {
            let want = if mapped {
                "a `parMap` block takes one parameter, the item".to_string()
            } else {
                format!("the block of {what} takes no parameters")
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
        // The function of the package that sends the task.
        let sender = match method.as_str() {
            _ if placed.is_some() => "spawnPlaced",
            _ if detached => "spawnRemote",
            "race" => "raceRemote",
            _ if mapped => "parMapRemote",
            _ if ret == Ty::Unit => "runRemoteUnit",
            _ => "runRemote",
        };
        let pkg = self.cx.pkgs.names.iter().position(|n| n == home);
        let items = pkg.map(|p| &self.cx.pkgs.items[p]);
        let (Some(Item::Func(func)), Some(Item::Func(encode))) =
            (items.and_then(|i| i.get(sender).copied()), items.and_then(|i| i.get("encodeArg").copied()))
        else {
            return self.error_expr(range);
        };
        let Some(bind) = crate::web::alias(self.cx, self.file, home) else {
            self.error_help(
                range,
                format!("{what} needs the `{import}` package itself"),
                format!("add `import {import}` to this file"),
            );
            return self.error_expr(range);
        };
        let (mut ok, decls, sent) = self.task_captures(&text, &captures, &bind, worker);
        if let Some(t) = item
            && !crate::derive::transferable(&self.cx.hir, t)
        {
            let shown = self.show(t);
            self.error_help(
                text.text_range(),
                if worker {
                    format!("a `parMap` on workers cannot send `{shown}` items: they cannot be copied to a worker")
                } else {
                    format!("a `parMap` across machines cannot send `{shown}` items: they cannot cross machines")
                },
                "map over values of the types of 29.3",
            );
            ok = false;
        }
        if !crate::derive::transferable(&self.cx.hir, ret) {
            let shown = self.show(ret);
            self.error_help(
                text.text_range(),
                format!("{what} cannot return `{shown}`: it cannot {}", crossing(worker)),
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
        let Some(entry) = self.task_entry(home, &key, &source, &sent, ret, range) else {
            return self.error_expr(range);
        };
        _ = entry;
        let Some(list) = self.encoded_captures(encode, sent, range) else { return self.error_expr(range) };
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
        let targs = match sender {
            "parMapRemote" => vec![item.unwrap_or(Ty::Unit), ret],
            "raceRemote" | "runRemote" => vec![ret],
            _ => Vec::new(),
        };
        let kind = match self.expand(func, &targs, range) {
            Some(Some(x)) => ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs },
        };
        self.alloc(kind, ty, range)
    }
}

impl BodyCk<'_> {
    /// The values a remote block captures: the lines of its entry point
    /// that decode them, and the locals to send. Reports captures that
    /// cannot cross machines or are `var`s.
    fn task_captures(
        &mut self,
        text: &SyntaxNode,
        captures: &[LocalId],
        bind: &str,
        worker: bool,
    ) -> (bool, String, Vec<(LocalId, Ty)>) {
        let what = if worker { "a worker's task" } else { "a remote task" };
        let mut ok = true;
        let mut decls = String::new();
        let mut sent = Vec::new();
        for (i, c) in captures.iter().enumerate() {
            let local = self.body.locals[c.0 as usize].clone();
            if local.is_self || !crate::derive::transferable(&self.cx.hir, local.ty) {
                let name = if local.is_self { "`self`".to_string() } else { format!("`{}`", local.name) };
                let place = if worker { "worker" } else { "other node" };
                self.error_help(
                    text.text_range(),
                    format!("{what} cannot capture {name}: its type cannot {}", crossing(worker)),
                    format!("{what} copies what it captures to the {place}: capture values of the types of 29.3"),
                );
                ok = false;
                continue;
            }
            if local.mutable {
                self.error_help(
                    text.text_range(),
                    format!("{what} cannot capture `{}`, a `var`", local.name),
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
        (ok, decls, sent)
    }

    /// Declares and checks the entry point `__remoteTask_{key}` written in
    /// `source`, the same on every node of the build.
    fn task_entry(
        &mut self,
        home: &'static str,
        key: &str,
        source: &str,
        sent: &[(LocalId, Ty)],
        ret: Ty,
        range: TextRange,
    ) -> Option<FuncId> {
        let parse = dovy_syntax::parse(source);
        let decl = parse.tree().decls().find(|d| d.kind() == dovy_syntax::SyntaxKind::FUN_DECL)?;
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
        let entry = entry?;
        self.cx.sources[entry.0 as usize] =
            crate::collect::Source::Generated { file: self.file, node: decl, at: range };
        self.cx.hir.funcs[entry.0 as usize].span.range = range;
        self.cx.remote_tasks.push((home, key.to_string(), entry));
        let captured = sent.iter().map(|(c, t)| (self.body.locals[c.0 as usize].name.clone(), *t)).collect();
        let span = crate::Span { file: self.file, range };
        // Other builds of a cluster compare its tasks; a worker is of this one.
        if home == CLUSTER {
            let key = key.to_string();
            self.cx.hir.remote_tasks.push(crate::RemoteTask { key, entry, captures: captured, ret, span });
        }
        let before = self.cx.diags.len();
        super::ensure_body(self.cx, entry);
        if self.cx.diags.len() > before {
            return None;
        }
        Some(entry)
    }

    /// The caller's side of a remote block: its captured values, encoded,
    /// as a `List<Bytes>`.
    fn encoded_captures(&mut self, encode: FuncId, sent: Vec<(LocalId, Ty)>, range: TextRange) -> Option<ExprId> {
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
                Some(None) => return None,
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
        let list = self.cx.hir.list?;
        let list_ty = self.cx.hir.app(list, vec![bytes]);
        Some(self.alloc(ExprKind::ListLit(encoded), list_ty, range))
    }

    /// Whether `ty` is the cluster's `Distributed<T>`.
    pub(super) fn is_distributed(&self, ty: Ty) -> bool {
        self.is_cluster_adt(ty, "Distributed")
    }

    /// Whether `ty` is the type `name` of the `cluster` package.
    pub(super) fn is_cluster_adt(&self, ty: Ty, name: &str) -> bool {
        let Some(c) = self.cluster_adt(name) else { return false };
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| a == c)
    }

    fn cluster_adt(&self, name: &str) -> Option<crate::AdtId> {
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster")?;
        match self.cx.pkgs.items[pkg].get(name).copied() {
            Some(Item::Adt(c)) => Some(c),
            _ => None,
        }
    }

    /// `d.collect()` and `d.count()` of a distributed collection: calls of
    /// `collectRemote` and `countRemote`, free functions, which may decode
    /// the elements of a type parameter where a method cannot.
    pub(super) fn distributed_terminal(
        &mut self,
        recv: ExprId,
        f: FuncId,
        method: &str,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let reported = self.cx.diags.len();
        let call = self.finish_call(f, Some(recv), args, range, expect);
        if self.cx.diags.len() > reported {
            return self.error_expr(range);
        }
        let Some(elem) = self.cx.hir.adt_of(self.ty(recv)).and_then(|(_, a)| a.first().copied()) else {
            return self.error_expr(range);
        };
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster");
        let name = match method {
            "count" => "countRemote",
            "join" => "joinRemote",
            "leftJoin" => "leftJoinRemote",
            "fullJoin" => "fullJoinRemote",
            _ => "collectRemote",
        };
        let Some(Item::Func(func)) = pkg.and_then(|p| self.cx.pkgs.items[p].get(name).copied()) else {
            return self.error_expr(range);
        };
        let ty = self.ty(call);
        let mut args = vec![(0, recv)];
        let mut targs = vec![elem];
        // `left.join(right)` on `KeyedDistributed<K, A>` and `<K, B>`.
        if matches!(method, "join" | "leftJoin" | "fullJoin") {
            let ExprKind::Call { args: cargs, .. } = self.kind(call).clone() else { return call };
            let Some(right) = cargs.iter().find(|(i, _)| *i == 0).map(|x| x.1) else { return call };
            let recv_args = self.cx.hir.adt_of(self.ty(recv)).map(|(_, a)| a.to_vec()).unwrap_or_default();
            let right_args = self.cx.hir.adt_of(self.ty(right)).map(|(_, a)| a.to_vec()).unwrap_or_default();
            let ([k, a], [_, b]) = (recv_args.as_slice(), right_args.as_slice()) else { return self.error_expr(range) };
            let (k, a, b) = (*k, *a, *b);
            targs = vec![k, a, b];
            args.push((1, right));
            // One entry point buckets both sides and pairs the buckets,
            // told apart by a mode (`joinStep`).
            let Some(bind) = crate::web::alias(self.cx, self.file, "std.cluster") else {
                self.error_help(
                    range,
                    "a distributed join needs the `cluster` package itself",
                    "add `import cluster` to this file",
                );
                return self.error_expr(range);
            };
            let mut shown = Vec::new();
            for t in [k, a, b] {
                let mut s = self.show(t);
                for name in ["Group", "Keyed", "Joined"] {
                    s = qualify(&s, name, &bind);
                }
                shown.push(s);
            }
            let key = format!("t{}", self.cx.remote_tasks.len());
            let source = format!(
                "fun __remoteTask_{key}(__args: List<Bytes>): Result<Bytes, String> = {bind}.{method}Step<{}, {}, {}>(__args)\n",
                shown[0], shown[1], shown[2]
            );
            let pkg_items = pkg.map(|p| &self.cx.pkgs.items[p]);
            let Some(Item::Func(encode)) = pkg_items.and_then(|i| i.get("encodeArg").copied()) else {
                return self.error_expr(range);
            };
            let bytes = self.cx.hir.funcs[encode.0 as usize].ret;
            if self.task_entry(CLUSTER, &key, &source, &[], bytes, range).is_none() {
                return self.error_expr(range);
            }
            let lit = self.alloc(ExprKind::Lit(Lit::Str(key)), Ty::Str, range);
            args.push((2, lit));
        }
        let kind = match self.expand(func, &targs, range) {
            Some(Some(x)) => ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs },
        };
        self.alloc(kind, ty, range)
    }

    /// A stage of a distributed collection (chapter 29.10), such as
    /// `d.map { ... }`: the block becomes an entry point of the build that
    /// decodes a partition and the captured values, runs the stage over
    /// the partition as on a list and encodes the result; the call adds
    /// the entry point and the captured values to the job. Whether the
    /// stage is free of effects, so that a lost partition may run again,
    /// is written in after the effects pass.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn distributed_stage(
        &mut self,
        recv: ExprId,
        f: FuncId,
        method: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let written = self.extra_arg.clone();
        let reported = self.cx.diags.len();
        let call = self.finish_call(f, Some(recv), args, range, expect);
        if self.cx.diags.len() > reported {
            return self.error_expr(range);
        }
        let ExprKind::Call { args: cargs, .. } = self.kind(call).clone() else { return call };
        let Some(mut block) = cargs.iter().find(|(i, _)| *i == 0).map(|x| x.1) else { return call };
        let given = block;
        while let ExprKind::Lift(e) | ExprKind::Upcast(e) = self.kind(block) {
            block = *e;
        }
        let (Some(text), ExprKind::Lambda { captures, .. }) = (written, self.kind(block).clone()) else {
            self.error_help(
                name_range,
                format!("the work of a distributed `{method}` is written at the call"),
                format!("give it as a trailing block: `.{method} {{ ... }}`"),
            );
            return self.error_expr(range);
        };
        let Some(elem) = self.cx.hir.adt_of(self.ty(recv)).and_then(|(_, a)| a.first().copied()) else {
            return self.error_expr(range);
        };
        let Some((_, block_ret)) = self.cx.hir.fn_of(self.ty(block)).map(|(p, r)| (p.to_vec(), r)) else {
            return self.error_expr(range);
        };
        if block_ret == Ty::Error || elem == Ty::Error {
            return self.error_expr(range);
        }
        let pkg = self.cx.pkgs.names.iter().position(|n| n == "std.cluster");
        let items = pkg.map(|p| &self.cx.pkgs.items[p]);
        let fun = |n: &str| match items.and_then(|i| i.get(n).copied()) {
            Some(Item::Func(f)) => Some(f),
            _ => None,
        };
        let (Some(encode), Some(stage), Some(group), Some(reduce), Some(sort), Some(keyed)) = (
            fun("encodeArg"),
            fun("stageRemote"),
            fun("groupRemote"),
            fun("reduceRemote"),
            fun("sortRemote"),
            fun("keyRemote"),
        ) else {
            return self.error_expr(range);
        };
        let Some(bind) = crate::web::alias(self.cx, self.file, "std.cluster") else {
            self.error_help(
                range,
                "a distributed stage needs the `cluster` package itself",
                "add `import cluster` to this file",
            );
            return self.error_expr(range);
        };
        let (mut ok, decls, sent) = self.task_captures(&text, &captures, &bind, false);
        // What crosses machines: the elements, and what the block gives.
        let out = match method {
            "map" => Some(block_ret),
            "flatMap" => self.cx.hir.adt_of(block_ret).and_then(|(_, a)| a.first().copied()),
            "groupBy" | "keyBy" => Some(block_ret),
            _ => Some(elem),
        };
        let Some(out) = out else { return self.error_expr(range) };
        for t in [elem, out] {
            if !crate::derive::transferable(&self.cx.hir, t) {
                let shown = self.show(t);
                self.error_help(
                    text.text_range(),
                    format!("a distributed collection cannot send `{shown}` values: they cannot cross machines"),
                    "work on values of the types of 29.3",
                );
                ok = false;
                break;
            }
        }
        if !ok {
            return self.error_expr(range);
        }
        let key = format!("t{}", self.cx.remote_tasks.len());
        let elem_here = elem;
        // A `map`, `filter` or `flatMap` on another one runs with it in one
        // pass over the partition: one entry point for both, taking the
        // captured values of each, so the partition is not encoded and
        // decoded between them.
        let mut recv = recv;
        let mut elem = elem;
        let mut sent = sent;
        let mut decls = decls;
        let mut chain = String::new();
        let mut ops = Vec::new();
        let fusing = matches!(method, "map" | "filter" | "flatMap");
        if fusing {
            let mut inner = recv;
            while let ExprKind::Lift(e) | ExprKind::Upcast(e) = self.kind(inner) {
                inner = *e;
            }
            if let Some(f) = self.fusable.get(&inner).cloned() {
                let clash = sent.iter().any(|(c, _)| {
                    let name = &self.body.locals[c.0 as usize].name;
                    f.sent.iter().any(|(d, _)| d != c && &self.body.locals[d.0 as usize].name == name)
                });
                if !clash {
                    let mut all = f.sent.clone();
                    for x in &sent {
                        if !all.iter().any(|(d, _)| d == &x.0) {
                            all.push(*x);
                        }
                    }
                    decls = String::new();
                    for (i, (c, ty)) in all.iter().enumerate() {
                        let t = self.show(*ty);
                        let name = self.body.locals[c.0 as usize].name.clone();
                        decls.push_str(&format!("    let {name}: {t} = {bind}.decodeArg<{t}>(__args[{i}])?\n"));
                    }
                    sent = all;
                    recv = f.recv;
                    elem = f.elem;
                    ops = f.ops.clone();
                    for op in &f.ops {
                        chain.push_str(op);
                    }
                }
            }
        }
        let n = sent.len();
        let body = text.text();
        let step = match method {
            "map" => format!(".map({body})"),
            "filter" => format!(".filter({body})"),
            "flatMap" => format!(".flatMap({body})"),
            _ => String::new(),
        };
        if fusing {
            ops.push(step.clone());
        }
        // The values the stages make (`Group`, `Keyed`, `Joined`) are written
        // through the package where this file does not import them by name.
        let t = {
            let mut t = self.show(elem);
            for name in ["Group", "Keyed", "Joined"] {
                let named = self.cx.pkgs.imports[self.file]
                    .iter()
                    .any(|i| matches!(i.kind, crate::packages::ImportKind::Name) && i.bind == name);
                if !named {
                    t = qualify(&t, name, &bind);
                }
            }
            t
        };
        let op = match method {
            "map" | "filter" | "flatMap" => format!("__part{chain}{step}"),
            "groupBy" => format!("{bind}.bucketGroups(__part, {body}, __count)"),
            "keyBy" => format!("{bind}.keyPart(__part, {body})"),
            _ => format!("{bind}.oneOrNone(__part.reduce({body}))"),
        };
        // `groupBy` buckets: it takes the number of buckets after the
        // partition.
        let (takes, count) = if method == "groupBy" {
            (n + 2, format!("    let __count = {bind}.decodeArg<Int>(__args[{}])?\n", n + 1))
        } else {
            (n + 1, String::new())
        };
        let k_shown = {
            let mut k = self.show(block_ret);
            for name in ["Group", "Keyed", "Joined"] {
                k = qualify(&k, name, &bind);
            }
            k
        };
        // `sortBy` has one entry point for each of its works, told apart by
        // a mode after the captured values (`sortStep`).
        let source = if method == "sortBy" {
            format!(
                "fun __remoteTask_{key}(__args: List<Bytes>): Result<Bytes, String> {{\n    if __args.count <= {n} {{\n        return Err(\"incompatible: the sort takes a mode\")\n    }}\n{decls}    return {bind}.sortStep<{t}, {k_shown}>(__args.drop({n}), {body})\n}}\n"
            )
        } else {
            format!(
                "fun __remoteTask_{key}(__args: List<Bytes>): Result<Bytes, String> {{\n    if __args.count != {takes} {{\n        return Err(\"incompatible: the stage takes {takes} values\")\n    }}\n{decls}    let __part = {bind}.decodeArg<List<{t}>>(__args[{n}])?\n{count}    let __out = {op}\n    return Ok({bind}.encodeArg(__out))\n}}\n"
            )
        };
        // The element type of what the entry point gives.
        let sent_elem = match method {
            "reduce" | "sortBy" | "filter" => elem_here,
            "keyBy" => match self.cluster_adt("Keyed") {
                Some(k) => self.cx.hir.app(k, vec![block_ret, elem]),
                None => return self.error_expr(range),
            },
            _ => self.cx.hir.adt_of(self.ty(call)).and_then(|(_, a)| a.first().copied()).unwrap_or(out),
        };
        let list_ty = match self.cx.hir.list {
            Some(l) => self.cx.hir.app(l, vec![sent_elem]),
            None => return self.error_expr(range),
        };
        // `groupBy` gives encoded buckets, and has a second entry point
        // that merges the buckets of one partition.
        let bytes = self.cx.hir.funcs[encode.0 as usize].ret;
        let (entry_ret, merge) = if method == "sortBy" {
            (bytes, None)
        } else if method == "groupBy" {
            let Some(l) = self.cx.hir.list else { return self.error_expr(range) };
            let buckets = self.cx.hir.app(l, vec![bytes]);
            let merge_key = format!("t{}", self.cx.remote_tasks.len() + 1);
            let k = &k_shown;
            let merge_source = format!(
                "fun __remoteTask_{merge_key}(__args: List<Bytes>): Result<Bytes, String> {{\n    if __args.count != 1 {{\n        return Err(\"incompatible: the merge takes 1 value\")\n    }}\n    let __parts = {bind}.decodeArg<List<Bytes>>(__args[0])?\n    let __out = {bind}.mergeGroups<{k}, {t}>(__parts)?\n    return Ok({bind}.encodeArg(__out))\n}}\n"
            );
            (buckets, Some((merge_key, merge_source)))
        } else {
            (list_ty, None)
        };
        let Some(entry) = self.task_entry(CLUSTER, &key, &source, &sent, entry_ret, range) else {
            return self.error_expr(range);
        };
        let merge = match merge {
            Some((merge_key, merge_source)) => {
                if self.task_entry(CLUSTER, &merge_key, &merge_source, &[], list_ty, range).is_none() {
                    return self.error_expr(range);
                }
                Some(self.alloc(ExprKind::Lit(Lit::Str(merge_key)), Ty::Str, range))
            }
            None => None,
        };
        let sent_all = sent.clone();
        let Some(list) = self.encoded_captures(encode, sent, range) else { return self.error_expr(range) };
        let key = self.alloc(ExprKind::Lit(Lit::Str(key)), Ty::Str, range);
        let pure = self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range);
        self.cx.hir.distributed_stages.push((self.func, pure, entry));
        let ty = self.ty(call);
        let mut args = vec![(0, recv), (1, key), (2, list), (3, pure)];
        let (func, targs) = match method {
            "groupBy" => {
                if let Some(m) = merge {
                    args.push((4, m));
                }
                (group, vec![elem, out])
            }
            "keyBy" => (keyed, vec![elem, block_ret]),
            "sortBy" => (sort, vec![elem]),
            "reduce" => {
                args.push((4, given));
                (reduce, vec![elem])
            }
            _ => (stage, vec![elem, out]),
        };
        let kind = match self.expand(func, &targs, range) {
            Some(Some(x)) => ExprKind::Call { func: x, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs },
        };
        let made = self.alloc(kind, ty, range);
        if fusing {
            self.fusable.insert(made, Fusable { recv, elem, ops, sent: sent_all });
        }
        made
    }
}

/// A distributed `map`, `filter` or `flatMap` call as the checker made it:
/// the collection it works on (before any stage fused into it), that
/// collection's element type, the steps applied to a partition in order,
/// and the values they capture.
#[derive(Clone)]
pub(super) struct Fusable {
    recv: ExprId,
    elem: Ty,
    ops: Vec<String>,
    sent: Vec<(LocalId, Ty)>,
}

/// The packages whose blocks run elsewhere: on another machine, and in a
/// worker of this program.
const CLUSTER: &str = "std.cluster";
const WORKERS: &str = "std.workers";

/// What a value that a remote task holds must be able to do.
fn crossing(worker: bool) -> &'static str {
    if worker { "be copied to a worker" } else { "cross machines" }
}

/// `text` with each type named `name` written `bind.name`.
fn qualify(text: &str, name: &str, bind: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().last();
        let after = rest[at + name.len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
        out.push_str(&rest[..at]);
        if !word(before) && !after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            out.push_str(bind);
            out.push('.');
        }
        out.push_str(name);
        rest = &rest[at + name.len()..];
    }
    out.push_str(rest);
    out
}

/// The body of `cluster.runTask`, which runs a remote task sent to this
/// node by its key: an arm for each entry point made in the build, before
/// the arm that answers `gone`.
pub(crate) fn remote_dispatch(cx: &mut crate::collect::Cx) {
    dispatch(cx, WORKERS);
    let Some(pkg) = cx.pkgs.names.iter().position(|n| n == CLUSTER) else { return };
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
    dispatch(cx, CLUSTER);
}

/// The arms of `runTask` of the package `home`, for its tasks.
fn dispatch(cx: &mut crate::collect::Cx, home: &str) {
    let tasks: Vec<(String, FuncId)> =
        cx.remote_tasks.iter().filter(|t| t.0 == home).map(|t| (t.1.clone(), t.2)).collect();
    if tasks.is_empty() {
        return;
    }
    let Some(pkg) = cx.pkgs.names.iter().position(|n| n == home) else { return };
    let Some(Item::Func(run)) = cx.pkgs.items[pkg].get("runTask").copied() else { return };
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
