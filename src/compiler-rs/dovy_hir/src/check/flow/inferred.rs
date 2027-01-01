// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a private function says of its result without an `ensures`
//! (chapter 32.6): the facts that hold at every `return`, about the result
//! and the parameters. Its callers, all in the same file or type, know it.
//! So do all who read a `const`, whose value is known as a private
//! function's result is.

use dovy_syntax::SyntaxKind::{ANNOTATION, FUN_DECL, OPEN_KW, OVERRIDE_KW};

use super::{BY_TYPE, Facts, Flow, Form, Key, Linear, Unnamed};
use crate::check::contract::has_clause;
use crate::check::known::said_with;
use crate::check::prove::ASKED;
use crate::check::{BodyCk, ensure_body};
use crate::collect::{Cx, Progress, Source, Vis, modifiers, vis_of};
use crate::{ExprId, FuncId, FuncKind, Ty};

/// The facts kept of each `return` at most, in the order they were learned.
const MOST_SAID: usize = 16;

/// How deep the bodies that are read for their callers nest at most.
const MOST_DEPTH: usize = 128;

/// Whether what `func` says of its result is inferred: a private function
/// or method that states no `ensures`, or a `const`, whose value is one and
/// the same for everybody (32.3).
pub(crate) fn infers(cx: &Cx, func: FuncId) -> bool {
    is_const(cx, func) || is_private(cx, func) && !has_clause(&cx.hir, func, true)
}

/// Whether `func` is a `const` outside the prelude.
pub(super) fn is_const(cx: &Cx, func: FuncId) -> bool {
    matches!(&cx.sources[func.0 as usize], Source::Const { file, .. } if *file != cx.hir.prelude_file)
}

/// Whether what `func` says of its result rests on the value of a `const`.
pub(in crate::check) fn by_const(cx: &Cx, func: FuncId) -> bool {
    cx.hir.by_const.contains(&func) || is_const(cx, func)
}

/// Whether the body being checked asked for the value of a `const`, or for
/// what rests on one.
pub(super) fn reads_const(cx: &Cx) -> bool {
    cx.incr.running.last().is_some_and(|(_, words)| words.iter().any(|g| by_const(cx, *g)))
}

/// Whether `func` is a private function or method that has no annotation,
/// and is neither written nor called by the compiler itself.
pub(super) fn is_private(cx: &Cx, func: FuncId) -> bool {
    let Source::Fun { node, .. } = &cx.sources[func.0 as usize] else { return false };
    let known = cx.private.borrow().get(&func).filter(|k| k.0 == *node).map(|k| k.1);
    let private = known.unwrap_or_else(|| {
        let private = is_written_private(cx, func);
        cx.private.borrow_mut().insert(func, (node.clone(), private));
        private
    });
    private && !cx.synthetic.contains_key(&func) && !cx.reflect.is_template(func) && !cx.reflect.is_expansion(func)
}

/// Whether the declaration of `func` is one of a private function or
/// method that has no annotation, outside the prelude.
fn is_written_private(cx: &Cx, func: FuncId) -> bool {
    let Source::Fun { file, node } = &cx.sources[func.0 as usize] else { return false };
    let def = &cx.hir.funcs[func.0 as usize];
    let private = match def.kind {
        FuncKind::Free | FuncKind::Extension { getter: false, .. } => vis_of(node) == Vis::Private,
        FuncKind::Method { adt, .. } | FuncKind::Static { adt } => {
            let name = def.name.rsplit('.').next().unwrap_or(&def.name);
            cx.member_vis[adt.0 as usize].get(name) == Some(&Vis::Private)
                && !modifiers(node).iter().any(|t| matches!(t.kind(), OPEN_KW | OVERRIDE_KW))
        }
        _ => false,
    };
    private
        && *file != cx.hir.prelude_file
        && node.kind() == FUN_DECL
        && !node.children().any(|n| n.kind() == ANNOTATION)
        && def.name != "main"
        && !def.name.starts_with('@')
}

/// Whether what `func` says of its result can be read: its body is checked
/// now if it was not. A function that calls itself, by others or not, says
/// nothing, whichever of its cycle is checked first.
pub(in crate::check) fn ready(cx: &mut Cx, func: FuncId) -> bool {
    let Some((reader, words)) = cx.incr.running.last_mut() else { return false };
    let reader = *reader;
    if !words.contains(&func) {
        words.push(func);
    }
    if cx.checked[func.0 as usize] == Progress::NotStarted {
        if cx.incr.running.len() > MOST_DEPTH {
            cx.incr.unsettled.insert(reader);
            return false;
        }
        ensure_body(cx, func);
    }
    // The first of the cycle `func` is in, when that one is still read.
    let mut first = func;
    while let Some(&f) = cx.incr.cycles.get(&first).filter(|f| **f != first) {
        first = f;
    }
    let Some(from) = cx.incr.running.iter().position(|r| r.0 == first) else { return true };
    let cycle: Vec<FuncId> = cx.incr.running[from..].iter().map(|r| r.0).collect();
    for f in &cycle {
        cx.incr.cycles.insert(*f, first);
        if cycle.len() > 1 {
            cx.incr.unsettled.insert(*f);
        }
    }
    false
}

/// The only number the result can be, where `form` says so.
fn one_number(form: &Form) -> Option<i128> {
    let mut says = Facts::default();
    says.add(form);
    let (least, most) = says.range(&Linear::place(ASKED).equals(&Linear::place(0))?);
    least.filter(|_| least == most)
}

