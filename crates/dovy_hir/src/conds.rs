// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Conditions on types (chapter 32.2): `type Port = Int where 1 <= it and
//! it <= 65535`. A condition compares `it`, a number, `it.count`, of a list,
//! or `it.byteCount`, of a string, with constants. Such a condition is a set
//! of integers, kept as intervals: what is known about a value is a set
//! too, so a condition is proved when the known set lies inside it, and
//! disproved when the two do not meet.
//!
//! A float is an integer here as well, its rank (`rank`): the floats in
//! order, 0 for both zeros. NaN has none, and meets no bound, so what is
//! known of a float is held by two places (32.9): its rank from above,
//! which `<` and `<=` speak of, and its rank from below, which `>` and `>=`
//! speak of. They are equal for a number. For NaN the first is above every
//! rank and the second below every one.

use std::collections::{BTreeMap, HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};
use smallvec::smallvec;

use crate::check::known::article;
use crate::check::prove::{Exact, Form, Ineq};
use crate::collect::{Cx, Source, is_type_node};
use crate::contracts::Clause;
use crate::within::{self, Bindings, Within, fits};
use crate::{BinOp, FloatTy, FuncDef, FuncId, Ty};

/// The ends of a set that has none: every number a condition names lies
/// strictly between them, so `LEAST` reads as "however small" and `MOST`
/// as "however large", and sums of one stay inside 64 bits, which is what
/// the compiler written in Dovy computes with.
pub(crate) const LEAST: i128 = -(1 << 62);
pub(crate) const MOST: i128 = 1 << 62;

/// Whether a constant is one a set can name.
pub(crate) fn named(n: i128) -> bool {
    LEAST + 1 < n && n < MOST - 1
}

/// A set of integers: closed intervals in order, none touching the next.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Set(pub Vec<(i128, i128)>);

impl Set {
    pub fn all() -> Set {
        Set(vec![(LEAST, MOST)])
    }

    pub fn between(lo: i128, hi: i128) -> Set {
        let (lo, hi) = (lo.max(LEAST), hi.min(MOST));
        Set(if lo <= hi { vec![(lo, hi)] } else { Vec::new() })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn union(&self, other: &Set) -> Set {
        let mut all: Vec<(i128, i128)> = self.0.iter().chain(&other.0).copied().collect();
        all.sort();
        let mut out: Vec<(i128, i128)> = Vec::new();
        for (lo, hi) in all {
            match out.last_mut() {
                Some(last) if lo <= last.1 + 1 => last.1 = last.1.max(hi),
                _ => out.push((lo, hi)),
            }
        }
        Set(out)
    }

    pub fn intersect(&self, other: &Set) -> Set {
        let mut out = Vec::new();
        for &(a, b) in &self.0 {
            for &(c, d) in &other.0 {
                let (lo, hi) = (a.max(c), b.min(d));
                if lo <= hi {
                    out.push((lo, hi));
                }
            }
        }
        out.sort();
        Set(out)
    }

    pub fn complement(&self) -> Set {
        let mut out = Vec::new();
        let mut next = LEAST;
        for &(lo, hi) in &self.0 {
            if next < lo {
                out.push((next, lo - 1));
            }
            next = hi + 1;
        }
        if next <= MOST {
            out.push((next, MOST));
        }
        Set(out)
    }

    /// Whether every number of the set is in `other`.
    pub fn within(&self, other: &Set) -> bool {
        self.intersect(&other.complement()).is_empty()
    }

    /// The least and greatest numbers, when there are any.
    pub fn ends(&self) -> Option<(i128, i128)> {
        Some((self.0.first()?.0, self.0.last()?.1))
    }
}

/// What a condition speaks of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// `it`, an integer.
    It,
    /// `it.count`, of a list.
    Count,
    /// `it.byteCount`, of a string.
    Bytes,
    /// `it`, a float: the numbers are ranks.
    Float,
    /// The fields of `it`, a value: `it.lo <= it.hi`.
    Fields,
}

/// The type a condition is about, as far as reading it depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Base {
    List,
    Str,
    Float(FloatTy),
    Other,
}

/// The rank of `x`, which is not NaN: a float is below another when its
/// rank is, and the next float has the next rank.
pub(crate) fn rank(x: f64) -> i128 {
    let size = i128::from(x.to_bits() & (u64::MAX >> 1));
    if x.is_sign_negative() { -size } else { size }
}

