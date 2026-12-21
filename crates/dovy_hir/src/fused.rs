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
//! The compiler written in Dovy does the same in `compiler/src/hir/fused.dovy`.

use dovy_syntax::{Parse, SyntaxKind, SyntaxNode, TextRange};
use std::collections::HashMap;
use std::fmt::Write;

type Fail = (TextRange, String);

/// The element functions a `@Fused` function may call, as methods.
const UNARY: [&str; 10] = ["exp", "log", "log1p", "tanh", "sqrt", "sin", "cos", "abs", "relu", "neg"];

const ELEMENTWISE: &str = "a @Fused function computes element by element: `let`s and one result, made of \
     parameters, number literals, `+`, `-`, `*`, `/`, a leading `-`, and the methods exp, log, log1p, tanh, sqrt, sin, \
     cos, abs, relu and neg";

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
    result: usize,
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
                let a = self.expr(&inner)?;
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
                let a = self.expr(&kids[0])?;
                let b = self.expr(&kids[1])?;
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
                        let a = self.expr(&recv)?;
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

fn graph(f: &SyntaxNode) -> Result<Graph, Fail> {
    use SyntaxKind::*;
    let at = f.children().find(|c| c.kind() == NAME).map(|n| n.text_range()).unwrap_or(f.text_range());
    let name = name_of(f);
    let ret = f.children().find(|c| c.kind() == RET_TYPE).map(|r| squeezed(&r.text().to_string())).unwrap_or_default();
    let elem = match ret.as_str() {
        "Tensor<f32>" => "f32",
        "Tensor<f64>" => "f64",
        _ => return Err((at, "a @Fused function returns a `Tensor<f32>` or a `Tensor<f64>`".into())),
    };
    let mut reader = Reader { elem: elem.into(), names: HashMap::new(), constants: Vec::new(), nodes: Vec::new() };
    let (mut tensors, mut scalars, mut params) = (Vec::new(), Vec::new(), Vec::new());
    let list = f.children().find(|c| c.kind() == PARAM_LIST);
    for p in list.iter().flat_map(|l| l.children().filter(|p| p.kind() == PARAM).collect::<Vec<_>>()) {
        let pname = p.children().find(|c| c.kind() == NAME).map(|n| n.text().to_string().trim().to_string());
        let ty = p.children().find(|c| c.kind() == PATH_TYPE).map(|t| squeezed(&t.text().to_string()));
        let (Some(pname), Some(ty)) = (pname, ty) else {
            return Err((
                p.text_range(),
                format!("a parameter of a @Fused function is a `Tensor<{elem}>` or an `{elem}`"),
            ));
        };
        let id = if ty == format!("Tensor<{elem}>") {
            tensors.push(pname.clone());
            reader.push(Op::Input(tensors.len() - 1), true)
        } else if ty == elem {
            scalars.push(pname.clone());
            reader.push(Op::Scalar(scalars.len() - 1), false)
        } else {
            return Err((
                p.text_range(),
                format!("a parameter of a @Fused function is a `Tensor<{elem}>` or an `{elem}`"),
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
    let result = match body.children().next() {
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
                        result = Some(reader.expr(&e)?);
                    }
                    _ => return Err((st.text_range(), ELEMENTWISE.into())),
                }
            }
            result.ok_or((at, ELEMENTWISE.to_string()))?
        }
        Some(e) => reader.expr(&e)?,
        None => return Err((at, ELEMENTWISE.into())),
    };
    if !reader.nodes[result].1 {
        return Err((at, "a @Fused function returns a tensor computed from its tensors".into()));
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
        result,
    })
}

