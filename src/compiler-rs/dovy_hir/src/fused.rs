// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Fused` functions (chapters 27.6 and 21.8): a function of tensors of
//! one shape and of scalars, computed element by element, becomes one
//! loop with no tensor in between. Its body is read as a graph of the
//! `dovy.tensor` dialect (whole-tensor operations), lowered to a
//! `linalg.generic` over the elements, which `mlir-opt`, `mlir-translate`
//! and clang compile to an object the build links (`kernels`, for the
//! driver). The function itself is rewritten here to call that kernel on
//! the tensors' buffers when it is linked, and otherwise to run the same
//! operations, in the same order, as a loop written in Dovy: the C
//! library's functions on each element either way, so the results are
//! the same bytes in every build and in the interpreter.
//!
//! The compiler written in Dovy does the same in `src/compiler/src/hir/fused.dovy`.

use dovy_syntax::{Parse, SyntaxKind, SyntaxNode, TextRange};
use std::collections::HashMap;
use std::fmt::Write;

type Fail = (TextRange, String);

/// The element functions a `@Fused` function may call, as methods.
const UNARY: [&str; 10] = ["exp", "log", "log1p", "tanh", "sqrt", "sin", "cos", "abs", "relu", "neg"];

const ELEMENTWISE: &str = "a @Fused function computes element by element: `let`s and one result, made of \
     parameters, number literals, `+`, `-`, `*`, `/`, a leading `-`, and the methods exp, log, log1p, tanh, sqrt, sin, \
     cos, abs, relu and neg; a result may end in `sum()` or `mean()`, of all the elements or along an axis, and of a ragged tensor in \
     `rowSums()` or `rowMeans()`";

/// What ends a result: the elements added up, all of them or along an axis,
/// or those of each row of a ragged tensor.
const REDUCTIONS: [&str; 4] = ["sum", "mean", "rowSums", "rowMeans"];

/// What the sums of a function are of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Along {
    /// All the elements.
    All,
    /// An axis of dense tensors, as written.
    Axis(i64),
    /// Each row of ragged tensors.
    Rows,
}

#[derive(Clone, Copy)]
enum Op {
    /// The element of the tensor parameter `i` (counting tensors only).
    Input(usize),
    /// The scalar parameter `i` (counting scalars only).
    Scalar(usize),
    /// The constant `i`, computed once by Dovy and passed to the kernel.
    Constant(usize),
    Binary(&'static str, usize, usize),
    Unary(&'static str, usize),
    /// A reduction of a node's elements, and whether it keeps its axis:
    /// always a result, or a name of one.
    Reduce(&'static str, usize, bool),
}

/// A `@Fused` function read as a graph.
struct Graph {
    name: String,
    symbol: String,
    elem: String,
    /// The tensor parameters, then the scalar ones, by name.
    tensors: Vec<String>,
    scalars: Vec<String>,
    /// All parameters, in order.
    params: Vec<String>,
    /// The Dovy text of each constant.
    constants: Vec<String>,
    /// Each node with whether it is a tensor.
    nodes: Vec<(Op, bool)>,
    /// One node for each tensor the function returns.
    results: Vec<usize>,
    /// Whether its tensors are ragged.
    ragged: bool,
    /// What its sums are of.
    along: Along,
}

/// Marked `@Fused`.
pub(crate) fn fused(f: &SyntaxNode) -> bool {
    f.children().filter(|a| a.kind() == SyntaxKind::ANNOTATION).any(|a| a.text().to_string().trim() == "@Fused")
}

fn name_of(f: &SyntaxNode) -> String {
    f.children()
        .find(|c| c.kind() == SyntaxKind::NAME)
        .map(|n| n.text().to_string().trim().to_string())
        .unwrap_or_default()
}

/// A written type without its spaces and the `:` before it.
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && *c != ':').collect()
}

/// The kernel's symbol: the function's name and a hash of its text, so
/// that functions of one name in two files do not meet at link time.
fn symbol_of(f: &SyntaxNode) -> String {
    let mut h: u64 = 2166136261;
    for b in f.text().to_string().bytes() {
        h = ((h ^ u64::from(b)) * 16777619) & 0xffff_ffff;
    }
    format!("dovy_fused_{}_{h}", name_of(f))
}

/// The first token of `e` that is not trivia, as its kind.
fn first_token(e: &SyntaxNode) -> Option<SyntaxKind> {
    e.children_with_tokens().filter_map(|t| t.into_token()).find(|t| !t.kind().is_trivia()).map(|t| t.kind())
}

struct Reader {
    elem: String,
    names: HashMap<String, usize>,
    constants: Vec<String>,
    nodes: Vec<(Op, bool)>,
    ragged: bool,
    along: Option<Along>,
}

/// The axis and `keep` of a `sum` or a `mean`, as written: `(-1)`,
/// `(axis = 0, keep = true)`; `None` for anything but literals.
fn axis_of(args: &[SyntaxNode]) -> Option<(Along, bool)> {
    let (mut axis, mut keep) = (None, None);
    for (i, a) in args.iter().enumerate() {
        let text = squeezed(&a.text().to_string());
        let (name, value) = match text.split_once('=') {
            Some((n, v)) => (n, v),
            None => (["axis", "keep"].get(i).copied()?, text.as_str()),
        };
        match name {
            "axis" if axis.is_none() => axis = Some(value.parse::<i64>().ok().filter(|_| !value.starts_with('+'))?),
            "keep" if keep.is_none() => keep = Some(value.parse::<bool>().ok()?),
            _ => return None,
        }
    }
    match (axis, keep) {
        (None, None) => Some((Along::All, false)),
        (Some(a), k) => Some((Along::Axis(a), k.unwrap_or(false))),
        _ => None,
    }
}

impl Reader {
    fn push(&mut self, op: Op, tensor: bool) -> usize {
        self.nodes.push((op, tensor));
        self.nodes.len() - 1
    }

    fn constant(&mut self, text: String) -> usize {
        self.constants.push(text);
        let k = self.constants.len() - 1;
        self.push(Op::Constant(k), false)
    }

    /// A node something is computed from: any but a `sum` or a `mean`.
    fn operand(&mut self, e: &SyntaxNode) -> Result<usize, Fail> {
        let a = self.expr(e)?;
        match self.nodes[a].0 {
            Op::Reduce(f, ..) => Err((
                e.text_range(),
                format!("`.{f}()` is a result of a @Fused function: the loop computes nothing from it"),
            )),
            _ => Ok(a),
        }
    }

    /// The nodes of what the function returns: `count` tensors, in a tuple
    /// when there are several.
    fn results(&mut self, e: &SyntaxNode, count: usize) -> Result<Vec<usize>, Fail> {
        if count == 1 {
            return Ok(vec![self.expr(e)?]);
        }
        let parts: Vec<SyntaxNode> = e.children().collect();
        if e.kind() != SyntaxKind::TUPLE_EXPR || parts.len() != count {
            return Err((
                e.text_range(),
                format!("this @Fused function returns a tuple of {count} tensors, written `(a, b)`"),
            ));
        }
        parts.iter().map(|p| self.expr(p)).collect()
    }

