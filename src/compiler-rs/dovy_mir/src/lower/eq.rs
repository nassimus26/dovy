// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The generated `Eq` and `Hash` (chapter 4.8): values, enums, nullable
//! types and lists compare and hash their contents, part by part. Equal
//! contents give equal hashes.

//!
//! A value or enum type whose fields reach it again (`Many(items:
//! List<V>)` in an enum `V`) is compared and hashed by functions of its
//! own, which call themselves for the nested values, rather than inline,
//! which would never end.

use std::collections::{HashMap, HashSet};

use dovy_hir::{AdtKind, Ty};

use super::rc::at;
use super::{FnLower, Lower, Val, Work};
use crate::{
    Base, BinOp, Block, BlockId, Callee, FuncId, Function, LocalId, MTy, Num, Operand, Place, RuntimeFn, Rvalue,
    STRING, Stmt, Terminator, mangle,
};

impl<'a> Lower<'a> {
    /// Whether the fields of the value or enum type `ty` reach `ty` again,
    /// through other values, enums, lists and nullable types.
    pub(super) fn recursive(&mut self, ty: Ty) -> bool {
        if let Some(&r) = self.recursive_tys.get(&ty) {
            return r;
        }
        let mut seen = Vec::new();
        let mut stack = self.eq_parts(ty);
        let mut found = false;
        while let Some(t) = stack.pop() {
            if t == ty {
                found = true;
                break;
            }
            if seen.contains(&t) {
                continue;
            }
            seen.push(t);
            stack.extend(self.eq_parts(t));
        }
        self.recursive_tys.insert(ty, found);
        found
    }

    /// The types `eq_into` compares inside a value of type `ty`.
    fn eq_parts(&mut self, ty: Ty) -> Vec<Ty> {
        if let Some(e) = self.list_elem(ty) {
            return vec![e];
        }
        if let Ty::Nullable(_) = ty {
            return self.tys.inner(ty).into_iter().collect();
        }
        let Some((id, _)) = self.tys.adt_of(ty) else { return Vec::new() };
        if self.is_class(ty) {
            return Vec::new();
        }
        if self.hir.adt(id).kind == AdtKind::Value {
            return self.eq_fields(ty).into_iter().map(|i| self.field_ty(ty, i)).collect();
        }
        let shape: Vec<usize> = self.hir.adt(id).variants.iter().map(|v| v.fields.len()).collect();
        let mut out = Vec::new();
        for (vi, n) in shape.into_iter().enumerate() {
            for i in 0..n {
                out.push(self.variant_value_ty(ty, vi, i));
            }
        }
        out
    }

    fn eq_fn(&mut self, ty: Ty) -> FuncId {
        if let Some(&f) = self.eq_fns.get(&ty) {
            return f;
        }
        let id = self.new_func(Work::Eq(ty));
        self.eq_fns.insert(ty, id);
        id
    }

    fn hash_fn(&mut self, ty: Ty) -> FuncId {
        if let Some(&f) = self.hash_fns.get(&ty) {
            return f;
        }
        let id = self.new_func(Work::Hash(ty));
        self.hash_fns.insert(ty, id);
        id
    }

