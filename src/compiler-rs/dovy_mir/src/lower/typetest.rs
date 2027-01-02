// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Type tests and casts (chapter 2.16). A class instance is tested by
//! walking the chain of parents in its type information; a trait value by
//! its method table, whose first word identifies the boxed type, which a
//! test for a trait looks up; a nullable value by its flag, then its payload.

use super::rc::at;
use super::*;

/// A cast of trait values to another trait type. Which types they hold is
/// known only once the whole program is lowered, so a function of its own
/// finds the method table, written last.
pub(super) struct TraitCast {
    pub to: Ty,
    /// `(table: ptr) -> ptr`: the method table for `to` of the type that this
    /// one is for, null when it does not implement the trait, [`NESTED`]
    /// when it is a trait type itself.
    pub func: FuncId,
    /// How many of `Lower::tabled` were looked at, and the types met.
    looked: usize,
    met: HashSet<Ty>,
    found: Vec<(Ty, u64, Option<VTableId>)>,
    /// Whether code of this program calls it, not only an earlier library
    /// of its live session.
    used: bool,
    /// Whether the types other libraries of the session hold were looked at.
    others: bool,
}

/// What a cast's function gives for a trait type: the value is a trait
/// value in a box, and what that one holds is to be looked at.
const NESTED: i64 = 1;