    fn expr(&mut self, e: &SyntaxNode) -> Result<usize, Fail> {
        use SyntaxKind::*;
        let at = e.text_range();
        match e.kind() {
            LITERAL => {
                let t = e.text().to_string().trim().to_string();
                if !t.starts_with(|c: char| c.is_ascii_digit()) {
                    return Err((at, ELEMENTWISE.into()));
                }
                Ok(self.constant(t))
            }
            PAREN_EXPR => match e.children().next() {
                Some(inner) => self.expr(&inner),
                None => Err((at, ELEMENTWISE.into())),
            },
            PATH_EXPR => {
                let name = e.text().to_string().trim().to_string();
                self.names
                    .get(&name)
                    .copied()
                    .ok_or((at, format!("`{name}` is not a parameter or a `let` of this function")))
            }
            PREFIX_EXPR => {
                let Some(inner) = e.children().next() else { return Err((at, ELEMENTWISE.into())) };
                if first_token(e) != Some(MINUS) {
                    return Err((at, ELEMENTWISE.into()));
                }
                let a = self.operand(&inner)?;
                let tensor = self.nodes[a].1;
                Ok(self.push(Op::Unary("neg", a), tensor))
            }
            BIN_EXPR => {
                let kids: Vec<SyntaxNode> = e.children().collect();
                let op = match first_token(e) {
                    Some(PLUS) => "+",
                    Some(MINUS) => "-",
                    Some(STAR) => "*",
                    Some(SLASH) => "/",
                    _ => return Err((at, ELEMENTWISE.into())),
                };
                if kids.len() != 2 {
                    return Err((at, ELEMENTWISE.into()));
                }
                let a = self.operand(&kids[0])?;
                let b = self.operand(&kids[1])?;
                let tensor = self.nodes[a].1 || self.nodes[b].1;
                Ok(self.push(Op::Binary(op, a, b), tensor))
            }
            CALL_EXPR => {
                let Some(callee) = e.children().next() else { return Err((at, ELEMENTWISE.into())) };
                let args: Vec<SyntaxNode> = e
                    .children()
                    .find(|c| c.kind() == ARG_LIST)
                    .map(|l| l.children().filter(|a| a.kind() == ARG).collect())
                    .unwrap_or_default();
                match callee.kind() {
                    // `f32(0.5)`: a constant of the element type.
                    PATH_EXPR if callee.text().to_string().trim() == self.elem => {
                        let numeric = args.len() == 1
                            && args[0].descendants().all(|d| matches!(d.kind(), ARG | LITERAL | PREFIX_EXPR))
                            && args[0].descendants().any(|d| d.kind() == LITERAL);
                        if !numeric {
                            return Err((
                                at,
                                format!("`{}(...)` in a @Fused function takes a number literal", self.elem),
                            ));
                        }
                        Ok(self.constant(e.text().to_string().trim().to_string()))
                    }
                    FIELD_EXPR => {
                        let name = callee.children().find(|c| c.kind() == NAME_REF).map(|n| n.text().to_string());
                        let name = name.unwrap_or_default().trim().to_string();
                        let Some(recv) = callee.children().next() else { return Err((at, ELEMENTWISE.into())) };
                        if let Some(&f) = REDUCTIONS.iter().find(|u| **u == name) {
                            let rows = f.starts_with("row");
                            if rows != self.ragged {
                                let of = if rows {
                                    "ragged tensors"
                                } else {
                                    "dense tensors: `rowSums` and `rowMeans` add up the rows of ragged ones"
                                };
                                return Err((at, format!("`.{f}()` in a @Fused function is of {of}")));
                            }
                            let (along, keep) = if rows && args.is_empty() {
                                (Along::Rows, false)
                            } else if let (false, Some(a)) = (rows, axis_of(&args)) {
                                a
                            } else {
                                return Err((
                                    at,
                                    format!(
                                        "`.{f}()` of a @Fused function {}",
                                        if rows {
                                            "takes no argument"
                                        } else {
                                            "takes an axis written as a number, and `keep`"
                                        }
                                    ),
                                ));
                            };
                            if self.along.is_some_and(|a| a != along) {
                                return Err((
                                    at,
                                    "the sums of a @Fused function are all of every element, or all along one axis"
                                        .into(),
                                ));
                            }
                            self.along = Some(along);
                            let a = self.operand(&recv)?;
                            if !self.nodes[a].1 {
                                return Err((at, format!("`.{f}()` in a @Fused function is of a tensor")));
                            }
                            return Ok(self.push(Op::Reduce(f, a, keep), true));
                        }
                        let Some(&known) = UNARY.iter().find(|u| **u == name) else {
                            return Err((
                                at,
                                format!(
                                    "`.{name}()` is not computed element by element in a @Fused function ({} are)",
                                    UNARY.join(", ")
                                ),
                            ));
                        };
                        if !args.is_empty() {
                            return Err((at, format!("`.{name}()` takes no argument in a @Fused function")));
                        }
                        let a = self.operand(&recv)?;
                        let tensor = self.nodes[a].1;
                        Ok(self.push(Op::Unary(known, a), tensor))
                    }
                    _ => Err((at, ELEMENTWISE.into())),
                }
            }
            _ => Err((at, ELEMENTWISE.into())),
        }
    }
}

/// The tensors of `elem` the type `ret` holds, each with whether it is
/// ragged: itself, or a tuple of two or more.
fn returned(ret: &str, elem: &str) -> Option<Vec<bool>> {
    let one = |t: &str| match t.strip_suffix(&format!("Tensor<{elem}>"))? {
        "" => Some(false),
        "Ragged" => Some(true),
        _ => None,
    };
    if let Some(r) = one(ret) {
        return Some(vec![r]);
    }
    let parts: Vec<bool> = ret.strip_prefix('(')?.strip_suffix(')')?.split(',').map(one).collect::<Option<_>>()?;
    (parts.len() > 1).then_some(parts)
}

fn graph(f: &SyntaxNode) -> Result<Graph, Fail> {
    use SyntaxKind::*;
    let at = f.children().find(|c| c.kind() == NAME).map(|n| n.text_range()).unwrap_or(f.text_range());
    let name = name_of(f);
    let ret = f.children().find(|c| c.kind() == RET_TYPE).map(|r| squeezed(&r.text().to_string())).unwrap_or_default();
    let Some((elem, given)) = ["f32", "f64"].into_iter().find_map(|e| Some((e, returned(&ret, e)?))) else {
        return Err((
            at,
            "a @Fused function returns a `Tensor<f32>` or a `Tensor<f64>`, ragged or not, or a tuple of them".into(),
        ));
    };
    let count = given.len();
    let mut reader = Reader {
        elem: elem.into(),
        names: HashMap::new(),
        constants: Vec::new(),
        nodes: Vec::new(),
        ragged: false,
        along: None,
    };
    let (mut tensors, mut scalars, mut params) = (Vec::new(), Vec::new(), Vec::new());
    let list = f.children().find(|c| c.kind() == PARAM_LIST);
    for p in list.iter().flat_map(|l| l.children().filter(|p| p.kind() == PARAM).collect::<Vec<_>>()) {
        let pname = p.children().find(|c| c.kind() == NAME).map(|n| n.text().to_string().trim().to_string());
        let ty = p.children().find(|c| c.kind() == PATH_TYPE).map(|t| squeezed(&t.text().to_string()));
        let (Some(pname), Some(ty)) = (pname, ty) else {
            return Err((
                p.text_range(),
                format!("a parameter of a @Fused function is a `Tensor<{elem}>`, ragged or not, or an `{elem}`"),
            ));
        };
        let ragged = ty == format!("RaggedTensor<{elem}>");
        let id = if ragged || ty == format!("Tensor<{elem}>") {
            if !tensors.is_empty() && ragged != reader.ragged {
                return Err((
                    p.text_range(),
                    "the tensors of a @Fused function are all `Tensor`s, or all `RaggedTensor`s".into(),
                ));
            }
            reader.ragged = ragged;
            tensors.push(pname.clone());
            reader.push(Op::Input(tensors.len() - 1), true)
        } else if ty == elem {
            scalars.push(pname.clone());
            reader.push(Op::Scalar(scalars.len() - 1), false)
        } else {
            return Err((
                p.text_range(),
                format!("a parameter of a @Fused function is a `Tensor<{elem}>`, ragged or not, or an `{elem}`"),
            ));
        };
        params.push(pname.clone());
        reader.names.insert(pname, id);
    }
    if tensors.is_empty() {
        return Err((at, "a @Fused function takes a tensor".into()));
    }
    let Some(body) = f.children().find(|c| c.kind() == FUN_BODY) else {
        return Err((at, "a @Fused function has a body".into()));
    };
    let results = match body.children().next() {
        Some(block) if block.kind() == BLOCK => {
            let statements: Vec<SyntaxNode> = block.children().collect();
            let mut result = None;
            for (i, st) in statements.iter().enumerate() {
                let last = i + 1 == statements.len();
                match st.kind() {
                    LOCAL_DECL if !st.text().to_string().trim_start().starts_with("var") => {
                        let bind = st.children().find(|c| c.kind() == BIND_PAT);
                        let value = st.children().filter(|c| c.kind() != BIND_PAT && c.kind() != PATH_TYPE).last();
                        let (Some(bind), Some(value)) = (bind, value) else {
                            return Err((st.text_range(), ELEMENTWISE.into()));
                        };
                        let id = reader.expr(&value)?;
                        reader.names.insert(bind.text().to_string().trim().to_string(), id);
                    }
                    EXPR_STMT if last => {
                        let Some(e) = st.children().next() else { return Err((st.text_range(), ELEMENTWISE.into())) };
                        let e = if e.kind() == RETURN_EXPR {
                            e.children().next().ok_or((st.text_range(), ELEMENTWISE.to_string()))?
                        } else {
                            e
                        };
                        result = Some(reader.results(&e, count)?);
                    }
                    _ => return Err((st.text_range(), ELEMENTWISE.into())),
                }
            }
            result.ok_or((at, ELEMENTWISE.to_string()))?
        }
        Some(e) => reader.results(&e, count)?,
        None => return Err((at, ELEMENTWISE.into())),
    };
    if results.iter().any(|r| !reader.nodes[*r].1) {
        return Err((at, "a @Fused function returns a tensor computed from its tensors".into()));
    }
    for (r, ragged) in results.iter().zip(&given) {
        let sum = matches!(reader.nodes[*r].0, Op::Reduce(..));
        if *ragged != (reader.ragged && !sum) {
            let ty = if *ragged { "`Tensor" } else { "`RaggedTensor" };
            return Err((at, format!("this @Fused function computes a {ty}<{elem}>` where its type says otherwise")));
        }
    }
    Ok(Graph {
        name,
        symbol: symbol_of(f),
        elem: elem.into(),
        tensors,
        scalars,
        params,
        constants: reader.constants,
        nodes: reader.nodes,
        results,
        ragged: reader.ragged,
        along: reader.along.unwrap_or(Along::All),
    })
}

// `exp`, `tanh`, `log` and `log1p` of `f32` as polynomials: `exp` and `tanh`
// as `tensor` computes them on vector lanes (Cephes' single-precision
// forms, within 2 ulp), `log` within 1 ulp and `log1p` within 3: the loop
// and the kernel compute them by the same operations in the same order,
// so they give the same bytes, and the kernel's loop vectorizes where the
// C library's functions would be called one element at a time. Each is a
// template in Dovy (the loop) and in MLIR (the kernel): `@X` is the
// argument, `@P` the result and the prefix of its temporaries.
const DOVY_EXP: &str = "let @P_a: f32 = if @X != @X then 0.0 else @X\nlet @P_b: f32 = if @P_a < __f32FromBits(1118879909) then @P_a else __f32FromBits(1118879909)\nlet @P_c: f32 = if @P_b > __f32FromBits(3266227280) then @P_b else __f32FromBits(3266227280)\nlet @P_t: f32 = @P_c * __f32FromBits(1069066811) + __f32FromBits(1262485504)\nlet @P_n: f32 = @P_t - __f32FromBits(1262485504)\nlet @P_r: f32 = @P_c - @P_n * __f32FromBits(1060208640) + @P_n * __f32FromBits(962494595)\nlet @P_p: f32 = ((((__f32FromBits(961571175) * @P_r + __f32FromBits(985088974)) * @P_r + __f32FromBits(1007192328)) * @P_r + __f32FromBits(1026206145)) * @P_r + __f32FromBits(1042983594)) * @P_r + __f32FromBits(1056964608)\nlet @P_y: f32 = @P_p * @P_r * @P_r + @P_r + 1.0\nlet @P_s: f32 = __f32FromBits((__f32Bits(@P_t) - 1262485377) * 8388608)\nlet @P_o: f32 = if __f32FromBits(1118879909) < @P_a then __f32FromBits(2139095040) else @P_y * @P_s\nlet @P: f32 = if @X != @X then @X else (if @P_a < __f32FromBits(3266227280) then 0.0 else @P_o)";
const MLIR_EXP: &str = "%@P_nan = arith.cmpf une, @X, @X : f32\n%@P_z = arith.constant 0.0 : f32\n%@P_a = arith.select %@P_nan, %@P_z, @X : f32\n%@P_big = arith.constant 0x42B0C0A5 : f32\n%@P_small = arith.constant 0xC2AEAC50 : f32\n%@P_lt = arith.cmpf olt, %@P_a, %@P_big : f32\n%@P_b = arith.select %@P_lt, %@P_a, %@P_big : f32\n%@P_gt = arith.cmpf ogt, %@P_b, %@P_small : f32\n%@P_c = arith.select %@P_gt, %@P_b, %@P_small : f32\n%@P_log2e = arith.constant 0x3FB8AA3B : f32\n%@P_magic = arith.constant 0x4B400000 : f32\n%@P_t0 = arith.mulf %@P_c, %@P_log2e : f32\n%@P_t = arith.addf %@P_t0, %@P_magic : f32\n%@P_n = arith.subf %@P_t, %@P_magic : f32\n%@P_c1 = arith.constant 0x3F318000 : f32\n%@P_c2 = arith.constant 0x395E8083 : f32\n%@P_r0 = arith.mulf %@P_n, %@P_c1 : f32\n%@P_r1 = arith.subf %@P_c, %@P_r0 : f32\n%@P_r2 = arith.mulf %@P_n, %@P_c2 : f32\n%@P_r = arith.addf %@P_r1, %@P_r2 : f32\n%@P_k0 = arith.constant 0x39506967 : f32\n%@P_k1 = arith.constant 0x3AB743CE : f32\n%@P_k2 = arith.constant 0x3C088908 : f32\n%@P_k3 = arith.constant 0x3D2AA9C1 : f32\n%@P_k4 = arith.constant 0x3E2AAAAA : f32\n%@P_k5 = arith.constant 0x3F000000 : f32\n%@P_q0 = arith.mulf %@P_k0, %@P_r : f32\n%@P_q1 = arith.addf %@P_q0, %@P_k1 : f32\n%@P_q2 = arith.mulf %@P_q1, %@P_r : f32\n%@P_q3 = arith.addf %@P_q2, %@P_k2 : f32\n%@P_q4 = arith.mulf %@P_q3, %@P_r : f32\n%@P_q5 = arith.addf %@P_q4, %@P_k3 : f32\n%@P_q6 = arith.mulf %@P_q5, %@P_r : f32\n%@P_q7 = arith.addf %@P_q6, %@P_k4 : f32\n%@P_q8 = arith.mulf %@P_q7, %@P_r : f32\n%@P_p = arith.addf %@P_q8, %@P_k5 : f32\n%@P_y0 = arith.mulf %@P_p, %@P_r : f32\n%@P_y1 = arith.mulf %@P_y0, %@P_r : f32\n%@P_y2 = arith.addf %@P_y1, %@P_r : f32\n%@P_one = arith.constant 1.0 : f32\n%@P_y = arith.addf %@P_y2, %@P_one : f32\n%@P_tb = arith.bitcast %@P_t : f32 to i32\n%@P_bias = arith.constant 1262485377 : i32\n%@P_sb = arith.subi %@P_tb, %@P_bias : i32\n%@P_23 = arith.constant 23 : i32\n%@P_sh = arith.shli %@P_sb, %@P_23 : i32\n%@P_s = arith.bitcast %@P_sh : i32 to f32\n%@P_ys = arith.mulf %@P_y, %@P_s : f32\n%@P_inf = arith.constant 0x7F800000 : f32\n%@P_ov = arith.cmpf olt, %@P_big, %@P_a : f32\n%@P_o = arith.select %@P_ov, %@P_inf, %@P_ys : f32\n%@P_un = arith.cmpf olt, %@P_a, %@P_small : f32\n%@P_w = arith.select %@P_un, %@P_z, %@P_o : f32\n%@P = arith.select %@P_nan, @X, %@P_w : f32";
const DOVY_TANH_PRE: &str = "let @P_a: f32 = @X.abs()\nlet @P_m: f32 = @P_a * 2.0";
const DOVY_TANH_POST: &str = "let @P_f: f32 = 1.0 - 2.0 / (@P_e + 1.0)\nlet @P_g: f32 = if @X < 0.0 then @P_f * -1.0 else @P_f\nlet @P_z: f32 = @X * @X\nlet @P_p: f32 = (((__f32FromBits(3149590762) * @P_z + __f32FromBits(1017713486)) * @P_z - __f32FromBits(1029447213)) * @P_z + __f32FromBits(1040745363)) * @P_z - __f32FromBits(1051372185)\nlet @P_h: f32 = @P_p * @P_z * @X + @X\nlet @P: f32 = if @P_a < 0.625 then @P_h else @P_g";
const MLIR_TANH_PRE: &str = "%@P_a = llvm.intr.fabs(@X) : (f32) -> f32\n%@P_two = arith.constant 2.0 : f32\n%@P_m = arith.mulf %@P_a, %@P_two : f32";
const MLIR_TANH_POST: &str = "%@P_one = arith.constant 1.0 : f32\n%@P_f0 = arith.addf %@P_e, %@P_one : f32\n%@P_f1 = arith.divf %@P_two, %@P_f0 : f32\n%@P_f = arith.subf %@P_one, %@P_f1 : f32\n%@P_zero = arith.constant 0.0 : f32\n%@P_neg = arith.cmpf olt, @X, %@P_zero : f32\n%@P_m1 = arith.constant -1.0 : f32\n%@P_fn = arith.mulf %@P_f, %@P_m1 : f32\n%@P_g = arith.select %@P_neg, %@P_fn, %@P_f : f32\n%@P_z = arith.mulf @X, @X : f32\n%@P_t0 = arith.constant 0xBBBAF0EA : f32\n%@P_t1 = arith.constant 0x3CA9134E : f32\n%@P_t2 = arith.constant 0x3D5C1E2D : f32\n%@P_t3 = arith.constant 0x3E088393 : f32\n%@P_t4 = arith.constant 0x3EAAAA99 : f32\n%@P_q0 = arith.mulf %@P_t0, %@P_z : f32\n%@P_q1 = arith.addf %@P_q0, %@P_t1 : f32\n%@P_q2 = arith.mulf %@P_q1, %@P_z : f32\n%@P_q3 = arith.subf %@P_q2, %@P_t2 : f32\n%@P_q4 = arith.mulf %@P_q3, %@P_z : f32\n%@P_q5 = arith.addf %@P_q4, %@P_t3 : f32\n%@P_q6 = arith.mulf %@P_q5, %@P_z : f32\n%@P_p = arith.subf %@P_q6, %@P_t4 : f32\n%@P_h0 = arith.mulf %@P_p, %@P_z : f32\n%@P_h1 = arith.mulf %@P_h0, @X : f32\n%@P_h = arith.addf %@P_h1, @X : f32\n%@P_near = arith.constant 0.625 : f32\n%@P_c = arith.cmpf olt, %@P_a, %@P_near : f32\n%@P = arith.select %@P_c, %@P_h, %@P_g : f32";
// `log` (Cephes' `logf`: 2^k times 1 + f, a polynomial in f) and `log1p`
// (the `log` of u = 1 + x, times x / (u - 1)).
const DOVY_LOG: &str = "let @P_d: Bool = @X < __f32FromBits(8388608)\nlet @P_v: f32 = if @P_d then @X * __f32FromBits(1258291200) else @X\nlet @P_b: Int = __f32Bits(@P_v)\nlet @P_i: Int = ((@P_b >> 23) & 255) - 126 - (if @P_d then 23 else 0)\nlet @P_m: f32 = __f32FromBits((@P_b & 8388607) | 1056964608)\nlet @P_lo: Bool = @P_m < __f32FromBits(1060439283)\nlet @P_x: f32 = if @P_lo then @P_m + @P_m - 1.0 else @P_m - 1.0\nlet @P_k: f32 = f32(if @P_lo then @P_i - 1 else @P_i)\nlet @P_z: f32 = @P_x * @P_x\nlet @P_y: f32 = ((((((((__f32FromBits(1032855995) * @P_x - __f32FromBits(1038864824)) * @P_x + __f32FromBits(1039082778)) * @P_x - __f32FromBits(1040080207)) * @P_x + __f32FromBits(1041361343)) * @P_x - __f32FromBits(1042984528)) * @P_x + __f32FromBits(1045221036)) * @P_x - __f32FromBits(1048575996)) * @P_x + __f32FromBits(1051372202)) * @P_x * @P_z\nlet @P_y2: f32 = @P_y - @P_k * __f32FromBits(962494595)\nlet @P_y3: f32 = @P_y2 - 0.5 * @P_z\nlet @P_r: f32 = @P_x + @P_y3 + @P_k * __f32FromBits(1060208640)\nlet @P: f32 = if @X != @X then @X else (if @X < 0.0 then __f32FromBits(2143289344) else (if @X == 0.0 then __f32FromBits(4286578688) else (if @X == __f32FromBits(2139095040) then @X else @P_r)))";
const MLIR_LOG: &str = "%@P_mn = arith.constant 0x00800000 : f32\n%@P_d = arith.cmpf olt, @X, %@P_mn : f32\n%@P_t23 = arith.constant 0x4B000000 : f32\n%@P_xs = arith.mulf @X, %@P_t23 : f32\n%@P_v = arith.select %@P_d, %@P_xs, @X : f32\n%@P_b = arith.bitcast %@P_v : f32 to i32\n%@P_s23 = arith.constant 23 : i32\n%@P_sh = arith.shrui %@P_b, %@P_s23 : i32\n%@P_ff = arith.constant 255 : i32\n%@P_ex = arith.andi %@P_sh, %@P_ff : i32\n%@P_126 = arith.constant 126 : i32\n%@P_e1 = arith.subi %@P_ex, %@P_126 : i32\n%@P_z0 = arith.constant 0 : i32\n%@P_adj = arith.select %@P_d, %@P_s23, %@P_z0 : i32\n%@P_i = arith.subi %@P_e1, %@P_adj : i32\n%@P_mm = arith.constant 8388607 : i32\n%@P_mb = arith.andi %@P_b, %@P_mm : i32\n%@P_half = arith.constant 1056964608 : i32\n%@P_mo = arith.ori %@P_mb, %@P_half : i32\n%@P_m = arith.bitcast %@P_mo : i32 to f32\n%@P_sq = arith.constant 0x3F3504F3 : f32\n%@P_lo = arith.cmpf olt, %@P_m, %@P_sq : f32\n%@P_one = arith.constant 1.0 : f32\n%@P_m2 = arith.addf %@P_m, %@P_m : f32\n%@P_xa = arith.subf %@P_m2, %@P_one : f32\n%@P_xb = arith.subf %@P_m, %@P_one : f32\n%@P_x = arith.select %@P_lo, %@P_xa, %@P_xb : f32\n%@P_i1 = arith.constant 1 : i32\n%@P_im = arith.subi %@P_i, %@P_i1 : i32\n%@P_ik = arith.select %@P_lo, %@P_im, %@P_i : i32\n%@P_k = arith.sitofp %@P_ik : i32 to f32\n%@P_z = arith.mulf %@P_x, %@P_x : f32\n%@P_l0 = arith.constant 0x3D9021BB : f32\n%@P_l1 = arith.constant 0x3DEBD1B8 : f32\n%@P_l2 = arith.constant 0x3DEF251A : f32\n%@P_l3 = arith.constant 0x3DFE5D4F : f32\n%@P_l4 = arith.constant 0x3E11E9BF : f32\n%@P_l5 = arith.constant 0x3E2AAE50 : f32\n%@P_l6 = arith.constant 0x3E4CCEAC : f32\n%@P_l7 = arith.constant 0x3E7FFFFC : f32\n%@P_l8 = arith.constant 0x3EAAAAAA : f32\n%@P_q0 = arith.mulf %@P_l0, %@P_x : f32\n%@P_q1 = arith.subf %@P_q0, %@P_l1 : f32\n%@P_q2 = arith.mulf %@P_q1, %@P_x : f32\n%@P_q3 = arith.addf %@P_q2, %@P_l2 : f32\n%@P_q4 = arith.mulf %@P_q3, %@P_x : f32\n%@P_q5 = arith.subf %@P_q4, %@P_l3 : f32\n%@P_q6 = arith.mulf %@P_q5, %@P_x : f32\n%@P_q7 = arith.addf %@P_q6, %@P_l4 : f32\n%@P_q8 = arith.mulf %@P_q7, %@P_x : f32\n%@P_q9 = arith.subf %@P_q8, %@P_l5 : f32\n%@P_q10 = arith.mulf %@P_q9, %@P_x : f32\n%@P_q11 = arith.addf %@P_q10, %@P_l6 : f32\n%@P_q12 = arith.mulf %@P_q11, %@P_x : f32\n%@P_q13 = arith.subf %@P_q12, %@P_l7 : f32\n%@P_q14 = arith.mulf %@P_q13, %@P_x : f32\n%@P_q15 = arith.addf %@P_q14, %@P_l8 : f32\n%@P_q16 = arith.mulf %@P_q15, %@P_x : f32\n%@P_y = arith.mulf %@P_q16, %@P_z : f32\n%@P_c2 = arith.constant 0x395E8083 : f32\n%@P_kc2 = arith.mulf %@P_k, %@P_c2 : f32\n%@P_y2 = arith.subf %@P_y, %@P_kc2 : f32\n%@P_h = arith.constant 0.5 : f32\n%@P_hz = arith.mulf %@P_h, %@P_z : f32\n%@P_y3 = arith.subf %@P_y2, %@P_hz : f32\n%@P_r0 = arith.addf %@P_x, %@P_y3 : f32\n%@P_c1 = arith.constant 0x3F318000 : f32\n%@P_kc1 = arith.mulf %@P_k, %@P_c1 : f32\n%@P_r = arith.addf %@P_r0, %@P_kc1 : f32\n%@P_nan = arith.cmpf une, @X, @X : f32\n%@P_zero = arith.constant 0.0 : f32\n%@P_neg = arith.cmpf olt, @X, %@P_zero : f32\n%@P_isz = arith.cmpf oeq, @X, %@P_zero : f32\n%@P_inf = arith.constant 0x7F800000 : f32\n%@P_isi = arith.cmpf oeq, @X, %@P_inf : f32\n%@P_qn = arith.constant 0x7FC00000 : f32\n%@P_ni = arith.constant 0xFF800000 : f32\n%@P_w3 = arith.select %@P_isi, @X, %@P_r : f32\n%@P_w2 = arith.select %@P_isz, %@P_ni, %@P_w3 : f32\n%@P_w1 = arith.select %@P_neg, %@P_qn, %@P_w2 : f32\n%@P = arith.select %@P_nan, @X, %@P_w1 : f32";
const DOVY_LOG1P_PRE: &str = "let @P_u: f32 = @X + 1.0";
const DOVY_LOG1P_POST: &str = "let @P: f32 = if @P_u == 1.0 then @X else (if @X == __f32FromBits(2139095040) then @X else @P_l * (@X / (@P_u - 1.0)))";
const MLIR_LOG1P_PRE: &str = "%@P_one1 = arith.constant 1.0 : f32\n%@P_u = arith.addf @X, %@P_one1 : f32";
const MLIR_LOG1P_POST: &str = "%@P_um = arith.subf %@P_u, %@P_one1 : f32\n%@P_q = arith.divf @X, %@P_um : f32\n%@P_g = arith.mulf %@P_l, %@P_q : f32\n%@P_inf1 = arith.constant 0x7F800000 : f32\n%@P_isi1 = arith.cmpf oeq, @X, %@P_inf1 : f32\n%@P_g2 = arith.select %@P_isi1, @X, %@P_g : f32\n%@P_is1 = arith.cmpf oeq, %@P_u, %@P_one1 : f32\n%@P = arith.select %@P_is1, @X, %@P_g2 : f32";
// `sin` and `cos` in `f64`, within 1 ulp once rounded: the argument less
// the nearest multiple of pi/2, itself in two parts, then fdlibm's
// polynomials of the rest. That holds below 2^28; for an argument beyond,
// which a computation seldom has, the kernel says so (`@P_far`) and the
// function runs its loop, where the C library reduces it.
const DOVY_SIN: &str = "let @P_a: f32 = @X.abs()\nlet @P_far: Bool = @P_a >= __f32FromBits(1300234240) and @P_a < __f32FromBits(2139095040)\nlet @P_x: f64 = if @P_far then 0.0 else f64(@X)\nlet @P_t0: f64 = @P_x * __f64FromBits(4603909380684499075)\nlet @P_t: f64 = @P_t0 + __f64FromBits(4843621399236968448)\nlet @P_n: f64 = @P_t - __f64FromBits(4843621399236968448)\nlet @P_n1: f64 = @P_n * __f64FromBits(4609753056853098496)\nlet @P_r1: f64 = @P_x - @P_n1\nlet @P_n2: f64 = @P_n * __f64FromBits(4490388670374371939)\nlet @P_r: f64 = @P_r1 - @P_n2\nlet @P_z: f64 = @P_r * @P_r\nlet @P_s1: f64 = __f64FromBits(4523528857797215911) * @P_z\nlet @P_s2: f64 = @P_s1 + __f64FromBits(-4671920590191663244)\nlet @P_s3: f64 = @P_s2 * @P_z\nlet @P_s4: f64 = @P_s3 + __f64FromBits(4575957459108035506)\nlet @P_s5: f64 = @P_s4 * @P_z\nlet @P_s6: f64 = @P_s5 + __f64FromBits(-4628199217070101385)\nlet @P_s7: f64 = @P_s6 * @P_z\nlet @P_s8: f64 = @P_s7 * @P_r\nlet @P_s: f64 = @P_s8 + @P_r\nlet @P_c1: f64 = __f64FromBits(4537820015003324521) * @P_z\nlet @P_c2: f64 = @P_c1 + __f64FromBits(-4659325074521776601)\nlet @P_c3: f64 = @P_c2 * @P_z\nlet @P_c4: f64 = @P_c3 + __f64FromBits(4586165614292580930)\nlet @P_c5: f64 = @P_c4 * @P_z\nlet @P_c6: f64 = @P_c5 + __f64FromBits(-4620693217731649919)\nlet @P_c7: f64 = @P_c6 * @P_z\nlet @P_c: f64 = @P_c7 + __f64FromBits(4607182418800017408)\nlet @P_q: Int = __f64Bits(@P_t)\nlet @P_v: f64 = if @P_q & 1 == 0 then @P_s else @P_c\nlet @P_w: f64 = if @P_q & 2 == 0 then @P_v else -@P_v\nlet @P_f: f32 = f32(@P_w)\nlet @P: f32 = if @P_far then @X.sin() else (if @X == 0.0 then @X else @P_f)";
const MLIR_SIN: &str = "%@P_kINV = arith.constant 0x3FE45F306DC9C883 : f64\n%@P_kMAG = arith.constant 0x4338000000000000 : f64\n%@P_kP1 = arith.constant 0x3FF921FB50000000 : f64\n%@P_kP2 = arith.constant 0x3E5110B4611A6263 : f64\n%@P_kS1 = arith.constant 0xBFC5555554CBAC77 : f64\n%@P_kS2 = arith.constant 0x3F811110896EFBB2 : f64\n%@P_kS3 = arith.constant 0xBF2A00F9E2CAE774 : f64\n%@P_kS4 = arith.constant 0x3EC6CD878C3B46A7 : f64\n%@P_kC0 = arith.constant 0xBFDFFFFFFD0C5E81 : f64\n%@P_kC1 = arith.constant 0x3FA55553E1053A42 : f64\n%@P_kC2 = arith.constant 0xBF56C087E80F1E27 : f64\n%@P_kC3 = arith.constant 0x3EF99342E0EE5069 : f64\n%@P_kONE = arith.constant 0x3FF0000000000000 : f64\n%@P_x = arith.extf @X : f32 to f64\n%@P_t0 = arith.mulf %@P_x, %@P_kINV : f64\n%@P_t = arith.addf %@P_t0, %@P_kMAG : f64\n%@P_n = arith.subf %@P_t, %@P_kMAG : f64\n%@P_n1 = arith.mulf %@P_n, %@P_kP1 : f64\n%@P_r1 = arith.subf %@P_x, %@P_n1 : f64\n%@P_n2 = arith.mulf %@P_n, %@P_kP2 : f64\n%@P_r = arith.subf %@P_r1, %@P_n2 : f64\n%@P_z = arith.mulf %@P_r, %@P_r : f64\n%@P_s1 = arith.mulf %@P_kS4, %@P_z : f64\n%@P_s2 = arith.addf %@P_s1, %@P_kS3 : f64\n%@P_s3 = arith.mulf %@P_s2, %@P_z : f64\n%@P_s4 = arith.addf %@P_s3, %@P_kS2 : f64\n%@P_s5 = arith.mulf %@P_s4, %@P_z : f64\n%@P_s6 = arith.addf %@P_s5, %@P_kS1 : f64\n%@P_s7 = arith.mulf %@P_s6, %@P_z : f64\n%@P_s8 = arith.mulf %@P_s7, %@P_r : f64\n%@P_s = arith.addf %@P_s8, %@P_r : f64\n%@P_c1 = arith.mulf %@P_kC3, %@P_z : f64\n%@P_c2 = arith.addf %@P_c1, %@P_kC2 : f64\n%@P_c3 = arith.mulf %@P_c2, %@P_z : f64\n%@P_c4 = arith.addf %@P_c3, %@P_kC1 : f64\n%@P_c5 = arith.mulf %@P_c4, %@P_z : f64\n%@P_c6 = arith.addf %@P_c5, %@P_kC0 : f64\n%@P_c7 = arith.mulf %@P_c6, %@P_z : f64\n%@P_c = arith.addf %@P_c7, %@P_kONE : f64\n%@P_i1 = arith.constant 1 : i64\n%@P_i2 = arith.constant 2 : i64\n%@P_i0 = arith.constant 0 : i64\n%@P_q0 = arith.bitcast %@P_t : f64 to i64\n%@P_o = arith.andi %@P_q0, %@P_i1 : i64\n%@P_oc = arith.cmpi eq, %@P_o, %@P_i0 : i64\n%@P_v = arith.select %@P_oc, %@P_s, %@P_c : f64\n%@P_g = arith.andi %@P_q0, %@P_i2 : i64\n%@P_gc = arith.cmpi eq, %@P_g, %@P_i0 : i64\n%@P_nv = arith.negf %@P_v : f64\n%@P_w = arith.select %@P_gc, %@P_v, %@P_nv : f64\n%@P_f = arith.truncf %@P_w : f64 to f32\n%@P_zero = arith.constant 0.0 : f32\n%@P_isz = arith.cmpf oeq, @X, %@P_zero : f32\n%@P = arith.select %@P_isz, @X, %@P_f : f32\n%@P_a = llvm.intr.fabs(@X) : (f32) -> f32\n%@P_lim = arith.constant 0x4D800000 : f32\n%@P_inf = arith.constant 0x7F800000 : f32\n%@P_f1 = arith.cmpf oge, %@P_a, %@P_lim : f32\n%@P_f2 = arith.cmpf olt, %@P_a, %@P_inf : f32\n%@P_far = arith.andi %@P_f1, %@P_f2 : i1";
const DOVY_COS: &str = "let @P_a: f32 = @X.abs()\nlet @P_far: Bool = @P_a >= __f32FromBits(1300234240) and @P_a < __f32FromBits(2139095040)\nlet @P_x: f64 = if @P_far then 0.0 else f64(@X)\nlet @P_t0: f64 = @P_x * __f64FromBits(4603909380684499075)\nlet @P_t: f64 = @P_t0 + __f64FromBits(4843621399236968448)\nlet @P_n: f64 = @P_t - __f64FromBits(4843621399236968448)\nlet @P_n1: f64 = @P_n * __f64FromBits(4609753056853098496)\nlet @P_r1: f64 = @P_x - @P_n1\nlet @P_n2: f64 = @P_n * __f64FromBits(4490388670374371939)\nlet @P_r: f64 = @P_r1 - @P_n2\nlet @P_z: f64 = @P_r * @P_r\nlet @P_s1: f64 = __f64FromBits(4523528857797215911) * @P_z\nlet @P_s2: f64 = @P_s1 + __f64FromBits(-4671920590191663244)\nlet @P_s3: f64 = @P_s2 * @P_z\nlet @P_s4: f64 = @P_s3 + __f64FromBits(4575957459108035506)\nlet @P_s5: f64 = @P_s4 * @P_z\nlet @P_s6: f64 = @P_s5 + __f64FromBits(-4628199217070101385)\nlet @P_s7: f64 = @P_s6 * @P_z\nlet @P_s8: f64 = @P_s7 * @P_r\nlet @P_s: f64 = @P_s8 + @P_r\nlet @P_c1: f64 = __f64FromBits(4537820015003324521) * @P_z\nlet @P_c2: f64 = @P_c1 + __f64FromBits(-4659325074521776601)\nlet @P_c3: f64 = @P_c2 * @P_z\nlet @P_c4: f64 = @P_c3 + __f64FromBits(4586165614292580930)\nlet @P_c5: f64 = @P_c4 * @P_z\nlet @P_c6: f64 = @P_c5 + __f64FromBits(-4620693217731649919)\nlet @P_c7: f64 = @P_c6 * @P_z\nlet @P_c: f64 = @P_c7 + __f64FromBits(4607182418800017408)\nlet @P_q: Int = __f64Bits(@P_t) + 1\nlet @P_v: f64 = if @P_q & 1 == 0 then @P_s else @P_c\nlet @P_w: f64 = if @P_q & 2 == 0 then @P_v else -@P_v\nlet @P_f: f32 = f32(@P_w)\nlet @P: f32 = if @P_far then @X.cos() else @P_f";
const MLIR_COS: &str = "%@P_kINV = arith.constant 0x3FE45F306DC9C883 : f64\n%@P_kMAG = arith.constant 0x4338000000000000 : f64\n%@P_kP1 = arith.constant 0x3FF921FB50000000 : f64\n%@P_kP2 = arith.constant 0x3E5110B4611A6263 : f64\n%@P_kS1 = arith.constant 0xBFC5555554CBAC77 : f64\n%@P_kS2 = arith.constant 0x3F811110896EFBB2 : f64\n%@P_kS3 = arith.constant 0xBF2A00F9E2CAE774 : f64\n%@P_kS4 = arith.constant 0x3EC6CD878C3B46A7 : f64\n%@P_kC0 = arith.constant 0xBFDFFFFFFD0C5E81 : f64\n%@P_kC1 = arith.constant 0x3FA55553E1053A42 : f64\n%@P_kC2 = arith.constant 0xBF56C087E80F1E27 : f64\n%@P_kC3 = arith.constant 0x3EF99342E0EE5069 : f64\n%@P_kONE = arith.constant 0x3FF0000000000000 : f64\n%@P_x = arith.extf @X : f32 to f64\n%@P_t0 = arith.mulf %@P_x, %@P_kINV : f64\n%@P_t = arith.addf %@P_t0, %@P_kMAG : f64\n%@P_n = arith.subf %@P_t, %@P_kMAG : f64\n%@P_n1 = arith.mulf %@P_n, %@P_kP1 : f64\n%@P_r1 = arith.subf %@P_x, %@P_n1 : f64\n%@P_n2 = arith.mulf %@P_n, %@P_kP2 : f64\n%@P_r = arith.subf %@P_r1, %@P_n2 : f64\n%@P_z = arith.mulf %@P_r, %@P_r : f64\n%@P_s1 = arith.mulf %@P_kS4, %@P_z : f64\n%@P_s2 = arith.addf %@P_s1, %@P_kS3 : f64\n%@P_s3 = arith.mulf %@P_s2, %@P_z : f64\n%@P_s4 = arith.addf %@P_s3, %@P_kS2 : f64\n%@P_s5 = arith.mulf %@P_s4, %@P_z : f64\n%@P_s6 = arith.addf %@P_s5, %@P_kS1 : f64\n%@P_s7 = arith.mulf %@P_s6, %@P_z : f64\n%@P_s8 = arith.mulf %@P_s7, %@P_r : f64\n%@P_s = arith.addf %@P_s8, %@P_r : f64\n%@P_c1 = arith.mulf %@P_kC3, %@P_z : f64\n%@P_c2 = arith.addf %@P_c1, %@P_kC2 : f64\n%@P_c3 = arith.mulf %@P_c2, %@P_z : f64\n%@P_c4 = arith.addf %@P_c3, %@P_kC1 : f64\n%@P_c5 = arith.mulf %@P_c4, %@P_z : f64\n%@P_c6 = arith.addf %@P_c5, %@P_kC0 : f64\n%@P_c7 = arith.mulf %@P_c6, %@P_z : f64\n%@P_c = arith.addf %@P_c7, %@P_kONE : f64\n%@P_i1 = arith.constant 1 : i64\n%@P_i2 = arith.constant 2 : i64\n%@P_i0 = arith.constant 0 : i64\n%@P_q0 = arith.bitcast %@P_t : f64 to i64\n%@P_q = arith.addi %@P_q0, %@P_i1 : i64\n%@P_o = arith.andi %@P_q, %@P_i1 : i64\n%@P_oc = arith.cmpi eq, %@P_o, %@P_i0 : i64\n%@P_v = arith.select %@P_oc, %@P_s, %@P_c : f64\n%@P_g = arith.andi %@P_q, %@P_i2 : i64\n%@P_gc = arith.cmpi eq, %@P_g, %@P_i0 : i64\n%@P_nv = arith.negf %@P_v : f64\n%@P_w = arith.select %@P_gc, %@P_v, %@P_nv : f64\n%@P = arith.truncf %@P_w : f64 to f32\n%@P_a = llvm.intr.fabs(@X) : (f32) -> f32\n%@P_lim = arith.constant 0x4D800000 : f32\n%@P_inf = arith.constant 0x7F800000 : f32\n%@P_f1 = arith.cmpf oge, %@P_a, %@P_lim : f32\n%@P_f2 = arith.cmpf olt, %@P_a, %@P_inf : f32\n%@P_far = arith.andi %@P_f1, %@P_f2 : i1";

/// The lines computing `f(x)` into `p` by the templates above, in Dovy
/// or in MLIR, for `f` `exp`, `tanh`, `log`, `log1p`, `sin` or `cos`.
fn polynomial(f: &str, x: &str, p: &str, mlir: bool) -> String {
    let fill = |t: &str, p: &str, x: &str| t.replace("@P", p).replace("@X", x);
    let pick = |dovy: &'static str, mlir_form: &'static str| if mlir { mlir_form } else { dovy };
    let inner = |suffix: &str| if mlir { format!("%{p}{suffix}") } else { format!("{p}{suffix}") };
    match f {
        "exp" => fill(pick(DOVY_EXP, MLIR_EXP), p, x),
        "log" => fill(pick(DOVY_LOG, MLIR_LOG), p, x),
        "sin" => fill(pick(DOVY_SIN, MLIR_SIN), p, x),
        "cos" => fill(pick(DOVY_COS, MLIR_COS), p, x),
        "tanh" => [
            fill(pick(DOVY_TANH_PRE, MLIR_TANH_PRE), p, x),
            fill(pick(DOVY_EXP, MLIR_EXP), &format!("{p}_e"), &inner("_m")),
            fill(pick(DOVY_TANH_POST, MLIR_TANH_POST), p, x),
        ]
        .join("\n"),
        _ => [
            fill(pick(DOVY_LOG1P_PRE, MLIR_LOG1P_PRE), p, x),
            fill(pick(DOVY_LOG, MLIR_LOG), &format!("{p}_l"), &inner("_u")),
            fill(pick(DOVY_LOG1P_POST, MLIR_LOG1P_POST), p, x),
        ]
        .join("\n"),
    }
}

/// One name as it is, several as a tuple.
fn tupled(names: &[String]) -> String {
    if names.len() == 1 { names.concat() } else { format!("({})", names.join(", ")) }
}

impl Graph {
    /// What tells the results of a function of several apart in names.
    fn suffixes(&self) -> Vec<String> {
        let n = self.results.len();
        (0..n).map(|i| if n == 1 { String::new() } else { i.to_string() }).collect()
    }

