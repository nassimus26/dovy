// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C calls (chapters 15.2 and 15.8), `Ptr<T>` and `c.Str`.
//!
//! A fiber's stack is small, and C code may need a deep one, so a C call
//! does not run on it. The call site writes the arguments into a block of
//! slots on its own stack, then asks the runtime to run the call's thunk
//! on the carrier thread's stack. The thunk, a function of the C calling
//! convention, reads the arguments, calls the C function, and writes the
//! result into the last slot. Each slot takes 8 bytes, so the thunk needs
//! nothing but the C function's signature. A `@Layout(C)` value, which C
//! takes and gives by value, is in its slot by address: the backend passes
//! it as the platform's C convention says.

use dovy_hir as hir;
use dovy_hir::{ExprId, Ty};

use super::rc::at;
use super::{FnLower, Lower, Val, Work};
use crate::{
    Abi, Base, BinOp, Block, BlockId, Callee, Const, Foreign, ForeignId, FuncId, Function, Layout, LayoutId, Loc,
    LocalId, MTy, Num, Operand, Place, RuntimeFn, Rvalue, Statement, Stmt, Terminator, mangle,
};

const SLOT: u32 = 8;

impl Lower<'_> {
    /// Whether `ty` is `Ptr<T>` or `c.Str`: an address, not counted.
    pub(super) fn is_raw_ptr(&self, ty: Ty) -> bool {
        self.tys.adt_of(ty).is_some_and(|(a, _)| [self.hir.ptr, self.hir.cstr, self.hir.cfn].contains(&Some(a)))
    }

    /// The machine type of `ty` in a C signature; the scalars of a
    /// `@Layout(C)` value are noted for the backend.
    pub(super) fn c_mty(&mut self, ty: Ty) -> Option<MTy> {
        let m = self.mty(ty)?;
        if let (MTy::Agg(l), Some((a, _))) = (m, self.tys.adt_of(ty))
            && let Some(t) = self.hir.c_enum(a)
        {
            let tag = self.tag_mty(a);
            self.program.c_enums.insert(l, (tag, t.signed()));
            return Some(m);
        }
        if let MTy::Agg(l) = m
            && !self.program.c_structs.contains_key(&l)
        {
            let leaves = self.c_leaves(ty, 0);
            self.program.c_structs.insert(l, leaves);
        }
        Some(m)
    }

    /// The type C sees for `m`, a result of [`Self::c_mty`]: another only
    /// for a `@Layout(C)` value with a pointer where an address has 32
    /// bits, whose fields C keeps in 4 bytes and Dovy in 8.
    fn c_side(&mut self, ty: Ty) -> Option<MTy> {
        let m = self.c_mty(ty)?;
        let MTy::Agg(l) = m else { return Some(m) };
        if !hir::foreign::word_is_32() || self.program.c_enums.contains_key(&l) {
            return Some(m);
        }
        if let Some(c) = self.narrow.get(&l) {
            return Some(MTy::Agg(c.layout));
        }
        let (size, align, moves) = self.c_shape(ty);
        if !moves.iter().any(|x| x.2 == MTy::Ptr) {
            return Some(m);
        }
        let layout = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size,
            align,
            name: format!("<{} in C>", self.program.layout(l).name),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        let leaves = moves.iter().map(|(_, at, t)| (*at, if *t == MTy::Ptr { MTy::I32 } else { *t })).collect();
        self.program.c_structs.insert(layout, leaves);
        self.narrow.insert(l, Narrow { layout, moves });
        Some(MTy::Agg(layout))
    }

    /// The type Dovy keeps a value of the C type `m` in.
    fn dovy_side(&self, m: MTy) -> MTy {
        match self.narrowed(m) {
            Some((l, _)) => MTy::Agg(l),
            None => m,
        }
    }

    /// Whether C can hold a value of `ty`: a scalar, an address, or a
    /// `@Layout(C)` value or enum.
    fn crosses(&mut self, ty: Ty) -> bool {
        match self.mty(ty) {
            Some(MTy::Agg(_)) => {
                self.hir.c_struct(ty).is_some()
                    || self.tys.adt_of(ty).is_some_and(|(a, _)| self.hir.c_enum(a).is_some())
            }
            Some(MTy::Ptr) => {
                let t = self.tys.inner(ty).unwrap_or(ty);
                self.is_raw_ptr(t)
            }
            _ => true,
        }
    }

    /// Dovy's layout of the value C lays out as `m`, and what each differs
    /// in, when they do.
    fn narrowed(&self, m: MTy) -> Option<(LayoutId, &Narrow)> {
        let MTy::Agg(c) = m else { return None };
        self.narrow.iter().find(|(_, n)| n.layout == c).map(|(l, n)| (*l, n))
    }

    /// How C lays out `ty` where an address has 32 bits: its size, its
    /// alignment, and each scalar with its place in Dovy's value and in
    /// C's.
    fn c_shape(&mut self, ty: Ty) -> (u32, u32, Vec<(u32, u32, MTy)>) {
        let Some(m) = self.mty(ty) else { return (0, 1, Vec::new()) };
        let scalar = |m: MTy, size: u32| (size, size, vec![(0, 0, m)]);
        let MTy::Agg(l) = m else {
            return scalar(m, if m == MTy::Ptr { 4 } else { self.program.size_of(m) });
        };
        let whole = (self.program.layout(l).size, self.program.layout(l).align, Vec::new());
        let Some((a, _)) = self.tys.adt_of(ty) else { return whole };
        if self.hir.c_enum(a).is_some() {
            let tag = self.tag_mty(a);
            return scalar(tag, self.program.size_of(tag));
        }
        if self.hir.c_struct(ty).is_none() {
            return whole;
        }
        let least = self.hir.reprs.get(&a).and_then(|r| r.align).unwrap_or(1);
        let (mut size, mut align, mut moves) = (0u32, 1u32, Vec::new());
        for (fi, off) in self.adt(ty).offsets.clone().iter().enumerate() {
            let Some(off) = off else { continue };
            let fty = self.field_ty(ty, fi);
            let (s, al, inner) = self.c_shape(fty);
            size = size.next_multiple_of(al);
            moves.extend(inner.into_iter().map(|(d, c, m)| (off + d, size + c, m)));
            size += s;
            align = align.max(al);
        }
        let align = align.max(least);
        (size.next_multiple_of(align), align, moves)
    }

    /// Each scalar of the `@Layout(C)` value type `ty`, by its offset.
    fn c_leaves(&mut self, ty: Ty, base: u32) -> Vec<(u32, MTy)> {
        let adt = self.adt(ty);
        let mut out = Vec::new();
        for (fi, off) in adt.offsets.iter().enumerate() {
            let Some(off) = off else { continue };
            let fty = self.field_ty(ty, fi);
            if let Some((a, _)) = self.tys.adt_of(fty)
                && self.hir.c_enum(a).is_some()
            {
                out.push((base + off, self.tag_mty(a)));
                continue;
            }
            match self.mty(fty) {
                Some(MTy::Agg(_)) => out.extend(self.c_leaves(fty, base + off)),
                Some(m) => out.push((base + off, m)),
                None => {}
            }
        }
        out
    }

    /// The C function `f`, declared for its address.
    pub(super) fn foreign_id(&mut self, f: hir::FuncId) -> ForeignId {
        self.ffi(f).0
    }

    /// The function of the C convention that calls the Dovy function `f`.
    pub(super) fn callback(&mut self, f: hir::FuncId) -> FuncId {
        if let Some(id) = self.callbacks.get(&f) {
            return *id;
        }
        let id = self.new_func(Work::Callback(f));
        self.callbacks.insert(f, id);
        id
    }

    /// The slots of a call from C on a thread Dovy did not start, and the
    /// function a temporary fiber runs for it.
    fn callback_entry_id(&mut self, f: hir::FuncId) -> (FuncId, LayoutId) {
        if let Some(x) = self.callback_entries.get(&f) {
            return *x;
        }
        let def = self.hir.func(f);
        let slots = def.params.len() as u32 + 1;
        let layout = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: slots * SLOT,
            align: SLOT,
            name: format!("<arguments from C of {}>", def.name),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        let id = self.new_func(Work::CallbackEntry(f));
        self.callback_entries.insert(f, (id, layout));
        (id, layout)
    }

    /// The C symbol of the wrapper of `f`.
    fn callback_symbol(&self, f: hir::FuncId, package: &[&str]) -> String {
        let def = self.hir.func(f);
        let short = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
        if !self.hir.exports.contains(&f) {
            return mangle(package, &format!("cb$${}", def.name));
        }
        if let Some((line, _)) = self.hir.interrupts.iter().find(|(_, g)| **g == f) {
            return format!("dovy_board_irq_{line}");
        }
        if let Some((mark, _)) = self.hir.runtime_calls.iter().find(|(_, g)| **g == f) {
            let short = if *mark == "PanicHandler" { "panic".into() } else { mark.to_lowercase() };
            return format!("dovy_board_{short}");
        }
        self.hir
            .builtin_on(hir::Annotated::Func(f), "Export")
            .and_then(|u| self.hir.annotation_str(u, 0))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let mut path = self.package_path(package, def.span.file);
                path.push(&short);
                path.join("_")
            })
    }

    /// What `Work::Callback(f)` makes. On a thread of Dovy's, it calls `f`
    /// as the fiber that called C; on another thread, it writes the
    /// arguments into slots and has a temporary fiber run `f` while the
    /// thread waits. A failure of `f` cannot unwind through C frames, so it
    /// ends the program (chapter 15.9).
    pub(super) fn callback_wrapper(&mut self, f: hir::FuncId, package: &[&str]) -> Function {
        let target = self.func_id(self.hir.gates.get(&f).copied().unwrap_or(f), Vec::new());
        let (entry, layout) = self.callback_entry_id(f);
        let def = self.hir.func(f);
        let loc = self.loc(def.span);
        let symbol = self.callback_symbol(f, package);
        let mut locals = Vec::new();
        let mut params = Vec::new();
        for p in &def.params {
            if let Some(m) = self.c_side(p.ty) {
                params.push(LocalId(locals.len() as u32));
                locals.push(m);
            }
        }
        let ret = self.c_side(def.ret);
        let ret_local = ret.map(|m| {
            locals.push(m);
            LocalId(locals.len() as u32 - 1)
        });
        let new = |locals: &mut Vec<MTy>, m: MTy| {
            locals.push(m);
            LocalId(locals.len() as u32 - 1)
        };
        let exn = new(&mut locals, MTy::Ptr);
        let on = new(&mut locals, MTy::I8);
        let pack = Place::local(new(&mut locals, MTy::Agg(layout)), MTy::Agg(layout));
        // A `@Layout(C)` value goes by address, to Dovy and into a slot.
        let copy = |l: LocalId, locals: &[MTy]| {
            let ty = locals[l.0 as usize];
            if ty.is_agg() { Operand::Addr(Place::local(l, ty)) } else { Operand::Copy(Place::local(l, ty)) }
        };
        // What C lays out in another way, as Dovy does.
        let mut first = Vec::new();
        let mut given = params.clone();
        for p in &mut given {
            let ty = locals[p.0 as usize];
            if let Some((l, n)) = self.narrowed(ty) {
                let d = new(&mut locals, MTy::Agg(l));
                from_c(&n.moves, Place::local(d, MTy::Agg(l)), Place::local(*p, ty), &mut first);
                *p = d;
            }
        }
        let args: Vec<Operand> = given.iter().map(|p| copy(*p, &locals)).collect();
        let rt = |r: RuntimeFn, args: Vec<Operand>| Stmt::Call { dest: None, callee: Callee::Runtime(r), args };
        let at = |kind, unwind| Statement { kind, loc, unwind };
        let result = ret_local.zip(ret).map(|(l, m)| Place::local(l, m));
        let mut last = Vec::new();
        let dest = match result.and_then(|r| Some((r, self.narrowed(r.ty)?))) {
            Some((r, (l, n))) => {
                let d = Place::local(new(&mut locals, MTy::Agg(l)), MTy::Agg(l));
                to_c(&n.moves, r, d, &mut last);
                Some(d)
            }
            None => result,
        };
        let call = Stmt::Call { dest, callee: Callee::Func(target), args: args.clone() };
        let enter = Stmt::Call {
            dest: Some(Place::local(on, MTy::I8)),
            callee: Callee::Runtime(RuntimeFn::CallbackEnter),
            args: vec![],
        };
        // Another thread: the arguments go into slots, the result comes back
        // in the last one.
        let mut visit: Vec<Statement> = args
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let ty = locals[given[i].0 as usize];
                let ty = if ty.is_agg() { MTy::Ptr } else { ty };
                at(Stmt::Assign(pack.field(i as u32 * SLOT, ty), Rvalue::Use(*a)), None)
            })
            .collect();
        if let Some(d) = dest.filter(|d| d.ty.is_agg()) {
            let slot = pack.field(params.len() as u32 * SLOT, MTy::Ptr);
            visit.push(at(Stmt::Assign(slot, Rvalue::Use(Operand::Addr(d))), None));
        }
        visit.push(at(
            rt(RuntimeFn::RunForeign, vec![Operand::Const(Const::FuncAddr(entry)), Operand::Addr(pack)]),
            None,
        ));
        if let Some(d) = dest.filter(|d| !d.ty.is_agg()) {
            let slot = pack.field(params.len() as u32 * SLOT, d.ty);
            visit.push(at(Stmt::Assign(d, Rvalue::Use(Operand::Copy(slot))), None));
        }
        visit.extend(last.iter().map(|s| at(s.clone(), None)));
        let mut start: Vec<Statement> = first.into_iter().map(|s| at(s, None)).collect();
        start.push(at(enter, None));
        let mut run = vec![at(call, Some(BlockId(2))), at(rt(RuntimeFn::CallbackLeave, vec![]), None)];
        run.extend(last.into_iter().map(|s| at(s, None)));
        Function {
            name: format!("C calls {}", def.name),
            symbol,
            locals,
            params,
            ret,
            ret_local,
            blocks: vec![
                Block {
                    stmts: start,
                    term: Terminator::Branch {
                        cond: Operand::Copy(Place::local(on, MTy::I8)),
                        then: BlockId(1),
                        els: BlockId(3),
                    },
                    term_loc: loc,
                    unwind: None,
                },
                Block { stmts: run, term: Terminator::Return, term_loc: loc, unwind: None },
                Block {
                    stmts: vec![at(
                        rt(RuntimeFn::CallbackFailed, vec![Operand::Copy(Place::local(exn, MTy::Ptr))]),
                        None,
                    )],
                    term: Terminator::Unreachable,
                    term_loc: loc,
                    unwind: None,
                },
                Block { stmts: visit, term: Terminator::Return, term_loc: loc, unwind: None },
            ],
            loc,
            vars: Vec::new(),
            abi: Abi::C,
            exn: Some(exn),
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
            elem_ranges: Default::default(),
            idiom: None,
        }
    }

    /// What `Work::CallbackEntry(f)` makes: `(slots: *u8)`, run by a
    /// temporary fiber; it calls `f` with the arguments in the slots and
    /// writes the result into the last one.
    pub(super) fn callback_entry(&mut self, f: hir::FuncId, package: &[&str]) -> Function {
        let target = self.func_id(self.hir.gates.get(&f).copied().unwrap_or(f), Vec::new());
        let def = self.hir.func(f);
        let loc = self.loc(def.span);
        let data = LocalId(0);
        let mut locals = vec![MTy::Ptr];
        let mut stmts = Vec::new();
        let mut args = Vec::new();
        for (i, p) in def.params.iter().enumerate() {
            let Some(m) = self.c_mty(p.ty) else { continue };
            let l = LocalId(locals.len() as u32);
            let lty = if m.is_agg() { MTy::Ptr } else { m };
            locals.push(lty);
            let slot = Place { base: Base::Deref(data), offset: i as u32 * SLOT, ty: lty };
            stmts.push(Statement {
                kind: Stmt::Assign(Place::local(l, lty), Rvalue::Use(Operand::Copy(slot))),
                loc,
                unwind: None,
            });
            args.push(by_slot(l, m));
        }
        let ret_mty = self.c_mty(def.ret);
        let ret = ret_mty.map(|m| {
            let l = LocalId(locals.len() as u32);
            if !m.is_agg() {
                locals.push(m);
                return Place::local(l, m);
            }
            // The caller's result, by address in the last slot.
            locals.push(MTy::Ptr);
            let slot = Place { base: Base::Deref(data), offset: def.params.len() as u32 * SLOT, ty: MTy::Ptr };
            stmts.push(Statement {
                kind: Stmt::Assign(Place::local(l, MTy::Ptr), Rvalue::Use(Operand::Copy(slot))),
                loc,
                unwind: None,
            });
            Place { base: Base::Deref(l), offset: 0, ty: m }
        });
        let exn = LocalId(locals.len() as u32);
        locals.push(MTy::Ptr);
        stmts.push(Statement {
            kind: Stmt::Call { dest: ret, callee: Callee::Func(target), args },
            loc,
            unwind: Some(BlockId(1)),
        });
        if let Some(r) = ret.filter(|r| !r.ty.is_agg()) {
            let slot = Place { base: Base::Deref(data), offset: def.params.len() as u32 * SLOT, ty: r.ty };
            stmts.push(Statement { kind: Stmt::Assign(slot, Rvalue::Use(Operand::Copy(r))), loc, unwind: None });
        }
        let failed = Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::CallbackFailed),
            args: vec![Operand::Copy(Place::local(exn, MTy::Ptr))],
        };
        Function {
            name: format!("C calls {} from another thread", def.name),
            symbol: mangle(package, &format!("visit$${}", def.name)),
            locals,
            params: vec![data],
            ret: None,
            ret_local: None,
            blocks: vec![
                Block { stmts, term: Terminator::Return, term_loc: loc, unwind: None },
                Block {
                    stmts: vec![Statement { kind: failed, loc, unwind: None }],
                    term: Terminator::Unreachable,
                    term_loc: loc,
                    unwind: None,
                },
            ],
            loc,
            vars: Vec::new(),
            abi: Abi::C,
            exn: Some(exn),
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
            elem_ranges: Default::default(),
            idiom: None,
        }
    }

    /// The C function `f`, its thunk and the layout of its slots.
    fn ffi(&mut self, f: hir::FuncId) -> (ForeignId, FuncId, LayoutId) {
        if let Some(x) = self.ffi.get(&f) {
            return *x;
        }
        let def = self.hir.func(f);
        let short = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
        let symbol = self
            .hir
            .builtin_on(hir::Annotated::Func(f), "Foreign")
            .and_then(|u| self.hir.annotation_str(u, 0))
            .filter(|s| !s.is_empty())
            .unwrap_or(short);
        let tys: Vec<Ty> = def.params.iter().map(|p| p.ty).collect();
        let ret_ty = def.ret;
        let params: Vec<(MTy, bool)> = tys.iter().filter_map(|t| self.c_side(*t).map(|m| (m, signed(*t)))).collect();
        let ret = self.c_side(ret_ty).map(|m| (m, signed(ret_ty)));
        let variadic = self.hir.c_variadic.contains(&f).then_some(params.len());
        // Another declaration of the same C function, as the prelude's
        // `exp` and a program's own: one function, one thunk.
        if variadic.is_none()
            && let Some(same) = self.ffi.values().copied().find(|(id, _, _)| {
                let c = &self.program.foreigns[id.0 as usize];
                c.symbol == symbol && c.params == params && c.ret == ret && c.variadic.is_none()
            })
        {
            self.ffi.insert(f, same);
            return same;
        }
        let id = ForeignId(self.program.foreigns.len() as u32);
        self.program.foreigns.push(Foreign { symbol, params: params.clone(), ret, variadic });
        let slots = params.len() as u32 + 1;
        let layout = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: slots * SLOT,
            align: SLOT,
            name: format!("<arguments of {}>", self.hir.func(f).name),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        let thunk = self.new_func(Work::FfiThunk(f));
        self.ffi.insert(f, (id, thunk, layout));
        (id, thunk, layout)
    }

    /// The thunk of the C function `f`: `(slots: *u8)`, of the C calling
    /// convention, which the runtime runs on the carrier's stack.
    pub(super) fn ffi_thunk(&mut self, f: hir::FuncId, package: &[&str]) -> Function {
        let (id, _, _) = self.ffi(f);
        let loc = self.loc(self.hir.func(f).span);
        self.thunk(id, false, loc, package)
    }

    /// The slots, signature and thunk of calls through C function pointers
    /// of the Dovy function type `fty`: the address comes first.
    fn ffi_ptr(&mut self, fty: Ty) -> (ForeignId, FuncId, LayoutId) {
        if let Some(x) = self.ffi_ptrs.get(&fty) {
            return *x;
        }
        let (tys, ret_ty) = self.tys.fn_of(fty).map(|(p, r)| (p.to_vec(), r)).expect("a function type");
        let params: Vec<(MTy, bool)> = tys.iter().filter_map(|t| self.c_side(*t).map(|m| (m, signed(*t)))).collect();
        let ret = self.c_side(ret_ty).map(|m| (m, signed(ret_ty)));
        let id = ForeignId(self.program.foreigns.len() as u32);
        let symbol = format!("<C function pointer {}>", self.program.foreigns.len());
        self.program.foreigns.push(Foreign { symbol, params: params.clone(), ret, variadic: None });
        let slots = params.len() as u32 + 2;
        let layout = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: slots * SLOT,
            align: SLOT,
            name: "<arguments of a C function pointer>".into(),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        let thunk = self.new_func(Work::FfiPtrThunk(id));
        self.ffi_ptrs.insert(fty, (id, thunk, layout));
        (id, thunk, layout)
    }

    /// The slots and thunk of a call of the C variadic function `f` whose
    /// variable arguments have the C types `extra`.
    fn ffi_var(&mut self, f: hir::FuncId, extra: Vec<(MTy, bool)>) -> (ForeignId, FuncId, LayoutId) {
        if let Some(x) = self.ffi_vars.get(&(f, extra.clone())) {
            return *x;
        }
        let (fixed, _, _) = self.ffi(f);
        let mut c = self.program.foreigns[fixed.0 as usize].clone();
        c.params.extend(extra.iter().copied());
        let slots = c.params.len() as u32 + 1;
        let id = ForeignId(self.program.foreigns.len() as u32);
        self.program.foreigns.push(c);
        let layout = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: slots * SLOT,
            align: SLOT,
            name: format!("<arguments of {}>", self.hir.func(f).name),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        let thunk = self.new_func(Work::FfiVarThunk(id));
        self.ffi_vars.insert((f, extra), (id, thunk, layout));
        (id, thunk, layout)
    }

    pub(super) fn ffi_var_thunk(&mut self, id: ForeignId, package: &[&str]) -> Function {
        self.thunk(id, false, Loc { file: 0, line: 1, col: 1 }, package)
    }

    pub(super) fn ffi_ptr_thunk(&mut self, id: ForeignId, package: &[&str]) -> Function {
        self.thunk(id, true, Loc { file: 0, line: 1, col: 1 }, package)
    }

    /// A thunk: read the arguments from the slots, call the C function,
    /// or with `indirect` the one whose address is in the first slot, and
    /// write its result into the last slot.
    fn thunk(&mut self, id: ForeignId, indirect: bool, loc: Loc, package: &[&str]) -> Function {
        let c = self.program.foreigns[id.0 as usize].clone();
        let data = LocalId(0);
        let mut locals = vec![MTy::Ptr];
        let mut stmts = Vec::new();
        let mut args = Vec::new();
        let first = u32::from(indirect);
        let callee = if indirect {
            let fp = LocalId(1);
            locals.push(MTy::Ptr);
            let slot = Place { base: Base::Deref(data), offset: 0, ty: MTy::Ptr };
            stmts.push(Stmt::Assign(Place::local(fp, MTy::Ptr), Rvalue::Use(Operand::Copy(slot))));
            Callee::ForeignPtr(id, Place::local(fp, MTy::Ptr))
        } else {
            Callee::Foreign(id)
        };
        for (i, (ty, _)) in c.params.iter().enumerate() {
            let l = LocalId(locals.len() as u32);
            let lty = if ty.is_agg() { MTy::Ptr } else { *ty };
            locals.push(lty);
            let slot = Place { base: Base::Deref(data), offset: (first + i as u32) * SLOT, ty: lty };
            stmts.push(Stmt::Assign(Place::local(l, lty), Rvalue::Use(Operand::Copy(slot))));
            if let Some((_, n)) = self.narrowed(*ty) {
                let c = LocalId(locals.len() as u32);
                locals.push(*ty);
                to_c(&n.moves, Place::local(c, *ty), Place { base: Base::Deref(l), offset: 0, ty: *ty }, &mut stmts);
                args.push(Operand::Addr(Place::local(c, *ty)));
                continue;
            }
            args.push(by_slot(l, *ty));
        }
        let ret_off = (first + c.params.len() as u32) * SLOT;
        let ret = c.ret.map(|(ty, _)| {
            let l = LocalId(locals.len() as u32);
            if !ty.is_agg() {
                locals.push(ty);
                return Place::local(l, ty);
            }
            // The result goes where the address in the last slot says.
            locals.push(MTy::Ptr);
            let slot = Place { base: Base::Deref(data), offset: ret_off, ty: MTy::Ptr };
            stmts.push(Stmt::Assign(Place::local(l, MTy::Ptr), Rvalue::Use(Operand::Copy(slot))));
            Place { base: Base::Deref(l), offset: 0, ty }
        });
        match ret.and_then(|r| Some((r, self.narrowed(r.ty)?.1))) {
            Some((r, n)) => {
                let c = Place::local(LocalId(locals.len() as u32), r.ty);
                locals.push(r.ty);
                stmts.push(Stmt::Call { dest: Some(c), callee, args });
                from_c(&n.moves, r, c, &mut stmts);
            }
            None => stmts.push(Stmt::Call { dest: ret, callee, args }),
        }
        if let Some(r) = ret.filter(|r| !r.ty.is_agg()) {
            let slot = Place { base: Base::Deref(data), offset: (first + c.params.len() as u32) * SLOT, ty: r.ty };
            stmts.push(Stmt::Assign(slot, Rvalue::Use(Operand::Copy(r))));
        }
        // A second declaration of one C function with other types (a
        // handle taken as an address by one and as an integer by another)
        // is another thunk, named apart from the first.
        let again = self.program.foreigns[..id.0 as usize].iter().any(|o| o.symbol == c.symbol && o.variadic.is_none());
        Function {
            name: format!("C call {}", c.symbol),
            symbol: mangle(
                package,
                &if indirect {
                    format!("ffi$$ptr{}", id.0)
                } else if c.variadic.is_some() || again {
                    format!("ffi$${}$${}", c.symbol, id.0)
                } else {
                    format!("ffi$${}", c.symbol)
                },
            ),
            locals,
            params: vec![data],
            ret: None,
            ret_local: None,
            blocks: vec![Block {
                stmts: stmts.into_iter().map(|kind| Statement { kind, loc, unwind: None }).collect(),
                term: Terminator::Return,
                term_loc: loc,
                unwind: None,
            }],
            loc,
            vars: Vec::new(),
            abi: Abi::C,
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
            elem_ranges: Default::default(),
            idiom: None,
        }
    }
}

