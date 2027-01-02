// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Whether the contract of one version of a function implies that of
//! another (chapter 33.5), for `dovy check --compatibility`. The clauses
//! are read from their text, with the types the public surface gives. A
//! proof is that of 32.9; without one, a search that is fixed in every
//! detail looks for numbers that show the contrary, so that every compiler
//! answers alike. The compiler written in Dovy has the same steps
//! (`src/compiler/src/hir/implied.dovy`).

use std::sync::Arc as Rc;

use smallvec::smallvec;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::SyntaxNode;

use super::{Asks, COUNTED, Named, Reader, Said, form_of, no_field, old_of};
use crate::check::known::Linear;
use crate::check::prove::{BY_TYPE, Exact, Fact, Facts, Form, Ineq};
use crate::conds::one_line;
use crate::ty::{IntTy, TyId};
use crate::{AdtId, Hir, Param, Ty};

/// How many assignments the search tries.
const MOST_TRIED: usize = 4096;

/// A parameter or the result, as the public surface gives it.
#[derive(Debug, Clone, Default)]
pub struct Whole {
    pub name: String,
    /// `Int`, another integer type, `Bool`, `String`, one of [`COUNTED`], the
    /// name of a [`Shape`], or `?` for a type that has null; anything else is
    /// a type whose clauses are not decided here.
    pub base: String,
    /// The conditions of its type, as written.
    pub conds: Vec<String>,
    /// An `inout` parameter, which can end with another value.
    pub inout: bool,
}

/// A value or a class of the package whose fields a clause may read.
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub name: String,
    pub fields: Vec<Whole>,
}

/// What is asked: the old clauses and the new ones, of one kind, and what
/// is assumed of both.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub old: Vec<String>,
    pub new: Vec<String>,
    /// The old `requires`, when the clauses are `ensures`.
    pub assumed: Vec<String>,
    /// The object of a method comes last, as `self`.
    pub params: Vec<Whole>,
    pub shapes: Vec<Shape>,
    /// The clauses are `ensures`.
    pub ensures: bool,
    /// The result, when the clauses may name it.
    pub result: Option<Whole>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Implied,
    /// What each place holds where it is not.
    Witness(Vec<(String, String)>),
    NotDecided,
}

