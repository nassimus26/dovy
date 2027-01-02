// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compile-time evaluation (chapter 13.4).
//!
//! An interpreter over checked bodies. It runs the initializer of every
//! `const`, every `comptime { ... }` block and the arguments of every
//! annotation, with the semantics of compiled code: checked integer
//! arithmetic, the same failures with the same messages, values copied and
//! class instances shared. It refuses what is not deterministic (printing,
//! input, clocks, fibers, foreign calls) and stops after a step limit, so a
//! build cannot hang.
//!
//! The result replaces the initializer: a constant's body becomes the
//! literal value it computed, so the program does no work to read it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ty::{FloatTy, IntTy};
use crate::{
    AdtKind, BinOp, Body, Builtin, Expr, ExprId, ExprKind, FuncId, FuncKind, Hir, InterpPart, Lit, LocalId, Logic,
    ParamId, PatId, PatKind, Span, Stmt, Ty, UnOp,
};

/// How many expressions one evaluation may run.
pub const STEP_LIMIT: u64 = 100_000_000;
/// How deeply calls may nest.
/// Why a computation stopped at code that has an error of its own.
pub(crate) const ERROR_READ: &str = "an expression with an error";

const DEPTH_LIMIT: usize = 1000;
/// The stack of the interpreter's thread, enough for `DEPTH_LIMIT` nested
/// calls in a debug build of the compiler. It is reserved, not used.
pub(crate) const STACK_SIZE: usize = 1 << 30;

#[derive(Debug, Clone)]
pub struct Agg {
    /// The concrete type, for dispatch and for the result.
    pub ty: Ty,
    /// For an enum, the variant.
    pub variant: Option<usize>,
    pub fields: Vec<V>,
}

/// A value at compile time.
#[derive(Debug, Clone)]
pub enum V {
    Unit,
    Bool(bool),
    Int(i128, IntTy),
    Float(f64, FloatTy),
    Char(char),
    Str(Rc<str>),
    Null,
    List(Rc<Vec<V>>),
    /// A value or an enum: copied.
    Val(Rc<Agg>),
    /// A class instance: shared.
    Obj(Rc<RefCell<Agg>>),
    Fn(Rc<Closure>),
}

#[derive(Debug)]
pub struct Closure {
    func: FuncId,
    params: Vec<LocalId>,
    body: ExprId,
    captures: Vec<(LocalId, Cell)>,
    subst: Vec<(ParamId, Ty)>,
}

type Cell = Rc<RefCell<V>>;

fn cell(v: V) -> Cell {
    Rc::new(RefCell::new(v))
}

/// Why evaluation stopped early.
#[derive(Debug, Clone)]
pub struct Failure {
    pub message: String,
    pub span: Span,
}

enum Flow {
    Ret(V),
    Break(u32),
    Continue(u32),
    Fail(Failure),
}

type R<T> = Result<T, Flow>;

struct Frame {
    func: FuncId,
    locals: Vec<Option<Cell>>,
    subst: Vec<(ParamId, Ty)>,
}

pub struct Interp<'h> {
    hir: &'h mut Hir,
    steps: u64,
    depth: usize,
    /// Constants already computed, by function.
    consts: std::collections::HashMap<FuncId, V>,
    /// Constants being computed, to stop a cycle the checker missed.
    computing: Vec<FuncId>,
    /// Constants that failed, each reported once, at its own evaluation.
    failures: HashMap<FuncId, Failure>,
    pub is_const: Box<dyn Fn(FuncId) -> bool + 'h>,
}

