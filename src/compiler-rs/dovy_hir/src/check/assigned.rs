// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Definite assignment of the `let`s declared without a value (3.1): each
//! is assigned before every read, at most once on every path, and never
//! from a lambda or a task.

use super::BodyCk;
use crate::{ExprId, ExprKind, Lit, LocalId, Stmt, Ty};

/// What is known at a point of the body about the deferred `let`s, by
/// their index in `BodyCk::deferred`.
#[derive(Clone)]
struct State {
    /// The point can be reached.
    live: bool,
    /// Assigned on every path to the point.
    surely: Vec<bool>,
    /// Assigned on some path to the point.
    maybe: Vec<bool>,
}

impl State {
    fn dead(n: usize) -> State {
        State { live: false, surely: vec![true; n], maybe: vec![false; n] }
    }

    fn merge(self, other: State) -> State {
        if !self.live {
            return other;
        }
        if !other.live {
            return self;
        }
        State {
            live: true,
            surely: self.surely.iter().zip(&other.surely).map(|(a, b)| *a && *b).collect(),
            maybe: self.maybe.iter().zip(&other.maybe).map(|(a, b)| *a || *b).collect(),
        }
    }
}

struct Frame {
    breaks: State,
    continues: State,
    /// The deferred `let`s declared before the loop.
    outer: Vec<bool>,
    /// The deferred `let`s declared outside the loop that it assigns, with
    /// where.
    assigns: Vec<(usize, ExprId)>,
}

struct Walk {
    locals: Vec<LocalId>,
    /// How many lambdas or tasks deep each deferred `let` was declared.
    depth: Vec<usize>,
    declared: Vec<bool>,
    reported: Vec<bool>,
    lambdas: usize,
    /// The loops of the innermost lambda, innermost last.
    loops: Vec<Frame>,
    errors: Vec<(ExprId, String, String)>,
}

pub(super) fn check(ck: &mut BodyCk) {
    let Some(root) = ck.body.root else { return };
    let n = ck.deferred.len();
    let mut w = Walk {
        locals: ck.deferred.iter().map(|(l, _)| *l).collect(),
        depth: vec![0; n],
        declared: vec![false; n],
        reported: vec![false; n],
        lambdas: 0,
        loops: Vec::new(),
        errors: Vec::new(),
    };
    let start = State { live: true, surely: vec![false; n], maybe: vec![false; n] };
    w.expr(ck, root, start);
    for (e, message, help) in w.errors {
        let range = ck.range(e);
        ck.error_help(range, message, help);
    }
}

impl Walk {
    fn index(&self, l: LocalId) -> Option<usize> {
        self.locals.iter().position(|d| *d == l)
    }

    fn name(ck: &BodyCk, l: LocalId) -> String {
        ck.body.locals[l.0 as usize].name.clone()
    }

    fn expr(&mut self, ck: &BodyCk, e: ExprId, st: State) -> State {
        let n = self.locals.len();
        let st = match &ck.body.expr(e).kind {
            ExprKind::Local(l) => {
                if let Some(i) = self.index(*l)
                    && st.live
                    && !st.surely[i]
                    && !self.reported[i]
                {
                    self.reported[i] = true;
                    let name = Self::name(ck, *l);
                    let (message, help) = if st.maybe[i] {
                        (
                            format!("`{name}` is read here, but it is not assigned on every path that leads here"),
                            "assign it on each branch before this".to_string(),
                        )
                    } else {
                        (format!("`{name}` is read before it is assigned"), format!("assign it first: `{name} = ...`"))
                    };
                    self.errors.push((e, message, help));
                }
                st
            }
            ExprKind::Lambda { body, .. } => {
                self.inside(ck, *body, st.clone());
                st
            }
            ExprKind::Async(body) => {
                self.inside(ck, *body, st.clone());
                st
            }
            ExprKind::Block { stmts, tail } => {
                let mut st = st;
                for s in stmts {
                    st = self.stmt(ck, s, st);
                }
                match tail {
                    Some(t) => self.expr(ck, *t, st),
                    None => st,
                }
            }
            ExprKind::If { cond, then, els } => {
                let st = self.expr(ck, *cond, st);
                let a = self.expr(ck, *then, st.clone());
                let b = match els {
                    Some(x) => self.expr(ck, *x, st),
                    None => st,
                };
                a.merge(b)
            }
            ExprKind::Logic(_, a, b)
            | ExprKind::Elvis { value: a, default: b }
            | ExprKind::SafeAccess { base: a, access: b, .. } => {
                let st = self.expr(ck, *a, st);
                let then = self.expr(ck, *b, st.clone());
                st.merge(then)
            }
            ExprKind::Match { scrutinee, arms } => {
                let st = match scrutinee {
                    Some(s) => self.expr(ck, *s, st),
                    None => st,
                };
                let mut out = State::dead(n);
                for a in arms {
                    let mut at = st.clone();
                    if let Some(g) = a.guard {
                        at = self.expr(ck, g, at);
                    }
                    let end = self.expr(ck, a.body, at);
                    out = out.merge(end);
                }
                if arms.is_empty() { st } else { out }
            }
            ExprKind::While { cond, body } => {
                let forever = matches!(ck.body.expr(*cond).kind, ExprKind::Lit(Lit::Bool(true)));
                let entry = st.clone();
                let st = self.expr(ck, *cond, st);
                let breaks = self.turns(ck, *body, &entry, st.clone());
                if forever { breaks } else { st.merge(breaks) }
            }
            ExprKind::ForEach { list, body, .. } => {
                let st = self.expr(ck, *list, st);
                let breaks = self.turns(ck, *body, &st.clone(), st.clone());
                st.merge(breaks)
            }
            ExprKind::ForRange { start, end, body, .. } => {
                let st = self.expr(ck, *start, st);
                let st = self.expr(ck, *end, st);
                let breaks = self.turns(ck, *body, &st.clone(), st.clone());
                st.merge(breaks)
            }
            ExprKind::Break(depth) | ExprKind::Continue(depth) => {
                let is_break = matches!(ck.body.expr(e).kind, ExprKind::Break(_));
                let at = self.loops.len().checked_sub(1 + *depth as usize);
                if let Some(at) = at {
                    let f = &mut self.loops[at];
                    if is_break {
                        f.breaks = std::mem::replace(&mut f.breaks, State::dead(n)).merge(st);
                    } else {
                        f.continues = std::mem::replace(&mut f.continues, State::dead(n)).merge(st);
                    }
                }
                State::dead(n)
            }
            ExprKind::Return(v) => {
                if let Some(v) = v {
                    self.expr(ck, *v, st);
                }
                State::dead(n)
            }
            _ => {
                let mut st = st;
                for c in crate::effects::children(&ck.body, e) {
                    st = self.expr(ck, c, st);
                }
                st
            }
        };
        if ck.body.expr(e).ty == Ty::Never { State::dead(n) } else { st }
    }

