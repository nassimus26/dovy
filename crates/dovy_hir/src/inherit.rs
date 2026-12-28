// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Class inheritance (chapter 5.6): the superclass and what a class takes
//! from it, overriding, the method tables of open classes, and the
//! functions that build a superclass's part of a subclass.

use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{AdtSyntax, Cx, Item, Member, RetState, Source, child, is_type_node, name_of};
use crate::{AdtDef, AdtId, AdtKind, ExprKind, FieldDef, FuncDef, FuncId, FuncKind, Impl, TableEntry, Ty};

/// The entry of `node`'s parent list that names a class, and the class.
/// Nothing is reported: the trait list reports what it cannot resolve.
pub(crate) fn superclass(cx: &Cx, file: usize, node: &SyntaxNode) -> Option<(SyntaxNode, AdtId)> {
    let parents = child(node, PARENTS)?;
    parents.children().filter(|p| p.kind() == PARENT && child(p, DELEGATE).is_none()).find_map(|p| {
        let class = superclass_entry(cx, file, &p)?;
        Some((p, class))
    })
}

/// The class an entry of a parent list names, if it names one.
pub(crate) fn superclass_entry(cx: &Cx, file: usize, parent: &SyntaxNode) -> Option<AdtId> {
    let tnode = parent.children().find(|n| is_type_node(n.kind()))?;
    let names: Vec<String> =
        child(&tnode, PATH)?.children().filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).collect();
    let item = match names.as_slice() {
        [name] => cx.lookup(file, name),
        [pkg, name] => cx.pkgs.alias(file, pkg).and_then(|p| cx.pkgs.exported(p, name)),
        _ => None,
    };
    match item {
        Some(Item::Adt(id)) if cx.hir.adts[id.0 as usize].kind == AdtKind::Class => Some(id),
        _ => None,
    }
}

/// Order `adts` so that a superclass comes before its subclasses, and
/// record each class's superclass. A class that would inherit from itself
/// is reported and keeps no superclass.
pub(crate) fn parents_first(cx: &mut Cx, adts: &mut Vec<AdtSyntax>) {
    let mut parent: HashMap<AdtId, AdtId> = HashMap::new();
    for a in adts.iter() {
        if let Some((p, class)) = superclass(cx, a.file, &a.node) {
            parent.insert(a.id, class);
            cx.superclasses.insert(a.id, (p, class));
        }
    }
    for a in adts.iter() {
        let mut seen = vec![a.id];
        let mut at = a.id;
        while let Some(&p) = parent.get(&at) {
            if seen.contains(&p) {
                if p == a.id {
                    let (_, range) = name_of(&a.node).unwrap();
                    let name = cx.hir.adts[a.id.0 as usize].name.clone();
                    cx.error(a.file, range, format!("`{name}` inherits from itself"), None);
                    cx.superclasses.remove(&a.id);
                }
                break;
            }
            seen.push(p);
            at = p;
        }
    }
    let parent: HashMap<AdtId, AdtId> = cx.superclasses.iter().map(|(k, (_, v))| (*k, *v)).collect();
    let position: HashMap<AdtId, usize> = adts.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
    let mut done: HashSet<AdtId> = HashSet::new();
    let mut out: Vec<AdtSyntax> = Vec::new();
    let all = std::mem::take(adts);
    let mut slots: Vec<Option<AdtSyntax>> = all.into_iter().map(Some).collect();
    fn visit(
        i: usize,
        slots: &mut Vec<Option<AdtSyntax>>,
        parent: &HashMap<AdtId, AdtId>,
        position: &HashMap<AdtId, usize>,
        done: &mut HashSet<AdtId>,
        out: &mut Vec<AdtSyntax>,
    ) {
        let Some(a) = slots[i].take() else { return };
        if let Some(p) = parent.get(&a.id)
            && let Some(&j) = position.get(p)
            && !done.contains(p)
        {
            visit(j, slots, parent, position, done, out);
        }
        done.insert(a.id);
        out.push(a);
    }
    for i in 0..slots.len() {
        visit(i, &mut slots, &parent, &position, &mut done, &mut out);
    }
    *adts = out;
}

