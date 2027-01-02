// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reference counting (spec chapter 10.4).
//!
//! Strings, class instances and boxed trait values live in heap blocks
//! that count their references. Lowering follows one rule: every
//! expression that makes a value (a call, a constructor, a concatenation)
//! gives an *owned* reference, held in a temporary; reading a variable or
//! a field gives a *borrowed* one. Storing a value takes ownership of it:
//! an owned temporary is moved, a borrowed value is retained. Temporaries
//! still owned at the end of their statement are released, and so are
//! `let` variables at the end of their block, or earlier when `return`,
//! `break`, `continue` or `?` leaves it. Parameters are borrowed.
//!
//! Variables are zeroed when the function starts, and released variables
//! are zeroed again, because releasing a zero is a no-op: then a variable
//! can be released on any path out of its block, set or not.

use dovy_hir as hir;
use dovy_hir::{AdtKind, ExprId, Ty};

use super::closure::Slot;
use super::marks::LetGo;
use super::{FnLower, Lower, Val, Work};
use crate::{
    Base, BinOp, Block, BlockId, Callee, Const, FuncId, Function, Loc, LocalId, MTy, Num, OBJECT_HEADER, Operand,
    Place, RuntimeFn, Rvalue, Statement, Stmt, Terminator, TypeInfo, TypeInfoId, mangle,
};

/// Appends code to a function being built.
pub(super) struct Builder<'f> {
    pub func: &'f mut Function,
    pub cur: BlockId,
    pub loc: Loc,
}

impl Builder<'_> {
    fn push(&mut self, kind: Stmt) {
        let loc = self.loc;
        self.func.blocks[self.cur.0 as usize].stmts.push(Statement { kind, loc, unwind: None });
    }

    fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block::default());
        BlockId(self.func.blocks.len() as u32 - 1)
    }

    fn term_to(&mut self, t: Terminator, next: BlockId) {
        let block = &mut self.func.blocks[self.cur.0 as usize];
        block.term = t;
        block.term_loc = self.loc;
        self.cur = next;
    }

    fn local(&mut self, ty: MTy) -> Place {
        self.func.locals.push(ty);
        Place::local(LocalId(self.func.locals.len() as u32 - 1), ty)
    }

    fn call(&mut self, rt: RuntimeFn, args: Vec<Operand>) {
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(rt), args });
    }
}

/// The value at a place.
pub(super) fn at(p: Place) -> Val {
    if p.ty.is_agg() { Val::Mem(p) } else { Val::Op(Operand::Copy(p)) }
}

/// The place a value is read from, if any.
pub(super) fn place_of(v: Val) -> Option<Place> {
    match v {
        Val::Mem(p) | Val::Op(Operand::Copy(p)) => Some(p),
        _ => None,
    }
}

