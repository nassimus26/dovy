// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The lists that only one variable or field refers to (chapter 27.4).
//!
//! ```text
//! class Queue {
//!     var links: List<Int> = []
//!     fun link(a: Int, b: Int) { links[a] = b }
//! }
//! ```
//!
//! A write to a list first makes the list its block's only user. Where no
//! code of the program shares the list of a field, it always is, and the
//! write needs no test: every list put in the field is made for it, and the
//! field is only used where it is, through `[]`, `count`, `add` and the
//! like. The elements hold no references: reading one keeps nothing of the
//! list.
//!
//! The field of a value is one too, when no code copies the value: it is
//! then made for the one place it is in, and changed there. So is a variable
//! that makes its list, and an `inout` parameter when every call gives it
//! such a list. The fields and the parameters are read from the code of the
//! program once, the variables from the code of their function. What is not
//! understood here counts as sharing.

use std::collections::{HashMap, HashSet};

use dovy_hir as hir;
use dovy_hir::effects::children;
use dovy_hir::{AdtId, AdtKind, Body, ExprId, ExprKind, FuncDef, FuncId, FuncKind, Hir, LocalId, PatKind, Stmt, Ty};

/// What `List` offers that keeps nothing of the list, by whether it
/// changes it.
const READS: [&str; 2] = ["count", "get"];
const WRITES: [&str; 6] = ["set", "add", "removeLast", "clear", "reserveExtra", "appendCopies"];

/// The fields that are looked at, and what was found.
pub(super) struct Alone<'h> {
    hir: &'h Hir,
    fields: HashSet<(AdtId, usize)>,
    /// The values that have such a field, or a value that has one.
    values: HashSet<AdtId>,
    /// Per method of `List`: whether it keeps nothing of the list.
    methods: HashMap<FuncId, bool>,
    /// Per parameter of a function: whether it is used where it is.
    takes: HashMap<(FuncId, usize), bool>,
    /// The one being looked at: a call that gives it on to itself is fine
    /// when all the rest is.
    taking: Option<(FuncId, usize)>,
    /// Per function: whether its result is made in it.
    fresh: HashMap<FuncId, bool>,
    /// Per function: whether it changes nothing that others see.
    quiet: HashMap<FuncId, bool>,
    /// The one being looked at: it may call itself.
    quieting: Option<FuncId>,
}

/// What was found: the fields of the program whose list nothing else refers
/// to, and the functions that were read. A program that runs another one
/// proves nothing.
#[derive(Default)]
pub(super) struct Found {
    pub(super) fields: HashSet<(AdtId, usize)>,
    /// The `inout` parameters that every call gives such a list.
    pub(super) params: HashSet<(FuncId, LocalId)>,
    /// The fields whose list always has the length of another of the same
    /// object, and that one (`level.rs`).
    pub(super) level: HashMap<(AdtId, usize), usize>,
    values: HashSet<AdtId>,
    read: HashSet<FuncId>,
}

impl Found {
    /// Whether `f`, which the program runs, was not read though it has to do
    /// with a type whose fields count.
    pub(super) fn missed(&self, hir: &Hir, f: FuncId) -> bool {
        let ours = |t: Ty| {
            hir.adt_of(t).is_some_and(|(a, _)| {
                self.values.contains(&a)
                    || self.fields.iter().any(|(b, _)| *b == a)
                    || self.level.keys().any(|(b, _)| *b == a)
            })
        };
        !self.read.contains(&f)
            && hir.func(f).body.as_ref().is_some_and(|b| {
                b.locals.iter().any(|l| ours(l.ty))
                    || b.exprs.iter().any(|x| {
                        ours(x.ty)
                            || matches!(x.kind, ExprKind::Call { func, .. }
                                    if self.params.iter().any(|(g, _)| *g == func))
                    })
            })
    }
}

/// The functions that the program may run. A test, or what a script calls,
/// is found by its name: every function outside a type is one of them, and
/// all of a library.
fn reached(hir: &Hir, values: &HashSet<AdtId>) -> Vec<FuncId> {
    let mut left: Vec<FuncId> = hir.entry.iter().chain(&hir.exports).copied().collect();
    left.extend(hir.interrupts.values().chain(hir.runtime_calls.values()));
    left.extend(hir.gates.iter().flat_map(|(a, b)| [*a, *b]));
    left.extend(hir.kernels.iter().flat_map(|(a, b)| [*a, *b]));
    // A value looked at that is given where its trait alone is known is one
    // that is copied.
    let others = hir.adts.iter().enumerate().filter(|(i, _)| !values.contains(&AdtId(*i as u32)));
    left.extend(others.flat_map(|(_, a)| &a.impls).flat_map(|i| &i.funcs));
    left.extend(
        hir.virtuals
            .iter()
            .chain(hir.overrides.keys())
            .chain(hir.show_methods.iter().filter(|(a, _)| !values.contains(a)).map(|(_, f)| f)),
    );
    left.extend(hir.late.values().chain(hir.text_forms.values()));
    left.extend(hir.parent_inits.values().chain(hir.trait_inits.values()).map(|(f, _)| *f));
    left.extend(
        (0..hir.funcs.len())
            .map(|i| FuncId(i as u32))
            .filter(|f| hir.entry.is_none() || matches!(hir.func(*f).kind, FuncKind::Trait { .. } | FuncKind::Free)),
    );
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while let Some(f) = left.pop() {
        if f.0 as usize >= hir.funcs.len() || !seen.insert(f) {
            continue;
        }
        out.push(f);
        left.extend(hir.lazy_lets.get(&f));
        let def = hir.func(f);
        let Some(body) = &def.body else { continue };
        for x in &body.exprs {
            match &x.kind {
                ExprKind::Call { func, defaults, .. } => {
                    left.push(*func);
                    let params = &hir.func(*func).params;
                    left.extend(defaults.iter().filter_map(|p| params.get(*p)?.default));
                }
                ExprKind::CCallback(func) => left.push(*func),
                _ => {}
            }
        }
    }
    out
}

