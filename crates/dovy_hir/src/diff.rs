// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reverse-mode automatic differentiation as a source transformation
//! (chapter 27.8), for `@Differentiable` functions of `f64` or `f32`
//! parameters, or tensors of them, whose bodies are `let`s and a `return`
//! of arithmetic (`+ - * /`, unary `-`, `@`), `if` expressions on
//! scalars, the elementary functions of `math.diff`, the tensor methods
//! `sum`, `mean`, `item`, `relu`, `exp`, `log`, `tanh`, `sqrt`, `neg`,
//! `matmul` and `.t`, and calls to other `@Differentiable` functions.
//! A tensor's adjoint is a tensor of its shape; where an operation
//! broadcast an operand, its adjoint is summed back (`sumTo`).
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

/// The type of a parameter or a result: `f64` or `f32`, or a `Tensor`
/// of them.
#[derive(Clone, PartialEq)]
struct Ty {
    elem: String,
    tensor: bool,
}

impl Ty {
    fn parse(text: &str) -> Option<Ty> {
        let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let t = t.trim_start_matches(':');
        if matches!(t, "f64" | "f32") {
            return Some(Ty { elem: t.to_string(), tensor: false });
        }
        let inner = t.strip_prefix("Tensor<")?.strip_suffix('>')?;
        matches!(inner, "f64" | "f32").then(|| Ty { elem: inner.to_string(), tensor: true })
    }

    fn text(&self) -> String {
        if self.tensor { format!("Tensor<{}>", self.elem) } else { self.elem.clone() }
    }
}