impl Lower<'_> {
    /// Whether values of `ty` hold counted references.
    pub(super) fn managed(&mut self, ty: Ty) -> bool {
        match ty {
            Ty::Str | Ty::Dyn(_) | Ty::Fn(_) => true,
            Ty::Nullable(_) => {
                let inner = self.tys.inner(ty).unwrap();
                self.managed(inner)
            }
            _ if self.list_elem(ty).is_some() => true,
            Ty::Adt(_) | Ty::App(_) => {
                if let Some(&m) = self.managed_tys.get(&ty) {
                    return m;
                }
                let (id, _) = self.tys.adt_of(ty).unwrap();
                // A type that contains itself goes through a class, which
                // answers before the recursion.
                self.managed_tys.insert(ty, false);
                let def = self.hir.adt(id);
                let m = match def.kind {
                    AdtKind::Class => true,
                    AdtKind::Value => (0..self.field_count(ty)).any(|i| {
                        let f = self.field_ty(ty, i);
                        self.managed(f)
                    }),
                    AdtKind::Enum => {
                        let shape: Vec<usize> = def.variants.iter().map(|v| v.fields.len()).collect();
                        shape.into_iter().enumerate().any(|(v, n)| {
                            (0..n).any(|i| {
                                let f = self.variant_field_ty(ty, v, i);
                                self.managed(f)
                            })
                        })
                    }
                };
                self.managed_tys.insert(ty, m);
                m
            }
            _ => false,
        }
    }

    pub(super) fn is_class(&self, ty: Ty) -> bool {
        self.tys.adt_of(ty).is_some_and(|(id, _)| self.hir.adt(id).kind == AdtKind::Class)
    }

    /// The function that releases what a heap block holding a `ty` holds:
    /// a class instance's fields, or a boxed value. `None` when there is
    /// nothing to release.
    pub(super) fn drop_fn(&mut self, ty: Ty) -> Option<FuncId> {
        if let Some(d) = self.drops.get(&ty) {
            return *d;
        }
        let holds = if self.is_task(ty) {
            true
        } else if let Some(elem) = self.list_elem(ty) {
            self.managed(elem)
        } else if self.is_class(ty) {
            let (id, _) = self.tys.adt_of(ty).unwrap();
            (0..self.hir.adt(id).fields.len()).any(|i| {
                let f = self.field_ty(ty, i);
                self.managed(f)
            })
        } else {
            self.managed(ty)
        };
        let d = holds.then(|| self.new_func(Work::Drop(ty)));
        self.drops.insert(ty, d);
        d
    }

    /// For a field of type `ty` that holds a reference to an instance of
    /// exactly one class (not `open`, with no superclass) that has no
    /// `close()`: that class's drop function, which is `None` when its
    /// instances hold nothing. A drop function destroys such a field's
    /// instance in place when it holds the last reference.
    fn exact_plain_class(&mut self, ty: Ty) -> Option<(Option<FuncId>, u32)> {
        let class = match ty {
            Ty::Nullable(_) if self.niche(ty) => self.tys.inner(ty)?,
            Ty::Nullable(_) => return None,
            _ => ty,
        };
        if !self.is_class(class) || self.in_line(class) || self.close_method(class).is_some() || self.is_task(class) {
            return None;
        }
        // Only the runtime makes a `Failure`, with a layout and a drop
        // function of its own.
        if self.tys.adt_of(class).map(|(a, _)| a) == self.hir.failure {
            return None;
        }
        let layout = self.layout(class);
        let size = OBJECT_HEADER + self.program.layout(layout).size;
        Some((self.drop_fn(class), crate::size_class(size)))
    }

    /// The size class of the instances of the class `ty` whose drop
    /// function gives their memory back before it releases their fields
    /// (`FreeEarly`): the fields that hold a reference are at most four,
    /// each a `String` or an instance released in place.
    fn frees_early(&mut self, ty: Ty) -> Option<u32> {
        let (id, _) = self.tys.adt_of(ty)?;
        let layout = self.layout(ty);
        let class = crate::size_class(OBJECT_HEADER + self.program.layout(layout).size);
        let mut held = 0;
        for i in 0..self.hir.adt(id).fields.len() {
            let fty = self.field_ty(ty, i);
            if self.field(ty, i).is_none() || !self.is_weak(ty, i) && !self.managed(fty) {
                continue;
            }
            if self.is_weak(ty, i) || fty != Ty::Str && self.exact_plain_class(fty).is_none() {
                return None;
            }
            held += 1;
        }
        (class != 0 && held > 0 && held <= 4).then_some(class)
    }

    /// The function made by `Work::Drop(ty)`: takes the block's address,
    /// the work list and the depth of the destruction.
    pub(super) fn drop_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let shown = self.show(ty);
        let plain: String = shown.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let loc = match self.tys.adt_of(ty) {
            Some((id, _)) if self.hir.adt(id).kind != AdtKind::Enum => {
                self.loc(self.hir.func(self.hir.adt(id).ctor).span)
            }
            _ => Loc { file: 0, line: 1, col: 1 },
        };
        let mut func = Function {
            name: format!("drop {shown}"),
            symbol: mangle(package, &format!("drop$${}$${plain}", id.0)),
            // The block, the work list of the destruction under way or
            // null, and how many drop functions deep it is.
            locals: vec![MTy::Ptr, MTy::Ptr, MTy::I64],
            params: vec![LocalId(0), LocalId(1), LocalId(2)],
            ret: None,
            ret_local: None,
            blocks: vec![Block::default()],
            loc,
            vars: Vec::new(),
            abi: crate::Abi::C,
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
        let mut b = Builder { func: &mut func, cur: BlockId(0), loc };
        let block = Place { base: Base::Deref(LocalId(0)), offset: OBJECT_HEADER, ty: MTy::I64 };
        self.dropping = true;
        if self.is_task(ty) {
            self.drop_task(&mut b, ty);
        } else if let Some(elem) = self.list_elem(ty) {
            self.rc_elems(&mut b, LocalId(0), elem, true);
        } else if self.is_class(ty) {
            let (id, _) = self.tys.adt_of(ty).unwrap();
            let early = self.frees_early(ty);
            let mut read = Vec::new();
            if let Some(class) = early {
                for i in (0..self.hir.adt(id).fields.len()).rev() {
                    let fty = self.field_ty(ty, i);
                    let Some((off, _)) = self.field(ty, i) else { continue };
                    if self.managed(fty) {
                        let local = b.local(MTy::Ptr);
                        let field = Operand::Copy(block.field(off, MTy::Ptr));
                        b.push(Stmt::Assign(local, Rvalue::Use(field)));
                        read.push((fty, Operand::Copy(local)));
                    }
                }
                let depth = Operand::Copy(Place::local(LocalId(2), MTy::I64));
                let class = Operand::Const(Const::Int(i64::from(class), MTy::I64));
                b.call(RuntimeFn::FreeEarly, vec![Operand::Copy(Place::local(LocalId(0), MTy::Ptr)), depth, class]);
            }
            for (fty, held) in read {
                match self.exact_plain_class(fty) {
                    Some(exact) => self.release_exact(&mut b, held, fty, exact),
                    None => b.call(RuntimeFn::ReleaseStr, vec![held]),
                }
            }
            // In reverse order of declaration (chapter 10.12).
            let fields = if early.is_some() { 0 } else { self.hir.adt(id).fields.len() };
            for i in (0..fields).rev() {
                let fty = self.field_ty(ty, i);
                let Some((off, mty)) = self.field(ty, i) else { continue };
                if self.is_weak(ty, i) {
                    b.call(RuntimeFn::WeakRelease, vec![Operand::Copy(block.field(off, mty))]);
                } else if let Some(exact) = self.exact_plain_class(fty) {
                    self.release_exact(&mut b, Operand::Copy(block.field(off, mty)), fty, exact);
                } else {
                    self.know_field(b.func, LocalId(0), OBJECT_HEADER + off, ty, i);
                    self.rc(&mut b, at(block.field(off, mty)), fty, true);
                }
            }
        } else if let Some(mty) = self.mty(ty) {
            self.rc(&mut b, at(Place { ty: mty, ..block }), ty, true);
        }
        self.dropping = false;
        let end = b.new_block();
        b.term_to(Terminator::Return, end);
        release_into_list(&mut func);
        func
    }

    /// In a drop function: release `held`, a list whose elements `drop`
    /// releases (`None` when they hold nothing). With the only reference of
    /// any kind to its block, the list dies here: its elements are released
    /// by a direct call and its memory is freed, as for a field's instance
    /// of a class known exactly ([`Lower::release_exact`]).
    fn release_list(&mut self, b: &mut Builder, held: Operand, drop: Option<FuncId>) {
        let drop = match drop {
            Some(f) => Operand::Const(Const::FuncAddr(f)),
            None => Operand::Const(Const::Int(0, MTy::Ptr)),
        };
        let list = Operand::Copy(Place::local(LocalId(1), MTy::Ptr));
        let depth = Operand::Copy(Place::local(LocalId(2), MTy::I64));
        let class = Operand::Const(Const::Int(crate::EXACT_LIST, MTy::I64));
        b.call(RuntimeFn::ReleaseExact, vec![held, list, depth, drop, class]);
    }

    /// In a drop function: release `held`, a field of type `ty`, whose class
    /// `exact_plain_class` told.
    fn release_exact(&mut self, b: &mut Builder, held: Operand, ty: Ty, (drop, class): (Option<FuncId>, u32)) {
        let of = if let Ty::Nullable(_) = ty { self.tys.inner(ty).unwrap() } else { ty };
        let class = if drop.is_some() && self.frees_early(of).is_some() { -i64::from(class) } else { i64::from(class) };
        let drop = match drop {
            Some(f) => Operand::Const(Const::FuncAddr(f)),
            None => Operand::Const(Const::Int(0, MTy::Ptr)),
        };
        let list = Operand::Copy(Place::local(LocalId(1), MTy::Ptr));
        let depth = Operand::Copy(Place::local(LocalId(2), MTy::I64));
        let class = Operand::Const(Const::Int(class, MTy::I64));
        b.call(RuntimeFn::ReleaseExact, vec![held, list, depth, drop, class]);
    }

    /// Retain, or release, the references `v` (a `ty`) holds.
    pub(super) fn rc(&mut self, b: &mut Builder, v: Val, ty: Ty, release: bool) {
        if matches!(v, Val::None) || !self.managed(ty) {
            return;
        }
        let pick = |retain: RuntimeFn, rel: RuntimeFn| if release { rel } else { retain };
        let word = self.program.ptr_bytes;
        let mem = |v: Val| match v {
            Val::Mem(p) => p,
            v => panic!("{v:?} is not an aggregate"),
        };
        match ty {
            Ty::Str => {
                let p = mem(v);
                b.call(pick(RuntimeFn::RetainStr, RuntimeFn::ReleaseStr), vec![Operand::Copy(p.field(0, MTy::Ptr))]);
            }
            Ty::Dyn(_) => {
                let p = mem(v);
                let args = vec![Operand::Copy(p.field(0, MTy::Ptr)), Operand::Copy(p.field(word, MTy::Ptr))];
                if release {
                    self.know_release(b.func, args[0], LetGo::Value(ty));
                }
                b.call(pick(RuntimeFn::RetainDyn, RuntimeFn::ReleaseDyn), args);
            }
            Ty::Fn(_) => {
                let env = Operand::Copy(mem(v).field(word, MTy::Ptr));
                if release {
                    self.know_release(b.func, env, LetGo::Value(ty));
                }
                b.call(pick(RuntimeFn::Retain, RuntimeFn::Release), vec![env]);
            }
            Ty::Nullable(_) if self.niche(ty) => self.rc_ptr(b, v, ty, release),
            Ty::Nullable(_) => {
                let p = mem(v);
                let inner = self.tys.inner(ty).unwrap();
                let (_, off) = self.nullable_layout(ty);
                let imty = self.mty(inner).unwrap();
                let (yes, join) = (b.new_block(), b.new_block());
                let cond = Operand::Copy(p.field(0, MTy::I8));
                b.term_to(Terminator::Branch { cond, then: yes, els: join }, yes);
                self.rc(b, at(p.field(off, imty)), inner, release);
                b.term_to(Terminator::Goto(join), join);
            }
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => self.rc_ptr(b, v, ty, release),
            _ => {
                let p = mem(v);
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                if def.kind == AdtKind::Value {
                    for i in 0..self.field_count(ty) {
                        let fty = self.field_ty(ty, i);
                        if let Some((off, mty)) = self.field(ty, i) {
                            self.rc(b, at(p.field(off, mty)), fty, release);
                        }
                    }
                    return;
                }
                let tag = self.tag_mty(id);
                let num = Num::Int { bits: (self.program.size_of(tag) * 8) as u8, signed: false };
                let shape: Vec<usize> = def.variants.iter().map(|v| v.fields.len()).collect();
                for (vi, n) in shape.into_iter().enumerate() {
                    let fields: Vec<Ty> = (0..n).map(|i| self.variant_field_ty(ty, vi, i)).collect();
                    if !fields.iter().any(|f| self.managed(*f)) {
                        continue;
                    }
                    let (yes, next) = (b.new_block(), b.new_block());
                    let is = b.local(MTy::I8);
                    let site = self.program.add_data(Vec::new());
                    let k = Operand::Const(Const::Int(vi as i64, tag));
                    b.push(Stmt::Assign(is, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(p.field(0, tag)), k, site)));
                    b.term_to(Terminator::Branch { cond: Operand::Copy(is), then: yes, els: next }, yes);
                    for (i, fty) in fields.into_iter().enumerate() {
                        if let Some((off, mty)) = self.variant_field(ty, vi, i) {
                            self.rc(b, at(p.field(off, mty)), fty, release);
                        }
                    }
                    b.term_to(Terminator::Goto(next), next);
                }
            }
        }
    }

    /// The function that retains the elements of a block of a list of
    /// type `ty`, after the block was copied; `None` when they hold no
    /// references.
    pub(super) fn retain_elems_fn(&mut self, ty: Ty) -> Option<FuncId> {
        if let Some(d) = self.retains.get(&ty) {
            return *d;
        }
        let elem = self.list_elem(ty).expect("a list");
        let d = self.managed(elem).then(|| self.new_func(Work::RetainElems(ty)));
        self.retains.insert(ty, d);
        d
    }

    /// The function made by `Work::RetainElems(ty)`.
    pub(super) fn retain_elems_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let mut func = self.drop_glue(ty, id, package);
        func.name = format!("retain elements of {}", self.show(ty));
        func.symbol = func.symbol.replacen("drop", "retain", 1);
        func.blocks = vec![Block::default()];
        func.locals = vec![MTy::Ptr];
        func.params = vec![LocalId(0)];
        let elem = self.list_elem(ty).unwrap();
        let loc = func.loc;
        let mut b = Builder { func: &mut func, cur: BlockId(0), loc };
        self.rc_elems(&mut b, LocalId(0), elem, false);
        let end = b.new_block();
        b.term_to(Terminator::Return, end);
        func
    }

    /// Retain or release every element of the list block in `block`.
    fn rc_elems(&mut self, b: &mut Builder, block: LocalId, elem: Ty, release: bool) {
        self.each_elem(b, block, elem, &mut |l, b, place| l.rc(b, at(place), elem, release));
    }

    /// Run `body` with the place of each element of the list block in
    /// `block`.
    fn each_elem(
        &mut self,
        b: &mut Builder,
        block: LocalId,
        elem: Ty,
        body: &mut dyn FnMut(&mut Self, &mut Builder, Place),
    ) {
        let Some(emty) = self.mty(elem) else { return };
        let size = self.program.size_of(emty);
        let num = self.ptr_num();
        let site = self.program.add_data(Vec::new());
        let len = b.local(MTy::Ptr);
        let base = Place { base: Base::Deref(block), offset: 0, ty: MTy::Ptr };
        b.push(Stmt::Assign(len, Rvalue::Use(Operand::Copy(base.field(crate::LIST_LEN, MTy::Ptr)))));
        let at_elem = b.local(MTy::Ptr);
        let first = Operand::Const(Const::Int(i64::from(crate::LIST_ELEMS), MTy::Ptr));
        b.push(Stmt::Assign(
            at_elem,
            Rvalue::Bin(BinOp::Add, num, Operand::Copy(Place::local(block, MTy::Ptr)), first, site),
        ));
        let end = b.local(MTy::Ptr);
        let bytes = b.local(MTy::Ptr);
        let k = Operand::Const(Const::Int(i64::from(size), MTy::Ptr));
        b.push(Stmt::Assign(bytes, Rvalue::Bin(BinOp::Mul, num, Operand::Copy(len), k, site)));
        b.push(Stmt::Assign(end, Rvalue::Bin(BinOp::Add, num, Operand::Copy(at_elem), Operand::Copy(bytes), site)));
        let (head, body_b, exit) = (b.new_block(), b.new_block(), b.new_block());
        b.term_to(Terminator::Goto(head), head);
        let more = b.local(MTy::I8);
        b.push(Stmt::Assign(more, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(at_elem), Operand::Copy(end), site)));
        b.term_to(Terminator::Branch { cond: Operand::Copy(more), then: body_b, els: exit }, body_b);
        let Base::Local(p) = at_elem.base else { unreachable!() };
        body(self, b, Place { base: Base::Deref(p), offset: 0, ty: emty });
        b.push(Stmt::Assign(at_elem, Rvalue::Bin(BinOp::Add, num, Operand::Copy(at_elem), k, site)));
        b.term_to(Terminator::Goto(head), exit);
    }

    /// The type information for a heap block holding a `ty`; `None` when
    /// the block holds nothing to release or visit.
    pub(super) fn type_info(&mut self, ty: Ty) -> Option<TypeInfoId> {
        if let Some(i) = self.infos.get(&ty) {
            return *i;
        }
        let drop = self.drop_fn(ty);
        let trace = self.trace_fn(ty);
        let close = self.close_fn(ty);
        let cyclic = self.is_class(ty) && self.may_cycle(ty);
        let methods = self.method_table(ty);
        // A class in a hierarchy always has type information, which type
        // tests walk up (chapter 2.16).
        let line = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())).filter(|(a, _)| {
            let def = self.hir.adt(*a);
            def.kind == AdtKind::Class && (def.open || def.parent.is_some())
        });
        let parent = line.as_ref().and_then(|(a, args)| {
            let def = self.hir.adt(*a);
            let p = def.parent?;
            let s: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(args.iter().copied()).collect();
            Some(self.tys.subst(p, &s))
        });
        let parent = parent.and_then(|p| self.type_info(p));
        let needed = drop.is_some() || trace.is_some() || cyclic || close.is_some() || !methods.is_empty();
        let info = (needed || line.is_some()).then(|| {
            let name = self.show(ty);
            // A list of strings holds nothing that holds anything in turn.
            let shallow = close.is_none() && self.list_elem(ty) == Some(Ty::Str);
            self.program.type_infos.push(TypeInfo {
                name,
                drop,
                trace,
                cyclic,
                shallow,
                seen: false,
                close,
                methods,
                parent,
            });
            TypeInfoId(self.program.type_infos.len() as u32 - 1)
        });
        self.infos.insert(ty, info);
        info
    }

    /// The parts of a heap block holding a `ty`: a class's fields, a
    /// list's elements, or a boxed value.
    fn parts(&mut self, ty: Ty) -> Vec<Ty> {
        if let Some(elem) = self.list_elem(ty) {
            return vec![elem];
        }
        if self.is_class(ty) {
            let (id, _) = self.tys.adt_of(ty).unwrap();
            let n = self.hir.adt(id).fields.len();
            let strong: Vec<usize> = (0..n).filter(|i| !self.is_weak(ty, *i)).collect();
            return strong.into_iter().map(|i| self.field_ty(ty, i)).collect();
        }
        vec![ty]
    }

    /// Whether a value of `ty` references heap blocks the cycle collector
    /// visits: class instances, lists and trait values.
    fn holds_refs(&mut self, ty: Ty) -> bool {
        match ty {
            Ty::Str => false,
            Ty::Dyn(_) | Ty::Fn(_) => true,
            Ty::Nullable(_) => {
                let inner = self.tys.inner(ty).unwrap();
                self.holds_refs(inner)
            }
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => true,
            Ty::Adt(_) | Ty::App(_) => {
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                let own = if def.kind == AdtKind::Value { self.field_count(ty) } else { def.fields.len() };
                let def = self.hir.adt(id);
                let shape: Vec<Vec<usize>> = std::iter::once((0..own).collect())
                    .chain(def.variants.iter().map(|v| (0..v.fields.len()).collect()))
                    .collect();
                shape.into_iter().enumerate().any(|(k, fields)| {
                    fields.into_iter().any(|i| {
                        let f = if k == 0 { self.field_ty(ty, i) } else { self.variant_field_ty(ty, k - 1, i) };
                        self.holds_refs(f)
                    })
                })
            }
            _ => false,
        }
    }

    /// Whether an instance of the class `ty` can be part of a cycle of
    /// strong references (chapter 10.5).
    ///
    /// A cycle needs at least one reference that was stored after the
    /// object it points to was built: an object cannot be passed anywhere
    /// until its construction ends (chapter 4.2), so references stored by
    /// constructors only ever point to older objects. Such a later store
    /// can only go into a `var` field, a list element, or something whose
    /// contents the compiler cannot see (a trait value, a closure, an
    /// instance of an open class's subclass). So a class reaches itself in
    /// a cycle only along a path through one of those; a class whose
    /// references back to itself are all `let`, such as a tree node, is
    /// never a candidate and never visited by the collector.
    fn may_cycle(&mut self, ty: Ty) -> bool {
        if let Some(c) = self.cyclic.get(&ty) {
            return *c;
        }
        let mut seen = Vec::new();
        let parts = self.strong_parts(ty);
        let c = parts.into_iter().any(|(p, mutable)| self.reaches(p, ty, mutable, &mut seen));
        self.cyclic.insert(ty, c);
        c
    }

    /// The types a block holding a `ty` references strongly, each with
    /// whether the reference can be stored after construction.
    fn strong_parts(&mut self, ty: Ty) -> Vec<(Ty, bool)> {
        if let Some(elem) = self.list_elem(ty) {
            return vec![(elem, true)];
        }
        if self.is_class(ty) {
            let (id, _) = self.tys.adt_of(ty).unwrap();
            let fields: Vec<bool> = self.hir.adt(id).fields.iter().map(|f| f.mutable).collect();
            let strong: Vec<(usize, bool)> =
                fields.into_iter().enumerate().filter(|(i, _)| !self.is_weak(ty, *i)).collect();
            return strong.into_iter().map(|(i, m)| (self.field_ty(ty, i), m)).collect();
        }
        vec![(ty, false)]
    }

    /// Whether a value of `ty`, reached along a path that went through a
    /// later store when `mutable`, can reference `target` along a path
    /// with such a store.
    fn reaches(&mut self, ty: Ty, target: Ty, mutable: bool, seen: &mut Vec<(Ty, bool)>) -> bool {
        match ty {
            Ty::Dyn(_) | Ty::Fn(_) => true,
            Ty::Nullable(_) => {
                let inner = self.tys.inner(ty).unwrap();
                self.reaches(inner, target, mutable, seen)
            }
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => {
                if ty == target {
                    return mutable;
                }
                if self.tys.adt_of(ty).is_some_and(|(id, _)| self.hir.adt(id).open) {
                    // A subclass may add `var` fields the compiler does not
                    // see here.
                    return true;
                }
                if seen.contains(&(ty, mutable)) {
                    return false;
                }
                seen.push((ty, mutable));
                let parts = self.strong_parts(ty);
                parts.into_iter().any(|(p, m)| self.reaches(p, target, mutable || m, seen))
            }
            Ty::Adt(_) | Ty::App(_) => {
                if seen.contains(&(ty, mutable)) {
                    return false;
                }
                seen.push((ty, mutable));
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                // A value's fields change only with the place that holds
                // it, whose `mutable` this path carries already.
                let (nf, shape): (usize, Vec<usize>) =
                    (def.fields.len(), def.variants.iter().map(|v| v.fields.len()).collect());
                let mut fields: Vec<Ty> = Vec::new();
                for i in 0..nf {
                    fields.push(self.field_ty(ty, i));
                }
                for (v, n) in shape.into_iter().enumerate() {
                    for i in 0..n {
                        fields.push(self.variant_field_ty(ty, v, i));
                    }
                }
                fields.into_iter().any(|f| self.reaches(f, target, mutable, seen))
            }
            _ => false,
        }
    }

    /// Whether letting go of a value of `ty` may let go of a task, in a
    /// collection or a field, at any depth. What a function value or an
    /// `any Trait` holds is not known here.
    pub(super) fn holds_task(&mut self, ty: Ty) -> bool {
        if let Some(known) = self.tasks_held.get(&ty) {
            return *known;
        }
        let holds = self.reaches_task(ty, &mut Vec::new());
        self.tasks_held.insert(ty, holds);
        holds
    }

    fn reaches_task(&mut self, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        if self.is_task(ty) {
            return true;
        }
        let parts: Vec<Ty> = match ty {
            Ty::Nullable(_) => vec![self.tys.inner(ty).unwrap()],
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => {
                self.strong_parts(ty).into_iter().map(|(p, _)| p).collect()
            }
            Ty::Adt(_) | Ty::App(_) => {
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                let own = def.fields.len();
                let variants: Vec<usize> = def.variants.iter().map(|v| v.fields.len()).collect();
                let mut parts: Vec<Ty> = (0..own).map(|i| self.field_ty(ty, i)).collect();
                for (v, n) in variants.into_iter().enumerate() {
                    parts.extend((0..n).map(|i| self.variant_field_ty(ty, v, i)));
                }
                parts
            }
            _ => return false,
        };
        if seen.contains(&ty) {
            return false;
        }
        seen.push(ty);
        parts.into_iter().any(|p| self.reaches_task(p, seen))
    }

    /// In a program built for a recorded run, once every type it uses is
    /// known: mark the type information of the blocks whose end the
    /// program can see ([`TypeInfo::seen`]).
    pub(super) fn mark_seen(&mut self) {
        // The classes a `weak` field of the program refers to.
        let mut weak: Vec<hir::AdtId> = Vec::new();
        let classes: Vec<Ty> = self.infos.keys().copied().collect();
        for &ty in &classes {
            if !self.is_class(ty) {
                continue;
            }
            let (id, _) = self.tys.adt_of(ty).unwrap();
            for i in 0..self.hir.adt(id).fields.len() {
                if self.is_weak(ty, i) {
                    let field = self.field_ty(ty, i);
                    let inner = self.tys.inner(field).unwrap_or(field);
                    weak.extend(self.tys.adt_of(inner).map(|(a, _)| a));
                }
            }
        }
        for ty in classes {
            if let Some(Some(info)) = self.infos.get(&ty).copied() {
                let seen = self.end_seen(ty, &weak, &mut Vec::new());
                self.program.type_infos[info.0 as usize].seen = seen;
            }
        }
        let envs: Vec<(Vec<Slot>, TypeInfoId)> =
            self.envs.iter().filter_map(|(slots, info)| Some((slots.clone(), (*info)?))).collect();
        for (slots, info) in envs {
            let seen = slots.iter().any(|s| match s {
                // What the cell of a captured `var` holds is not known here.
                Slot::Cell => true,
                Slot::Val(t) => self.end_seen(*t, &weak, &mut Vec::new()),
            });
            self.program.type_infos[info.0 as usize].seen = seen;
        }
    }

    /// Whether the program can see that a value of `ty` was let go of for
    /// the last time: something in it runs a `close()`, is a task, or is an
    /// instance of a class in `weak`, which a weak reference may name. What
    /// a function value, an `any Trait` or an instance of an `open` class
    /// holds is not known, so it counts.
    fn end_seen(&mut self, ty: Ty, weak: &[hir::AdtId], seen: &mut Vec<Ty>) -> bool {
        if matches!(ty, Ty::Dyn(_) | Ty::Fn(_)) || self.is_task(ty) {
            return true;
        }
        if seen.contains(&ty) {
            return false;
        }
        let parts: Vec<Ty> = match ty {
            Ty::Nullable(_) => vec![self.tys.inner(ty).unwrap()],
            _ if self.is_class(ty) => {
                if self.close_method(ty).is_some() {
                    return true;
                }
                let (id, _) = self.tys.adt_of(ty).unwrap();
                if self.hir.adt(id).open {
                    return true;
                }
                // An instance that holds nothing has no type information,
                // and a replay needs no order for it: a weak reference to
                // it reads what the recording says (`dovy_rt_weak_load`).
                if weak.contains(&id) && matches!(self.infos.get(&ty), Some(Some(_))) {
                    return true;
                }
                self.strong_parts(ty).into_iter().map(|(p, _)| p).collect()
            }
            _ if self.list_elem(ty).is_some() => vec![self.list_elem(ty).unwrap()],
            Ty::Adt(_) | Ty::App(_) => {
                let (id, _) = self.tys.adt_of(ty).unwrap();
                let def = self.hir.adt(id);
                let own = def.fields.len();
                let variants: Vec<usize> = def.variants.iter().map(|v| v.fields.len()).collect();
                let mut parts: Vec<Ty> = (0..own).map(|i| self.field_ty(ty, i)).collect();
                for (v, n) in variants.into_iter().enumerate() {
                    parts.extend((0..n).map(|i| self.variant_field_ty(ty, v, i)));
                }
                parts
            }
            _ => return false,
        };
        seen.push(ty);
        parts.into_iter().any(|p| self.end_seen(p, weak, seen))
    }

    /// The function that visits the blocks a heap block holding a `ty`
    /// references; `None` when it references none.
    fn trace_fn(&mut self, ty: Ty) -> Option<FuncId> {
        if let Some(t) = self.traces.get(&ty) {
            return *t;
        }
        let parts = self.parts(ty);
        let holds = parts.into_iter().any(|p| self.holds_refs(p));
        let t = holds.then(|| self.new_func(Work::Trace(ty)));
        self.traces.insert(ty, t);
        t
    }

    /// The function made by `Work::Trace(ty)`: takes the block's address
    /// and the function to call with each block it references.
    pub(super) fn trace_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let mut func = self.drop_glue(ty, id, package);
        func.name = format!("trace {}", self.show(ty));
        func.symbol = func.symbol.replacen("drop", "trace", 1);
        func.blocks = vec![Block::default()];
        func.locals = vec![MTy::Ptr, MTy::Ptr];
        func.params = vec![LocalId(0), LocalId(1)];
        let loc = func.loc;
        let mut b = Builder { func: &mut func, cur: BlockId(0), loc };
        let visit = Place::local(LocalId(1), MTy::Ptr);
        let block = Place { base: Base::Deref(LocalId(0)), offset: OBJECT_HEADER, ty: MTy::I64 };
        if let Some(elem) = self.list_elem(ty) {
            self.each_elem(&mut b, LocalId(0), elem, &mut |l, b, place| l.visit(b, at(place), elem, visit));
        } else if self.is_class(ty) {
            let (adt, _) = self.tys.adt_of(ty).unwrap();
            for i in 0..self.hir.adt(adt).fields.len() {
                let fty = self.field_ty(ty, i);
                if self.is_weak(ty, i) {
                    continue;
                }
                if let Some((off, mty)) = self.field(ty, i) {
                    self.visit(&mut b, at(block.field(off, mty)), fty, visit);
                }
            }
        } else if let Some(mty) = self.mty(ty) {
            self.visit(&mut b, at(Place { ty: mty, ..block }), ty, visit);
        }
        let end = b.new_block();
        b.term_to(Terminator::Return, end);
        func
    }

    /// Call `visit` with each block `v`, a `ty`, references.
    fn visit(&mut self, b: &mut Builder, v: Val, ty: Ty, visit: Place) {
        if matches!(v, Val::None) || !self.holds_refs(ty) {
            return;
        }
        let word = self.program.ptr_bytes;
        let call = |b: &mut Builder, block: Operand| {
            b.push(Stmt::Call { dest: None, callee: Callee::IndirectC(visit), args: vec![block] });
        };
        let mem = |v: Val| match v {
            Val::Mem(p) => p,
            v => panic!("{v:?} is not an aggregate"),
        };
        match ty {
            Ty::Dyn(_) => {
                let p = mem(v);
                let table = b.local(MTy::Ptr);
                b.push(Stmt::Assign(table, Rvalue::Use(Operand::Copy(p.field(word, MTy::Ptr)))));
                let site = self.program.add_data(Vec::new());
                let num = self.ptr_num();
                let set = b.local(MTy::I8);
                let null = Operand::Const(Const::Int(0, MTy::Ptr));
                b.push(Stmt::Assign(set, Rvalue::Bin(BinOp::Ne, num, Operand::Copy(table), null, site)));
                let (yes, join) = (b.new_block(), b.new_block());
                b.term_to(Terminator::Branch { cond: Operand::Copy(set), then: yes, els: join }, yes);
                let LocalId(t) = match table.base {
                    Base::Local(l) => l,
                    Base::Deref(_) => unreachable!(),
                };
                let off = Place { base: Base::Deref(LocalId(t)), offset: word, ty: MTy::Ptr };
                let block = b.local(MTy::Ptr);
                let data = Operand::Copy(p.field(0, MTy::Ptr));
                b.push(Stmt::Assign(block, Rvalue::Bin(BinOp::Sub, num, data, Operand::Copy(off), site)));
                call(b, Operand::Copy(block));
                b.term_to(Terminator::Goto(join), join);
            }
            Ty::Fn(_) => {
                let p = mem(v);
                call(b, Operand::Copy(p.field(word, MTy::Ptr)));
            }
            Ty::Nullable(_) if self.niche(ty) => {
                if let Val::Op(o) = v {
                    call(b, o);
                }
            }
            Ty::Nullable(_) => {
                let p = mem(v);
                let inner = self.tys.inner(ty).unwrap();
                let (_, off) = self.nullable_layout(ty);
                let imty = self.mty(inner).unwrap();
                let (yes, join) = (b.new_block(), b.new_block());
                let cond = Operand::Copy(p.field(0, MTy::I8));
                b.term_to(Terminator::Branch { cond, then: yes, els: join }, yes);
                self.visit(b, at(p.field(off, imty)), inner, visit);
                b.term_to(Terminator::Goto(join), join);
            }
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => {
                if let Val::Op(o) = v {
                    call(b, o);
                }
            }
            _ => {
                let p = mem(v);
                let (id, _) = self.tys.adt_of(ty).unwrap();
                if self.hir.adt(id).kind == AdtKind::Value {
                    for i in 0..self.field_count(ty) {
                        let fty = self.field_ty(ty, i);
                        if let Some((off, mty)) = self.field(ty, i) {
                            self.visit(b, at(p.field(off, mty)), fty, visit);
                        }
                    }
                    return;
                }
                let tag = self.tag_mty(id);
                let num = Num::Int { bits: (self.program.size_of(tag) * 8) as u8, signed: false };
                let shape: Vec<usize> = self.hir.adt(id).variants.iter().map(|v| v.fields.len()).collect();
                for (vi, n) in shape.into_iter().enumerate() {
                    let fields: Vec<Ty> = (0..n).map(|i| self.variant_field_ty(ty, vi, i)).collect();
                    if !fields.iter().any(|f| self.holds_refs(*f)) {
                        continue;
                    }
                    let (yes, next) = (b.new_block(), b.new_block());
                    let is = b.local(MTy::I8);
                    let site = self.program.add_data(Vec::new());
                    let k = Operand::Const(Const::Int(vi as i64, tag));
                    b.push(Stmt::Assign(is, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(p.field(0, tag)), k, site)));
                    b.term_to(Terminator::Branch { cond: Operand::Copy(is), then: yes, els: next }, yes);
                    for (i, fty) in fields.into_iter().enumerate() {
                        if let Some((off, mty)) = self.variant_field(ty, vi, i) {
                            self.visit(b, at(p.field(off, mty)), fty, visit);
                        }
                    }
                    b.term_to(Terminator::Goto(next), next);
                }
            }
        }
    }

    fn rc_ptr(&mut self, b: &mut Builder, v: Val, ty: Ty, release: bool) {
        let o = match v {
            Val::Op(Operand::Const(Const::Int(0, _))) => return,
            Val::Op(o) => o,
            v => panic!("{v:?} is not a reference"),
        };
        // What a drop function holds the last reference to, it destroys in
        // place: a list, and an instance of a class known exactly.
        if release {
            self.know_release(b.func, o, LetGo::Value(ty));
        }
        // Only what the marks know of: they tell what letting go of it runs
        // (`effects`), and a value a `with` set has none.
        let known = matches!(o, Operand::Copy(p) if b.func.marks.releases.iter().any(|(at, off, _)| *at == p.base && *off == p.offset));
        if release && self.dropping && known {
            if self.list_elem(ty).is_some() {
                let drop = self.drop_fn(ty);
                return self.release_list(b, o, drop);
            }
            if let Some(exact) = self.exact_plain_class(ty) {
                return self.release_exact(b, o, ty, exact);
            }
        }
        b.call(if release { RuntimeFn::Release } else { RuntimeFn::Retain }, vec![o]);
    }
}