/// The float of the rank `n`, if there is one.
pub(crate) fn of_rank(n: i128) -> Option<f64> {
    let size = u64::try_from(n.unsigned_abs()).ok().filter(|s| *s <= f64::INFINITY.to_bits())?;
    let x = f64::from_bits(size);
    Some(if n < 0 { -x } else { x })
}

/// A condition on a float as it is tested: `it` on the left.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Bounds {
    One(BinOp, f64),
    All(Vec<Bounds>),
    Any(Vec<Bounds>),
}

/// The condition of a type alias.
#[derive(Debug, Clone)]
pub struct Cond {
    /// The alias, as messages name it.
    pub name: String,
    /// The condition as written.
    pub text: String,
    pub subject: Subject,
    pub set: Set,
    /// The condition as the proof procedure takes it (32.9), in the order
    /// written; place 0 is the subject, and of a float the rank from above,
    /// with place 1 the rank from below.
    pub(crate) form: Form,
    /// The condition on a float as it is tested.
    pub(crate) bounds: Option<Bounds>,
    /// The type it is a condition on.
    pub(crate) ty: Ty,
    /// The parts no set of intervals says, `it % 2 == 0`, `it * 2 > 6`, each
    /// over `it` as its one parameter: proved, or checked, like the rest.
    pub(crate) sums: Vec<Clause>,
    /// The conditions that call a predicate, `isOrdered(it)`, each over
    /// `it` as its one parameter: the type is then entered only by a test
    /// the program writes (32.7).
    pub(crate) opaque: Vec<Clause>,
}

impl Cond {
    /// Whether it says something of numbers on its own.
    pub(crate) fn numeric(&self) -> bool {
        self.opaque.is_empty() || !self.sums.is_empty() || self.has_set()
    }

    /// Whether some of it is a set of numbers.
    pub(crate) fn has_set(&self) -> bool {
        !matches!(&self.form, Form::All(parts) if parts.is_empty())
    }
}

/// What a written condition says.
pub(crate) struct Read {
    pub subject: Subject,
    pub set: Set,
    pub form: Form,
    pub bounds: Option<Bounds>,
}

/// What a condition that this stage does not read is told.
pub(crate) const UNREAD: &str = "for now a type's condition compares `it`, a number, `it.count`, of a collection, or \
     `it.byteCount`, of a `String`, or a sum of it with a constant factor, or its `/` or `%` by a constant, with constants, and calls predicates, `isOrdered(it)`, joined by `and`, `or` and `not` (32.16)";

/// What a condition on the fields of a class is told (32.2).
pub(crate) const ON_CLASS: &str = "a condition says something of a value, and a class can change while another name \
     points at it: give the condition to the type of a field, `pub var port: Port`, or write `requires` on the \
     function that needs it (32.2)";

/// What a condition on a float that is not made of bounds is told (32.1).
pub(crate) const NOT_BOUNDS: &str = "a condition on a float compares `it` with constants by `<`, `<=`, `>` and `>=`, joined by `and` and `or`: \
     each is false for NaN, so NaN never meets it (32.1)";

/// The place, among the parameters of an extension, of what it is called on.
pub(crate) const RECEIVER: usize = usize::MAX;

/// Whether the types of the signature of `f` that have a condition are
/// ones that the body a wrap is written into can test: each has it whole,
/// not in a part, on a plain parameter or on the result, and the test calls
/// nothing.
pub(crate) fn wrappable(cx: &Cx, f: FuncId) -> bool {
    let h = &cx.hir;
    let params = &h.funcs[f.0 as usize].params;
    let bounded = |c: &u32| h.conds[*c as usize].opaque.is_empty();
    let parts = |i: usize| h.param_parts.contains_key(&(f, i));
    let plain = |i: usize| !(params[i].inout || params[i].lazy || params[i].variadic);
    !h.ret_parts.contains_key(&f)
        && !parts(RECEIVER)
        && !h.param_conds.contains_key(&(f, RECEIVER))
        && h.ret_conds.get(&f).is_none_or(bounded)
        && (0..params.len()).all(|i| !parts(i) && h.param_conds.get(&(f, i)).is_none_or(|c| plain(i) && bounded(c)))
}

/// `f` is refused, and asks nothing where it is called.
pub(crate) fn asks_nothing(cx: &mut Cx, f: FuncId) {
    cx.hir.param_conds.retain(|k, _| k.0 != f);
    cx.hir.param_parts.retain(|k, _| k.0 != f);
    cx.hir.ret_conds.remove(&f);
    cx.hir.ret_parts.remove(&f);
}

