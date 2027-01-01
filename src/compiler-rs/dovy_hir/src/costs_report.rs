// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --costs NAME` (chapter 33.1): what each line of a function
//! costs, from the checked program, before any backend runs. The copies
//! come from the analysis of [`crate::costs`]; the rest is read from the
//! body.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;

use crate::costs::{self, Call, Change, Costs, Files, Holder, ONCE, State, States, Step, UNKNOWN};
use crate::effects::{PARKS, children};
use crate::{
    AdtKind, BinOp, Body, Builtin, ExprId, ExprKind, FuncId, FuncKind, Hir, InterpPart, Lit, LocalId, Span, Stmt, Ty,
    UnOp,
};

/// What `--costs` asks for.
#[derive(Clone)]
struct Asked {
    name: String,
    deep: bool,
    counts: bool,
}

/// What was found for one function of the name: its file, its name and
/// line, and the text, where a file is its number between two `\u{1}`.
struct Part {
    file: usize,
    name: String,
    line: usize,
    text: String,
}

/// What was asked for, and the text made for each function of the name
/// with its file.
static REPORT: Mutex<(Option<Asked>, Option<Vec<Part>>)> = Mutex::new((None, None));

/// Asks the next check for the costs of the functions called `name` (`f`,
/// `Type.f` or the end of a qualified name), with those of what they call
/// when `deep`, and what the compiler leaves of reference counts and large
/// copies when `counts`.
pub fn request_report(name: &str, deep: bool, counts: bool) {
    *REPORT.lock().unwrap() = (Some(Asked { name: name.to_string(), deep, counts }), None);
}

/// The report the last check made for [`request_report`]. `file` gives the
/// name to show for a file of the program: a function of the program is
/// what is meant, before one of the standard library. `counted` gives what
/// `--counts` adds for a function, by its name, file and line.
pub fn take_report(file: impl Fn(usize) -> String, counted: impl Fn(&str, usize, usize) -> String) -> Option<String> {
    let (asked, parts) = std::mem::take(&mut *REPORT.lock().unwrap());
    let mut parts = parts?;
    let asked = asked?;
    let own = |p: &Part| !file(p.file).starts_with('<');
    if parts.iter().any(own) {
        parts.retain(own);
    }
    if parts.is_empty() {
        return Some(format!("no function with a body is called `{}`\n", asked.name));
    }
    let mut out = String::new();
    for p in &parts {
        let mut rest = p.text.as_str();
        while let Some((before, after)) = rest.split_once('\u{1}') {
            let (n, after) = after.split_once('\u{1}')?;
            out += before;
            out += &file(n.parse().ok()?);
            rest = after;
        }
        out += rest;
        if asked.counts {
            out += &counted(&p.name, p.file, p.line);
        }
    }
    Some(out)
}

/// Whether `--counts` was asked for: the compiler then names what it
/// counts.
pub fn counts_asked() -> bool {
    REPORT.lock().unwrap().0.as_ref().is_some_and(|a| a.counts)
}

pub fn asked() -> bool {
    REPORT.lock().unwrap().0.is_some()
}

pub(crate) fn make(hir: &Hir, files: &Files, traits: &[Span]) {
    let Some(asked) = REPORT.lock().unwrap().0.clone() else { return };
    let parts = report(hir, files, traits, &asked);
    REPORT.lock().unwrap().1 = Some(parts);
}

/// The kinds of cost, in the order the totals name them: one, several.
const KINDS: [(&str, &str); 10] = [
    ("allocation", "allocations"),
    ("buffer copy", "buffer copies"),
    ("box", "boxes"),
    ("dynamic call", "dynamic calls"),
    ("lock", "locks"),
    ("park", "parks"),
    ("transfer", "transfers"),
    ("unknown call", "unknown calls"),
    ("check", "checks"),
    ("", ""),
];
const ALLOC: usize = 0;
const COPY: usize = 1;
const BOX: usize = 2;
const DYNAMIC: usize = 3;
const LOCK: usize = 4;
const PARK: usize = 5;
const TRANSFER: usize = 6;
const OPAQUE: usize = 7;
const CHECK: usize = 8;
/// Not a cost: a copy that is not made, or a call to look at.
const NOTE: usize = 9;

