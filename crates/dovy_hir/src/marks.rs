// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Marks: what is proved never to have an effect (chapter 34). A mark is
//! written on a function, on a trait's or an `open` method, whose
//! implementations it then holds, or in a function type, whose lambdas it
//! holds. This pass proves `@NoSuspend`; the other two are proved on the
//! lowered program (`dovy_mir::effects`).
//!
//! One rule: a marked body may call only what is proved free of the effect.
//! A call of something marked counts for nothing. A function value counts
//! as what it is when the body names it (a lambda, a function, a `let`
//! bound to one), and is refused otherwise, unless its type has the mark.
//! A function without a mark that calls its parameters is as free of the
//! effect as what each call gives it.
//!
//! Only what the marks of the program reach is looked at, so a program
//! that uses none pays nothing. Reasons are found in rounds, each from the
//! last, so the path in a message is a shortest one and does not depend on
//! the order the program is read in.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dovy_syntax::SyntaxNode;

use crate::collect::Cx;
use crate::effects::{Node, PARKS, Pass, children};
use crate::{Annotated, Body, Builtin, Diagnostic, ExprId, ExprKind, FnMarks, FuncId, Hir, LocalId, Stmt, Ty};

/// The mark an annotation of a function type names, if it is one.
pub(crate) fn mark_of(annotation: &SyntaxNode) -> Option<&'static str> {
    let text: String = annotation.text().to_string().split_whitespace().collect();
    ["@NoSuspend", "@NoAlloc", "@NoFail"].into_iter().find(|m| *m == text)
}

/// The marks written before a function type, or `None` after an error.
pub(crate) fn written(cx: &mut Cx, file: usize, annotations: &[SyntaxNode]) -> Option<FnMarks> {
    let mut out = FnMarks::default();
    for a in annotations {
        let Some(mark) = mark_of(a) else {
            cx.error(
                file,
                a.text_range(),
                "only `@NoSuspend`, `@NoAlloc` and `@NoFail` go together before a function type",
                Some("they say what its functions never do (chapter 34)".into()),
            );
            return None;
        };
        let on = match mark {
            "@NoSuspend" => &mut out.no_suspend,
            // Proved on the lowered program, which does not know them yet:
            // accepted unchecked, they would promise what nobody proved.
            _ => {
                cx.error(
                    file,
                    a.text_range(),
                    format!("`{mark}` in a function type is not checked here yet"),
                    Some(format!("write `{mark}` on the functions instead")),
                );
                return None;
            }
        };
        if std::mem::replace(on, true) {
            cx.error(file, a.text_range(), format!("`{mark}` is written twice"), None);
            return None;
        }
    }
    Some(out)
}

/// The place of the receiver among the function values a call gives.
const RECEIVER: usize = usize::MAX;

/// A function value, as far as the body that uses it can tell.
#[derive(Clone)]
enum Given {
    /// This lambda; a function named is a lambda that calls it.
    Lambda(Node),
    /// The function's own parameter.
    Param(usize),
    /// Not known, described: its type has no mark.
    Unknown(String),
}

/// Something a body does that may have the effect, in the order written.
enum Step {
    /// By itself: `` `sleep` ``, `` `await` ``.
    Does(String),
    /// Calls this function value.
    Value(Given),
    /// Calls one of these functions, giving them function values.
    Call(Vec<FuncId>, Vec<(usize, Given)>),
}

/// Why a node may have the effect.
#[derive(Clone)]
enum Why {
    Here(String),
    Via(Node),
}

pub(crate) struct Marks<'a> {
    hir: &'a Hir,
    pass: &'a Pass<'a>,
    /// The marked functions, each with the declaration whose mark it is
    /// held to: itself, or the method it implements or replaces.
    marked: BTreeMap<FuncId, FuncId>,
    steps: BTreeMap<Node, Vec<Step>>,
    why: BTreeMap<Node, Why>,
    /// The parameters a node may call, each with how.
    opens: BTreeMap<Node, BTreeMap<usize, String>>,
}

