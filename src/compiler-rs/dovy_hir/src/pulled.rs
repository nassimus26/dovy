// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The sequences that a task pulls (chapters 11.5 and 28.7). `buffer`,
//! `merge` and the other concurrent stages of a `Seq` run what comes before
//! them in a fiber of its own: the functions given to `map`, `filter` and
//! the like run there, so what they use must be safe to share, as in an
//! `async` block. The type of a sequence does not say what its functions
//! captured, so this pass follows each sequence that is handed over back to
//! the lambdas it was made of: through variables, through what functions
//! return, and through the parameters of functions that hand them over in
//! turn, whose callers are asked. A sequence that is handed over belongs to
//! its task from then on, so it is not used again either.
//!
//! An object a function makes for the sequence it returns is not refused:
//! nothing else reaches it once the function has returned.
//!
//! The compiler written in Dovy does the same in
//! `src/compiler/src/check/pulled.dovy`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::effects::children;
use crate::sharing::Pass;
use crate::{
    AdtId, Body, Diagnostic, ExprId, ExprKind, FuncId, FuncKind, Hir, LocalId, ParamId, PatId, PatKind, Stmt, Ty,
};

/// The prelude's functions whose task pulls their first parameter. All its
/// concurrent stages call one of them.
const PULLS: [&str; 3] = ["pump", "mapInOrder", "mapAsReady"];

/// The object a method is called on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum On {
    /// Of this type, or of one that extends it.
    Type(AdtId),
    /// Of the type given for this parameter.
    Param(ParamId),
    /// Of any type that implements the trait.
    Any,
}

/// What of a value another fiber reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Reach {
    /// The value itself, with all it holds.
    Whole,
    /// Only the sequences and functions read out of it.
    Inside,
}

/// What a sequence was made of, seen from the function it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Origin {
    /// A parameter, by its place, `self` first: what is given for it counts.
    Param(usize, Reach),
    /// An object or a `var` that a function of the sequence uses.
    Used(LocalId),
    /// A variable that holds the sequence itself.
    Seq(LocalId),
}

/// What the pass reads of a body, once.
#[derive(Default)]
struct Facts {
    calls: Vec<ExprId>,
    returned: Vec<ExprId>,
    /// What each variable is given, wherever it is.
    given: HashMap<LocalId, Vec<ExprId>>,
    /// What the methods called on each variable are given.
    kept_in: HashMap<LocalId, Vec<ExprId>>,
}

/// The expressions and variables that `origins` has looked at.
#[derive(Default)]
struct Seen {
    exprs: HashSet<(ExprId, Reach)>,
    locals: HashSet<(LocalId, Reach)>,
}

struct Pulled<'p, 'a> {
    pass: &'p mut Pass<'a>,
    facts: HashMap<FuncId, Facts>,
    replaced: HashMap<FuncId, Vec<FuncId>>,
    /// The functions that may run for a call of each on such an object, once
    /// asked.
    reached: HashMap<(FuncId, On), Vec<FuncId>>,
    /// The types the program gives each type parameter.
    types: HashMap<ParamId, BTreeSet<On>>,
    /// What the result of a function may hold of its parameters.
    kept: HashMap<(FuncId, Reach), BTreeSet<(usize, Reach)>>,
    /// The results worked out in this round.
    fresh: HashSet<(FuncId, Reach)>,
    /// The parameters a function hands to a task.
    hands: BTreeMap<FuncId, BTreeSet<(usize, Reach)>>,
    changed: bool,
}

/// Reports the sequences handed to a task whose functions use what is not
/// safe to share, and tells `pass` of the type parameters they depend on.
pub(crate) fn check(pass: &mut Pass, diags: &mut Vec<Diagnostic>) {
    let hir = pass.hir;
    let mut replaced: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
    for f in hir.overrides.keys() {
        let mut at = *f;
        while let Some(up) = hir.overrides.get(&at) {
            replaced.entry(*up).or_default().push(*f);
            at = *up;
        }
    }
    replaced.values_mut().for_each(|all| all.sort());
    let mut hands = BTreeMap::new();
    for (i, f) in hir.funcs.iter().enumerate() {
        if f.span.file == hir.prelude_file && f.kind == FuncKind::Free && PULLS.contains(&f.name.as_str()) {
            hands.insert(FuncId(i as u32), BTreeSet::from([(0, Reach::Whole)]));
        }
    }
    let mut h = Pulled {
        pass,
        facts: HashMap::new(),
        replaced,
        reached: HashMap::new(),
        types: given_types(hir),
        kept: HashMap::new(),
        fresh: HashSet::new(),
        hands,
        changed: true,
    };
    for (i, f) in hir.funcs.iter().enumerate() {
        if let Some(body) = &f.body
            && let Some(root) = body.root
        {
            let mut facts = Facts::default();
            gather(body, root, false, &mut facts);
            facts.returned.push(root);
            h.facts.insert(FuncId(i as u32), facts);
        }
    }
    while std::mem::take(&mut h.changed) {
        h.fresh.clear();
        h.sites(None);
    }
    h.sites(Some(diags));
}