impl FnLower<'_, '_> {
    fn emit_rc(&mut self, v: Val, ty: Ty, release: bool) {
        let mut b = Builder { func: &mut self.func, cur: self.cur, loc: self.loc };
        self.l.rc(&mut b, v, ty, release);
        self.cur = b.cur;
    }

    pub(super) fn retain(&mut self, v: Val, ty: Ty) {
        self.name_kept(v);
        self.emit_rc(v, ty, false);
    }

    pub(super) fn release(&mut self, v: Val, ty: Ty) {
        self.emit_rc(v, ty, true);
    }

    /// Record `v`, a new temporary, as owned by the current statement.
    pub(super) fn own(&mut self, v: Val, ty: Ty) -> Val {
        if self.l.managed(ty)
            && let Some(p) = place_of(v)
        {
            if let Place { base: Base::Local(l), offset: 0, .. } = p {
                self.note_refs(l, ty);
            }
            self.owned.push((p, ty));
        }
        v
    }

    /// `v` with a reference the caller keeps: an owned temporary of the
    /// current scope is moved, anything else is retained.
    pub(super) fn take(&mut self, v: Val, ty: Ty) -> Val {
        if !self.l.managed(ty) {
            return v;
        }
        let start = self.temp_scopes.last().copied().unwrap_or(0);
        if let Some(p) = place_of(v)
            && let Some(i) = self.owned[start..].iter().position(|(q, _)| *q == p)
        {
            self.owned.remove(start + i);
            return v;
        }
        if !self.literal(v) {
            self.retain(v, ty);
        }
        v
    }

