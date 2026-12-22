// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Type arguments of a generic call, found from the arguments and the
//! expected type (chapter 25.4).

use crate::{Hir, ParamId, Ty};

/// The type parameters being solved for one call, and what is known.
#[derive(Debug, Default, Clone)]
pub(crate) struct Infer {
    pub vars: Vec<ParamId>,
    pub sols: Vec<Option<Ty>>,
}

impl Infer {
    pub fn new(vars: &[ParamId]) -> Infer {
        Infer { vars: vars.to_vec(), sols: vec![None; vars.len()] }
    }

    pub fn set(&mut self, p: ParamId, t: Ty) {
        if let Some(i) = self.vars.iter().position(|v| *v == p) {
            self.sols[i] = Some(t);
        }
    }

    /// `ty` mentions a parameter not solved yet.
    pub fn open(&self, hir: &Hir, ty: Ty) -> bool {
        match ty {
            Ty::Param(p) => self.vars.iter().zip(&self.sols).any(|(v, s)| *v == p && s.is_none()),
            Ty::Nullable(_) => self.open(hir, hir.inner(ty).unwrap()),
            Ty::App(_) => hir.adt_of(ty).unwrap().1.iter().any(|a| self.open(hir, *a)),
            Ty::Dyn(_) => hir.dyn_of(ty).unwrap().args.iter().any(|a| self.open(hir, *a)),
            Ty::Fn(_) => {
                let (ps, r) = hir.fn_of(ty).unwrap();
                ps.iter().any(|p| self.open(hir, *p)) || self.open(hir, r)
            }
            _ => false,
        }
    }

    pub fn apply(&self, hir: &mut Hir, ty: Ty) -> Ty {
        let known: Vec<(ParamId, Ty)> =
            self.vars.iter().zip(&self.sols).filter_map(|(v, s)| s.map(|t| (*v, t))).collect();
        hir.subst(ty, &known)
    }

    /// Learn from `actual` being used where `pattern` is expected.
    pub fn unify(&mut self, hir: &Hir, pattern: Ty, actual: Ty) {
        if matches!(actual, Ty::Error | Ty::Never | Ty::Null) {
            return;
        }
        match pattern {
            Ty::Param(p) => {
                if let Some(i) = self.vars.iter().position(|v| *v == p)
                    && self.sols[i].is_none()
                {
                    self.sols[i] = Some(actual);
                }
            }
            Ty::Nullable(_) => {
                let inner = hir.inner(pattern).unwrap();
                match hir.inner(actual) {
                    Some(a) => self.unify(hir, inner, a),
                    // A `T` passed for a `T?` is lifted.
                    None => self.unify(hir, inner, actual),
                }
            }
            Ty::App(_) => {
                let (pa, pargs) = hir.adt_of(pattern).unwrap();
                if let Some((aa, aargs)) = hir.adt_of(actual)
                    && pa == aa
                {
                    let pairs: Vec<(Ty, Ty)> = pargs.iter().copied().zip(aargs.iter().copied()).collect();
                    for (p, a) in pairs {
                        self.unify_arg(hir, p, a);
                    }
                }
            }
            Ty::Dyn(_) => {
                let pt = hir.dyn_of(pattern).unwrap();
                if let Some(at) = hir.dyn_of(actual)
                    && pt.trait_ == at.trait_
                {
                    let pairs: Vec<(Ty, Ty)> = pt.args.iter().copied().zip(at.args.iter().copied()).collect();
                    for (p, a) in pairs {
                        self.unify(hir, p, a);
                    }
                }
            }
            Ty::Fn(_) => {
                let (pp, pr) = hir.fn_of(pattern).unwrap();
                if let Some((ap, ar)) = hir.fn_of(actual)
                    && pp.len() == ap.len()
                {
                    let mut pairs: Vec<(Ty, Ty)> = pp.iter().copied().zip(ap.iter().copied()).collect();
                    pairs.push((pr, ar));
                    for (p, a) in pairs {
                        self.unify(hir, p, a);
                    }
                }
            }
            _ => {}
        }
    }

    /// Like `unify`, for a type argument: type arguments are invariant, so
    /// `Never` there is the argument itself (`Seq<Int, Never>` gives
    /// `E = Never`), not a value that fits any type.
    fn unify_arg(&mut self, hir: &Hir, pattern: Ty, actual: Ty) {
        if matches!(actual, Ty::Never)
            && let Ty::Param(p) = pattern
            && let Some(i) = self.vars.iter().position(|v| *v == p)
            && self.sols[i].is_none()
        {
            self.sols[i] = Some(actual);
            return;
        }
        self.unify(hir, pattern, actual);
    }

    /// `ty` with the parameters still unsolved replaced by `Error`: a hint
    /// that says what is known of a type, and nothing of the rest.
    pub fn known_part(&self, hir: &mut Hir, ty: Ty) -> Ty {
        let holes: Vec<(ParamId, Ty)> =
            self.vars.iter().zip(&self.sols).filter(|(_, s)| s.is_none()).map(|(v, _)| (*v, Ty::Error)).collect();
        let known = self.apply(hir, ty);
        hir.subst(known, &holes)
    }

    /// The first parameter left unsolved.
    pub fn unsolved(&self) -> Option<ParamId> {
        self.vars.iter().zip(&self.sols).find(|(_, s)| s.is_none()).map(|(v, _)| *v)
    }

    pub fn solution(&self) -> Vec<Ty> {
        self.sols.iter().map(|s| s.unwrap_or(Ty::Error)).collect()
    }
}
