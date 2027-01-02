// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fusion without `@Fused` (chapter 27.6): a chain of element-wise
//! operations a program writes on tensors, `(a * b + k).tanh()`, becomes a
//! call of one function that computes it in one pass, with no tensor in
//! between. The function is written here, as Dovy source, next to the
//! operations it stands for, one for each different chain of the program:
//!
//! - on `gpu.tensor.DeviceTensor`s, a `@Kernel` with the chain's operations,
//!   each as the kernel of that operation computes it, and its launch;
//! - on `tensor.Tensor<f32>`s, a call of `tensor`'s own loop over blocks that
//!   stay in the cache (`chained`), which runs the chain as the steps given.
//!
//! Both give the numbers the operations give one by one, bit for bit (but
//! for a Vulkan driver, which may join operations of one kernel), and leave
//! the work to them when the tensors' shapes differ. A function of the
//! program that is one such expression is no end to a chain: where its call
//! is an operand of an operation, or is given the result of one, the
//! function's operations take the place of the call. The chains are found
//! once every body is checked, so by the types, and only in a build: what
//! an editor asks about is the program as written.
//!
//! The compiler written in Dovy does the same in
//! `src/compiler/src/check/chains.dovy`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use dovy_syntax::SyntaxKind::FUN_DECL;

use crate::collect::{Cx, Item, Source, fun_signature};
use crate::{AdtId, BinOp, Body, Builtin, ExprId, ExprKind, FloatTy, FuncId, FuncKind, Ty, UnOp};

/// Chains longer than this are cut: a kernel takes so many arguments, and
/// the loop over blocks so many steps.
const MOST_OPS: usize = 12;
const MOST_TENSORS: usize = 6;
const MOST_NUMBERS: usize = 8;

/// Where a chain is computed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Cpu,
    Device,
}

/// The tensor types of the program, and the file the functions of each are
/// written in: that of `anchor`.
struct Home {
    place: Place,
    adt: AdtId,
    file: usize,
    at: dovy_syntax::TextRange,
}

/// An operation: its name as a method, and in a chain's own.
#[derive(Clone, Copy)]
struct Operation {
    method: &'static str,
    /// What the step is called in the plan of the loop over blocks; `\0` for
    /// one only a device has.
    step: char,
    /// Its kernel's code of `a` (and `b`), `""` for one only the CPU has.
    code: &'static str,
}

const fn op(method: &'static str, step: char, code: &'static str) -> Operation {
    Operation { method, step, code }
}

/// Of two tensors.
const PAIRS: [Operation; 12] = [
    op("add", '+', "{a} + {b}"),
    op("sub", '-', "{a} - {b}"),
    op("mul", '*', "{a} * {b}"),
    op("div", '/', "{a} / {b}"),
    op("maximum", '\0', "if {b} > {a} then {b} else {a}"),
    op("minimum", '\0', "if {b} < {a} then {b} else {a}"),
    op("reluBackward", '\0', "if {b} > 0.0 then {a} else 0.0"),
    op("tanhBackward", '\0', "{a} * (1.0 - {b} * {b})"),
    op("sigmoidBackward", '\0', "{a} * {b} * (1.0 - {b})"),
    op("geluBackward", '\0', "{a} * geluSlope({b})"),
    op("geluExactBackward", '\0', "{a} * geluExactSlope({b})"),
    op("siluBackward", '\0', "zippedOf(SILU_BACK, {a}, {b}, 1.0, 1.0)"),
];

/// Of a tensor and a number, which the launch turns into what the kernel of
/// `x op k` takes.
const SCALED: [(&str, char, &str, &str); 4] = [
    ("add", '+', "mulAdd(1.0, {a}, {b})", "{k}"),
    ("sub", '-', "mulAdd(1.0, {a}, {b})", "-{k}"),
    ("mul", '*', "mulAdd({b}, {a}, 0.0)", "{k}"),
    ("div", '/', "mulAdd({b}, {a}, 0.0)", "1.0 / {k}"),
];