/// The errors of the marked functions and lambdas.
pub(crate) fn check(pass: &Pass<'_>, diags: &mut Vec<Diagnostic>) {
    let lambdas: Vec<(Node, Ty)> =
        pass.lambdas.iter().filter(|(_, t)| pass.hir.fn_marks(*t).no_suspend).copied().collect();
    let marked = marked(pass.hir);
    if marked.is_empty() && lambdas.is_empty() {
        return;
    }
    let mut marks = Marks::new(pass, marked);
    let funcs: Vec<(FuncId, FuncId)> = marks.marked.iter().map(|(f, by)| (*f, *by)).collect();
    marks.solve(funcs.iter().map(|(f, _)| Node::Func(*f)).chain(lambdas.iter().map(|(n, _)| *n)).collect());
    for (f, by) in funcs {
        let n = Node::Func(f);
        let Some(path) = marks.breach(n) else { continue };
        let def = &pass.hir.funcs[f.0 as usize];
        let owner = &pass.hir.funcs[by.0 as usize].name;
        let held = if by == f { String::new() } else { format!(" as `{owner}` is") };
        diags.push(Diagnostic {
            file: def.span.file,
            range: def.span.range,
            message: format!("`{}` is `@NoSuspend`{held}, but may park: {path}", def.name),
            help: Some(if marks.why.contains_key(&n) {
                match by == f {
                    true => "move the call that parks out of it, or remove `@NoSuspend`".into(),
                    false => format!("move the call that parks out of it, or remove `@NoSuspend` from `{owner}`"),
                }
            } else {
                let k = marks.opens.get(&n).and_then(|o| o.keys().next()).copied().unwrap_or(RECEIVER);
                format!(
                    "write `@NoSuspend` before the function type of `{}`, or remove it from `{}`",
                    marks.param(f, k),
                    def.name
                )
            }),
        });
    }
    for (n, ty) in lambdas {
        let Some(path) = marks.breach(n) else { continue };
        let Node::Lambda(f, e) = n else { continue };
        let Some(body) = &pass.hir.funcs[f.0 as usize].body else { continue };
        let span = body.expr(e).span;
        diags.push(Diagnostic {
            file: span.file,
            range: span.range,
            message: format!("this function is given as `{}`, but may park: {path}", pass.hir.show(ty)),
            help: Some("move the call that parks out of it, or take `@NoSuspend` out of the type".into()),
        });
    }
}

/// The functions held to `@NoSuspend`, each with where the mark is written:
/// its own first, then that of the trait's method it implements or of the
/// method it replaces.
fn marked(hir: &Hir) -> BTreeMap<FuncId, FuncId> {
    let mut out: BTreeMap<FuncId, FuncId> = hir
        .annotations
        .iter()
        .filter(|u| hir.annotation_defs[u.ann.0 as usize].name == "NoSuspend")
        .filter_map(|u| match u.owner {
            Annotated::Func(f) => Some((f, f)),
            _ => None,
        })
        .collect();
    if out.is_empty() {
        return out;
    }
    for a in &hir.adts {
        for i in &a.impls {
            let members = &hir.traits[i.trait_ref.trait_.0 as usize].members;
            for (m, f) in members.iter().zip(&i.funcs) {
                if out.get(&m.func) == Some(&m.func) {
                    out.entry(*f).or_insert(m.func);
                }
            }
        }
    }
    let mut below: Vec<FuncId> = hir.overrides.keys().copied().collect();
    below.sort_by_key(|f| f.0);
    for f in below {
        let mut at = f;
        while let Some(up) = hir.overrides.get(&at) {
            at = *up;
            if let Some(by) = out.get(&at).copied() {
                out.entry(f).or_insert(by);
                break;
            }
        }
    }
    out
}