impl<'h> Interp<'h> {
    pub fn new(hir: &'h mut Hir, is_const: Box<dyn Fn(FuncId) -> bool + 'h>) -> Interp<'h> {
        Interp {
            hir,
            steps: 0,
            depth: 0,
            consts: Default::default(),
            computing: Vec::new(),
            failures: HashMap::new(),
            is_const,
        }
    }

    pub fn hir(&mut self) -> &mut Hir {
        self.hir
    }

    /// Run a function without arguments: a constant, a `comptime` block.
    pub fn eval_const(&mut self, f: FuncId) -> Result<V, Failure> {
        self.steps = 0;
        match self.call(f, Vec::new(), Vec::new(), self.hir.funcs[f.0 as usize].span) {
            Ok((v, _, _)) => Ok(v),
            // A failure with no message was reported at another constant.
            Err(Flow::Fail(e)) => Err(self.failures.get(&f).cloned().unwrap_or(e)),
            Err(_) => {
                Err(Failure { message: "control left the evaluation".into(), span: self.hir.funcs[f.0 as usize].span })
            }
        }
    }

    /// The result of calling `f` with `args`.
    pub fn eval_call(&mut self, f: FuncId, args: Vec<V>) -> Result<V, Failure> {
        self.steps = 0;
        let span = self.hir.funcs[f.0 as usize].span;
        match self.call(f, args, Vec::new(), span) {
            Ok((v, _, _)) => Ok(v),
            Err(Flow::Fail(e)) => Err(e),
            Err(_) => Err(Failure { message: "control left the evaluation".into(), span }),
        }
    }

    /// The value of expression `e` of function `f`, run in a fresh frame
    /// of `f`: a `comptime` block, which reads no local of its function.
    pub fn eval_in(&mut self, f: FuncId, e: ExprId) -> Result<V, Failure> {
        self.steps = 0;
        let def = &self.hir.funcs[f.0 as usize];
        let span = def.span;
        let n = def.body.as_ref().map_or(0, |b| b.locals.len());
        let mut frame = Frame { func: f, locals: vec![None; n], subst: Vec::new() };
        match self.eval(&mut frame, e) {
            Ok(v) => Ok(v),
            Err(Flow::Fail(e)) => Err(e),
            Err(_) => Err(Failure { message: "control left the `comptime` block".into(), span }),
        }
    }

    fn fail<T>(&self, span: Span, message: impl Into<String>) -> R<T> {
        Err(Flow::Fail(Failure { message: message.into(), span }))
    }

    fn subst(&mut self, ty: Ty, frame: &Frame) -> Ty {
        if frame.subst.is_empty() {
            return ty;
        }
        let s = frame.subst.clone();
        self.hir.subst(ty, &s)
    }

    /// Call `f` with its arguments by parameter (receiver first for a
    /// method). Gives the result, and the final values of the receiver and
    /// of each parameter, for `mut fun` and `inout`.
    fn call(&mut self, f: FuncId, args: Vec<V>, targs: Vec<Ty>, at: Span) -> R<(V, Vec<V>, FuncId)> {
        let (f, targs) = self.resolve(f, targs, args.first());
        // A reflective member found by the type of a value (13.5).
        let key = (f, targs);
        let (f, targs) = match self.hir.late.get(&key) {
            Some(x) => (*x, Vec::new()),
            None => key,
        };
        if (self.is_const)(f) {
            if let Some(v) = self.consts.get(&f) {
                return Ok((v.clone(), Vec::new(), f));
            }
            if self.failures.contains_key(&f) {
                return self.fail(at, String::new());
            }
            if self.computing.contains(&f) {
                let name = self.hir.funcs[f.0 as usize].name.clone();
                return self.fail(at, format!("`{name}` needs its own value to be computed"));
            }
            self.computing.push(f);
        }
        if self.depth >= DEPTH_LIMIT {
            return self.fail(at, format!("calls nest more than {DEPTH_LIMIT} deep at compile time"));
        }
        let def = &self.hir.funcs[f.0 as usize];
        // `List()`: a list is held as one at compile time, like `[]`.
        if matches!(def.kind, FuncKind::Ctor { adt } if Some(adt) == self.hir.list) {
            return Ok((V::List(Rc::new(Vec::new())), Vec::new(), f));
        }
        // The C math library's functions the prelude declares (14.4).
        let name = def.name.clone();
        // No value made at compile time is let break its constraints.
        if name == "__noteBroken" && def.span.file == self.hir.prelude_file {
            return Ok((V::Bool(false), Vec::new(), f));
        }
        // The patterns a program keeps are not kept at compile time.
        if name == "__regexOf"
            && let Some(regex) = self
                .hir
                .adts
                .iter()
                .find(|a| a.name == "Regex" && self.hir.funcs[a.ctor.0 as usize].span.file == self.hir.prelude_file)
        {
            let ctor = regex.ctor;
            return self.call(ctor, args, Vec::new(), at);
        }
        if def.body.as_ref().is_none_or(|b| b.root.is_none())
            && let Some(symbol) = self.hir.builtin_on(crate::Annotated::Func(f), "Foreign").map(|u| {
                self.hir
                    .annotation_str(u, 0)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| name.rsplit('.').next().unwrap_or(&name).to_string())
            })
        {
            let xs: Option<Vec<(f64, FloatTy)>> =
                args.iter().map(|a| if let V::Float(x, t) = a { Some((*x, *t)) } else { None }).collect();
            if let Some(xs) = xs
                && let Some((_, t)) = xs.first().copied()
            {
                let vals: Vec<f64> = xs.iter().map(|(x, _)| *x).collect();
                if let Some(r) = crate::libm::call(&symbol, &vals) {
                    return Ok((V::Float(r, t), Vec::new(), f));
                }
            }
            return self.fail(at, format!("`{name}` calls C, which cannot run at compile time"));
        }
        let def = &self.hir.funcs[f.0 as usize];
        let Some(body) = def.body.as_ref() else {
            let name = def.name.clone();
            return self.fail(at, format!("`{name}` has no body to run at compile time"));
        };
        let subst: Vec<(ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        if let Some(root) = body.root
            && is_intrinsic(body, root)
        {
            let name = def.name.clone();
            let kind = def.kind;
            if matches!(kind, FuncKind::Static { adt } if Some(adt) == self.hir.array) && name.ends_with("filled") {
                // `Array.filled(x)`: the length is the instance's `N`.
                let n = match targs.get(1) {
                    Some(Ty::Size(n)) => *n as usize,
                    _ => return self.fail(at, "the length of the array is not known here"),
                };
                let x = args.into_iter().next().unwrap_or(V::Unit);
                return Ok((V::List(Rc::new(vec![x; n])), Vec::new(), f));
            }
            // What the prelude's collections ask about their types.
            let about = match (kind, name.as_str(), targs.as_slice()) {
                (FuncKind::Free, "__sameType", [a, b]) => Some(V::Bool(a == b)),
                // Values made here are copied, and none is closed.
                (FuncKind::Free, "__countsNothing", _) => Some(V::Bool(true)),
                (FuncKind::Free, "__mayClose" | "__counted", _) => Some(V::Bool(false)),
                (FuncKind::Free, "__as", _) => args.first().cloned(),
                _ => None,
            };
            if let Some(v) = about {
                return Ok((v, args, f));
            }
            // What the prelude's collections ask about their types.
            let about = match (kind, name.as_str(), targs.as_slice()) {
                (FuncKind::Free, "__sameType", [a, b]) => Some(V::Bool(a == b)),
                // Values made here are copied, and none is closed.
                (FuncKind::Free, "__countsNothing", _) => Some(V::Bool(true)),
                (FuncKind::Free, "__mayClose" | "__counted", _) => Some(V::Bool(false)),
                (FuncKind::Free, "__as", _) => args.first().cloned(),
                (_, "Int.wrappingMul", _) => match args.as_slice() {
                    [V::Int(a, ty), V::Int(b, _)] => Some(V::Int((*a as i64).wrapping_mul(*b as i64).into(), *ty)),
                    _ => None,
                },
                _ => None,
            };
            if let Some(v) = about {
                return Ok((v, args, f));
            }
            return self.intrinsic(f, &name, kind, args, at).map(|(v, s)| (v, s, f));
        }
        let mut frame = Frame { func: f, locals: vec![None; body.locals.len()], subst };
        let params = body.params.clone();
        for (p, v) in params.iter().zip(args) {
            frame.locals[p.0 as usize] = Some(cell(v));
        }
        let root = body.root;
        self.depth += 1;
        let result = match root {
            Some(r) => match self.eval(&mut frame, r) {
                Ok(v) | Err(Flow::Ret(v)) => Ok(v),
                Err(e) => Err(e),
            },
            None => Ok(V::Unit),
        };
        self.depth -= 1;
        let mut result = result;
        if (self.is_const)(f) {
            self.computing.retain(|c| *c != f);
            match &result {
                Ok(v) => {
                    self.consts.insert(f, v.clone());
                }
                Err(Flow::Fail(e)) if !e.message.is_empty() => {
                    self.failures.insert(f, e.clone());
                    result = self.fail(e.span, String::new());
                }
                _ => {}
            }
        }
        let after = params
            .iter()
            .map(|p| frame.locals[p.0 as usize].as_ref().map_or(V::Unit, |c| c.borrow().clone()))
            .collect();
        result.map(|v| (v, after, f))
    }

    /// A trait member, called on a type that implements it: the member of
    /// that type.
    fn resolve(&mut self, f: FuncId, targs: Vec<Ty>, receiver: Option<&V>) -> (FuncId, Vec<Ty>) {
        let FuncKind::Trait { trait_, index } = self.hir.funcs[f.0 as usize].kind else { return (f, targs) };
        let g = self.hir.trait_def(trait_).generics.len();
        let self_ty = match targs.get(g).copied() {
            Some(t) if !matches!(t, Ty::Param(_) | Ty::Dyn(_)) => Some(t),
            _ => receiver.and_then(type_of),
        };
        let Some(self_ty) = self_ty else { return (f, targs) };
        let Some((adt, args)) = self.hir.adt_of(self_ty).map(|(a, x)| (a, x.to_vec())) else { return (f, targs) };
        // `show()`: generated or written, without naming the trait.
        if Some(trait_) == self.hir.show_trait
            && let Some(m) = self.hir.show_methods.get(&adt)
        {
            return (*m, args);
        }
        if Some(trait_) == self.hir.ord_trait
            && let Some(m) = self.hir.ord_methods.get(&adt)
        {
            return (*m, args);
        }
        let Some(imp) = self.hir.adts[adt.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == trait_) else {
            return (f, targs);
        };
        let target = imp.funcs[index];
        if target == f {
            return (f, targs);
        }
        let mut t = args;
        t.extend_from_slice(targs.get(g + 1..).unwrap_or(&[]));
        (target, t)
    }

    // ------------------------------------------------------------ intrinsics

    fn intrinsic(&mut self, f: FuncId, name: &str, kind: FuncKind, mut args: Vec<V>, at: Span) -> R<(V, Vec<V>)> {
        let short = name.rsplit('.').next().unwrap_or(name);
        if let FuncKind::Trait { trait_, .. } = kind
            && Some(trait_) == self.hir.hash_trait
        {
            return Ok((V::Int(hash(self.hir, &args[0]) as i128, IntTy::I64), args));
        }
        // The generated `__eq` and `hash()` of a class (chapter 4.8).
        if let FuncKind::Method { adt, .. } = kind
            && let Some((eq, h)) = self.hir.eq_methods.get(&adt).copied()
        {
            if f == eq {
                return Ok((V::Bool(equal(self.hir, &args[0], &args[1])), args));
            }
            if f == h {
                return Ok((V::Int(hash(self.hir, &args[0]) as i128, IntTy::I64), args));
            }
        }
        // `compare` on a primitive.
        if let FuncKind::Trait { trait_, .. } = kind
            && Some(trait_) == self.hir.ord_trait
        {
            let order = match (&args[0], &args[1]) {
                (V::Int(x, _), V::Int(y, _)) => x.cmp(y),
                (V::Float(x, _), V::Float(y, _)) => x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal),
                (V::Str(x), V::Str(y)) => x.cmp(y),
                (V::Char(x), V::Char(y)) => x.cmp(y),
                _ => return self.fail(at, "`compare` on something without an order"),
            };
            return Ok((V::Int(order as i8 as i128, IntTy::I64), args));
        }
        if let FuncKind::Trait { trait_, .. } = kind
            && Some(trait_) == self.hir.show_trait
        {
            let ty = type_of(&args[0]).unwrap_or(Ty::Error);
            let text = self.show_value(args[0].clone(), ty, at)?;
            return Ok((V::Str(text.into()), args));
        }
        // An array is held as a list at compile time; its length is fixed
        // by its type, so only `get` and `set` reach here.
        let is_list =
            matches!(kind, FuncKind::Method { adt, .. } if Some(adt) == self.hir.list || Some(adt) == self.hir.array);
        if is_list {
            let index = |v: &V| if let V::Int(i, _) = v { *i } else { -1 };
            let arg1 = args.get(1).cloned();
            let arg2 = args.get(2).cloned();
            let arg3 = args.get(3).cloned();
            let args_n = args.get(4).map_or(0, index).max(0) as usize;
            let V::List(list) = &mut args[0] else { return self.fail(at, "a list method on something else") };
            let result = match short {
                "count" => V::Int(list.len() as i128, IntTy::I64),
                "get" => match arg1.as_ref().map(index).and_then(|i| usize::try_from(i).ok()).and_then(|i| list.get(i))
                {
                    Some(v) => v.clone(),
                    None => return self.fail(at, "index out of range"),
                },
                "set" => {
                    let i = arg1.as_ref().map_or(-1, index);
                    let l = Rc::make_mut(list);
                    match usize::try_from(i).ok().filter(|i| *i < l.len()) {
                        Some(i) => l[i] = arg2.unwrap_or(V::Unit),
                        None => return self.fail(at, "index out of range"),
                    }
                    V::Unit
                }
                "__masked" | "__setMasked" => {
                    if list.is_empty() {
                        return self.fail(at, "index out of range");
                    }
                    let i = (arg1.as_ref().map_or(0, index) as i64 & (list.len() as i64 - 1)) as usize;
                    if short == "__masked" {
                        list[i].clone()
                    } else {
                        Rc::make_mut(list)[i] = arg2.unwrap_or(V::Unit);
                        V::Unit
                    }
                }
                "__rehashFrom" => {
                    let old = match &arg1 {
                        Some(V::List(old)) => old.clone(),
                        _ => return self.fail(at, "a list of slots"),
                    };
                    let table = Rc::make_mut(list);
                    let size = table.len();
                    for s in old.iter() {
                        let V::Int(v, _) = s else { continue };
                        if *v >= 0 || size == 0 {
                            continue;
                        }
                        let bits = ((*v as i64) >> 33) as usize & 0x3fff_ffff;
                        let mut i = (bits * size) >> 30;
                        for _ in 0..size {
                            if matches!(table[i], V::Int(0, _)) {
                                table[i] = s.clone();
                                break;
                            }
                            i = (i + 1) & (size - 1);
                        }
                    }
                    V::Unit
                }
                "appendUnset" => {
                    let n = arg1.as_ref().map_or(0, index).max(0) as usize;
                    let l = Rc::make_mut(list);
                    l.resize(l.len() + n, V::Unit);
                    V::Unit
                }
                "copyRunRaw" => {
                    let (at_, from) = (arg1.as_ref().map_or(0, index).max(0) as usize, arg2);
                    let start = arg3.as_ref().map_or(0, index).max(0) as usize;
                    let n = args_n;
                    let Some(V::List(from)) = from else { return self.fail(at, "a list to copy from") };
                    let l = Rc::make_mut(list);
                    for k in 0..n {
                        match (l.get_mut(at_ + k), from.get(start + k)) {
                            (Some(to), Some(v)) => *to = v.clone(),
                            _ => return self.fail(at, "index out of range"),
                        }
                    }
                    V::Unit
                }
                "turnRaw" => {
                    let from = arg1.as_ref().map_or(0, index).max(0) as usize;
                    if let Some(part) = Rc::make_mut(list).get_mut(from..).filter(|p| !p.is_empty()) {
                        if matches!(arg2, Some(V::Bool(true))) { part.rotate_right(1) } else { part.rotate_left(1) }
                    }
                    V::Unit
                }
                "__crc32c" => {
                    let mut c = !(arg1.as_ref().map_or(0, index) as u32);
                    for b in list.iter() {
                        c ^= match b {
                            V::Int(x, _) => (*x & 0xFF) as u32,
                            _ => 0,
                        };
                        for _ in 0..8 {
                            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
                        }
                    }
                    V::Int((!c) as i128, IntTy::I64)
                }
                "__readBytes" => {
                    let at_ = arg1.as_ref().map_or(0, index);
                    let size = arg2.as_ref().map_or(0, index);
                    let n = size.unsigned_abs() as i128;
                    let mut v: i128 = 0;
                    for k in 0..n {
                        let i = if size > 0 { n - 1 - k } else { k };
                        let b = usize::try_from(at_ + i).ok().and_then(|i| list.get(i)).map_or(0, |b| match b {
                            V::Int(x, _) => *x & 0xFF,
                            _ => 0,
                        });
                        v = (v << 8) | b;
                    }
                    V::Int(v as u64 as i64 as i128, IntTy::I64)
                }
                "__addBytes" => {
                    let v = arg1.as_ref().map_or(0, index);
                    let size = arg2.as_ref().map_or(0, index);
                    let V::List(list) = &mut args[0] else { return self.fail(at, "a list method on something else") };
                    let l = Rc::make_mut(list);
                    let n = size.unsigned_abs() as i128;
                    for k in 0..n {
                        let i = if size > 0 { k } else { n - 1 - k };
                        l.push(V::Int((v >> (8 * i)) & 0xFF, IntTy::U8));
                    }
                    V::Unit
                }
                "__appendWords" => {
                    let at_ = args.get(2).map_or(0, index);
                    let count = args.get(3).map_or(0, index);
                    let src = match &arg1 {
                        Some(V::List(o)) => o.clone(),
                        _ => Rc::new(Vec::new()),
                    };
                    let V::List(list) = &mut args[0] else { return self.fail(at, "a list method on something else") };
                    let l = Rc::make_mut(list);
                    for k in 0..count {
                        let mut v: i128 = 0;
                        for i in (0..8).rev() {
                            let b =
                                usize::try_from(at_ + 8 * k + i).ok().and_then(|i| src.get(i)).map_or(0, |b| match b {
                                    V::Int(x, _) => *x & 0xFF,
                                    _ => 0,
                                });
                            v = (v << 8) | b;
                        }
                        l.push(V::Int(v as u64 as i64 as i128, IntTy::I64));
                    }
                    V::Unit
                }
                "__appendBytes" => {
                    let from = args.get(2).map_or(0, index);
                    let until = args.get(3).map_or(0, index);
                    let src = match &arg1 {
                        Some(V::List(o)) => o.clone(),
                        _ => Rc::new(Vec::new()),
                    };
                    let V::List(list) = &mut args[0] else { return self.fail(at, "a list method on something else") };
                    let l = Rc::make_mut(list);
                    for k in from..until {
                        if let Some(v) = usize::try_from(k).ok().and_then(|k| src.get(k)) {
                            l.push(v.clone());
                        }
                    }
                    V::Unit
                }
                "__compareBytes" => {
                    let byte = |v: &V| match v {
                        V::Int(n, _) => *n,
                        _ => 0,
                    };
                    let other: Vec<i128> = match &arg1 {
                        Some(V::List(o)) => o.iter().map(byte).collect(),
                        _ => Vec::new(),
                    };
                    let mine: Vec<i128> = list.iter().map(byte).collect();
                    V::Int(
                        match mine.cmp(&other) {
                            std::cmp::Ordering::Less => -1,
                            std::cmp::Ordering::Equal => 0,
                            std::cmp::Ordering::Greater => 1,
                        },
                        IntTy::I64,
                    )
                }
                "__joinStrings" => {
                    let texts: Vec<&str> =
                        list.iter().filter_map(|v| if let V::Str(s) = v { Some(&**s) } else { None }).collect();
                    let between = match &arg1 {
                        Some(V::Str(s)) => s.to_string(),
                        _ => String::new(),
                    };
                    V::Str(texts.join(&between).into())
                }
                "__splitInto" => {
                    if let (Some(V::Str(text)), Some(V::Str(separator))) = (&arg1, &arg2)
                        && !separator.is_empty()
                    {
                        let pieces = text.split(&**separator).map(|piece| V::Str(piece.into()));
                        Rc::make_mut(list).extend(pieces);
                    }
                    V::Int(list.len() as i128, IntTy::I64)
                }
                "__sortStrings" => {
                    Rc::make_mut(list).sort_by(|a, b| match (a, b) {
                        (V::Str(x), V::Str(y)) => x.as_bytes().cmp(y.as_bytes()),
                        _ => std::cmp::Ordering::Equal,
                    });
                    V::Unit
                }
                "__setSecond" => {
                    let i = arg1.as_ref().map_or(-1, index);
                    let l = Rc::make_mut(list);
                    match usize::try_from(i).ok().and_then(|i| l.get_mut(i)) {
                        Some(V::Val(pair)) if pair.fields.len() == 2 => {
                            Rc::make_mut(pair).fields[1] = arg2.unwrap_or(V::Unit);
                        }
                        _ => return self.fail(at, "index out of range"),
                    }
                    V::Unit
                }
                "__exchange" => {
                    let l = Rc::make_mut(list);
                    let one =
                        |v: &Option<V>| usize::try_from(v.as_ref().map_or(-1, index)).ok().filter(|i| *i < l.len());
                    let (Some(i), Some(j)) = (one(&arg1), one(&arg2)) else {
                        return self.fail(at, "index out of range");
                    };
                    l.swap(i, j);
                    V::Unit
                }
                "__takeSecond" => {
                    let i = arg1.as_ref().map_or(-1, index);
                    let l = Rc::make_mut(list);
                    match usize::try_from(i).ok().and_then(|i| l.get_mut(i)) {
                        Some(V::Val(pair)) if pair.fields.len() == 2 => {
                            std::mem::replace(&mut Rc::make_mut(pair).fields[1], V::Unit)
                        }
                        _ => return self.fail(at, "index out of range"),
                    }
                }
                "add" => {
                    Rc::make_mut(list).push(arg1.unwrap_or(V::Unit));
                    V::Unit
                }
                "reserveExtra" => V::Unit,
                "appendCopies" => {
                    let n = arg2.as_ref().map_or(0, index).max(0) as usize;
                    let v = arg1.unwrap_or(V::Unit);
                    Rc::make_mut(list).extend(std::iter::repeat_n(v, n));
                    V::Unit
                }
                "removeLast" => Rc::make_mut(list).pop().unwrap_or(V::Null),
                "__appendString" => {
                    let Some(V::Str(s)) = arg1 else { return self.fail(at, "appending something else than text") };
                    Rc::make_mut(list).extend(s.bytes().map(|b| V::Int(i128::from(b), IntTy::U8)));
                    V::Unit
                }
                "__appendQuoted" => {
                    let Some(V::Str(s)) = arg1 else { return self.fail(at, "appending something else than text") };
                    let plain = s.bytes().take_while(|b| *b >= b' ' && *b != b'"' && *b != b'\\').count();
                    let l = Rc::make_mut(list);
                    let before = l.len();
                    let byte = |b: u8| V::Int(i128::from(b), IntTy::U8);
                    l.push(byte(b'"'));
                    l.extend(s.bytes().take(plain).map(byte));
                    if plain == s.len() {
                        l.push(byte(b'"'));
                    }
                    V::Int((l.len() - before) as i128, IntTy::I64)
                }
                "__appendInt" => {
                    let digits = match &arg1 {
                        Some(V::Int(v, _)) => v.to_string(),
                        _ => String::new(),
                    };
                    Rc::make_mut(list).extend(digits.bytes().map(|b| V::Int(i128::from(b), IntTy::U8)));
                    V::Int(digits.len() as i128, IntTy::I64)
                }
                "__takeText" => {
                    let bytes: Vec<u8> = Rc::make_mut(list).drain(..).map(|v| index(&v) as u8).collect();
                    V::Str(String::from_utf8_lossy(&bytes).as_ref().into())
                }
                "__appendDigits" => {
                    let Some(V::Int(v, _)) = arg1 else {
                        return self.fail(at, "appending something else than a number");
                    };
                    Rc::make_mut(list).extend(v.to_string().bytes().map(|b| V::Int(i128::from(b), IntTy::U8)));
                    V::Unit
                }
                "__appendStringPart" => {
                    let Some(V::Str(s)) = arg1 else { return self.fail(at, "appending something else than text") };
                    let from = arg2.as_ref().map_or(0, index).max(0) as usize;
                    let until = arg3.as_ref().map_or(0, index).max(0) as usize;
                    let part = s.as_bytes().get(from..until).unwrap_or(&[]);
                    Rc::make_mut(list).extend(part.iter().map(|&b| V::Int(i128::from(b), IntTy::U8)));
                    V::Unit
                }
                "clear" => {
                    Rc::make_mut(list).clear();
                    V::Unit
                }
                _ => return self.fail(at, format!("`List.{short}` cannot run at compile time yet")),
            };
            return Ok((result, args));
        }
        if let Some(v) = self.text_intrinsic(name, &args, at)? {
            return Ok((v, args));
        }
        // What the build is for (chapter 13.4).
        if let FuncKind::Static { adt } = kind
            && self.hir.funcs[f.0 as usize].span.file == self.hir.prelude_file
        {
            let v = match (self.hir.adts[adt.0 as usize].name.as_str(), short) {
                ("Feature", "enabled") => match args.first() {
                    Some(V::Str(n)) => match crate::facts::declared_feature_in(at.file, n) {
                        Ok(on) => Some(V::Bool(on)),
                        Err(why) => return self.fail(at, why),
                    },
                    _ => None,
                },
                ("Target", "os") => Some(V::Str(crate::facts::os().into())),
                ("Target", "arch") => Some(V::Str(crate::facts::arch().into())),
                ("Target", "runtime") => Some(V::Str(crate::facts::runtime().into())),
                ("Target", "cpuHas") => match args.first() {
                    Some(V::Str(n)) => Some(V::Bool(crate::facts::cpu_has(n))),
                    _ => None,
                },
                _ => None,
            };
            if let Some(v) = v {
                return Ok((v, args));
            }
        }
        let _ = f;
        let why = match short {
            "sleep" | "__sleepFor" | "nowNanos" | "__wallNanos" | "__cpuNanos" | "armTimeout" | "disarmTimeout"
            | "fireTimeout" | "isTimeout" | "checkCancelled" => "it depends on the clock or on fibers",
            "readLine" => "it reads input",
            "__fs" | "__fsNow" | "__fsStatus" => "it uses files",
            "runCaught" | "raise" | "message" | "trace" => "failures cannot be caught at compile time yet",
            "lockBoth" | "unlockBoth" => "it takes locks",
            _ => "it is built into the runtime",
        };
        self.fail(at, format!("`{name}` cannot run at compile time: {why}"))
    }

    /// The byte operations on strings the prelude's text functions are
    /// written over (`lower/string.rs` compiles them).
    fn text_intrinsic(&self, name: &str, args: &[V], at: Span) -> R<Option<V>> {
        let int = |v: Option<&V>| if let Some(V::Int(i, _)) = v { *i } else { -1 };
        let text = |v: Option<&V>| if let Some(V::Str(s)) = v { Some(s.clone()) } else { None };
        Ok(Some(match name {
            "String.__byte" => {
                let s = text(args.first()).unwrap_or_default();
                match usize::try_from(int(args.get(1))).ok().and_then(|i| s.as_bytes().get(i)) {
                    Some(b) => V::Int(i128::from(*b), IntTy::I64),
                    None => return self.fail(at, "index out of range"),
                }
            }
            "String.__slice" => {
                let s = text(args.first()).unwrap_or_default();
                let (a, b) = (int(args.get(1)), int(args.get(2)));
                if a < 0 || a > b || b as usize > s.len() {
                    return self.fail(at, "index out of range");
                }
                V::Str(String::from_utf8_lossy(&s.as_bytes()[a as usize..b as usize]).as_ref().into())
            }
            "String.__find" => {
                let (s, needle) = (text(args.first()).unwrap_or_default(), text(args.get(1)).unwrap_or_default());
                let from = int(args.get(2)).max(0) as usize;
                let found = if from > s.len() {
                    None
                } else if needle.is_empty() {
                    Some(from)
                } else {
                    s.as_bytes()[from..].windows(needle.len()).position(|w| w == needle.as_bytes()).map(|k| k + from)
                };
                V::Int(found.map_or(-1, |k| k as i128), IntTy::I64)
            }
            "String.__count" => {
                let (s, needle) = (text(args.first()).unwrap_or_default(), text(args.get(1)).unwrap_or_default());
                let n = if needle.is_empty() { 0 } else { s.matches(&*needle).count() };
                V::Int(n as i128, IntTy::I64)
            }
            "String.__hasAt" => {
                let (s, part) = (text(args.first()).unwrap_or_default(), text(args.get(1)).unwrap_or_default());
                let from = usize::try_from(int(args.get(2))).ok().and_then(|at| s.as_bytes().get(at..));
                V::Int(from.is_some_and(|s| s.starts_with(part.as_bytes())).into(), IntTy::I64)
            }
            "String.__asciiState" => {
                let s = text(args.first()).unwrap_or_default();
                let upper = int(args.get(1)) == 0;
                let changes = |b: u8| if upper { b.is_ascii_lowercase() } else { b.is_ascii_uppercase() };
                let state = if !s.is_ascii() {
                    0
                } else if s.bytes().any(changes) {
                    1
                } else {
                    2
                };
                V::Int(state, IntTy::I64)
            }
            "String.__asciiCased" => {
                let s = text(args.first()).unwrap_or_default();
                let cased = if int(args.get(1)) == 0 { s.to_ascii_uppercase() } else { s.to_ascii_lowercase() };
                V::Str(cased.as_str().into())
            }
            "__string" => {
                let Some(V::List(l)) = args.first() else {
                    return self.fail(at, "text from something else than bytes");
                };
                let bytes: Vec<u8> = l.iter().map(|v| int(Some(v)) as u8).collect();
                V::Str(String::from_utf8_lossy(&bytes).as_ref().into())
            }
            "__parseFloat" => {
                let s = text(args.first()).unwrap_or_default();
                V::Float(s.parse::<f64>().unwrap_or(f64::NAN), crate::FloatTy::F64)
            }
            _ => return Ok(None),
        }))
    }

    // ------------------------------------------------------------ bodies

    fn body(&self, frame: &Frame) -> &Body {
        self.hir.funcs[frame.func.0 as usize].body.as_ref().expect("a running function has a body")
    }

    fn expr_of(&self, frame: &Frame, e: ExprId) -> Expr {
        self.body(frame).expr(e).clone()
    }

    fn local(&self, frame: &Frame, l: LocalId, at: Span) -> R<V> {
        match &frame.locals[l.0 as usize] {
            Some(c) => Ok(c.borrow().clone()),
            None => self.fail(at, "a variable was read before it was set"),
        }
    }

    fn eval(&mut self, frame: &mut Frame, e: ExprId) -> R<V> {
        self.steps += 1;
        let expr = self.expr_of(frame, e);
        if self.steps > STEP_LIMIT {
            return self.fail(expr.span, format!("the evaluation took more than {STEP_LIMIT} steps"));
        }
        let span = expr.span;
        match expr.kind {
            ExprKind::Lit(l) => {
                let ty = self.subst(expr.ty, frame);
                Ok(self.lit(&l, ty))
            }
            ExprKind::Local(l) => self.local(frame, l, span),
            ExprKind::SizeParam(p) => match self.subst(Ty::Param(p), frame) {
                Ty::Size(n) => Ok(V::Int(i128::from(n), IntTy::I64)),
                _ => self.fail(span, "the size is not known here"),
            },
            ExprKind::Lambda { params, body, captures, .. } => {
                let captures = captures
                    .iter()
                    .map(|c| (*c, frame.locals[c.0 as usize].clone().unwrap_or_else(|| cell(V::Unit))))
                    .collect();
                Ok(V::Fn(Rc::new(Closure { func: frame.func, params, body, captures, subst: frame.subst.clone() })))
            }
            ExprKind::Async(_) | ExprKind::Await(_) => self.fail(span, "fibers cannot run at compile time"),
            ExprKind::CCallback(_) | ExprKind::CallC { .. } => self.fail(span, "C code cannot run at compile time"),
            ExprKind::CallValue { callee, args } => {
                let f = self.eval(frame, callee)?;
                let mut vals = Vec::new();
                for a in args {
                    vals.push(self.eval(frame, a)?);
                }
                self.call_value(&f, vals, span)
            }
            ExprKind::Field { base, index } => {
                let b = self.eval(frame, base)?;
                Ok(match b {
                    V::Val(a) => a.fields[index].clone(),
                    V::Obj(o) => o.borrow().fields[index].clone(),
                    _ => return self.fail(span, "a field of something without fields"),
                })
            }
            ExprKind::Call { func, receiver, args, defaults, targs } => {
                self.call_expr(frame, func, receiver, &args, &defaults, targs, span)
            }
            ExprKind::New { adt, fields } => {
                let mut vals = Vec::new();
                for f in fields {
                    vals.push(self.eval(frame, f)?);
                }
                let ty = self.subst(expr.ty, frame);
                let agg = Agg { ty, variant: None, fields: vals };
                Ok(if self.hir.adts[adt.0 as usize].kind == AdtKind::Class {
                    V::Obj(Rc::new(RefCell::new(agg)))
                } else {
                    V::Val(Rc::new(agg))
                })
            }
            ExprKind::Variant { adt, variant, fields } => {
                let n = self.hir.adts[adt.0 as usize].variants[variant].fields.len();
                let mut vals = vec![V::Unit; n];
                for (i, f) in fields {
                    vals[i] = self.eval(frame, f)?;
                }
                let ty = self.subst(expr.ty, frame);
                Ok(V::Val(Rc::new(Agg { ty, variant: Some(variant), fields: vals })))
            }
            ExprKind::Match { scrutinee, arms } => {
                let v = match scrutinee {
                    Some(s) => Some(self.eval(frame, s)?),
                    None => None,
                };
                for arm in arms {
                    if let (Some(p), Some(v)) = (arm.pat, &v)
                        && !self.matches(frame, p, v)
                    {
                        continue;
                    }
                    if let Some(g) = arm.guard
                        && !truth(&self.eval(frame, g)?)
                    {
                        continue;
                    }
                    return self.eval(frame, arm.body);
                }
                self.fail(span, "no arm of this `match` matched")
            }
            ExprKind::Builtin(b, args) => self.builtin(frame, b, &args, expr.ty, span),
            ExprKind::Lift(x) | ExprKind::ToDyn(x) | ExprKind::NonNull(x) | ExprKind::Upcast(x) => self.eval(frame, x),
            ExprKind::Downcast(x) => {
                let v = self.eval(frame, x)?;
                Ok(self.unheld(v, expr.ty))
            }
            ExprKind::TypeTest { value, target, negated } => {
                let v = self.eval(frame, value)?;
                let target = self.subst(target, frame);
                Ok(V::Bool(self.is_a(&v, target) != negated))
            }
            ExprKind::Cast { value, target, optional } => {
                let v = self.eval(frame, value)?;
                let target = self.subst(target, frame);
                match (self.is_a(&v, target), optional) {
                    (true, _) => Ok(self.unheld(v, target)),
                    (false, true) => Ok(V::Null),
                    (false, false) => {
                        let shown = self.hir.show(target);
                        self.fail(span, format!("the value is not a `{shown}`"))
                    }
                }
            }
            ExprKind::Matches { value, pat } => {
                let v = self.eval(frame, value)?;
                Ok(V::Bool(self.matches(frame, pat, &v)))
            }
            ExprKind::IsNull { value, negated } => {
                let v = self.eval(frame, value)?;
                Ok(V::Bool(matches!(v, V::Null) != negated))
            }
            ExprKind::Try(x) => {
                let v = self.eval(frame, x)?;
                match &v {
                    V::Null => Err(Flow::Ret(V::Null)),
                    V::Val(a) if self.is_result(a) => {
                        if a.variant == Some(0) {
                            Ok(a.fields[0].clone())
                        } else {
                            Err(Flow::Ret(v.clone()))
                        }
                    }
                    _ => Ok(v),
                }
            }
            ExprKind::Elvis { value, default } => {
                let v = self.eval(frame, value)?;
                match &v {
                    V::Null => self.eval(frame, default),
                    V::Val(a) if self.is_result(a) => {
                        if a.variant == Some(0) {
                            Ok(a.fields[0].clone())
                        } else {
                            self.eval(frame, default)
                        }
                    }
                    _ => Ok(v),
                }
            }
            ExprKind::SafeAccess { base, tmp, access } => {
                let b = self.eval(frame, base)?;
                if matches!(b, V::Null) {
                    return Ok(V::Null);
                }
                frame.locals[tmp.0 as usize] = Some(cell(b));
                self.eval(frame, access)
            }
            ExprKind::Unary(op, x) => {
                let v = self.eval(frame, x)?;
                self.unary(op, v, span)
            }
            ExprKind::Binary(op, a, b) => {
                let ty = self.expr_of(frame, a).ty;
                let ty = self.subst(ty, frame);
                let (a, b) = (self.eval(frame, a)?, self.eval(frame, b)?);
                self.binary(op, a, b, ty, span)
            }
            ExprKind::Logic(op, a, b) => {
                let a = truth(&self.eval(frame, a)?);
                match (op, a) {
                    (Logic::And, false) => Ok(V::Bool(false)),
                    (Logic::Or, true) => Ok(V::Bool(true)),
                    _ => self.eval(frame, b),
                }
            }
            ExprKind::Block { stmts, tail } => {
                let mut closes = Vec::new();
                let result = (|| {
                    for s in &stmts {
                        self.stmt(frame, s, &mut closes)?;
                    }
                    match tail {
                        Some(t) => self.eval(frame, t),
                        None => Ok(V::Unit),
                    }
                })();
                for c in closes.into_iter().rev() {
                    self.eval(frame, c)?;
                }
                result
            }
            ExprKind::If { cond, then, els } => {
                if truth(&self.eval(frame, cond)?) {
                    self.eval(frame, then)
                } else if let Some(e) = els {
                    self.eval(frame, e)
                } else {
                    Ok(V::Unit)
                }
            }
            ExprKind::While { cond, body } => {
                while truth(&self.eval(frame, cond)?) {
                    match self.eval(frame, body) {
                        Ok(_) | Err(Flow::Continue(0)) => {}
                        Err(Flow::Break(0)) => break,
                        Err(Flow::Break(n)) => return Err(Flow::Break(n - 1)),
                        Err(Flow::Continue(n)) => return Err(Flow::Continue(n - 1)),
                        Err(e) => return Err(e),
                    }
                }
                Ok(V::Unit)
            }
            ExprKind::ForEach { var, list, body } => {
                let V::List(items) = self.eval(frame, list)? else {
                    return self.fail(span, "`for` over something else");
                };
                for item in items.iter() {
                    frame.locals[var.0 as usize] = Some(cell(item.clone()));
                    match self.eval(frame, body) {
                        Ok(_) | Err(Flow::Continue(0)) => {}
                        Err(Flow::Break(0)) => break,
                        Err(Flow::Break(n)) => return Err(Flow::Break(n - 1)),
                        Err(Flow::Continue(n)) => return Err(Flow::Continue(n - 1)),
                        Err(e) => return Err(e),
                    }
                }
                Ok(V::Unit)
            }
            ExprKind::ListLit(elems) => {
                let mut out = Vec::new();
                for e in elems {
                    out.push(self.eval(frame, e)?);
                }
                Ok(V::List(Rc::new(out)))
            }
            ExprKind::ForRange { var, start, end, inclusive, body } => {
                let (V::Int(s, t), V::Int(e, _)) = (self.eval(frame, start)?, self.eval(frame, end)?) else {
                    return self.fail(span, "a range of something else");
                };
                let last = if inclusive { e } else { e - 1 };
                let mut i = s;
                while i <= last {
                    frame.locals[var.0 as usize] = Some(cell(V::Int(i, t)));
                    match self.eval(frame, body) {
                        Ok(_) | Err(Flow::Continue(0)) => {}
                        Err(Flow::Break(0)) => break,
                        Err(Flow::Break(n)) => return Err(Flow::Break(n - 1)),
                        Err(Flow::Continue(n)) => return Err(Flow::Continue(n - 1)),
                        Err(e) => return Err(e),
                    }
                    i += 1;
                }
                Ok(V::Unit)
            }
            ExprKind::Return(v) => {
                let v = match v {
                    Some(v) => self.eval(frame, v)?,
                    None => V::Unit,
                };
                Err(Flow::Ret(v))
            }
            ExprKind::Break(n) => Err(Flow::Break(n)),
            ExprKind::Continue(n) => Err(Flow::Continue(n)),
            ExprKind::Interp(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        InterpPart::Text(t) => s.push_str(&t),
                        InterpPart::Expr(e) => {
                            let v = self.eval(frame, e)?;
                            let ty = self.expr_of(frame, e).ty;
                            let ty = self.subst(ty, frame);
                            let text = self.show_value(v, ty, span)?;
                            s.push_str(&text);
                        }
                    }
                }
                Ok(V::Str(s.into()))
            }
            ExprKind::Error => self.fail(span, ERROR_READ),
        }
    }

    /// `v`, of type `ty`, as text: by the type's `show()` for a type
    /// that has one.
    fn show_value(&mut self, v: V, ty: Ty, at: Span) -> R<String> {
        if matches!(v, V::Null) {
            return Ok("null".into());
        }
        let ty = self.hir.inner(ty).unwrap_or(ty);
        if let Some((adt, args)) = self.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec()))
            && let Some(f) = self.hir.show_methods.get(&adt).copied()
        {
            return match self.call(f, vec![v], args, at)?.0 {
                V::Str(s) => Ok(s.to_string()),
                _ => self.fail(at, "`show()` gave something other than text"),
            };
        }
        Ok(show(&v))
    }

    fn is_result(&self, a: &Agg) -> bool {
        self.hir.result.is_some_and(|r| self.hir.adt_of(a.ty).is_some_and(|(x, _)| x == r))
    }

    fn lit(&self, l: &Lit, ty: Ty) -> V {
        let ty = self.hir.inner(ty).unwrap_or(ty);
        match l {
            Lit::Int(v) => match ty {
                Ty::Float(f) => V::Float(*v as f64, f),
                Ty::Int(t) => V::Int(*v, t),
                _ => V::Int(*v, IntTy::I64),
            },
            Lit::Float(v) => match ty {
                Ty::Float(f) => V::Float(f.round(*v), f),
                _ => V::Float(*v, FloatTy::F64),
            },
            Lit::Bool(b) => V::Bool(*b),
            Lit::Char(c) => V::Char(*c),
            Lit::Str(s) => V::Str(s.as_str().into()),
            Lit::Unit => V::Unit,
            Lit::Null => V::Null,
        }
    }

    fn stmt(&mut self, frame: &mut Frame, s: &Stmt, closes: &mut Vec<ExprId>) -> R<()> {
        match s {
            Stmt::Let { local, init } => {
                let v = match init {
                    Some(i) => self.eval(frame, *i)?,
                    None => V::Unit,
                };
                frame.locals[local.0 as usize] = Some(cell(v));
            }
            Stmt::Expr(e) => {
                self.eval(frame, *e)?;
            }
            Stmt::Use { local, init, close } => {
                let v = self.eval(frame, *init)?;
                frame.locals[local.0 as usize] = Some(cell(v));
                closes.push(*close);
            }
            Stmt::Assign { target, value } => {
                let v = self.eval(frame, *value)?;
                self.assign(frame, *target, v)?;
            }
            Stmt::CompoundAssign { target, op, value } => {
                let ty = self.expr_of(frame, *target).ty;
                let ty = self.subst(ty, frame);
                let span = self.expr_of(frame, *target).span;
                let old = self.eval(frame, *target)?;
                let v = self.eval(frame, *value)?;
                let new = self.binary(*op, old, v, ty, span)?;
                self.assign(frame, *target, new)?;
            }
        }
        Ok(())
    }

    /// Store `v` where `target` reads from; a field of a value is changed
    /// by storing the changed value where it came from.
    fn assign(&mut self, frame: &mut Frame, target: ExprId, v: V) -> R<()> {
        let expr = self.expr_of(frame, target);
        match expr.kind {
            ExprKind::Local(l) => {
                match &frame.locals[l.0 as usize] {
                    Some(c) => *c.borrow_mut() = v,
                    None => frame.locals[l.0 as usize] = Some(cell(v)),
                }
                Ok(())
            }
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.assign(frame, x, v),
            ExprKind::Field { base, index } => match self.eval(frame, base)? {
                V::Obj(o) => {
                    o.borrow_mut().fields[index] = v;
                    Ok(())
                }
                V::Val(mut a) => {
                    Rc::make_mut(&mut a).fields[index] = v;
                    self.assign(frame, base, V::Val(a))
                }
                _ => self.fail(expr.span, "a field of something without fields"),
            },
            // A list that is an element of a list (4.3): the changed
            // element is stored where it came from.
            ExprKind::Call { func, receiver: Some(list), ref args, .. }
                if args.len() == 1
                    && matches!(v, V::List(_))
                    && self.hir.funcs[func.0 as usize].name.rsplit('.').next() == Some("get")
                    && matches!(self.hir.funcs[func.0 as usize].kind, FuncKind::Method { adt, .. } if Some(adt) == self.hir.list) =>
            {
                let at = args[0].1;
                let V::List(mut items) = self.eval(frame, list)? else { return Ok(()) };
                let V::Int(i, _) = self.eval(frame, at)? else { return Ok(()) };
                match usize::try_from(i).ok().and_then(|i| Rc::make_mut(&mut items).get_mut(i)) {
                    Some(slot) => *slot = v,
                    None => return self.fail(expr.span, "index out of range"),
                }
                self.assign(frame, list, V::List(items))
            }
            // A temporary: nothing outlives the change.
            _ => Ok(()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn call_expr(
        &mut self,
        frame: &mut Frame,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
        targs: Vec<Ty>,
        span: Span,
    ) -> R<V> {
        let targs: Vec<Ty> = targs.into_iter().map(|t| self.subst(t, frame)).collect();
        let def = self.hir.funcs[func.0 as usize].clone_sig();
        let mut vals: Vec<V> = Vec::new();
        if let Some(r) = receiver {
            vals.push(self.eval(frame, r)?);
        }
        let mut by_param: Vec<Option<V>> = vec![None; def.params.len()];
        for (i, e) in args {
            by_param[*i] = Some(self.eval(frame, *e)?);
        }
        for &d in defaults {
            let thunk = def.params[d].default.expect("checked: the parameter has a default");
            let n = self.hir.funcs[thunk.0 as usize].generics.len();
            let (v, _, _) = self.call(thunk, Vec::new(), targs[..n.min(targs.len())].to_vec(), span)?;
            by_param[d] = Some(v);
        }
        vals.extend(by_param.into_iter().map(|v| v.unwrap_or(V::Unit)));
        let (result, after, resolved) = self.call(func, vals, targs, span)?;
        // A `mut fun` on a value, and `inout` parameters, change the
        // caller's storage.
        let off = receiver.is_some() as usize;
        if let Some(r) = receiver
            && let FuncKind::Method { mutates: true, .. } = self.hir.funcs[resolved.0 as usize].kind
            && let Some(s) = after.first()
            && !matches!(s, V::Obj(_))
        {
            self.assign(frame, r, s.clone())?;
        }
        for (i, e) in args {
            if def.params.get(*i).is_some_and(|p| p.inout)
                && let Some(v) = after.get(off + *i)
            {
                self.assign(frame, *e, v.clone())?;
            }
        }
        Ok(result)
    }

    fn call_value(&mut self, f: &V, args: Vec<V>, span: Span) -> R<V> {
        let V::Fn(c) = f else { return self.fail(span, "a call of something that is not a function") };
        if self.depth >= DEPTH_LIMIT {
            return self.fail(span, format!("calls nest more than {DEPTH_LIMIT} deep at compile time"));
        }
        let n = self.hir.funcs[c.func.0 as usize].body.as_ref().map_or(0, |b| b.locals.len());
        let mut frame = Frame { func: c.func, locals: vec![None; n], subst: c.subst.clone() };
        for (l, cell) in &c.captures {
            frame.locals[l.0 as usize] = Some(cell.clone());
        }
        for (p, v) in c.params.iter().zip(args) {
            frame.locals[p.0 as usize] = Some(cell(v));
        }
        self.depth += 1;
        let r = match self.eval(&mut frame, c.body) {
            Ok(v) | Err(Flow::Ret(v)) => Ok(v),
            Err(e) => Err(e),
        };
        self.depth -= 1;
        r
    }

    fn builtin(&mut self, frame: &mut Frame, b: Builtin, args: &[ExprId], ty: Ty, span: Span) -> R<V> {
        match b {
            Builtin::Print => self.fail(span, "`print` cannot run at compile time: it writes output"),
            Builtin::Fail => {
                let m = self.eval(frame, args[0])?;
                self.fail(span, show(&m))
            }
            Builtin::Require | Builtin::Assert => {
                if truth(&self.eval(frame, args[0])?) {
                    return Ok(V::Unit);
                }
                let m = match args.get(1) {
                    Some(m) => show(&self.eval(frame, *m)?),
                    None if b == Builtin::Require => "requirement failed".into(),
                    None => "assertion failed".into(),
                };
                self.fail(span, m)
            }
            Builtin::Convert => {
                let v = self.eval(frame, args[0])?;
                let to = self.subst(ty, frame);
                convert(v, to)
                    .map_or_else(|| self.fail(span, "the number does not fit in the type it is converted to: it is outside its range or has a fraction"), Ok)
            }
            Builtin::ByteCount | Builtin::CharCount => {
                let V::Str(s) = self.eval(frame, args[0])? else { return self.fail(span, "a count of something else") };
                let n = if b == Builtin::ByteCount { s.len() } else { s.chars().count() };
                Ok(V::Int(n as i128, IntTy::I64))
            }
            Builtin::Intrinsic => self.fail(span, "a built-in function cannot run at compile time"),
            Builtin::WaitUntil => self.fail(span, "waiting cannot happen at compile time"),
            Builtin::Identity | Builtin::Address => self.fail(span, "an object has no identity at compile time"),
            Builtin::ToC | Builtin::FromC => self.fail(span, "C memory does not exist at compile time"),
            Builtin::Tag => match self.eval(frame, args[0])? {
                V::Val(a) => {
                    let v = a.variant.unwrap_or(0);
                    let tag = match self.hir.adt_of(a.ty) {
                        Some((adt, _)) => self.hir.tag_value(adt, v),
                        None => v as i64,
                    };
                    Ok(V::Int(tag as i128, IntTy::I64))
                }
                _ => self.fail(span, "the variant of something that is not an enum"),
            },
        }
    }

    fn unary(&self, op: UnOp, v: V, span: Span) -> R<V> {
        match (op, v) {
            (UnOp::Not, V::Bool(b)) => Ok(V::Bool(!b)),
            (UnOp::Neg, V::Int(x, t)) => fit(-x, t).map_or_else(|| self.fail(span, "integer overflow"), Ok),
            (UnOp::Neg, V::Float(x, t)) => Ok(V::Float(-x, t)),
            (UnOp::BitNot, V::Int(x, t)) => Ok(V::Int(wrap(!x, t), t)),
            _ => self.fail(span, "an operator on something else"),
        }
    }

    fn binary(&self, op: BinOp, a: V, b: V, ty: Ty, span: Span) -> R<V> {
        use BinOp::*;
        if matches!(op, Eq | Ne) {
            return Ok(V::Bool(equal(self.hir, &a, &b) == (op == Eq)));
        }
        if matches!(op, Identical | NotIdentical) {
            let same = match (&a, &b) {
                (V::Obj(x), V::Obj(y)) => Rc::ptr_eq(x, y),
                _ => equal(self.hir, &a, &b),
            };
            return Ok(V::Bool(same == (op == Identical)));
        }
        let _ = ty;
        match (a, b) {
            (V::Int(x, t), V::Int(y, _)) => {
                let r = match op {
                    Add => x + y,
                    Sub => x - y,
                    Mul => x * y,
                    Div | Rem if y == 0 => return self.fail(span, "division by zero"),
                    Div => x / y,
                    Rem => x % y,
                    Pow => {
                        if y < 0 {
                            return self.fail(span, "negative exponent in an integer power");
                        }
                        let mut r: i128 = 1;
                        for _ in 0..y.min(200) {
                            r = r
                                .checked_mul(x)
                                .filter(|r| fit(*r, t).is_some())
                                .ok_or(())
                                .map_err(|_| Flow::Fail(Failure { message: "integer overflow".into(), span }))?;
                            if r == 0 || r == 1 && x == 1 {
                                break;
                            }
                        }
                        if y > 200 && x.abs() > 1 {
                            return self.fail(span, "integer overflow");
                        }
                        if x == -1 {
                            r = if y % 2 == 0 { 1 } else { -1 };
                        }
                        r
                    }
                    BitAnd => wrap(x & y, t),
                    BitOr => wrap(x | y, t),
                    BitXor => wrap(x ^ y, t),
                    Shl | Shr => {
                        if y < 0 || y >= t.bits() as i128 {
                            return self.fail(span, "shift amount out of range");
                        }
                        if op == Shl { wrap(x << y, t) } else { x >> y }
                    }
                    Lt => return Ok(V::Bool(x < y)),
                    Le => return Ok(V::Bool(x <= y)),
                    Gt => return Ok(V::Bool(x > y)),
                    Ge => return Ok(V::Bool(x >= y)),
                    _ => unreachable!(),
                };
                fit(r, t).map_or_else(|| self.fail(span, "integer overflow"), Ok)
            }
            (V::Float(x, t), V::Float(y, _)) => {
                let r = match op {
                    Add => x + y,
                    Sub => x - y,
                    Mul => x * y,
                    Div => x / y,
                    Rem => x % y,
                    Lt => return Ok(V::Bool(x < y)),
                    Le => return Ok(V::Bool(x <= y)),
                    Gt => return Ok(V::Bool(x > y)),
                    Ge => return Ok(V::Bool(x >= y)),
                    _ => return self.fail(span, "this operator on floats"),
                };
                Ok(V::Float(t.round(r), t))
            }
            (V::Str(x), V::Str(y)) => match op {
                Add => Ok(V::Str(format!("{x}{y}").into())),
                Lt => Ok(V::Bool(x < y)),
                Le => Ok(V::Bool(x <= y)),
                Gt => Ok(V::Bool(x > y)),
                Ge => Ok(V::Bool(x >= y)),
                _ => self.fail(span, "this operator on strings"),
            },
            (V::Char(x), V::Char(y)) => match op {
                Lt => Ok(V::Bool(x < y)),
                Le => Ok(V::Bool(x <= y)),
                Gt => Ok(V::Bool(x > y)),
                Ge => Ok(V::Bool(x >= y)),
                _ => self.fail(span, "this operator on characters"),
            },
            (V::Bool(x), V::Bool(y)) => match op {
                BitAnd => Ok(V::Bool(x & y)),
                BitOr => Ok(V::Bool(x | y)),
                BitXor => Ok(V::Bool(x ^ y)),
                _ => self.fail(span, "this operator on booleans"),
            },
            _ => self.fail(span, "an operator on values it does not take"),
        }
    }

    fn matches(&mut self, frame: &mut Frame, p: PatId, v: &V) -> bool {
        let pat = self.body(frame).pat(p).clone();
        match pat.kind {
            PatKind::Wild => true,
            PatKind::Bind(l) => {
                frame.locals[l.0 as usize] = Some(cell(v.clone()));
                true
            }
            PatKind::List { before, after, rest, whole } => {
                let V::List(items) = v else { return false };
                let (n, b, a) = (items.len(), before.len(), after.len());
                if if rest { n < b + a } else { n != b + a } {
                    return false;
                }
                let items = items.clone();
                let front = before.iter().zip(items.iter());
                let back = after.iter().zip(items[n - a..].iter());
                if !front.chain(back).all(|(p, x)| self.matches(frame, *p, x)) {
                    return false;
                }
                if let Some(l) = whole {
                    frame.locals[l.0 as usize] = Some(cell(v.clone()));
                }
                true
            }
            PatKind::Lit(l) => equal(self.hir, &self.lit(&l, pat.ty), v),
            PatKind::Range { lo, hi, inclusive } => {
                let (lo, hi) = (self.lit(&lo, pat.ty), self.lit(&hi, pat.ty));
                let key = |v: &V| match v {
                    V::Int(i, _) => Some(*i),
                    V::Char(c) => Some(*c as i128),
                    _ => None,
                };
                match (key(&lo), key(&hi), key(v)) {
                    (Some(l), Some(h), Some(x)) => l <= x && if inclusive { x <= h } else { x < h },
                    _ => false,
                }
            }
            PatKind::Variant { variant, fields, .. } => {
                let V::Val(a) = v else { return false };
                if a.variant != Some(variant) {
                    return false;
                }
                fields.iter().all(|(i, p)| self.matches(frame, *p, &a.fields[*i]))
            }
            PatKind::Fields { fields, .. } => {
                let a = match v {
                    V::Val(a) => (**a).clone(),
                    V::Obj(o) => o.borrow().clone(),
                    _ => return false,
                };
                fields.iter().all(|(i, p)| self.matches(frame, *p, &a.fields[*i]))
            }
            PatKind::Or(ps) => ps.iter().any(|p| self.matches(frame, *p, v)),
            PatKind::Null => matches!(v, V::Null),
            PatKind::Some(p) => !matches!(v, V::Null) && self.matches(frame, p, v),
            PatKind::Type { target, bind } => {
                let target = self.subst(target, frame);
                if !self.is_a(v, target) {
                    return false;
                }
                if let Some(l) = bind {
                    frame.locals[l.0 as usize] = Some(cell(v.clone()));
                }
                true
            }
        }
    }

    /// Whether `v` is a `target` (chapter 2.16): its own type, or for an
    /// instance, a superclass of it.
    /// The value a `dyn` holds, when the program reads it as a `target`.
    fn unheld(&self, v: V, target: Ty) -> V {
        if let V::Obj(o) = &v
            && self.hir.is_dyn(o.borrow().ty)
            && !self.hir.is_dyn(target)
        {
            return o.borrow().fields[0].clone();
        }
        v
    }

    fn is_a(&mut self, v: &V, target: Ty) -> bool {
        match v {
            // A `dyn`: the value it holds.
            V::Obj(o) if self.hir.is_dyn(o.borrow().ty) && !self.hir.is_dyn(target) => {
                let held = o.borrow().fields[0].clone();
                self.is_a(&held, target)
            }
            // A trait type: of any value whose type implements the trait.
            _ if let Some(tr) = self.hir.dyn_of(target).cloned() => {
                let Some(ty) = type_of(v) else { return false };
                Some(tr.trait_) == self.hir.anything
                    || self.hir.impl_of(ty, tr.trait_).is_some_and(|(_, args)| args == tr.args)
            }
            V::Obj(o) => {
                let ty = o.borrow().ty;
                match self.hir.adt_of(target) {
                    Some((adt, _)) => self.hir.ancestor(ty, adt) == Some(target),
                    None => false,
                }
            }
            V::Val(a) => a.ty == target,
            V::Null => false,
            V::Str(_) => target == Ty::Str,
            V::Bool(_) => target == Ty::Bool,
            V::Char(_) => target == Ty::Char,
            V::Int(_, t) => target == Ty::Int(*t),
            V::Float(_, t) => target == Ty::Float(*t),
            _ => false,
        }
    }
}

/// The signature parts a call needs, without the body.
struct Sig {
    params: Vec<crate::Param>,
}

impl crate::FuncDef {
    fn clone_sig(&self) -> Sig {
        Sig { params: self.params.clone() }
    }
}

fn is_intrinsic(body: &Body, e: ExprId) -> bool {
    match &body.expr(e).kind {
        ExprKind::Builtin(Builtin::Intrinsic, _) => true,
        ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => is_intrinsic(body, *t),
        ExprKind::Return(Some(v)) => is_intrinsic(body, *v),
        _ => false,
    }
}

fn truth(v: &V) -> bool {
    matches!(v, V::Bool(true))
}

fn type_of(v: &V) -> Option<Ty> {
    match v {
        V::Val(a) => Some(a.ty),
        V::Obj(o) => Some(o.borrow().ty),
        V::Int(_, t) => Some(Ty::Int(*t)),
        V::Float(_, t) => Some(Ty::Float(*t)),
        V::Bool(_) => Some(Ty::Bool),
        V::Char(_) => Some(Ty::Char),
        V::Str(_) => Some(Ty::Str),
        _ => None,
    }
}

fn fit(v: i128, t: IntTy) -> Option<V> {
    (t.min()..=t.max()).contains(&v).then_some(V::Int(v, t))
}

/// The bits of `v` in the width of `t`, read with its sign.
fn wrap(v: i128, t: IntTy) -> i128 {
    let bits = t.bits();
    let mask = (1i128 << bits) - 1;
    let u = v & mask;
    if t.signed() && u >> (bits - 1) == 1 { u - (1i128 << bits) } else { u }
}

fn convert(v: V, to: Ty) -> Option<V> {
    match (v, to) {
        (V::Int(x, _), Ty::Int(t)) => fit(x, t),
        (V::Int(x, _), Ty::Float(f)) => Some(V::Float(f.round(x as f64), f)),
        (V::Float(x, _), Ty::Int(t)) => {
            if x.is_nan() || x.fract() != 0.0 || x < t.min() as f64 || x > t.max() as f64 {
                return None;
            }
            fit(x as i128, t)
        }
        (V::Float(x, _), Ty::Float(f)) => {
            if f.overflows(x) {
                return None;
            }
            Some(V::Float(f.round(x), f))
        }
        // A `Char` is a Unicode scalar value (chapter 2.2).
        (V::Int(x, _), Ty::Char) => u32::try_from(x).ok().and_then(char::from_u32).map(V::Char),
        (V::Char(c), Ty::Int(t)) => fit(i128::from(u32::from(c)), t),
        _ => None,
    }
}

/// Structural equality, as the generated `Eq` compares.
/// The fields `==` reads of a value or an object: its `@Key` fields, or
/// all of them (chapter 4.8); `None` for an object compared by identity.
fn compared<'a>(hir: &Hir, a: &'a Agg, object: bool) -> Option<Vec<&'a V>> {
    if a.variant.is_some() {
        return Some(a.fields.iter().collect());
    }
    let (adt, _) = hir.adt_of(a.ty)?;
    if object && !hir.eq_methods.contains_key(&adt) {
        return None;
    }
    Some(hir.eq_fields(adt).into_iter().filter_map(|i| a.fields.get(i)).collect())
}