/// Of one tensor.
const SINGLES: [Operation; 12] = [
    op("neg", 'n', "mulAdd(-1.0, {a}, 0.0)"),
    op("relu", 'r', "if {a} > 0.0 then {a} else 0.0"),
    op("exp", 'e', "{a}.exp()"),
    op("tanh", 't', "{a}.tanh()"),
    op("gelu", 'g', "geluOf({a})"),
    op("geluExact", 'x', "geluExactOf({a})"),
    op("silu", 's', "{a} * sigmoidOf({a})"),
    op("sqrt", 'q', "{a}.sqrt()"),
    op("sigmoid", '\0', "sigmoidOf({a})"),
    op("log", '\0', "{a}.log()"),
    op("square", '\0', "{a} * {a}"),
    op("abs", '\0', "{a}.abs()"),
];

/// What an expression is in a chain.
#[derive(Clone, Copy)]
enum Step {
    /// Entry `i` of `PAIRS`, of two tensors.
    Pair(usize, ExprId, ExprId),
    /// Entry `i` of `SCALED`, of a tensor and a number; the number first when
    /// `turned`, which for `-` and `/` is an operation of its own.
    Scaled {
        i: usize,
        tensor: ExprId,
        number: ExprId,
        turned: bool,
    },
    Single(usize, ExprId),
}

impl Step {
    /// The tensors it is of, in the order they are worked out.
    fn operands(&self) -> Vec<ExprId> {
        match *self {
            Step::Pair(_, a, b) => vec![a, b],
            Step::Scaled { tensor, .. } | Step::Single(_, tensor) => vec![tensor],
        }
    }
}

/// A chain while it is read.
#[derive(Default)]
struct Chain {
    /// The tensors and the numbers it is of.
    tensors: Vec<ExprId>,
    numbers: Vec<ExprId>,
    /// Both, in the order the program works them out: whether it is a
    /// number, and which.
    order: Vec<(bool, usize)>,
    /// The tensors read before the last operand that is more than a
    /// variable, which may have changed what a variable holds.
    before: usize,
    /// Its name: every operand and operation, in the order they are met.
    name: Vec<String>,
    /// The lines of the kernel's body.
    lines: Vec<String>,
    /// What the launch passes for each number.
    passed: Vec<String>,
    /// The steps of the loop over blocks, four characters each: the
    /// operation, its operands and where the result goes.
    steps: Vec<String>,
    ops: usize,
    /// An operand that is more than a variable came after an operation.
    late: bool,
}

/// A value of a chain: its name in the kernel, in the steps, and as the
/// operations written one by one.
struct Value {
    code: String,
    step: char,
    plain: String,
}

fn is_f32(ty: Ty) -> bool {
    ty == Ty::Float(FloatTy::F32)
}

/// Whether `ty` is the tensor of `home`.
fn is_tensor(cx: &Cx, home: &Home, ty: Ty) -> bool {
    cx.hir.adt_of(ty).is_some_and(|(adt, args)| adt == home.adt && args.iter().all(|a| is_f32(*a)))
}

/// A variable, a field of one or a number: worked out at any time alike.
fn is_plain(body: &Body, e: ExprId) -> bool {
    match &body.expr(e).kind {
        ExprKind::Local(_) | ExprKind::Lit(_) => true,
        ExprKind::Field { base, .. } | ExprKind::NonNull(base) => is_plain(body, *base),
        // `f32(0.5)`.
        ExprKind::Builtin(Builtin::Convert, args) => {
            args.iter().all(|a| matches!(body.expr(*a).kind, ExprKind::Lit(_)))
        }
        _ => false,
    }
}