impl<'a> Marks<'a> {
    fn new(pass: &'a Pass<'a>, marked: BTreeMap<FuncId, FuncId>) -> Marks<'a> {
        Marks { hir: pass.hir, pass, marked, steps: BTreeMap::new(), why: BTreeMap::new(), opens: BTreeMap::new() }
    }

    /// What the functions `asked` picks may do, for `dovy check --effects`.
    pub(crate) fn of(pass: &'a Pass<'a>, asked: impl Fn(FuncId) -> bool) -> Marks<'a> {
        let mut out = Marks::new(pass, marked(pass.hir));
        let roots = (0..pass.hir.funcs.len() as u32).map(FuncId).filter(|f| asked(*f)).map(Node::Func).collect();
        out.solve(roots);
        out
    }

    /// Whether `f` is held to the mark.
    pub(crate) fn marked(&self, f: FuncId) -> bool {
        self.marked.contains_key(&f)
    }

    /// What the report says of parking for `f`.
    pub(crate) fn line(&self, f: FuncId) -> String {
        let n = Node::Func(f);
        if self.why.contains_key(&n) {
            return format!("may park: {}", self.breach(n).unwrap_or_default());
        }
        match self.opens.get(&n) {
            Some(o) if !o.is_empty() => {
                let names: Vec<String> = o.keys().map(|k| format!("`{}`", self.param(f, *k))).collect();
                format!("parks as {} {}", names.join(" and "), if names.len() == 1 { "does" } else { "do" })
            }
            _ => "never parks".into(),
        }
    }

    /// How `f` may park by itself, if it may, or the parameters it parks
    /// as.
    pub(crate) fn summary(&self, f: FuncId) -> (Option<String>, Vec<String>) {
        let n = Node::Func(f);
        if self.why.contains_key(&n) {
            return (Some(self.breach(n).unwrap_or_default()), Vec::new());
        }
        let opens = self.opens.get(&n).into_iter().flat_map(|o| o.keys());
        (None, opens.map(|k| self.param(f, *k)).collect())
    }

    /// `f → g → what`: how `n` may have the effect, or `None`. A lambda
    /// has no name to start with.
    fn breach(&self, n: Node) -> Option<String> {
        let mut out = match n {
            Node::Func(_) => vec![self.pass.name(n)],
            Node::Lambda(..) => Vec::new(),
        };
        let mut at = n;
        if !self.why.contains_key(&n) {
            out.push(self.opens.get(&n)?.values().next()?.clone());
            return Some(out.join(" → "));
        }
        loop {
            match self.why.get(&at)? {
                Why::Here(what) => {
                    out.push(what.clone());
                    return Some(out.join(" → "));
                }
                Why::Via(next) => {
                    if matches!(next, Node::Func(_)) {
                        out.push(self.pass.name(*next));
                    }
                    at = *next;
                }
            }
        }
    }

    /// How many of a body's parameters come before those of the function:
    /// `self`.
    fn before(&self, f: FuncId, body: &Body) -> usize {
        body.params.len().saturating_sub(self.hir.funcs[f.0 as usize].params.len())
    }

    /// The name of the parameter at `place`.
    fn param(&self, f: FuncId, place: usize) -> String {
        match self.hir.funcs[f.0 as usize].params.get(place) {
            Some(p) => p.name.clone(),
            None => "self".into(),
        }
    }

    /// The steps of everything `roots` may run, then why each may have the
    /// effect.
    fn solve(&mut self, roots: Vec<Node>) {
        let mut queue = roots;
        let mut read: BTreeSet<FuncId> = BTreeSet::new();
        while let Some(n) = queue.pop() {
            let (Node::Func(f) | Node::Lambda(f, _)) = n;
            if !read.insert(f) {
                continue;
            }
            self.read(f);
            // A body's lambdas are read with it, whether it runs them or not.
            let own = self.steps.range(Node::Func(f)..=Node::Func(f));
            let lambdas = self.steps.range(Node::Lambda(f, ExprId(0))..=Node::Lambda(f, ExprId(u32::MAX)));
            for step in own.chain(lambdas).flat_map(|(_, s)| s) {
                match step {
                    Step::Call(to, given) => {
                        queue.extend(to.iter().filter(|g| !self.marked.contains_key(g)).map(|g| Node::Func(*g)));
                        queue.extend(given.iter().filter_map(|(_, g)| match g {
                            Given::Lambda(l) => Some(*l),
                            _ => None,
                        }));
                    }
                    Step::Value(Given::Lambda(l)) => queue.push(*l),
                    _ => {}
                }
            }
        }
        loop {
            let mut found = Vec::new();
            for (n, steps) in &self.steps {
                let have = self.opens.get(n);
                let mut mine: BTreeMap<usize, String> = BTreeMap::new();
                for s in steps {
                    for (k, how) in self.opened(*n, s) {
                        if !have.is_some_and(|o| o.contains_key(&k)) {
                            mine.entry(k).or_insert(how);
                        }
                    }
                }
                if !mine.is_empty() {
                    found.push((*n, mine));
                }
            }
            if found.is_empty() {
                break;
            }
            for (n, mine) in found {
                self.opens.entry(n).or_default().extend(mine);
            }
        }
        loop {
            let found: Vec<(Node, Why)> = self
                .steps
                .iter()
                .filter(|(n, _)| !self.why.contains_key(n))
                .filter_map(|(n, steps)| steps.iter().find_map(|s| self.reason(s)).map(|w| (*n, w)))
                .collect();
            if found.is_empty() {
                break;
            }
            self.why.extend(found);
        }
    }

    /// The parameters of `n`'s function that the step calls, with how.
    fn opened(&self, n: Node, step: &Step) -> Vec<(usize, String)> {
        let (Node::Func(f) | Node::Lambda(f, _)) = n;
        let of = |l: &Node| {
            let o = self.opens.get(l).into_iter().flatten();
            o.map(|(k, how)| (*k, how.clone())).collect::<Vec<_>>()
        };
        match step {
            Step::Value(Given::Param(k)) => {
                vec![(*k, format!("a call through `{}`, whose type is not `@NoSuspend`", self.param(f, *k)))]
            }
            Step::Value(Given::Lambda(l)) => of(l),
            Step::Call(to, given) => {
                let mut out = Vec::new();
                for (k, g) in given {
                    let Some(by) = self.calls_param(to, *k) else { continue };
                    match g {
                        Given::Param(p) => out.push((
                            *p,
                            format!(
                                "`{}` calls `{}`, whose type is not `@NoSuspend`",
                                self.name(by),
                                self.param(f, *p)
                            ),
                        )),
                        Given::Lambda(l) => out.extend(of(l)),
                        Given::Unknown(_) => {}
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// The first of `to` that may call its parameter `k`.
    fn calls_param(&self, to: &[FuncId], k: usize) -> Option<FuncId> {
        to.iter()
            .copied()
            .filter(|g| !self.marked.contains_key(g))
            .find(|g| self.opens.get(&Node::Func(*g)).is_some_and(|o| o.contains_key(&k)))
    }

    fn name(&self, f: FuncId) -> &str {
        &self.hir.funcs[f.0 as usize].name
    }

    /// Why the step may have the effect, from what is known so far.
    fn reason(&self, step: &Step) -> Option<Why> {
        let may = |n: Node| self.why.contains_key(&n).then_some(Why::Via(n));
        match step {
            Step::Does(what) => Some(Why::Here(what.clone())),
            Step::Value(Given::Lambda(l)) => may(*l),
            Step::Value(Given::Param(_)) => None,
            Step::Value(Given::Unknown(what)) => {
                Some(Why::Here(format!("a call through {what}, whose type is not `@NoSuspend`")))
            }
            Step::Call(to, given) => {
                let direct = to.iter().filter(|g| !self.marked.contains_key(g)).find_map(|g| may(Node::Func(*g)));
                direct.or_else(|| {
                    given.iter().find_map(|(k, g)| {
                        let by = self.calls_param(to, *k)?;
                        match g {
                            Given::Lambda(l) => may(*l),
                            Given::Param(_) => None,
                            Given::Unknown(what) => Some(Why::Here(format!(
                                "`{}` calls {what}, whose type is not `@NoSuspend`",
                                self.name(by)
                            ))),
                        }
                    })
                })
            }
        }
    }

    /// The steps of the body of `f` and of its lambdas.
    fn read(&mut self, f: FuncId) {
        // A reflective member runs as one of its expansions (13.5), with
        // what it was given.
        let mut late: Vec<FuncId> = self.hir.late.iter().filter(|((g, _), _)| *g == f).map(|(_, x)| *x).collect();
        if !late.is_empty() {
            late.sort_by_key(|g| g.0);
            late.dedup();
            let count = self.hir.funcs[f.0 as usize].params.len();
            let given = (0..count).chain([RECEIVER]).map(|k| (k, Given::Param(k))).collect();
            self.steps.insert(Node::Func(f), vec![Step::Call(late, given)]);
            return;
        }
        let hir = self.hir;
        let Some(body) = &hir.funcs[f.0 as usize].body else { return };
        let Some(root) = body.root else { return };
        let before = self.before(f, body);
        let mut read = Read { marks: self, func: f, body, known: HashMap::new(), out: Vec::new() };
        for (i, p) in body.params.iter().enumerate() {
            read.known.insert(*p, Known::Param(if i < before { RECEIVER } else { i - before }));
        }
        for e in &body.exprs {
            match &e.kind {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        if let Stmt::Let { local, init: Some(init) } = s
                            && !body.local(*local).mutable
                        {
                            read.known.insert(*local, Known::Is(*init));
                        }
                    }
                }
                ExprKind::SafeAccess { base, tmp, .. } => {
                    read.known.insert(*tmp, Known::Is(*base));
                }
                _ => {}
            }
        }
        let mut steps = Vec::new();
        read.expr(root, &mut steps);
        let mut out = read.out;
        out.push((Node::Func(f), steps));
        self.steps.extend(out);
    }
}

/// What a local holds.
enum Known {
    Param(usize),
    Is(ExprId),
}

struct Read<'m, 'a> {
    marks: &'m Marks<'a>,
    func: FuncId,
    body: &'a Body,
    known: HashMap<LocalId, Known>,
    /// The lambdas read.
    out: Vec<(Node, Vec<Step>)>,
}

impl Read<'_, '_> {
    /// The function type of `e`, null aside.
    fn fn_ty(&self, e: ExprId) -> Option<Ty> {
        let hir = self.marks.hir;
        let t = self.body.expr(e).ty;
        let t = hir.inner(t).unwrap_or(t);
        matches!(t, Ty::Fn(_)).then_some(t)
    }

    /// The function values `e` may be; none when its type has the mark.
    fn given(&self, e: ExprId, depth: usize, out: &mut Vec<Given>) {
        let Some(t) = self.fn_ty(e) else { return };
        if self.marks.hir.fn_marks(t).no_suspend {
            return;
        }
        let unknown = |out: &mut Vec<Given>, what: String| out.push(Given::Unknown(what));
        if depth > 32 {
            return unknown(out, "a function value".into());
        }
        match &self.body.expr(e).kind {
            ExprKind::Lambda { .. } => out.push(Given::Lambda(Node::Lambda(self.func, e))),
            ExprKind::Local(l) => {
                let local = self.body.local(*l);
                match self.known.get(l) {
                    Some(Known::Param(k)) if !local.mutable && !local.inout => out.push(Given::Param(*k)),
                    Some(Known::Is(init)) if !local.mutable => self.given(*init, depth + 1, out),
                    _ if local.name.starts_with(['<', '_']) => unknown(out, "a function value".into()),
                    _ => unknown(out, format!("`{}`", local.name)),
                }
            }
            ExprKind::Lift(x) | ExprKind::NonNull(x) | ExprKind::Downcast(x) => self.given(*x, depth + 1, out),
            ExprKind::Block { tail: Some(x), .. } => self.given(*x, depth + 1, out),
            ExprKind::If { then, els: Some(els), .. } => {
                self.given(*then, depth + 1, out);
                self.given(*els, depth + 1, out);
            }
            ExprKind::Elvis { value, default } => {
                self.given(*value, depth + 1, out);
                self.given(*default, depth + 1, out);
            }
            ExprKind::Match { arms, .. } => {
                for a in arms {
                    self.given(a.body, depth + 1, out);
                }
            }
            ExprKind::Field { base, index } => {
                let adt = self.marks.hir.adt_of(self.body.expr(*base).ty).map(|(a, _)| a);
                let field = adt.and_then(|a| self.marks.hir.adts[a.0 as usize].fields.get(*index));
                unknown(out, field.map_or("a function value".into(), |f| format!("`{}`", f.name)));
            }
            _ => unknown(out, "a function value".into()),
        }
    }

    fn values(&self, e: ExprId) -> Vec<Given> {
        let mut out = Vec::new();
        self.given(e, 0, &mut out);
        out
    }

    fn lambda(&mut self, e: ExprId) {
        if let ExprKind::Lambda { body, .. } = &self.body.expr(e).kind {
            let mut steps = Vec::new();
            self.expr(*body, &mut steps);
            self.out.push((Node::Lambda(self.func, e), steps));
        }
    }

    fn expr(&mut self, e: ExprId, steps: &mut Vec<Step>) {
        let hir = self.marks.hir;
        let body = self.body;
        match &body.expr(e).kind {
            // Writing a lambda runs nothing: what calls it counts.
            ExprKind::Lambda { .. } => return self.lambda(e),
            ExprKind::Async(l) => {
                steps.push(Step::Does("waiting for the task it starts".into()));
                return self.lambda(*l);
            }
            ExprKind::Await(_) => steps.push(Step::Does("`await`".into())),
            ExprKind::Builtin(b, args) => {
                if *b == Builtin::WaitUntil {
                    steps.push(Step::Does("`waitUntil`".into()));
                }
                for a in args {
                    steps.extend(self.values(*a).into_iter().map(Step::Value));
                }
            }
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                let def = &hir.funcs[func.0 as usize];
                if def.span.file == hir.prelude_file && PARKS.contains(&def.name.as_str()) {
                    steps.push(Step::Does(format!("`{}`", def.name)));
                }
                for d in defaults.iter().filter_map(|i| def.params.get(*i).and_then(|p| p.default)) {
                    steps.push(Step::Call(vec![d], Vec::new()));
                }
                if !self.marks.marked.contains_key(func) {
                    let direct = body.direct.contains(&e);
                    let to = self.marks.pass.targets(*func, receiver.map(|r| body.expr(r).ty), direct);
                    let mut given: Vec<(usize, Given)> = Vec::new();
                    for (k, a) in receiver.iter().map(|r| (RECEIVER, *r)).chain(args.iter().copied()) {
                        given.extend(self.values(a).into_iter().map(|g| (k, g)));
                    }
                    for i in defaults {
                        given.extend(self.default(def.params.get(*i).and_then(|p| p.default)).map(|g| (*i, g)));
                    }
                    steps.push(Step::Call(to, given));
                }
            }
            ExprKind::CallValue { callee, .. } => {
                steps.extend(self.values(*callee).into_iter().map(Step::Value));
            }
            _ => {}
        }
        for c in children(body, e) {
            self.expr(c, steps);
        }
    }

    /// The function value a parameter's default gives, when it is one
    /// without the mark: a lambda written there, or something else.
    fn default(&self, d: Option<FuncId>) -> Option<Given> {
        let d = d?;
        let hir = self.marks.hir;
        let body = hir.funcs[d.0 as usize].body.as_ref()?;
        let mut e = body.root?;
        let t = body.expr(e).ty;
        let t = hir.inner(t).unwrap_or(t);
        if !matches!(t, Ty::Fn(_)) || hir.fn_marks(t).no_suspend {
            return None;
        }
        loop {
            match &body.expr(e).kind {
                ExprKind::Lambda { .. } => return Some(Given::Lambda(Node::Lambda(d, e))),
                ExprKind::Lift(x) => e = *x,
                ExprKind::Block { stmts, tail: Some(x) } if stmts.is_empty() => e = *x,
                _ => return Some(Given::Unknown("a function value".into())),
            }
        }
    }
}
