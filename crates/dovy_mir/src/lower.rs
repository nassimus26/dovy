// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lowering from the checked HIR to MIR.
//!
//! The HIR has no errors left when it gets here: the driver lowers only a
//! package whose checking reported nothing.

use std::collections::{HashMap, HashSet};

use dovy_hir as hir;
use dovy_hir::{AdtKind, ExprId, ExprKind, FuncKind, Hir, Ty};

use crate::{
    Base, BinOp, Block, BlockId, Callee, Const, DbgTy, FuncId, Function, Layout, LayoutField, LayoutId, Loc, LocalId,
    MTy, Num, OBJECT_HEADER, Operand, Place, Program, RuntimeFn, Rvalue, STRING, Site, SourceFile, Statement, Stmt,
    Terminator, TrapKind, UnOp, Var, mangle,
};

/// Lower a checked package. `files` are the package's source files, in
/// the order of `Span::file`; `locate` turns a span into the line and
/// column of its start.
pub fn lower(
    hir: &Hir,
    package: &[&str],
    ptr_bytes: u32,
    files: Vec<SourceFile>,
    locate: &dyn Fn(hir::Span) -> Loc,
) -> Program {
    let mut program = Program::new(ptr_bytes);
    program.files = files;
    let mut l = Lower {
        hir,
        program,
        layouts: Vec::new(),
        offsets: Vec::new(),
        variant_offsets: Vec::new(),
        nullables: HashMap::new(),
        locate,
    };
    for id in 0..hir.adts.len() {
        l.layout(hir::AdtId(id as u32));
    }
    for def in &hir.funcs {
        let f = FnLower::lower(&mut l, def, package);
        l.program.functions.push(f);
    }
    l.program.entry = hir.entry.map(|f| FuncId(f.0));
    l.program
}

struct Lower<'a> {
    hir: &'a Hir,
    program: Program,
    /// Per type: the layout of a value, or of a class instance's fields.
    layouts: Vec<Option<LayoutId>>,
    /// Per type and field: the byte offset, if the field takes space.
    offsets: Vec<Vec<Option<u32>>>,
    /// Per enum, variant and field: the byte offset, if the field takes space.
    variant_offsets: Vec<Vec<Vec<Option<u32>>>>,
    /// Per nullable type stored with a tag: its layout and the offset of
    /// the value inside.
    nullables: HashMap<hir::TyId, (LayoutId, u32)>,
    locate: &'a dyn Fn(hir::Span) -> Loc,
}

impl Lower<'_> {
    fn layout(&mut self, id: hir::AdtId) -> LayoutId {
        let i = id.0 as usize;
        if self.layouts.len() <= i {
            self.layouts.resize(self.hir.adts.len(), None);
            self.offsets.resize(self.hir.adts.len(), Vec::new());
            self.variant_offsets.resize(self.hir.adts.len(), Vec::new());
        }
        if let Some(l) = self.layouts[i] {
            return l;
        }
        let adt = self.hir.adt(id);
        if adt.kind == AdtKind::Enum {
            return self.enum_layout(id);
        }
        let mut size = 0u32;
        let mut align = 1u32;
        let mut offsets = Vec::new();
        let mut fields = Vec::new();
        for f in &adt.fields {
            match self.mty(f.ty) {
                Some(t) => {
                    let (s, a) = (self.program.size_of(t), self.program.align_of(t));
                    size = size.next_multiple_of(a);
                    offsets.push(Some(size));
                    if let Some(ty) = self.dbg_ty(f.ty) {
                        fields.push(LayoutField { name: f.name.clone(), offset: size, ty });
                    }
                    size += s;
                    align = align.max(a);
                }
                None => offsets.push(None),
            }
        }
        let size = size.next_multiple_of(align);
        let id = LayoutId(self.program.layouts.len() as u32);
        let class = adt.kind == AdtKind::Class;
        self.program.layouts.push(Layout { size, align, name: adt.name.clone(), class, fields });
        self.layouts[i] = Some(id);
        self.offsets[i] = offsets;
        id
    }

    /// An enum: a tag, then the fields of the variant it holds, each
    /// variant laid out from the same offset.
    fn enum_layout(&mut self, id: hir::AdtId) -> LayoutId {
        let adt = self.hir.adt(id);
        let tag = self.tag_mty(id);
        let tag_size = self.program.size_of(tag);
        let mut per_variant = Vec::new();
        let mut payload_align = 1u32;
        for v in &adt.variants {
            let mut size = 0u32;
            let mut offsets = Vec::new();
            for f in &v.fields {
                match self.mty(f.ty) {
                    Some(t) => {
                        let (s, a) = (self.program.size_of(t), self.program.align_of(t));
                        size = size.next_multiple_of(a);
                        offsets.push(Some(size));
                        size += s;
                        payload_align = payload_align.max(a);
                    }
                    None => offsets.push(None),
                }
            }
            per_variant.push((offsets, size));
        }
        let start = tag_size.next_multiple_of(payload_align);
        let align = payload_align.max(tag_size);
        let mut size = tag_size;
        let mut fields = vec![LayoutField {
            name: "tag".into(),
            offset: 0,
            ty: DbgTy::Int { bits: 8 * tag_size as u8, signed: false },
        }];
        let mut all = Vec::new();
        for (v, (offsets, vsize)) in adt.variants.iter().zip(per_variant) {
            if vsize > 0 {
                size = size.max(start + vsize);
            }
            let offsets: Vec<Option<u32>> = offsets.into_iter().map(|o| o.map(|o| start + o)).collect();
            for (f, off) in v.fields.iter().zip(&offsets) {
                if let (Some(off), Some(ty)) = (off, self.dbg_ty(f.ty)) {
                    fields.push(LayoutField { name: format!("{}.{}", v.name, f.name), offset: *off, ty });
                }
            }
            all.push(offsets);
        }
        let size = size.next_multiple_of(align);
        let layout = LayoutId(self.program.layouts.len() as u32);
        let name = self.hir.adt(id).name.clone();
        self.program.layouts.push(Layout { size, align, name, class: false, fields });
        let i = id.0 as usize;
        self.layouts[i] = Some(layout);
        self.variant_offsets[i] = all;
        layout
    }

    /// Whether a `T?` is a pointer that is null for null: when `T` is a class.
    fn niche(&self, ty: Ty) -> bool {
        matches!(self.hir.inner(ty), Some(Ty::Adt(id)) if self.hir.adt(id).kind == AdtKind::Class)
    }

    /// A `T?` that is not a class reference: a byte that is 1 when there
    /// is a value, then the value.
    fn nullable_layout(&mut self, ty: Ty) -> (LayoutId, u32) {
        let Ty::Nullable(id) = ty else { unreachable!() };
        if let Some(l) = self.nullables.get(&id) {
            return *l;
        }
        let inner = self.hir.inner(ty).unwrap();
        let mut fields = vec![LayoutField { name: "some".into(), offset: 0, ty: DbgTy::Bool }];
        let (size, align, off) = match self.mty(inner) {
            Some(t) => {
                let (s, a) = (self.program.size_of(t), self.program.align_of(t));
                let off = 1u32.next_multiple_of(a);
                if let Some(d) = self.dbg_ty(inner) {
                    fields.push(LayoutField { name: "value".into(), offset: off, ty: d });
                }
                ((off + s).next_multiple_of(a), a, off)
            }
            None => (1, 1, 1),
        };
        let layout = LayoutId(self.program.layouts.len() as u32);
        let name = self.hir.show(ty);
        self.program.layouts.push(Layout { size, align, name, class: false, fields });
        self.nullables.insert(id, (layout, off));
        (layout, off)
    }

    /// The type of an enum's tag: the variant's index.
    fn tag_mty(&self, id: hir::AdtId) -> MTy {
        match self.hir.adt(id).variants.len() {
            0..=256 => MTy::I8,
            257..=65536 => MTy::I16,
            _ => MTy::I32,
        }
    }

    fn variant_field(&mut self, adt: hir::AdtId, variant: usize, index: usize) -> Option<(u32, MTy)> {
        self.layout(adt);
        let ty = self.hir.adt(adt).variants[variant].fields[index].ty;
        let off = self.variant_offsets[adt.0 as usize][variant][index]?;
        Some((off, self.mty(ty)?))
    }

    /// The machine type of a value of `ty`; `None` for types without values.
    fn mty(&mut self, ty: Ty) -> Option<MTy> {
        Some(match ty {
            Ty::Unit | Ty::Never | Ty::Null => return None,
            Ty::Nullable(_) if self.niche(ty) => MTy::Ptr,
            Ty::Nullable(_) => MTy::Agg(self.nullable_layout(ty).0),
            Ty::Bool => MTy::I8,
            Ty::Char => MTy::I32,
            Ty::Str => MTy::Agg(STRING),
            Ty::Int(t) => match t.bits() {
                8 => MTy::I8,
                16 => MTy::I16,
                32 => MTy::I32,
                _ => MTy::I64,
            },
            Ty::Float(hir::FloatTy::F32) => MTy::F32,
            Ty::Float(hir::FloatTy::F64) => MTy::F64,
            Ty::Adt(id) => match self.hir.adt(id).kind {
                AdtKind::Value | AdtKind::Enum => MTy::Agg(self.layout(id)),
                AdtKind::Class => MTy::Ptr,
            },
            Ty::Error => unreachable!("lowering a program with type errors"),
        })
    }

    /// The type the debugger shows for a value of `ty`.
    fn dbg_ty(&mut self, ty: Ty) -> Option<DbgTy> {
        Some(match ty {
            Ty::Unit | Ty::Never | Ty::Error | Ty::Null => return None,
            Ty::Nullable(_) if self.niche(ty) => return self.dbg_ty(self.hir.inner(ty).unwrap()),
            Ty::Nullable(_) => DbgTy::Value(self.nullable_layout(ty).0),
            Ty::Bool => DbgTy::Bool,
            Ty::Char => DbgTy::Char,
            Ty::Str => DbgTy::String,
            Ty::Int(t) => DbgTy::Int { bits: t.bits() as u8, signed: t.signed() },
            Ty::Float(hir::FloatTy::F32) => DbgTy::Float { bits: 32 },
            Ty::Float(hir::FloatTy::F64) => DbgTy::Float { bits: 64 },
            Ty::Adt(id) => match self.hir.adt(id).kind {
                AdtKind::Value | AdtKind::Enum => DbgTy::Value(self.layout(id)),
                AdtKind::Class => DbgTy::Class(self.layout(id)),
            },
        })
    }

    fn loc(&self, span: hir::Span) -> Loc {
        (self.locate)(span)
    }

    /// The position of the last character of `span`.
    fn end_loc(&self, span: hir::Span) -> Loc {
        let end = span.range.end().checked_sub(1.into()).unwrap_or(span.range.end()).max(span.range.start());
        (self.locate)(hir::Span { file: span.file, range: hir::TextRange::empty(end) })
    }

    fn num(&self, ty: Ty) -> Num {
        match ty {
            Ty::Int(t) => Num::Int { bits: t.bits() as u8, signed: t.signed() },
            Ty::Float(hir::FloatTy::F32) => Num::Float { bits: 32 },
            Ty::Float(hir::FloatTy::F64) => Num::Float { bits: 64 },
            Ty::Bool => Num::Int { bits: 8, signed: false },
            Ty::Char => Num::Int { bits: 32, signed: false },
            _ => self.ptr_num(),
        }
    }

    fn ptr_num(&self) -> Num {
        Num::Int { bits: (self.program.ptr_bytes * 8) as u8, signed: false }
    }

    fn field(&mut self, adt: hir::AdtId, index: usize) -> Option<(u32, MTy)> {
        self.layout(adt);
        let ty = self.hir.adt(adt).fields[index].ty;
        let off = self.offsets[adt.0 as usize][index]?;
        Some((off, self.mty(ty)?))
    }
}

