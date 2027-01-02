// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lambdas and the closures they make (spec chapter 7.6).
//!
//! A function value is two words: the address of the code, and the
//! address of its environment, a counted heap block holding what the
//! lambda captured, or null when it captured nothing. The code takes the
//! environment as a hidden first parameter.
//!
//! A captured `let` is copied into the environment. A captured `var` is
//! shared: it lives in a heap cell of its own from its declaration on, and
//! the function and every closure capturing it hold the cell's address.

use std::collections::HashSet;

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::rc::at;
use super::{FnLower, Lower, Val, Work};
use crate::{
    Base, Block, BlockId, Callee, Const, FuncId, Function, MTy, OBJECT_HEADER, Operand, Place, RuntimeFn, Rvalue, Stmt,
    Terminator, mangle,
};

/// What one capture takes in an environment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    /// A copy of the value, owning its references.
    Val(Ty),
    /// The address of a captured `var`'s cell, owning a reference to it.
    Cell,
}

/// Per local of a body: the innermost lambda it belongs to.
pub(super) fn lambda_of_locals(body: &hir::Body) -> Vec<Option<ExprId>> {
    let mut lambdas: Vec<(u32, u32, ExprId)> = body
        .exprs
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e.kind {
            ExprKind::Lambda { locals: (s, end), .. } => Some((s, end, ExprId(i as u32))),
            _ => None,
        })
        .collect();
    // Outer lambdas first, so that inner ones claim their own locals. A
    // lambda whose only locals are those of a lambda inside it has the
    // same range: the outer one is allocated after its body, so it has the
    // higher id.
    lambdas.sort_by_key(|(s, e, id)| (std::cmp::Reverse(e - s), std::cmp::Reverse(id.0)));
    let mut out = vec![None; body.locals.len()];
    for (s, e, id) in lambdas {
        for o in &mut out[s as usize..e as usize] {
            *o = Some(id);
        }
    }
    for &(l, id) in &body.late_locals {
        out[l.0 as usize] = Some(id);
    }
    out
}

impl Lower<'_> {
    /// The function a lambda of this function instance lowers to.
    fn lambda_id(&mut self, f: hir::FuncId, targs: Vec<Ty>, e: ExprId) -> FuncId {
        if let Some(id) = self.lambdas.get(&(f, targs.clone(), e)) {
            return *id;
        }
        let id = self.new_func(Work::Lambda(f, targs.clone(), e));
        self.lambdas.insert((f, targs, e), id);
        id
    }

    /// Where each slot is in its block (after the header), and the
    /// block's size and alignment.
    pub(super) fn env_layout(&mut self, slots: &[Slot]) -> (Vec<Option<(u32, MTy)>>, u32, u32) {
        let mut size = OBJECT_HEADER;
        let mut align = 8;
        let mut out = Vec::new();
        for s in slots {
            let mty = match s {
                Slot::Cell => Some(MTy::Ptr),
                Slot::Val(t) => self.mty(*t),
            };
            out.push(mty.map(|m| {
                let a = self.program.align_of(m);
                size = size.next_multiple_of(a);
                let off = size;
                size += self.program.size_of(m);
                align = align.max(a);
                (off, m)
            }));
        }
        (out, size.next_multiple_of(align), align)
    }
}

impl<'l, 'a> FnLower<'l, 'a> {
    /// A new heap block holding these slots, with a count of one.
    pub(super) fn alloc_env(&mut self, slots: &[Slot]) -> (Place, Vec<Option<(u32, MTy)>>) {
        self.alloc_env_shared(slots, false)
    }

