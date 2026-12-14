// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Exhaustiveness of `match`, by the usefulness algorithm (Maranget,
//! "Warnings for pattern matching", 2007): a `match` is exhaustive when a
//! wildcard is not useful after its arms. The search returns a witness, a
//! value no arm matches, which the error message shows.

use crate::{AdtKind, Body, Hir, Lit, PatId, PatKind, Ty};

/// A pattern reduced to what exhaustiveness needs.
#[derive(Debug, Clone)]
enum P {
    Wild,
    /// Constructor `index` of the type (a variant, `false`/`true`, or the
    /// only constructor of a value), with its fields.
    Ctor(usize, Vec<P>),
    Or(Vec<P>),
    /// A literal of a type with too many values to list (a string, a
    /// float): covers some of them, never all.
    Some,
    /// The integers or characters from the first to the second, both
    /// included.
    Range(i128, i128),
    /// A list pattern: elements from the front, from the back, and whether
    /// a `...` lets the list be longer.
    List(Vec<P>, Vec<P>, bool),
}

#[derive(Debug, Clone)]
enum W {
    Wild,
    /// An integer or a character, by its number.
    Num(i128),
    Ctor(usize, Vec<W>),
    /// A list of these elements; `true` when it may also be longer.
    List(Vec<W>, bool),
}

/// `None` when the patterns cover every value of `ty`; otherwise the
/// missing case, shown, or `Some(None)` when it is "any other value".
pub(crate) fn missing(hir: &mut Hir, body: &Body, ty: Ty, rows: &[PatId]) -> Option<Option<String>> {
    let rows: Vec<Vec<P>> = rows.iter().map(|p| vec![reduce(hir, body, *p)]).collect();
    let w = search(hir, rows, &[ty])?;
    Some(match &w[0] {
        W::Wild => None,
        w => Some(show(hir, ty, w)),
    })
}

fn reduce(hir: &Hir, body: &Body, id: PatId) -> P {
    let pat = body.pat(id);
    match &pat.kind {
        PatKind::Wild | PatKind::Bind(_) => P::Wild,
        PatKind::Lit(Lit::Bool(b)) => P::Ctor(usize::from(*b), Vec::new()),
        PatKind::Lit(Lit::Unit) => P::Wild,
        PatKind::Lit(Lit::Int(v)) => P::Range(*v, *v),
        PatKind::Lit(Lit::Char(c)) => P::Range(*c as i128, *c as i128),
        PatKind::Range { lo, hi, inclusive } => {
            let num = |l: &Lit| match l {
                Lit::Int(v) => Some(*v),
                Lit::Char(c) => Some(*c as i128),
                _ => None,
            };
            match (num(lo), num(hi)) {
                (Some(lo), Some(hi)) => P::Range(lo, if *inclusive { hi } else { hi - 1 }),
                _ => P::Some,
            }
        }
        PatKind::Lit(_) => P::Some,
        PatKind::Variant { adt, variant, fields } => {
            let n = hir.adt(*adt).variants[*variant].fields.len();
            P::Ctor(*variant, spread(hir, body, n, fields))
        }
        PatKind::Fields { adt, fields } => {
            let n = match hir.array_len(pat.ty) {
                Some(n) => n,
                None => hir.adt(*adt).fields.len(),
            };
            P::Ctor(0, spread(hir, body, n, fields))
        }
        PatKind::Or(alts) => P::Or(alts.iter().map(|a| reduce(hir, body, *a)).collect()),
        PatKind::Null => P::Ctor(0, Vec::new()),
        PatKind::Some(p) => P::Ctor(1, vec![reduce(hir, body, *p)]),
        // Refutable, unless the value is always one (which is warned).
        PatKind::Type { target, .. } if *target == pat.ty => P::Wild,
        PatKind::Type { .. } => P::Some,
        PatKind::List { before, after, rest, .. } => P::List(
            before.iter().map(|p| reduce(hir, body, *p)).collect(),
            after.iter().map(|p| reduce(hir, body, *p)).collect(),
            *rest,
        ),
    }
}

/// The element type of a `List`.
fn list_elem(hir: &Hir, ty: Ty) -> Option<Ty> {
    match hir.adt_of(ty) {
        Some((a, args)) if Some(a) == hir.list => args.first().copied(),
        _ => None,
    }
}