/// The operation `e` is, on the tensors of `home`.
fn step_of(cx: &Cx, home: &Home, body: &Body, e: ExprId) -> Option<Step> {
    let expr = body.expr(e);
    let ExprKind::Call { func, receiver: Some(on), args, defaults, .. } = &expr.kind else { return None };
    if !is_tensor(cx, home, expr.ty) || !defaults.is_empty() {
        return None;
    }
    let def = cx.hir.func(*func);
    let name = def.name.rsplit('.').next().unwrap_or(&def.name);
    // A type's second `add` is `add$1`.
    let name = name.split('$').next().unwrap_or(name);
    // `k * x` is a method the package of the tensor gives numbers.
    let own = match def.kind {
        FuncKind::Method { adt, mutates: false } => adt == home.adt,
        _ => false,
    };
    let known = |op: &Operation| match home.place {
        Place::Cpu => op.step != '\0',
        Place::Device => true,
    };
    let scaled = |name: &str| SCALED.iter().position(|s| s.0 == name);
    match args[..] {
        [] if own => {
            let i = SINGLES.iter().position(|o| o.method == name && known(o))?;
            Some(Step::Single(i, *on))
        }
        [(_, other)] if own && is_f32(body.expr(other).ty) => {
            Some(Step::Scaled { i: scaled(name)?, tensor: *on, number: other, turned: false })
        }
        [(_, other)] if own && is_tensor(cx, home, body.expr(other).ty) => {
            let i = PAIRS.iter().position(|o| o.method == name && known(o))?;
            Some(Step::Pair(i, *on, other))
        }
        [(_, other)]
            if is_f32(body.expr(*on).ty)
                && is_tensor(cx, home, body.expr(other).ty)
                && cx.pkgs.file_pkg.get(def.span.file) == cx.pkgs.file_pkg.get(home.file) =>
        {
            Some(Step::Scaled { i: scaled(name)?, tensor: other, number: *on, turned: true })
        }
        _ => None,
    }
}

impl Chain {
    /// The place of `e` among the tensors: a variable met twice has one.
    fn tensor(&mut self, body: &Body, e: ExprId) -> usize {
        self.operand(body, e);
        if let ExprKind::Local(l) = body.expr(e).kind
            && let Some(i) = (self.before..self.tensors.len())
                .find(|i| matches!(body.expr(self.tensors[*i]).kind, ExprKind::Local(m) if m == l))
        {
            return i;
        }
        self.tensors.push(e);
        self.order.push((false, self.tensors.len() - 1));
        self.tensors.len() - 1
    }

    fn number(&mut self, body: &Body, e: ExprId) -> usize {
        self.operand(body, e);
        self.numbers.push(e);
        self.order.push((true, self.numbers.len() - 1));
        self.numbers.len() - 1
    }

    /// Notes `e`, an operand, when it is more than a variable.
    fn operand(&mut self, body: &Body, e: ExprId) {
        if !is_plain(body, e) {
            self.late |= self.ops > 0;
            self.before = self.tensors.len();
        }
    }

    /// The arguments of the call of its function, each with its parameter,
    /// worked out in the order written.
    fn args(&self) -> Vec<(usize, ExprId)> {
        let place = |&(number, i): &(bool, usize)| {
            if number { (self.tensors.len() + i, self.numbers[i]) } else { (i, self.tensors[i]) }
        };
        self.order.iter().map(place).collect()
    }

    /// Reads `e`, whose result goes to the place `depth` of those kept
    /// between steps.
    fn read(&mut self, body: &Body, steps: &HashMap<ExprId, Step>, e: ExprId, depth: usize) -> Value {
        let Some(step) = steps.get(&e) else {
            let known = self.tensors.len();
            let i = self.tensor(body, e);
            if i == known {
                self.lines.push(format!("let e{i} = x{i}[i]"));
            }
            self.name.push(format!("x{i}"));
            return Value { code: format!("e{i}"), step: (b'A' + i as u8) as char, plain: format!("x{i}") };
        };
        let (name, mark, code, plain, first, second) = match *step {
            Step::Single(i, a) => {
                let a = self.read(body, steps, a, depth);
                let o = SINGLES[i];
                let plain = format!("{}.{}()", a.plain, o.method);
                (o.method.to_string(), o.step, o.code.replace("{a}", &a.code), plain, a.step, '.')
            }
            Step::Pair(i, a, b) => {
                let a = self.read(body, steps, a, depth);
                // What `a` is keeps its place while `b` is worked out.
                let b = self.read(body, steps, b, depth + usize::from(a.step.is_ascii_digit()));
                let o = PAIRS[i];
                let plain = format!("{}.{}({})", a.plain, o.method, b.plain);
                let code = o.code.replace("{a}", &a.code).replace("{b}", &b.code);
                (o.method.to_string(), o.step, code, plain, a.step, b.step)
            }
            Step::Scaled { i, tensor, number, turned } => {
                let (method, mark, code, passed) = SCALED[i];
                let before = turned.then(|| self.number(body, number));
                let a = self.read(body, steps, tensor, depth);
                let k = before.unwrap_or_else(|| self.number(body, number));
                self.passed.push(passed.replace("{k}", &format!("k{k}")));
                let code = code.replace("{a}", &a.code).replace("{b}", &format!("k{k}"));
                let number = (b'a' + k as u8) as char;
                self.name.push(format!("k{k}"));
                // `k - x` and `k / x`; the others take their two sides in
                // either order.
                let aside = turned && matches!(method, "sub" | "div");
                let plain = match (aside, method) {
                    (true, "sub") => format!("{}.subtractedFrom(k{k})", a.plain),
                    (true, _) => format!("{}.dividing(k{k})", a.plain),
                    _ => format!("{}.{method}(k{k})", a.plain),
                };
                let (first, second) = if aside { (number, a.step) } else { (a.step, number) };
                (if aside { format!("{method}From") } else { method.to_string() }, mark, code, plain, first, second)
            }
        };
        let v = self.ops;
        self.ops += 1;
        self.name.push(name);
        self.lines.push(format!("let v{v}: f32 = {code}"));
        let to = (b'0' + depth as u8) as char;
        self.steps.push(format!("{mark}{first}{second}{to}"));
        Value { code: format!("v{v}"), step: to, plain }
    }