    /// As `alloc_env`; with `shared`, the block's counts change atomically
    /// from the start, for the environment of a `shared` function that
    /// fibers on other threads may hold (11.5).
    pub(super) fn alloc_env_shared(&mut self, slots: &[Slot], shared: bool) -> (Place, Vec<Option<(u32, MTy)>>) {
        let (offsets, size, align) = self.l.env_layout(slots);
        let size = self.int(size as i64, MTy::Ptr);
        let align = self.int(align as i64, MTy::Ptr);
        let ptr = self.temp(MTy::Ptr);
        self.push(Stmt::Call { dest: Some(ptr), callee: Callee::Runtime(RuntimeFn::Alloc), args: vec![size, align] });
        let one = self.int(if shared { 1 | crate::ATOMIC } else { 1 }, MTy::I64);
        let Base::Local(pl) = ptr.base else { unreachable!() };
        let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
        self.assign(obj, Rvalue::Use(one));
        let info = match self.l.env_info(slots) {
            Some(i) => Operand::Const(Const::TypeInfo(i)),
            None => self.int(0, MTy::Ptr),
        };
        self.assign(obj.field(8, MTy::Ptr), Rvalue::Use(info));
        (ptr, offsets)
    }

    /// `var x = v` for a `var` a lambda captures: a new cell holding `v`,
    /// owned by the block declaring it.
    pub(super) fn new_cell(&mut self, local: hir::LocalId, v: Val) {
        let lty = self.local_tys[local.0 as usize];
        let (ptr, offsets) = self.alloc_env(&[Slot::Val(lty)]);
        let Base::Local(pl) = ptr.base else { unreachable!() };
        if let Some((off, mty)) = offsets[0] {
            let payload = Place { base: Base::Deref(pl), offset: off, ty: mty };
            match v {
                Val::None => self.zero(payload),
                v => self.store(payload, v),
            }
        }
        self.share_cell(local, Operand::Copy(ptr));
    }

