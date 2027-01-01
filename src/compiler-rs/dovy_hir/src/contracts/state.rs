// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The fields of the values of a type: those of a `value` or a class, and
//! those in the header of a trait (5.3), for a type parameter with that
//! bound, `Self` and `any Entity`. Each type that implements the trait holds
//! them first, so that a field has one number in all of them.

use crate::{FieldDef, Hir, ParamId, TraitRef, Ty};

/// The trait whose fields a value of the type `ty` holds, when `ty` is known
/// by its traits.
pub(crate) fn state_of(hir: &Hir, ty: Ty) -> Option<TraitRef> {
    let mut all: Vec<TraitRef> = match ty {
        Ty::Param(p) => hir.params[p.0 as usize].bounds.clone(),
        _ => vec![hir.dyn_of(ty)?.clone()],
    };
    let mut at = 0;
    while at < all.len() {
        let of = all[at].clone();
        let def = hir.trait_def(of.trait_);
        if !def.fields.is_empty() {
            return Some(of);
        }
        for s in &def.supers {
            if !all.iter().any(|t| t.trait_ == s.trait_) {
                let given = |t: &Ty| def.generics.iter().position(|p| Ty::Param(*p) == *t).map_or(*t, |i| of.args[i]);
                all.push(TraitRef { trait_: s.trait_, args: s.args.iter().map(given).collect() });
            }
        }
        at += 1;
    }
    None
}

/// The fields of a value of the type `ty`, and what its type parameters are.
pub(crate) fn fields_of(hir: &Hir, ty: Ty) -> Option<(&[FieldDef], Vec<(ParamId, Ty)>)> {
    let (fields, generics, args) = match hir.adt_of(ty) {
        Some((adt, args)) => (&hir.adt(adt).fields, &hir.adt(adt).generics, args.to_vec()),
        None => {
            let of = state_of(hir, ty)?;
            let def = hir.trait_def(of.trait_);
            (&def.fields, &def.generics, of.args)
        }
    };
    Some((fields, generics.iter().copied().zip(args).collect()))
}