/// `to`, the body of `from` under a name of its own, asks what it asks.
pub(crate) fn asks_too(cx: &mut Cx, from: FuncId, to: FuncId) {
    for i in 0..cx.hir.funcs[from.0 as usize].params.len() {
        if let Some(&c) = cx.hir.param_conds.get(&(from, i)) {
            cx.hir.param_conds.insert((to, i), c);
        }
    }
    if let Some(&c) = cx.hir.ret_conds.get(&from) {
        cx.hir.ret_conds.insert(to, c);
    }
}

/// Whether what meets `a` meets `b`, by what both say.
fn implies(cx: &Cx, a: u32, b: u32) -> bool {
    implied(&cx.hir, a, b)
}

pub(crate) fn implied(hir: &crate::Hir, a: u32, b: u32) -> bool {
    let (x, y) = (&hir.conds[a as usize], &hir.conds[b as usize]);
    let has = |c: &Clause| x.opaque.iter().any(|o| o.text == c.text && o.calls[0].func == c.calls[0].func);
    let says = |c: &Clause| x.sums.iter().any(|o| o.text == c.text);
    a == b || (x.subject == y.subject && x.set.within(&y.set) && y.sums.iter().all(says) && y.opaque.iter().all(has))
}

/// Holds what implements a member of a trait, or replaces a method of a
/// superclass, to the types written there (32.2): a call through the trait
/// checks what the trait says, so no parameter asks for more, and the
/// result gives no less.
pub(crate) fn inherit(cx: &mut Cx) {
    let h = &cx.hir;
    // What each member stands for in `class Ports : Source<Port>`.
    let mut given: Given = HashMap::new();
    let impls = h.adts.iter().flat_map(|a| &a.impls).chain(h.builtin_impls.iter().map(|b| &b.1));
    for i in impls.filter(|i| !i.conds.is_empty()) {
        let of = &h.traits[i.trait_ref.trait_.0 as usize];
        let bound: Bindings = of.generics.iter().copied().zip(i.conds.iter().cloned()).collect();
        for (&f, m) in i.funcs.iter().zip(&of.members).filter(|(f, m)| **f != m.func) {
            given.entry((f, m.func)).or_insert_with(|| bound.clone());
        }
    }
    let none = h.param_conds.is_empty() && h.ret_conds.is_empty() && h.param_parts.is_empty() && h.ret_parts.is_empty();
    if none && given.is_empty() {
        return;
    }
    let stated = crate::contracts::stated(cx);
    let mut done = HashSet::new();
    for f in stated.keys() {
        take(cx, &stated, &given, &mut done, *f);
    }
}

/// What the type parameters of a trait stand for where the first function
/// implements the second, its member.
type Given = HashMap<(FuncId, FuncId), Bindings>;

fn take(cx: &mut Cx, stated: &BTreeMap<FuncId, Vec<FuncId>>, given: &Given, done: &mut HashSet<FuncId>, f: FuncId) {
    if !done.insert(f) {
        return;
    }
    let def = cx.hir.funcs[f.0 as usize].clone();
    // What a lambda becomes where the trait is asked is not in the program.
    let def = FuncDef { name: def.name.trim_start_matches("__Lambda_").to_string(), ..def };
    for &g in stated.get(&f).into_iter().flatten() {
        take(cx, stated, given, done, g);
        // What the compiler writes, as for `by`, has the types it is given.
        if matches!(cx.sources[f.0 as usize], Source::Generated { .. }) {
            for i in 0..def.params.len() {
                if let Some(&c) = cx.hir.param_conds.get(&(g, i)) {
                    cx.hir.param_conds.entry((f, i)).or_insert(c);
                }
            }
            if let Some(&c) = cx.hir.ret_conds.get(&g) {
                cx.hir.ret_conds.entry(f).or_insert(c);
            }
            for i in 0..def.params.len() {
                if let Some(w) = cx.hir.param_parts.get(&(g, i)).cloned() {
                    cx.hir.param_parts.entry((f, i)).or_insert(w);
                }
            }
            if let Some(w) = cx.hir.ret_parts.get(&g).cloned() {
                cx.hir.ret_parts.entry(f).or_insert(w);
            }
        }
        // Through `Source<Int>`, which `Ports` is too, a member takes any
        // `Int`: a condition that a type argument has is one of what the
        // members give, and is asked after what they say themselves.
        let mut ways = vec![Vec::new()];
        ways.extend(given.get(&(f, g)).cloned());
        for bound in &ways {
            hold_to(cx, &def, f, g, bound);
        }
    }
}

