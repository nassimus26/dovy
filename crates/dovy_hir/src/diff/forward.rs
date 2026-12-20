// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Forward-mode automatic differentiation (chapter 27.8): for a
//! `@Differentiable` function `f`, `f__jvp` takes `f`'s parameters and a
//! tangent for each differentiable one, and gives `f`'s value with the
//! directional derivative along those tangents (the Jacobian times the
//! tangent vector), in one pass and with no lists: each value is carried
//! with its tangent, the way dual numbers are. `jvp(f)` is replaced by
//! `f__jvp`.
//!
//! The body is written again statement by statement: the variables keep
//! their names, each next to `__d<name>`, its tangent, so loops and
//! conditions are copied as they are. A value whose tangent is known to
//! be zero (a constant) carries none.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

use super::{Fail, MASKS, SCALAR_FUNCTIONS, Signature, TENSOR_MAKERS, Ty, name_of, params_of, public, ret_of};

/// A value and its tangent: None when the tangent is zero.
#[derive(Clone)]
struct Dual {
    v: String,
    d: Option<String>,
    tensor: bool,
    /// A tensor on a mesh (29.10), whose tangent is one too.
    mesh: bool,
}

impl Dual {
    fn constant(v: String, tensor: bool) -> Dual {
        Dual { v, d: None, tensor, mesh: false }
    }

    /// The tangent, a zero of the value's shape when there is none.
    fn tangent(&self) -> String {
        match &self.d {
            Some(d) => d.clone(),
            None if self.mesh => format!("{}.zerosLike().must()", self.v),
            None if self.tensor => format!("{}.zerosLike()", self.v),
            None => "0.0".into(),
        }
    }
}

struct Fwd<'a> {
    sigs: &'a HashMap<String, Signature>,
    returns: &'a HashMap<String, bool>,
    /// The functions that get an `__jvp`: the `@Differentiable` ones.
    forward: &'a HashSet<String>,
    out: Vec<String>,
    locals: HashMap<String, Dual>,
    /// The function's `var`s: their tangents are `var`s too, declared
    /// with them whatever their first value.
    mutable: HashSet<String>,
    next: usize,
    /// The loops the statement being written is in: `break` and
    /// `continue` are written as they are inside one.
    loops: usize,
    /// The `Mesh` parameters.
    mesh_params: HashSet<String>,
    /// The element type of the result: `f64` or `f32`.
    elem: String,
}

fn tangent_name(name: &str) -> String {
    format!("__d{}", name.trim_start_matches("__"))
}

