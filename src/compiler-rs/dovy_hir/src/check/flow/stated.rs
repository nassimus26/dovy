// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the operations of the prelude ensure (chapter 32.6): the count of
//! a list, a map or a set after an operation that changes it, and the
//! result of `min`, `max` and `clamp` on integers.

use super::{BodyCk, Flow, Form, Linear, parts};
use crate::contracts::Asks;
use crate::{AdtId, ExprId, FuncId, FuncKind, LocalId, Ty};

/// The count of a collection after an operation, from the one before it.
pub(super) enum Counted {
    By(i128),
    /// From the first to the second more.
    Within(i128, i128),
    /// One less, or none when there was none.
    LastGone,
    /// No more than before.
    NoMore,
    Zero,
    /// More by what the argument has.
    Plus,
}

fn of_list(member: &str) -> Option<Counted> {
    Some(match member {
        "add" | "include" | "insert" => Counted::By(1),
        "removeAt" => Counted::By(-1),
        "set" | "swap" | "sort" | "sortWith" | "sortDescending" | "sortBy" | "reserve" | "store" | "storePartial"
        | "scatter" => Counted::By(0),
        "removeLast" => Counted::LastGone,
        "removeWhere" => Counted::NoMore,
        "clear" => Counted::Zero,
        "addAll" => Counted::Plus,
        _ => return None,
    })
}

fn of_keyed(member: &str) -> Option<Counted> {
    Some(match member {
        "set" | "add" | "include" | "update" => Counted::Within(0, 1),
        "remove" => Counted::Within(-1, 0),
        "clear" => Counted::Zero,
        _ => return None,
    })
}

impl Counted {
    /// What it says of the count `new`, which was `old`. `more` is the
    /// count of the argument.
    fn says(&self, new: &Linear, old: &Linear, more: Option<&Linear>) -> Option<Form> {
        let none = Linear::default();
        match self {
            Counted::By(n) => new.equals(&old.plus(&Linear::constant(*n))?),
            Counted::Within(lo, hi) => Some(Form::All(vec![old.at_most(new, -lo)?, new.at_most(old, *hi)?])),
            Counted::LastGone => Some(Form::Any(vec![
                Form::All(vec![none.at_most(old, -1)?, new.equals(&old.plus(&Linear::constant(-1))?)?]),
                Form::All(vec![old.equals(&none)?, new.equals(&none)?]),
            ])),
            Counted::NoMore => new.at_most(old, 0),
            Counted::Zero => new.equals(&none),
            Counted::Plus => new.equals(&old.plus(more?)?),
        }
    }
}

/// Whether the count of a value of this type is a place.
pub(super) fn is_counted(ck: &BodyCk, ty: Ty) -> bool {
    ck.cx.hir.adt_of(ty).is_some_and(|(a, _)| collection(ck, a))
}

fn collection(ck: &BodyCk, a: AdtId) -> bool {
    let hir = &ck.cx.hir;
    [hir.list, hir.map, hir.set].contains(&Some(a))
}

/// What the member `func` of a collection does to its count: a member of
/// the type itself, and no extension of the same name.
pub(super) fn counted_after(ck: &BodyCk, func: FuncId) -> Option<Counted> {
    let def = &ck.cx.hir.funcs[func.0 as usize];
    let FuncKind::Method { adt, .. } = def.kind else { return None };
    if !collection(ck, adt) {
        return None;
    }
    let member = def.name.rsplit('.').next().unwrap_or(&def.name);
    if Some(adt) == ck.cx.hir.list { of_list(member) } else { of_keyed(member) }
}

/// Whether the member `func` of a list gives a list with as many elements.
pub(super) fn keeps_count(ck: &BodyCk, func: FuncId) -> bool {
    let def = &ck.cx.hir.funcs[func.0 as usize];
    let member = def.name.rsplit('.').next().unwrap_or(&def.name);
    def.span.file == ck.cx.hir.prelude_file
        && matches!(member, "map" | "indexed" | "reversed" | "sorted" | "sortedDescending" | "sortedWith" | "sortedBy")
}