/// Holds `f` to what `g`, which it implements or replaces, says of its
/// types, where the type parameters stand for `bound`.
fn hold_to(cx: &mut Cx, def: &FuncDef, f: FuncId, g: FuncId, bound: &Bindings) {
    let shown = |cx: &Cx, c: u32| cx.hir.conds[c as usize].name.clone();
    let up = cx.hir.funcs[g.0 as usize].name.clone();
    let params: Vec<Within> = cx.hir.funcs[g.0 as usize]
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| within::with(&cx.hir, p.ty, &cx.hir.param_whole(g, i), bound))
        .collect();
    let ret = {
        let h = &cx.hir;
        let own = h.ret_conds.get(&g).copied();
        let whole = Within { own, ..h.ret_parts.get(&g).cloned().unwrap_or_default() };
        within::with(h, h.funcs[g.0 as usize].ret, &whole, bound)
    };
    {
        take_parts(cx, def, f, g, &params, &ret);
        for (i, p) in def.params.iter().enumerate() {
            let own = cx.hir.param_conds.get(&(f, i)).copied();
            let said = params.get(i).and_then(|w| w.own);
            let (what, help) = match (own, said) {
                (Some(a), Some(b)) if a == b || (!p.inout && implies(cx, b, a)) => continue,
                (None, None) => continue,
                (None, Some(_)) if !p.inout => continue,
                (Some(a), _) => {
                    let a = shown(cx, a);
                    let what =
                        format!("`{}` takes {} `{a}` as `{}`, and `{up}` does not", def.name, article(&a), p.name);
                    let help = match said {
                        Some(b) => format!("write `{}`, as `{up}` does", shown(cx, b)),
                        None => format!("take the type without the condition, or write `{a}` in `{up}` too"),
                    };
                    (what, help)
                }
                (None, Some(b)) => {
                    let b = shown(cx, b);
                    let what = format!("`{}` could leave in `{}` what is not {} `{b}`", def.name, p.name, article(&b));
                    (what, format!("write `{b}`, as `{up}` does"))
                }
            };
            cx.error(def.span.file, def.span.range, what, Some(help));
        }
        let Some(b) = ret.own else { return };
        match cx.hir.ret_conds.get(&f).copied() {
            Some(a) if implies(cx, a, b) => {}
            // A result that is not written is that of what is implemented.
            None if infers_result(cx, f) => {
                cx.hir.ret_conds.insert(f, b);
            }
            _ => {
                let b = shown(cx, b);
                let what = format!("`{up}` gives {} `{b}`, and `{}` does not say that it does", article(&b), def.name);
                cx.error(def.span.file, def.span.range, what, Some(format!("write `{b}` as the type it gives")));
            }
        }
    }
}

/// The same for the parts of the types: `List<Port>`.
fn take_parts(cx: &mut Cx, def: &FuncDef, f: FuncId, g: FuncId, params: &[Within], ret: &Within) {
    let up = cx.hir.funcs[g.0 as usize].name.clone();
    for (i, p) in def.params.iter().enumerate() {
        let own = cx.hir.param_parts.get(&(f, i)).cloned().unwrap_or_default();
        let said = params.get(i).map(Within::without_own).unwrap_or_default();
        if fits(&cx.hir, p.ty, &said, &own) && (!p.inout || fits(&cx.hir, p.ty, &own, &said)) {
            continue;
        }
        let (a, b) = (crate::within::show(cx, p.ty, &own), crate::within::show(cx, p.ty, &said));
        let what = format!("`{}` takes a `{a}` as `{}`, and `{up}` takes a `{b}`", def.name, p.name);
        cx.error(def.span.file, def.span.range, what, Some(format!("write `{b}`, as `{up}` does")));
    }
    let said = ret.without_own();
    let own = cx.hir.ret_parts.get(&f).cloned();
    if own.is_none() && infers_result(cx, f) {
        if !said.parts.is_empty() {
            cx.hir.ret_parts.insert(f, said);
        }
        return;
    }
    let own = own.unwrap_or_default();
    if !fits(&cx.hir, def.ret, &own, &said) {
        let (a, b) = (crate::within::show(cx, def.ret, &own), crate::within::show(cx, def.ret, &said));
        let what = format!("`{}` gives a `{a}`, and `{up}` gives a `{b}`", def.name);
        cx.error(def.span.file, def.span.range, what, Some(format!("write `{b}` as the type it gives")));
    }
}

