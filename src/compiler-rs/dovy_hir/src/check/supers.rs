// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `super.m()` and `super<Trait>.m()`: the implementation an override
//! replaces (chapter 5.4).

use super::*;

impl BodyCk<'_> {
    /// `super.name` (a property) or `super.name(args)`.
    pub(super) fn super_member(
        &mut self,
        base: &SyntaxNode,
        name: &str,
        name_range: TextRange,
        args: Option<&[ast::Arg]>,
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let (Some(adt), Some(me)) = (self.self_adt, self.self_local) else {
            self.error(base.text_range(), "`super` is available only in methods");
            return self.error_expr(range);
        };
        let self_ty = self.body.locals[me.0 as usize].ty;
        let named = child(base, TYPE_ARGS).and_then(|t| t.children().find(|n| crate::collect::is_type_node(n.kind())));
        let target = match named {
            Some(t) => self.super_trait(&t, adt, name, name_range),
            None => self.super_default(adt, name, name_range),
        };
        let Some(g) = target else { return self.error_expr(range) };
        let getter = self.cx.hir.funcs[g.0 as usize].params.is_empty() && args.is_none();
        let recv = self.alloc(ExprKind::Local(me), self_ty, base.text_range());
        let call = match args {
            Some(a) => self.finish_call(g, Some(recv), a, range, expect),
            None if getter => self.finish_call(g, Some(recv), &[], range, expect),
            None => {
                self.error_help(name_range, format!("`{name}` is a function"), format!("call it: `super.{name}(...)`"));
                return self.error_expr(range);
            }
        };
        // The call itself, inside the block that computes what it needs first
        // when it has an `inout` element or a `requires`.
        let on_self = |e: &crate::Expr| matches!(e.kind, ExprKind::Call { receiver: Some(r), .. } if r == recv);
        if let Some(at) = self.body.exprs.iter().rposition(on_self) {
            self.body.direct.push(ExprId(at as u32));
        }
        call
    }

    /// What `super.name` runs: the superclass's member, or else the default
    /// of the one trait that gives one.
    fn super_default(&mut self, adt: AdtId, name: &str, range: TextRange) -> Option<FuncId> {
        let def = &self.cx.hir.adts[adt.0 as usize];
        if let Some((padt, _)) = def.parent.and_then(|p| self.cx.hir.adt_of(p)) {
            match self.cx.members[padt.0 as usize].get(name).copied() {
                Some(Member::Method(f) | Member::Getter(f)) => return Some(f),
                _ => {
                    let pname = self.cx.hir.adts[padt.0 as usize].name.clone();
                    self.error(range, format!("`{pname}` has no method or property `{name}` for `super` to call"));
                    return None;
                }
            }
        }
        let mut found: Vec<(TraitId, FuncId)> = Vec::new();
        for imp in &def.impls {
            let t = self.cx.hir.trait_def(imp.trait_ref.trait_);
            if let Some(m) = t.members.iter().find(|m| m.name == name && !m.required) {
                found.push((imp.trait_ref.trait_, m.func));
            }
        }
        match found.as_slice() {
            [(_, f)] => Some(*f),
            [] => {
                let adt_name = def.name.clone();
                self.error_help(
                    range,
                    format!("`{name}` replaces nothing in `{adt_name}`, so `super.{name}` has nothing to call"),
                    "`super` calls the implementation an `override` replaces",
                );
                None
            }
            several => {
                let names: Vec<String> =
                    several.iter().map(|(t, _)| format!("`{}`", self.cx.hir.trait_def(*t).name)).collect();
                let first = self.cx.hir.trait_def(several[0].0).name.clone();
                self.error_help(
                    range,
                    format!("{} each give a default `{name}`", names.join(" and ")),
                    format!("say which one: `super<{first}>.{name}(...)`"),
                );
                None
            }
        }
    }

    /// `super<Trait>.name`: that trait's default.
    fn super_trait(&mut self, tnode: &SyntaxNode, adt: AdtId, name: &str, range: TextRange) -> Option<FuncId> {
        let tr = self.cx.resolve_trait_ref(self.file, tnode, Some(adt))?;
        let def = &self.cx.hir.adts[adt.0 as usize];
        let tname = self.cx.hir.trait_def(tr.trait_).name.clone();
        if !def.impls.iter().any(|i| i.trait_ref.trait_ == tr.trait_) {
            let adt_name = def.name.clone();
            self.error(tnode.text_range(), format!("`{adt_name}` does not implement `{tname}`"));
            return None;
        }
        let t = self.cx.hir.trait_def(tr.trait_);
        match t.members.iter().find(|m| m.name == name) {
            Some(m) if !m.required => Some(m.func),
            Some(_) => {
                self.error(range, format!("`{tname}.{name}` has no default for `super` to call"));
                None
            }
            None => {
                self.error(range, format!("`{tname}` has no member `{name}`"));
                None
            }
        }
    }
}