/// The types that the calls of the program give each type parameter, also
/// through the parameters of the functions that call.
fn given_types(hir: &Hir) -> HashMap<ParamId, BTreeSet<On>> {
    let mut out: HashMap<ParamId, BTreeSet<On>> = HashMap::new();
    for f in &hir.funcs {
        let (Some(body), prelude) = (&f.body, f.span.file == hir.prelude_file) else { continue };
        for e in &body.exprs {
            let ExprKind::Call { func, targs, .. } = &e.kind else { continue };
            // The prelude gives its functions no type of the program.
            if targs.is_empty() || (prelude && targs.iter().all(|t| !hir.has_params(*t))) {
                continue;
            }
            for (p, t) in hir.func(*func).generics.iter().zip(targs) {
                out.entry(*p).or_default().insert(on(&hir.tys, *t));
            }
        }
    }
    loop {
        let mut more: Vec<(ParamId, On)> = Vec::new();
        for (p, all) in &out {
            let through = all.iter().filter_map(|o| match o {
                On::Param(q) => out.get(q),
                _ => None,
            });
            more.extend(through.flatten().filter(|o| !all.contains(*o)).map(|o| (*p, *o)));
        }
        if more.is_empty() {
            return out;
        }
        for (p, o) in more {
            out.entry(p).or_default().insert(o);
        }
    }
}

fn on(tys: &crate::TyTable, ty: Ty) -> On {
    match (ty, tys.adt_of(ty)) {
        (Ty::Param(p), _) => On::Param(p),
        (_, Some((a, _))) => On::Type(a),
        _ => On::Any,
    }
}

/// The calls of a body, what it returns and what its variables are given.
/// `inner`: `e` is in a lambda, whose `return` is its own.
fn gather(body: &Body, e: ExprId, inner: bool, out: &mut Facts) {
    let expr = body.expr(e);
    let mut inner = inner;
    match &expr.kind {
        ExprKind::Lambda { .. } => inner = true,
        ExprKind::Return(Some(v)) if !inner => out.returned.push(*v),
        ExprKind::Call { receiver, args, .. } => {
            out.calls.push(e);
            let all: Vec<ExprId> = receiver.iter().copied().chain(args.iter().map(|(_, a)| *a)).collect();
            for (i, a) in all.iter().enumerate() {
                let others = || all.iter().enumerate().filter(move |(j, _)| *j != i).map(|(_, x)| *x);
                // A lambda is given what the function it is given to has.
                if let ExprKind::Lambda { params, .. } = &body.expr(*a).kind {
                    for p in params {
                        out.given.entry(*p).or_default().extend(others());
                    }
                }
            }
            // What an object is given by a call of its method may be kept in it.
            if let Some(l) = receiver.and_then(|r| root_of(body, r)) {
                out.kept_in.entry(l).or_default().extend(args.iter().map(|(_, a)| *a));
            }
        }
        ExprKind::Block { stmts, .. } => {
            for s in stmts {
                match s {
                    Stmt::Let { local, init: Some(v) } | Stmt::Use { local, init: v, .. } => {
                        out.given.entry(*local).or_default().push(*v)
                    }
                    Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                        if let Some(l) = root_of(body, *target) {
                            out.given.entry(l).or_default().push(*value);
                        }
                    }
                    _ => {}
                }
            }
        }
        ExprKind::ForEach { var, list, .. } => out.given.entry(*var).or_default().push(*list),
        ExprKind::SafeAccess { base, tmp, .. } => out.given.entry(*tmp).or_default().push(*base),
        ExprKind::Match { scrutinee: Some(x), arms } => {
            for p in arms.iter().filter_map(|a| a.pat) {
                bound(body, p, *x, out);
            }
        }
        ExprKind::Matches { value, pat } => bound(body, *pat, *value, out),
        _ => {}
    }
    for c in children(body, e) {
        gather(body, c, inner, out);
    }
}