    /// The function that computes it on the CPU, and its name.
    fn on_cpu(&self, plain: &str) -> (String, String) {
        let name = format!("chained_{}", self.name.join("_"));
        let mut steps = self.steps.concat();
        // The last result is the chain's.
        steps.pop();
        steps.push('=');
        let all = |n: usize, p: &str| (0..n).map(|i| format!("{p}{i}")).collect::<Vec<_>>();
        let mut params: Vec<String> =
            all(self.tensors.len(), "x").iter().map(|x| format!("{x}: Tensor<f32>")).collect();
        params.extend(all(self.numbers.len(), "k").iter().map(|k| format!("{k}: f32")));
        let text = format!(
            "internal fun {name}({}): Tensor<f32> {{\n    if x0.count >= {} {{\n        let y = chained(\"{steps}\", [{}], [{}])\n        if y != null {{\n            return y\n        }}\n    }}\n    return {plain}\n}}\n",
            params.join(", "),
            if self.ops > 2 { "CHAIN_LEAST" } else { "CHAIN_LEAST_TWO" },
            all(self.tensors.len(), "x").join(", "),
            all(self.numbers.len(), "k").join(", "),
        );
        (name, text)
    }

    /// The kernel that computes it, the function that launches it, and their
    /// names.
    fn on_device(&self, plain: &str, last: &str) -> (String, String, String, String) {
        let key = self.name.join("_");
        let (kernel, name) = (format!("chain_{key}"), format!("chained_{key}"));
        let xs: Vec<String> = (0..self.tensors.len()).map(|i| format!("x{i}")).collect();
        let ks: Vec<String> = (0..self.numbers.len()).map(|i| format!("k{i}")).collect();
        let mut code = String::from("@Kernel\n");
        let slices: String = xs.iter().map(|x| format!(", {x}: GpuSlice<f32>")).collect();
        let numbers: String = ks.iter().map(|k| format!(", {k}: f32")).collect();
        let _ = writeln!(code, "internal fun {kernel}(thread: Thread{slices}, y: GpuSlice<f32>{numbers}) {{");
        let _ = writeln!(code, "    let i = thread.global.x");
        for line in &self.lines {
            let _ = writeln!(code, "    {line}");
        }
        let _ = writeln!(code, "    y[i] = {last}\n}}");
        let mut params: Vec<String> = xs.iter().map(|x| format!("{x}: DeviceTensor")).collect();
        params.extend(ks.iter().map(|k| format!("{k}: f32")));
        let mut text = format!("internal fun {name}({}): DeviceTensor {{\n", params.join(", "));
        if xs.len() > 1 {
            let differ: Vec<String> = xs[1..].iter().map(|x| format!("{x}.shape != x0.shape")).collect();
            let _ = writeln!(text, "    if {} {{\n        return {plain}\n    }}", differ.join(" or "));
        }
        let slices: String = xs.iter().map(|x| format!("{x}.slice, ")).collect();
        let passed: String = self.passed.iter().map(|k| format!("{k}, ")).collect();
        let _ = writeln!(
            text,
            "    let y = room(x0.device, x0.shape)\n    if y.count > 0 {{\n        done({}({slices}y.slice, {passed}on = x0.device, threads = y.count))\n    }}\n    return y\n}}",
            crate::kernel::launcher_name(&kernel)
        );
        (kernel, code, name, text)
    }
}