/// Whether the member `func` of a list gives a list of some of its elements.
pub(super) fn keeps_some(ck: &BodyCk, func: FuncId) -> bool {
    let def = &ck.cx.hir.funcs[func.0 as usize];
    let member = def.name.rsplit('.').next().unwrap_or(&def.name);
    def.span.file == ck.cx.hir.prelude_file
        && matches!(member, "filter" | "filterNot" | "take" | "drop" | "takeWhile" | "dropWhile")
}

/// Whether `func` is `min`, `max` or `clamp` of the prelude.
pub(super) fn is_bound(ck: &BodyCk, func: FuncId) -> bool {
    let def = &ck.cx.hir.funcs[func.0 as usize];
    def.kind == FuncKind::Free
        && def.span.file == ck.cx.hir.prelude_file
        && matches!(def.name.as_str(), "min" | "max" | "clamp")
}

impl Flow<'_, '_> {
    pub(super) fn is_counted(&self, ty: Ty) -> bool {
        is_counted(self.ck, ty)
    }

    /// The collection `e`, at `path` of `l`, was changed by an operation
    /// that says `how` its count moved.
    /// Of an element of the list `at`, `element` is its count.
    pub(super) fn recount(
        &mut self,
        e: ExprId,
        at: (LocalId, &[usize]),
        element: Option<usize>,
        how: &Counted,
        more: Option<&Linear>,
    ) {
        let moved = |flow: &mut Self, by| match element {
            Some(_) => flow.changed_inside(at, element, by),
            None => flow.changed(at, by),
        };
        if let Counted::By(n) = how {
            return moved(self, Some(*n));
        }
        let Some(now) = self.count_of(e) else { return moved(self, None) };
        let old = self.kept_as_old(at.0, &parts::whole(Asks::Count), Some(&now));
        // `xs.addAll(xs)`: the argument is what `xs` was.
        let place = now.terms[0].0;
        self.places[old.terms[0].0].seen = self.places[place].seen;
        let more = more.and_then(|v| {
            let by = v.terms.iter().find(|t| t.0 == place).map_or(0, |t| t.1);
            if by == 0 { Some(v.clone()) } else { v.plus(&old.minus(&now)?.times(by.into())?) }
        });
        moved(self, None);
        if let Some(new) = self.count_of(e)
            && let Some(f) = how.says(&new, &old, more.as_ref())
        {
            self.st.facts.add(&f);
        }
    }

    /// What `min`, `max` or `clamp` ensures of its result `r`, given its
    /// arguments in the order of its parameters.
    pub(super) fn bounded(&mut self, func: FuncId, r: &Linear, v: &[Option<Linear>]) {
        let name = self.ck.cx.hir.funcs[func.0 as usize].name.clone();
        let below = |a: &Linear, b: &Linear| a.at_most(b, 0);
        let either = |a: Option<Form>, b: Option<Form>| Some(Form::Any(vec![a?, b?]));
        let mut says = Vec::new();
        if name == "clamp" {
            let [x, low, high] = v else { return };
            says.push(low.as_ref().and_then(|low| below(low, r)));
            says.push(high.as_ref().and_then(|high| below(r, high)));
            if let Some(x) = x {
                // It is `x`, unless `x` is outside.
                says.push(low.as_ref().and_then(|low| either(below(r, low), below(r, x))));
                says.push(high.as_ref().and_then(|high| either(below(high, r), below(x, r))));
            }
        } else {
            let [a, b] = v else { return };
            let least = name == "min";
            let side = |x: &Linear, y: &Linear| if least { below(x, y) } else { below(y, x) };
            says.extend([a, b].into_iter().flatten().map(|x| side(r, x)));
            if let (Some(a), Some(b)) = (a, b) {
                says.push(either(side(a, r), side(b, r)));
            }
        }
        for f in says.into_iter().flatten() {
            self.st.facts.add(&f);
        }
    }
}