/// Whether `f` is a function with a body that does not write what it gives.
fn infers_result(cx: &Cx, f: FuncId) -> bool {
    match &cx.sources[f.0 as usize] {
        Source::Fun { node, .. } => {
            !node.children().any(|n| n.kind() == RET_TYPE || (node.kind() == PROPERTY && is_type_node(n.kind())))
        }
        _ => false,
    }
}

/// What a type with a condition is told where this stage does not check it.
pub(crate) const UNCHECKED: &str = "for now a type with a condition is not checked as a type argument of a \
    call that cannot check it or of a trait delegated with `by`, in `main` or a function called from outside, \
    or, unless it compares an integer with constants, beside `|` in a pattern or inside the pattern of an \
    `is` (32.16)";

/// Whether the fields of the type are kept in the columns of a `@Soa`,
/// public lists where any code can write an element (32.2).
pub(crate) fn columns(decl: &SyntaxNode) -> bool {
    decl.children()
        .filter(|n| n.kind() == ANNOTATION)
        .any(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Soa"))
}

/// The type `ty`, as written, with the type its alias stands for, for what
/// is generated from the text of a declaration: a column, a query, a copy
/// from one type to another. An alias with type parameters is left.
pub(crate) fn unaliased(files: &[dovy_syntax::Parse], ty: &str) -> String {
    let mut out = ty.trim().to_string();
    for _ in 0..8 {
        let base = out.trim_end_matches('?').trim();
        let named = |d: &SyntaxNode| {
            d.kind() == TYPE_ALIAS
                && d.children().all(|n| n.kind() != TYPE_PARAMS)
                && d.children().any(|n| n.kind() == NAME && n.text() == base)
        };
        let Some(alias) = files.iter().find_map(|f| f.tree().decls().find(named)) else { break };
        let Some(t) = alias.children().find(|n| crate::collect::is_type_node(n.kind())) else { break };
        let (t, nullable) = (t.text().to_string().trim().to_string(), out.ends_with('?'));
        out = if nullable && !t.ends_with('?') { format!("{t}?") } else { t };
    }
    out
}

/// What the condition `node`, on a type `base`, says.
pub(crate) fn read(node: &SyntaxNode, base: Base) -> Result<Read, TextRange> {
    if let Base::Float(ty) = base {
        let (set, form, bounds) = bounds_of(node, ty)?;
        return Ok(Read { subject: Subject::Float, set, form, bounds: Some(bounds) });
    }
    let mut subject = None;
    let (set, form) = set_of(node, base, &mut subject)?;
    Ok(Read { subject: subject.ok_or(node.text_range())?, set, form, bounds: None })
}

/// The parts of a condition that must all hold, in the order written.
pub(crate) fn each_part(node: &SyntaxNode) -> Vec<SyntaxNode> {
    match (node.kind(), parts(node)) {
        (PAREN_EXPR, _) if let Some(inner) = node.children().next() => each_part(&inner),
        (BIN_EXPR, Some((l, AND_KW, r, _))) => each_part(&l).into_iter().chain(each_part(&r)).collect(),
        _ => vec![node.clone()],
    }
}

/// `c * place <= n`.
fn line(place: usize, c: i64, n: i128) -> Form {
    Form::One(Ineq { terms: smallvec![(place, c)], k: Exact::new(n) })
}

/// `place <= n`, and `n <= place`.
pub(crate) fn at_most(place: usize, n: i128) -> Form {
    line(place, 1, n)
}

pub(crate) fn at_least(place: usize, n: i128) -> Form {
    line(place, -1, -n)
}

/// A condition given as text, on the type `base` as it is written, or
/// `None` when this stage does not read it.
pub fn written(text: &str, base: &str) -> Option<(Subject, Set)> {
    let tree = dovy_syntax::parse(&format!("type T = Int where {text}\n")).syntax();
    let clause = tree.descendants().find(|n| n.kind() == WHERE_CLAUSE)?;
    let base = match base {
        "String" => Base::Str,
        "f64" => Base::Float(FloatTy::F64),
        "f32" => Base::Float(FloatTy::F32),
        _ if ["List <", "Map <", "Set <"].iter().any(|t| base.starts_with(t)) => Base::List,
        _ => Base::Other,
    };
    read(&clause.children().next()?, base).ok().map(|r| (r.subject, r.set))
}

/// Every rank, those of the infinities too.
pub fn ranks() -> Set {
    let most = rank(f64::INFINITY);
    Set(vec![(-most, most)])
}

/// The type a condition on `t` is read for; `list` is whether it is a list.
pub(crate) fn base_of(t: Ty, list: bool) -> Base {
    match t {
        Ty::Str => Base::Str,
        Ty::Float(f) => Base::Float(f),
        _ if list => Base::List,
        _ => Base::Other,
    }
}

/// The operator and the sides of a `BIN_EXPR`: the last token is the
/// operator, and `not in` has `not` before it.
fn parts(node: &SyntaxNode) -> Option<(SyntaxNode, dovy_syntax::SyntaxKind, SyntaxNode, bool)> {
    let ops: Vec<_> = node
        .children_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| !t.kind().is_trivia())
        .map(|t| t.kind())
        .collect();
    let mut sides = node.children();
    Some((sides.next()?, *ops.last()?, sides.next()?, ops.contains(&NOT_KW)))
}

