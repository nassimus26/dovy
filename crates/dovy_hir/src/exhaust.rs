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
    /// A literal or range of a type with too many values to list: covers
    /// some of them, never all.
    Some,
}

#[derive(Debug, Clone)]
enum W {
    Wild,
    Ctor(usize, Vec<W>),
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
        PatKind::Lit(_) | PatKind::Range { .. } => P::Some,
        PatKind::Variant { adt, variant, fields } => {
            let n = hir.adt(*adt).variants[*variant].fields.len();
            P::Ctor(*variant, spread(hir, body, n, fields))
        }
        PatKind::Fields { adt, fields } => P::Ctor(0, spread(hir, body, hir.adt(*adt).fields.len(), fields)),
        PatKind::Or(alts) => P::Or(alts.iter().map(|a| reduce(hir, body, *a)).collect()),
        PatKind::Null => P::Ctor(0, Vec::new()),
        PatKind::Some(p) => P::Ctor(1, vec![reduce(hir, body, *p)]),
    }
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
            let (id, _) = hir.adt_of(ty).unwrap();
            let subst = hir.adt_subst(ty);
            let def = hir.adt(id);
            let raw: Vec<Vec<Ty>> = match def.kind {
                AdtKind::Enum => def.variants.iter().map(|v| v.fields.iter().map(|f| f.ty).collect()).collect(),
                AdtKind::Value => vec![def.fields.iter().map(|f| f.ty).collect()],
                AdtKind::Class => return None,
            };
            Some(raw.into_iter().map(|v| v.into_iter().map(|t| hir.subst(t, &subst)).collect()).collect())
        }
        _ => None,
    }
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

fn prepend(head: W, mut rest: Vec<W>) -> Vec<W> {
    rest.insert(0, head);
    rest
}

fn show(hir: &mut Hir, ty: Ty, w: &W) -> String {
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