/// For `List.get` and the like, the form for a list that only the field it
/// is in refers to: `List.__getAlone`.
pub(super) fn forms(hir: &Hir) -> HashMap<FuncId, FuncId> {
    let named: HashMap<&str, usize> = (hir.funcs.iter().enumerate())
        .filter(|(_, f)| matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == hir.list))
        .map(|(i, f)| (f.name.as_str(), i))
        .collect();
    let forms = [
        ("List.count", "List.__countAlone"),
        ("List.get", "List.__getAlone"),
        ("List.set", "List.__setAlone"),
        ("List.__setUnchecked", "List.__setAloneUnchecked"),
        ("List.add", "List.__addAlone"),
        ("List.removeLast", "List.__removeLastAlone"),
        ("List.clear", "List.__clearAlone"),
    ];
    forms.iter().filter_map(|(a, b)| Some((FuncId(*named.get(a)? as u32), FuncId(*named.get(b)? as u32)))).collect()
}

/// What is known of the lists in fields of the program.
pub(super) fn find(hir: &Hir) -> Found {
    let mut a = Alone::new(hir);
    a.candidates();
    let mut level = super::level::Level::new(hir);
    // The members of a value found to be copied may run after all.
    let mut read = HashSet::new();
    loop {
        let mut new: Vec<FuncId> = reached(hir, &a.values).into_iter().filter(|f| read.insert(*f)).collect();
        if new.is_empty() {
            break;
        }
        new.sort_unstable();
        for f in new {
            if let Some(body) = &hir.func(f).body {
                a.body(hir.func(f), body);
                level.body(f, body);
            }
        }
        a.settle();
    }
    let params = a.params(&read);
    Found { fields: a.fields, params, level: level.found(), values: a.values, read }
}

/// The expressions under `root`, `root` included; `lambdas` too.
pub(super) fn under(body: &Body, root: ExprId, lambdas: bool) -> Vec<ExprId> {
    let mut out = Vec::new();
    let mut left = vec![root];
    while let Some(e) = left.pop() {
        out.push(e);
        if lambdas || !matches!(body.expr(e).kind, ExprKind::Lambda { .. }) {
            left.extend(children(body, e));
        }
    }
    out
}

impl<'h> Alone<'h> {
    pub(super) fn new(hir: &'h Hir) -> Self {
        Alone {
            hir,
            fields: HashSet::new(),
            values: HashSet::new(),
            methods: HashMap::new(),
            takes: HashMap::new(),
            taking: None,
            fresh: HashMap::new(),
            quiet: HashMap::new(),
            quieting: None,
        }
    }

    /// Whether nothing but the variable `l` of `body` ever refers to its
    /// list: `body` makes it, uses it where it is, and at most gives it
    /// back.
    pub(super) fn local(&mut self, body: &Body, l: LocalId) -> bool {
        let Some(root) = body.root else { return false };
        if !self.plain_list(body.local(l).ty) || body.live_lanes.iter().any(|(_, x, _)| *x == l) {
            return false;
        }
        let results = self.results(body, root);
        self.kept(body, root, l, &results) && self.unheld(body, root, l)
    }

    /// The same for an `inout` parameter, as far as `body` goes.
    fn calm(&mut self, body: &Body, l: LocalId) -> bool {
        let Some(root) = body.root else { return false };
        !matches!(body.expr(root).kind, ExprKind::Local(x) if x == l)
            && !body.live_lanes.iter().any(|(_, x, _)| *x == l)
            && self.used_in_place(body, root, l, &HashSet::new())
            && self.unheld(body, root, l)
    }