    /// `v` copied to a temporary that owns a reference of its own, unless
    /// it is one already.
    pub(super) fn pin(&mut self, v: Val, ty: Ty) -> Val {
        let Some(p) = place_of(v) else { return v };
        if self.literal(v) || self.owned.iter().any(|(q, _)| *q == p) {
            return v;
        }
        self.retain(v, ty);
        let t = self.temp(p.ty);
        self.store(t, v);
        if let Base::Local(l) = t.base {
            self.pins.insert(l);
        }
        self.own(at(t), ty)
    }

    pub(super) fn open_temps(&mut self) {
        self.temp_scopes.push(self.owned.len());
    }

    /// Release the temporaries made since the matching `open_temps`.
    pub(super) fn close_temps(&mut self) {
        let start = self.temp_scopes.pop().expect("an open scope");
        let done: Vec<(Place, Ty)> = self.owned.drain(start..).collect();
        for (p, ty) in done.into_iter().rev() {
            self.release(at(p), ty);
        }
    }

    /// Close the scope `v` was computed in, before code that may change
    /// what its other temporaries hold: a call's receiver kept until the
    /// end of the statement would make a branch that changes it copy it
    /// (chapter 25.5). `v` itself stays owned, by the scope around.
    pub(super) fn settle(&mut self, v: Val, ty: Ty) -> Val {
        let start = *self.temp_scopes.last().expect("an open scope");
        let alone = |owned: &[(Place, Ty)]| owned.iter().all(|(q, _)| place_of(v) == Some(*q));
        if alone(&self.owned[start..]) {
            self.temp_scopes.pop();
            return v;
        }
        let v = if self.l.managed(ty) { self.pin(v, ty) } else { self.snapshot(v) };
        let at = self.owned[start..].iter().position(|(q, _)| place_of(v) == Some(*q));
        let kept = at.map(|i| self.owned.remove(start + i));
        self.close_temps();
        self.owned.extend(kept);
        v
    }

