// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reverse-mode automatic differentiation as a source transformation
//! (chapter 27.8), for `@Differentiable` functions of `f64` parameters
//! returning `f64` whose bodies are `let`s and a `return` of arithmetic
//! (`+ - * /`, unary `-`), the elementary functions of `math.diff` and
//! calls to other `@Differentiable` functions.
//!
//! For such a function `f`, the file gets `f__vjp` (the value and a
//! pullback closure), `f__grad` and `f__valueAndGrad`, written as Dovy
//! after the file's own text. The forward pass keeps each intermediate
//! value in a `let`; the pullback walks them backwards, adding each
//! adjoint into its operands' (the compiled code holds only what the
//! backward pass reads: the closure captures those values). `grad(f)`,
//! `valueAndGrad(f)` and `vjp(f)` are replaced in place by the generated
//! names, padded to the same length so every position in the file stays
//! where it was.

use std::collections::HashMap;
use std::fmt::Write as _;

use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

/// What a differentiable function looks like from outside.
struct Signature {
    params: Vec<String>,
}

/// The `@Differentiable` functions of all files, by name.
fn signatures(files: &[dovy_syntax::Parse]) -> HashMap<String, Signature> {
    let mut out = HashMap::new();
    for p in files {
        for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL) {
            if !differentiable(&f) {
                continue;
            }
            let Some(name) = name_of(&f) else { continue };
            let params = params_of(&f).into_iter().map(|(n, _)| n).collect();
            out.insert(name, Signature { params });
        }
    }
    out
}

fn differentiable(f: &SyntaxNode) -> bool {
    f.children()
        .filter(|a| a.kind() == SyntaxKind::ANNOTATION)
        .any(|a| a.text().to_string().trim() == "@Differentiable")
}

fn public(f: &SyntaxNode) -> bool {
    f.children().any(|c| c.kind() == SyntaxKind::VISIBILITY && c.text().to_string().trim() == "pub")
}

fn name_of(f: &SyntaxNode) -> Option<String> {
    f.children().find(|c| c.kind() == SyntaxKind::NAME).map(|n| n.text().to_string())
}

fn params_of(f: &SyntaxNode) -> Vec<(String, String)> {
    let Some(list) = f.children().find(|c| c.kind() == SyntaxKind::PARAM_LIST) else { return Vec::new() };
    list.children()
        .filter(|p| p.kind() == SyntaxKind::PARAM)
        .map(|p| {
            let name = p.children().find(|c| c.kind() == SyntaxKind::NAME).map(|n| n.text().to_string());
            let ty = p.children().find(|c| c.kind() == SyntaxKind::PATH_TYPE).map(|n| n.text().to_string());
            (name.unwrap_or_default(), ty.unwrap_or_default())
        })
        .collect()
}

/// A value in the forward pass: a variable with an adjoint, or a
/// constant without one.
#[derive(Clone)]
enum Operand {
    Var(String),
    Const(String),
}

impl Operand {
    fn text(&self) -> &str {
        match self {
            Operand::Var(v) | Operand::Const(v) => v,
        }
    }
}

struct Writer<'a> {
    sigs: &'a HashMap<String, Signature>,
    forward: Vec<String>,
    /// Statements of the pullback, in forward order: written reversed.
    backward: Vec<String>,
    /// Every variable that has an adjoint, in order of creation.
    vars: Vec<String>,
    locals: HashMap<String, Operand>,
    next: usize,
    /// Inside a branch of an `if`: temporaries are declared before the
    /// forward pass (in `hoisted`) and assigned where they are computed,
    /// so the pullback can read them.
    depth: usize,
    hoisted: Vec<String>,
}

type Fail = (TextRange, String);