    /// For each result, what tells it apart in names and the reduction it
    /// ends in.
    fn outs(&self) -> Vec<(String, Option<&'static str>)> {
        let ends = |r: &usize| match self.nodes[*r].0 {
            Op::Reduce(f, ..) => Some(f),
            _ => None,
        };
        self.suffixes().into_iter().zip(self.results.iter().map(ends)).collect()
    }

    /// What the function calls on `tensor` for result `i`, a reduction.
    fn reduction(&self, i: usize) -> String {
        match (self.nodes[self.results[i]].0, self.along) {
            (Op::Reduce(f, _, keep), Along::Axis(a)) => format!("{f}({a}{})", if keep { ", true" } else { "" }),
            (Op::Reduce(f, ..), _) => format!("{f}()"),
            _ => String::new(),
        }
    }

    /// Whether the result named with `suffix` keeps the axis it is along.
    fn keeps(&self, suffix: &str) -> bool {
        let at = self.suffixes().iter().position(|s| s == suffix).unwrap_or(0);
        matches!(self.nodes[self.results[at]].0, Op::Reduce(_, _, true))
    }

    /// What names the first result that is a sum.
    fn first_sum(&self) -> String {
        self.outs().into_iter().find(|(_, end)| end.is_some()).map(|(s, _)| s).unwrap_or_default()
    }