pub fn equal(hir: &Hir, a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Unit, V::Unit) | (V::Null, V::Null) => true,
        (V::Bool(x), V::Bool(y)) => x == y,
        (V::Int(x, _), V::Int(y, _)) => x == y,
        (V::Float(x, _), V::Float(y, _)) => x == y,
        (V::Char(x), V::Char(y)) => x == y,
        (V::Str(x), V::Str(y)) => x == y,
        (V::List(x), V::List(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| equal(hir, a, b)),
        (V::Val(x), V::Val(y)) => {
            x.variant == y.variant
                && match (compared(hir, x, false), compared(hir, y, false)) {
                    (Some(p), Some(q)) => p.iter().zip(q.iter()).all(|(a, b)| equal(hir, a, b)),
                    _ => false,
                }
        }
        (V::Obj(x), V::Obj(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (x, y) = (x.borrow(), y.borrow());
            match (compared(hir, &x, true), compared(hir, &y, true)) {
                (Some(p), Some(q)) => p.iter().zip(q.iter()).all(|(a, b)| equal(hir, a, b)),
                _ => false,
            }
        }
        _ => false,
    }
}

/// A hash consistent with [`equal`]; only compile-time maps use it. That of
/// an integer names it among its neighbours, as `mapTag` needs (28.3).
fn hash(hir: &Hir, v: &V) -> u64 {
    fn mix(h: u64, x: u64) -> u64 {
        (h ^ x).wrapping_mul(0x100_0000_01b3)
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    match v {
        V::Unit | V::Null => {}
        V::Bool(b) => h = mix(h, *b as u64),
        V::Int(i, _) => {
            h = (*i as u64).wrapping_mul(0x9e37_79b9_678d_fbd7);
            h ^= h >> 32;
        }
        V::Float(f, _) => h = mix(h, f.to_bits()),
        V::Char(c) => h = mix(h, *c as u64),
        V::Str(s) => {
            for b in s.bytes() {
                h = mix(h, b as u64);
            }
        }
        V::List(l) => {
            for x in l.iter() {
                h = mix(h, hash(hir, x));
            }
        }
        V::Val(a) => {
            h = mix(h, a.variant.unwrap_or(0) as u64);
            for x in compared(hir, a, false).unwrap_or_default() {
                h = mix(h, hash(hir, x));
            }
        }
        V::Obj(o) => {
            let a = o.borrow();
            match compared(hir, &a, true) {
                Some(fields) => {
                    for x in fields {
                        h = mix(h, hash(hir, x));
                    }
                }
                None => h = mix(h, Rc::as_ptr(o) as u64),
            }
        }
        V::Fn(_) => {}
    }
    h & 0x7fff_ffff_ffff_ffff
}

/// A value as string interpolation shows it.
pub fn show(v: &V) -> String {
    match v {
        V::Unit => "()".into(),
        V::Bool(b) => b.to_string(),
        V::Int(i, _) => i.to_string(),
        V::Float(f, t) => t.show(*f),
        V::Char(c) => c.to_string(),
        V::Str(s) => s.to_string(),
        V::Null => "null".into(),
        _ => "<value>".into(),
    }
}

// ------------------------------------------------------------ constants

/// Compute every constant (chapter 13.4) and replace its initializer with
/// the value. A constant that fails, or holds something that is not data,
/// is an error at its declaration.
pub(crate) fn evaluate_consts(cx: &mut crate::collect::Cx, diags: &mut Vec<crate::Diagnostic>) {
    let mut consts: Vec<FuncId> = (0..cx.hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .filter(|f| matches!(cx.sources[f.0 as usize], crate::collect::Source::Const { .. }))
        .filter(|f| cx.hir.funcs[f.0 as usize].body.is_some())
        .collect();
    // The arguments of annotations, given or default (chapter 13.4). The
    // keys of `@Requires` and `@Binds` name a `lazy let`, read as the
    // program runs (11.9).
    for u in &cx.hir.annotations {
        if matches!(cx.hir.builtin_name_of(u.ann), Some("Requires" | "Binds")) {
            continue;
        }
        for f in &u.args {
            if !consts.contains(f) && cx.hir.funcs[f.0 as usize].body.is_some() {
                consts.push(*f);
            }
        }
    }
    // Kept in each body, so a body the incremental checker reuses keeps
    // its blocks.
    let blocks: Vec<(FuncId, ExprId)> = (0..cx.hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .filter(|f| !matches!(cx.sources[f.0 as usize], crate::collect::Source::Const { .. }))
        .flat_map(|f| {
            let body = cx.hir.funcs[f.0 as usize].body.as_ref();
            body.map(|b| b.comptime.clone()).unwrap_or_default().into_iter().map(move |e| (f, e))
        })
        .collect();
    let regexes = regex_literals(&cx.hir);
    let times = time_literals(cx);
    let made = crate::constraints::constant_sites(cx);
    if consts.is_empty()
        && blocks.is_empty()
        && regexes.is_empty()
        && times.is_empty()
        && made.is_empty()
        && cx.hir.annotation_defs.iter().all(|d| d.rules.is_empty())
    {
        return;
    }
    // The interpreter recurses with the program: give it a deep stack.
    let hir = &mut cx.hir;
    let found = std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("dovy-comptime".into())
            .stack_size(STACK_SIZE)
            .spawn_scoped(s, move || {
                let mut found = check_regexes(hir, regexes);
                found.extend(check_time_literals(hir, times));
                found.extend(evaluate(hir, consts, blocks));
                // The arguments of the constraints of 24.1, now computed.
                let patterns = crate::constraints::patterns(hir);
                found.extend(check_regexes(hir, patterns));
                found.extend(crate::constraints::check_args(hir));
                found.extend(crate::constraints::check_pure(hir));
                found.extend(crate::constraints::check_constants(hir, made));
                found
            })
            .expect("the compile-time interpreter's thread starts")
            .join()
    });
    match found {
        Ok(found) => diags.extend(found),
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// `Regex(pattern)` with a literal pattern, outside the prelude: the
/// pattern and where it is written (chapter 17.4).
fn regex_literals(hir: &Hir) -> Vec<(Span, String)> {
    let Some(ctor) = hir
        .adts
        .iter()
        .find(|a| a.name == "Regex" && hir.funcs[a.ctor.0 as usize].span.file == hir.prelude_file)
        .map(|a| a.ctor)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for def in &hir.funcs {
        if def.span.file == hir.prelude_file {
            continue;
        }
        let Some(body) = &def.body else { continue };
        for e in &body.exprs {
            if let ExprKind::Call { func, args, .. } = &e.kind
                && *func == ctor
                && let Some((_, arg)) = args.iter().find(|(i, _)| *i == 0)
                && let ExprKind::Lit(Lit::Str(text)) = &body.exprs[arg.0 as usize].kind
            {
                out.push((body.exprs[arg.0 as usize].span, text.clone()));
            }
        }
    }
    out
}

/// The literals the `time` package checks at compile time (chapter 17.6):
/// zone names, in `TimeZone("Europe/Paris")` and every parameter named
/// `zoneId`, and patterns, in every parameter named `pattern` of a method
/// of `Date`, `Time`, `DateTime` or `ZonedDateTime`. Each site is the
/// function that checks it, the literal's span and the arguments.
type LiteralSites = Vec<(FuncId, Span, Vec<String>)>;

fn time_literals(cx: &crate::collect::Cx) -> LiteralSites {
    let hir = &cx.hir;
    let mut out = Vec::new();
    let Some(time) = cx.pkgs.names.iter().position(|n| n == "std.time") else { return out };
    let in_time = |f: &crate::FuncDef| cx.pkgs.file_pkg.get(f.span.file) == Some(&time);
    let find = |name: &str| {
        (0..hir.funcs.len())
            .map(|i| FuncId(i as u32))
            .find(|f| hir.funcs[f.0 as usize].name == name && in_time(&hir.funcs[f.0 as usize]))
    };
    let (Some(zone_problem), Some(pattern_problem)) = (find("TimeZone.problem"), find("patternProblem")) else {
        return out;
    };
    let ctor = hir
        .adts
        .iter()
        .enumerate()
        .find(|(i, a)| a.name == "TimeZone" && cx.adt_pkg.get(*i) == Some(&time))
        .map(|(_, a)| a.ctor);
    let std_file =
        |f: &crate::FuncDef| cx.pkgs.file_pkg.get(f.span.file).is_some_and(|p| cx.pkgs.names[*p].starts_with("std."));
    for def in &hir.funcs {
        if def.span.file == hir.prelude_file || std_file(def) {
            continue;
        }
        let Some(body) = &def.body else { continue };
        for e in &body.exprs {
            let ExprKind::Call { func, args, .. } = &e.kind else { continue };
            let callee = &hir.funcs[func.0 as usize];
            let is_ctor = Some(*func) == ctor;
            if !is_ctor && !in_time(callee) {
                continue;
            }
            let owner = callee.name.split('.').next().unwrap_or("");
            for (i, arg) in args {
                let ExprKind::Lit(Lit::Str(text)) = &body.exprs[arg.0 as usize].kind else { continue };
                let span = body.exprs[arg.0 as usize].span;
                let param = callee.params.get(*i).map(|p| p.name.as_str());
                if (is_ctor && *i == 0) || param == Some("zoneId") {
                    out.push((zone_problem, span, vec![text.clone()]));
                } else if param == Some("pattern")
                    && matches!(owner, "Date" | "Time" | "DateTime" | "ZonedDateTime")
                    && !text.is_empty()
                {
                    out.push((pattern_problem, span, vec![text.clone(), owner.to_string()]));
                }
            }
        }
    }
    out
}

/// Each literal checked by running its function, which gives why it is
/// not valid or null.
fn check_time_literals(hir: &mut Hir, sites: LiteralSites) -> Vec<crate::Diagnostic> {
    let mut diags = Vec::new();
    if sites.is_empty() {
        return diags;
    }
    let zone_check = hir.funcs.iter().position(|f| f.name == "TimeZone.problem").map(|i| FuncId(i as u32));
    let mut it = Interp::new(hir, Box::new(|_| false));
    for (check, span, args) in sites {
        let zone = Some(check) == zone_check;
        let args = args.iter().map(|a| V::Str(a.as_str().into())).collect();
        let why = match it.eval_call(check, args) {
            Ok(V::Str(why)) => why.to_string(),
            Ok(_) => continue,
            Err(e) => format!("the compiler could not check it: {}", e.message),
        };
        let (message, help) = if zone {
            (
                format!("this is not a time zone: {why}"),
                "write a name from the IANA database, such as `Europe/Paris`, or an offset such as `+05:30` (chapter 17.6)",
            )
        } else {
            (
                format!("this is not a valid pattern: {why}"),
                "patterns use the letters of the Unicode CLDR, such as `dd MMM yyyy HH:mm`; write other text between single quotes (chapter 17.6)",
            )
        };
        diags.push(crate::Diagnostic { file: span.file, range: span.range, message, help: Some(help.into()) });
    }
    diags
}

/// Each literal pattern checked by running the prelude's `Regex.problem`.
fn check_regexes(hir: &mut Hir, sites: Vec<(Span, String)>) -> Vec<crate::Diagnostic> {
    let Some(problem) = (0..hir.funcs.len()).map(|i| FuncId(i as u32)).find(|f| {
        let d = &hir.funcs[f.0 as usize];
        d.name == "Regex.problem" && d.span.file == hir.prelude_file
    }) else {
        return Vec::new();
    };
    let mut diags = Vec::new();
    let mut it = Interp::new(hir, Box::new(|_| false));
    for (span, pattern) in sites {
        let why = match it.eval_call(problem, vec![V::Str(pattern.as_str().into())]) {
            Ok(V::Str(why)) => why.to_string(),
            Ok(_) => continue,
            Err(e) => format!("the compiler could not check it: {}", e.message),
        };
        diags.push(crate::Diagnostic {
            file: span.file,
            range: span.range,
            message: format!("this is not a valid regular expression: {why}"),
            help: Some(
                "patterns use the RE2 syntax (chapter 17.4); write `\\` before a character to match it as itself"
                    .into(),
            ),
        });
    }
    diags
}

/// Compute `consts` and `blocks`, writing each value back into the
/// program, and give the errors.
fn evaluate(hir: &mut Hir, consts: Vec<FuncId>, blocks: Vec<(FuncId, ExprId)>) -> Vec<crate::Diagnostic> {
    let mut diags = Vec::new();
    let set: std::collections::HashSet<FuncId> = consts.iter().copied().collect();
    let mut values = Vec::new();
    let mut block_values = Vec::new();
    {
        let mut it = Interp::new(hir, Box::new(move |f| set.contains(&f)));
        for f in &consts {
            values.push(it.eval_const(*f));
        }
        // Blocks nested in other blocks come first, so an outer block is
        // computed after its inner ones: each is computed once more, by
        // the outer one, which gives the same value.
        for (f, e) in &blocks {
            block_values.push(it.eval_in(*f, *e));
        }
    }
    for ((f, e), v) in blocks.into_iter().zip(block_values) {
        let Some(body) = hir.funcs[f.0 as usize].body.take() else { continue };
        let (span, ty) = (body.exprs[e.0 as usize].span, body.exprs[e.0 as usize].ty);
        if matches!(&v, Err(e) if e.message.is_empty()) {
            hir.funcs[f.0 as usize].body = Some(body);
            continue;
        }
        let owner = hir.funcs[f.0 as usize].name.clone();
        let result =
            v.map_err(|e| (e.span, format!("the `comptime` block in `{owner}` failed: {}", e.message))).and_then(|v| {
                Materialize::within(hir, span, body.clone())
                    .place(&v, ty)
                    .map_err(|why| (span, format!("the value of a `comptime` block must be data, but {why}")))
            });
        match result {
            Ok((mut body, root)) => {
                body.exprs[e.0 as usize].kind = body.exprs[root.0 as usize].kind.clone();
                hir.funcs[f.0 as usize].body = Some(body);
            }
            Err((at, message)) => {
                hir.funcs[f.0 as usize].body = Some(body);
                diags.push(crate::Diagnostic {
                    file: at.file,
                    range: at.range,
                    message,
                    help: Some("a `comptime` block is run by the compiler, before the program exists".into()),
                });
            }
        }
    }
    for (f, v) in consts.into_iter().zip(values) {
        let def = &hir.funcs[f.0 as usize];
        let (name, span, ty) = (def.name.clone(), def.span, def.ret);
        // `@Ann.param$k`, an argument of an annotation.
        let shown = match name.strip_prefix('@').and_then(|n| n.split('$').next()).and_then(|n| n.split_once('.')) {
            Some((ann, param)) => format!("the argument `{param}` of `@{ann}`"),
            None => format!("`{name}`"),
        };
        match v {
            Err(e) if e.message.is_empty() => {}
            Err(e) => {
                let message = if e.span == span {
                    format!("{shown} cannot be computed at compile time: {}", e.message)
                } else {
                    format!("computing {shown} at compile time stopped here: {}", e.message)
                };
                diags.push(crate::Diagnostic {
                    file: e.span.file,
                    range: e.span.range,
                    message,
                    help: Some(
                        "a `const` is computed by the compiler; use a function for a value known only at run time"
                            .into(),
                    ),
                });
            }
            Ok(v) => match Materialize::new(hir, span).body(&v, ty) {
                Ok(body) => hir.funcs[f.0 as usize].body = Some(body),
                Err(why) => diags.push(crate::Diagnostic {
                    file: span.file,
                    range: span.range,
                    message: format!("{shown} cannot be a constant: {why}"),
                    help: Some("a constant holds data: numbers, text, lists, maps, values and enums".into()),
                }),
            },
        }
    }
    diags
}

/// A computed value written back as an expression that builds it.
pub(crate) struct Materialize<'h> {
    hir: &'h mut Hir,
    span: Span,
    body: Body,
}

impl<'h> Materialize<'h> {
    pub(crate) fn new(hir: &'h mut Hir, span: Span) -> Self {
        Materialize { hir, span, body: Body::default() }
    }

    /// Build into an existing body, to replace one of its expressions.
    pub(crate) fn within(hir: &'h mut Hir, span: Span, body: Body) -> Self {
        Materialize { hir, span, body }
    }

    pub(crate) fn place(mut self, v: &V, ty: Ty) -> Result<(Body, ExprId), String> {
        let root = self.expr(v, ty)?;
        Ok((self.body, root))
    }

    pub(crate) fn body(mut self, v: &V, ty: Ty) -> Result<Body, String> {
        let root = self.expr(v, ty)?;
        self.body.root = Some(root);
        Ok(self.body)
    }

    fn alloc(&mut self, kind: ExprKind, ty: Ty) -> ExprId {
        let id = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(Expr { kind, ty, span: self.span });
        id
    }

    fn expr(&mut self, v: &V, ty: Ty) -> Result<ExprId, String> {
        if let Some(inner) = self.hir.inner(ty) {
            if matches!(v, V::Null) {
                return Ok(self.alloc(ExprKind::Lit(Lit::Null), ty));
            }
            let x = self.expr(v, inner)?;
            return Ok(self.alloc(ExprKind::Lift(x), ty));
        }
        if self.hir.dyn_of(ty).is_some() {
            return Err("a trait type cannot be a constant yet".into());
        }
        let lit = |l| ExprKind::Lit(l);
        Ok(match v {
            V::Unit => self.alloc(lit(Lit::Unit), ty),
            V::Bool(b) => self.alloc(lit(Lit::Bool(*b)), ty),
            V::Int(i, _) => self.alloc(lit(Lit::Int(*i)), ty),
            V::Float(f, _) => self.alloc(lit(Lit::Float(*f)), ty),
            V::Char(c) => self.alloc(lit(Lit::Char(*c)), ty),
            V::Str(s) => self.alloc(lit(Lit::Str(s.to_string())), ty),
            V::Null => self.alloc(lit(Lit::Null), ty),
            V::List(items) => {
                let elem = self.hir.adt_of(ty).and_then(|(_, args)| args.first().copied()).unwrap_or(Ty::Error);
                let mut out = Vec::new();
                for x in items.iter() {
                    out.push(self.expr(x, elem)?);
                }
                self.alloc(ExprKind::ListLit(out), ty)
            }
            V::Val(a) => {
                let Some((adt, _)) = self.hir.adt_of(ty) else { return Err("a value of an unknown type".into()) };
                if Some(adt) == self.hir.map {
                    return self.map(a, ty);
                }
                let subst = self.hir.adt_subst(ty);
                let def = self.hir.adts[adt.0 as usize].clone();
                match a.variant {
                    Some(variant) => {
                        let mut fields = Vec::new();
                        for (i, f) in def.variants[variant].fields.iter().enumerate() {
                            let fty = self.hir.subst(f.ty, &subst);
                            fields.push((i, self.expr(&a.fields[i], fty)?));
                        }
                        self.alloc(ExprKind::Variant { adt, variant, fields }, ty)
                    }
                    None => {
                        let mut fields = Vec::new();
                        for (i, f) in def.fields.iter().enumerate() {
                            let fty = self.hir.subst(f.ty, &subst);
                            fields.push(self.expr(&a.fields[i], fty)?);
                        }
                        self.alloc(ExprKind::New { adt, fields }, ty)
                    }
                }
            }
            V::Obj(_) => return Err("it holds a class instance, which has an identity".into()),
            V::Fn(_) => return Err("it holds a function".into()),
        })
    }

    /// A map is rebuilt entry by entry, as a map literal is: its index
    /// depends on the hashes of the compiled program.
    fn map(&mut self, a: &Agg, ty: Ty) -> Result<ExprId, String> {
        let map = self.hir.map.expect("a map value has the map type");
        let (kt, vt) = match self.hir.adt_of(ty) {
            Some((_, args)) if args.len() == 2 => (args[0], args[1]),
            _ => return Err("a map of an unknown type".into()),
        };
        let ctor = self.hir.adts[map.0 as usize].ctor;
        let set = (0..self.hir.funcs.len())
            .map(|i| FuncId(i as u32))
            .find(|f| {
                let d = &self.hir.funcs[f.0 as usize];
                d.name == "Map.set" && matches!(d.kind, FuncKind::Method { adt, .. } if adt == map)
            })
            .ok_or("the prelude has no `Map.set`")?;
        let nparams = self.hir.funcs[ctor.0 as usize].params.len();
        let targs = vec![kt, vt];
        let make = self.alloc(
            ExprKind::Call {
                func: ctor,
                receiver: None,
                args: Vec::new(),
                defaults: (0..nparams).collect(),
                targs: targs.clone(),
            },
            ty,
        );
        let tmp = LocalId(self.body.locals.len() as u32);
        self.body.locals.push(crate::LocalDef {
            name: "<map>".into(),
            ty,
            mutable: true,
            is_self: false,
            boxed: false,
            inout: false,
            def: None,
        });
        let mut stmts = vec![Stmt::Let { local: tmp, init: Some(make) }];
        // The entries as `(key, value)` pairs, and which of them were
        // removed, 64 to a word.
        let (V::List(pairs), V::List(gone)) = (&a.fields[0], &a.fields[1]) else {
            return Err("a map with an unexpected layout".into());
        };
        for (i, pair) in pairs.iter().enumerate() {
            if matches!(gone.get(i >> 6), Some(V::Int(word, _)) if (*word as i64) >> (i & 63) & 1 != 0) {
                continue;
            }
            let V::Val(pair) = pair else { return Err("a map with an unexpected layout".into()) };
            let (k, v) = (self.expr(&pair.fields[0], kt)?, self.expr(&pair.fields[1], vt)?);
            let recv = self.alloc(ExprKind::Local(tmp), ty);
            let call = ExprKind::Call {
                func: set,
                receiver: Some(recv),
                args: vec![(0, k), (1, v)],
                defaults: Vec::new(),
                targs: targs.clone(),
            };
            stmts.push(Stmt::Expr(self.alloc(call, Ty::Unit)));
        }
        let tail = self.alloc(ExprKind::Local(tmp), ty);
        Ok(self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty))
    }
}
