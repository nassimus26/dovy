// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Requires(key)` (chapter 11.9): a function that runs only where a
//! context key is bound.
//!
//! The pass follows each function body with the keys known to be bound
//! where it stands: those of its own `@Requires`, and, inside the block of
//! `key.with(v) { }`, of `with(key.to(v)) { }` and of a function marked
//! `@Binds(key)`, theirs. `clearingContext { }` binds none. A lambda and a
//! task see what is bound where they are written. A call of a function
//! whose key is not among them is an error.
//!
//! `@Auth` and `@Transactional` run their function with `security.signedIn`
//! and `sql.openTransaction` bound.
//!
//! What the pass cannot see checks itself as it starts, since `@Requires`
//! wraps its function: a call through a function value or a trait, and
//! one the compiler wrote, such as a route's.

use std::collections::HashMap;

use crate::collect::{Cx, Item, Source};
use crate::{Annotated, Body, Diagnostic, ExprId, ExprKind, FuncId, FuncKind, Hir, Span};

/// A key, by the function reading its `lazy let`.
type Key = FuncId;

/// Annotations whose function runs with a key bound: the package that
/// declares the key, and the key.
const BINDING: [(&str, &str, &str); 2] =
    [("Auth", "std.security", "signedIn"), ("Transactional", "std.sql", "openTransaction")];

/// The keys of each function. One an annotation wraps moved its body to a
/// function of its own, at the same place in the source, so functions are
/// told apart by that place.
#[derive(Default)]
struct Rules {
    requires: HashMap<Place, Vec<Key>>,
    /// Bound in the function's own body besides those it requires.
    holds: HashMap<Place, Vec<Key>>,
    /// Bound in the blocks given to the function.
    binds: HashMap<Place, Vec<Key>>,
}

type Place = (usize, dovy_syntax::TextRange);

fn place(span: Span) -> Place {
    (span.file, span.range)
}

/// The key `name` of the package `pkg`, when the program uses it.
fn key_named(cx: &Cx, pkg: &str, name: &str) -> Option<Key> {
    let p = cx.pkgs.names.iter().position(|n| n == pkg)?;
    match cx.pkgs.items[p].get(name)? {
        Item::Const(f) => Some(*f),
        _ => None,
    }
}

pub(crate) fn check(cx: &Cx, diags: &mut Vec<Diagnostic>) {
    let hir = &cx.hir;
    let mut rules = Rules::default();
    for u in &hir.annotations {
        let written = &hir.annotation_defs[u.ann.0 as usize].name;
        if let Some((_, pkg, key)) = BINDING.iter().find(|b| b.0 == written)
            && let Some(key) = key_named(cx, pkg, key)
            && (written != "Transactional" || crate::tx::has_transaction(cx, u))
        {
            for (i, def) in hir.funcs.iter().enumerate() {
                let on = match u.owner {
                    Annotated::Func(f) => f.0 as usize == i,
                    Annotated::Adt(a) => matches!(def.kind, FuncKind::Method { adt, .. } if adt == a),
                    _ => false,
                };
                if on {
                    rules.holds.entry(place(def.span)).or_default().push(key);
                }
            }
        }
        let name = match hir.builtin_name_of(u.ann) {
            Some(n @ ("Requires" | "Binds")) => n,
            _ => continue,
        };
        let Annotated::Func(f) = u.owner else { continue };
        for arg in &u.args {
            let written = &hir.funcs[arg.0 as usize];
            let Some((body, root)) = written.body.as_ref().and_then(|b| Some((b, b.root?))) else { continue };
            if is_null(body, root) {
                continue;
            }
            let Some(key) = key_of(hir, body, root) else {
                diags.push(Diagnostic {
                    file: written.span.file,
                    range: written.span.range,
                    message: format!("the key of `@{name}` is not a context key of the program"),
                    help: Some("name a top-level `lazy let` holding a `ContextKey`".into()),
                });
                continue;
            };
            let at = place(hir.funcs[f.0 as usize].span);
            let keys = if name == "Binds" { &mut rules.binds } else { &mut rules.requires };
            keys.entry(at).or_default().push(key);
        }
    }
    if rules.requires.is_empty() {
        return;
    }
    for (i, def) in hir.funcs.iter().enumerate() {
        let Some(body) = &def.body else { continue };
        let Some(root) = body.root else { continue };
        let id = FuncId(i as u32);
        if hir.entry != Some(id) && matches!(cx.sources[i], Source::Generated { .. }) {
            continue;
        }
        let at = place(def.span);
        let bound: Vec<Key> =
            [&rules.requires, &rules.holds].iter().filter_map(|m| m.get(&at)).flatten().copied().collect();
        Walk { hir, rules: &rules, body, diags }.expr(root, &bound);
    }
}