/// Declares the function `name`, written in `text`, in the file of `home`.
fn declare(cx: &mut Cx, home: &Home, name: &str, text: &str) -> Option<(FuncId, dovy_syntax::SyntaxNode)> {
    let parse = dovy_syntax::parse(text);
    assert!(parse.errors().is_empty(), "the generated `{name}` parses:\n{text}\n{:?}", parse.errors());
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?.clone();
    let scope = std::mem::take(&mut cx.scope);
    let f = fun_signature(cx, home.file, &node, name.to_string(), FuncKind::Free, None, false);
    cx.scope = scope;
    let f = f?;
    cx.sources[f.0 as usize] = Source::Generated { file: home.file, node: node.clone(), at: home.at };
    cx.hir.funcs[f.0 as usize].span.range = home.at;
    let pkg = cx.pkgs.pkg_of(home.file);
    cx.pkgs.items[pkg].insert(name.to_string(), Item::Func(f));
    Some((f, node))
}

/// The tensors of the packages the program uses. `anchor` is a function of
/// the file whose names the chains of each are written with.
fn homes(cx: &Cx) -> Vec<Home> {
    let of = |package: &str, tensor: &str, anchor: &str, place: Place| {
        let pkg = cx.pkgs.names.iter().position(|n| n == package)?;
        let Some(Item::Adt(adt)) = cx.pkgs.items[pkg].get(tensor) else { return None };
        let Some(Item::Func(f)) = cx.pkgs.items[pkg].get(anchor) else { return None };
        let span = cx.hir.func(*f).span;
        Some(Home { place, adt: *adt, file: span.file, at: span.range })
    };
    [of("std.tensor", "Tensor", "chained", Place::Cpu), of("std.gpu.tensor", "DeviceTensor", "mappedOf", Place::Device)]
        .into_iter()
        .flatten()
        .collect()
}

/// How many functions, one called in the other, take the place of a call.
const MOST_DEEP: u8 = 8;
/// How many expressions they may add to a function: one that calls another
/// twice, which does the same, doubles at each.
const MOST_ADDED: usize = 2000;

/// What a function whose body is one expression gives.
fn given(body: &Body) -> Option<ExprId> {
    let mut e = body.root?;
    loop {
        match &body.expr(e).kind {
            ExprKind::Block { stmts, tail: Some(tail) } if stmts.is_empty() => e = *tail,
            ExprKind::Return(Some(value)) => e = *value,
            _ => return Some(e),
        }
    }
}

/// The functions of the program that are one expression of operations on the
/// tensors of `home`, of their parameters and of numbers, and call nothing
/// else. One with an annotation or a condition stays a call.
fn helpers(cx: &Cx, home: &Home) -> HashMap<FuncId, ExprId> {
    let marked: HashSet<FuncId> = cx
        .hir
        .annotations
        .iter()
        .filter_map(|u| if let crate::Annotated::Func(f) = u.owner { Some(f) } else { None })
        .collect();
    let mut found = HashMap::new();
    for (i, def) in cx.hir.funcs.iter().enumerate() {
        let f = FuncId(i as u32);
        let Some(body) = &def.body else { continue };
        if !matches!(def.kind, FuncKind::Free)
            || !def.generics.is_empty()
            || !is_tensor(cx, home, def.ret)
            || marked.contains(&f)
            || cx.hir.contracts.contains_key(&f)
            || cx.hir.ret_conds.contains_key(&f)
            || def.params.iter().enumerate().any(|(p, param)| {
                param.inout || param.lazy || param.variadic || cx.hir.param_conds.contains_key(&(f, p))
            })
        {
            continue;
        }
        if let Some(e) = given(body)
            && !matches!(body.expr(e).kind, ExprKind::Local(_))
            && within(cx, home, body, e)
        {
            found.insert(f, e);
        }
    }
    // One that calls a function which is none of them is none either.
    loop {
        let out: Vec<FuncId> = found
            .iter()
            .filter(|(f, e)| {
                let body = cx.hir.func(**f).body.as_ref().expect("a helper has a body");
                let mut calls = Vec::new();
                inner_calls(cx, home, body, **e, &mut calls);
                calls.iter().any(|c| !found.contains_key(c))
            })
            .map(|(f, _)| *f)
            .collect();
        if out.is_empty() {
            return found;
        }
        for f in out {
            found.remove(&f);
        }
    }
}