struct Item {
    line: usize,
    kind: usize,
    always: bool,
    text: String,
    /// The line of the innermost loop around it.
    within: Option<usize>,
    /// The functions `--deep` lists under it.
    calls: Vec<FuncId>,
}

fn report(hir: &Hir, files: &Files, traits: &[Span], asked: &Asked) -> Vec<Part> {
    let mut hits: Vec<FuncId> = Vec::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let f = FuncId(i as u32);
        if (def.name == asked.name || def.name.ends_with(&format!(".{}", asked.name)))
            && !def.name.starts_with("__Lambda_")
            && costs::body_of(hir, f).is_some()
        {
            hits.push(f);
        }
    }
    // The function of that name, before the methods.
    let exact = |f: &FuncId| hir.funcs[f.0 as usize].name == asked.name;
    if hits.iter().any(exact) {
        hits.retain(exact);
    }
    let costs = Costs::new(hir, files, &hits);
    let mut r = Report { c: costs, traits, items: HashMap::new(), costly: HashSet::new() };
    r.solve();
    let mut parts = Vec::new();
    for f in hits {
        let mut out = String::new();
        r.function(f, &mut out);
        if asked.deep {
            let mut done = HashSet::from([f]);
            r.deep(f, &mut vec![f], &mut done, 1, &mut out);
        }
        let def = &hir.funcs[f.0 as usize];
        parts.push(Part { file: def.span.file, name: def.name.clone(), line: files.line(def.span), text: out });
    }
    parts
}

/// A line of the source as the report shows it.
pub fn cut(text: &str) -> String {
    match text.chars().count() > WIDTH {
        true => text.chars().take(WIDTH - 1).chain(['…']).collect(),
        false => text.to_string(),
    }
}

fn of_prelude(hir: &Hir, f: FuncId) -> bool {
    hir.funcs[f.0 as usize].span.file == hir.prelude_file
}

struct Report<'a> {
    c: Costs<'a>,
    /// Where the name of each trait is.
    traits: &'a [Span],
    /// What each function reached costs, by itself.
    items: HashMap<FuncId, Vec<Item>>,
    /// Those that cost something, by themselves or through a call.
    costly: HashSet<FuncId>,
}