/// The lengths worth telling apart: each up to the longest a pattern
/// names, and one more, which stands for every longer list.
fn longest(rows: &[Vec<P>], q: Option<&P>) -> usize {
    rows.iter()
        .map(|r| &r[0])
        .chain(q)
        .map(|p| match p {
            P::List(b, a, _) => b.len() + a.len(),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

/// A list pattern as one of exactly `k` elements; `None` when it never
/// matches that length. `open` is the length standing for longer lists.
fn list_row(head: &P, k: usize, open: usize) -> Option<Vec<P>> {
    match head {
        P::Wild => Some(vec![P::Wild; k]),
        P::List(b, _, false) => (b.len() == k && k != open).then(|| b.clone()),
        P::List(b, a, true) if b.len() + a.len() <= k => {
            Some(b.iter().cloned().chain(vec![P::Wild; k - b.len() - a.len()]).chain(a.iter().cloned()).collect())
        }
        _ => None,
    }
}

fn list_rows(rows: &[Vec<P>], k: usize, open: usize) -> Vec<Vec<P>> {
    rows.iter()
        .filter_map(|r| Some(list_row(&r[0], k, open)?.into_iter().chain(r[1..].iter().cloned()).collect()))
        .collect()
}

fn spread(hir: &Hir, body: &Body, n: usize, fields: &[(usize, PatId)]) -> Vec<P> {
    let mut out = vec![P::Wild; n];
    for (i, p) in fields {
        if *i < n {
            out[*i] = reduce(hir, body, *p);
        }
    }
    out
}

/// The constructors of `ty` with their field types, when they can be listed.
fn ctors(hir: &mut Hir, ty: Ty) -> Option<Vec<Vec<Ty>>> {
    match ty {
        Ty::Bool => Some(vec![vec![], vec![]]),
        Ty::Unit => Some(vec![vec![]]),
        Ty::Nullable(_) => Some(vec![vec![], vec![hir.inner(ty).unwrap()]]),
        Ty::Adt(_) | Ty::App(_) => {
            let (id, args) = hir.adt_of(ty).unwrap();
            if let Some(n) = hir.array_len(ty) {
                return Some(vec![vec![args[0]; n]]);
            }
            let subst = hir.adt_subst(ty);
            let def = hir.adt(id);
            let raw: Vec<Vec<Ty>> = match def.kind {
                AdtKind::Enum => def.variants.iter().map(|v| v.fields.iter().map(|f| f.ty).collect()).collect(),
                // A class pattern names its header fields; the others are
                // always `_` in it (8.2).
                AdtKind::Value | AdtKind::Class => vec![def.fields.iter().map(|f| f.ty).collect()],
            };
            Some(raw.into_iter().map(|v| v.into_iter().map(|t| hir.subst(t, &subst)).collect()).collect())
        }
        _ => None,
    }
}

/// The values of an integer or character type, as ranges of numbers.
fn domain(ty: Ty) -> Option<Vec<(i128, i128)>> {
    match ty {
        Ty::Int(t) => Some(vec![(t.min(), t.max())]),
        // The surrogates are not characters.
        Ty::Char => Some(vec![(0, 0xD7FF), (0xE000, 0x10FFFF)]),
        _ => None,
    }
}

/// `dom` cut where a range at the head of a row (or `extra`) starts or
/// ends, so each piece is wholly inside or wholly outside every range.
fn pieces(rows: &[Vec<P>], extra: Option<(i128, i128)>, dom: &[(i128, i128)]) -> Vec<(i128, i128)> {
    let mut cuts: Vec<i128> = Vec::new();
    let heads = rows.iter().filter_map(|r| match r[0] {
        P::Range(a, b) => Some((a, b)),
        _ => None,
    });
    for (a, b) in heads.chain(extra) {
        cuts.push(a);
        cuts.push(b.saturating_add(1));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for &(lo, hi) in dom {
        let mut start = lo;
        for &c in cuts.iter().filter(|c| **c > lo && **c <= hi) {
            out.push((start, c - 1));
            start = c;
        }
        out.push((start, hi));
    }
    out
}

/// The rows that match every number of the piece `lo..hi`, without their head.
fn covering(rows: &[Vec<P>], (lo, hi): (i128, i128)) -> Vec<Vec<P>> {
    rows.iter()
        .filter(|r| match r[0] {
            P::Wild => true,
            P::Range(a, b) => a <= lo && hi <= b,
            _ => false,
        })
        .map(|r| r[1..].to_vec())
        .collect()
}

/// Rows with an `|` at their head become one row per alternative.
fn expand(rows: Vec<Vec<P>>) -> Vec<Vec<P>> {
    let mut out = Vec::new();
    for row in rows {
        match &row[0] {
            P::Or(alts) => {
                let alts = alts.clone();
                for a in alts {
                    let mut r = row.clone();
                    r[0] = a;
                    out.extend(expand(vec![r]));
                }
            }
            _ => out.push(row),
        }
    }
    out
}

/// A list of values, one per type in `tys`, that no row matches.
fn search(hir: &mut Hir, rows: Vec<Vec<P>>, tys: &[Ty]) -> Option<Vec<W>> {
    let Some((&ty, rest_tys)) = tys.split_first() else {
        return rows.is_empty().then(Vec::new);
    };
    let rows = expand(rows);
    let default =
        || -> Vec<Vec<P>> { rows.iter().filter(|r| matches!(r[0], P::Wild)).map(|r| r[1..].to_vec()).collect() };
    if matches!(ty, Ty::Error | Ty::Never) {
        // Already reported, or no values: every head matches.
        let all = rows.iter().map(|r| r[1..].to_vec()).collect();
        return search(hir, all, rest_tys).map(|w| prepend(W::Wild, w));
    }
    if let Some(dom) = domain(ty) {
        if !rows.iter().any(|r| matches!(r[0], P::Range(..))) {
            return search(hir, default(), rest_tys).map(|w| prepend(W::Wild, w));
        }
        for piece in pieces(&rows, None, &dom) {
            if let Some(w) = search(hir, covering(&rows, piece), rest_tys) {
                // The number nearest zero reads best.
                let n = if piece.0 <= 0 && 0 <= piece.1 {
                    0
                } else if piece.1 < 0 {
                    piece.1
                } else {
                    piece.0
                };
                return Some(prepend(W::Num(n), w));
            }
        }
        return None;
    }
    if let Some(elem) = list_elem(hir, ty)
        && rows.iter().any(|r| matches!(r[0], P::List(..)))
    {
        let open = longest(&rows, None) + 1;
        for k in 0..=open {
            let tys: Vec<Ty> = std::iter::repeat_n(elem, k).chain(rest_tys.iter().copied()).collect();
            if let Some(mut w) = search(hir, list_rows(&rows, k, open), &tys) {
                let rest = w.split_off(k);
                return Some(prepend(W::List(w, k == open), rest));
            }
        }
        return None;
    }
    let Some(cs) = ctors(hir, ty) else {
        return search(hir, default(), rest_tys).map(|w| prepend(W::Wild, w));
    };
    let used: Vec<usize> =
        (0..cs.len()).filter(|c| rows.iter().any(|r| matches!(&r[0], P::Ctor(i, _) if i == c))).collect();
    if used.len() < cs.len()
        && let Some(w) = search(hir, default(), rest_tys)
    {
        let c = (0..cs.len()).find(|c| !used.contains(c)).unwrap();
        return Some(prepend(W::Ctor(c, vec![W::Wild; cs[c].len()]), w));
    }
    // The constructors no row names are covered by the wildcard rows.
    for c in used {
        let arity = cs[c].len();
        let spec: Vec<Vec<P>> = rows
            .iter()
            .filter_map(|r| {
                let head: Vec<P> = match &r[0] {
                    P::Ctor(i, subs) if *i == c => subs.clone(),
                    P::Wild => vec![P::Wild; arity],
                    _ => return None,
                };
                Some(head.into_iter().chain(r[1..].iter().cloned()).collect())
            })
            .collect();
        let sub_tys: Vec<Ty> = cs[c].iter().copied().chain(rest_tys.iter().copied()).collect();
        if let Some(mut w) = search(hir, spec, &sub_tys) {
            let rest = w.split_off(arity);
            return Some(prepend(W::Ctor(c, w), rest));
        }
    }
    None
}

/// Whether the arm `pat` can match a value that none of `rows`, the
/// unguarded arms before it, matches. An arm that cannot is an error
/// (chapter 8.2).
pub(crate) fn reachable(hir: &mut Hir, body: &Body, ty: Ty, rows: &[PatId], pat: PatId) -> bool {
    let rows: Vec<Vec<P>> = rows.iter().map(|p| vec![reduce(hir, body, *p)]).collect();
    useful(hir, rows, vec![reduce(hir, body, pat)], &[ty])
}

fn useful(hir: &mut Hir, rows: Vec<Vec<P>>, q: Vec<P>, tys: &[Ty]) -> bool {
    let Some((&ty, rest_tys)) = tys.split_first() else {
        return rows.is_empty();
    };
    if let P::Or(alts) = &q[0] {
        return alts.clone().into_iter().any(|a| {
            let mut q = q.clone();
            q[0] = a;
            useful(hir, rows.clone(), q, tys)
        });
    }
    let rows = expand(rows);
    let tail = |r: &Vec<P>| r[1..].to_vec();
    let default: Vec<Vec<P>> = rows.iter().filter(|r| matches!(r[0], P::Wild)).map(tail).collect();
    if matches!(ty, Ty::Error | Ty::Never) {
        return useful(hir, rows.iter().map(tail).collect(), q[1..].to_vec(), rest_tys);
    }
    if let Some(dom) = domain(ty) {
        let within = match q[0] {
            P::Range(a, b) => Some((a, b)),
            _ => None,
        };
        return pieces(&rows, within, &dom)
            .into_iter()
            .filter(|p| within.is_none_or(|(a, b)| a <= p.0 && p.1 <= b))
            .any(|p| useful(hir, covering(&rows, p), q[1..].to_vec(), rest_tys));
    }
    if let Some(elem) = list_elem(hir, ty)
        && (matches!(q[0], P::List(..)) || rows.iter().any(|r| matches!(r[0], P::List(..))))
    {
        let open = longest(&rows, Some(&q[0])) + 1;
        return (0..=open).any(|k| {
            let Some(head) = list_row(&q[0], k, open) else { return false };
            let q: Vec<P> = head.into_iter().chain(q[1..].iter().cloned()).collect();
            let tys: Vec<Ty> = std::iter::repeat_n(elem, k).chain(rest_tys.iter().copied()).collect();
            useful(hir, list_rows(&rows, k, open), q, &tys)
        });
    }
    let cs = ctors(hir, ty);
    let specialize = |rows: &[Vec<P>], c: usize, arity: usize| -> Vec<Vec<P>> {
        rows.iter()
            .filter_map(|r| {
                let head: Vec<P> = match &r[0] {
                    P::Ctor(i, subs) if *i == c => subs.clone(),
                    P::Wild => vec![P::Wild; arity],
                    _ => return None,
                };
                Some(head.into_iter().chain(r[1..].iter().cloned()).collect())
            })
            .collect()
    };
    match (&q[0], cs) {
        (P::Ctor(c, subs), Some(cs)) => {
            let (c, arity) = (*c, cs[*c].len());
            let spec = specialize(&rows, c, arity);
            let q: Vec<P> = subs.iter().cloned().chain(q[1..].iter().cloned()).collect();
            let sub_tys: Vec<Ty> = cs[c].iter().copied().chain(rest_tys.iter().copied()).collect();
            useful(hir, spec, q, &sub_tys)
        }
        (P::Wild, Some(cs))
            if (0..cs.len()).all(|c| rows.iter().any(|r| matches!(&r[0], P::Ctor(i, _) if *i == c))) =>
        {
            (0..cs.len()).any(|c| {
                let spec = specialize(&rows, c, cs[c].len());
                let q: Vec<P> = vec![P::Wild; cs[c].len()].into_iter().chain(q[1..].iter().cloned()).collect();
                let sub_tys: Vec<Ty> = cs[c].iter().copied().chain(rest_tys.iter().copied()).collect();
                useful(hir, spec, q, &sub_tys)
            })
        }
        // A literal, or a wildcard over constructors some row leaves out:
        // only the wildcard rows can cover it.
        _ => useful(hir, default, q[1..].to_vec(), rest_tys),
    }
}

fn prepend(head: W, mut rest: Vec<W>) -> Vec<W> {
    rest.insert(0, head);
    rest
}

fn show(hir: &mut Hir, ty: Ty, w: &W) -> String {
    if let W::Num(n) = w {
        return match ty {
            Ty::Char => match u32::try_from(*n).ok().and_then(char::from_u32) {
                Some(c) if !c.is_control() => format!("'{c}'"),
                _ => format!("'\\u{{{n:X}}}'"),
            },
            _ => n.to_string(),
        };
    }
    if let W::List(elems, more) = w {
        let elem = list_elem(hir, ty).unwrap_or(Ty::Error);
        let mut parts: Vec<String> = elems.iter().map(|e| show(hir, elem, e)).collect();
        if *more {
            parts.push("...".into());
        }
        return format!("[{}]", parts.join(", "));
    }
    let W::Ctor(c, subs) = w else { return "_".into() };
    let (name, field_tys): (String, Vec<Ty>) = match ty {
        Ty::Bool => return if *c == 1 { "true".into() } else { "false".into() },
        Ty::Unit => return "()".into(),
        Ty::Nullable(_) if *c == 0 => return "null".into(),
        Ty::Nullable(_) => return show(hir, hir.inner(ty).unwrap(), &subs[0]),
        Ty::Adt(_) | Ty::App(_) => {
            let (id, _) = hir.adt_of(ty).unwrap();
            let def = hir.adt(id);
            let name = match def.kind {
                AdtKind::Enum => def.variants[*c].name.clone(),
                _ => def.name.clone(),
            };
            (name, ctors(hir, ty).map(|mut cs| cs.swap_remove(*c)).unwrap_or_default())
        }
        _ => return "_".into(),
    };
    if subs.is_empty() {
        return name;
    }
    let inner: Vec<String> = subs.iter().zip(field_tys).map(|(s, t)| show(hir, t, s)).collect();
    format!("{name}({})", inner.join(", "))
}