impl Lower<'_> {
    /// The function that finds the method table for the trait type `to`.
    fn cast_fn(&mut self, to: Ty) -> FuncId {
        if let Some(i) = self.cast_ids.get(&to) {
            return self.casts[*i].func;
        }
        let func = self.new_func(Work::TraitCast(to));
        self.cast_ids.insert(to, self.casts.len());
        let cast =
            TraitCast { to, func, looked: 0, met: HashSet::new(), found: Vec::new(), used: false, others: false };
        self.casts.push(cast);
        func
    }

    /// The casts of the earlier cells of a live session, whose libraries
    /// this one gives the method tables of the types it holds.
    pub(super) fn carried_casts(&mut self) {
        for ty in hir::live::carried(self.hir, "__cast") {
            self.cast_fn(ty);
        }
    }

    /// Tell the runtime, as a library of a live session starts, the method
    /// tables it has for the traits the session casts to, and the cells to
    /// come which types trait values hold.
    pub(super) fn register_casts(&mut self) {
        let Some(entry) = self.program.entry else { return };
        let loc = self.program.functions[entry.0 as usize].loc;
        let mut stmts = Vec::new();
        for i in 0..self.casts.len() {
            let (to, found) = (self.type_id(self.casts[i].to), self.casts[i].found.clone());
            for (_, id, table) in found.into_iter().filter(|f| self.held.contains(&f.0)) {
                let num = |n: u64| Operand::Const(Const::Int(n as i64, MTy::Ptr));
                let table = table.map_or(num(NESTED as u64), |v| Operand::Const(Const::VTable(v)));
                let args = vec![num(to), num(id), table];
                let kind = Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::LiveCast), args };
                stmts.push(Statement { kind, loc, unwind: None });
            }
        }
        self.program.functions[entry.0 as usize].blocks[0].stmts.splice(0..0, stmts);
        let mut seen = HashSet::new();
        let casts = self.casts.iter().map(|c| (true, c.to));
        // A type without parameters is looked at wherever it is declared.
        let held = self.tabled.iter().filter(|t| self.tys.adt_of(**t).is_none_or(|(_, args)| !args.is_empty()));
        for (cast, ty) in casts.chain(held.map(|t| (false, *t))).filter(|t| seen.insert(*t)) {
            let mut packages = Vec::new();
            if let Some(source) = hir::live::type_source(self.hir, &self.tys, ty, "", &mut packages) {
                let key = hir::live::type_key(self.hir, &self.tys, ty);
                self.program.live.push(hir::live::Traits { cast, key, source, packages });
            }
        }
    }

    /// Look at the types held by trait values since the last time: each
    /// that implements the trait of a cast gets its method table, whose
    /// functions may be new to the program.
    pub(super) fn find_cast_tables(&mut self) {
        for i in 0..self.casts.len() {
            // Another library of a live session may have made the value, of
            // any type declared so far.
            if self.session.is_some() && self.casts[i].used && !self.casts[i].others {
                self.casts[i].others = true;
                for a in 0..self.hir.adts.len() {
                    if self.hir.adts[a].generics.is_empty() {
                        self.cast_from(i, Ty::Adt(hir::AdtId(a as u32)));
                    }
                }
                for ty in hir::live::carried(self.hir, "__held") {
                    self.cast_from(i, ty);
                }
            }
            while let Some(ty) = self.tabled.get(self.casts[i].looked).copied() {
                self.casts[i].looked += 1;
                self.cast_from(i, ty);
            }
        }
    }

    fn cast_from(&mut self, cast: usize, ty: Ty) {
        if !self.casts[cast].met.insert(ty) {
            return;
        }
        let to = self.casts[cast].to;
        let table = if self.tys.dyn_of(ty).is_some() {
            None
        } else if self.holds_trait(ty, to) {
            Some(self.table_for(ty, to))
        } else {
            return;
        };
        let id = self.type_id(ty);
        self.casts[cast].found.push((ty, id, table));
    }

    /// Whether `ty`, which is not a trait type, implements the trait of the
    /// trait type `to`, written or generated.
    fn holds_trait(&mut self, ty: Ty, to: Ty) -> bool {
        let tr = self.tys.dyn_of(to).expect("a trait type").clone();
        if Some(tr.trait_) == self.hir.anything {
            return true;
        }
        if let Some(imp) = self.hir.builtin_impl(ty, tr.trait_) {
            return imp.trait_ref.args == tr.args;
        }
        let shown = Some(tr.trait_) == self.hir.show_trait;
        let Some((adt, args)) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else {
            return shown && matches!(ty, Ty::Str | Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char);
        };
        if shown && self.hir.show_methods.contains_key(&adt) {
            return true;
        }
        let def = self.hir.adt(adt);
        let Some(imp) = def.impls.iter().find(|i| i.trait_ref.trait_ == tr.trait_) else { return false };
        let s: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(args).collect();
        imp.trait_ref.args.iter().map(|a| self.tys.subst(*a, &s)).eq(tr.args.iter().copied())
    }

    /// The function of `Work::TraitCast(to)`.
    pub(super) fn cast_glue(&mut self, to: Ty, id: FuncId, package: &[&str]) -> Function {
        let (name, symbol) = self.glue_names("cast", to, id, package);
        let found = self.casts[self.cast_ids[&to]].found.clone();
        let live = self.session.is_some().then(|| self.type_id(to));
        self.glue(name, symbol, MTy::Ptr, |f, r| {
            let held = f.new_local(MTy::Ptr);
            f.func.params = vec![held];
            let (num, site) = (f.l.ptr_num(), f.l.program.add_data(Vec::new()));
            for (_, id, table) in found {
                let id = f.int(id as i64, MTy::Ptr);
                let held = Operand::Copy(Place { base: Base::Deref(held), offset: 0, ty: MTy::Ptr });
                let same = f.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, held, id, site));
                let (yes, next) = (f.new_block(), f.new_block());
                f.term_to(Terminator::Branch { cond: same, then: yes, els: next }, yes);
                let given = match table {
                    Some(v) => Operand::Const(Const::VTable(v)),
                    None => f.int(NESTED, MTy::Ptr),
                };
                f.assign(Place::local(r, MTy::Ptr), Rvalue::Use(given));
                f.term_to(Terminator::Return, next);
            }
            if let Some(to) = live {
                // A library loaded later may hold a type this one does not
                // know.
                let to = f.int(to as i64, MTy::Ptr);
                let held = Operand::Copy(Place { base: Base::Deref(held), offset: 0, ty: MTy::Ptr });
                f.push(Stmt::Call {
                    dest: Some(Place::local(r, MTy::Ptr)),
                    callee: Callee::Runtime(RuntimeFn::LiveCastOf),
                    args: vec![to, held],
                });
            } else {
                let none = f.int(0, MTy::Ptr);
                f.assign(Place::local(r, MTy::Ptr), Rvalue::Use(none));
            }
            f.term(Terminator::Return);
        })
    }
}