fn int_of(base: &str) -> Option<(IntTy, i128, i128)> {
    let signed = |ty, bits: u32| Some((ty, -(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1));
    let unsigned = |ty, bits: u32| Some((ty, 0, (1i128 << bits) - 1));
    match base {
        "Int" | "i64" => signed(IntTy::I64, 64),
        "i8" => signed(IntTy::I8, 8),
        "i16" => signed(IntTy::I16, 16),
        "i32" => signed(IntTy::I32, 32),
        "u8" => unsigned(IntTy::U8, 8),
        "u16" => unsigned(IntTy::U16, 16),
        "u32" => unsigned(IntTy::U32, 32),
        "u64" => unsigned(IntTy::U64, 64),
        _ => None,
    }
}

/// `List`, `Map` and `Set`, as [`COUNTED`] numbers them.
const TYPES: [Option<AdtId>; 3] = [Some(AdtId(0)), Some(AdtId(1)), Some(AdtId(2))];

fn type_of(base: &str, shapes: &[Shape]) -> Option<Ty> {
    match base {
        "String" => return Some(Ty::Str),
        "Bool" => return Some(Ty::Bool),
        // Only whether it is null is asked of it.
        "?" => return Some(Ty::Nullable(TyId(0))),
        _ => {}
    }
    if let Some(i) = shapes.iter().position(|s| s.name == base) {
        return Some(Ty::Adt(AdtId((TYPES.len() + i) as u32)));
    }
    match COUNTED.iter().position(|c| *c == base) {
        Some(i) => TYPES[i].map(Ty::Adt),
        None => int_of(base).map(|(t, ..)| Ty::Int(t)),
    }
}

/// Reads one clause given as text.
fn read(r: &mut Reader, text: &str) -> Option<Said> {
    let tree = dovy_syntax::parse(&format!("fun f() requires {text}\n{{}}\n")).syntax();
    let clause = tree.descendants().find(|n| n.kind() == CONTRACT)?;
    r.condition(&clause.children().next()?).ok()
}

/// The predicates the clause calls (32.7), by their names as written.
pub fn predicates(text: &str) -> Vec<String> {
    let tree = dovy_syntax::parse(&format!("fun f() requires {text}\n{{}}\n")).syntax();
    let clause = tree.descendants().find(|n| n.kind() == CONTRACT);
    let calls = clause.iter().flat_map(|c| c.descendants()).filter(|n| n.kind() == CALL_EXPR && old_of(n).is_none());
    calls.filter_map(|n| n.children().next()).map(|n| n.text().to_string()).collect()
}

/// Whether the clause calls a predicate: only the same text says the same of
/// it.
fn opaque(text: &str) -> bool {
    !predicates(text).is_empty()
}

/// The parts of the clauses that `and` joins, each as a clause.
fn split(texts: &[String]) -> Vec<String> {
    fn parts(n: &SyntaxNode, out: &mut Vec<String>) {
        let has = |k| n.children_with_tokens().any(|t| t.kind() == k);
        if n.kind() == PAREN_EXPR && n.children().count() == 1 || n.kind() == BIN_EXPR && has(AND_KW) {
            n.children().for_each(|c| parts(&c, out));
        } else {
            out.push(one_line(&n.text().to_string()));
        }
    }
    let mut out = Vec::new();
    for text in texts {
        let tree = dovy_syntax::parse(&format!("fun f() requires {text}\n{{}}\n")).syntax();
        let clause = tree.descendants().find(|n| n.kind() == CONTRACT).and_then(|c| c.children().next());
        match clause {
            Some(c) => parts(&c, &mut out),
            None => out.push(text.clone()),
        }
    }
    out
}

/// The comparisons of a clause, each as `a - b`.
fn compared(said: &Said, out: &mut Vec<Linear>) {
    match said {
        Said::All(parts) | Said::Any(parts) => parts.iter().for_each(|p| compared(p, out)),
        Said::Not(a) => compared(a, out),
        Said::Compare(_, a, b) => out.extend(a.minus(b)),
        Said::Yes(_) | Said::Variant(..) | Said::Call(_) => {}
        // No type of a float is read here.
        Said::Bound(..) => {}
    }
}

/// `form`, over place 0, said of the place `p`.
fn moved(form: Form, p: usize) -> Form {
    let all = |parts: Vec<Form>| parts.into_iter().map(|f| moved(f, p)).collect();
    match form {
        Form::One(i) => Form::One(Ineq { terms: i.terms.iter().map(|&(_, c)| (p, c)).collect(), k: i.k }),
        Form::All(parts) => Form::All(all(parts)),
        Form::Any(parts) => Form::Any(all(parts)),
    }
}

/// Whether `form` holds where each place has its number of `at`.
fn holds(form: &Form, at: &[i128]) -> bool {
    match form {
        Form::One(i) => {
            let sum: i128 = i.terms.iter().map(|&(p, c)| at[p] * i128::from(c)).sum();
            i.k.number().is_some_and(|k| sum <= k)
        }
        Form::All(parts) => parts.iter().all(|p| holds(p, at)),
        Form::Any(parts) => parts.iter().any(|p| holds(p, at)),
    }
}

/// Whether the old clauses imply the new ones, or with `back` the new ones
/// the old ones.
pub fn implied(q: &Question, back: bool) -> Answer {
    ask(q, back).unwrap_or(Answer::NotDecided)
}

fn ask(q: &Question, back: bool) -> Option<Answer> {
    let (old, new, assumed) = (split(&q.old), split(&q.new), split(&q.assumed));
    let (from, to) = if back { (&new, &old) } else { (&old, &new) };
    // Nothing proves a predicate that was not said already.
    let unproved = to.iter().any(|t| opaque(t) && !from.contains(t) && !assumed.contains(t));
    // Where a predicate is part of what is assumed, numbers alone show
    // nothing to the contrary.
    let conds = q.params.iter().chain(&q.result).flat_map(|w| &w.conds);
    let mut shows = !from.iter().chain(&assumed).chain(conds).any(|t| opaque(t));

    let hir = Hir::default();
    // A parameter of another type is left out: a clause that names it is
    // one that cannot be read.
    let known: Vec<(&Whole, Param)> = q
        .params
        .iter()
        .filter_map(|w| Some((w, Param { inout: w.inout, ..param(&w.name, type_of(&w.base, &q.shapes)?) })))
        .collect();
    let params: Vec<Param> = known.iter().map(|k| k.1.clone()).collect();
    let result = q.result.as_ref().and_then(|w| type_of(&w.base, &q.shapes));
    let shape =
        |ty: Ty| if let Ty::Adt(a) = ty { q.shapes.get((a.0 as usize).checked_sub(TYPES.len())?) } else { None };
    let field = |_: Option<&super::kinds::Part>, ty: Ty, name: &str| {
        let fields = shape(ty).map_or(&[][..], |s| &s.fields);
        let at = fields.iter().position(|f| f.name == name);
        at.and_then(|i| Some((i, type_of(&fields[i].base, &q.shapes)?))).ok_or_else(Default::default)
    };
    let mut r = Reader::new(&hir, &field, &TYPES, &params, result, q.ensures);
    let all = |r: &mut Reader, texts: &[String]| {
        texts.iter().filter(|t| !opaque(t)).map(|t| read(r, t)).collect::<Option<Vec<Said>>>()
    };
    // The places are numbered in this order, whichever way is asked.
    let (old, new) = (all(&mut r, &old)?, all(&mut r, &new)?);
    // A `requires` is said of what an `inout` parameter held on entry.
    r.entry = q.ensures;
    let assumed = all(&mut r, &assumed)?;
    if !r.sums.is_empty() {
        return None;
    }
    let named = r.named;
    let forms = |said: &[Said]| said.iter().map(|s| form_of(s, named.len())).collect::<Option<Vec<Form>>>();
    let (from, to) = if back { (forms(&new)?, forms(&old)?) } else { (forms(&old)?, forms(&new)?) };
    let mut given = forms(&assumed)?;
    let mut lines = Vec::new();
    old.iter().chain(&new).chain(&assumed).for_each(|s| compared(s, &mut lines));

    // The conditions of the types: those of what each place is, which one
    // that changes meets on entry and at the end.
    let whole = |n: &Named| {
        let mut w = n.param.map_or(q.result.as_ref(), |i| Some(known[i].0))?;
        for &i in &n.path {
            w = q.shapes.iter().find(|s| s.name == w.base)?.fields.get(i)?;
        }
        Some(w)
    };
    for (p, n) in named.iter().enumerate().filter(|(_, n)| n.part.is_none()) {
        let w = whole(n)?;
        shows &= !w.conds.iter().any(|t| opaque(t));
        for text in w.conds.iter().filter(|t| !opaque(t)) {
            let it = [param("it", type_of(&w.base, &q.shapes)?)];
            let mut r = Reader::new(&hir, &no_field, &TYPES, &it, None, false);
            let said = read(&mut r, text)?;
            let ([of], []) = (r.named.as_slice(), r.sums.as_slice()) else { return None };
            if n.asks != of.asks {
                continue;
            }
            given.push(moved(form_of(&said, 1)?, p));
            let mut own = Vec::new();
            compared(&said, &mut own);
            let at = |l: Linear| Linear { terms: l.terms.iter().map(|t| (p, t.1)).collect(), k: l.k };
            lines.extend(own.into_iter().map(at));
        }
    }
    let at_least = |p: usize, n: i128| Form::One(Ineq { terms: smallvec![(p, -1)], k: Exact::new(-n) });
    let at_most = |p: usize, n: i128| Form::One(Ineq { terms: smallvec![(p, 1)], k: Exact::new(n) });
    given.extend((0..named.len()).filter(|&p| named[p].asks == Asks::Count).map(|p| at_least(p, 0)));

    let ends: Vec<(i128, i128)> = named
        .iter()
        .map(|n| match n.asks {
            Asks::Flag | Asks::Null | Asks::Is(_) => Some((0, 1)),
            Asks::Variant => Some((0, i128::from(u32::MAX))),
            Asks::Count => int_of("Int").map(|(_, lo, hi)| (lo, hi)),
            Asks::Itself => int_of(&whole(n)?.base).map(|(_, lo, hi)| (lo, hi)),
        })
        .collect::<Option<_>>()?;
    let mut facts = Facts::default();
    from.iter().chain(&given).for_each(|f| facts.add(f));
    for (p, &(lo, hi)) in ends.iter().enumerate() {
        facts.add_one(Rc::new(Fact { form: at_least(p, lo), at: BY_TYPE }));
        facts.add_one(Rc::new(Fact { form: at_most(p, hi), at: BY_TYPE }));
    }
    if to.iter().all(|f| facts.prove(f).proved) {
        return if unproved { None } else { Some(Answer::Implied) };
    }
    if !shows {
        return None;
    }

    // A quotient is not a number to choose, nor is which variant or type a
    // value is.
    if named.iter().any(|n| n.part.is_some() || matches!(n.asks, Asks::Variant | Asks::Is(_))) {
        return None;
    }

    // What each place may hold: the numbers it is compared with and their
    // neighbours, zero, and the ends of its type.
    let tried: Vec<Vec<i128>> = ends
        .iter()
        .enumerate()
        .map(|(p, &(lo, hi))| {
            let mut all = vec![0, lo, hi];
            for l in &lines {
                if let Some(&(_, c)) = l.terms.iter().find(|t| t.0 == p) {
                    let c = i128::from(c);
                    let n = (-l.k * c.signum()).div_euclid(c.abs());
                    all.extend([n - 1, n, n + 1]);
                }
            }
            all.retain(|n| lo <= *n && *n <= hi);
            all.sort_unstable();
            all.dedup();
            all
        })
        .collect();
    let mut at = vec![0; tried.len()];
    for _ in 0..MOST_TRIED {
        let values: Vec<i128> = at.iter().zip(&tried).map(|(&i, all)| all[i]).collect();
        if from.iter().chain(&given).all(|f| holds(f, &values)) && !to.iter().all(|f| holds(f, &values)) {
            let show = |(n, v): (&Named, &i128)| {
                let value = match (n.asks, *v == 1) {
                    (Asks::Flag, yes) => yes.to_string(),
                    (Asks::Null, true) => "null".into(),
                    (Asks::Null, false) => "a value".into(),
                    _ => v.to_string(),
                };
                (n.name.clone(), value)
            };
            return Some(Answer::Witness(named.iter().zip(&values).map(show).collect()));
        }
        // The last place changes fastest.
        let p = (0..at.len()).rev().find(|&p| at[p] + 1 < tried[p].len())?;
        at[p] += 1;
        at[p + 1..].fill(0);
    }
    None
}

fn param(name: &str, ty: Ty) -> Param {
    Param { name: name.into(), ty, default: None, inout: false, lazy: false, variadic: false }
}
