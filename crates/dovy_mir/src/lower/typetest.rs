// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Type tests and casts (chapter 2.16). A class instance is tested by
//! walking the chain of parents in its type information; a trait value by
//! its method table, whose first word identifies the boxed type; a
//! nullable value by its flag, then its payload.

use super::rc::at;
use super::*;

impl FnLower<'_, '_> {
    /// Whether a class of `ty` is in a hierarchy, so that its instances
    /// carry type information with their parents.
    fn in_line(&self, ty: Ty) -> bool {
        self.l.tys.adt_of(ty).is_some_and(|(a, _)| {
            let def = self.l.hir.adt(a);
            def.kind == AdtKind::Class && (def.open || def.parent.is_some())
        })
    }

    /// A scalar copied to a new local, so that it can be dereferenced.
    fn deref_local(&mut self, p: Operand) -> LocalId {
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(p));
        let Base::Local(l) = t.base else { unreachable!() };
        l
    }

    /// The value a `dyn` holds, with its type, `(any Anything)?`; `None`
    /// when `from` is not `dyn`.
    fn held(&mut self, v: Val, from: Ty) -> Option<(Val, Ty)> {
        if !self.l.hir.dynamic.is_some_and(|d| from == Ty::Adt(d)) {
            return None;
        }
        let ty = self.l.field_ty(from, 0);
        let obj = self.op(v, MTy::Ptr);
        let o = self.deref_local(obj);
        let (off, mty) = self.l.field(from, 0)?;
        Some((at(Place { base: Base::Deref(o), offset: OBJECT_HEADER + off, ty: mty }), ty))
    }

    /// 1 when `v`, a `from`, holds a `to`.
    pub(super) fn type_test(&mut self, v: Val, from: Ty, to: Ty) -> Operand {
        if let Some((held, ty)) = self.held(v, from) {
            return self.type_test(held, ty, to);
        }
        if let Some(inner) = self.l.tys.inner(from) {
            let r = self.temp(MTy::I8);
            let zero = self.int(0, MTy::I8);
            self.assign(r, Rvalue::Use(zero));
            let some = self.some_flag(v, from);
            let (yes, join) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: some, then: yes, els: join }, yes);
            let t = if inner == to {
                self.int(1, MTy::I8)
            } else {
                let p = self.payload(v, from);
                self.type_test(p, inner, to)
            };
            self.assign(r, Rvalue::Use(t));
            self.term_to(Terminator::Goto(join), join);
            return Operand::Copy(r);
        }
        if from == to {
            return self.int(1, MTy::I8);
        }
        if self.l.tys.dyn_of(from).is_some() {
            let p = self.l.program.ptr_bytes;
            let layout = self.l.dyn_layout();
            let fat = self.mem(v, MTy::Agg(layout));
            let data = Operand::Copy(fat.field(0, MTy::Ptr));
            let vt = self.deref_local(Operand::Copy(fat.field(p, MTy::Ptr)));
            let num = self.l.ptr_num();
            let site = self.l.program.add_data(Vec::new());
            if self.in_line(to) {
                // A class instance (no box), then up its hierarchy.
                let r = self.temp(MTy::I8);
                let zero = self.int(0, MTy::I8);
                self.assign(r, Rvalue::Use(zero));
                let off = Operand::Copy(Place { base: Base::Deref(vt), offset: p, ty: MTy::Ptr });
                let none = self.int(0, MTy::Ptr);
                let class = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, off, none, site));
                let (yes, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: class, then: yes, els: join }, yes);
                let t = self.is_a(data, to);
                self.assign(r, Rvalue::Use(t));
                self.term_to(Terminator::Goto(join), join);
                return Operand::Copy(r);
            }
            let next = self.l.type_ids.len() as u64 + 1;
            let id = *self.l.type_ids.entry(to).or_insert(next);
            let word = Operand::Copy(Place { base: Base::Deref(vt), offset: 0, ty: MTy::Ptr });
            let id = self.int(id as i64, MTy::Ptr);
            return self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, word, id, site));
        }
        let obj = self.op(v, MTy::Ptr);
        self.is_a(obj, to)
    }

    /// 1 when the class instance `obj` is a `to` or one of its subclasses.
    fn is_a(&mut self, obj: Operand, to: Ty) -> Operand {
        let info = match self.l.type_info(to) {
            Some(i) => Operand::Const(Const::TypeInfo(i)),
            None => self.int(0, MTy::Ptr),
        };
        let out = self.temp(MTy::I8);
        self.push(Stmt::Call { dest: Some(out), callee: Callee::Runtime(RuntimeFn::IsA), args: vec![obj, info] });
        Operand::Copy(out)
    }

    /// The `to` inside `v`, a `from` that holds one: a view, which the
    /// value keeps alive.
    pub(super) fn downcast(&mut self, v: Val, from: Ty, to: Ty) -> Val {
        if let Some((held, ty)) = self.held(v, from)
            && from != to
        {
            return self.downcast(held, ty, to);
        }
        if from == to {
            return v;
        }
        if let Some(inner) = self.l.tys.inner(from) {
            let p = self.payload(v, from);
            return self.downcast(p, inner, to);
        }
        if self.l.tys.dyn_of(from).is_some() {
            let layout = self.l.dyn_layout();
            let fat = self.mem(v, MTy::Agg(layout));
            let data = Operand::Copy(fat.field(0, MTy::Ptr));
            return match self.l.mty(to) {
                None => Val::None,
                Some(MTy::Ptr) if self.l.by_ref(to) => Val::Op(data),
                Some(m) => {
                    let d = self.deref_local(data);
                    at(Place { base: Base::Deref(d), offset: 0, ty: m })
                }
            };
        }
        // An instance of a subclass is the same reference.
        v
    }

    /// `x is T`.
    pub(super) fn lower_type_test(&mut self, value: ExprId, target: Ty, negated: bool) -> Val {
        let from = self.ty(value);
        let v = self.expr(value);
        let t = self.type_test(v, from, target);
        if !negated {
            return Val::Op(t);
        }
        let one = self.int(1, MTy::I8);
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 8, signed: false };
        Val::Op(self.compute(MTy::I8, Rvalue::Bin(BinOp::Xor, num, t, one, site)))
    }

    /// `x as T` and `x as? T`.
    pub(super) fn cast(&mut self, e: ExprId, value: ExprId, target: Ty, optional: bool) -> Val {
        let ty = self.ty(e);
        let from = self.ty(value);
        let v = self.expr(value);
        let ok = self.type_test(v, from, target);
        let result = self.l.mty(ty).map(|m| self.temp(m));
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: yes, els: no }, yes);
        let d = self.downcast(v, from, target);
        // A copy of its own: the value stays owned by whatever held it, on
        // both paths.
        self.retain(d, target);
        if let Some(r) = result {
            if !optional || self.l.niche(ty) {
                self.store(r, d);
            } else {
                let (_, off) = self.l.nullable_layout(ty);
                let one = self.int(1, MTy::I8);
                self.assign(r.field(0, MTy::I8), Rvalue::Use(one));
                if let Some(m) = self.l.mty(target) {
                    self.store(r.field(off, m), d);
                }
            }
        }
        self.term_to(Terminator::Goto(join), no);
        if optional {
            if let Some(r) = result {
                let n = self.null_of(ty);
                self.store(r, n);
            }
            self.term_to(Terminator::Goto(join), join);
        } else {
            let name = self.l.show(target);
            let article = if name.starts_with(['A', 'E', 'I', 'O']) { "an" } else { "a" };
            let text = format!("the value is not {article} `{name}`");
            let s = self.str_lit(&text);
            let site = self.site(e);
            self.term_to(Terminator::Fail { message: Operand::Addr(s), site }, join);
        }
        let v = self.result_of(result);
        self.own(v, ty)
    }

    /// `x is pattern`.
    pub(super) fn matches(&mut self, value: ExprId, pat: hir::PatId) -> Val {
        let ty = self.ty(value);
        let v = self.expr(value);
        let place = match v {
            Val::Mem(p) | Val::Op(Operand::Copy(p)) => Some(p),
            Val::Op(o) => {
                let m = self.l.mty(ty).unwrap_or(MTy::I64);
                let t = self.temp(m);
                self.assign(t, Rvalue::Use(o));
                Some(t)
            }
            Val::None => None,
        };
        let r = self.temp(MTy::I8);
        let zero = self.int(0, MTy::I8);
        self.assign(r, Rvalue::Use(zero));
        let (fail, join) = (self.new_block(), self.new_block());
        self.match_pat(pat, place, ty, fail);
        let one = self.int(1, MTy::I8);
        self.assign(r, Rvalue::Use(one));
        self.term_to(Terminator::Goto(join), fail);
        self.term_to(Terminator::Goto(join), join);
        Val::Op(Operand::Copy(r))
    }
}