impl BodyCk<'_> {
    /// Whether what the function being checked says of its result is
    /// inferred, for a result of the type `ty`.
    pub(in crate::check) fn infers_word(&self, ty: Ty) -> bool {
        let hir = &self.cx.hir;
        let numeric = matches!(ty, Ty::Int(_))
            || hir.adt_of(ty).is_some_and(|(a, _)| [hir.list, hir.map, hir.set].contains(&Some(a)));
        numeric && infers(self.cx, self.func)
    }
}

impl Flow<'_, '_> {
    /// The function gives `e` here, which is `v`: only what every such end
    /// says of the result is kept.
    pub(super) fn given(&mut self, e: ExprId, v: Option<&Linear>) {
        if self.trying > 0 || !self.ck.gives.remove(&e) || !self.st.live {
            return;
        }
        let says = self.said_at_end(v);
        self.results = Some(match self.results.take() {
            Some(before) => before.meet(&says, false),
            None => says,
        });
    }

    /// What is known here of the result `v` and of the parameters that
    /// never change: the result is place 0, and the parameter `i` is `i + 1`.
    fn said_at_end(&self, v: Option<&Linear>) -> Facts {
        let mut out = Facts::default();
        let Some(v) = v else { return out };
        let params = self.ck.own_params();
        let locals = &self.ck.body.locals;
        let mut each: Vec<Option<Linear>> = Vec::new();
        for p in &self.places {
            let at = match p.key {
                Key::Local(l) | Key::Count(l) if !locals[l.0 as usize].mutable => params.iter().position(|q| *q == l),
                _ => None,
            };
            each.push(at.map(|i| Linear::place(i + 1)));
        }
        let result = Linear::place(0);
        if v.terms.iter().all(|t| each[t.0].is_some()) {
            let part = |sum: Linear, t: &(usize, i64)| sum.plus(&each[t.0].as_ref()?.times(t.1.into())?);
            let v = v.terms.iter().try_fold(Linear::constant(v.k), part);
            if let Some(f) = v.and_then(|v| result.equals(&v)) {
                out.add(&f);
            }
        } else if let [(p, c @ (1 | -1))] = v.terms[..] {
            // What is known of `p` is known of the result, `p + k` or `k - p`.
            let back = if c == 1 { (1, -v.k) } else { (-1, v.k) };
            each[p] = result.times(back.0).and_then(|r| r.plus(&Linear::constant(back.1)));
        }
        for f in self.st.facts.list.iter().filter(|f| f.at != BY_TYPE) {
            let named = f.form.places();
            if out.list.len() < MOST_SAID && named.iter().all(|p| each[*p].is_some()) {
                let all: Vec<Linear> = each.iter().map(|e| e.clone().unwrap_or_default()).collect();
                if let Some(f) = said_with(&f.form, &all) {
                    out.add(&f);
                }
            }
        }
        out
    }

    /// Records what the function was found to say of its result.
    pub(super) fn keep_word(&mut self) {
        let func = self.ck.func;
        self.ck.cx.hir.inferred.remove(&func);
        self.ck.cx.hir.by_const.remove(&func);
        let Some(all) = self.results.take().filter(|_| self.ck.gives.is_empty()) else { return };
        let says: Vec<Form> = all.list.iter().filter(|f| f.names(0)).map(|f| f.form.clone()).collect();
        if !says.is_empty()
            && !self.ck.cx.incr.cycles.contains_key(&func)
            && self.ck.infers_word(self.ck.cx.hir.funcs[func.0 as usize].ret)
        {
            self.ck.cx.hir.inferred.insert(func, Form::All(says));
            if reads_const(self.ck.cx) {
                self.ck.cx.hir.by_const.insert(func);
            }
        }
    }

    /// The result of the call `e` of a private function, with what its
    /// body was found to say of it. `v` are the values of its arguments.
    pub(super) fn told(
        &mut self,
        e: ExprId,
        func: FuncId,
        args: &[(usize, ExprId)],
        v: &[Option<Linear>],
    ) -> Option<Linear> {
        let ty = self.ck.ty(e);
        if !(matches!(ty, Ty::Int(_)) || self.is_counted(ty)) || !infers(self.ck.cx, func) {
            return None;
        }
        if !ready(self.ck.cx, func) {
            return None;
        }
        if self.any_build && by_const(self.ck.cx, func) {
            return None;
        }
        let form = self.ck.cx.hir.inferred.get(&func)?.clone();
        // A result that is always one number is that number, wherever it is
        // written: `2 * WIDTH` is a multiple of a constant.
        if let Some(n) = one_number(&form) {
            return Some(Linear::constant(n));
        }
        let result = self.unnamed(e, ty);
        let mut each = vec![result.clone()];
        for i in 0..self.ck.cx.hir.funcs[func.0 as usize].params.len() {
            let given = args.iter().position(|a| a.0 == i).and_then(|k| v[k].clone());
            each.push(match given {
                Some(v) => v,
                None => {
                    let ty = self.ck.cx.hir.funcs[func.0 as usize].params[i].ty;
                    Linear::place(self.place_typed(Key::Value(Unnamed::At(e)), ty))
                }
            });
        }
        if let Some(f) = said_with(&form, &each) {
            self.st.facts.add(&f);
        }
        Some(result)
    }
}