/// What a class takes from its superclass before its own members.
pub(crate) struct Inherited {
    pub fields: Vec<FieldDef>,
    pub names: Vec<(String, Member)>,
    pub parent: AdtId,
}

/// Take the fields and members of `id`'s superclass, if it has one.
pub(crate) fn inherit(cx: &mut Cx, id: AdtId, file: usize) -> Option<Inherited> {
    let (pnode, parent) = cx.superclasses.get(&id).cloned()?;
    let tnode = pnode.children().find(|n| is_type_node(n.kind()))?;
    let range = tnode.text_range();
    let name = cx.hir.adts[id.0 as usize].name.clone();
    let pdef = cx.hir.adts[parent.0 as usize].clone();
    if cx.hir.adts[id.0 as usize].kind != AdtKind::Class {
        let what = if cx.hir.adts[id.0 as usize].kind == AdtKind::Value { "a value" } else { "an enum" };
        cx.error(
            file,
            range,
            format!("{what} cannot extend a class"),
            Some("hold an instance in a field, or delegate a trait to it: `Shape by inner`".into()),
        );
        return None;
    }
    if !pdef.open {
        cx.error(
            file,
            range,
            format!("`{}` is not open, so `{name}` cannot extend it", pdef.name),
            Some(format!("declare it `open class {}` to allow subclasses", pdef.name)),
        );
        return None;
    }
    if child(&pnode, ARG_LIST).is_none() {
        cx.error(
            file,
            range,
            format!("`{name}` must call the constructor of `{}`", pdef.name),
            Some(format!("pass its arguments: `{}(...)`", pdef.name)),
        );
    }
    let shared = cx.hir.adts[id.0 as usize].shared;
    if shared && !pdef.shared {
        cx.error(
            file,
            range,
            format!("a `shared class` cannot extend `{}`, which is not shared", pdef.name),
            Some(format!("declare `{}` shared too, or hold it in a field", pdef.name)),
        );
    }
    // A subclass of a shared class is shared (chapter 5.6).
    cx.hir.adts[id.0 as usize].shared |= pdef.shared;
    // A subclass of a Go handle's class is one, but for `SharedGoValue`.
    cx.hir.adts[id.0 as usize].confined =
        pdef.confined && crate::gohandles::confined(cx.pkgs.name_of(file), &name) != Some(false);
    let ty = cx.resolve_type(file, &tnode, Some(id));
    let (_, args) = cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec()))?;
    let subst: Vec<_> = pdef.generics.iter().copied().zip(args.iter().copied()).collect();
    let fields: Vec<FieldDef> = pdef
        .fields
        .iter()
        .map(|f| FieldDef { ty: if f.ty == Ty::Error { Ty::Error } else { cx.hir.subst(f.ty, &subst) }, ..f.clone() })
        .collect();
    let def = &mut cx.hir.adts[id.0 as usize];
    def.parent = Some(ty);
    def.inherited = fields.len();
    let mut names: Vec<(String, Member)> = cx.members[parent.0 as usize]
        .iter()
        .filter(|(_, m)| matches!(m, Member::Field(_) | Member::Method(_) | Member::Getter(_)))
        .map(|(n, m)| (n.clone(), *m))
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    for (n, _) in &names {
        if let Some(v) = cx.member_vis[parent.0 as usize].get(n).copied() {
            cx.member_vis[id.0 as usize].insert(n.clone(), v);
        }
        let owner = cx.member_owner[parent.0 as usize].get(n).copied().unwrap_or(parent);
        cx.member_owner[id.0 as usize].insert(n.clone(), owner);
    }
    Some(Inherited { fields, names, parent })
}