    /// The `Bool` `e`, with the temporaries made for it released before
    /// the code that depends on it.
    pub(super) fn condition(&mut self, e: ExprId) -> Operand {
        if let Some(known) = self.known_bool(e) {
            return self.int(known as i64, MTy::I8);
        }
        self.open_temps();
        let v = self.expr(e);
        let v = self.settle(v, Ty::Bool);
        self.op(v, MTy::I8)
    }

    /// The value `e` of which a branch follows, with the temporaries made
    /// for it released first when the branch may change what they hold.
    pub(super) fn subject(&mut self, e: ExprId, branch: ExprId) -> Val {
        if !self.may_write(branch) {
            return self.expr(e);
        }
        self.open_temps();
        let v = self.expr(e);
        self.settle(v, self.ty(e))
    }

    /// Compute a branch's value into `result`, releasing the branch's own
    /// temporaries before it joins the others.
    pub(super) fn branch_into(&mut self, result: Option<Place>, ty: Ty, f: impl FnOnce(&mut Self) -> Val) {
        self.open_temps();
        let v = f(self);
        if let Some(r) = result {
            // A branch that is `null`, typed `Null`, has no value of its
            // own: it stores the null of the result's type.
            let v = if matches!(v, Val::None) && matches!(ty, Ty::Nullable(_)) { self.null_of(ty) } else { v };
            let v = self.take(v, ty);
            self.store(r, v);
        }
        self.close_temps();
    }