/// `5 > it` as `it < 5`.
pub(crate) fn turned(op: dovy_syntax::SyntaxKind) -> dovy_syntax::SyntaxKind {
    match op {
        LT => GT,
        LTEQ => GTEQ,
        GT => LT,
        GTEQ => LTEQ,
        other => other,
    }
}

/// A condition on a float: the ranks that meet it, its form over the rank
/// from above and the rank from below, and the test. It has no `not`, no
/// `==` and no `!=`, which NaN could meet.
fn bounds_of(node: &SyntaxNode, ty: FloatTy) -> Result<(Set, Form, Bounds), TextRange> {
    let fail = Err(node.text_range());
    match node.kind() {
        PAREN_EXPR => node.children().next().map_or(fail, |inner| bounds_of(&inner, ty)),
        BIN_EXPR => {
            let Some((l, op, r, _)) = parts(node) else { return fail };
            if matches!(op, AND_KW | OR_KW) {
                let ((a, f, x), (b, g, y)) = (bounds_of(&l, ty)?, bounds_of(&r, ty)?);
                return Ok(match op {
                    AND_KW => (a.intersect(&b), Form::All(vec![f, g]), Bounds::All(vec![x, y])),
                    _ => (a.union(&b), Form::Any(vec![f, g]), Bounds::Any(vec![x, y])),
                });
            }
            let (n, op, it) = match (float(&l, ty), float(&r, ty)) {
                (None, Some(n)) => (n, op, l),
                (Some(n), None) => (n, turned(op), r),
                _ => return fail,
            };
            if !is_it(&it) {
                return Err(it.text_range());
            }
            let (k, most) = (rank(n), rank(f64::INFINITY));
            let up_to = |k: i128| (Set(vec![(-most, k)]), at_most(0, k));
            let from = |k: i128| (Set(vec![(k, most)]), at_least(1, k));
            let ((set, form), op) = match op {
                LT => (up_to(k - 1), BinOp::Lt),
                LTEQ => (up_to(k), BinOp::Le),
                GT => (from(k + 1), BinOp::Gt),
                GTEQ => (from(k), BinOp::Ge),
                _ => return fail,
            };
            Ok((set, form, Bounds::One(op, n)))
        }
        _ => fail,
    }
}

/// `it`, in parentheses or not.
fn is_it(node: &SyntaxNode) -> bool {
    match node.kind() {
        PATH_EXPR => node.text() == "it",
        PAREN_EXPR => node.children().next().is_some_and(|n| is_it(&n)),
        _ => false,
    }
}

/// A float constant of the type `ty`: a literal, with its sign, as the
/// program computes it.
pub(crate) fn float(e: &SyntaxNode, ty: FloatTy) -> Option<f64> {
    let (neg, lit) = signed(e)?;
    let v = match lit.first_token().filter(|t| t.kind() == FLOAT_NUMBER) {
        Some(tok) => tok.text().replace('_', "").parse::<f64>().ok()?,
        None => i64::try_from(whole(&lit)?).ok()? as f64,
    };
    let v = ty.round(if neg { -v } else { v });
    v.is_finite().then_some(v)
}