/// The call of a function that may be a helper: free, with every argument
/// written, in the order of its parameters.
fn helper_call(cx: &Cx, home: &Home, body: &Body, e: ExprId) -> Option<(FuncId, Vec<ExprId>)> {
    let expr = body.expr(e);
    let ExprKind::Call { func, receiver: None, args, defaults, targs } = &expr.kind else { return None };
    let plain = defaults.is_empty() && targs.is_empty() && args.iter().enumerate().all(|(i, (p, _))| i == *p);
    (plain && is_tensor(cx, home, expr.ty)).then(|| (*func, args.iter().map(|(_, a)| *a).collect()))
}

/// What `e` is worked out from, when it is something a helper may hold: an
/// operation of a chain, arithmetic on `f32`, or a call of a helper.
fn parts(cx: &Cx, home: &Home, body: &Body, e: ExprId) -> Option<Vec<ExprId>> {
    if let Some(step) = step_of(cx, home, body, e) {
        return Some(match step {
            Step::Pair(_, a, b) => vec![a, b],
            Step::Scaled { tensor, number, turned: false, .. } => vec![tensor, number],
            Step::Scaled { tensor, number, .. } => vec![number, tensor],
            Step::Single(_, a) => vec![a],
        });
    }
    let expr = body.expr(e);
    match expr.kind {
        ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, a, b) if is_f32(expr.ty) => {
            Some(vec![a, b])
        }
        ExprKind::Unary(UnOp::Neg, a) if is_f32(expr.ty) => Some(vec![a]),
        _ => helper_call(cx, home, body, e).map(|(_, args)| args),
    }
}

/// Whether `e` holds only what a helper may.
fn within(cx: &Cx, home: &Home, body: &Body, e: ExprId) -> bool {
    is_plain(body, e) || parts(cx, home, body, e).is_some_and(|p| p.iter().all(|a| within(cx, home, body, *a)))
}

/// The functions called in `e` that are to be helpers.
fn inner_calls(cx: &Cx, home: &Home, body: &Body, e: ExprId, out: &mut Vec<FuncId>) {
    if is_plain(body, e) {
        return;
    }
    if step_of(cx, home, body, e).is_none()
        && let Some((f, _)) = helper_call(cx, home, body, e)
    {
        out.push(f);
    }
    for a in parts(cx, home, body, e).into_iter().flatten() {
        inner_calls(cx, home, body, a, out);
    }
}

/// The parameters a helper reads, in the order it does, each as its place.
fn reads(cx: &Cx, home: &Home, body: &Body, e: ExprId, out: &mut Vec<usize>) {
    let mut at = e;
    while let ExprKind::Field { base, .. } | ExprKind::NonNull(base) = &body.expr(at).kind {
        at = *base;
    }
    if let ExprKind::Local(l) = &body.expr(at).kind {
        out.extend(body.params.iter().position(|p| p == l));
        return;
    }
    for a in parts(cx, home, body, e).into_iter().flatten() {
        reads(cx, home, body, a, out);
    }
}