/// An expression's result.
#[derive(Debug, Clone, Copy)]
enum Val {
    /// No value: `Unit`, or code that is never reached.
    None,
    Op(Operand),
    /// An aggregate, in memory.
    Mem(Place),
}

struct FnLower<'l, 'a> {
    l: &'l mut Lower<'a>,
    body: &'a hir::Body,
    func: Function,
    cur: BlockId,
    locals: Vec<Option<LocalId>>,
    /// `self` of a `mut fun` is a pointer to the caller's value.
    self_by_ref: bool,
    loops: Vec<(BlockId, BlockId)>,
    /// Locals made for intermediate results, which nothing else changes.
    temps: HashSet<LocalId>,
    /// The source position of the code being lowered.
    loc: Loc,
}

impl<'l, 'a> FnLower<'l, 'a> {
    fn lower(l: &'l mut Lower<'a>, def: &'a hir::FuncDef, package: &[&str]) -> Function {
        let body = def.body.as_ref().expect("checked functions have bodies");
        let self_by_ref = matches!(def.kind, FuncKind::Method { adt, mutates: true } if l.hir.adt(adt).kind.is_value());
        let ret = l.mty(def.ret);
        let func = Function {
            name: def.name.clone(),
            symbol: mangle(package, &def.name),
            locals: Vec::new(),
            params: Vec::new(),
            ret,
            ret_local: None,
            blocks: vec![Block::default()],
            loc: l.loc(def.span),
            vars: Vec::new(),
        };
        let mut f = FnLower {
            l,
            body,
            func,
            cur: BlockId(0),
            locals: Vec::new(),
            self_by_ref,
            loops: Vec::new(),
            temps: HashSet::new(),
            loc: Loc::default(),
        };
        f.loc = f.func.loc;
        for (i, local) in body.locals.iter().enumerate() {
            let ty = if local.is_self && self_by_ref { Some(MTy::Ptr) } else { f.l.mty(local.ty) };
            let id = ty.map(|t| f.new_local(t));
            f.locals.push(id);
            // Compiler temporaries have names such as `<temp>`.
            if let Some(id) = id
                && !local.name.starts_with('<')
                && let Some(dty) = f.l.dbg_ty(local.ty)
            {
                f.func.vars.push(Var {
                    name: local.name.clone(),
                    local: id,
                    ty: dty,
                    param: body.params.contains(&hir::LocalId(i as u32)),
                    by_ref: local.is_self && self_by_ref,
                });
            }
        }
        f.func.params = body.params.iter().filter_map(|p| f.locals[p.0 as usize]).collect();
        if let Some(t) = ret {
            let r = f.new_local(t);
            f.func.ret_local = Some(r);
        }
        if let Some(root) = body.root {
            let v = f.expr(root);
            // The implicit return stops at the end of the body.
            f.loc = f.l.end_loc(f.body.expr(root).span);
            if let Some(r) = f.func.ret_local {
                f.store(Place::local(r, ret.unwrap()), v);
            }
            f.term(Terminator::Return);
        }
        f.func
    }