impl Fwd<'_> {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("__f{}", self.next)
    }

    /// `let`s for a value and its tangent.
    fn bind(&mut self, v: String, d: Option<String>, tensor: bool) -> Dual {
        let t = self.fresh();
        self.out.push(format!("let {t} = {v}"));
        let d = d.map(|d| {
            let dt = tangent_name(&t);
            self.out.push(format!("let {dt} = {d}"));
            dt
        });
        Dual { v: t, d, tensor, mesh: false }
    }

    fn statement(&mut self, st: &SyntaxNode) -> Result<Option<Dual>, Fail> {
        use SyntaxKind::*;
        let only =
            "forward mode differentiates `let`s, `var`s, assignments, `if`s, `for` and `while` loops and a `return`";
        match st.kind() {
            LOCAL_DECL => {
                let bind = st.children().find(|c| c.kind() == BIND_PAT);
                let value = st.children().filter(|c| c.kind() != BIND_PAT && c.kind() != PATH_TYPE).last();
                let (Some(bind), Some(value)) = (bind, value) else { return Err((st.text_range(), only.into())) };
                let name = bind.text().to_string().trim().to_string();
                let x = self.expr(&value)?;
                let dn = tangent_name(&name);
                if st.text().to_string().trim_start().starts_with("var") {
                    self.out.push(format!("var {name} = {}", x.v));
                    if x.d.is_none() && !x.tensor {
                        // A constant first value: a zero of the function's type.
                        self.out.push(format!("var {dn}: {} = 0.0", self.elem));
                    } else {
                        self.out.push(format!("var {dn} = {}", x.tangent()));
                    }
                    self.mutable.insert(name.clone());
                    self.locals.insert(name.clone(), Dual { v: name, d: Some(dn), tensor: x.tensor, mesh: x.mesh });
                } else {
                    self.out.push(format!("let {name} = {}", x.v));
                    let d = x.d.map(|d| {
                        self.out.push(format!("let {dn} = {d}"));
                        dn
                    });
                    self.locals.insert(name.clone(), Dual { v: name, d, tensor: x.tensor, mesh: x.mesh });
                }
                Ok(None)
            }
            ASSIGN_STMT => {
                let mut kids = st.children();
                let (Some(target), Some(value)) = (kids.next(), kids.next()) else {
                    return Err((st.text_range(), only.into()));
                };
                let name = target.text().to_string().trim().to_string();
                if !self.mutable.contains(&name) {
                    return Err((target.text_range(), format!("`{name}` is not a `var` of this function")));
                }
                let op = st
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !t.kind().is_trivia())
                    .map(|t| t.kind());
                let x = self.expr(&value)?;
                let old = self.locals[&name].clone();
                let r = match op {
                    Some(EQ) => x,
                    Some(PLUS_EQ) => self.binary(&old, &x, "+", st.text_range())?,
                    Some(MINUS_EQ) => self.binary(&old, &x, "-", st.text_range())?,
                    Some(STAR_EQ) => self.binary(&old, &x, "*", st.text_range())?,
                    Some(SLASH_EQ) => self.binary(&old, &x, "/", st.text_range())?,
                    _ => return Err((st.text_range(), "this assignment is not differentiated".into())),
                };
                if r.tensor != old.tensor {
                    return Err((st.text_range(), format!("`{name}` changes between a scalar and a tensor")));
                }
                // Both read before either is written.
                let tangent = r.tangent();
                self.out.push(format!("{name} = {}", r.v));
                self.out.push(format!("{} = {tangent}", tangent_name(&name)));
                Ok(None)
            }
            FOR_STMT | WHILE_STMT => {
                let kids: Vec<SyntaxNode> = st.children().collect();
                let Some(body) = kids.last().filter(|b| b.kind() == BLOCK) else {
                    return Err((st.text_range(), "a loop without a body".into()));
                };
                let head = &st.text().to_string()[..usize::from(body.text_range().start() - st.text_range().start())];
                // The loop's own names (its index) are constants.
                if let Some(pat) = kids.first().filter(|p| p.kind() == BIND_PAT) {
                    let i = pat.text().to_string().trim().to_string();
                    self.locals.insert(i.clone(), Dual::constant(i, false));
                }
                let saved = self.locals.clone();
                self.out.push(format!("{} {{", head.trim()));
                self.loops += 1;
                for s in body.children() {
                    if self.statement(&s)?.is_some() {
                        return Err((s.text_range(), "a `return` inside a loop".into()));
                    }
                }
                self.loops -= 1;
                self.out.push("}".into());
                // What the body declared is gone; its `var`s keep their names.
                self.locals = saved;
                Ok(None)
            }
            EXPR_STMT => match st.children().next() {
                Some(r) if r.kind() == RETURN_EXPR => {
                    let Some(v) = r.children().next() else {
                        return Err((r.text_range(), "`return` needs a value".into()));
                    };
                    Ok(Some(self.expr(&v)?))
                }
                // The values and tangents are `var`s of the function
                // written out, so a branch or a jump is written as it is.
                Some(e) if e.kind() == IF_EXPR => {
                    self.branch_statement(&e)?;
                    Ok(None)
                }
                Some(j) if matches!(j.kind(), BREAK_EXPR | CONTINUE_EXPR) && j.children().next().is_none() => {
                    if self.loops == 0 {
                        return Err((j.text_range(), "`break` and `continue` go in a loop".into()));
                    }
                    let word = if j.kind() == BREAK_EXPR { "break" } else { "continue" };
                    self.out.push(word.into());
                    Ok(None)
                }
                _ => Err((st.text_range(), only.into())),
            },
            _ => Err((st.text_range(), only.into())),
        }
    }

    /// `if cond { ... } else { ... }` as a statement, its `else` left out
    /// or another `if`: written as it is, each branch's statements with
    /// their tangents. What a branch declares is gone after it.
    fn branch_statement(&mut self, e: &SyntaxNode) -> Result<(), Fail> {
        use SyntaxKind::*;
        let mut kids = e.children();
        let (Some(cond), Some(then)) = (kids.next(), kids.next()) else {
            return Err((e.text_range(), "an `if` without a condition and a block".into()));
        };
        let c = self.constant(&cond)?;
        let saved = self.locals.clone();
        self.out.push(format!("if {c} {{"));
        self.branch_block(&then)?;
        self.locals = saved.clone();
        if let Some(other) = e.children().find(|c| c.kind() == ELSE_BRANCH).and_then(|b| b.children().next()) {
            self.out.push("} else {".into());
            if other.kind() == IF_EXPR {
                self.branch_statement(&other)?;
            } else {
                self.branch_block(&other)?;
            }
            self.locals = saved;
        }
        self.out.push("}".into());
        Ok(())
    }

    fn branch_block(&mut self, block: &SyntaxNode) -> Result<(), Fail> {
        for st in block.children() {
            if st.kind() == SyntaxKind::LOCAL_DECL && st.text().to_string().trim_start().starts_with("var") {
                return Err((st.text_range(), "a `var` inside a branch: declare it before the `if`".into()));
            }
            if self.statement(&st)?.is_some() {
                return Err((st.text_range(), "a `return` inside an `if`".into()));
            }
        }
        Ok(())
    }

    fn expr(&mut self, e: &SyntaxNode) -> Result<Dual, Fail> {
        use SyntaxKind::*;
        let at = e.text_range();
        let fail = |what: &str| Err((at, format!("forward mode cannot {what} yet")));
        match e.kind() {
            LITERAL => {
                let t = e.text().to_string();
                let t = t.trim();
                if t.parse::<i64>().is_ok() {
                    Ok(Dual::constant(format!("{t}.0"), false))
                } else if t.parse::<f64>().is_ok() || t.ends_with("f64") || t.ends_with("f32") {
                    Ok(Dual::constant(t.to_string(), false))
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
                self.locals
                    .get(&name)
                    .cloned()
                    .ok_or((at, format!("`{name}` is not a parameter or a `let` of this function")))
            }
            PREFIX_EXPR => {
                let Some(inner) = e.children().next() else { return fail("use an empty operand") };
                let minus = e
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !t.kind().is_trivia())
                    .is_some_and(|t| t.kind() == MINUS);
                if !minus {
                    return fail("use this prefix operator");
                }
                let a = self.expr(&inner)?;
                if a.d.is_none() {
                    // `-1`, `f32(-1)`: a constant stays one.
                    return Ok(Dual::constant(format!("(-{})", a.v), a.tensor));
                }
                let d = a.d.as_ref().map(|d| if a.tensor { format!("{d}.neg()") } else { format!("-{d}") });
                Ok(self.bind(format!("-{}", a.v), d, a.tensor))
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
                    _ => return fail("use this operator"),
                };
                self.binary(&a, &b, sym, at)
            }
            FIELD_EXPR => {
                let name = e.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string());
                let Some(recv) = e.children().next() else { return fail("use this expression") };
                if name.as_deref().map(str::trim) != Some("t") {
                    return fail("read this member");
                }
                let a = self.expr(&recv)?;
                let d = a.d.as_ref().map(|d| format!("{d}.t"));
                Ok(self.bind(format!("{}.t", a.v), d, true))
            }
            CALL_EXPR => self.call(e),
            IF_EXPR => self.branch(e),
            _ => fail("use this kind of expression"),
        }
    }

    /// A product's term, the tensor first (a scalar on the left of a
    /// tensor is not written).
    fn times(p: (&str, bool), q: (&str, bool)) -> String {
        if q.1 && !p.1 { format!("{} * {}", q.0, p.0) } else { format!("{} * {}", p.0, q.0) }
    }

    fn binary(&mut self, a: &Dual, b: &Dual, sym: &str, at: TextRange) -> Result<Dual, Fail> {
        let tensor = a.tensor || b.tensor;
        let value = format!("{} {sym} {}", a.v, b.v);
        let r = self.fresh();
        self.out.push(format!("let {r} = {value}"));
        let shaped = |d: String| if tensor { format!("{r}.zerosLike() + {d}") } else { d };
        let d = match (sym, &a.d, &b.d) {
            (_, None, None) => None,
            ("+", Some(da), Some(db)) => Some(format!("{da} + {db}")),
            // One side's tangent, spread to the result's shape.
            ("+" | "-", Some(da), None) => Some(shaped(da.clone())),
            ("+", None, Some(db)) => Some(shaped(db.clone())),
            ("-", Some(da), Some(db)) => Some(format!("{da} - {db}")),
            ("-", None, Some(db)) => Some(if tensor { format!("{r}.zerosLike() - {db}") } else { format!("-{db}") }),
            ("*", da, db) => {
                let mut terms = Vec::new();
                if let Some(da) = da {
                    terms.push(Self::times((da, a.tensor), (&b.v, b.tensor)));
                }
                if let Some(db) = db {
                    terms.push(Self::times((db, b.tensor), (&a.v, a.tensor)));
                }
                Some(terms.join(" + "))
            }
            ("/", da, db) => {
                let mut d = match da {
                    Some(da) => format!("{da} / {}", b.v),
                    None if tensor => format!("{r}.zerosLike()"),
                    None => "0.0".into(),
                };
                if let Some(db) = db {
                    // - a * db / (b * b) = - r * db / b
                    d = format!("{d} - {} / {}", Self::times((&r, tensor), (db, b.tensor)), b.v);
                }
                Some(d)
            }
            ("@", da, db) => {
                let mut terms = Vec::new();
                if let Some(da) = da {
                    terms.push(format!("{da} @ {}", b.v));
                }
                if let Some(db) = db {
                    terms.push(format!("{} @ {db}", a.v));
                }
                Some(terms.join(" + "))
            }
            _ => return Err((at, format!("`{sym}` is not differentiated in forward mode"))),
        };
        let d = d.map(|d| {
            let dr = tangent_name(&r);
            self.out.push(format!("let {dr} = {d}"));
            dr
        });
        Ok(Dual { v: r, d, tensor, mesh: false })
    }

    /// Positional arguments as text: constants, or values computed before.
    fn plain(&mut self, args: &[SyntaxNode]) -> Result<Vec<String>, Fail> {
        let mut out = Vec::new();
        for arg in args {
            if arg.children().any(|c| c.kind() == SyntaxKind::NAME) {
                return Err((arg.text_range(), "forward mode takes arguments by position here".into()));
            }
            let Some(v) = arg.children().last() else { return Err((arg.text_range(), "an empty argument".into())) };
            out.push(self.constant(&v)?);
        }
        Ok(out)
    }

    /// An argument that carries no tangent: its names replaced by their
    /// values.
    fn constant(&mut self, e: &SyntaxNode) -> Result<String, Fail> {
        let base = usize::from(e.text_range().start());
        let mut text = e.text().to_string();
        let mut names = Vec::new();
        for n in e.descendants().filter(|n| n.kind() == SyntaxKind::PATH_EXPR) {
            let name = n.text().to_string().trim().to_string();
            if let Some(x) = self.locals.get(&name) {
                names.push((n.text_range(), format!("({})", x.v)));
            }
        }
        for (r, with) in names.iter().rev() {
            text.replace_range(usize::from(r.start()) - base..usize::from(r.end()) - base, with);
        }
        Ok(text)
    }

    fn method(&mut self, recv: &SyntaxNode, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Dual, Fail> {
        if name == "must" && args.is_empty() {
            return self.mesh_op(recv, at);
        }
        if recv.kind() == SyntaxKind::PATH_EXPR && self.mesh_params.contains(recv.text().to_string().trim()) {
            return Err((at, format!("`.{name}()` on a mesh is written `.{name}(...).must()` here")));
        }
        let a = self.expr(recv)?;
        if a.mesh {
            return Err((at, format!("`.{name}()` on a mesh is written `.{name}(...).must()` here")));
        }
        if !a.tensor {
            if !args.is_empty() || !SCALAR_FUNCTIONS.contains(&name) {
                return Err((at, format!("`.{name}()` of a scalar is not differentiated")));
            }
            let r = self.fresh();
            self.out.push(format!("let {r} = {}.{name}()", a.v));
            let Some(da) = a.d.clone() else { return Ok(Dual::constant(r, false)) };
            let d = scalar_tangent(name, &a.v, &r, &da);
            let dr = tangent_name(&r);
            self.out.push(format!("let {dr} = {d}"));
            return Ok(Dual { v: r, d: Some(dr), tensor: false, mesh: false });
        }
        if matches!(name, "maximum" | "minimum") {
            let [arg] = args else { return Err((at, format!("`.{name}()` takes one argument"))) };
            let Some(other) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            let b = self.expr(&other)?;
            if !b.tensor {
                return Err((at, format!("`.{name}()` takes a tensor")));
            }
            let lose = if name == "maximum" { "less" } else { "greater" };
            let value = format!("{}.{name}({})", a.v, b.v);
            if a.d.is_none() && b.d.is_none() {
                return Ok(self.bind(value, None, true));
            }
            let m = self.fresh();
            self.out.push(format!("let {m} = {}.{lose}({})", a.v, b.v));
            let d = format!("{}.unmasked({m}) + {}.masked({m})", a.tangent(), b.tangent());
            return Ok(self.bind(value, Some(d), true));
        }
        if name == "matmul" && args.len() == 1 {
            let Some(arg) = args[0].children().last() else { return Err((at, "an empty argument".into())) };
            let b = self.expr(&arg)?;
            return self.binary(&a, &b, "@", at);
        }
        if name == "concatenated" {
            let Some(other) = args.first().and_then(|x| x.children().last()) else {
                return Err((at, "`.concatenated()` needs the tensor to join".into()));
            };
            let b = self.expr(&other)?;
            let along = self.plain(&args[1..])?.first().cloned().unwrap_or_else(|| "0".into());
            let d = (a.d.is_some() || b.d.is_some())
                .then(|| format!("{}.concatenated({}, {along})", a.tangent(), b.tangent()));
            return Ok(self.bind(format!("{}.concatenated({}, {along})", a.v, b.v), d, true));
        }
        if matches!(name, "rowsAdded" | "rowsReplaced" | "placedAt" | "replacedAt") {
            // Linear in both the tensor written into and what is written.
            let (Some(index), Some(second)) = (args.first(), args.get(1).and_then(|x| x.children().last())) else {
                return Err((at, format!("`.{name}()` takes two arguments")));
            };
            let index = self.plain(std::slice::from_ref(index))?.remove(0);
            let b = self.expr(&second)?;
            if b.tensor != name.starts_with("rows") || args.len() != 2 {
                return Err((at, format!("`.{name}()` writes rows of a tensor or one scalar at an index")));
            }
            let d =
                (a.d.is_some() || b.d.is_some()).then(|| format!("{}.{name}({index}, {})", a.tangent(), b.tangent()));
            return Ok(self.bind(format!("{}.{name}({index}, {})", a.v, b.v), d, true));
        }
        let list = self.plain(args)?.join(", ");
        let value = format!("{}.{name}({list})", a.v);
        let r = self.fresh();
        self.out.push(format!("let {r} = {value}"));
        let tensor = !matches!(name, "item" | "at");
        let Some(da) = a.d.clone() else { return Ok(Dual::constant(r, tensor)) };
        if MASKS.contains(&name) {
            return Ok(Dual::constant(r, true));
        }
        let d = match name {
            "sum" | "mean" | "item" | "reshaped" | "transposed" | "slice" | "contiguous" | "neg" | "row" | "rows"
            | "at" | "picked" | "addedRows" | "placedPicks" => {
                format!("{da}.{name}({list})")
            }
            "exp" => format!("{da} * {r}"),
            "log" => format!("{da} / {}", a.v),
            "sqrt" => format!("{da} / {r} * 0.5"),
            "tanh" => format!("{da} - {da} * {r} * {r}"),
            "relu" => format!("{da} * {}.step()", a.v),
            "erf" => format!("{da}.erfBackward({})", a.v),
            "abs" => format!("{da} * {}.sign()", a.v),
            "gelu" => format!("{da}.geluBackward({})", a.v),
            "geluExact" => format!("{da}.geluExactBackward({})", a.v),
            "sin" | "cos" | "asinh" | "log1p" => format!("{da}.{name}Backward({})", a.v),
            "clamp" => format!("{da} * {}.inside({list})", a.v),
            "atLeast" => format!("{da}.unmasked({}.below({list}))", a.v),
            "atMost" => format!("{da}.unmasked({}.above({list}))", a.v),
            "masked" | "unmasked" => format!("{da}.{name}({list})"),
            "softmax" => {
                let along = if list.is_empty() { "-1".to_string() } else { list.clone() };
                format!("{r} * ({da} - ({r} * {da}).sum({along}, true))")
            }
            _ => {
                return Err((
                    at,
                    format!(
                        "`.{name}()` is not differentiated in forward mode (sum, mean, item, softmax, relu, exp, log, \
                         log1p, tanh, sqrt, neg, erf, abs, sin, cos, asinh, gelu, geluExact, clamp, atLeast, atMost, maximum, minimum, masked, \
                         unmasked, matmul, reshaped, transposed, slice, contiguous, row, rows, concatenated, at, picked, \
                         rowsAdded, rowsReplaced, placedAt, replacedAt, addedRows and placedPicks are)"
                    ),
                ));
            }
        };
        let dr = tangent_name(&r);
        self.out.push(format!("let {dr} = {d}"));
        Ok(Dual { v: r, d: Some(dr), tensor, mesh: false })
    }

    /// An operation on a mesh, `x.op(...).must()`: every one is linear in
    /// its tangents or has the slope of its element-wise function, so the
    /// tangent is the same operation, run on the mesh beside the value.
    fn mesh_op(&mut self, call: &SyntaxNode, at: TextRange) -> Result<Dual, Fail> {
        use SyntaxKind::*;
        let wrong = || Err((at, "`.must()` in a @Differentiable function follows an operation on a mesh".to_string()));
        if call.kind() != CALL_EXPR {
            return wrong();
        }
        let Some(callee) = call.children().next().filter(|c| c.kind() == FIELD_EXPR) else { return wrong() };
        let (Some(recv), Some(name)) =
            (callee.children().next(), callee.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string()))
        else {
            return wrong();
        };
        let name = name.trim().to_string();
        let args: Vec<SyntaxNode> = call
            .children()
            .filter(|c| c.kind() == ARG_LIST)
            .flat_map(|l| l.children().filter(|a| a.kind() == ARG).collect::<Vec<_>>())
            .collect();
        let recv_text = recv.text().to_string().trim().to_string();
        let mesh = |v: String, d: Option<String>| (v, d, true, true);
        let (value, d, tensor, on_mesh) = if recv.kind() == PATH_EXPR && self.mesh_params.contains(&recv_text) {
            let Some(first) = args.first().and_then(|a| a.children().last()) else {
                return Err((at, format!("`.{name}()` needs a tensor")));
            };
            let t = self.expr(&first)?;
            if t.mesh || !t.tensor || !matches!(name.as_str(), "shard" | "replicate") {
                return Err((at, format!("`{recv_text}.{name}()` is not differentiated (shard and replicate are)")));
            }
            let rest: String = self.plain(&args[1..])?.iter().map(|r| format!(", {r}")).collect();
            let d = t.d.as_ref().map(|dt| format!("{recv_text}.{name}({dt}{rest}).must()"));
            mesh(format!("{recv_text}.{name}({}{rest}).must()", t.v), d)
        } else {
            let a = self.expr(&recv)?;
            if !a.mesh {
                return wrong();
            }
            let other = match args.first().and_then(|x| x.children().last()) {
                Some(v) if matches!(name.as_str(), "add" | "sub" | "mul" | "matmul") => Some(self.expr(&v)?),
                _ => None,
            };
            let list = if other.is_some() { String::new() } else { self.plain(&args)?.join(", ") };
            let (av, da) = (a.v.clone(), a.d.clone());
            match (name.as_str(), &other) {
                ("add" | "sub", Some(b)) => {
                    let d = (da.is_some() || b.d.is_some())
                        .then(|| format!("{}.{name}({}).must()", a.tangent(), b.tangent()));
                    mesh(format!("{av}.{name}({}).must()", b.v), d)
                }
                ("mul", Some(b)) => {
                    let mut terms = Vec::new();
                    if let Some(da) = &da {
                        terms.push(format!("{da}.mul({}).must()", b.v));
                    }
                    if let Some(db) = &b.d {
                        terms.push(format!("{av}.mul({db}).must()"));
                    }
                    let d = match terms.as_slice() {
                        [] => None,
                        [t] => Some(t.clone()),
                        [x, y] => Some(format!("{x}.add({y}).must()")),
                        _ => unreachable!(),
                    };
                    mesh(format!("{av}.mul({}).must()", b.v), d)
                }
                ("matmul", Some(w)) => {
                    let mut terms = Vec::new();
                    if let Some(da) = &da {
                        terms.push(format!("{da}.matmul({}).must()", w.v));
                    }
                    if let Some(dw) = &w.d {
                        terms.push(format!("{av}.matmul({dw}).must()"));
                    }
                    let d = match terms.as_slice() {
                        [] => None,
                        [t] => Some(t.clone()),
                        [x, y] => Some(format!("{x}.add({y}).must()")),
                        _ => unreachable!(),
                    };
                    mesh(format!("{av}.matmul({}).must()", w.v), d)
                }
                ("scaled" | "allGather" | "reduceScatter" | "allReduce" | "broadcast", None) => {
                    let d = da.map(|da| format!("{da}.{name}({list}).must()"));
                    mesh(format!("{av}.{name}({list}).must()"), d)
                }
                ("sum" | "gather", None) => {
                    let d = da.map(|da| format!("{da}.{name}().must()"));
                    (format!("{av}.{name}().must()"), d, name == "gather", false)
                }
                ("relu" | "exp" | "tanh", None) => {
                    let r = self.fresh();
                    self.out.push(format!("let {r} = {av}.{name}().must()"));
                    let slope = match name.as_str() {
                        "relu" => format!("{av}.step().must()"),
                        "exp" => r.clone(),
                        _ => format!("{r}.tanhSlope().must()"),
                    };
                    let d = da.map(|da| format!("{da}.mul({slope}).must()"));
                    mesh(r, d)
                }
                _ => {
                    return Err((
                        at,
                        format!(
                            "`.{name}()` on a mesh is not differentiated in forward mode (add, sub, mul, scaled, relu, \
                             exp, tanh, matmul, sum, gather, allGather, reduceScatter, allReduce and broadcast are)"
                        ),
                    ));
                }
            }
        };
        let mut r = self.bind(value, d, tensor);
        r.mesh = on_mesh;
        Ok(r)
    }

    fn call(&mut self, e: &SyntaxNode) -> Result<Dual, Fail> {
        use SyntaxKind::*;
        let at = e.text_range();
        let Some(callee) = e.children().next() else { return Err((at, "an empty call".into())) };
        let arg_nodes: Vec<SyntaxNode> = e
            .children()
            .find(|c| c.kind() == ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).collect())
            .unwrap_or_default();
        let args: Vec<SyntaxNode> = arg_nodes.iter().filter_map(|a| a.children().last()).collect();
        if callee.kind() == FIELD_EXPR {
            let recv = callee.children().next();
            let name = callee.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string());
            if let (Some(recv), Some(name)) = (recv, name) {
                let package = recv.kind() == PATH_EXPR && !self.locals.contains_key(recv.text().to_string().trim());
                if !package {
                    return self.method(&recv, name.trim(), &arg_nodes, at);
                }
            }
        }
        let path = callee.text().to_string().trim().to_string();
        let last = path.rsplit('.').next().unwrap_or(&path).to_string();
        let prefix = path[..path.len() - last.len()].to_string();
        if let Some(r) = self.selected_call(e, &last, &args)? {
            return Ok(r);
        }
        let sig = self.sigs.get(&path).or_else(|| (!prefix.is_empty()).then(|| self.sigs.get(&last)).flatten());
        if let Some(sig) = sig {
            if sig.params.len() != args.len() {
                return Err((at, format!("`{path}` takes {} arguments", sig.params.len())));
            }
            let mut values = Vec::new();
            let mut tangents = Vec::new();
            for (a, ty) in args.iter().zip(&sig.params) {
                if ty.constant() {
                    values.push(format!("({})", self.constant(a)?));
                } else {
                    let x = self.expr(a)?;
                    if x.tensor != ty.tensor {
                        return Err((at, format!("`{path}` takes a `{}` here", ty.text())));
                    }
                    tangents.push(x.tangent());
                    values.push(x.v);
                }
            }
            if !self.forward.contains(&last) {
                return Err((
                    at,
                    format!("`{path}` has its derivative supplied by hand: forward mode cannot go through it"),
                ));
            }
            let r = self.fresh();
            let dr = tangent_name(&r);
            let all = values.into_iter().chain(tangents).collect::<Vec<_>>().join(", ");
            self.out.push(format!("let ({r}, {dr}) = {path}__jvp({all})"));
            return Ok(Dual { v: r, d: Some(dr), tensor: sig.ret.tensor, mesh: false });
        }
        if let Some(&tensor) = self.returns.get(&path) {
            // A call of no differentiable value is a constant.
            let mut list = Vec::new();
            for a in &args {
                list.push(self.constant(a)?);
            }
            if args.iter().all(|a| !self.varies(a)) {
                return Ok(self.bind(format!("{path}({})", list.join(", ")), None, tensor));
            }
            return Err((at, format!("`{path}` is not @Differentiable")));
        }
        let [arg] = args.as_slice() else { return Err((at, format!("`{path}` is not @Differentiable"))) };
        if matches!(path.as_str(), "f64" | "f32") {
            let a = self.expr(arg)?;
            return Ok(Dual {
                v: format!("{path}({})", a.v),
                d: a.d.map(|d| format!("{path}({d})")),
                tensor: false,
                mesh: false,
            });
        }
        let a = self.expr(arg)?;
        if a.tensor {
            return Err((at, format!("`{path}` of a tensor: write `.{last}()`")));
        }
        let r = self.fresh();
        self.out.push(format!("let {r} = {path}({})", a.v));
        let Some(da) = a.d.clone() else { return Ok(Dual::constant(r, false)) };
        let d = match last.as_str() {
            "exp" => format!("{da} * {r}"),
            "log" => format!("{da} / {}", a.v),
            "sqrt" => format!("{da} * 0.5 / {r}"),
            "tanh" => format!("{da} * (1.0 - {r} * {r})"),
            "erf" | "abs" => scalar_tangent(&last, &a.v, &r, &da),
            "sin" if !prefix.is_empty() => format!("{da} * {prefix}cos({})", a.v),
            "cos" if !prefix.is_empty() => format!("-{da} * {prefix}sin({})", a.v),
            _ => return Err((at, format!("`{path}` is not @Differentiable"))),
        };
        let dr = tangent_name(&r);
        self.out.push(format!("let {dr} = {d}"));
        Ok(Dual { v: r, d: Some(dr), tensor: false, mesh: false })
    }

    /// `select(mask, a, b)` of tensors, `min`, `max` and `clamp` of
    /// scalars, and tensor constructors of constant arguments, as in
    /// reverse mode.
    fn selected_call(&mut self, e: &SyntaxNode, last: &str, args: &[SyntaxNode]) -> Result<Option<Dual>, Fail> {
        let at = e.text_range();
        let bare = last.split('<').next().unwrap_or(last).trim();
        if TENSOR_MAKERS.contains(&bare) && !self.sigs.contains_key(bare) && !args.iter().any(|a| self.varies(a)) {
            let whole = e.text().to_string();
            let open = e
                .children()
                .find(|c| c.kind() == SyntaxKind::ARG_LIST)
                .map_or(whole.len(), |l| usize::from(l.text_range().start()) - usize::from(e.text_range().start()));
            let mut list = Vec::new();
            for arg in e.children().filter(|c| c.kind() == SyntaxKind::ARG_LIST).flat_map(|l| l.children()) {
                let Some(v) = arg.children().last() else { continue };
                let text = arg.text().to_string();
                let skip = usize::from(v.text_range().start()) - usize::from(arg.text_range().start());
                list.push(format!("{}{}", &text[..skip], self.constant(&v)?));
            }
            let value = format!("{}({})", whole[..open].trim(), list.join(", "));
            return Ok(Some(self.bind(value, None, true)));
        }
        match (last, args.len()) {
            ("select", 3) if !self.sigs.contains_key("select") => {
                let mask = self.constant(&args[0])?;
                let (a, b) = (self.expr(&args[1])?, self.expr(&args[2])?);
                if !a.tensor || !b.tensor {
                    return Err((at, "`select(mask, a, b)` selects between two tensors".into()));
                }
                let d = (a.d.is_some() || b.d.is_some())
                    .then(|| format!("select({mask}, {}, {})", a.tangent(), b.tangent()));
                Ok(Some(self.bind(format!("select({mask}, {}, {})", a.v, b.v), d, true)))
            }
            ("min" | "max", 2) | ("clamp", 3) if !self.sigs.contains_key(last) => {
                let mut ops = Vec::new();
                for a in args {
                    ops.push(self.expr(a)?);
                }
                if ops.iter().any(|o| o.tensor) {
                    return Err((at, format!("`{last}` of tensors is a method here")));
                }
                let texts: Vec<String> = ops.iter().map(|o| o.v.clone()).collect();
                let value = format!("{last}({})", texts.join(", "));
                if ops.iter().all(|o| o.d.is_none()) {
                    return Ok(Some(self.bind(value, None, false)));
                }
                let (x, y) = (&texts[0], &texts[1]);
                // Which operand the result is, for each one.
                let picks = match last {
                    "max" => vec![
                        format!("{x} < {y} {{ 0.0 }} else {{ 1.0 }}"),
                        format!("{x} < {y} {{ 1.0 }} else {{ 0.0 }}"),
                    ],
                    "min" => vec![
                        format!("{x} > {y} {{ 0.0 }} else {{ 1.0 }}"),
                        format!("{x} > {y} {{ 1.0 }} else {{ 0.0 }}"),
                    ],
                    _ => {
                        let z = &texts[2];
                        vec![
                            format!("{x} < {y} or {x} > {z} {{ 0.0 }} else {{ 1.0 }}"),
                            format!("{x} < {y} {{ 1.0 }} else {{ 0.0 }}"),
                            format!("{x} > {z} {{ 1.0 }} else {{ 0.0 }}"),
                        ]
                    }
                };
                let terms: Vec<String> = ops
                    .iter()
                    .zip(&picks)
                    .filter_map(|(o, p)| o.d.as_ref().map(|d| format!("{d} * (if {p})")))
                    .collect();
                Ok(Some(self.bind(value, Some(terms.join(" + ")), false)))
            }
            _ => Ok(None),
        }
    }

    /// Whether `e` reads a value that has a tangent.
    fn varies(&self, e: &SyntaxNode) -> bool {
        e.descendants_with_tokens().any(|n| {
            n.as_node().is_some_and(|n| {
                n.kind() == SyntaxKind::PATH_EXPR
                    && self.locals.get(n.text().to_string().trim()).is_some_and(|x| x.d.is_some())
            })
        }) || (e.kind() == SyntaxKind::PATH_EXPR
            && self.locals.get(e.text().to_string().trim()).is_some_and(|x| x.d.is_some()))
    }

    /// `if c { a } else { b }`: each branch computes its value and its
    /// tangent; the condition is copied with the values it reads.
    fn branch(&mut self, e: &SyntaxNode) -> Result<Dual, Fail> {
        use SyntaxKind::*;
        let at = e.text_range();
        let mut kids = e.children();
        let (Some(cond), Some(then)) = (kids.next(), kids.next()) else {
            return Err((at, "an `if` without a condition and a block".into()));
        };
        let Some(other) = e.children().find(|c| c.kind() == ELSE_BRANCH).and_then(|b| b.children().next()) else {
            return Err((at, "an `if` used as a value needs an `else`".into()));
        };
        let c = self.constant(&cond)?;
        let outer = std::mem::take(&mut self.out);
        let saved = self.locals.clone();
        let a = self.arm(&then)?;
        let then_lines = std::mem::take(&mut self.out);
        self.locals = saved.clone();
        let b = if other.kind() == IF_EXPR { self.expr(&other)? } else { self.arm(&other)? };
        let else_lines = std::mem::replace(&mut self.out, outer);
        self.locals = saved;
        if a.tensor != b.tensor {
            return Err((at, "the branches give a scalar and a tensor".into()));
        }
        let r = self.fresh();
        let dr = tangent_name(&r);
        let arm = |lines: &[String], x: &Dual| format!("{}\n({}, {})", lines.join("\n"), x.v, x.tangent());
        self.out.push(format!(
            "let ({r}, {dr}) = if {c} {{\n{}\n}} else {{\n{}\n}}",
            arm(&then_lines, &a),
            arm(&else_lines, &b)
        ));
        Ok(Dual { v: r, d: Some(dr), tensor: a.tensor, mesh: false })
    }

    /// The value of a block: `let`s, then the expression it gives.
    fn arm(&mut self, block: &SyntaxNode) -> Result<Dual, Fail> {
        let stmts: Vec<SyntaxNode> = block.children().collect();
        let Some((last, lets)) = stmts.split_last() else {
            return Err((block.text_range(), "an empty branch".into()));
        };
        for st in lets {
            if st.kind() != SyntaxKind::LOCAL_DECL || st.text().to_string().trim_start().starts_with("var") {
                return Err((
                    st.text_range(),
                    "a branch of an `if` used as a value holds `let`s and then its value".into(),
                ));
            }
            self.statement(st)?;
        }
        match last.children().next() {
            Some(e) if last.kind() == SyntaxKind::EXPR_STMT => self.expr(&e),
            _ => Err((last.text_range(), "a branch of an `if` used as a value ends with its value".into())),
        }
    }
}