/// Whether a subclass of `adt` may replace the member `f` it has.
pub(crate) fn replaceable(cx: &Cx, adt: AdtId, f: FuncId) -> bool {
    cx.hir.virtuals.contains(&f)
        || (cx.hir.adts[adt.0 as usize].open && matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Trait { .. }))
}

/// Put the inherited members beside the class's own, checking each
/// `override` against what it replaces, and each `open`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn merge(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    inherited: &Inherited,
    names: &mut HashMap<String, Member>,
    overrides: &mut HashMap<String, TextRange>,
    opened: &HashMap<String, TextRange>,
    field_ranges: &HashMap<String, TextRange>,
) -> Vec<String> {
    let mut replaced = Vec::new();
    let parent = inherited.parent;
    let pname = cx.hir.adts[parent.0 as usize].name.clone();
    let open = cx.hir.adts[id.0 as usize].open;
    let ptype = cx.hir.adts[id.0 as usize].parent.unwrap_or(Ty::Error);
    for (n, m) in &inherited.names {
        let Some(own) = names.get(n).copied() else {
            names.insert(n.clone(), *m);
            continue;
        };
        // The class's own declaration is not inherited, whatever happens;
        // an override keeps the visibility of what it replaces.
        cx.member_owner[id.0 as usize].remove(n);
        let own_range = |cx: &Cx| match own {
            Member::Method(f) | Member::Getter(f) => cx.hir.funcs[f.0 as usize].span.range,
            _ => field_ranges.get(n).copied().unwrap_or_default(),
        };
        let (g, f) = match (*m, own) {
            (Member::Method(g), Member::Method(f)) | (Member::Getter(g), Member::Getter(f)) => (g, f),
            (Member::Field(_), _) => {
                let r = own_range(cx);
                cx.error(
                    file,
                    r,
                    format!("`{n}` is a field of `{pname}` already"),
                    Some("a subclass reads and writes it as its own; give this member another name".into()),
                );
                continue;
            }
            _ => {
                let r = own_range(cx);
                let what = if matches!(m, Member::Getter(_)) { "property" } else { "method" };
                cx.error(file, r, format!("`{n}` is a {what} of `{pname}`, and here it is not"), None);
                continue;
            }
        };
        let range = cx.hir.funcs[f.0 as usize].span.range;
        let marked = overrides.get(n).copied();
        if !replaceable(cx, parent, g) {
            replaced.push(n.clone());
            cx.error(
                file,
                marked.unwrap_or(range),
                format!("`{pname}.{n}` is not open, so it cannot be replaced"),
                Some(format!("declare it `open` in `{pname}`, or give this member another name")),
            );
            continue;
        }
        if marked.is_none() {
            cx.error(
                file,
                range,
                format!("`{n}` replaces `{pname}.{n}`"),
                Some("mark it `override` so that readers see the change".into()),
            );
        }
        same_signature(cx, file, f, g, ptype, &pname, n);
        replaced.push(n.clone());
        cx.hir.overrides.insert(f, g);
        if open {
            cx.hir.virtuals.insert(f);
        }
    }
    for (n, r) in opened {
        let Some(Member::Method(f) | Member::Getter(f)) = names.get(n).copied() else { continue };
        if !open {
            let name = cx.hir.adts[id.0 as usize].name.clone();
            cx.error(
                file,
                *r,
                format!("`{n}` is `open`, and `{name}` is not, so nothing can replace it"),
                Some(format!("declare the class `open class {name}`, or remove `open`")),
            );
            continue;
        }
        if cx.hir.funcs[f.0 as usize].generics.len() > cx.hir.adts[id.0 as usize].generics.len() {
            cx.error(
                file,
                *r,
                format!("`{n}` has type parameters of its own, so it cannot be `open`"),
                Some("each type argument would need its own entry in the method table; make it a free function".into()),
            );
            continue;
        }
        cx.hir.virtuals.insert(f);
    }
    replaced
}