/// Records that the names of the pattern `p` are given parts of `x`.
fn bound(body: &Body, p: PatId, x: ExprId, out: &mut Facts) {
    let mut to = |l: LocalId| out.given.entry(l).or_default().push(x);
    match &body.pats[p.0 as usize].kind {
        PatKind::Bind(l) => to(*l),
        PatKind::Type { bind: Some(l), .. } => to(*l),
        PatKind::List { before, after, whole, .. } => {
            whole.iter().for_each(|l| to(*l));
            before.iter().chain(after).for_each(|q| bound(body, *q, x, out));
        }
        PatKind::Variant { fields, .. } | PatKind::Fields { fields, .. } => {
            fields.iter().for_each(|(_, q)| bound(body, *q, x, out))
        }
        PatKind::Or(all) => all.iter().for_each(|q| bound(body, *q, x, out)),
        PatKind::Some(q) => bound(body, *q, x, out),
        _ => {}
    }
}

/// The variable that `e` reads, or reads a part of.
fn root_of(body: &Body, e: ExprId) -> Option<LocalId> {
    match &body.expr(e).kind {
        ExprKind::Local(l) => Some(*l),
        ExprKind::Field { base: x, .. }
        | ExprKind::NonNull(x)
        | ExprKind::Upcast(x)
        | ExprKind::Downcast(x)
        | ExprKind::ToDyn(x)
        | ExprKind::Lift(x) => root_of(body, *x),
        _ => None,
    }
}

impl Pulled<'_, '_> {
    /// Every call that hands a sequence over: the parameters it comes from
    /// are the caller's to answer for, and the rest is reported to `diags`.
    fn sites(&mut self, mut diags: Option<&mut Vec<Diagnostic>>) {
        let hir = self.pass.hir;
        for (i, def) in hir.funcs.iter().enumerate() {
            let func = FuncId(i as u32);
            let Some(body) = &def.body else { continue };
            let calls = self.facts.get(&func).map(|f| f.calls.clone()).unwrap_or_default();
            for at in calls {
                let ExprKind::Call { func: callee, .. } = &body.expr(at).kind else { continue };
                let mut handed: BTreeSet<(usize, Reach)> = BTreeSet::new();
                for t in self.targets(body, at) {
                    handed.extend(self.hands.get(&t).into_iter().flatten());
                }
                let mut found = BTreeSet::new();
                for (p, reach) in handed {
                    if let Some(a) = argument(body, at, p) {
                        self.origins(func, body, a, reach, &mut Seen::default(), &mut found);
                    }
                }
                if !found.is_empty() {
                    self.site(func, body, at, *callee, &found, diags.as_deref_mut());
                }
            }
        }
    }

    fn site(
        &mut self,
        func: FuncId,
        body: &Body,
        at: ExprId,
        callee: FuncId,
        found: &BTreeSet<Origin>,
        diags: Option<&mut Vec<Diagnostic>>,
    ) {
        let hir = self.pass.hir;
        let def = hir.func(func);
        let prelude = def.span.file == hir.prelude_file;
        for o in found {
            if let Origin::Param(p, reach) = o
                && !found.contains(&Origin::Used(body.params[*p]))
            {
                self.changed |= self.hands.entry(func).or_default().insert((*p, *reach));
            }
        }
        if prelude {
            return;
        }
        let name = &hir.func(callee).name;
        let mut said: Vec<(String, String)> = Vec::new();
        for o in found {
            match o {
                Origin::Used(l) => {
                    let l = body.local(*l);
                    if l.boxed {
                        said.push((
                            format!("`{name}` pulls a sequence in another fiber, so its functions cannot use the `var` `{}`: two fibers would use it at once", l.name),
                            "copy it into a `let` first, or keep it in a `shared class`".into(),
                        ));
                    } else if self.pass.safe(func, l.ty) {
                        continue;
                    } else {
                        said.push((
                            format!("`{name}` pulls a sequence in another fiber, so its functions can use only what is safe to share between fibers, and `{}` is a `{}`", l.name, hir.show(l.ty)),
                            hir.share_help(l.ty, "make the class a `shared class`, or make the object in a function that returns the sequence").into(),
                        ));
                    }
                }
                Origin::Seq(l) if again(body, at, *l) => said.push((
                    format!(
                        "`{name}` gives the sequence `{}` to another fiber, so it cannot be used again here",
                        body.local(*l).name
                    ),
                    "use what the call returns, or make a sequence for each".into(),
                )),
                _ => {}
            }
        }
        if let Some(diags) = diags {
            let range = body.expr(at).span.range;
            diags.extend(said.into_iter().map(|(message, help)| Diagnostic {
                file: def.span.file,
                range,
                message,
                help: Some(help),
            }));
        }
    }

