// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the cells of a live session (chapter 18.7) must agree on, though
//! each is compiled apart: a name for each type that says how it is made
//! ([`type_key`]), and how a later cell writes the type of a value an
//! earlier one kept ([`type_source`]). `src/compiler/src/hir/live.dovy` has
//! the same functions.

use std::fmt::Write;

use crate::{AdtId, ExprKind, FuncId, Hir, Lit, TableEntry, TraitId, Ty, TyTable};

/// The package of what the code around a cell calls.
pub const PACKAGE: &str = "std.jupyter.live";

/// The class whose `value` a later cell's `var` shares: `jupyter.Kept`.
pub fn is_kept(hir: &Hir, ty: Ty) -> bool {
    hir.adt_of(ty).is_some_and(|(a, _)| hir.adt(a).name == "Kept" && package_of(hir, a) == PACKAGE)
}

/// Whether `file` is of the prelude or the standard library.
fn library(hir: &Hir, file: usize) -> bool {
    file == hir.prelude_file || hir.file_packages.get(file).is_some_and(|p| p.starts_with("std."))
}

/// A value a cell keeps, reads or lets go of: the calls of `jupyter.live`
/// the code around it makes.
pub struct Use {
    /// `__keep`, `__kept` or `__drop`.
    pub call: String,
    /// The name it is kept under.
    pub key: String,
    pub ty: Ty,
}

/// The calls of the cell compiled, in the notebook's own file.
pub fn uses(hir: &Hir) -> Vec<Use> {
    let mut out = Vec::new();
    for f in &hir.funcs {
        let Some(body) = &f.body else { continue };
        if f.name != "__cell" || f.span.file != 0 {
            continue;
        }
        for e in &body.exprs {
            let ExprKind::Call { func, args, targs, .. } = &e.kind else { continue };
            let def = hir.func(*func);
            if hir.file_packages.get(def.span.file).is_none_or(|p| p != PACKAGE) || !def.name.starts_with("__") {
                continue;
            }
            let key = args.iter().find(|(i, _)| *i == 0).map(|(_, a)| &body.expr(*a).kind);
            if let (Some(ExprKind::Lit(Lit::Str(key))), Some(ty)) = (key, targs.first()) {
                out.push(Use { call: def.name.clone(), key: key.clone(), ty: *ty });
            }
        }
    }
    out
}

/// The package that declares `adt`: "" for the notebook, `std` for the
/// prelude.
pub fn package_of(hir: &Hir, adt: AdtId) -> &str {
    hir.adt_packages.get(adt.0 as usize).map_or("std", String::as_str)
}

/// Whether `package` stays the same for a session: the prelude, or a part
/// of the standard library.
fn stays(package: &str) -> bool {
    package == "std" || package.starts_with("std.")
}

/// `ty`, with the package of each type it names and, for a type outside
/// the standard library, a hash of its definition: two cells that give the
/// same key lay the type out, and call its methods, in the same way.
pub fn type_key(hir: &Hir, tys: &TyTable, ty: Ty) -> String {
    let mut out = String::new();
    let mut k = Key { hir, tys, seen: Vec::new(), traits: Vec::new(), defs: String::new() };
    k.ty(ty, &mut out);
    if k.defs.is_empty() { out } else { format!("{out}#{:016x}", hash(k.defs.as_bytes())) }
}

/// `ty`, with the package of each type it names, whatever their
/// definitions: what live reload (chapter 30.8) knows a type by, which
/// compares the definitions itself.
pub fn type_name(hir: &Hir, tys: &TyTable, ty: Ty) -> String {
    let mut out = String::new();
    let seen = (0..hir.adts.len() as u32).map(AdtId).collect();
    let traits = (0..hir.traits.len() as u32).map(TraitId).collect();
    Key { hir, tys, seen, traits, defs: String::new() }.ty(ty, &mut out);
    out
}

/// FNV-1a, 64 bits.
pub fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