    /// Whether its sums are of rows: along an axis, or of ragged tensors.
    fn by_rows(&self) -> bool {
        self.along != Along::All
    }

    /// The node whose value each result takes at an element: of a `sum`,
    /// what it adds.
    fn elements(&self) -> Vec<usize> {
        let of = |r: &usize| match self.nodes[*r].0 {
            Op::Reduce(_, a, _) => a,
            _ => *r,
        };
        self.results.iter().map(of).collect()
    }

    /// The nodes whose kernel form says when an argument is beyond its reach.
    fn reaching(&self) -> Vec<usize> {
        let trig = |i: &usize| self.elem == "f32" && matches!(self.nodes[*i].0, Op::Unary("sin" | "cos", _));
        (0..self.nodes.len()).filter(trig).collect()
    }

    /// The Dovy name of a node's value inside the loop.
    fn value(&self, i: usize) -> String {
        match self.nodes[i].0 {
            Op::Input(t) => format!("__e{t}"),
            Op::Scalar(s) => self.scalars[s].clone(),
            Op::Constant(k) => format!("__k{k}"),
            _ => format!("__v{i}"),
        }
    }

    /// The new body: the kernel on the buffers when it is linked, the
    /// same operations as a loop otherwise.
    fn body(&self) -> String {
        let (name, elem) = (&self.name, &self.elem);
        let mut o = String::from("{\n");
        for (i, t) in self.tensors.iter().enumerate() {
            let values = if self.ragged { ".values" } else { "" };
            let _ = writeln!(o, "    let __t{i} = {t}{values}.contiguous()");
        }
        for i in 1..self.tensors.len() {
            let rows = if self.ragged {
                format!("{}.offsets != {}.offsets or ", self.tensors[i], self.tensors[0])
            } else {
                String::new()
            };
            let _ = writeln!(o, "    if {rows}__t{i}.shape != __t0.shape {{");
            let one = if self.ragged { "the same rows" } else { "one shape" };
            let _ = writeln!(o, "        fail(\"`{name}` is @Fused: its tensors have {one}\")");
            let _ = writeln!(o, "    }}");
        }
        let _ = writeln!(o, "    let __n = __t0.count");
        for (k, c) in self.constants.iter().enumerate() {
            let _ = writeln!(o, "    let __k{k}: {elem} = {c}");
        }
        let inside =
            if self.along == Along::Rows { format!("{}.rowsInside() and ", self.tensors[0]) } else { String::new() };
        let _ = writeln!(o, "    if __n > 0 and {inside}unsafe {{ {name}__fusedReady() }} == 1 {{");
        for (s, end) in self.outs() {
            let first = &self.tensors[0];
            let zeros = match (end, self.along) {
                (None, _) => "__t0.zerosLike()".to_string(),
                (_, Along::All) => "__t0.zeroAlone()".to_string(),
                (_, Along::Axis(a)) => format!("__t0.zerosAlong({a}, {})", self.keeps(&s)),
                (_, Along::Rows) => format!("{first}.zeroRows()"),
            };
            let _ = writeln!(o, "        let __out{s} = {zeros}");
        }
        match self.along {
            Along::Axis(a) => {
                let _ = writeln!(o, "        let (__rows, __len, __inner) = __t0.axisRuns({a})");
            }
            Along::Rows => {
                let first = &self.tensors[0];
                let _ = writeln!(o, "        let __offsets = {first}.offsets");
                let _ = writeln!(
                    o,
                    "        let (__rows, __inner) = ({first}.count, __out{}.count / {first}.count)",
                    self.first_sum()
                );
            }
            Along::All => {}
        }
        if !self.reaching().is_empty() {
            let _ = writeln!(o, "        var __far = 0");
        }
        let _ = writeln!(o, "        unsafe {{");
        let mut args = Vec::new();
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "            let __p{i} = __bufferHold(__t{i}.storage)");
            args.push(format!("__p{i}, __p{i}, __t{i}.storageStart, __n, 1"));
        }
        args.extend(self.scalars.iter().cloned());
        args.extend((0..self.constants.len()).map(|k| format!("__k{k}")));
        for (s, end) in self.outs() {
            let _ = writeln!(o, "            let __po{s} = __bufferHold(__out{s}.storage)");
            let n = match (end, self.by_rows()) {
                (None, _) => "__n".to_string(),
                (_, true) => format!("__out{s}.count"),
                _ => "1".to_string(),
            };
            args.push(format!("__po{s}, __po{s}, __out{s}.storageStart, {n}, 1"));
        }
        match self.along {
            Along::Axis(_) => args.push("__rows, __len, __inner".into()),
            Along::Rows => {
                let _ = writeln!(o, "            let __pr = __bufferHold(__offsets)");
                args.push("__rows, __inner, __pr, __pr, 0, __rows + 1, 1".into());
            }
            Along::All => {}
        }
        let far = !self.reaching().is_empty();
        let kept = if far { "__far = " } else { "" };
        let _ = writeln!(o, "            {kept}{name}__fusedKernel({})", args.join(", "));
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "            __bufferRelease(__p{i})");
        }
        for s in self.suffixes() {
            let _ = writeln!(o, "            __bufferRelease(__po{s})");
        }
        if self.along == Along::Rows {
            let _ = writeln!(o, "            __bufferRelease(__pr)");
        }
        let _ = writeln!(o, "        }}");
        // The mean divides as `tensor`'s does.
        let given = |(s, end): &(String, Option<&str>)| match end {
            Some("mean") if self.by_rows() => format!("__out{s} / {elem}(f64(__len))"),
            Some("mean") => format!("__out{s} / {elem}(f64(__n))"),
            Some("rowMeans") => format!("{}.perItem(__out{s})", self.tensors[0]),
            None if self.ragged => format!("{}.withItems(__out{s})", self.tensors[0]),
            _ => format!("__out{s}"),
        };
        let outs = tupled(&self.outs().iter().map(given).collect::<Vec<_>>());
        if far {
            let _ = writeln!(o, "        if __far == 0 {{\n            return {outs}\n        }}");
        } else {
            let _ = writeln!(o, "        return {outs}");
        }
        let _ = writeln!(o, "    }}");
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "    let __s{i} = __t{i}.storage");
            let _ = writeln!(o, "    let __o{i} = __t{i}.storageStart");
        }
        for s in self.suffixes() {
            let _ = writeln!(o, "    var __values{s}: List<{elem}> = []");
            let _ = writeln!(o, "    __values{s}.reserve(__n)");
        }
        let _ = writeln!(o, "    for __i in 0..<__n {{");
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "        let __e{i} = __s{i}[__o{i} + __i]");
        }
        for (i, (op, _)) in self.nodes.iter().enumerate() {
            let text = match *op {
                Op::Binary(sym, a, b) => format!("{} {sym} {}", self.value(a), self.value(b)),
                Op::Unary("neg", a) => format!("-{}", self.value(a)),
                Op::Unary("relu", a) => {
                    let v = self.value(a);
                    format!("if {v} > 0.0 then {v} else 0.0")
                }
                Op::Unary(f @ ("exp" | "tanh" | "log" | "log1p" | "sin" | "cos"), a) if elem == "f32" => {
                    for line in polynomial(f, &self.value(a), &format!("__v{i}"), false).lines() {
                        let _ = writeln!(o, "        {line}");
                    }
                    continue;
                }
                Op::Unary(f, a) => format!("{}.{f}()", self.value(a)),
                _ => continue,
            };
            let _ = writeln!(o, "        let __v{i}: {elem} = {text}");
        }
        for (s, r) in self.suffixes().iter().zip(self.elements()) {
            let _ = writeln!(o, "        __values{s}.add({})", self.value(r));
        }
        let _ = writeln!(o, "    }}");
        let given = |(i, (s, end)): (usize, &(String, Option<&str>))| {
            let mut v = format!("__t0.withValues(__values{s})");
            if self.ragged {
                v = format!("{}.withItems({v})", self.tensors[0]);
            }
            if end.is_some() { format!("{v}.{}", self.reduction(i)) } else { v }
        };
        let _ = writeln!(o, "    return {}", tupled(&self.outs().iter().enumerate().map(given).collect::<Vec<_>>()));
        o.push('}');
        o
    }

    /// The kernel's C declarations, after the file.
    fn externs(&self) -> String {
        let (name, elem, symbol) = (&self.name, &self.elem, &self.symbol);
        let mut params = Vec::new();
        let buffer = |p: &str| format!("{p}a: Ptr<u8>?, {p}b: Ptr<u8>?, {p}o: Int, {p}n: Int, {p}s: Int");
        for i in 0..self.tensors.len() {
            params.push(buffer(&format!("t{i}")));
        }
        params.extend((0..self.scalars.len()).map(|i| format!("x{i}: {elem}")));
        params.extend((0..self.constants.len()).map(|i| format!("k{i}: {elem}")));
        params.extend(self.suffixes().iter().map(|s| buffer(&format!("r{s}"))));
        match self.along {
            Along::Axis(_) => params.push("rows: Int, len: Int, inner: Int".into()),
            Along::Rows => params.push(format!("rows: Int, inner: Int, {}", buffer("f"))),
            Along::All => {}
        }
        format!(
            "\n@Foreign(\"{symbol}_ready\")\nunsafe fun {name}__fusedReady(): Int\n\n@Foreign(\"{symbol}_kernel\")\nunsafe fun {name}__fusedKernel({}): {}\n",
            params.join(", "),
            if self.reaching().is_empty() { "Unit" } else { "Int" }
        )
    }

    /// The `dovy.tensor` graph, in MLIR's generic form.
    fn tensor_dialect(&self) -> String {
        let elem = &self.elem;
        let ty = format!("tensor<?x{elem}>");
        let name = |i: usize| match self.nodes[i].0 {
            Op::Input(t) => format!("%t{t}"),
            Op::Scalar(s) => format!("%x{s}"),
            Op::Constant(k) => format!("%k{k}"),
            _ => format!("%v{i}"),
        };
        let ty_of = |i: usize| match self.nodes[i] {
            (Op::Reduce(..), _) if self.along == Along::All => format!("tensor<{elem}>"),
            (Op::Reduce(..), _) => ty.clone(),
            (_, true) => ty.clone(),
            _ => elem.clone(),
        };
        let mut params: Vec<String> = (0..self.tensors.len()).map(|t| format!("%t{t}: {ty}")).collect();
        params.extend((0..self.scalars.len()).map(|s| format!("%x{s}: {elem}")));
        params.extend((0..self.constants.len()).map(|k| format!("%k{k}: {elem}")));
        let mut o = format!("// `{}` read as a graph of whole-tensor operations.\n", self.name);
        let types: Vec<String> = self.results.iter().map(|r| ty_of(*r)).collect();
        let _ = writeln!(o, "func.func @{}({}) -> {} {{", self.symbol, params.join(", "), tupled(&types));
        for (i, (op, _)) in self.nodes.iter().enumerate() {
            let (opname, args) = match *op {
                Op::Binary(sym, a, b) => {
                    let n = match sym {
                        "+" => "add",
                        "-" => "sub",
                        "*" => "mul",
                        _ => "div",
                    };
                    (n, vec![a, b])
                }
                Op::Unary(f, a) | Op::Reduce(f, a, _) => (f, vec![a]),
                _ => continue,
            };
            let _ = writeln!(
                o,
                "  %v{i} = \"dovy.tensor.{opname}\"({}){} : ({}) -> {}",
                args.iter().map(|a| name(*a)).collect::<Vec<_>>().join(", "),
                match (op, self.along) {
                    (Op::Reduce(_, _, keep), Along::Axis(a)) => format!(" {{axis = {a} : i64, keep = {keep}}}"),
                    _ => String::new(),
                },
                args.iter().map(|a| ty_of(*a)).collect::<Vec<_>>().join(", "),
                ty_of(i)
            );
        }
        let results: Vec<String> = self.results.iter().map(|r| name(*r)).collect();
        let _ = writeln!(o, "  return {} : {}\n}}", results.join(", "), types.join(", "));
        o
    }

    /// The graph lowered to one `linalg.generic` over the elements; when a
    /// result is a `sum` or a `mean`, to one over groups of `lanes()`
    /// elements and one over those left.
    fn linalg(&self) -> String {
        let elem = &self.elem;
        let mem = format!("memref<?x{elem}, strided<[1], offset: ?>>");
        let mut params: Vec<String> = (0..self.tensors.len()).map(|t| format!("%t{t}: {mem}")).collect();
        params.extend((0..self.scalars.len()).map(|s| format!("%x{s}: {elem}")));
        params.extend((0..self.constants.len()).map(|k| format!("%k{k}: {elem}")));
        params.extend(self.suffixes().iter().map(|s| format!("%r{s}: {mem}")));
        match self.along {
            Along::Axis(_) => params.push("%rows: index, %len: index, %inner: index".into()),
            Along::Rows => {
                params.push("%rows: index, %inner: index, %f: memref<?xindex, strided<[1], offset: ?>>".into());
            }
            Along::All => {}
        }
        let far = !self.reaching().is_empty();
        let sums = self.outs().iter().any(|(_, end)| end.is_some());
        let mut o = String::from("#map = affine_map<(d0) -> (d0)>\n");
        if far || sums {
            o.push_str("#one = affine_map<(d0) -> ()>\n");
        }
        if sums {
            o.push_str("#group = affine_map<(d0, d1) -> (d0, d1)>\n#lane = affine_map<(d0, d1) -> (d1)>\n");
            o.push_str("#all = affine_map<(d0, d1) -> ()>\n");
        }
        let gives = if far { " -> i64" } else { "" };
        let _ = writeln!(o, "func.func @{}_kernel({}){gives} {{", self.symbol, params.join(", "));
        if far {
            // Whether an argument was beyond the reach of `sin` and `cos`.
            o.push_str("  %none = arith.constant 0 : i32\n  %far = memref.alloca() : memref<i32>\n");
            o.push_str("  memref.store %none, %far[] : memref<i32>\n");
        }
        let mut called: Vec<String> = Vec::new();
        if sums && self.by_rows() {
            self.rows(&mut o, &mem, &mut called);
        } else if sums {
            self.sums(&mut o, &mem, &mut called);
        } else {
            self.pass(&mut o, Pass { tag: "", mem: &mem, sum: "", group: false }, &mut called);
        }
        if far {
            o.push_str("  %told = memref.load %far[] : memref<i32>\n  %said = arith.extui %told : i32 to i64\n");
            o.push_str("  return %said : i64\n}\n");
        } else {
            o.push_str("  return\n}\n");
        }
        for c in &called {
            let _ = writeln!(o, "func.func private @{c}({elem}) -> {elem}");
        }
        let _ = writeln!(
            o,
            "func.func @{}_ready() -> i64 {{\n  %one = arith.constant 1 : i64\n  return %one : i64\n}}",
            self.symbol
        );
        o
    }

    /// The lanes `tensor` adds in, which a sum in a kernel follows so that
    /// it rounds the same.
    fn lanes(&self) -> usize {
        if self.elem == "f32" && crate::facts::cpu_has("avx512f") { 16 } else { 8 }
    }

    /// The views a pass reads and writes element by element, and the
    /// results it adds up, by name.
    fn views(&self) -> (Vec<String>, Vec<String>) {
        let mut views: Vec<String> = (0..self.tensors.len()).map(|t| format!("t{t}")).collect();
        let mut sums = Vec::new();
        for (s, end) in self.outs() {
            if end.is_some() { &mut sums } else { &mut views }.push(format!("r{s}"));
        }
        (views, sums)
    }

    /// What every loop with sums starts with: the numbers it uses, the
    /// buffers of its views, and a place for `group` sums of each result.
    fn sums_start(&self, o: &mut String, mem: &str, group: usize) {
        let elem = &self.elem;
        for i in 0..group {
            let _ = writeln!(o, "  %c{i} = arith.constant {i} : index");
        }
        let _ = writeln!(o, "  %group = arith.constant {group} : index");
        // `-0.0` plus a value is that value.
        let _ = writeln!(o, "  %start = arith.constant -0.0 : {elem}\n  %zero = arith.constant 0.0 : {elem}");
        let (views, sums) = self.views();
        for v in views.iter().chain(&sums) {
            let _ = writeln!(
                o,
                "  %{v}_b, %{v}_o, %{v}_n, %{v}_s = memref.extract_strided_metadata %{v} : {mem} -> memref<{elem}>, index, index, index"
            );
        }
        for r in &sums {
            let _ = writeln!(o, "  %{r}_g = memref.alloca() : memref<{group}x{elem}>");
            let _ = writeln!(o, "  %{r}_l = memref.alloca() : memref<{elem}>");
        }
    }

    /// The two loops of a function with a `sum()` or a `mean()`.
    fn sums(&self, o: &mut String, mem: &str, called: &mut Vec<String>) {
        self.sums_start(o, mem, self.lanes());
        let _ = writeln!(o, "  %count = memref.dim %t0, %c0 : {mem}");
        self.run(o, mem, Run { from: "%c0", count: "%count", to: "%c0", pairs: false }, called);
    }

    /// The loops of a function whose sums are of rows, as `tensor` adds
    /// along an axis. Rows of single elements are each a run; of items of
    /// several elements, each item is added to the row's own sums.
    fn rows(&self, o: &mut String, mem: &str, called: &mut Vec<String>) {
        let elem = &self.elem;
        self.sums_start(o, mem, 2 * self.lanes());
        let (views, sums) = self.views();
        // Where row `%o` starts, in items, and its items.
        let bounds = if self.along == Along::Rows {
            let list = "memref<?xindex, strided<[1], offset: ?>>";
            format!(
                "  %first = memref.load %f[%o] : {list}\n  %next = arith.addi %o, %c1 : index\n  %end = memref.load %f[%next] : {list}\n  %items = arith.subi %end, %first : index\n"
            )
        } else {
            "  %first = arith.muli %o, %len : index\n  %items = arith.addi %len, %c0 : index\n".into()
        };
        o.push_str("  %single = arith.cmpi eq, %inner, %c1 : index\n  scf.if %single {\n");
        o.push_str("  scf.for %o = %c0 to %rows step %c1 {\n");
        o.push_str(&bounds);
        self.run(o, mem, Run { from: "%first", count: "%items", to: "%o", pairs: true }, called);
        o.push_str("  }\n  } else {\n  scf.for %o = %c0 to %rows step %c1 {\n");
        o.push_str(&bounds);
        o.push_str("  %from = arith.muli %first, %inner : index\n  %row = arith.muli %o, %inner : index\n");
        let items = format!("memref<?x?x{elem}, strided<[?, 1], offset: ?>>");
        for v in &views {
            let _ = writeln!(o, "  %{v}_at = arith.addi %{v}_o, %from : index");
            let _ = writeln!(
                o,
                "  %{v}_i = memref.reinterpret_cast %{v}_b to offset: [%{v}_at], sizes: [%items, %inner], strides: [%inner, 1] : memref<{elem}> to {items}"
            );
        }
        o.push_str("  %some = arith.cmpi ne, %items, %c0 : index\n");
        let _ = writeln!(o, "  %from0 = arith.select %some, %start, %zero : {elem}");
        for r in &sums {
            let _ = writeln!(o, "  %{r}_at = arith.addi %{r}_o, %row : index");
            let _ = writeln!(
                o,
                "  %{r}_i = memref.reinterpret_cast %{r}_b to offset: [%{r}_at], sizes: [%inner], strides: [1] : memref<{elem}> to {mem}"
            );
            let _ = writeln!(o, "  linalg.fill ins(%from0 : {elem}) outs(%{r}_i : {mem})");
        }
        self.pass(o, Pass { tag: "_i", mem: &items, sum: mem, group: true }, called);
        o.push_str("  }\n  }\n");
    }

    /// The sums of one run of elements, as `tensor` adds: each lane of a
    /// group to its own sum (with `pairs`, those of two vectors then added
    /// together), the lanes one after the other, then the elements left.
    fn run(&self, o: &mut String, mem: &str, run: Run, called: &mut Vec<String>) {
        let elem = &self.elem;
        let lanes = self.lanes();
        let group = if run.pairs { 2 * lanes } else { lanes };
        let grouped = format!("memref<?x{group}x{elem}, strided<[{group}, 1], offset: ?>>");
        let in_lanes = format!("memref<{group}x{elem}>");
        let Run { from, count, to, .. } = run;
        let _ = writeln!(o, "  %groups = arith.divui {count}, %group : index");
        o.push_str("  %whole = arith.muli %groups, %group : index\n");
        let _ = writeln!(o, "  %left = arith.subi {count}, %whole : index");
        let (views, sums) = self.views();
        for v in &views {
            let _ = writeln!(o, "  %{v}_from = arith.addi %{v}_o, {from} : index");
            let _ = writeln!(
                o,
                "  %{v}_g = memref.reinterpret_cast %{v}_b to offset: [%{v}_from], sizes: [%groups, {group}], strides: [{group}, 1] : memref<{elem}> to {grouped}"
            );
            let _ = writeln!(o, "  %{v}_at = arith.addi %{v}_from, %whole : index");
            let _ = writeln!(
                o,
                "  %{v}_l = memref.reinterpret_cast %{v}_b to offset: [%{v}_at], sizes: [%left], strides: [1] : memref<{elem}> to {mem}"
            );
        }
        for r in &sums {
            for i in 0..group {
                let _ = writeln!(o, "  memref.store %start, %{r}_g[%c{i}] : {in_lanes}");
            }
        }
        self.pass(o, Pass { tag: "_g", mem: &grouped, sum: &in_lanes, group: true }, called);
        o.push_str("  %some = arith.cmpi ne, %groups, %c0 : index\n");
        for r in &sums {
            for i in 0..group {
                let _ = writeln!(o, "  %{r}_v{i} = memref.load %{r}_g[%c{i}] : {in_lanes}");
            }
            let mut lane = "v";
            if run.pairs {
                for i in 0..lanes {
                    let _ = writeln!(o, "  %{r}_p{i} = arith.addf %{r}_v{i}, %{r}_v{} : {elem}", i + lanes);
                }
                lane = "p";
            }
            for i in 1..lanes {
                let before = if i == 1 { format!("%{r}_{lane}0") } else { format!("%{r}_a{}", i - 1) };
                let _ = writeln!(o, "  %{r}_a{i} = arith.addf {before}, %{r}_{lane}{i} : {elem}");
            }
            let _ = writeln!(o, "  %{r}_a = arith.select %some, %{r}_a{}, %zero : {elem}", lanes - 1);
            let _ = writeln!(o, "  memref.store %{r}_a, %{r}_l[] : memref<{elem}>");
        }
        self.pass(o, Pass { tag: "_l", mem, sum: &format!("memref<{elem}>"), group: false }, called);
        for r in &sums {
            let _ = writeln!(o, "  %{r}_t = memref.load %{r}_l[] : memref<{elem}>");
            let _ = writeln!(o, "  memref.store %{r}_t, %{r}[{to}] : {mem}");
        }
    }

    /// One `linalg.generic` over the elements of `pass`.
    fn pass(&self, o: &mut String, pass: Pass, called: &mut Vec<String>) {
        let elem = &self.elem;
        let n = self.tensors.len();
        let name = |i: usize| match self.nodes[i].0 {
            Op::Input(t) => format!("%e{t}"),
            Op::Scalar(s) => format!("%x{s}"),
            Op::Constant(k) => format!("%k{k}"),
            _ => format!("%v{i}"),
        };
        let tag = pass.tag;
        let outs_of = self.outs();
        let reaching = self.reaching();
        let far = !reaching.is_empty();
        let (same, summed, one) = if pass.group { ("#group", "#lane", "#all") } else { ("#map", "#one", "#one") };
        let mut maps = vec![same; n];
        let mut outs: Vec<String> = Vec::new();
        let mut out_types: Vec<&str> = Vec::new();
        let mut block: Vec<String> = (0..n).map(|t| format!("%e{t}: {elem}")).collect();
        for (s, end) in &outs_of {
            maps.push(if end.is_some() { summed } else { same });
            outs.push(format!("%r{s}{tag}"));
            out_types.push(if end.is_some() { pass.sum } else { pass.mem });
            block.push(format!("%out{s}: {elem}"));
        }
        if far {
            maps.push(one);
            outs.push("%far".into());
            out_types.push("memref<i32>");
            block.push("%f0: i32".into());
        }
        let adds = outs_of.iter().any(|(_, end)| end.is_some());
        let iterators = match (pass.group, far || adds) {
            (true, _) => format!("\"reduction\", \"{}\"", if far { "reduction" } else { "parallel" }),
            (_, true) => "\"reduction\"".into(),
            _ => "\"parallel\"".to_string(),
        };
        let _ =
            writeln!(o, "  linalg.generic {{indexing_maps = [{}], iterator_types = [{iterators}]}}", maps.join(", "));
        let _ = writeln!(
            o,
            "      ins({} : {}) outs({} : {}) {{",
            (0..n).map(|t| format!("%t{t}{tag}")).collect::<Vec<_>>().join(", "),
            vec![pass.mem; n].join(", "),
            outs.join(", "),
            out_types.join(", ")
        );
        let _ = writeln!(o, "  ^bb0({}):", block.join(", "));
        for (i, (op, _)) in self.nodes.iter().enumerate() {
            match *op {
                Op::Binary(sym, a, b) => {
                    let f = match sym {
                        "+" => "arith.addf",
                        "-" => "arith.subf",
                        "*" => "arith.mulf",
                        _ => "arith.divf",
                    };
                    let _ = writeln!(o, "    %v{i} = {f} {}, {} : {elem}", name(a), name(b));
                }
                Op::Unary("neg", a) => {
                    let _ = writeln!(o, "    %v{i} = arith.negf {} : {elem}", name(a));
                }
                Op::Unary("relu", a) => {
                    let _ = writeln!(o, "    %v{i}z = arith.constant 0.0 : {elem}");
                    let _ = writeln!(o, "    %v{i}c = arith.cmpf ogt, {}, %v{i}z : {elem}", name(a));
                    let _ = writeln!(o, "    %v{i} = arith.select %v{i}c, {}, %v{i}z : {elem}", name(a));
                }
                Op::Unary(f @ ("abs" | "sqrt"), a) => {
                    let f = if f == "abs" { "fabs" } else { f };
                    let _ = writeln!(o, "    %v{i} = llvm.intr.{f}({}) : ({elem}) -> {elem}", name(a));
                }
                Op::Unary(f @ ("exp" | "tanh" | "log" | "log1p" | "sin" | "cos"), a) if elem == "f32" => {
                    for line in polynomial(f, &name(a), &format!("v{i}"), true).lines() {
                        let _ = writeln!(o, "    {line}");
                    }
                }
                // The C library's function, as the prelude calls it.
                Op::Unary(f, a) => {
                    let c = if elem == "f32" { format!("{f}f") } else { f.to_string() };
                    let _ = writeln!(o, "    %v{i} = func.call @{c}({}) : ({elem}) -> {elem}", name(a));
                    if !called.contains(&c) {
                        called.push(c);
                    }
                }
                _ => {}
            }
        }
        for (at, i) in reaching.iter().enumerate() {
            let _ = writeln!(o, "    %v{i}_far32 = arith.extui %v{i}_far : i1 to i32");
            let _ = writeln!(o, "    %f{} = arith.ori %f{at}, %v{i}_far32 : i32", at + 1);
        }
        let mut yielded = Vec::new();
        for ((s, end), r) in outs_of.iter().zip(self.elements()) {
            if end.is_some() {
                let _ = writeln!(o, "    %sum{s} = arith.addf %out{s}, {} : {elem}", name(r));
                yielded.push(format!("%sum{s}"));
            } else {
                yielded.push(name(r));
            }
        }
        let mut types = vec![elem.as_str(); yielded.len()];
        if far {
            yielded.push(format!("%f{}", reaching.len()));
            types.push("i32");
        }
        let _ = writeln!(o, "    linalg.yield {} : {}\n  }}", yielded.join(", "), types.join(", "));
    }
}