/// What a differentiable function looks like from outside.
struct Signature {
    params: Vec<Ty>,
    ret: Ty,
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
            let params: Option<Vec<Ty>> = params_of(&f).iter().map(|(_, t)| Ty::parse(t)).collect();
            let (Some(params), Some(ret)) = (params, Ty::parse(&ret_of(&f))) else { continue };
            out.insert(name, Signature { params, ret });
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

fn ret_of(f: &SyntaxNode) -> String {
    f.children().find(|c| c.kind() == SyntaxKind::RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default()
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
/// constant without one; a scalar or a tensor.
#[derive(Clone)]
struct Operand {
    text: String,
    var: bool,
    tensor: bool,
}

impl Operand {
    fn var(text: String, tensor: bool) -> Operand {
        Operand { text, var: true, tensor }
    }

    fn text(&self) -> &str {
        &self.text
    }
}

struct Writer<'a> {
    sigs: &'a HashMap<String, Signature>,
    /// The element type: `f64` or `f32`.
    elem: String,
    forward: Vec<String>,
    /// Statements of the pullback, in forward order: written reversed.
    backward: Vec<String>,
    /// Every variable that has an adjoint, in order of creation, and
    /// whether it is a tensor.
    vars: Vec<(String, bool)>,
    locals: HashMap<String, Operand>,
    next: usize,
    /// Inside a branch of an `if`: temporaries are declared before the
    /// forward pass (in `hoisted`) and assigned where they are computed,
    /// so the pullback can read them.
    depth: usize,
    hoisted: Vec<String>,
}

type Fail = (TextRange, String);

const SCALAR_BRANCHES: &str = "an `if` in a @Differentiable function works on scalars only yet";

impl Writer<'_> {
    fn temp(&mut self, value: String, tensor: bool, at: TextRange) -> Result<Operand, Fail> {
        if tensor && self.depth > 0 {
            return Err((at, SCALAR_BRANCHES.into()));
        }
        self.next += 1;
        let t = format!("__t{}", self.next);
        let elem = self.elem.clone();
        self.bind(&t, &elem, "0.0", value);
        self.vars.push((t.clone(), tensor));
        Ok(Operand::var(t, tensor))
    }

    /// `let name = value`, or, inside a branch, an assignment to a
    /// variable declared before the forward pass.
    fn bind(&mut self, name: &str, ty: &str, initial: &str, value: String) {
        if self.depth == 0 {
            self.forward.push(format!("let {name} = {value}"));
        } else {
            self.hoisted.push(format!("var {name}: {ty} = {initial}"));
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
        self.bind(&c, "Bool", "false", cond);
        let r = format!("__t{}", self.next);
        self.hoisted.push(format!("var {r}: {} = 0.0", self.elem));
        self.vars.push((r.clone(), false));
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
        if a.tensor || b.tensor {
            return Err((e.text_range(), SCALAR_BRANCHES.into()));
        }
        self.backward = saved;
        let rev = |v: Vec<String>| v.into_iter().rev().collect::<Vec<_>>().join("\n");
        self.backward.push(format!("if {c} {{\n{}\n}} else {{\n{}\n}}", rev(then_back), rev(else_back)));
        Ok(Operand::var(r, false))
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
        if of.var {
            self.backward.push(format!("{} += {amount}", Self::adj(&of.text)));
        }
    }

    fn sub(&mut self, of: &Operand, amount: String) {
        if of.var {
            self.backward.push(format!("{} -= {amount}", Self::adj(&of.text)));
        }
    }

    fn expr(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let at = e.text_range();
        let fail = |what: &str| Err((at, format!("a @Differentiable function cannot {what} yet")));
        match e.kind() {
            LITERAL => {
                let t = e.text().to_string();
                let t = t.trim();
                let text = if t.parse::<i64>().is_ok() {
                    format!("{t}.0")
                } else if t.parse::<f64>().is_ok() || t.ends_with("f64") || t.ends_with("f32") {
                    t.to_string()
                } else {
                    return fail("use a literal that is not a number");
                };
                Ok(Operand { text, var: false, tensor: false })
            }
            PAREN_EXPR => match e.children().next() {
                Some(inner) => self.expr(&inner),
                None => fail("use an empty expression"),
            },
            PATH_EXPR => {
                let name = e.text().to_string().trim().to_string();
                match self.locals.get(&name) {
                    Some(op) => Ok(op.clone()),
                    None => Err((at, format!("`{name}` is not a parameter or a `let` of this function"))),
                }
            }
            PREFIX_EXPR => {
                let op = e.children_with_tokens().filter_map(|t| t.into_token()).find(|t| !t.kind().is_trivia());
                if op.map(|t| t.kind()) != Some(MINUS) {
                    return fail("use this prefix operator");
                }
                let Some(inner) = e.children().next() else { return fail("use an empty operand") };
                let a = self.expr(&inner)?;
                let r = self.temp(format!("-{}", a.text()), a.tensor, at)?;
                self.sub(&a, Self::adj(&r.text));
                Ok(r)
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
                let sym = match op {
                    Some(PLUS) => "+",
                    Some(MINUS) => "-",
                    Some(STAR) => "*",
                    Some(SLASH) => "/",
                    Some(AT) => "@",
                    _ => return fail("use this operator; only + - * / and @ are differentiated"),
                };
                match (a.tensor, b.tensor) {
                    (_, _) if sym == "@" => self.matmul(&a, &b, at),
                    (false, false) => self.scalar_op(&a, &b, sym, at),
                    (true, true) => self.tensor_op(&a, &b, sym, at),
                    (true, false) => self.with_scalar(&a, &b, sym, at),
                    (false, true) => Err((at, "write the tensor on the left of a scalar".into())),
                }
            }
            FIELD_EXPR => {
                let name = e.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string());
                let Some(recv) = e.children().next() else { return fail("use this expression") };
                if name.as_deref() != Some("t") {
                    return fail("read this member; `.t` of a tensor is differentiated");
                }
                let a = self.expr(&recv)?;
                if !a.tensor {
                    return Err((at, "`.t` of a scalar".into()));
                }
                let r = self.temp(format!("{}.t", a.text()), true, at)?;
                self.add(&a, format!("{}.t", Self::adj(&r.text)));
                Ok(r)
            }
            CALL_EXPR => self.call(e),
            IF_EXPR => self.branch(e),
            _ => fail("use this kind of expression"),
        }
    }

    fn scalar_op(&mut self, a: &Operand, b: &Operand, sym: &str, at: TextRange) -> Result<Operand, Fail> {
        let r = self.temp(format!("{} {sym} {}", a.text(), b.text()), false, at)?;
        let dr = Self::adj(&r.text);
        let (ta, tb) = (a.text(), b.text());
        match sym {
            "+" => {
                self.add(a, dr.clone());
                self.add(b, dr);
            }
            "-" => {
                self.add(a, dr.clone());
                self.sub(b, dr);
            }
            "*" => {
                self.add(a, format!("{dr} * {tb}"));
                self.add(b, format!("{dr} * {ta}"));
            }
            _ => {
                self.add(a, format!("{dr} / {tb}"));
                self.sub(b, format!("{dr} * {} / {tb}", r.text));
            }
        }
        Ok(r)
    }

    /// Two tensors, broadcast against each other: each adjoint is summed
    /// back to its operand's shape.
    fn tensor_op(&mut self, a: &Operand, b: &Operand, sym: &str, at: TextRange) -> Result<Operand, Fail> {
        let r = self.temp(format!("{} {sym} {}", a.text(), b.text()), true, at)?;
        let dr = Self::adj(&r.text);
        let (ta, tb) = (a.text(), b.text());
        match sym {
            "+" => {
                self.add(a, format!("{dr}.sumTo({ta}.shape)"));
                self.add(b, format!("{dr}.sumTo({tb}.shape)"));
            }
            "-" => {
                self.add(a, format!("{dr}.sumTo({ta}.shape)"));
                self.sub(b, format!("{dr}.sumTo({tb}.shape)"));
            }
            "*" => {
                self.add(a, format!("({dr} * {tb}).sumTo({ta}.shape)"));
                self.add(b, format!("({dr} * {ta}).sumTo({tb}.shape)"));
            }
            _ => {
                self.add(a, format!("({dr} / {tb}).sumTo({ta}.shape)"));
                self.sub(b, format!("({dr} * {} / {tb}).sumTo({tb}.shape)", r.text));
            }
        }
        Ok(r)
    }

    /// A tensor and a scalar: the scalar's adjoint sums over every element.
    fn with_scalar(&mut self, a: &Operand, b: &Operand, sym: &str, at: TextRange) -> Result<Operand, Fail> {
        let r = self.temp(format!("{} {sym} {}", a.text(), b.text()), true, at)?;
        let dr = Self::adj(&r.text);
        let (ta, tb) = (a.text(), b.text());
        match sym {
            "+" => {
                self.add(a, dr.clone());
                self.add(b, format!("{dr}.sum().item()"));
            }
            "-" => {
                self.add(a, dr.clone());
                self.sub(b, format!("{dr}.sum().item()"));
            }
            "*" => {
                self.add(a, format!("{dr} * {tb}"));
                self.add(b, format!("({dr} * {ta}).sum().item()"));
            }
            _ => {
                self.add(a, format!("{dr} / {tb}"));
                self.sub(b, format!("({dr} * {}).sum().item() / {tb}", r.text));
            }
        }
        Ok(r)
    }

    /// `a @ b` of two matrices: `dA = dR @ Bᵀ`, `dB = Aᵀ @ dR`.
    fn matmul(&mut self, a: &Operand, b: &Operand, at: TextRange) -> Result<Operand, Fail> {
        if !a.tensor || !b.tensor {
            return Err((at, "`@` multiplies two tensors".into()));
        }
        let r = self.temp(format!("{} @ {}", a.text(), b.text()), true, at)?;
        let dr = Self::adj(&r.text);
        self.add(a, format!("{dr} @ {}.t", b.text()));
        self.add(b, format!("{}.t @ {dr}", a.text()));
        Ok(r)
    }

    /// `x.sum()`, `x.relu()`, `a.matmul(b)` and the other tensor methods
    /// that are differentiated.
    fn method(&mut self, e: &SyntaxNode, recv: &SyntaxNode, name: &str, args: &[SyntaxNode]) -> Result<Operand, Fail> {
        let at = e.text_range();
        let a = self.expr(recv)?;
        if !a.tensor {
            return Err((at, format!("`.{name}()` of a scalar is not differentiated")));
        }
        if name == "matmul" && args.len() == 1 {
            let b = self.expr(&args[0])?;
            return self.matmul(&a, &b, at);
        }
        if !args.is_empty() {
            return Err((at, format!("`.{name}()` with arguments is not differentiated yet")));
        }
        let ta = a.text().to_string();
        let scalar = name == "item";
        if !matches!(name, "sum" | "mean" | "item" | "relu" | "exp" | "log" | "tanh" | "sqrt" | "neg") {
            return Err((
                at,
                format!(
                    "`.{name}()` is not differentiated (sum, mean, item, relu, exp, log, tanh, sqrt, neg and \
                     matmul are)"
                ),
            ));
        }
        let r = self.temp(format!("{ta}.{name}()"), !scalar, at)?;
        let (dr, tr) = (Self::adj(&r.text), r.text.clone());
        match name {
            "sum" => self.add(&a, format!("{dr}.spread({ta}.shape)")),
            "mean" => self.add(&a, format!("{dr}.spread({ta}.shape, true)")),
            "item" => self.add(&a, format!("{ta}.zerosLike() + {dr}")),
            "relu" => self.add(&a, format!("{dr} * {ta}.step()")),
            "exp" => self.add(&a, format!("{dr} * {tr}")),
            "log" => self.add(&a, format!("{dr} / {ta}")),
            "tanh" => self.add(&a, format!("{dr} - {dr} * {tr} * {tr}")),
            "sqrt" => self.add(&a, format!("{dr} / ({tr} + {tr})")),
            _ => self.sub(&a, dr),
        }
        Ok(r)
    }

    fn call(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let Some(callee) = e.children().next() else { return Err((e.text_range(), "an empty call".into())) };
        let args: Vec<SyntaxNode> = e
            .children()
            .find(|c| c.kind() == ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).filter_map(|a| a.children().next()).collect())
            .unwrap_or_default();
        if callee.kind() == FIELD_EXPR {
            let recv = callee.children().next();
            let name = callee.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string());
            if let (Some(recv), Some(name)) = (recv, name) {
                let package = recv.kind() == PATH_EXPR && !self.locals.contains_key(recv.text().to_string().trim());
                if !package {
                    return self.method(e, &recv, name.trim(), &args);
                }
            }
        }
        let path = callee.text().to_string().trim().to_string();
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
            for (o, ty) in ops.iter().zip(&sig.params) {
                if o.tensor != ty.tensor {
                    return Err((e.text_range(), format!("`{path}` takes a `{}` here", ty.text())));
                }
            }
            let tensors = sig.ret.tensor || sig.params.iter().any(|t| t.tensor);
            if tensors && self.depth > 0 {
                return Err((e.text_range(), SCALAR_BRANCHES.into()));
            }
            self.next += 1;
            let (t, pb) = (format!("__t{}", self.next), format!("__pb{}", self.next));
            let list = ops.iter().map(|o| o.text().to_string()).collect::<Vec<_>>().join(", ");
            if self.depth == 0 {
                self.forward.push(format!("let ({t}, {pb}) = {path}__vjp({list})"));
            } else {
                let n = sig.params.len();
                let ret = sig.ret.text();
                let (ty, zero) = if n == 1 {
                    (sig.params[0].text(), "0.0".to_string())
                } else {
                    (
                        format!("({})", sig.params.iter().map(Ty::text).collect::<Vec<_>>().join(", ")),
                        format!("({})", vec!["0.0"; n].join(", ")),
                    )
                };
                let whole = format!("__r{}", self.next);
                self.hoisted.push(format!("var {t}: {ret} = 0.0"));
                self.hoisted.push(format!("var {pb}: ({ret}) -> {ty} = {{ __s: {ret} -> {zero} }}"));
                self.forward.push(format!("let {whole} = {path}__vjp({list})"));
                self.forward.push(format!("{t} = {whole}.0"));
                self.forward.push(format!("{pb} = {whole}.1"));
            }
            self.vars.push((t.clone(), sig.ret.tensor));
            // Written reversed: the adjoints added, after the pullback's call.
            let g = format!("__g{}", self.next);
            for (i, o) in ops.iter().enumerate() {
                let part = if ops.len() == 1 { g.clone() } else { format!("{g}.{i}") };
                self.add(o, part);
            }
            self.backward.push(format!("let {g} = {pb}({})", Self::adj(&t)));
            return Ok(Operand::var(t, sig.ret.tensor));
        }
        if ops.len() != 1 {
            return Err((e.text_range(), format!("`{path}` is not @Differentiable")));
        }
        let a = ops.remove(0);
        if a.tensor {
            return Err((e.text_range(), format!("`{path}` of a tensor: write `.{last}()`")));
        }
        let r = self.temp(format!("{path}({})", a.text()), false, e.text_range())?;
        let (dr, tr) = (Self::adj(&r.text), r.text.clone());
        match last.as_str() {
            "exp" => self.add(&a, format!("{dr} * {tr}")),
            "log" => self.add(&a, format!("{dr} / {}", a.text())),
            "sqrt" => self.add(&a, format!("{dr} * 0.5 / {tr}")),
            "tanh" => self.add(&a, format!("{dr} * (1.0 - {tr} * {tr})")),
            "sin" if !prefix.is_empty() => {
                let c = self.temp(format!("{prefix}cos({})", a.text()), false, e.text_range())?;
                self.add(&a, format!("{dr} * {}", c.text));
            }
            "cos" if !prefix.is_empty() => {
                let s = self.temp(format!("{prefix}sin({})", a.text()), false, e.text_range())?;
                self.sub(&a, format!("{dr} * {}", s.text));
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
        Ok(r)
    }
}