struct Key<'a> {
    hir: &'a Hir,
    tys: &'a TyTable,
    /// The types and traits whose definitions are in `defs` already.
    seen: Vec<AdtId>,
    traits: Vec<TraitId>,
    defs: String,
}

impl Key<'_> {
    fn list(&mut self, tys: &[Ty], out: &mut String) {
        for t in tys {
            self.ty(*t, out);
            out.push(',');
        }
    }

    fn ty(&mut self, ty: Ty, out: &mut String) {
        if let Some(inner) = self.tys.inner(ty) {
            self.ty(inner, out);
            out.push('?');
        } else if let Some((params, ret)) = self.tys.fn_of(ty) {
            let params = params.to_vec();
            out.push_str(&self.tys.fn_marks(ty).text());
            out.push('(');
            self.list(&params, out);
            out.push_str(")->");
            self.ty(ret, out);
        } else if let Some(tr) = self.tys.dyn_of(ty).cloned() {
            let _ = write!(out, "any {}<", self.hir.traits[tr.trait_.0 as usize].name);
            self.list(&tr.args, out);
            out.push('>');
            self.trait_(tr.trait_);
        } else if let Some((adt, args)) = self.tys.adt_of(ty) {
            let args = args.to_vec();
            let _ = write!(out, "{}.{}", package_of(self.hir, adt), self.hir.adt(adt).name);
            if !args.is_empty() {
                out.push('<');
                self.list(&args, out);
                out.push('>');
            }
            self.adt(adt);
        } else {
            out.push_str(&self.hir.show_with(self.tys, ty));
        }
    }

    fn func(&mut self, f: FuncId, out: &mut String) {
        let def = self.hir.func(f);
        let _ = write!(out, "{}(", def.name);
        for p in &def.params {
            if p.inout {
                out.push('&');
            }
            self.ty(p.ty, out);
            out.push(',');
        }
        out.push(')');
        self.ty(def.ret, out);
        out.push(';');
    }

    /// The definition of a type the notebook, or a package it uses,
    /// declares. The standard library's stay the same for a session.
    fn adt(&mut self, id: AdtId) {
        let hir = self.hir;
        if stays(package_of(hir, id)) || self.seen.contains(&id) {
            return;
        }
        self.seen.push(id);
        let def = hir.adt(id);
        let mut out = String::new();
        let _ = write!(out, "{:?} {} {} {} {}:", def.kind, def.name, def.shared, def.open, def.generics.len());
        if let Some(p) = def.parent {
            self.ty(p, &mut out);
        }
        for f in &def.fields {
            let _ = write!(out, "{}{}{}=", f.name, u8::from(f.mutable), u8::from(f.weak));
            self.ty(f.ty, &mut out);
            out.push(';');
        }
        for v in &def.variants {
            let _ = write!(out, "|{}", v.name);
            for f in &v.fields {
                let _ = write!(out, " {}=", f.name);
                self.ty(f.ty, &mut out);
            }
        }
        for i in &def.impls {
            let _ = write!(out, "+{}<", hir.traits[i.trait_ref.trait_.0 as usize].name);
            self.list(&i.trait_ref.args, &mut out);
            out.push('>');
            self.trait_(i.trait_ref.trait_);
        }
        for e in hir.method_tables.get(&id).into_iter().flatten() {
            match e {
                TableEntry::Func(f) => self.func(*f, &mut out),
                TableEntry::Trait(t) => {
                    let _ = write!(out, "%{};", hir.traits[t.0 as usize].name);
                }
            }
        }
        out.push('\n');
        self.defs.push_str(&out);
    }

    /// The members of a trait of the notebook, in the order of a method
    /// table.
    fn trait_(&mut self, id: TraitId) {
        if self.traits.contains(&id) {
            return;
        }
        self.traits.push(id);
        let hir = self.hir;
        let def = &hir.traits[id.0 as usize];
        let file = def.members.first().map(|m| hir.func(m.func).span.file);
        let library = file.is_none_or(|f| library(hir, f));
        for s in &def.supers {
            self.trait_(s.trait_);
        }
        if library {
            return;
        }
        let mut out = format!("trait {} {}:", def.name, def.supers.len());
        for m in &def.members {
            self.func(m.func, &mut out);
        }
        out.push('\n');
        self.defs.push_str(&out);
    }
}