impl Writer<'_> {
    fn temp(&mut self, value: String) -> String {
        self.next += 1;
        let t = format!("__t{}", self.next);
        self.bind(&t, "0.0", value);
        self.vars.push(t.clone());
        t
    }

    /// `let name = value`, or, inside a branch, an assignment to a
    /// variable declared before the forward pass with `initial`.
    fn bind(&mut self, name: &str, initial: &str, value: String) {
        if self.depth == 0 {
            self.forward.push(format!("let {name} = {value}"));
        } else {
            self.hoisted.push(format!("var {name} = {initial}"));
            self.forward.push(format!("{name} = {value}"));
        }
    }

    /// The text of a condition, its names replaced by the values they
    /// stand for in the forward pass.
    fn condition(&self, e: &SyntaxNode) -> Result<String, Fail> {
        let base = usize::from(e.text_range().start());
        let mut text = e.text().to_string();
        let mut names: Vec<(TextRange, String)> = Vec::new();
        for n in e.descendants().filter(|n| n.kind() == SyntaxKind::PATH_EXPR) {
            let name = n.text().to_string().trim().to_string();
            match self.locals.get(&name) {
                Some(op) => names.push((n.text_range(), format!("({})", op.text()))),
                None => {
                    return Err((n.text_range(), format!("`{name}` is not a parameter or a `let` of this function")));
                }
            }
        }
        for (r, with) in names.iter().rev() {
            text.replace_range(usize::from(r.start()) - base..usize::from(r.end()) - base, with);
        }
        Ok(text)
    }

    /// `if cond { a } else { b }`: the branch taken is kept in the forward
    /// pass, and the pullback goes back through that branch only.
    fn branch(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let mut kids = e.children();
        let (Some(cond), Some(then)) = (kids.next(), kids.next()) else {
            return Err((e.text_range(), "an `if` without a condition and a block".into()));
        };
        let Some(other) = e.children().find(|c| c.kind() == ELSE_BRANCH).and_then(|b| b.children().next()) else {
            return Err((e.text_range(), "an `if` used as a value needs an `else`".into()));
        };
        let cond = self.condition(&cond)?;
        self.next += 1;
        let c = format!("__c{}", self.next);
        self.bind(&c, "false", cond);
        let r = format!("__t{}", self.next);
        self.hoisted.push(format!("var {r} = 0.0"));
        self.vars.push(r.clone());
        let saved = std::mem::take(&mut self.backward);
        self.depth += 1;
        self.forward.push(format!("if {c} {{"));
        let a = self.arm(&then)?;
        self.forward.push(format!("{r} = {}", a.text()));
        self.add(&a, Self::adj(&r));
        let then_back = std::mem::take(&mut self.backward);
        self.forward.push("} else {".into());
        let b = if other.kind() == IF_EXPR { self.expr(&other)? } else { self.arm(&other)? };
        self.forward.push(format!("{r} = {}", b.text()));
        self.add(&b, Self::adj(&r));
        let else_back = std::mem::take(&mut self.backward);
        self.forward.push("}".into());
        self.depth -= 1;
        self.backward = saved;
        let rev = |v: Vec<String>| v.into_iter().rev().collect::<Vec<_>>().join("\n");
        self.backward.push(format!("if {c} {{\n{}\n}} else {{\n{}\n}}", rev(then_back), rev(else_back)));
        Ok(Operand::Var(r))
    }

    /// The value of a block that is one expression.
    fn arm(&mut self, block: &SyntaxNode) -> Result<Operand, Fail> {
        let stmts: Vec<SyntaxNode> = block.children().collect();
        match stmts.as_slice() {
            [st] if st.kind() == SyntaxKind::EXPR_STMT => match st.children().next() {
                Some(e) => self.expr(&e),
                None => Err((st.text_range(), "an empty branch".into())),
            },
            _ => Err((
                block.text_range(),
                "a branch of an `if` in a @Differentiable function must be one expression yet".into(),
            )),
        }
    }

    fn adj(v: &str) -> String {
        format!("__d{}", v.trim_start_matches("__"))
    }

    /// `adjoint(of) += amount` when `of` is a variable.
    fn add(&mut self, of: &Operand, amount: String) {
        if let Operand::Var(v) = of {
            self.backward.push(format!("{} += {amount}", Self::adj(v)));
        }
    }

    fn sub(&mut self, of: &Operand, amount: String) {
        if let Operand::Var(v) = of {
            self.backward.push(format!("{} -= {amount}", Self::adj(v)));
        }
    }

    fn expr(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let fail = |what: &str| Err((e.text_range(), format!("a @Differentiable function cannot {what} yet")));
        match e.kind() {
            LITERAL => {
                let t = e.text().to_string();
                let t = t.trim();
                if t.parse::<i64>().is_ok() {
                    Ok(Operand::Const(format!("{t}.0")))
                } else if t.parse::<f64>().is_ok() || t.ends_with("f64") {
                    Ok(Operand::Const(t.to_string()))
                } else {
                    fail("use a literal that is not a number")
                }
            }
            PAREN_EXPR => match e.children().next() {
                Some(inner) => self.expr(&inner),
                None => fail("use an empty expression"),
            },
            PATH_EXPR => {
                let name = e.text().to_string().trim().to_string();
                match self.locals.get(&name) {
                    Some(op) => Ok(op.clone()),
                    None => Err((e.text_range(), format!("`{name}` is not a parameter or a `let` of this function"))),
                }
            }
            PREFIX_EXPR => {
                let op = e.children_with_tokens().filter_map(|t| t.into_token()).find(|t| !t.kind().is_trivia());
                if op.map(|t| t.kind()) != Some(MINUS) {
                    return fail("use this prefix operator");
                }
                let Some(inner) = e.children().next() else { return fail("use an empty operand") };
                let a = self.expr(&inner)?;
                let r = self.temp(format!("-{}", a.text()));
                let dr = Self::adj(&r);
                self.sub(&a, dr);
                Ok(Operand::Var(r))
            }
            BIN_EXPR => {
                let kids: Vec<SyntaxNode> = e.children().collect();
                let op = e
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !t.kind().is_trivia())
                    .map(|t| t.kind());
                if kids.len() != 2 {
                    return fail("use this expression");
                }
                let a = self.expr(&kids[0])?;
                let b = self.expr(&kids[1])?;
                let (sym, ok) = match op {
                    Some(PLUS) => ("+", true),
                    Some(MINUS) => ("-", true),
                    Some(STAR) => ("*", true),
                    Some(SLASH) => ("/", true),
                    _ => ("", false),
                };
                if !ok {
                    return fail("use this operator; only + - * / are differentiated");
                }
                let r = self.temp(format!("{} {sym} {}", a.text(), b.text()));
                let dr = Self::adj(&r);
                match sym {
                    "+" => {
                        self.add(&a, dr.clone());
                        self.add(&b, dr);
                    }
                    "-" => {
                        self.add(&a, dr.clone());
                        self.sub(&b, dr);
                    }
                    "*" => {
                        self.add(&a, format!("{dr} * {}", b.text()));
                        self.add(&b, format!("{dr} * {}", a.text()));
                    }
                    _ => {
                        self.add(&a, format!("{dr} / {}", b.text()));
                        self.sub(&b, format!("{dr} * {r} / {}", b.text()));
                    }
                }
                Ok(Operand::Var(r))
            }
            CALL_EXPR => self.call(e),
            IF_EXPR => self.branch(e),
            _ => fail("use this kind of expression"),
        }
    }

    fn call(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let Some(callee) = e.children().next() else { return Err((e.text_range(), "an empty call".into())) };
        let path = callee.text().to_string().trim().to_string();
        let args: Vec<SyntaxNode> = e
            .children()
            .find(|c| c.kind() == ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).filter_map(|a| a.children().next()).collect())
            .unwrap_or_default();
        let mut ops = Vec::new();
        for a in &args {
            ops.push(self.expr(a)?);
        }
        let last = path.rsplit('.').next().unwrap_or(&path).to_string();
        let prefix = &path[..path.len() - last.len()];
        if let Some(sig) = (callee.kind() == PATH_EXPR).then(|| self.sigs.get(&path)).flatten() {
            if sig.params.len() != ops.len() {
                return Err((e.text_range(), format!("`{path}` takes {} arguments", sig.params.len())));
            }
            self.next += 1;
            let (t, pb) = (format!("__t{}", self.next), format!("__pb{}", self.next));
            let list = ops.iter().map(|o| o.text().to_string()).collect::<Vec<_>>().join(", ");
            if self.depth == 0 {
                self.forward.push(format!("let ({t}, {pb}) = {path}__vjp({list})"));
            } else {
                let n = sig.params.len();
                let (ty, zero) = if n == 1 {
                    ("f64".to_string(), "0.0".to_string())
                } else {
                    (format!("({})", vec!["f64"; n].join(", ")), format!("({})", vec!["0.0"; n].join(", ")))
                };
                let whole = format!("__r{}", self.next);
                self.hoisted.push(format!("var {t} = 0.0"));
                self.hoisted.push(format!("var {pb}: (f64) -> {ty} = {{ __s: f64 -> {zero} }}"));
                self.forward.push(format!("let {whole} = {path}__vjp({list})"));
                self.forward.push(format!("{t} = {whole}.0"));
                self.forward.push(format!("{pb} = {whole}.1"));
            }
            self.vars.push(t.clone());
            // Written reversed: the adjoints added, after the pullback's call.
            let g = format!("__g{}", self.next);
            for (i, o) in ops.iter().enumerate() {
                let part = if ops.len() == 1 { g.clone() } else { format!("{g}.{i}") };
                self.add(o, part);
            }
            self.backward.push(format!("let {g} = {pb}({})", Self::adj(&t)));
            return Ok(Operand::Var(t));
        }
        if ops.len() != 1 {
            return Err((e.text_range(), format!("`{path}` is not @Differentiable")));
        }
        let a = ops.remove(0);
        let r = self.temp(format!("{path}({})", a.text()));
        let dr = Self::adj(&r);
        match last.as_str() {
            "exp" => self.add(&a, format!("{dr} * {r}")),
            "log" => self.add(&a, format!("{dr} / {}", a.text())),
            "sqrt" => self.add(&a, format!("{dr} * 0.5 / {r}")),
            "tanh" => self.add(&a, format!("{dr} * (1.0 - {r} * {r})")),
            "sin" if !prefix.is_empty() => {
                let c = self.temp(format!("{prefix}cos({})", a.text()));
                self.add(&a, format!("{dr} * {c}"));
            }
            "cos" if !prefix.is_empty() => {
                let s = self.temp(format!("{prefix}sin({})", a.text()));
                self.sub(&a, format!("{dr} * {s}"));
            }
            _ => {
                return Err((
                    e.text_range(),
                    format!(
                        "`{path}` is not @Differentiable (exp, log, sqrt and tanh of `math.diff`, and sin and cos \
                         called through the package, are)"
                    ),
                ));
            }
        }
        Ok(Operand::Var(r))
    }
}