/// A run of elements a kernel adds up: where it starts and its elements,
/// where its sum goes, and whether two vectors are added to at a time, as
/// `tensor` does along an axis.
struct Run<'a> {
    from: &'a str,
    count: &'a str,
    to: &'a str,
    pairs: bool,
}

/// What a `linalg.generic` of a kernel goes over: the views named with
/// `tag`, of type `mem`, those its sums are in, of type `sum`, and whether
/// by groups of lanes.
struct Pass<'a> {
    tag: &'a str,
    mem: &'a str,
    sum: &'a str,
    group: bool,
}

/// A kernel for the driver: its symbol (the C functions are
/// `{symbol}_kernel` and `{symbol}_ready`), its `dovy.tensor` graph and its
/// lowering to `linalg`.
pub struct Kernel {
    pub symbol: String,
    pub tensor: String,
    pub linalg: String,
}

/// The kernels of the `@Fused` functions of `files` that are well formed.
pub fn kernels(files: &[Parse]) -> Vec<Kernel> {
    let mut out = Vec::new();
    for p in files {
        if !p.text().contains("@Fused") {
            continue;
        }
        for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL && fused(n)) {
            if let Ok(g) = graph(&f) {
                out.push(Kernel { symbol: g.symbol.clone(), tensor: g.tensor_dialect(), linalg: g.linalg() });
            }
        }
    }
    out
}