/// A `@Layout(C)` value with a pointer, where an address has 32 bits.
pub(super) struct Narrow {
    /// C's layout of it.
    layout: LayoutId,
    /// Each scalar's place in Dovy's value and in C's.
    moves: Vec<(u32, u32, MTy)>,
}

/// The same place, `by` bytes further, of the type `ty`.
fn part(p: Place, by: u32, ty: MTy) -> Place {
    Place { offset: p.offset + by, ty, ..p }
}

/// Write the value at `dovy` as C keeps it, at `c`: of each address, its
/// low 4 bytes.
fn to_c(moves: &[(u32, u32, MTy)], c: Place, dovy: Place, out: &mut Vec<Stmt>) {
    for &(d, at, t) in moves {
        let t = if t == MTy::Ptr { MTy::I32 } else { t };
        out.push(Stmt::Assign(part(c, at, t), Rvalue::Use(Operand::Copy(part(dovy, d, t)))));
    }
}

/// Read C's value at `c` into `dovy`: an address is 4 bytes and 4 zeros.
fn from_c(moves: &[(u32, u32, MTy)], dovy: Place, c: Place, out: &mut Vec<Stmt>) {
    for &(d, at, t) in moves {
        let w = if t == MTy::Ptr { MTy::I32 } else { t };
        out.push(Stmt::Assign(part(dovy, d, w), Rvalue::Use(Operand::Copy(part(c, at, w)))));
        if t == MTy::Ptr {
            out.push(Stmt::Assign(part(dovy, d + 4, w), Rvalue::Use(Operand::Const(Const::Int(0, w)))));
        }
    }
}