    /// The `var` `local` lives in the heap cell `cell` from here on, whose
    /// reference it takes.
    pub(super) fn share_cell(&mut self, local: hir::LocalId, cell: Operand) {
        let lty = self.local_tys[local.0 as usize];
        let Some(l) = self.locals[local.0 as usize] else { return };
        // A cell made again (in a loop) replaces the one before.
        if self.cell_locals.contains(&l) {
            let old = Operand::Copy(Place::local(l, MTy::Ptr));
            self.l.know_release(&mut self.func, old, super::marks::LetGo::Cell(lty));
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Release), args: vec![old] });
        }
        self.assign(Place::local(l, MTy::Ptr), Rvalue::Use(cell));
        if self.cell_locals.insert(l) {
            self.scopes.last_mut().expect("an open scope").push((l, lty));
        }
    }

    /// `{ params -> body }`: the function value, with what it captures.
    pub(super) fn make_closure(&mut self, e: ExprId, captures: &[hir::LocalId], ty: Ty) -> Val {
        let slots: Vec<Slot> = captures
            .iter()
            .map(|c| if self.cells[c.0 as usize] { Slot::Cell } else { Slot::Val(self.local_tys[c.0 as usize]) })
            .collect();
        let code = self.l.lambda_id(self.owner, self.targs.clone(), e);
        let stored =
            slots.iter().any(|s| matches!(s, Slot::Cell) || matches!(s, Slot::Val(t) if self.l.mty(*t).is_some()));
        let framed = if stored && self.called.contains(&e) { self.frame_env(&slots) } else { None };
        let in_frame = framed.is_some();
        let env = if stored {
            let shared = self.l.tys.fn_is_shared(ty);
            let (ptr, offsets) = match framed {
                Some(made) => made,
                None => self.alloc_env_shared(&slots, shared),
            };
            let Base::Local(pl) = ptr.base else { unreachable!() };
            for ((c, slot), off) in captures.iter().zip(&slots).zip(offsets) {
                let Some((off, mty)) = off else { continue };
                let dst = Place { base: Base::Deref(pl), offset: off, ty: mty };
                match slot {
                    Slot::Cell => {
                        let l = self.locals[c.0 as usize].expect("a cell has a local");
                        let cell = Operand::Copy(Place::local(l, MTy::Ptr));
                        if !in_frame {
                            self.push(Stmt::Call {
                                dest: None,
                                callee: Callee::Runtime(RuntimeFn::Retain),
                                args: vec![cell],
                            });
                        }
                        self.assign(dst, Rvalue::Use(cell));
                    }
                    Slot::Val(t) => {
                        let src = self.var_place(*c).expect("a value that takes space");
                        let v = match in_frame {
                            true if self.keeps(*c) => at(src),
                            true => self.pin(at(src), *t),
                            false => self.take(at(src), *t),
                        };
                        self.store(dst, v);
                    }
                }
            }
            Operand::Copy(ptr)
        } else {
            self.int(0, MTy::Ptr)
        };
        let layout = self.l.fn_layout();
        let fat = self.temp(MTy::Agg(layout));
        let p = self.l.program.ptr_bytes;
        self.assign(fat.field(0, MTy::Ptr), Rvalue::Use(Operand::Const(Const::FuncAddr(code))));
        self.assign(fat.field(p, MTy::Ptr), Rvalue::Use(env));
        // One in this frame owns nothing.
        if in_frame { Val::Mem(fat) } else { self.own(Val::Mem(fat), ty) }
    }

    /// `f(args)` for a function value `f`: an indirect call, with the
    /// environment first.
    pub(super) fn call_value(&mut self, callee: ExprId, args: &[ExprId], ret_ty: Ty) -> Val {
        let fty = self.ty(callee);
        let params: Vec<Ty> = self.l.tys.fn_of(fty).expect("a function type").0.to_vec();
        let mut exprs = vec![callee];
        exprs.extend_from_slice(args);
        let mut vals = self.eval_args(&exprs, Some(false)).into_iter();
        // The call holds the closure, which the call could replace; a
        // `let` or a parameter that is never reassigned it cannot, nor a
        // `let` field of an object that lives until this function returns.
        let f = vals.next().unwrap();
        let f = if self.unchanging_local(callee) || self.lent_path(callee) { f } else { self.pin(f, fty) };
        let layout = self.l.fn_layout();
        let fat = self.mem(f, MTy::Agg(layout));
        let p = self.l.program.ptr_bytes;
        let mut operands = vec![Operand::Copy(fat.field(p, MTy::Ptr))];
        for (v, t) in vals.zip(params) {
            if let Some(m) = self.l.mty(t) {
                operands.push(self.arg(v, m));
            }
        }
        let dest = self.l.mty(ret_ty).map(|t| self.temp(t));
        self.know_callee(fat, callee);
        self.push(Stmt::Call { dest, callee: Callee::Indirect(fat.field(0, MTy::Ptr)), args: operands });
        let v = self.result_of(dest);
        self.own(v, ret_ty)
    }

    /// The function made by `Work::Lambda`: the lambda `e` of the instance
    /// of `owner` with `targs`.
    pub(super) fn lower_lambda(
        l: &'l mut Lower<'a>,
        owner: hir::FuncId,
        targs: &[Ty],
        e: ExprId,
        package: &[&str],
    ) -> Function {
        let def: &'a hir::FuncDef = l.hir.func(owner);
        let body: &'a hir::Body = def.body.as_ref().expect("checked functions have bodies");
        let ExprKind::Lambda { params, body: lbody, captures, .. } = &body.expr(e).kind else {
            unreachable!("a lambda")
        };
        let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let expr_tys: Vec<Ty> = body.exprs.iter().map(|x| l.tys.subst(x.ty, &subst)).collect();
        let local_tys: Vec<Ty> = body.locals.iter().map(|x| l.tys.subst(x.ty, &subst)).collect();
        let ret_ty = l.tys.fn_of(expr_tys[e.0 as usize]).expect("a function type").1;
        let ret = l.mty(ret_ty);
        let marks = l.lambda_marks(owner, expr_tys[e.0 as usize]);
        let shown: Vec<String> = targs.iter().map(|t| l.show(*t)).collect();
        let plain: String = shown.join("_").chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let loc = l.loc(body.expr(e).span);
        let name = if targs.is_empty() {
            format!("{}.<lambda:{}>", def.name, loc.line)
        } else {
            format!("{}<{}>.<lambda:{}>", def.name, shown.join(", "), loc.line)
        };
        let symbol = mangle(&l.package_path(package, def.span.file), &format!("{}$$lambda{}$${plain}", def.name, e.0));
        // Two functions of one name (generated ones can share it) number
        // their lambdas apart, as their own symbols are.
        let symbol = {
            let users = l.symbols.entry(symbol.clone()).or_default();
            let k = users.iter().position(|(f, t)| *f == owner && t.as_slice() == targs).unwrap_or_else(|| {
                users.push((owner, targs.to_vec()));
                users.len() - 1
            });
            if k == 0 { symbol } else { format!("{symbol}${k}") }
        };
        let func = Function {
            name,
            symbol,
            locals: Vec::new(),
            params: Vec::new(),
            ret,
            ret_local: None,
            blocks: vec![Block::default()],
            loc,
            vars: Vec::new(),
            abi: crate::Abi::Dovy,
            exn: None,
            ret_refs: Vec::new(),
            local_refs: Default::default(),
            by_ref: Default::default(),
            given: Vec::new(),
            // A lambda is compiled as its function is.
            optimize: l.hir.has_builtin(hir::Annotated::Func(owner), "Optimize"),
            inline: crate::Inline::Default,
            hot: false,
            marks,
            fields: Default::default(),
            vcalls: Default::default(),
            field_at: Default::default(),
            list_blocks: Default::default(),
            list_elems: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
        };
        let mut f = FnLower {
            l,
            body,
            func,
            cur: BlockId(0),
            locals: Vec::new(),
            self_by_ref: false,
            loops: Vec::new(),
            owned: Vec::new(),
            pins: Default::default(),
            temp_scopes: Vec::new(),
            scopes: vec![Vec::new()],
            temps: HashSet::new(),
            loc,
            subst,
            expr_tys,
            local_tys,
            ret_ty,
            ret_dyn: None,
            owner,
            targs: targs.to_vec(),
            params: params.clone(),
            cells: body.locals.iter().map(|x| x.boxed).collect(),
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
            cell_locals: HashSet::new(),
            handlers: Default::default(),
            in_handler: false,
            uses: std::collections::HashMap::new(),
            rooms: std::collections::HashMap::new(),
            forced_unwind: None,
            stage_by_stage: Vec::new(),
            computed_again: Vec::new(),
            viewed: None,
            reached: Default::default(),
            changed_rows: None,
            walk_steps: Default::default(),
            elem_ranges: None,
            ranges: None,
            alone: Vec::new(),
            alone_before: Vec::new(),
            nested: false,
            trusted: Vec::new(),
            list_counts: std::collections::HashMap::new(),
            texts: std::collections::HashSet::new(),
            text_data: std::collections::HashMap::new(),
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
        let lambda_of = lambda_of_locals(body);
        f.make_locals(|i| lambda_of[i] == Some(e) || captures.contains(&hir::LocalId(i as u32)));
        f.know_locals();
        let env = f.new_local(MTy::Ptr);
        f.func.params = std::iter::once(env).chain(params.iter().filter_map(|p| f.locals[p.0 as usize])).collect();
        if let Some(t) = ret {
            let r = f.new_local(t);
            f.func.ret_local = Some(r);
            f.func.ret_refs = f.l.refs_of(f.ret_ty);
            f.note_refs(r, f.ret_ty);
        }
        f.poll();
        f.start_ownership();
        // The captures are borrowed from the environment, which the caller
        // holds for the whole call.
        let slots: Vec<Slot> = captures
            .iter()
            .map(|c| if f.cells[c.0 as usize] { Slot::Cell } else { Slot::Val(f.local_tys[c.0 as usize]) })
            .collect();
        let (offsets, _, _) = f.l.env_layout(&slots);
        for (c, off) in captures.iter().zip(offsets) {
            if let (Some(local), Some((off, mty))) = (f.locals[c.0 as usize], off) {
                let src = Place { base: Base::Deref(env), offset: off, ty: mty };
                f.store(Place::local(local, mty), at(src));
            }
        }
        let v = f.expr(*lbody);
        f.loc = f.l.end_loc(f.body.expr(*lbody).span);
        if let Some(r) = f.func.ret_local {
            let v = f.take(v, f.ret_ty);
            f.store(Place::local(r, ret.unwrap()), v);
        }
        f.unwind(0, 0);
        f.term(Terminator::Return);
        f.func
    }
}