impl FnLower<'_, '_> {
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

    /// The address of what the trait value `v` holds, and its method table
    /// for the trait type `to`, null when it does not implement the trait.
    fn to_trait(&mut self, v: Val, to: Ty) -> (Operand, Operand) {
        let find = self.l.cast_fn(to);
        let cast = self.l.cast_ids[&to];
        self.l.casts[cast].used = true;
        let p = self.l.program.ptr_bytes;
        let layout = self.l.dyn_layout();
        let fat = self.mem(v, MTy::Agg(layout));
        let data = self.deref_local(Operand::Copy(fat.field(0, MTy::Ptr)));
        let vt = self.deref_local(Operand::Copy(fat.field(p, MTy::Ptr)));
        let table = self.temp(MTy::Ptr);
        let (head, nested, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let held = Operand::Copy(Place::local(vt, MTy::Ptr));
        self.push(Stmt::Call { dest: Some(table), callee: Callee::Func(find), args: vec![held] });
        let (num, site) = (self.l.ptr_num(), self.l.program.add_data(Vec::new()));
        let inside = self.int(NESTED, MTy::Ptr);
        let again = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(table), inside, site));
        self.term_to(Terminator::Branch { cond: again, then: nested, els: done }, nested);
        // The box holds a trait value: its method table, then its address.
        let inner = Place { base: Base::Deref(data), offset: 0, ty: MTy::Agg(layout) };
        self.assign(Place::local(vt, MTy::Ptr), Rvalue::Use(Operand::Copy(inner.field(p, MTy::Ptr))));
        self.assign(Place::local(data, MTy::Ptr), Rvalue::Use(Operand::Copy(inner.field(0, MTy::Ptr))));
        self.term_to(Terminator::Goto(head), done);
        (Operand::Copy(Place::local(data, MTy::Ptr)), Operand::Copy(table))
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
        if self.l.tys.dyn_of(from).is_some() && self.l.tys.dyn_of(to).is_some() {
            let (_, table) = self.to_trait(v, to);
            let (num, site) = (self.l.ptr_num(), self.l.program.add_data(Vec::new()));
            let none = self.int(0, MTy::Ptr);
            return self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, table, none, site));
        }
        if self.l.tys.dyn_of(from).is_some() {
            let p = self.l.program.ptr_bytes;
            let layout = self.l.dyn_layout();
            let fat = self.mem(v, MTy::Agg(layout));
            let data = Operand::Copy(fat.field(0, MTy::Ptr));
            let vt = self.deref_local(Operand::Copy(fat.field(p, MTy::Ptr)));
            let num = self.l.ptr_num();
            let site = self.l.program.add_data(Vec::new());
            if self.l.in_line(to) {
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
            let id = self.l.type_id(to);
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
        if self.l.tys.dyn_of(from).is_some() && self.l.tys.dyn_of(to).is_some() {
            // The same value, with the method table of the other trait.
            let (data, table) = self.to_trait(v, to);
            let p = self.l.program.ptr_bytes;
            let layout = self.l.dyn_layout();
            let fat = self.temp(MTy::Agg(layout));
            self.assign(fat.field(0, MTy::Ptr), Rvalue::Use(data));
            self.assign(fat.field(p, MTy::Ptr), Rvalue::Use(table));
            return Val::Mem(fat);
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