    /// Close a temporary scope whose code ends in a failure, whose
    /// handler releases the temporaries.
    pub(super) fn forget_temps(&mut self) {
        let start = self.temp_scopes.pop().expect("an open scope");
        self.owned.truncate(start);
    }

    pub(super) fn open_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    /// End a block whose value is `v`: release its variables, after
    /// moving the value out if it may be one of them.
    pub(super) fn close_scope(&mut self, v: Val, ty: Ty) -> Val {
        if self.scopes.last().expect("an open scope").is_empty() {
            self.scopes.pop();
            return v;
        }
        let v = match place_of(v) {
            // A number, or a value without references, read out of a
            // variable that ends here or of what one holds.
            Some(p) if !self.l.managed(ty) && self.ends_with_scope(p) => {
                let t = self.temp(p.ty);
                self.store(t, v);
                at(t)
            }
            _ => self.keep(v, ty),
        };
        // A block that reaches its end waits for the tasks it started,
        // and fails if one failed (chapter 11.3).
        self.wait_tasks(self.scopes.len() - 1);
        let vars = self.scopes.pop().expect("an open scope");
        for (i, &(l, lty)) in vars.iter().enumerate().rev() {
            if self.rooms.contains_key(&l) {
                // What fails on the way finds it still there, and those
                // before it.
                self.scopes.push(vars[..=i].to_vec());
                self.leave_rooms(l);
                self.scopes.pop();
            }
            self.release_var(l, lty);
        }
        v
    }