/// The slots of a call of `c` as [`RuntimeFn::FfiRecorded`] takes them;
/// `None` when there are too many for one number, or for a result it cannot
/// describe.
fn slots_shape(c: &crate::Foreign) -> Option<i64> {
    let bits = |ty: MTy| match ty {
        MTy::I8 => 1,
        MTy::I16 => 2,
        MTy::I32 | MTy::F32 => 3,
        MTy::I64 | MTy::F64 => 4,
        _ => 0,
    };
    let slots = c.params.iter().map(|p| bits(p.0)).chain([c.ret.map_or(0, |r| bits(r.0))]);
    let known = c.ret.is_none_or(|r| bits(r.0) != 0);
    (c.params.len() < 20 && known).then(|| slots.enumerate().fold(0i64, |n, (i, b)| n | b << (3 * i)))
}

/// Whether C extends a narrow integer of `ty` as signed.
fn signed(ty: Ty) -> bool {
    matches!(ty, Ty::Int(t) if t.signed())
}

impl FnLower<'_, '_> {
    /// A call through a C function pointer.
    pub(super) fn c_pointer_call(&mut self, callee: ExprId, args: &[ExprId]) -> Val {
        let cty = self.ty(callee);
        let fty = self.l.tys.adt_of(cty).expect("a C function pointer").1[0];
        let (id, thunk, layout) = self.l.ffi_ptr(fty);
        let c = self.l.program.foreigns[id.0 as usize].clone();
        let f = self.expr(callee);
        let f = self.op(f, MTy::Ptr);
        let mut ops = Vec::new();
        for (e, (mty, _)) in args.iter().zip(&c.params) {
            let v = self.expr(*e);
            ops.push(self.slot_arg(v, *mty));
        }
        let pack = self.temp(MTy::Agg(layout));
        self.assign(pack.field(0, MTy::Ptr), Rvalue::Use(f));
        for (i, (op, ty)) in ops.into_iter().enumerate() {
            self.assign(pack.field((i as u32 + 1) * SLOT, ty), Rvalue::Use(op));
        }
        let ret = self.slot_result(pack, (c.params.len() as u32 + 1) * SLOT, c.ret.map(|r| r.0));
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::FfiCall),
            args: vec![Operand::Const(Const::FuncAddr(thunk)), Operand::Addr(pack)],
        });
        self.slot_value(pack, (c.params.len() as u32 + 1) * SLOT, c.ret.map(|r| r.0), ret)
    }

    /// An argument as its slot holds it: a `@Layout(C)` value by address.
    fn slot_arg(&mut self, v: Val, mty: MTy) -> (Operand, MTy) {
        let mty = self.l.dovy_side(mty);
        if mty.is_agg() { (Operand::Addr(self.mem(v, mty)), MTy::Ptr) } else { (self.op(v, mty), mty) }
    }

    /// Before the call: where a `@Layout(C)` result goes, its address in
    /// the result slot.
    fn slot_result(&mut self, pack: Place, offset: u32, ret: Option<MTy>) -> Option<Place> {
        let ty = self.l.dovy_side(ret.filter(|t| t.is_agg())?);
        let t = self.temp(ty);
        self.assign(pack.field(offset, MTy::Ptr), Rvalue::Use(Operand::Addr(t)));
        Some(t)
    }

    /// After the call: the result.
    fn slot_value(&mut self, pack: Place, offset: u32, ret: Option<MTy>, agg: Option<Place>) -> Val {
        match (ret, agg) {
            (_, Some(t)) => Val::Mem(t),
            (Some(mty), None) => Val::Op(self.compute(mty, Rvalue::Use(Operand::Copy(pack.field(offset, mty))))),
            (None, None) => Val::None,
        }
    }

    /// A call of the C function `func`, through its thunk.
    pub(super) fn foreign_call(&mut self, func: hir::FuncId, args: &[(usize, ExprId)], ty: Ty) -> Val {
        let fixed = self.l.hir.func(func).params.len();
        let (id, thunk, layout) = if args.iter().any(|(i, _)| *i >= fixed) {
            let mut extra: Vec<(usize, (MTy, bool))> =
                args.iter().filter(|(i, _)| *i >= fixed).map(|(i, e)| (*i, self.c_promoted(self.ty(*e)))).collect();
            extra.sort_by_key(|x| x.0);
            self.l.ffi_var(func, extra.into_iter().map(|x| x.1).collect())
        } else {
            self.l.ffi(func)
        };
        let c = self.l.program.foreigns[id.0 as usize].clone();
        let mut ops: Vec<Option<(Operand, MTy)>> = vec![None; c.params.len()];
        for (i, e) in args {
            let v = self.expr(*e);
            if let Some((mty, _)) = c.params.get(*i) {
                ops[*i] = Some(if *i >= fixed { self.promote(v, self.ty(*e), *mty) } else { self.slot_arg(v, *mty) });
            }
        }
        let _ = ty;
        // A leaf of a Rust bridge calls nothing and keeps nothing on the
        // stack: it needs no other than the fiber's, so no thunk either.
        // A recorded run (33.4) sees every call.
        if c.symbol.starts_with("dovyrs_leaf_") && !crate::recorded_build() {
            let args = ops.into_iter().flatten().map(|(op, _)| op).collect();
            let dest = c.ret.map(|(ty, _)| self.temp(ty));
            self.push(Stmt::Call { dest, callee: Callee::Foreign(id), args });
            return dest.map_or(Val::None, |d| Val::Op(Operand::Copy(d)));
        }
        let pack = self.temp(MTy::Agg(layout));
        for (i, op) in ops.into_iter().enumerate() {
            let Some((op, mty)) = op else { continue };
            self.assign(pack.field(i as u32 * SLOT, mty), Rvalue::Use(op));
        }
        let offset = c.params.len() as u32 * SLOT;
        let ret = self.slot_result(pack, offset, c.ret.map(|r| r.0));
        let mut call = vec![Operand::Const(Const::FuncAddr(thunk)), Operand::Addr(pack)];
        let shape = (crate::recorded_build() && self.l.hir.foreign_reads.contains(&func)).then(|| slots_shape(&c));
        let callee = match shape.flatten() {
            Some(shape) => {
                call.push(Operand::Const(Const::Int(shape, MTy::I64)));
                call.push(Operand::Const(Const::Int(i64::from(offset / SLOT), MTy::I64)));
                RuntimeFn::FfiRecorded
            }
            None => RuntimeFn::FfiCall,
        };
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(callee), args: call });
        self.slot_value(pack, offset, c.ret.map(|r| r.0), ret)
    }

    /// The C type a variable argument of the type `ty` is passed as, after
    /// C's promotions: integers narrower than `int`, `Bool` and enums of
    /// them become `int`, and `f32` becomes `double`.
    fn c_promoted(&mut self, ty: Ty) -> (MTy, bool) {
        let signed = |t: Ty| matches!(t, Ty::Int(i) if i.signed());
        let (m, s) = match ty {
            Ty::Bool => (MTy::I8, false),
            Ty::Float(_) => (MTy::F64, true),
            _ => match self.l.tys.adt_of(ty) {
                Some((a, _)) if self.l.hir.c_enum(a).is_some() => {
                    let int = self.l.hir.c_enum(a).unwrap();
                    (self.l.tag_mty(a), int.signed())
                }
                _ => (self.l.c_mty(ty).unwrap_or(MTy::Ptr), signed(ty)),
            },
        };
        match m {
            MTy::I8 | MTy::I16 => (MTy::I32, s),
            other => (other, s),
        }
    }

    /// A variable argument as C's promotions make it: `to`.
    fn promote(&mut self, v: Val, ty: Ty, to: MTy) -> (Operand, MTy) {
        let (from, signed) = match ty {
            Ty::Bool => (MTy::I8, false),
            _ => match self.l.tys.adt_of(ty) {
                Some((a, _)) if self.l.hir.c_enum(a).is_some() => {
                    (self.l.tag_mty(a), self.l.hir.c_enum(a).is_some_and(|i| i.signed()))
                }
                _ => (self.l.c_mty(ty).unwrap_or(to), matches!(ty, Ty::Int(i) if i.signed())),
            },
        };
        let x = match self.l.tys.adt_of(ty) {
            // A `@Layout(C)` enum is its tag, which is its backing value.
            Some((a, _)) if self.l.hir.c_enum(a).is_some() => {
                let whole = self.l.mty(ty).expect("an enum has a layout");
                let at = self.mem(v, whole);
                Operand::Copy(Place { ty: from, ..at })
            }
            _ => self.op(v, from),
        };
        if from == to {
            return (x, to);
        }
        let num = |m: MTy| match m {
            MTy::F32 => Num::Float { bits: 32 },
            MTy::F64 => Num::Float { bits: 64 },
            MTy::I8 => Num::Int { bits: 8, signed },
            MTy::I16 => Num::Int { bits: 16, signed },
            MTy::I32 => Num::Int { bits: 32, signed },
            _ => Num::Int { bits: 64, signed },
        };
        let site = self.l.program.add_data(Vec::new());
        (self.compute(to, Rvalue::Cast { from: num(from), to: num(to), value: x, site }), to)
    }

    /// The members of `Ptr<T>` and `c.Str` declared `= intrinsic()`.
    pub(super) fn ptr_intrinsic(&mut self, name: &str) {
        let me = self.locals[self.body.params[0].0 as usize].expect("a pointer is a local");
        let ptr = Operand::Copy(Place::local(me, MTy::Ptr));
        let param = |f: &Self, i: usize| {
            let l = f.locals[f.body.params[i + 1].0 as usize].expect("a parameter");
            Place::local(l, f.func.locals[l.0 as usize])
        };
        let result = match name.rsplit('.').next().unwrap_or(name) {
            "address" | "cast" | "bytes" => Val::Op(self.compute(self.func.ret.unwrap(), Rvalue::Use(ptr))),
            "read" if let Some(moves) = self.c_moves() => {
                let ty = self.func.ret.unwrap();
                let word = self.word_cell();
                let to = if ty.is_agg() { self.temp(ty) } else { word };
                let mut out = Vec::new();
                from_c(&moves, to, Place { base: Base::Deref(me), offset: 0, ty }, &mut out);
                out.into_iter().for_each(|s| self.push(s));
                if ty.is_agg() { Val::Mem(to) } else { Val::Op(Operand::Copy(to.field(0, ty))) }
            }
            "write" if let Some(moves) = self.c_moves() => {
                let value = param(self, 0);
                let from = if value.ty.is_agg() {
                    value
                } else {
                    let w = self.word_cell();
                    self.assign(w.field(0, value.ty), Rvalue::Use(Operand::Copy(value)));
                    w
                };
                let mut out = Vec::new();
                to_c(&moves, Place { base: Base::Deref(me), offset: 0, ty: value.ty }, from, &mut out);
                out.into_iter().for_each(|s| self.push(s));
                Val::None
            }
            "read" => {
                let ty = self.func.ret.unwrap();
                let at = Place { base: Base::Deref(me), offset: 0, ty };
                // A `@Layout(C)` value is copied out whole.
                if ty.is_agg() { Val::Mem(at) } else { Val::Op(self.compute(ty, Rvalue::Use(Operand::Copy(at)))) }
            }
            "write" => {
                let value = param(self, 0);
                let place = Place { base: Base::Deref(me), offset: 0, ty: value.ty };
                if value.ty.is_agg() {
                    self.push(Stmt::Copy { dst: place, src: value });
                } else {
                    self.assign(place, Rvalue::Use(Operand::Copy(value)));
                }
                Val::None
            }
            "offset" => {
                let elem = self.l.tys.adt_of(self.local_tys[self.body.params[0].0 as usize]).map(|(_, a)| a[0]);
                let size = match elem {
                    Some(t) if hir::foreign::word_is_32() && self.l.crosses(t) => self.l.c_shape(t).0.max(1),
                    _ => elem.and_then(|t| self.l.mty(t)).map_or(1, |m| self.l.program.size_of(m)),
                } as i64;
                // Unchecked, as everything about a raw pointer is: an
                // address computed in place, which optimized code folds
                // into the loads and stores that use it. A count may be
                // negative.
                let count = Operand::Copy(param(self, 0));
                let bytes = if size == 1 {
                    count
                } else {
                    let site = self.l.program.add_data(Vec::new());
                    let num = Num::Int { bits: 64, signed: true };
                    let scale = self.int(size, MTy::I64);
                    self.compute(MTy::I64, Rvalue::Bin(BinOp::MulWrap, num, count, scale, site))
                };
                Val::Op(self.compute(MTy::Ptr, Rvalue::Offset(ptr, bytes, 1)))
            }
            "prefetch" => {
                self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Prefetch), args: vec![ptr] });
                Val::None
            }
            other => panic!("no intrinsic `{other}` on `Ptr`"),
        };
        if let Some(r) = self.func.ret_local {
            let t = self.func.ret.unwrap();
            self.store(Place::local(r, t), result);
        }
        self.term(Terminator::Return);
    }

    /// How C lays out what this member of `Ptr<T>` reads or writes, when it
    /// is not as Dovy does.
    fn c_moves(&mut self) -> Option<Vec<(u32, u32, MTy)>> {
        if !hir::foreign::word_is_32() {
            return None;
        }
        let of = self.l.tys.adt_of(self.local_tys[self.body.params[0].0 as usize]).map(|(_, a)| a[0])?;
        let moves = if self.l.crosses(of) { self.l.c_shape(of).2 } else { Vec::new() };
        moves.iter().any(|m| m.2 == MTy::Ptr).then_some(moves)
    }

    /// A cell of 8 bytes, which holds an address.
    fn word_cell(&mut self) -> Place {
        let layout = LayoutId(self.l.program.layouts.len() as u32);
        self.l.program.layouts.push(Layout {
            size: SLOT,
            align: SLOT,
            name: "<an address>".into(),
            class: false,
            fields: Vec::new(),
            variants: Vec::new(),
            refs: Vec::new(),
        });
        self.temp(MTy::Agg(layout))
    }

    /// The prelude's `__hex(n)`: `n` in hexadecimal.
    pub(super) fn hex_intrinsic(&mut self) {
        let l = self.locals[self.body.params[0].0 as usize].expect("a parameter");
        let r = self.func.ret_local.expect("`__hex` gives a string");
        let out = Place::local(r, self.func.locals[r.0 as usize]);
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::FmtHex),
            args: vec![Operand::Addr(out), Operand::Copy(Place::local(l, MTy::I64))],
        });
        self.term(Terminator::Return);
    }

    /// `s.toC()` and `String.fromC(p)`.
    pub(super) fn c_string(&mut self, to_c: bool, arg: ExprId) -> Val {
        let v = self.expr(arg);
        if to_c {
            let s = self.mem(v, MTy::Agg(crate::STRING));
            let out = self.temp(MTy::Ptr);
            self.push(Stmt::Call {
                dest: Some(out),
                callee: Callee::Runtime(RuntimeFn::ToC),
                args: vec![Operand::Addr(s)],
            });
            return at(out);
        }
        let p = self.op(v, MTy::Ptr);
        let out = self.temp(MTy::Agg(crate::STRING));
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::FromC),
            args: vec![Operand::Addr(out), p],
        });
        self.own(Val::Mem(out), Ty::Str)
    }
}