/// The derivatives of one function, or why it has none.
fn derivatives(f: &SyntaxNode, sigs: &HashMap<String, Signature>) -> Result<String, Fail> {
    use SyntaxKind::*;
    let name = name_of(f).unwrap_or_default();
    let params = params_of(f);
    let range = f.text_range();
    for (p, ty) in &params {
        if ty.trim() != "f64" {
            return Err((range, format!("@Differentiable `{name}`: parameter `{p}` must be `f64` for now")));
        }
    }
    let ret = f.children().find(|c| c.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
    if ret.trim_start_matches(':').trim() != "f64" {
        return Err((range, format!("@Differentiable `{name}` must return `f64` for now")));
    }
    if params.is_empty() {
        return Err((range, format!("@Differentiable `{name}` has no parameter to differentiate")));
    }
    let mut w = Writer {
        sigs,
        forward: Vec::new(),
        backward: Vec::new(),
        vars: Vec::new(),
        locals: params.iter().map(|(p, _)| (p.clone(), Operand::Var(p.clone()))).collect(),
        next: 0,
        depth: 0,
        hoisted: Vec::new(),
    };
    let body = f.children().find(|c| c.kind() == FUN_BODY).ok_or((range, format!("`{name}` has no body")))?;
    let result = match body.children().next() {
        Some(block) if block.kind() == BLOCK => {
            let mut result = None;
            for st in block.children() {
                if result.is_some() {
                    return Err((st.text_range(), "a statement after `return` is never run".into()));
                }
                match st.kind() {
                    LOCAL_DECL => {
                        let bind = st.children().find(|c| c.kind() == BIND_PAT);
                        let value = st.children().filter(|c| c.kind() != BIND_PAT && c.kind() != PATH_TYPE).last();
                        let (Some(bind), Some(value)) = (bind, value) else {
                            return Err((
                                st.text_range(),
                                "a @Differentiable function can only `let name = value`".into(),
                            ));
                        };
                        if st.text().to_string().trim_start().starts_with("var") {
                            return Err((st.text_range(), "a @Differentiable function cannot use `var` yet".into()));
                        }
                        let op = w.expr(&value)?;
                        w.locals.insert(bind.text().to_string().trim().to_string(), op);
                    }
                    EXPR_STMT => match st.children().next() {
                        Some(r) if r.kind() == RETURN_EXPR => {
                            let Some(v) = r.children().next() else {
                                return Err((r.text_range(), "`return` needs a value".into()));
                            };
                            result = Some(w.expr(&v)?);
                        }
                        _ => {
                            return Err((
                                st.text_range(),
                                "a @Differentiable function can only hold `let`s and a `return` yet".into(),
                            ));
                        }
                    },
                    _ => {
                        return Err((
                            st.text_range(),
                            "a @Differentiable function can only hold `let`s and a `return` yet".into(),
                        ));
                    }
                }
            }
            result.ok_or((range, format!("`{name}` must end with `return`")))?
        }
        Some(e) => w.expr(&e)?,
        None => return Err((range, format!("`{name}` has no body"))),
    };

    let vis = if public(f) { "pub" } else { "internal" };
    let sig = params.iter().map(|(p, _)| format!("{p}: f64")).collect::<Vec<_>>().join(", ");
    let args = params.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>().join(", ");
    let grads_ty =
        if params.len() == 1 { "f64".to_string() } else { format!("({})", vec!["f64"; params.len()].join(", ")) };
    let mut out = String::new();
    writeln!(out, "\n{vis} fun {name}__vjp({sig}): (f64, (f64) -> {grads_ty}) {{").unwrap();
    for l in w.hoisted.iter().chain(&w.forward) {
        writeln!(out, "    {l}").unwrap();
    }
    writeln!(out, "    return ({}, {{ __seed: f64 ->", result.text()).unwrap();
    for (p, _) in &params {
        writeln!(out, "        var {} = 0.0", Writer::adj(p)).unwrap();
    }
    for v in &w.vars {
        writeln!(out, "        var {} = 0.0", Writer::adj(v)).unwrap();
    }
    if let Operand::Var(v) = &result {
        writeln!(out, "        {} += __seed", Writer::adj(v)).unwrap();
    }
    for l in w.backward.iter().rev() {
        writeln!(out, "        {l}").unwrap();
    }
    let grads = params.iter().map(|(p, _)| Writer::adj(p)).collect::<Vec<_>>().join(", ");
    if params.len() == 1 {
        writeln!(out, "        {grads}").unwrap();
    } else {
        writeln!(out, "        ({grads})").unwrap();
    }
    writeln!(out, "    }})\n}}").unwrap();
    writeln!(out, "\n{vis} fun {name}__grad({sig}): {grads_ty} {{").unwrap();
    writeln!(out, "    let (_, pullback) = {name}__vjp({args})\n    return pullback(1.0)\n}}").unwrap();
    writeln!(out, "\n{vis} fun {name}__valueAndGrad({sig}): (f64, {grads_ty}) {{").unwrap();
    writeln!(out, "    let (value, pullback) = {name}__vjp({args})\n    return (value, pullback(1.0))\n}}").unwrap();
    Ok(out)
}

/// `grad(f)`, `valueAndGrad(f)` and `vjp(f)` (also through a package
/// name) where `f` names a differentiable function: their range and the
/// generated name, padded to the same length.
fn call_sites(p: &dovy_syntax::Parse, sigs: &HashMap<String, Signature>) -> Vec<(TextRange, String)> {
    use SyntaxKind::*;
    let mut out = Vec::new();
    for call in p.syntax().descendants().filter(|n| n.kind() == CALL_EXPR) {
        let Some(callee) = call.children().next() else { continue };
        let path = callee.text().to_string();
        let which = path.rsplit('.').next().unwrap_or("").trim();
        if !matches!(which, "grad" | "valueAndGrad" | "vjp") || !matches!(callee.kind(), PATH_EXPR | FIELD_EXPR) {
            continue;
        }
        let args: Vec<SyntaxNode> = call
            .children()
            .find(|c| c.kind() == ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).collect())
            .unwrap_or_default();
        let [arg] = args.as_slice() else { continue };
        let name = arg.text().to_string().trim().to_string();
        if !sigs.contains_key(&name) {
            continue;
        }
        let range = call.text_range();
        let generated = format!("{name}__{which}");
        let len = usize::from(range.len());
        if generated.len() > len {
            continue;
        }
        out.push((range, format!("{}{generated}", " ".repeat(len - generated.len()))));
    }
    out
}

