// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The second pass: each function body, checked on its own against the
//! signatures the first pass collected.

mod arms;
mod assigned;
mod autoshard;
mod compiles;
mod contract;
mod dynamic;
mod each;
mod given;
mod guard;
mod guard_count;
pub use dynamic::{PythonUsed, request_python_used, take_python_used};
pub(crate) mod enforce;
pub(crate) mod flow;
mod infer;
mod inside;
pub(crate) mod known;
mod lanes;
mod late;
mod named;
pub(crate) mod opaque;
mod paths;
mod pattern;
pub(crate) mod prove;
mod reflect;
mod remote;
pub(crate) mod secret;
pub(crate) use remote::remote_dispatch;
mod select;
mod sqlq;
mod supers;
mod tuple;
pub(crate) mod typetest;
mod unmet;
mod unsafe_code;
mod unwritten;

pub(crate) use enforce::Constrained;
use infer::Infer;

use dovy_syntax::SyntaxKind::{self, *};
use dovy_syntax::ast::{self, AstNode, StringPart};
use dovy_syntax::{SyntaxNode, SyntaxToken, TextRange};

use crate::collect::{
    Cx, Item, Member, Progress, RetState, Source, Vis, child, initializer, name_of, token, written_type,
};
use crate::incremental;
use crate::within::Within;
use crate::{
    AdtId, AdtKind, BinOp, Body, Builtin, Expr, ExprId, ExprKind, FuncId, FuncKind, IntTy, InterpPart, Lit, LocalDef,
    LocalId, Logic, ParamId, Span, Stmt, TraitId, TraitRef, Ty, UnOp,
};

pub(crate) fn check_bodies(cx: &mut Cx) {
    // The facts one body may learn from another: inferred result types,
    // and the field types a constructor infers.
    cx.incr.inferred = cx.ret_state.iter().map(|s| *s == RetState::Infer).collect();
    // (The type of a signature has no constructor.)
    let infers = |a: &crate::AdtDef| a.ctor.0 != u32::MAX && a.fields.iter().any(|f| f.ty == Ty::Error);
    cx.incr.inferred_fields = (0..cx.hir.adts.len()).filter(|a| infers(&cx.hir.adts[*a])).collect();
    check_impls(cx);
    for i in 0..cx.hir.funcs.len() {
        ensure_body(cx, FuncId(i as u32));
    }
    late::expand_late(cx);
    flow::callers::settle_callers(cx);
    crate::inherit::settle_fields(cx);
    crate::collect::shared_fields(cx);
    crate::inherit::lint_open(cx);
    cx.check_dyn();
}

/// The bodies of the functions from `first` on, written once the others
/// were checked.
pub(crate) fn check_from(cx: &mut Cx, first: usize) {
    let mut i = first;
    while i < cx.hir.funcs.len() {
        ensure_body(cx, FuncId(i as u32));
        i += 1;
    }
}

/// Each function implementing a trait member has the member's signature,
/// with the trait's type arguments and `Self` put in (chapter 5.4).
/// The names in scope, block by block. Each name also keeps the stack of
/// locals it names, so a lookup takes constant time however many names a
/// block declares.
struct Scopes {
    frames: Vec<Vec<(String, LocalId)>>,
    index: std::collections::HashMap<String, Vec<(usize, LocalId)>>,
    /// Inside `comptime { ... }`: the first frame it sees. Variables of
    /// the running program, declared before it, are out of its reach.
    barrier: usize,
}

impl Scopes {
    fn new() -> Scopes {
        Scopes { frames: vec![Vec::new()], index: Default::default(), barrier: 0 }
    }

    fn push(&mut self) {
        self.frames.push(Vec::new());
    }

    fn pop(&mut self) {
        for (name, _) in self.frames.pop().expect("an open scope") {
            if let Some(stack) = self.index.get_mut(&name) {
                stack.pop();
                if stack.is_empty() {
                    self.index.remove(&name);
                }
            }
        }
    }

    fn add(&mut self, name: String, id: LocalId) {
        let depth = self.frames.len() - 1;
        self.index.entry(name.clone()).or_default().push((depth, id));
        self.frames.last_mut().expect("an open scope").push((name, id));
    }

    fn lookup(&self, name: &str) -> Option<LocalId> {
        self.index.get(name).and_then(|s| s.last()).filter(|(d, _)| *d >= self.barrier).map(|(_, l)| *l)
    }

    /// A variable a `comptime` block cannot see.
    fn behind_barrier(&self, name: &str) -> bool {
        self.index.get(name).and_then(|s| s.last()).is_some_and(|(d, _)| *d < self.barrier)
    }

    /// Whether the innermost block declares `name`.
    fn in_last(&self, name: &str) -> bool {
        self.index.get(name).and_then(|s| s.last()).is_some_and(|(d, _)| *d + 1 == self.frames.len())
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        self.frames.iter().flatten().map(|(n, _)| n.as_str())
    }
}

fn check_impls(cx: &mut Cx) {
    for (ty, imp) in cx.hir.builtin_impls.clone() {
        let members: Vec<FuncId> = cx.hir.trait_def(imp.trait_ref.trait_).members.iter().map(|m| m.func).collect();
        for (m, f) in members.into_iter().zip(imp.funcs.iter().copied()) {
            if m != f {
                check_impl(cx, ty, &imp.trait_ref, m, f);
            }
        }
    }
    for a in 0..cx.hir.adts.len() {
        let self_ty = cx.hir.self_ty(AdtId(a as u32));
        for imp in cx.hir.adts[a].impls.clone() {
            let members: Vec<FuncId> = cx.hir.trait_def(imp.trait_ref.trait_).members.iter().map(|m| m.func).collect();
            for (m, f) in members.into_iter().zip(imp.funcs.iter().copied()) {
                if m != f {
                    check_impl(cx, self_ty, &imp.trait_ref, m, f);
                }
            }
        }
    }
}

fn check_impl(cx: &mut Cx, self_ty: Ty, tr: &TraitRef, m: FuncId, f: FuncId) {
    let s = cx.hir.impl_subst(self_ty, tr, m, f);
    let ret_of = |cx: &mut Cx, id: FuncId| {
        if cx.ret_state[id.0 as usize] == RetState::Infer {
            ensure_body(cx, id);
        }
        cx.hir.funcs[id.0 as usize].ret
    };
    let (mret, fret) = (ret_of(cx, m), ret_of(cx, f));
    let want_ret = cx.hir.subst(mret, &s);
    let (md, fd) = (&cx.hir.funcs[m.0 as usize], &cx.hir.funcs[f.0 as usize]);
    let mparams: Vec<(String, Ty)> = md.params.iter().map(|p| (p.name.clone(), p.ty)).collect();
    let fparams: Vec<Ty> = fd.params.iter().map(|p| p.ty).collect();
    let same_inout =
        md.params.len() == fd.params.len() && md.params.iter().zip(&fd.params).all(|(a, b)| a.inout == b.inout);
    let m_inout: Vec<bool> = md.params.iter().map(|p| p.inout).collect();
    let own_m = md.generics.len() - (cx.hir.trait_def(tr.trait_).generics.len() + 1);
    let outer = match fd.kind {
        FuncKind::Method { adt, .. } => cx.hir.adts[adt.0 as usize].generics.len(),
        _ => 0,
    };
    let own_f = fd.generics.len() - outer;
    let mutates = matches!(fd.kind, FuncKind::Method { mutates: true, .. });
    let member = cx.hir.trait_def(tr.trait_).members.iter().find(|x| x.func == m).unwrap();
    let (span, name, getter, member_mutates) = (fd.span, member.name.clone(), member.getter, member.mutates);
    let want: Vec<(String, Ty)> = mparams.iter().map(|(n, t)| (n.clone(), cx.hir.subst(*t, &s))).collect();
    let errs = [Ty::Error];
    let same = |a: Ty, b: Ty| a == b || errs.contains(&a) || errs.contains(&b);
    let matches = own_m == own_f
        && want.len() == fparams.len()
        && want.iter().zip(&fparams).all(|((_, w), g)| same(*w, *g))
        && same_inout
        && (same(want_ret, fret) || returns_implementation(cx, want_ret, fret));
    let tname = cx.hir.trait_def(tr.trait_).name.clone();
    if !matches {
        let shown = if getter {
            format!("get {name}: {}", cx.show(want_ret))
        } else {
            let ps: Vec<String> = want
                .iter()
                .zip(&m_inout)
                .map(|((n, t), io)| format!("{n}: {}{}", if *io { "inout " } else { "" }, cx.show(*t)))
                .collect();
            let r = if want_ret == Ty::Unit { String::new() } else { format!(": {}", cx.show(want_ret)) };
            format!("fun {name}({}){r}", ps.join(", "))
        };
        cx.error(
            span.file,
            span.range,
            format!("`{name}` does not match its declaration in `{tname}`"),
            Some(format!("for `{}` it is `{shown}`", cx.show(self_ty))),
        );
    } else if mutates && !member_mutates {
        cx.error(
            span.file,
            span.range,
            format!("`{name}` changes `self`, and `{tname}` declares it without `mut`"),
            Some(format!(
                "code holding a `{tname}` may call it on a `let`: change nothing in it, or declare it `mut fun` in `{tname}`"
            )),
        );
    }
}

/// Whether a member declared to return `any Trait` is implemented by a
/// method returning a type that implements `Trait`: the method's callers
/// get its own type, and callers through the trait get it boxed (chapter
/// 5.2), so iterating a concrete collection never boxes its iterator.
fn returns_implementation(cx: &mut Cx, want: Ty, got: Ty) -> bool {
    let Some(tr) = cx.hir.dyn_of(want).cloned() else { return false };
    if cx.hir.dyn_of(got).is_some() {
        return false;
    }
    cx.hir.impl_of(got, tr.trait_).is_some_and(|(_, args)| args == tr.args)
}

/// Check a body now, if it has not been checked yet: called in order, and
/// early when another body needs the result type it infers.
fn ensure_body(cx: &mut Cx, id: FuncId) {
    if cx.checked[id.0 as usize] == Progress::NotStarted {
        cx.incr.running.push((id, Vec::new()));
        check_body(cx, id);
        cx.incr.running.pop();
    }
}

fn check_body(cx: &mut Cx, id: FuncId) {
    let i = id.0 as usize;
    cx.checked[i] = Progress::Running;
    autoshard::rewrite(cx, id);
    if cx.ret_state[i] == RetState::Infer {
        cx.ret_state[i] = RetState::Inferring;
    }
    let expansion = cx.reflect.expansions.get(&id).cloned();
    if cx.incr.enabled && expansion.is_none() && reuse_body(cx, id) {
        cx.ret_state[i] = RetState::Known;
        cx.checked[i] = Progress::Done;
        return;
    }
    // This body's diagnostics, apart from those of bodies it makes check.
    let outer_diags = std::mem::take(&mut cx.diags);
    let made = cx.incr.made.len();
    let (made_warnings, warned) = (cx.incr.made_warnings.len(), cx.hir.warnings.len());
    cx.incr.reading.push(Vec::new());
    // An expansion is checked with its template's type parameters bound
    // to its type arguments (chapter 13.5).
    let (generics, bindings) = match &expansion {
        Some(x) => (cx.hir.funcs[x.template.0 as usize].generics.clone(), x.bindings.clone()),
        None => (cx.hir.funcs[i].generics.clone(), Vec::new()),
    };
    let scope = std::mem::replace(&mut cx.scope, generics);
    let bindings = std::mem::replace(&mut cx.reflect.bindings, bindings);
    let dyn_before = cx.pending_dyn.len();
    let outer_used = cx.pkgs.used.take();
    let body = BodyCk::run(cx, id);
    let used = cx.pkgs.used.replace(outer_used);
    let dyn_uses = cx.pending_dyn[dyn_before.min(cx.pending_dyn.len())..].to_vec();
    cx.scope = scope;
    cx.reflect.bindings = bindings;
    let mut reads = cx.incr.reading.pop().unwrap_or_default();
    let mut diags = std::mem::replace(&mut cx.diags, outer_diags);
    cx.diags.extend(diags.iter().cloned());
    // What is kept with this body is its own diagnostics: those of a body
    // it made check are kept with that one, and would be said twice.
    for d in &cx.incr.made[made..] {
        if let Some(at) = diags.iter().position(|x| x == d) {
            diags.remove(at);
        }
    }
    cx.incr.made.extend(diags.iter().cloned());
    let mut warnings = cx.hir.warnings.get(warned..).unwrap_or_default().to_vec();
    for d in &cx.incr.made_warnings[made_warnings..] {
        if let Some(at) = warnings.iter().position(|x| x == d) {
            warnings.remove(at);
        }
    }
    cx.incr.made_warnings.extend(warnings.iter().cloned());
    cx.incr.stats.checked += 1;
    cx.ret_state[i] = RetState::Known;
    cx.checked[i] = Progress::Done;
    if cx.incr.enabled {
        reads.sort_by_key(|g| g.0);
        reads.dedup();
        reads.retain(|g| *g != id);
        // A body read before its turn, such as a constructor whose field a
        // method read, is checked now, so its facts are there to compare;
        // not while a type it may need is being inferred, and this body is
        // then checked again next time.
        let early = !inferring(cx, id);
        for g in reads.clone() {
            if early && cx.checked[g.0 as usize] == Progress::NotStarted && !generic_only(cx, g) {
                ensure_body(cx, g);
            }
        }
        let source = &cx.sources[i];
        let (file, extent) = incremental::extent(source, cx.hir.funcs[i].span);
        // A body read while it was still being checked (a cycle, which is
        // an error) gives no stable fact to compare: check again next time.
        let words = cx.incr.running.last_mut().map(|r| std::mem::take(&mut r.1)).unwrap_or_default();
        let settled = !cx.incr.unsettled.contains(&id)
            && reads.iter().all(|g| cx.checked[g.0 as usize] == Progress::Done || generic_only(cx, *g));
        // Expansions are made afresh by each check, so their ids change.
        let expands = expansion.is_some()
            || body
                .exprs
                .iter()
                .any(|e| matches!(e.kind, ExprKind::Call { func, .. } if cx.reflect.is_expansion(func) || cx.reflect.late.contains(&func)));
        // The members of a generated type (`@Builder`) come from a tree of
        // their own, whose positions say nothing of where they are.
        let synthetic = cx.synthetic.contains_key(&id)
            || cx.builders.iter().chain(&cx.soas).any(|b| cx.hir.adts[b.0.0 as usize].ctor == id)
            || cx.lambda_impls.values().any(|b| cx.hir.adts[b.0 as usize].ctor == id);
        // Those that let a lambda be one of the prelude's traits stay where
        // they are, as the prelude does.
        let of_prelude = file == cx.hir.prelude_file
            && matches!(cx.hir.funcs[i].kind, FuncKind::Ctor { adt } | FuncKind::Method { adt, .. }
                if cx.lambda_classes.contains(&adt));
        let dyn_inside = dyn_uses.iter().all(|u| u.1 == file && extent.contains_range(u.2));
        let kept = if of_prelude {
            diags.is_empty() && warnings.is_empty() && dyn_uses.is_empty()
        } else {
            !synthetic
                && dyn_inside
                && incremental::self_contained(&body, &diags, file, extent)
                && warnings.iter().all(|d| d.file == file && extent.contains_range(d.range))
        };
        if settled && !expands && kept {
            let cached = incremental::Cached {
                key: incremental::key(source, id),
                start: extent.start(),
                body: body.clone(),
                template: cx.reflect.is_template(id),
                exports: exports(cx, id),
                word: cx.hir.inferred.get(&id).cloned(),
                words: words
                    .iter()
                    .map(|g| (*g, cx.hir.inferred.get(g).cloned(), flow::inferred::by_const(cx, *g)))
                    .collect(),
                left: cx.callers.get(&id).cloned(),
                diags,
                warnings,
                reads: reads.iter().map(|g| (*g, exports(cx, *g))).collect(),
                // A default value is checked against its function's
                // header, which its own text does not name.
                dyn_uses: dyn_uses.clone(),
                imports: used
                    .iter()
                    .map(|&(file, k)| {
                        let import = &cx.pkgs.imports[file][k];
                        (file, import.kind, import.name.clone(), import.bind.clone())
                    })
                    .collect(),
                // Every part of its own name: a default value
                // (`Cell.wrap.label$default`) reads its function's header.
                idents: {
                    let mut v = incremental::idents(source);
                    v.extend(cx.hir.funcs[i].name.split(['.', '$']).map(incremental::hash));
                    v
                },
            };
            cx.incr.produced.insert(id, cached);
        }
    }
    cx.pkgs.used_in_bodies.get_mut().extend(used);
    cx.hir.funcs[i].body = Some(body);
}

/// Whether a type is being inferred: the result type of a function, or the
/// types of the fields of a constructor that made `id`'s body check.
fn inferring(cx: &Cx, id: FuncId) -> bool {
    cx.incr.running.iter().any(|(f, _)| {
        let i = f.0 as usize;
        cx.ret_state[i] == RetState::Inferring
            || *f != id
                && cx.checked[i] == Progress::Running
                && matches!(cx.hir.funcs[i].kind, FuncKind::Ctor { adt } if cx.incr.inferred_fields.contains(&(adt.0 as usize)))
    })
}

/// What other bodies may learn from checking `f`: its result type, and for
/// a constructor the types of its type's fields.
fn exports(cx: &Cx, f: FuncId) -> Vec<(Ty, Within)> {
    let def = &cx.hir.funcs[f.0 as usize];
    let mut out = vec![(def.ret, cx.hir.ret_parts.get(&f).cloned().unwrap_or_default())];
    if let FuncKind::Ctor { adt } = def.kind {
        out.extend(cx.hir.adts[adt.0 as usize].fields.iter().map(|x| (x.ty, x.parts.clone())));
    }
    // A body edit can make a generic function reflective (21.3), and its
    // callers then expand it rather than call it.
    if cx.reflect.is_template(f) {
        out.push((Ty::Error, Within::default()));
    }
    out
}

/// Take `id`'s body from the previous check, if its text is unchanged and
/// every fact it read from other bodies still holds.
fn reuse_body(cx: &mut Cx, id: FuncId) -> bool {
    let i = id.0 as usize;
    // After free functions came or went, ids moved: find this function's
    // previous id by its identity, and move the kept body to the new ids.
    let old = if cx.incr.prior_ids.is_empty() {
        id
    } else {
        if cx.incr.old_of.is_none() {
            let before: std::collections::HashMap<&str, FuncId> =
                cx.incr.prior_ids.iter().enumerate().map(|(k, n)| (n.as_str(), FuncId(k as u32))).collect();
            let now = incremental::identities(&cx.hir);
            let map = now.iter().enumerate().filter_map(|(k, n)| Some((FuncId(k as u32), *before.get(n.as_str())?)));
            cx.incr.old_of = Some(map.collect());
        }
        match cx.incr.old_of.as_ref().and_then(|m| m.get(&id)) {
            Some(o) => *o,
            None => return false,
        }
    };
    let Some(mut c) = cx.incr.prior.remove(&old) else { return false };
    // A reflective function's body is left unchecked, and whether it is
    // reflective depends on what it calls, not on its own text alone.
    if c.key != incremental::key(&cx.sources[i], id) || c.template != cx.reflect.is_template(id) {
        return false;
    }
    if old != id || !cx.incr.prior_ids.is_empty() {
        let new_of: std::collections::HashMap<FuncId, FuncId> =
            cx.incr.old_of.as_ref().map(|m| m.iter().map(|(n, o)| (*o, *n)).collect()).unwrap_or_default();
        let left = c.left.as_mut().map_or(Some(()), |l| l.remap(&new_of));
        if left.is_none() || incremental::remap_ids(&mut c.body, &new_of).is_none() {
            return false;
        }
        for g in c.reads.iter_mut().map(|r| &mut r.0).chain(c.words.iter_mut().map(|w| &mut w.0)) {
            match new_of.get(g) {
                Some(n) => *g = *n,
                None => return false,
            }
        }
    }
    // While a type is being inferred, here or in a body that made this one
    // check, the bodies this one read are not made to check before their
    // turn: one of them may need that type (a constructor and the getter
    // of a `lazy` field without a type). Checked afresh, it reads them
    // only as a check from scratch would.
    if inferring(cx, id)
        && c.reads.iter().any(|(g, _)| !generic_only(cx, *g) && cx.checked[g.0 as usize] == Progress::NotStarted)
    {
        return false;
    }
    for (g, want) in &c.reads {
        // A generic function with a written result type is read for
        // whether it is reflective, which is known before any body.
        if !generic_only(cx, *g) {
            if cx.checked[g.0 as usize] == Progress::Running {
                return false;
            }
            ensure_body(cx, *g);
        }
        if exports(cx, *g) != *want {
            return false;
        }
    }
    for (g, want, by_const) in &c.words {
        // One that calls this one makes a cycle, which is checked afresh.
        if *g != id && !flow::inferred::ready(cx, *g)
            || cx.hir.inferred.get(g) != want.as_ref()
            || flow::inferred::by_const(cx, *g) != *by_const
        {
            return false;
        }
    }
    let (_, extent) = incremental::extent(&cx.sources[i], cx.hir.funcs[i].span);
    let delta = u32::from(extent.start()) as i64 - u32::from(c.start) as i64;
    incremental::shift(&mut c.body, &mut c.diags, delta);
    if let Some(left) = &mut c.left {
        left.shift(delta);
        cx.callers.insert(id, left.clone());
    }
    for u in &mut c.dyn_uses {
        u.2 = incremental::move_range(u.2, delta);
    }
    cx.pending_dyn.extend(c.dyn_uses.iter().copied());
    for (file, kind, name, bind) in &c.imports {
        let at = cx
            .pkgs
            .imports
            .get(*file)
            .and_then(|all| all.iter().position(|i| i.kind == *kind && i.name == *name && i.bind == *bind));
        cx.pkgs.used_in_bodies.get_mut().extend(at.map(|k| (*file, k)));
    }
    c.start = extent.start();
    let (ret, inside) = c.exports[0].clone();
    cx.hir.funcs[i].ret = ret;
    if !inside.is_none() {
        cx.hir.parts = true;
        cx.hir.ret_parts.insert(id, inside);
    }
    match &c.word {
        Some(f) => cx.hir.inferred.insert(id, f.clone()),
        None => cx.hir.inferred.remove(&id),
    };
    if c.word.is_some() && c.words.iter().any(|w| w.2) {
        cx.hir.by_const.insert(id);
    } else {
        cx.hir.by_const.remove(&id);
    }
    if let FuncKind::Ctor { adt } = cx.hir.funcs[i].kind {
        let fields = cx.hir.adts[adt.0 as usize].fields.len();
        for (i, (ty, inside)) in c.exports[1..].iter().enumerate().take(fields) {
            cx.hir.adts[adt.0 as usize].fields[i].ty = *ty;
            unwritten::set_field(cx, adt, i, inside.clone());
        }
    }
    cx.hir.funcs[i].body = Some(c.body.clone());
    cx.diags.extend(c.diags.iter().cloned());
    cx.incr.made.extend(c.diags.iter().cloned());
    for d in &mut c.warnings {
        d.range = incremental::move_range(d.range, delta);
        if !cx.hir.warnings.contains(d) {
            cx.hir.warnings.push(d.clone());
        }
    }
    cx.incr.made_warnings.extend(c.warnings.iter().cloned());
    cx.incr.stats.reused += 1;
    cx.incr.reused.insert(id);
    cx.incr.produced.insert(id, c);
    true
}

/// Whether `f` is read only for whether it is reflective: a generic
/// function whose result type is written, which says so before any body
/// is checked.
fn generic_only(cx: &Cx, f: FuncId) -> bool {
    !cx.incr.inferred.get(f.0 as usize).copied().unwrap_or(false)
        && matches!(cx.sources[f.0 as usize], Source::Fun { .. })
}

/// Note that the body being checked read a fact `f`'s body may change.
pub(crate) fn note_read(cx: &mut Cx, f: FuncId) {
    // A generic function's body decides whether it is reflective, and so
    // expanded at each call (see [`exports`]).
    let generic = cx.hir.funcs.get(f.0 as usize).is_some_and(|d| !d.generics.is_empty())
        && matches!(cx.sources[f.0 as usize], Source::Fun { .. });
    if (generic || cx.incr.inferred.get(f.0 as usize).copied().unwrap_or(false))
        && let Some(r) = cx.incr.reading.last_mut()
    {
        r.push(f);
    }
}

/// Note that the body being checked read the field types of `adt`, which
/// its constructor may infer.
pub(crate) fn note_fields(cx: &mut Cx, adt: AdtId) {
    if cx.incr.inferred_fields.contains(&(adt.0 as usize))
        && let Some(r) = cx.incr.reading.last_mut()
    {
        r.push(cx.hir.adts[adt.0 as usize].ctor);
    }
}

/// The candidate closest to `name` by edit distance, if it is close.
pub(crate) fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<String> {
    let limit = (name.chars().count() / 3).max(1);
    candidates
        .filter(|c| *c != name)
        .map(|c| (edit_distance(name, c), c))
        .filter(|(d, _)| *d <= limit)
        .min()
        .map(|(_, c)| c.to_string())
}

/// Edit distance counting a swap of two neighbours as one edit, since
/// `pritn` for `print` is the most common typo.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

const BUILTINS: [&str; 4] = ["print", "require", "fail", "waitUntil"];
/// The functions [`Checker::builtin_call`] knows besides the conversions:
/// any other name it is given is unknown.
const BUILTIN_CALLS: [&str; 15] = [
    "compileError",
    "assertCompiles",
    "assertCompileError",
    "assertCompileWarning",
    "assertExpands",
    "print",
    "__identity",
    "__tag",
    "embed",
    "embedBytes",
    "__compare",
    "__address",
    "waitUntil",
    "fail",
    "require",
];

const CONVERSIONS: [&str; 15] =
    ["Int", "Float", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "f16", "bf16", "Char"];

/// What the context wants from an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expect {
    /// A value of whatever type it has.
    Infer,
    /// A value whose type is preferred, but not required, to be this one:
    /// it decides the type of a literal operand.
    Hint(Ty),
    /// A value of exactly this type.
    Ty(Ty),
    /// No value: the expression is a statement.
    Discard,
}

impl Expect {
    fn hint(self) -> Option<Ty> {
        match self {
            Expect::Hint(t) | Expect::Ty(t) => Some(t),
            _ => None,
        }
    }

    fn as_hint(self) -> Expect {
        match self.hint() {
            Some(t) => Expect::Hint(t),
            None => Expect::Infer,
        }
    }
}

/// `t` can be used where `want` is expected.
fn fits(t: Ty, want: Ty) -> bool {
    t == want || t == Ty::Never || t == Ty::Error || want == Ty::Error
}

struct Loop {
    has_break: bool,
    /// Its label: `outer` of `outer: for ...`.
    label: Option<String>,
    /// A `comptime for`, or one of its unrolled turns: `break` and
    /// `continue` leave the one or the other (chapter 13.5).
    unrolled: bool,
}

/// An argument of a call, for the exclusivity check: its position, the
/// first expression id it allocated, the storage it names when it is
/// `inout` (root local and field path), and its range.
type ArgPlace = (usize, u32, Option<(LocalId, Vec<usize>)>, TextRange);

/// A `return` or `?` that leaves a lambda whose result type is not known
/// yet, by the value it gives and its place: the expression itself may be
/// wrapped, to `T?` say, before the lambda ends.
#[derive(Clone, Copy)]
enum Exit {
    Return(Option<ExprId>, TextRange),
    Try(ExprId, TextRange),
}

/// A lambda being checked.
struct LambdaFrame {
    /// Locals numbered from here are its own.
    start: u32,
    /// Locals of enclosing scopes it uses.
    captures: Vec<LocalId>,
}

struct BodyCk<'a> {
    cx: &'a mut Cx,
    file: usize,
    func: FuncId,
    /// The type whose members are in scope.
    self_adt: Option<AdtId>,
    /// The trait whose members are in scope, in a trait's default member.
    self_trait: Option<TraitId>,
    /// `self`, in a method.
    self_local: Option<LocalId>,
    /// In an extension: `self` is the receiver, and its visible members
    /// are in scope without `self.` (chapter 3.8).
    in_extension: bool,
    /// In a `mut fun`.
    mutates: bool,
    /// In a constructor: fields are locals until all are set.
    in_ctor: bool,
    /// The result type `return` checks against; `None` while inferring.
    ret: Option<Ty>,
    body: Body,
    scopes: Scopes,
    /// The `var`s of a live session's cell that share a variable an
    /// earlier cell kept (18.7): each lives in a cell of the heap.
    kept: Vec<LocalId>,
    /// Locals known not to be null here, with the type they have.
    narrow: Vec<(LocalId, Ty)>,
    /// While the pattern of an arm is read, the tests it leaves to a guard.
    arm_tests: Option<Vec<arms::ArmTest>>,
    /// The values that must meet a type's condition, and the locals that
    /// do (32.8): `flow.rs` settles them once the body is checked.
    asks: Vec<known::Ask>,
    /// The field that a part of a value being made is for, by the part.
    parts: std::collections::HashMap<ExprId, unmet::Part>,
    /// The arguments that `T.checked` tests before it makes the value.
    settled: std::collections::HashSet<ExprId>,
    /// The arguments of a value made for a decoder: what is inside them is
    /// tested just before.
    trusted: std::collections::HashSet<ExprId>,
    /// The values no message shows, once one asked (32.13).
    secrets: Option<secret::Secrets>,
    met: Vec<(LocalId, u32)>,
    /// The conditions of the types written on variables and on the
    /// parameters of lambdas, those of the results of local functions, and
    /// what `inside.rs` finds that a value meets (32.2).
    written: Vec<(LocalId, Within)>,
    /// The variables of a constructor that become fields without a written
    /// type, each with its field.
    unwritten: Vec<(LocalId, AdtId, usize)>,
    gives_written: std::collections::HashMap<ExprId, Within>,
    known_of: std::collections::HashMap<ExprId, u32>,
    /// The same of what is in a value that can be null, where `??` reads it.
    known_in: std::collections::HashMap<ExprId, u32>,
    /// The conditions of the type arguments written at a call,
    /// `emit<Port>(n)`, by its place and the function called (32.2).
    targs_written: std::collections::HashMap<(TextRange, FuncId), (Vec<Ty>, Vec<Within>)>,
    /// In the lambda of a typed query, the first local of its own: the
    /// relations of its rows are read as their rows (24.6).
    query_rows: Option<u32>,
    /// The statements that check what a callee requires, and the values
    /// that must meet what the function ensures (32.6), each with the
    /// temporary of its check.
    pledges: std::collections::HashMap<ExprId, contract::Pledge>,
    ends: std::collections::HashMap<ExprId, Option<LocalId>>,
    /// What a private function gives, of which its callers are told what
    /// is known (32.6).
    gives: std::collections::HashSet<ExprId>,
    /// The `?`s that may end the function, which has an `ensures`.
    tries: std::collections::HashSet<ExprId>,
    /// What the checks of an `ensures` read of an `inout` parameter on
    /// entry: its name, and the temporary.
    olds: Vec<(crate::contracts::Named, LocalId)>,
    /// The expressions given another number, in order: from, to.
    moves: Vec<(ExprId, ExprId)>,
    /// The calls whose clauses are checked, by the function and where.
    pledged: std::collections::HashSet<(FuncId, TextRange)>,
    /// The statement of a block being checked, when it is an expression:
    /// an `if` that is that statement teaches the rest of the block what
    /// its early exit proves. An `if` anywhere else, such as the right
    /// side of `or`, may not run, and teaches nothing after it (32.3).
    teaches: Option<TextRange>,
    /// The block about to be checked is the function's body: its last
    /// value is the function's result.
    result_block: bool,
    /// The `...rest` bindings of the `match` arm being checked.
    arm_rests: Vec<(LocalId, LocalId, usize, usize)>,
    /// Type arguments written on the call being checked: `f<Int>(x)`.
    explicit_targs: Option<(Vec<Ty>, TextRange)>,
    /// The right operand's type, which picks among several implementations
    /// of one operator trait.
    operator_rhs: Option<Ty>,
    /// The type's arguments in `Type<A, B>.name(args)`, for a static member.
    type_targs: Option<Vec<Ty>>,
    /// An argument after the written ones, for calls the checker makes:
    /// the value of `a[i] = v`.
    extra_arg: Option<SyntaxNode>,
    /// The scope of the `scope.spawn(on = placement) { ... }` being checked.
    placed_scope: Option<ExprId>,
    /// Calls of distributed `map`, `filter` and `flatMap` made in this
    /// body, by the call the checker made for each: what a stage written
    /// on one of them needs to run both in one pass over a partition.
    fusable: std::collections::HashMap<ExprId, remote::Fusable>,
    /// The lambda about to be checked is the block of `seq { ... }`.
    seq_block: bool,
    /// While a `seq { ... }` block without a written type is checked to
    /// learn its type: the types of its `yield`s, and the errors its `?`s
    /// return.
    yields: Option<(Vec<Ty>, Vec<Ty>)>,
    /// In a lambda whose result type is not known until its body is
    /// checked: the `return`s and `?`s that leave it, checked against that
    /// type by `leave_lambda`. `None` where the result type is known.
    exits: Option<Vec<Exit>>,
    /// The block about to be checked is that of a `seq { ... }` of a
    /// `Seq<T, E>`: when it ends without a value, its value is `Ok(())`.
    ok_tail: bool,
    /// `m[k] = ... m[k] ...` checked as `m.update(k) { ... }`: the value
    /// expression, to be checked as the lambda, with the text of `m[k]`.
    update_rhs: Option<(SyntaxNode, String)>,
    /// Inside that lambda: the text of `m[k]` and the parameter it reads.
    update_subst: Option<(String, LocalId)>,
    /// A node checked ahead of its turn: where the checker reaches it, the
    /// expression made for it is used, once. `xs[i] += v` passes its sum
    /// to `set` so.
    given: Option<(TextRange, ExprId)>,
    /// Index expressions computed once into temporaries, for an element
    /// read and then written: each read of the node is a read of its local.
    given_locals: Vec<(TextRange, LocalId)>,
    /// For the call being checked, `inout` arguments that are an element
    /// of a collection or a field of a class (3.4): the statements that
    /// copy each into a `var` before the call, and those that store it
    /// back after.
    inout_copies: (Vec<Stmt>, Vec<Stmt>),
    /// The blocks that `assign_held` made for a field with constraints, and
    /// the field: `keep_constraints` checks what their first statement
    /// computes.
    kept_parts: Vec<(ExprId, ExprId)>,
    /// Statements a statement adds after itself: the bindings of a
    /// destructuring `let` and the assignments of `(a, b) = ...`.
    pending: Vec<Stmt>,
    /// The pattern of the `for` being checked, such as `(key, value)`.
    for_pat: Option<SyntaxNode>,
    /// The name a `for` loop binds, where it is written.
    for_name: Option<TextRange>,
    /// While a call's arguments are matched: whether the function takes
    /// C variable arguments after its parameters.
    c_varargs: bool,
    /// While a call's arguments are matched: for each parameter, whether
    /// it is `lazy` and whether it is variadic.
    arg_modes: Vec<(bool, bool)>,
    /// The arguments that the last `match_args` left as they are, with the
    /// types they are for, which nothing in the call told yet.
    late_args: Vec<(ExprId, Ty)>,
    /// While a call's arguments are matched: how many of the last
    /// parameters, before a wrapped function's site, are those a
    /// component takes without declaring them (30.2).
    view_tail: usize,
    /// The `@CallSite` arguments filled in this body so far, per function
    /// called.
    call_sites: std::collections::HashMap<FuncId, u64>,
    /// The variable each call in `decl` starts the value of, by where the
    /// call starts.
    binding_names: Option<std::collections::HashMap<u32, String>>,
    /// The function's declaration, read for the sites of its calls of
    /// wrapped components.
    decl: Option<SyntaxNode>,
    /// For each call in `decl`, by where it starts: its count among the
    /// calls of the same function before it, arms of one `if` or `match`
    /// counted from the same number (30.2).
    site_counts: Option<std::collections::HashMap<u32, u64>>,
    /// The calls of this body made again by each turn of a loop, outside
    /// any `key(...) { }` inside it, by where they start (30.11).
    loop_calls: Option<std::collections::HashSet<u32>>,
    /// The `lazy` parameters of the function: a read runs `Lazy.get`.
    lazy_locals: Vec<LocalId>,
    /// The reads of a name in a null test that an earlier test answered.
    tested_again: Vec<ExprId>,
    /// The `let`s declared without a value, with their written types.
    deferred: Vec<(LocalId, Ty)>,
    loops: Vec<Loop>,
    /// The label of the loop about to be pushed.
    loop_label: Option<String>,
    /// Checking the `next()` a `for` loop calls on its own fresh
    /// iterator, which nothing else holds.
    own_iterator: bool,
    lambdas: Vec<LambdaFrame>,
    /// The `return`s of the function itself, outside its lambdas.
    returns: Vec<ExprId>,
    /// While a lambda argument of a generic call is checked: the type
    /// parameters still unknown, which its parameter or result types may name.
    open_inf: Option<Infer>,
    /// The locals passed `inout`, checked at the end not to be captured.
    inout_roots: Vec<(LocalId, TextRange)>,
    /// The facts of the values of locals and expressions (13.6), and the
    /// lambdas a `return` leaves, by their first local.
    tagged: std::collections::HashMap<LocalId, crate::named::Tags>,
    expr_tags: std::collections::HashMap<ExprId, crate::named::Tags>,
    left_early: std::collections::HashSet<u32>,
    /// What the parameters of the lambda about to be checked have, and the
    /// element of the list a `for` walks.
    lambda_facts: Vec<crate::named::Tags>,
    for_facts: Option<crate::named::Tags>,
    /// The call whose arguments are about to be checked.
    calling: Option<(FuncId, Option<ExprId>)>,
    /// Loaded relations read as their rows, by the relation's name.
    unwrapped: std::collections::HashMap<ExprId, String>,
    /// In the guard of a stored field (chapter 4.4): the field, which
    /// `field` names and which is written here without the guard.
    guard: Option<usize>,
    /// The variables of `comptime for` being unrolled (chapter 13.5).
    metas: Vec<(String, reflect::Meta)>,
    /// For each `unsafe` block around, whether it made a C string with
    /// `toC()` (chapter 15.2).
    unsafe_blocks: Vec<bool>,
}

impl<'a> BodyCk<'a> {
    /// With nothing read yet.
    fn new(cx: &'a mut Cx, file: usize, func: FuncId) -> BodyCk<'a> {
        BodyCk {
            cx,
            file,
            func,
            self_adt: None,
            self_trait: None,
            self_local: None,
            in_extension: false,
            mutates: false,
            in_ctor: false,
            ret: None,
            body: Body::default(),
            scopes: Scopes::new(),
            kept: Vec::new(),
            narrow: Vec::new(),
            arm_tests: None,
            asks: Vec::new(),
            parts: Default::default(),
            settled: Default::default(),
            trusted: Default::default(),
            secrets: None,
            pledges: std::collections::HashMap::new(),
            ends: std::collections::HashMap::new(),
            gives: std::collections::HashSet::new(),
            tries: std::collections::HashSet::new(),
            olds: Vec::new(),
            moves: Vec::new(),
            pledged: std::collections::HashSet::new(),
            met: Vec::new(),
            written: Vec::new(),
            unwritten: Vec::new(),
            gives_written: Default::default(),
            known_of: Default::default(),
            known_in: Default::default(),
            targs_written: Default::default(),
            query_rows: None,
            teaches: None,
            result_block: false,
            arm_rests: Vec::new(),
            explicit_targs: None,
            operator_rhs: None,
            type_targs: None,
            extra_arg: None,
            placed_scope: None,
            fusable: std::collections::HashMap::new(),
            seq_block: false,
            yields: None,
            exits: None,
            ok_tail: false,
            update_rhs: None,
            update_subst: None,
            given: None,
            given_locals: Vec::new(),
            inout_copies: (Vec::new(), Vec::new()),
            kept_parts: Vec::new(),
            pending: Vec::new(),
            for_pat: None,
            for_name: None,
            c_varargs: false,
            arg_modes: Vec::new(),
            late_args: Vec::new(),
            call_sites: std::collections::HashMap::new(),
            binding_names: None,
            decl: None,
            site_counts: None,
            loop_calls: None,
            view_tail: 0,
            lazy_locals: Vec::new(),
            tested_again: Vec::new(),
            deferred: Vec::new(),
            loops: Vec::new(),
            loop_label: None,
            own_iterator: false,
            lambdas: Vec::new(),
            returns: Vec::new(),
            open_inf: None,
            metas: Vec::new(),
            unsafe_blocks: Vec::new(),
            inout_roots: Vec::new(),
            tagged: Default::default(),
            expr_tags: Default::default(),
            left_early: Default::default(),
            lambda_facts: Vec::new(),
            for_facts: None,
            calling: None,
            unwrapped: std::collections::HashMap::new(),
            guard: None,
        }
    }

    fn run(cx: &'a mut Cx, func: FuncId) -> Body {
        let def = &cx.hir.funcs[func.0 as usize];
        let (self_adt, is_method, mutates) = match def.kind {
            FuncKind::Free => (None, false, false),
            FuncKind::Method { adt, mutates } => (Some(adt), true, mutates),
            FuncKind::Static { adt } | FuncKind::Ctor { adt } => (Some(adt), false, false),
            FuncKind::Trait { trait_, index } => {
                let m = cx.hir.trait_def(trait_).members.get(index);
                (None, !m.is_some_and(|m| m.is_static), m.is_some_and(|m| m.mutates))
            }
            FuncKind::Extension { .. } => (None, true, false),
        };
        let ext_recv = match def.kind {
            FuncKind::Extension { recv, .. } => Some(recv),
            _ => None,
        };
        let self_trait = match def.kind {
            FuncKind::Trait { trait_, .. } => Some(trait_),
            _ => None,
        };
        let in_ctor = matches!(def.kind, FuncKind::Ctor { .. });
        let ret = (cx.ret_state[func.0 as usize] == RetState::Known).then_some(def.ret);
        let source = cx.sources[func.0 as usize].clone();
        let file = match &source {
            Source::Fun { file, .. }
            | Source::Script { file, .. }
            | Source::Const { file, .. }
            | Source::Ctor { file, .. }
            | Source::ParentInit { file, .. }
            | Source::Lazy { file, .. }
            | Source::LazyGetter { file, .. }
            | Source::Default { file, .. }
            | Source::Test { file, .. }
            | Source::Generated { file, .. }
            | Source::Setter { file, .. }
            | Source::LazyField { file, .. }
            | Source::FieldGetter { file, .. }
            | Source::FieldSetter { file, .. }
            | Source::TraitField { file, .. }
            | Source::TraitInit { file, .. } => *file,
        };
        let generated_at = match &source {
            Source::Generated { at, .. } => Some(*at),
            _ => cx.synthetic.get(&func).copied(),
        };
        let outer_test = std::mem::replace(&mut cx.in_test_body, matches!(source, Source::Test { .. }));
        let outer_generated = std::mem::replace(&mut cx.in_generated_body, matches!(source, Source::Generated { .. }));
        let outer_code = std::mem::replace(&mut cx.in_generated_code, generated_at.is_some());
        let outer_trait = std::mem::replace(&mut cx.in_trait, self_trait);
        let mut ck = BodyCk::new(cx, file, func);
        ck.self_adt = self_adt;
        ck.self_trait = self_trait;
        ck.in_extension = ext_recv.is_some();
        ck.mutates = mutates;
        ck.in_ctor = in_ctor;
        ck.ret = ret;
        if is_method {
            let self_ty = match (self_adt, self_trait, ext_recv) {
                // In an expansion, the type with its parameters filled in.
                (Some(adt), _, _) => ck.own_ty(adt),
                (_, Some(t), _) => ck.own_self(t),
                (_, _, Some(recv)) => recv,
                _ => unreachable!("a method belongs to a type or a trait"),
            };
            let l = ck.add_local("self".into(), self_ty, mutates, true);
            ck.self_local = Some(l);
            ck.body.params.push(l);
            // What an extension of `Port` is called on is one (32.3).
            if let Some(&c) = ck.cx.hir.param_conds.get(&(func, crate::conds::RECEIVER)) {
                ck.meets(l, c);
            }
        }
        let diags_before = ck.cx.diags.len();

        let lazy_init = matches!(source, Source::Lazy { .. });
        match source {
            Source::Fun { node, .. } => ck.fun_body(&node),
            Source::Script { node, stmts, .. } => ck.script_body(&node, &stmts),
            Source::Generated { ref node, .. } => ck.fun_body(node),
            Source::LazyGetter { init, .. } => {
                let ty = ck.cx.hir.funcs[init.0 as usize].ret;
                let ty = if ck.cx.ret_state[init.0 as usize] == RetState::Infer {
                    ensure_body(ck.cx, init);
                    ck.cx.hir.funcs[init.0 as usize].ret
                } else {
                    ty
                };
                ck.cx.hir.funcs[func.0 as usize].ret = ty;
                unwritten::keep_as(ck.cx, func, init);
                // The cache of a `@Cached` function keeps less than its type
                // says: `sharing` asks what it does.
                let cache =
                    ck.cx.hir.adt_of(ty).is_some_and(|(a, _)| {
                        ck.cx.pkgs.names[ck.cx.adt_pkg[a.0 as usize]] == crate::sharing::KEEPS_OK.0
                    });
                if ty != Ty::Error && !cache && !ck.cx.hir.shareable(ty) {
                    let name = ck.cx.hir.funcs[func.0 as usize].name.clone();
                    let shown = ck.show(ty);
                    let range = ck.cx.hir.funcs[func.0 as usize].span.range;
                    let help = ck.cx.hir.share_help(ty, "use a value type or a `shared class`");
                    ck.error_help(
                        range,
                        format!(
                            "`{name}` is read from any fiber, so its type must be safe to share, and `{shown}` is not"
                        ),
                        help,
                    );
                }
            }
            Source::Const { node, .. } | Source::Lazy { node, .. } | Source::Default { expr: node, .. } => {
                // A default that reads earlier parameters has them.
                for p in ck.cx.hir.funcs[func.0 as usize].params.clone() {
                    let l = ck.add_local(p.name.clone(), p.ty, false, false);
                    ck.body.params.push(l);
                }
                let expr = if matches!(node.kind(), CONST_DECL | LET_DECL | BODY_FIELD) {
                    initializer(&node)
                } else {
                    Some(node)
                };
                if let Some(expr) = expr {
                    let root = match ck.ret {
                        Some(t) => ck.expr(&expr, Expect::Ty(t)),
                        None => ck.expr(&expr, Expect::Infer),
                    };
                    let root = if lazy_init { ck.travelling_key(root, &expr, func) } else { root };
                    // The default of a parameter whose type has a condition.
                    ck.hold_result(root);
                    ck.finish_inferred(root);
                    ck.body.root = Some(root);
                }
            }
            Source::Ctor { node, .. } => ck.ctor_body(&node, false),
            Source::Setter { node, guard, .. } => {
                ck.guard = guard;
                ck.setter_body(&node);
            }
            Source::LazyField { node, field, .. } => ck.lazy_field_body(&node, field),
            Source::ParentInit { node, .. } => ck.ctor_body(&node, true),
            Source::Test { node, .. } => ck.test_body(&node),
            // Required: no body, its parameters only, as for a required
            // method.
            Source::TraitField { .. } => {
                for p in ck.cx.hir.funcs[func.0 as usize].params.clone() {
                    let l = ck.add_local(p.name, p.ty, false, false);
                    ck.body.params.push(l);
                }
            }
            Source::TraitInit { node, trait_, .. } => ck.trait_init_body(&node, trait_),
            Source::FieldSetter { adt, index, .. } => {
                let s = ck.self_local.unwrap();
                let range = ck.cx.hir.funcs[func.0 as usize].span.range;
                let ty = ck.field_ty(adt, index);
                let v = ck.add_local("value".into(), ty, false, false);
                ck.body.params.push(v);
                // Its callers give what meets the condition (32.2).
                if let Some(&c) = ck.cx.hir.param_conds.get(&(func, 0)) {
                    ck.meets(v, c);
                }
                let self_ty = ck.body.locals[s.0 as usize].ty;
                let base = ck.alloc(ExprKind::Local(s), self_ty, range);
                let target = ck.alloc(ExprKind::Field { base, index }, ty, range);
                let value = ck.alloc(ExprKind::Local(v), ty, range);
                ck.hold_assigned(target, value);
                let stmts = vec![Stmt::Assign { target, value }];
                ck.body.root = Some(ck.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range));
            }
            Source::FieldGetter { adt, index, .. } => {
                let s = ck.self_local.unwrap();
                let range = ck.cx.hir.funcs[func.0 as usize].span.range;
                let self_ty = ck.body.locals[s.0 as usize].ty;
                let base = ck.alloc(ExprKind::Local(s), self_ty, range);
                let ty = ck.field_ty(adt, index);
                let root = ck.alloc(ExprKind::Field { base, index }, ty, range);
                ck.finish_inferred(root);
                ck.body.root = Some(root);
            }
        }
        ck.signature_checks();
        ck.keep_constraints();
        if !ck.deferred.is_empty() {
            assigned::check(&mut ck);
        }
        ck.settle_facts();
        // Its result type is known now, for the bodies read meanwhile.
        let state = &mut ck.cx.ret_state[func.0 as usize];
        if *state == RetState::Inferring && ck.cx.hir.funcs[func.0 as usize].ret != Ty::Error {
            *state = RetState::Known;
        }
        flow::settle(&mut ck);
        for (l, range) in std::mem::take(&mut ck.inout_roots) {
            let local = &ck.body.locals[l.0 as usize];
            if local.boxed {
                let name = local.name.clone();
                ck.error_help(
                    range,
                    format!("`{name}` is captured by a lambda, so it cannot be passed `inout`: the lambda could change it during the call"),
                    format!("pass a copy: `var {name}Copy = {name}`, then `&{name}Copy`"),
                );
            }
        }
        // As a `var` a lambda captures, but for the check above: only the
        // lambdas of other cells hold it.
        for l in std::mem::take(&mut ck.kept) {
            ck.body.locals[l.0 as usize].boxed = true;
        }
        ck.cx.in_test_body = outer_test;
        ck.cx.in_generated_body = outer_generated;
        ck.cx.in_generated_code = outer_code;
        ck.cx.in_trait = outer_trait;
        // Generated code has the position of what asked for it.
        if let Some(at) = generated_at {
            // A quote's code is written in the annotation: each part of it
            // has the position of its text there, so that a debugger steps
            // through the quote's lines (13.9, 20.2).
            let quoted = ck.cx.quoted_at.get(&func);
            let file_of = file;
            // What the compiler wrote as Dovy text for an annotation has
            // its positions in the generated file, when a build writes it.
            let written = ck
                .cx
                .gen_place
                .get(&func)
                .copied()
                .filter(|_| crate::GENERATED_FILE.load(std::sync::atomic::Ordering::Relaxed));
            let (gen_file, gen_len) = (ck.cx.gen_file, ck.cx.hir.generated_file.len() as i64);
            let place = |span: &mut crate::Span| {
                let (start, end) = (usize::from(span.range.start()), usize::from(span.range.end()));
                match quoted {
                    Some((file, origin)) if span.file == file_of && start < end && end <= origin.len() => {
                        let (from, to) = (origin[start], origin[end - 1] + 1);
                        span.file = *file;
                        span.range = if from < to {
                            TextRange::new(from.into(), to.into())
                        } else {
                            TextRange::empty(from.into())
                        };
                    }
                    _ => match written {
                        Some(base)
                            if span.file == file_of && base + start as i64 >= 0 && base + end as i64 <= gen_len =>
                        {
                            span.file = gen_file;
                            span.range = TextRange::new(
                                ((base + start as i64) as u32).into(),
                                ((base + end as i64) as u32).into(),
                            );
                        }
                        _ => span.range = at,
                    },
                }
            };
            for e in &mut ck.body.exprs {
                place(&mut e.span);
            }
            for p in &mut ck.body.pats {
                place(&mut p.span);
            }
            for d in &mut ck.cx.diags[diags_before..] {
                d.range = at;
            }
            // Errors of the expansions it asked for, such as an
            // annotation's wrap block (13.6), keep their places.
            let held = std::mem::take(&mut ck.cx.held_diags);
            ck.cx.diags.extend(held);
        }
        // A member of a trait's hidden class (5.3) reports nothing: its
        // types are the trait's, whose errors are reported there.
        if self_adt.is_some_and(|a| ck.cx.lambda_classes.contains(&a)) {
            ck.cx.diags.truncate(diags_before);
        }
        ck.body
    }

    /// `comptime { ... }`: a block the compiler runs; its value replaces it
    /// (chapter 13.4).
    fn comptime_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        if let Some(f) = child(node, FOR_STMT) {
            return self.comptime_for(&f, range);
        }
        if let Some(i) = child(node, IF_EXPR) {
            return self.comptime_if(&i, expect);
        }
        let Some(block) = child(node, BLOCK) else {
            self.not_yet(range, "`comptime` without a block");
            return self.error_expr(range);
        };
        let outer = std::mem::replace(&mut self.scopes.barrier, self.scopes.frames.len());
        let e = self.block(&block, expect);
        self.scopes.barrier = outer;
        if self.cx.hir.has_params(self.ty(e)) {
            self.not_yet(range, "a `comptime` block whose value has a type parameter");
            return self.error_expr(range);
        }
        self.body.comptime.push(e);
        e
    }

    /// `assert cond` without a message fails with the condition's source
    /// and, for a comparison of numbers, strings, characters, booleans or
    /// values such as a `Result`, the value of each side, each evaluated
    /// once (chapter 19.3). A class instance shows only its identity, so
    /// it is left out.
    fn explained_assert(&mut self, cond: ExprId, text: &str, range: TextRange) -> ExprId {
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown = |ck: &mut Self, e: ExprId| {
            let t = ck.strip(ck.ty(e));
            match t {
                Ty::Str | Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char => true,
                Ty::Adt(_) | Ty::App(_) => {
                    ck.cx.hir.adt_of(t).is_some_and(|(a, _)| ck.cx.hir.adts[a.0 as usize].kind != AdtKind::Class)
                        && ck.showable(t)
                }
                _ => false,
            }
        };
        if let ExprKind::Binary(op, l, r) = self.kind(cond).clone()
            && op.is_comparison()
            && shown(self, l)
            && shown(self, r)
        {
            let (lt, rt) = (self.ty(l), self.ty(r));
            let (tl, tr) = (self.temp(lt), self.temp(rt));
            let (lr, rr) = (self.range(l), self.range(r));
            let read_l = self.alloc(ExprKind::Local(tl), lt, lr);
            let read_r = self.alloc(ExprKind::Local(tr), rt, rr);
            let test = self.alloc(ExprKind::Binary(op, read_l, read_r), Ty::Bool, self.range(cond));
            let show_l = self.alloc(ExprKind::Local(tl), lt, lr);
            let show_r = self.alloc(ExprKind::Local(tr), rt, rr);
            let quote = |t: Ty| if matches!(t, Ty::Str) { "\"" } else { "" };
            let (ql, qr) = (quote(self.strip(lt)), quote(self.strip(rt)));
            let message = self.alloc(
                ExprKind::Interp(vec![
                    InterpPart::Text(format!("assertion failed: {text}\n  left:  {ql}")),
                    InterpPart::Expr(show_l),
                    InterpPart::Text(format!("{ql}\n  right: {qr}")),
                    InterpPart::Expr(show_r),
                    InterpPart::Text(qr.to_string()),
                ]),
                Ty::Str,
                range,
            );
            let check = self.alloc(ExprKind::Builtin(Builtin::Assert, vec![test, message]), Ty::Unit, range);
            let stmts =
                vec![Stmt::Let { local: tl, init: Some(l) }, Stmt::Let { local: tr, init: Some(r) }, Stmt::Expr(check)];
            return self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
        }
        let message = self.alloc(ExprKind::Lit(Lit::Str(format!("assertion failed: {text}"))), Ty::Str, range);
        self.alloc(ExprKind::Builtin(Builtin::Assert, vec![cond, message]), Ty::Unit, range)
    }

    /// A test's block, then `Ok(Unit)`: an `Err` that `?` returns fails
    /// the test (chapter 19.4).
    fn test_body(&mut self, decl: &SyntaxNode) {
        let Some(block) = child(decl, BLOCK) else { return };
        let ret = self.ret.unwrap_or(Ty::Error);
        let range = block.text_range();
        let end = TextRange::empty(range.end());
        let body = self.block(&block, Expect::Discard);
        let Some(result) = self.cx.hir.result else { return };
        let unit = self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, end);
        let ok = self.alloc(ExprKind::Variant { adt: result, variant: 0, fields: vec![(0, unit)] }, ret, end);
        let root = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(body)], tail: Some(ok) }, ret, range);
        self.body.root = Some(root);
    }

    // ------------------------------------------------------------ helpers

    fn span(&self, range: TextRange) -> Span {
        Span { file: self.file, range }
    }

    fn error(&mut self, range: TextRange, message: impl Into<String>) {
        self.cx.error(self.file, range, message, None);
    }

    /// The text of a string the compiler knows: a literal, or an
    /// interpolation of literals such as reflection's `${T.name}`.
    pub(crate) fn known_text(&self, e: ExprId) -> Option<String> {
        match self.kind(e).clone() {
            ExprKind::Lit(Lit::Str(t)) => Some(t),
            ExprKind::Interp(parts) => parts
                .iter()
                .map(|p| match p {
                    InterpPart::Text(t) => Some(t.clone()),
                    InterpPart::Expr(x) => match self.kind(*x) {
                        ExprKind::Lit(Lit::Str(t)) => Some(t.clone()),
                        ExprKind::Lit(Lit::Int(i)) => Some(i.to_string()),
                        ExprKind::Lit(Lit::Bool(b)) => Some(b.to_string()),
                        _ => None,
                    },
                })
                .collect::<Option<Vec<String>>>()
                .map(|v| v.concat()),
            _ => None,
        }
    }

    /// Whether this body is an expansion of an annotation's check (13.9).
    pub(crate) fn in_check(&self) -> bool {
        self.cx.reflect.expansions.get(&self.func).is_some_and(|x| self.cx.check_templates.contains(&x.template))
    }

    fn error_help(&mut self, range: TextRange, message: impl Into<String>, help: impl Into<String>) {
        self.cx.error(self.file, range, message, Some(help.into()));
    }

    fn not_yet(&mut self, range: TextRange, what: &str) {
        self.cx.not_yet(self.file, range, what);
    }

    fn show(&self, ty: Ty) -> String {
        self.cx.show(ty)
    }

    fn alloc(&mut self, kind: ExprKind, ty: Ty, range: TextRange) -> ExprId {
        if let ExprKind::Local(l) = kind
            && !self.lambdas.is_empty()
        {
            self.capture(l, range);
        }
        let id = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(Expr { kind, ty, span: self.span(range) });
        id
    }

    /// `l` is used here: each enclosing lambda it is outside of captures it.
    fn capture(&mut self, l: LocalId, range: TextRange) {
        let mut captured = false;
        for frame in self.lambdas.iter_mut().rev() {
            if l.0 >= frame.start {
                break;
            }
            captured = true;
            if !frame.captures.contains(&l) {
                frame.captures.push(l);
            }
        }
        if !captured {
            return;
        }
        let def = &self.body.locals[l.0 as usize];
        if def.inout {
            let name = def.name.clone();
            self.error_help(
                range,
                format!("a lambda cannot use the `inout` parameter `{name}`, which refers to the caller's variable"),
                format!("copy it into a `let` first: `let {name}Now = {name}`"),
            );
        } else if def.is_self && self.mutates {
            self.error_help(
                range,
                "a lambda cannot use `self` in a `mut fun`, which changes the value in place",
                "copy what it needs into a `let` first",
            );
        } else if def.mutable && !self.body.params.contains(&l) {
            self.body.locals[l.0 as usize].boxed = true;
        }
    }

    /// `{ params -> body }`, typed from the function type expected here.
    fn lambda(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let facts = std::mem::take(&mut self.lambda_facts);
        if let Some((kind, row, whole)) = self.sql_lambda_target(expect) {
            return self.sql_lambda(node, kind, row, whole);
        }
        if let Some(e) = self.lambda_as_trait(node, expect) {
            return e;
        }
        let range = node.text_range();
        let want = expect.hint().map(|t| self.cx.hir.inner(t).unwrap_or(t));
        // `shared` and the effects it is held to (chapter 34).
        let marks = want.map(|t| self.cx.hir.fn_marks(t)).unwrap_or_default();
        let shared = marks.shared;
        let want = want.and_then(|t| self.cx.hir.fn_of(t).map(|(p, r)| (p.to_vec(), r)));
        let open = self.open_inf.take();
        let unknown = |hir: &crate::Hir, t: Ty| open.as_ref().is_some_and(|inf| inf.open(hir, t));
        // A `Result` of which only a part is known yet, such as the
        // `Result<U, E>` of `r.andThen { ... }` with `E` known: a hint for
        // the body, so that `Ok(x)` there gets its `E`. Only for `Result`:
        // the variants are what read such a hint.
        let partial = match (&want, &open) {
            (Some((_, r)), Some(inf)) if unknown(&self.cx.hir, *r) && self.cx.hir.result_of(*r).is_some() => {
                let known = inf.known_part(&mut self.cx.hir, *r);
                (known != Ty::Error).then_some(known)
            }
            _ => None,
        };
        let want = want.map(|(p, r)| {
            let p: Vec<Option<Ty>> = p.into_iter().map(|t| (!unknown(&self.cx.hir, t)).then_some(t)).collect();
            (p, (!unknown(&self.cx.hir, r)).then_some(r))
        });
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let written: Vec<SyntaxNode> = child(node, LAMBDA_PARAMS)
            .map(|ps| ps.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
            .unwrap_or_default();
        let mut params = Vec::new();
        let mut taken_apart: Vec<(SyntaxNode, Ty, LocalId)> = Vec::new();
        let mut ok = true;
        if written.is_empty() && want.as_ref().is_some_and(|(p, _)| p.len() == 1) {
            let Some(ty) = want.as_ref().unwrap().0[0] else {
                self.error_help(
                    range,
                    "the type of `it` is not known here",
                    "name the parameter with its type: `{ x: Type -> ... }`",
                );
                return self.error_expr(range);
            };
            // The block of `seq { ... }` names its emitter for `yield`.
            let name = if std::mem::take(&mut self.seq_block) { "__yield" } else { "it" };
            params.push(self.add_local(name.into(), ty, false, false));
        } else {
            if let Some((wp, _)) = &want
                && wp.len() != written.len()
            {
                let n = wp.len();
                self.error(
                    range,
                    format!(
                        "this lambda takes {} parameter{}, and {n} {} expected",
                        written.len(),
                        if written.len() == 1 { "" } else { "s" },
                        if n == 1 { "is" } else { "are" }
                    ),
                );
                ok = false;
            }
            for (i, p) in written.iter().enumerate() {
                let Some(name) = p.children().find(|n| n.kind() == BIND_PAT).and_then(|b| name_of(&b)) else {
                    // `{ (a, b) -> ... }`: a parameter of its own, taken
                    // apart before the body (3.1).
                    let Some(pat) = p.children().find(|n| !crate::collect::is_type_node(n.kind())) else {
                        ok = false;
                        continue;
                    };
                    let mut whole = Within::default();
                    let ty = match p.children().find(|n| crate::collect::is_type_node(n.kind())) {
                        Some(t) => self.written_whole(&t, &mut whole),
                        None => match want.as_ref().and_then(|(wp, _)| wp.get(i).copied().flatten()) {
                            Some(t) => t,
                            None if !ok => Ty::Error,
                            None => {
                                self.error_help(
                                    pat.text_range(),
                                    "the type of this parameter is not known here",
                                    "pass the lambda where a function type is expected, or name the parameter with its type: `{ p: (Int, Int) -> p.0 }`",
                                );
                                ok = false;
                                Ty::Error
                            }
                        },
                    };
                    let l = self.add_local(format!("__arg{i}"), ty, false, false);
                    self.keeps(l, whole);
                    params.push(l);
                    taken_apart.push((pat, ty, l));
                    continue;
                };
                let mut whole = Within::default();
                let ty = match p.children().find(|n| crate::collect::is_type_node(n.kind())) {
                    Some(t) => self.written_whole(&t, &mut whole),
                    None => match want.as_ref().and_then(|(wp, _)| wp.get(i).copied().flatten()) {
                        Some(t) => t,
                        // Reported above: the lambda has too many parameters.
                        None if !ok => Ty::Error,
                        None => {
                            self.error_help(
                                name.1,
                                format!("the type of `{}` is not known here", name.0),
                                format!("write it: `{{ {}: Type -> ... }}`", name.0),
                            );
                            ok = false;
                            Ty::Error
                        }
                    },
                };
                let l = self.add_local(name.0, ty, false, false);
                self.body.locals[l.0 as usize].def = Some(name.1);
                self.keeps(l, whole);
                params.push(l);
            }
        }
        for (l, t) in params.iter().zip(facts) {
            self.tag(*l, t);
        }
        let want_ret = want.as_ref().and_then(|(_, r)| *r);
        let outer_ret = self.ret.replace(want_ret.unwrap_or(Ty::Error));
        let outer_exits = std::mem::replace(&mut self.exits, want_ret.is_none().then(Vec::new));
        let outer_loops = std::mem::take(&mut self.loops);
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let mut parts = Vec::new();
        for (pat, ty, l) in std::mem::take(&mut taken_apart) {
            // With an unknown type the names are still bound, as errors.
            parts.extend(self.let_pattern(&pat, ty, l, false));
        }
        let body = match want_ret {
            Some(Ty::Unit) => self.block(node, Expect::Discard),
            Some(r) => self.block(node, Expect::Ty(r)),
            None => match partial {
                Some(h) => self.block(node, Expect::Hint(h)),
                None => self.block(node, Expect::Infer),
            },
        };
        let body = if parts.is_empty() {
            body
        } else {
            let bt = self.ty(body);
            self.alloc(ExprKind::Block { stmts: parts, tail: Some(body) }, bt, range)
        };
        if params.is_empty() {
            self.tell_all(body);
        }
        let frame = self.lambdas.pop().unwrap();
        self.loops = outer_loops;
        self.ret = outer_ret;
        let exits = std::mem::replace(&mut self.exits, outer_exits).unwrap_or_default();
        self.scopes.pop();
        let ret = match want_ret {
            Some(r) => r,
            None => self.leave_lambda(body, exits, "lambda"),
        };
        let ptys: Vec<Ty> = params.iter().map(|p| self.body.locals[p.0 as usize].ty).collect();
        if !ok || ptys.contains(&Ty::Error) {
            return self.error_expr(range);
        }
        if shared {
            self.check_shared_captures(&frame.captures, range);
        }
        let ty = self.cx.hir.fn_marked(ptys, ret, marks);
        let end = self.body.locals.len() as u32;
        self.alloc(ExprKind::Lambda { params, body, captures: frame.captures, locals: (start, end) }, ty, range)
    }

    /// A lambda of a `shared` function type may capture only what is safe
    /// to share between fibers, and no `var` (chapter 11.5).
    fn check_shared_captures(&mut self, captures: &[LocalId], range: TextRange) {
        // The prelude's tasks hand over what they made and gave up, and its
        // concurrent stages (28.7) a sequence to the task that pulls it.
        let trusted = self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude;
        let found: Vec<(String, Ty, bool)> = captures
            .iter()
            .map(|c| &self.body.locals[c.0 as usize])
            .filter(|l| {
                l.boxed
                    || !(trusted
                        || self.cx.hir.shareable(l.ty)
                        || crate::gohandles::moves(&self.cx.hir, self.cx.pkgs.name_of(self.file), l.ty))
            })
            .map(|l| (l.name.clone(), l.ty, l.boxed))
            .collect();
        for (v, ty, boxed) in found {
            if boxed {
                self.error_help(
                    range,
                    format!("a `shared` function cannot capture the `var` `{v}`"),
                    "copy it to a `let`, or keep it in a `shared class`",
                );
            } else {
                let shown = self.show(ty);
                self.error_help(
                    range,
                    format!("a `shared` function can capture only what is safe to share between fibers, and `{v}` is a `{shown}`"),
                    self.cx.hir.share_help(ty, "make the class a `shared class`, or pass what it needs as a parameter"),
                );
            }
        }
    }

    /// `waitUntil { condition }`: inside a method of a `shared class`,
    /// releases the object's lock and parks until the condition holds.
    fn wait_until(&mut self, exprs: &[SyntaxNode], range: TextRange) -> ExprId {
        let mut exprs = exprs.to_vec();
        exprs.extend(self.extra_arg.take());
        let shared = self.self_adt.is_some_and(|a| self.cx.hir.adt(a).shared);
        let me = self.self_local.filter(|_| shared);
        if exprs.len() != 1 {
            self.error(range, "`waitUntil` takes one argument: the condition, as a lambda");
        }
        let cond_ty = self.cx.hir.fn_(Vec::new(), Ty::Bool);
        let cond: Vec<ExprId> = exprs.iter().map(|e| self.expr(e, Expect::Ty(cond_ty))).collect();
        let Some(me) = me else {
            self.error_help(
                range,
                "`waitUntil` waits inside a method of a `shared class`, whose methods wake it",
                "use a `Channel`, or move this into a method of a `shared class`",
            );
            return self.error_expr(range);
        };
        if exprs.len() != 1 {
            return self.error_expr(range);
        }
        let self_ty = self.body.locals[me.0 as usize].ty;
        let recv = self.alloc(ExprKind::Local(me), self_ty, range);
        self.alloc(ExprKind::Builtin(Builtin::WaitUntil, vec![recv, cond[0]]), Ty::Unit, range)
    }

    /// `async { ... }`: a fiber running the block, as a `Task<T>`.
    fn async_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let (Some(block), Some(task)) = (child(node, BLOCK), self.cx.hir.task) else { return self.error_expr(range) };
        let want = expect.hint().and_then(|t| match self.cx.hir.adt_of(t) {
            Some((a, args)) if a == task => Some(args[0]),
            _ => None,
        });
        let lambda_expect = match want {
            Some(t) => {
                let f = self.cx.hir.fn_(Vec::new(), t);
                Expect::Ty(f)
            }
            None => Expect::Infer,
        };
        let f = self.lambda(&block, lambda_expect);
        if let ExprKind::Lambda { captures, .. } = self.kind(f) {
            let captures = captures.clone();
            // The prelude's `deterministic` hands a thread's own fiber's
            // block to a task it awaits at once: the block stays confined.
            let trusted = self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude;
            let unsafe_: Vec<(String, Ty)> = captures
                .iter()
                .map(|c| &self.body.locals[c.0 as usize])
                .filter(|l| !trusted && !l.boxed && !self.cx.hir.shareable(l.ty))
                .map(|l| (l.name.clone(), l.ty))
                .collect();
            for (v, ty) in unsafe_ {
                let shown = self.show(ty);
                self.error_help(
                    range,
                    format!(
                        "an `async` block can use only what is safe to share between fibers, and `{v}` is a `{shown}`"
                    ),
                    self.cx
                        .hir
                        .share_help(ty, "make the class a `shared class`, or give the task a value with what it needs"),
                );
            }
            let vars: Vec<String> = captures
                .iter()
                .filter(|c| self.body.locals[c.0 as usize].boxed)
                .map(|c| self.body.locals[c.0 as usize].name.clone())
                .collect();
            for v in vars {
                self.error_help(
                    range,
                    format!("an `async` block cannot capture the `var` `{v}`: two fibers would change it at once"),
                    format!("copy it into a `let` first: `let {v}Now = {v}`"),
                );
            }
        }
        let ret = match self.cx.hir.fn_of(self.ty(f)) {
            Some((_, r)) => r,
            None => return self.error_expr(range),
        };
        let ty = self.cx.hir.app(task, vec![ret]);
        self.alloc(ExprKind::Async(f), ty, range)
    }

    /// `seq { ... }` (chapter 8.6): the block, given an emitter that
    /// `yield(x)` sends to, becomes the producer of a `Seq<T>`; under an
    /// expected `Seq<T, E>` it is a `trySeq` block whose value is a
    /// `Result<Unit, E>`, so `?` in it ends the sequence with the error.
    fn seq_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(block) = child(node, BLOCK) else { return self.error_expr(range) };
        let (Some(Item::Adt(seq)), Some(Item::Adt(emitter))) =
            (self.cx.prelude_item("Seq"), self.cx.prelude_item("Emitter"))
        else {
            return self.error_expr(range);
        };
        let want = expect.hint().and_then(|t| match self.cx.hir.adt_of(t) {
            Some((a, args)) if a == seq && args.len() == 2 => Some((args[0], args[1])),
            _ => None,
        });
        // Without a written type, the elements have the type of the
        // values the block yields.
        let Some((item, error)) = want.or_else(|| self.seq_item(&block, emitter)) else {
            self.error_help(
                range,
                "the type of the elements of this `seq` block is not known here",
                "yield a value in it, or write the type of the sequence: `let s: Seq<Int> = seq { ... }`",
            );
            return self.error_expr(range);
        };
        let fallible = error != Ty::Never;
        let emitter_ty = self.cx.hir.app(emitter, vec![item, error]);
        let body_ret = if fallible {
            let Some(result) = self.cx.hir.result else { return self.error_expr(range) };
            self.cx.hir.app(result, vec![Ty::Unit, error])
        } else {
            Ty::Unit
        };
        let fn_ty = self.cx.hir.fn_(vec![emitter_ty], body_ret);
        self.seq_block = true;
        self.ok_tail = fallible;
        let f = self.lambda(&block, Expect::Ty(fn_ty));
        self.seq_block = false;
        self.ok_tail = false;
        if let ExprKind::Lambda { captures, .. } = self.kind(f) {
            let captures = captures.clone();
            for c in captures {
                let local = self.body.locals[c.0 as usize].clone();
                if local.boxed {
                    self.error_help(
                        range,
                        format!(
                            "a `seq` block cannot capture the `var` `{}`: its producer runs beside the consumer",
                            local.name
                        ),
                        format!("copy it into a `let` first: `let {}Now = {}`", local.name, local.name),
                    );
                } else if !self.cx.hir.shareable(local.ty) {
                    let shown = self.show(local.ty);
                    self.error_help(
                        range,
                        format!(
                            "a `seq` block can use only what is safe to share between fibers, and `{}` is a `{shown}`",
                            local.name
                        ),
                        self.cx.hir.share_help(
                            local.ty,
                            "make the class a `shared class`, or pass the block a value with what it needs",
                        ),
                    );
                }
            }
            // The producer's task and the consumer both hold the block, so
            // its counts change atomically, as those of any lambda given to
            // a `shared` parameter (chapter 11.5). Typed so only here: its
            // captures were checked above, with messages of their own.
            self.body.exprs[f.0 as usize].ty = self.cx.hir.fn_shared(vec![emitter_ty], body_ret, true);
        }
        let name = if fallible { "__trySeqBlock" } else { "__seqBlock" };
        let Some(Item::Func(make)) = self.cx.prelude_item(name) else { return self.error_expr(range) };
        let targs = if fallible { vec![item, error] } else { vec![item] };
        let ty = self.cx.hir.app(seq, vec![item, error]);
        let kind = match self.expand(make, &targs, range) {
            Some(Some(x)) => {
                ExprKind::Call { func: x, receiver: None, args: vec![(0, f)], defaults: Vec::new(), targs: Vec::new() }
            }
            Some(None) => return self.error_expr(range),
            None => ExprKind::Call { func: make, receiver: None, args: vec![(0, f)], defaults: Vec::new(), targs },
        };
        self.alloc(kind, ty, range)
    }

    /// The type of a `seq { ... }` block written without one: the block is
    /// checked once, its errors put aside, to learn the types of the values
    /// it yields and of the errors its `?`s return. The elements have the
    /// type they all fit, and so has the error, `Never` without a `?`.
    /// `None` when it yields nothing.
    fn seq_item(&mut self, block: &SyntaxNode, emitter: AdtId) -> Option<(Ty, Ty)> {
        let result = self.cx.hir.result?;
        let (diags, warnings) = (self.cx.diags.len(), self.cx.hir.warnings.len());
        let (deferred, roots) = (self.deferred.len(), self.inout_roots.len());
        let outer = self.yields.replace((Vec::new(), Vec::new()));
        let probe = self.cx.hir.app(emitter, vec![Ty::Error, Ty::Error]);
        let ret = self.cx.hir.app(result, vec![Ty::Unit, Ty::Error]);
        let fn_ty = self.cx.hir.fn_(vec![probe], ret);
        self.seq_block = true;
        self.ok_tail = true;
        self.lambda(block, Expect::Ty(fn_ty));
        self.seq_block = false;
        self.ok_tail = false;
        let (items, errors) = std::mem::replace(&mut self.yields, outer).unwrap_or_default();
        self.cx.diags.truncate(diags);
        self.cx.hir.warnings.truncate(warnings);
        self.deferred.truncate(deferred);
        self.inout_roots.truncate(roots);
        let item = self.fitting(items)?;
        let error = self.fitting(errors).unwrap_or(Ty::Never);
        Some((item, error))
    }

    /// The type all of `tys` fit, leaving out errors.
    fn fitting(&mut self, tys: Vec<Ty>) -> Option<Ty> {
        let mut out = None;
        for t in tys.into_iter().filter(|&t| t != Ty::Error) {
            out = Some(match out {
                None => t,
                Some(o) => self.lub(o, t).unwrap_or(o),
            });
        }
        out
    }

    /// `await task`: waits for the task and gives its result.
    fn await_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(inner) = node.children().next() else { return self.error_expr(range) };
        let hint = match (expect.hint(), self.cx.hir.task) {
            (Some(t), Some(task)) => Expect::Hint(self.cx.hir.app(task, vec![t])),
            _ => Expect::Infer,
        };
        let e = self.expr(&inner, hint);
        let ty = self.ty(e);
        match self.cx.hir.adt_of(ty) {
            Some((a, args)) if Some(a) == self.cx.hir.task => {
                let t = args[0];
                self.alloc(ExprKind::Await(e), t, range)
            }
            _ => {
                if ty != Ty::Error {
                    let shown = self.show(ty);
                    self.error_help(
                        inner.text_range(),
                        format!("`await` waits for a `Task`, not a value of type `{shown}`"),
                        "start one with `async { ... }`",
                    );
                }
                self.error_expr(range)
            }
        }
    }

    /// `250ms`: a `Duration`.
    fn duration(&mut self, node: &SyntaxNode, range: TextRange) -> ExprId {
        let text = node.text().to_string();
        let split = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
        let (digits, unit) = text.split_at(split);
        let scale: i128 = match unit {
            "ns" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            "s" => 1_000_000_000,
            "min" => 60_000_000_000,
            "h" => 3_600_000_000_000,
            "d" => 86_400_000_000_000,
            _ => 0,
        };
        let Some(adt) = self.cx.hir.duration else { return self.error_expr(range) };
        let nanos = digits.replace('_', "").parse::<i128>().ok().map(|v| v * scale).filter(|v| *v <= i64::MAX as i128);
        let Some(nanos) = nanos.filter(|_| scale > 0) else {
            self.error(range, "this duration does not fit in 64-bit nanoseconds (about 292 years)");
            return self.error_expr(range);
        };
        let lit = self.alloc(ExprKind::Lit(Lit::Int(nanos)), Ty::Int(IntTy::I64), range);
        self.alloc(ExprKind::New { adt, fields: vec![lit] }, Ty::Adt(adt), range)
    }

    /// `{ ... }` without `->` is a lambda where a value of a function type
    /// is expected, and a block anywhere else (chapter 3.6).
    fn block_is_lambda(&self, node: &SyntaxNode, expect: Expect) -> bool {
        let in_expr = node.parent().is_some_and(|p| {
            matches!(
                p.kind(),
                ARG | CALL_EXPR
                    | RETURN_EXPR
                    | LOCAL_DECL
                    | ASSIGN_STMT
                    | PAREN_EXPR
                    | LIST_EXPR
                    | MAP_ENTRY
                    | BIN_EXPR
                    | FIELD
                    | PARAM
                    | BODY_FIELD
                    | LET_DECL
                    | CONST_DECL
            )
        });
        in_expr
            && expect.hint().is_some_and(|t| {
                let t = self.cx.hir.inner(t).unwrap_or(t);
                self.cx.hir.fn_of(t).is_some()
            })
    }

    /// `f(args)` where `f` is a value of a function type.
    /// Whether `ty` is a C function pointer, `@Convention(C) (A) -> R`.
    fn is_c_fn(&self, ty: Ty) -> bool {
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.cx.hir.cfn)
    }

    fn call_value(&mut self, callee: ExprId, args: &[ast::Arg], range: TextRange) -> ExprId {
        let mut fty = self.ty(callee);
        // A C function pointer (chapter 15.2).
        let c_fn = |me: &Self, t: Ty| me.cx.hir.adt_of(t).filter(|(a, _)| Some(*a) == me.cx.hir.cfn).map(|(_, x)| x[0]);
        let mut c = false;
        if let Some(f) = c_fn(self, fty) {
            self.needs_unsafe("a C function pointer is called", range);
            (fty, c) = (f, true);
        } else if let Some(inner) = self.cx.hir.inner(fty)
            && c_fn(self, inner).is_some()
        {
            let range = self.range(callee);
            self.error_help(range, "this C function pointer may be null", "check it first: `if f != null { ... }`");
            return self.error_expr(range);
        }
        let (params, ret) = match self.cx.hir.fn_of(fty) {
            Some((p, r)) => (p.to_vec(), r),
            None => return self.error_expr(range),
        };
        let mut exprs: Vec<SyntaxNode> = args.iter().filter_map(|a| a.expr()).collect();
        exprs.extend(self.extra_arg.take());
        if args.iter().any(|a| a.name().is_some() || a.is_spread()) {
            self.error(range, "a function value takes its arguments by position");
        }
        if exprs.len() != params.len() {
            let n = params.len();
            self.error(
                range,
                format!(
                    "this function takes {n} argument{}, and {} {} given",
                    if n == 1 { "" } else { "s" },
                    exprs.len(),
                    if exprs.len() == 1 { "is" } else { "are" }
                ),
            );
            for e in &exprs {
                self.expr(e, Expect::Infer);
            }
            return self.error_expr(range);
        }
        let args: Vec<ExprId> = exprs.iter().zip(params).map(|(e, p)| self.expr(e, Expect::Ty(p))).collect();
        if c {
            return self.alloc(ExprKind::CallC { callee, args }, ret, range);
        }
        self.alloc(ExprKind::CallValue { callee, args }, ret, range)
    }

    fn error_expr(&mut self, range: TextRange) -> ExprId {
        self.alloc(ExprKind::Error, Ty::Error, range)
    }

    fn ty(&self, e: ExprId) -> Ty {
        self.body.exprs[e.0 as usize].ty
    }

    fn kind(&self, e: ExprId) -> &ExprKind {
        &self.body.exprs[e.0 as usize].kind
    }

    fn range(&self, e: ExprId) -> TextRange {
        self.body.exprs[e.0 as usize].span.range
    }

    /// The variable a `for` loop binds, declared where its name is written.
    fn loop_var(&mut self, name: String, ty: Ty) -> LocalId {
        let l = self.add_local(name, ty, false, false);
        self.body.locals[l.0 as usize].def = self.for_name.take();
        if let Some(t) = self.for_facts.take() {
            self.tag(l, t);
        }
        l
    }

    fn add_local(&mut self, name: String, ty: Ty, mutable: bool, is_self: bool) -> LocalId {
        let id = LocalId(self.body.locals.len() as u32);
        self.body.locals.push(LocalDef {
            name: name.clone(),
            ty,
            mutable,
            is_self,
            boxed: false,
            inout: false,
            def: None,
        });
        if !is_self {
            self.scopes.add(name, id);
        }
        id
    }

    /// A local the compiler introduces; it has no name in scope.
    fn temp(&mut self, ty: Ty) -> LocalId {
        let id = LocalId(self.body.locals.len() as u32);
        self.body.locals.push(LocalDef {
            name: "<temp>".into(),
            ty,
            mutable: false,
            is_self: false,
            boxed: false,
            inout: false,
            def: None,
        });
        id
    }

    fn lookup_local(&self, name: &str) -> Option<LocalId> {
        self.scopes.lookup(name)
    }

    fn member(&self, name: &str) -> Option<Member> {
        if let Some(t) = self.self_trait {
            // Its own members, then those of the traits it extends, which
            // are bounds of its `Self`.
            let self_param = self.cx.hir.trait_def(t).self_param;
            let Some((f, getter)) = self.bound_member(self_param, name) else {
                return self.trait_static(t, name, true).map(|(f, _)| Member::StaticGetter(f));
            };
            return Some(if getter && self.is_static_member(f) {
                Member::StaticGetter(f)
            } else if getter {
                Member::Getter(f)
            } else if self.is_static_member(f) {
                Member::Static(f)
            } else {
                Member::Method(f)
            });
        }
        self.cx.members[self.self_adt?.0 as usize].get(name).copied()
    }

    /// A `static const` or `static lazy let` of a trait (5.2), or of a
    /// trait it extends, where it is not private. `own`: read inside the
    /// trait, where its private ones are seen too.
    fn trait_static(&self, t: TraitId, name: &str, own: bool) -> Option<(FuncId, bool)> {
        self.trait_static_within(t, name, own, 0)
    }

    fn trait_static_within(&self, t: TraitId, name: &str, own: bool, depth: u32) -> Option<(FuncId, bool)> {
        if let Some(&(f, public)) = self.cx.trait_statics.get(&(t, name.to_string()))
            && (public || own)
        {
            return Some((f, public));
        }
        if depth >= Self::NESTED_TYPE_DEPTH {
            return None;
        }
        let supers: Vec<TraitId> = self.cx.hir.trait_def(t).supers.iter().map(|s| s.trait_).collect();
        supers.into_iter().find_map(|s| self.trait_static_within(s, name, false, depth + 1))
    }

    /// `Trait` as the base of `Trait.NAME`: a name of a trait that no local
    /// or member hides.
    fn trait_base(&self, base: &SyntaxNode) -> Option<TraitId> {
        if base.kind() != PATH_EXPR {
            return None;
        }
        let name = base.text().to_string();
        if self.lookup_local(&name).is_some() || self.member(&name).is_some() {
            return None;
        }
        match self.cx.lookup_scoped(self.file, &name, self.self_adt) {
            Some(Item::Trait(t)) => Some(t),
            _ => None,
        }
    }

    /// The trait arguments with which `ty` implements `trait_`: from the
    /// bounds of a type parameter, or from the type's declaration.
    fn trait_args(&mut self, ty: Ty, trait_: TraitId) -> Option<Vec<Ty>> {
        if let Some(tr) = self.cx.hir.dyn_of(ty).cloned() {
            return self.cx.hir.with_supers(&tr, None).into_iter().find(|t| t.trait_ == trait_).map(|t| t.args);
        }
        match ty {
            Ty::Param(p) => {
                self.cx.hir.params[p.0 as usize].bounds.iter().find(|b| b.trait_ == trait_).map(|b| b.args.clone())
            }
            _ => self.cx.hir.impl_of(ty, trait_).map(|(_, args)| args),
        }
    }

    fn implements(&mut self, ty: Ty, tr: &TraitRef) -> bool {
        let generated = [self.cx.hir.eq_trait, self.cx.hir.hash_trait].contains(&Some(tr.trait_));
        ty == Ty::Error
            || Some(tr.trait_) == self.cx.hir.anything
            || tr.args.contains(&Ty::Error)
            || self.trait_args(ty, tr.trait_).as_ref() == Some(&tr.args)
            || (generated && self.cx.hir.derives_eq(ty))
            || (Some(tr.trait_) == self.cx.hir.show_trait && self.showable(ty))
            || (Some(tr.trait_) == self.cx.hir.ord_trait && self.has_order(ty))
            || self.cx.hir.primitive_operator(ty, tr).is_some()
            || (Some(tr.trait_) == self.cx.hir.c_layout_trait && crate::foreign::crosses(self.cx, ty))
    }

    fn show_trait(&self, tr: &TraitRef) -> String {
        let name = self.cx.hir.trait_def(tr.trait_).name.clone();
        if tr.args.is_empty() {
            return name;
        }
        let args: Vec<String> = tr.args.iter().map(|a| self.show(*a)).collect();
        format!("{name}<{}>", args.join(", "))
    }

    /// Whether `f` is a trait's `mut fun`.
    fn trait_member_mutates(&self, f: FuncId) -> bool {
        match self.cx.hir.funcs[f.0 as usize].kind {
            FuncKind::Trait { trait_, index } => {
                self.cx.hir.trait_def(trait_).members.get(index).is_some_and(|m| m.mutates)
            }
            _ => false,
        }
    }

    /// Whether `f` is a trait's `static fun` (chapter 5.2).
    fn is_static_member(&self, f: FuncId) -> bool {
        match self.cx.hir.funcs[f.0 as usize].kind {
            FuncKind::Trait { trait_, index } => {
                self.cx.hir.trait_def(trait_).members.get(index).is_some_and(|m| m.is_static)
            }
            _ => false,
        }
    }

    /// The type arguments of a call of a trait's static function `f` on
    /// the type `on`: the trait's arguments for `on`, then `on` as `Self`;
    /// none for a function of a type.
    fn static_targs(&mut self, f: FuncId, on: Ty) -> Option<Vec<Ty>> {
        let FuncKind::Trait { trait_, .. } = self.cx.hir.funcs[f.0 as usize].kind else { return None };
        let mut targs = self.trait_args(on, trait_).unwrap_or_default();
        targs.push(on);
        Some(targs)
    }

    /// The type parameter (or a trait's `Self`) that `base` names, for
    /// `T.parse(s)`.
    fn type_param_base(&self, base: &SyntaxNode) -> Option<ParamId> {
        if base.kind() != PATH_EXPR {
            return None;
        }
        let name = base.text().to_string();
        if self.lookup_local(&name).is_some() || self.member(&name).is_some() {
            return None;
        }
        if name == "Self"
            && let Some(t) = self.self_trait
        {
            return Some(self.cx.hir.trait_def(t).self_param);
        }
        self.cx
            .scope
            .iter()
            .rev()
            .copied()
            .find(|p| self.cx.hir.params[p.0 as usize].name == name && !self.cx.hir.params[p.0 as usize].size)
    }

    /// `T.name(args)` on a type parameter: a static function of one of
    /// its bounds (chapter 5.2).
    fn param_static_call(
        &mut self,
        p: ParamId,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        match self.bound_member(p, name) {
            Some((f, false)) if self.is_static_member(f) => {
                self.type_targs = self.static_targs(f, self.bound_param(p));
                self.finish_call(f, None, args, range, expect)
            }
            Some(_) => {
                let pname = self.cx.hir.params[p.0 as usize].name.clone();
                self.error_help(
                    name_range,
                    format!("`{name}` belongs to each `{pname}`, not to the type"),
                    format!("call it on an instance: `x.{name}(...)`"),
                );
                self.error_expr(range)
            }
            None => {
                self.unknown_param_member(p, name, name_range);
                self.error_expr(range)
            }
        }
    }

    /// A member of a type parameter, found through its bounds.
    fn bound_member(&self, p: ParamId, name: &str) -> Option<(FuncId, bool)> {
        self.cx.hir.params[p.0 as usize].bounds.iter().find_map(|b| {
            let m = self.cx.hir.trait_def(b.trait_).members.iter().find(|m| m.name == name)?;
            Some((m.func, m.getter))
        })
    }

    /// `x.copy(field = v, ...)` on a value or a `@Data` class: a call of
    /// the constructor with the other header fields read from `x`, so
    /// `init` blocks and guards run (chapter 4.8).
    fn copy_call(
        &mut self,
        recv: ExprId,
        adt: AdtId,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
    ) -> ExprId {
        let ty = self.ty(recv);
        let def = self.cx.hir.adts[adt.0 as usize].clone();
        let ctor = def.ctor;
        if self.cx.read_only.contains(&adt) && self.self_adt != Some(adt) && !self.tests_see(adt) {
            self.error_help(
                name_range,
                format!("`copy` makes a new `{}` with its constructor, which is private to it", def.name),
                "use one of its static functions",
            );
        }
        let subst = self.cx.hir.adt_subst(ty);
        let declared = self.cx.hir.funcs[ctor.0 as usize].params.clone();
        let params: Vec<(String, Ty)> =
            declared.iter().map(|p| (p.name.clone(), self.cx.hir.subst(p.ty, &subst))).collect();
        let mut given: Vec<Option<ExprId>> = vec![None; params.len()];
        let mut ok = true;
        for a in args {
            let Some(expr) = a.expr() else { continue };
            let Some(n) = a.name() else {
                self.error_help(
                    a.syntax().text_range(),
                    "`copy` takes the fields to change by name",
                    format!("write `x.copy({} = ...)`", params.first().map_or("field", |p| p.0.as_str())),
                );
                self.expr(&expr, Expect::Infer);
                ok = false;
                continue;
            };
            let text = n.syntax().text().to_string();
            let Some(i) = params.iter().position(|p| p.0 == text) else {
                let help = closest(&text, params.iter().map(|p| p.0.as_str())).map(|s| format!("did you mean `{s}`?"));
                self.cx.error(
                    self.file,
                    n.syntax().text_range(),
                    format!("`{}` has no field `{text}` to copy", def.name),
                    help,
                );
                self.expr(&expr, Expect::Infer);
                ok = false;
                continue;
            };
            if given[i].is_some() {
                self.error(a.syntax().text_range(), format!("`{text}` is given twice"));
                ok = false;
            }
            given[i] = Some(self.expr(&expr, Expect::Ty(params[i].1)));
        }
        if !ok {
            return self.error_expr(range);
        }
        let tmp = self.temp(ty);
        let mut call_args = Vec::new();
        let new: Vec<(usize, ExprId)> = given.iter().enumerate().filter_map(|(i, g)| Some((i, (*g)?))).collect();
        for (i, g) in given.into_iter().enumerate() {
            let e = match g {
                Some(e) => e,
                None => {
                    let base = self.alloc(ExprKind::Local(tmp), ty, range);
                    self.alloc(ExprKind::Field { base, index: i }, params[i].1, range)
                }
            };
            call_args.push((i, e));
        }
        let targs = self.cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default();
        let call = self.alloc(
            ExprKind::Call { func: ctor, receiver: None, args: call_args, defaults: Vec::new(), targs },
            ty,
            range,
        );
        self.hold_parts(call);
        let whole = self.alloc(
            ExprKind::Block { stmts: vec![Stmt::Let { local: tmp, init: Some(recv) }], tail: Some(call) },
            ty,
            range,
        );
        self.tag_copy(whole, recv, adt, &new);
        whole
    }

    /// `show()` and `hash()` on a type that has them generated, not
    /// declared: primitives, strings, and type parameters (chapter 2.14).
    fn generated_member(&mut self, recv: ExprId, name: &str) -> Option<FuncId> {
        let ty = self.ty(recv);
        if matches!(ty, Ty::Error | Ty::Nullable(_) | Ty::Null) || self.cx.hir.dyn_of(ty).is_some() {
            return None;
        }
        if let Some((adt, _)) = self.cx.hir.adt_of(ty)
            && self.cx.members[adt.0 as usize].contains_key(name)
        {
            return None;
        }
        if let Ty::Param(p) = ty
            && self.bound_member(p, name).is_some()
        {
            return None;
        }
        for t in [self.cx.hir.show_trait, self.cx.hir.hash_trait, self.cx.hir.ord_trait].into_iter().flatten() {
            let Some(m) = self.cx.hir.trait_def(t).members.iter().find(|m| m.name == name && !m.getter) else {
                continue;
            };
            let func = m.func;
            if self.implements(ty, &TraitRef { trait_: t, args: Vec::new() }) {
                return Some(func);
            }
        }
        // A trait implemented for a built-in type in an `extend` block: its
        // member, resolved for the type when lowered.
        let found: Vec<FuncId> = self
            .cx
            .hir
            .builtin_impls
            .iter()
            .filter(|(t, _)| *t == ty)
            .filter_map(|(_, i)| {
                let def = self.cx.hir.trait_def(i.trait_ref.trait_);
                def.members.iter().find(|m| m.name == name && !m.getter && !m.is_static).map(|m| m.func)
            })
            .collect();
        found.first().copied()
    }

    /// A member of a trait type.
    fn dyn_member(&mut self, ty: Ty, name: &str) -> Option<(FuncId, bool)> {
        let tr = self.cx.hir.dyn_of(ty)?.clone();
        self.cx.hir.with_supers(&tr, None).into_iter().find_map(|t| {
            let m = self.cx.hir.trait_def(t.trait_).members.iter().find(|m| m.name == name)?;
            Some((m.func, m.getter))
        })
    }

    fn unknown_dyn_member(&mut self, ty: Ty, name: &str, range: TextRange) {
        let tr = self.cx.hir.dyn_of(ty).unwrap();
        let def = self.cx.hir.trait_def(tr.trait_);
        let help = closest(name, def.members.iter().map(|m| m.name.as_str())).map(|s| format!("did you mean `{s}`?"));
        let msg = format!("`{}` has no member `{name}`", def.name);
        self.cx.error(self.file, range, msg, help);
    }

    fn unknown_param_member(&mut self, p: ParamId, name: &str, range: TextRange) {
        let pname = self.cx.hir.params[p.0 as usize].name.clone();
        let msg = format!("`{pname}` has no member `{name}`");
        if self.cx.hir.params[p.0 as usize].bounds.is_empty() {
            self.error_help(
                range,
                msg,
                format!("`{pname}` can be any type; a bound names a trait that has `{name}`: `<{pname}: Trait>`"),
            );
        } else {
            self.error(range, msg);
        }
    }

    fn ret_of(&mut self, func: FuncId, range: TextRange) -> Ty {
        note_read(self.cx, func);
        let i = func.0 as usize;
        match self.cx.ret_state[i] {
            RetState::Known => self.cx.hir.funcs[i].ret,
            RetState::Infer => {
                ensure_body(self.cx, func);
                self.cx.hir.funcs[i].ret
            }
            RetState::Inferring => {
                let name = self.cx.hir.funcs[i].name.clone();
                self.error_help(
                    range,
                    format!("the result type of `{name}` depends on itself"),
                    format!("write it: `fun {name}(...): Type = ...`"),
                );
                Ty::Error
            }
        }
    }

    /// The type `adt` the body belongs to: in the expansion of a reflective
    /// function, with its parameters filled in.
    fn own_ty(&mut self, adt: AdtId) -> Ty {
        let own = self.cx.hir.self_ty(adt);
        self.expanded(own)
    }

    /// The type of a field of the type the body belongs to, the same way.
    fn own_field_ty(&mut self, adt: AdtId, index: usize) -> Ty {
        let ty = self.field_ty(adt, index);
        self.expanded(ty)
    }

    /// `ty` with the types the function being checked is expanded for.
    fn expanded(&mut self, ty: Ty) -> Ty {
        match self.cx.reflect.expansions.get(&self.func).map(|x| x.bindings.clone()) {
            Some(b) => self.cx.hir.subst(ty, &b),
            None => ty,
        }
    }

    /// The type that has the trait's member the body is: `Self`, or the
    /// type it stands for in the expansion of a reflective default.
    fn own_self(&self, t: TraitId) -> Ty {
        self.bound_param(self.cx.hir.trait_def(t).self_param)
    }

    /// The type parameter `p`, or what it stands for in the expansion being
    /// checked (chapter 13.5).
    fn bound_param(&self, p: ParamId) -> Ty {
        self.cx.reflect.bindings.iter().find(|(q, _)| *q == p).map_or(Ty::Param(p), |(_, t)| *t)
    }

    fn field_ty(&mut self, adt: AdtId, index: usize) -> Ty {
        note_fields(self.cx, adt);
        unwritten::note_early(self.cx, self.func, adt, index);
        let ty = self.cx.hir.adts[adt.0 as usize].fields[index].ty;
        let def = &self.cx.hir.adts[adt.0 as usize];
        if ty == Ty::Error
            && index < def.inherited
            && let Some((padt, pargs)) = def.parent.and_then(|p| self.cx.hir.adt_of(p)).map(|(a, x)| (a, x.to_vec()))
        {
            // An inherited field whose type the superclass infers.
            let raw = self.field_ty(padt, index);
            let s: Vec<(ParamId, Ty)> = self.cx.hir.adts[padt.0 as usize].generics.iter().copied().zip(pargs).collect();
            let t = self.cx.hir.subst(raw, &s);
            self.cx.hir.adts[adt.0 as usize].fields[index].ty = t;
            if let Some(parent) = self.cx.hir.adts[adt.0 as usize].parent {
                unwritten::inherit_field(self.cx, adt, parent, index);
            }
            return t;
        }
        if ty == Ty::Error {
            // A body field without a written type: its constructor finds it.
            let ctor = self.cx.hir.adts[adt.0 as usize].ctor;
            if ctor.0 == u32::MAX {
                // The type of a signature: what it names is unknown, which
                // is reported where it is written.
                return ty;
            }
            if ctor != self.func {
                ensure_body(self.cx, ctor);
            }
            let def = &self.cx.hir.adts[adt.0 as usize];
            let ty = def.fields[index].ty;
            if ty == Ty::Error && self.cx.checked[ctor.0 as usize] == Progress::Running {
                let (name, adt_name) = (def.fields[index].name.clone(), def.name.clone());
                let span = self.cx.hir.funcs[ctor.0 as usize].span;
                self.cx.error(
                    span.file,
                    span.range,
                    format!("the type of the field `{name}` of `{adt_name}` depends on itself"),
                    Some(format!("write it: `let {name}: Type = ...`")),
                );
            }
            return ty;
        }
        ty
    }

    /// The type of a member of a `base_ty`, from its declared type.
    fn member_ty(&mut self, base_ty: Ty, raw: Ty) -> Ty {
        let s = self.cx.hir.adt_subst(base_ty);
        self.cx.hir.subst(raw, &s)
    }

    fn coerce(&mut self, e: ExprId, want: Ty) {
        let target = self.strip(want);
        self.never_returns(e, target);
        let got = self.ty(e);
        // A `shared` or marked function where a plain one is expected; a
        // named function, which captures nothing, where a `shared` one is,
        // and any lambda where a marked one is: the pass over the call graph
        // holds it to the marks of its type (chapter 34).
        if let (Ty::Fn(_), Ty::Fn(_)) = (got, target)
            && got != target
            && self.cx.hir.fn_with_marks(got, crate::FnMarks::default())
                == self.cx.hir.fn_with_marks(target, crate::FnMarks::default())
        {
            let (has, needs) = (self.cx.hir.fn_marks(got), self.cx.hir.fn_marks(target));
            let (written, bare) = match self.kind(e) {
                ExprKind::Lambda { captures, .. } => (true, captures.is_empty()),
                _ => (false, false),
            };
            let shares = !needs.shared || has.shared || bare;
            if shares && (written || needs.effects_within(has)) {
                if written || has.effects_within(needs) {
                    self.body.exprs[e.0 as usize].ty = target;
                } else {
                    // The value keeps the marks this place does not ask for,
                    // for the pass to see.
                    self.wrap(e, |x| ExprKind::Block { stmts: Vec::new(), tail: Some(x) }, target);
                }
                if want != target {
                    self.lift(e, want);
                }
                return;
            }
            let (g, w) = (self.show(got), self.show(target));
            let range = self.range(e);
            self.error_help(
                range,
                format!("expected `{w}`, found `{g}`"),
                if shares {
                    "a function value gets a mark such as `@NoSuspend` where a lambda or the name of a function is given to a type that has it"
                } else {
                    "a function value is `shared` when it is written as a lambda where a `shared` function is expected"
                },
            );
            return;
        }
        // Any static value is a `dyn` (chapter 2.15).
        if self.cx.hir.is_dyn(target)
            && got != target
            && got != want
            && !(got == Ty::Null && want != target)
            && !matches!(got, Ty::Error | Ty::Never)
        {
            self.to_dyn(e, got, target);
            if want != target {
                self.lift(e, want);
            }
            return;
        }
        // A subclass where its superclass is expected (chapter 5.6).
        if got != target
            && let Some((owner, _)) = self.cx.hir.adt_of(target)
            && self.cx.hir.adt_of(got).is_some_and(|(a, _)| a != owner)
            && let Some(up) = self.cx.hir.ancestor(got, owner)
            && up == target
        {
            self.wrap(e, ExprKind::Upcast, target);
            if want != target {
                self.lift(e, want);
            }
            return;
        }
        if let Some(tr) = self.cx.hir.dyn_of(target).cloned()
            && got != target
            && !matches!(got, Ty::Null | Ty::Error | Ty::Never | Ty::Nullable(_))
            && self.implements(got, &tr)
        {
            self.wrap(e, ExprKind::ToDyn, target);
            if want != target {
                self.lift(e, want);
            }
            return;
        }
        if let Ty::Nullable(_) = want {
            if got == Ty::Null {
                self.body.exprs[e.0 as usize].ty = want;
                return;
            }
            if self.liftable(got, want) {
                self.lift(e, want);
                return;
            }
        }
        if got == Ty::Null && want != Ty::Error {
            let w = self.show(want);
            let range = self.range(e);
            self.error_help(
                range,
                format!("`null` is not {}", a(w.as_str())),
                format!("declare the type `{w}?` to allow null"),
            );
            return;
        }
        if !fits(got, want) {
            let (g, w) = (self.show(got), self.show(want));
            let range = self.range(e);
            let help = match (got, want) {
                (a, b) if a.is_numeric() && b.is_numeric() => Some(format!("convert it: `{w}(...)`")),
                (a, Ty::Dyn(_)) if let Some((adt, _)) = self.cx.hir.adt_of(a) => {
                    let n = self.cx.hir.adts[adt.0 as usize].name.clone();
                    let w = w.strip_prefix("any ").unwrap_or(&w);
                    Some(format!("`{g}` does not implement `{w}`; list it after `:` where `{n}` is declared"))
                }
                (_, Ty::Str) => Some("make text from it with interpolation: \"$x\"".to_string()),
                _ => None,
            };
            match help {
                Some(h) => self.error_help(range, format!("expected `{w}`, found `{g}`"), h),
                None => self.error(range, format!("expected `{w}`, found `{g}`")),
            }
        }
    }

    /// A lambda or a named function that never returns gives a value of any
    /// type: `e` gets the result of the function type `target`.
    fn never_returns(&mut self, e: ExprId, target: Ty) {
        let got = self.ty(e);
        if let (Some((ps, Ty::Never)), Some((want, ret))) = (self.cx.hir.fn_of(got), self.cx.hir.fn_of(target))
            && ps == want
            && ret != Ty::Never
            && matches!(self.kind(e), ExprKind::Lambda { .. })
        {
            let (ps, marks) = (ps.to_vec(), self.cx.hir.fn_marks(got));
            let plain = self.cx.hir.fn_(ps, ret);
            self.body.exprs[e.0 as usize].ty = self.cx.hir.fn_with_marks(plain, marks);
        }
    }

    /// `T` of `T?`, `T??` and so on; other types as they are.
    fn strip(&self, mut ty: Ty) -> Ty {
        while let Some(t) = self.cx.hir.inner(ty) {
            ty = t;
        }
        ty
    }

    /// A `got` can become a `want` by wrapping it in nullable layers.
    fn liftable(&self, got: Ty, want: Ty) -> bool {
        let mut t = want;
        while let Some(i) = self.cx.hir.inner(t) {
            if i == got {
                return true;
            }
            t = i;
        }
        false
    }

    /// Turn `e`, a `T`, into the `T?` (or `T??`) `want`, keeping its id.
    fn lift(&mut self, e: ExprId, want: Ty) {
        let inner = self.cx.hir.inner(want).unwrap();
        if self.ty(e) != inner {
            self.lift(e, inner);
        }
        self.wrap(e, ExprKind::Lift, want);
    }

    /// Put `kind` around `e`, of type `ty`, keeping the id `e`.
    fn wrap(&mut self, e: ExprId, kind: fn(ExprId) -> ExprKind, ty: Ty) {
        let span = self.body.exprs[e.0 as usize].span;
        let moved = ExprId(self.body.exprs.len() as u32);
        let old = std::mem::replace(&mut self.body.exprs[e.0 as usize], Expr { kind: kind(moved), ty, span });
        self.body.exprs.push(old);
        self.wrapped(e, moved);
    }

    /// The expression `e` is now inside what stands in its place, as
    /// `moved`: a `?` noted for the function's `ensures` is there.
    fn wrapped(&mut self, e: ExprId, moved: ExprId) {
        if self.tries.remove(&e) {
            self.tries.insert(moved);
        }
    }

    /// The type both `a` and `b` fit: the least upper bound (chapter 25.3).
    fn lub(&mut self, a: Ty, b: Ty) -> Option<Ty> {
        Some(match (a, b) {
            _ if a == b => a,
            (Ty::Never, t) | (t, Ty::Never) => t,
            (Ty::Error, _) | (_, Ty::Error) => Ty::Error,
            (Ty::Null, t @ Ty::Nullable(_)) | (t @ Ty::Nullable(_), Ty::Null) => t,
            (Ty::Null, t) | (t, Ty::Null) if t != Ty::Unit => self.cx.hir.nullable(t),
            (t, n) | (n, t) if self.liftable(t, n) => n,
            _ => return None,
        })
    }

    /// What `cond` tells about null when it is `positive` (true) or false:
    /// the `let` locals and parameters that are then not null.
    fn facts(&self, cond: ExprId, positive: bool) -> Vec<(LocalId, Ty)> {
        match *self.kind(cond) {
            ExprKind::IsNull { value, negated } if positive == negated => match *self.kind(value) {
                ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable => {
                    self.cx.hir.inner(self.ty(value)).map(|t| vec![(l, t)]).unwrap_or_default()
                }
                _ => Vec::new(),
            },
            ExprKind::Logic(Logic::And, a, b) if positive => {
                let mut f = self.facts(a, true);
                f.extend(self.facts(b, true));
                f
            }
            ExprKind::Logic(Logic::Or, a, b) if !positive => {
                let mut f = self.facts(a, false);
                f.extend(self.facts(b, false));
                f
            }
            ExprKind::Unary(UnOp::Not, a) => self.facts(a, !positive),
            ExprKind::TypeTest { value, target, negated } if positive != negated => match *self.kind(value) {
                ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable => vec![(l, target)],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Check `node` with `facts` known.
    fn branch(&mut self, node: &SyntaxNode, facts: &[(LocalId, Ty)], expect: Expect) -> ExprId {
        let mark = self.narrow.len();
        self.narrow.extend_from_slice(facts);
        let e = self.expr(node, expect);
        self.narrow.truncate(mark);
        e
    }

    fn finish_inferred(&mut self, root: ExprId) {
        if self.ret.is_none() {
            let ty = self.ty(root);
            self.cx.hir.funcs[self.func.0 as usize].ret = ty;
        }
    }

    // ------------------------------------------------------------- bodies

    fn fun_body(&mut self, decl: &SyntaxNode) {
        self.decl = Some(decl.clone());
        let params: Vec<(String, Ty, bool, bool)> = self.cx.hir.funcs[self.func.0 as usize]
            .params
            .iter()
            .map(|p| (p.name.clone(), p.ty, p.inout, p.lazy))
            .collect();
        for (i, (name, ty, inout, lazy)) in params.into_iter().enumerate() {
            let l = self.add_local(name, ty, inout, false);
            self.body.locals[l.0 as usize].inout = inout;
            self.body.params.push(l);
            if lazy {
                self.lazy_locals.push(l);
            }
            // A parameter whose type has a condition meets it (32.3).
            if let Some(&c) = self.cx.hir.param_conds.get(&(self.func, i)) {
                self.meets(l, c);
            }
        }
        self.own_facts();
        self.required_types();
        let Some(body) = child(decl, FUN_BODY) else { return };
        // A reflective function is checked in each of its expansions only.
        // The names its body reads still use their imports, expanded or
        // not (a library may never call it itself).
        if self.cx.reflect.is_template(self.func) {
            let names: Vec<String> =
                body.descendants().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
            for (i, imp) in self.cx.pkgs.imports[self.file].iter().enumerate() {
                if names.contains(&imp.bind) {
                    self.cx.pkgs.used.borrow_mut().insert((self.file, i));
                }
            }
            return;
        }
        // `= { ... }` is an expression body: its type is inferred.
        let block = child(&body, BLOCK).filter(|_| token(&body, EQ).is_none());
        let root = if let Some(block) = block {
            let ret = self.ret.unwrap_or(Ty::Error);
            let expect = if ret == Ty::Unit { Expect::Discard } else { Expect::Ty(ret) };
            self.result_block = true;
            let root = self.block(&block, expect);
            self.result_block = false;
            if ret == Ty::Unit {
                self.hold_result(root);
            }
            root
        } else if let Some(expr) = body.children().next() {
            let root = match self.ret {
                Some(Ty::Unit) => self.expr(&expr, Expect::Discard),
                Some(t) => self.expr(&expr, Expect::Ty(t)),
                None => self.expr(&expr, Expect::Infer),
            };
            self.hold_result(root);
            self.finish_inferred(root);
            let ret = self.cx.hir.funcs[self.func.0 as usize].ret;
            let is_main = self.cx.hir.entry.is_some_and(|e| {
                e == self.func
                    || (self.cx.hir.funcs[e.0 as usize].name == "__entry"
                        && self.cx.hir.funcs[self.func.0 as usize].name == "main"
                        && self.cx.hir.funcs[self.func.0 as usize].kind == FuncKind::Free
                        && self.cx.hir.funcs[self.func.0 as usize].span.file
                            == self.cx.hir.funcs[e.0 as usize].span.file)
            });
            if self.ret.is_none() && is_main && !matches!(ret, Ty::Unit | Ty::Never | Ty::Error) {
                self.error_help(
                    self.range(root),
                    "the result of `main` becomes the exit status, so `main` writes its result type",
                    "write `fun main(): Int = ...` or `fun main(): Result<Unit> = ...`",
                );
            }
            root
        } else {
            return;
        };
        self.body.root = Some(root);
    }

    /// The `main` of a script (chapter 18.7): the statements at the top of
    /// the file, then the `Ok(Unit)` of its generated declaration.
    fn script_body(&mut self, decl: &SyntaxNode, stmts: &[SyntaxNode]) {
        let params: Vec<(String, Ty)> =
            self.cx.hir.funcs[self.func.0 as usize].params.iter().map(|p| (p.name.clone(), p.ty)).collect();
        for (name, ty) in params {
            let l = self.add_local(name, ty, false, false);
            self.body.params.push(l);
        }
        let mut first = Vec::new();
        for s in stmts {
            if let Some(st) = self.stmt(s) {
                first.push(st);
                first.append(&mut self.pending);
            }
        }
        let Some(block) = child(decl, FUN_BODY).and_then(|b| child(&b, BLOCK)) else { return };
        let ret = self.ret.unwrap_or(Ty::Error);
        let root = self.block(&block, Expect::Ty(ret));
        if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[root.0 as usize].kind {
            first.append(stmts);
            *stmts = first;
        }
        self.body.root = Some(root);
    }

    /// The constructor: header fields are parameters; the superclass's
    /// part is made first; body fields and `init` blocks run in order; then
    /// the instance is made (chapter 4.2). With `parts`, the function a
    /// subclass's constructor calls: it gives the fields in a value.
    fn ctor_body(&mut self, decl: &SyntaxNode, parts: bool) {
        let adt = self.self_adt.unwrap();
        let def = &self.cx.hir.adts[adt.0 as usize];
        let inherited = def.inherited;
        let header: Vec<(String, Ty, bool)> =
            self.cx.hir.funcs[self.func.0 as usize].params.iter().map(|p| (p.name.clone(), p.ty, false)).collect();
        let fields_of: Vec<(String, bool)> = def.fields.iter().map(|f| (f.name.clone(), f.mutable)).collect();
        let range = name_of(decl).map(|(_, r)| r).unwrap_or(decl.text_range());
        let mut field_locals = Vec::new();
        let mut hidden = Vec::new();
        let mut own_header = 0;
        for (i, (name, ty, _)) in header.into_iter().enumerate() {
            // A header entry naming an inherited field is a parameter only:
            // it is passed on to the superclass.
            let field = fields_of[inherited..].iter().position(|(n, _)| *n == name);
            let mutable = field.is_some_and(|i| fields_of[inherited + i].1);
            let l = self.add_local(name, ty, mutable, false);
            self.body.params.push(l);
            if let Some(&c) = self.cx.hir.param_conds.get(&(self.func, i)) {
                self.meets(l, c);
            }
            if self.body.locals[l.0 as usize].name.starts_with(crate::web::CHECKS) {
                // The hidden fields of a controller come after all others.
                hidden.push(l);
            } else if field.is_some() {
                field_locals.push(l);
                own_header += 1;
            }
        }
        let mut stmts = Vec::new();
        let mut parent_locals = if self.cx.trait_states.contains_key(&adt) {
            self.trait_part(adt, range, &mut stmts)
        } else {
            self.parent_part(adt, range, &mut stmts)
        };
        parent_locals.append(&mut field_locals);
        let mut field_locals = parent_locals;
        let mut next_field = inherited + own_header;
        if let Some(body) = child(decl, BODY) {
            for m in body.children() {
                match m.kind() {
                    BODY_FIELD => {
                        let Some((name, _)) = name_of(&m) else { continue };
                        let lazy = crate::collect::modifiers(&m).iter().any(|t| t.kind() == LAZY_KW);
                        let stored = if lazy { format!("{name}$lazy") } else { name.clone() };
                        // Fields the first pass rejected are not in the list.
                        let fields = &self.cx.hir.adts[adt.0 as usize].fields;
                        if next_field >= fields.len() || fields[next_field].name != stored {
                            continue;
                        }
                        if lazy {
                            let l = self.lazy_slot(adt, next_field, &name, range);
                            stmts.push(Stmt::Let { local: l.0, init: Some(l.1) });
                            field_locals.push(l.0);
                            next_field += 1;
                            continue;
                        }
                        let declared = fields[next_field].ty;
                        let typed = written_type(&m).is_some();
                        let init = initializer(&m).map(|e| {
                            if typed { self.expr(&e, Expect::Ty(declared)) } else { self.expr(&e, Expect::Infer) }
                        });
                        let ty = match (typed, init) {
                            (true, _) => declared,
                            (false, Some(e)) => self.ty(e),
                            (false, None) => Ty::Error,
                        };
                        self.cx.hir.adts[adt.0 as usize].fields[next_field].ty = ty;
                        let l = self.add_local(name, ty, fields_of[next_field].1, false);
                        // As the type written on a variable.
                        let whole = self.cx.hir.adts[adt.0 as usize].fields[next_field].whole();
                        if typed && !whole.is_none() {
                            self.written.push((l, whole));
                        }
                        if !typed {
                            self.unwritten.push((l, adt, next_field));
                        }
                        if let Some(c) = self.cx.hir.adts[adt.0 as usize].fields[next_field].cond {
                            self.meets(l, c);
                            if let Some(e) = init {
                                let name = self.cx.hir.adts[adt.0 as usize].fields[next_field].name.clone();
                                self.part_of(e, adt, &name);
                                self.hold(e, c);
                            }
                        }
                        stmts.push(Stmt::Let { local: l, init });
                        field_locals.push(l);
                        next_field += 1;
                    }
                    INIT_BLOCK => {
                        if let Some(b) = child(&m, BLOCK) {
                            let b = self.unless_blank(adt, &b).unwrap_or(b);
                            let e = self.block(&b, Expect::Discard);
                            stmts.push(Stmt::Expr(e));
                        }
                    }
                    _ => {}
                }
            }
        }
        field_locals.append(&mut hidden);
        let fields: Vec<ExprId> = field_locals
            .iter()
            .map(|l| self.alloc(ExprKind::Local(*l), self.body.locals[l.0 as usize].ty, range))
            .collect();
        let target = match self.cx.hir.parent_inits.get(&adt) {
            Some((_, state)) if parts => *state,
            _ => adt,
        };
        let self_ty = self.cx.hir.self_ty(target);
        let new = self.alloc(ExprKind::New { adt: target, fields }, self_ty, range);
        self.hold_parts(new);
        let guards = if parts { Vec::new() } else { self.guards(self_ty) };
        let checked = !parts
            && ((0..field_locals.len()).any(|i| enforce::constrained(self.cx, adt, i))
                || !enforce::whole_rules(&self.cx.hir, adt).is_empty());
        if guards.is_empty() && !checked {
            let root = self.alloc(ExprKind::Block { stmts, tail: Some(new) }, self_ty, range);
            self.body.root = Some(root);
            return;
        }
        // Each guard runs on the value the constructor stored (4.4).
        let made = self.temp(self_ty);
        stmts.push(Stmt::Let { local: made, init: Some(new) });
        for (index, f) in guards {
            let base = self.alloc(ExprKind::Local(made), self_ty, range);
            let ty = self.field_ty(adt, index);
            let value = self.alloc(ExprKind::Field { base, index }, ty, range);
            let recv = self.alloc(ExprKind::Local(made), self_ty, range);
            let call = self.setter_call(f, recv, value, range);
            stmts.push(Stmt::Expr(call));
        }
        if checked {
            stmts.extend(self.made_check(adt, made, range));
            stmts.extend(self.whole_check(adt, made, range));
        }
        let tail = self.alloc(ExprKind::Local(made), self_ty, range);
        let root = self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, self_ty, range);
        self.body.root = Some(root);
    }

    /// The guards of the fields of a class type, its superclasses'
    /// included (chapter 4.4): each field guarded, with its guard, in
    /// field order.
    fn guards(&self, ty: Ty) -> Vec<(usize, FuncId)> {
        let mut out = Vec::new();
        let mut at = self.cx.hir.adt_of(ty).map(|(a, _)| a);
        while let Some(a) = at {
            for (i, f) in self.cx.hir.adts[a.0 as usize].fields.iter().enumerate() {
                if out.iter().any(|(j, _)| *j == i) {
                    continue;
                }
                if let Some(&g) = self.cx.setters.get(&(a, f.name.clone()))
                    && matches!(self.cx.sources[g.0 as usize], Source::Setter { guard: Some(k), .. } if k == i)
                {
                    out.push((i, g));
                }
            }
            at = self.cx.hir.adts[a.0 as usize].parent.and_then(|p| self.cx.hir.adt_of(p)).map(|(a, _)| a);
        }
        out.sort_by_key(|(i, _)| *i);
        out
    }

    /// The setter that an assignment to `target` calls instead of storing
    /// (chapter 4.4): a property's, or a stored field's guard, except in
    /// that guard, where the field of `self` is written directly.
    fn setter_of(&self, target: ExprId) -> Option<FuncId> {
        match *self.kind(target) {
            ExprKind::Call { func, receiver: Some(_), .. } => {
                // A trait's `var` field, through its hidden setter (5.3).
                if let FuncKind::Trait { trait_, index } = self.cx.hir.funcs[func.0 as usize].kind {
                    let t = self.cx.hir.trait_def(trait_);
                    let m = t.members.get(index).filter(|m| m.getter)?;
                    let set = format!("{}$set", m.name);
                    return t.members.iter().find(|x| x.name == set).map(|x| x.func);
                }
                let FuncKind::Method { adt, .. } = self.cx.hir.funcs[func.0 as usize].kind else { return None };
                let name = self.cx.hir.funcs[func.0 as usize].name.rsplit('.').next()?.to_string();
                if self.cx.members[adt.0 as usize].get(&name) != Some(&Member::Getter(func)) {
                    return None;
                }
                self.cx.setters.get(&(adt, name)).copied()
            }
            ExprKind::Field { base, index } => {
                let (mut at, _) = self.cx.hir.adt_of(self.ty(base))?;
                if self.cx.hir.adts[at.0 as usize].kind != AdtKind::Class {
                    return None;
                }
                if self.guard == Some(index)
                    && let ExprKind::Local(l) = *self.kind(base)
                    && Some(l) == self.self_local
                {
                    return None;
                }
                let name = self.cx.hir.adts[at.0 as usize].fields.get(index)?.name.clone();
                loop {
                    if let Some(&g) = self.cx.setters.get(&(at, name.clone())) {
                        return matches!(self.cx.sources[g.0 as usize], Source::Setter { guard: Some(k), .. } if k == index)
                            .then_some(g);
                    }
                    let parent = self.cx.hir.adts[at.0 as usize].parent?;
                    at = self.cx.hir.adt_of(parent)?.0;
                }
            }
            _ => None,
        }
    }

    /// `recv.name$set(value)`: the setter `f` called on `recv`, which may
    /// be an instance of a subclass of its type.
    fn setter_call(&mut self, f: FuncId, recv: ExprId, value: ExprId, range: TextRange) -> ExprId {
        if let FuncKind::Trait { trait_, .. } = self.cx.hir.funcs[f.0 as usize].kind {
            let rt = self.ty(recv);
            let n = self.cx.hir.trait_def(trait_).generics.len();
            let mut targs = self.trait_args(rt, trait_).unwrap_or_else(|| vec![Ty::Error; n]);
            targs.push(rt);
            let call =
                ExprKind::Call { func: f, receiver: Some(recv), args: vec![(0, value)], defaults: Vec::new(), targs };
            let call = self.alloc(call, Ty::Unit, range);
            self.hold_parts(call);
            return call;
        }
        let FuncKind::Method { adt: owner, .. } = self.cx.hir.funcs[f.0 as usize].kind else { unreachable!() };
        let rt = self.ty(recv);
        let up = match self.cx.hir.adt_of(rt) {
            Some((a, _)) if a == owner => Some(rt),
            _ => self.cx.hir.ancestor(rt, owner),
        };
        let targs = up.and_then(|t| self.cx.hir.adt_of(t)).map(|(_, x)| x.to_vec()).unwrap_or_default();
        let recv = self.receiver_for(f, recv);
        let call =
            ExprKind::Call { func: f, receiver: Some(recv), args: vec![(0, value)], defaults: Vec::new(), targs };
        self.alloc(call, Ty::Unit, range)
    }

    /// `target op rhs` where `target` has the setter `f`: `recv.x = v` is
    /// `recv.x$set(v)`, and `recv.x op= v` reads the target once more on a
    /// temporary holding `recv`, `{ tmp = recv; var cur = tmp.x; cur op= v;
    /// tmp.x$set(cur) }`.
    fn set_through(&mut self, target: ExprId, f: FuncId, op: &SyntaxToken, rhs: Option<SyntaxNode>) -> Option<Stmt> {
        let ok = match *self.kind(target) {
            ExprKind::Field { .. } => self.check_assignable(target),
            // A trait's field changes the value holding it (5.3).
            ExprKind::Call { receiver: Some(r), func, .. }
                if matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Trait { .. }) =>
            {
                match self.assignable(r) {
                    Ok(()) => true,
                    Err((msg, help)) => {
                        let name = self.cx.hir.funcs[func.0 as usize].name.rsplit('.').next().unwrap_or("").to_string();
                        let msg = match self.kind(r) {
                            ExprKind::Local(l) if !self.body.locals[l.0 as usize].is_self => {
                                let n = &self.body.locals[l.0 as usize].name;
                                format!("setting `{name}` changes `{n}`, which is not a `var`")
                            }
                            _ => format!("setting `{name}` changes the value it belongs to: {msg}"),
                        };
                        let range = self.range(target);
                        match help {
                            Some(h) => self.error_help(range, msg, h),
                            None => self.error(range, msg),
                        }
                        false
                    }
                }
            }
            _ => true,
        };
        let rhs = rhs?;
        let (ty, range) = (self.ty(target), self.range(target));
        let recv = match *self.kind(target) {
            ExprKind::Call { receiver: Some(r), .. } => r,
            ExprKind::Field { base, .. } => base,
            _ => return None,
        };
        match op.kind() {
            EQ => {
                let value = self.expr(&rhs, Expect::Ty(ty));
                if !ok {
                    return None;
                }
                Some(Stmt::Expr(self.setter_call(f, recv, value, range)))
            }
            QUESTION2_EQ => {
                // `{ tmp = recv; if tmp.x == null { tmp.x$set(v) } }` (7.6).
                if self.cx.hir.inner(ty).is_none() {
                    if ty != Ty::Error {
                        let shown = self.show(ty);
                        self.error_help(
                            op.text_range(),
                            format!("`??=` sets what may be null, and this is {}, never null", a(shown.as_str())),
                            "assign it with `=`",
                        );
                    }
                    return None;
                }
                let value = self.expr(&rhs, Expect::Ty(ty));
                if !ok {
                    return None;
                }
                let rt = self.ty(recv);
                // A local is read again in place: a value it holds is
                // changed there, not in a copy.
                let (tmp, mut stmts) = match *self.kind(recv) {
                    ExprKind::Local(l) => (l, Vec::new()),
                    _ => {
                        let tmp = self.temp(rt);
                        (tmp, vec![Stmt::Let { local: tmp, init: Some(recv) }])
                    }
                };
                let base = self.alloc(ExprKind::Local(tmp), rt, range);
                let read = match self.kind(target).clone() {
                    ExprKind::Call { func, targs, .. } => {
                        ExprKind::Call { func, receiver: Some(base), args: Vec::new(), defaults: Vec::new(), targs }
                    }
                    ExprKind::Field { index, .. } => ExprKind::Field { base, index },
                    _ => unreachable!(),
                };
                let read = self.alloc(read, ty, range);
                let cond = self.alloc(ExprKind::IsNull { value: read, negated: false }, Ty::Bool, range);
                let recv = self.alloc(ExprKind::Local(tmp), rt, range);
                let call = self.setter_call(f, recv, value, range);
                let then = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(call)], tail: None }, Ty::Unit, range);
                stmts.push(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)));
                Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)))
            }
            _ => {
                if !ok {
                    return None;
                }
                let rt = self.ty(recv);
                // A local is read again in place: a value it holds is
                // changed there, not in a copy.
                let (tmp, mut stmts) = match *self.kind(recv) {
                    ExprKind::Local(l) => (l, Vec::new()),
                    _ => {
                        let tmp = self.temp(rt);
                        (tmp, vec![Stmt::Let { local: tmp, init: Some(recv) }])
                    }
                };
                let base = self.alloc(ExprKind::Local(tmp), rt, range);
                let read = match self.kind(target).clone() {
                    ExprKind::Call { func, targs, .. } => {
                        ExprKind::Call { func, receiver: Some(base), args: Vec::new(), defaults: Vec::new(), targs }
                    }
                    ExprKind::Field { index, .. } => ExprKind::Field { base, index },
                    _ => unreachable!(),
                };
                let read = self.alloc(read, ty, range);
                let cur = self.temp(ty);
                self.body.locals[cur.0 as usize].mutable = true;
                stmts.push(Stmt::Let { local: cur, init: Some(read) });
                let cur_e = self.alloc(ExprKind::Local(cur), ty, range);
                let st = self.assign_to(cur_e, op, Some(rhs))?;
                stmts.push(st);
                let value = self.alloc(ExprKind::Local(cur), ty, range);
                let recv = self.alloc(ExprKind::Local(tmp), rt, range);
                stmts.push(Stmt::Expr(self.setter_call(f, recv, value, range)));
                Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)))
            }
        }
    }

    /// A setter's body (chapter 4.4): its one parameter, then its block.
    fn setter_body(&mut self, decl: &SyntaxNode) {
        let params: Vec<(String, Ty)> =
            self.cx.hir.funcs[self.func.0 as usize].params.iter().map(|p| (p.name.clone(), p.ty)).collect();
        for (name, ty) in params {
            let l = self.add_local(name, ty, false, false);
            self.body.params.push(l);
        }
        let Some(block) = child(decl, BLOCK) else { return };
        let root = self.block(&block, Expect::Discard);
        self.body.root = Some(root);
    }

    /// The type of the hidden field of `lazy let name` (chapter 4.1), a
    /// `List<T>`, and the constructor's local filling it with `[]`.
    fn lazy_slot(&mut self, adt: AdtId, index: usize, name: &str, range: TextRange) -> (LocalId, ExprId) {
        let mut slot = self.cx.hir.adts[adt.0 as usize].fields[index].ty;
        if slot == Ty::Error
            && let Some(&Member::Getter(g)) = self.cx.members[adt.0 as usize].get(name)
        {
            let t = self.ret_of(g, range);
            if t != Ty::Error
                && let Some(list) = self.cx.hir.list
            {
                slot = self.cx.hir.app(list, vec![t]);
                self.cx.hir.adts[adt.0 as usize].fields[index].ty = slot;
            }
        }
        let init = self.alloc(ExprKind::ListLit(Vec::new()), slot, range);
        let l = self.add_local(format!("{name}$lazy"), slot, true, false);
        // Empty until the first read, it is a list of whatever is kept there.
        let whole = self.cx.hir.adts[adt.0 as usize].fields[index].whole();
        if !whole.is_none() {
            unwritten::set_field(self.cx, adt, index, whole.clone());
            self.written.push((l, whole));
        }
        (l, init)
    }

    /// The getter of `lazy let name = init` (chapter 4.1): `{ if
    /// self.name$lazy.isEmpty { self.name$lazy = [init] }; self.name$lazy[0] }`.
    fn lazy_field_body(&mut self, decl: &SyntaxNode, field: usize) {
        let Some(init) = initializer(decl) else { return };
        let value = match self.ret {
            Some(t) => self.expr(&init, Expect::Ty(t)),
            None => self.expr(&init, Expect::Infer),
        };
        self.finish_inferred(value);
        // Checked once, where it is computed.
        if let Some(&c) = self.cx.hir.ret_conds.get(&self.func) {
            self.hold(value, c);
        }
        let t = self.cx.hir.funcs[self.func.0 as usize].ret;
        let (Some(adt), Some(s), Some(list)) = (self.self_adt, self.self_local, self.cx.hir.list) else { return };
        if t == Ty::Error {
            self.body.root = Some(value);
            return;
        }
        let slot = self.cx.hir.app(list, vec![t]);
        self.cx.hir.adts[adt.0 as usize].fields[field].ty = slot;
        let (Some(&Member::Getter(is_empty)), Some(&Member::Method(get))) =
            (self.cx.members[list.0 as usize].get("isEmpty"), self.cx.members[list.0 as usize].get("get"))
        else {
            return;
        };
        let range = self.cx.hir.funcs[self.func.0 as usize].span.range;
        let self_ty = self.body.locals[s.0 as usize].ty;
        let read = |ck: &mut Self| {
            let base = ck.alloc(ExprKind::Local(s), self_ty, range);
            ck.alloc(ExprKind::Field { base, index: field }, slot, range)
        };
        let r = read(self);
        let cond = ExprKind::Call {
            func: is_empty,
            receiver: Some(r),
            args: Vec::new(),
            defaults: Vec::new(),
            targs: vec![t],
        };
        let cond = self.alloc(cond, Ty::Bool, range);
        let target = read(self);
        let made = self.alloc(ExprKind::ListLit(vec![value]), slot, range);
        let then = ExprKind::Block { stmts: vec![Stmt::Assign { target, value: made }], tail: None };
        let then = self.alloc(then, Ty::Unit, range);
        let fill = self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range);
        let r = read(self);
        let zero = self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range);
        let first = ExprKind::Call {
            func: get,
            receiver: Some(r),
            args: vec![(0, zero)],
            defaults: Vec::new(),
            targs: vec![t],
        };
        let first = self.alloc(first, t, range);
        let root = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(fill)], tail: Some(first) }, t, range);
        self.body.root = Some(root);
    }

    /// The superclass's part of a constructor: its arguments, checked with
    /// the header in scope, go to the function that computes its fields.
    /// The locals holding them, in field order.
    /// The function computing a trait's fields from its header arguments
    /// (5.3): its `init` blocks run with the fields as locals, and it
    /// gives them in a value.
    fn trait_init_body(&mut self, decl: &SyntaxNode, trait_: TraitId) {
        let Some(&(_, state)) = self.cx.hir.trait_inits.get(&trait_) else { return };
        let fields = self.cx.hir.trait_def(trait_).fields.clone();
        let params = self.cx.hir.funcs[self.func.0 as usize].params.clone();
        let range = name_of(decl).map(|(_, r)| r).unwrap_or(decl.text_range());
        let mut locals = Vec::new();
        for (p, f) in params.iter().zip(&fields) {
            let l = self.add_local(p.name.clone(), p.ty, f.mutable, false);
            if let Some(c) = f.cond {
                self.meets(l, c);
            }
            self.body.params.push(l);
            locals.push(l);
        }
        let mut stmts = Vec::new();
        for m in child(decl, BODY).iter().flat_map(|b| b.children().collect::<Vec<_>>()) {
            if m.kind() == INIT_BLOCK
                && let Some(b) = child(&m, BLOCK)
            {
                let e = self.block(&b, Expect::Discard);
                stmts.push(Stmt::Expr(e));
            }
        }
        let values: Vec<ExprId> =
            locals.iter().map(|l| self.alloc(ExprKind::Local(*l), self.body.locals[l.0 as usize].ty, range)).collect();
        let ty = self.cx.hir.self_ty(state);
        let new = self.alloc(ExprKind::New { adt: state, fields: values }, ty, range);
        self.hold_parts(new);
        let root = self.alloc(ExprKind::Block { stmts, tail: Some(new) }, ty, range);
        self.body.root = Some(root);
    }

    /// The fields a trait gives `adt` (5.3), computed by the trait's
    /// function from the arguments after its name in the parent list.
    fn trait_part(&mut self, adt: AdtId, range: TextRange, stmts: &mut Vec<Stmt>) -> Vec<LocalId> {
        let Some((pnode, tr)) = self.cx.trait_states.get(&adt).cloned() else { return Vec::new() };
        let Some(&(init, _)) = self.cx.hir.trait_inits.get(&tr.trait_) else { return Vec::new() };
        let Some(list) = child(&pnode, ARG_LIST) else { return Vec::new() };
        let args: Vec<ast::Arg> = list.children().filter_map(ast::Arg::cast).collect();
        let at = list.text_range();
        self.explicit_targs = Some((tr.args.clone(), at));
        let call = self.finish_call(init, None, &args, at, Expect::Infer);
        let sty = self.ty(call);
        if sty == Ty::Error {
            return Vec::new();
        }
        let tmp = self.temp(sty);
        stmts.push(Stmt::Let { local: tmp, init: Some(call) });
        let mut out = Vec::new();
        let n = self.cx.hir.adts[adt.0 as usize].inherited;
        for i in 0..n {
            let ty = self.field_ty(adt, i);
            let base = self.alloc(ExprKind::Local(tmp), sty, at);
            let value = self.alloc(ExprKind::Field { base, index: i }, ty, at);
            // The type's fields and `init` read the trait's fields by name,
            // unless a header parameter has the name.
            let field = &self.cx.hir.adts[adt.0 as usize].fields[i];
            let (name, mutable, cond) = (field.name.clone(), field.mutable, field.cond);
            let named = self.lookup_local(&name).is_none();
            let shown = if named { name } else { "<inherited>".into() };
            let l = self.add_local(shown, ty, named && mutable, false);
            if let Some(c) = cond {
                self.meets(l, c);
            }
            stmts.push(Stmt::Let { local: l, init: Some(value) });
            out.push(l);
        }
        let _ = range;
        out
    }

    fn parent_part(&mut self, adt: AdtId, range: TextRange, stmts: &mut Vec<Stmt>) -> Vec<LocalId> {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let (Some(ptype), inherited) = (def.parent, def.inherited) else { return Vec::new() };
        let Some((padt, pargs)) = self.cx.hir.adt_of(ptype).map(|(a, x)| (a, x.to_vec())) else { return Vec::new() };
        let Some(&(init, _)) = self.cx.hir.parent_inits.get(&padt) else { return Vec::new() };
        let pnode = self.cx.superclasses.get(&adt).map(|(p, _)| p.clone());
        let list = pnode.as_ref().and_then(|p| child(p, ARG_LIST));
        if list.is_none() {
            // Reported with the superclass.
            return Vec::new();
        }
        let args: Vec<ast::Arg> = list.iter().flat_map(|l| l.children().filter_map(ast::Arg::cast)).collect();
        let at = list.as_ref().map_or(range, |l| l.text_range());
        self.explicit_targs = Some((pargs, at));
        let call = self.finish_call(init, None, &args, at, Expect::Infer);
        let sty = self.ty(call);
        if sty == Ty::Error {
            return Vec::new();
        }
        let tmp = self.temp(sty);
        stmts.push(Stmt::Let { local: tmp, init: Some(call) });
        let mut out = Vec::new();
        for i in 0..inherited {
            let ty = self.field_ty(adt, i);
            let base = self.alloc(ExprKind::Local(tmp), sty, at);
            let value = self.alloc(ExprKind::Field { base, index: i }, ty, at);
            // The subclass's fields and `init` read an inherited field by
            // its name, unless the superclass keeps it private or a header
            // parameter has the name.
            let field = &self.cx.hir.adts[adt.0 as usize].fields[i];
            let (name, mutable, cond) = (field.name.clone(), field.mutable, field.cond);
            let private = matches!(self.cx.member_vis[adt.0 as usize].get(&name), Some(Vis::Private));
            let named = !private && self.lookup_local(&name).is_none();
            let shown = if named { name } else { "<inherited>".into() };
            let l = self.add_local(shown, ty, named && mutable, false);
            if let Some(c) = cond {
                self.meets(l, c);
            }
            stmts.push(Stmt::Let { local: l, init: Some(value) });
            out.push(l);
        }
        out
    }

    // -------------------------------------------------------------- blocks

    fn block(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        // The block of a `seq { ... }` of a `Seq<T, E>` that ends without
        // a value ends with `Ok(())` (8.6).
        let ok_tail = std::mem::take(&mut self.ok_tail);
        self.scopes.push();
        let narrowed = self.narrow.len();
        let result_block = std::mem::take(&mut self.result_block);
        let children: Vec<SyntaxNode> =
            node.children().filter(|n| !matches!(n.kind(), ERROR | LAMBDA_PARAMS)).collect();
        let mut stmts = Vec::new();
        let mut tail = None;
        let mut diverges = false;
        for (i, s) in children.iter().enumerate() {
            let last = i + 1 == children.len();
            self.teaches = if s.kind() == EXPR_STMT { s.children().next().map(|e| e.text_range()) } else { None };
            if last && s.kind() == EXPR_STMT && expect != Expect::Discard {
                if let Some(e) = s.children().next() {
                    tail = Some(match expect {
                        // A tail that is a statement, such as a call returning
                        // `Unit`, means the block has no value.
                        Expect::Ty(want) => {
                            let t = self.expr(&e, Expect::Hint(want));
                            if ok_tail && self.ty(t) == Ty::Unit {
                                stmts.push(Stmt::Expr(t));
                                continue;
                            }
                            if self.ty(t) == Ty::Unit && want != Ty::Unit && want != Ty::Error {
                                self.no_value(node, want);
                            } else {
                                self.coerce(t, want);
                            }
                            t
                        }
                        _ => self.expr(&e, expect),
                    });
                }
                continue;
            }
            if let Some(st) = self.stmt(s) {
                let ty = match &st {
                    Stmt::Expr(e) => self.ty(*e),
                    Stmt::Let { init: Some(e), .. } | Stmt::Use { init: e, .. } => self.ty(*e),
                    Stmt::Assign { value, .. } | Stmt::CompoundAssign { value, .. } => self.ty(*value),
                    _ => Ty::Unit,
                };
                diverges |= ty == Ty::Never;
                stmts.push(st);
                stmts.append(&mut self.pending);
            }
        }
        if result_block {
            tail.into_iter().for_each(|t| self.hold_result(t));
        }
        self.scopes.pop();
        self.narrow.truncate(narrowed);
        if ok_tail
            && tail.is_none()
            && !diverges
            && let (Expect::Ty(want), Some(result)) = (expect, self.cx.hir.result)
        {
            let end = TextRange::empty(node.text_range().end());
            let unit = self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, end);
            tail = Some(self.alloc(ExprKind::Variant { adt: result, variant: 0, fields: vec![(0, unit)] }, want, end));
        }
        let ty = match tail {
            Some(t) => self.ty(t),
            None if diverges => Ty::Never,
            None => Ty::Unit,
        };
        let id = self.alloc(ExprKind::Block { stmts, tail }, ty, node.text_range());
        if tail.is_none()
            && let Expect::Ty(want) = expect
            && !fits(ty, want)
        {
            self.no_value(node, want);
        }
        id
    }

    fn no_value(&mut self, block: &SyntaxNode, want: Ty) {
        let end = block.last_token().map_or(block.text_range(), |t| t.text_range());
        self.error_help(
            end,
            format!("this block ends without a value of type `{}`", self.show(want)),
            "the last expression of a block is its value",
        );
    }

    /// A value computed and dropped, such as `- 5` on the line after
    /// `let x = 100 + 20`: a line that starts with an operator begins a new
    /// statement (1.7), so the warning says how to continue the line before.
    fn unused_value(&mut self, node: &SyntaxNode, e: ExprId) {
        // Not of code the compiler writes, such as a wrap's.
        if self.cx.in_generated_code {
            return;
        }
        let text = node.text().to_string();
        let first = text.trim_start().chars().next().unwrap_or(' ');
        let (file, range) = (self.file, self.range(e));
        let (message, help) = if first == '-' || first == '+' {
            (
                format!(
                    "this value is not used: a line that starts with `{first}` begins a new statement, it does not continue the line before"
                ),
                format!(
                    "to continue the expression, end the line before with `{first}` or put the expression in parentheses; to drop the value on purpose, write `_ = ...`"
                ),
            )
        } else {
            ("this value is not used".to_string(), "use it, or drop it on purpose with `_ = ...`".to_string())
        };
        self.cx.hir.warnings.push(crate::Diagnostic { file, range, message, help: Some(help) });
    }

    fn stmt(&mut self, node: &SyntaxNode) -> Option<Stmt> {
        match node.kind() {
            EXPR_STMT => {
                let e = node.children().next()?;
                let mut e = self.expr(&e, Expect::Discard);
                // A `dyn` left unused, as a call made for its effect: a
                // failure is not dropped.
                if self.is_dyn_value(e)
                    && let Some(checked) = self.prelude_call("__dynCheck", vec![e], self.range(e))
                {
                    e = checked;
                }
                // A task started in a loop's body and left there belongs to
                // the turn (11.3): the turn ends when the task has, so the
                // tasks run one after another.
                if matches!(self.kind(e), ExprKind::Async(_)) && self.loops.iter().any(|l| !l.unrolled) {
                    let (file, range) = (self.file, self.range(e));
                    self.cx.hir.warnings.push(crate::Diagnostic {
                        file,
                        range,
                        message: "this task belongs to one turn of the loop, which waits for it before the next turn starts, so the tasks run one after another".into(),
                        help: Some("to run them together use `parEach` or `parMap` on the elements, or keep each task in a list and `await` them after the loop".into()),
                    });
                }
                // Written as an operator, a literal or a name, and still one
                // after checking (not an `and`/`or` run for its effect, nor
                // code a comptime `if` became).
                let written = node.children().next().map(|c| c.kind());
                if matches!(written, Some(BIN_EXPR | PREFIX_EXPR | LITERAL | STRING_LIT | PATH_EXPR))
                    && matches!(
                        self.kind(e),
                        ExprKind::Lit(_)
                            | ExprKind::Local(_)
                            | ExprKind::Unary(..)
                            | ExprKind::Binary(..)
                            | ExprKind::Interp(_)
                    )
                {
                    self.unused_value(node, e);
                }
                if self.cx.hir.result_of(self.ty(e)).is_some() {
                    self.error_help(
                        self.range(e),
                        "this `Result` is not used, so a failure would go unnoticed",
                        "handle it with `match`, `?` or `.ok()?`, or ignore it on purpose with `_ = ...`",
                    );
                }
                Some(Stmt::Expr(e))
            }
            LOCAL_DECL => self.local_decl(node),
            ASSIGN_STMT => self.assign(node),
            WHILE_STMT => Some(Stmt::Expr(self.while_loop(node))),
            FOR_STMT => Some(Stmt::Expr(self.for_loop(node))),
            COMPTIME_EXPR => Some(Stmt::Expr(self.expr(node, Expect::Discard))),
            ASSERT_STMT => {
                let mut parts = node.children();
                let cond = parts.next()?;
                let text = cond.text().to_string();
                let cond = self.expr(&cond, Expect::Ty(Ty::Bool));
                if let Some(m) = parts.next() {
                    let m = self.expr(&m, Expect::Ty(Ty::Str));
                    let args = vec![cond, m];
                    return Some(Stmt::Expr(self.alloc(
                        ExprKind::Builtin(Builtin::Assert, args),
                        Ty::Unit,
                        node.text_range(),
                    )));
                }
                Some(Stmt::Expr(self.explained_assert(cond, &text, node.text_range())))
            }
            FUN_DECL => self.local_function(node),
            USE_STMT => self.use_stmt(node),
            _ => {
                self.not_yet(node.text_range(), "this statement");
                None
            }
        }
    }

    /// `fun name(p: T): R { ... }` in a body: a `let` of a lambda with the
    /// written types, in scope from the next statement on (3.7).
    fn local_function(&mut self, node: &SyntaxNode) -> Option<Stmt> {
        let (name, nrange) = name_of(node)?;
        let lambda = self.local_lambda(node, &name, nrange);
        if self.scopes.in_last(&name) {
            self.error_help(nrange, format!("`{name}` is already declared in this block"), "give it another name");
        }
        // After an error the name is still bound, so its uses are not
        // reported again.
        let ty = lambda.map_or(Ty::Error, |l| self.ty(l));
        let local = self.add_local(name, ty, false, false);
        self.body.locals[local.0 as usize].def = Some(nrange);
        lambda.map(|l| Stmt::Let { local, init: Some(l) })
    }

    fn local_lambda(&mut self, node: &SyntaxNode, name: &str, nrange: TextRange) -> Option<ExprId> {
        let range = node.text_range();
        for c in node.children() {
            let what = match c.kind() {
                NAME | PARAM_LIST | RET_TYPE | FUN_BODY => continue,
                TYPE_PARAMS => "type parameters",
                RECEIVER => "a receiver",
                CONTRACT => "a `requires` or an `ensures`",
                _ => "modifiers or annotations",
            };
            self.error_help(
                c.text_range(),
                format!("a local function cannot have {what}"),
                "declare it at the top level of the file",
            );
            return None;
        }
        let Some(body) = child(node, FUN_BODY) else {
            self.error(nrange, format!("the local function `{name}` has no body"));
            return None;
        };
        // It is not in scope inside its own body: a lambda cannot hold
        // itself without keeping itself alive.
        let calls_itself = body.descendants().find(|n| {
            n.kind() == PATH_EXPR && n.children().filter(|c| c.kind() == NAME_REF).count() == 1 && n.text() == name
        });
        if let Some(call) = calls_itself {
            self.error_help(
                call.text_range(),
                format!("the local function `{name}` cannot call itself"),
                "declare it at the top level of the file, where functions can be recursive",
            );
            return None;
        }
        let mut ok = true;
        let mut written = Vec::new();
        for p in child(node, PARAM_LIST)
            .map(|l| l.children().filter(|n| n.kind() == PARAM).collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let Some((pname, prange)) = name_of(&p) else {
                ok = false;
                continue;
            };
            if token(&p, INOUT_KW).is_some() || token(&p, LAZY_KW).is_some() || token(&p, DOT3).is_some() {
                self.error_help(
                    p.text_range(),
                    format!("the parameter `{pname}` of a local function cannot be `inout`, lazy or variadic"),
                    "declare the function at the top level of the file",
                );
                ok = false;
                written.push((pname, prange, Ty::Error, Within::default()));
                continue;
            }
            if initializer(&p).is_some() {
                self.error_help(
                    p.text_range(),
                    format!("the parameter `{pname}` of a local function cannot have a default value"),
                    "declare the function at the top level of the file, or pass the value at each call",
                );
                ok = false;
                written.push((pname, prange, Ty::Error, Within::default()));
                continue;
            }
            let Some(t) = written_type(&p) else {
                self.error_help(
                    prange,
                    format!("the parameter `{pname}` has no type"),
                    format!("write it: `{pname}: Type`"),
                );
                ok = false;
                written.push((pname, prange, Ty::Error, Within::default()));
                continue;
            };
            let mut whole = Within::default();
            let ty = self.written_whole(&t, &mut whole);
            ok &= ty != Ty::Error;
            written.push((pname, prange, ty, whole));
        }
        let mut gives = Within::default();
        let declared = child(node, RET_TYPE)
            .and_then(|r| r.children().find(|n| crate::collect::is_type_node(n.kind())))
            .map(|t| self.written_whole(&t, &mut gives));
        let block = child(&body, BLOCK).filter(|_| token(&body, EQ).is_none());
        // A block body without a written type returns `Unit`, as at the
        // top level; `= expr` infers it.
        let want_ret = match (declared, &block) {
            (Some(t), _) => Some(t),
            (None, Some(_)) => Some(Ty::Unit),
            (None, None) => None,
        };
        ok &= want_ret != Some(Ty::Error);
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let mut params = Vec::new();
        for (pname, prange, ty, whole) in written {
            let l = self.add_local(pname, ty, false, false);
            self.body.locals[l.0 as usize].def = Some(prange);
            self.keeps(l, whole);
            params.push(l);
        }
        let outer_ret = self.ret.replace(want_ret.unwrap_or(Ty::Error));
        let outer_exits = std::mem::replace(&mut self.exits, want_ret.is_none().then(Vec::new));
        let outer_loops = std::mem::take(&mut self.loops);
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let root = match (&block, want_ret) {
            (Some(b), Some(Ty::Unit)) => self.block(b, Expect::Discard),
            (Some(b), Some(r)) => self.block(b, Expect::Ty(r)),
            (Some(b), None) => self.block(b, Expect::Infer),
            (None, w) => match body.children().next() {
                Some(e) => match w {
                    Some(Ty::Unit) => self.expr(&e, Expect::Discard),
                    Some(r) => self.expr(&e, Expect::Ty(r)),
                    None => self.expr(&e, Expect::Infer),
                },
                None => self.error_expr(range),
            },
        };
        let frame = self.lambdas.pop().unwrap();
        self.loops = outer_loops;
        self.ret = outer_ret;
        let exits = std::mem::replace(&mut self.exits, outer_exits).unwrap_or_default();
        self.scopes.pop();
        let ret = match want_ret {
            Some(r) => r,
            None => self.leave_lambda(root, exits, "function"),
        };
        if !ok || ret == Ty::Error {
            return None;
        }
        let ptys: Vec<Ty> = params.iter().map(|p| self.body.locals[p.0 as usize].ty).collect();
        let ty = self.cx.hir.fn_(ptys, ret);
        let end = self.body.locals.len() as u32;
        let made = self.alloc(
            ExprKind::Lambda { params, body: root, captures: frame.captures, locals: (start, end) },
            ty,
            range,
        );
        if !gives.is_none() {
            self.gives_written.insert(made, gives);
        }
        Some(made)
    }

    /// The type written at `node`, and its conditions, in `whole`.
    fn written_whole(&mut self, node: &SyntaxNode, whole: &mut Within) -> Ty {
        // Whether a declaration has such a type does not depend on the
        // bodies already checked.
        let parts = self.cx.hir.parts;
        let (ty, w) = self.cx.resolve_whole(self.file, node, self.self_adt);
        self.cx.hir.parts = parts;
        *whole = w;
        ty
    }

    /// The local `l` is of a type with the conditions `whole`.
    fn keeps(&mut self, l: LocalId, whole: Within) {
        if whole.is_none() {
            return;
        }
        if let Some(c) = whole.own {
            self.meets(l, c);
        }
        self.written.push((l, whole));
    }

    /// `use name = init`: a `let` whose value is closed when the block
    /// ends (chapter 9.7).
    fn use_stmt(&mut self, node: &SyntaxNode) -> Option<Stmt> {
        let (name, range) = name_of(node)?;
        let declared = written_type(node).map(|t| self.cx.resolve_type(self.file, &t, self.self_adt));
        let init = initializer(node)?;
        let init = match declared {
            Some(t) => self.expr(&init, Expect::Ty(t)),
            None => self.expr(&init, Expect::Infer),
        };
        let ty = declared.unwrap_or(self.ty(init));
        let closeable = self.cx.hir.closeable?;
        if ty == Ty::Error || ty == Ty::Never {
            return Some(Stmt::Expr(init));
        }
        // `use x = d` on a `dyn`: a scope closes it, entered and exited
        // the way its language does (Python's `with`, chapter 15.3), and
        // `x` is what entering gave.
        if self.is_dyn_value(init)
            && let Some(scope) = self.prelude_call("__dynUse", vec![init], self.range(init))
        {
            let scope_ty = self.ty(scope);
            if self.scopes.in_last(&name) {
                self.error_help(range, format!("`{name}` is already declared in this block"), "give it another name");
            }
            let hidden = self.add_local("<use>".into(), scope_ty, false, false);
            let span = self.span(range);
            let recv = self.alloc(ExprKind::Local(hidden), scope_ty, span.range);
            let entered = self.member_of(recv, "entered", range, range);
            let local = self.add_local(name, ty, false, false);
            self.body.locals[local.0 as usize].def = Some(range);
            self.pending.push(Stmt::Let { local, init: Some(entered) });
            let func = self.cx.hir.trait_def(closeable).members[0].func;
            let recv = self.alloc(ExprKind::Local(hidden), scope_ty, span.range);
            let call = ExprKind::Call {
                func,
                receiver: Some(recv),
                args: Vec::new(),
                defaults: Vec::new(),
                targs: vec![scope_ty],
            };
            let close = self.alloc(call, Ty::Unit, span.range);
            return Some(Stmt::Use { local: hidden, init: scope, close });
        }
        if self.trait_args(ty, closeable).is_none() {
            let shown = self.show(ty);
            let help = if self.cx.hir.inner(ty).is_some() {
                "`use` needs the object itself: handle null first, for example with `?`".to_string()
            } else {
                format!("`use` closes what it binds; implement `Closeable` for `{shown}`, or bind it with `let`")
            };
            self.error_help(self.range(init), format!("`{shown}` is not `Closeable`"), help);
            return Some(Stmt::Expr(init));
        }
        if self.scopes.in_last(&name) {
            self.error_help(range, format!("`{name}` is already declared in this block"), "give it another name");
        }
        let local = self.add_local(name, ty, false, false);
        self.body.locals[local.0 as usize].def = Some(range);
        self.tag_from(local, init);
        let func = self.cx.hir.trait_def(closeable).members[0].func;
        let span = self.span(range);
        let recv = self.alloc(ExprKind::Local(local), ty, span.range);
        let call =
            ExprKind::Call { func, receiver: Some(recv), args: Vec::new(), defaults: Vec::new(), targs: vec![ty] };
        let close = self.alloc(call, Ty::Unit, span.range);
        Some(Stmt::Use { local, init, close })
    }

    /// `let (x, y) = point`: the value into a temporary, then a binding for
    /// each name of the pattern (chapter 3.1).
    fn destructuring_let(&mut self, node: &SyntaxNode, pat: &SyntaxNode, mutable: bool) -> Option<Stmt> {
        let declared = written_type(node).map(|t| self.cx.resolve_type(self.file, &t, self.self_adt));
        let Some(init) = initializer(node) else {
            self.error(node.text_range(), "a binding that takes a value apart needs the value: `let (a, b) = pair`");
            return None;
        };
        let init = match declared {
            Some(t) => self.expr(&init, Expect::Ty(t)),
            None => self.expr(&init, Expect::Infer),
        };
        let ty = declared.unwrap_or(self.ty(init));
        let tmp = self.temp(ty);
        self.tag_from(tmp, init);
        let lets = self.let_pattern(pat, ty, tmp, mutable);
        self.pending.extend(lets);
        Some(Stmt::Let { local: tmp, init: Some(init) })
    }

    fn local_decl(&mut self, node: &SyntaxNode) -> Option<Stmt> {
        if let Some(t) = token(node, LAZY_KW) {
            self.error_help(
                t.text_range(),
                "a `lazy let` is written at the top of a file, or at the start of an annotation's wrap block",
                "compute it with `let`, or give a lambda: `let f = { -> compute() }`",
            );
            return None;
        }
        let mutable = token(node, VAR_KW).is_some();
        let pat = node.children().next()?;
        let name = match pat.kind() {
            BIND_PAT if token(&pat, IS_KW).is_none() => Some(name_of(&pat)?),
            WILDCARD_PAT => None,
            _ => return self.destructuring_let(node, &pat, mutable),
        };
        // `let p: Port = e`: a variable keeps the condition of its type
        // (32.2).
        let mut whole = Within::default();
        let declared = written_type(node).map(|t| self.written_whole(&t, &mut whole));
        let cond = whole.own;
        let Some(init) = initializer(node) else {
            return self.deferred_let(node, name, declared, whole, mutable);
        };
        let init = match declared {
            Some(t) => self.expr(&init, Expect::Ty(t)),
            None => self.expr(&init, Expect::Infer),
        };
        let given = match cond {
            Some(c) => {
                self.hold(init, c);
                Some(c)
            }
            // `let p = defaultPort()`: what the call ensures.
            None => match self.kind(init) {
                ExprKind::Call { func, .. } if !mutable => self.cx.hir.ret_conds.get(func).copied(),
                _ => None,
            },
        };
        let mut ty = declared.unwrap_or(self.ty(init));
        if ty == Ty::Null {
            self.error_help(
                self.range(init),
                "the type of `null` alone is unknown",
                "write the type: `let x: Type? = null`",
            );
            ty = Ty::Error;
        }
        let Some((name, range)) = name else {
            self.body.discarded.push(init);
            return Some(Stmt::Expr(init));
        };
        if self.scopes.in_last(&name) {
            self.error_help(
                range,
                format!("`{name}` is already declared in this block"),
                "give it another name, or assign to the existing binding",
            );
        }
        let local = self.add_local(name, ty, mutable, false);
        self.body.locals[local.0 as usize].def = Some(range);
        if let Some(c) = given {
            self.meets(local, c);
        }
        // The type written says what the variable keeps, even nothing.
        if declared.is_some() {
            self.written.push((local, whole));
        }
        if !mutable {
            self.tag_from(local, init);
        }
        if mutable
            && let ExprKind::Field { base, .. } = self.body.exprs[init.0 as usize].kind
            && let Some((adt, _)) = self.cx.hir.adt_of(self.ty(base))
            && self.cx.hir.adt(adt).name == "Kept"
            && self.cx.pkgs.names[self.cx.adt_pkg[adt.0 as usize]] == crate::live::PACKAGE
        {
            self.kept.push(local);
        }
        Some(Stmt::Let { local, init: Some(init) })
    }

    /// `let x: T` with no value: assigned later, once on each path, before
    /// it is read (3.1). It is kept as a `T?` that starts as `null` and is
    /// read as `T`, which `assigned::check` proves sound when the body is done.
    fn deferred_let(
        &mut self,
        node: &SyntaxNode,
        name: Option<(String, TextRange)>,
        declared: Option<Ty>,
        whole: Within,
        mutable: bool,
    ) -> Option<Stmt> {
        let range = node.text_range();
        let Some((name, nrange)) = name else {
            self.error(range, "`let _` needs a value");
            return None;
        };
        if mutable {
            self.error_help(
                nrange,
                format!("the `var` `{name}` needs a starting value"),
                format!("give it one: `var {name} = ...`, or declare it `let {name}: Type` and assign it once"),
            );
            self.add_local(name, Ty::Error, true, false);
            return None;
        }
        let Some(ty) = declared else {
            self.error_help(
                nrange,
                format!("`{name}` has no value, so its type must be written"),
                format!("write it: `let {name}: Type`"),
            );
            self.add_local(name, Ty::Error, false, false);
            return None;
        };
        if self.scopes.in_last(&name) {
            self.error_help(
                nrange,
                format!("`{name}` is already declared in this block"),
                "give it another name, or assign to the existing binding",
            );
        }
        let nullable = ty == Ty::Error || self.cx.hir.inner(ty).is_some();
        let held = if nullable { ty } else { self.cx.hir.nullable(ty) };
        let local = self.add_local(name, held, false, false);
        self.body.locals[local.0 as usize].def = Some(nrange);
        self.deferred.push((local, ty));
        self.tag_later(local);
        let whole = if nullable { whole } else { Within::of(None, vec![whole]) };
        self.keeps(local, whole);
        if !nullable {
            // Read as `T`: the check proves it is assigned by then.
            self.narrow.push((local, ty));
        }
        let none = self.alloc(ExprKind::Lit(Lit::Null), held, range);
        Some(Stmt::Let { local, init: Some(none) })
    }

    /// `x = value` on a `let x: T` declared without a value.
    fn deferred_assign(
        &mut self,
        lhs: &SyntaxNode,
        op: &dovy_syntax::SyntaxToken,
        rhs: Option<SyntaxNode>,
    ) -> Option<Option<Stmt>> {
        if lhs.kind() != PATH_EXPR {
            return None;
        }
        let l = self.lookup_local(&lhs.text().to_string())?;
        let &(_, ty) = self.deferred.iter().find(|(d, _)| *d == l)?;
        let Some(rhs) = rhs else { return Some(None) };
        if op.kind() != EQ {
            let name = self.body.locals[l.0 as usize].name.clone();
            self.error_help(
                op.text_range(),
                format!("`{name}` is declared with `let`, so it is assigned once, with `=`"),
                format!("declare it with `var {name}`"),
            );
            self.expr(&rhs, Expect::Infer);
            return Some(None);
        }
        let value = self.expr(&rhs, Expect::Ty(ty));
        self.tag_given(l, value);
        let held = self.body.locals[l.0 as usize].ty;
        if held != ty {
            self.coerce(value, held);
        }
        let target = self.alloc(ExprKind::Local(l), held, lhs.text_range());
        Some(Some(Stmt::Assign { target, value }))
    }

    fn assign(&mut self, node: &SyntaxNode) -> Option<Stmt> {
        let mut parts = node.children();
        let (lhs, rhs) = (parts.next()?, parts.next());
        let op = node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| !t.kind().is_trivia() && t.parent().as_ref() == Some(node))?;
        if lhs.kind() == PATH_EXPR && lhs.text() == "_" {
            let rhs = rhs?;
            let e = self.expr(&rhs, Expect::Infer);
            self.body.discarded.push(e);
            return Some(Stmt::Expr(e));
        }
        if !self.deferred.is_empty()
            && let Some(done) = self.deferred_assign(&lhs, &op, rhs.clone())
        {
            return done;
        }
        if matches!(lhs.kind(), TUPLE_EXPR) {
            if op.kind() != EQ {
                self.error(op.text_range(), format!("`{}` does not take values apart; use `=`", op.text()));
                return None;
            }
            return self.tuple_assign(&lhs, &rhs?);
        }
        if lhs.kind() == INDEX_EXPR {
            // `a[i] = v` is `a.set(i, v)`.
            let rhs = rhs?;
            if op.kind() != EQ {
                return self.index_compound(node, &lhs, &rhs, &op);
            }
            if token(&lhs, QUESTION_BRACK).is_some() {
                self.optional_target(&lhs);
                return None;
            }
            let mut kids = lhs.children();
            let base = kids.next()?;
            let args: Vec<ast::Arg> = kids.filter_map(ast::Arg::cast).collect();
            let recv = self.expr(&base, Expect::Infer);
            if let Some(text) = self.single_lookup(recv, &lhs, &base, &args, &rhs) {
                // One lookup instead of two (chapter 27.4).
                self.extra_arg = Some(rhs.clone());
                self.update_rhs = Some((rhs, text));
                let call = self.index_call(recv, "update", &args, lhs.text_range(), Expect::Discard);
                self.extra_arg = None;
                self.update_rhs = None;
                return Some(Stmt::Expr(call));
            }
            self.extra_arg = Some(rhs);
            let call = self.index_call(recv, "set", &args, lhs.text_range(), Expect::Discard);
            self.extra_arg = None;
            return Some(Stmt::Expr(call));
        }
        // `ps[i].x = v` on an element that is a value: the element is
        // taken out, changed and stored again. Its index is computed once.
        let element = element_of(&lhs).filter(|e| !self.object_element(e));
        let start = self.cx.diags.len();
        let mark = self.given_locals.len();
        let mut stmts = match &element {
            Some(e) => self.index_temps(e, rhs.as_ref().is_none_or(quiet)),
            None => Vec::new(),
        };
        let target = self.expr(&lhs, Expect::Infer);
        let taken = match &element {
            Some(e) if self.assignable(target).is_err() => self.take_element(target, e),
            _ => None,
        };
        let stmt = self.assign_to(target, &op, rhs);
        let Some((element, local, taking)) = taken else {
            self.given_locals.truncate(mark);
            if stmts.is_empty() {
                return stmt;
            }
            stmts.extend(stmt);
            return Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, node.text_range())));
        };
        stmts.push(taking);
        stmts.extend(stmt);
        let ty = self.body.locals[local.0 as usize].ty;
        let changed = self.alloc(ExprKind::Local(local), ty, element.text_range());
        let store = self.store_element(&element, changed, start);
        self.given_locals.truncate(mark);
        stmts.push(Stmt::Expr(store));
        Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, node.text_range())))
    }

    /// For `xs[i].a.b` whose element `xs[i]` is a value read by `get`:
    /// a `var` temporary that takes the element, on which the fields are
    /// then changed, with the statement that fills it.
    fn take_element(&mut self, target: ExprId, element: &SyntaxNode) -> Option<(SyntaxNode, LocalId, Stmt)> {
        let (mut at, mut inner) = (target, None);
        while let ExprKind::Field { base, .. } = *self.kind(at) {
            inner = Some(at);
            at = base;
        }
        let inner = inner?;
        let ty = self.ty(at);
        let (adt, _) = self.cx.hir.adt_of(ty)?;
        if !matches!(self.kind(at), ExprKind::Call { .. })
            || !matches!(self.cx.hir.adts[adt.0 as usize].kind, AdtKind::Value | AdtKind::Enum)
        {
            return None;
        }
        let base = element.children().next()?;
        if !quiet(&base) {
            self.not_yet(base.text_range(), "changing a field of an element of a computed collection");
            return None;
        }
        let local = self.temp(ty);
        self.body.locals[local.0 as usize].mutable = true;
        let read = self.alloc(ExprKind::Local(local), ty, self.range(at));
        if let ExprKind::Field { base, .. } = &mut self.body.exprs[inner.0 as usize].kind {
            *base = read;
        }
        Some((element.clone(), local, Stmt::Let { local, init: Some(at) }))
    }

    /// Whether `element` (`xs[f()]`) is an object of a list: it is not
    /// stored again, so its index is computed once where it stands, after
    /// the list is read (25.5).
    fn object_element(&mut self, element: &SyntaxNode) -> bool {
        let computed = |a: ast::Arg| a.syntax().children().any(|n| n.kind() != LITERAL && !replayable(&n));
        let mut kids = element.children();
        let Some(base) = kids.next().filter(quiet) else { return false };
        if !kids.filter_map(ast::Arg::cast).any(computed) {
            return false;
        }
        let probe = self.cx.diags.len();
        let held = self.expr(&base, Expect::Infer);
        let held = self.ty(held);
        self.cx.diags.truncate(probe);
        let hir = &self.cx.hir;
        let Some((list, args)) = hir.adt_of(held) else { return false };
        Some(list) == hir.list
            && args
                .first()
                .and_then(|t| hir.adt_of(*t))
                .is_some_and(|(a, _)| matches!(hir.adts[a.0 as usize].kind, AdtKind::Class) && Some(a) != hir.list)
    }

    /// The index expressions of `element` (`xs[f()]`) that cannot be
    /// computed twice, each computed into a temporary that the reads of
    /// its node then give. `quiet`: what runs between the two uses of the
    /// index calls nothing, so an index made of names still has its value.
    fn index_temps(&mut self, element: &SyntaxNode, quiet: bool) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        for arg in element.children().skip(1).filter_map(ast::Arg::cast) {
            for n in arg.syntax().children() {
                if n.kind() != LITERAL && !(quiet && replayable(&n)) {
                    let e = self.expr(&n, Expect::Infer);
                    let local = self.temp(self.ty(e));
                    stmts.push(Stmt::Let { local, init: Some(e) });
                    self.given_locals.push((n.text_range(), local));
                }
            }
        }
        stmts
    }

    /// `xs[i] = value` for the element `xs[i]`, with `value` already
    /// checked.
    fn store_element(&mut self, element: &SyntaxNode, value: ExprId, start: usize) -> ExprId {
        let range = element.text_range();
        let before = self.cx.diags.len();
        let mut kids = element.children();
        let Some(base) = kids.next() else { return self.error_expr(range) };
        let args: Vec<ast::Arg> = kids.filter_map(ast::Arg::cast).collect();
        let recv = self.expr(&base, Expect::Infer);
        // The value stands where `set` takes its last argument: `element`
        // names it, and is never checked itself.
        self.given = Some((range, value));
        self.extra_arg = Some(element.clone());
        let call = self.index_call(recv, "set", &args, range, Expect::Discard);
        self.extra_arg = None;
        self.given = None;
        // The collection and its index are checked here a second time:
        // what was reported about them since `start` is not said twice.
        let mut at = before;
        while at < self.cx.diags.len() {
            let (again, first) = (&self.cx.diags[at], &self.cx.diags[start..before]);
            if first.iter().any(|d| d.file == again.file && d.range == again.range && d.message == again.message) {
                self.cx.diags.remove(at);
            } else {
                at += 1;
            }
        }
        call
    }

    /// `xs[i] op= v`: `xs[i] = xs[i] op v`, with an index that is more
    /// than names, literals and operators computed once.
    fn index_compound(
        &mut self,
        node: &SyntaxNode,
        lhs: &SyntaxNode,
        rhs: &SyntaxNode,
        op: &SyntaxToken,
    ) -> Option<Stmt> {
        if op.kind() == QUESTION2_EQ {
            return self.index_null_assign(node, lhs, rhs);
        }
        let Some(kind) = compound_op(op.kind()) else {
            self.not_yet(op.text_range(), &format!("`{}`", op.text()));
            return None;
        };
        if token(lhs, QUESTION_BRACK).is_some() {
            self.optional_target(lhs);
            return None;
        }
        let base = lhs.children().next()?;
        if !quiet(&base) {
            self.not_yet(base.text_range(), &format!("`{}` on an element of a computed collection", op.text()));
            return None;
        }
        // A map's `m[key]` is `null` for an absent key: there is nothing
        // to add to. The base is a plain name or field, checked again below.
        let probe = self.cx.diags.len();
        let held = self.expr(&base, Expect::Infer);
        let held = self.ty(held);
        self.cx.diags.truncate(probe);
        if self.cx.hir.adt_of(held).is_some_and(|(a, _)| Some(a) == self.cx.hir.map) {
            let text = op.text();
            self.error_help(
                node.text_range(),
                format!("`{text}` on a map's entry: `map[key]` is `null` when the map has no such key"),
                "say what an absent key counts as: `map[key] = (map[key] ?? 0) + 1`, which finds the entry once",
            );
            return None;
        }
        let start = self.cx.diags.len();
        let mark = self.given_locals.len();
        let mut stmts = self.index_temps(lhs, quiet(rhs));
        let text = op.text().trim_end_matches('=');
        let sum = self.binary_of(kind, text, lhs, rhs, Expect::Infer, node.text_range());
        let store = self.store_element(lhs, sum, start);
        self.given_locals.truncate(mark);
        if stmts.is_empty() {
            return Some(Stmt::Expr(store));
        }
        stmts.push(Stmt::Expr(store));
        Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, node.text_range())))
    }

    /// `m[k] ??= v` (7.6): `m[k] = v` when `m[k]` is null, a map's absent
    /// key or a null element; an index that is more than names, literals
    /// and operators is computed once.
    fn index_null_assign(&mut self, node: &SyntaxNode, lhs: &SyntaxNode, rhs: &SyntaxNode) -> Option<Stmt> {
        if token(lhs, QUESTION_BRACK).is_some() {
            self.optional_target(lhs);
            return None;
        }
        let base = lhs.children().next()?;
        if !quiet(&base) {
            self.not_yet(base.text_range(), "`??=` on an element of a computed collection");
            return None;
        }
        let range = node.text_range();
        let start = self.cx.diags.len();
        let mark = self.given_locals.len();
        let mut stmts = self.index_temps(lhs, quiet(rhs));
        let read = self.expr(lhs, Expect::Infer);
        let rt = self.ty(read);
        let Some(inner) = self.cx.hir.inner(rt) else {
            if rt != Ty::Error {
                let shown = self.show(rt);
                self.error_help(
                    lhs.text_range(),
                    format!("`??=` sets what may be null, and this element is {}, never null", a(shown.as_str())),
                    "assign it with `=`",
                );
            }
            self.given_locals.truncate(mark);
            return None;
        };
        let value = self.expr(rhs, Expect::Ty(inner));
        let store = self.store_element(lhs, value, start);
        self.given_locals.truncate(mark);
        let cond = self.alloc(ExprKind::IsNull { value: read, negated: false }, Ty::Bool, range);
        let then = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(store)], tail: None }, Ty::Unit, range);
        stmts.push(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)));
        Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)))
    }

    /// `target op rhs` for an assignment operator, `target` checked.
    fn assign_to(&mut self, target: ExprId, op: &SyntaxToken, rhs: Option<SyntaxNode>) -> Option<Stmt> {
        if let Some(f) = self.setter_of(target) {
            return self.set_through(target, f, op, rhs);
        }
        if let Some(g) = self.guarded_around(target) {
            return self.assign_part(target, g, op, rhs);
        }
        let target_ty = self.ty(target);
        let ok = self.check_assignable(target);
        let rhs = rhs?;
        if op.kind() == QUESTION2_EQ {
            return self.null_assign(target, op, &rhs, ok);
        }
        let bin = match op.kind() {
            EQ => None,
            k => match compound_op(k) {
                Some(b) => Some(b),
                None => {
                    self.not_yet(op.text_range(), &format!("`{}`", op.text()));
                    return None;
                }
            },
        };
        // `a += b` with an operator trait is `a = a.add(b)`, the target
        // read once more: a local, so reading it again is free of effects.
        if let Some(kind) = bin
            && let Some((func, rhs_ty, out, targs)) = self.operator_impl(kind, target_ty)
        {
            let Some(read) = self.reread(target) else {
                self.not_yet(op.text_range(), &format!("`{}` on an element with an operator trait", op.text()));
                return None;
            };
            let value = self.expr(&rhs, Expect::Ty(rhs_ty));
            if !ok {
                return None;
            }
            let call =
                ExprKind::Call { func, receiver: Some(read), args: vec![(0, value)], defaults: Vec::new(), targs };
            let call = self.alloc(call, out, op.text_range());
            self.coerce(call, target_ty);
            return Some(self.assign_held(target, call));
        }
        let value = self.expr(&rhs, Expect::Ty(target_ty));
        if !ok {
            return None;
        }
        match bin {
            None => Some(self.assign_held(target, value)),
            Some(op_kind) => {
                let ty = self.binary_result(op_kind, op.text(), target, value, op.text_range());
                if op_kind == BinOp::Pow && matches!(ty, Ty::Float(_)) {
                    // `x **= y` is `x = x.pow(y)`, on a variable.
                    let Some(read) = self.reread(target) else {
                        self.not_yet(op.text_range(), "`**=` on an element");
                        return None;
                    };
                    let call = self.float_pow(read, value, ty, op.text_range());
                    return Some(self.assign_held(target, call));
                }
                if let Some(kept) = self.kept_compound(target, op_kind, value, op.text_range()) {
                    return Some(kept);
                }
                // `p += 1` is `p = p + 1`, whose value is checked first.
                let mut stmts = Vec::new();
                if (self.assigned_cond(target).is_some() || self.whole_held(target).is_some())
                    && self.settle_instance(target, &mut stmts)
                    && let Some(read) = self.reread(target)
                {
                    let range = self.range(target).cover(self.range(value));
                    let sum = self.alloc(ExprKind::Binary(op_kind, read, value), target_ty, range);
                    let changed = self.assign_held(target, sum);
                    return Some(self.after(stmts, changed, range));
                }
                Some(Stmt::CompoundAssign { target, op: op_kind, value })
            }
        }
    }

    /// The target of `a.b op= v` read once more, for `a.b = a.b.op(v)`:
    /// a local or fields of a local, so reading it again has no effect.
    /// `x ??= v` (7.6): `x = v` when `x` is null, `x` being a `T?`.
    fn null_assign(&mut self, target: ExprId, op: &SyntaxToken, rhs: &SyntaxNode, ok: bool) -> Option<Stmt> {
        let ty = self.ty(target);
        let range = op.text_range();
        if ty == Ty::Error {
            return None;
        }
        if self.cx.hir.inner(ty).is_none() {
            let shown = self.show(ty);
            self.error_help(
                range,
                format!("`??=` sets what may be null, and this is {}, never null", a(shown.as_str())),
                "assign it with `=`",
            );
            return None;
        }
        let value = self.expr(rhs, Expect::Ty(ty));
        let Some(read) = self.reread(target) else {
            self.not_yet(range, "`??=` on an element");
            return None;
        };
        if !ok {
            return None;
        }
        let cond = self.alloc(ExprKind::IsNull { value: read, negated: false }, Ty::Bool, range);
        let then =
            self.alloc(ExprKind::Block { stmts: vec![Stmt::Assign { target, value }], tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)))
    }

    fn reread(&mut self, target: ExprId) -> Option<ExprId> {
        let (ty, range) = (self.ty(target), self.range(target));
        match *self.kind(target) {
            ExprKind::Local(l) => Some(self.alloc(ExprKind::Local(l), ty, range)),
            ExprKind::Field { base, index } => {
                let base = self.reread(base)?;
                Some(self.alloc(ExprKind::Field { base, index }, ty, range))
            }
            _ => None,
        }
    }

    /// Report, once, why `target` cannot be assigned to.
    fn check_assignable(&mut self, target: ExprId) -> bool {
        match self.assignable(target) {
            Ok(()) => true,
            Err((msg, help)) => {
                let range = self.range(target);
                match help {
                    Some(h) => self.error_help(range, msg, h),
                    None => self.error(range, msg),
                }
                false
            }
        }
    }

    /// Whether the `mut fun` `f` can be called on `recv`: on what can be
    /// assigned, and on a list that is an element of such a list, which
    /// it changes where it is (chapter 4.3).
    fn changeable(&self, recv: ExprId, f: FuncId) -> Result<(), (String, Option<String>)> {
        if !self.row_of_rows(recv) {
            return self.assignable(recv);
        }
        // The element is found after the arguments are evaluated, and
        // nothing else may run until the call ends: no lambda.
        if self.cx.hir.funcs[f.0 as usize].params.iter().any(|p| matches!(p.ty, Ty::Fn(_) | Ty::Dyn(_))) {
            return Err((
                "it takes a function, which could change the list this element is in while it runs".into(),
                Some("take the element out into a `var`, change it and store it back".into()),
            ));
        }
        let mut at = recv;
        while self.row_of_rows(at) {
            let ExprKind::Call { receiver: Some(r), .. } = *self.kind(at) else { unreachable!() };
            at = r;
        }
        match self.kind(at) {
            ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::Error => self.assignable(at),
            _ => Err(("this changes an element of a temporary list, which is then lost".into(), None)),
        }
    }

    /// Whether `e` is `rows[i]`, read by the list's own `get`, with
    /// elements that are lists themselves.
    fn row_of_rows(&self, e: ExprId) -> bool {
        let ExprKind::Call { func, receiver: Some(r), ref args, ref defaults, .. } = *self.kind(e) else {
            return false;
        };
        let def = &self.cx.hir.funcs[func.0 as usize];
        let list = self.cx.hir.list;
        let is_list = |t: Ty| self.cx.hir.adt_of(t).is_some_and(|(a, _)| Some(a) == list);
        matches!(def.kind, FuncKind::Method { adt, mutates: false } if Some(adt) == list)
            && def.name.rsplit('.').next() == Some("get")
            && args.len() == 1
            && defaults.is_empty()
            && is_list(self.ty(r))
            && is_list(self.ty(e))
    }

    fn assignable(&self, target: ExprId) -> Result<(), (String, Option<String>)> {
        match *self.kind(target) {
            ExprKind::Error => Ok(()),
            ExprKind::Local(l) => {
                let local = &self.body.locals[l.0 as usize];
                if local.mutable {
                    Ok(())
                } else if local.is_self {
                    Err((
                        "this method changes `self`".into(),
                        Some("declare it `mut fun`; it can then be called only on a `var`".into()),
                    ))
                } else if self.body.params.contains(&l) && !self.in_ctor {
                    Err((format!("`{}` is a parameter, and parameters cannot be assigned", local.name), None))
                } else if self.in_ctor && self.body.params.contains(&l) {
                    Err((
                        format!("`{}` is not a `var` field", local.name),
                        Some("declare it `var` in the header".into()),
                    ))
                } else {
                    Err((
                        format!("`{}` is declared with `let`, so it cannot be assigned", local.name),
                        Some(format!("declare it with `var {}`", local.name)),
                    ))
                }
            }
            ExprKind::Field { base, index } => {
                let Some((adt, _)) = self.cx.hir.adt_of(self.ty(base)) else { return Ok(()) };
                let def = &self.cx.hir.adts[adt.0 as usize];
                let field = &def.fields[index];
                let inside = self.self_adt == Some(adt) || self.tests_see(adt);
                if !inside && self.cx.member_vis[adt.0 as usize].get(&field.name) == Some(&Vis::PubRead) {
                    return Err((
                        format!("`{}` is `pub(read)`, so only `{}` can assign it", field.name, def.name),
                        None,
                    ));
                }
                if !inside && self.cx.read_only.contains(&adt) {
                    return Err((format!("`{}` is `pub(read)`, so only `{}` can change it", def.name, def.name), None));
                }
                match def.kind {
                    AdtKind::Class if field.mutable => Ok(()),
                    AdtKind::Class => Err((
                        format!("`{}` is not a `var` field of `{}`", field.name, def.name),
                        Some(format!("declare it `var {}`", field.name)),
                    )),
                    AdtKind::Value | AdtKind::Enum => match self.kind(base) {
                        ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::Error => {
                            self.assignable(base).map_err(|(m, h)| {
                                if let ExprKind::Local(l) = self.kind(base) {
                                    let local = &self.body.locals[l.0 as usize];
                                    if !local.is_self && !self.body.params.contains(l) {
                                        return (
                                            format!(
                                                "`{}` is declared with `let`, so its fields cannot change",
                                                local.name
                                            ),
                                            Some(format!("declare it with `var {}`", local.name)),
                                        );
                                    }
                                }
                                (m, h)
                            })
                        }
                        _ => Err((
                            "this changes a field of a temporary value, which is then lost".into(),
                            Some("store the value in a `var` first".into()),
                        )),
                    },
                }
            }
            ExprKind::Call { func, .. }
                if matches!(self.cx.sources[func.0 as usize], Source::Const { .. } | Source::LazyGetter { .. })
                    && self.cx.members.iter().any(|m| m.values().any(|v| *v == Member::StaticGetter(func))) =>
            {
                Err((
                    "a `static const` or `static lazy let` of a type is computed once and cannot be assigned".into(),
                    Some("for state that changes, keep a `shared class` or an `Atomic` in a `static lazy let`".into()),
                ))
            }
            ExprKind::Call { func, .. } if self.cx.trait_statics.values().any(|(f, _)| *f == func) => Err((
                "a `static const` or `static lazy let` of a trait is computed once and cannot be assigned".into(),
                Some("for state that changes, keep a `shared class` or an `Atomic` in a `static lazy let`".into()),
            )),
            ExprKind::Call { func, .. }
                if self.cx.members.iter().any(|m| {
                    m.values().any(|v| matches!(v, Member::Getter(f) | Member::StaticGetter(f) if *f == func))
                }) =>
            {
                Err(("a property without a setter cannot be assigned".into(), None))
            }
            _ => Err(("this cannot be assigned to".into(), None)),
        }
    }

    // --------------------------------------------------------------- loops

    /// A loop begins: it takes the label just read, if any.
    fn push_loop(&mut self) {
        let label = self.loop_label.take();
        self.loops.push(Loop { has_break: false, label, unrolled: false });
    }

    /// `break` or `continue` of the open loop `at`. A `comptime for` is a
    /// loop of one turn around another for each item, so both leave one.
    fn jump(&mut self, at: usize, is_break: bool, range: TextRange) -> ExprId {
        let unrolled = self.loops[at].unrolled;
        let at = if unrolled && !is_break { at + 1 } else { at };
        let leaves = is_break || unrolled;
        self.loops[at].has_break |= leaves;
        let depth = (self.loops.len() - 1 - at) as u32;
        self.alloc(if leaves { ExprKind::Break(depth) } else { ExprKind::Continue(depth) }, Ty::Never, range)
    }

    /// The label of a loop about to be checked (`outer` of `outer: for`),
    /// after checking that no enclosing loop has it too.
    fn read_label(&mut self, node: &SyntaxNode) {
        self.loop_label = None;
        let Some(label) = child(node, LABEL) else { return };
        let Some((name, range)) = name_of(&label) else { return };
        if self.loops.iter().any(|l| l.label.as_deref() == Some(name.as_str())) {
            self.error_help(
                range,
                format!("a loop inside the loop `{name}` cannot be labelled `{name}` too"),
                "give it another label".to_string(),
            );
        }
        self.loop_label = Some(name);
    }

    fn while_loop(&mut self, node: &SyntaxNode) -> ExprId {
        self.read_label(node);
        let mut parts = node.children().filter(|n| n.kind() != LABEL);
        let cond = match parts.next() {
            Some(c) if c.kind() != BLOCK => self.expr(&c, Expect::Ty(Ty::Bool)),
            _ => self.error_expr(node.text_range()),
        };
        self.push_loop();
        let body = match child(node, BLOCK) {
            Some(b) => self.block(&b, Expect::Discard),
            None => self.error_expr(node.text_range()),
        };
        let l = self.loops.pop().unwrap();
        let forever = matches!(self.kind(cond), ExprKind::Lit(Lit::Bool(true)));
        let ty = if forever && !l.has_break { Ty::Never } else { Ty::Unit };
        self.alloc(ExprKind::While { cond, body }, ty, node.text_range())
    }

    fn for_loop(&mut self, node: &SyntaxNode) -> ExprId {
        // In an annotation's check (13.9), a loop over what reflection
        // lists is unrolled, as `comptime for`.
        if self.in_check()
            && let Some(head) = node.children().filter(|n| n.kind() != LABEL).nth(1)
            && self.meta_list(&head).is_some()
        {
            return self.comptime_for(node, node.text_range());
        }
        self.for_pat = None;
        self.for_facts = None;
        self.read_label(node);
        let parts: Vec<SyntaxNode> = node.children().filter(|n| n.kind() != LABEL).collect();
        let (Some(pat), Some(head)) = (parts.first(), parts.get(1)) else {
            return self.error_expr(node.text_range());
        };
        self.for_name = name_of(pat).map(|(_, r)| r);
        let name = match pat.kind() {
            BIND_PAT if token(pat, IS_KW).is_none() => name_of(pat).map(|(n, _)| n),
            WILDCARD_PAT => None,
            _ => {
                if head.kind() == RANGE_EXPR {
                    self.error_help(
                        pat.text_range(),
                        "a range gives integers, which cannot be taken apart",
                        "name the integer: `for i in a..b`",
                    );
                    return self.error_expr(node.text_range());
                }
                self.for_pat = Some(pat.clone());
                None
            }
        };
        let ends: Vec<SyntaxNode> = head.children().collect();
        if head.kind() != RANGE_EXPR {
            return self.for_each(node, name, head, &parts);
        }
        if ends.len() != 2 || ends[0].text_range().start() != head.text_range().start() {
            self.not_yet(head.text_range(), "`for` over anything but a range of integers `a..b` or `a..<b`");
            return self.error_expr(node.text_range());
        }
        let inclusive = token(head, DOT2).is_some();
        let (start, end) = self.operands(&ends[0], &ends[1], Expect::Infer);
        let ty = self.same_type(start, end, "..", head.text_range());
        if !matches!(ty, Ty::Int(_) | Ty::Error) {
            self.not_yet(head.text_range(), &format!("`for` over a range of `{}`", self.show(ty)));
        }
        self.scopes.push();
        let var = match name {
            Some(n) => self.loop_var(n, ty),
            None => self.temp(ty),
        };
        self.push_loop();
        let body = match parts.iter().find(|n| n.kind() == BLOCK) {
            Some(b) => self.block(b, Expect::Discard),
            None => self.error_expr(node.text_range()),
        };
        self.loops.pop();
        self.scopes.pop();
        self.alloc(ExprKind::ForRange { var, start, end, inclusive, body }, Ty::Unit, node.text_range())
    }

    /// `for x in source` over anything with `iterator()`, whose result has
    /// `next(): T?`: `var it = source.iterator()`, then
    /// `while true { let x = it.next() ?? break ... }`.
    fn for_iterator(
        &mut self,
        node: &SyntaxNode,
        name: Option<String>,
        source: ExprId,
        parts: &[SyntaxNode],
    ) -> ExprId {
        let range = node.text_range();
        let iter = self.method_of(source, "iterator", range, &[], range, Expect::Infer);
        let it_ty = self.ty(iter);
        self.scopes.push();
        let it = self.add_local("<iterator>".into(), it_ty, true, false);
        let it_ref = self.alloc(ExprKind::Local(it), it_ty, range);
        self.own_iterator = true;
        let next = self.method_of(it_ref, "next", range, &[], range, Expect::Infer);
        self.own_iterator = false;
        let next_ty = self.ty(next);
        let elem = match self.cx.hir.inner(next_ty) {
            Some(t) => t,
            None if next_ty == Ty::Error => Ty::Error,
            None => {
                let shown = self.show(next_ty);
                self.error(
                    range,
                    format!(
                        "`next()` of the iterator gives `{shown}`, and `for` needs a nullable type: null ends the loop"
                    ),
                );
                Ty::Error
            }
        };
        let var = match name {
            Some(n) => self.loop_var(n, elem),
            None => self.temp(elem),
        };
        let stop = self.alloc(ExprKind::Break(0), Ty::Never, range);
        let value = self.alloc(ExprKind::Elvis { value: next, default: stop }, elem, range);
        self.push_loop();
        let body = self.for_body(var, elem, parts, range);
        self.loops.pop();
        self.scopes.pop();
        let step = vec![Stmt::Let { local: var, init: Some(value) }, Stmt::Expr(body)];
        let step = self.alloc(ExprKind::Block { stmts: step, tail: None }, Ty::Unit, range);
        let yes = self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range);
        let looped = self.alloc(ExprKind::While { cond: yes, body: step }, Ty::Unit, range);
        let stmts = vec![Stmt::Let { local: it, init: Some(iter) }];
        let written = self.alloc(ExprKind::Block { stmts, tail: Some(looped) }, Ty::Unit, range);
        match self.live_lanes(source, var, elem, body, range) {
            Some((live, list)) => {
                self.body.live_lanes.push((live, list, written));
                live
            }
            None => written,
        }
    }

    /// `for x in array`: over a copy of the array taken when the loop
    /// starts, `for i in 0..<count { let x = copy.get(i) ... }`.
    fn for_array(
        &mut self,
        node: &SyntaxNode,
        name: Option<String>,
        array: ExprId,
        elem: Ty,
        parts: &[SyntaxNode],
    ) -> ExprId {
        let range = node.text_range();
        let at = self.ty(array);
        self.scopes.push();
        let copy = self.add_local("<array>".into(), at, false, false);
        let index = self.add_local("<index>".into(), Ty::INT, false, false);
        let zero = self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range);
        let copy_ref = self.alloc(ExprKind::Local(copy), at, range);
        let end = self.member_of(copy_ref, "count", range, range);
        self.scopes.push();
        let var = match name {
            Some(n) => self.loop_var(n, elem),
            None => self.temp(elem),
        };
        let copy_ref = self.alloc(ExprKind::Local(copy), at, range);
        let i = self.alloc(ExprKind::Local(index), Ty::INT, range);
        let adt = self.cx.hir.array.expect("an array");
        let targs = self.cx.hir.adt_of(at).map(|(_, a)| a.to_vec()).unwrap_or_default();
        let read = match self.cx.members[adt.0 as usize].get("get").copied() {
            Some(Member::Method(get)) => {
                let call = ExprKind::Call {
                    func: get,
                    receiver: Some(copy_ref),
                    args: vec![(0, i)],
                    defaults: Vec::new(),
                    targs,
                };
                self.alloc(call, elem, range)
            }
            _ => self.error_expr(range),
        };
        self.push_loop();
        let body = self.for_body(var, elem, parts, range);
        self.loops.pop();
        self.scopes.pop();
        let step = vec![Stmt::Let { local: var, init: Some(read) }, Stmt::Expr(body)];
        let step = self.alloc(ExprKind::Block { stmts: step, tail: None }, Ty::Unit, range);
        let looped = self.alloc(
            ExprKind::ForRange { var: index, start: zero, end, inclusive: false, body: step },
            Ty::Unit,
            range,
        );
        self.scopes.pop();
        let stmts = vec![Stmt::Let { local: copy, init: Some(array) }];
        self.alloc(ExprKind::Block { stmts, tail: Some(looped) }, Ty::Unit, range)
    }

    /// The body of a `for`; with a pattern such as `(key, value)`, the
    /// element is taken apart first.
    fn for_body(&mut self, var: LocalId, elem: Ty, parts: &[SyntaxNode], range: TextRange) -> ExprId {
        let lets = match self.for_pat.take() {
            Some(p) => {
                if let Some(t) = self.for_facts.take() {
                    self.tag(var, t);
                }
                self.let_pattern(&p, elem, var, false)
            }
            None => Vec::new(),
        };
        let body = match parts.iter().find(|n| n.kind() == BLOCK) {
            Some(b) => self.block(b, Expect::Discard),
            None => self.error_expr(range),
        };
        if lets.is_empty() {
            return body;
        }
        let mut stmts = lets;
        stmts.push(Stmt::Expr(body));
        self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)
    }

    /// `for x in list`.
    fn for_each(&mut self, node: &SyntaxNode, name: Option<String>, head: &SyntaxNode, parts: &[SyntaxNode]) -> ExprId {
        let mut list = self.expr(head, Expect::Infer);
        // A `dyn` gives `dyn` elements: those of a list held, or what the
        // value's language iterates (chapter 15.3).
        if self.is_dyn_value(list)
            && let Some(it) = self.prelude_call("__dynIterate", vec![list], self.range(list))
        {
            list = it;
        }
        // `for x in text.split(sep)`: the pieces one at a time, with no
        // list holding them all (17.4).
        if let ExprKind::Call { func, receiver: Some(text), ref args, ref defaults, .. } = self.body.expr(list).kind
            && args.len() == 1
            && defaults.is_empty()
            && self.cx.hir.func(func).name == "String.split"
            && self.ty(text) == Ty::Str
        {
            let separator = args[0].1;
            if let Some(pieces) = self.prelude_call("__splitting", vec![text, separator], self.range(list)) {
                list = pieces;
            }
        }
        self.for_facts = Some(self.element_facts(list));
        self.for_each_of(node, name, list, parts)
    }

    fn for_each_of(&mut self, node: &SyntaxNode, name: Option<String>, list: ExprId, parts: &[SyntaxNode]) -> ExprId {
        let lt = self.ty(list);
        let head = node.children().filter(|n| n.kind() != LABEL).nth(1).unwrap();
        // A type parameter or a trait type with an `iterator()`, such as an
        // `Iterable<T>` (chapter 28.2).
        let iterable = match lt {
            Ty::Param(p) => self.bound_member(p, "iterator").is_some(),
            t @ Ty::Dyn(_) => self.dyn_member(t, "iterator").is_some(),
            _ => false,
        };
        // An `iterator()` added by `extend`, as on `Range<Int>`.
        let extended = lt != Ty::Error && !self.extensions_for(lt, "iterator").is_empty();
        let elem = match self.cx.hir.adt_of(lt) {
            Some((a, args)) if Some(a) == self.cx.hir.list => args[0],
            Some((a, args)) if Some(a) == self.cx.hir.array => {
                let elem = args[0];
                return self.for_array(node, name, list, elem, parts);
            }
            _ if lt == Ty::Error => Ty::Error,
            Some((a, _)) if self.cx.members[a.0 as usize].contains_key("iterator") => {
                return self.for_iterator(node, name, list, parts);
            }
            None if iterable => return self.for_iterator(node, name, list, parts),
            _ if extended => {
                return self.for_iterator(node, name, list, parts);
            }
            _ => {
                let t = self.show(lt);
                self.error_help(
                    head.text_range(),
                    format!("`for` goes over a range, a list, or something with an `iterator()`, and this is a `{t}`"),
                    "give the type `fun iterator()` returning something with `mut fun next(): T?`",
                );
                return self.error_expr(node.text_range());
            }
        };
        self.scopes.push();
        let named = name.is_some();
        let var = match name {
            Some(n) => self.loop_var(n, elem),
            None => self.temp(elem),
        };
        self.push_loop();
        let body = self.for_body(var, elem, parts, node.text_range());
        self.loops.pop();
        self.scopes.pop();
        // A body that names the pair may read it anywhere.
        if !named && let Some(each) = self.indexed_each(var, list, body, node.text_range()) {
            return each;
        }
        self.alloc(ExprKind::ForEach { var, list, body }, Ty::Unit, node.text_range())
    }

    /// `for (i, x) in xs.indexed()`, with `var` the pair and `body` the
    /// block that takes it apart: the loop over `xs` itself with a counter,
    /// so that no list of pairs is made (28.1). Both go over the elements
    /// `xs` has when the loop starts.
    fn indexed_each(&mut self, var: LocalId, list: ExprId, body: ExprId, range: TextRange) -> Option<ExprId> {
        let ExprKind::Call { func, receiver: Some(source), .. } = self.body.expr(list).kind else { return None };
        if self.cx.hir.func(func).name != "List.indexed" {
            return None;
        }
        let ExprKind::Block { ref stmts, tail: None } = self.body.expr(body).kind else { return None };
        let (Stmt::Expr(inner), lets) = stmts.split_last()? else { return None };
        let (inner, lets) = (*inner, lets.to_vec());
        if lets.is_empty() {
            return None;
        }
        // Each `let` reads the position or the element, or a part of it.
        let mut parts = Vec::new();
        for s in &lets {
            let Stmt::Let { init: Some(init), .. } = s else { return None };
            let mut at = *init;
            loop {
                let ExprKind::Field { base, index } = self.body.expr(at).kind else { return None };
                if matches!(self.body.expr(base).kind, ExprKind::Local(l) if l == var) {
                    parts.push((at, index));
                    break;
                }
                at = base;
            }
        }
        // The name the element is given is the loop's variable itself.
        let whole = lets
            .iter()
            .zip(&parts)
            .position(|(s, &(at, index))| index == 1 && matches!(s, Stmt::Let { init: Some(init), .. } if *init == at));
        let elem = match whole.map(|k| &lets[k]) {
            Some(Stmt::Let { local, .. }) => *local,
            _ => {
                let ty = self.cx.hir.adt_of(self.ty(source)).map_or(Ty::Error, |(_, args)| args[0]);
                self.temp(ty)
            }
        };
        let count = self.temp(Ty::INT);
        self.body.locals[count.0 as usize].mutable = true;
        for &(at, index) in &parts {
            self.body.exprs[at.0 as usize].kind = ExprKind::Local(if index == 0 { count } else { elem });
        }
        let counted = parts.iter().any(|p| p.1 == 0);
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for (k, s) in lets.into_iter().enumerate() {
            if parts[k].1 == 0 {
                first.push(s);
            } else if Some(k) != whole {
                rest.push(s);
            }
        }
        if counted {
            let one = self.alloc(ExprKind::Lit(Lit::Int(1)), Ty::INT, range);
            let target = self.alloc(ExprKind::Local(count), Ty::INT, range);
            first.push(Stmt::CompoundAssign { target, op: BinOp::Add, value: one });
        }
        first.extend(rest);
        let body = if first.is_empty() {
            inner
        } else {
            first.push(Stmt::Expr(inner));
            self.alloc(ExprKind::Block { stmts: first, tail: None }, Ty::Unit, range)
        };
        let each = self.alloc(ExprKind::ForEach { var: elem, list: source, body }, Ty::Unit, range);
        if !counted {
            return Some(each);
        }
        let zero = self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range);
        let stmts = vec![Stmt::Let { local: count, init: Some(zero) }, Stmt::Expr(each)];
        Some(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range))
    }

    // --------------------------------------------------------- expressions

    /// `[a, b, c]`: a `List` of the type the context asks for, or of the
    /// first element's type.
    fn list_lit(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(list) = self.cx.hir.list else {
            self.not_yet(range, "a list");
            return self.error_expr(range);
        };
        let elems: Vec<SyntaxNode> = node.children().collect();
        if let Some(e) = self.array_lit(node, &elems, expect) {
            return e;
        }
        if let Some(e) = self.buildable_lit(node, expect, false) {
            return e;
        }
        let want = expect.hint().map(|h| self.cx.hir.inner(h).unwrap_or(h)).and_then(|h| match self.cx.hir.adt_of(h) {
            Some((a, args)) if a == list => Some(args[0]),
            _ => None,
        });
        let mut ids = Vec::new();
        let elem = match want {
            Some(t) => {
                for e in &elems {
                    ids.push(self.expr(e, Expect::Ty(t)));
                }
                t
            }
            None => {
                let Some(first) = elems.first() else {
                    self.error_help(
                        range,
                        "cannot tell what this empty list holds",
                        "write the type: `let xs: List<Int> = []`",
                    );
                    return self.error_expr(range);
                };
                let f = self.expr(first, Expect::Infer);
                let t = self.ty(f);
                ids.push(f);
                for e in &elems[1..] {
                    ids.push(self.expr(e, Expect::Ty(t)));
                }
                t
            }
        };
        let ty = self.cx.hir.app(list, vec![elem]);
        self.alloc(ExprKind::ListLit(ids), ty, range)
    }

    /// A list or map literal where another collection is expected
    /// (chapter 28.3): a type is built from a literal when it has a static
    /// `of` whose first parameter is a `List` (for `[a, b]`) or a `Map`
    /// (for `[k: v]`) and whose others have defaults. The literal becomes
    /// that list or map, passed to `of`.
    fn buildable_lit(&mut self, node: &SyntaxNode, expect: Expect, map: bool) -> Option<ExprId> {
        let range = node.text_range();
        let h = expect.hint()?;
        let h = self.cx.hir.inner(h).unwrap_or(h);
        let args = self.cx.hir.adt_of(h)?.1.to_vec();
        let (f, want, nparams) = self.builds(h)?;
        let lit = if map && let Some(lit) = self.entries_lit(node, want) {
            lit
        } else {
            let source = if map { self.cx.hir.map } else { self.cx.hir.list };
            if self.cx.hir.adt_of(want).map(|(w, _)| w) != source || source.is_none() {
                return None;
            }
            if map { self.map_lit(node, Expect::Ty(want)) } else { self.list_lit(node, Expect::Ty(want)) }
        };
        Some(self.alloc(
            ExprKind::Call {
                func: f,
                receiver: None,
                args: vec![(0, lit)],
                defaults: (1..nparams).collect(),
                targs: args,
            },
            h,
            range,
        ))
    }

    /// `[k: v, ...]` as a `List<(K, V)>` when that is what `want` is: the
    /// entries become pairs, in order.
    fn entries_lit(&mut self, node: &SyntaxNode, want: Ty) -> Option<ExprId> {
        let range = node.text_range();
        let (l, largs) = self.cx.hir.adt_of(want)?;
        let pair = largs[0];
        if Some(l) != self.cx.hir.list {
            return None;
        }
        let (tuple, targs) = self.cx.hir.adt_of(pair).map(|(a, x)| (a, x.to_vec()))?;
        if Some(tuple) != self.cx.tuple_adt(self.file, range, 2) || targs.len() != 2 {
            return None;
        }
        let (kt, vt) = (targs[0], targs[1]);
        let entries: Vec<SyntaxNode> = node.children().filter(|n| n.kind() == MAP_ENTRY).collect();
        let mut ids = Vec::new();
        for e in entries {
            let mut parts = e.children();
            let k = match parts.next() {
                Some(k) => self.expr(&k, Expect::Ty(kt)),
                None => self.error_expr(range),
            };
            let v = match parts.next() {
                Some(v) => self.expr(&v, Expect::Ty(vt)),
                None => self.error_expr(range),
            };
            ids.push(self.alloc(ExprKind::New { adt: tuple, fields: vec![k, v] }, pair, e.text_range()));
        }
        Some(self.alloc(ExprKind::ListLit(ids), want, range))
    }

    /// `[a, b, c]` where an `Array<T, N>` is expected: exactly `N`
    /// elements, stored inline (chapter 2.8).
    fn array_lit(&mut self, node: &SyntaxNode, elems: &[SyntaxNode], expect: Expect) -> Option<ExprId> {
        let range = node.text_range();
        let array = self.cx.hir.array?;
        let h = expect.hint()?;
        let h = self.cx.hir.inner(h).unwrap_or(h);
        let (a, args) = self.cx.hir.adt_of(h)?;
        if a != array {
            return None;
        }
        let (elem, size) = (args[0], args[1]);
        let ids: Vec<ExprId> = elems.iter().map(|e| self.expr(e, Expect::Ty(elem))).collect();
        match size {
            Ty::Size(n) if n as usize == elems.len() => {}
            Ty::Size(n) => {
                let s = if n == 1 { "" } else { "s" };
                self.error(
                    range,
                    format!("an `{}` holds {n} element{s}, and this literal has {}", self.show(h), elems.len()),
                );
                return Some(self.error_expr(range));
            }
            _ => {
                let shown = self.show(h);
                self.error_help(
                    range,
                    format!("the length of `{shown}` is not known here, so a literal cannot be checked against it"),
                    "make it with `Array.filled(x)` and set the elements",
                );
                return Some(self.error_expr(range));
            }
        }
        Some(self.alloc(ExprKind::ListLit(ids), h, range))
    }

    /// `["a": 1, "b": 2]`: a new `Map` with these entries, set in order.
    fn map_lit(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(map) = self.cx.hir.map else {
            self.not_yet(range, "a map");
            return self.error_expr(range);
        };
        let entries: Vec<(SyntaxNode, Option<SyntaxNode>)> = node
            .children()
            .filter(|n| n.kind() == MAP_ENTRY)
            .filter_map(|e| {
                let mut parts = e.children();
                Some((parts.next()?, parts.next()))
            })
            .collect();
        if let Some(e) = self.buildable_lit(node, expect, true) {
            return e;
        }
        let want = expect.hint().map(|h| self.cx.hir.inner(h).unwrap_or(h)).and_then(|h| match self.cx.hir.adt_of(h) {
            Some((a, args)) if a == map => Some((args[0], args[1])),
            _ => None,
        });
        let mut pairs = Vec::new();
        let (kt, vt) = match want {
            Some(kv) => kv,
            None => {
                let Some((k, v)) = entries.first() else {
                    self.error_help(
                        range,
                        "cannot tell what this empty map holds",
                        "write the type: `let m: Map<String, Int> = [:]`",
                    );
                    return self.error_expr(range);
                };
                let k = self.expr(k, Expect::Infer);
                let v = match v {
                    Some(v) => self.expr(v, Expect::Infer),
                    None => self.error_expr(range),
                };
                pairs.push((k, v));
                (self.ty(k), self.ty(v))
            }
        };
        for (k, v) in &entries[pairs.len()..] {
            let k = self.expr(k, Expect::Ty(kt));
            let v = match v {
                Some(v) => self.expr(v, Expect::Ty(vt)),
                None => self.error_expr(range),
            };
            pairs.push((k, v));
        }
        let ty = self.cx.hir.app(map, vec![kt, vt]);
        let generics = self.cx.hir.adts[map.0 as usize].generics.clone();
        self.check_bounds("Map", &generics, &[kt, vt], range);
        let ctor = self.cx.hir.adts[map.0 as usize].ctor;
        let Some(Member::Method(set)) = self.cx.members[map.0 as usize].get("set").copied() else {
            return self.error_expr(range);
        };
        let nparams = self.cx.hir.funcs[ctor.0 as usize].params.len();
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
            range,
        );
        let tmp = self.temp(ty);
        let facts = self.map_facts(&pairs);
        let mut stmts = vec![Stmt::Let { local: tmp, init: Some(make) }];
        for (k, v) in pairs {
            let recv = self.alloc(ExprKind::Local(tmp), ty, range);
            let call = ExprKind::Call {
                func: set,
                receiver: Some(recv),
                args: vec![(0, k), (1, v)],
                defaults: Vec::new(),
                targs: targs.clone(),
            };
            stmts.push(Stmt::Expr(self.alloc(call, Ty::Unit, range)));
        }
        let tail = self.alloc(ExprKind::Local(tmp), ty, range);
        let whole = self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty, range);
        self.expr_tags.insert(whole, facts);
        whole
    }

    /// `a[i]`: `a.get(i)`.
    fn index(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        if token(node, QUESTION_BRACK).is_some() {
            return self.optional_index(node);
        }
        let mut kids = node.children();
        let Some(base) = kids.next() else { return self.error_expr(range) };
        let args: Vec<ast::Arg> = kids.filter_map(ast::Arg::cast).collect();
        let recv = self.expr(&base, Expect::Infer);
        if let [arg] = args.as_slice()
            && let Some(bounds) = arg.expr().filter(|e| e.kind() == RANGE_EXPR)
        {
            return self.slice(recv, &bounds, range);
        }
        self.index_call(recv, "get", &args, range, expect)
    }

    /// `x[a..<b]`, `x[a..b]`, `x[a..]`, `x[..<b]`, `x[..b]` and `x[..]`
    /// (7.10): `x.slice(from, until)`, for a type whose `slice` takes two
    /// arguments. A missing start is 0 and a missing end is `null`, where
    /// `slice` takes them; `a..b` counts `b` in, on integers.
    fn slice(&mut self, recv: ExprId, bounds: &SyntaxNode, range: TextRange) -> ExprId {
        let rt = self.ty(recv);
        let method = self.cx.hir.adt_of(rt).and_then(|(adt, _)| match self.cx.members[adt.0 as usize].get("slice") {
            Some(Member::Method(f)) if self.cx.hir.funcs[f.0 as usize].params.len() == 2 => Some((adt, *f)),
            _ => None,
        });
        // A method of the type, or an extension that is not generic (the
        // prelude's `String.slice`).
        let (func, targs, subst) = match method {
            Some((adt, func)) => {
                self.check_vis(adt, "slice", range);
                let targs: Vec<Ty> = self.cx.hir.adt_of(rt).map(|(_, t)| t.to_vec()).unwrap_or_default();
                (func, targs, self.cx.hir.adt_subst(rt))
            }
            None => {
                let extension = if rt != Ty::Error && !self.extensions_for(rt, "slice").is_empty() {
                    self.extension_for(recv, "slice", range)
                } else {
                    None
                };
                let fits = |f: &FuncId| {
                    let def = &self.cx.hir.funcs[f.0 as usize];
                    def.params.len() == 2 && def.generics.is_empty()
                };
                let Some(func) = extension.filter(fits) else {
                    if rt != Ty::Error {
                        let shown = self.show(rt);
                        self.error_help(
                            range,
                            format!("{} cannot be sliced by a range", a(&shown)),
                            "a type is sliced by its `slice(from, until)`",
                        );
                    }
                    return self.error_expr(range);
                };
                (func, Vec::new(), Vec::new())
            }
        };
        let def = &self.cx.hir.funcs[func.0 as usize];
        let (from_ty, until_ty, ret) = (def.params[0].ty, def.params[1].ty, def.ret);
        let from_ty = self.cx.hir.subst(from_ty, &subst);
        let until_ty = self.cx.hir.subst(until_ty, &subst);
        let ret = self.cx.hir.subst(ret, &subst);
        let ends: Vec<SyntaxNode> = bounds.children().collect();
        let inclusive = token(bounds, DOT2).is_some();
        let starts = ends.first().is_some_and(|e| e.text_range().start() == bounds.text_range().start());
        let (start, end) = match (ends.len(), starts) {
            (2, _) => (Some(&ends[0]), Some(&ends[1])),
            (1, true) => (Some(&ends[0]), None),
            (1, false) => (None, Some(&ends[0])),
            _ => (None, None),
        };
        let from = match start {
            Some(n) => self.expr(n, Expect::Ty(from_ty)),
            None if from_ty == Ty::INT => self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, bounds.text_range()),
            None => {
                let shown = self.show(rt);
                self.error(bounds.text_range(), format!("a slice of {} says where it starts", a(&shown)));
                return self.error_expr(range);
            }
        };
        let until = match end {
            Some(n) if inclusive => {
                if self.cx.hir.inner(until_ty).unwrap_or(until_ty) != Ty::INT {
                    self.error_help(
                        bounds.text_range(),
                        "`..` counts its end in, which only integer positions can",
                        "write `..<` with the position after the last",
                    );
                    return self.error_expr(range);
                }
                let last = self.expr(n, Expect::Ty(Ty::INT));
                let one = self.alloc(ExprKind::Lit(Lit::Int(1)), Ty::INT, n.text_range());
                let after = self.alloc(ExprKind::Binary(BinOp::Add, last, one), Ty::INT, n.text_range());
                self.coerce(after, until_ty);
                after
            }
            Some(n) => self.expr(n, Expect::Ty(until_ty)),
            None if self.cx.hir.inner(until_ty).is_some() => {
                self.alloc(ExprKind::Lit(Lit::Null), until_ty, bounds.text_range())
            }
            None => {
                let shown = self.show(rt);
                self.error(bounds.text_range(), format!("a slice of {} says where it ends", a(&shown)));
                return self.error_expr(range);
            }
        };
        let receiver = Some(self.receiver_for(func, recv));
        self.hold_object(func, receiver);
        let call = ExprKind::Call { func, receiver, args: vec![(0, from), (1, until)], defaults: Vec::new(), targs };
        self.alloc(call, ret, range)
    }

    /// `get` or `set` for an index expression on `recv`.
    /// `a?[i]` (7.7): element `i`, or null when `a` is null, `i` is out
    /// of range or the key is absent. `a.getOrNull(i)` where the type has
    /// it (`Indexed`), else `a.get(i)` where that already may be null
    /// (`Keyed`); on a nullable `a`, on the value inside, like `?.`.
    fn optional_index(&mut self, node: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        let mut kids = node.children();
        let Some(base) = kids.next() else { return self.error_expr(range) };
        let args: Vec<ast::Arg> = kids.filter_map(ast::Arg::cast).collect();
        let recv = self.expr(&base, Expect::Infer);
        if let [arg] = args.as_slice()
            && let Some(bounds) = arg.expr().filter(|e| e.kind() == RANGE_EXPR)
        {
            self.error_help(
                bounds.text_range(),
                "`?[` reads one element, not a slice",
                "slice with `[a..<b]`, whose bounds must be in range",
            );
            return self.error_expr(range);
        }
        let bt = self.ty(recv);
        if bt == Ty::Error {
            return self.error_expr(range);
        }
        if self.cx.hir.inner(bt).is_some() {
            return self.safe_access(recv, range, |s, r| s.optional_element(r, &args, range));
        }
        self.optional_element(recv, &args, range)
    }

    /// `recv?[args]` on a `recv` that is not null.
    fn optional_element(&mut self, recv: ExprId, args: &[ast::Arg], range: TextRange) -> ExprId {
        let t = self.ty(recv);
        if self.has_index_method(t, "getOrNull") {
            return self.method_of(recv, "getOrNull", range, args, range, Expect::Infer);
        }
        if !self.has_index_method(t, "get") {
            return self.index_call(recv, "get", args, range, Expect::Infer);
        }
        let e = self.method_of(recv, "get", range, args, range, Expect::Infer);
        let et = self.ty(e);
        if et == Ty::Error || self.cx.hir.inner(et).is_some() {
            return e;
        }
        let shown = self.show(t);
        self.error_help(
            range,
            format!("{} has no `getOrNull`, and its `get` never gives null, so `?[` cannot read it", a(&shown)),
            "use `[ ]`, or give the type a `getOrNull` that gives null for a missing element",
        );
        self.error_expr(range)
    }

    /// `a?[i] = v` and `a?[i] += v`: there may be no element to change.
    fn optional_target(&mut self, lhs: &SyntaxNode) {
        self.error_help(
            lhs.text_range(),
            "`?[` reads an element that may be missing, so it cannot be assigned to",
            "check that the element is there first, then assign with `[ ]`",
        );
    }

    /// Whether a `t` has the method `name`, itself or through the trait
    /// of a type parameter or trait type (`Indexed`, `Keyed`).
    fn has_index_method(&mut self, t: Ty, name: &str) -> bool {
        let has = self
            .cx
            .hir
            .adt_of(t)
            .is_some_and(|(a, _)| matches!(self.cx.members[a.0 as usize].get(name), Some(Member::Method(_))));
        has || match t {
            Ty::Param(p) => self.bound_member(p, name).is_some(),
            Ty::Dyn(_) => self.dyn_member(t, name).is_some(),
            _ => false,
        }
    }

    fn index_call(&mut self, recv: ExprId, name: &str, args: &[ast::Arg], range: TextRange, expect: Expect) -> ExprId {
        let t = self.ty(recv);
        if self.has_index_method(t, name) {
            return self.method_of(recv, name, range, args, range, expect);
        }
        if t != Ty::Error {
            let shown = self.show(t);
            let what = if name == "get" { "read by index" } else { "changed by index" };
            self.error(range, format!("{} cannot be {what}", a(&shown)));
        }
        self.error_expr(range)
    }

    /// Whether `m[k] = value` can be checked as `m.update(k) { old -> value }`,
    /// reading the map once: `m` is a `Map` named by a plain name, `k` a
    /// name or a literal, and `value` reads `m` only as `m[k]`, through
    /// operators, names, literals and other indexing, so that nothing it
    /// does can change `m` or see it half changed. Gives the text of `m[k]`.
    fn single_lookup(
        &mut self,
        recv: ExprId,
        lhs: &SyntaxNode,
        base: &SyntaxNode,
        args: &[ast::Arg],
        rhs: &SyntaxNode,
    ) -> Option<String> {
        let map = self.cx.hir.map?;
        let (adt, _) = self.cx.hir.adt_of(self.ty(recv))?;
        if adt != map || base.kind() != PATH_EXPR || args.len() != 1 {
            return None;
        }
        let name = base.text().to_string();
        if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        let key = args[0].syntax().children().next()?;
        if args[0].syntax().children().count() != 1 || !matches!(key.kind(), PATH_EXPR | LITERAL) {
            return None;
        }
        let squeeze = |n: &SyntaxNode| n.text().to_string().split_whitespace().collect::<String>();
        let text = squeeze(lhs);
        let mut matched = 0;
        let mut mentions = 0;
        for n in rhs.descendants() {
            if !matches!(
                n.kind(),
                LITERAL | PATH_EXPR | NAME_REF | PAREN_EXPR | BIN_EXPR | PREFIX_EXPR | INDEX_EXPR | ARG
            ) {
                return None;
            }
            if n.kind() == INDEX_EXPR && squeeze(&n) == text {
                matched += 1;
            }
        }
        for t in rhs.descendants_with_tokens().filter_map(|e| e.into_token()) {
            if t.text() == name {
                mentions += 1;
            }
        }
        (matched > 0 && matched == mentions).then_some(text)
    }

    /// The lambda of `m.update(k) { old -> value }`, made from `value`,
    /// with each `m[k]` in it read from the lambda's parameter.
    fn update_lambda(&mut self, node: &SyntaxNode, text: String, expect: Expect) -> ExprId {
        let range = node.text_range();
        let want = expect.hint().map(|t| self.cx.hir.inner(t).unwrap_or(t));
        let Some((params, ret)) = want.and_then(|t| self.cx.hir.fn_of(t).map(|(p, r)| (p.to_vec(), r))) else {
            return self.expr(node, expect);
        };
        if params.len() != 1 {
            return self.expr(node, expect);
        }
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let old = self.add_local(text.clone(), params[0], false, false);
        let outer_ret = self.ret.replace(ret);
        let outer_exits = self.exits.take();
        let outer_loops = std::mem::take(&mut self.loops);
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let outer_subst = self.update_subst.replace((text, old));
        let body = self.expr(node, Expect::Ty(ret));
        self.update_subst = outer_subst;
        let frame = self.lambdas.pop().unwrap();
        self.loops = outer_loops;
        self.ret = outer_ret;
        self.exits = outer_exits;
        self.scopes.pop();
        let ty = self.cx.hir.fn_(params, ret);
        let end = self.body.locals.len() as u32;
        self.alloc(
            ExprKind::Lambda { params: vec![old], body, captures: frame.captures, locals: (start, end) },
            ty,
            range,
        )
    }

    fn expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        if self.update_rhs.as_ref().is_some_and(|(n, _)| n == node) {
            let (n, text) = self.update_rhs.take().unwrap();
            let id = self.update_lambda(&n, text, expect);
            if let Expect::Ty(want) = expect {
                self.coerce(id, want);
            }
            return id;
        }
        let range = node.text_range();
        let id = if self.given.is_some_and(|(r, _)| r == range) {
            self.given.take().unwrap().1
        } else if let Some(&(_, local)) = self.given_locals.iter().find(|(r, _)| *r == range) {
            let ty = self.body.locals[local.0 as usize].ty;
            self.alloc(ExprKind::Local(local), ty, range)
        } else {
            self.expr_inner(node, expect)
        };
        if let Expect::Ty(want) = expect {
            self.coerce(id, want);
        }
        id
    }

    /// An annotation named by an argument of `disabling` or `replacing`
    /// (13.6): the prelude's `AnnotationName` of it.
    fn annotation_value(&mut self, node: &SyntaxNode, expect: Expect) -> Option<ExprId> {
        let Some(Ty::Adt(adt)) = expect.hint() else { return None };
        if self.cx.hir.adts[adt.0 as usize].name != "AnnotationName" || !crate::swaps::is_argument(node) {
            return None;
        }
        let range = node.text_range();
        let Some(ann) = crate::swaps::named(self.cx, self.file, node) else {
            self.error(range, format!("`{}` is not an annotation", node.text()));
            return Some(self.error_expr(range));
        };
        if !self.cx.test_access(self.file) {
            self.error_help(
                range,
                "an annotation is turned off or replaced in a test only".to_string(),
                "in the program, `@Unwrapped` on a method exempts it, and `@Switchable` lets the configuration choose"
                    .to_string(),
            );
            return Some(self.error_expr(range));
        }
        let text = crate::swaps::key(self.cx, ann);
        let lit = self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
        Some(self.alloc(ExprKind::New { adt, fields: vec![lit] }, Ty::Adt(adt), range))
    }

    fn expr_inner(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        if matches!(node.kind(), PATH_EXPR | FIELD_EXPR)
            && let Some(e) = self.annotation_value(node, expect)
        {
            return e;
        }
        let range = node.text_range();
        match node.kind() {
            LITERAL => self.literal(node, expect, false),
            STRING_LIT => self.string(node),
            PATH_EXPR => self.path(node, expect),
            IS_EXPR => self.is_expr(node),
            CAST_EXPR => self.cast_expr(node),
            SELF_EXPR => match self.self_local {
                Some(l) => {
                    let ty = self.body.locals[l.0 as usize].ty;
                    self.alloc(ExprKind::Local(l), ty, range)
                }
                None if self.in_ctor => {
                    self.not_yet(range, "`self` during construction");
                    self.error_expr(range)
                }
                None => {
                    self.error(range, "`self` is available only in methods");
                    self.error_expr(range)
                }
            },
            PAREN_EXPR => match node.children().next() {
                Some(inner) => self.expr_inner(&inner, expect),
                None => self.error_expr(range),
            },
            PREFIX_EXPR => self.prefix(node, expect),
            COMPTIME_EXPR => self.comptime_expr(node, expect),
            UNSAFE_EXPR => self.unsafe_expr(node, expect),
            BIN_EXPR => self.binary(node, expect),
            CALL_EXPR => self.call(node, expect),
            LIST_EXPR => self.list_lit(node, expect),
            RANGE_EXPR => self.range_value(node, expect),
            MAP_EXPR => self.map_lit(node, expect),
            TUPLE_EXPR => self.tuple_lit(node, expect),
            INDEX_EXPR => match &self.update_subst {
                Some((text, old)) if node.text().to_string().split_whitespace().collect::<String>() == *text => {
                    let old = *old;
                    let ty = self.body.locals[old.0 as usize].ty;
                    self.alloc(ExprKind::Local(old), ty, range)
                }
                _ => self.index(node, expect),
            },
            MATCH_EXPR => self.match_expr(node, expect),
            TRY_EXPR => self.try_expr(node, expect),
            FIELD_EXPR => self.field(node, expect),
            ASYNC_EXPR => self.async_expr(node, expect),
            SEQ_EXPR => self.seq_expr(node, expect),
            SELECT_EXPR => self.select_expr(node, expect),
            AWAIT_EXPR => self.await_expr(node, expect),
            BLOCK if self.block_is_lambda(node, expect) => self.lambda(node, expect),
            BLOCK => self.block(node, expect),
            LAMBDA => self.lambda(node, expect),
            IF_EXPR => self.if_expr(node, expect),
            RETURN_EXPR => self.return_expr(node),
            BREAK_EXPR | CONTINUE_EXPR => {
                let is_break = node.kind() == BREAK_EXPR;
                if let Some(label) = child(node, NAME_REF) {
                    let name = label.text().to_string();
                    let word = if is_break { "break" } else { "continue" };
                    let Some(at) = self.loops.iter().rposition(|l| l.label.as_deref() == Some(name.as_str())) else {
                        let known: Vec<String> = self.loops.iter().filter_map(|l| l.label.clone()).collect();
                        let help = if known.is_empty() {
                            format!("label the loop to leave: `{name}: for x in xs {{ ... }}`")
                        } else {
                            format!(
                                "the loops around it are labelled {}",
                                known.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
                            )
                        };
                        self.error_help(
                            label.text_range(),
                            format!("`{word} {name}`: no loop around it is labelled `{name}`"),
                            help,
                        );
                        return self.error_expr(range);
                    };
                    return self.jump(at, is_break, range);
                }
                match self.loops.last_mut() {
                    // The turn of a `comptime for`, inside the loop itself.
                    Some(l) if l.unrolled => {
                        let at = self.loops.len() - 2;
                        self.jump(at, is_break, range)
                    }
                    Some(l) => {
                        l.has_break |= is_break;
                        let kind = if is_break { ExprKind::Break(0) } else { ExprKind::Continue(0) };
                        self.alloc(kind, Ty::Never, range)
                    }
                    None => {
                        let word = if is_break { "break" } else { "continue" };
                        self.error(range, format!("`{word}` outside a loop"));
                        self.error_expr(range)
                    }
                }
            }
            ERROR => self.error_expr(range),
            kind => {
                self.not_yet(range, describe_expr(kind));
                self.error_expr(range)
            }
        }
    }

    fn literal(&mut self, node: &SyntaxNode, expect: Expect, negate: bool) -> ExprId {
        let range = node.text_range();
        let Some(tok) = node.first_token() else { return self.error_expr(range) };
        let text = tok.text().replace('_', "");
        // A number where a `T?` is expected is a `T`, lifted afterwards.
        let expect = match expect {
            Expect::Hint(t) | Expect::Ty(t) if tok.kind() != NULL_KW => Expect::Hint(self.strip(t)),
            e => e,
        };
        match tok.kind() {
            INT_NUMBER => {
                let parsed = match text.get(..2) {
                    Some("0x") => u128::from_str_radix(&text[2..], 16),
                    Some("0b") => u128::from_str_radix(&text[2..], 2),
                    Some("0o") => u128::from_str_radix(&text[2..], 8),
                    _ => text.parse::<u128>(),
                };
                let Ok(v) = parsed.map_err(|_| ()).and_then(|v| i128::try_from(v).map_err(|_| ())) else {
                    self.error(range, "this number is too large for any integer type");
                    return self.error_expr(range);
                };
                let v = if negate { -v } else { v };
                match expect.hint() {
                    Some(Ty::Float(f)) => self.alloc(ExprKind::Lit(Lit::Float(v as f64)), Ty::Float(f), range),
                    Some(Ty::Int(t)) => self.int_lit(v, t, range),
                    _ => self.int_lit(v, IntTy::I64, range),
                }
            }
            FLOAT_NUMBER => {
                let Ok(v) = text.parse::<f64>() else {
                    self.error(range, "this is not a valid number");
                    return self.error_expr(range);
                };
                let v = if negate { -v } else { v };
                let ty = match expect.hint() {
                    Some(Ty::Float(f)) => Ty::Float(f),
                    _ => Ty::FLOAT,
                };
                if let Ty::Float(f) = ty
                    && f.overflows(v)
                {
                    let shown = self.show(ty);
                    self.error(range, format!("this number is too large for `{shown}`"));
                }
                self.alloc(ExprKind::Lit(Lit::Float(v)), ty, range)
            }
            TRUE_KW | FALSE_KW => self.alloc(ExprKind::Lit(Lit::Bool(tok.kind() == TRUE_KW)), Ty::Bool, range),
            CHAR => match unescape_char(&tok.text()[1..tok.text().len() - 1]) {
                Some(c) => self.alloc(ExprKind::Lit(Lit::Char(c)), Ty::Char, range),
                None => self.error_expr(range),
            },
            RAW_STRING => {
                let t = tok.text();
                let t = t.strip_prefix('r').unwrap_or(t);
                let q = if t.starts_with("\"\"\"") { 3 } else { 1 };
                let inner = t.get(q..t.len().saturating_sub(q)).unwrap_or("").to_string();
                self.alloc(ExprKind::Lit(Lit::Str(inner)), Ty::Str, range)
            }
            NULL_KW => {
                let ty = match expect.hint() {
                    Some(t @ Ty::Nullable(_)) => t,
                    _ => Ty::Null,
                };
                self.alloc(ExprKind::Lit(Lit::Null), ty, range)
            }
            DURATION => self.duration(node, range),
            _ => self.error_expr(range),
        }
    }

    fn int_lit(&mut self, v: i128, t: IntTy, range: TextRange) -> ExprId {
        if v < t.min() || v > t.max() {
            let ty = self.show(Ty::Int(t));
            self.error_help(
                range,
                format!("`{v}` does not fit in `{ty}`"),
                format!("`{ty}` holds {} to {}", t.min(), t.max()),
            );
            return self.error_expr(range);
        }
        self.alloc(ExprKind::Lit(Lit::Int(v)), Ty::Int(t), range)
    }

    fn string(&mut self, node: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        let lit = ast::StringLit::cast(node.clone()).unwrap();
        let parts = lit.parts();
        if parts.iter().all(|p| matches!(p, StringPart::Text(_))) {
            return self.alloc(ExprKind::Lit(Lit::Str(lit.value().unwrap_or_default())), Ty::Str, range);
        }
        let mut out = Vec::new();
        let mut parts = parts.into_iter().peekable();
        while let Some(p) = parts.next() {
            match p {
                StringPart::Text(t) => out.push(InterpPart::Text(t)),
                StringPart::Interp(i) => {
                    let Some(e) = i.expr() else { continue };
                    let e = self.expr(&e, Expect::Infer);
                    if let Some(StringPart::Text(after)) = parts.peek() {
                        self.member_after_interp(&i, e, after);
                    }
                    self.check_showable(e);
                    let e = match i.format_spec() {
                        Some(spec) => self.formatted(e, &spec, i.syntax().text_range()),
                        None => e,
                    };
                    out.push(InterpPart::Expr(e));
                }
            }
        }
        self.alloc(ExprKind::Interp(out), Ty::Str, range)
    }

    /// A lambda given where a trait with one required method is expected
    /// (5.3): the function, held by the trait's hidden class
    /// (`derive::lambda_impl_decl`), whose method calls it.
    fn lambda_as_trait(&mut self, node: &SyntaxNode, expect: Expect) -> Option<ExprId> {
        let want = expect.hint()?;
        let tr = self.cx.hir.dyn_of(want)?.clone();
        let adt = *self.cx.lambda_impls.get(&tr.trait_)?;
        let def = &self.cx.hir.adts[adt.0 as usize];
        let (ctor, generics) = (def.ctor, def.generics.clone());
        if generics.len() != tr.args.len() {
            return None;
        }
        let fn_ty = self.cx.hir.funcs[ctor.0 as usize].params.first()?.ty;
        let bindings: Vec<_> = generics.into_iter().zip(tr.args.iter().copied()).collect();
        let fn_ty = self.cx.hir.subst(fn_ty, &bindings);
        self.cx.hir.lambda_classes_unused.remove(&adt);
        let f = self.lambda(node, Expect::Ty(fn_ty));
        let ty = self.cx.hir.app(adt, tr.args.clone());
        let call =
            ExprKind::Call { func: ctor, receiver: None, args: vec![(0, f)], defaults: Vec::new(), targs: tr.args };
        Some(self.alloc(call, ty, node.text_range()))
    }

    /// `"$user.name"` shows `user` followed by the text `.name` (1.7: `$`
    /// takes a single identifier). When `user` has a field `name`, that is
    /// most likely a mistake: a warning says how to show the field.
    fn member_after_interp(&mut self, interp: &ast::Interp, e: ExprId, after: &str) {
        let text = interp.syntax().text().to_string();
        if text.starts_with("${") {
            return;
        }
        let Some(rest) = after.strip_prefix('.') else { return };
        let field: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if field.is_empty() || field.starts_with(|c: char| c.is_ascii_digit()) {
            return;
        }
        let ty = self.ty(e);
        let Some((adt, _)) = self.cx.hir.adt_of(ty) else { return };
        if !self.cx.hir.adt(adt).fields.iter().any(|f| f.name == field) {
            return;
        }
        let name = text.trim_start_matches('$').to_string();
        let range = interp.syntax().text_range();
        let range = TextRange::new(range.start(), range.end() + dovy_syntax::TextSize::from((1 + field.len()) as u32));
        let file = self.file;
        self.cx.hir.warnings.push(crate::Diagnostic {
            file,
            range,
            message: format!("`${name}` shows `{name}`, and `.{field}` after it is text"),
            help: Some(format!("to show the field, write `${{{name}.{field}}}`")),
        });
    }

    /// `${e:spec}` (7.14): the text of `e` as the specification says, made
    /// by the prelude's `__fmtFixed`, `__fmtRadix` and `__fmtPad`.
    fn formatted(&mut self, e: ExprId, text: &str, range: TextRange) -> ExprId {
        let ty = self.ty(e);
        if ty == Ty::Error {
            return e;
        }
        let spec = match parse_format_spec(text) {
            Ok(s) => s,
            Err((msg, help)) => {
                self.error_help(range, msg, help);
                return self.error_expr(range);
            }
        };
        let shown_ty = self.show(ty);
        let number = matches!(ty, Ty::Int(_) | Ty::Float(_));
        let fail = |s: &mut Self, msg: String, help: &str| {
            s.error_help(range, msg, help);
            s.error_expr(range)
        };
        if !number && (spec.zero || spec.group) {
            let what = if spec.zero { "`0`" } else { "`,`" };
            return fail(
                self,
                format!("{what} in a format specification is for numbers, and this is {}", a(&shown_ty)),
                "align text with `<`, `>` or `^` and a width, as in `${name:>10}`",
            );
        }
        if spec.precision.is_some() && !matches!(ty, Ty::Float(_)) {
            let help = if number { "convert it first: `${f64(n):.2}`" } else { "`.N` gives a float its decimals" };
            return fail(self, format!("`.N` is for floats, and this is {}", a(&shown_ty)), help);
        }
        if spec.radix.is_some() && !matches!(ty, Ty::Int(_)) {
            return fail(
                self,
                format!("`{}` writes an integer in another base, and this is {}", spec.radix_text, a(&shown_ty)),
                "`x`, `X`, `b` and `o` are for integers",
            );
        }
        let call = |s: &mut Self, name: &str, args: Vec<ExprId>| -> ExprId {
            let Some(Item::Func(func)) = s.cx.prelude_item(name) else { return s.error_expr(range) };
            let args = args.into_iter().enumerate().collect();
            s.alloc(
                ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
                Ty::Str,
                range,
            )
        };
        let int = |s: &mut Self, v: i128| s.alloc(ExprKind::Lit(Lit::Int(v)), Ty::INT, range);
        let boolean = |s: &mut Self, b: bool| s.alloc(ExprKind::Lit(Lit::Bool(b)), Ty::Bool, range);
        let text = match (spec.radix, spec.precision, ty) {
            (Some((radix, upper)), _, Ty::Int(t)) => {
                let (name, v) = if t == IntTy::U64 {
                    ("__fmtRadixU64", e)
                } else if ty == Ty::INT {
                    ("__fmtRadix", e)
                } else {
                    ("__fmtRadix", self.alloc(ExprKind::Builtin(Builtin::Convert, vec![e]), Ty::INT, range))
                };
                let (r, u) = (int(self, radix), boolean(self, upper));
                call(self, name, vec![v, r, u])
            }
            (_, Some(digits), _) => {
                let v = if ty == Ty::FLOAT {
                    e
                } else {
                    self.alloc(ExprKind::Builtin(Builtin::Convert, vec![e]), Ty::FLOAT, range)
                };
                let d = int(self, digits);
                call(self, "__fmtFixed", vec![v, d])
            }
            _ => self.alloc(ExprKind::Interp(vec![InterpPart::Expr(e)]), Ty::Str, range),
        };
        if spec.width == 0 && !spec.group {
            return text;
        }
        let args = vec![
            text,
            boolean(self, number),
            boolean(self, spec.group),
            boolean(self, spec.zero),
            int(self, spec.width),
            int(self, spec.align),
            self.alloc(ExprKind::Lit(Lit::Char(spec.fill)), Ty::Char, range),
        ];
        call(self, "__fmtPad", args)
    }

    /// Whether `ty` has a generated or built-in order: numbers, characters,
    /// text, and types with `@Derive(Ord)`.
    fn has_order(&self, ty: Ty) -> bool {
        match ty {
            Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str => true,
            _ => self.cx.hir.adt_of(ty).is_some_and(|(adt, _)| self.cx.hir.ord_methods.contains_key(&adt)),
        }
    }

    /// `a < b` on a type ordered by `compare` (an `Ord` implementation, a
    /// derived one, or a type parameter bound by `Ord`): `a.compare(b) < 0`.
    fn ordered_by_compare(&mut self, kind: BinOp, l: ExprId, r: ExprId, range: TextRange) -> Option<ExprId> {
        let ord = self.cx.hir.ord_trait?;
        let ty = self.ty(l);
        let func = match ty {
            Ty::Param(p) => self.cx.hir.params[p.0 as usize]
                .bounds
                .iter()
                .any(|b| b.trait_ == ord)
                .then(|| self.cx.hir.trait_def(ord).members[0].func)?,
            _ => {
                let (adt, _) = self.cx.hir.adt_of(ty)?;
                let implemented = self.cx.hir.ord_methods.contains_key(&adt)
                    || self.cx.hir.adts[adt.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == ord);
                if !implemented {
                    return None;
                }
                match self.cx.members[adt.0 as usize].get("compare") {
                    Some(Member::Method(f)) => *f,
                    _ => return None,
                }
            }
        };
        if self.ty(r) != ty {
            return None;
        }
        let targs = match ty {
            Ty::Param(_) => vec![ty],
            _ => self.cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default(),
        };
        let call = ExprKind::Call { func, receiver: Some(l), args: vec![(0, r)], defaults: Vec::new(), targs };
        let call = self.alloc(call, Ty::INT, range);
        let zero = self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range);
        Some(self.alloc(ExprKind::Binary(kind, call, zero), Ty::Bool, range))
    }

    /// The implementation of `kind`'s operator trait for `ty`: the method,
    /// the type of the right operand, the result, and the call's type
    /// arguments. `None` for primitives and types without it.
    fn operator_impl(&mut self, kind: BinOp, ty: Ty) -> Option<(FuncId, Ty, Ty, Vec<Ty>)> {
        let (trait_name, method) = operator_trait(kind)?;
        self.trait_operator(trait_name, method, ty)
    }

    /// `v.mul<f64>(2.0)` and `Mul<f64>.mul(v, 2.0)` (4.7): the receiver's
    /// implementation of the operator trait whose right operand is `rhs`,
    /// called by name.
    fn operator_by_name(&mut self, kind: BinOp, recv: ExprId, rhs: Ty, args: &[ast::Arg], range: TextRange) -> ExprId {
        let (trait_name, method) = operator_trait(kind).unwrap_or_default();
        let [arg] = args else {
            self.error(range, format!("`{method}` takes one argument, the right operand"));
            return self.error_expr(range);
        };
        let Some(node) = arg.expr() else { return self.error_expr(range) };
        let rt = self.ty(recv);
        if rt == Ty::Error || rhs == Ty::Error {
            return self.error_expr(range);
        }
        let choices = self.operator_choices(kind, rt);
        if !choices.contains(&rhs) {
            let (t, r) = (self.show(rt), self.show(rhs));
            if choices.is_empty() {
                self.error_help(
                    range,
                    format!("`{t}` has no implementation of `{trait_name}<{r}>` to call by name"),
                    format!("write the operator: `x {} y`", operator_symbol(kind)),
                );
            } else {
                let offered: Vec<String> =
                    choices.iter().map(|c| format!("`{trait_name}<{}>`", self.show(*c))).collect();
                self.error_help(
                    range,
                    format!("`{t}` does not implement `{trait_name}<{r}>`"),
                    format!("`{t}` implements {}", offered.join(" and ")),
                );
            }
            return self.error_expr(range);
        }
        let r = self.expr(&node, Expect::Ty(rhs));
        self.operator_rhs = Some(rhs);
        let found = self.operator_impl(kind, rt);
        self.operator_rhs = None;
        let Some((func, _, out, targs)) = found else { return self.error_expr(range) };
        let call = ExprKind::Call { func, receiver: Some(recv), args: vec![(0, r)], defaults: Vec::new(), targs };
        self.alloc(call, out, range)
    }

    /// `Mul<f64>.mul(v, 2.0)`: `base` is a prelude operator trait with its
    /// right operand, and `name` its method.
    fn trait_operator_call(
        &mut self,
        base: &SyntaxNode,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
    ) -> Option<ExprId> {
        let inner = base.children().next()?;
        if inner.kind() != PATH_EXPR {
            return None;
        }
        let trait_name = inner.text().to_string();
        if self.lookup_local(&trait_name).is_some() || self.member(&trait_name).is_some() {
            return None;
        }
        if !matches!(self.cx.lookup(self.file, &trait_name), Some(Item::Trait(t)) if Some(Item::Trait(t)) == self.cx.prelude_item(&trait_name))
        {
            return None;
        }
        let ops = [
            BinOp::Add,
            BinOp::Sub,
            BinOp::Mul,
            BinOp::Div,
            BinOp::Rem,
            BinOp::Pow,
            BinOp::BitAnd,
            BinOp::BitOr,
            BinOp::BitXor,
            BinOp::Shl,
            BinOp::Shr,
            BinOp::MatMul,
        ];
        let (kind, method) =
            ops.into_iter().find_map(|k| operator_trait(k).filter(|(t, _)| *t == trait_name).map(|(_, m)| (k, m)))?;
        if method != name {
            self.error(name_range, format!("`{trait_name}` has one method, `{method}`"));
            return Some(self.error_expr(range));
        }
        let given = crate::collect::type_args(base).unwrap_or_default();
        let [rhs] = given.as_slice() else {
            self.error(base.text_range(), format!("name the right operand: `{trait_name}<Type>.{name}(x, y)`"));
            return Some(self.error_expr(range));
        };
        let rhs = self.cx.resolve_targ(self.file, rhs, self.self_adt);
        let Some((first, rest)) = args.split_first() else {
            self.error(range, format!("`{trait_name}<...>.{name}` takes the left operand, then the right one"));
            return Some(self.error_expr(range));
        };
        let Some(node) = first.expr() else { return Some(self.error_expr(range)) };
        let recv = self.expr(&node, Expect::Infer);
        Some(self.operator_by_name(kind, recv, rhs, rest, range))
    }

    /// `Headers()` with `type Headers = Map<String, String>` (2.12): the
    /// aliased type's constructor, with the alias's type arguments.
    fn alias_call(
        &mut self,
        id: usize,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let t = self.cx.alias_type(id);
        if t == Ty::Error {
            return self.error_expr(range);
        }
        // `Port(x)` converts as `Int(x)` does, and then meets the condition.
        if let Some(c) = self.cx.aliases[id].cond {
            let [arg] = args else {
                self.error_help(
                    range,
                    format!("`{name}(...)` takes the one value that must meet the condition"),
                    format!("write `{name}(x)`"),
                );
                return self.error_expr(range);
            };
            let Some(node) = arg.expr() else { return self.error_expr(range) };
            let made = if matches!(t, Ty::Int(_)) {
                let value = self.expr(&node, Expect::Hint(t));
                if self.ty(value) == t { value } else { self.converted(name, t, value, range) }
            } else {
                self.expr(&node, Expect::Ty(t))
            };
            if self.ty(made) == t {
                self.hold_written(made, c);
            }
            return made;
        }
        let made = match self.cx.hir.adt_of(t) {
            Some((adt, targs)) if self.cx.aliases[id].generics.is_empty() => Some((adt, targs.to_vec())),
            _ => None,
        };
        let Some((adt, targs)) = made.filter(|(a, _)| self.cx.hir.adts[a.0 as usize].kind != AdtKind::Enum) else {
            let shown = self.show(t);
            self.error(name_range, format!("`{name}` names `{shown}`, which is not made by calling it"));
            return self.error_expr(range);
        };
        if self.explicit_targs.is_some() {
            self.error(name_range, format!("`{name}` already gives the type arguments of `{}`", self.show(t)));
            return self.error_expr(range);
        }
        if !targs.is_empty() {
            self.explicit_targs = Some((targs, name_range));
        }
        let ctor = self.cx.hir.adts[adt.0 as usize].ctor;
        self.finish_call(ctor, None, args, range, expect)
    }

    /// `2.0 * v`: an operator trait implemented for a built-in type in an
    /// `extend` block (4.9), picked by the right operand's type.
    fn builtin_operator(&mut self, kind: BinOp, l: ExprId, r: ExprId, range: TextRange) -> Option<ExprId> {
        let (lt, rt) = (self.ty(l), self.ty(r));
        if lt == rt || self.cx.primitive_impls.is_empty() {
            return None;
        }
        let (trait_name, _) = operator_trait(kind)?;
        let Some(crate::collect::Item::Trait(tid)) = self.cx.prelude_item(trait_name) else { return None };
        let candidates: Vec<(Ty, crate::TraitRef, FuncId, Vec<ParamId>)> = self
            .cx
            .primitive_impls
            .iter()
            .filter(|(recv, tr, _, _)| tr.trait_ == tid && (*recv == lt || matches!(recv, Ty::Param(_))))
            .cloned()
            .collect();
        let mut found = None;
        for (recv, tr, f, generics) in candidates {
            let Some(rhs) = tr.args.first().copied() else { continue };
            let mut inf = Infer::new(&generics);
            inf.unify(&self.cx.hir, recv, lt);
            inf.unify(&self.cx.hir, rhs, rt);
            if inf.unsolved().is_some()
                || inf.apply(&mut self.cx.hir, rhs) != rt
                || inf.apply(&mut self.cx.hir, recv) != lt
            {
                continue;
            }
            found = Some((inf, tr.args.last().copied().unwrap_or(Ty::Error), f));
            break;
        }
        let (inf, out, func) = found?;
        let out = inf.apply(&mut self.cx.hir, out);
        let targs = inf.solution();
        let call = ExprKind::Call { func, receiver: Some(l), args: vec![(0, r)], defaults: Vec::new(), targs };
        Some(self.alloc(call, out, range))
    }

    /// The right operands of `ty`'s implementations of `kind`'s operator
    /// trait, when it has more than one (4.7).
    fn operator_choices(&mut self, kind: BinOp, ty: Ty) -> Vec<Ty> {
        let Some((trait_name, _)) = operator_trait(kind) else { return Vec::new() };
        let Some(crate::collect::Item::Trait(tid)) = self.cx.prelude_item(trait_name) else { return Vec::new() };
        let Some((adt, targs)) = self.cx.hir.adt_of(ty) else { return Vec::new() };
        let targs = targs.to_vec();
        let subst: Vec<(ParamId, Ty)> =
            self.cx.hir.adts[adt.0 as usize].generics.iter().copied().zip(targs.iter().copied()).collect();
        let rhs: Vec<Ty> = self.cx.hir.adts[adt.0 as usize]
            .impls
            .iter()
            .filter(|i| i.trait_ref.trait_ == tid)
            .filter_map(|i| i.trait_ref.args.first().copied())
            .collect();
        rhs.into_iter().map(|t| self.cx.hir.subst(t, &subst)).collect()
    }

    /// `ty`'s implementation of the operator trait `trait_name`, whose one
    /// method is `method`: as [`Self::operator_impl`].
    fn trait_operator(&mut self, trait_name: &str, method: &str, ty: Ty) -> Option<(FuncId, Ty, Ty, Vec<Ty>)> {
        let Some(crate::collect::Item::Trait(tid)) = self.cx.prelude_item(trait_name) else { return None };
        let last = |args: &[Ty]| args.last().copied().unwrap_or(Ty::Error);
        match ty {
            Ty::Param(p) => {
                let b = self.cx.hir.params[p.0 as usize].bounds.iter().find(|b| b.trait_ == tid)?.clone();
                let func = self.cx.hir.trait_def(tid).members.iter().find(|m| m.name == method)?.func;
                // A trait member takes the trait's arguments, then `Self`.
                let mut targs = b.args.clone();
                targs.push(ty);
                Some((func, b.args.first().copied().unwrap_or(Ty::Error), last(&b.args), targs))
            }
            _ => {
                let (adt, targs) = self.cx.hir.adt_of(ty)?;
                let targs = targs.to_vec();
                // `Simd` has the bitwise operators on integer lanes only.
                if Some(adt) == self.cx.hir.simd
                    && matches!(trait_name, "BitAnd" | "BitOr" | "BitXor" | "BitNot" | "Shl" | "Shr")
                    && !matches!(targs.first(), Some(Ty::Int(_)))
                {
                    return None;
                }
                let imp = self.cx.hir.adts[adt.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == tid)?.clone();
                let func = match self.cx.members[adt.0 as usize].get(method) {
                    Some(Member::Method(f)) => *f,
                    _ => return None,
                };
                let subst: Vec<(ParamId, Ty)> =
                    self.cx.hir.adts[adt.0 as usize].generics.iter().copied().zip(targs.iter().copied()).collect();
                let args: Vec<Ty> = imp.trait_ref.args.iter().map(|a| self.cx.hir.subst(*a, &subst)).collect();
                // Implemented again with other right operands (4.7): the one
                // `rhs` matches exactly.
                if let Some(rhs) = self.operator_rhs.take() {
                    let at = self.cx.hir.trait_def(tid).members.iter().position(|m| m.name == method)?;
                    let impls: Vec<crate::Impl> = self.cx.hir.adts[adt.0 as usize]
                        .impls
                        .iter()
                        .filter(|i| i.trait_ref.trait_ == tid)
                        .cloned()
                        .collect();
                    for i in impls {
                        let args: Vec<Ty> = i.trait_ref.args.iter().map(|a| self.cx.hir.subst(*a, &subst)).collect();
                        if args.first() == Some(&rhs) {
                            return Some((i.funcs[at], rhs, last(&args), targs));
                        }
                    }
                    return None;
                }
                Some((func, args.first().copied().unwrap_or(Ty::Error), last(&args), targs))
            }
        }
    }

    /// Whether `ty` has `show()`: every type but functions and trait
    /// types (chapter 2.14).
    fn showable(&mut self, ty: Ty) -> bool {
        let t = self.strip(ty);
        match t {
            Ty::Str | Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Error | Ty::Never | Ty::Param(_) => true,
            Ty::Adt(_) | Ty::App(_) => {
                self.cx.hir.adt_of(t).is_some_and(|(adt, _)| self.cx.hir.show_methods.contains_key(&adt))
            }
            // An error shows its message, and a trait that extends `Show`
            // has the value's own `show()`.
            _ if let Some(tr) = self.cx.hir.dyn_of(t) => self.cx.hir.text_slot(tr).is_some(),
            _ => false,
        }
    }

    fn check_showable(&mut self, e: ExprId) {
        let ty = self.strip(self.ty(e));
        if self.showable(ty) {
            return;
        }
        match ty {
            Ty::Adt(_) | Ty::App(_) => {
                let range = self.range(e);
                let t = self.show(ty);
                self.error_help(
                    range,
                    format!("`{t}` cannot be shown as text: its `show` is not `fun show(): String`"),
                    "give it the signature of the generated one, `pub fun show(): String`",
                );
            }
            t if self.cx.hir.dyn_of(t).is_some() => {
                let range = self.range(e);
                let t = self.show(t);
                self.error_help(
                    range,
                    format!("a value held as `{t}` cannot be shown as text: the trait does not extend `Show`"),
                    "declare the trait with it, `trait Name : Show`, or show one of its members",
                );
            }
            t => {
                let range = self.range(e);
                let t = self.show(t);
                self.error(range, format!("{} cannot be shown as text", a(t.as_str())));
            }
        }
    }

    /// A name used as a value.
    fn path(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let name = node.text().to_string();
        if let Some(m) = self.meta_of(node) {
            return match m {
                reflect::Meta::Constant { func } => self.annotation_constant(func, range),
                _ => self.meta_as_value(node, range),
            };
        }
        if let Some(f) = self.check_arg(&name) {
            let ty = self.cx.hir.funcs[f.0 as usize].ret;
            let call = ExprKind::Call { func: f, receiver: None, args: vec![], defaults: vec![], targs: vec![] };
            return self.alloc(call, ty, range);
        }
        if let Some(l) = self.lookup_local(&name) {
            let ty = self.body.locals[l.0 as usize].ty;
            let e = self.alloc(ExprKind::Local(l), ty, range);
            if self.lazy_locals.contains(&l) {
                return self.lazy_read(e, range);
            }
            if let Some(&(_, t)) = self.narrow.iter().rev().find(|(n, _)| *n == l) {
                if self.cx.hir.inner(ty) == Some(t) {
                    return self.alloc(ExprKind::NonNull(e), t, range);
                }
                return self.alloc(ExprKind::Downcast(e), t, range);
            }
            return e;
        }
        if name == "field"
            && let (Some(index), Some(s), Some(adt)) = (self.guard, self.self_local, self.self_adt)
        {
            let self_ty = self.body.locals[s.0 as usize].ty;
            let base = self.alloc(ExprKind::Local(s), self_ty, range);
            let ty = self.field_ty(adt, index);
            return self.alloc(ExprKind::Field { base, index }, ty, range);
        }
        if let Some(m) = self.member(&name) {
            return self.member_value(m, &name, range);
        }
        if let Some(recv) = self.implicit_receiver(&name, range) {
            return self.member_of(recv, &name, range, range);
        }
        if let Some(&p) = self.cx.scope.iter().rev().find(|p| self.cx.hir.params[p.0 as usize].name == name)
            && self.cx.hir.params[p.0 as usize].size
        {
            if let Some(&(_, Ty::Size(n))) = self.cx.reflect.bindings.iter().find(|(q, _)| *q == p) {
                return self.alloc(ExprKind::Lit(Lit::Int(i128::from(n))), Ty::INT, range);
            }
            return self.alloc(ExprKind::SizeParam(p), Ty::INT, range);
        }
        if let Some((adt, v)) = self.expected_variant(expect, &name) {
            return self.variant_value(adt, v, range, expect);
        }
        if let Some(e) = self.python_module(&name, range) {
            return e;
        }
        // `Unit` names the type and its one value, as `()` does.
        if name == "Unit" && self.cx.lookup(self.file, &name).is_none() {
            return self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range);
        }
        let found = match self.cx.nested_item_here(self.self_adt, &name) {
            Some(inner) => Some(inner),
            None => self.cx.item(self.file, &name, range),
        };
        self.item_value(found, &name, range, expect, false)
    }

    /// A top-level function used as a value (3.6): the lambda that calls
    /// it with its parameters, `{ a, b -> f(a, b) }`.
    fn function_value(&mut self, f: FuncId, name: &str, range: TextRange) -> ExprId {
        let def = &self.cx.hir.funcs[f.0 as usize];
        if !def.generics.is_empty() {
            self.error_help(
                range,
                format!("`{name}` is generic, so it is used as a value only through a lambda that says its types"),
                format!("write `{{ x: Type -> {name}(x) }}`"),
            );
            return self.error_expr(range);
        }
        if let Some(p) = def.params.iter().find(|p| p.inout || p.lazy || p.variadic) {
            let what = if p.inout {
                "an `inout` parameter"
            } else if p.lazy {
                "a lazy parameter"
            } else {
                "a variadic parameter"
            };
            let pname = p.name.clone();
            self.error_help(
                range,
                format!("`{name}` takes {what}, `{pname}`, which a function value cannot pass"),
                format!("call it in a lambda: `{{ ... -> {name}(...) }}`"),
            );
            return self.error_expr(range);
        }
        let params: Vec<(String, Ty)> = def.params.iter().map(|p| (p.name.clone(), p.ty)).collect();
        self.check_unsafe_call(f, range);
        let ret = self.ret_of(f, range);
        if ret == Ty::Error || params.iter().any(|(_, t)| *t == Ty::Error) {
            return self.error_expr(range);
        }
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let locals: Vec<LocalId> = params.iter().map(|(n, t)| self.add_local(n.clone(), *t, false, false)).collect();
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let args: Vec<(usize, ExprId)> = locals
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let t = self.body.locals[l.0 as usize].ty;
                (i, self.alloc(ExprKind::Local(*l), t, range))
            })
            .collect();
        let given: Vec<_> = args.iter().zip(&locals).map(|(a, l)| Some((*l, a.1))).collect();
        self.hold_arguments(f, None, &args);
        let call = ExprKind::Call { func: f, receiver: None, args, defaults: Vec::new(), targs: Vec::new() };
        let mut body = self.alloc(call, ret, range);
        if self.ensured_by_caller(f) {
            body = self.checked_after(f, given.clone(), body);
        }
        if self.has_clause(f, false) {
            body = self.checked_entry(f, given, body);
        }
        let frame = self.lambdas.pop().unwrap();
        self.scopes.pop();
        let ty = self.cx.hir.fn_(params.iter().map(|(_, t)| *t).collect(), ret);
        let end = self.body.locals.len() as u32;
        self.alloc(ExprKind::Lambda { params: locals, body, captures: frame.captures, locals: (start, end) }, ty, range)
    }

    /// A top-level declaration used as a value; `qualified` when it was
    /// named through its package, which reported it if it is missing.
    fn item_value(
        &mut self,
        found: Option<Item>,
        name: &str,
        range: TextRange,
        expect: Expect,
        qualified: bool,
    ) -> ExprId {
        let name = name.to_string();
        // An annotation's name, used without `@`.
        let found = if found.is_none() && !qualified { self.cx.lookup(self.file, &format!("@{name}")) } else { found };
        match found {
            Some(Item::Variant(adt, v)) => self.variant_value(adt, v, range, expect),
            Some(Item::Const(f)) => {
                // A stubbed `lazy let` is read through its stub (19.7).
                let f = match self.cx.hir.stub_readers.get(&f) {
                    Some(&reader) if reader != self.func => reader,
                    _ => f,
                };
                let ty = self.ret_of(f, range);
                self.alloc(
                    ExprKind::Call { func: f, receiver: None, args: vec![], defaults: vec![], targs: vec![] },
                    ty,
                    range,
                )
            }
            Some(Item::Func(f)) => {
                // A clause that only the program tests has no test here (32.6).
                if let Some(c) = self.clauses(f, false).into_iter().find(|c| !c.calls.is_empty()) {
                    self.error_help(
                        range,
                        format!(
                            "`{name}` requires `{}`, which only the program tests, so `{name}` is not used as a value",
                            c.text
                        ),
                        format!("call it in a lambda, where the test is known: `{{ ... -> {name}(...) }}`"),
                    );
                    return self.error_expr(range);
                }
                if let Some(shown) = self.asks_facts(f) {
                    self.error_help(
                        range,
                        format!("`{name}` needs `{shown}`, which a call through a function value does not check"),
                        format!("call it in a lambda: `{{ ... -> {name}(...) }}`"),
                    );
                    return self.error_expr(range);
                }
                if let Some(e) = self.c_callback(f, expect, range) {
                    if self.has_clause(f, false) && !self.cx.hir.gates.contains_key(&f) {
                        self.error_help(
                            range,
                            format!("`{name}` has a `requires`, which nothing checks when C calls it"),
                            "leave the clause out, and test the values in the body",
                        );
                        return self.error_expr(range);
                    }
                    return e;
                }
                self.function_value(f, &name, range)
            }
            Some(Item::Trait(_)) => {
                self.error(range, format!("`{name}` is a trait"));
                self.error_expr(range)
            }
            Some(Item::Annotation(_)) => {
                self.error_help(
                    range,
                    format!("`{name}` is an annotation"),
                    format!("write it before a declaration: `@{name}`"),
                );
                self.error_expr(range)
            }
            Some(Item::Fact(_)) => {
                self.error_help(
                    range,
                    format!("`{name}` is a fact"),
                    format!("a type names it: `Type[{name}]` (13.6)"),
                );
                self.error_expr(range)
            }
            Some(Item::Alias(_)) => {
                self.error_help(range, format!("`{name}` is a type"), format!("make one with `{name}(...)`"));
                self.error_expr(range)
            }
            Some(Item::Adt(id)) => {
                if self.cx.hir.adts[id.0 as usize].kind == AdtKind::Enum {
                    self.enum_not_constructible(id, range);
                } else {
                    self.error_help(range, format!("`{name}` is a type"), format!("make one with `{name}(...)`"));
                }
                self.error_expr(range)
            }
            None if qualified => self.error_expr(range),
            None => {
                if BUILTINS.contains(&name.as_str()) || CONVERSIONS.contains(&name.as_str()) {
                    return self.builtin_value(&name, range, expect);
                }
                self.unknown(&name, range);
                self.error_expr(range)
            }
        }
    }

    fn unknown(&mut self, name: &str, range: TextRange) {
        if self.scopes.behind_barrier(name) {
            self.error_help(
                range,
                format!("`{name}` is a variable of the running program, which a `comptime` block cannot read"),
                "a `comptime` block runs in the compiler: it sees constants and functions, and its own variables",
            );
            return;
        }
        if matches!(name, "mock" | "spy" | "stub") && self.cx.tests.is_none() {
            self.cx.error(
                self.file,
                range,
                format!("`{name}` makes a test double, and exists only in test code"),
                Some("use it in a `test` block, or in a function of a `_test.dovy` file".to_string()),
            );
            return;
        }
        let mut candidates: Vec<String> = self.scopes.names().map(str::to_string).collect();
        if let Some(adt) = self.self_adt {
            candidates.extend(self.cx.members[adt.0 as usize].keys().cloned());
        }
        if let Some(t) = self.self_trait {
            candidates.extend(self.cx.hir.trait_def(t).members.iter().map(|m| m.name.clone()));
        }
        candidates.extend(self.cx.pkgs.visible_names(self.file));
        candidates.extend(BUILTINS.iter().map(|s| s.to_string()));
        // An annotation is not a value, so it is not suggested for one.
        let prelude = &self.cx.pkgs.items[self.cx.pkgs.prelude];
        candidates.retain(|n| !matches!(prelude.get(n), Some(crate::collect::Item::Annotation(_))));
        let help = closest(name, candidates.iter().map(String::as_str)).map(|s| format!("did you mean `{s}`?"));
        self.cx.error(self.file, range, format!("cannot find `{name}`"), help);
    }

    /// A member of `self` named without `self.`.
    fn member_value(&mut self, m: Member, name: &str, range: TextRange) -> ExprId {
        if let Some(adt) = self.self_adt {
            self.check_vis(adt, name, range);
        }
        match m {
            Member::Field(index) => {
                if self.in_ctor {
                    // An inherited field is initialized already; when it is not
                    // a local here, it is private, which check_vis reported.
                    let adt = self.self_adt.unwrap();
                    if self.cx.member_owner[adt.0 as usize].get(name).is_some_and(|&o| o != adt) {
                        return self.error_expr(range);
                    }
                    self.error_help(
                        range,
                        format!("`{name}` is used before it is initialized"),
                        "fields are initialized from top to bottom",
                    );
                    return self.error_expr(range);
                }
                let Some(s) = self.self_local else {
                    self.error(range, format!("`{name}` is a field, and a static function has no instance"));
                    return self.error_expr(range);
                };
                let adt = self.self_adt.unwrap();
                let ty = self.own_field_ty(adt, index);
                let self_ty = self.body.locals[s.0 as usize].ty;
                let base = self.alloc(ExprKind::Local(s), self_ty, range);
                self.alloc(ExprKind::Field { base, index }, ty, range)
            }
            Member::Getter(f) => {
                let Some(s) = self.self_local else {
                    let msg = if self.in_ctor {
                        format!("the property `{name}` reads the instance, which is not complete yet")
                    } else {
                        format!("`{name}` is a property, and a static function has no instance")
                    };
                    self.error(range, msg);
                    return self.error_expr(range);
                };
                let self_ty = self.body.locals[s.0 as usize].ty;
                let base = self.alloc(ExprKind::Local(s), self_ty, range);
                self.finish_call(f, Some(base), &[], range, Expect::Infer)
            }
            Member::StaticGetter(f) => {
                // A trait's static property (5.2), read on the type at hand.
                let on = match (self.self_trait, self.self_adt) {
                    (Some(t), _) => self.own_self(t),
                    (_, Some(adt)) => self.own_ty(adt),
                    _ => Ty::Error,
                };
                self.type_targs = self.static_targs(f, on);
                self.finish_call(f, None, &[], range, Expect::Infer)
            }
            Member::Method(_) | Member::Static(_) => {
                self.error_help(range, format!("`{name}` is a function"), format!("call it: `{name}(...)`"));
                self.error_expr(range)
            }
            Member::Variant(v) => self.variant_value(self.self_adt.unwrap(), v, range, Expect::Infer),
        }
    }

    /// The variant `name` of the enum the context expects, written bare.
    fn expected_variant(&self, expect: Expect, name: &str) -> Option<(AdtId, usize)> {
        let (adt, _) = self.cx.hir.adt_of(self.strip(expect.hint()?))?;
        match self.cx.members[adt.0 as usize].get(name) {
            Some(Member::Variant(v)) => Some((adt, *v)),
            _ => None,
        }
    }

    /// A variant named without arguments: valid when it has no fields.
    fn variant_value(&mut self, adt: AdtId, v: usize, range: TextRange, expect: Expect) -> ExprId {
        let variant = &self.cx.hir.adts[adt.0 as usize].variants[v];
        if !variant.fields.is_empty() {
            let name = variant.name.clone();
            let n = variant.fields.len();
            let s = if n == 1 { "" } else { "s" };
            self.error_help(range, format!("`{name}` carries {n} field{s}"), format!("give its fields: `{name}(...)`"));
            return self.error_expr(range);
        }
        let inf = self.enum_infer(adt, expect);
        let Some(ty) = self.enum_type(adt, v, &inf, range) else { return self.error_expr(range) };
        self.alloc(ExprKind::Variant { adt, variant: v, fields: Vec::new() }, ty, range)
    }

    /// Start solving the parameters of a generic enum from the expected type.
    fn enum_infer(&mut self, adt: AdtId, expect: Expect) -> Infer {
        let generics = self.cx.hir.adts[adt.0 as usize].generics.clone();
        let mut inf = Infer::new(&generics);
        if let Some(h) = expect.hint() {
            let h = self.strip(h);
            if h == Ty::Error {
                generics.iter().for_each(|p| inf.set(*p, Ty::Error));
            }
            if self.cx.hir.adt_of(h).is_some_and(|(a, _)| a == adt) {
                for (p, t) in self.cx.hir.adt_subst(h) {
                    // A part of the hint not known yet (`known_part`) is
                    // left for the fields to solve.
                    if t != Ty::Error {
                        inf.set(p, t);
                    }
                }
            }
        }
        inf
    }

    /// The type of a variant once its parameters are solved.
    fn enum_type(&mut self, adt: AdtId, v: usize, inf: &Infer, range: TextRange) -> Option<Ty> {
        if let Some(p) = inf.unsolved() {
            let def = &self.cx.hir.adts[adt.0 as usize];
            let (ename, mut vname) = (def.name.clone(), def.variants[v].name.clone());
            if !def.variants[v].fields.is_empty() {
                vname.push_str("(...)");
            }
            let holes = vec!["Type"; def.generics.len()].join(", ");
            let pname = self.cx.hir.params[p.0 as usize].name.clone();
            self.error_help(
                range,
                format!("cannot tell which type `{pname}` is in this `{ename}`"),
                format!("write the type, as in `let x: {ename}<{holes}> = {vname}`"),
            );
            return None;
        }
        let args = inf.solution();
        if args.contains(&Ty::Error) {
            return Some(Ty::Error);
        }
        Some(self.cx.hir.app(adt, args))
    }

    /// A variant with arguments for its fields.
    fn variant_call(&mut self, adt: AdtId, v: usize, args: &[ast::Arg], range: TextRange, expect: Expect) -> ExprId {
        let variant = &self.cx.hir.adts[adt.0 as usize].variants[v];
        let name = variant.name.clone();
        let params: Vec<(String, Ty, bool)> = variant.fields.iter().map(|f| (f.name.clone(), f.ty, false)).collect();
        let named = variant.named;
        if params.is_empty() {
            self.error_help(range, format!("`{name}` carries no fields"), format!("write it without `()`: `{name}`"));
            return self.error_expr(range);
        }
        if !named && let Some(a) = args.iter().find(|a| a.name().is_some()) {
            self.error(a.syntax().text_range(), format!("the fields of `{name}` have no names; give them in order"));
            return self.error_expr(range);
        }
        let mut inf = self.enum_infer(adt, expect);
        let Some(fields) = self.match_args(&name, &params, args, range, &mut inf, &[]) else {
            return self.error_expr(range);
        };
        match self.enum_type(adt, v, &inf, range) {
            Some(ty) => {
                let made = self.alloc(ExprKind::Variant { adt, variant: v, fields }, ty, range);
                self.hold_parts(made);
                made
            }
            None => self.error_expr(range),
        }
    }

    fn enum_not_constructible(&mut self, adt: AdtId, range: TextRange) {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let (name, first) = (def.name.clone(), def.variants.first().map(|v| v.name.clone()));
        let help = match first {
            Some(v) => format!("make one of its variants, as in `{name}.{v}`"),
            None => "it has no variants yet".to_string(),
        };
        self.error_help(range, format!("`{name}` is an enum"), help);
    }

    fn prefix(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(op) = first_token(node) else { return self.error_expr(range) };
        let Some(operand) = node.children().next() else { return self.error_expr(range) };
        if op.kind() == MINUS
            && operand.kind() == LITERAL
            && matches!(operand.first_token().map(|t| t.kind()), Some(INT_NUMBER | FLOAT_NUMBER))
        {
            let e = self.literal(&operand, expect, true);
            self.body.exprs[e.0 as usize].span.range = range;
            return e;
        }
        match op.kind() {
            NOT_KW => {
                let e = self.expr(&operand, Expect::Ty(Ty::Bool));
                self.alloc(ExprKind::Unary(UnOp::Not, e), Ty::Bool, range)
            }
            MINUS => {
                let e = self.expr(&operand, expect.as_hint());
                let ty = self.ty(e);
                match ty {
                    Ty::Int(t) if !t.signed() => {
                        let t = self.show(ty);
                        self.error(range, format!("`-` cannot be applied to the unsigned type `{t}`"));
                        self.error_expr(range)
                    }
                    Ty::Int(_) | Ty::Float(_) | Ty::Error => self.alloc(ExprKind::Unary(UnOp::Neg, e), ty, range),
                    Ty::Never => e,
                    _ if let Some((func, _, out, targs)) = self.trait_operator("Neg", "neg", ty) => {
                        let call =
                            ExprKind::Call { func, receiver: Some(e), args: Vec::new(), defaults: Vec::new(), targs };
                        self.alloc(call, out, range)
                    }
                    _ => {
                        let t = self.show(ty);
                        self.error(range, format!("`-` is not defined for `{t}`"));
                        self.error_expr(range)
                    }
                }
            }
            TILDE => {
                let e = self.expr(&operand, expect.as_hint());
                let ty = self.ty(e);
                match ty {
                    Ty::Int(_) | Ty::Error => self.alloc(ExprKind::Unary(UnOp::BitNot, e), ty, range),
                    _ if let Some((func, _, out, targs)) = self.trait_operator("BitNot", "bitNot", ty) => {
                        let call =
                            ExprKind::Call { func, receiver: Some(e), args: Vec::new(), defaults: Vec::new(), targs };
                        self.alloc(call, out, range)
                    }
                    _ => {
                        let t = self.show(ty);
                        self.error(range, format!("`~` is defined for integers, not for `{t}`"));
                        self.error_expr(range)
                    }
                }
            }
            _ => self.error_expr(range),
        }
    }

    /// Check two operands that must have the same type. A literal takes
    /// the type of the other operand, whichever side it is on.
    fn operands(&mut self, lhs: &SyntaxNode, rhs: &SyntaxNode, expect: Expect) -> (ExprId, ExprId) {
        let hint = expect.as_hint();
        // `1 + 2.5` is a float: an integer literal follows a float literal.
        let rhs_first =
            is_number_literal(lhs) && (!is_number_literal(rhs) || (!is_float_literal(lhs) && is_float_literal(rhs)));
        if rhs_first {
            let r = self.expr(rhs, hint);
            // `2.0 * lanes`: the literal takes the lane type (27.5).
            let rt = self.ty(r);
            let lane = match self.cx.hir.adt_of(rt) {
                Some((adt, targs)) if Some(adt) == self.cx.hir.simd => targs.first().copied(),
                _ => None,
            };
            let l = self.expr(lhs, Expect::Hint(lane.unwrap_or(rt)));
            (l, r)
        } else {
            let l = self.expr(lhs, hint);
            let r = self.expr(rhs, Expect::Hint(self.ty(l)));
            (l, r)
        }
    }

    /// The common type of two operands, or an error.
    fn same_type(&mut self, l: ExprId, r: ExprId, op: &str, range: TextRange) -> Ty {
        let (a, b) = (self.ty(l), self.ty(r));
        match (a, b) {
            _ if a == b => a,
            (Ty::Error, _) | (_, Ty::Error) => Ty::Error,
            (Ty::Never, t) | (t, Ty::Never) => t,
            _ => {
                let (sa, sb) = (self.show(a), self.show(b));
                let simd = self.cx.hir.adt_of(a).is_some_and(|(x, _)| Some(x) == self.cx.hir.simd);
                let help = if a.is_numeric() && b.is_numeric() {
                    format!("numbers are never converted implicitly; convert one, as in `{sb}(x)` or `{sa}(x)`")
                } else if simd && matches!(op, "<<" | ">>" | "&" | "|" | "^") {
                    "the bitwise operators and shifts of `Simd` need integer lanes".to_string()
                } else {
                    format!("`{op}` needs two operands of the same type")
                };
                self.error_help(range, format!("`{op}` cannot combine `{sa}` and `{sb}`"), help);
                Ty::Error
            }
        }
    }

    fn binary(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let ops: Vec<SyntaxToken> =
            node.children_with_tokens().filter_map(|e| e.into_token()).filter(|t| !t.kind().is_trivia()).collect();
        let mut sides = node.children();
        let (Some(lhs), Some(rhs)) = (sides.next(), sides.next()) else { return self.error_expr(range) };
        let Some(op) = ops.last() else { return self.error_expr(range) };
        let negated = ops.iter().any(|t| t.kind() == NOT_KW);
        let op_text = if negated { "not in".to_string() } else { op.text().to_string() };
        let kind = match op.kind() {
            AND_KW | OR_KW => {
                let l = self.expr(&lhs, Expect::Ty(Ty::Bool));
                let facts = self.facts(l, op.kind() == AND_KW);
                let r = self.branch(&rhs, &facts, Expect::Ty(Ty::Bool));
                let logic = if op.kind() == AND_KW { Logic::And } else { Logic::Or };
                return self.alloc(ExprKind::Logic(logic, l, r), Ty::Bool, range);
            }
            IN_KW => return self.in_range(&lhs, &rhs, negated, range),
            QUESTION2 => return self.elvis(&lhs, &rhs, expect, range),
            PLUS => BinOp::Add,
            MINUS => BinOp::Sub,
            STAR => BinOp::Mul,
            SLASH => BinOp::Div,
            PERCENT => BinOp::Rem,
            AT => BinOp::MatMul,
            STAR2 => BinOp::Pow,
            AMP => BinOp::BitAnd,
            PIPE => BinOp::BitOr,
            CARET => BinOp::BitXor,
            SHL => BinOp::Shl,
            SHR => BinOp::Shr,
            EQ2 => BinOp::Eq,
            NEQ => BinOp::Ne,
            LT => BinOp::Lt,
            LTEQ => BinOp::Le,
            GT => BinOp::Gt,
            GTEQ => BinOp::Ge,
            EQ3 => BinOp::Identical,
            NEQ2 => BinOp::NotIdentical,
            _ => {
                self.not_yet(op.text_range(), &format!("`{op_text}`"));
                return self.error_expr(range);
            }
        };
        self.binary_of(kind, &op_text, &lhs, &rhs, expect, range)
    }

    /// `lhs op rhs` for the operator `kind`, written `op_text`.
    fn binary_of(
        &mut self,
        kind: BinOp,
        op_text: &str,
        lhs: &SyntaxNode,
        rhs: &SyntaxNode,
        expect: Expect,
        range: TextRange,
    ) -> ExprId {
        let (lhs, rhs) = (lhs.clone(), rhs.clone());
        let expect = if kind.is_comparison() { Expect::Infer } else { expect };
        // A type with an operator trait (2.14): `a + b` is `a.add(b)`.
        let (l, r) = if operator_trait(kind).is_some() && !is_number_literal(&lhs) {
            let l = self.expr(&lhs, expect.as_hint());
            let choices = self.operator_choices(kind, self.ty(l));
            if choices.len() > 1 {
                // The right operand picks the implementation: a number
                // literal takes the one number type offered.
                let numeric: Vec<Ty> = choices.iter().copied().filter(|t| t.is_numeric()).collect();
                let r = match numeric.as_slice() {
                    [t] if is_number_literal(&rhs) => self.expr(&rhs, Expect::Ty(*t)),
                    _ => self.expr(&rhs, Expect::Hint(self.ty(l))),
                };
                self.operator_rhs = Some(self.ty(r));
                if let Some((func, _, out, targs)) = self.operator_impl(kind, self.ty(l)) {
                    let call =
                        ExprKind::Call { func, receiver: Some(l), args: vec![(0, r)], defaults: Vec::new(), targs };
                    return self.alloc(call, out, range);
                }
                self.operator_rhs = None;
                if self.ty(r) != Ty::Error {
                    let (tl, tr) = (self.show(self.ty(l)), self.show(self.ty(r)));
                    let offered: Vec<String> = choices.iter().map(|t| format!("`{}`", self.show(*t))).collect();
                    self.error_help(
                        range,
                        format!("`{op_text}` cannot combine `{tl}` and `{tr}`"),
                        format!("`{tl}` takes {} on the right", offered.join(" or ")),
                    );
                }
                return self.error_expr(range);
            }
            if let Some((func, rhs_ty, out, targs)) = self.operator_impl(kind, self.ty(l)) {
                let r = self.expr(&rhs, Expect::Ty(rhs_ty));
                let call = ExprKind::Call { func, receiver: Some(l), args: vec![(0, r)], defaults: Vec::new(), targs };
                return self.alloc(call, out, range);
            }
            let r = self.expr(&rhs, Expect::Hint(self.ty(l)));
            (l, r)
        } else {
            self.operands(&lhs, &rhs, expect)
        };
        if matches!(kind, BinOp::Eq | BinOp::Ne) {
            let is_null = |ck: &Self, e: ExprId| matches!(ck.kind(e), ExprKind::Lit(Lit::Null));
            let value = match (is_null(self, l), is_null(self, r)) {
                (_, true) => Some(l),
                (true, false) => Some(r),
                _ => None,
            };
            if let Some(value) = value {
                let value = self.before_narrowing(value);
                let vt = self.ty(value);
                if !matches!(vt, Ty::Nullable(_) | Ty::Null | Ty::Error | Ty::Never) {
                    let t = self.show(vt);
                    self.error_help(
                        range,
                        format!("{} is never null", a(t.as_str())),
                        format!("declare the type `{t}?` if it can be missing"),
                    );
                    return self.error_expr(range);
                }
                let negated = kind == BinOp::Ne;
                return self.alloc(ExprKind::IsNull { value, negated }, Ty::Bool, range);
            }
            // `name == "x"` with `name` a `String?`: the other side is
            // lifted, so null is unequal to every value (7.4).
            let (lt, rt) = (self.ty(l), self.ty(r));
            if self.liftable(rt, lt) {
                self.lift(r, lt);
            } else if self.liftable(lt, rt) {
                self.lift(l, rt);
            }
        }
        if (self.cx.hir.is_dyn(self.ty(l)) || self.cx.hir.is_dyn(self.ty(r)))
            && !matches!(kind, BinOp::Identical | BinOp::NotIdentical)
            && self.cx.pkgs.pkg_of(self.file) != self.cx.pkgs.prelude
        {
            return self.dyn_binary(kind, op_text, l, r, range);
        }
        if let Some(e) = self.builtin_operator(kind, l, r, range) {
            return e;
        }
        if matches!(kind, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
            && let Some(e) = self.ordered_by_compare(kind, l, r, range)
        {
            return e;
        }
        if matches!(kind, BinOp::Eq | BinOp::Ne)
            && let Some(e) = self.collection_equality(kind, l, r, range)
        {
            return e;
        }
        let ty = self.binary_result(kind, op_text, l, r, range);
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        if kind == BinOp::Pow && matches!(ty, Ty::Float(_)) {
            return self.float_pow(l, r, ty, range);
        }
        self.alloc(ExprKind::Binary(kind, l, r), ty, range)
    }

    /// A name declared as a `T?` that a test made a `T` is read as a `T?`
    /// again: testing it once more is of no use, and not an error.
    fn before_narrowing(&mut self, value: ExprId) -> ExprId {
        let mut at = value;
        while let ExprKind::NonNull(x) | ExprKind::Downcast(x) = *self.kind(at) {
            at = x;
        }
        match *self.kind(at) {
            ExprKind::Local(l) if at != value && self.cx.hir.inner(self.body.locals[l.0 as usize].ty).is_some() => {
                self.tested_again.push(at);
                at
            }
            _ => value,
        }
    }

    /// `a ** b` on floats (7.3): the prelude's `a.pow(b)`, C's `pow`.
    fn float_pow(&mut self, l: ExprId, r: ExprId, ty: Ty, range: TextRange) -> ExprId {
        let found = self.cx.extensions.get("pow").cloned().unwrap_or_default().into_iter().map(|e| e.func).find(|f| {
            let file = self.cx.hir.funcs[f.0 as usize].span.file;
            self.cx.pkgs.pkg_of(file) == self.cx.pkgs.prelude && self.ext_recv(*f) == ty
        });
        let Some(func) = found else {
            self.not_yet(range, "`**` on this floating-point type");
            return self.error_expr(range);
        };
        let call =
            ExprKind::Call { func, receiver: Some(l), args: vec![(0, r)], defaults: Vec::new(), targs: Vec::new() };
        self.alloc(call, ty, range)
    }

    /// `a == b` on two maps or two sets of the same type whose values
    /// compare: a call of the prelude's `__mapEquals` or `__setEquals`,
    /// which ignore the order of insertion.
    fn collection_equality(&mut self, kind: BinOp, l: ExprId, r: ExprId, range: TextRange) -> Option<ExprId> {
        let ty = self.ty(l);
        if self.ty(r) != ty {
            return None;
        }
        let (adt, args) = self.cx.hir.adt_of(ty)?;
        let args = args.to_vec();
        let name = if Some(adt) == self.cx.hir.map {
            "__mapEquals"
        } else if Some(adt) == self.cx.hir.set {
            "__setEquals"
        } else {
            return None;
        };
        if !args.iter().all(|t| self.cx.hir.derives_eq(*t)) {
            return None;
        }
        let Some(Item::Func(func)) = self.cx.prelude_item(name) else { return None };
        let call =
            ExprKind::Call { func, receiver: None, args: vec![(0, l), (1, r)], defaults: Vec::new(), targs: args };
        let call = self.alloc(call, Ty::Bool, range);
        Some(if kind == BinOp::Ne { self.alloc(ExprKind::Unary(UnOp::Not, call), Ty::Bool, range) } else { call })
    }

    /// The type of `l op r`, or `Error` after reporting why it has none.
    fn binary_result(&mut self, op: BinOp, text: &str, l: ExprId, r: ExprId, range: TextRange) -> Ty {
        let ty = self.same_type(l, r, text, range);
        let ok = match op {
            BinOp::Add => ty.is_numeric() || ty == Ty::Str,
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => ty.is_numeric(),
            BinOp::Pow => matches!(ty, Ty::Int(_) | Ty::Float(_)),
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => matches!(ty, Ty::Int(_)),
            // Numbers have no matrix product: only a `MatMul` implementation.
            BinOp::MatMul => false,
            BinOp::Eq | BinOp::Ne => {
                if self.cx.hir.derives_eq(ty) {
                    return if ty == Ty::Error { Ty::Error } else { Ty::Bool };
                }
                if let Some((id, _)) = self.cx.hir.adt_of(ty) {
                    let def = &self.cx.hir.adts[id.0 as usize];
                    if def.kind == AdtKind::Class {
                        self.error_help(
                            range,
                            format!(
                                "`{text}` on a class compares contents, and `{}` does not implement `Eq`",
                                def.name
                            ),
                            "compare identity with `===`, or compare contents with `@Data` or `@Derive(Eq, Hash)` on the class",
                        );
                    } else if (Some(id) == self.cx.hir.map || Some(id) == self.cx.hir.set) && {
                        let args = self.cx.hir.adt_of(ty).map(|(_, a)| a.to_vec()).unwrap_or_default();
                        args.into_iter().all(|t| self.cx.hir.derives_eq(t))
                    } {
                        // Maps and sets of different types.
                        self.not_yet(range, "`==` on maps and sets of different types");
                    } else {
                        let name = self.show(ty);
                        self.error_help(
                            range,
                            format!("`{text}` compares contents, and `{name}` holds a type without `Eq`"),
                            "compare the fields that have it",
                        );
                    }
                    return Ty::Error;
                }
                matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str)
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str)
            }
            BinOp::Identical | BinOp::NotIdentical => match self.cx.hir.adt_of(ty) {
                Some((id, _)) if self.cx.hir.adts[id.0 as usize].kind == AdtKind::Class => true,
                Some(_) => {
                    self.error_help(range, "a value has no identity, so `===` does not apply", "compare it with `==`");
                    return Ty::Error;
                }
                _ => false,
            },
        };
        if ty == Ty::Error || ty == Ty::Never {
            return if op.is_comparison() && ty == Ty::Never { Ty::Bool } else { ty };
        }
        if !ok {
            let t = self.show(ty);
            let simd = self.cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.cx.hir.simd);
            match operator_trait(op) {
                Some(_) if simd && op.is_comparison() => {
                    self.error(range, format!("`{text}` is not defined for `{t}`"))
                }
                Some(_) if op.is_comparison() => match ty {
                    Ty::Adt(_) | Ty::App(_) => self.error_help(
                        range,
                        format!("`{text}` is not defined for `{t}`"),
                        format!("implement `Ord` on `{t}`, with `fun compare(other: {t}): Int`"),
                    ),
                    Ty::Param(_) => self.error_help(
                        range,
                        format!("`{text}` is not defined for `{t}`"),
                        format!("bound it with `Ord`: `<{t}: Ord>`"),
                    ),
                    _ => self.error(range, format!("`{text}` is not defined for `{t}`")),
                },
                Some(_) if simd => self.error_help(
                    range,
                    format!("`{text}` is not defined for `{t}`"),
                    "the bitwise operators and shifts of `Simd` need integer lanes",
                ),
                Some((tr, method)) if matches!(ty, Ty::Adt(_) | Ty::App(_) | Ty::Param(_)) => {
                    let help = match ty {
                        Ty::Param(_) => format!("bound it with `{tr}`: `<{t}: {tr}>`"),
                        _ => format!("implement `{tr}` on `{t}`, with `fun {method}(other: {t}): {t}`"),
                    };
                    self.error_help(range, format!("`{text}` is not defined for `{t}`"), help);
                }
                _ => self.error(range, format!("`{text}` is not defined for `{t}`")),
            }
            return Ty::Error;
        }
        if op.is_comparison() { Ty::Bool } else { ty }
    }

    /// `r.ok()`, `r.orElse(default)` and `r.orFail(message)` on a `Result`:
    /// the words that drop its error (chapter 9.3); `r.isOk()` and
    /// `r.isErr()` test which it holds.
    fn result_method(&mut self, recv: ExprId, rt: Ty, name: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let (ok, _) = self.cx.hir.result_of(rt).unwrap();
        let mut exprs: Vec<SyntaxNode> = args.iter().filter_map(|a| a.expr()).collect();
        // `r.orElse { e -> ... }`: the value computed from the error.
        let trailing = if name == "orElse" { self.extra_arg.take() } else { None };
        let with_fn = trailing.is_some()
            || (name == "orElse"
                && exprs.len() == 1
                && exprs[0].kind() == LAMBDA
                && child(&exprs[0], LAMBDA_PARAMS).is_some_and(|p| p.children().any(|n| n.kind() == LAMBDA_PARAM)));
        exprs.extend(trailing);
        let want = usize::from(!matches!(name, "ok" | "isOk" | "isErr"));
        if exprs.len() != want || args.iter().any(|a| a.name().is_some() || a.is_spread()) {
            let s = if want == 1 { "" } else { "s" };
            self.error(range, format!("`{name}` takes {want} argument{s}"));
            for e in &exprs {
                self.expr(e, Expect::Infer);
            }
            return self.error_expr(range);
        }
        match name {
            "isOk" | "isErr" => {
                let adt = self.cx.hir.result.expect("a Result type");
                let variant = if name == "isOk" { "Ok" } else { "Err" };
                let index =
                    self.cx.hir.adts[adt.0 as usize].variants.iter().position(|v| v.name == variant).unwrap_or(0);
                let tag = self.alloc(ExprKind::Builtin(Builtin::Tag, vec![recv]), Ty::INT, range);
                let want = self.alloc(ExprKind::Lit(Lit::Int(index as i128)), Ty::INT, range);
                self.alloc(ExprKind::Binary(BinOp::Eq, tag, want), Ty::Bool, range)
            }
            "ok" => {
                let ty = self.cx.hir.nullable(ok);
                let default = self.alloc(ExprKind::Lit(Lit::Null), Ty::Null, range);
                self.coerce(default, ty);
                self.alloc(ExprKind::Elvis { value: recv, default }, ty, range)
            }
            "orElse" if with_fn => {
                let (_, err) = self.cx.hir.result_of(rt).unwrap();
                let fn_ty = self.cx.hir.fn_(vec![err], ok);
                let f = self.expr(&exprs[0], Expect::Ty(fn_ty));
                let Some(Item::Func(func)) = self.cx.prelude_item("__orElseWith") else {
                    return self.error_expr(range);
                };
                self.alloc(
                    ExprKind::Call {
                        func,
                        receiver: None,
                        args: vec![(0, recv), (1, f)],
                        defaults: Vec::new(),
                        targs: vec![ok, err],
                    },
                    ok,
                    range,
                )
            }
            "orElse" => {
                let default = self.expr(&exprs[0], Expect::Ty(ok));
                self.alloc(ExprKind::Elvis { value: recv, default }, ok, range)
            }
            _ => {
                // The failure's message has the error's after the given
                // text: its message and causes when it is an `Error`, its
                // text otherwise (9.3).
                let msg = self.expr(&exprs[0], Expect::Ty(Ty::Str));
                let (_, err) = self.cx.hir.result_of(rt).unwrap();
                let is_error = match self.cx.prelude_item("Error") {
                    Some(Item::Trait(t)) => {
                        err != Ty::Error && self.implements(err, &TraitRef { trait_: t, args: Vec::new() })
                    }
                    _ => false,
                };
                let name = if is_error { "__orFailError" } else { "__orFailShown" };
                let Some(Item::Func(f)) = self.cx.prelude_item(name) else { return self.error_expr(range) };
                self.alloc(
                    ExprKind::Call {
                        func: f,
                        receiver: None,
                        args: vec![(0, recv), (1, msg)],
                        defaults: Vec::new(),
                        targs: vec![ok, err],
                    },
                    ok,
                    range,
                )
            }
        }
    }

    /// `a ?? b`.
    fn elvis(&mut self, lhs: &SyntaxNode, rhs: &SyntaxNode, expect: Expect, range: TextRange) -> ExprId {
        let hint = match expect.hint() {
            Some(t) if t != Ty::Error => Expect::Hint(self.cx.hir.nullable(t)),
            _ => Expect::Infer,
        };
        let value = self.expr(lhs, hint);
        let vt = self.ty(value);
        if self.cx.hir.result_of(vt).is_some() {
            self.error_help(
                self.range(value),
                "`??` is for values that may be null; a `Result` drops its error only through a word that says so",
                format!("write `{}.ok() ?? {}`, `.orElse(...)` or `.orFail(\"message\")`", lhs.text(), rhs.text()),
            );
            self.expr(rhs, Expect::Infer);
            return self.error_expr(range);
        }
        let inner = match self.cx.hir.inner(vt) {
            Some(t) => t,
            None if vt == Ty::Error => {
                self.expr(rhs, Expect::Infer);
                return self.error_expr(range);
            }
            // `break ?? x`: the left never gives a value, so neither does the whole.
            None if vt == Ty::Never => {
                self.expr(rhs, Expect::Infer);
                return value;
            }
            None => {
                let t = self.show(vt);
                self.error_help(
                    self.range(value),
                    format!("`??` needs a value that may be null on its left, and {} never is", a(t.as_str())),
                    "remove `??` and what follows it",
                );
                self.expr(rhs, Expect::Infer);
                return self.error_expr(range);
            }
        };
        let default = self.expr(rhs, Expect::Hint(inner));
        let dt = self.ty(default);
        let ty = if fits(dt, inner) || self.liftable(dt, inner) {
            if dt != inner && dt != Ty::Never && dt != Ty::Error {
                self.coerce(default, inner);
            }
            inner
        } else if dt == vt || dt == Ty::Null {
            self.coerce(default, vt);
            vt
        } else {
            // A conversion `coerce` accepts, such as a `String` default
            // for a `dyn?` value, gives the inner type; one it refuses is
            // reported there.
            self.coerce(default, inner);
            if self.ty(default) == inner { inner } else { Ty::Error }
        };
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        self.alloc(ExprKind::Elvis { value, default }, ty, range)
    }

    /// `x in a..b` and `x not in a..<b`, with each operand evaluated once.
    fn in_range(&mut self, lhs: &SyntaxNode, rhs: &SyntaxNode, negated: bool, range: TextRange) -> ExprId {
        let ends: Vec<SyntaxNode> = rhs.children().collect();
        if rhs.kind() == RANGE_EXPR && ends.len() == 1 {
            return self.in_open_range(lhs, rhs, &ends[0], negated, range);
        }
        if rhs.kind() != RANGE_EXPR || ends.len() != 2 {
            return self.in_collection(lhs, rhs, negated, range);
        }
        let inclusive = token(rhs, DOT2).is_some();
        let (value, start) = self.operands(lhs, &ends[0], Expect::Infer);
        let end = self.expr(&ends[1], Expect::Hint(self.ty(value)));
        let ty = self.same_type(value, start, "in", range);
        let ty2 = self.same_type(value, end, "in", range);
        if ty == Ty::Error || ty2 == Ty::Error {
            return self.error_expr(range);
        }
        if !matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Char) {
            let t = self.show(ty);
            self.not_yet(range, &format!("`in` on a range of `{t}`"));
            return self.error_expr(range);
        }
        let (tv, ts, te) = (self.temp(ty), self.temp(ty), self.temp(ty));
        let stmts = vec![
            Stmt::Let { local: tv, init: Some(value) },
            Stmt::Let { local: ts, init: Some(start) },
            Stmt::Let { local: te, init: Some(end) },
        ];
        let v1 = self.alloc(ExprKind::Local(tv), ty, range);
        let v2 = self.alloc(ExprKind::Local(tv), ty, range);
        let s = self.alloc(ExprKind::Local(ts), ty, range);
        let e = self.alloc(ExprKind::Local(te), ty, range);
        let lo = self.alloc(ExprKind::Binary(BinOp::Le, s, v1), Ty::Bool, range);
        let hi_op = if inclusive { BinOp::Le } else { BinOp::Lt };
        let hi = self.alloc(ExprKind::Binary(hi_op, v2, e), Ty::Bool, range);
        let mut test = self.alloc(ExprKind::Logic(Logic::And, lo, hi), Ty::Bool, range);
        if negated {
            test = self.alloc(ExprKind::Unary(UnOp::Not, test), Ty::Bool, range);
        }
        self.alloc(ExprKind::Block { stmts, tail: Some(test) }, Ty::Bool, range)
    }

    /// `x in a..`, `x in ..<b` and `x in ..b` (7.8): one comparison.
    fn in_open_range(
        &mut self,
        lhs: &SyntaxNode,
        rhs: &SyntaxNode,
        bound: &SyntaxNode,
        negated: bool,
        range: TextRange,
    ) -> ExprId {
        let from = bound.text_range().start() == rhs.text_range().start();
        let (value, b) = self.operands(lhs, bound, Expect::Infer);
        let ty = self.same_type(value, b, "in", range);
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        if !matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Char) {
            let t = self.show(ty);
            self.not_yet(range, &format!("`in` on a range of `{t}`"));
            return self.error_expr(range);
        }
        let op = if from {
            BinOp::Ge
        } else if token(rhs, DOT2).is_some() {
            BinOp::Le
        } else {
            BinOp::Lt
        };
        let mut test = self.alloc(ExprKind::Binary(op, value, b), Ty::Bool, range);
        if negated {
            test = self.alloc(ExprKind::Unary(UnOp::Not, test), Ty::Bool, range);
        }
        test
    }

    /// `x in c` and `x not in c` on anything but a closed range (7.9):
    /// `c.contains(x)`, or `c.containsKey(x)` on a map, with `x`
    /// evaluated first.
    fn in_collection(&mut self, lhs: &SyntaxNode, rhs: &SyntaxNode, negated: bool, range: TextRange) -> ExprId {
        let value = self.expr(lhs, Expect::Infer);
        let coll = self.expr(rhs, Expect::Infer);
        let (vt, ct) = (self.ty(value), self.ty(coll));
        if vt == Ty::Error || ct == Ty::Error {
            return self.error_expr(range);
        }
        let is_map = self.cx.hir.map.is_some_and(|m| self.cx.hir.adt_of(ct).is_some_and(|(a, _)| a == m));
        let name = if is_map { "containsKey" } else { "contains" };
        let has = self.has_index_method(ct, name) || !self.extensions_for(ct, name).is_empty();
        if !has {
            let shown = self.show(ct);
            self.error_help(
                self.range(coll),
                format!("`in` asks a collection whether it holds a value, and {} has no `contains`", a(&shown)),
                "`in` works on ranges, lists, sets, map keys, strings and any type with `contains(x): Bool`",
            );
            return self.error_expr(range);
        }
        let (tv, tc) = (self.temp(vt), self.temp(ct));
        let stmts = vec![Stmt::Let { local: tv, init: Some(value) }, Stmt::Let { local: tc, init: Some(coll) }];
        let recv = self.alloc(ExprKind::Local(tc), ct, self.range(coll));
        let mark = self.given_locals.len();
        self.given_locals.push((lhs.text_range(), tv));
        self.extra_arg = Some(lhs.clone());
        let mut test = self.method_of(recv, name, rhs.text_range(), &[], range, Expect::Infer);
        self.extra_arg = None;
        self.given_locals.truncate(mark);
        let tt = self.ty(test);
        if tt != Ty::Bool {
            if tt != Ty::Error {
                let (shown, got) = (self.show(ct), self.show(tt));
                self.error(range, format!("`in` needs `{name}` to give a `Bool`, and that of `{shown}` gives `{got}`"));
            }
            return self.error_expr(range);
        }
        if negated {
            test = self.alloc(ExprKind::Unary(UnOp::Not, test), Ty::Bool, range);
        }
        self.alloc(ExprKind::Block { stmts, tail: Some(test) }, Ty::Bool, range)
    }

    fn if_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let teaches = self.teaches.take() == Some(node.text_range());
        // In an annotation's check (13.9), the compiler takes the branch.
        if self.in_check() {
            return self.comptime_if(node, expect);
        }
        let range = node.text_range();
        let parts: Vec<SyntaxNode> = node.children().collect();
        let Some(cond) = parts.first() else { return self.error_expr(range) };
        let cond = self.expr(cond, Expect::Ty(Ty::Bool));
        let (tf, ff) = (self.facts(cond, true), self.facts(cond, false));
        let Some(then_node) = parts.get(1).filter(|n| n.kind() != ELSE_BRANCH) else {
            return self.error_expr(range);
        };
        let else_node = parts.iter().find(|n| n.kind() == ELSE_BRANCH).and_then(|e| e.children().next());
        let (then, els, ty) = match (expect, else_node) {
            (Expect::Discard, els) => {
                let t = self.branch(then_node, &tf, Expect::Discard);
                let e = els.map(|e| self.branch(&e, &ff, Expect::Discard));
                let never = self.ty(t) == Ty::Never && e.is_some_and(|e| self.ty(e) == Ty::Never);
                (t, e, if never { Ty::Never } else { Ty::Unit })
            }
            (_, None) => {
                if let Expect::Ty(want) = expect
                    && want != Ty::Unit
                    && want != Ty::Error
                {
                    self.error_help(
                        range,
                        format!("an `if` without `else` has no value, and a `{}` is expected here", self.show(want)),
                        "add an `else` branch",
                    );
                }
                let t = self.branch(then_node, &tf, Expect::Discard);
                (t, None, Ty::Unit)
            }
            (Expect::Ty(want), Some(els)) => {
                let t = self.branch(then_node, &tf, Expect::Ty(want));
                let e = self.branch(&els, &ff, Expect::Ty(want));
                let never = self.ty(t) == Ty::Never && self.ty(e) == Ty::Never;
                (t, Some(e), if never { Ty::Never } else { want })
            }
            // `if c then [] else xs`: the empty literal takes the other
            // branch's type.
            (_, Some(els)) if empty_literal(then_node) && !empty_literal(&els) => {
                let e = self.branch(&els, &ff, expect);
                let et = self.ty(e);
                let t = self.branch(then_node, &tf, if et == Ty::Never { expect } else { Expect::Hint(et) });
                let tt = self.ty(t);
                let ty = match self.lub(tt, et) {
                    Some(ty) => {
                        self.coerce(t, ty);
                        self.coerce(e, ty);
                        ty
                    }
                    None => {
                        let (a, b) = (self.show(tt), self.show(et));
                        self.error_help(
                            self.range(e),
                            format!("the branches of this `if` have different types: `{a}` and `{b}`"),
                            "both branches must give a value of the same type",
                        );
                        Ty::Error
                    }
                };
                (t, Some(e), ty)
            }
            (_, Some(els)) => {
                let t = self.branch(then_node, &tf, expect);
                let tt = self.ty(t);
                let e = if tt == Ty::Never {
                    self.branch(&els, &ff, expect)
                } else {
                    self.branch(&els, &ff, Expect::Hint(tt))
                };
                let et = self.ty(e);
                let ty = match self.lub(tt, et) {
                    Some(ty) => {
                        self.coerce(t, ty);
                        self.coerce(e, ty);
                        ty
                    }
                    None => {
                        let (a, b) = (self.show(tt), self.show(et));
                        self.error_help(
                            self.range(e),
                            format!("the branches of this `if` have different types: `{a}` and `{b}`"),
                            "both branches must give a value of the same type",
                        );
                        Ty::Error
                    }
                };
                (t, Some(e), ty)
            }
        };
        // After `if x == null then return`, `x` is not null.
        let then_never = self.ty(then) == Ty::Never;
        let else_never = els.is_some_and(|e| self.ty(e) == Ty::Never);
        if !teaches {
            // Not a statement of a block: what follows may run without it.
        } else if then_never && !else_never {
            self.narrow.extend(ff);
        } else if else_never && !then_never {
            self.narrow.extend(tf);
        }
        self.alloc(ExprKind::If { cond, then, els }, ty, range)
    }

    /// Postfix `?` (chapter 9.4).
    fn try_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(inner) = node.children().next() else { return self.error_expr(range) };
        // The value wanted, inside the function's own kind of result:
        // what infers the result type of a generic call, as in
        // `out.add(read(item)?)`.
        let hint = match (expect.hint(), self.ret) {
            (Some(want), Some(ret)) if want != Ty::Error && want != Ty::Unit => {
                match (self.cx.hir.result_of(ret), self.cx.hir.result) {
                    (Some((_, err)), Some(result)) => Expect::Hint(self.cx.hir.app(result, vec![want, err])),
                    _ if matches!(ret, Ty::Nullable(_)) => Expect::Hint(self.cx.hir.nullable(want)),
                    _ => Expect::Infer,
                }
            }
            _ => Expect::Infer,
        };
        let mut value = self.expr(&inner, hint);
        // `d?` on a `dyn`: the error of a call that failed (chapter 15.3).
        if self.is_dyn_value(value) {
            match self.prelude_call("__dynTry", vec![value], range) {
                Some(e) => value = e,
                None => return self.error_expr(range),
            }
        }
        let vt = self.ty(value);
        if matches!(vt, Ty::Error | Ty::Never) {
            return self.error_expr(range);
        }
        let in_fun = matches!(
            self.cx.sources[self.func.0 as usize],
            Source::Fun { .. } | Source::Test { .. } | Source::Script { .. } | Source::Generated { .. }
        );
        let ret = match self.ret {
            Some(r) if in_fun => r,
            _ if !in_fun => {
                self.error(range, "`?` is allowed only in functions, since it returns from one");
                return self.error_expr(range);
            }
            _ => {
                let name = self.cx.hir.funcs[self.func.0 as usize].name.clone();
                self.error_help(
                    range,
                    "a function that uses `?` needs a written result type",
                    format!("write it: `fun {name}(...): Type = ...`"),
                );
                return self.error_expr(range);
            }
        };
        let ret_is_result = self.cx.hir.result_of(ret).is_some();
        let ret_is_nullable = matches!(ret, Ty::Nullable(_));
        let ty = if let Some(t) = self.cx.hir.inner(vt) {
            if ret_is_result {
                self.error_help(
                    range,
                    "`?` on a value that may be null cannot say which error to return",
                    "write `x ?? return Err(...)`",
                );
                return self.error_expr(range);
            }
            if !ret_is_nullable && ret != Ty::Error {
                self.error_help(
                    range,
                    format!("`?` returns null, and this function returns {}", a(self.show(ret).as_str())),
                    "give a default with `??`, or return a nullable type",
                );
                return self.error_expr(range);
            }
            t
        } else if let Some((t, e)) = self.cx.hir.result_of(vt) {
            match self.cx.hir.result_of(ret) {
                Some((_, f)) if f == e || f == Ty::Error || e == Ty::Error => {
                    // In a `seq` block checked to learn its type.
                    if f == Ty::Error
                        && let Some((_, errors)) = self.yields.as_mut()
                    {
                        errors.push(e);
                    }
                    t
                }
                Some((_, f))
                    if let Some(tr) = self.cx.hir.dyn_of(f).cloned()
                        && self.implements(e, &tr) =>
                {
                    t
                }
                // `F` implements `From<E>`: the error is converted (9.4).
                Some((_, f)) if let Some(conv) = self.err_from(value, t, e, f, range) => {
                    value = conv;
                    t
                }
                Some((_, f)) => {
                    let trait_type = self.cx.hir.dyn_of(f).is_some();
                    // A declared type can take the error with `From` (9.4).
                    let declared = self.cx.hir.adt_of(f).is_some() && f != Ty::Str;
                    let (e, f) = (self.show(e), self.show(f));
                    let help = if trait_type {
                        let f = f.strip_prefix("any ").unwrap_or(&f);
                        format!("`{e}` does not implement `{f}`; list it after `:` where `{e}` is declared")
                    } else if declared {
                        format!(
                            "implement `From<{e}>` for `{f}` to convert it, handle the error with `match`, or make the error types the same"
                        )
                    } else {
                        "handle the error with `match`, or make the error types the same".to_string()
                    };
                    self.error_help(
                        range,
                        format!("`?` returns the error, {}, and this function's errors are `{f}`", a(&e)),
                        help,
                    );
                    return self.error_expr(range);
                }
                None if ret_is_nullable => {
                    self.error_help(
                        range,
                        "`?` on a `Result` in a function returning a nullable type would drop the error",
                        "drop the error on purpose with `.ok()?`, or handle it with `match`",
                    );
                    return self.error_expr(range);
                }
                None if ret == Ty::Error => t,
                None => {
                    self.error_help(
                        range,
                        format!("`?` returns the error, and this function returns {}", a(self.show(ret).as_str())),
                        "return a `Result`, or handle the error with `match`, `.orElse(...)` or `.ok() ?? default`",
                    );
                    return self.error_expr(range);
                }
            }
        } else {
            let msg = format!(
                "`?` needs a value that may be null or a `Result`, and {} is neither",
                a(self.show(vt).as_str())
            );
            self.error(range, msg);
            return self.error_expr(range);
        };
        let e = self.alloc(ExprKind::Try(value), ty, range);
        if self.lambdas.is_empty() && self.has_clause(self.func, true) {
            self.tries.insert(e);
        }
        if let Some(exits) = self.exits.as_mut() {
            exits.push(Exit::Try(value, range));
        }
        e
    }

    /// The result type of a lambda written without one, once its body is
    /// checked: the type the body's value and the `return`ed ones all fit.
    /// `what` names it in messages.
    fn leave_lambda(&mut self, body: ExprId, exits: Vec<Exit>, what: &str) -> Ty {
        let mut ret = self.ty(body);
        if ret == Ty::Error || exits.is_empty() {
            return ret;
        }
        for exit in &exits {
            let Exit::Return(value, _) = *exit else { continue };
            let t = value.map_or(Ty::Unit, |v| self.ty(v));
            ret = match (ret, t) {
                (_, Ty::Error | Ty::Never) => ret,
                (Ty::Never, _) => t,
                _ => self.lub(ret, t).unwrap_or(ret),
            };
        }
        if self.ty(body) != Ty::Never {
            self.coerce(body, ret);
        }
        self.check_exits(ret, exits, what);
        ret
    }

    /// Check the `return`s and `?`s that leave a lambda whose result type,
    /// `ret`, was learned from its body.
    fn check_exits(&mut self, ret: Ty, exits: Vec<Exit>, what: &str) {
        if ret == Ty::Error {
            return;
        }
        for exit in exits {
            let (value, range) = match exit {
                Exit::Return(Some(v), _) => {
                    if !matches!(self.ty(v), Ty::Error | Ty::Never) {
                        self.coerce(v, ret);
                    }
                    continue;
                }
                Exit::Return(None, range) => {
                    if ret != Ty::Unit {
                        self.error(range, format!("this {what} returns `{}`; give `return` a value", self.show(ret)));
                    }
                    continue;
                }
                Exit::Try(v, range) => (v, range),
            };
            let vt = self.ty(value);
            let shown = self.show(ret);
            let Some((t, err)) = self.cx.hir.result_of(vt) else {
                if !matches!(ret, Ty::Nullable(_)) {
                    self.error_help(
                        range,
                        format!("`?` returns null, and this {what} returns {}", a(&shown)),
                        format!("give a default with `??`, or write the type of the {what} with a nullable result"),
                    );
                }
                continue;
            };
            let Some((_, f)) = self.cx.hir.result_of(ret) else {
                self.error_help(
                    range,
                    format!("`?` returns the error, and this {what} returns {}", a(&shown)),
                    format!(
                        "give the {what} a written type whose result is a `Result`, and its last value as `Ok(...)`; or handle the error with `match`, `.orElse(...)` or `.ok() ?? default`"
                    ),
                );
                continue;
            };
            if f == err || f == Ty::Error || err == Ty::Error {
                continue;
            }
            if let Some(tr) = self.cx.hir.dyn_of(f).cloned()
                && self.implements(err, &tr)
            {
                continue;
            }
            if let Some(conv) = self.err_from(value, t, err, f, range) {
                // The conversion takes the operand's place, since the `?`
                // itself may have been wrapped since.
                self.body.exprs.swap(value.0 as usize, conv.0 as usize);
                if let ExprKind::Call { args, .. } = &mut self.body.exprs[value.0 as usize].kind {
                    args[0].1 = conv;
                }
                continue;
            }
            let (err, f) = (self.show(err), self.show(f));
            self.error_help(
                range,
                format!("`?` returns the error, {}, and this {what}'s errors are `{f}`", a(&err)),
                "handle the error with `match`, or make the error types the same",
            );
        }
    }

    /// `r?` where the function's errors are `F` and `F` implements
    /// `From<E>`: `__errFrom<T, E, F>(r)`, which converts the error.
    fn err_from(&mut self, value: ExprId, t: Ty, e: Ty, f: Ty, range: TextRange) -> Option<ExprId> {
        let Some(Item::Trait(from)) = self.cx.prelude_item("From") else { return None };
        if self.trait_args(f, from).is_none_or(|args| args != vec![e])
            && !matches!(f, Ty::Param(p) if self.cx.hir.params[p.0 as usize].bounds.iter().any(|b| b.trait_ == from && b.args == vec![e]))
        {
            return None;
        }
        let Some(Item::Func(conv)) = self.cx.prelude_item("__errFrom") else { return None };
        let result = self.cx.hir.result?;
        let ty = self.cx.hir.app(result, vec![t, f]);
        Some(self.alloc(
            ExprKind::Call {
                func: conv,
                receiver: None,
                args: vec![(0, value)],
                defaults: Vec::new(),
                targs: vec![t, e, f],
            },
            ty,
            range,
        ))
    }

    fn return_expr(&mut self, node: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        if matches!(
            self.cx.sources[self.func.0 as usize],
            Source::Ctor { .. }
                | Source::ParentInit { .. }
                | Source::TraitInit { .. }
                | Source::Default { .. }
                | Source::Const { .. }
        ) {
            self.error(range, "`return` is allowed only in functions");
            return self.error_expr(range);
        }
        let value = node.children().next();
        let Some(ret) = self.ret else {
            let name = self.cx.hir.funcs[self.func.0 as usize].name.clone();
            self.error_help(
                range,
                "a function that uses `return` needs a written result type",
                format!("write it: `fun {name}(...): Type = ...`"),
            );
            return self.error_expr(range);
        };
        let value = match value {
            // Checked once the lambda's result type is known.
            Some(v) if self.exits.is_some() => Some(self.expr(&v, Expect::Infer)),
            Some(v) => {
                let value = self.expr(&v, Expect::Ty(ret));
                {
                    if self.lambdas.is_empty() {
                        self.hold_result(value);
                    }
                    Some(value)
                }
            }
            None => {
                if ret != Ty::Unit && ret != Ty::Error {
                    self.error(range, format!("this function returns `{}`; give `return` a value", self.show(ret)));
                }
                if ret == Ty::Unit && self.lambdas.is_empty() && self.has_clause(self.func, true) {
                    let unit = self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range);
                    self.hold_result(unit);
                    Some(unit)
                } else {
                    None
                }
            }
        };
        let e = self.alloc(ExprKind::Return(value), Ty::Never, range);
        if let Some(l) = self.lambdas.last() {
            self.left_early.insert(l.start);
        }
        if self.lambdas.is_empty() {
            self.returns.push(e);
        }
        if let Some(exits) = self.exits.as_mut() {
            exits.push(Exit::Return(value, range));
        }
        e
    }

    // --------------------------------------------------------------- calls

    fn call(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let call = ast::CallExpr::cast(node.clone()).unwrap();
        let Some(callee) = call.callee() else { return self.error_expr(range) };
        let trailing = call.trailing_lambda();
        let args: Vec<ast::Arg> = call.arg_list().map(|l| l.args().collect()).unwrap_or_default();
        if callee.kind() == FIELD_EXPR
            && let Some(e) = self.reflect_construct(&callee, &args, trailing.as_ref(), range, expect)
        {
            return e;
        }
        if callee.kind() == FIELD_EXPR
            && let Some(lambda) = trailing.as_ref()
            && let Some(e) = self.reflect_call_block(&callee, &args, lambda, range)
        {
            return e;
        }
        if callee.kind() == FIELD_EXPR
            && trailing.is_none()
            && let Some(e) = self.reflect_call(&callee, node, &args, range)
        {
            return e;
        }
        // A call in the receiver, `(f()).g<T>()`, has its own: the outer
        // call's are put back after it.
        let mut wholes: Vec<Within> = Vec::new();
        let mine = child(node, TYPE_ARGS).map(|ta| {
            // As `written_whole`: a body does not say what declarations do.
            let parts = self.cx.hir.parts;
            let tys: Vec<Ty> = crate::collect::type_args(node)
                .unwrap_or_default()
                .iter()
                .map(|t| {
                    let (ty, whole) = self.cx.resolve_targ_whole(self.file, t, self.self_adt);
                    wholes.push(whole);
                    ty
                })
                .collect();
            self.cx.hir.parts = parts;
            (tys, ta.text_range())
        });
        let asks = wholes.iter().any(|w| !w.is_none()) && !inside::around_wrapped(self);
        let written = mine.as_ref().filter(|_| asks).cloned();
        let outer_targs = std::mem::replace(&mut self.explicit_targs, mine);
        let outer_extra = std::mem::replace(&mut self.extra_arg, trailing);
        let e = self.call_inner(&callee, &args, range, expect);
        if let Some(l) = std::mem::replace(&mut self.extra_arg, outer_extra) {
            self.error(l.text_range(), "this call does not take a trailing lambda");
        }
        if let Some((_, trange)) = std::mem::replace(&mut self.explicit_targs, outer_targs) {
            self.error(trange, "type arguments are given only to a generic function or type");
        } else if let Some((tys, trange)) = written
            && self.ty(e) != Ty::Error
        {
            let called = match self.kind(e) {
                ExprKind::Call { func, targs, .. } => {
                    let made = self.cx.reflect.expansions.get(func);
                    let expanded = made.is_some_and(|x| x.bindings.iter().map(|b| b.1).eq(tys.iter().copied()));
                    (*targs == tys || expanded).then_some(*func)
                }
                _ => None,
            };
            match called {
                Some(func) => {
                    self.targs_written.insert((self.range(e), func), (tys, wholes));
                }
                None => self.targs_not_checked(trange),
            }
        }
        e
    }

    fn call_inner(&mut self, callee: &SyntaxNode, args: &[ast::Arg], range: TextRange, expect: Expect) -> ExprId {
        let args = args.to_vec();
        match callee.kind() {
            PATH_EXPR => {
                let name = callee.text().to_string();
                let name_range = callee.text_range();
                // `yield(x)` in a `seq { ... }` block (8.6) sends `x` to the
                // block's emitter.
                if name == "yield"
                    && let Some(l) = self.lookup_local("__yield")
                {
                    let ty = self.body.locals[l.0 as usize].ty;
                    // Checked to learn the type of the elements: the value
                    // yielded is noted.
                    if self.yields.is_some()
                        && self.cx.hir.adt_of(ty).is_some_and(|(_, a)| a.first() == Some(&Ty::Error))
                    {
                        let mut t = Ty::Error;
                        if let [a] = &args[..]
                            && let Some(x) = a.expr()
                        {
                            let e = self.expr(&x, Expect::Infer);
                            t = self.ty(e);
                        }
                        if let Some((found, _)) = self.yields.as_mut() {
                            found.push(t);
                        }
                        return self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range);
                    }
                    let recv = self.alloc(ExprKind::Local(l), ty, name_range);
                    return self.method_of(recv, "emit", name_range, &args, range, expect);
                }
                if let Some(l) = self.lookup_local(&name) {
                    if let Some(&(_, t)) = self.deferred.iter().find(|(d, _)| *d == l)
                        && self.cx.hir.fn_of(t).is_some()
                    {
                        // Read as its written type (3.1).
                        let callee = self.expr(callee, Expect::Infer);
                        return self.call_value(callee, &args, range);
                    }
                    let ty = self.body.locals[l.0 as usize].ty;
                    if self.cx.hir.fn_of(ty).is_none() {
                        let inner = self.cx.hir.inner(ty).unwrap_or(ty);
                        if self.cx.hir.adt_of(inner).is_some_and(|(a, _)| Some(a) == self.cx.hir.cfn) {
                            let callee = self.expr(callee, Expect::Infer);
                            return self.call_value(callee, &args, range);
                        }
                        if self.cx.hir.fn_of(inner).is_some() {
                            // Checked against null before, it is a function.
                            let read = self.expr(callee, Expect::Infer);
                            if self.cx.hir.fn_of(self.ty(read)).is_some() {
                                return self.call_value(read, &args, range);
                            }
                            let help = if self.body.locals[l.0 as usize].mutable {
                                "copy it to a `let` and check that against null".to_string()
                            } else {
                                format!("check it first, as in `if {name} != null`")
                            };
                            self.error_help(name_range, format!("`{name}` may be null, so it cannot be called"), help);
                        } else if ty != Ty::Error {
                            self.error(name_range, format!("`{name}` is not a function"));
                        }
                        self.extra_arg = None;
                        return self.error_expr(range);
                    }
                    let callee = self.alloc(ExprKind::Local(l), ty, name_range);
                    return self.call_value(callee, &args, range);
                }
                if self.member(&name).is_none()
                    && let Some(recv) = self.implicit_receiver(&name, name_range)
                {
                    return self.method_of(recv, &name, name_range, &args, range, expect);
                }
                if let Some(m) = self.member(&name) {
                    if let Some(adt) = self.self_adt {
                        self.check_vis(adt, &name, name_range);
                    }
                    return match m {
                        Member::Method(f) => {
                            let Some(s) = self.self_local else {
                                let msg = if self.in_ctor {
                                    format!("`{name}` is a method, and the instance is not complete yet")
                                } else {
                                    format!("`{name}` is a method, and a static function has no instance")
                                };
                                if self.in_ctor {
                                    self.not_yet(name_range, "calling a method during construction");
                                } else {
                                    self.error(name_range, msg);
                                }
                                return self.error_expr(range);
                            };
                            let mutates =
                                matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { mutates: true, .. });
                            if mutates && !self.mutates {
                                self.error_help(
                                    name_range,
                                    format!("`{name}` changes `self`, so this method changes it too"),
                                    "declare this method `mut fun`",
                                );
                            }
                            let self_ty = self.body.locals[s.0 as usize].ty;
                            let recv = self.alloc(ExprKind::Local(s), self_ty, name_range);
                            self.finish_call(f, Some(recv), &args, range, expect)
                        }
                        Member::Static(f) => {
                            let on = match (self.self_trait, self.self_adt) {
                                (Some(t), _) => self.own_self(t),
                                (_, Some(adt)) => self.own_ty(adt),
                                _ => Ty::Error,
                            };
                            self.type_targs = self.static_targs(f, on);
                            self.finish_call(f, None, &args, range, expect)
                        }
                        Member::Field(index) => {
                            let ty = self.own_field_ty(self.self_adt.unwrap(), index);
                            if self.cx.hir.fn_of(ty).is_some() || self.is_c_fn(ty) {
                                let callee = self.member_value(m, &name, name_range);
                                return self.call_value(callee, &args, range);
                            }
                            self.error(name_range, format!("`{name}` is a field, not a function"));
                            self.error_expr(range)
                        }
                        Member::Getter(_) | Member::StaticGetter(_) => {
                            self.error_help(
                                name_range,
                                format!("`{name}` is a property"),
                                format!("read it without `()`: `{name}`"),
                            );
                            self.error_expr(range)
                        }
                        Member::Variant(v) => self.variant_call(self.self_adt.unwrap(), v, &args, range, expect),
                    };
                }
                if let Some((adt, v)) = self.expected_variant(expect, &name) {
                    return self.variant_call(adt, v, &args, range, expect);
                }
                let found = match self.cx.nested_item_here(self.self_adt, &name) {
                    Some(inner) => Some(inner),
                    None => self.cx.item(self.file, &name, name_range),
                };
                self.item_call(found, &name, name_range, &args, range, expect, false)
            }
            FIELD_EXPR => self.method_call(callee, &args, range, expect),
            _ => {
                let extra = self.extra_arg.take();
                let f = self.expr(callee, Expect::Infer);
                self.extra_arg = extra;
                let ty = self.ty(f);
                if self.cx.hir.fn_of(ty).is_none() {
                    if ty != Ty::Error {
                        let shown = self.cx.hir.show(ty);
                        self.error(callee.text_range(), format!("a `{shown}` cannot be called"));
                    }
                    self.extra_arg = None;
                    return self.error_expr(range);
                }
                self.call_value(f, &args, range)
            }
        }
    }

    /// A call of a top-level declaration: a function, a constructor or a
    /// variant; `qualified` when it was named through its package.
    #[allow(clippy::too_many_arguments)]
    fn item_call(
        &mut self,
        found: Option<Item>,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
        qualified: bool,
    ) -> ExprId {
        let name = name.to_string();
        // An annotation's name, used without `@`.
        let found = if found.is_none() && !qualified { self.cx.lookup(self.file, &format!("@{name}")) } else { found };
        match found {
            Some(Item::Variant(adt, v)) => self.variant_call(adt, v, args, range, expect),
            Some(Item::Func(f)) => {
                let call = self.finish_call(f, None, args, range, expect);
                if name == "check" { self.rule_call(f, call, range) } else { call }
            }
            Some(Item::Adt(id)) if self.cx.hir.adts[id.0 as usize].kind == AdtKind::Enum => {
                self.enum_not_constructible(id, name_range);
                self.error_expr(range)
            }
            Some(Item::Adt(id)) => {
                if self.cx.read_only.contains(&id) && self.self_adt != Some(id) && !self.tests_see(id) {
                    self.error_help(
                        name_range,
                        format!("`{name}` is `pub(read)`, so only `{name}` itself can make one"),
                        "use one of its static functions",
                    );
                }
                let ctor = self.cx.hir.adts[id.0 as usize].ctor;
                self.finish_call(ctor, None, args, range, expect)
            }
            Some(Item::Alias(id)) => self.alias_call(id, &name, name_range, args, range, expect),
            Some(Item::Const(_)) => {
                self.error(name_range, format!("`{name}` is a constant, not a function"));
                self.error_expr(range)
            }
            Some(Item::Annotation(_)) => {
                self.error_help(
                    name_range,
                    format!("`{name}` is an annotation, not a function"),
                    format!("write it before a declaration: `@{name}(...)`"),
                );
                self.error_expr(range)
            }
            Some(Item::Trait(_)) => {
                self.error_help(
                    name_range,
                    format!("`{name}` is a trait, so it cannot be made"),
                    format!("make a type that implements it: `class Name : {name} {{ ... }}`"),
                );
                self.error_expr(range)
            }
            Some(Item::Fact(_)) => {
                self.error_help(
                    range,
                    format!("`{name}` is a fact"),
                    format!("a type names it: `Type[{name}]` (13.6)"),
                );
                self.error_expr(range)
            }
            None if qualified => self.error_expr(range),
            None => self.builtin_call(&name, name_range, args, range),
        }
    }

    /// `x.m(...)` and `Type.f(...)`.
    fn method_call(&mut self, callee: &SyntaxNode, args: &[ast::Arg], range: TextRange, expect: Expect) -> ExprId {
        let safe = token(callee, QUESTION_DOT).is_some();
        let Some(base) = callee.children().next() else { return self.error_expr(range) };
        let Some(name_node) = child(callee, NAME_REF) else {
            let f = self.tuple_field(callee, &base);
            let ty = self.ty(f);
            let c_fn = |t: Ty| self.cx.hir.adt_of(t).is_some_and(|(a, _)| Some(a) == self.cx.hir.cfn);
            if ty != Ty::Error
                && self.cx.hir.fn_of(ty).is_none()
                && !c_fn(ty)
                && !self.cx.hir.inner(ty).is_some_and(c_fn)
            {
                let shown = self.cx.hir.show(ty);
                self.error(callee.text_range(), format!("a `{shown}` cannot be called"));
                return self.error_expr(range);
            }
            return self.call_value(f, args, range);
        };
        let name = name_node.text().to_string();
        let name_range = name_node.text_range();
        if base.kind() == SUPER_EXPR {
            return self.super_member(&base, &name, name_range, Some(args), range, expect);
        }
        if let Some(pkg) = self.package_base(&base)
            && !self.native_gap(&base, &name, name_range)
        {
            let found = self.cx.qualified_item(self.file, pkg, &name, name_range);
            return self.item_call(found, &name, name_range, args, range, expect, true);
        }
        // `Trait.Inner(...)`: a type declared inside a trait (5.2).
        if let Some(inner) = self.trait_nested_base(&base, &name, name_range) {
            return self.item_call(Some(Item::Adt(inner)), &name, name_range, args, range, expect, true);
        }
        if base.kind() == PATH_EXPR
            && base.text() == "String"
            && name == "fromC"
            && self.lookup_local("String").is_none()
        {
            return self.text_from_c(args, range);
        }
        // `u8.wrapping(n)`, `u8.saturating(n)` (2.2).
        if matches!(name.as_str(), "wrapping" | "saturating")
            && self.is_builtin_value(&base)
            && let Some(target @ Ty::Int(_)) = Ty::primitive(&base.text().to_string())
        {
            return self.int_fitted(target, &name, args, range);
        }
        if base.kind() == GENERIC_EXPR
            && let Some(e) = self.trait_operator_call(&base, &name, name_range, args, range)
        {
            return e;
        }
        if base.kind() == GENERIC_EXPR
            && let Some(inner) = base.children().next()
            && let Some(adt) = self.static_base(&inner)
        {
            return self.generic_static_call(adt, &base, &name, name_range, args, range, expect);
        }
        if let Some(p) = self.type_param_base(&base) {
            return self.param_static_call(p, &name, name_range, args, range, expect);
        }
        if let Some((adt, targs)) = self.alias_base(&base) {
            return self.static_call_at(adt, targs, base.text_range(), &name, name_range, args, range, expect);
        }
        if let Some(adt) = self.static_base(&base) {
            let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
            if base.kind() == PATH_EXPR && !self.cx.is_nested(adt) {
                self.cx.item(self.file, &adt_name, base.text_range());
            }
            // `Outer.Inner(...)`: a nested type's constructor (4.6).
            if !self.cx.members[adt.0 as usize].contains_key(&name) && self.cx.nested.contains_key(&(adt, name.clone()))
            {
                let inner = self.cx.nested_path(self.file, adt, &name, name_range, self.self_adt);
                return self.item_call(inner.map(Item::Adt), &name, name_range, args, range, expect, true);
            }
            return match self.cx.members[adt.0 as usize].get(&name).copied() {
                Some(Member::Static(f)) => {
                    self.check_vis(adt, &name, name_range);
                    let on = self.own_ty(adt);
                    self.type_targs = self.static_targs(f, on);
                    self.finish_call(f, None, args, range, expect)
                }
                Some(Member::Variant(v)) => self.variant_call(adt, v, args, range, expect),
                Some(_) => {
                    self.error_help(
                        name_range,
                        format!("`{name}` belongs to each `{adt_name}`, not to the type"),
                        format!("call it on an instance: `x.{name}(...)`"),
                    );
                    self.error_expr(range)
                }
                None if name == "checked" && self.has_checked(adt) => {
                    let call =
                        self.item_call(Some(Item::Adt(adt)), &adt_name, name_range, args, range, Expect::Infer, true);
                    self.checked_call(call, range)
                }
                None => {
                    self.unknown_member(adt, &name, name_range);
                    self.error_expr(range)
                }
            };
        }
        // The receiver's own calls, `xs[1].f<T>()` reading `get`, must not
        // take this call's trailing lambda or type arguments.
        let extra = self.extra_arg.take();
        let targs = self.explicit_targs.take();
        let recv = self.expr(&base, Expect::Infer);
        self.extra_arg = extra;
        self.explicit_targs = targs;
        if safe {
            return self
                .safe_access(recv, range, |ck, r| ck.method_of(r, &name, name_range, args, range, Expect::Infer));
        }
        let call = self.method_of(recv, &name, name_range, args, range, expect);
        let call = self.append_slice(call);
        self.append_parts(call)
    }

    /// `sb.append(text.slice(from, until))` on a `StringBuilder` becomes
    /// `sb.__appendSlice(text, from, until)`: the bytes are copied from
    /// where they are, with no string made for the slice (17.4).
    fn append_slice(&mut self, call: ExprId) -> ExprId {
        let ExprKind::Call { func, receiver: Some(sb), ref args, ref defaults, .. } = *self.kind(call) else {
            return call;
        };
        if args.len() != 1 || !defaults.is_empty() || self.cx.hir.func(func).name != "StringBuilder.append" {
            return call;
        }
        let ExprKind::Call { func: slice, receiver: Some(text), args: ref parts, defaults: ref left, .. } =
            *self.kind(args[0].1)
        else {
            return call;
        };
        if self.cx.hir.func(slice).name != "String.slice" || self.ty(text) != Ty::Str {
            return call;
        }
        let (parts, left) = (parts.clone(), left.clone());
        // An end written there is never null: it goes as it is.
        let (name, parts) = match (&parts[..], left.as_slice()) {
            (&[from, (p, end)], []) => match *self.kind(end) {
                ExprKind::Lift(end) => ("__appendSlice", vec![from, (p, end)]),
                _ => return call,
            },
            ([_], [1]) => ("__appendSliceToEnd", parts),
            _ => return call,
        };
        let Some((adt, _)) = self.cx.hir.adt_of(self.ty(sb)) else { return call };
        let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get(name).copied() else { return call };
        let mut args = vec![(0, text)];
        args.extend(parts.iter().map(|&(p, e)| (p + 1, e)));
        self.body.exprs[call.0 as usize].kind =
            ExprKind::Call { func: f, receiver: Some(sb), args, defaults: Vec::new(), targs: Vec::new() };
        call
    }

    /// `sb.append("a$n b$s")` on a `StringBuilder`, and `addText` on a
    /// `ByteBuffer`, append each part in its turn, with no string made of
    /// them all (17.4). Every value is worked out before the first part is
    /// appended, as when the string was made first: one may read the
    /// builder, or fail.
    fn append_parts(&mut self, call: ExprId) -> ExprId {
        let ExprKind::Call { func, receiver: Some(recv), ref args, ref defaults, .. } = *self.kind(call) else {
            return call;
        };
        if args.len() != 1 || !defaults.is_empty() {
            return call;
        }
        if !matches!(self.cx.hir.func(func).name.as_str(), "StringBuilder.append" | "ByteBuffer.addText") {
            return call;
        }
        let whole = args[0].1;
        let mut parts = Vec::new();
        self.text_parts(whole, &mut parts);
        // An `Int` alone is written where it goes, with no text made of it.
        let digits = self.cx.hir.adt_of(self.ty(recv)).and_then(|(adt, _)| {
            match self.cx.members[adt.0 as usize].get("__appendInt").copied() {
                Some(Member::Method(f)) => Some(f),
                _ => None,
            }
        });
        if let [InterpPart::Expr(e)] = parts[..]
            && self.ty(e) == Ty::INT
            && let Some(func) = digits
        {
            self.body.exprs[call.0 as usize].kind = ExprKind::Call {
                func,
                receiver: Some(recv),
                args: vec![(0, e)],
                defaults: Vec::new(),
                targs: Vec::new(),
            };
            return call;
        }
        if parts.len() < 2 {
            return call;
        }
        let (range, ty) = (self.range(call), self.ty(call));
        let mut stmts = Vec::new();
        let on_ty = self.ty(recv);
        // A builder named by a `let` or a parameter is read there each time.
        let on = match *self.kind(recv) {
            ExprKind::Local(l) if self.keeps_value(l) => l,
            _ => {
                let on = self.temp(on_ty);
                stmts.push(Stmt::Let { local: on, init: Some(recv) });
                on
            }
        };
        let mut texts = Vec::new();
        for part in parts {
            texts.push(match part {
                InterpPart::Text(t) => self.alloc(ExprKind::Lit(Lit::Str(t)), Ty::Str, range),
                InterpPart::Expr(e) => {
                    let (at, ty) = (self.range(e), self.ty(e));
                    // An integer is written as digits in its turn; the text
                    // of another value, which its `show` may make, is made
                    // now.
                    let (value, held) = match ty {
                        Ty::Str | Ty::Int(_) => (e, ty),
                        _ => (self.alloc(ExprKind::Interp(vec![InterpPart::Expr(e)]), Ty::Str, at), Ty::Str),
                    };
                    let steady = matches!(*self.kind(value), ExprKind::Local(l) if self.keeps_value(l));
                    let read = if steady {
                        value
                    } else {
                        let local = self.temp(held);
                        stmts.push(Stmt::Let { local, init: Some(value) });
                        self.alloc(ExprKind::Local(local), held, at)
                    };
                    match held {
                        Ty::Str => read,
                        Ty::INT if digits.is_some() => read,
                        _ => self.alloc(ExprKind::Interp(vec![InterpPart::Expr(read)]), Ty::Str, at),
                    }
                }
            });
        }
        for text in texts {
            let on = self.alloc(ExprKind::Local(on), on_ty, range);
            let one = ExprKind::Call {
                func: if self.ty(text) == Ty::INT { digits.unwrap_or(func) } else { func },
                receiver: Some(on),
                args: vec![(0, text)],
                defaults: Vec::new(),
                targs: Vec::new(),
            };
            let one = self.alloc(one, ty, range);
            stmts.push(Stmt::Expr(one));
        }
        let tail = self.alloc(ExprKind::Local(on), on_ty, range);
        self.body.exprs[call.0 as usize].kind = ExprKind::Block { stmts, tail: Some(tail) };
        call
    }

    /// Whether nothing changes what the local `l` holds.
    fn keeps_value(&self, l: LocalId) -> bool {
        let d = &self.body.locals[l.0 as usize];
        !d.mutable && !d.boxed && !d.inout
    }

    /// The parts of a text made by interpolation or `+`, in order; empty
    /// ones are left out.
    fn text_parts(&self, e: ExprId, out: &mut Vec<InterpPart>) {
        match self.kind(e) {
            ExprKind::Interp(parts) => {
                for p in parts {
                    match p {
                        InterpPart::Text(t) if t.is_empty() => {}
                        InterpPart::Text(t) => out.push(InterpPart::Text(t.clone())),
                        InterpPart::Expr(x) if self.ty(*x) == Ty::Str => self.text_parts(*x, out),
                        InterpPart::Expr(x) => out.push(InterpPart::Expr(*x)),
                    }
                }
            }
            ExprKind::Binary(BinOp::Add, l, r) if self.ty(e) == Ty::Str => {
                self.text_parts(*l, out);
                self.text_parts(*r, out);
            }
            ExprKind::Lit(Lit::Str(t)) => {
                if !t.is_empty() {
                    out.push(InterpPart::Text(t.clone()));
                }
            }
            _ => out.push(InterpPart::Expr(e)),
        }
    }

    /// `recv.name(args)`, with `recv` checked.
    fn method_of(
        &mut self,
        recv: ExprId,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let name = name.to_string();
        let rt = self.ty(recv);
        if self.cx.hir.is_dyn(rt)
            && !matches!(name.as_str(), "show" | "get")
            && self.extensions_for(rt, &name).is_empty()
        {
            return self.dyn_call(recv, &name, args, range);
        }
        // `scope.spawn(on = placement) { ... }`: a remote task owned by
        // `scope`, on the node the placement picks (29.4).
        if name == "spawn"
            && args.iter().any(|a| a.name().is_some_and(|n| n.text() == "on"))
            && let Some(Item::Adt(scope)) = self.cx.prelude_item("TaskScope")
            && self.cx.hir.adt_of(rt).is_some_and(|(a, _)| a == scope)
        {
            return self.spawn_placed(recv, name_range, args, range, expect);
        }
        if matches!(name.as_str(), "run" | "spawn" | "parMap" | "race")
            && self.is_cluster(rt)
            && let Some((adt, _)) = self.cx.hir.adt_of(rt)
            && let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get(&name).copied()
        {
            return self.remote_task(recv, f, name_range, args, range, expect);
        }
        if matches!(name.as_str(), "map" | "filter" | "flatMap" | "groupBy" | "reduce" | "sortBy" | "keyBy")
            && self.is_distributed(rt)
            && let Some((adt, _)) = self.cx.hir.adt_of(rt)
            && let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get(&name).copied()
        {
            return self.distributed_stage(recv, f, &name, name_range, args, range, expect);
        }
        if matches!(name.as_str(), "join" | "leftJoin" | "fullJoin")
            && self.is_cluster_adt(rt, "KeyedDistributed")
            && let Some((adt, _)) = self.cx.hir.adt_of(rt)
            && let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get(&name).copied()
        {
            return self.distributed_terminal(recv, f, &name, args, range, expect);
        }
        if matches!(name.as_str(), "collect" | "count")
            && self.is_distributed(rt)
            && let Some((adt, _)) = self.cx.hir.adt_of(rt)
            && let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get(&name).copied()
        {
            return self.distributed_terminal(recv, f, &name, args, range, expect);
        }
        if let Some(target) = self.remote_target(rt)
            && let Some((adt, _)) = self.cx.hir.adt_of(rt)
            && !self.cx.members[adt.0 as usize].contains_key(&name)
            && self.extensions_for(rt, &name).is_empty()
        {
            return self.remote_call(recv, target, &name, name_range, args, range);
        }
        if let Err(()) = self.no_extension_applies(recv, &name, name_range) {
            return self.error_expr(range);
        }
        if let Some(kind) = operator_of_method(&name)
            && !self.operator_choices(kind, rt).is_empty()
            && let Some((tys, _)) = self.explicit_targs.as_ref()
            && tys.len() == 1
        {
            // `v.mul<f64>(2.0)`: the implementation for that right operand.
            let rhs = tys[0];
            self.explicit_targs = None;
            return self.operator_by_name(kind, recv, rhs, args, range);
        }
        if let Some(kind) = operator_of_method(&name)
            && self.operator_choices(kind, rt).len() > 1
            && let [arg] = args
            && arg.name().is_none()
            && let Some(node) = arg.expr()
            && !is_number_literal(&node)
        {
            // `x.matmul(y)`: a right operand that is not a number literal
            // picks the implementation by its own type, as the operator
            // would; a literal could take several and stays ambiguous.
            let r = self.expr(&node, Expect::Infer);
            let rhs = self.ty(r);
            if rhs == Ty::Error {
                return self.error_expr(range);
            }
            if self.operator_choices(kind, rt).contains(&rhs) {
                self.operator_rhs = Some(rhs);
                let found = self.operator_impl(kind, rt);
                self.operator_rhs = None;
                let Some((func, _, out, targs)) = found else { return self.error_expr(range) };
                let call =
                    ExprKind::Call { func, receiver: Some(recv), args: vec![(0, r)], defaults: Vec::new(), targs };
                return self.alloc(call, out, range);
            }
            let (t, r) = (self.show(rt), self.show(rhs));
            let (trait_name, _) = operator_trait(kind).unwrap_or_default();
            let offered: Vec<String> =
                self.operator_choices(kind, rt).iter().map(|c| format!("`{trait_name}<{}>`", self.show(*c))).collect();
            self.error_help(
                range,
                format!("`{t}` does not implement `{trait_name}<{r}>`"),
                format!("`{t}` implements {}", offered.join(" and ")),
            );
            return self.error_expr(range);
        }
        if let Some(kind) = operator_of_method(&name)
            && self.operator_choices(kind, rt).len() > 1
        {
            let sym = operator_symbol(kind);
            let (trait_name, _) = operator_trait(kind).unwrap_or_default();
            let first = self.operator_choices(kind, rt)[0];
            let first = self.show(first);
            self.error_help(
                name_range,
                format!("`{name}` has several implementations here, one for each right operand"),
                format!(
                    "write the operator, `x {sym} y`, whose right operand picks one, or name it: `x.{name}<{first}>(y)` or `{trait_name}<{first}>.{name}(x, y)`"
                ),
            );
            return self.error_expr(range);
        }
        if let Some(f) = self.extension_for(recv, &name, name_range) {
            if matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Extension { getter: true, .. }) {
                self.error_help(
                    name_range,
                    format!("`{name}` is a property"),
                    format!("read it without `()`: `x.{name}`"),
                );
                return self.error_expr(range);
            }
            return self.finish_call(f, Some(recv), args, range, expect);
        }
        if let Some(f) = self.generated_member(recv, &name) {
            return self.finish_call(f, Some(recv), args, range, expect);
        }
        if name == "copy"
            && let Some((adt, _)) = self.cx.hir.adt_of(self.ty(recv))
            && !self.cx.members[adt.0 as usize].contains_key("copy")
        {
            let def = &self.cx.hir.adts[adt.0 as usize];
            if def.kind == AdtKind::Value
                || (def.kind == AdtKind::Class && self.cx.hir.has_builtin(crate::Annotated::Adt(adt), "Data"))
            {
                return self.copy_call(recv, adt, name_range, args, range);
            }
        }
        match self.ty(recv) {
            t if self.cx.hir.result_of(t).is_some()
                && matches!(name.as_str(), "ok" | "orElse" | "orFail" | "isOk" | "isErr") =>
            {
                self.result_method(recv, t, &name, args, range)
            }
            t if let Some((adt, _)) = self.cx.hir.adt_of(t) => {
                match self.cx.members[adt.0 as usize].get(&name).copied() {
                    Some(Member::Method(f)) => {
                        self.check_vis(adt, &name, name_range);
                        // A trait's `mut fun` default changes a value, not a
                        // class instance (5.2).
                        let mutates =
                            matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { mutates: true, .. })
                                || (self.trait_member_mutates(f) && self.cx.hir.adts[adt.0 as usize].kind.is_value());
                        if mutates && let Err((msg, help)) = self.changeable(recv, f) {
                            let msg = match self.kind(recv) {
                                ExprKind::Local(l) if !self.body.locals[l.0 as usize].is_self => {
                                    let n = &self.body.locals[l.0 as usize].name;
                                    format!("`{name}` changes `{n}`, which is not a `var`")
                                }
                                _ => format!("`{name}` is a `mut fun`: {msg}"),
                            };
                            match help {
                                Some(h) => self.error_help(name_range, msg, h),
                                None => self.error(name_range, msg),
                            }
                        }
                        self.finish_call(f, Some(recv), args, range, expect)
                    }
                    Some(Member::Static(_)) => {
                        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
                        self.error_help(
                            name_range,
                            format!("`{name}` is a static function of `{adt_name}`"),
                            format!("call it on the type: `{adt_name}.{name}(...)`"),
                        );
                        self.error_expr(range)
                    }
                    Some(Member::Field(_)) => {
                        let callee = self.member_of(recv, &name, name_range, name_range);
                        let ty = self.ty(callee);
                        if self.cx.hir.fn_of(ty).is_some() || self.is_c_fn(ty) {
                            return self.call_value(callee, args, range);
                        }
                        // A value of another language may be callable.
                        if self.cx.hir.is_dyn(ty) {
                            return self.dyn_call(callee, "__call__", args, range);
                        }
                        self.error(name_range, format!("`{name}` is a field, not a function"));
                        self.error_expr(range)
                    }
                    Some(Member::Variant(_)) => {
                        self.variant_on_instance(adt, &name, name_range);
                        self.error_expr(range)
                    }
                    Some(Member::Getter(g)) => {
                        if self.cx.hir.is_dyn(self.cx.hir.funcs[g.0 as usize].ret) {
                            let callee = self.member_of(recv, &name, name_range, name_range);
                            return self.dyn_call(callee, "__call__", args, range);
                        }
                        self.error_help(
                            name_range,
                            format!("`{name}` is a property"),
                            format!("read it without `()`: `x.{name}`"),
                        );
                        self.error_expr(range)
                    }
                    Some(Member::StaticGetter(_)) => {
                        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
                        self.error_help(
                            name_range,
                            format!("`{name}` is a static property of `{adt_name}`"),
                            format!("read it on the type: `{adt_name}.{name}`"),
                        );
                        self.error_expr(range)
                    }
                    None if self.unread_rows(recv) => self.error_expr(range),
                    None => {
                        self.unknown_member(adt, &name, name_range);
                        self.error_expr(range)
                    }
                }
            }
            t @ Ty::Dyn(_) => match self.dyn_member(t, &name) {
                Some((f, false)) => {
                    // A trait object may hold a value shared by its copies:
                    // changing it in place would change them all.
                    if self.trait_member_mutates(f) && !self.own_iterator {
                        let shown = self.show(t);
                        self.error_help(
                            name_range,
                            format!("`{name}` changes its receiver, and a trait object (`{shown}`) is read-only"),
                            "change it through a generic parameter, `fun f<C: Trait>(c: inout C)`, or through its own type",
                        );
                    }
                    self.finish_call(f, Some(recv), args, range, expect)
                }
                Some((_, true)) => {
                    self.error_help(
                        name_range,
                        format!("`{name}` is a property"),
                        format!("read it without `()`: `x.{name}`"),
                    );
                    self.error_expr(range)
                }
                None => {
                    self.unknown_dyn_member(t, &name, name_range);
                    self.error_expr(range)
                }
            },
            Ty::Param(p) => match self.bound_member(p, &name) {
                Some((f, false)) if self.is_static_member(f) => {
                    let pname = self.cx.hir.params[p.0 as usize].name.clone();
                    self.error_help(
                        name_range,
                        format!("`{name}` is a static function, called on the type"),
                        format!("write `{pname}.{name}(...)`"),
                    );
                    self.error_expr(range)
                }
                Some((f, false)) => {
                    if self.trait_member_mutates(f)
                        && let Err((msg, help)) = self.assignable(recv)
                    {
                        let msg = match self.kind(recv) {
                            ExprKind::Local(l) if !self.body.locals[l.0 as usize].is_self => {
                                let n = &self.body.locals[l.0 as usize].name;
                                format!("`{name}` changes `{n}`, which is not a `var`")
                            }
                            _ => format!("`{name}` is a `mut fun`: {msg}"),
                        };
                        match help {
                            Some(h) => self.error_help(name_range, msg, h),
                            None => self.error(name_range, msg),
                        }
                    }
                    self.finish_call(f, Some(recv), args, range, expect)
                }
                Some((_, true)) => {
                    self.error_help(
                        name_range,
                        format!("`{name}` is a property"),
                        format!("read it without `()`: `x.{name}`"),
                    );
                    self.error_expr(range)
                }
                None => {
                    self.unknown_param_member(p, &name, name_range);
                    self.error_expr(range)
                }
            },
            Ty::Str if name == "toC" => self.text_to_c(recv, args, range),
            Ty::Str if name == "charCount" => {
                if !args.is_empty() {
                    self.error(range, "`charCount` takes no arguments");
                }
                self.alloc(ExprKind::Builtin(Builtin::CharCount, vec![recv]), Ty::INT, range)
            }
            Ty::Error => self.error_expr(range),
            t @ Ty::Nullable(_) => {
                self.maybe_null(recv, t, name_range);
                self.error_expr(range)
            }
            t => {
                let shown = self.show(t);
                // A member of a trait some built-in type implements.
                let owner = self.cx.hir.builtin_impls.iter().map(|(_, i)| i.trait_ref.trait_).find(|tr| {
                    self.cx.hir.trait_def(*tr).members.iter().any(|m| m.name == name && !m.getter && !m.is_static)
                });
                if let Some(tr) = owner {
                    let tname = self.cx.hir.trait_def(tr).name.clone();
                    self.error_help(
                        name_range,
                        format!("`{shown}` does not implement `{tname}`, which has `{name}`"),
                        format!("implement it: `extend {shown} : {tname} {{ ... }}`"),
                    );
                    return self.error_expr(range);
                }
                self.not_yet(name_range, &format!("the method `{name}` of `{shown}`"));
                self.error_expr(range)
            }
        }
    }

    /// `base` names a type, as in `Point.origin()`.
    /// `Type<A, B>.name(args)`: a static member of a generic type, with
    /// the type's arguments given.
    #[allow(clippy::too_many_arguments)]
    fn generic_static_call(
        &mut self,
        adt: AdtId,
        base: &SyntaxNode,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
        let given = crate::collect::type_args(base).unwrap_or_default();
        let mut targs: Vec<Ty> = match self.cx.auto_lanes(self.file, adt, &given, self.self_adt) {
            Some(t) => t,
            None => given.iter().map(|t| self.cx.resolve_targ(self.file, t, self.self_adt)).collect(),
        };
        let generics = self.cx.hir.adts[adt.0 as usize].generics.clone();
        let want = generics.len();
        // Parameters left out take their defaults: `Seq<Int>.empty()`.
        while targs.len() < want
            && let Some(d) = self.cx.param_default(generics[targs.len()])
        {
            targs.push(d);
        }
        let trange = child(base, TYPE_ARGS).map_or(base.text_range(), |t| t.text_range());
        if targs.len() != want {
            let s = if want == 1 { "" } else { "s" };
            let verb = if targs.len() == 1 { "is" } else { "are" };
            self.error(trange, format!("`{adt_name}` takes {want} type argument{s}, and {} {verb} given", targs.len()));
            return self.error_expr(range);
        }
        self.static_call_at(adt, targs, trange, name, name_range, args, range, expect)
    }

    /// The type and the type arguments of the alias `base` names, as the
    /// base of `Names.new()` with `type Names = Stack<String>` (2.12).
    fn alias_base(&mut self, base: &SyntaxNode) -> Option<(AdtId, Vec<Ty>)> {
        let item = match base.kind() {
            PATH_EXPR => {
                let name = base.text().to_string();
                if self.lookup_local(&name).is_some() || self.member(&name).is_some() {
                    return None;
                }
                self.cx.lookup(self.file, &name)?
            }
            FIELD_EXPR => {
                let pkg = self.package_base(&base.children().next()?)?;
                self.cx.pkgs.exported(pkg, &child(base, NAME_REF)?.text().to_string())?
            }
            _ => return None,
        };
        let Item::Alias(id) = item else { return None };
        if !self.cx.aliases[id].generics.is_empty() {
            return None;
        }
        let t = self.cx.alias_type(id);
        let (adt, targs) = self.cx.hir.adt_of(t).map(|(a, targs)| (a, targs.to_vec()))?;
        if base.kind() == PATH_EXPR {
            self.cx.item(self.file, &base.text().to_string(), base.text_range());
        }
        Some((adt, targs))
    }

    /// `name(args)`, a static member of `adt` with its type arguments.
    #[allow(clippy::too_many_arguments)]
    fn static_call_at(
        &mut self,
        adt: AdtId,
        targs: Vec<Ty>,
        trange: TextRange,
        name: &str,
        name_range: TextRange,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
        match self.cx.members[adt.0 as usize].get(name).copied() {
            Some(Member::Static(f)) => {
                self.check_vis(adt, name, name_range);
                self.type_targs = Some(targs);
                self.finish_call(f, None, args, range, expect)
            }
            Some(_) => {
                self.error_help(
                    name_range,
                    format!("`{name}` belongs to each `{adt_name}`, not to the type"),
                    format!("call it on an instance: `x.{name}(...)`"),
                );
                self.error_expr(range)
            }
            None if name == "checked" && self.has_checked(adt) => {
                self.explicit_targs = Some((targs, trange));
                let call =
                    self.item_call(Some(Item::Adt(adt)), &adt_name, name_range, args, range, Expect::Infer, true);
                self.explicit_targs = None;
                self.checked_call(call, range)
            }
            None => {
                self.unknown_member(adt, name, name_range);
                self.error_expr(range)
            }
        }
    }

    /// `Trait.name` with `base` naming a trait that declares a type `name`
    /// (chapter 5.2): that type.
    fn trait_nested_base(&mut self, base: &SyntaxNode, name: &str, range: TextRange) -> Option<AdtId> {
        if !matches!(base.kind(), PATH_EXPR | FIELD_EXPR) || self.package_base(base).is_some() {
            return None;
        }
        let outer @ Item::Trait(t) = self.static_scope_within(base, 0)? else { return None };
        self.cx.trait_nested.get(&(t, name.to_string()))?;
        self.used_trait(base, t);
        match self.cx.nested_item_path(self.file, outer, name, range, self.self_adt)? {
            Item::Adt(a) => Some(a),
            _ => None,
        }
    }

    /// A trait declared at the top level, named at `base`, is used there.
    fn used_trait(&mut self, base: &SyntaxNode, t: TraitId) {
        if base.kind() == PATH_EXPR && !self.cx.trait_outer.contains_key(&t) {
            self.cx.item(self.file, &base.text().to_string(), base.text_range());
        }
    }

    fn static_base(&mut self, base: &SyntaxNode) -> Option<AdtId> {
        self.static_base_within(base, 0)
    }

    /// Types nested deeper than this are not looked for, so that a long
    /// member chain `a.b.b...` is not walked again at each of its links.
    const NESTED_TYPE_DEPTH: u32 = 16;

    fn static_base_within(&mut self, base: &SyntaxNode, depth: u32) -> Option<AdtId> {
        match self.static_scope_within(base, depth)? {
            Item::Adt(a) => Some(a),
            _ => None,
        }
    }

    /// The type or trait that `base` names, as the base of `X.name`: a
    /// type, or a type or trait declared inside one (4.6, 5.2).
    fn static_scope_within(&mut self, base: &SyntaxNode, depth: u32) -> Option<Item> {
        if base.kind() == FIELD_EXPR {
            let first = base.children().next()?;
            let name_node = child(base, NAME_REF)?;
            let name = name_node.text().to_string();
            // `Outer.Inner`, a type or trait declared inside a type or a
            // trait (4.6, 5.2).
            if matches!(first.kind(), PATH_EXPR | FIELD_EXPR)
                && depth < Self::NESTED_TYPE_DEPTH
                && self.package_base(&first).is_none()
                && let Some(outer) = self.static_scope_within(&first, depth + 1)
                && self.cx.nested_of(outer, &name).is_some()
            {
                if let Item::Trait(t) = outer {
                    self.used_trait(&first, t);
                }
                return self.cx.nested_item_path(self.file, outer, &name, name_node.text_range(), self.self_adt);
            }
            // `module.Class`, a class of a stubbed Python module (15.3).
            if first.kind() == PATH_EXPR {
                let module = first.text().to_string();
                if self.lookup_local(&module).is_none()
                    && self.member(&module).is_none()
                    && self.cx.lookup(self.file, &module).is_none()
                    && let Some(Item::Adt(id)) = self.cx.pkgs.python_class(self.file, &module, &name)
                {
                    return Some(Item::Adt(id));
                }
            }
            // `pkg.Type`, with `pkg` an imported package.
            let pkg = self.package_base(&first)?;
            return match self.cx.pkgs.exported(pkg, &name) {
                Some(Item::Adt(id)) => Some(Item::Adt(id)),
                _ => None,
            };
        }
        if base.kind() != PATH_EXPR {
            return None;
        }
        let name = base.text().to_string();
        if self.lookup_local(&name).is_some() || self.member(&name).is_some() {
            return None;
        }
        match self.cx.lookup_scoped(self.file, &name, self.self_adt) {
            Some(found @ (Item::Adt(_) | Item::Trait(_))) => Some(found),
            _ => None,
        }
    }

    /// `base` names an imported package, as in `pg.connect()`: a local, a
    /// member or a declaration of that name wins.
    fn package_base(&self, base: &SyntaxNode) -> Option<usize> {
        if base.kind() != PATH_EXPR {
            return None;
        }
        let name = base.text().to_string();
        if self.lookup_local(&name).is_some() || self.member(&name).is_some() {
            return None;
        }
        // An imported package hides a name of the prelude, such as `check`.
        let item = self.cx.lookup(self.file, &name);
        if item.is_some() && item != self.cx.prelude_item(&name) {
            return None;
        }
        self.cx.pkgs.alias(self.file, &name)
    }

    /// Whether `base.name` goes to Python because Dovy's own library does
    /// not have `name` (15.10), with a warning; or a typed binding of the
    /// module (15.3), with none.
    fn native_gap(&mut self, base: &SyntaxNode, name: &str, range: TextRange) -> bool {
        let Some((module, typed)) = self.cx.pkgs.native_gap(self.file, &base.text().to_string(), name) else {
            return false;
        };
        if typed {
            return true;
        }
        let file = self.file;
        if !self.cx.hir.warnings.iter().any(|w| w.file == file && w.range == range) {
            self.cx.hir.warnings.push(crate::Diagnostic {
                file,
                range,
                message: format!("Dovy's own `{module}` has no `{name}`: it comes from the Python package"),
                help: Some(
                    "the program then needs Python; `native = \"only\"` on the package in [python-dependencies] refuses that".into(),
                ),
            });
        }
        true
    }

    /// `base?.member`: `access` builds the member on the `T` inside.
    fn safe_access(
        &mut self,
        base: ExprId,
        range: TextRange,
        access: impl FnOnce(&mut Self, ExprId) -> ExprId,
    ) -> ExprId {
        let bt = self.ty(base);
        let inner = match self.cx.hir.inner(bt) {
            Some(t) => t,
            None if bt == Ty::Error => return self.error_expr(range),
            None => {
                let t = self.show(bt);
                self.error_help(
                    self.range(base),
                    format!("`?.` is for values that may be null, and {} never is", a(t.as_str())),
                    "use `.`",
                );
                return self.error_expr(range);
            }
        };
        let tmp = self.temp(inner);
        self.tag_from(tmp, base);
        let brange = self.range(base);
        let recv = self.alloc(ExprKind::Local(tmp), inner, brange);
        let access = access(self, recv);
        let ty = match self.ty(access) {
            Ty::Error => return self.error_expr(range),
            Ty::Unit | Ty::Never => Ty::Unit,
            t @ Ty::Nullable(_) => t,
            t => self.cx.hir.nullable(t),
        };
        self.alloc(ExprKind::SafeAccess { base, tmp, access }, ty, range)
    }

    /// Report a member used on a value that may be null.
    fn maybe_null(&mut self, e: ExprId, ty: Ty, range: TextRange) {
        let what = match self.kind(e) {
            ExprKind::Local(l) => format!("`{}`", self.body.locals[l.0 as usize].name),
            _ => "this".to_string(),
        };
        let mutable = matches!(self.kind(e), ExprKind::Local(l) if self.body.locals[l.0 as usize].mutable);
        let help = if mutable {
            "a `var` is not narrowed by a null check, since it can change; copy it to a `let` first, or use `?.` or `??`"
        } else {
            "check it first (`if x != null`), or use `?.` or `??`"
        };
        self.error_help(range, format!("{what} may be null (its type is `{}`)", self.show(ty)), help);
    }

    fn variant_on_instance(&mut self, adt: AdtId, name: &str, range: TextRange) {
        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
        self.error_help(
            range,
            format!("`{name}` is a variant of `{adt_name}`, not a member of each one"),
            format!("write `{adt_name}.{name}`, or test for it with `match`"),
        );
    }

    /// Report a member used outside its type when its visibility keeps it
    /// inside.
    /// Test code sees every member of its project's types (chapter 19.2).
    /// The receiver of a method a class inherits, seen as an instance of
    /// the class that declares it.
    fn receiver_for(&mut self, func: FuncId, recv: ExprId) -> ExprId {
        let FuncKind::Method { adt: owner, .. } = self.cx.hir.funcs[func.0 as usize].kind else { return recv };
        let rt = self.ty(recv);
        if self.cx.hir.adt_of(rt).is_none_or(|(a, _)| a == owner) {
            return recv;
        }
        if let Some(up) = self.cx.hir.ancestor(rt, owner) {
            self.wrap(recv, ExprKind::Upcast, up);
        }
        recv
    }

    fn tests_see(&self, adt: AdtId) -> bool {
        self.cx.test_access(self.file) && self.cx.pkgs.same_project(self.file, self.cx.adt_pkg[adt.0 as usize])
    }

    fn check_vis(&mut self, adt: AdtId, name: &str, range: TextRange) {
        // An inherited member is judged from the class that declares it.
        let owner = self.cx.member_owner[adt.0 as usize].get(name).copied().unwrap_or(adt);
        if self.self_adt == Some(owner) || self.tests_see(owner) {
            return;
        }
        let Some(v) = self.cx.member_vis[adt.0 as usize].get(name).copied() else { return };
        let adt = owner;
        if let Some(me) = self.self_adt
            && (v == Vis::Protected || v == Vis::Private && crate::tx::runs_transaction(self.cx, me, self.func))
        {
            let me = self.cx.hir.self_ty(me);
            if self.cx.hir.ancestor(me, owner).is_some() {
                return;
            }
        }
        if v == Vis::Internal && self.cx.adt_pkg[adt.0 as usize] != self.cx.pkgs.pkg_of(self.file) {
            let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
            let pkg = self.cx.pkgs.shown(self.cx.adt_pkg[adt.0 as usize]);
            self.error_help(
                range,
                format!("`{name}` of `{adt_name}` is `internal` to {pkg}"),
                "mark it `pub` to use it from another package",
            );
            return;
        }
        if matches!(v, Vis::Private | Vis::Protected) {
            // A trait's field is the trait's (5.3).
            let adt_name = match self.cx.trait_states.get(&adt) {
                Some((_, tr)) if self.cx.hir.trait_def(tr.trait_).fields.iter().any(|f| f.name == name) => {
                    self.cx.hir.trait_def(tr.trait_).name.clone()
                }
                _ => self.cx.hir.adts[adt.0 as usize].name.clone(),
            };
            let what = if v == Vis::Private { "private to" } else { "protected in" };
            self.error_help(
                range,
                format!("`{name}` is {what} `{adt_name}`"),
                format!("mark it `pub` or `internal` to use it outside `{adt_name}`"),
            );
        }
    }

    fn unknown_member(&mut self, adt: AdtId, name: &str, range: TextRange) {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let adt_name = def.name.clone();
        let help = closest(name, self.cx.members[adt.0 as usize].keys().map(String::as_str))
            .map(|s| format!("did you mean `{s}`?"));
        self.cx.error(self.file, range, format!("`{adt_name}` has no member `{name}`"), help);
    }

    /// Each type argument implements the traits its parameter requires.
    fn check_bounds(&mut self, fname: &str, generics: &[ParamId], targs: &[Ty], range: TextRange) {
        let s: Vec<(ParamId, Ty)> = generics.iter().copied().zip(targs.iter().copied()).collect();
        for (p, t) in &s {
            let param = &self.cx.hir.params[p.0 as usize];
            if param.name == "Self" {
                continue;
            }
            let pname = param.name.clone();
            for b in param.bounds.clone() {
                let args = b.args.iter().map(|a| self.cx.hir.subst(*a, &s)).collect();
                let tr = TraitRef { trait_: b.trait_, args };
                if !self.implements(*t, &tr) {
                    let (ts, trs) = (self.show(*t), self.show_trait(&tr));
                    let msg = format!("`{ts}` does not implement `{trs}`, which `{pname}` requires in `{fname}`");
                    match self.cx.hir.adt_of(*t) {
                        Some((adt, _)) => {
                            let n = self.cx.hir.adts[adt.0 as usize].name.clone();
                            self.error_help(range, msg, format!("list it after `:` where `{n}` is declared"));
                        }
                        None => self.error(range, msg),
                    }
                }
            }
        }
    }

    /// Match the arguments to the parameters and check each, finding the
    /// type arguments of a generic function.
    fn finish_call(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        self.with_copies(func, receiver, range, |ck| ck.finish_call_args(func, receiver, args, range, expect))
    }

    /// The call of `func` that `make` gives, between what copies and holds
    /// its arguments first and what stores them back.
    fn with_copies(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        range: TextRange,
        make: impl FnOnce(&mut Self) -> ExprId,
    ) -> ExprId {
        let outer = std::mem::take(&mut self.inout_copies);
        let changed = receiver.filter(|_| self.changes_receiver(func));
        let in_place = changed.and_then(|r| self.in_place(func, r));
        match (in_place, changed) {
            (Some(c), _) => self.before_in_place(c),
            (None, Some(r)) => self.copy_constrained(r),
            _ => {}
        }
        let copies = self.inout_copies.0.len();
        let call = make(self);
        if let Some(c) = in_place {
            self.after_in_place(c, call);
        } else if let Some(r) = receiver.filter(|_| copies > 0) {
            self.copy_last(r, func, call, copies);
        }
        let (mut stmts, post) = std::mem::replace(&mut self.inout_copies, outer);
        if stmts.is_empty() && post.is_empty() {
            return call;
        }
        // `f(&xs[i])`: the element is copied into a `var`, passed, and
        // stored back once the call returns (3.4).
        let ty = self.ty(call);
        if ty == Ty::Unit || ty == Ty::Never || ty == Ty::Error {
            stmts.push(Stmt::Expr(call));
            stmts.extend(post);
            return self.alloc(ExprKind::Block { stmts, tail: None }, ty, range);
        }
        let result = self.temp(ty);
        stmts.push(Stmt::Let { local: result, init: Some(call) });
        stmts.extend(post);
        let tail = self.alloc(ExprKind::Local(result), ty, range);
        self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty, range)
    }

    fn finish_call_args(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[ast::Arg],
        range: TextRange,
        expect: Expect,
    ) -> ExprId {
        let explicit = self.explicit_targs.take();
        let receiver = receiver.map(|r| self.receiver_for(func, r));
        self.check_unsafe_call(func, range);
        let def = &self.cx.hir.funcs[func.0 as usize];
        let fname = def.name.clone();
        let generics = def.generics.clone();
        let params: Vec<(String, Ty, bool)> = def
            .params
            .iter()
            .map(|p| (p.name.clone(), p.ty, p.default.is_some() || p.name == crate::wrap::SITE_PARAM))
            .collect();
        let inout: Vec<bool> = def.params.iter().map(|p| p.inout).collect();
        let kind = def.kind;
        let mut inf = Infer::new(&generics);
        if let (Some(r), FuncKind::Extension { recv, .. }) = (receiver, kind) {
            // The receiver was matched and converted by `extension_for`.
            let rt = self.ty(r);
            inf.unify(&self.cx.hir, recv, rt);
        } else if let Some(r) = receiver {
            let rt = self.ty(r);
            for (p, t) in self.cx.hir.adt_subst(rt) {
                inf.set(p, t);
            }
            if let FuncKind::Trait { trait_, .. } = kind {
                let t = self.cx.hir.trait_def(trait_);
                let (tgen, self_param) = (t.generics.clone(), t.self_param);
                inf.set(self_param, rt);
                let args = self.trait_args(rt, trait_).unwrap_or_else(|| vec![Ty::Error; tgen.len()]);
                for (p, a) in tgen.into_iter().zip(args) {
                    inf.set(p, a);
                }
            }
        }
        if let Some((targs, trange)) = explicit {
            let own: Vec<ParamId> = match kind {
                FuncKind::Method { adt, .. } | FuncKind::Static { adt } => {
                    let outer = &self.cx.hir.adts[adt.0 as usize].generics;
                    generics.iter().copied().filter(|p| !outer.contains(p)).collect()
                }
                FuncKind::Trait { trait_, .. } => generics[self.cx.hir.trait_def(trait_).generics.len() + 1..].to_vec(),
                // The receiver tells its own: `extend<T> Box<T> { fun as<U>() }`
                // is called `b.as<Int>()`.
                FuncKind::Extension { .. } if targs.len() != generics.len() => {
                    generics.iter().copied().filter(|p| inf.open(&self.cx.hir, Ty::Param(*p))).collect()
                }
                _ => generics.clone(),
            };
            if own.len() != targs.len() {
                let n = own.len();
                let s = if n == 1 { "" } else { "s" };
                let verb = if targs.len() == 1 { "is" } else { "are" };
                self.error(trange, format!("`{fname}` takes {n} type argument{s}, and {} {verb} given", targs.len()));
            }
            for (p, t) in own.into_iter().zip(targs) {
                let pdef = &self.cx.hir.params[p.0 as usize];
                if t != Ty::Error && pdef.size != self.cx.is_size(t) {
                    let (pname, shown) = (pdef.name.clone(), self.show(t));
                    let (want, got) = if pdef.size {
                        ("a compile-time integer", "a type")
                    } else {
                        ("a type", "a compile-time integer")
                    };
                    // Left to inference, so the arguments report nothing more.
                    self.error(trange, format!("`{pname}` of `{fname}` is {want}, and `{shown}` is {got}"));
                    continue;
                }
                inf.set(p, t);
            }
        }
        match (self.type_targs.take(), kind) {
            (Some(targs), FuncKind::Static { adt }) => {
                let outer = self.cx.hir.adts[adt.0 as usize].generics.clone();
                for (p, t) in outer.into_iter().zip(targs) {
                    inf.set(p, t);
                }
            }
            // A trait's static function: the trait's arguments, then `Self`.
            (Some(targs), FuncKind::Trait { trait_, .. }) => {
                let t = self.cx.hir.trait_def(trait_);
                let mut outer = t.generics.clone();
                outer.push(t.self_param);
                for (p, t) in outer.into_iter().zip(targs) {
                    inf.set(p, t);
                }
            }
            _ => {}
        }
        let ret = self.ret_of(func, range);
        if let Some(h) = expect.hint()
            && inf.open(&self.cx.hir, ret)
        {
            if h == Ty::Error {
                generics.iter().for_each(|p| inf.set(*p, Ty::Error));
            }
            inf.unify(&self.cx.hir, ret, h);
        }
        self.c_varargs = self.cx.hir.c_variadic.contains(&func);
        self.arg_modes = self.cx.hir.funcs[func.0 as usize].params.iter().map(|p| (p.lazy, p.variadic)).collect();
        self.view_tail = self.cx.hir.funcs[func.0 as usize]
            .params
            .iter()
            .rev()
            .filter(|p| p.name != crate::wrap::SITE_PARAM)
            .take_while(|p| crate::wrap::is_view_param(self.cx, p))
            .count();
        self.calling = Some((func, receiver));
        let written = self.match_args(&fname, &params, args, range, &mut inf, &inout);
        let late = std::mem::take(&mut self.late_args);
        self.calling = None;
        self.arg_modes.clear();
        self.c_varargs = false;
        let Some(mut written) = written else { return self.error_expr(range) };
        self.fill_call_sites(func, args, &mut written, range);
        if let (FuncKind::Method { mutates: true, .. }, Some(r)) = (kind, receiver)
            && let Some(root) = self.root_local(r)
            && let Some((_, e)) =
                written.iter().find(|(i, e)| inout.get(*i) == Some(&true) && self.root_local(*e) == Some(root))
        {
            let name = self.body.locals[root.0 as usize].name.clone();
            let er = self.range(*e);
            self.error_help(
                er,
                format!("`{fname}` changes `{name}` in place, so `{name}` cannot also be passed `inout` to it"),
                "copy the argument into a `var` first",
            );
        }
        // A type parameter nothing in the call tells, such as the error type
        // of `Seq.of(...)`, takes its default.
        while let Some(p) = inf.unsolved()
            && let Some(d) = self.cx.hir.params[p.0 as usize].default
            && !inf.open(&self.cx.hir, d)
        {
            inf.set(p, d);
        }
        if let Some(p) = inf.unsolved() {
            let pname = self.cx.hir.params[p.0 as usize].name.clone();
            self.error_help(
                range,
                format!("cannot tell which type `{pname}` is in this call to `{fname}`"),
                format!("give it: `{fname}<Type>(...)`, or write the type of the result"),
            );
            return self.error_expr(range);
        }
        for (e, t) in late {
            self.coerce_known(e, t, &inf);
        }
        let ty = inf.apply(&mut self.cx.hir, ret);
        let targs = inf.solution();
        self.check_bounds(&fname, &generics, &targs, range);
        self.check_ptr_elem(func, &targs, range);
        self.dependent_defaults(func, &mut written, &inf, range);
        let given = |written: &[(usize, ExprId)]| -> Vec<usize> {
            (0..params.len()).filter(|i| !written.iter().any(|(w, _)| w == i)).collect()
        };
        let defaults = given(&written);
        self.hold_object(func, receiver);
        // A reflective member found by the type of a value: the call names
        // it, and its expansion is made now when the types are known.
        if self.found_late(func) {
            self.refuse_reflective(func, &fname, range);
            if !self.expand_member(func, &targs, range) {
                return self.error_expr(range);
            }
        // A reflective function: its expansion for these types.
        } else if let Some(found) = self.expand(func, &targs, range) {
            let Some(x) = found else { return self.error_expr(range) };
            self.hold_arguments(func, receiver, &written);
            self.refuse_reflective(func, &fname, range);
            return self.alloc(
                ExprKind::Call { func: x, receiver, args: written, defaults, targs: Vec::new() },
                ty,
                range,
            );
        }
        if self.calls_by_name() {
            self.test_parts_of(func, &mut written);
        }
        self.hold_arguments(func, receiver, &written);
        let after = self.ensured_by_caller(func);
        let mut held = Vec::new();
        if after || self.has_clause(func, false) {
            held = self.pledge(func, receiver, &mut written, &inf, range);
        }
        let defaults = given(&written);
        let call = self.alloc(ExprKind::Call { func, receiver, args: written, defaults, targs }, ty, range);
        if after { self.checked_after(func, held, call) } else { call }
    }

    /// The storage an `inout` argument names: a `var` local and the value
    /// fields reached through it. Reports why anything else cannot be
    /// passed; `Ok(None)` for an expression already in error.
    fn inout_place(&mut self, e: ExprId) -> Result<Option<(LocalId, Vec<usize>)>, ()> {
        let mut path = Vec::new();
        let mut cur = e;
        loop {
            match *self.kind(cur) {
                ExprKind::Error => return Ok(None),
                ExprKind::Local(l) => {
                    if let Err((m, h)) = self.assignable(e) {
                        let range = self.range(e);
                        let m =
                            m.replace(", so it cannot be assigned", "").replace(", so its fields cannot change", "");
                        let m = m.replace(", and parameters cannot be assigned", "");
                        match h {
                            Some(h) => self.error_help(range, format!("{m}, so it cannot be passed `inout`"), h),
                            None => self.error(range, format!("{m}, so it cannot be passed `inout`")),
                        }
                        return Err(());
                    }
                    path.reverse();
                    self.inout_roots.push((l, self.range(e)));
                    return Ok(Some((l, path)));
                }
                ExprKind::Field { base, index } => {
                    let class = self
                        .cx
                        .hir
                        .adt_of(self.ty(base))
                        .is_some_and(|(a, _)| self.cx.hir.adts[a.0 as usize].kind == AdtKind::Class);
                    if class {
                        let range = self.range(e);
                        self.not_yet(range, "a field of a class passed `inout`");
                        return Err(());
                    }
                    path.push(index);
                    cur = base;
                }
                _ => {
                    let range = self.range(e);
                    self.error_help(
                        range,
                        "only a `var`, or a field reached through one, can be passed `inout`",
                        "store the value in a `var` first, then pass `&` that variable",
                    );
                    return Err(());
                }
            }
        }
    }

    /// The parameters left out whose default reads earlier ones (3.4):
    /// each written argument is computed into a temporary first, in order,
    /// then the default is called with the values, and its result passed
    /// as the argument. The statements go before the call
    /// (`inout_copies`).
    fn dependent_defaults(&mut self, func: FuncId, written: &mut Vec<(usize, ExprId)>, inf: &Infer, range: TextRange) {
        let params = self.cx.hir.funcs[func.0 as usize].params.clone();
        let dependent: Vec<usize> = (0..params.len())
            .filter(|i| !written.iter().any(|(w, _)| w == i))
            .filter(|&i| params[i].default.is_some_and(|d| !self.cx.hir.funcs[d.0 as usize].params.is_empty()))
            .collect();
        if dependent.is_empty() {
            return;
        }
        let mut pre = Vec::new();
        let mut values: Vec<Option<(LocalId, Ty)>> = vec![None; params.len()];
        for (i, e) in written.iter_mut() {
            if params[*i].inout {
                continue;
            }
            let ty = self.ty(*e);
            let local = self.temp(ty);
            pre.push(Stmt::Let { local, init: Some(*e) });
            *e = self.alloc(ExprKind::Local(local), ty, range);
            values[*i] = Some((local, ty));
        }
        for i in dependent {
            let Some(d) = params[i].default else { continue };
            let dparams = self.cx.hir.funcs[d.0 as usize].params.clone();
            let mut args = Vec::new();
            for (k, dp) in dparams.iter().enumerate() {
                let Some(j) = params.iter().position(|p| p.name == dp.name) else { continue };
                let value = match values[j] {
                    Some((l, ty)) => self.alloc(ExprKind::Local(l), ty, range),
                    // An earlier parameter left out too, whose default
                    // reads nothing.
                    None => {
                        let Some(dj) = params[j].default else { continue };
                        let targs = self.default_targs(dj, inf);
                        let ty = inf.apply(&mut self.cx.hir, params[j].ty);
                        self.alloc(
                            ExprKind::Call { func: dj, receiver: None, args: Vec::new(), defaults: Vec::new(), targs },
                            ty,
                            range,
                        )
                    }
                };
                args.push((k, value));
            }
            let targs = self.default_targs(d, inf);
            let ty = inf.apply(&mut self.cx.hir, params[i].ty);
            let call =
                self.alloc(ExprKind::Call { func: d, receiver: None, args, defaults: Vec::new(), targs }, ty, range);
            let local = self.temp(ty);
            pre.push(Stmt::Let { local, init: Some(call) });
            values[i] = Some((local, ty));
            let read = self.alloc(ExprKind::Local(local), ty, range);
            written.push((i, read));
        }
        self.inout_copies.0.extend(pre);
    }

    /// The type arguments of a call of the default function `d`: its type
    /// parameters, those of the function it belongs to, as solved.
    fn default_targs(&mut self, d: FuncId, inf: &Infer) -> Vec<Ty> {
        let generics = self.cx.hir.funcs[d.0 as usize].generics.clone();
        generics.into_iter().map(|g| inf.apply(&mut self.cx.hir, Ty::Param(g))).collect()
    }

    /// An `inout` argument that is an element of a collection, `xs[i]` or
    /// `ps[i].x` on a value element, or reaches a field of a class,
    /// `obj.n`: copied into a `var` temporary that is passed instead and
    /// stored back after the call (`inout_copies`). The index is computed
    /// once. Exclusive access holds as for a local: the elements of one
    /// collection are passed at most once (`list.swap(i, j)` exchanges
    /// two). `None` for any other argument.
    fn inout_copy(&mut self, expr: &SyntaxNode, elements: &mut Vec<String>) -> Option<ExprId> {
        let mut node = expr.clone();
        while node.kind() == PAREN_EXPR {
            node = node.children().next()?;
        }
        let element = if node.kind() == INDEX_EXPR && token(&node, QUESTION_BRACK).is_none() {
            Some(node.clone())
        } else {
            element_of(&node)
        };
        if let Some(el) = element {
            let base = el.children().next()?.text().to_string();
            if elements.contains(&base) {
                self.error_help(
                    expr.text_range(),
                    format!("an element of `{base}` is already passed `inout` to this call"),
                    "pass each storage `inout` at most once; to exchange two elements use `list.swap(i, j)`",
                );
                return Some(self.error_expr(expr.text_range()));
            }
            elements.push(base);
            let start = self.cx.diags.len();
            let mark = self.given_locals.len();
            let mut pre = self.index_temps(&el, false);
            let target = self.expr(&node, Expect::Infer);
            let (local, arg) = if node == el {
                let ty = self.ty(target);
                if ty == Ty::Error {
                    self.given_locals.truncate(mark);
                    return Some(target);
                }
                let local = self.temp(ty);
                self.body.locals[local.0 as usize].mutable = true;
                pre.push(Stmt::Let { local, init: Some(target) });
                (local, self.alloc(ExprKind::Local(local), ty, self.range(target)))
            } else {
                let Some((_, local, taking)) = self.take_element(target, &el) else {
                    self.given_locals.truncate(mark);
                    return Some(target);
                };
                pre.push(taking);
                (local, target)
            };
            let ty = self.body.locals[local.0 as usize].ty;
            let changed = self.alloc(ExprKind::Local(local), ty, el.text_range());
            let store = self.store_element(&el, changed, start);
            self.given_locals.truncate(mark);
            self.inout_copies.0.extend(pre);
            if node != el {
                self.copy_constrained(arg);
            }
            self.inout_copies.1.push(Stmt::Expr(store));
            return Some(arg);
        }
        if node.kind() != FIELD_EXPR {
            return None;
        }
        let e = self.expr(&node, Expect::Infer);
        // The outermost field read from a class, under the value fields.
        let mut at = e;
        let mut outer: Option<ExprId> = None;
        let mut found = None;
        while let ExprKind::Field { base, index } = *self.kind(at) {
            let class = self
                .cx
                .hir
                .adt_of(self.ty(base))
                .is_some_and(|(a, _)| self.cx.hir.adts[a.0 as usize].kind == AdtKind::Class);
            if class {
                found = Some((at, base, index));
                break;
            }
            outer = Some(at);
            at = base;
        }
        let Some((field, obj, index)) = found else {
            self.copy_constrained(e);
            return Some(e);
        };
        if let Err((m, h)) = self.assignable(field) {
            let range = self.range(field);
            let m = m.replace(", so it cannot be assigned", "").replace(", so its fields cannot change", "");
            match h {
                Some(h) => self.error_help(range, format!("{m}, so it cannot be passed `inout`"), h),
                None => self.error(range, format!("{m}, so it cannot be passed `inout`")),
            }
            return Some(self.error_expr(expr.text_range()));
        }
        let (oty, fty) = (self.ty(obj), self.ty(field));
        let range = self.range(field);
        let guard = self.setter_of(field);
        let held = self.temp(oty);
        let read_obj = self.alloc(ExprKind::Local(held), oty, range);
        let read = self.alloc(ExprKind::Field { base: read_obj, index }, fty, range);
        let local = self.temp(fty);
        self.body.locals[local.0 as usize].mutable = true;
        // The copy keeps the condition of the field.
        if let Some(c) = self.assigned_cond(field) {
            self.meets(local, c);
        }
        let pre = vec![Stmt::Let { local: held, init: Some(obj) }, Stmt::Let { local, init: Some(read) }];
        let write_obj = self.alloc(ExprKind::Local(held), oty, range);
        let target = self.alloc(ExprKind::Field { base: write_obj, index }, fty, range);
        let value = self.alloc(ExprKind::Local(local), fty, range);
        let store = match guard {
            Some(f) => {
                let recv = self.alloc(ExprKind::Local(held), oty, range);
                Stmt::Expr(self.setter_call(f, recv, value, range))
            }
            None => Stmt::Assign { target, value },
        };
        self.inout_copies.0.extend(pre);
        let copy = self.alloc(ExprKind::Local(local), fty, range);
        let place = match outer {
            None => copy,
            Some(o) => {
                if let ExprKind::Field { base, .. } = &mut self.body.exprs[o.0 as usize].kind {
                    *base = copy;
                }
                // A field of the value in the copy has rules of its own.
                self.copy_constrained(e);
                e
            }
        };
        self.inout_copies.1.push(store);
        Some(place)
    }

    /// The local a place expression (a local and fields) starts from.
    fn root_local(&self, mut e: ExprId) -> Option<LocalId> {
        loop {
            match *self.kind(e) {
                ExprKind::Local(l) => return Some(l),
                ExprKind::Field { base, .. } => e = base,
                _ => return None,
            }
        }
    }

    /// Exclusive access (chapter 3.4): the storage of an `inout` argument
    /// is passed to no other `inout` parameter of the call, and no
    /// argument evaluated after it reads it.
    fn check_exclusive(&mut self, places: &[ArgPlace]) {
        let overlap = |a: &[usize], b: &[usize]| a.iter().zip(b).all(|(x, y)| x == y);
        for (i, (_, _, place, _)) in places.iter().enumerate() {
            let Some((root, path)) = place else { continue };
            let name = self.body.locals[root.0 as usize].name.clone();
            for (j, (_, start, other, orange)) in places.iter().enumerate().skip(i + 1) {
                let end = places.get(j + 1).map_or(self.body.exprs.len() as u32, |p| p.1);
                let clash = match other {
                    Some((r, p)) => r == root && overlap(path, p),
                    None => (*start..end)
                        .any(|x| matches!(self.body.exprs[x as usize].kind, ExprKind::Local(l) if l == *root)),
                };
                if clash {
                    let help = if other.is_some() {
                        "pass each storage `inout` at most once; to exchange two elements use `list.swap(i, j)`"
                    } else {
                        "copy it into a `let` before the call"
                    };
                    self.error_help(
                        *orange,
                        format!("`{name}` is passed `inout` to this call, so no other argument of it can use `{name}`"),
                        help,
                    );
                    return;
                }
            }
        }
    }

    /// A `@FunctionName` parameter left out of a call gets the qualified
    /// name of the function its previous argument names (13.2), as a
    /// wrapping annotation sees it in `target.qualifiedName`; an argument
    /// that names no function is an error.
    fn fill_function_name(&mut self, func: FuncId, i: usize, written: &mut Vec<(usize, ExprId)>, range: TextRange) {
        let named = written.iter().find(|(k, _)| *k == i - 1).map(|(_, e)| *e).and_then(|e| {
            let ExprKind::Lambda { body, ref params, .. } = self.body.exprs[e.0 as usize].kind else { return None };
            let ExprKind::Call { func: f, receiver: None, ref args, .. } = self.body.exprs[body.0 as usize].kind else {
                return None;
            };
            let direct = args.len() == params.len()
                && args
                    .iter()
                    .zip(params)
                    .all(|((_, a), p)| matches!(self.body.exprs[a.0 as usize].kind, ExprKind::Local(l) if l == *p));
            direct.then_some(f)
        });
        let text = match named {
            Some(f) => {
                let def = &self.cx.hir.funcs[f.0 as usize];
                let name = def.name.strip_suffix("$body").unwrap_or(&def.name).to_string();
                let pkg = self.cx.pkgs.pkg_of(def.span.file);
                let pkg = &self.cx.pkgs.names[pkg];
                if pkg.is_empty() { name } else { format!("{pkg}.{name}") }
            }
            None => {
                let callee = self.cx.hir.funcs[func.0 as usize].name.clone();
                let prev = self.cx.hir.funcs[func.0 as usize].params[i - 1].name.clone();
                self.error_help(
                    range,
                    format!("`{callee}` takes a function by its name as `{prev}`"),
                    "name a top-level function there, such as `exchangeRate`, not a lambda or a variable".to_string(),
                );
                String::new()
            }
        };
        let e = self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
        written.push((i, e));
    }

    /// A `@CallSite` parameter left out of a call gets the call's site
    /// (13.2): a number that tells this call apart from every other call
    /// in the same function, the same each time the program is built.
    /// It hashes the calling function's name and the called one's with the
    /// count of such calls before it in the body, so a call of another
    /// function added before it does not move it (30.8).
    fn fill_call_sites(
        &mut self,
        func: FuncId,
        args: &[ast::Arg],
        written: &mut Vec<(usize, ExprId)>,
        range: TextRange,
    ) {
        let n = self.cx.hir.funcs[func.0 as usize].params.len();
        for i in 0..n {
            if i > 0
                && !written.iter().any(|(k, _)| *k == i)
                && self.cx.hir.has_builtin(crate::Annotated::Param(func, i), "FunctionName")
            {
                self.fill_function_name(func, i, written, range);
                continue;
            }
            if i > 0
                && !written.iter().any(|(k, _)| *k == i)
                && self.cx.hir.has_builtin(crate::Annotated::Param(func, i), "ArgumentText")
            {
                let before = written.iter().find(|(k, _)| *k == i - 1).map(|(_, e)| self.range(*e));
                let root = args.first().and_then(|a| a.syntax().ancestors().last());
                let text = match (before, root) {
                    (Some(at), Some(root)) if root.text_range().contains_range(at) => {
                        argument_text(&root.text().slice(at).to_string())
                    }
                    _ => String::new(),
                };
                let e = self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
                written.push((i, e));
                continue;
            }
            if !written.iter().any(|(k, _)| *k == i)
                && self.cx.hir.has_builtin(crate::Annotated::Param(func, i), "BindingName")
            {
                if self.binding_names.is_none() {
                    let mut out = std::collections::HashMap::new();
                    for d in self.decl.iter().flat_map(|d| d.descendants()).filter(|d| d.kind() == LOCAL_DECL) {
                        if let (Some(pat), Some(init)) = (d.first_child(), d.last_child())
                            && pat.kind() == BIND_PAT
                            && init.kind() == CALL_EXPR
                            && let Some(name) =
                                pat.descendants_with_tokens().filter_map(|t| t.into_token()).find(|t| t.kind() == IDENT)
                        {
                            out.insert(u32::from(init.text_range().start()), name.text().to_string());
                        }
                    }
                    self.binding_names = Some(out);
                }
                let at = u32::from(range.start());
                let name = self.binding_names.as_ref().and_then(|m| m.get(&at).cloned()).unwrap_or_default();
                let e = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
                written.push((i, e));
                continue;
            }
            let hidden = self.cx.hir.funcs[func.0 as usize].params[i].name == crate::wrap::SITE_PARAM;
            if written.iter().any(|(k, _)| *k == i)
                || !(hidden || self.cx.hir.has_builtin(crate::Annotated::Param(func, i), "CallSite"))
            {
                continue;
            }
            // A wrapped component's site: the calling function, the
            // function called, and its count among such calls, so the only
            // call in each arm of an `if` or `match` is one place (30.2).
            if hidden {
                if self.site_counts.is_none() {
                    let mut out = std::collections::HashMap::new();
                    if let Some(d) = self.decl.clone() {
                        site_walk(&d, &mut std::collections::HashMap::new(), &mut out);
                    }
                    self.site_counts = Some(out);
                }
                self.check_keyed(func, written, range);
                let k = self.site_counts.as_ref().and_then(|m| m.get(&u32::from(range.start())).copied()).unwrap_or(0);
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in self.cx.hir.funcs[self.func.0 as usize].name.bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                }
                for b in self.cx.hir.funcs[func.0 as usize].name.bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                }
                h = (h ^ k).wrapping_mul(0x100_0000_01b3);
                let e = self.alloc(ExprKind::Lit(Lit::Int(i128::from(h as i64))), Ty::INT, range);
                written.push((i, e));
                continue;
            }
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for b in self.cx.hir.funcs[self.func.0 as usize].name.bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            }
            for b in self.cx.hir.funcs[func.0 as usize].name.bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            }
            let k = self.call_sites.entry(func).or_default();
            h = (h ^ *k).wrapping_mul(0x100_0000_01b3);
            *k += 1;
            let e = self.alloc(ExprKind::Lit(Lit::Int(i128::from(h as i64))), Ty::INT, range);
            written.push((i, e));
        }
    }

    /// A component called again by each turn of a loop needs a key, or
    /// its state jumps between turns when the items change (30.11).
    fn check_keyed(&mut self, func: FuncId, written: &[(usize, ExprId)], range: TextRange) {
        let params = &self.cx.hir.funcs[func.0 as usize].params;
        if !params.iter().any(|p| crate::wrap::is_view_param(self.cx, p)) {
            return;
        }
        let Some(key) = params.iter().position(|p| p.name == "key") else { return };
        if written.iter().any(|(k, _)| *k == key) {
            return;
        }
        if self.loop_calls.is_none() {
            let mut out = std::collections::HashSet::new();
            if let Some(d) = self.decl.clone() {
                loop_walk(&d, false, &mut out);
            }
            self.loop_calls = Some(out);
        }
        if self.loop_calls.as_ref().is_some_and(|m| m.contains(&u32::from(range.start()))) {
            let name = self.cx.hir.funcs[func.0 as usize].name.clone();
            self.error_help(
                range,
                format!("`{name}` is called by each turn of a loop without a key (30.11)"),
                "give it one that tells the items apart, `key = item.id`, or put it in `key(item.id) { }`".to_string(),
            );
        }
    }

    /// The arguments matched to `params` (name, type, has a default), in
    /// the order written; `None` after reporting a mismatch.
    fn match_args(
        &mut self,
        fname: &str,
        params: &[(String, Ty, bool)],
        args: &[ast::Arg],
        range: TextRange,
        inf: &mut Infer,
        inout: &[bool],
    ) -> Option<Vec<(usize, ExprId)>> {
        let mut given: Vec<Option<ExprId>> = vec![None; params.len()];
        let mut written = Vec::new();
        let mut seen_named = false;
        let mut positional = 0;
        let mut ok = true;
        let extra = self.extra_arg.take();
        let modes = std::mem::take(&mut self.arg_modes);
        let calling = self.calling.take();
        // Taken now: checking an argument that is itself a call resets it.
        let c_varargs = std::mem::take(&mut self.c_varargs);
        let variadic = modes.iter().position(|m| m.1);
        // The variadic parameter's arguments: single values and spread
        // lists, and where in `written` the list goes.
        let mut spread: Vec<(ExprId, bool)> = Vec::new();
        let mut spread_at = None;
        // The arguments given before the type they are for was known.
        let mut late: Vec<(ExprId, Ty)> = Vec::new();
        let mut list: Vec<(Option<ast::Name>, SyntaxNode, SyntaxNode, bool)> = Vec::new();
        // The collections whose elements are passed `inout`, by text.
        let mut elements: Vec<String> = Vec::new();
        for arg in args {
            let a = arg.syntax();
            let Some(expr) = arg.expr() else { continue };
            if arg.is_spread() && (variadic.is_none() || arg.name().is_some()) {
                let help = match variadic {
                    Some(_) => "pass the list itself to the named parameter: `name = list`",
                    None => "only a variadic parameter, `p: T...`, takes `...list`",
                };
                self.error_help(a.text_range(), "a list can be spread only into a variadic parameter", help);
                self.expr(&expr, Expect::Infer);
                ok = false;
                continue;
            }
            list.push((arg.name(), expr, a.clone(), token(a, AMP).is_some()));
        }
        // A trailing lambda is the last parameter's argument when that
        // parameter is a function and the lambda would otherwise land on
        // a parameter left to its default, or follow named arguments:
        // `retry(3) { ... }`, `retry(times = 3) { ... }` (chapter 3).
        // A wrapped function's hidden call site is never written, so the
        // last parameter is the one before it.
        let sited = params.last().is_some_and(|p| p.0 == crate::wrap::SITE_PARAM);
        let view_tail = std::mem::take(&mut self.view_tail);
        let shown_len = if sited { params.len() - 1 } else { params.len() } - view_tail;
        let to_last = extra.is_some() && variadic.is_none() && !c_varargs && shown_len > 1 && {
            let last = shown_len - 1;
            let written_positional = list.iter().filter(|x| x.0.is_none()).count();
            let named_seen = list.iter().any(|x| x.0.is_some());
            let last_is_fn = self.cx.hir.fn_of(params[last].1).is_some();
            let named_last = list.iter().any(|x| x.0.as_ref().is_some_and(|n| n.text() == params[last].0));
            last_is_fn
                && !named_last
                && written_positional < last
                && (named_seen
                    || (params[written_positional].2 && self.cx.hir.fn_of(params[written_positional].1).is_none()))
        };
        let trailing_at = if to_last { Some(list.len()) } else { None };
        list.extend(extra.map(|e| (None, e.clone(), e, false)));
        let mut deferred = Vec::new();
        // For each written argument: its parameter, the first expression
        // it allocated, and its place when it is passed `inout`.
        let mut places: Vec<ArgPlace> = Vec::new();
        for (at, (name, expr, a, amp)) in list.into_iter().enumerate() {
            let a = &a;
            let start = self.body.exprs.len() as u32;
            let index = match name {
                None if trailing_at == Some(at) => shown_len - 1,
                Some(n) => {
                    seen_named = true;
                    let n_text = n.text();
                    match params.iter().position(|p| p.0 == n_text) {
                        Some(i) => i,
                        None => {
                            let help = closest(&n_text, params.iter().map(|p| p.0.as_str()))
                                .map(|s| format!("did you mean `{s}`?"));
                            self.cx.error(
                                self.file,
                                n.syntax().text_range(),
                                format!("`{fname}` has no parameter named `{n_text}`"),
                                help,
                            );
                            self.expr(&expr, Expect::Infer);
                            ok = false;
                            continue;
                        }
                    }
                }
                None => {
                    if seen_named {
                        self.error(a.text_range(), "positional arguments come before named ones");
                        self.expr(&expr, Expect::Infer);
                        ok = false;
                        continue;
                    }
                    positional += 1;
                    if let Some(v) = variadic
                        && positional > v
                        && !amp
                    {
                        let is_spread = token(a, DOT3).is_some();
                        let pt = inf.apply(&mut self.cx.hir, params[v].1);
                        let want = if is_spread {
                            pt
                        } else {
                            self.cx.hir.adt_of(pt).and_then(|(_, x)| x.first().copied()).unwrap_or(Ty::Error)
                        };
                        let e = if inf.open(&self.cx.hir, want) {
                            let e = self.expr(&expr, Expect::Infer);
                            inf.unify(&self.cx.hir, want, self.ty(e));
                            late.extend(self.coerce_known(e, want, inf));
                            e
                        } else {
                            self.expr(&expr, Expect::Ty(want))
                        };
                        spread_at.get_or_insert(written.len());
                        spread.push((e, is_spread));
                        continue;
                    }
                    if positional > params.len() && c_varargs && !amp {
                        let e = self.expr(&expr, Expect::Infer);
                        ok &= self.c_vararg(e, a.text_range());
                        written.push((positional - 1, e));
                        continue;
                    }
                    if positional > params.len() {
                        let n = params.len();
                        let s = if n == 1 { "" } else { "s" };
                        self.error(a.text_range(), format!("too many arguments: `{fname}` takes {n} argument{s}"));
                        self.expr(&expr, Expect::Infer);
                        ok = false;
                        continue;
                    }
                    positional - 1
                }
            };
            let pt = inf.apply(&mut self.cx.hir, params[index].1);
            let want_ref = inout.get(index).copied().unwrap_or(false);
            if want_ref || amp {
                let pname = params[index].0.clone();
                if !want_ref {
                    let text = expr.text().to_string();
                    self.error_help(
                        a.text_range(),
                        format!("`{pname}` is not an `inout` parameter, so its argument takes no `&`"),
                        format!("pass it as it is: `{text}`"),
                    );
                    self.expr(&expr, Expect::Infer);
                    ok = false;
                    continue;
                }
                let e = match self.inout_copy(&expr, &mut elements) {
                    Some(e) => e,
                    None => {
                        let e = self.expr(&expr, Expect::Infer);
                        self.copy_constrained(e);
                        e
                    }
                };
                if !amp {
                    let text = expr.text().to_string();
                    self.error_help(
                        a.text_range(),
                        format!("`{pname}` is `inout`: the call shows that it changes the variable"),
                        format!("write `&{text}`"),
                    );
                    ok = false;
                    continue;
                }
                let got = self.ty(e);
                inf.unify(&self.cx.hir, pt, got);
                let pt = inf.apply(&mut self.cx.hir, pt);
                if pt != got && pt != Ty::Error && got != Ty::Error {
                    let (w, g) = (self.show(pt), self.show(got));
                    self.error(
                        a.text_range(),
                        format!("the `inout` parameter `{pname}` has the type `{w}`, and this has the type `{g}`: they must be the same"),
                    );
                    ok = false;
                    continue;
                }
                match self.inout_place(e) {
                    Ok(place) => places.push((index, start, place, a.text_range())),
                    Err(()) => {
                        ok = false;
                        continue;
                    }
                }
                if given[index].is_some() {
                    self.error(a.text_range(), format!("`{pname}` is given twice"));
                    ok = false;
                    continue;
                }
                given[index] = Some(e);
                written.push((index, e));
                continue;
            }
            if modes.get(index).is_some_and(|m| m.0) {
                let e = self.lazy_arg(&expr, pt, inf);
                if given[index].is_some() {
                    self.error(a.text_range(), format!("`{}` is given twice", params[index].0));
                    ok = false;
                    continue;
                }
                places.push((index, start, None, a.text_range()));
                given[index] = Some(e);
                written.push((index, e));
                continue;
            }
            if (matches!(expr.kind(), LAMBDA | BLOCK) || self.is_builtin_value(&expr))
                && inf.open(&self.cx.hir, pt)
                && self.cx.hir.fn_of(pt).is_some()
            {
                // Checked after the other arguments, which may fix its types.
                deferred.push((index, expr, a.clone()));
                continue;
            }
            let e = if inf.open(&self.cx.hir, pt) {
                let e = self.expr(&expr, Expect::Infer);
                inf.unify(&self.cx.hir, pt, self.ty(e));
                late.extend(self.coerce_known(e, pt, inf));
                e
            } else {
                if expr.kind() == LAMBDA
                    && let Some((func, receiver)) = calling
                {
                    self.lambda_facts = self.facts_for_lambda(func, receiver, index, &given);
                }
                self.expr(&expr, Expect::Ty(pt))
            };
            if given[index].is_some() {
                self.error(a.text_range(), format!("`{}` is given twice", params[index].0));
                ok = false;
                continue;
            }
            places.push((index, start, None, a.text_range()));
            given[index] = Some(e);
            written.push((index, e));
        }
        if ok {
            self.check_exclusive(&places);
        }
        for (index, expr, a) in deferred {
            let pt = inf.apply(&mut self.cx.hir, params[index].1);
            self.open_inf = Some(inf.clone());
            let e = if matches!(expr.kind(), LAMBDA | BLOCK) {
                if let Some((func, receiver)) = calling {
                    self.lambda_facts = self.facts_for_lambda(func, receiver, index, &given);
                }
                self.lambda(&expr, Expect::Ty(pt))
            } else {
                self.expr(&expr, Expect::Hint(pt))
            };
            self.open_inf = None;
            inf.unify(&self.cx.hir, pt, self.ty(e));
            late.extend(self.coerce_known(e, pt, inf));
            if given[index].is_some() {
                self.error(a.text_range(), format!("`{}` is given twice", params[index].0));
                ok = false;
                continue;
            }
            given[index] = Some(e);
            written.push((index, e));
        }
        // What came after them may have told their types.
        let left = late.into_iter().filter_map(|(e, t)| self.coerce_known(e, t, inf)).collect();
        if let Some(v) = variadic {
            if given[v].is_some() && !spread.is_empty() {
                self.error(range, format!("`{}` is given both by name and by position", params[v].0));
                ok = false;
            } else if given[v].is_none() {
                let e = self.variadic_list(params[v].1, spread, inf, range);
                given[v] = Some(e);
                written.insert(spread_at.unwrap_or(written.len()), (v, e));
            }
        }
        let missing: Vec<&str> =
            params.iter().zip(&given).filter(|(p, g)| g.is_none() && !p.2).map(|(p, _)| p.0.as_str()).collect();
        if !missing.is_empty() && ok {
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let s = if missing.len() == 1 { "" } else { "s" };
            self.error(range, format!("missing argument{s} {list} for `{fname}`"));
            ok = false;
        }
        self.late_args = left;
        ok.then_some(written)
    }

    /// Makes the argument `e` a `want`, unless nothing in the call tells yet
    /// which type that is: gives both back then, for later.
    fn coerce_known(&mut self, e: ExprId, want: Ty, inf: &Infer) -> Option<(ExprId, Ty)> {
        let ty = inf.apply(&mut self.cx.hir, want);
        if inf.open(&self.cx.hir, ty) {
            return Some((e, want));
        }
        self.give_type(e, ty);
        None
    }

    /// The argument of a `lazy` parameter of type `pt`, `Lazy<T>`: the
    /// argument's code as a lambda, given to `Lazy`'s constructor.
    fn lazy_arg(&mut self, node: &SyntaxNode, pt: Ty, inf: &mut Infer) -> ExprId {
        let range = node.text_range();
        let Some((lazy, inner)) = self.cx.hir.adt_of(pt).and_then(|(a, x)| Some((a, *x.first()?))) else {
            self.expr(node, Expect::Infer);
            return self.error_expr(range);
        };
        let open = inf.open(&self.cx.hir, inner);
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let outer_ret = self.ret.replace(Ty::Error);
        let outer_exits = self.exits.replace(Vec::new());
        let outer_loops = std::mem::take(&mut self.loops);
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let body = if open {
            let e = self.expr(node, Expect::Infer);
            inf.unify(&self.cx.hir, inner, self.ty(e));
            e
        } else {
            self.expr(node, Expect::Ty(inner))
        };
        let frame = self.lambdas.pop().unwrap();
        self.loops = outer_loops;
        self.ret = outer_ret;
        let exits = std::mem::replace(&mut self.exits, outer_exits).unwrap_or_default();
        self.scopes.pop();
        let inner = inf.apply(&mut self.cx.hir, inner);
        let inner = if inf.open(&self.cx.hir, inner) { self.ty(body) } else { inner };
        if open && !inf.open(&self.cx.hir, inner) {
            self.coerce(body, inner);
        }
        self.check_exits(inner, exits, "argument");
        let fty = self.cx.hir.fn_(Vec::new(), inner);
        let end = self.body.locals.len() as u32;
        let thunk = self.alloc(
            ExprKind::Lambda { params: Vec::new(), body, captures: frame.captures, locals: (start, end) },
            fty,
            range,
        );
        let ctor = self.cx.hir.adts[lazy.0 as usize].ctor;
        let ty = self.cx.hir.app(lazy, vec![inner]);
        self.alloc(
            ExprKind::Call {
                func: ctor,
                receiver: None,
                args: vec![(0, thunk)],
                defaults: Vec::new(),
                targs: vec![inner],
            },
            ty,
            range,
        )
    }

    /// `a..b`, `a..<b`, `a..`, `..<b`, `..b` and `..` as a value (7.8): the
    /// prelude's `Range<T>`, a bound left out being null.
    fn range_value(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(Item::Adt(adt)) = self.cx.prelude_item("Range") else { return self.error_expr(range) };
        let ends: Vec<SyntaxNode> = node.children().collect();
        let lower = ends.first().filter(|e| e.text_range().start() == range.start()).cloned();
        let upper = ends.iter().find(|e| lower.as_ref() != Some(*e)).cloned();
        let hint = expect.hint().and_then(|t| match self.cx.hir.adt_of(t) {
            Some((a, args)) if a == adt && args.len() == 1 => Some(args[0]),
            _ => None,
        });
        let as_hint = |t: Option<Ty>| t.map_or(Expect::Infer, Expect::Hint);
        let lo = lower.map(|n| self.expr(&n, as_hint(hint)));
        let next = hint.or(lo.map(|e| self.ty(e)));
        let hi = upper.map(|n| self.expr(&n, as_hint(next)));
        let ty = match (lo, hi) {
            (Some(a), Some(b)) => self.same_type(a, b, "..", range),
            (Some(a), None) => self.ty(a),
            (None, Some(b)) => self.ty(b),
            (None, None) => match hint {
                Some(t) => t,
                None => {
                    self.error_help(
                        range,
                        "the type of the values of `..` is not known here",
                        "write the type: `let all: Range<Int> = ..`, or use `..` as an index",
                    );
                    return self.error_expr(range);
                }
            },
        };
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        let bound = self.cx.hir.nullable(ty);
        let mut bounds = Vec::new();
        for e in [lo, hi] {
            bounds.push(match e {
                Some(e) => {
                    self.coerce(e, bound);
                    e
                }
                None => self.alloc(ExprKind::Lit(Lit::Null), bound, range),
            });
        }
        let inclusive = token(node, DOT2).is_some() || hi.is_none();
        let flag = self.alloc(ExprKind::Lit(Lit::Bool(inclusive)), Ty::Bool, range);
        let ctor = self.cx.hir.adts[adt.0 as usize].ctor;
        let t = self.cx.hir.app(adt, vec![ty]);
        let args = vec![(0, bounds[0]), (1, bounds[1]), (2, flag)];
        self.alloc(ExprKind::Call { func: ctor, receiver: None, args, defaults: Vec::new(), targs: vec![ty] }, t, range)
    }

    /// A read of a `lazy` parameter: `Lazy.get`, which computes the
    /// argument the first time.
    fn lazy_read(&mut self, e: ExprId, range: TextRange) -> ExprId {
        let ty = self.ty(e);
        let Some((lazy, inner)) = self.cx.hir.adt_of(ty).and_then(|(a, x)| Some((a, *x.first()?))) else { return e };
        let Some(&crate::collect::Member::Method(get)) = self.cx.members[lazy.0 as usize].get("get") else { return e };
        self.alloc(
            ExprKind::Call { func: get, receiver: Some(e), args: Vec::new(), defaults: Vec::new(), targs: vec![inner] },
            inner,
            range,
        )
    }

    /// The list a variadic parameter of type `pt`, `List<T>`, receives:
    /// the single values written in a list literal, a spread list as it
    /// is, and a mix of the two joined by `concatLists`.
    fn variadic_list(&mut self, pt: Ty, parts: Vec<(ExprId, bool)>, inf: &mut Infer, range: TextRange) -> ExprId {
        let pt = inf.apply(&mut self.cx.hir, pt);
        if let [(e, true)] = parts.as_slice() {
            return *e;
        }
        let elem = self.cx.hir.adt_of(pt).and_then(|(_, x)| x.first().copied()).unwrap_or(Ty::Error);
        if !parts.iter().any(|p| p.1) {
            let ids = parts.into_iter().map(|p| p.0).collect();
            return self.alloc(ExprKind::ListLit(ids), pt, range);
        }
        let mut lists = Vec::new();
        let mut run = Vec::new();
        for (e, is_spread) in parts {
            if is_spread {
                if !run.is_empty() {
                    let r = std::mem::take(&mut run);
                    lists.push(self.alloc(ExprKind::ListLit(r), pt, range));
                }
                lists.push(e);
            } else {
                run.push(e);
            }
        }
        if !run.is_empty() {
            lists.push(self.alloc(ExprKind::ListLit(run), pt, range));
        }
        let (Some(concat), Some(list)) = (self.cx.hir.concat_lists, self.cx.hir.list) else {
            return self.error_expr(range);
        };
        let outer = self.cx.hir.app(list, vec![pt]);
        let all = self.alloc(ExprKind::ListLit(lists), outer, range);
        self.alloc(
            ExprKind::Call {
                func: concat,
                receiver: None,
                args: vec![(0, all)],
                defaults: Vec::new(),
                targs: vec![elem],
            },
            pt,
            range,
        )
    }

    /// Whether `e` can be one of C's variable arguments: a number, `Bool`,
    /// a pointer or `c.Str`, or a `@Layout(C)` enum. C's promotions apply
    /// when it is passed (chapter 15.2).
    fn c_vararg(&mut self, e: ExprId, range: TextRange) -> bool {
        let ty = self.ty(e);
        if ty == Ty::Error {
            return false;
        }
        let ok = match ty {
            Ty::Bool | Ty::Int(_) | Ty::Float(_) => true,
            Ty::Nullable(_) => self.cx.hir.inner(ty).is_some_and(|t| crate::foreign::is_pointer(self.cx, t)),
            _ => {
                crate::foreign::is_pointer(self.cx, ty)
                    || self.cx.hir.adt_of(ty).is_some_and(|(a, _)| self.cx.hir.c_enum(a).is_some())
            }
        };
        if ok {
            return true;
        }
        let shown = self.show(ty);
        let help = if ty == Ty::Str {
            "pass `text.toC()`, a `c.Str`, for a `%s`"
        } else if self.cx.hir.c_struct(ty).is_some() {
            "pass its address, `Ptr<T>`, or its fields one by one"
        } else {
            "C's variable arguments are numbers, `Bool`, pointers, `c.Str` and `@Layout(C)` enums"
        };
        self.error_help(range, format!("a value of the type `{shown}` cannot be one of C's variable arguments"), help);
        false
    }

    /// Whether the body being checked is in a package of the standard
    /// library, which may use a few operations no program can.
    fn in_std(&self) -> bool {
        self.cx.pkgs.file_pkg.get(self.file).is_some_and(|p| self.cx.pkgs.names[*p].starts_with("std."))
    }

    /// `embed("path")`: the file's text; `embedBytes("path")`: its bytes
    /// (chapter 13.4). The `dovy` command read the file before the check.
    fn embed_call(&mut self, name: &str, exprs: &[SyntaxNode], range: TextRange) -> ExprId {
        if exprs.len() != 1 {
            self.error(range, format!("`{name}` takes the path of a file"));
            return self.error_expr(range);
        }
        let arg = self.expr(&exprs[0], Expect::Ty(Ty::Str));
        let arange = self.range(arg);
        let ExprKind::Lit(Lit::Str(path)) = self.kind(arg).clone() else {
            self.error_help(
                arange,
                format!("`{name}` needs the path written as a string literal"),
                "the file is read when the program is built, so its path cannot be computed".to_string(),
            );
            return self.error_expr(range);
        };
        let bytes = match crate::embed::embedded(self.file, &path) {
            Some(Ok(b)) => b,
            Some(Err(why)) => {
                self.error(arange, format!("cannot embed `{path}`: {why}"));
                return self.error_expr(range);
            }
            None => {
                self.error_help(
                    arange,
                    format!("the file `{path}` was not read"),
                    "`embed` is compiled by the `dovy` command, which reads the file".to_string(),
                );
                return self.error_expr(range);
            }
        };
        if name == "embed" {
            let Ok(text) = String::from_utf8(bytes) else {
                self.error_help(
                    arange,
                    format!("`{path}` is not UTF-8 text"),
                    format!("embed its bytes: `embedBytes(\"{path}\")`"),
                );
                return self.error_expr(range);
            };
            return self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
        }
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let Some(Item::Func(make)) = self.cx.prelude_item("__embeddedBytes") else { return self.error_expr(range) };
        let ret = self.cx.hir.funcs[make.0 as usize].ret;
        let lit = self.alloc(ExprKind::Lit(Lit::Str(hex)), Ty::Str, range);
        let call = ExprKind::Call {
            func: make,
            receiver: None,
            args: vec![(0, lit)],
            defaults: Vec::new(),
            targs: Vec::new(),
        };
        self.alloc(call, ret, range)
    }

    /// The `init` block `b` of a class that a test mocks (19.7), run only
    /// when the object is not made for `mock<C>()`: the same block inside
    /// `if not __makingBlank() { }`, at the place it has in its file.
    fn unless_blank(&mut self, adt: AdtId, b: &SyntaxNode) -> Option<SyntaxNode> {
        self.cx.tests.as_ref()?;
        let name = self.cx.hir.adts[adt.0 as usize].name.clone();
        let name = name.rsplit('.').next().unwrap_or(&name).to_string();
        self.cx.lookup(self.file, &format!("__doubles_{name}"))?;
        let prefix = "fun __init() { if not __makingBlank() ";
        let start = usize::from(b.text_range().start());
        let pad = start.checked_sub(prefix.len())?;
        let text = format!("{}{prefix}{} }}\n", " ".repeat(pad), b.text());
        let parse = dovy_syntax::parse(&text);
        if !parse.errors().is_empty() {
            return None;
        }
        let decl = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
        child(&child(&decl, FUN_BODY)?, BLOCK)
    }

    /// `spy(x)`: `x` recorded, by the function generated for its type.
    fn spy_call(&mut self, args: &[ast::Arg], exprs: &[SyntaxNode], range: TextRange) -> ExprId {
        if args.len() != 1 || exprs.len() != 1 || args[0].name().is_some() {
            self.error_help(range, "`spy` takes the object to record", "write `spy(x)`".to_string());
            for e in exprs {
                self.expr(e, Expect::Infer);
            }
            return self.error_expr(range);
        }
        let e = self.expr(&exprs[0], Expect::Infer);
        let ty = self.ty(e);
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        let of = match self.cx.hir.adt_of(ty) {
            Some((a, _)) if self.cx.hir.adts[a.0 as usize].kind == AdtKind::Class => {
                Some(self.cx.hir.adts[a.0 as usize].name.clone())
            }
            Some(_) => None,
            None => self.cx.hir.tys.dyn_of(ty).map(|t| self.cx.hir.traits[t.trait_.0 as usize].name.clone()),
        };
        let shown = self.show(ty);
        let Some(of) = of else {
            self.error_help(
                range,
                format!("`spy` wraps an object of a class or behind a trait, and this is a `{shown}`"),
                "values and enums are data: check them directly".to_string(),
            );
            return self.error_expr(range);
        };
        let of = of.rsplit('.').next().unwrap_or(&of).to_string();
        let found = match self.cx.lookup(self.file, &format!("__spy_{of}")) {
            Some(Item::Func(f)) if self.cx.hir.funcs[f.0 as usize].generics.is_empty() => Some(f),
            _ => None,
        };
        let Some(f) = found else {
            self.error_help(
                range,
                format!("no spy is generated for `{shown}`"),
                format!(
                    "name one of its methods in the test, as in `s.calls({of}.method)`; a generic type has no spy yet"
                ),
            );
            return self.error_expr(range);
        };
        let def = self.cx.hir.funcs[f.0 as usize].clone();
        self.coerce(e, def.params[0].ty);
        self.alloc(
            ExprKind::Call { func: f, receiver: None, args: vec![(0, e)], defaults: vec![], targs: vec![] },
            def.ret,
            range,
        )
    }

    fn builtin_call(&mut self, name: &str, name_range: TextRange, args: &[ast::Arg], range: TextRange) -> ExprId {
        let exprs: Vec<SyntaxNode> = args.iter().filter_map(|a| a.expr()).collect();
        // `spy(x)` (chapter 19.7), in test builds: the function generated
        // beside the class or the trait of `x`.
        if name == "spy" && self.cx.tests.is_some() {
            return self.spy_call(args, &exprs, range);
        }
        // `wire<T>(with = [...])` (chapter 24.4): replacements for bindings.
        if (name == "wire" || name == "wireClosing")
            && args.len() == 1
            && args[0].name().is_some_and(|n| n.syntax().text() == "with")
            && let Some(list) = args[0].expr().filter(|e| e.kind() == LIST_EXPR)
        {
            let targs = self.explicit_targs.take();
            let Some((tys, _)) = targs.filter(|(t, _)| t.len() == 1) else {
                self.error_help(range, "`wire` needs the type to build", "write it: `wire<Service>()`".to_string());
                return self.error_expr(range);
            };
            let found = self
                .cx
                .wires
                .iter()
                .find(|w| {
                    w.file == self.file
                        && w.ty == tys[0]
                        && w.call == Some(range)
                        && w.closing == (name == "wireClosing")
                })
                .map(|w| w.func);
            let Some(Some(f)) = found else {
                for e in list.children() {
                    self.expr(&e, Expect::Infer);
                }
                return self.error_expr(range);
            };
            let def = self.cx.hir.funcs[f.0 as usize].clone();
            let mut call_args = Vec::new();
            for (i, (e, p)) in list.children().zip(def.params.iter()).enumerate() {
                let v = self.expr(&e, Expect::Ty(p.ty));
                call_args.push((i, v));
            }
            return self.alloc(
                ExprKind::Call { func: f, receiver: None, args: call_args, defaults: vec![], targs: vec![] },
                def.ret,
                range,
            );
        }
        if matches!(name, "assertCompiles" | "assertCompileError" | "assertCompileWarning" | "assertExpands") {
            return self.compile_assertion(name, args, range);
        }
        if args.iter().any(|a| a.name().is_some() || a.is_spread()) {
            if !BUILTIN_CALLS.contains(&name) && !CONVERSIONS.contains(&name) {
                self.unknown(name, name_range);
                for e in &exprs {
                    self.expr(e, Expect::Infer);
                }
                return self.error_expr(range);
            }
            self.not_yet(range, &format!("named or spread arguments to `{name}`"));
            return self.error_expr(range);
        }
        let arity = |ck: &mut Self, lo: usize, hi: usize| {
            if exprs.len() < lo || exprs.len() > hi {
                let want = if lo == hi { format!("{lo}") } else { format!("{lo} or {hi}") };
                let s = if hi == 1 { "" } else { "s" };
                ck.error(range, format!("`{name}` takes {want} argument{s}"));
                for e in &exprs {
                    ck.expr(e, Expect::Infer);
                }
                false
            } else {
                true
            }
        };
        match name {
            // `compileError("...")` in a branch that `comptime if` takes
            // (chapter 13.4): an error where the code is checked, which an
            // expansion reports at its call.
            // `wire<T>()` (chapter 24.4): the function generated for it.
            "wire" | "wireClosing" => {
                let targs = self.explicit_targs.take();
                let Some((tys, _)) = targs.filter(|(t, _)| t.len() == 1) else {
                    self.error_help(range, "`wire` needs the type to build", "write it: `wire<Service>()`".to_string());
                    return self.error_expr(range);
                };
                if !exprs.is_empty() {
                    self.not_yet(range, "arguments to `wire` (`with = [...]`)");
                    return self.error_expr(range);
                }
                let found = self
                    .cx
                    .wires
                    .iter()
                    .find(|w| {
                        w.file == self.file
                            && w.ty == tys[0]
                            && w.call.is_none()
                            && w.closing == (name == "wireClosing")
                    })
                    .map(|w| w.func);
                match found {
                    Some(Some(f)) => {
                        let ret = self.cx.hir.funcs[f.0 as usize].ret;
                        self.alloc(
                            ExprKind::Call { func: f, receiver: None, args: vec![], defaults: vec![], targs: vec![] },
                            ret,
                            range,
                        )
                    }
                    _ => self.error_expr(range),
                }
            }
            "compileError" => {
                if !arity(self, 1, 1) {
                    return self.error_expr(range);
                }
                let e = self.expr(&exprs[0], Expect::Ty(Ty::Str));
                match self.known_text(e) {
                    Some(t) => self.error(range, t),
                    None => self.error_help(
                        range,
                        "`compileError` takes text the compiler knows",
                        "write a string, with reflection such as `${T.name}` inside",
                    ),
                }
                self.error_expr(range)
            }
            "print" => {
                if !arity(self, 1, 1) {
                    return self.error_expr(range);
                }
                let e = self.expr(&exprs[0], Expect::Infer);
                self.check_showable(e);
                self.alloc(ExprKind::Builtin(Builtin::Print, vec![e]), Ty::Unit, range)
            }
            // The identity of an object as text, for the generated `show()`
            // of a class (chapter 4.8).
            "__identity" if matches!(self.cx.sources[self.func.0 as usize], Source::Generated { .. }) => {
                let e = self.expr(&exprs[0], Expect::Infer);
                self.alloc(ExprKind::Builtin(Builtin::Identity, vec![e]), Ty::Str, range)
            }
            "__tag" if matches!(self.cx.sources[self.func.0 as usize], Source::Generated { .. }) || self.in_std() => {
                let e = self.expr(&exprs[0], Expect::Infer);
                if self
                    .cx
                    .hir
                    .adt_of(self.ty(e))
                    .is_none_or(|(a, _)| self.cx.hir.adts[a.0 as usize].kind != AdtKind::Enum)
                    && !matches!(self.ty(e), Ty::Error | Ty::Param(_))
                {
                    self.error(range, "`__tag` takes an enum");
                    return self.error_expr(range);
                }
                self.alloc(ExprKind::Builtin(Builtin::Tag, vec![e]), Ty::INT, range)
            }
            "embed" | "embedBytes" => self.embed_call(name, &exprs, range),
            // `a.compare(b)` on any type, for the ordered collections of the
            // standard library (chapter 28.3), which take an order or use
            // the type's own: the call is to `Ord.compare`, sent to the
            // type's implementation when the type is known, and failing
            // there for a type with no order.
            "__compare" if self.in_std() || self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude => {
                if !arity(self, 2, 2) {
                    return self.error_expr(range);
                }
                let Some(ord) = self.cx.hir.ord_trait else { return self.error_expr(range) };
                let a = self.expr(&exprs[0], Expect::Infer);
                let ty = self.ty(a);
                let b = self.expr(&exprs[1], Expect::Ty(ty));
                self.coerce(b, ty);
                let func = self.cx.hir.trait_def(ord).members[0].func;
                let call = ExprKind::Call {
                    func,
                    receiver: Some(a),
                    args: vec![(0, b)],
                    defaults: Vec::new(),
                    targs: vec![ty],
                };
                self.alloc(call, Ty::INT, range)
            }
            // The address of an object, for the identity-keyed collections
            // of the standard library (chapter 28.3).
            "__address" if self.in_std() || self.file == self.cx.hir.prelude_file => {
                let e = self.expr(&exprs[0], Expect::Infer);
                if self.cx.hir.adt_of(self.ty(e)).is_none_or(|(a, _)| {
                    self.cx.hir.adts[a.0 as usize].kind != AdtKind::Class && Some(a) != self.cx.hir.list
                }) && !matches!(self.ty(e), Ty::Error | Ty::Param(_))
                {
                    self.error(range, "`__address` takes a class instance");
                    return self.error_expr(range);
                }
                self.alloc(ExprKind::Builtin(Builtin::Address, vec![e]), Ty::INT, range)
            }
            "intrinsic"
                if self.file == self.cx.hir.prelude_file
                    || matches!(self.cx.sources[self.func.0 as usize], Source::Generated { .. }) =>
            {
                if !arity(self, 0, 0) {
                    return self.error_expr(range);
                }
                self.alloc(ExprKind::Builtin(Builtin::Intrinsic, Vec::new()), Ty::Never, range)
            }
            "waitUntil" => self.wait_until(&exprs, range),
            "fail" => {
                if !arity(self, 1, 1) {
                    return self.error_expr(range);
                }
                let e = self.expr(&exprs[0], Expect::Ty(Ty::Str));
                self.alloc(ExprKind::Builtin(Builtin::Fail, vec![e]), Ty::Never, range)
            }
            "require" => {
                if !arity(self, 1, 2) {
                    return self.error_expr(range);
                }
                let mut v = vec![self.expr(&exprs[0], Expect::Ty(Ty::Bool))];
                if let Some(m) = exprs.get(1) {
                    v.push(self.expr(m, Expect::Ty(Ty::Str)));
                }
                self.alloc(ExprKind::Builtin(Builtin::Require, v), Ty::Unit, range)
            }
            _ if CONVERSIONS.contains(&name) => {
                let target = if name == "Char" { Ty::Char } else { Ty::primitive(name).unwrap_or(Ty::FLOAT) };
                if !arity(self, 1, 1) {
                    return self.error_expr(range);
                }
                let e = if is_number_literal(&exprs[0]) && target == Ty::Char {
                    self.expr(&exprs[0], Expect::Hint(Ty::INT))
                } else if is_number_literal(&exprs[0]) {
                    self.expr(&exprs[0], Expect::Hint(target))
                } else {
                    self.expr(&exprs[0], Expect::Infer)
                };
                self.converted(name, target, e, range)
            }
            _ => {
                self.unknown(name, name_range);
                for e in &exprs {
                    self.expr(e, Expect::Infer);
                }
                self.error_expr(range)
            }
        }
    }

    /// `T.wrapping(n)` and `T.saturating(n)` of an integer type `T` (2.2):
    /// `n`, of any integer type, by its low bits or held at the nearest end
    /// of `T`. A call of the prelude's `__wrap_T` or `__saturate_T`.
    fn int_fitted(&mut self, target: Ty, how: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let shown = self.show(target);
        let [arg] = args else {
            for x in args.iter().filter_map(ast::Arg::expr) {
                self.expr(&x, Expect::Infer);
            }
            self.error(range, format!("`{shown}.{how}` takes 1 argument, and {} are given", args.len()));
            return self.error_expr(range);
        };
        let Some(x) = arg.expr() else { return self.error_expr(range) };
        let n = self.expr(&x, Expect::Infer);
        let from = self.ty(n);
        let Ty::Int(kind) = from else {
            if !matches!(from, Ty::Error | Ty::Never) {
                let t = self.show(from);
                self.error_help(
                    self.range(n),
                    format!("`{shown}.{how}` takes an integer, and this is {}", a(&t)),
                    format!("convert it first, as in `{shown}.{how}(Int(x))`"),
                );
            }
            return self.error_expr(range);
        };
        if from == target {
            return n;
        }
        let wrapping = how == "wrapping";
        let as_int = if kind == IntTy::U64 {
            self.prelude_call(if wrapping { "__intOfBits" } else { "__intHeld" }, vec![n], range)
        } else if from == Ty::INT {
            Some(n)
        } else {
            Some(self.alloc(ExprKind::Builtin(Builtin::Convert, vec![n]), Ty::INT, range))
        };
        let Ty::Int(to) = target else { return self.error_expr(range) };
        let sign = if to.signed() { "i" } else { "u" };
        let name = format!("__{}_{sign}{}", if wrapping { "wrap" } else { "saturate" }, to.bits());
        as_int.and_then(|n| self.prelude_call(&name, vec![n], range)).unwrap_or_else(|| self.error_expr(range))
    }

    /// The conversion `name` (to `target`) of the checked `e` (2.2).
    fn converted(&mut self, name: &str, target: Ty, e: ExprId, range: TextRange) -> ExprId {
        match self.ty(e) {
            // A `Char` and its code point (2.2): `Int('é')` is 233,
            // `Char(233)` is `'é'`, and `Char(n)` fails unless `n` is
            // a Unicode scalar value.
            Ty::Int(_) | Ty::Char if target == Ty::Char || matches!(target, Ty::Int(_)) => {
                self.alloc(ExprKind::Builtin(Builtin::Convert, vec![e]), target, range)
            }
            Ty::Float(_) | Ty::Char if target == Ty::Char || self.ty(e) == Ty::Char => {
                let t = self.show(self.ty(e));
                self.error_help(
                    range,
                    format!("`{name}` does not convert a `{t}`"),
                    "a `Char` converts to and from integers, its code point: go through `Int`",
                );
                self.error_expr(range)
            }
            Ty::Int(_) | Ty::Float(_) => self.alloc(ExprKind::Builtin(Builtin::Convert, vec![e]), target, range),
            Ty::Error | Ty::Never => self.error_expr(range),
            t => {
                let t = self.show(t);
                self.not_yet(range, &format!("converting `{t}` to `{name}`"));
                self.error_expr(range)
            }
        }
    }

    /// `node` names `print` or a conversion, used as a function value.
    fn is_builtin_value(&self, node: &SyntaxNode) -> bool {
        if node.kind() != PATH_EXPR {
            return false;
        }
        let name = node.text().to_string();
        (BUILTINS.contains(&name.as_str()) || CONVERSIONS.contains(&name.as_str()))
            && self.lookup_local(&name).is_none()
            && self.cx.lookup(self.file, &name).is_none()
    }

    /// `print` or a conversion such as `f64` used as a function value
    /// (3.6): the lambda `{ x -> print(x) }`, its parameter of the type the
    /// context expects.
    fn builtin_value(&mut self, name: &str, range: TextRange, expect: Expect) -> ExprId {
        if name != "print" && !CONVERSIONS.contains(&name) {
            self.error_help(
                range,
                format!("`{name}` is used only in a call"),
                format!("call it in a lambda: `{{ x -> {name}(x) }}`"),
            );
            return self.error_expr(range);
        }
        let open = self.open_inf.take();
        let want = expect.hint().map(|t| self.cx.hir.inner(t).unwrap_or(t));
        let params = want.and_then(|t| self.cx.hir.fn_of(t).map(|(p, _)| p.to_vec()));
        let param = match params.as_deref() {
            Some([p]) if !open.as_ref().is_some_and(|inf| inf.open(&self.cx.hir, *p)) => Some(*p),
            _ => None,
        };
        let Some(p) = param else {
            self.error_help(
                range,
                format!("the type `{name}` takes is not known here"),
                format!("write a lambda that says it: `{{ x: Type -> {name}(x) }}`"),
            );
            return self.error_expr(range);
        };
        if p == Ty::Error {
            return self.error_expr(range);
        }
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let x = self.add_local("x".into(), p, false, false);
        self.lambdas.push(LambdaFrame { start, captures: Vec::new() });
        let read = self.alloc(ExprKind::Local(x), p, range);
        let body = if name == "print" {
            self.check_showable(read);
            self.alloc(ExprKind::Builtin(Builtin::Print, vec![read]), Ty::Unit, range)
        } else {
            let target = if name == "Char" { Ty::Char } else { Ty::primitive(name).unwrap_or(Ty::FLOAT) };
            self.converted(name, target, read, range)
        };
        let frame = self.lambdas.pop().unwrap();
        self.scopes.pop();
        let ret = self.ty(body);
        if ret == Ty::Error {
            return self.error_expr(range);
        }
        let ty = self.cx.hir.fn_(vec![p], ret);
        let end = self.body.locals.len() as u32;
        self.alloc(
            ExprKind::Lambda { params: vec![x], body, captures: frame.captures, locals: (start, end) },
            ty,
            range,
        )
    }

    /// `x.name` without a call.
    fn field(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let safe = token(node, QUESTION_DOT).is_some();
        let Some(base) = node.children().next() else { return self.error_expr(range) };
        let Some(name_node) = child(node, NAME_REF) else { return self.tuple_field(node, &base) };
        let name = name_node.text().to_string();
        let name_range = name_node.text_range();
        if base.kind() == SUPER_EXPR {
            return self.super_member(&base, &name, name_range, None, range, expect);
        }
        if let Some(e) = self.reflect_member(node) {
            return e;
        }
        if base.kind() == CALL_EXPR
            && let Some(e) = self.reflect_annotation_member(node)
        {
            return e;
        }
        if let Some(pkg) = self.package_base(&base)
            && !self.native_gap(&base, &name, name_range)
        {
            let found = self.cx.qualified_item(self.file, pkg, &name, name_range);
            return self.item_value(found, &name, range, expect, true);
        }
        // `Trait.NAME`, a static value of a trait (5.2).
        if let Some(t) = self.trait_base(&base)
            && let Some((f, public)) = self.trait_static(t, &name, true)
        {
            if !public && self.self_trait != Some(t) {
                let tname = self.cx.hir.trait_def(t).name.clone();
                self.error_help(
                    name_range,
                    format!("`{name}` is private to `{tname}`"),
                    format!("mark it `pub` or `internal` to use it outside `{tname}`"),
                );
            }
            return self.finish_call(f, None, &[], range, expect);
        }
        if let Some(t) = self.trait_base(&base)
            && self.cx.hir.trait_def(t).members.iter().all(|m| m.name != name)
        {
            let tname = self.cx.hir.trait_def(t).name.clone();
            self.error(name_range, format!("`{tname}` has no static value `{name}`"));
            return self.error_expr(range);
        }
        // `T.name`, a static property of a bound of `T` (5.2).
        if let Some(p) = self.type_param_base(&base) {
            match self.bound_member(p, &name) {
                Some((f, true)) if self.is_static_member(f) => {
                    self.type_targs = self.static_targs(f, self.bound_param(p));
                    return self.finish_call(f, None, &[], range, expect);
                }
                Some(_) => {
                    let pname = self.cx.hir.params[p.0 as usize].name.clone();
                    self.error(name_range, format!("`{name}` belongs to each `{pname}`, not to the type"));
                }
                None => self.unknown_param_member(p, &name, name_range),
            }
            return self.error_expr(range);
        }
        if let Some(adt) = self.static_base(&base) {
            match self.cx.members[adt.0 as usize].get(&name).copied() {
                Some(Member::Variant(v)) => return self.variant_value(adt, v, range, expect),
                Some(Member::StaticGetter(f)) => {
                    self.check_vis(adt, &name, name_range);
                    let on = self.own_ty(adt);
                    self.type_targs = self.static_targs(f, on);
                    return self.finish_call(f, None, &[], range, expect);
                }
                Some(Member::Static(_)) => {
                    self.error_help(name_range, format!("`{name}` is a function"), format!("call it: `{name}(...)`"));
                }
                Some(_) => {
                    let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
                    self.error(name_range, format!("`{name}` belongs to each `{adt_name}`, not to the type"));
                }
                None => self.unknown_member(adt, &name, name_range),
            }
            return self.error_expr(range);
        }
        let base = self.expr(&base, Expect::Infer);
        if safe {
            return self.safe_access(base, range, |ck, recv| ck.member_of(recv, &name, name_range, range));
        }
        self.member_of(base, &name, name_range, range)
    }

    /// `base.name`, with `base` checked.
    /// `ty` has a member `name` of its own, which wins over any extension.
    fn has_own_member(&mut self, ty: Ty, name: &str) -> bool {
        match ty {
            t if self.cx.hir.result_of(t).is_some()
                && matches!(name, "ok" | "orElse" | "orFail" | "isOk" | "isErr") =>
            {
                true
            }
            t if let Some((adt, _)) = self.cx.hir.adt_of(t) => self.cx.members[adt.0 as usize].contains_key(name),
            t @ Ty::Dyn(_) => self.dyn_member(t, name).is_some(),
            Ty::Param(p) => self.bound_member(p, name).is_some(),
            Ty::Str => matches!(name, "byteCount" | "charCount" | "toC"),
            _ => false,
        }
    }

    /// The receiver type `recv` of an extension, with the extension's type
    /// parameters solved from `actual`, when the extension applies to it.
    fn extension_receiver(&mut self, f: FuncId, actual: Ty) -> Option<Ty> {
        let def = &self.cx.hir.funcs[f.0 as usize];
        let FuncKind::Extension { recv, .. } = def.kind else { return None };
        let generics = def.generics.clone();
        let mut inf = Infer::new(&generics);
        inf.unify(&self.cx.hir, recv, actual);
        let want = inf.apply(&mut self.cx.hir, recv);
        // `fun T.report<T: Shape>()` applies only where the bounds hold.
        let solved: Vec<(ParamId, Ty)> =
            generics.iter().copied().zip(inf.sols.iter().copied()).filter_map(|(p, t)| t.map(|t| (p, t))).collect();
        for (p, t) in &solved {
            for b in self.cx.hir.params[p.0 as usize].bounds.clone() {
                let args = b.args.iter().map(|a| self.cx.hir.subst(*a, &solved)).collect();
                if !self.implements(*t, &TraitRef { trait_: b.trait_, args }) {
                    return None;
                }
            }
        }
        let fits = want == actual
            || self.liftable(actual, want)
            || self.cx.hir.dyn_of(want).cloned().is_some_and(|tr| self.implements(actual, &tr));
        fits.then_some(want)
    }

    fn ext_recv(&self, f: FuncId) -> Ty {
        match self.cx.hir.funcs[f.0 as usize].kind {
            FuncKind::Extension { recv, .. } => recv,
            _ => Ty::Error,
        }
    }

    /// The extensions named `name` visible here that apply to `actual`.
    fn extensions_for(&mut self, actual: Ty, name: &str) -> Vec<(FuncId, Ty)> {
        let Some(list) = self.cx.extensions.get(name).cloned() else { return Vec::new() };
        let file = self.file;
        let visible: Vec<_> = list.iter().filter(|e| self.cx.extension_visible(e, name, file)).collect();
        visible.into_iter().filter_map(|e| self.extension_receiver(e.func, actual).map(|t| (e.func, t))).collect()
    }

    /// The extension `recv.name` calls, when `recv`'s type has no member of
    /// that name. Converts `recv` to the receiver type the extension takes.
    fn extension_for(&mut self, recv: ExprId, name: &str, name_range: TextRange) -> Option<FuncId> {
        let actual = self.ty(recv);
        if matches!(actual, Ty::Error | Ty::Never) || self.has_own_member(actual, name) {
            return None;
        }
        let mut found = self.extensions_for(actual, name);
        // The most specific wins: drop each extension whose receiver also
        // accepts another's receiver, as `T` accepts `Int`.
        let recvs: Vec<Ty> = found.iter().map(|(f, _)| self.ext_recv(*f)).collect();
        let mut general = vec![false; found.len()];
        for i in 0..found.len() {
            for j in 0..found.len() {
                if i != j
                    && self.extension_receiver(found[i].0, recvs[j]).is_some()
                    && self.extension_receiver(found[j].0, recvs[i]).is_none()
                {
                    general[i] = true;
                }
            }
        }
        let mut i = 0;
        found.retain(|_| {
            i += 1;
            !general[i - 1]
        });
        let (f, want) = *found.first()?;
        if found.len() > 1 {
            let names: Vec<String> = found.iter().map(|(f, _)| self.ext_shown(*f)).collect();
            let t = self.show(actual);
            self.error_help(
                name_range,
                format!("more than one extension `{name}` applies to {}: {}", a(t.as_str()), names.join(", ")),
                "remove or rename one of them",
            );
        }
        if want != actual {
            self.coerce(recv, want);
        }
        Some(f)
    }

    /// `recv.name` where the type has no such member and extensions of
    /// that name exist, none of which applies: say which ones and why,
    /// rather than that the member is unknown.
    fn no_extension_applies(&mut self, recv: ExprId, name: &str, name_range: TextRange) -> Result<(), ()> {
        let actual = self.ty(recv);
        if matches!(actual, Ty::Error | Ty::Never) || self.has_own_member(actual, name) {
            return Ok(());
        }
        let file = self.file;
        let visible: Vec<FuncId> = match self.cx.extensions.get(name) {
            Some(list) => list.iter().filter(|e| self.cx.extension_visible(e, name, file)).map(|e| e.func).collect(),
            None => return Ok(()),
        };
        if visible.is_empty() || !self.extensions_for(actual, name).is_empty() {
            return Ok(());
        }
        // A nullable receiver gets the usual advice about null.
        if self.cx.hir.inner(actual).is_some_and(|t| !self.extensions_for(t, name).is_empty()) {
            return Ok(());
        }
        let t = self.show(actual);
        let names: Vec<String> = visible.iter().map(|f| self.ext_shown(*f)).collect();
        self.error_help(
            name_range,
            format!("no extension `{name}` applies to {}", a(t.as_str())),
            format!("the extensions of that name: {}", names.join(", ")),
        );
        Err(())
    }

    /// An extension as declared: `T.report` with `T: Shape`.
    fn ext_shown(&self, f: FuncId) -> String {
        let def = &self.cx.hir.funcs[f.0 as usize];
        let bounds: Vec<String> = def
            .generics
            .iter()
            .filter_map(|p| {
                let param = &self.cx.hir.params[p.0 as usize];
                let bs: Vec<String> = param.bounds.iter().map(|b| self.show_trait(b)).collect();
                (!bs.is_empty()).then(|| format!("{}: {}", param.name, bs.join(" + ")))
            })
            .collect();
        if bounds.is_empty() {
            format!("`{}`", def.name)
        } else {
            format!("`{}` where `{}`", def.name, bounds.join(", "))
        }
    }

    /// In an extension, `name` without `self.` when it names a member or an
    /// extension of the receiver: `self`, to read it from.
    fn implicit_receiver(&mut self, name: &str, range: TextRange) -> Option<ExprId> {
        if !self.in_extension {
            return None;
        }
        let s = self.self_local?;
        let ty = self.body.locals[s.0 as usize].ty;
        if !self.has_own_member(ty, name) && self.extensions_for(ty, name).is_empty() {
            return None;
        }
        Some(self.alloc(ExprKind::Local(s), ty, range))
    }

    fn member_of(&mut self, base: ExprId, name: &str, name_range: TextRange, range: TextRange) -> ExprId {
        let name = name.to_string();
        if name == "value" && self.query_rows.is_some() && self.unwrapped.contains_key(&base) {
            return base;
        }
        let base = if name == "isLoaded" { self.relation_of(base) } else { base };
        if name == "value" && self.already_rows(base, range) {
            return base;
        }
        if name == "value" && self.unloaded_relation(base) {
            return self.error_expr(range);
        }
        if let Err(()) = self.no_extension_applies(base, &name, name_range) {
            return self.error_expr(range);
        }
        if let Some(f) = self.extension_for(base, &name, name_range) {
            if matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Extension { getter: false, .. }) {
                self.error_help(name_range, format!("`{name}` is a function"), format!("call it: `{name}(...)`"));
                return self.error_expr(range);
            }
            return self.finish_call(f, Some(base), &[], range, Expect::Infer);
        }
        let bt = self.ty(base);
        if self.cx.hir.is_dyn(bt)
            && let Some(e) = self.dyn_field(base, &name, range)
        {
            return e;
        }
        match bt {
            t if let Some((adt, _)) = self.cx.hir.adt_of(t) => {
                match self.cx.members[adt.0 as usize].get(&name).copied() {
                    Some(Member::Field(index)) => {
                        self.check_vis(adt, &name, name_range);
                        let raw = self.field_ty(adt, index);
                        let ty = self.member_ty(bt, raw);
                        let field = self.alloc(ExprKind::Field { base, index }, ty, range);
                        self.relation_read(base, field, &name, range)
                    }
                    Some(Member::Getter(f)) => {
                        self.check_vis(adt, &name, name_range);
                        self.finish_call(f, Some(base), &[], range, Expect::Infer)
                    }
                    Some(Member::Method(_) | Member::Static(_)) => {
                        self.error_help(
                            name_range,
                            format!("`{name}` is a function"),
                            format!("call it: `{name}(...)`"),
                        );
                        self.error_expr(range)
                    }
                    Some(Member::StaticGetter(_)) => {
                        let adt_name = self.cx.hir.adts[adt.0 as usize].name.clone();
                        self.error_help(
                            name_range,
                            format!("`{name}` belongs to the type, not to each `{adt_name}`"),
                            format!("read it on the type: `{adt_name}.{name}`"),
                        );
                        self.error_expr(range)
                    }
                    Some(Member::Variant(_)) => {
                        self.variant_on_instance(adt, &name, name_range);
                        self.error_expr(range)
                    }
                    None if self.unread_rows(base) => self.error_expr(range),
                    None => {
                        self.unknown_member(adt, &name, name_range);
                        self.error_expr(range)
                    }
                }
            }
            t @ Ty::Dyn(_) => match self.dyn_member(t, &name) {
                Some((f, true)) => self.finish_call(f, Some(base), &[], range, Expect::Infer),
                Some((_, false)) => {
                    self.error_help(name_range, format!("`{name}` is a function"), format!("call it: `{name}(...)`"));
                    self.error_expr(range)
                }
                None => {
                    self.unknown_dyn_member(t, &name, name_range);
                    self.error_expr(range)
                }
            },
            Ty::Param(p) => match self.bound_member(p, &name) {
                Some((f, true)) if self.is_static_member(f) => {
                    let pname = self.cx.hir.params[p.0 as usize].name.clone();
                    self.error_help(
                        name_range,
                        format!("`{name}` is a static property, read on the type"),
                        format!("write `{pname}.{name}`"),
                    );
                    self.error_expr(range)
                }
                Some((f, true)) => self.finish_call(f, Some(base), &[], range, Expect::Infer),
                Some((_, false)) => {
                    self.error_help(name_range, format!("`{name}` is a function"), format!("call it: `{name}(...)`"));
                    self.error_expr(range)
                }
                None => {
                    self.unknown_param_member(p, &name, name_range);
                    self.error_expr(range)
                }
            },
            Ty::Str if name == "byteCount" => {
                self.alloc(ExprKind::Builtin(Builtin::ByteCount, vec![base]), Ty::INT, range)
            }
            Ty::Str if name == "count" => {
                self.error_help(
                    name_range,
                    "a `String` has no `count`: its length is counted in bytes or in characters",
                    "use `byteCount` (immediate) or `charCount()` (reads the text)",
                );
                self.error_expr(range)
            }
            Ty::Error => self.error_expr(range),
            t @ Ty::Nullable(_) => {
                self.maybe_null(base, t, name_range);
                self.error_expr(range)
            }
            t => {
                let t = self.show(t);
                self.not_yet(name_range, &format!("the member `{name}` of `{t}`"));
                self.error_expr(range)
            }
        }
    }
}

/// Whether a name is read with a vowel first: `Int`, `Option`, `i32`, `f64`
/// ("eff"), `Unsafe` and `Update`, but not `Unit`, `User`, `Url` or `u8`,
/// read with "you".
pub(crate) fn starts_with_vowel_sound(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some('A' | 'E' | 'I' | 'O' | 'i' | 'f') => true,
        Some('U') => {
            !name.starts_with("Uni") && matches!(chars.next(), Some('n' | 'p' | 'm' | 'g' | 'l' | 'd' | 'b' | 'c'))
        }
        _ => false,
    }
}

/// A type name with its article: "an `Int`", "a `String`".
pub(crate) fn a(name: &str) -> String {
    let an = starts_with_vowel_sound(name);
    format!("{} `{name}`", if an { "an" } else { "a" })
}

fn first_token(node: &SyntaxNode) -> Option<SyntaxToken> {
    node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| !t.kind().is_trivia())
}

/// A number written directly, possibly negated or in parentheses.
/// The operator trait of a binary operator, and its method (2.14).
/// The operator whose trait has the method `name`.
pub(crate) fn operator_of_method(name: &str) -> Option<BinOp> {
    [
        BinOp::Add,
        BinOp::Sub,
        BinOp::Mul,
        BinOp::Div,
        BinOp::Rem,
        BinOp::Pow,
        BinOp::BitAnd,
        BinOp::BitOr,
        BinOp::BitXor,
        BinOp::Shl,
        BinOp::Shr,
        BinOp::MatMul,
    ]
    .into_iter()
    .find(|k| operator_trait(*k).is_some_and(|(_, m)| m == name))
}

fn operator_symbol(kind: BinOp) -> &'static str {
    match kind {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Pow => "**",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::MatMul => "@",
        _ => ">>",
    }
}

fn operator_trait(kind: BinOp) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        BinOp::Add => ("Add", "add"),
        BinOp::Sub => ("Sub", "sub"),
        BinOp::Mul => ("Mul", "mul"),
        BinOp::Div => ("Div", "div"),
        BinOp::Rem => ("Rem", "rem"),
        BinOp::Pow => ("Pow", "pow"),
        BinOp::BitAnd => ("BitAnd", "bitAnd"),
        BinOp::BitOr => ("BitOr", "bitOr"),
        BinOp::BitXor => ("BitXor", "bitXor"),
        BinOp::Shl => ("Shl", "shl"),
        BinOp::Shr => ("Shr", "shr"),
        BinOp::MatMul => ("MatMul", "matmul"),
        BinOp::Lt => ("Compare", "lt"),
        BinOp::Le => ("Compare", "le"),
        BinOp::Gt => ("Compare", "gt"),
        BinOp::Ge => ("Compare", "ge"),
        _ => return None,
    })
}

fn is_number_literal(node: &SyntaxNode) -> bool {
    match node.kind() {
        LITERAL => matches!(node.first_token().map(|t| t.kind()), Some(INT_NUMBER | FLOAT_NUMBER)),
        PREFIX_EXPR => {
            first_token(node).is_some_and(|t| t.kind() == MINUS)
                && node.children().next().is_some_and(|n| is_number_literal(&n))
        }
        PAREN_EXPR => node.children().next().is_some_and(|n| is_number_literal(&n)),
        _ => false,
    }
}

fn is_float_literal(node: &SyntaxNode) -> bool {
    match node.kind() {
        LITERAL => node.first_token().is_some_and(|t| t.kind() == FLOAT_NUMBER),
        PREFIX_EXPR | PAREN_EXPR => node.children().next().is_some_and(|n| is_float_literal(&n)),
        _ => false,
    }
}

fn unescape_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if c != '\\' {
        return Some(c);
    }
    Some(match chars.next()? {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        '0' => '\0',
        'u' => {
            let hex = chars.as_str().trim_start_matches('{').trim_end_matches('}');
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)?
        }
        other => other,
    })
}

fn describe_expr(kind: SyntaxKind) -> &'static str {
    match kind {
        LAMBDA => "a lambda",
        MATCH_EXPR => "`match`",
        LIST_EXPR => "a list",
        MAP_EXPR => "a map",
        TUPLE_EXPR => "a tuple",
        INDEX_EXPR => "indexing",
        RANGE_EXPR => "a range used as a value",
        CAST_EXPR => "`as`",
        IS_EXPR => "`is`",
        TRY_EXPR => "`?`",
        ASYNC_EXPR => "`async`",
        AWAIT_EXPR => "`await`",
        SELECT_EXPR => "`select`",
        UNSAFE_EXPR => "`unsafe`",
        COMPTIME_EXPR => "`comptime`",
        SEQ_EXPR => "`seq`",
        BLOCKING_EXPR => "`blocking`",
        SUPER_EXPR => "`super`",
        GENERIC_EXPR => "type arguments",
        _ => "this expression",
    }
}

/// The operator of a compound assignment: `+` for `+=`.
fn compound_op(kind: SyntaxKind) -> Option<BinOp> {
    Some(match kind {
        PLUS_EQ => BinOp::Add,
        MINUS_EQ => BinOp::Sub,
        STAR_EQ => BinOp::Mul,
        SLASH_EQ => BinOp::Div,
        PERCENT_EQ => BinOp::Rem,
        AT_EQ => BinOp::MatMul,
        STAR2_EQ => BinOp::Pow,
        AMP_EQ => BinOp::BitAnd,
        PIPE_EQ => BinOp::BitOr,
        CARET_EQ => BinOp::BitXor,
        SHL_EQ => BinOp::Shl,
        SHR_EQ => BinOp::Shr,
        _ => return None,
    })
}

/// Whether evaluating `node` twice does what evaluating it once does and
/// costs little: names, fields, literals and operators on them. An index
/// or a receiver written so is checked again where it is used again.
fn replayable(node: &SyntaxNode) -> bool {
    node.descendants().all(|n| replayable_kind(n.kind()))
}

/// Whether `node` calls nothing: names, literals, operators, fields and
/// elements read by index.
fn quiet(node: &SyntaxNode) -> bool {
    node.descendants().all(|n| n.kind() == INDEX_EXPR || n.kind() == ARG || replayable_kind(n.kind()))
}

fn replayable_kind(kind: SyntaxKind) -> bool {
    matches!(kind, LITERAL | PATH_EXPR | NAME_REF | PAREN_EXPR | BIN_EXPR | PREFIX_EXPR | FIELD_EXPR | SELF_EXPR)
}

/// For the target `xs[i].a.b` of an assignment: `xs[i]`.
fn element_of(target: &SyntaxNode) -> Option<SyntaxNode> {
    let mut at = target.clone();
    if at.kind() != FIELD_EXPR {
        return None;
    }
    while matches!(at.kind(), FIELD_EXPR | PAREN_EXPR) {
        at = at.children().next()?;
    }
    (at.kind() == INDEX_EXPR && token(&at, QUESTION_BRACK).is_none()).then_some(at)
}

/// A format specification (7.14): `[[fill]align][0][width][,][.digits][x|X|b|o]`.
struct FormatSpec {
    fill: char,
    /// 0 by default, 1 left, 2 right, 3 centre.
    align: i128,
    zero: bool,
    width: i128,
    group: bool,
    precision: Option<i128>,
    radix: Option<(i128, bool)>,
    radix_text: String,
}

/// The widest a format specification may pad.
const FORMAT_WIDTH_LIMIT: i128 = 10_000;

fn parse_format_spec(text: &str) -> Result<FormatSpec, (String, String)> {
    let bad = |what: String| {
        Err((
            what,
            "a specification is `[[fill]align][0][width][,][.decimals][x|X|b|o]`, as in `${x:>8.2}`".to_string(),
        ))
    };
    let chars: Vec<char> = text.chars().collect();
    let align_of = |c: char| match c {
        '<' => 1,
        '>' => 2,
        '^' => 3,
        _ => 0,
    };
    let mut spec = FormatSpec {
        fill: ' ',
        align: 0,
        zero: false,
        width: 0,
        group: false,
        precision: None,
        radix: None,
        radix_text: String::new(),
    };
    let mut i = 0;
    if chars.len() >= 2 && align_of(chars[1]) != 0 {
        spec.fill = chars[0];
        spec.align = align_of(chars[1]);
        i = 2;
    } else if !chars.is_empty() && align_of(chars[0]) != 0 {
        spec.align = align_of(chars[0]);
        i = 1;
    }
    if chars.get(i) == Some(&'0') {
        if spec.align != 0 {
            return Err((
                "`0` pads a number with zeros after its sign, so it takes no alignment".to_string(),
                "pad with zeros (`${n:05}`), or align with a fill character (`${n:0>5}`)".to_string(),
            ));
        }
        spec.zero = true;
        i += 1;
    }
    let number = |i: &mut usize| -> Option<i128> {
        let start = *i;
        let mut v: i128 = 0;
        while let Some(d) = chars.get(*i).and_then(|c| c.to_digit(10)) {
            v = (v * 10 + i128::from(d)).min(FORMAT_WIDTH_LIMIT + 1);
            *i += 1;
        }
        (*i > start).then_some(v)
    };
    if let Some(w) = number(&mut i) {
        spec.width = w;
    }
    if spec.width > FORMAT_WIDTH_LIMIT {
        return Err((
            format!("a format specification pads to at most {FORMAT_WIDTH_LIMIT} characters"),
            "pad longer text with `padStart` or `padEnd`".to_string(),
        ));
    }
    if spec.zero && spec.width == 0 {
        return bad(format!("`{text}` pads with zeros but gives no width to pad to"));
    }
    if chars.get(i) == Some(&',') {
        spec.group = true;
        i += 1;
    }
    if chars.get(i) == Some(&'.') {
        i += 1;
        match number(&mut i) {
            Some(d) if d <= 100 => spec.precision = Some(d),
            Some(_) => {
                return Err((
                    "a format specification gives at most 100 decimals".to_string(),
                    "100 decimals already show a `f64` exactly in most cases".to_string(),
                ));
            }
            None => return bad("`.` in a format specification needs the number of decimals, as in `.2`".to_string()),
        }
    }
    if let Some(&c) = chars.get(i) {
        let radix = match c {
            'x' | 'X' => Some((16, c == 'X')),
            'b' => Some((2, false)),
            'o' => Some((8, false)),
            _ => None,
        };
        if let Some(r) = radix {
            spec.radix = Some(r);
            spec.radix_text = c.to_string();
            i += 1;
        }
    }
    if i != chars.len() {
        return bad(format!("`{text}` is not a format specification"));
    }
    if spec.radix.is_some() && spec.group {
        return Err((
            "`,` groups decimal digits, not those of another base".to_string(),
            "leave out `,`, or the base".to_string(),
        ));
    }
    if spec.radix.is_some() && spec.precision.is_some() {
        return bad("an integer in another base has no decimals".to_string());
    }
    Ok(spec)
}

/// `[]` or `[:]`, alone or as the only statement of a block: a literal
/// whose type comes from where it is used.
fn empty_literal(node: &SyntaxNode) -> bool {
    match node.kind() {
        LIST_EXPR => node.children().next().is_none(),
        MAP_EXPR => node.children().next().is_none(),
        BLOCK => {
            let inner: Vec<SyntaxNode> = node.children().collect();
            matches!(inner.as_slice(), [s] if s.kind() == EXPR_STMT && s.children().next().is_some_and(|e| empty_literal(&e)))
        }
        _ => false,
    }
}

/// The count of each call in `node` among the earlier calls of the same
/// callee, as written, the arms of an `if` or a `match` each counted from
/// the count before it (30.2); by where each call starts.
/// The calls under `node` that each turn of a loop makes again (`for` and
/// `while` bodies, the content of components called there included, local
/// functions not), outside any `key(...) { }` inside the loop (30.11).
fn loop_walk(node: &SyntaxNode, in_loop: bool, out: &mut std::collections::HashSet<u32>) {
    let kids: Vec<SyntaxNode> = node.children().collect();
    let mut inner = in_loop;
    if node.kind() == CALL_EXPR {
        if in_loop {
            out.insert(u32::from(node.text_range().start()));
        }
        // The content of a component (`Row { }`, a name with a capital) is
        // built by each turn; that of a function (`key(id) { }`,
        // `render { }`) is not this loop's.
        let callee = kids.first().map(|c| c.text().to_string()).unwrap_or_default();
        let last = callee.rsplit('.').next().unwrap_or("");
        if !last.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            inner = false;
        }
    }
    for (i, kid) in kids.iter().enumerate() {
        let looped = match node.kind() {
            FOR_STMT | WHILE_STMT => in_loop || i + 1 == kids.len(),
            FUN_DECL => false,
            CALL_EXPR if i == 0 => in_loop,
            _ => inner,
        };
        loop_walk(kid, looped, out);
    }
}

fn site_walk(
    node: &SyntaxNode,
    counts: &mut std::collections::HashMap<String, u64>,
    out: &mut std::collections::HashMap<u32, u64>,
) {
    let kids: Vec<SyntaxNode> = node.children().collect();
    let arms_from = match node.kind() {
        IF_EXPR => 1,
        MATCH_ARM_LIST => 0,
        _ => kids.len(),
    };
    if node.kind() == CALL_EXPR
        && let Some(callee) = kids.first()
    {
        let key: String =
            callee.text().to_string().chars().filter(|c| !matches!(c, ' ' | '\n' | '\t' | '\r')).collect();
        let k = counts.get(&key).copied().unwrap_or(0);
        counts.insert(key, k + 1);
        out.entry(u32::from(node.text_range().start())).or_insert(k);
    }
    for kid in &kids[..arms_from] {
        site_walk(kid, counts, out);
    }
    if arms_from < kids.len() {
        let before = counts.clone();
        let mut merged = before.clone();
        for arm in &kids[arms_from..] {
            let mut c = before.clone();
            site_walk(arm, &mut c, out);
            for (key, v) in c {
                let m = merged.entry(key).or_insert(0);
                if v > *m {
                    *m = v;
                }
            }
        }
        *counts = merged;
    }
}

/// What an `@ArgumentText` parameter gets for the argument written `text`
/// (13.2): the text on one line, or nothing when it is `it` or starts with a
/// literal, a list or a block.
fn argument_text(text: &str) -> String {
    let literal = |b: u8| b.is_ascii_digit() || matches!(b, b'"' | b'\'' | b'[' | b'{');
    match text.as_bytes() {
        [] | b"it" => String::new(),
        [b, ..] if literal(*b) => String::new(),
        [b'-', b, ..] if literal(*b) => String::new(),
        _ => text.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
    }
}