    /// Whether `body` holds the list in the variable `l` nowhere while it
    /// changes it.
    fn unheld(&self, body: &Body, root: ExprId, l: LocalId) -> bool {
        under(body, root, true).into_iter().all(|e| {
            let named = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(x) if x == l);
            match &body.expr(e).kind {
                // Held as it is until the loop ends.
                ExprKind::ForEach { list, body: b, .. } => !named(*list) || !self.changes(body, *b, l),
                // Held while the other arguments are made.
                ExprKind::Call { receiver, args, .. } => {
                    let given = receiver.iter().chain(args.iter().map(|(_, a)| a)).filter(|e| named(**e)).count();
                    given == 0 || given == 1 && args.iter().all(|(_, a)| named(*a) || !self.changes(body, *a, l))
                }
                _ => true,
            }
        })
    }

    /// The `inout` parameters of the functions `read` that every call gives
    /// a list nothing else refers to, and that they use where it is.
    fn params(&mut self, read: &HashSet<FuncId>) -> HashSet<(FuncId, LocalId)> {
        let hir = self.hir;
        // What is called other than by its name may be given anything.
        let mut apart: HashSet<FuncId> = hir.exports.iter().chain(hir.interrupts.values()).copied().collect();
        apart.extend(hir.runtime_calls.values().chain(hir.late.values()).chain(hir.text_forms.values()));
        apart.extend(hir.gates.iter().chain(&hir.kernels).flat_map(|(a, b)| [*a, *b]));
        apart.extend(hir.adts.iter().flat_map(|a| &a.impls).flat_map(|i| &i.funcs));
        apart.extend(hir.virtuals.iter().chain(hir.overrides.keys()).chain(hir.show_methods.values()));
        let mut order: Vec<FuncId> = read.iter().copied().collect();
        order.sort_unstable();
        let mut out = HashSet::new();
        for &f in &order {
            let def = hir.func(f);
            let Some(body) = &def.body else { continue };
            let plain = matches!(def.kind, FuncKind::Free | FuncKind::Method { .. });
            if !plain || apart.contains(&f) {
                continue;
            }
            for &l in &body.params {
                let local = body.local(l);
                if local.inout && !local.is_self && !local.boxed && self.plain_list(local.ty) && self.calm(body, l) {
                    out.insert((f, l));
                }
            }
        }
        if out.is_empty() {
            return out;
        }
        // The calls, and the variables they give.
        loop {
            let before = out.len();
            for &f in &order {
                let Some(body) = &hir.func(f).body else { continue };
                for x in &body.exprs {
                    let ExprKind::Call { func, args, .. } = &x.kind else { continue };
                    let Some(callee) = &hir.func(*func).body else { continue };
                    for (p, a) in args {
                        let Some(&q) = callee.params.iter().filter(|l| !callee.local(**l).is_self).nth(*p) else {
                            continue;
                        };
                        if !out.contains(&(*func, q)) {
                            continue;
                        }
                        let own = match body.expr(*a).kind {
                            ExprKind::Local(l) => out.contains(&(f, l)) || self.local(body, l),
                            ExprKind::Field { .. } => self.field(body, *a).is_some(),
                            _ => false,
                        };
                        if !own {
                            out.remove(&(*func, q));
                        }
                    }
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// Whether `e` may change the list in the variable `l`.
    fn changes(&self, body: &Body, e: ExprId, l: LocalId) -> bool {
        let named = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(x) if x == l);
        under(body, e, true).into_iter().any(|e| match &body.expr(e).kind {
            ExprKind::Call { func, receiver, args, .. } => {
                let def = self.hir.func(*func);
                receiver.is_some_and(named) && matches!(def.kind, FuncKind::Method { mutates: true, .. })
                    || args.iter().any(|(p, a)| named(*a) && def.params.get(*p).is_none_or(|q| q.inout))
            }
            ExprKind::Block { stmts, .. } => {
                stmts.iter().any(|s| matches!(s, Stmt::Assign { target, .. } if named(*target)))
            }
            _ => false,
        })
    }

    /// Whether the compiler knows `adt` itself: a type of the prelude, or
    /// of the library outside its collections.
    fn built_in(&self, adt: AdtId) -> bool {
        let Some(ctor) = self.hir.funcs.get(self.hir.adt(adt).ctor.0 as usize) else { return true };
        let file = ctor.span.file;
        let package = self.hir.file_packages.get(file);
        file == self.hir.prelude_file
            || package.is_some_and(|p| p.starts_with("std.") && !p.starts_with("std.collections"))
    }

    /// Whether `ty` is a list of numbers, `Bool`s or `Char`s, or of values
    /// made of them. The `T` of generic code counts as one: its instances
    /// are told apart where they are compiled (`list_alone`).
    fn plain_list(&self, ty: Ty) -> bool {
        let Some((adt, args)) = self.hir.tys.adt_of(ty) else { return false };
        Some(adt) == self.hir.list && args.len() == 1 && self.plain(args[0], true)
    }

    /// Whether `ty` is a list of such lists, all its types known: what
    /// holds the rows is looked at as any list is, the rows are not.
    fn rows(&self, ty: Ty) -> bool {
        let Some((adt, args)) = self.hir.tys.adt_of(ty) else { return false };
        Some(adt) == self.hir.list
            && args.len() == 1
            && self
                .hir
                .tys
                .adt_of(args[0])
                .is_some_and(|(a, of)| Some(a) == self.hir.list && of.len() == 1 && self.plain(of[0], false))
    }

    /// Whether `ty` holds no references: with `open`, as far as it is known
    /// without its type parameters.
    fn plain(&self, ty: Ty, open: bool) -> bool {
        if let Some(inner) = self.hir.tys.inner(ty) {
            return self.plain(inner, open);
        }
        if let Some((a, args)) = self.hir.adt_of(ty) {
            let def = self.hir.adt(a);
            return def.kind == AdtKind::Value
                && Some(a) != self.hir.list
                && args.iter().all(|t| self.plain(*t, open))
                && def.fields.iter().all(|f| self.plain(f.ty, true));
        }
        matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char) || open && matches!(ty, Ty::Param(_))
    }

    fn candidates(&mut self) {
        let hir = self.hir;
        for (i, def) in hir.adts.iter().enumerate() {
            let adt = AdtId(i as u32);
            if def.kind == AdtKind::Enum || def.open || def.parent.is_some() || def.shared || self.built_in(adt) {
                continue;
            }
            for (k, f) in def.fields.iter().enumerate() {
                if !f.weak && (self.plain_list(f.ty) || self.rows(f.ty)) {
                    self.fields.insert((adt, k));
                    if def.kind == AdtKind::Value {
                        self.values.insert(adt);
                    }
                }
            }
        }
        loop {
            let before = self.values.len();
            for (i, def) in hir.adts.iter().enumerate() {
                let holds = |f: &hir::FieldDef| self.value(f.ty).is_some();
                if def.kind == AdtKind::Value && def.fields.iter().any(holds) {
                    self.values.insert(AdtId(i as u32));
                }
            }
            if self.values.len() == before {
                break;
            }
        }
        // One in an object, which code anywhere can reach while the value is
        // used, or in an enum.
        let mut held = Vec::new();
        for def in &hir.adts {
            let fields = def.variants.iter().flat_map(|v| &v.fields);
            for f in fields.chain(def.fields.iter().filter(|_| def.kind == AdtKind::Class)) {
                held.extend(self.value(f.ty));
            }
        }
        held.into_iter().for_each(|v| self.copied(v));
        self.settle();
    }

    /// The value type `ty` is, when it is one of those looked at.
    fn value(&self, ty: Ty) -> Option<AdtId> {
        self.hir.adt_of(ty).map(|(a, _)| a).filter(|a| self.values.contains(a))
    }

    /// Some code copies values of the type `adt`: they share their lists.
    fn copied(&mut self, adt: AdtId) {
        self.values.remove(&adt);
    }

    /// What copying a value copies with it.
    fn settle(&mut self) {
        loop {
            let mut gone = Vec::new();
            for (i, def) in self.hir.adts.iter().enumerate() {
                let adt = AdtId(i as u32);
                if def.kind == AdtKind::Value && !self.values.contains(&adt) {
                    gone.extend(def.fields.iter().filter_map(|f| self.value(f.ty)));
                }
            }
            if gone.is_empty() {
                break;
            }
            gone.into_iter().for_each(|v| self.copied(v));
        }
        let hir = self.hir;
        let values = &self.values;
        self.fields.retain(|(a, _)| hir.adt(*a).kind != AdtKind::Value || values.contains(a));
    }

    /// The field `e` reads, when it is one of those looked at.
    fn field(&self, body: &Body, e: ExprId) -> Option<(AdtId, usize)> {
        let ExprKind::Field { base, index } = body.expr(e).kind else { return None };
        let (a, _) = self.hir.adt_of(body.expr(base).ty)?;
        Some((a, index)).filter(|f| self.fields.contains(f))
    }

    /// `e`, used in a way that may share what it is.
    fn shares(&mut self, body: &Body, e: ExprId) {
        if let Some(f) = self.field(body, e) {
            self.fields.remove(&f);
        }
        if let Some(v) = self.value(body.expr(e).ty) {
            self.copied(v);
        }
    }

    fn body(&mut self, def: &FuncDef, body: &Body) {
        let Some(root) = body.root else { return };
        for l in &body.locals {
            if l.boxed
                && let Some(v) = self.value(l.ty)
            {
                self.copied(v);
            }
        }
        for p in &body.pats {
            if let PatKind::Fields { adt, .. } = p.kind {
                self.fields.retain(|(a, _)| *a != adt);
                self.copied(adt);
            }
        }
        let results = self.results(body, root);
        if self.value(body.expr(root).ty).is_some() || self.field(body, root).is_some() {
            self.given(body, root, &results);
        }
        let mut all = under(body, root, true);
        for (_, _, written) in &body.live_lanes {
            all.extend(under(body, *written, true));
        }
        for e in all {
            self.used(def, body, e, &results);
        }
    }

    /// The expressions whose value `body` gives, those of its lambdas apart.
    fn results(&self, body: &Body, root: ExprId) -> HashSet<ExprId> {
        let mut left = vec![root];
        for e in under(body, root, false) {
            if let ExprKind::Return(Some(v)) = body.expr(e).kind {
                left.push(v);
            }
        }
        let mut out = HashSet::new();
        while let Some(e) = left.pop() {
            if !out.insert(e) {
                continue;
            }
            match &body.expr(e).kind {
                ExprKind::Block { tail, .. } => left.extend(tail.iter().copied()),
                ExprKind::If { then, els, .. } => {
                    left.push(*then);
                    left.extend(els.iter().copied());
                }
                ExprKind::Match { arms, .. } => left.extend(arms.iter().map(|a| a.body)),
                _ => {}
            }
        }
        out
    }

    /// `e` is among `results`: a value is given away when it was made here.
    fn given(&mut self, body: &Body, e: ExprId, results: &HashSet<ExprId>) {
        let ok = match &body.expr(e).kind {
            ExprKind::Block { .. } | ExprKind::If { .. } | ExprKind::Match { .. } => results.contains(&e),
            ExprKind::Local(l) => {
                let def = body.local(*l);
                results.contains(&e) && !def.is_self && !def.inout && !body.params.contains(l)
            }
            _ => self.made(body, e),
        };
        if !ok {
            self.shares(body, e);
        }
    }

    /// Whether the value `e` is new: nothing else has its lists.
    fn made(&mut self, body: &Body, e: ExprId) -> bool {
        match body.expr(e).kind {
            ExprKind::Call { func, .. } => self.makes(func),
            ExprKind::New { .. } => true,
            _ => false,
        }
    }

    /// Whether the list `e` is new, in a block that can be written.
    fn new_list(&mut self, body: &Body, e: ExprId) -> bool {
        match &body.expr(e).kind {
            // One of literals alone may be a constant (`fixed_list`).
            ExprKind::ListLit(elems) => {
                elems.is_empty() || elems.iter().any(|x| !matches!(body.expr(*x).kind, ExprKind::Lit(_)))
            }
            ExprKind::Call { func, args, .. } => {
                let kind = &self.hir.func(*func).kind;
                let list = matches!(kind, FuncKind::Ctor { adt } if Some(*adt) == self.hir.list);
                list && args.is_empty() || self.makes(*func)
            }
            _ => false,
        }
    }

    /// Whether what `f` returns, a list of numbers or a value looked at, is
    /// always made by it.
    fn makes(&mut self, f: FuncId) -> bool {
        if let Some(known) = self.fresh.get(&f) {
            return *known;
        }
        self.fresh.insert(f, false);
        let hir = self.hir;
        let def = hir.func(f);
        let found = !matches!(def.kind, FuncKind::Trait { .. })
            && !hir.virtuals.contains(&f)
            && !hir.lazy_lets.contains_key(&f)
            && def.body.as_ref().is_some_and(|b| self.all_made(b));
        self.fresh.insert(f, found);
        found
    }

    fn all_made(&mut self, body: &Body) -> bool {
        let Some(root) = body.root else { return false };
        let results = self.results(body, root);
        let mut leaves = 0;
        for &e in &results {
            let ok = match &body.expr(e).kind {
                ExprKind::Block { tail: Some(_), .. } | ExprKind::If { .. } | ExprKind::Match { .. } => true,
                _ if body.expr(e).ty == Ty::Never => true,
                ExprKind::Block { .. } | ExprKind::Return(_) => true,
                ExprKind::Local(l) => {
                    leaves += 1;
                    match self.value(body.expr(e).ty) {
                        // Every use of a value is looked at in `body`.
                        Some(_) => !body.local(*l).is_self && !body.local(*l).inout && !body.params.contains(l),
                        None => self.kept(body, root, *l, &results),
                    }
                }
                ExprKind::New { adt, .. } => {
                    leaves += 1;
                    self.values.contains(adt)
                }
                _ => {
                    leaves += 1;
                    self.new_list(body, e)
                }
            };
            if !ok {
                return false;
            }
        }
        leaves > 0
    }

    /// Whether the list in the variable `l` is one that `body` made and
    /// shares with nothing until it returns it.
    fn kept(&mut self, body: &Body, root: ExprId, l: LocalId, results: &HashSet<ExprId>) -> bool {
        let def = body.local(l);
        let own = !def.boxed && !def.inout && !def.is_self && !body.params.contains(&l);
        own && self.used_in_place(body, root, l, results)
    }

    /// Whether the function `f` uses the list that is its parameter `p`
    /// where it is, and keeps nothing of it.
    fn takes_in_place(&mut self, f: FuncId, p: usize) -> bool {
        if self.taking == Some((f, p)) {
            return true;
        }
        if let Some(known) = self.takes.get(&(f, p)) {
            return *known;
        }
        self.takes.insert((f, p), false);
        let hir = self.hir;
        let def = hir.func(f);
        let plain = !matches!(def.kind, FuncKind::Trait { .. } | FuncKind::Ctor { .. }) && !hir.virtuals.contains(&f);
        let Some(body) = def.body.as_ref().filter(|_| plain) else { return false };
        let named = body.params.iter().filter(|l| !body.local(**l).is_self).nth(p);
        let (Some(&l), Some(root), Some(q)) = (named, body.root, def.params.get(p)) else { return false };
        let outer = self.taking.replace((f, p));
        let found = self.plain_list(q.ty)
            && !q.lazy
            && !q.variadic
            && !body.local(l).boxed
            && !matches!(body.expr(root).kind, ExprKind::Local(x) if x == l)
            && self.used_in_place(body, root, l, &HashSet::new());
        self.taking = outer;
        self.takes.insert((f, p), found);
        found
    }

    /// Whether `body` uses the list in the variable `l` only where it is,
    /// and where it is given back.
    fn used_in_place(&mut self, body: &Body, root: ExprId, l: LocalId, results: &HashSet<ExprId>) -> bool {
        let is_l = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(x) if x == l);
        for e in under(body, root, true) {
            let ok = match &body.expr(e).kind {
                ExprKind::Lambda { captures, .. } => !captures.contains(&l),
                ExprKind::Call { func, receiver, args, .. } => {
                    let handed = args.iter().all(|(p, a)| !is_l(*a) || self.takes_in_place(*func, *p));
                    // Lent as it is, the list is held while the function
                    // runs: nothing may change what others see meanwhile,
                    // nor while the other arguments are made.
                    let lent = args
                        .iter()
                        .any(|(p, a)| is_l(*a) && !self.hir.func(*func).params.get(*p).is_some_and(|q| q.inout));
                    let calm = !lent
                        || self.quiet(*func)
                            && receiver.iter().chain(args.iter().map(|(_, a)| a)).all(|a| self.still(body, *a, false));
                    handed && calm && (!receiver.is_some_and(is_l) || self.of_list(*func))
                }
                ExprKind::ForEach { .. } => true,
                ExprKind::Block { stmts, tail } => {
                    tail.is_none_or(|t| !is_l(t) || results.contains(&t))
                        && stmts.iter().all(|s| match s {
                            Stmt::Let { local, init: Some(v) } if *local == l => self.new_list(body, *v),
                            Stmt::Let { init, .. } => !init.is_some_and(is_l),
                            Stmt::Assign { target, value } if is_l(*target) => self.new_list(body, *value),
                            Stmt::Assign { value, .. } => !is_l(*value),
                            Stmt::CompoundAssign { target, value, .. } => !is_l(*target) && !is_l(*value),
                            Stmt::Expr(x) => !is_l(*x),
                            Stmt::Use { .. } => false,
                        })
                }
                _ => children(body, e).iter().all(|c| !is_l(*c) || results.contains(c)),
            };
            if !ok {
                return false;
            }
        }
        true
    }

    /// Whether the method `f` of `List` keeps nothing of the list, which is
    /// of numbers, and calls nothing given to it.
    fn of_list(&mut self, f: FuncId) -> bool {
        if let Some(known) = self.methods.get(&f) {
            return *known;
        }
        self.methods.insert(f, false);
        let hir = self.hir;
        let def = hir.func(f);
        let FuncKind::Method { adt, mutates } = def.kind else { return false };
        if Some(adt) != hir.list {
            return false;
        }
        let Some(body) = &def.body else { return false };
        let Some(root) = body.root else { return false };
        let found = if super::is_intrinsic(body, root) {
            let name = def.name.rsplit('.').next().unwrap_or("");
            if mutates { WRITES.contains(&name) } else { READS.contains(&name) }
        } else {
            self.quiet(f) && self.self_in_place(body, root)
        };
        self.methods.insert(f, found);
        found
    }

    /// Whether `body`, a method's, uses `self` only through methods of its.
    fn self_in_place(&mut self, body: &Body, root: ExprId) -> bool {
        let is_self = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(x) if body.local(x).is_self);
        if is_self(root) {
            return false;
        }
        under(body, root, true).into_iter().all(|e| match &body.expr(e).kind {
            ExprKind::Call { func, receiver, args, .. } => {
                !args.iter().any(|(_, a)| is_self(*a)) && (!receiver.is_some_and(is_self) || self.of_list(*func))
            }
            ExprKind::ForEach { list, body: b, .. } => {
                !is_self(*b) && (!is_self(*list) || !self.changes_self(body, *b))
            }
            _ => !children(body, e).iter().any(|c| is_self(*c)),
        })
    }

    /// Whether `e` calls a method of `self` that changes it.
    fn changes_self(&self, body: &Body, e: ExprId) -> bool {
        under(body, e, true).into_iter().any(|e| {
            matches!(body.expr(e).kind, ExprKind::Call { func, receiver: Some(r), .. }
                if matches!(self.hir.func(func).kind, FuncKind::Method { mutates: true, .. })
                    && matches!(body.expr(r).kind, ExprKind::Local(x) if body.local(x).is_self))
        })
    }

    /// Whether the value `a`, given as it is to the parameter `p` of `func`,
    /// is only lent: the function has it for the call and no longer (what
    /// it does with the parameter is looked at in its own body, where a
    /// copy of it ends what its type's lists have), a parameter is never
    /// changed, and nothing else in the call changes the variable `a` is
    /// in. So the lists of the value are still its alone when the call
    /// returns.
    fn lent_value(
        &mut self,
        body: &Body,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        p: usize,
        a: ExprId,
    ) -> bool {
        let hir = self.hir;
        let callee = hir.func(func);
        let Some(q) = callee.params.get(p) else { return false };
        let plain = !matches!(callee.kind, FuncKind::Trait { .. } | FuncKind::Ctor { .. })
            && !hir.virtuals.contains(&func)
            && !hir.lazy_lets.contains_key(&func)
            && callee.body.is_some();
        if !plain || q.inout || q.lazy || q.variadic || self.value(q.ty) != self.value(body.expr(a).ty) {
            return false;
        }
        let Some(root) = root_of(body, a).filter(|_| in_place(body, a)) else { return false };
        if body.local(root).boxed {
            return false;
        }
        // Nothing else in the call changes the variable, and nothing runs
        // code that is not looked at.
        let mutates = matches!(callee.kind, FuncKind::Method { mutates: true, .. });
        if receiver.is_some_and(|r| mutates && root_of(body, r) == Some(root) || self.changes_in(body, r, root)) {
            return false;
        }
        args.iter().all(|&(at, x)| {
            let inout = callee.params.get(at).is_some_and(|q| q.inout);
            !(inout && root_of(body, x) == Some(root)) && !self.changes_in(body, x, root) && self.still(body, x, false)
        })
    }

    /// Whether evaluating `e` may change the variable `root` or what is in
    /// it.
    fn changes_in(&self, body: &Body, e: ExprId, root: LocalId) -> bool {
        under(body, e, true).into_iter().any(|x| match &body.expr(x).kind {
            ExprKind::Call { func, receiver, args, .. } => {
                let callee = self.hir.func(*func);
                let mutates = matches!(callee.kind, FuncKind::Method { mutates: true, .. });
                receiver.is_some_and(|r| mutates && root_of(body, r) == Some(root))
                    || args.iter().any(|&(at, a)| {
                        callee.params.get(at).is_some_and(|q| q.inout) && root_of(body, a) == Some(root)
                    })
            }
            ExprKind::Block { stmts, .. } => stmts.iter().any(|s| match s {
                Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } => {
                    root_of(body, *target) == Some(root)
                }
                _ => false,
            }),
            ExprKind::Lambda { captures, .. } => captures.contains(&root),
            _ => false,
        })
    }

    /// Whether calling `f` changes only its own variables, and its receiver
    /// when it is a method that changes it.
    fn quiet(&mut self, f: FuncId) -> bool {
        if self.quieting == Some(f) {
            return true;
        }
        if let Some(known) = self.quiet.get(&f) {
            return *known;
        }
        self.quiet.insert(f, false);
        let outer = self.quieting.replace(f);
        let hir = self.hir;
        let def = hir.func(f);
        // Making a value makes no object, nor do its fields' first values.
        let made = matches!(def.kind, FuncKind::Ctor { adt } if hir.adt(adt).kind == AdtKind::Class);
        let found = !made
            && !matches!(def.kind, FuncKind::Trait { .. })
            && !hir.virtuals.contains(&f)
            && !hir.lazy_lets.contains_key(&f)
            && def.body.as_ref().is_some_and(|b| b.root.is_some_and(|r| self.still(b, r, true)));
        self.quieting = outer;
        self.quiet.insert(f, found);
        found
    }

    /// Whether evaluating `e` changes nothing but variables of `body`, and
    /// makes and lets go of no object. With `given`, the functions that
    /// `body` takes are such too: its caller sees to it.
    fn still(&mut self, body: &Body, e: ExprId, given: bool) -> bool {
        let function = |l: &LocalId| matches!(body.local(*l).ty, Ty::Fn(_));
        let taken = |l: &LocalId| !function(l) || given && body.params.contains(l);
        let plain = |t: Ty| matches!(t, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char);
        let ok = match &body.expr(e).kind {
            ExprKind::Lit(_)
            | ExprKind::SizeParam(_)
            | ExprKind::Variant { .. }
            | ExprKind::New { .. }
            | ExprKind::Lambda { .. }
            | ExprKind::Unary(..)
            | ExprKind::Binary(..)
            | ExprKind::Logic(..)
            | ExprKind::Lift(_)
            | ExprKind::NonNull(_)
            | ExprKind::IsNull { .. }
            | ExprKind::Elvis { .. }
            | ExprKind::If { .. }
            | ExprKind::Match { .. }
            | ExprKind::While { .. }
            | ExprKind::ForRange { .. }
            | ExprKind::ForEach { .. }
            | ExprKind::Return(_)
            | ExprKind::Break(_)
            | ExprKind::Continue(_) => true,
            ExprKind::Local(l) => taken(l),
            ExprKind::Field { .. } => !matches!(body.expr(e).ty, Ty::Fn(_)),
            ExprKind::CallValue { callee, .. } => match &body.expr(*callee).kind {
                ExprKind::Local(l) => function(l) && taken(l),
                _ => false,
            },
            ExprKind::Interp(parts) => parts.iter().all(|p| match p {
                hir::InterpPart::Expr(x) => plain(body.expr(*x).ty) || body.expr(*x).ty == Ty::Str,
                hir::InterpPart::Text(_) => true,
            }),
            ExprKind::Builtin(b, _) => {
                use hir::Builtin as B;
                matches!(b, B::Convert | B::ByteCount | B::CharCount | B::Require | B::Assert | B::Fail)
            }
            ExprKind::Block { stmts, .. } => stmts.iter().all(|s| match s {
                Stmt::Let { .. } | Stmt::Expr(_) => true,
                Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } => {
                    matches!(body.expr(*target).kind, ExprKind::Local(_)) && plain(body.expr(*target).ty)
                }
                Stmt::Use { .. } => false,
            }),
            ExprKind::Call { func, receiver, defaults, .. } => {
                let mutates = matches!(self.hir.func(*func).kind, FuncKind::Method { mutates: true, .. });
                let params = &self.hir.func(*func).params;
                let given: Vec<_> = defaults.iter().map(|p| params.get(*p).and_then(|p| p.default)).collect();
                given.into_iter().all(|d| d.is_some_and(|d| self.quiet(d)))
                    && (!mutates
                        || receiver.is_some_and(|r| {
                            matches!(body.expr(r).kind, ExprKind::Local(_)) && self.lets_go_quietly(body.expr(r).ty)
                        }))
                    && (self.of_list(*func) || self.quiet(*func))
            }
            _ => false,
        };
        ok && children(body, e).into_iter().all(|c| self.still(body, c, given))
    }

    /// Whether changing a `ty` runs nothing: an element that a list lets go
    /// of may have a `close()`.
    fn lets_go_quietly(&self, ty: Ty) -> bool {
        let list = self.hir.adt_of(ty).filter(|(a, _)| Some(*a) == self.hir.list);
        list.is_none_or(|(_, of)| of.iter().all(|t| self.plain(*t, false)))
    }

    /// What the expression `e` of `body` does with those directly under it.
    fn used(&mut self, def: &FuncDef, body: &Body, e: ExprId, results: &HashSet<ExprId>) {
        let looked = |a: &Self, c: ExprId| a.field(body, c).is_some() || a.value(body.expr(c).ty).is_some();
        match &body.expr(e).kind {
            // A part of a value, in its place.
            ExprKind::Field { base, .. } if self.value(body.expr(*base).ty).is_some() => {
                if !in_place(body, *base) && !self.made(body, *base) {
                    self.shares(body, *base);
                }
            }
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                self.call(body, *func, *receiver, args, defaults);
            }
            ExprKind::New { adt, fields } => {
                for (i, &f) in fields.iter().enumerate() {
                    let (list, value) = (self.fields.contains(&(*adt, i)), self.value(body.expr(f).ty));
                    // A parameter of the constructor, whose calls are looked
                    // at where they are, and that is used for nothing else.
                    // So is a variable that has the field's first value.
                    let handed = matches!(def.kind, FuncKind::Ctor { adt: a } if a == *adt)
                        && matches!(body.expr(f).kind, ExprKind::Local(l) if once(body, l)
                            && (body.params.contains(&l) || !list || self.starts_new(body, l)));
                    if handed {
                        continue;
                    }
                    if list && !self.new_list(body, f) {
                        self.fields.remove(&(*adt, i));
                    }
                    // One in a tuple is copied with it, which nothing here
                    // looks at.
                    if self.field(body, f).is_some()
                        || value.is_some() && !(self.values.contains(adt) && self.made(body, f))
                    {
                        self.shares(body, f);
                    }
                }
            }
            ExprKind::Block { stmts, tail } => {
                for s in stmts {
                    match s {
                        Stmt::Let { init: Some(v), .. } | Stmt::Expr(v) => self.moved(body, *v),
                        Stmt::Let { init: None, .. } => {}
                        Stmt::Use { init, .. } => self.shares(body, *init),
                        Stmt::Assign { target, value } => {
                            if let Some(f) = self.field(body, *target)
                                && !self.new_list(body, *value)
                            {
                                self.fields.remove(&f);
                            }
                            self.moved(body, *value);
                        }
                        Stmt::CompoundAssign { target, value, .. } => {
                            self.shares(body, *target);
                            self.shares(body, *value);
                        }
                    }
                }
                if let Some(t) = tail
                    && looked(self, *t)
                {
                    self.given(body, *t, results);
                }
            }
            ExprKind::If { cond, then, els } => {
                self.shares(body, *cond);
                for t in [Some(*then), *els].into_iter().flatten() {
                    if looked(self, t) {
                        self.given(body, t, results);
                    }
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                if let Some(s) = scrutinee {
                    self.shares(body, *s);
                }
                for a in arms {
                    if looked(self, a.body) {
                        self.given(body, a.body, results);
                    }
                }
            }
            ExprKind::Return(Some(v)) => {
                if looked(self, *v) {
                    self.given(body, *v, results);
                }
            }
            // The list is held as it is until the loop ends.
            ExprKind::ForEach { list, body: b, .. } => {
                self.shares(body, *b);
                if self.value(body.expr(*list).ty).is_some() || looked(self, *list) && !self.still(body, *b, false) {
                    self.shares(body, *list);
                }
            }
            ExprKind::Lambda { captures, body: b, .. } => {
                self.shares(body, *b);
                for l in captures {
                    if let Some(v) = self.value(body.local(*l).ty) {
                        self.copied(v);
                    }
                }
            }
            _ => {
                for c in children(body, e) {
                    self.shares(body, c);
                }
            }
        }
    }

    /// Whether the variable `l`, which nothing changes, starts with a new
    /// list.
    fn starts_new(&mut self, body: &Body, l: LocalId) -> bool {
        let Some(root) = body.root else { return false };
        under(body, root, false).into_iter().any(|e| {
            let ExprKind::Block { stmts, .. } = &body.expr(e).kind else { return false };
            stmts
                .iter()
                .any(|s| matches!(s, Stmt::Let { local, init: Some(v) } if *local == l && self.new_list(body, *v)))
        })
    }

    /// `e` is put in a variable or a field, or let go of.
    fn moved(&mut self, body: &Body, e: ExprId) {
        if self.field(body, e).is_some() || self.value(body.expr(e).ty).is_some() && !self.made(body, e) {
            self.shares(body, e);
        }
    }

    fn call(
        &mut self,
        body: &Body,
        func: FuncId,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
    ) {
        let callee = self.hir.func(func);
        if let Some(r) = receiver {
            let mutates = matches!(callee.kind, FuncKind::Method { mutates: true, .. });
            // What a method reads stays as it was when the call began, and
            // nothing else changes what it is changing: the arguments are
            // there when it starts, but for the functions among them.
            let looked = self.field(body, r).is_some() || self.value(body.expr(r).ty).is_some();
            let calm = !looked
                || args.iter().all(|&(p, a)| {
                    let runs = matches!(body.expr(a).ty, Ty::Fn(_)) || callee.params.get(p).is_some_and(|q| q.lazy);
                    mutates && !runs || self.still(body, a, false)
                });
            if self.field(body, r).is_some() {
                if !calm || !self.of_list(func) {
                    self.shares(body, r);
                }
            } else if let Some(v) = self.value(body.expr(r).ty) {
                let own = matches!(callee.kind, FuncKind::Method { adt, .. } if adt == v);
                if !own || !calm || !(in_place(body, r) || self.made(body, r)) {
                    self.shares(body, r);
                }
            }
        }
        let made = |p: usize| match callee.kind {
            FuncKind::Ctor { adt } => Some((adt, p)),
            _ => None,
        };
        for &(p, a) in args {
            if self.field(body, a).is_some() {
                let inout = callee.params.get(p).is_some_and(|q| q.inout);
                let calm = inout || self.quiet(func) && args.iter().all(|(_, a)| self.still(body, *a, false));
                if !calm || !self.takes_in_place(func, p) {
                    self.shares(body, a);
                }
            }
            if let Some(v) = self.value(body.expr(a).ty) {
                let q = callee.params.get(p);
                let ok = q.is_some_and(|q| {
                    self.value(q.ty) == Some(v)
                        && !q.lazy
                        && !q.variadic
                        && if q.inout { in_place(body, a) } else { self.made(body, a) }
                });
                if !ok && !self.lent_value(body, func, receiver, args, p, a) {
                    self.shares(body, a);
                }
            }
            if let Some(f) = made(p).and_then(|f| self.filled_by(f))
                && !self.new_list(body, a)
            {
                self.fields.remove(&f);
            }
        }
        for &p in defaults {
            let Some(d) = callee.params.get(p).and_then(|q| q.default) else { continue };
            if let Some(f) = made(p).and_then(|f| self.filled_by(f))
                && !self.makes(d)
            {
                self.fields.remove(&f);
            }
        }
    }

    /// The field looked at that the parameter `p` of the constructor of
    /// `adt` is put in as it is.
    fn filled_by(&self, (adt, p): (AdtId, usize)) -> Option<(AdtId, usize)> {
        let body = self.hir.func(self.hir.adt(adt).ctor).body.as_ref()?;
        let l = *body.params.get(p)?;
        for e in under(body, body.root?, true) {
            if let ExprKind::New { adt: a, fields } = &body.expr(e).kind
                && *a == adt
            {
                let at = fields.iter().position(|f| matches!(body.expr(*f).kind, ExprKind::Local(x) if x == l))?;
                return Some((adt, at)).filter(|f| self.fields.contains(f));
            }
        }
        None
    }
}

/// Whether `e` names a place: a variable, or a field of one.
/// The variable that `e` is, is a part of, or reads an element of.
fn root_of(body: &Body, e: ExprId) -> Option<LocalId> {
    match &body.expr(e).kind {
        ExprKind::Local(l) => Some(*l),
        ExprKind::Field { base, .. } => root_of(body, *base),
        ExprKind::Call { receiver: Some(r), .. } => root_of(body, *r),
        _ => None,
    }
}

fn in_place(body: &Body, e: ExprId) -> bool {
    match body.expr(e).kind {
        ExprKind::Local(_) => true,
        ExprKind::Field { base, .. } => in_place(body, base),
        _ => false,
    }
}

/// Whether `body` names the variable `l` in one place alone.
pub(super) fn once(body: &Body, l: LocalId) -> bool {
    let Some(root) = body.root else { return false };
    let all = under(body, root, true);
    all.iter().filter(|e| matches!(body.expr(**e).kind, ExprKind::Local(x) if x == l)).count() == 1
}