    /// Whether releasing the variables of the innermost scope may end what
    /// is at `p`: part of one of them, or memory a pointer leads to.
    fn ends_with_scope(&self, p: Place) -> bool {
        match p.base {
            Base::Local(l) => self.scopes.last().expect("an open scope").iter().any(|(v, _)| *v == l),
            Base::Deref(_) => true,
        }
    }

    /// A `let` variable owns its value from here to the end of its block.
    pub(super) fn add_var(&mut self, l: LocalId, ty: Ty) {
        if self.l.managed(ty) {
            self.scopes.last_mut().expect("an open scope").push((l, ty));
        }
    }

    /// `v`, moved to a temporary of its own if it may be a variable's or
    /// a block's, so that code may still fail before it is used.
    pub(super) fn keep(&mut self, v: Val, ty: Ty) -> Val {
        match (place_of(v), self.l.managed(ty)) {
            (Some(p), true) => {
                let v = self.take(v, ty);
                let t = self.temp(p.ty);
                self.store(t, v);
                self.own(at(t), ty)
            }
            _ => v,
        }
    }

    /// The variables of the scopes from `from` on that hold a task.
    pub(super) fn task_vars(&self, from: usize) -> Vec<LocalId> {
        self.scopes[from..]
            .iter()
            .flatten()
            .filter(|(l, ty)| self.l.is_task(*ty) && !self.cell_locals.contains(l))
            .map(|(l, _)| *l)
            .collect()
    }

    /// Wait for the tasks held by variables of the scopes from `from` on:
    /// a block's end, and leaving it by `return`, `break`, `continue` or
    /// `?`, wait for the tasks it started (chapter 11.3).
    pub(super) fn wait_tasks(&mut self, from: usize) {
        if self.in_handler {
            // A handler cancels each task as it releases it, and the drop
            // waits (`release_var`).
            return;
        }
        for l in self.task_vars(from).into_iter().rev() {
            let p = Place::local(l, self.func.locals[l.0 as usize]);
            let at = self.int(i64::from(super::task::TASK_FIBER), MTy::Ptr);
            let args = vec![Operand::Copy(p), at];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::TaskWait), args });
        }
    }

    pub(super) fn release_var(&mut self, l: LocalId, ty: Ty) {
        if let Some(close) = self.uses.get(&l).copied() {
            self.close_use(close);
        }
        let p = Place::local(l, self.func.locals[l.0 as usize]);
        if self.in_handler && self.l.is_task(ty) {
            // A failing scope cancels its tasks before waiting for them
            // (chapter 11.3), even one something else holds as well.
            let at = self.int(i64::from(super::task::TASK_FIBER), MTy::Ptr);
            let args = vec![Operand::Copy(p), at];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::TaskCancel), args });
        }
        let failing = self.tasks_failing(ty);
        if self.cell_locals.contains(&l) {
            let args = vec![Operand::Copy(p)];
            self.l.know_release(&mut self.func, args[0], LetGo::Cell(ty));
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Release), args });
        } else {
            self.release(at(p), ty);
        }
        self.tasks_failed(failing);
        self.zero(p);
    }

    /// Release what a handler owns, cancelling the tasks that go with it.
    pub(super) fn release_failing(&mut self, p: Place, ty: Ty) {
        let failing = self.tasks_failing(ty);
        self.release(at(p), ty);
        self.tasks_failed(failing);
    }

    /// In a handler, before a `ty` that may hold tasks is let go of: a
    /// failing block cancels its tasks before waiting for them, those in a
    /// list or an object too (chapter 11.3). What `tasks_failed` puts back.
    fn tasks_failing(&mut self, ty: Ty) -> Option<Place> {
        if !self.in_handler || !self.l.holds_task(ty) {
            return None;
        }
        let was = self.new_local(MTy::I64);
        let was = Place::local(was, MTy::I64);
        let args = vec![self.int(-1, MTy::I64)];
        self.push(Stmt::Call { dest: Some(was), callee: Callee::Runtime(RuntimeFn::TasksFailing), args });
        Some(was)
    }

    fn tasks_failed(&mut self, was: Option<Place>) {
        if let Some(was) = was {
            let args = vec![Operand::Copy(was)];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::TasksFailing), args });
        }
    }

    /// Release the temporaries and variables of the scopes from these
    /// depths on, for code that leaves them (`return`, `break`, `?`).
    pub(super) fn unwind(&mut self, temps: usize, scopes: usize) {
        self.unwind_to(temps, scopes, false);
    }

    /// [`Self::unwind`], for a `continue` when `again` is true: the loop's
    /// next turn takes the blocks of its lists.
    pub(super) fn unwind_to(&mut self, temps: usize, scopes: usize, again: bool) {
        let owned: Vec<(Place, Ty)> = self.owned[temps..].to_vec();
        for (p, ty) in owned.into_iter().rev() {
            self.release(at(p), ty);
        }
        let vars: Vec<(LocalId, Ty)> = self.scopes[scopes..].iter().flatten().copied().collect();
        for (l, ty) in vars.into_iter().rev() {
            if again {
                self.leave_rooms(l);
            }
            self.release_var(l, ty);
        }
    }

    /// Fill a place with zero bytes.
    pub(super) fn zero(&mut self, p: Place) {
        let MTy::Agg(l) = p.ty else {
            let z = match p.ty {
                MTy::F32 => Const::F32(0.0),
                MTy::F64 => Const::F64(0.0),
                t => Const::Int(0, t),
            };
            self.assign(p, Rvalue::Use(Operand::Const(z)));
            return;
        };
        let (size, align) = (self.l.program.layout(l).size, self.l.program.layout(l).align);
        let mut off = 0;
        for (w, t) in [(8, MTy::I64), (4, MTy::I32), (2, MTy::I16), (1, MTy::I8)] {
            if align < w && w > 1 {
                continue;
            }
            while off + w <= size {
                self.assign(p.field(off, t), Rvalue::Use(Operand::Const(Const::Int(0, t))));
                off += w;
            }
        }
    }

    /// The same for a body the compiler writes, which stores them whole.
    pub(super) fn own_given(&mut self, given: &[bool]) {
        for (p, _) in self.params.clone().into_iter().zip(given).filter(|(_, g)| **g) {
            let Some(l) = self.locals[p.0 as usize] else { continue };
            self.func.given.push(l);
            self.own(at(Place::local(l, self.func.locals[l.0 as usize])), self.local_tys[p.0 as usize]);
        }
    }

    /// The parameters that own what they are given: let go of when the
    /// function ends, however it ends.
    pub(super) fn hold_given(&mut self, given: &[bool]) {
        for (p, _) in self.params.clone().into_iter().zip(given).filter(|(_, g)| **g) {
            let Some(l) = self.locals[p.0 as usize] else { continue };
            let ty = self.local_tys[p.0 as usize];
            self.func.given.push(l);
            self.add_var(l, ty);
        }
    }

    /// Zero the variables that will own references, and take a reference
    /// to each `var` parameter, which the body may replace.
    pub(super) fn start_ownership(&mut self) {
        self.find_borrowers();
        self.doubted = self.others_change();
        for (i, def) in self.body.locals.iter().enumerate() {
            let Some(l) = self.locals[i] else { continue };
            if self.cells[i] {
                self.zero(Place::local(l, MTy::Ptr));
                continue;
            }
            let ty = self.local_tys[i];
            let param = self.params.contains(&hir::LocalId(i as u32));
            if !self.l.managed(ty) || self.by_ref(hir::LocalId(i as u32)) {
                continue;
            }
            if self.func.given.contains(&l) {
                continue;
            }
            let p = Place::local(l, self.func.locals[l.0 as usize]);
            if !param {
                self.zero(p);
            } else if def.mutable {
                self.retain(at(p), ty);
                self.add_var(l, ty);
            }
        }
    }
}