/// A type that trait values of a cell hold, or with `cast` a trait type it
/// casts to. A later cell declares a function for each, `__held1(x: T)` or
/// `__cast1(x: T)`, and so finds what an earlier one put in a trait value,
/// and makes the method tables that the casts of an earlier one ask for.
#[derive(Debug)]
pub struct Traits {
    pub cast: bool,
    /// [`type_key`], [`type_source`] and the packages that text names.
    pub key: String,
    pub source: String,
    pub packages: Vec<String>,
}

/// The types of the functions that `compose` writes for the [`Traits`] of
/// earlier cells: `__held`, or `__cast`.
pub fn carried(hir: &Hir, name: &str) -> Vec<Ty> {
    let of = |f: &&crate::FuncDef| f.span.file == 0 && f.name.starts_with(name);
    hir.funcs.iter().filter(of).filter_map(|f| f.params.first()).map(|p| p.ty).collect()
}

/// How a cell writes `ty`: a type of a package `p` as `__t_p.Name`, for an
/// `import p as __t_p` the caller adds for each of `packages`. `None` for
/// a type no program can name.
pub fn type_source(hir: &Hir, tys: &TyTable, ty: Ty, own: &str, packages: &mut Vec<String>) -> Option<String> {
    if let Some(inner) = tys.inner(ty) {
        let text = type_source(hir, tys, inner, own, packages)?;
        let whole = tys.fn_of(inner).is_none() && !text.starts_with('@');
        return Some(if whole { format!("{text}?") } else { format!("({text})?") });
    }
    let mut named = |package: &str, name: &str| {
        if package == "std" || package == own {
            return name.to_string();
        }
        let path = package.strip_prefix("std.").unwrap_or(package);
        if !packages.iter().any(|p| p == path) {
            packages.push(path.to_string());
        }
        format!("{}.{name}", alias(path))
    };
    if let Some((params, ret)) = tys.fn_of(ty) {
        let marks = tys.fn_marks(ty).text();
        let params = params.iter().map(|p| type_source(hir, tys, *p, own, packages)).collect::<Option<Vec<_>>>()?;
        let ret = type_source(hir, tys, ret, own, packages)?;
        return Some(format!("{marks}({}) -> {ret}", params.join(", ")));
    }
    let (name, args) = if let Some(tr) = tys.dyn_of(ty) {
        let def = &hir.traits[tr.trait_.0 as usize];
        let file = def.members.first().map(|m| hir.func(m.func).span.file)?;
        let package = if file == hir.prelude_file { "std" } else { hir.file_packages.get(file)?.as_str() };
        (format!("any {}", named(package, &def.name)), tr.args.clone())
    } else if let Some((adt, args)) = tys.adt_of(ty) {
        if Some(adt) == hir.cfn {
            return Some(format!("@Convention(C) {}", type_source(hir, tys, args[0], own, packages)?));
        }
        if hir.tuples.contains(&adt) {
            let args = args.iter().map(|a| type_source(hir, tys, *a, own, packages)).collect::<Option<Vec<_>>>()?;
            return Some(format!("({})", args.join(", ")));
        }
        (named(package_of(hir, adt), &hir.adt(adt).name), args.to_vec())
    } else {
        return match ty {
            Ty::Null | Ty::Error | Ty::Never | Ty::Param(_) => None,
            _ => Some(hir.show_with(tys, ty)),
        };
    };
    if args.is_empty() {
        return Some(name);
    }
    let args = args.iter().map(|a| type_source(hir, tys, *a, own, packages)).collect::<Option<Vec<_>>>()?;
    Some(format!("{name}<{}>", args.join(", ")))
}

/// The name a cell imports the package `path` under, for the types it
/// names itself.
pub fn alias(path: &str) -> String {
    format!("__t_{}", path.replace('.', "_"))
}