    /// The functions that may run for the call `at`.
    fn targets(&mut self, body: &Body, at: ExprId) -> Vec<FuncId> {
        let ExprKind::Call { func: f, receiver, .. } = &body.expr(at).kind else { return Vec::new() };
        if body.direct.contains(&at) {
            return vec![*f];
        }
        let on = receiver.map_or(On::Any, |r| on(&self.pass.tys, body.expr(r).ty));
        self.may_run(*f, on)
    }

    fn may_run(&mut self, f: FuncId, on: On) -> Vec<FuncId> {
        if let Some(known) = self.reached.get(&(f, on)) {
            return known.clone();
        }
        let hir = self.pass.hir;
        let mut out = Vec::new();
        match (hir.func(f).kind, on) {
            (FuncKind::Trait { .. }, On::Param(p)) => {
                let types = self.types.get(&p).cloned().unwrap_or_default();
                for t in types.into_iter().filter(|t| !matches!(t, On::Param(_))) {
                    out.extend(self.may_run(f, t));
                }
            }
            (FuncKind::Trait { trait_, index }, _) => {
                let all = match on {
                    On::Type(a) => &hir.adts[a.0 as usize..=a.0 as usize],
                    _ => &hir.adts[..],
                };
                let imps = all.iter().flat_map(|a| &a.impls).filter(|i| i.trait_ref.trait_ == trait_);
                out.extend(imps.filter_map(|i| i.funcs.get(index)));
                // Where the type does not say which, as for a delegate.
                if out.is_empty() {
                    out.push(f);
                }
            }
            _ => out.push(f),
        }
        let below: Vec<FuncId> = out.iter().filter_map(|g| self.replaced.get(g)).flatten().copied().collect();
        out.extend(below);
        out.sort();
        out.dedup();
        self.reached.insert((f, on), out.clone());
        out
    }

    /// What the result of `f` may hold of its parameters.
    fn kept(&mut self, f: FuncId, reach: Reach) -> BTreeSet<(usize, Reach)> {
        // A function the compiler provides, or one without a body, does not
        // show what its result is made of: an element read from a list is
        // what the list was given, so the result counts as holding every
        // parameter, `self` first.
        if opaque(self.pass.hir.func(f)) {
            return (0..=self.pass.hir.func(f).params.len() + 1).map(|p| (p, reach)).collect();
        }
        if self.fresh.insert((f, reach))
            && let Some(body) = &self.pass.hir.func(f).body
        {
            let returned = self.facts.get(&f).map(|x| x.returned.clone()).unwrap_or_default();
            let mut found = BTreeSet::new();
            for e in returned {
                self.origins(f, body, e, reach, &mut Seen::default(), &mut found);
            }
            let params = found.iter().filter_map(|o| match o {
                Origin::Param(p, r) => Some((*p, *r)),
                _ => None,
            });
            let known = self.kept.entry((f, reach)).or_default();
            let before = known.len();
            known.extend(params);
            self.changed |= known.len() > before;
        }
        self.kept.get(&(f, reach)).cloned().unwrap_or_default()
    }

    /// Whether `ty` holds only sequences and functions, whose lambdas say
    /// what they use, beside what is safe to share.
    fn carries(&mut self, ty: Ty, seen: &mut Vec<Ty>) -> bool {
        if matches!(ty, Ty::Fn(_)) || self.is_seq(ty) || seen.contains(&ty) {
            return true;
        }
        if let Some(inner) = self.pass.tys.inner(ty) {
            return self.carries(inner, seen);
        }
        if self.pass.decided(ty) == Some(true) {
            return true;
        }
        seen.push(ty);
        let hir = self.pass.hir;
        let object = self.pass.tys.adt_of(ty).is_none_or(|(a, _)| !hir.adt(a).kind.is_value());
        !object
            && hir
                .shared_parts(&mut self.pass.tys, ty)
                .is_some_and(|parts| parts.into_iter().all(|t| self.carries(t, seen)))
    }

    fn is_seq(&self, ty: Ty) -> bool {
        let hir = self.pass.hir;
        self.pass.tys.adt_of(ty).is_some_and(|(a, _)| {
            let def = hir.adt(a);
            def.name == "Seq" && def.ctor.0 != u32::MAX && hir.func(def.ctor).span.file == hir.prelude_file
        })
    }