impl Report<'_> {
    fn solve(&mut self) {
        let funcs: Vec<FuncId> = self.c.graphs.keys().copied().collect();
        for f in &funcs {
            let items = self.collect(*f);
            if items.iter().any(|i| i.kind != NOTE) {
                self.costly.insert(*f);
            }
            self.items.insert(*f, items);
        }
        loop {
            let mut changed = false;
            for f in &funcs {
                if !self.costly.contains(f)
                    && self.items[f].iter().any(|i| i.calls.iter().any(|g| self.costly.contains(g)))
                {
                    changed |= self.costly.insert(*f);
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// Where `f` is said to be: a type that an annotation made, whose code
    /// is not in the text of the file, is where its trait is, and a
    /// derivative where the function it is of is.
    fn place(&self, f: FuncId) -> Span {
        let (hir, files) = (self.c.hir, self.c.files);
        let def = &hir.funcs[f.0 as usize];
        if files.written(def.span) {
            return def.span;
        }
        if let Some((of, _)) = def.name.rsplit_once("__").filter(|(of, _)| !of.is_empty()) {
            let same = |g: &&crate::FuncDef| g.name == of && g.span.file == def.span.file && files.written(g.span);
            if let Some(g) = hir.funcs.iter().find(same) {
                return g.span;
            }
        }
        let (FuncKind::Method { adt, .. } | FuncKind::Static { adt } | FuncKind::Ctor { adt }) = def.kind else {
            return def.span;
        };
        let of = hir.adts[adt.0 as usize].impls.iter().map(|i| self.traits[i.trait_ref.trait_.0 as usize]);
        of.into_iter().find(|t| t.file == def.span.file && files.written(*t)).unwrap_or(def.span)
    }

    fn name(&self, f: FuncId) -> &str {
        &self.c.hir.funcs[f.0 as usize].name
    }

    /// The functions called in `item` that cost something.
    fn seen(&self, item: &Item) -> Vec<FuncId> {
        // The method of a lambda given as a trait only calls the lambda.
        let shown = |g: &FuncId| self.costly.contains(g) && !self.name(*g).starts_with("__Lambda_");
        let mut seen: Vec<FuncId> = item.calls.iter().copied().filter(shown).collect();
        seen.sort_by_key(|g| self.name(*g));
        seen
    }

    fn function(&self, f: FuncId, out: &mut String) {
        let def = &self.c.hir.funcs[f.0 as usize];
        *out += &format!("{} (\u{1}{}\u{1}:{})\n", def.name, def.span.file, self.c.files.line(self.place(f)));
        // Each line with what it costs, in the order of the text.
        let mut lines: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for i in &self.items[&f] {
            let at = lines.entry(i.line).or_default();
            let mut add = |t: String| {
                if !at.contains(&t) {
                    at.push(t);
                }
            };
            if !i.text.is_empty() {
                add(i.text.clone());
            }
            for g in self.seen(i) {
                add(format!("see {}", self.name(g)));
            }
        }
        lines.retain(|_, items| !items.is_empty());
        if lines.is_empty() {
            *out += "  no cost\n";
            return;
        }
        let source = |line: &usize| cut(self.c.files.text(def.span.file, *line));
        let number = lines.keys().map(|l| l.to_string().len()).max().unwrap_or(0);
        let width = lines.keys().map(|l| source(l).chars().count()).max().unwrap_or(0);
        for (line, items) in &lines {
            let text = source(line);
            let pad = " ".repeat(width - text.chars().count());
            for (k, item) in items.iter().enumerate() {
                match k {
                    0 => *out += &format!("  {line:>number$}  {text}{pad}  {item}\n"),
                    _ => *out += &format!("  {}  {}  {item}\n", " ".repeat(number), " ".repeat(width)),
                }
            }
        }
        *out += &format!("  total: {}\n", self.total(f));
    }

    /// The lines of each kind, those of loops apart.
    fn total(&self, f: FuncId) -> String {
        let mut by: BTreeMap<Option<usize>, BTreeSet<(usize, bool, usize, &str)>> = BTreeMap::new();
        for i in self.items[&f].iter().filter(|i| i.kind != NOTE) {
            // Two of one kind on a line are two places.
            by.entry(i.within).or_default().insert((i.kind, !i.always, i.line, &i.text));
        }
        let count = |set: &BTreeSet<(usize, bool, usize, &str)>| {
            let mut out = Vec::new();
            for (kind, (one, many)) in KINDS.iter().enumerate() {
                for maybe in [false, true] {
                    let n = set.iter().filter(|(k, m, ..)| *k == kind && *m == maybe).count();
                    if n > 0 {
                        let when = if maybe { "if" } else { "always" };
                        out.push(format!("{n} {} {when}", if n == 1 { one } else { many }));
                    }
                }
            }
            out.join(", ")
        };
        let mut parts = vec![by.get(&None).map_or("nothing outside loops".to_string(), count)];
        let loops: Vec<String> =
            by.iter().filter_map(|(l, set)| l.map(|l| format!("in the loop of line {l}: {}", count(set)))).collect();
        match loops.is_empty() {
            true if by.is_empty() => return "nothing of its own".into(),
            true => parts.push("nothing in a loop".into()),
            false => parts.extend(loops),
        }
        parts.join("; ")
    }

    /// The functions `f` calls, each with its own lines, through the calls.
    fn deep(&self, f: FuncId, path: &mut Vec<FuncId>, done: &mut HashSet<FuncId>, depth: usize, out: &mut String) {
        let mut calls: Vec<FuncId> = Vec::new();
        for i in &self.items[&f] {
            for g in self.seen(i) {
                if !calls.contains(&g) {
                    calls.push(g);
                }
            }
        }
        let indent = "  ".repeat(depth);
        for g in calls {
            if of_prelude(self.c.hir, g) {
                continue;
            }
            let name = self.name(g);
            if path.contains(&g) {
                *out += &format!("{indent}{name}: recursive\n");
                continue;
            }
            if !done.insert(g) {
                *out += &format!("{indent}see {name}, above\n");
                continue;
            }
            let mut text = String::new();
            self.function(g, &mut text);
            for line in text.lines() {
                *out += &format!("{indent}{line}\n");
            }
            path.push(g);
            self.deep(g, path, done, depth + 1, out);
            path.pop();
        }
    }

    /// What `f` costs by itself, and the calls it makes.
    fn collect(&mut self, f: FuncId) -> Vec<Item> {
        let hir = self.c.hir;
        let (body, root) = costs::body_of(hir, f).unwrap();
        let file = hir.funcs[f.0 as usize].span.file;
        let mode = if hir.no_copy.contains(&f) { ONCE } else { UNKNOWN };
        let mut out = Collect {
            hir,
            files: self.c.files,
            body,
            file,
            f,
            loops: Vec::new(),
            items: Vec::new(),
            made: BTreeSet::new(),
            place: self.place(f),
            written: body.expr(root).span.file != file || self.place(f) != hir.funcs[f.0 as usize].span,
            early: false,
        };
        out.walk(root);
        let states = self.c.states(f, mode);
        let graph = self.c.graphs.remove(&f).unwrap();
        // The locals something may still read after each step.
        let live = graph.live();
        for (n, node) in graph.nodes.iter().enumerate() {
            let Some(s) = &states[n] else { continue };
            match &node.step {
                Step::Hold(p, Holder::Local(l), true) => {
                    let ty = body.local(p.local).ty;
                    if p.local != *l && self.c.state(s, p, ty).is_some() && !body.local(p.local).name.starts_with('<') {
                        out.add(node.span, NOTE, true, "no copy: the buffer is now shared".into());
                    }
                }
                Step::Change(c) => {
                    let x = Copied { graph: &graph, s, live: &live[n] };
                    self.change(f, &x, c, node.span, &mut out);
                }
                Step::Call(c) => {
                    let x = Copied { graph: &graph, s, live: &live[n] };
                    self.lent(f, &x, c, node.span, &mut out);
                    let parks =
                        |g: &FuncId| of_prelude(hir, *g) && PARKS.contains(&hir.funcs[g.0 as usize].name.as_str());
                    out.call(node.span, c.targets.iter().copied().filter(|g| !parks(g)).collect());
                }
                Step::Unknown => {}
                _ => {}
            }
        }
        self.c.graphs.insert(f, graph);
        out.items.sort_by_key(|i| i.line);
        out.items
    }

    /// Whether the buffer is copied for certain: a `let` holds it, and is
    /// read later.
    fn certain(&self, f: FuncId, x: &Copied, state: Option<State>) -> bool {
        let Some(State::Shared(n)) = state else { return false };
        let Step::Hold(_, Holder::Local(l), true) = &x.graph.nodes[n].step else { return false };
        let (body, _) = costs::body_of(self.c.hir, f).unwrap();
        !body.local(*l).mutable && x.live.contains(l)
    }

    fn change(&mut self, f: FuncId, x: &Copied, c: &Change, span: Span, out: &mut Collect) {
        // `["a": 1]` is written entry by entry to a local of the compiler's.
        if let Some(p) = &c.place
            && out.body.local(p.local).name.starts_with('<')
            && costs::copied_field(out.body, p.local).is_none()
        {
            if out.made.insert(p.local) {
                let of = self.c.hir.adt_of(c.ty).map(|(a, _)| self.c.hir.adts[a.0 as usize].name.to_lowercase());
                out.add(span, ALLOC, true, format!("allocation always: a {}", of.unwrap_or("collection".into())));
            }
            return;
        }
        let state = c.place.as_ref().and_then(|p| self.c.state(x.s, p, c.ty)).flatten();
        let text = c.ty == Ty::Str;
        let count = c.text.trim_matches('`');
        let size = if text { format!("{count}.byteCount") } else { format!("{count}.count") };
        let grows =
            if c.text.starts_with('`') { format!(", grows with {size}") } else { ", grows with its size".into() };
        if !c.looped && c.place.is_some() && state == Some(State::Once) {
            if c.grows {
                out.add(span, ALLOC, false, format!("allocation if the buffer is full{grows}"));
            } else {
                out.add(span, NOTE, true, "no copy: the buffer is held once".into());
            }
            return;
        }
        let why = self.c.reason(f, x.graph, x.s, c.place.as_ref(), c.ty, c.looped, &c.why);
        let copied = c.place.as_ref().is_some_and(|p| self.c.copy_of_field(out.body, x.graph, p, state));
        let certain = c.looped || copied || self.certain(f, x, state) || (text && c.place.is_none());
        let when = match (c.always, certain) {
            (true, true) => "always",
            (true, false) => "if shared",
            (false, true) => "if it writes",
            (false, false) => "if it writes and the buffer is shared",
        };
        let always = c.always && certain;
        out.add(span, COPY, always, format!("copy of the buffer {when}: {why}{grows}"));
        match (always, c.grows) {
            (true, _) => out.add(span, ALLOC, true, "allocation always: the copy".into()),
            (false, true) => out.add(span, ALLOC, false, "allocation if it is copied or the buffer is full".into()),
            (false, false) => out.add(span, ALLOC, false, "allocation if it is copied".into()),
        }
    }

    /// The buffers a call of a `@NoCopy` function makes held once first.
    fn lent(&mut self, f: FuncId, x: &Copied, c: &Call, span: Span, out: &mut Collect) {
        let Some(g) = c.targets.iter().find(|g| self.c.hir.no_copy.contains(g)) else { return };
        let name = self.name(*g).to_string();
        for l in &c.lent {
            if self.c.ready(x.s, l) {
                continue;
            }
            let state = l.place.as_ref().and_then(|p| self.c.state(x.s, p, l.ty)).flatten();
            let certain = l.held || self.certain(f, x, state);
            let why = self.c.reason(f, x.graph, x.s, l.place.as_ref(), l.ty, l.held, costs::ELEMENT);
            let when = if certain { "always" } else { "if shared" };
            out.add(span, COPY, certain, format!("copy of the buffer of {} {when}, to call `{name}`: {why}", l.text));
            let when = if certain { "always: the copy" } else { "if it is copied" };
            out.add(span, ALLOC, certain, format!("allocation {when}"));
        }
    }
}

/// How much of a line of source is shown.
const WIDTH: usize = 48;

/// Where a change is made: the states before it, and what is read after.
struct Copied<'a> {
    graph: &'a costs::Graph,
    s: &'a States,
    live: &'a BTreeSet<LocalId>,
}

/// The costs a body shows without following a value.
struct Collect<'a> {
    hir: &'a Hir,
    files: &'a Files,
    body: &'a Body,
    file: usize,
    f: FuncId,
    /// What runs again at each turn of a loop, with the loop's line.
    loops: Vec<(Span, usize)>,
    items: Vec<Item>,
    /// The literals already counted, by the local each is made in.
    made: BTreeSet<LocalId>,
    /// Where the function is said to be.
    place: Span,
    /// Whether the compiler wrote the function, for a type.
    written: bool,
    /// Whether this runs only where a `?` ends the function.
    early: bool,
}

impl Collect<'_> {
    fn add(&mut self, span: Span, kind: usize, always: bool, text: String) {
        self.item(span, kind, always, text, Vec::new());
    }

    fn call(&mut self, span: Span, calls: Vec<FuncId>) {
        self.item(span, NOTE, true, String::new(), calls);
    }

    fn item(&mut self, span: Span, kind: usize, always: bool, text: String, calls: Vec<FuncId>) {
        // Written code that is all at one place says nothing of its loops.
        let around = |s: &Span| s.range.contains_range(span.range) && !(self.written && s.range == span.range);
        let inside = self.loops.iter().filter(|(s, _)| around(s));
        let within = inside.min_by_key(|(s, _)| s.range.len()).map(|(_, l)| *l);
        // What the compiler wrote for a type costs where the type is.
        let span = if self.written { self.place } else { span };
        // What an annotation or a default brings is not in the text here.
        if span.file != self.file {
            return;
        }
        self.items.push(Item { line: self.files.line(span), kind, always, text, within, calls });
    }

    fn walk(&mut self, e: ExprId) {
        let span = self.body.expr(e).span;
        let line = |b: &Self, s: Span| b.files.line(if b.written { b.place } else { s });
        match &self.body.expr(e).kind {
            ExprKind::While { cond, body } => {
                let at = line(self, span);
                self.loops.push((self.body.expr(*cond).span, at));
                self.loops.push((self.body.expr(*body).span, at));
            }
            ExprKind::ForEach { body, .. } | ExprKind::ForRange { body, .. } => {
                let at = line(self, span);
                self.loops.push((self.body.expr(*body).span, at));
            }
            ExprKind::ListLit(items) if !items.is_empty() => {
                self.add(span, ALLOC, true, "allocation always: a list".into());
            }
            ExprKind::Interp(parts) => {
                let plain = match parts.as_slice() {
                    [] | [InterpPart::Text(_)] => true,
                    [InterpPart::Expr(x)] => self.body.expr(*x).ty == Ty::Str,
                    _ => false,
                };
                if !plain {
                    self.add(span, ALLOC, true, "allocation always: a new string".into());
                }
            }
            ExprKind::Binary(BinOp::Add, ..) if self.body.expr(e).ty == Ty::Str => {
                self.add(span, ALLOC, true, "allocation always: a new string".into());
            }
            ExprKind::Lambda { captures, .. } if !captures.is_empty() => {
                self.add(span, ALLOC, true, "allocation always: a lambda that captures".into());
            }
            ExprKind::Async(l) => {
                self.add(span, ALLOC, true, "allocation always: a task".into());
                // The task holds what its lambda captures.
                if let ExprKind::Lambda { body, .. } = &self.body.expr(*l).kind {
                    return self.walk(*body);
                }
            }
            ExprKind::Await(_) => self.add(span, PARK, false, "park if the task is not done".into()),
            ExprKind::Builtin(Builtin::WaitUntil, _) => {
                self.add(span, PARK, false, "park if the condition is not met".into());
            }
            ExprKind::ToDyn(x) if !self.object(*x) => {
                let to = self.hir.show(self.body.expr(e).ty);
                self.add(span, BOX, true, format!("box always: a value made `{to}`"));
            }
            ExprKind::CallValue { callee, .. } => {
                let known = matches!(self.body.expr(*callee).kind, ExprKind::Lambda { .. });
                if !known {
                    let name = match &self.body.expr(*callee).kind {
                        ExprKind::Local(l) => format!("the function value `{}`", self.body.local(*l).name),
                        _ => "a function value".into(),
                    };
                    self.add(span, DYNAMIC, true, format!("dynamic call always: {name}, unknown here"));
                }
            }
            ExprKind::CallC { .. } => self.add(span, OPAQUE, true, "unknown: a C function".into()),
            ExprKind::New { adt, .. } => self.object_made(adt.0 as usize, span),
            ExprKind::Call { func, receiver, .. } => {
                let def = &self.hir.funcs[func.0 as usize];
                if of_prelude(self.hir, *func) && matches!(def.name.as_str(), "List.get" | "List.set") {
                    self.checked(e, span, "that the index is in the list".into());
                }
                self.called(e, *func, *receiver, span);
            }
            ExprKind::Binary(op, a, b) => self.arithmetic(e, *op, self.body.expr(*a).ty, *b, span),
            ExprKind::Unary(UnOp::Neg, x) => self.arithmetic(e, BinOp::Sub, self.body.expr(*x).ty, *x, span),
            ExprKind::Builtin(Builtin::Convert, args) if args.len() == 1 => {
                let (from, to) = (self.body.expr(args[0]).ty, self.body.expr(e).ty);
                let fits = match (from, to) {
                    (Ty::Int(from), Ty::Int(to)) => to.min() <= from.min() && from.max() <= to.max(),
                    // The first number that is no character is 0xD800.
                    (Ty::Int(from), Ty::Char) => from.min() == 0 && from.max() < 0xD800,
                    (Ty::Float(_), Ty::Int(_)) => false,
                    _ => true,
                };
                if !fits {
                    self.checked(e, span, format!("that the number fits `{}`", self.hir.show(to)));
                }
            }
            ExprKind::Builtin(Builtin::Require | Builtin::Assert, args) if !args.is_empty() => {
                // The compiler's own is written nowhere: its test stands
                // where it does.
                if self.body.expr(args[0]).span == span
                    && let Some(m) = args.get(1)
                {
                    // Every call of the function proves it.
                    if self.is_proved(e) {
                        return;
                    }
                    let text = self.said(*m);
                    match self.early {
                        true => self.add(span, CHECK, false, format!("check if `?` ends the function: {text}")),
                        false => self.add(span, CHECK, true, format!("check always: {text}")),
                    }
                    return;
                }
                // The message is made only when it fails.
                return self.walk(args[0]);
            }
            // What the compiler checks where a `?` ends the function.
            ExprKind::If { cond, then, els: None }
                if self.body.expr(*cond).span == span && self.body.expr(*then).span == span =>
            {
                let outer = std::mem::replace(&mut self.early, true);
                self.walk(*then);
                self.early = outer;
                return;
            }
            ExprKind::Block { stmts, .. } => {
                for s in stmts {
                    if let Stmt::CompoundAssign { op, target, value } = s {
                        let to = self.body.expr(*target);
                        self.arithmetic(*target, *op, to.ty, *value, to.span);
                    }
                }
            }
            _ => {}
        }
        for c in children(self.body, e) {
            self.walk(c);
        }
    }

    fn is_proved(&self, e: ExprId) -> bool {
        self.body.proved.binary_search_by_key(&e.0, |p| p.0).is_ok()
    }

    /// The operation `e` is checked, unless it is proved not to fail.
    fn checked(&mut self, e: ExprId, span: Span, what: String) {
        if !self.is_proved(e) {
            self.add(span, CHECK, true, format!("check always: {what}"));
        }
    }

    /// The check of an operation `op` on integers of the type `ty`, whose
    /// second operand is `b`.
    fn arithmetic(&mut self, e: ExprId, op: BinOp, ty: Ty, b: ExprId, span: Span) {
        let Ty::Int(t) = ty else { return };
        let shown = self.hir.show(ty);
        let literal = match self.body.expr(b).kind {
            ExprKind::Lit(Lit::Int(n)) if n >= 0 => Some(n),
            _ => None,
        };
        let what = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => format!("that the result fits `{shown}`"),
            BinOp::Div | BinOp::Rem => "that the divisor is not 0".into(),
            BinOp::Pow if literal.is_some() => format!("that the result fits `{shown}`"),
            BinOp::Pow => format!("that the exponent is not negative and the result fits `{shown}`"),
            BinOp::Shl | BinOp::Shr => {
                let bits = i128::from(t.bits());
                if literal.is_some_and(|n| n < bits) {
                    return;
                }
                format!("that the shift is less than the {bits} bits of `{shown}`")
            }
            _ => return,
        };
        self.checked(e, span, what);
    }

    /// The condition that the message of a check of the compiler's names.
    fn said(&self, message: ExprId) -> String {
        let text = match &self.body.expr(message).kind {
            ExprKind::Interp(parts) => match parts.first() {
                Some(InterpPart::Text(t)) => t.as_str(),
                _ => "",
            },
            ExprKind::Lit(Lit::Str(t)) => t,
            _ => "",
        };
        // The values come after the condition.
        let text = text.split_once("`: ").map_or(text.to_string(), |(said, _)| format!("{said}`"));
        match text.strip_prefix("this is not ") {
            Some(rest) => format!("that this is {rest}"),
            None => text,
        }
    }

    /// Whether `x` is a reference already, which a box is not made for.
    fn object(&self, x: ExprId) -> bool {
        let ty = self.body.expr(x).ty;
        let ty = self.hir.inner(ty).unwrap_or(ty);
        self.trait_value(ty)
            || self.hir.adt_of(ty).is_some_and(|(a, _)| self.hir.adts[a.0 as usize].kind == AdtKind::Class)
    }

    fn trait_value(&self, ty: Ty) -> bool {
        matches!(self.hir.inner(ty).unwrap_or(ty), Ty::Dyn(_))
    }

    /// A constructor's own object, which its parents' constructors fill, is
    /// counted where it is called.
    fn object_made(&mut self, adt: usize, span: Span) {
        let def = &self.hir.adts[adt];
        let mut own = match self.hir.funcs[self.f.0 as usize].kind {
            FuncKind::Ctor { adt } => Some(adt),
            _ => None,
        };
        while let Some(a) = own {
            if a.0 as usize == adt {
                return;
            }
            own = self.hir.adts[a.0 as usize].parent.and_then(|t| self.hir.adt_of(t)).map(|(a, _)| a);
        }
        if def.kind == AdtKind::Class {
            self.add(span, ALLOC, true, format!("allocation always: a `{}`", def.name));
        }
    }

    fn called(&mut self, e: ExprId, f: FuncId, receiver: Option<ExprId>, span: Span) {
        let def = &self.hir.funcs[f.0 as usize];
        let short = def.name.rsplit('.').next().unwrap_or("").to_string();
        if let FuncKind::Ctor { adt } = def.kind {
            self.object_made(adt.0 as usize, span);
            return;
        }
        let direct = self.body.direct.contains(&e);
        if let Some(r) = receiver {
            let ty = self.body.expr(r).ty;
            let open = !direct && self.hir.overrides.iter().any(|(_, of)| *of == f);
            if matches!(def.kind, FuncKind::Trait { .. }) && self.trait_value(ty) {
                let shown = self.hir.show(ty);
                self.add(span, DYNAMIC, true, format!("dynamic call always: `{short}` of `{shown}`"));
            } else if open {
                self.add(span, DYNAMIC, true, format!("dynamic call always: `{}` is `open`", def.name));
            }
            if let Some(adt) = crate::effects::lock_of(self.hir, f)
                && !matches!(self.body.expr(r).kind, ExprKind::Local(l) if self.body.local(l).is_self)
            {
                let name = &self.hir.adts[adt.0 as usize].name;
                self.add(span, LOCK, true, format!("lock always: that of a `{name}`"));
            }
        }
        if of_prelude(self.hir, f) && PARKS.contains(&def.name.as_str()) {
            self.add(span, PARK, true, format!("park always: `{}`", def.name));
        }
        if self.hir.foreign.contains(&f) {
            self.add(span, OPAQUE, true, format!("unknown: the C function `{}`", def.name));
            return;
        }
        // An intrinsic that makes text; those that give a part of what is
        // there make none.
        let shares = ["__slice", "__typeKey", "message", "trace", "__argAt"].contains(&short.as_str());
        if costs::intrinsic(self.hir, f) && def.ret == Ty::Str && !shares {
            self.add(span, ALLOC, true, "allocation always: a new string".into());
        }
        if self.hir.file_packages[def.span.file] == "gpu" {
            let what = match def.name.as_str() {
                "GpuBuffer.download" | "GpuBuffer.read" => "from the device",
                "GpuBuffer.write" | "GpuBuffer.writeAt" | "Device.upload" => "to the device",
                _ => return,
            };
            self.add(span, TRANSFER, true, format!("transfer always: {what}"));
        }
    }
}