/// How a C header spells `ty`, a type that crosses to C (chapter 25.8).
/// The `@Layout(C)` values it uses are added to `structs`.
pub(crate) fn c_name(hir: &hir::Hir, ty: hir::Ty, structs: &mut Vec<crate::CStructDecl>) -> String {
    use hir::{FloatTy, IntTy, Ty};
    let ty = hir.inner(ty).unwrap_or(ty);
    if let Some(a) = hir.c_struct(ty) {
        let def = hir.adt(a);
        let name = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
        if !structs.iter().any(|s| s.name == name) {
            let fields = def.fields.iter().map(|f| (c_name(hir, f.ty, structs), f.name.clone())).collect();
            let file = hir.funcs[def.ctor.0 as usize].span.file as u32;
            structs.push(crate::CStructDecl { name: name.clone(), file, fields, values: None });
        }
        return name;
    }
    if let Some((a, _)) = hir.adt_of(ty)
        && let Some(int) = hir.c_enum(a)
    {
        let def = hir.adt(a);
        let name = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
        if !structs.iter().any(|s| s.name == name) {
            let values = def.variants.iter().enumerate().map(|(i, v)| (v.name.clone(), hir.tag_value(a, i))).collect();
            let file = hir.reprs.get(&a).map_or(0, |r| r.file);
            let int = c_name(hir, Ty::Int(int), structs);
            structs.push(crate::CStructDecl {
                name: name.clone(),
                file,
                fields: Vec::new(),
                values: Some((int, values)),
            });
        }
        return name;
    }
    match ty {
        Ty::Bool => "bool".into(),
        Ty::Char => "uint32_t".into(),
        Ty::Int(t) => match t {
            IntTy::I8 => "int8_t",
            IntTy::I16 => "int16_t",
            IntTy::I32 => "int32_t",
            IntTy::I64 => "int64_t",
            IntTy::U8 => "uint8_t",
            IntTy::U16 => "uint16_t",
            IntTy::U32 => "uint32_t",
            IntTy::U64 => "uint64_t",
        }
        .into(),
        Ty::Float(FloatTy::F32) => "float".into(),
        Ty::Float(FloatTy::F64) => "double".into(),
        _ => match hir.adt_of(ty) {
            Some((a, _)) if Some(a) == hir.cstr => "const char *".into(),
            Some((a, args)) if Some(a) == hir.ptr => match args.first() {
                Some(t @ (Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_))) => {
                    format!("{} *", c_name(hir, *t, structs))
                }
                Some(t) if hir.c_struct(*t).is_some() => format!("{} *", c_name(hir, *t, structs)),
                _ => "void *".into(),
            },
            Some((a, args)) if Some(a) == hir.cfn => {
                let Some((params, ret)) = args.first().and_then(|f| hir.fn_of(*f)).map(|(p, r)| (p.to_vec(), r)) else {
                    return "void (*)(void)".into();
                };
                let ret = if ret == Ty::Unit { "void".to_string() } else { c_name(hir, ret, structs) };
                let params: Vec<String> = params.iter().map(|p| c_name(hir, *p, structs)).collect();
                let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
                format!("{ret} (*)({params})")
            }
            _ => "void *".into(),
        },
    }
}

/// The argument a thunk passes for a slot: a scalar, or the `@Layout(C)`
/// value at the address the slot holds.
fn by_slot(l: LocalId, ty: MTy) -> Operand {
    if ty.is_agg() {
        Operand::Addr(Place { base: Base::Deref(l), offset: 0, ty })
    } else {
        Operand::Copy(Place::local(l, ty))
    }
}