impl Graph {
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
            let _ = writeln!(o, "    let __t{i} = {t}.contiguous()");
        }
        for i in 1..self.tensors.len() {
            let _ = writeln!(o, "    if __t{i}.shape != __t0.shape {{");
            let _ = writeln!(o, "        fail(\"`{name}` is @Fused: its tensors have one shape\")");
            let _ = writeln!(o, "    }}");
        }
        let _ = writeln!(o, "    let __n = __t0.count");
        for (k, c) in self.constants.iter().enumerate() {
            let _ = writeln!(o, "    let __k{k}: {elem} = {c}");
        }
        let _ = writeln!(o, "    if __n > 0 and unsafe {{ {name}__fusedReady() }} == 1 {{");
        let _ = writeln!(o, "        let __out = __t0.zerosLike()");
        let _ = writeln!(o, "        unsafe {{");
        let mut args = Vec::new();
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "            let __p{i} = __bufferHold(__t{i}.storage)");
            args.push(format!("__p{i}, __p{i}, __t{i}.storageStart, __n, 1"));
        }
        args.extend(self.scalars.iter().cloned());
        args.extend((0..self.constants.len()).map(|k| format!("__k{k}")));
        let _ = writeln!(o, "            let __po = __bufferHold(__out.storage)");
        args.push("__po, __po, __out.storageStart, __n, 1".into());
        let _ = writeln!(o, "            {name}__fusedKernel({})", args.join(", "));
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "            __bufferRelease(__p{i})");
        }
        let _ = writeln!(o, "            __bufferRelease(__po)");
        let _ = writeln!(o, "        }}");
        let _ = writeln!(o, "        return __out");
        let _ = writeln!(o, "    }}");
        for i in 0..self.tensors.len() {
            let _ = writeln!(o, "    let __s{i} = __t{i}.storage");
            let _ = writeln!(o, "    let __o{i} = __t{i}.storageStart");
        }
        let _ = writeln!(o, "    var __values: List<{elem}> = []");
        let _ = writeln!(o, "    __values.reserve(__n)");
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
                Op::Unary(f, a) => format!("{}.{f}()", self.value(a)),
                _ => continue,
            };
            let _ = writeln!(o, "        let __v{i}: {elem} = {text}");
        }
        let _ = writeln!(o, "        __values.add({})", self.value(self.result));
        let _ = writeln!(o, "    }}");
        let _ = writeln!(o, "    return __t0.withValues(__values)");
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
        params.push(buffer("r"));
        format!(
            "\n@Foreign(\"{symbol}_ready\")\nunsafe fun {name}__fusedReady(): Int\n\n@Foreign(\"{symbol}_kernel\")\nunsafe fun {name}__fusedKernel({}): Unit\n",
            params.join(", ")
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
        let ty_of = |i: usize| if self.nodes[i].1 { ty.clone() } else { elem.clone() };
        let mut params: Vec<String> = (0..self.tensors.len()).map(|t| format!("%t{t}: {ty}")).collect();
        params.extend((0..self.scalars.len()).map(|s| format!("%x{s}: {elem}")));
        params.extend((0..self.constants.len()).map(|k| format!("%k{k}: {elem}")));
        let mut o = format!("// `{}` read as a graph of whole-tensor operations.\n", self.name);
        let _ = writeln!(o, "func.func @{}({}) -> {ty} {{", self.symbol, params.join(", "));
        for (i, (op, tensor)) in self.nodes.iter().enumerate() {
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
                Op::Unary(f, a) => (f, vec![a]),
                _ => continue,
            };
            let rty = if *tensor { ty.clone() } else { elem.clone() };
            let _ = writeln!(
                o,
                "  %v{i} = \"dovy.tensor.{opname}\"({}) : ({}) -> {rty}",
                args.iter().map(|a| name(*a)).collect::<Vec<_>>().join(", "),
                args.iter().map(|a| ty_of(*a)).collect::<Vec<_>>().join(", ")
            );
        }
        let _ = writeln!(o, "  return {} : {ty}\n}}", name(self.result));
        o
    }

    /// The graph lowered to one `linalg.generic` over the elements.
    fn linalg(&self) -> String {
        let elem = &self.elem;
        let mem = format!("memref<?x{elem}, strided<[1], offset: ?>>");
        let n = self.tensors.len();
        let name = |i: usize| match self.nodes[i].0 {
            Op::Input(t) => format!("%e{t}"),
            Op::Scalar(s) => format!("%x{s}"),
            Op::Constant(k) => format!("%k{k}"),
            _ => format!("%v{i}"),
        };
        let mut params: Vec<String> = (0..n).map(|t| format!("%t{t}: {mem}")).collect();
        params.extend((0..self.scalars.len()).map(|s| format!("%x{s}: {elem}")));
        params.extend((0..self.constants.len()).map(|k| format!("%k{k}: {elem}")));
        params.push(format!("%r: {mem}"));
        let mut o = String::from("#map = affine_map<(d0) -> (d0)>\n");
        let _ = writeln!(o, "func.func @{}_kernel({}) {{", self.symbol, params.join(", "));
        let _ = writeln!(
            o,
            "  linalg.generic {{indexing_maps = [{}], iterator_types = [\"parallel\"]}}",
            vec!["#map"; n + 1].join(", ")
        );
        let _ = writeln!(
            o,
            "      ins({} : {}) outs(%r : {mem}) {{",
            (0..n).map(|t| format!("%t{t}")).collect::<Vec<_>>().join(", "),
            vec![mem.as_str(); n].join(", ")
        );
        let block: Vec<String> = (0..n).map(|t| format!("%e{t}: {elem}")).collect();
        let _ = writeln!(o, "  ^bb0({}, %out: {elem}):", block.join(", "));
        let mut called: Vec<String> = Vec::new();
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
        let _ = writeln!(o, "    linalg.yield {} : {elem}\n  }}\n  return\n}}", name(self.result));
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
        if !p.syntax().text().to_string().contains("@Fused") {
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
    if !files.iter().any(|p| p.syntax().text().to_string().contains("@Fused")) {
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
        let mut text = p.syntax().text().to_string();
        for (range, with) in edits.iter().rev() {
            text.replace_range(usize::from(range.start())..usize::from(range.end()), with);
        }
        text.push_str(&extra);
        let full = dovy_syntax::parse(&text);
        out.push(if full.errors().is_empty() { full } else { dovy_syntax::parse_snippet(&text) });
    }
    Some((out, errors))
}