/// The derivatives of one function, or why it has none.
fn derivatives(f: &SyntaxNode, sigs: &HashMap<String, Signature>) -> Result<String, Fail> {
    use SyntaxKind::*;
    let name = name_of(f).unwrap_or_default();
    let range = f.text_range();
    let mut params = Vec::new();
    for (p, ty) in params_of(f) {
        let Some(t) = Ty::parse(&ty) else {
            return Err((
                range,
                format!("@Differentiable `{name}`: parameter `{p}` must be `f64`, `f32` or a `Tensor` of them for now"),
            ));
        };
        params.push((p, t));
    }
    let Some(ret) = Ty::parse(&ret_of(f)) else {
        return Err((
            range,
            format!("@Differentiable `{name}` must return `f64`, `f32` or a `Tensor` of them for now"),
        ));
    };
    if params.is_empty() {
        return Err((range, format!("@Differentiable `{name}` has no parameter to differentiate")));
    }
    if params.iter().any(|(_, t)| t.elem != ret.elem) {
        return Err((
            range,
            format!("@Differentiable `{name}`: the parameters and the result must all be `{}`", ret.elem),
        ));
    }
    let mut w = Writer {
        sigs,
        elem: ret.elem.clone(),
        forward: Vec::new(),
        backward: Vec::new(),
        vars: Vec::new(),
        locals: params.iter().map(|(p, t)| (p.clone(), Operand::var(p.clone(), t.tensor))).collect(),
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
    if result.tensor != ret.tensor {
        return Err((range, format!("@Differentiable `{name}` must return a `{}`", ret.text())));
    }

    let elem = &ret.elem;
    let ret_ty = ret.text();
    let vis = if public(f) { "pub" } else { "internal" };
    let sig = params.iter().map(|(p, t)| format!("{p}: {}", t.text())).collect::<Vec<_>>().join(", ");
    let args = params.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>().join(", ");
    let grads_ty = if params.len() == 1 {
        params[0].1.text()
    } else {
        format!("({})", params.iter().map(|(_, t)| t.text()).collect::<Vec<_>>().join(", "))
    };
    let zero = |v: &str, tensor: bool| {
        if tensor {
            format!("var {} = {v}.zerosLike()", Writer::adj(v))
        } else {
            format!("var {}: {elem} = 0.0", Writer::adj(v))
        }
    };
    let mut out = String::new();
    writeln!(out, "\n{vis} fun {name}__vjp({sig}): ({ret_ty}, ({ret_ty}) -> {grads_ty}) {{").unwrap();
    for l in w.hoisted.iter().chain(&w.forward) {
        writeln!(out, "    {l}").unwrap();
    }
    writeln!(out, "    return ({}, {{ __seed: {ret_ty} ->", result.text()).unwrap();
    for (p, t) in &params {
        writeln!(out, "        {}", zero(p, t.tensor)).unwrap();
    }
    for (v, tensor) in &w.vars {
        writeln!(out, "        {}", zero(v, *tensor)).unwrap();
    }
    if result.var {
        writeln!(out, "        {} += __seed", Writer::adj(result.text())).unwrap();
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
    if !ret.tensor {
        writeln!(out, "\n{vis} fun {name}__grad({sig}): {grads_ty} {{").unwrap();
        writeln!(out, "    let (_, pullback) = {name}__vjp({args})\n    return pullback(1.0)\n}}").unwrap();
        writeln!(out, "\n{vis} fun {name}__valueAndGrad({sig}): ({ret_ty}, {grads_ty}) {{").unwrap();
        writeln!(out, "    let (value, pullback) = {name}__vjp({args})\n    return (value, pullback(1.0))\n}}")
            .unwrap();
    }
    Ok(out)
}

/// `grad(f)`, `valueAndGrad(f)` and `vjp(f)` (also through a package
/// name) where `f` names a differentiable function: their range and the
/// generated name, padded to the same length.
fn call_sites(
    p: &dovy_syntax::Parse,
    sigs: &HashMap<String, Signature>,
    errors: &mut Vec<Fail>,
) -> Vec<(TextRange, String)> {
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
        let Some(sig) = sigs.get(&name) else { continue };
        if sig.ret.tensor && which != "vjp" {
            errors.push((
                call.text_range(),
                format!("`{which}` needs a scalar result; `{name}` returns a tensor: use `vjp({name})` with a seed"),
            ));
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
            let mut wrong = Vec::new();
            let sites = call_sites(p, &sigs, &mut wrong);
            errors.extend(wrong.into_iter().map(|e| (i, e)));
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