    /// Adds to `out` what the value of `e` may hold that is not safe to
    /// share. `seen`: what was looked at, each once.
    fn origins(
        &mut self,
        func: FuncId,
        body: &Body,
        e: ExprId,
        reach: Reach,
        seen: &mut Seen,
        out: &mut BTreeSet<Origin>,
    ) {
        let expr = body.expr(e);
        if !seen.exprs.insert((e, reach)) || self.pass.decided(expr.ty) == Some(true) {
            return;
        }
        match &expr.kind {
            ExprKind::Local(l) => self.variable(func, body, *l, reach, seen, out),
            ExprKind::Lambda { captures, .. } => {
                for c in captures {
                    if body.local(*c).boxed {
                        out.insert(Origin::Used(*c));
                    }
                    self.variable(func, body, *c, Reach::Whole, seen, out);
                }
            }
            ExprKind::Field { base, .. } => {
                let reach = if self.carries(expr.ty, &mut Vec::new()) { Reach::Inside } else { reach };
                self.origins(func, body, *base, reach, seen, out);
            }
            ExprKind::Call { .. } => {
                for t in self.targets(body, e) {
                    for (p, r) in self.kept(t, reach) {
                        if let Some(a) = argument(body, e, p) {
                            self.origins(func, body, a, r, seen, out);
                        }
                    }
                }
            }
            ExprKind::CallValue { callee, args } => {
                for x in std::iter::once(callee).chain(args) {
                    self.origins(func, body, *x, reach, seen, out);
                }
            }
            ExprKind::New { fields, .. } | ExprKind::ListLit(fields) => {
                for x in fields {
                    self.origins(func, body, *x, reach, seen, out);
                }
            }
            ExprKind::Variant { fields, .. } => {
                for (_, x) in fields {
                    self.origins(func, body, *x, reach, seen, out);
                }
            }
            ExprKind::Match { arms, .. } => {
                for a in arms {
                    self.origins(func, body, a.body, reach, seen, out);
                }
            }
            ExprKind::If { then, els, .. } => {
                for x in std::iter::once(then).chain(els) {
                    self.origins(func, body, *x, reach, seen, out);
                }
            }
            ExprKind::Elvis { value, default } => {
                self.origins(func, body, *value, reach, seen, out);
                self.origins(func, body, *default, reach, seen, out);
            }
            ExprKind::Block { tail: Some(x), .. }
            | ExprKind::SafeAccess { access: x, .. }
            | ExprKind::Cast { value: x, .. }
            | ExprKind::Lift(x)
            | ExprKind::ToDyn(x)
            | ExprKind::NonNull(x)
            | ExprKind::Upcast(x)
            | ExprKind::Downcast(x)
            | ExprKind::Try(x) => self.origins(func, body, *x, reach, seen, out),
            _ => {}
        }
    }

    fn variable(
        &mut self,
        func: FuncId,
        body: &Body,
        l: LocalId,
        reach: Reach,
        seen: &mut Seen,
        out: &mut BTreeSet<Origin>,
    ) {
        let local = body.local(l);
        if self.pass.decided(local.ty) == Some(true) || !seen.locals.insert((l, reach)) {
            return;
        }
        if self.is_seq(local.ty) {
            out.insert(Origin::Seq(l));
        }
        if reach == Reach::Whole && !self.carries(local.ty, &mut Vec::new()) {
            out.insert(Origin::Used(l));
        }
        if let Some(p) = body.params.iter().position(|q| *q == l) {
            out.insert(Origin::Param(p, reach));
        }
        // A sequence or a function is made once: a method gives it nothing.
        let fixed = self.is_seq(local.ty) || matches!(local.ty, Ty::Fn(_));
        let given: Vec<ExprId> = self.facts.get(&func).map_or(Vec::new(), |f| {
            let kept = f.kept_in.get(&l).filter(|_| !fixed);
            f.given.get(&l).into_iter().chain(kept).flatten().copied().collect()
        });
        for x in given {
            self.origins(func, body, x, reach, seen, out);
        }
    }
}

/// Whether the body of `def` is not written in Dovy: there is none, or it is
/// `intrinsic()`.
fn opaque(def: &crate::FuncDef) -> bool {
    let Some(body) = &def.body else { return true };
    let mut at = body.root;
    loop {
        match at.map(|e| &body.expr(e).kind) {
            Some(ExprKind::Block { stmts, tail }) if stmts.is_empty() => at = *tail,
            Some(ExprKind::Return(tail)) => at = *tail,
            Some(kind) => return matches!(kind, ExprKind::Builtin(crate::Builtin::Intrinsic, _)),
            None => return true,
        }
    }
}