fn set_of(node: &SyntaxNode, base: Base, subject: &mut Option<Subject>) -> Result<(Set, Form), TextRange> {
    let fail = Err(node.text_range());
    match node.kind() {
        PAREN_EXPR => match node.children().next() {
            Some(inner) => set_of(&inner, base, subject),
            None => fail,
        },
        PREFIX_EXPR if node.first_token().is_some_and(|t| t.kind() == NOT_KW) => match node.children().next() {
            Some(inner) => {
                let (set, form) = set_of(&inner, base, subject)?;
                Ok((set.complement(), form.contrary()))
            }
            None => fail,
        },
        // `it.isEmpty` is `it.count == 0`, or `it.byteCount == 0`.
        FIELD_EXPR if matches!(member(node).as_str(), "isEmpty" | "isNotEmpty") => {
            names(node, base, subject)?;
            let none = (Set::between(0, 0), Form::All(vec![at_most(0, 0), at_least(0, 0)]));
            Ok(if member(node) == "isEmpty" { none } else { (Set::between(1, MOST), at_least(0, 1)) })
        }
        BIN_EXPR => {
            let Some((l, op, r, negated)) = parts(node) else { return fail };
            match op {
                AND_KW => {
                    let ((a, f), (b, g)) = (set_of(&l, base, subject)?, set_of(&r, base, subject)?);
                    Ok((a.intersect(&b), Form::All(vec![f, g])))
                }
                OR_KW => {
                    let ((a, f), (b, g)) = (set_of(&l, base, subject)?, set_of(&r, base, subject)?);
                    Ok((a.union(&b), Form::Any(vec![f, g])))
                }
                IN_KW => {
                    names(&l, base, subject)?;
                    let (lo, hi) = in_range(&r).ok_or(r.text_range())?;
                    let (set, form) = (Set::between(lo, hi), Form::All(vec![at_least(0, lo), at_most(0, hi)]));
                    Ok(if negated { (set.complement(), form.contrary()) } else { (set, form) })
                }
                LT | LTEQ | GT | GTEQ | EQ2 | NEQ => {
                    // `it < 5`, or `5 > it` turned around.
                    let (n, op) = match (number(&l), number(&r)) {
                        (None, Some(n)) => {
                            names(&l, base, subject)?;
                            (n, op)
                        }
                        (Some(n), None) => {
                            names(&r, base, subject)?;
                            (n, turned(op))
                        }
                        _ => return fail,
                    };
                    Ok(match op {
                        LT => (Set::between(LEAST, n - 1), at_most(0, n - 1)),
                        LTEQ => (Set::between(LEAST, n), at_most(0, n)),
                        GT => (Set::between(n + 1, MOST), at_least(0, n + 1)),
                        GTEQ => (Set::between(n, MOST), at_least(0, n)),
                        EQ2 => (Set::between(n, n), Form::All(vec![at_most(0, n), at_least(0, n)])),
                        _ => (Set::between(n, n).complement(), Form::Any(vec![at_most(0, n - 1), at_least(0, n + 1)])),
                    })
                }
                _ => fail,
            }
        }
        _ => fail,
    }
}

/// The least and greatest number of `a..b` or `a..<b` between two constants.
fn in_range(node: &SyntaxNode) -> Option<(i128, i128)> {
    if node.kind() != RANGE_EXPR {
        return None;
    }
    let mut ends = node.children();
    let (lo, hi) = (number(&ends.next()?)?, number(&ends.next()?)?);
    let open = node.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == DOT2_LT);
    Some((lo, if open { hi - 1 } else { hi }))
}

/// `it`, or its count: every part of a condition names the same one.
fn names(node: &SyntaxNode, base: Base, subject: &mut Option<Subject>) -> Result<(), TextRange> {
    let found = match node.kind() {
        PAREN_EXPR => {
            return node.children().next().map_or(Err(node.text_range()), |n| names(&n, base, subject));
        }
        PATH_EXPR if is_it(node) => Subject::It,
        FIELD_EXPR if node.children().next().is_some_and(|b| b.kind() == PATH_EXPR && is_it(&b)) => {
            match (member(node).as_str(), base) {
                ("count", _) | ("isEmpty" | "isNotEmpty", Base::List) => Subject::Count,
                ("byteCount", _) | ("isEmpty" | "isNotEmpty", Base::Str) => Subject::Bytes,
                _ => return Err(node.text_range()),
            }
        }
        _ => return Err(node.text_range()),
    };
    match *subject {
        Some(s) if s != found => Err(node.text_range()),
        _ => {
            *subject = Some(found);
            Ok(())
        }
    }
}

/// The member a `FIELD_EXPR` reads.
fn member(node: &SyntaxNode) -> String {
    node.children().nth(1).filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).unwrap_or_default()
}