/// The files with derivatives written after their own text and the calls
/// to `grad`, `valueAndGrad` and `vjp` replaced; None when no file has a
/// `@Differentiable` function.
pub(crate) fn with_derivatives(files: &[dovy_syntax::Parse]) -> Option<(Vec<dovy_syntax::Parse>, Vec<(usize, Fail)>)> {
    if !files.iter().any(|p| p.syntax().text().to_string().contains("@Differentiable")) {
        return None;
    }
    let sigs = signatures(files);
    if sigs.is_empty() {
        return None;
    }
    let mut errors = Vec::new();
    let out = files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let sites = call_sites(p, &sigs);
            let mut extra = String::new();
            for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL && differentiable(n)) {
                match derivatives(&f, &sigs) {
                    Ok(text) => extra.push_str(&text),
                    Err(e) => errors.push((i, e)),
                }
            }
            if sites.is_empty() && extra.is_empty() {
                return p.clone();
            }
            let mut text = p.syntax().text().to_string();
            for (range, with) in sites.iter().rev() {
                text.replace_range(usize::from(range.start())..usize::from(range.end()), with);
            }
            text.push_str(&extra);
            let full = dovy_syntax::parse(&text);
            if full.errors().is_empty() { full } else { dovy_syntax::parse_snippet(&text) }
        })
        .collect();
    Some((out, errors))
}