/// An override takes exactly the parameters and result of what it
/// replaces, with the superclass's type arguments put in.
fn same_signature(cx: &mut Cx, file: usize, f: FuncId, g: FuncId, ptype: Ty, pname: &str, name: &str) {
    let Some((padt, pargs)) = cx.hir.adt_of(ptype).map(|(a, x)| (a, x.to_vec())) else { return };
    let gdef = cx.hir.funcs[g.0 as usize].clone();
    let mut subst: Vec<_> = cx.hir.adts[padt.0 as usize].generics.iter().copied().zip(pargs).collect();
    if let FuncKind::Trait { trait_, .. } = gdef.kind {
        // A trait's default: `Self` is the class.
        let self_param = cx.hir.trait_def(trait_).self_param;
        let own = cx.hir.funcs[f.0 as usize].kind;
        if let FuncKind::Method { adt, .. } = own {
            let me = cx.hir.self_ty(adt);
            subst.push((self_param, me));
        }
        if let Some(imp) = cx.hir.adts[padt.0 as usize].impls.iter().find(|i| i.trait_ref.trait_ == trait_) {
            let tgen = cx.hir.trait_def(trait_).generics.clone();
            subst.extend(tgen.into_iter().zip(imp.trait_ref.args.clone()));
        }
    }
    let want_params: Vec<Ty> = gdef.params.iter().map(|p| cx.hir.subst(p.ty, &subst)).collect();
    let want_ret = cx.hir.subst(gdef.ret, &subst);
    let fdef = cx.hir.funcs[f.0 as usize].clone();
    if cx.ret_state[f.0 as usize] == RetState::Infer && cx.ret_state[g.0 as usize] == RetState::Known {
        cx.hir.funcs[f.0 as usize].ret = want_ret;
        cx.ret_state[f.0 as usize] = RetState::Known;
    }
    let params: Vec<Ty> = fdef.params.iter().map(|p| p.ty).collect();
    let ret_ok = cx.ret_state[f.0 as usize] != RetState::Known
        || cx.ret_state[g.0 as usize] != RetState::Known
        || cx.hir.funcs[f.0 as usize].ret == want_ret;
    if params != want_params || !ret_ok {
        let shown: Vec<String> = want_params.iter().map(|t| cx.hir.show(*t)).collect();
        let ret = cx.hir.show(want_ret);
        cx.error(
            file,
            fdef.span.range,
            format!("`{name}` does not have the signature of `{pname}.{name}`"),
            Some(format!("it takes ({}) and gives `{ret}`", shown.join(", "))),
        );
    }
}

/// The trait implementations a class takes from its superclass, with its
/// own overrides in place of what they replace.
pub(crate) fn inherited_impls(cx: &mut Cx, id: AdtId, names: &HashMap<String, Member>) -> Vec<Impl> {
    let Some(ptype) = cx.hir.adts[id.0 as usize].parent else { return Vec::new() };
    let Some((padt, pargs)) = cx.hir.adt_of(ptype).map(|(a, x)| (a, x.to_vec())) else { return Vec::new() };
    let subst: Vec<_> = cx.hir.adts[padt.0 as usize].generics.iter().copied().zip(pargs).collect();
    let impls = cx.hir.adts[padt.0 as usize].impls.clone();
    let mut out = Vec::new();
    for imp in impls {
        let mut tr = imp.trait_ref.clone();
        tr.args = tr.args.iter().map(|a| cx.hir.subst(*a, &subst)).collect();
        let members: Vec<String> = cx.hir.trait_def(tr.trait_).members.iter().map(|m| m.name.clone()).collect();
        let funcs = imp
            .funcs
            .iter()
            .zip(&members)
            .map(|(g, n)| match names.get(n) {
                Some(Member::Method(f) | Member::Getter(f)) if cx.hir.overrides.get(f) == Some(g) => *f,
                _ => *g,
            })
            .collect();
        out.push(Impl { trait_ref: tr, funcs, conds: imp.conds.clone() });
    }
    out
}

