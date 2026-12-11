// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Calls on a `Remote<T>` (chapter 29.5): `remote.m(a, b)` is checked
//! against `T.m` and becomes `cluster.invokeRemote<T, R>(remote, "m",
//! [cluster.encodeArg(a), cluster.encodeArg(b)])`, a
//! `Result<R, RemoteError>`.

use super::infer::Infer;
use super::*;
use crate::collect::Item;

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
