// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Two compile-time checks of Dovy-UI (spec 30.11), over the whole program
//! once every body is checked. The `ui` package marks what they need with
//! annotations of its own, matched by name (spec/decisions.md, 30.11):
//!
//! 1. **Ambient values against their providers.** A function that calls a
//!    function marked `@AmbientRead` (`ambient<T>()`) with a named type
//!    `T` requires `T`, and so does every function that calls it, unless
//!    the call is inside the content of a call marked `@AmbientProvide`
//!    (`provide(value) { }`) for that `T`, or `T` is marked
//!    `@AmbientDefault` (the toolkit's theme). A lambda counts as running
//!    where it is written. A lambda written as the argument of a parameter
//!    marked `@AmbientRoot` (`render { }`, a shell's `openWindow { }`) is
//!    where requirements end: one left there is an error, naming a
//!    function that reads it.
//! 2. **Child modifiers typed by their parent.** A call to a function
//!    marked `@ChildOf("Row Column")` (`Modifier.weight`) in the
//!    `modifier` argument of a call is an error when the component that
//!    call is written in, the nearest enclosing call of a `@Component` or
//!    a `@View`, is marked `@Container` and is not one of those named.
//!    Under any other component, or at the top of a function, the parent
//!    is not known here and nothing is reported.
//! 3. **Unbounded children of a scroll.** A component marked
//!    `@Scrolls("height")`, `@Scrolls("width")` or `@Scrolls("vertical")`
//!    (the axis then read from its literal `vertical` argument, `true` when
//!    left out) gives its content no end along that axis. In the
//!    `modifier` of a call written directly in it, a call marked
//!    `@Fills("height")` (`Modifier.fillHeight`) along that axis is an
//!    error; so is a call of a component that scrolls along the same axis
//!    unless its `modifier` holds a call marked `@Bounds` for that axis
//!    (`Modifier.height`). An axis that is not a literal is not known here
//!    and nothing is reported.

use std::collections::{BTreeMap, HashMap};

use crate::{AdtId, Annotated, Body, Diagnostic, ExprId, ExprKind, FuncId, Hir, Span};

/// What one body, its lambdas included, needs and calls.
#[derive(Default)]
struct Needs {
    /// The types read with `ambient<T>()` and not provided there.
    reads: Vec<AdtId>,
    /// A call, and the types provided around it.
    calls: Vec<(FuncId, Vec<AdtId>)>,
}

/// A lambda where requirements end, with what it needs.
struct Root {
    span: Span,
    needs: Needs,
}

struct Marks {
    read: Vec<bool>,
    provide: Vec<bool>,
    root: HashMap<FuncId, Vec<usize>>,
    defaults: Vec<bool>,
    child_of: HashMap<FuncId, Vec<String>>,
    fills: HashMap<FuncId, Vec<String>>,
    bounds: HashMap<FuncId, Vec<String>>,
    scrolls: HashMap<FuncId, String>,
    container: Vec<bool>,
    component: Vec<bool>,
}