/// After every type's members are known: the method tables, and the
/// function that builds each extended class's part of its subclasses.
pub(crate) fn finish(cx: &mut Cx, adts: &[AdtSyntax]) {
    tables(cx, adts);
    let parent_of = |cx: &Cx, id: AdtId| cx.hir.adts[id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0);
    let classes = line_classes(cx, adts);
    let mut parents: Vec<AdtId> = classes.iter().filter_map(|id| parent_of(cx, *id)).collect();
    parents.sort_by_key(|a| a.0);
    parents.dedup();
    for p in parents {
        parent_init(cx, p, adts);
    }
}

/// The classes in a line: open, or below one.
fn line_classes(cx: &Cx, adts: &[AdtSyntax]) -> Vec<AdtId> {
    adts.iter()
        .map(|a| a.id)
        .filter(|id| {
            let d = &cx.hir.adts[id.0 as usize];
            d.kind == AdtKind::Class && (d.open || d.parent.is_some())
        })
        .collect()
}

/// The `show()` of a class in a line names its own class (5.6): each
/// subclass's `show()`, generated or written, replaces its superclass's,
/// so the generated one of an open class is open. Then the tables again,
/// with `show` in them.
pub(crate) fn open_shows(cx: &mut Cx, adts: &[AdtSyntax]) {
    let parent_of = |cx: &Cx, id: AdtId| cx.hir.adts[id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0);
    let classes = line_classes(cx, adts);
    let mut changed = false;
    for &id in &classes {
        let Some(p) = parent_of(cx, id) else { continue };
        let (Some(&g), Some(&f)) = (cx.hir.show_methods.get(&p), cx.hir.show_methods.get(&id)) else { continue };
        if f == g || cx.hir.overrides.contains_key(&f) {
            continue;
        }
        cx.hir.virtuals.insert(g);
        cx.hir.overrides.insert(f, g);
        if cx.hir.adts[id.0 as usize].open {
            cx.hir.virtuals.insert(f);
        }
        changed = true;
    }
    if changed {
        tables(cx, adts);
    }
}

/// The method table of each class in a line, and the calls that go
/// through one.
pub(crate) fn tables(cx: &mut Cx, adts: &[AdtSyntax]) {
    cx.hir.dispatch.clear();
    cx.hir.trait_entries.clear();
    let classes: Vec<AdtId> = adts
        .iter()
        .map(|a| a.id)
        .filter(|id| {
            let d = &cx.hir.adts[id.0 as usize];
            d.kind == AdtKind::Class && (d.open || d.parent.is_some())
        })
        .collect();
    let parent_of = |cx: &Cx, id: AdtId| cx.hir.adts[id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0);
    // Entries, superclass first: `adts` lists superclasses first.
    #[derive(Clone, PartialEq)]
    enum Slot {
        Member(String),
        Trait(crate::TraitId),
    }
    let mut slots: HashMap<AdtId, Vec<Slot>> = HashMap::new();
    for &id in &classes {
        let mut own: Vec<Slot> = match parent_of(cx, id) {
            Some(p) => slots.get(&p).cloned().unwrap_or_default(),
            None => Vec::new(),
        };
        let mut fresh: Vec<String> = cx.members[id.0 as usize]
            .iter()
            .filter_map(|(n, m)| match m {
                // The body of a `@Transactional` method is its class's own.
                Member::Method(f) | Member::Getter(f)
                    if replaceable(cx, id, *f) && !n.starts_with("__tx_") && !own.contains(&Slot::Member(n.clone())) =>
                {
                    Some(n.clone())
                }
                _ => None,
            })
            .collect();
        fresh.sort();
        own.extend(fresh.into_iter().map(Slot::Member));
        for imp in &cx.hir.adts[id.0 as usize].impls {
            let s = Slot::Trait(imp.trait_ref.trait_);
            if !own.contains(&s) {
                own.push(s);
            }
        }
        slots.insert(id, own);
    }
    for &id in &classes {
        // After an error, a name may not be a method here: the superclass's
        // entry stands.
        let theirs = parent_of(cx, id).and_then(|p| cx.hir.method_tables.get(&p).cloned()).unwrap_or_default();
        let entries: Vec<TableEntry> = slots[&id]
            .iter()
            .enumerate()
            .map(|(i, s)| match s {
                Slot::Member(n) => match cx.members[id.0 as usize].get(n) {
                    Some(Member::Method(f) | Member::Getter(f)) => TableEntry::Func(*f),
                    _ => theirs.get(i).copied().unwrap_or(TableEntry::Trait(crate::TraitId(u32::MAX))),
                },
                Slot::Trait(t) => TableEntry::Trait(*t),
            })
            .collect();
        if cx.hir.adts[id.0 as usize].open {
            for (i, e) in entries.iter().enumerate() {
                if let TableEntry::Trait(t) = e {
                    cx.hir.trait_entries.insert((id, *t), i);
                }
            }
        }
        cx.hir.method_tables.insert(id, entries);
    }
    // A call needs the table only when a subclass replaces what it calls.
    for &id in &classes {
        let mut at = id;
        while let Some(p) = parent_of(cx, at) {
            let mine = cx.hir.method_tables[&id].clone();
            let theirs = cx.hir.method_tables.get(&p).cloned().unwrap_or_default();
            for (i, g) in theirs.iter().enumerate() {
                if let TableEntry::Func(g) = g
                    && mine.get(i) != Some(&TableEntry::Func(*g))
                {
                    cx.hir.dispatch.insert((p, *g), i);
                }
            }
            at = p;
        }
    }
}