    /// The body of a lambda or a task: it runs later, so what it reads
    /// must be assigned when it is made, and it cannot assign.
    fn inside(&mut self, ck: &BodyCk, body: ExprId, st: State) {
        self.lambdas += 1;
        let loops = std::mem::take(&mut self.loops);
        self.expr(ck, body, st);
        self.loops = loops;
        self.lambdas -= 1;
    }

    /// One turn of a loop's body from `st`, checked against the state at
    /// the loop's entry; gives the state at its `break`s.
    fn turns(&mut self, ck: &BodyCk, body: ExprId, entry: &State, st: State) -> State {
        let n = self.locals.len();
        let outer = self.declared.clone();
        self.loops.push(Frame { breaks: State::dead(n), continues: State::dead(n), outer, assigns: Vec::new() });
        let end = self.expr(ck, body, st);
        let frame = self.loops.pop().unwrap();
        let back = end.merge(frame.continues);
        let mut said = vec![false; n];
        for (i, at) in &frame.assigns {
            if back.live && back.maybe[*i] && !entry.maybe[*i] && !said[*i] {
                said[*i] = true;
                let name = Self::name(ck, self.locals[*i]);
                self.errors.push((
                    *at,
                    format!("`{name}` is assigned in a loop, so the next turn would assign it again"),
                    "assign it before the loop, leave the loop with `break` right after assigning it, or declare it inside the loop".into(),
                ));
            }
        }
        // The loop's own assignments are the outer loop's too.
        if let Some(f) = self.loops.last_mut() {
            f.assigns.extend(frame.assigns.into_iter().filter(|(i, _)| f.outer[*i]));
        }
        frame.breaks
    }

    fn stmt(&mut self, ck: &BodyCk, s: &Stmt, st: State) -> State {
        match s {
            Stmt::Let { local, init } => {
                let mut st = match init {
                    Some(i) => self.expr(ck, *i, st),
                    None => st,
                };
                if let Some(i) = self.index(*local) {
                    st.surely[i] = false;
                    st.maybe[i] = false;
                    self.depth[i] = self.lambdas;
                    self.declared[i] = true;
                }
                st
            }
            Stmt::Use { init, close, .. } => {
                let st = self.expr(ck, *init, st);
                self.expr(ck, *close, st)
            }
            Stmt::Expr(e) => self.expr(ck, *e, st),
            Stmt::Assign { target, value } => {
                let mut st = self.expr(ck, *value, st);
                let deferred = match ck.body.expr(*target).kind {
                    ExprKind::Local(l) => self.index(l).map(|i| (i, l)),
                    _ => None,
                };
                let Some((i, l)) = deferred else {
                    return self.expr(ck, *target, st);
                };
                let name = Self::name(ck, l);
                if self.lambdas > self.depth[i] {
                    self.errors.push((
                        *target,
                        format!("`{name}` is assigned inside a lambda or a task, which may run any number of times, or never"),
                        format!("assign it outside, or declare it `var {name}` with a starting value"),
                    ));
                    return st;
                }
                if !st.live {
                    return st;
                }
                if st.maybe[i] {
                    self.errors.push((
                        *target,
                        format!("`{name}` is a `let`, and it may already be assigned here"),
                        format!("assign it once on each path, or declare it `var {name}`"),
                    ));
                }
                st.surely[i] = true;
                st.maybe[i] = true;
                // A `let` declared in the loop is a new one each turn.
                if let Some(f) = self.loops.last_mut()
                    && f.outer[i]
                {
                    f.assigns.push((i, *target));
                }
                st
            }
            Stmt::CompoundAssign { target, value, .. } => {
                let st = self.expr(ck, *target, st);
                self.expr(ck, *value, st)
            }
        }
    }
}