    /// A function with no HIR body of its own, lowered by `body`.
    pub(super) fn glue(
        &mut self,
        name: String,
        symbol: String,
        ret: MTy,
        body: impl FnOnce(&mut FnLower<'_, 'a>, LocalId),
    ) -> Function {
        let empty: &'a dovy_hir::Body = Box::leak(Box::default());
        let func = Function {
            name,
            symbol,
            locals: Vec::new(),
            params: Vec::new(),
            ret: Some(ret),
            ret_local: None,
            blocks: vec![Block::default()],
            loc: Default::default(),
            vars: Vec::new(),
            abi: crate::Abi::Dovy,
            exn: None,
            ret_refs: Vec::new(),
            local_refs: Default::default(),
            by_ref: Default::default(),
            given: Vec::new(),
            optimize: false,
            inline: crate::Inline::Default,
            hot: false,
            marks: Default::default(),
            fields: Default::default(),
            vcalls: Default::default(),
            field_at: Default::default(),
            list_blocks: Default::default(),
            list_elems: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
        };
        let mut f = FnLower {
            l: self,
            body: empty,
            func,
            cur: BlockId(0),
            locals: Vec::new(),
            self_by_ref: false,
            loops: Vec::new(),
            owned: Vec::new(),
            pins: Default::default(),
            temp_scopes: Vec::new(),
            scopes: vec![Vec::new()],
            temps: Default::default(),
            loc: Default::default(),
            subst: Vec::new(),
            expr_tys: Vec::new(),
            local_tys: Vec::new(),
            ret_ty: Ty::Unit,
            ret_dyn: None,
            owner: dovy_hir::FuncId(0),
            targs: Vec::new(),
            params: Vec::new(),
            cells: Vec::new(),
            borrowed: Vec::new(),
            written: None,
            last_writes: Vec::new(),
            deciding: None,
            doubted: false,
            literals: Default::default(),
            origins: Vec::new(),
            lent: Vec::new(),
            reading: false,
            holding: None,
            own_lists: Default::default(),
            cell_locals: Default::default(),
            handlers: Default::default(),
            in_handler: false,
            uses: HashMap::new(),
            rooms: HashMap::new(),
            forced_unwind: None,
            stage_by_stage: Vec::new(),
            computed_again: Vec::new(),
            viewed: None,
            reached: HashMap::new(),
            changed_rows: None,
            walk_steps: Default::default(),
            elem_ranges: None,
            ranges: None,
            alone: Vec::new(),
            alone_before: Vec::new(),
            nested: false,
            trusted: Vec::new(),
            list_counts: HashMap::new(),
            texts: HashSet::new(),
            text_data: HashMap::new(),
            in_place: Vec::new(),
            proven: Vec::new(),
            loop_lets: Vec::new(),
            through: Vec::new(),
            skip_last: None,
            wrap: false,
            in_range: false,
            counters: HashSet::new(),
            quiet: false,
            lent_result: false,
            asks_lent: false,
            dropped: None,
            unread: None,
            growing: None,
            read_only: None,
            grow: false,
            framed: None,
            called: HashSet::new(),
        };
        let r = f.new_local(ret);
        f.func.ret_local = Some(r);
        body(&mut f, r);
        f.func
    }

    pub(super) fn glue_names(&mut self, what: &str, ty: Ty, id: FuncId, package: &[&str]) -> (String, String) {
        let shown = self.show(ty);
        let plain: String = shown.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        (format!("{what} {shown}"), mangle(package, &format!("{what}$${}$${plain}", id.0)))
    }

    /// The function of `Work::Eq(ty)`: two addresses in, 1 when the values
    /// there are equal.
    pub(super) fn eq_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let (name, symbol) = self.glue_names("eq", ty, id, package);
        let mty = self.mty(ty).expect("a value or enum type");
        self.glue(name, symbol, MTy::I8, |f, r| {
            let (pa, pb) = (f.new_local(MTy::Ptr), f.new_local(MTy::Ptr));
            f.func.params = vec![pa, pb];
            let a = Place { base: Base::Deref(pa), offset: 0, ty: mty };
            let b = Place { base: Base::Deref(pb), offset: 0, ty: mty };
            let fail = f.new_block();
            f.eq_adt(at(a), at(b), ty, fail);
            let one = f.int(1, MTy::I8);
            f.assign(Place::local(r, MTy::I8), Rvalue::Use(one));
            f.term_to(Terminator::Return, fail);
            let zero = f.int(0, MTy::I8);
            f.assign(Place::local(r, MTy::I8), Rvalue::Use(zero));
            f.term(Terminator::Return);
        })
    }

    /// The function of `Work::Hash(ty)`: an address in, the hash of the
    /// value there out.
    pub(super) fn hash_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let (name, symbol) = self.glue_names("hash", ty, id, package);
        let mty = self.mty(ty).expect("a value or enum type");
        self.glue(name, symbol, MTy::I64, |f, r| {
            let p = f.new_local(MTy::Ptr);
            f.func.params = vec![p];
            let v = Place { base: Base::Deref(p), offset: 0, ty: mty };
            let acc = Place::local(r, MTy::I64);
            f.hash_start(acc);
            f.hash_adt(acc, at(v), ty);
            f.hash_finish(acc);
            f.term(Terminator::Return);
        })
    }
}