/// The default of a trait that reflects on `Self` is another function for
/// each class of a line (chapter 13.5): a call of it on an open class goes
/// through the table, though no subclass writes its own.
pub(crate) fn late_slots(cx: &mut Cx) {
    let parent_of = |cx: &Cx, id: AdtId| cx.hir.adts[id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0);
    let mut parents: Vec<AdtId> = cx.hir.method_tables.keys().filter_map(|id| parent_of(cx, *id)).collect();
    parents.sort_by_key(|p| p.0);
    parents.dedup();
    for p in parents {
        for (i, e) in cx.hir.method_tables.get(&p).cloned().unwrap_or_default().into_iter().enumerate() {
            if let TableEntry::Func(g) = e
                && cx.reflect.late.contains(&g)
                && matches!(cx.hir.funcs[g.0 as usize].kind, FuncKind::Trait { .. })
            {
                cx.hir.dispatch.insert((p, g), i);
            }
        }
    }
}

/// The function that runs `adt`'s constructor body for a subclass and
/// gives its fields, in a value type holding them.
fn parent_init(cx: &mut Cx, adt: AdtId, adts: &[AdtSyntax]) {
    let Some(syntax) = adts.iter().find(|a| a.id == adt) else { return };
    let def = cx.hir.adts[adt.0 as usize].clone();
    let state = AdtId(cx.hir.adts.len() as u32);
    cx.hir.adts.push(AdtDef {
        name: format!("{}.parts", def.name),
        kind: AdtKind::Value,
        fields: def.fields.clone(),
        ctor: FuncId(u32::MAX),
        variants: Vec::new(),
        generics: def.generics.clone(),
        impls: Vec::new(),
        shared: false,
        trusted: false,
        confined: false,
        open: false,
        parent: None,
        inherited: 0,
    });
    cx.members.push(HashMap::new());
    cx.member_vis.push(HashMap::new());
    cx.member_owner.push(HashMap::new());
    cx.adt_pkg.push(cx.adt_pkg[adt.0 as usize]);
    let ctor = cx.hir.funcs[def.ctor.0 as usize].clone();
    let ret = cx.hir.self_ty(state);
    let init = FuncDef {
        // Messages about its arguments name the superclass.
        name: def.name.clone(),
        kind: FuncKind::Ctor { adt },
        params: ctor.params.clone(),
        ret,
        body: None,
        span: ctor.span,
        generics: def.generics.clone(),
    };
    let f = cx.add_func(init, Source::ParentInit { file: syntax.file, node: syntax.node.clone() }, RetState::Known);
    // It asks of its arguments what the constructor does (32.2).
    for i in 0..ctor.params.len() {
        if let Some(&c) = cx.hir.param_conds.get(&(def.ctor, i)) {
            cx.hir.param_conds.insert((f, i), c);
        }
        if let Some(w) = cx.hir.param_parts.get(&(def.ctor, i)).cloned() {
            cx.hir.param_parts.insert((f, i), w);
        }
    }
    cx.hir.parent_inits.insert(adt, (f, state));
}