    // ------------------------------------------------------------ building

    fn new_local(&mut self, ty: MTy) -> LocalId {
        self.func.locals.push(ty);
        LocalId(self.func.locals.len() as u32 - 1)
    }

    fn temp(&mut self, ty: MTy) -> Place {
        let l = self.new_local(ty);
        self.temps.insert(l);
        Place::local(l, ty)
    }

    fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block::default());
        BlockId(self.func.blocks.len() as u32 - 1)
    }

    fn switch(&mut self, b: BlockId) {
        self.cur = b;
    }

    fn push(&mut self, s: Stmt) {
        let loc = self.loc;
        self.func.blocks[self.cur.0 as usize].stmts.push(Statement { kind: s, loc });
    }

    /// End the current block. Code after this goes to a new block that
    /// nothing jumps to.
    fn term(&mut self, t: Terminator) {
        self.set_term(t);
        let dead = self.new_block();
        self.switch(dead);
    }

    /// End the current block, continuing in `next`.
    fn term_to(&mut self, t: Terminator, next: BlockId) {
        self.set_term(t);
        self.switch(next);
    }

    fn set_term(&mut self, t: Terminator) {
        let block = &mut self.func.blocks[self.cur.0 as usize];
        block.term = t;
        block.term_loc = self.loc;
    }

    fn site(&mut self, e: ExprId) -> Site {
        let loc = self.l.loc(self.body.expr(e).span);
        let text = format!("{}:{}", self.l.program.files[loc.file as usize].display, loc.line);
        self.l.program.add_data(text.into_bytes())
    }

    fn ty(&self, e: ExprId) -> Ty {
        self.body.expr(e).ty
    }

    fn assign(&mut self, dst: Place, rv: Rvalue) {
        self.push(Stmt::Assign(dst, rv));
    }

    /// Compute `rv` into a new scalar temporary.
    fn compute(&mut self, ty: MTy, rv: Rvalue) -> Operand {
        let t = self.temp(ty);
        self.assign(t, rv);
        Operand::Copy(t)
    }

    fn store(&mut self, dst: Place, v: Val) {
        match v {
            Val::None => {}
            Val::Op(o) => self.assign(dst, Rvalue::Use(o)),
            Val::Mem(src) => {
                if src != dst {
                    self.push(Stmt::Copy { dst, src });
                }
            }
        }
    }

    fn op(&mut self, v: Val, ty: MTy) -> Operand {
        match v {
            Val::Op(o) => o,
            // Unreachable code: any value will do.
            Val::None => Operand::Const(match ty {
                MTy::F32 => Const::F32(0.0),
                MTy::F64 => Const::F64(0.0),
                t => Const::Int(0, t),
            }),
            Val::Mem(p) => panic!("aggregate {p} used as a scalar"),
        }
    }

    fn mem(&mut self, v: Val, ty: MTy) -> Place {
        match v {
            Val::Mem(p) => p,
            Val::None => self.temp(ty),
            Val::Op(o) => panic!("scalar {o} used as an aggregate"),
        }
    }

    fn int(&self, v: i64, ty: MTy) -> Operand {
        Operand::Const(Const::Int(v, ty))
    }

    // --------------------------------------------------------------- order

    /// Whether evaluating `e` can change a variable or a field.
    fn may_write(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => false,
            ExprKind::Field { base, .. } => self.may_write(*base),
            ExprKind::Unary(_, a) | ExprKind::Lift(a) | ExprKind::NonNull(a) => self.may_write(*a),
            ExprKind::IsNull { value, .. } => self.may_write(*value),
            ExprKind::Variant { fields, .. } => fields.iter().any(|(_, e)| self.may_write(*e)),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => self.may_write(*a) || self.may_write(*b),
            ExprKind::Interp(parts) => {
                parts.iter().any(|p| matches!(p, hir::InterpPart::Expr(e) if self.may_write(*e)))
            }
            ExprKind::Builtin(hir::Builtin::Convert | hir::Builtin::ByteCount | hir::Builtin::CharCount, a) => {
                a.iter().any(|e| self.may_write(*e))
            }
            _ => true,
        }
    }

    /// Evaluate in order. A value read from a variable is copied when a
    /// later expression could change the variable before it is used.
    fn eval_list(&mut self, exprs: &[ExprId]) -> Vec<Val> {
        let mut out = Vec::with_capacity(exprs.len());
        for (i, &e) in exprs.iter().enumerate() {
            let v = self.expr(e);
            let later_writes = exprs[i + 1..].iter().any(|&x| self.may_write(x));
            out.push(if later_writes { self.snapshot(v) } else { v });
        }
        out
    }

    fn snapshot(&mut self, v: Val) -> Val {
        match v {
            Val::Op(Operand::Copy(p)) if !self.is_temp(p) => {
                let t = self.temp(p.ty);
                self.assign(t, Rvalue::Use(Operand::Copy(p)));
                Val::Op(Operand::Copy(t))
            }
            Val::Mem(p) if !self.is_temp(p) => {
                let t = self.temp(p.ty);
                self.push(Stmt::Copy { dst: t, src: p });
                Val::Mem(t)
            }
            v => v,
        }
    }

    fn is_temp(&self, p: Place) -> bool {
        matches!(p.base, Base::Local(l) if self.temps.contains(&l))
    }

    // --------------------------------------------------------- expressions

    fn expr(&mut self, e: ExprId) -> Val {
        let outer = self.loc;
        self.loc = self.l.loc(self.body.expr(e).span);
        let v = self.expr_inner(e);
        if self.ty(e) == Ty::Never {
            self.term(Terminator::Unreachable);
            self.loc = outer;
            return Val::None;
        }
        self.loc = outer;
        v
    }

    fn expr_inner(&mut self, e: ExprId) -> Val {
        let ty = self.ty(e);
        match &self.body.expr(e).kind {
            ExprKind::Lit(lit) => self.lit(lit, ty),
            ExprKind::Local(_) | ExprKind::Field { .. } => match self.place(e) {
                Some(p) if p.ty.is_agg() => Val::Mem(p),
                Some(p) => Val::Op(Operand::Copy(p)),
                None => Val::None,
            },
            ExprKind::Call { func, receiver, args, defaults } => self.call(*func, *receiver, args, defaults, ty),
            ExprKind::New { adt, fields } => self.new_instance(*adt, fields),
            ExprKind::Variant { adt, variant, fields } => self.variant(*adt, *variant, fields),
            ExprKind::Match { scrutinee, arms } => self.match_expr(ty, *scrutinee, arms),
            ExprKind::Lift(x) => {
                let v = self.expr(*x);
                self.wrap(v, ty)
            }
            ExprKind::NonNull(x) => {
                let v = self.expr(*x);
                self.payload(v, self.ty(*x))
            }
            ExprKind::IsNull { value, negated } => {
                let vt = self.ty(*value);
                let v = self.expr(*value);
                if vt == Ty::Null {
                    return Val::Op(self.int(i64::from(!*negated), MTy::I8));
                }
                let some = self.some_flag(v, vt);
                if *negated {
                    return Val::Op(some);
                }
                let site = self.l.program.add_data(Vec::new());
                let one = self.int(1, MTy::I8);
                Val::Op(
                    self.compute(
                        MTy::I8,
                        Rvalue::Bin(BinOp::Xor, Num::Int { bits: 8, signed: false }, some, one, site),
                    ),
                )
            }
            ExprKind::Elvis { value, default } => self.elvis(ty, *value, *default),
            ExprKind::SafeAccess { base, tmp, access } => self.safe_access(ty, *base, *tmp, *access),
            ExprKind::Builtin(b, args) => self.builtin(e, *b, args),
            ExprKind::Unary(op, a) => self.unary(e, *op, *a),
            ExprKind::Binary(op, a, b) => {
                let vals = self.eval_list(&[*a, *b]);
                let operand_ty = self.ty(*a);
                let site = self.site(e);
                self.binary(site, *op, operand_ty, vals[0], vals[1])
            }
            ExprKind::Logic(op, a, b) => self.logic(*op, *a, *b),
            ExprKind::Block { stmts, tail } => {
                for s in stmts {
                    self.stmt(s);
                }
                match tail {
                    Some(t) => self.expr(*t),
                    None => Val::None,
                }
            }
            ExprKind::If { cond, then, els } => self.if_expr(ty, *cond, *then, *els),
            ExprKind::While { cond, body } => {
                let (head, body_b, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.term_to(Terminator::Goto(head), head);
                let c = self.expr(*cond);
                let c = self.op(c, MTy::I8);
                self.term_to(Terminator::Branch { cond: c, then: body_b, els: exit }, body_b);
                self.loops.push((head, exit));
                self.expr(*body);
                self.loops.pop();
                self.term_to(Terminator::Goto(head), exit);
                Val::None
            }
            ExprKind::ForRange { var, start, end, inclusive, body } => {
                self.for_range(*var, *start, *end, *inclusive, *body);
                Val::None
            }
            ExprKind::Return(value) => {
                if let Some(v) = value {
                    let v = self.expr(*v);
                    if let Some(r) = self.func.ret_local {
                        let t = self.func.ret.unwrap();
                        self.store(Place::local(r, t), v);
                    }
                }
                self.term(Terminator::Return);
                Val::None
            }
            ExprKind::Break | ExprKind::Continue => {
                let (cont, brk) = *self.loops.last().expect("checked: inside a loop");
                let target = if matches!(self.body.expr(e).kind, ExprKind::Break) { brk } else { cont };
                self.term(Terminator::Goto(target));
                Val::None
            }
            ExprKind::Interp(parts) => {
                let mut acc: Option<Place> = None;
                for part in parts {
                    let s = match part {
                        hir::InterpPart::Text(t) => self.str_lit(t),
                        hir::InterpPart::Expr(x) => {
                            let v = self.expr(*x);
                            self.show(v, self.ty(*x))
                        }
                    };
                    acc = Some(match acc {
                        None => s,
                        Some(a) => self.concat(a, s),
                    });
                }
                Val::Mem(acc.unwrap_or_else(|| self.str_lit("")))
            }
            ExprKind::Error => unreachable!("lowering a program with errors"),
        }
    }

    fn lit(&mut self, lit: &hir::Lit, ty: Ty) -> Val {
        let mty = if *lit == hir::Lit::Null { None } else { self.l.mty(ty) };
        Val::Op(Operand::Const(match *lit {
            hir::Lit::Int(v) => Const::Int(v as i64, mty.unwrap()),
            hir::Lit::Float(v) if mty == Some(MTy::F32) => Const::F32(v as f32),
            hir::Lit::Float(v) => Const::F64(v),
            hir::Lit::Bool(b) => Const::Int(b as i64, MTy::I8),
            hir::Lit::Char(c) => Const::Int(c as i64, MTy::I32),
            hir::Lit::Str(ref s) => return Val::Mem(self.str_lit(s)),
            hir::Lit::Unit => return Val::None,
            hir::Lit::Null => return self.null_of(ty),
        }))
    }

    fn str_lit(&mut self, s: &str) -> Place {
        let t = self.temp(MTy::Agg(STRING));
        let pb = self.l.program.ptr_bytes;
        let ptr = if s.is_empty() {
            self.int(0, MTy::Ptr)
        } else {
            Operand::Const(Const::Data(self.l.program.add_data(s.as_bytes().to_vec())))
        };
        self.assign(t.field(0, MTy::Ptr), Rvalue::Use(ptr));
        let len = self.int(s.len() as i64, MTy::Ptr);
        self.assign(t.field(pb, MTy::Ptr), Rvalue::Use(len));
        t
    }

    fn concat(&mut self, a: Place, b: Place) -> Place {
        let out = self.temp(MTy::Agg(STRING));
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::Concat),
            args: vec![Operand::Addr(out), Operand::Addr(a), Operand::Addr(b)],
        });
        out
    }

    /// The text of a value, for `print` and interpolation.
    fn show(&mut self, v: Val, ty: Ty) -> Place {
        let (rt, value) = match ty {
            Ty::Str => return self.mem(v, MTy::Agg(STRING)),
            Ty::Nullable(_) => {
                let out = self.temp(MTy::Agg(STRING));
                let some = self.some_flag(v, ty);
                let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
                let inner = self.payload(v, ty);
                let s = self.show(inner, self.l.hir.inner(ty).unwrap());
                self.push(Stmt::Copy { dst: out, src: s });
                self.term_to(Terminator::Goto(join), no);
                let s = self.str_lit("null");
                self.push(Stmt::Copy { dst: out, src: s });
                self.term_to(Terminator::Goto(join), join);
                return out;
            }
            Ty::Int(t) => {
                let from = self.l.num(ty);
                let to = Num::Int { bits: 64, signed: t.signed() };
                let o = self.op(v, from.mty());
                let o = if t.bits() == 64 {
                    o
                } else {
                    // Widening always fits; the site is never used.
                    let site = self.l.program.add_data(Vec::new());
                    self.compute(MTy::I64, Rvalue::Cast { from, to, value: o, site })
                };
                (if t.signed() { RuntimeFn::FmtI64 } else { RuntimeFn::FmtU64 }, o)
            }
            Ty::Float(hir::FloatTy::F64) => (RuntimeFn::FmtF64, self.op(v, MTy::F64)),
            Ty::Float(hir::FloatTy::F32) => (RuntimeFn::FmtF32, self.op(v, MTy::F32)),
            Ty::Bool => (RuntimeFn::FmtBool, self.op(v, MTy::I8)),
            Ty::Char => (RuntimeFn::FmtChar, self.op(v, MTy::I32)),
            Ty::Never => return self.temp(MTy::Agg(STRING)),
            _ => unreachable!("checked: only primitives are shown"),
        };
        let out = self.temp(MTy::Agg(STRING));
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(rt), args: vec![Operand::Addr(out), value] });
        out
    }

    /// The place an expression denotes, or a temporary holding its value.
    fn place(&mut self, e: ExprId) -> Option<Place> {
        let ty = self.ty(e);
        match self.body.expr(e).kind {
            ExprKind::Local(l) => {
                let local = self.locals[l.0 as usize]?;
                let def = self.body.local(l);
                if def.is_self && self.self_by_ref {
                    let mty = self.l.mty(def.ty)?;
                    return Some(Place { base: Base::Deref(local), offset: 0, ty: mty });
                }
                Some(Place::local(local, self.func.locals[local.0 as usize]))
            }
            ExprKind::Field { base, index } => {
                let Ty::Adt(adt) = self.ty(base) else { unreachable!() };
                let (off, mty) = match self.l.field(adt, index) {
                    Some(f) => f,
                    None => {
                        self.expr(base);
                        return None;
                    }
                };
                match self.l.hir.adt(adt).kind {
                    AdtKind::Value | AdtKind::Enum => {
                        let bp = self.place(base)?;
                        Some(bp.field(off, mty))
                    }
                    AdtKind::Class => {
                        let v = self.expr(base);
                        let ptr = self.op(v, MTy::Ptr);
                        let t = self.temp(MTy::Ptr);
                        self.assign(t, Rvalue::Use(ptr));
                        let Base::Local(tl) = t.base else { unreachable!() };
                        Some(Place { base: Base::Deref(tl), offset: OBJECT_HEADER + off, ty: mty })
                    }
                }
            }
            _ => {
                let mty = self.l.mty(ty)?;
                match self.expr(e) {
                    Val::Mem(p) => Some(p),
                    Val::Op(o) => {
                        let t = self.temp(mty);
                        self.assign(t, Rvalue::Use(o));
                        Some(t)
                    }
                    Val::None => Some(self.temp(mty)),
                }
            }
        }
    }

    fn call(
        &mut self,
        func: hir::FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
        ret_ty: Ty,
    ) -> Val {
        let def = self.l.hir.func(func);
        let by_ref = matches!(def.kind, FuncKind::Method { adt, mutates: true } if self.l.hir.adt(adt).kind.is_value());
        let mut operands = Vec::new();
        let mut exprs: Vec<ExprId> = Vec::new();
        if let Some(r) = receiver {
            if by_ref {
                let p = self.place(r).expect("values take space");
                operands.push(Operand::Addr(p));
            } else {
                exprs.push(r);
            }
        }
        exprs.extend(args.iter().map(|(_, e)| *e));
        let vals = self.eval_list(&exprs);
        let mut vals = vals.into_iter();
        if let Some(r) = receiver
            && !by_ref
        {
            let v = vals.next().unwrap();
            let mty = self.l.mty(self.ty(r)).unwrap();
            operands.push(self.arg(v, mty));
        }
        let mut by_param: Vec<Option<Val>> = vec![None; def.params.len()];
        for ((index, _), v) in args.iter().zip(vals) {
            by_param[*index] = Some(v);
        }
        for &d in defaults {
            let thunk = def.params[d].default.expect("checked: the parameter has a default");
            let v = self.call(thunk, None, &[], &[], def.params[d].ty);
            by_param[d] = Some(v);
        }
        for (p, v) in def.params.iter().zip(by_param) {
            if let Some(mty) = self.l.mty(p.ty) {
                operands.push(self.arg(v.unwrap_or(Val::None), mty));
            }
        }
        let dest = self.l.mty(ret_ty).map(|t| self.temp(t));
        self.push(Stmt::Call { dest, callee: Callee::Func(FuncId(func.0)), args: operands });
        match dest {
            Some(d) if d.ty.is_agg() => Val::Mem(d),
            Some(d) => Val::Op(Operand::Copy(d)),
            None => Val::None,
        }
    }

    fn arg(&mut self, v: Val, mty: MTy) -> Operand {
        if mty.is_agg() { Operand::Addr(self.mem(v, mty)) } else { self.op(v, mty) }
    }

    fn new_instance(&mut self, adt: hir::AdtId, fields: &[ExprId]) -> Val {
        let layout = self.l.layout(adt);
        match self.l.hir.adt(adt).kind {
            AdtKind::Value | AdtKind::Enum => {
                let t = self.temp(MTy::Agg(layout));
                for (i, f) in fields.iter().enumerate() {
                    let v = self.expr(*f);
                    if let Some((off, mty)) = self.l.field(adt, i) {
                        self.store(t.field(off, mty), v);
                    }
                }
                Val::Mem(t)
            }
            AdtKind::Class => {
                let l = self.l.program.layout(layout).clone();
                let size = self.int((OBJECT_HEADER + l.size) as i64, MTy::Ptr);
                let align = self.int(l.align.max(8) as i64, MTy::Ptr);
                let ptr = self.temp(MTy::Ptr);
                self.push(Stmt::Call {
                    dest: Some(ptr),
                    callee: Callee::Runtime(RuntimeFn::Alloc),
                    args: vec![size, align],
                });
                let Base::Local(pl) = ptr.base else { unreachable!() };
                let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
                let one = self.int(1, MTy::I64);
                self.assign(obj, Rvalue::Use(one));
                let null = self.int(0, MTy::Ptr);
                self.assign(obj.field(8, MTy::Ptr), Rvalue::Use(null));
                for (i, f) in fields.iter().enumerate() {
                    let v = self.expr(*f);
                    if let Some((off, mty)) = self.l.field(adt, i) {
                        self.store(obj.field(OBJECT_HEADER + off, mty), v);
                    }
                }
                Val::Op(Operand::Copy(ptr))
            }
        }
    }

    // ------------------------------------------------------------ nullable

    /// 1 when a `T?` holds a value, 0 when it is null.
    fn some_flag(&mut self, v: Val, ty: Ty) -> Operand {
        if self.l.niche(ty) {
            let p = self.op(v, MTy::Ptr);
            let zero = self.int(0, MTy::Ptr);
            let site = self.l.program.add_data(Vec::new());
            let num = self.l.ptr_num();
            return self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, p, zero, site));
        }
        let mty = self.l.mty(ty).unwrap();
        let p = self.mem(v, mty);
        Operand::Copy(p.field(0, MTy::I8))
    }

    /// The `T` inside a `T?` that holds one.
    fn payload(&mut self, v: Val, ty: Ty) -> Val {
        if self.l.niche(ty) {
            return v;
        }
        let inner = self.l.hir.inner(ty).unwrap();
        let Some(imty) = self.l.mty(inner) else { return Val::None };
        let (layout, off) = self.l.nullable_layout(ty);
        let p = self.mem(v, MTy::Agg(layout)).field(off, imty);
        if imty.is_agg() { Val::Mem(p) } else { Val::Op(Operand::Copy(p)) }
    }

    /// The place of the `T` inside the `T?` at `place`.
    fn payload_place(&mut self, place: Place, ty: Ty) -> Option<Place> {
        if self.l.niche(ty) {
            return Some(place);
        }
        let inner = self.l.hir.inner(ty).unwrap();
        let imty = self.l.mty(inner)?;
        let (_, off) = self.l.nullable_layout(ty);
        Some(place.field(off, imty))
    }

    /// A `T` as the `T?` `ty`.
    fn wrap(&mut self, v: Val, ty: Ty) -> Val {
        if self.l.niche(ty) {
            return v;
        }
        let (layout, off) = self.l.nullable_layout(ty);
        let t = self.temp(MTy::Agg(layout));
        let one = self.int(1, MTy::I8);
        self.assign(t.field(0, MTy::I8), Rvalue::Use(one));
        let inner = self.l.hir.inner(ty).unwrap();
        if let Some(imty) = self.l.mty(inner) {
            self.store(t.field(off, imty), v);
        }
        Val::Mem(t)
    }

    fn null_of(&mut self, ty: Ty) -> Val {
        if self.l.niche(ty) {
            return Val::Op(self.int(0, MTy::Ptr));
        }
        let (layout, _) = self.l.nullable_layout(ty);
        let t = self.temp(MTy::Agg(layout));
        let zero = self.int(0, MTy::I8);
        self.assign(t.field(0, MTy::I8), Rvalue::Use(zero));
        Val::Mem(t)
    }

    fn result_of(&self, r: Option<Place>) -> Val {
        match r {
            Some(r) if r.ty.is_agg() => Val::Mem(r),
            Some(r) => Val::Op(Operand::Copy(r)),
            None => Val::None,
        }
    }

    fn elvis(&mut self, ty: Ty, value: ExprId, default: ExprId) -> Val {
        let vt = self.ty(value);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let v = self.expr(value);
        let some = self.some_flag(v, vt);
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
        let inner = if ty == vt { v } else { self.payload(v, vt) };
        if let Some(r) = result {
            self.store(r, inner);
        }
        self.term_to(Terminator::Goto(join), no);
        let d = self.expr(default);
        if let Some(r) = result {
            self.store(r, d);
        }
        self.term_to(Terminator::Goto(join), join);
        self.result_of(result)
    }

    fn safe_access(&mut self, ty: Ty, base: ExprId, tmp: hir::LocalId, access: ExprId) -> Val {
        let bt = self.ty(base);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let v = self.expr(base);
        let some = self.some_flag(v, bt);
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
        let inner = self.payload(v, bt);
        if let Some(l) = self.locals[tmp.0 as usize] {
            let lty = self.func.locals[l.0 as usize];
            self.store(Place::local(l, lty), inner);
        }
        let a = self.expr(access);
        if let Some(r) = result {
            let a = if self.ty(access) == ty { a } else { self.wrap(a, ty) };
            self.store(r, a);
        }
        self.term_to(Terminator::Goto(join), no);
        if let Some(r) = result {
            let n = self.null_of(ty);
            self.store(r, n);
        }
        self.term_to(Terminator::Goto(join), join);
        self.result_of(result)
    }

    fn variant(&mut self, adt: hir::AdtId, variant: usize, fields: &[(usize, ExprId)]) -> Val {
        let mty = MTy::Agg(self.l.layout(adt));
        let t = self.temp(mty);
        let tag = self.l.tag_mty(adt);
        let k = self.int(variant as i64, tag);
        self.assign(t.field(0, tag), Rvalue::Use(k));
        for (i, f) in fields {
            let v = self.expr(*f);
            if let Some((off, fty)) = self.l.variant_field(adt, variant, *i) {
                self.store(t.field(off, fty), v);
            }
        }
        Val::Mem(t)
    }

    // --------------------------------------------------------------- match

    /// Arms are tried in order: each tests its pattern, binding as it
    /// goes, then its guard; a failed test moves on to the next arm.
    fn match_expr(&mut self, ty: Ty, scrutinee: Option<ExprId>, arms: &[hir::Arm]) -> Val {
        let subject = scrutinee.map(|s| {
            let v = self.expr(s);
            // A guard may change the variable matched; later arms test the
            // value as it was.
            let guard_writes = arms.iter().any(|a| a.guard.is_some_and(|g| self.may_write(g)));
            let v = if guard_writes { self.snapshot(v) } else { v };
            let p = match v {
                Val::Mem(p) | Val::Op(Operand::Copy(p)) => Some(p),
                Val::Op(o) => {
                    let mty = self.l.mty(self.ty(s)).unwrap();
                    let t = self.temp(mty);
                    self.assign(t, Rvalue::Use(o));
                    Some(t)
                }
                Val::None => None,
            };
            (p, self.ty(s))
        });
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let join = self.new_block();
        for arm in arms {
            let next = self.new_block();
            if let (Some(p), Some((place, sty))) = (arm.pat, subject) {
                self.match_pat(p, place, sty, next);
            }
            if let Some(g) = arm.guard {
                let c = self.expr(g);
                let c = self.op(c, MTy::I8);
                let body = self.new_block();
                self.term_to(Terminator::Branch { cond: c, then: body, els: next }, body);
            }
            let v = self.expr(arm.body);
            if let Some(r) = result {
                self.store(r, v);
            }
            self.term_to(Terminator::Goto(join), next);
        }
        // Checked: some arm always matches.
        self.term_to(Terminator::Unreachable, join);
        match result {
            Some(r) if r.ty.is_agg() => Val::Mem(r),
            Some(r) => Val::Op(Operand::Copy(r)),
            None => Val::None,
        }
    }

    /// Continue in a new block if `cond` holds; otherwise go to `fail`.
    fn guard_or(&mut self, cond: Operand, fail: BlockId) {
        let ok = self.new_block();
        self.term_to(Terminator::Branch { cond, then: ok, els: fail }, ok);
    }

    /// Test `place` (of type `ty`) against a pattern, binding its names;
    /// jump to `fail` when it does not match.
    fn match_pat(&mut self, id: hir::PatId, place: Option<Place>, ty: Ty, fail: BlockId) {
        let pat = self.body.pat(id);
        let value = |p: Option<Place>| match p {
            Some(p) if p.ty.is_agg() => Val::Mem(p),
            Some(p) => Val::Op(Operand::Copy(p)),
            None => Val::None,
        };
        match &pat.kind {
            hir::PatKind::Wild => {}
            hir::PatKind::Bind(l) => {
                if let Some(local) = self.locals[l.0 as usize] {
                    let lty = self.func.locals[local.0 as usize];
                    self.store(Place::local(local, lty), value(place));
                }
            }
            hir::PatKind::Lit(lit) => {
                let site = self.pat_site(id);
                let k = self.lit(lit, ty);
                let eq = self.binary(site, hir::BinOp::Eq, ty, value(place), k);
                let eq = self.op(eq, MTy::I8);
                self.guard_or(eq, fail);
            }
            hir::PatKind::Range { lo, hi, inclusive } => {
                let site = self.pat_site(id);
                let lo = self.lit(lo, ty);
                let ge = self.binary(site, hir::BinOp::Ge, ty, value(place), lo);
                let ge = self.op(ge, MTy::I8);
                self.guard_or(ge, fail);
                let hi = self.lit(hi, ty);
                let op = if *inclusive { hir::BinOp::Le } else { hir::BinOp::Lt };
                let le = self.binary(site, op, ty, value(place), hi);
                let le = self.op(le, MTy::I8);
                self.guard_or(le, fail);
            }
            hir::PatKind::Variant { adt, variant, fields } => {
                let (adt, variant) = (*adt, *variant);
                let place = place.expect("enums take space");
                let tag = self.l.tag_mty(adt);
                let site = self.pat_site(id);
                let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
                let k = self.int(variant as i64, tag);
                let eq =
                    self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(place.field(0, tag)), k, site));
                self.guard_or(eq, fail);
                for (i, sub) in fields {
                    let fty = self.l.hir.adt(adt).variants[variant].fields[*i].ty;
                    let fp = self.l.variant_field(adt, variant, *i).map(|(off, mty)| place.field(off, mty));
                    self.match_pat(*sub, fp, fty, fail);
                }
            }
            hir::PatKind::Fields { adt, fields } => {
                let place = place.expect("values that are matched take space");
                for (i, sub) in fields {
                    let fty = self.l.hir.adt(*adt).fields[*i].ty;
                    let fp = self.l.field(*adt, *i).map(|(off, mty)| place.field(off, mty));
                    self.match_pat(*sub, fp, fty, fail);
                }
            }
            hir::PatKind::Null => {
                let place = place.expect("nullable values take space");
                let some = self.some_flag(value(Some(place)), ty);
                let ok = self.new_block();
                self.term_to(Terminator::Branch { cond: some, then: fail, els: ok }, ok);
            }
            hir::PatKind::Some(sub) => {
                let place = place.expect("nullable values take space");
                let some = self.some_flag(value(Some(place)), ty);
                self.guard_or(some, fail);
                let inner = self.l.hir.inner(ty).unwrap();
                let p = self.payload_place(place, ty);
                self.match_pat(*sub, p, inner, fail);
            }
            hir::PatKind::Or(alts) => {
                let ok = self.new_block();
                for (i, alt) in alts.iter().enumerate() {
                    let last = i + 1 == alts.len();
                    let next = if last { fail } else { self.new_block() };
                    self.match_pat(*alt, place, ty, next);
                    self.term_to(Terminator::Goto(ok), if last { ok } else { next });
                }
            }
        }
    }

    fn pat_site(&mut self, id: hir::PatId) -> Site {
        let loc = self.l.loc(self.body.pat(id).span);
        let text = format!("{}:{}", self.l.program.files[loc.file as usize].display, loc.line);
        self.l.program.add_data(text.into_bytes())
    }

    fn builtin(&mut self, e: ExprId, b: hir::Builtin, args: &[ExprId]) -> Val {
        match b {
            hir::Builtin::Print => {
                let v = self.expr(args[0]);
                let s = self.show(v, self.ty(args[0]));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::Print),
                    args: vec![Operand::Addr(s)],
                });
                Val::None
            }
            hir::Builtin::Fail => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let site = self.site(e);
                self.term(Terminator::Fail { message: Operand::Addr(s), site });
                Val::None
            }
            hir::Builtin::Require | hir::Builtin::Assert => {
                let c = self.expr(args[0]);
                let c = self.op(c, MTy::I8);
                let (ok, bad) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: c, then: ok, els: bad }, bad);
                let site = self.site(e);
                match args.get(1) {
                    Some(m) => {
                        let v = self.expr(*m);
                        let s = self.mem(v, MTy::Agg(STRING));
                        self.term_to(Terminator::Fail { message: Operand::Addr(s), site }, ok);
                    }
                    None => {
                        let kind = if b == hir::Builtin::Assert { TrapKind::Assertion } else { TrapKind::Requirement };
                        self.term_to(Terminator::Trap { kind, site }, ok);
                    }
                }
                Val::None
            }
            hir::Builtin::Convert => {
                let v = self.expr(args[0]);
                let (from, to) = (self.l.num(self.ty(args[0])), self.l.num(self.ty(e)));
                if from == to {
                    return v;
                }
                let value = self.op(v, from.mty());
                let site = self.site(e);
                Val::Op(self.compute(to.mty(), Rvalue::Cast { from, to, value, site }))
            }
            hir::Builtin::ByteCount => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let len = Operand::Copy(s.field(self.l.program.ptr_bytes, MTy::Ptr));
                let from = self.l.ptr_num();
                let to = Num::Int { bits: 64, signed: true };
                if from == (Num::Int { bits: 64, signed: false }) && self.l.program.ptr_bytes == 8 {
                    // Lengths never reach 2^63; the bits are the same.
                    return Val::Op(self.compute(MTy::I64, Rvalue::Use(len)));
                }
                let site = self.site(e);
                Val::Op(self.compute(MTy::I64, Rvalue::Cast { from, to, value: len, site }))
            }
            hir::Builtin::CharCount => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::StrCount),
                    args: vec![Operand::Addr(s)],
                });
                Val::Op(Operand::Copy(out))
            }
        }
    }

    fn unary(&mut self, e: ExprId, op: hir::UnOp, a: ExprId) -> Val {
        let ty = self.ty(a);
        let num = self.l.num(ty);
        let v = self.expr(a);
        let o = self.op(v, num.mty());
        let site = self.site(e);
        let rv = match op {
            hir::UnOp::Not => Rvalue::Bin(BinOp::Xor, num, o, self.int(1, MTy::I8), site),
            hir::UnOp::Neg => Rvalue::Un(UnOp::Neg, num, o, site),
            hir::UnOp::BitNot => Rvalue::Un(UnOp::Not, num, o, site),
        };
        Val::Op(self.compute(num.mty(), rv))
    }

    fn binary(&mut self, site: Site, op: hir::BinOp, ty: Ty, a: Val, b: Val) -> Val {
        if let Ty::Adt(adt) = ty
            && self.l.hir.adt(adt).kind == AdtKind::Enum
        {
            // Checked: `==` and `!=` on an enum without fields compare tags.
            let mty = self.l.mty(ty).unwrap();
            let tag = self.l.tag_mty(adt);
            let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
            let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
            let (ta, tb) = (Operand::Copy(pa.field(0, tag)), Operand::Copy(pb.field(0, tag)));
            return Val::Op(self.compute(MTy::I8, Rvalue::Bin(cmp_op(op), num, ta, tb, site)));
        }
        if ty == Ty::Str {
            let s = MTy::Agg(STRING);
            let (pa, pb) = (self.mem(a, s), self.mem(b, s));
            return match op {
                hir::BinOp::Add => Val::Mem(self.concat(pa, pb)),
                hir::BinOp::Eq | hir::BinOp::Ne => {
                    let eq = self.temp(MTy::I8);
                    self.push(Stmt::Call {
                        dest: Some(eq),
                        callee: Callee::Runtime(RuntimeFn::StrEq),
                        args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                    });
                    if op == hir::BinOp::Eq {
                        return Val::Op(Operand::Copy(eq));
                    }
                    let num = Num::Int { bits: 8, signed: false };
                    let one = self.int(1, MTy::I8);
                    Val::Op(self.compute(MTy::I8, Rvalue::Bin(BinOp::Xor, num, Operand::Copy(eq), one, site)))
                }
                _ => {
                    let c = self.temp(MTy::I32);
                    self.push(Stmt::Call {
                        dest: Some(c),
                        callee: Callee::Runtime(RuntimeFn::StrCmp),
                        args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                    });
                    let num = Num::Int { bits: 32, signed: true };
                    let zero = self.int(0, MTy::I32);
                    Val::Op(self.compute(MTy::I8, Rvalue::Bin(cmp_op(op), num, Operand::Copy(c), zero, site)))
                }
            };
        }
        let num = self.l.num(ty);
        let (oa, ob) = (self.op(a, num.mty()), self.op(b, num.mty()));
        let mop = match op {
            hir::BinOp::Pow => return Val::Op(self.pow(num, oa, ob, site)),
            hir::BinOp::Rem if matches!(num, Num::Float { .. }) => {
                let rt = if num == (Num::Float { bits: 32 }) { RuntimeFn::RemF32 } else { RuntimeFn::RemF64 };
                let out = self.temp(num.mty());
                self.push(Stmt::Call { dest: Some(out), callee: Callee::Runtime(rt), args: vec![oa, ob] });
                return Val::Op(Operand::Copy(out));
            }
            hir::BinOp::Add => BinOp::Add,
            hir::BinOp::Sub => BinOp::Sub,
            hir::BinOp::Mul => BinOp::Mul,
            hir::BinOp::Div => BinOp::Div,
            hir::BinOp::Rem => BinOp::Rem,
            hir::BinOp::BitAnd => BinOp::And,
            hir::BinOp::BitOr => BinOp::Or,
            hir::BinOp::BitXor => BinOp::Xor,
            hir::BinOp::Shl => BinOp::Shl,
            hir::BinOp::Shr => BinOp::Shr,
            hir::BinOp::Identical => BinOp::Eq,
            hir::BinOp::NotIdentical => BinOp::Ne,
            cmp => cmp_op(cmp),
        };
        let result = if mop.is_comparison() { MTy::I8 } else { num.mty() };
        Val::Op(self.compute(result, Rvalue::Bin(mop, num, oa, ob, site)))
    }

    /// `base ** exp` by repeated squaring, with every product checked.
    fn pow(&mut self, num: Num, base: Operand, exp: Operand, site: Site) -> Operand {
        let ty = num.mty();
        let Num::Int { signed, .. } = num else { unreachable!("checked: integer power") };
        let r = self.temp(ty);
        let b = self.temp(ty);
        let x = self.temp(ty);
        let one = self.int(1, ty);
        let zero = self.int(0, ty);
        self.assign(r, Rvalue::Use(one));
        self.assign(b, Rvalue::Use(base));
        self.assign(x, Rvalue::Use(exp));
        if signed {
            let neg = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(x), zero, site));
            let (bad, ok) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: neg, then: bad, els: ok }, bad);
            self.term_to(Terminator::Trap { kind: TrapKind::NegativeExponent, site }, ok);
        }
        let (head, mul, step, square, done) =
            (self.new_block(), self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let bit = self.compute(ty, Rvalue::Bin(BinOp::And, num, Operand::Copy(x), one, site));
        let odd = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, bit, zero, site));
        self.term_to(Terminator::Branch { cond: odd, then: mul, els: step }, mul);
        self.assign(r, Rvalue::Bin(BinOp::Mul, num, Operand::Copy(r), Operand::Copy(b), site));
        self.term_to(Terminator::Goto(step), step);
        self.assign(x, Rvalue::Bin(BinOp::Shr, num, Operand::Copy(x), one, site));
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, Operand::Copy(x), zero, site));
        self.term_to(Terminator::Branch { cond: more, then: square, els: done }, square);
        self.assign(b, Rvalue::Bin(BinOp::Mul, num, Operand::Copy(b), Operand::Copy(b), site));
        self.term_to(Terminator::Goto(head), done);
        Operand::Copy(r)
    }

    fn logic(&mut self, op: hir::Logic, a: ExprId, b: ExprId) -> Val {
        let result = self.temp(MTy::I8);
        let va = self.expr(a);
        let ca = self.op(va, MTy::I8);
        let (rhs, short, join) = (self.new_block(), self.new_block(), self.new_block());
        let (then, els) = match op {
            hir::Logic::And => (rhs, short),
            hir::Logic::Or => (short, rhs),
        };
        self.term_to(Terminator::Branch { cond: ca, then, els }, rhs);
        let vb = self.expr(b);
        self.store(result, vb);
        self.term_to(Terminator::Goto(join), short);
        let k = self.int(matches!(op, hir::Logic::Or) as i64, MTy::I8);
        self.assign(result, Rvalue::Use(k));
        self.term_to(Terminator::Goto(join), join);
        Val::Op(Operand::Copy(result))
    }

    fn if_expr(&mut self, ty: Ty, cond: ExprId, then: ExprId, els: Option<ExprId>) -> Val {
        let c = self.expr(cond);
        let c = self.op(c, MTy::I8);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let (tb, eb, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: c, then: tb, els: eb }, tb);
        let v = self.expr(then);
        if let Some(r) = result {
            self.store(r, v);
        }
        self.term_to(Terminator::Goto(join), eb);
        if let Some(e) = els {
            let v = self.expr(e);
            if let Some(r) = result {
                self.store(r, v);
            }
        }
        self.term_to(Terminator::Goto(join), join);
        match result {
            Some(r) if r.ty.is_agg() => Val::Mem(r),
            Some(r) => Val::Op(Operand::Copy(r)),
            None => Val::None,
        }
    }

    fn for_range(&mut self, var: hir::LocalId, start: ExprId, end: ExprId, inclusive: bool, body: ExprId) {
        let ty = self.ty(start);
        let num = self.l.num(ty);
        let mty = num.mty();
        let i = match self.locals[var.0 as usize] {
            Some(l) => Place::local(l, mty),
            None => self.temp(mty),
        };
        let vals = self.eval_list(&[start, end]);
        let s = self.op(vals[0], mty);
        self.assign(i, Rvalue::Use(s));
        let e = self.op(vals[1], mty);
        let last = self.temp(mty);
        self.assign(last, Rvalue::Use(e));
        let site = self.site(start);
        let (cond, body_b, latch, step, exit) =
            (self.new_block(), self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(cond), cond);
        let cmp = if inclusive { BinOp::Le } else { BinOp::Lt };
        let go = self.compute(MTy::I8, Rvalue::Bin(cmp, num, Operand::Copy(i), Operand::Copy(last), site));
        self.term_to(Terminator::Branch { cond: go, then: body_b, els: exit }, body_b);
        self.loops.push((latch, exit));
        self.expr(body);
        self.loops.pop();
        self.term_to(Terminator::Goto(latch), latch);
        if inclusive {
            // Stop at the last value before stepping, so `..MAX` does not overflow.
            let at_end =
                self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(i), Operand::Copy(last), site));
            self.term_to(Terminator::Branch { cond: at_end, then: exit, els: step }, step);
        } else {
            self.term_to(Terminator::Goto(step), step);
        }
        let one = self.int(1, mty);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(cond), exit);
    }

    // ---------------------------------------------------------- statements

    fn stmt(&mut self, s: &hir::Stmt) {
        // The whole statement, its final store included, is at the position
        // of its first expression.
        let first = match s {
            hir::Stmt::Let { init, .. } => *init,
            hir::Stmt::Expr(e) => Some(*e),
            hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => Some(*target),
        };
        let outer = self.loc;
        if let Some(e) = first {
            self.loc = self.l.loc(self.body.expr(e).span);
        }
        self.stmt_inner(s);
        self.loc = outer;
    }

    fn stmt_inner(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let { local, init } => {
                let v = match init {
                    Some(e) => self.expr(*e),
                    None => Val::None,
                };
                if let Some(l) = self.locals[local.0 as usize] {
                    let ty = self.func.locals[l.0 as usize];
                    self.store(Place::local(l, ty), v);
                }
            }
            hir::Stmt::Expr(e) => {
                self.expr(*e);
            }
            hir::Stmt::Assign { target, value } => {
                let p = self.place(*target);
                let v = self.expr(*value);
                if let Some(p) = p {
                    self.store(p, v);
                }
            }
            hir::Stmt::CompoundAssign { target, op, value } => {
                let Some(p) = self.place(*target) else { return };
                let current = if p.ty.is_agg() { Val::Mem(p) } else { Val::Op(Operand::Copy(p)) };
                let current = if self.may_write(*value) { self.snapshot(current) } else { current };
                let v = self.expr(*value);
                let site = self.site(*value);
                let r = self.binary(site, *op, self.ty(*target), current, v);
                self.store(p, r);
            }
        }
    }
}

fn cmp_op(op: hir::BinOp) -> BinOp {
    match op {
        hir::BinOp::Eq => BinOp::Eq,
        hir::BinOp::Ne => BinOp::Ne,
        hir::BinOp::Lt => BinOp::Lt,
        hir::BinOp::Le => BinOp::Le,
        hir::BinOp::Gt => BinOp::Gt,
        hir::BinOp::Ge => BinOp::Ge,
        other => unreachable!("{other:?} is not a comparison"),
    }
}