impl FnLower<'_, '_> {
    /// 1 when `a` and `b`, of type `ty`, have equal contents; 0 otherwise.
    pub(super) fn equal(&mut self, a: Val, b: Val, ty: Ty) -> Operand {
        let out = self.temp(MTy::I8);
        let one = self.int(1, MTy::I8);
        self.assign(out, Rvalue::Use(one));
        let (fail, join) = (self.new_block(), self.new_block());
        self.eq_into(a, b, ty, fail);
        self.term_to(Terminator::Goto(join), fail);
        let zero = self.int(0, MTy::I8);
        self.assign(out, Rvalue::Use(zero));
        self.term_to(Terminator::Goto(join), join);
        Operand::Copy(out)
    }

    /// Continue when `a` equals `b`; otherwise go to `fail`.
    fn eq_into(&mut self, a: Val, b: Val, ty: Ty, fail: BlockId) {
        let Some(mty) = self.l.mty(ty) else { return };
        let site = self.l.program.add_data(Vec::new());
        match ty {
            Ty::Str => {
                let (pa, pb) = (self.mem(a, MTy::Agg(STRING)), self.mem(b, MTy::Agg(STRING)));
                let eq = self.temp(MTy::I8);
                self.push(Stmt::Call {
                    dest: Some(eq),
                    callee: Callee::Runtime(RuntimeFn::StrEq),
                    args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                });
                self.guard_or(Operand::Copy(eq), fail);
            }
            Ty::Nullable(_) if !self.l.niche(ty) => {
                let inner = self.l.tys.inner(ty).unwrap();
                let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                let (fa, fb) = (Operand::Copy(pa.field(0, MTy::I8)), Operand::Copy(pb.field(0, MTy::I8)));
                let num = Num::Int { bits: 8, signed: false };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, fa, fb, site));
                self.guard_or(same, fail);
                let (some, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: fa, then: some, els: join }, some);
                if let (Some(ia), Some(ib)) = (self.payload_place(pa, ty), self.payload_place(pb, ty)) {
                    self.eq_into(at(ia), at(ib), inner, fail);
                }
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.l.list_elem(ty).is_some() => {
                let elem = self.l.list_elem(ty).unwrap();
                let (pa, pb) = (self.op(a, MTy::Ptr), self.op(b, MTy::Ptr));
                let (la, lb) = (self.list_len(pa), self.list_len(pb));
                let num = Num::Int { bits: 64, signed: false };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, la, lb, site));
                self.guard_or(same, fail);
                self.each_index(la, |f, i| {
                    if let (Some(ea), Some(eb)) = (f.elem_place(pa, i, elem), f.elem_place(pb, i, elem)) {
                        f.eq_into(at(ea), at(eb), elem, fail);
                    }
                });
            }
            Ty::Adt(_) | Ty::App(_) if !self.l.is_class(ty) => {
                if self.l.recursive(ty) {
                    let callee = Callee::Func(self.l.eq_fn(ty));
                    let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                    let same = self.temp(MTy::I8);
                    self.push(Stmt::Call {
                        dest: Some(same),
                        callee,
                        args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                    });
                    self.guard_or(Operand::Copy(same), fail);
                } else {
                    self.eq_adt(a, b, ty, fail);
                }
            }
            // `T?` of a class that derives `Eq`: both null, or equal objects.
            Ty::Nullable(_) if self.l.tys.inner(ty).and_then(|t| self.class_equality(t)).is_some() => {
                let inner = self.l.tys.inner(ty).unwrap();
                let (eq, _, args) = self.class_equality(inner).unwrap();
                let (oa, ob) = (self.op(a, MTy::Ptr), self.op(b, MTy::Ptr));
                let ptr = self.l.ptr_num();
                let join = self.new_block();
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, ptr, oa, ob, site));
                let differ = self.new_block();
                self.term_to(Terminator::Branch { cond: same, then: join, els: differ }, differ);
                for o in [&oa, &ob] {
                    let null = self.int(0, MTy::Ptr);
                    let set = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, ptr, *o, null, site));
                    self.guard_or(set, fail);
                }
                let callee = Callee::Func(self.l.func_id(eq, args));
                let equal = self.temp(MTy::I8);
                self.push(Stmt::Call { dest: Some(equal), callee, args: vec![oa, ob] });
                self.guard_or(Operand::Copy(equal), fail);
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.class_equality(ty).is_some() => {
                let (eq, _, args) = self.class_equality(ty).unwrap();
                let (oa, ob) = (self.op(a, MTy::Ptr), self.op(b, MTy::Ptr));
                let callee = Callee::Func(self.l.func_id(eq, args));
                let same = self.temp(MTy::I8);
                self.push(Stmt::Call { dest: Some(same), callee, args: vec![oa, ob] });
                self.guard_or(Operand::Copy(same), fail);
            }
            _ => {
                // Numbers, `Bool`, `Char`; class references and trait
                // values by identity.
                let (oa, ob) = match mty {
                    MTy::Agg(_) => {
                        let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                        (Operand::Copy(pa.field(0, MTy::Ptr)), Operand::Copy(pb.field(0, MTy::Ptr)))
                    }
                    _ => (self.op(a, mty), self.op(b, mty)),
                };
                let num = match mty {
                    MTy::Ptr | MTy::Agg(_) => self.l.ptr_num(),
                    _ => self.l.num(ty),
                };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, oa, ob, site));
                self.guard_or(same, fail);
            }
        }
    }

    /// Continue when the values or enums `a` and `b` are equal, field by
    /// field; otherwise go to `fail`.
    fn eq_adt(&mut self, a: Val, b: Val, ty: Ty, fail: BlockId) {
        let Some(mty) = self.l.mty(ty) else { return };
        let site = self.l.program.add_data(Vec::new());
        let (id, _) = self.l.tys.adt_of(ty).unwrap();
        let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
        if self.l.hir.adt(id).kind == AdtKind::Value {
            for i in self.l.eq_fields(ty) {
                let fty = self.l.field_ty(ty, i);
                if let Some((off, fm)) = self.l.field(ty, i) {
                    self.eq_into(at(pa.field(off, fm)), at(pb.field(off, fm)), fty, fail);
                }
            }
            return;
        }
        let tag = self.l.tag_mty(id);
        let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
        let (ta, tb) = (Operand::Copy(pa.field(0, tag)), Operand::Copy(pb.field(0, tag)));
        let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, ta, tb, site));
        self.guard_or(same, fail);
        self.each_variant(ty, pa, |f, vi, fields| {
            for (i, fty) in fields.into_iter().enumerate() {
                if let (Some(fa), Some(fb)) = (f.variant_place(pa, ty, vi, i), f.variant_place(pb, ty, vi, i)) {
                    f.eq_into(at(fa), at(fb), fty, fail);
                }
            }
        });
    }

    /// Mix the hash of the value or enum `v` into `acc`, field by field.
    fn hash_adt(&mut self, acc: Place, v: Val, ty: Ty) {
        let Some(mty) = self.l.mty(ty) else { return };
        let (id, _) = self.l.tys.adt_of(ty).unwrap();
        let p = self.mem(v, mty);
        if self.l.hir.adt(id).kind == AdtKind::Value {
            for i in self.l.eq_fields(ty) {
                let fty = self.l.field_ty(ty, i);
                if let Some((off, fm)) = self.l.field(ty, i) {
                    self.hash_into(acc, at(p.field(off, fm)), fty);
                }
            }
            return;
        }
        let tag = self.l.tag_mty(id);
        let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
        let wide = self.widen(Operand::Copy(p.field(0, tag)), num);
        self.mix(acc, wide);
        self.each_variant(ty, p, |f, vi, fields| {
            for (i, fty) in fields.into_iter().enumerate() {
                if let Some(fp) = f.variant_place(p, ty, vi, i) {
                    f.hash_into(acc, at(fp), fty);
                }
            }
        });
    }

    /// The body of the generated `hash()` of the type of `self`.
    pub(super) fn hash_intrinsic(&mut self) {
        let (i, _) = self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("`hash` is a method");
        let ty = self.local_tys[i];
        let me = self.locals[i];
        let value = match me {
            Some(l) => at(Place::local(l, self.func.locals[l.0 as usize])),
            None => Val::None,
        };
        let acc = self.temp(MTy::I64);
        let mut mixed = false;
        match (ty, self.l.mty(ty)) {
            // An integer is its own hash before the last step, a multiply
            // and add with random keys: keys that are close together then
            // spread evenly over a table, and which keys collide is as
            // unpredictable as with any other type (multiply-shift
            // hashing is universal).
            (Ty::Int(_) | Ty::Bool | Ty::Char, Some(mty)) => {
                let x = self.op(value, mty);
                let x = self.widen(x, self.l.num(ty));
                self.assign(acc, Rvalue::Use(x));
            }
            // A text's hash has the keys in it, and every bit depends on
            // every byte: what is done to several put together would only
            // mix it again.
            (Ty::Str, Some(mty)) => {
                let p = self.mem(value, mty);
                let callee = Callee::Runtime(RuntimeFn::HashStr);
                self.push(Stmt::Call { dest: Some(acc), callee, args: vec![Operand::Addr(p)] });
                mixed = true;
            }
            _ => {
                self.hash_start(acc);
                self.hash_into(acc, value, ty);
            }
        }
        if !mixed {
            self.hash_finish(acc);
        }
        if let Some(r) = self.func.ret_local {
            self.assign(Place::local(r, MTy::I64), Rvalue::Use(Operand::Copy(acc)));
        }
        self.term(Terminator::Return);
    }

    /// The body of `show()` on a type without one of its own: a
    /// primitive, shown by the runtime.
    pub(super) fn show_intrinsic(&mut self) {
        let (i, _) = self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("`show` is a method");
        let ty = self.local_tys[i];
        let value = match self.locals[i] {
            Some(l) => at(Place::local(l, self.func.locals[l.0 as usize])),
            None => Val::None,
        };
        let s = self.show(value, ty);
        if let Some(r) = self.func.ret_local {
            let v = self.take(Val::Mem(s), Ty::Str);
            self.store(Place::local(r, MTy::Agg(STRING)), v);
        }
        self.term(Terminator::Return);
    }

    /// For a class that derives `Eq` (chapter 4.8): its generated `__eq`
    /// and `hash`, and its type arguments.
    fn class_equality(&self, ty: Ty) -> Option<(dovy_hir::FuncId, dovy_hir::FuncId, Vec<Ty>)> {
        if !self.l.is_class(ty) {
            return None;
        }
        let (adt, args) = self.l.tys.adt_of(ty)?;
        let (eq, hash) = *self.l.hir.eq_methods.get(&adt)?;
        Some((eq, hash, args.to_vec()))
    }

    /// `self` and, for `__eq`, `other`: the parameters of a generated
    /// member of a class, as pointers.
    fn class_params(&mut self) -> (Ty, Vec<crate::LocalId>) {
        let (i, _) = self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("a method");
        let ty = self.local_tys[i];
        let ptrs = self.body.params.iter().filter_map(|p| self.locals[p.0 as usize]).collect();
        (ty, ptrs)
    }

    /// The field `index` of the object `obj` points to.
    fn object_field(&mut self, obj: crate::LocalId, ty: Ty, index: usize) -> Option<(Place, Ty)> {
        let (off, fm) = self.l.field(ty, index)?;
        let place = Place { base: crate::Base::Deref(obj), offset: crate::OBJECT_HEADER + off, ty: fm };
        Some((place, self.l.field_ty(ty, index)))
    }

    /// The body of the generated `__eq(other)` of a class: the same
    /// object, or equal compared fields.
    pub(super) fn class_eq_intrinsic(&mut self) {
        let (ty, ptrs) = self.class_params();
        let (adt, _) = self.l.tys.adt_of(ty).unwrap();
        let (me, other) = (ptrs[0], ptrs[1]);
        let out = self.temp(MTy::I8);
        let one = self.int(1, MTy::I8);
        self.assign(out, Rvalue::Use(one));
        let (fail, done) = (self.new_block(), self.new_block());
        let site = self.l.program.add_data(Vec::new());
        let ptr = self.l.ptr_num();
        let (pa, pb) = (Operand::Copy(Place::local(me, MTy::Ptr)), Operand::Copy(Place::local(other, MTy::Ptr)));
        let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, ptr, pa, pb, site));
        let fields = self.new_block();
        self.term_to(Terminator::Branch { cond: same, then: done, els: fields }, fields);
        for i in self.l.hir.eq_fields(adt) {
            if let (Some((fa, fty)), Some((fb, _))) = (self.object_field(me, ty, i), self.object_field(other, ty, i)) {
                self.eq_into(at(fa), at(fb), fty, fail);
            }
        }
        self.term_to(Terminator::Goto(done), fail);
        let zero = self.int(0, MTy::I8);
        self.assign(out, Rvalue::Use(zero));
        self.term_to(Terminator::Goto(done), done);
        if let Some(r) = self.func.ret_local {
            self.assign(Place::local(r, MTy::I8), Rvalue::Use(Operand::Copy(out)));
        }
        self.term(Terminator::Return);
    }

    /// The body of the generated `hash()` of a class: its compared fields.
    pub(super) fn class_hash_intrinsic(&mut self) {
        let (ty, ptrs) = self.class_params();
        let (adt, _) = self.l.tys.adt_of(ty).unwrap();
        let acc = self.temp(MTy::I64);
        self.hash_start(acc);
        for i in self.l.hir.eq_fields(adt) {
            if let Some((f, fty)) = self.object_field(ptrs[0], ty, i) {
                self.hash_into(acc, at(f), fty);
            }
        }
        self.hash_finish(acc);
        if let Some(r) = self.func.ret_local {
            self.assign(Place::local(r, MTy::I64), Rvalue::Use(Operand::Copy(acc)));
        }
        self.term(Terminator::Return);
    }

    /// The body of `compare(other)` on a primitive: -1, 0 or 1.
    pub(super) fn compare_intrinsic(&mut self) {
        let (i, _) = self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("`compare` is a method");
        let ty = self.local_tys[i];
        // A type with no order, reached through the standard library's
        // ordered collections, which compare any type they are given
        // without an `order` of their own.
        if !matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str | Ty::Bool) {
            let shown = self.l.hir.show_with(&self.l.tys, ty);
            let s = self
                .str_lit(&format!("`{shown}` has no order: derive `Ord` for it, or give the collection an `order`"));
            let site = self.l.program.add_data(Vec::new());
            self.term(Terminator::Fail { message: Operand::Addr(s), site });
            return;
        }
        let place = |f: &mut Self, p: dovy_hir::LocalId| match f.locals[p.0 as usize] {
            Some(l) => at(Place::local(l, f.func.locals[l.0 as usize])),
            None => Val::None,
        };
        let (a, b) = (place(self, self.body.params[0]), place(self, self.body.params[1]));
        let site = self.l.program.add_data(Vec::new());
        let out = self.temp(MTy::I64);
        // The runtime says -1, 0 or 1 of two texts: one look at them, not
        // one for `<` and one for `>`.
        if ty == Ty::Str {
            let (a, b) = (self.mem(a, MTy::Agg(STRING)), self.mem(b, MTy::Agg(STRING)));
            let c = self.temp(MTy::I32);
            self.push(Stmt::Call {
                dest: Some(c),
                callee: Callee::Runtime(RuntimeFn::StrCmp),
                args: vec![Operand::Addr(a), Operand::Addr(b)],
            });
            let (from, to) = (Num::Int { bits: 32, signed: true }, Num::Int { bits: 64, signed: true });
            self.assign(out, Rvalue::Cast { from, to, value: Operand::Copy(c), site });
            return self.returned(out);
        }
        let zero = self.int(0, MTy::I64);
        self.assign(out, Rvalue::Use(zero));
        let done = self.new_block();
        for (op, k) in [(dovy_hir::BinOp::Lt, -1), (dovy_hir::BinOp::Gt, 1)] {
            let test = self.binary(site, op, ty, a, b);
            let cond = self.op(test, MTy::I8);
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond, then: yes, els: next }, yes);
            let v = self.int(k, MTy::I64);
            self.assign(out, Rvalue::Use(v));
            self.term_to(Terminator::Goto(done), next);
        }
        self.term_to(Terminator::Goto(done), done);
        self.returned(out);
    }

    /// Return the integer `out`.
    fn returned(&mut self, out: Place) {
        if let Some(r) = self.func.ret_local {
            self.assign(Place::local(r, MTy::I64), Rvalue::Use(Operand::Copy(out)));
        }
        self.term(Terminator::Return);
    }

    /// Start a hash at the process's random key (chapter 28.3).
    fn hash_start(&mut self, acc: Place) {
        self.push(Stmt::Call { dest: Some(acc), callee: Callee::Runtime(RuntimeFn::HashSeed), args: vec![] });
    }

    /// End a hash with the process's other keys.
    fn hash_finish(&mut self, acc: Place) {
        self.push(Stmt::Call {
            dest: Some(acc),
            callee: Callee::Runtime(RuntimeFn::HashFinish),
            args: vec![Operand::Copy(acc)],
        });
    }

    fn mix(&mut self, acc: Place, x: Operand) {
        self.push(Stmt::Call {
            dest: Some(acc),
            callee: Callee::Runtime(RuntimeFn::HashMix),
            args: vec![Operand::Copy(acc), x],
        });
    }

    /// Mix the hash of `v`, of type `ty`, into `acc`.
    fn hash_into(&mut self, acc: Place, v: Val, ty: Ty) {
        let Some(mty) = self.l.mty(ty) else { return };
        let site = self.l.program.add_data(Vec::new());
        match ty {
            Ty::Str => {
                let p = self.mem(v, MTy::Agg(STRING));
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(h),
                    callee: Callee::Runtime(RuntimeFn::HashStr),
                    args: vec![Operand::Addr(p)],
                });
                self.mix(acc, Operand::Copy(h));
            }
            Ty::Float(_) => {
                let mut x = self.op(v, mty);
                if mty != MTy::F64 {
                    let (from, to) = (self.l.num(ty), Num::Float { bits: 64 });
                    x = self.compute(MTy::F64, Rvalue::Cast { from, to, value: x, site });
                }
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call { dest: Some(h), callee: Callee::Runtime(RuntimeFn::HashF64), args: vec![x] });
                self.mix(acc, Operand::Copy(h));
            }
            Ty::Int(_) | Ty::Bool | Ty::Char => {
                let x = self.op(v, mty);
                let x = self.widen(x, self.l.num(ty));
                self.mix(acc, x);
            }
            Ty::Nullable(_) if !self.l.niche(ty) => {
                let inner = self.l.tys.inner(ty).unwrap();
                let p = self.mem(v, mty);
                let flag = Operand::Copy(p.field(0, MTy::I8));
                let wide = self.widen(flag, Num::Int { bits: 8, signed: false });
                self.mix(acc, wide);
                let (some, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: flag, then: some, els: join }, some);
                if let Some(ip) = self.payload_place(p, ty) {
                    self.hash_into(acc, at(ip), inner);
                }
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.l.list_elem(ty).is_some() => {
                let elem = self.l.list_elem(ty).unwrap();
                let p = self.op(v, MTy::Ptr);
                let n = self.list_len(p);
                self.mix(acc, n);
                self.each_index(n, |f, i| {
                    if let Some(e) = f.elem_place(p, i, elem) {
                        f.hash_into(acc, at(e), elem);
                    }
                });
            }
            Ty::Adt(_) | Ty::App(_) if !self.l.is_class(ty) => {
                if self.l.recursive(ty) {
                    let callee = Callee::Func(self.l.hash_fn(ty));
                    let p = self.mem(v, mty);
                    let h = self.temp(MTy::I64);
                    self.push(Stmt::Call { dest: Some(h), callee, args: vec![Operand::Addr(p)] });
                    self.mix(acc, Operand::Copy(h));
                } else {
                    self.hash_adt(acc, v, ty);
                }
            }
            Ty::Nullable(_) if self.l.tys.inner(ty).and_then(|t| self.class_equality(t)).is_some() => {
                let inner = self.l.tys.inner(ty).unwrap();
                let (_, hash, args) = self.class_equality(inner).unwrap();
                let o = self.op(v, MTy::Ptr);
                let ptr = self.l.ptr_num();
                let null = self.int(0, MTy::Ptr);
                let set = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, ptr, o, null, site));
                let wide = self.widen(set, Num::Int { bits: 8, signed: false });
                self.mix(acc, wide);
                let (some, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: set, then: some, els: join }, some);
                let callee = Callee::Func(self.l.func_id(hash, args));
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call { dest: Some(h), callee, args: vec![o] });
                self.mix(acc, Operand::Copy(h));
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.class_equality(ty).is_some() => {
                let (_, hash, args) = self.class_equality(ty).unwrap();
                let o = self.op(v, MTy::Ptr);
                let callee = Callee::Func(self.l.func_id(hash, args));
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call { dest: Some(h), callee, args: vec![o] });
                self.mix(acc, Operand::Copy(h));
            }
            _ => {
                // Class references and trait values: by identity.
                let x = match mty {
                    MTy::Agg(_) => Operand::Copy(self.mem(v, mty).field(0, MTy::Ptr)),
                    _ => self.op(v, mty),
                };
                let x = self.compute(MTy::I64, Rvalue::Use(x));
                self.mix(acc, x);
            }
        }
    }

    /// An integer as 64 bits, for hashing.
    fn widen(&mut self, x: Operand, from: Num) -> Operand {
        let Num::Int { bits, signed } = from else { return x };
        if bits == 64 {
            return x;
        }
        let site = self.l.program.add_data(Vec::new());
        self.compute(MTy::I64, Rvalue::Cast { from, to: Num::Int { bits: 64, signed }, value: x, site })
    }

    /// Run `body` for each index below `n`.
    fn each_index(&mut self, n: Operand, mut body: impl FnMut(&mut Self, Operand)) {
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let (head, step, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), n, site));
        self.term_to(Terminator::Branch { cond: more, then: step, els: exit }, step);
        body(self, Operand::Copy(i));
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(head), exit);
    }

    /// For the variant the enum at `p` holds, if it has fields: `body`
    /// with its index and field types.
    fn each_variant(&mut self, ty: Ty, p: Place, mut body: impl FnMut(&mut Self, usize, Vec<Ty>)) {
        let (id, _) = self.l.tys.adt_of(ty).unwrap();
        let tag = self.l.tag_mty(id);
        let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let join = self.new_block();
        let shape: Vec<usize> = self.l.hir.adt(id).variants.iter().map(|v| v.fields.len()).collect();
        for (vi, n) in shape.into_iter().enumerate() {
            if n == 0 {
                continue;
            }
            let fields: Vec<Ty> = (0..n).map(|i| self.l.variant_value_ty(ty, vi, i)).collect();
            let k = self.int(vi as i64, tag);
            let is = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(p.field(0, tag)), k, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: is, then: yes, els: next }, yes);
            body(self, vi, fields);
            self.term_to(Terminator::Goto(join), next);
        }
        self.term_to(Terminator::Goto(join), join);
    }
}