pub(crate) fn check(cx: &mut crate::collect::Cx, diags: &mut Vec<Diagnostic>) {
    let hir = &cx.hir;
    let n = hir.funcs.len();
    let mut m = Marks {
        read: vec![false; n],
        provide: vec![false; n],
        root: HashMap::new(),
        defaults: vec![false; hir.adts.len()],
        child_of: HashMap::new(),
        fills: HashMap::new(),
        bounds: HashMap::new(),
        scrolls: HashMap::new(),
        container: vec![false; n],
        component: vec![false; n],
    };
    let mut any = false;
    for u in &hir.annotations {
        let d = &hir.annotation_defs[u.ann.0 as usize];
        if d.builtin {
            continue;
        }
        match (u.owner, d.name.as_str()) {
            (Annotated::Func(f), "AmbientRead") => m.read[f.0 as usize] = true,
            (Annotated::Func(f), "AmbientProvide") => m.provide[f.0 as usize] = true,
            (Annotated::Func(f), "Container") => m.container[f.0 as usize] = true,
            (Annotated::Func(f), "Component") => m.component[f.0 as usize] = true,
            (Annotated::Func(f), "ChildOf") => {
                let names = hir.annotation_str(u, 0).unwrap_or_default();
                m.child_of.insert(f, names.split_whitespace().map(str::to_string).collect());
            }
            (Annotated::Func(f), "Fills") => {
                let names = hir.annotation_str(u, 0).unwrap_or_default();
                m.fills.insert(f, names.split_whitespace().map(str::to_string).collect());
            }
            (Annotated::Func(f), "Bounds") => {
                let names = hir.annotation_str(u, 0).unwrap_or_default();
                m.bounds.insert(f, names.split_whitespace().map(str::to_string).collect());
            }
            (Annotated::Func(f), "Scrolls") => {
                m.scrolls.insert(f, hir.annotation_str(u, 0).unwrap_or_default());
            }
            (Annotated::Param(f, i), "AmbientRoot") => m.root.entry(f).or_default().push(i),
            (Annotated::Adt(a), "AmbientDefault") => m.defaults[a.0 as usize] = true,
            _ => continue,
        }
        any = true;
    }
    if !any {
        return;
    }
    let mut out = Vec::new();
    // Requirements: each body's own needs, and the lambdas that end them.
    let mut needs: Vec<Needs> = (0..n).map(|_| Needs::default()).collect();
    let mut roots: Vec<(FuncId, Root)> = Vec::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let Some(body) = &def.body else { continue };
        let Some(root) = body.root else { continue };
        let mut w =
            Walk {
                hir,
                reflect: &cx.reflect,
                m: &m,
                body,
                roots: Vec::new(),
                out: &mut out,
                stack: Vec::new(),
                axes: Vec::new(),
            };
        let mut own = Needs::default();
        w.walk(root, &mut own, &mut Vec::new());
        needs[i] = own;
        for r in w.roots {
            roots.push((FuncId(i as u32), r));
        }
    }
    // Solve to a fixed point: each type a function requires, with the
    // smallest name of a function that reads it.
    let mut req: Vec<BTreeMap<AdtId, String>> = vec![BTreeMap::new(); n];
    for (i, nd) in needs.iter().enumerate() {
        for &t in &nd.reads {
            add(&mut req[i], t, reader(hir, FuncId(i as u32)));
        }
    }
    loop {
        let mut changed = false;
        for (i, nd) in needs.iter().enumerate() {
            for (g, provided) in &nd.calls {
                let from: Vec<(AdtId, String)> = req[g.0 as usize]
                    .iter()
                    .filter(|(t, _)| !provided.contains(t))
                    .map(|(t, r)| (*t, r.clone()))
                    .collect();
                for (t, r) in from {
                    changed |= add(&mut req[i], t, r);
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut requires = std::collections::HashMap::new();
    for (i, r) in req.iter().enumerate() {
        if r.is_empty() {
            continue;
        }
        let mut shown: Vec<(String, String)> =
            r.iter().map(|(t, who)| (hir.adts[t.0 as usize].name.clone(), who.clone())).collect();
        shown.sort();
        requires.insert(FuncId(i as u32), shown);
    }
    for (_, r) in &roots {
        let mut left: BTreeMap<AdtId, Option<String>> = BTreeMap::new();
        for &t in &r.needs.reads {
            left.insert(t, None);
        }
        for (g, provided) in &r.needs.calls {
            for (t, name) in &req[g.0 as usize] {
                if provided.contains(t) || matches!(left.get(t), Some(None)) {
                    continue;
                }
                let e = left.entry(*t).or_insert_with(|| Some(name.clone()));
                if let Some(old) = e
                    && name < old
                {
                    *old = name.clone();
                }
            }
        }
        let mut by_name: Vec<(String, Option<String>)> =
            left.into_iter().map(|(t, who)| (hir.adts[t.0 as usize].name.clone(), who)).collect();
        by_name.sort();
        for (ty, who) in by_name {
            let message = match who {
                Some(who) => {
                    format!("`{who}` reads `ambient<{ty}>()`, and nothing above it here provides a `{ty}` (30.11)")
                }
                None => format!("this reads `ambient<{ty}>()`, and nothing above it provides a `{ty}` (30.11)"),
            };
            out.push(Diagnostic {
                file: r.span.file,
                range: r.span.range,
                message,
                help: Some(format!(
                    "wrap what reads it in `provide(...) {{ }}` with a `{ty}`, or read it with `ambientOr(...)` and a default"
                )),
            });
        }
    }
    diags.extend(out);
    cx.hir.ambient_requires = requires;
}

/// Adds `t` read by `who` to `req`; whether it changed.
fn add(req: &mut BTreeMap<AdtId, String>, t: AdtId, who: String) -> bool {
    match req.get_mut(&t) {
        None => {
            req.insert(t, who);
            true
        }
        Some(old) if who < *old => {
            *old = who;
            true
        }
        Some(_) => false,
    }
}

/// The name a reader is shown by: a component's, not its moved body's.
fn reader(hir: &Hir, f: FuncId) -> String {
    let name = &hir.funcs[f.0 as usize].name;
    name.strip_suffix("$body").unwrap_or(name).to_string()
}

struct Walk<'a> {
    hir: &'a Hir,
    reflect: &'a crate::reflect::Reflect,
    m: &'a Marks,
    body: &'a Body,
    roots: Vec<Root>,
    out: &'a mut Vec<Diagnostic>,
    /// The calls of components being walked into, innermost last.
    stack: Vec<FuncId>,
    /// The axis each of them scrolls along, when known.
    axes: Vec<Option<&'static str>>,
}

impl Walk<'_> {
    fn walk(&mut self, e: ExprId, needs: &mut Needs, provided: &mut Vec<AdtId>) {
        let ExprKind::Call { func, args, targs, .. } = &self.body.expr(e).kind else {
            for c in crate::effects::children(self.body, e) {
                self.walk(c, needs, provided);
            }
            return;
        };
        // An expansion of a generic function that reflects on its types,
        // such as `ambient<Session>`, stands for its template.
        let (f, targ) = match self.reflect.expansions.get(func) {
            Some(x) => {
                let first = self.hir.funcs[x.template.0 as usize].generics.first();
                let ty = x.bindings.iter().find(|(p, _)| Some(p) == first).map(|(_, t)| *t);
                (x.template.0 as usize, ty)
            }
            None => (func.0 as usize, targs.first().copied()),
        };
        let named = |ty| self.hir.adt_of(ty).map(|(a, _)| a);
        if self.m.read[f]
            && let Some(t) = targ.and_then(named)
            && !self.m.defaults[t.0 as usize]
            && !provided.contains(&t)
        {
            needs.reads.push(t);
        }
        needs.calls.push((*func, provided.clone()));
        let gives = if self.m.provide[f] { targ.and_then(named) } else { None };
        let roots = self.m.root.get(&FuncId(f as u32));
        let params = &self.hir.funcs[f].params;
        let component = self.m.component[f] || params.iter().any(|p| is_view_param(self.hir, p));
        if component {
            let axis = self.axis(f, args);
            // A scrolling component directly in one along the same axis.
            if let Some(a) = axis
                && self.axes.last().copied().flatten() == Some(a)
                && let Some(&p) = self.stack.last()
                && !self.bounded(args, params, a)
            {
                let name = short(&self.hir.funcs[f].name).to_string();
                let pname = self.hir.funcs[p.0 as usize].name.clone();
                let span = self.body.expr(e).span;
                self.out.push(Diagnostic {
                    file: span.file,
                    range: span.range,
                    message: format!(
                        "this `{name}` scrolls along its {a} inside a `{pname}` that scrolls along it too, so it has no end to fill (30.11)"
                    ),
                    help: Some(format!("give it a {a} in its `modifier`, or let only one of them scroll")),
                });
            }
            self.stack.push(FuncId(f as u32));
            self.axes.push(axis);
        }
        for c in crate::effects::children(self.body, e) {
            let place = args.iter().find(|(_, a)| *a == c).map(|(p, _)| *p);
            let lambda = matches!(self.body.expr(c).kind, ExprKind::Lambda { .. });
            if let Some(p) = place {
                if lambda && roots.is_some_and(|r| r.contains(&p)) {
                    let mut own = Needs::default();
                    let saved = std::mem::take(&mut self.stack);
                    self.walk(c, &mut own, &mut Vec::new());
                    self.stack = saved;
                    self.roots.push(Root { span: self.body.expr(e).span, needs: own });
                    continue;
                }
                if lambda && let Some(t) = gives {
                    provided.push(t);
                    self.walk(c, needs, provided);
                    provided.pop();
                    continue;
                }
                if !lambda && params.get(p).is_some_and(|x| x.name == "modifier") {
                    let parent =
                        if component { self.stack.len().checked_sub(2) } else { self.stack.len().checked_sub(1) };
                    let axis = parent.and_then(|i| self.axes[i]);
                    let parent = parent.map(|i| self.stack[i]);
                    self.modifiers(c, parent, axis);
                }
            }
            self.walk(c, needs, provided);
        }
        if component {
            self.stack.pop();
            self.axes.pop();
        }
    }

    /// The axis the call of `f` with `args` scrolls along, when known.
    fn axis(&self, f: usize, args: &[(usize, ExprId)]) -> Option<&'static str> {
        let spec = self.m.scrolls.get(&FuncId(f as u32))?;
        match spec.as_str() {
            "height" => return Some("height"),
            "width" => return Some("width"),
            _ => {}
        }
        let at = self.hir.funcs[f].params.iter().position(|p| p.name == *spec)?;
        let on = match args.iter().find(|(p, _)| *p == at) {
            None => true,
            Some((_, a)) => match &self.body.expr(*a).kind {
                ExprKind::Lit(crate::Lit::Bool(b)) => *b,
                _ => return None,
            },
        };
        Some(if on == (spec == "vertical") { "height" } else { "width" })
    }

    /// Whether the `modifier` argument in `args` bounds `axis`.
    fn bounded(&self, args: &[(usize, ExprId)], params: &[crate::Param], axis: &str) -> bool {
        args.iter().any(|(p, a)| params.get(*p).is_some_and(|x| x.name == "modifier") && self.bounds(*a, axis))
    }

    fn bounds(&self, e: ExprId, axis: &str) -> bool {
        if let ExprKind::Call { func, .. } = &self.body.expr(e).kind
            && self.m.bounds.get(&self.origin(*func)).is_some_and(|b| b.iter().any(|x| x == axis))
        {
            return true;
        }
        crate::effects::children(self.body, e).into_iter().any(|c| self.bounds(c, axis))
    }

    fn origin(&self, f: FuncId) -> FuncId {
        self.reflect.expansions.get(&f).map_or(f, |x| x.template)
    }

    /// The child modifiers in a `modifier` argument, outside lambdas,
    /// against the component it is written in.
    fn modifiers(&mut self, e: ExprId, parent: Option<FuncId>, axis: Option<&'static str>) {
        if matches!(self.body.expr(e).kind, ExprKind::Lambda { .. }) {
            return;
        }
        if let ExprKind::Call { func, .. } = &self.body.expr(e).kind
            && let Some(names) = self.m.child_of.get(&self.origin(*func))
            && let Some(p) = parent
            && self.m.container[p.0 as usize]
        {
            let pname = self.hir.funcs[p.0 as usize].name.clone();
            if !names.contains(&pname) {
                let name = short(&self.hir.funcs[func.0 as usize].name);
                let among = names.iter().map(|x| format!("a `{x}`")).collect::<Vec<_>>().join(" or ");
                let span = self.body.expr(e).span;
                self.out.push(Diagnostic {
                    file: span.file,
                    range: span.range,
                    message: format!("`{name}` places a child of {among}, and this is in a `{pname}` (30.11)"),
                    help: Some(format!("take `{name}` out, or move this into {among}")),
                });
            }
        }
        if let ExprKind::Call { func, .. } = &self.body.expr(e).kind
            && let Some(a) = axis
            && let Some(p) = parent
            && self.m.fills.get(&self.origin(*func)).is_some_and(|x| x.iter().any(|y| y == a))
        {
            let name = short(&self.hir.funcs[func.0 as usize].name);
            let pname = self.hir.funcs[p.0 as usize].name.clone();
            let span = self.body.expr(e).span;
            self.out.push(Diagnostic {
                file: span.file,
                range: span.range,
                message: format!(
                    "`{name}` fills the {a} of its parent, and this `{pname}` scrolls along its {a}, so there is no end to fill (30.11)"
                ),
                help: Some(format!("give this a fixed {a} instead, or take `{name}` out")),
            });
        }
        for c in crate::effects::children(self.body, e) {
            self.modifiers(c, parent, axis);
        }
    }
}

/// `Modifier.weight` for `weight`: the name after the type.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn is_view_param(hir: &Hir, p: &crate::Param) -> bool {
    p.default.is_some_and(|d| hir.funcs[d.0 as usize].name.starts_with("__noView"))
}