/// After the bodies: inherited fields whose type a constructor inferred
/// take it, and so do the value types holding a superclass's fields.
pub(crate) fn settle_fields(cx: &mut Cx) {
    for i in 0..cx.hir.adts.len() {
        let Some(ptype) = cx.hir.adts[i].parent else { continue };
        let _ = settle(cx, AdtId(i as u32), ptype);
    }
    let inits: Vec<(AdtId, AdtId)> = cx.hir.parent_inits.iter().map(|(a, (_, s))| (*a, *s)).collect();
    for (adt, state) in inits {
        let fields = cx.hir.adts[adt.0 as usize].fields.clone();
        cx.hir.adts[state.0 as usize].fields = fields;
    }
}

fn settle(cx: &mut Cx, id: AdtId, ptype: Ty) -> Option<()> {
    let (padt, pargs) = cx.hir.adt_of(ptype).map(|(a, x)| (a, x.to_vec()))?;
    if let Some(pp) = cx.hir.adts[padt.0 as usize].parent {
        settle(cx, padt, pp);
    }
    let subst: Vec<_> = cx.hir.adts[padt.0 as usize].generics.iter().copied().zip(pargs).collect();
    for j in 0..cx.hir.adts[id.0 as usize].inherited {
        if cx.hir.adts[id.0 as usize].fields[j].ty == Ty::Error {
            let t = cx.hir.adts[padt.0 as usize].fields[j].ty;
            cx.hir.adts[id.0 as usize].fields[j].ty = cx.hir.subst(t, &subst);
        }
    }
    Some(())
}

/// An `open class` with no fields that nothing constructs is a trait in
/// disguise (chapter 5.11).
pub(crate) fn lint_open(cx: &mut Cx) {
    let candidates: Vec<AdtId> = (0..cx.hir.adts.len())
        .map(|i| AdtId(i as u32))
        .filter(|a| {
            let d = &cx.hir.adts[a.0 as usize];
            d.open && d.fields.is_empty() && cx.adt_pkg[a.0 as usize] != cx.pkgs.prelude
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    let ctors: HashSet<FuncId> = candidates.iter().map(|a| cx.hir.adts[a.0 as usize].ctor).collect();
    let mut made: HashSet<FuncId> = HashSet::new();
    for f in &cx.hir.funcs {
        let Some(body) = &f.body else { continue };
        for e in &body.exprs {
            if let ExprKind::Call { func, .. } = e.kind
                && ctors.contains(&func)
            {
                made.insert(func);
            }
        }
    }
    for a in candidates {
        let def = &cx.hir.adts[a.0 as usize];
        if made.contains(&def.ctor) {
            continue;
        }
        let span = cx.hir.funcs[def.ctor.0 as usize].span;
        let (file, range) = (span.file, span.range);
        let name = def.name.clone();
        cx.hir.warnings.push(crate::Diagnostic {
            file,
            range,
            message: format!("`{name}` is an `open class` with no fields that is never constructed"),
            help: Some(format!("declare it `trait {name}`: a trait carries shared behaviour without an instance")),
        });
    }
}