/// What the call `at` gives for the parameter `p`, `self` first.
fn argument(body: &Body, at: ExprId, p: usize) -> Option<ExprId> {
    let ExprKind::Call { receiver, args, .. } = &body.expr(at).kind else { return None };
    match receiver {
        Some(r) if p == 0 => Some(*r),
        _ => {
            let p = p - usize::from(receiver.is_some());
            args.iter().find(|(i, _)| *i == p).map(|(_, a)| *a)
        }
    }
}

/// Whether `l` may be used after `at` has run, or runs again in a loop that
/// `l` is outside of.
fn again(body: &Body, at: ExprId, l: LocalId) -> bool {
    let mut w = Later { body, at, l, ran: false, over: false, again: false, declared: false };
    if let Some(root) = body.root {
        w.walk(root);
    }
    w.again
}

struct Later<'a> {
    body: &'a Body,
    at: ExprId,
    l: LocalId,
    /// `at` has run.
    ran: bool,
    /// The variable was given another value since.
    over: bool,
    again: bool,
    /// Where the walk is, the variable has been declared.
    declared: bool,
}

impl Later<'_> {
    fn walk(&mut self, e: ExprId) {
        if self.over {
            return;
        }
        let body = self.body;
        match &body.expr(e).kind {
            ExprKind::Local(l) => self.again |= self.ran && *l == self.l,
            ExprKind::Block { stmts, tail } => {
                for s in stmts {
                    match s {
                        Stmt::Assign { target, value } if matches!(body.expr(*target).kind, ExprKind::Local(l) if l == self.l) =>
                        {
                            self.walk(*value);
                            self.over |= self.ran;
                        }
                        Stmt::Assign { target: a, value: b } | Stmt::CompoundAssign { target: a, value: b, .. } => {
                            self.walk(*b);
                            self.walk(*a);
                        }
                        Stmt::Let { local, init } => {
                            init.iter().for_each(|x| self.walk(*x));
                            self.declared |= *local == self.l;
                        }
                        Stmt::Use { local, init, .. } => {
                            self.walk(*init);
                            self.declared |= *local == self.l;
                        }
                        Stmt::Expr(x) => self.walk(*x),
                    }
                }
                tail.iter().for_each(|x| self.walk(*x));
            }
            ExprKind::If { cond, then, els } => {
                self.walk(*cond);
                self.branches(std::iter::once(then).chain(els).map(|x| vec![*x]).collect());
            }
            ExprKind::Match { scrutinee, arms } => {
                scrutinee.iter().for_each(|x| self.walk(*x));
                self.branches(arms.iter().map(|a| a.guard.iter().copied().chain([a.body]).collect()).collect());
            }
            ExprKind::While { body: inner, .. }
            | ExprKind::ForEach { body: inner, .. }
            | ExprKind::ForRange { body: inner, .. } => {
                let (ran, declared) = (self.ran, self.declared || body.params.contains(&self.l));
                for c in children(body, e) {
                    self.walk(c);
                }
                // The next turn of the loop starts over with the variable.
                if self.ran && !ran && !self.over && declared && !self.leaves(*inner) {
                    self.again = true;
                }
            }
            _ => {
                for c in children(body, e) {
                    self.walk(c);
                }
            }
        }
        self.ran |= e == self.at;
    }

    /// Branches of which one runs.
    fn branches(&mut self, all: Vec<Vec<ExprId>>) {
        let (ran, over) = (self.ran, self.over);
        let (mut any, mut every) = (ran, !all.is_empty());
        for b in all {
            (self.ran, self.over) = (ran, over);
            let left = b.iter().any(|x| self.leaves(*x));
            b.into_iter().for_each(|x| self.walk(x));
            if left {
                continue;
            }
            any |= self.ran;
            // Where the sequence was given in this branch, and the variable
            // is still that sequence.
            every &= self.over || !self.ran;
        }
        self.ran = any;
        self.over = over || (any && every);
    }

    /// Whether the body of a loop always leaves it, or its function.
    fn leaves(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Return(_) | ExprKind::Break(_) => true,
            ExprKind::Block { stmts, tail } => {
                stmts.iter().any(|s| matches!(s, Stmt::Expr(x) if self.leaves(*x)))
                    || tail.is_some_and(|x| self.leaves(x))
            }
            _ => false,
        }
    }
}