/// Puts what the helpers compute where `body` calls them, when that joins
/// their operations to others.
fn open_helpers(cx: &Cx, home: &Home, helpers: &HashMap<FuncId, ExprId>, body: &mut Body) {
    let mut deep: HashMap<ExprId, u8> = HashMap::new();
    // What is put in place is at the end, and looked at in its turn.
    let mut i = 0;
    let mut operands: HashSet<ExprId> = (0..body.exprs.len())
        .filter_map(|e| step_of(cx, home, body, ExprId(e as u32)))
        .flat_map(|s| s.operands())
        .collect();
    let most = body.exprs.len() + MOST_ADDED;
    while i < body.exprs.len() && body.exprs.len() < most {
        let e = ExprId(i as u32);
        i += 1;
        let Some((func, args)) = helper_call(cx, home, body, e) else { continue };
        let Some(&given) = helpers.get(&func) else { continue };
        let depth = deep.get(&e).copied().unwrap_or(0);
        let joins = operands.contains(&e)
            || args.iter().any(|a| {
                step_of(cx, home, body, *a).is_some()
                    || helper_call(cx, home, body, *a).is_some_and(|(f, _)| helpers.contains_key(&f))
            });
        if depth >= MOST_DEEP || !joins {
            continue;
        }
        let from = cx.hir.func(func).body.as_ref().expect("a helper has a body");
        let mut read = Vec::new();
        reads(cx, home, from, given, &mut read);
        // An argument is worked out once and, when one does more than compute,
        // in the order written.
        let pure = args.iter().all(|a| is_pure(cx, home, helpers, body, *a));
        let once = |p: usize| read.iter().filter(|r| **r == p).count() == 1;
        let fits = if pure {
            args.iter().enumerate().all(|(p, a)| is_plain(body, *a) || once(p))
        } else {
            read.iter().copied().eq(0..args.len())
        };
        if !fits {
            continue;
        }
        let first = body.exprs.len();
        let span = body.expr(e).span;
        let to = copied(from, given, &args, body, span);
        for n in first..body.exprs.len() {
            let n = ExprId(n as u32);
            deep.insert(n, depth + 1);
            operands.extend(step_of(cx, home, body, n).iter().flat_map(|s| s.operands()));
        }
        // The copy takes the place of the call, whose place others know.
        body.exprs[e.0 as usize].kind = body.expr(to).kind.clone();
        body.exprs[to.0 as usize].kind = ExprKind::Lit(crate::Lit::Unit);
        body.exprs[to.0 as usize].ty = Ty::Unit;
        deep.insert(e, depth + 1);
        operands.extend(step_of(cx, home, body, e).iter().flat_map(|s| s.operands()));
        // A helper that only calls another is that call now.
        i = i.min(e.0 as usize);
    }
}

/// Whether working `e` out does nothing but compute, on what the body holds.
fn is_pure(cx: &Cx, home: &Home, helpers: &HashMap<FuncId, ExprId>, body: &Body, e: ExprId) -> bool {
    if is_plain(body, e) {
        return true;
    }
    if step_of(cx, home, body, e).is_none()
        && helper_call(cx, home, body, e).is_some_and(|(f, _)| !helpers.contains_key(&f))
    {
        return false;
    }
    parts(cx, home, body, e).is_some_and(|p| p.iter().all(|a| is_pure(cx, home, helpers, body, *a)))
}

/// The expression `e` of the helper `from` at the end of `body`, with `args`
/// for its parameters.
fn copied(from: &Body, e: ExprId, args: &[ExprId], body: &mut Body, span: crate::Span) -> ExprId {
    let expr = from.expr(e);
    if let ExprKind::Local(l) = &expr.kind
        && let Some(p) = from.params.iter().position(|p| p == l)
    {
        // Each place has an expression of its own.
        return again(body, args[p]);
    }
    let mut copy = |e: &ExprId| copied(from, *e, args, body, span);
    let kind = match &expr.kind {
        ExprKind::Call { func, receiver, args, targs, .. } => ExprKind::Call {
            func: *func,
            receiver: receiver.as_ref().map(&mut copy),
            args: args.iter().map(|(p, a)| (*p, copy(a))).collect(),
            defaults: Vec::new(),
            targs: targs.clone(),
        },
        ExprKind::Binary(op, a, b) => ExprKind::Binary(*op, copy(a), copy(b)),
        ExprKind::Unary(op, a) => ExprKind::Unary(*op, copy(a)),
        ExprKind::Field { base, index } => ExprKind::Field { base: copy(base), index: *index },
        ExprKind::NonNull(a) => ExprKind::NonNull(copy(a)),
        ExprKind::Builtin(b, parts) => ExprKind::Builtin(*b, parts.iter().map(copy).collect()),
        other => other.clone(),
    };
    body.exprs.push(crate::Expr { kind, ty: expr.ty, span });
    ExprId(body.exprs.len() as u32 - 1)
}