/// `f__jvp` for a `@Differentiable` function, or why forward mode cannot
/// differentiate it.
pub(super) fn jvp(
    f: &SyntaxNode,
    sigs: &HashMap<String, Signature>,
    returns: &HashMap<String, bool>,
    forward: &HashSet<String>,
) -> Result<String, Fail> {
    let name = name_of(f).unwrap_or_default();
    let range = f.text_range();
    let mut params = Vec::new();
    for (p, ty) in params_of(f) {
        params.push((p, Ty::parse(&ty).ok_or((range, format!("`{name}`: a parameter of another type")))?));
    }
    if params.iter().any(|(_, t)| t.list) {
        return Err((range, "forward mode through a `List<Tensor>` parameter is not compiled yet".into()));
    }
    let ret = Ty::parse(&ret_of(f)).ok_or((range, format!("`{name}`: a result of another type")))?;
    if ret.mesh.is_some() {
        return Err((range, format!("`{name}` returns a tensor on a mesh")));
    }
    let locals = params
        .iter()
        .map(|(p, t)| {
            let d = (!t.constant()).then(|| tangent_name(p));
            (p.clone(), Dual { v: p.clone(), d, tensor: t.tensor, mesh: t.mesh.is_some() })
        })
        .collect();
    let mesh_params = params.iter().filter(|(_, t)| t.elem == "Mesh").map(|(p, _)| p.clone()).collect();
    let mut w = Fwd {
        sigs,
        returns,
        forward,
        out: Vec::new(),
        locals,
        mutable: HashSet::new(),
        next: 0,
        loops: 0,
        mesh_params,
        elem: ret.elem.clone(),
    };
    let body = f.children().find(|c| c.kind() == SyntaxKind::FUN_BODY).ok_or((range, "no body".to_string()))?;
    let result = match body.children().next() {
        Some(block) if block.kind() == SyntaxKind::BLOCK => {
            let mut result = None;
            for st in block.children() {
                if result.is_some() {
                    return Err((st.text_range(), "a statement after `return`".into()));
                }
                result = w.statement(&st)?;
            }
            result.ok_or((range, format!("`{name}` must end with `return`")))?
        }
        Some(e) => w.expr(&e)?,
        None => return Err((range, "no body".into())),
    };
    let vis = if public(f) { "pub" } else { "internal" };
    let ret_ty = ret.text();
    let mut sig: Vec<String> = params.iter().map(|(p, t)| format!("{p}: {}", t.text())).collect();
    sig.extend(params.iter().filter(|(_, t)| !t.constant()).map(|(p, t)| format!("{}: {}", tangent_name(p), t.text())));
    let mut out = String::new();
    writeln!(out, "\n{vis} fun {name}__jvp({}): ({ret_ty}, {ret_ty}) {{", sig.join(", ")).unwrap();
    for l in &w.out {
        writeln!(out, "    {l}").unwrap();
    }
    writeln!(out, "    return ({}, {})\n}}", result.v, result.tangent()).unwrap();
    Ok(out)
}

/// The tangent of a scalar function `name` of `x`, from its result `r`
/// and the tangent `dx` of `x`.
fn scalar_tangent(name: &str, x: &str, r: &str, dx: &str) -> String {
    match name {
        "exp" => format!("{dx} * {r}"),
        "log" => format!("{dx} / {x}"),
        "sqrt" => format!("{dx} * 0.5 / {r}"),
        "tanh" => format!("{dx} * (1.0 - {r} * {r})"),
        "erf" => format!("{dx} * 1.1283791670955126 * (0.0 - {x} * {x}).exp()"),
        "abs" => format!("{dx} * (if {x} > 0.0 {{ 1.0 }} else if {x} < 0.0 {{ -1.0 }} else {{ 0.0 }})"),
        "sin" => format!("{dx} * {x}.cos()"),
        "asinh" => format!("{dx} / (1.0 + {x} * {x}).sqrt()"),
        "log1p" => format!("{dx} / (1.0 + {x})"),
        _ => format!("(0.0 - {dx}) * {x}.sin()"),
    }
}