impl Lower<'_> {
    /// The type information of a closure's environment, or of a captured
    /// `var`'s cell, holding these slots.
    pub(super) fn env_info(&mut self, slots: &[Slot]) -> Option<TypeInfoId> {
        if let Some(i) = self.envs.get(slots) {
            return *i;
        }
        let mut drop = false;
        let mut trace = false;
        for s in slots {
            match s {
                Slot::Cell => (drop, trace) = (true, true),
                Slot::Val(t) => {
                    drop |= self.managed(*t);
                    trace |= self.holds_refs(*t);
                }
            }
        }
        let drop = drop.then(|| self.new_func(Work::EnvGlue(slots.to_vec(), false)));
        let trace = trace.then(|| self.new_func(Work::EnvGlue(slots.to_vec(), true)));
        let info = (drop.is_some() || trace.is_some()).then(|| {
            let name = if matches!(slots, [Slot::Val(_)]) { "cell" } else { "closure" };
            // A closure can capture what holds it: a `var`, or a value that
            // reaches a function, a trait value or an open class, one of
            // which every reference to a closure is behind. Nothing else
            // makes a cycle. No class is `Bool`, so nothing ends the search
            // but those.
            let cyclic = trace.is_some()
                && slots.iter().any(|s| match s {
                    Slot::Cell => true,
                    Slot::Val(t) => self.reaches(*t, Ty::Bool, false, &mut Vec::new()),
                });
            self.program.type_infos.push(TypeInfo {
                name: name.into(),
                drop,
                trace,
                cyclic,
                shallow: false,
                seen: false,
                close: None,
                methods: Vec::new(),
                parent: None,
            });
            TypeInfoId(self.program.type_infos.len() as u32 - 1)
        });
        self.envs.insert(slots.to_vec(), info);
        info
    }

    /// The function made by `Work::EnvGlue`: releases what the block
    /// holds, or with `trace`, visits it.
    pub(super) fn env_glue(&mut self, slots: &[Slot], trace: bool, id: FuncId, package: &[&str]) -> Function {
        let what = if trace { "trace" } else { "drop" };
        let loc = Loc { file: 0, line: 1, col: 1 };
        let mut func = Function {
            name: format!("{what} closure"),
            symbol: mangle(package, &format!("{what}$$env$${}", id.0)),
            // The second parameter: the function to visit with, or the
            // work list of the destruction under way.
            locals: vec![MTy::Ptr, MTy::Ptr],
            params: vec![LocalId(0), LocalId(1)],
            ret: None,
            ret_local: None,
            blocks: vec![Block::default()],
            loc,
            vars: Vec::new(),
            abi: crate::Abi::C,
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
        let mut b = Builder { func: &mut func, cur: BlockId(0), loc };
        let visit = Place::local(LocalId(1), MTy::Ptr);
        let block = Place { base: Base::Deref(LocalId(0)), offset: 0, ty: MTy::I64 };
        let (offsets, _, _) = self.env_layout(slots);
        for (slot, off) in slots.iter().zip(offsets) {
            let Some((off, mty)) = off else { continue };
            let place = block.field(off, mty);
            match (slot, trace) {
                (Slot::Cell, false) => b.call(RuntimeFn::Release, vec![Operand::Copy(place)]),
                (Slot::Cell, true) => b.push(Stmt::Call {
                    dest: None,
                    callee: Callee::IndirectC(visit),
                    args: vec![Operand::Copy(place)],
                }),
                (Slot::Val(t), false) => self.rc(&mut b, at(place), *t, true),
                (Slot::Val(t), true) => self.visit(&mut b, at(place), *t, visit),
            }
        }
        let end = b.new_block();
        b.term_to(Terminator::Return, end);
        if !trace {
            release_into_list(&mut func);
        }
        func
    }
}

impl Lower<'_> {
    /// The drop of a task: wait for its fiber, then release its function
    /// and its result.
    fn drop_task(&mut self, b: &mut Builder, ty: Ty) {
        use super::task::{TASK_FAILURE, TASK_FIBER, TASK_FN, TASK_RESULT};
        let block = |offset, ty| Place { base: Base::Deref(LocalId(0)), offset, ty };
        b.call(RuntimeFn::FiberJoin, vec![Operand::Copy(block(TASK_FIBER, MTy::Ptr))]);
        b.call(RuntimeFn::TaskDropFailure, vec![Operand::Addr(block(TASK_FAILURE, MTy::Ptr))]);
        let result = self.task_result(ty);
        let fty = self.tys.fn_(Vec::new(), result);
        let layout = self.fn_layout();
        self.rc(b, at(block(TASK_FN, MTy::Agg(layout))), fty, true);
        if let Some(m) = self.mty(result) {
            self.rc(b, at(block(TASK_RESULT, m)), result, true);
        }
    }
}

/// In a drop function, whose second parameter is the work list of the
/// destruction it is part of (or null): each block it releases goes to
/// that list (`ReleaseInto`).
fn release_into_list(func: &mut Function) {
    let list = Operand::Copy(Place::local(LocalId(1), MTy::Ptr));
    for block in &mut func.blocks {
        for s in &mut block.stmts {
            if let Stmt::Call { callee: Callee::Runtime(rt @ RuntimeFn::Release), args, .. } = &mut s.kind {
                *rt = RuntimeFn::ReleaseInto;
                args.push(list);
            }
        }
    }
}