/// `e` of `body` once more when it is a variable or the like, `e` itself when
/// it is worked out: it is then in one place.
fn again(body: &mut Body, e: ExprId) -> ExprId {
    if !is_plain(body, e) {
        return e;
    }
    let mut expr = body.expr(e).clone();
    match &mut expr.kind {
        ExprKind::Field { base, .. } | ExprKind::NonNull(base) => *base = again(body, *base),
        ExprKind::Builtin(_, parts) => {
            for p in parts.iter_mut() {
                *p = again(body, *p);
            }
        }
        _ => {}
    }
    body.exprs.push(expr);
    ExprId(body.exprs.len() as u32 - 1)
}

/// Makes each chain of two operations or more a call of the function that
/// computes it.
pub(crate) fn fuse(cx: &mut Cx) {
    let homes = homes(cx);
    for home in &homes {
        let helpers = helpers(cx, home);
        if helpers.is_empty() {
            continue;
        }
        for f in 0..cx.hir.funcs.len() {
            let called = |e: &crate::Expr| matches!(&e.kind, ExprKind::Call { func, .. } if helpers.contains_key(func));
            if !cx.hir.funcs[f].body.as_ref().is_some_and(|b| b.exprs.iter().any(called)) {
                continue;
            }
            // The body is read by others meanwhile: a helper may call itself.
            let Some(mut body) = cx.hir.funcs[f].body.clone() else { continue };
            open_helpers(cx, home, &helpers, &mut body);
            cx.hir.funcs[f].body = Some(body);
        }
    }
    let mut made: HashMap<(Place, String), FuncId> = HashMap::new();
    let written = cx.hir.funcs.len();
    for home in &homes {
        for f in 0..written {
            let Some(body) = &cx.hir.funcs[f].body else { continue };
            let steps: HashMap<ExprId, Step> = (0..body.exprs.len())
                .map(|i| ExprId(i as u32))
                .filter_map(|e| Some((e, step_of(cx, home, body, e)?)))
                .collect();
            if steps.len() < 2 {
                continue;
            }
            let inner: HashSet<ExprId> = steps.values().flat_map(|s| s.operands()).collect();
            let mut roots: Vec<ExprId> = steps.keys().filter(|e| !inner.contains(e)).copied().collect();
            roots.sort();
            let mut calls = Vec::new();
            let mut at = 0;
            while at < roots.len() {
                let root = roots[at];
                at += 1;
                let mut chain = Chain::default();
                let value = chain.read(body, &steps, root, 0);
                if chain.ops < 2 {
                    continue;
                }
                if chain.late
                    || chain.ops > MOST_OPS
                    || chain.tensors.len() > MOST_TENSORS
                    || chain.numbers.len() > MOST_NUMBERS
                {
                    // Without its last operation, then.
                    roots.extend(steps[&root].operands().into_iter().filter(|e| steps.contains_key(e)));
                    continue;
                }
                calls.push((root, chain, value));
            }
            for (root, chain, value) in calls {
                let key = (home.place, chain.name.join("_"));
                let func = match made.get(&key) {
                    Some(f) => *f,
                    None => {
                        let (name, text) = match home.place {
                            Place::Cpu => chain.on_cpu(&value.plain),
                            Place::Device => {
                                let (kernel, code, name, text) = chain.on_device(&value.plain, &value.code);
                                let Some((k, node)) = declare(cx, home, &kernel, &code) else { continue };
                                crate::kernel::expand(cx, home.file, &node, k);
                                (name, text)
                            }
                        };
                        let Some((f, _)) = declare(cx, home, &name, &text) else { continue };
                        made.insert(key, f);
                        f
                    }
                };
                let args = chain.args();
                let Some(body) = cx.hir.funcs[f].body.as_mut() else { continue };
                body.exprs[root.0 as usize].kind =
                    ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs: Vec::new() };
            }
        }
    }
    crate::check::check_from(cx, written);
}