/// The body that calls `__f{k}`, padded to the bytes of `body` (its line
/// breaks kept) so that every position after it stays where it was; a
/// body shorter than the call moves them.
fn padded(call: String, body: &str) -> String {
    if call.len() > body.len() {
        return call;
    }
    let mut out = call.clone();
    out.extend(body.as_bytes()[call.len()..].iter().map(|b| if *b == b'\n' { '\n' } else { ' ' }));
    out
}

/// `files` with their `@Fused` functions rewritten, and the errors of
/// those that cannot be; `None` when no file has one. Each function's
/// body becomes a call to `__f{k}`, written after the file with the
/// function's parameters and result: the kernel, else the loop.
pub(crate) fn with_kernels(files: &[Parse]) -> Option<(Vec<Parse>, Vec<(usize, Fail)>)> {
    if !files.iter().any(|p| p.text().contains("@Fused")) {
        return None;
    }
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for (i, p) in files.iter().enumerate() {
        let mut edits: Vec<(TextRange, String)> = Vec::new();
        let mut extra = String::new();
        for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL && fused(n)) {
            match graph(&f) {
                Ok(g) => {
                    let text_of = |kind| f.children().find(|c| c.kind() == kind).map(|c| c.text().to_string());
                    if let (Some(body), Some(params), Some(ret)) = (
                        f.children().find(|c| c.kind() == SyntaxKind::FUN_BODY),
                        text_of(SyntaxKind::PARAM_LIST),
                        text_of(SyntaxKind::RET_TYPE),
                    ) {
                        let k = edits.len();
                        let call = format!("= __f{k}({})", g.params.join(", "));
                        edits.push((body.text_range(), padded(call, &body.text().to_string())));
                        let _ = write!(extra, "\nfun __f{k}{params}{ret} {}\n", g.body());
                        extra.push_str(&g.externs());
                    }
                }
                Err(e) => errors.push((i, e)),
            }
        }
        if edits.is_empty() {
            out.push(p.clone());
            continue;
        }
        out.push(p.edited(&edits, &extra));
    }
    Some((out, errors))
}