/// Whether an argument was not given.
fn is_null(body: &Body, e: ExprId) -> bool {
    match &body.expr(e).kind {
        ExprKind::Lift(x) => is_null(body, *x),
        ExprKind::Lit(crate::Lit::Null) => true,
        _ => false,
    }
}

/// The key an expression reads: a `lazy let`'s value.
fn key_of(hir: &Hir, body: &Body, e: ExprId) -> Option<Key> {
    match &body.expr(e).kind {
        ExprKind::ToDyn(x) | ExprKind::Lift(x) | ExprKind::Upcast(x) => key_of(hir, body, *x),
        ExprKind::Call { func, receiver: None, args, .. } if args.is_empty() => {
            hir.lazy_lets.contains_key(func).then_some(*func)
        }
        _ => None,
    }
}

struct Walk<'a> {
    hir: &'a Hir,
    rules: &'a Rules,
    body: &'a Body,
    diags: &'a mut Vec<Diagnostic>,
}

impl Walk<'_> {
    /// The key `e`, a `key.to(value)`, binds.
    fn binding(&self, e: ExprId) -> Option<Key> {
        match &self.body.expr(e).kind {
            ExprKind::Lift(x) => self.binding(*x),
            ExprKind::Call { func, receiver: Some(r), .. } if self.key_method(*func) == Some("to") => {
                key_of(self.hir, self.body, *r)
            }
            _ => None,
        }
    }

    /// The name of `f` when it is a method of a context key.
    fn key_method(&self, f: FuncId) -> Option<&str> {
        let def = &self.hir.funcs[f.0 as usize];
        let FuncKind::Method { adt, .. } = def.kind else { return None };
        let owner = &self.hir.adts[adt.0 as usize];
        let ours = def.span.file == self.hir.prelude_file && matches!(owner.name.as_str(), "ContextKey" | "DefaultKey");
        ours.then(|| def.name.rsplit('.').next().unwrap_or(&def.name))
    }

    fn expr(&mut self, e: ExprId, bound: &[Key]) {
        let x = self.body.expr(e);
        match &x.kind {
            // A function used as a value is the lambda that calls it: its
            // calls are checked as they run.
            ExprKind::Lambda { body, .. }
                if matches!(self.body.expr(*body).kind, ExprKind::Call { .. })
                    && self.body.expr(*body).span == x.span => {}
            ExprKind::Call { func, receiver, args, .. } => {
                let at = place(self.hir.funcs[func.0 as usize].span);
                for key in self.rules.requires.get(&at).into_iter().flatten() {
                    if !bound.contains(key) {
                        let key = &self.hir.funcs[key.0 as usize].name;
                        let name = &self.hir.funcs[func.0 as usize].name;
                        self.diags.push(Diagnostic {
                            file: x.span.file,
                            range: x.span.range,
                            message: format!("`{name}` runs only where `{key}` is bound, and it may not be here"),
                            help: Some(format!(
                                "call it inside `{key}.with(value) {{ ... }}`, or mark the calling function `@Requires({key})`"
                            )),
                        });
                    }
                }
                let def = &self.hir.funcs[func.0 as usize];
                let prelude = def.span.file == self.hir.prelude_file && matches!(def.kind, FuncKind::Free);
                let mut inner = bound.to_vec();
                if prelude && def.name == "clearingContext" {
                    inner.clear();
                } else if prelude && matches!(def.name.as_str(), "with" | "testContext") {
                    inner.extend(args.iter().filter_map(|(_, a)| self.binding(*a)));
                } else if self.key_method(*func) == Some("with") {
                    inner.extend(receiver.and_then(|r| key_of(self.hir, self.body, r)));
                }
                inner.extend(self.rules.binds.get(&at).into_iter().flatten());
                if let Some(r) = receiver {
                    self.expr(*r, bound);
                }
                for (_, a) in args {
                    let block = matches!(self.body.expr(*a).kind, ExprKind::Lambda { .. });
                    self.expr(*a, if block { &inner } else { bound });
                }
            }
            _ => {
                for c in crate::effects::children(self.body, e) {
                    self.expr(c, bound);
                }
            }
        }
    }
}