/// The literal `e` is, and whether it is negated.
fn signed(e: &SyntaxNode) -> Option<(bool, SyntaxNode)> {
    match e.kind() {
        LITERAL => Some((false, e.clone())),
        PREFIX_EXPR if e.first_token().is_some_and(|t| t.kind() == MINUS) => {
            Some((true, e.children().find(|n| n.kind() == LITERAL)?))
        }
        PAREN_EXPR => signed(&e.children().next()?),
        _ => None,
    }
}

/// The number an integer literal writes.
fn whole(lit: &SyntaxNode) -> Option<i128> {
    let tok = lit.first_token().filter(|t| t.kind() == INT_NUMBER)?;
    let text = tok.text().replace('_', "");
    let v = match text.get(..2) {
        Some("0x") => u128::from_str_radix(&text[2..], 16),
        Some("0b") => u128::from_str_radix(&text[2..], 2),
        Some("0o") => u128::from_str_radix(&text[2..], 8),
        _ => text.parse::<u128>(),
    };
    i128::try_from(v.ok()?).ok()
}

/// An integer constant: a literal, with its sign.
pub(crate) fn number(e: &SyntaxNode) -> Option<i128> {
    let (neg, lit) = signed(e)?;
    let v = whole(&lit)?;
    Some(if neg { -v } else { v }).filter(|n| named(*n))
}

/// `text` on one line.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_are_in_the_order_of_floats() {
        let all = [f64::NEG_INFINITY, -1.5, -5e-324, 0.0, 5e-324, 0.1, 0.1f64.next_up(), 2.0, f64::MAX, f64::INFINITY];
        assert!(all.windows(2).all(|w| rank(w[0]) < rank(w[1])));
        assert_eq!((rank(-0.0), rank(0.0)), (0, 0));
        assert_eq!(rank(0.1f64.next_up()), rank(0.1) + 1);
        assert_eq!(rank(-(0.1f64.next_up())), rank(-0.1) - 1);
        assert!(all.iter().all(|x| of_rank(rank(*x)) == Some(*x)));
        assert_eq!(of_rank(rank(f64::INFINITY) + 1), None);
    }

    #[test]
    fn a_condition_on_a_float_is_made_of_bounds() {
        let read = |text: &str| written(text, "f64").map(|(_, set)| set.0);
        let most = rank(f64::INFINITY);
        assert_eq!(read("0 <= it and it < 1.0"), Some(vec![(0, rank(1.0) - 1)]));
        assert_eq!(read("-2.5 > it or (it) > 1"), Some(vec![(-most, rank(-2.5) - 1), (rank(1.0) + 1, most)]));
        for refused in
            ["not (it > 1.0)", "it == 1.0", "it != 0.0", "it in 0.0..1.0", "it < it", "it * 2.0 < 1.0", "it < 1e999"]
        {
            assert_eq!(read(refused), None, "{refused}");
        }
        assert_eq!(written("it <= 0.1", "f32").unwrap().1.0, vec![(-most, rank(f64::from(0.1f32)))]);
    }

    #[test]
    fn a_condition_on_a_string_speaks_of_its_bytes() {
        assert_eq!(written("it.byteCount in 1..9", "String"), Some((Subject::Bytes, Set::between(1, 9))));
        assert_eq!(written("not it.isEmpty", "String").map(|r| r.0), Some(Subject::Bytes));
        assert_eq!(written("it.isNotEmpty", "List <Int>"), Some((Subject::Count, Set::between(1, MOST))));
        assert_eq!(written("it.isEmpty", "Name"), None);
    }

    #[test]
    fn sets_join_meet_and_turn_over() {
        let port = Set::between(1, 65535);
        assert!(Set::between(80, 80).within(&port));
        assert!(!Set::between(0, 80).within(&port));
        assert!(Set::between(-5, 0).intersect(&port).is_empty());
        let not_zero = Set::between(0, 0).complement();
        assert_eq!(not_zero.0, vec![(LEAST, -1), (1, MOST)]);
        assert_eq!(not_zero.complement(), Set::between(0, 0));
        assert_eq!(Set::between(1, 3).union(&Set::between(4, 9)), Set::between(1, 9));
        assert_eq!(Set::between(1, 3).union(&Set::between(5, 9)).0.len(), 2);
        assert_eq!(Set::all().complement(), Set::default());
        assert_eq!(port.ends(), Some((1, 65535)));
    }
}
