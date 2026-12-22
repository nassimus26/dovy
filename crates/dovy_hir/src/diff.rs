// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reverse-mode automatic differentiation as a source transformation
//! (chapter 27.8), for `@Differentiable` functions of `f64` or `f32`
//! parameters, or tensors of them, whose bodies are `let`s and a `return`
//! of arithmetic (`+ - * /`, unary `-`, `@`), `if` expressions on
//! scalars, the elementary functions of `math.diff`, the tensor methods
//! `sum`, `mean`, `max` and `min` (along an axis too), `softmax`, `item`, `relu`, `exp`, `log`, `tanh`, `sqrt`, `neg`,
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

mod forward;
mod values;

/// The type of a parameter or a result: `f64` or `f32`, or a `Tensor`
/// of them.
#[derive(Clone, PartialEq)]
struct Ty {
    elem: String,
    tensor: bool,
    /// A tensor on a mesh of devices (29.10): `ShardedTensor` or
    /// `PerDevice`, of `f32`.
    mesh: Option<&'static str>,
    /// A `List<Tensor<f64>>` or `List<Tensor<f32>>`: its gradient is a
    /// list of tensors of the same length (`tensor` is false).
    list: bool,
}

impl Ty {
    fn parse(text: &str) -> Option<Ty> {
        let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let t = t.trim_start_matches(':');
        if matches!(t, "f64" | "f32" | "Int" | "Mesh") {
            return Some(Ty { elem: t.to_string(), tensor: false, mesh: None, list: false });
        }
        for kind in MESH_TYPES {
            if t == kind {
                return Some(Ty { elem: "f32".into(), tensor: true, mesh: Some(kind), list: false });
            }
        }
        if let Some(items) = t.strip_prefix("List<").and_then(|r| r.strip_suffix('>')) {
            let inner = items.strip_prefix("Tensor<")?.strip_suffix('>')?;
            return matches!(inner, "f64" | "f32").then(|| Ty {
                elem: inner.to_string(),
                tensor: false,
                mesh: None,
                list: true,
            });
        }
        let inner = t.strip_prefix("Tensor<")?.strip_suffix('>')?;
        matches!(inner, "f64" | "f32").then(|| Ty { elem: inner.to_string(), tensor: true, mesh: None, list: false })
    }

    fn text(&self) -> String {
        match self.mesh {
            Some(kind) => kind.to_string(),
            None if self.list => format!("List<Tensor<{}>>", self.elem),
            None if self.tensor => format!("Tensor<{}>", self.elem),
            None => self.elem.clone(),
        }
    }

    /// An `Int` parameter: a constant of the computation, with no
    /// gradient (a stride, a padding, a count); and a `Mesh`, which only
    /// names the devices.
    fn constant(&self) -> bool {
        matches!(self.elem.as_str(), "Int" | "Mesh")
    }

    /// A value type, standing for a function's value parameter where
    /// `grad(f)` is called (see `values`).
    fn is_value(&self) -> bool {
        !self.tensor && !self.list && !matches!(self.elem.as_str(), "f64" | "f32" | "Int" | "Mesh")
    }
}

const SHARDED: &str = "ShardedTensor";
const PER_DEVICE: &str = "PerDevice";
const MESH_TYPES: [&str; 2] = [SHARDED, PER_DEVICE];

/// The type of the gradients of `params`: the type of the one that has
/// a gradient, or a tuple of them.
fn grads_type(params: &[Ty]) -> String {
    let diff: Vec<String> = params.iter().filter(|t| !t.constant()).map(Ty::text).collect();
    if diff.len() == 1 { diff[0].clone() } else { format!("({})", diff.join(", ")) }
}

/// What a differentiable function looks like from outside.
struct Signature {
    params: Vec<Ty>,
    ret: Ty,
    /// Marked `@Checkpoint`: a call to it keeps only its result, and the
    /// backward pass runs it again for its pullback (27.8).
    checkpoint: bool,
}

/// The `@Differentiable` functions of all files, and those a
/// `@Derivative(of = f)` gives the derivative of, by name.
///
/// A function another package names the same (`softplus` in a program
/// and in `ml`) never takes the place of the one a `@Derivative` is
/// written beside, or of a `@Differentiable` one.
fn signatures(files: &[dovy_syntax::Parse]) -> HashMap<String, Signature> {
    let mut out = HashMap::new();
    let mut rank: HashMap<String, u8> = HashMap::new();
    let supplied: Vec<(String, usize)> =
        files.iter().enumerate().flat_map(|(i, p)| custom(p).into_iter().map(move |(of, _)| (of, i))).collect();
    for (i, p) in files.iter().enumerate() {
        for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL) {
            let Some(name) = name_of(&f) else { continue };
            let own = differentiable(&f) || supplied.iter().any(|(n, j)| *n == name && *j == i);
            if !own && !supplied.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let r = if own { 2 } else { 1 };
            if rank.get(&name).is_some_and(|&old| old > r) {
                continue;
            }
            let params: Option<Vec<Ty>> = params_of(&f).iter().map(|(_, t)| Ty::parse(t)).collect();
            let (Some(params), Some(ret)) = (params, Ty::parse(&ret_of(&f))) else { continue };
            rank.insert(name.clone(), r);
            out.insert(name, Signature { params, ret, checkpoint: checkpointed(&f) });
        }
    }
    out
}

/// Whether a file differentiates anything: its functions, by name, come
/// before those of files that do not, where two share a name.
fn differentiates(p: &dovy_syntax::Parse) -> bool {
    let text = p.syntax().text().to_string();
    text.contains("@Differentiable") || text.contains("@Derivative")
}

/// `@MemoryBudget(bytes = n)` or `@MemoryBudget(n)`: the expression `n`.
fn memory_budget(f: &SyntaxNode) -> Option<String> {
    let a = f.children().filter(|a| a.kind() == SyntaxKind::ANNOTATION).find(|a| {
        let text = a.text().to_string();
        let text = text.trim();
        text == "@MemoryBudget" || text.starts_with("@MemoryBudget(")
    })?;
    let text = a.text().to_string();
    let inner =
        text.trim().strip_prefix("@MemoryBudget")?.trim().strip_prefix('(')?.strip_suffix(')')?.trim().to_string();
    let inner = inner.strip_prefix("bytes").map(|r| r.trim_start()).and_then(|r| r.strip_prefix('=')).unwrap_or(&inner);
    let inner = inner.trim();
    (!inner.is_empty()).then(|| inner.to_string())
}

/// Marked `@Checkpoint`.
fn checkpointed(f: &SyntaxNode) -> bool {
    f.children().filter(|a| a.kind() == SyntaxKind::ANNOTATION).any(|a| a.text().to_string().trim() == "@Checkpoint")
}

pub(crate) fn differentiable(f: &SyntaxNode) -> bool {
    f.children()
        .filter(|a| a.kind() == SyntaxKind::ANNOTATION)
        .any(|a| a.text().to_string().trim() == "@Differentiable")
}

/// `@Derivative(of = f) fun g(...)`: the functions `g` of a file, with
/// the name of the `f` each gives the derivative of.
fn custom(p: &dovy_syntax::Parse) -> Vec<(String, SyntaxNode)> {
    let mut out = Vec::new();
    for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL) {
        for a in f.children().filter(|a| a.kind() == SyntaxKind::ANNOTATION) {
            let text: String = a.text().to_string().chars().filter(|c| !c.is_whitespace()).collect();
            if let Some(of) = text.strip_prefix("@Derivative(of=").and_then(|t| t.strip_suffix(')')) {
                out.push((of.to_string(), f.clone()));
            }
        }
    }
    out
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
    /// A tensor on a mesh: `ShardedTensor` or `PerDevice`.
    mesh: Option<&'static str>,
    /// A `List<Tensor>` parameter: read by index, looped over, or passed
    /// whole to another @Differentiable function.
    list: bool,
}

impl Operand {
    fn var(text: String, tensor: bool) -> Operand {
        Operand { text, var: true, tensor, mesh: None, list: false }
    }

    fn constant(text: String, tensor: bool) -> Operand {
        Operand { text, var: false, tensor, mesh: None, list: false }
    }

    fn text(&self) -> &str {
        &self.text
    }
}

struct Writer<'a> {
    sigs: &'a HashMap<String, Signature>,
    /// Every top-level function, and whether it returns a tensor: a call
    /// whose arguments are constants is a constant.
    returns: &'a HashMap<String, bool>,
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
    /// The function's `var`s.
    mutable: std::collections::HashSet<String>,
    /// Inside a loop: each temporary is also added to a list, read back
    /// by the pullback's loop.
    frame: Option<Frame>,
    /// The variables that are tensors on a mesh, whose adjoints are too.
    meshes: std::collections::HashSet<String>,
    /// The `Mesh` parameters.
    mesh_params: std::collections::HashSet<String>,
    /// The `List<Tensor>` parameters, whose adjoints are lists too.
    lists: std::collections::HashSet<String>,
    /// In a loop's body: its `var` that a `break` sets, and the one a
    /// `continue` inside a branch sets for the rest of the iteration.
    jumps: (Option<String>, Option<String>),
    /// Inside an `if`: for each kind of tensor on a mesh, a value of it
    /// from before the `if`, which the temporaries of that kind its
    /// branches compute hold until they are assigned.
    seeds: Vec<(&'static str, String)>,
    /// `@MemoryBudget(bytes)`: the bytes the forward pass may keep for
    /// the backward pass in the pullbacks of the calls it makes.
    budget: Option<String>,
    /// The functions of this package that have `__vjpSized`, which also
    /// gives the bytes its pullback keeps.
    sizable: &'a std::collections::HashSet<String>,
    /// The function's name, and the calls under its budget so far.
    name: String,
    sites: usize,
    /// A tensor parameter: the value a tensor temporary of a branch holds
    /// until its branch assigns it (any tensor of the element type does).
    placeholder: Option<String>,
    /// The calls to differentiable functions whose pullbacks are kept.
    calls: Vec<Call>,
}

/// A call to a differentiable function whose pullback is kept: its
/// number (`__tN`, `__pbN`, `__gN`), the function, its result's type,
/// and the positions of its differentiable parameters with their types
/// and the zeros a branch's pullback gives until the branch runs.
struct Call {
    n: usize,
    path: String,
    ret: String,
    positions: Vec<usize>,
    tys: Vec<Ty>,
    zeros: Vec<String>,
}

/// What the body of a loop computed, iteration by iteration.
#[derive(Default)]
struct Frame {
    /// The lists' names and their elements' types.
    lists: Vec<(String, String)>,
    /// Values the pullback reads back from their list, and whether each
    /// has an adjoint that is a tensor (None: no adjoint).
    values: Vec<(String, Option<bool>)>,
}

type Fail = (TextRange, String);

/// The tensor methods that are differentiated, for the error that names them.
const TENSOR_METHODS: &str = "sum, mean, max, min, softmax, item, relu, exp, log, log1p, tanh, sqrt, neg, erf, abs, sin, \
     cos, asinh, gelu, \
     geluExact, clamp, atLeast, atMost, maximum, minimum, masked, unmasked, matmul, reshaped, transposed, slice, contiguous, row, rows, \
     concatenated, at, picked, rowsAdded, rowsReplaced, placedAt, replacedAt, addedRows and placedPicks";

/// The functions of `tensor` that make a tensor from constants.
const TENSOR_MAKERS: [&str; 11] =
    ["zeros", "ones", "full", "eye", "tensor", "vector", "matrix", "scalar", "arange", "randn", "uniform"];

/// Tensor methods that give a mask, which has no gradient.
const MASKS: [&str; 7] = ["greater", "less", "above", "below", "sign", "step", "inside"];

/// The elementary functions of a scalar that are differentiated, as
/// methods (`x.erf()`) or through `math.diff` (`diff.erf(x)`).
const SCALAR_FUNCTIONS: [&str; 10] = ["exp", "log", "sqrt", "tanh", "erf", "abs", "sin", "cos", "asinh", "log1p"];

/// The adjoint a scalar function `name` gives its operand `x`, from its
/// result `r` and the result's adjoint `dr`.
fn scalar_slope(name: &str, x: &str, r: &str, dr: &str) -> String {
    match name {
        "exp" => format!("{dr} * {r}"),
        "log" => format!("{dr} / {x}"),
        "sqrt" => format!("{dr} * 0.5 / {r}"),
        "tanh" => format!("{dr} * (1.0 - {r} * {r})"),
        "erf" => format!("{dr} * 1.1283791670955126 * (0.0 - {x} * {x}).exp()"),
        "abs" => format!("{dr} * (if {x} > 0.0 {{ 1.0 }} else if {x} < 0.0 {{ -1.0 }} else {{ 0.0 }})"),
        "sin" => format!("{dr} * {x}.cos()"),
        "asinh" => format!("{dr} / (1.0 + {x} * {x}).sqrt()"),
        "log1p" => format!("{dr} / (1.0 + {x})"),
        _ => format!("(0.0 - {dr}) * {x}.sin()"),
    }
}

const LIST_USE: &str = "a `List<Tensor>` in a @Differentiable function is read by index (`xs[i]`), looped over \
     (`for x in xs`), or passed whole to another @Differentiable function";

const SCALAR_BRANCHES: &str = "a tensor in an `if` of a @Differentiable function needs a tensor parameter, and a tensor on a mesh a value of its kind named in the `if` and made before it, yet";

impl Writer<'_> {
    fn temp(&mut self, value: String, tensor: bool, at: TextRange) -> Result<Operand, Fail> {
        self.temp_on(value, tensor, None, at)
    }

    /// A temporary, on a mesh when `mesh` names its type.
    fn temp_on(
        &mut self,
        value: String,
        tensor: bool,
        mesh: Option<&'static str>,
        at: TextRange,
    ) -> Result<Operand, Fail> {
        if tensor && self.depth > 0 && !self.can_hold(tensor, mesh) {
            return Err((at, SCALAR_BRANCHES.into()));
        }
        self.next += 1;
        let t = format!("__t{}", self.next);
        if mesh.is_some() {
            self.meshes.insert(t.clone());
        }
        if self.frame.is_some() && self.depth == 0 {
            let ty = mesh.map_or_else(|| self.ty(tensor), str::to_string);
            self.forward.push(format!("let {t} = {value}"));
            self.record(&t, ty, Some(tensor));
            return Ok(Operand { mesh, ..Operand::var(t, tensor) });
        }
        let ty = mesh.map_or_else(|| self.ty(tensor), str::to_string);
        let initial = self.initial_on(tensor, mesh);
        self.bind(&t, &ty, &initial, value);
        if self.frame.is_none() {
            self.vars.push((t.clone(), tensor));
        }
        Ok(Operand { mesh, ..Operand::var(t, tensor) })
    }

    /// Whether a temporary of a branch can be declared before it: a
    /// tensor needs a tensor parameter, a tensor on a mesh a value of its
    /// kind from before the `if`.
    fn can_hold(&self, tensor: bool, mesh: Option<&'static str>) -> bool {
        match mesh {
            Some(kind) => self.seeds.iter().any(|(k, _)| *k == kind),
            None => !tensor || self.placeholder.is_some(),
        }
    }

    /// What a temporary declared before the forward pass starts as, on a
    /// mesh when `mesh` names its kind.
    fn initial_on(&self, tensor: bool, mesh: Option<&'static str>) -> String {
        match mesh {
            Some(kind) => self.seeds.iter().find(|(k, _)| *k == kind).map(|(_, v)| v.clone()).unwrap_or_default(),
            None => self.initial(tensor),
        }
    }

    /// At the outermost `if`: the first value of each kind of tensor on a
    /// mesh that its branches name, as it is before it.
    fn seed(&mut self, nodes: &[SyntaxNode]) {
        if self.depth > 0 {
            return;
        }
        self.seeds.clear();
        for n in nodes {
            for p in n.descendants().filter(|d| d.kind() == SyntaxKind::PATH_EXPR) {
                let Some(o) = self.locals.get(p.text().to_string().trim()) else { continue };
                if let Some(kind) = o.mesh
                    && !self.seeds.iter().any(|(k, _)| *k == kind)
                {
                    self.seeds.push((kind, o.text().to_string()));
                }
            }
        }
    }

    /// After the outermost `if`, outside a loop: the declarations of its
    /// temporaries on a mesh go right before it, after their seeds.
    fn place_seeded(&mut self, marks: (usize, usize)) {
        if self.depth > 0 || self.seeds.is_empty() {
            return;
        }
        let mut moved = Vec::new();
        let mut i = marks.0;
        while i < self.hoisted.len() {
            let d = &self.hoisted[i];
            if MESH_TYPES.iter().any(|k| d.contains(&format!(": {k} = "))) {
                moved.push(self.hoisted.remove(i));
            } else {
                i += 1;
            }
        }
        let at = marks.1.min(self.forward.len());
        self.forward.splice(at..at, moved);
        self.seeds.clear();
    }

    /// What a temporary declared before the forward pass starts as.
    fn initial(&self, tensor: bool) -> String {
        match (&self.placeholder, tensor) {
            (Some(p), true) => p.clone(),
            _ => "0.0".into(),
        }
    }

    /// The type of an operand's value.
    fn ty_of(&self, o: &Operand) -> String {
        o.mesh.map_or_else(|| self.ty(o.tensor), str::to_string)
    }

    /// A variable like `o`, a tensor on a mesh if `o` is.
    fn var_like(&mut self, name: String, o: &Operand) -> Operand {
        if o.mesh.is_some() {
            self.meshes.insert(name.clone());
        }
        Operand { mesh: o.mesh, ..Operand::var(name, o.tensor) }
    }

    fn ty(&self, tensor: bool) -> String {
        if tensor { format!("Tensor<{}>", self.elem) } else { self.elem.clone() }
    }

    /// Inside a loop: `name`'s value of each iteration is kept in a list.
    fn record(&mut self, name: &str, ty: String, adjoint: Option<bool>) {
        let list = format!("__l{}", name.trim_start_matches("__"));
        self.forward.push(format!("{list}.add({name})"));
        if let Some(f) = &mut self.frame {
            f.lists.push((list, ty));
            f.values.push((name.to_string(), adjoint));
        }
    }

    fn zero(&self, v: &str, tensor: bool) -> String {
        if self.lists.contains(v) {
            format!("var {} = {v}.map {{ it.zerosView() }}", Self::adj(v))
        } else if self.meshes.contains(v) {
            format!("var {} = {v}.zerosLike().must()", Self::adj(v))
        } else if tensor {
            format!("var {} = {v}.zerosView()", Self::adj(v))
        } else {
            format!("var {}: {} = 0.0", Self::adj(v), self.elem)
        }
    }

    /// A statement of the body: `let`, `var`, an assignment, a `for`
    /// loop, or `return`, whose value it gives.
    fn statement(&mut self, st: &SyntaxNode) -> Result<Option<Operand>, Fail> {
        use SyntaxKind::*;
        let only = "a @Differentiable function can only hold `let`s, `var`s, assignments, `if`s, `for` and `while` loops and a `return` yet";
        match st.kind() {
            LOCAL_DECL => {
                let bind = st.children().find(|c| c.kind() == BIND_PAT);
                let value = st.children().filter(|c| c.kind() != BIND_PAT && c.kind() != PATH_TYPE).last();
                let (Some(bind), Some(value)) = (bind, value) else {
                    return Err((st.text_range(), "a @Differentiable function can only `let name = value`".into()));
                };
                let name = bind.text().to_string().trim().to_string();
                let op = self.expr(&value)?;
                if st.text().to_string().trim_start().starts_with("var") {
                    self.mutable.insert(name.clone());
                }
                self.locals.insert(name, op);
                Ok(None)
            }
            ASSIGN_STMT => {
                let mut kids = st.children();
                let (Some(target), Some(value)) = (kids.next(), kids.next()) else {
                    return Err((st.text_range(), only.into()));
                };
                let name = target.text().to_string().trim().to_string();
                if target.kind() != PATH_EXPR || !self.mutable.contains(&name) {
                    return Err((target.text_range(), format!("`{name}` is not a `var` of this function")));
                }
                let op = st
                    .children_with_tokens()
                    .filter_map(|t| t.into_token())
                    .find(|t| !t.kind().is_trivia())
                    .map(|t| t.kind());
                let v = self.expr(&value)?;
                let sym = match op {
                    Some(EQ) => {
                        self.locals.insert(name, v);
                        return Ok(None);
                    }
                    Some(PLUS_EQ) => "+",
                    Some(MINUS_EQ) => "-",
                    Some(STAR_EQ) => "*",
                    Some(SLASH_EQ) => "/",
                    _ => return Err((st.text_range(), "this assignment is not differentiated".into())),
                };
                let old = self.locals[&name].clone();
                let r = self.binary(&old, &v, sym, st.text_range())?;
                self.locals.insert(name, r);
                Ok(None)
            }
            FOR_STMT | WHILE_STMT => {
                self.repeat(st)?;
                Ok(None)
            }
            EXPR_STMT => match st.children().next() {
                Some(r) if r.kind() == RETURN_EXPR => {
                    if self.frame.is_some() {
                        return Err((r.text_range(), "a `return` inside a loop of a @Differentiable function".into()));
                    }
                    let Some(v) = r.children().next() else {
                        return Err((r.text_range(), "`return` needs a value".into()));
                    };
                    Ok(Some(self.expr(&v)?))
                }
                Some(e) if e.kind() == IF_EXPR => {
                    self.branch_statement(&e)?;
                    Ok(None)
                }
                _ => Err((st.text_range(), only.into())),
            },
            _ => Err((st.text_range(), only.into())),
        }
    }

    /// `if cond { ... } else { ... }` as a statement (27.8): each branch
    /// may declare `let`s, assign the function's `var`s and hold `if`s of
    /// its own, and the `else` may be left out or be another `if`. Each
    /// `var` assigned in a branch takes the value the branch taken gave it,
    /// and the pullback goes back through that branch only.
    fn branch_statement(&mut self, e: &SyntaxNode) -> Result<(), Fail> {
        use SyntaxKind::*;
        let mut kids = e.children();
        let (Some(cond), Some(then)) = (kids.next(), kids.next()) else {
            return Err((e.text_range(), "an `if` without a condition and a block".into()));
        };
        let other = match e.children().find(|c| c.kind() == ELSE_BRANCH).and_then(|b| b.children().next()) {
            Some(o) if o.kind() == IF_EXPR => Part::Elif(o),
            Some(o) => Part::Block(o),
            None => Part::Nothing,
        };
        self.branches(e.text_range(), &cond, Part::Block(then), other, None)
    }

    /// The rest of a loop's body from `stmts`: a `break` or `continue`
    /// alone in an `if` makes the statements after it the `else` of that
    /// `if`; `break` also sets `stop`, the loop's `var` that ends it.
    fn body_rest(&mut self, stmts: &[SyntaxNode], stop: Option<&str>) -> Result<(), Fail> {
        use SyntaxKind::*;
        for (i, s) in stmts.iter().enumerate() {
            if let Some((cond, word)) = guard(s) {
                let then = match (word, &self.jumps.1) {
                    ("break", _) => Part::Stop(stop.unwrap_or_default().to_string()),
                    (_, Some(skip)) => Part::Stop(skip.clone()),
                    _ => Part::Nothing,
                };
                let rest = Part::Rest(stmts[i + 1..].to_vec());
                return self.branches(s.text_range(), &cond, then, rest, stop);
            }
            // A `break` or `continue` alone, in a branch: the loop's `var`
            // is set, and the rest of the branch is never reached.
            let word = s.children().next().filter(|_| s.kind() == EXPR_STMT).map(|e| e.kind());
            if matches!(word, Some(BREAK_EXPR | CONTINUE_EXPR)) && self.depth > 0 {
                let var = if word == Some(BREAK_EXPR) { stop.map(str::to_string) } else { self.jumps.1.clone() };
                if let Some(v) = var {
                    self.locals.insert(v, Operand::constant("1.0".into(), false));
                }
                return Ok(());
            }
            if own_jump(s, BREAK_EXPR) || own_jump(s, CONTINUE_EXPR) {
                // An `if` whose branches jump: its branches are the rest
                // of the body, and what follows it runs unless one jumped.
                let Some(e) = s.children().next().filter(|e| s.kind() == EXPR_STMT && e.kind() == IF_EXPR) else {
                    return Err((
                        s.text_range(),
                        "`break` and `continue` in a @Differentiable loop go in `if` statements of its body yet".into(),
                    ));
                };
                self.jump_if(&e, stop)?;
                let rest = &stmts[i + 1..];
                if rest.is_empty() {
                    return Ok(());
                }
                let (stop_var, skip_var) = self.jumps.clone();
                let mut going = Vec::new();
                for v in [stop_var, skip_var].into_iter().flatten() {
                    going.push(format!("({}) < 0.5", self.locals[&v].text()));
                }
                if going.is_empty() {
                    return self.body_rest(rest, stop);
                }
                return self.branches_on(
                    s.text_range(),
                    going.join(" and "),
                    Part::Rest(rest.to_vec()),
                    Part::Nothing,
                    stop,
                );
            }
            if self.statement(s)?.is_some() {
                return Err((s.text_range(), "a `return` inside a loop of a @Differentiable function".into()));
            }
        }
        Ok(())
    }

    /// An `if` of a loop's body whose branches `break` or `continue`: each
    /// branch is read as the rest of the body, so its own `if cond { break
    /// }` sets the loop's `var`s.
    fn jump_if(&mut self, e: &SyntaxNode, stop: Option<&str>) -> Result<(), Fail> {
        use SyntaxKind::*;
        let mut kids = e.children();
        let (Some(cond), Some(then)) = (kids.next(), kids.next()) else {
            return Err((e.text_range(), "an `if` without a condition and a block".into()));
        };
        let other = match e.children().find(|c| c.kind() == ELSE_BRANCH).and_then(|b| b.children().next()) {
            Some(o) if o.kind() == IF_EXPR => Part::JumpIf(o),
            Some(o) => Part::Rest(o.children().collect()),
            None => Part::Nothing,
        };
        self.branches(e.text_range(), &cond, Part::Rest(then.children().collect()), other, stop)
    }

    /// `if cond { then } else { other }` as a statement (27.8). Each `var`
    /// assigned in a branch takes the value the branch taken gave it,
    /// and the pullback goes back through that branch only.
    fn branches(
        &mut self,
        at: TextRange,
        cond: &SyntaxNode,
        then: Part,
        other: Part,
        stop: Option<&str>,
    ) -> Result<(), Fail> {
        let cond = self.condition(cond)?;
        self.branches_on(at, cond, then, other, stop)
    }

    /// `branches` with the condition's text worked out.
    fn branches_on(
        &mut self,
        at: TextRange,
        cond: String,
        then: Part,
        other: Part,
        stop: Option<&str>,
    ) -> Result<(), Fail> {
        if then.has_loop() || other.has_loop() || self.makes_held(&then) || self.makes_held(&other) {
            return self.gated(at, cond, then, other, stop);
        }
        // The `var`s either branch assigns, in the order written.
        let mut assigned: Vec<String> = Vec::new();
        for part in [&then, &other] {
            for name in self.assigned_in(part) {
                if !assigned.contains(&name) {
                    assigned.push(name);
                }
            }
        }
        let in_loop = self.frame.is_some() && self.depth == 0;
        let marks = (self.hoisted.len(), self.forward.len());
        self.seed(&[then.nodes(), other.nodes()].concat());
        self.next += 1;
        let c = format!("__c{}", self.next);
        self.bind(&c, "Bool", "false", cond);
        let mut results = Vec::new();
        for _ in &assigned {
            self.next += 1;
            // Each result's declaration, typed once the branches are known.
            results.push((format!("__t{}", self.next), self.hoisted.len()));
            self.hoisted.push(String::new());
        }
        let saved = std::mem::take(&mut self.backward);
        let marks = (marks.0, self.forward.len().max(marks.1));
        let before = self.locals.clone();
        self.depth += 1;
        self.forward.push(format!("if {c} {{"));
        let outer_mutable = self.mutable.clone();
        self.part(&then, stop)?;
        self.mutable = outer_mutable.clone();
        let a: Vec<Operand> = assigned.iter().map(|v| self.locals[v].clone()).collect();
        for (n, (r, _)) in results.iter().enumerate() {
            self.forward.push(format!("{r} = {}", a[n].text()));
            self.add(&a[n].clone(), Self::adj(r));
        }
        let then_back = std::mem::take(&mut self.backward);
        self.locals = before.clone();
        self.forward.push("} else {".into());
        self.part(&other, stop)?;
        self.mutable = outer_mutable;
        let b: Vec<Operand> = assigned.iter().map(|v| self.locals[v].clone()).collect();
        for (n, (r, _)) in results.iter().enumerate() {
            self.forward.push(format!("{r} = {}", b[n].text()));
            self.add(&b[n].clone(), Self::adj(r));
        }
        let else_back = std::mem::take(&mut self.backward);
        self.forward.push("}".into());
        self.depth -= 1;
        self.locals = before;
        for (n, name) in assigned.iter().enumerate() {
            if a[n].tensor != b[n].tensor {
                return Err((at, format!("`{name}` is a tensor in one branch and a scalar in the other")));
            }
            if a[n].mesh != b[n].mesh || !self.can_hold(a[n].tensor, a[n].mesh) {
                return Err((at, SCALAR_BRANCHES.into()));
            }
        }
        for (n, (r, decl)) in results.iter().enumerate() {
            let (tensor, mesh) = (a[n].tensor, a[n].mesh);
            let ty = mesh.map_or_else(|| self.ty(tensor), str::to_string);
            self.hoisted[*decl] = format!("var {r}: {ty} = {}", self.initial_on(tensor, mesh));
            if mesh.is_some() {
                self.meshes.insert(r.clone());
            }
            if self.frame.is_none() {
                self.vars.push((r.clone(), tensor));
            }
        }
        self.backward = saved;
        let rev = |v: Vec<String>| v.into_iter().rev().collect::<Vec<_>>().join("\n");
        self.backward.push(format!("if {c} {{\n{}\n}} else {{\n{}\n}}", rev(then_back), rev(else_back)));
        if in_loop {
            self.keep_in_loop(&c, marks);
        }
        for (n, name) in assigned.iter().enumerate() {
            let o = Operand { mesh: a[n].mesh, ..Operand::var(results[n].0.clone(), a[n].tensor) };
            self.locals.insert(name.clone(), o);
        }
        if !in_loop {
            self.place_seeded(marks);
        }
        Ok(())
    }

    /// An `if` whose branches hold a loop: each branch that does is the
    /// body of a loop that runs once when it is taken and never when it
    /// is not, which the pullback walks back as any other loop; the
    /// others are `if`s of their own on the same condition, kept once.
    fn gated(&mut self, at: TextRange, cond: String, then: Part, other: Part, stop: Option<&str>) -> Result<(), Fail> {
        if self.depth > 0 {
            return Err((at, "a loop inside a branch of a @Differentiable function is not differentiated yet".into()));
        }
        self.next += 1;
        let c = format!("__c{}", self.next);
        self.forward.push(format!("let {c} = {cond}"));
        for (part, taken) in [(then, true), (other, false)] {
            if matches!(part, Part::Nothing) {
                continue;
            }
            if part.has_loop() || self.makes_held(&part) {
                let (yes, no) = if taken { ("0..<1", "0..<0") } else { ("0..<0", "0..<1") };
                let iter = format!("(if {c} then {yes} else {no})");
                self.looped(at, None, None, iter, None, Body::Gate(part, stop.map(str::to_string)))?;
            } else {
                let on = if taken { c.clone() } else { format!("not {c}") };
                self.branches_on(at, on, part, Part::Nothing, stop)?;
            }
        }
        Ok(())
    }

    /// Whether a branch makes values a temporary declared before the `if`
    /// could not start as: tensors on a mesh made from a `Mesh`
    /// parameter, or tensors read from a `List<Tensor>` with no tensor
    /// parameter. Such a branch is gated as a loop, which declares none.
    fn makes_held(&self, part: &Part) -> bool {
        part.nodes().iter().any(|n| {
            n.descendants().filter(|d| d.kind() == SyntaxKind::PATH_EXPR).any(|d| {
                let name = d.text().to_string();
                let name = name.trim();
                self.mesh_params.contains(name) || (self.placeholder.is_none() && self.lists.contains(name))
            })
        })
    }

    /// The function's `var`s a branch assigns.
    fn assigned_in(&self, part: &Part) -> Vec<String> {
        let nodes: Vec<SyntaxNode> = match part {
            Part::Block(n) | Part::Elif(n) | Part::JumpIf(n) => vec![n.clone()],
            Part::Rest(stmts) => stmts.clone(),
            Part::Stop(name) => return vec![name.clone()],
            Part::Nothing => return Vec::new(),
        };
        let mut out = Vec::new();
        for node in &nodes {
            for a in node.descendants().filter(|n| n.kind() == SyntaxKind::ASSIGN_STMT) {
                let Some(target) = a.children().next() else { continue };
                let name = target.text().to_string().trim().to_string();
                if self.mutable.contains(&name) && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        // A `break` or `continue` sets its loop's `var`.
        let (stop, skip) = &self.jumps;
        for (var, kind) in [(stop, SyntaxKind::BREAK_EXPR), (skip, SyntaxKind::CONTINUE_EXPR)] {
            if let Some(v) = var
                && !out.contains(v)
                && nodes.iter().any(|n| own_jump(n, kind))
            {
                out.push(v.clone());
            }
        }
        out
    }

    fn part(&mut self, part: &Part, stop: Option<&str>) -> Result<(), Fail> {
        match part {
            Part::Block(b) => self.branch_block(b),
            Part::Elif(e) => self.branch_statement(e),
            Part::JumpIf(e) => self.jump_if(e, stop),
            Part::Rest(stmts) => self.body_rest(stmts, stop),
            Part::Stop(name) => {
                self.locals.insert(name.clone(), Operand::constant("1.0".into(), false));
                Ok(())
            }
            Part::Nothing => Ok(()),
        }
    }

    /// The statements of a branch of an `if` statement: `let`s,
    /// assignments to the function's `var`s and `if`s. What the branch
    /// declares is gone after it.
    fn branch_block(&mut self, block: &SyntaxNode) -> Result<(), Fail> {
        for st in block.children() {
            if own_jump(&st, SyntaxKind::BREAK_EXPR) || own_jump(&st, SyntaxKind::CONTINUE_EXPR) {
                return Err((
                    st.text_range(),
                    "`break` and `continue` in a @Differentiable loop go alone in an `if` at the top level of its body yet".into(),
                ));
            }
            if self.statement(&st)?.is_some() {
                return Err((st.text_range(), "a `return` inside an `if` of a @Differentiable function".into()));
            }
        }
        Ok(())
    }

    /// In a loop: what an `if` at the top of its body declared goes before
    /// the `if`, and its condition and values are kept for each iteration.
    fn keep_in_loop(&mut self, c: &str, marks: (usize, usize)) {
        let decls = self.hoisted.split_off(marks.0);
        self.record(c, "Bool".into(), None);
        for d in &decls {
            let Some((name, rest)) = d.trim_start_matches("var ").split_once(": ") else { continue };
            let Some((ty, _)) = rest.split_once(" = ") else { continue };
            let adjoint = (!name.starts_with("__pb") && !name.starts_with("__c") && !name.starts_with("__kept"))
                .then_some(ty.starts_with("Tensor<"));
            self.record(name, ty.to_string(), adjoint);
        }
        self.forward.splice(marks.1..marks.1, decls);
    }

    /// `for i in range { ... }` changing `var`s declared before it. The
    /// forward loop keeps each iteration's values in lists; the pullback
    /// walks the iterations backwards, the adjoint of each `var` handed
    /// from one iteration to the one before.
    fn repeat(&mut self, st: &SyntaxNode) -> Result<(), Fail> {
        use SyntaxKind::*;
        let at = st.text_range();
        if self.depth > 0 {
            return Err((at, "a loop inside a branch of a @Differentiable function is not differentiated yet".into()));
        }
        let kids: Vec<SyntaxNode> = st.children().collect();
        let whiles = st.kind() == WHILE_STMT;
        let Some(body) = kids.last().filter(|b| b.kind() == BLOCK) else {
            return Err((at, "a loop without a body".into()));
        };
        // `for`: the pattern and the sequence. `while`: the condition,
        // worked out once the `var`s it reads are known.
        let mut element_of: Option<(String, Operand)> = None;
        let (index, iter) = if whiles {
            if kids.len() != 2 {
                return Err((at, "a `while` without a condition".into()));
            }
            (None, String::new())
        } else {
            let (Some(pat), Some(iter)) = (kids.first(), kids.get(1).filter(|_| kids.len() == 3)) else {
                return Err((at, "a `for` without a pattern and a sequence".into()));
            };
            let index = match pat.kind() {
                BIND_PAT => Some(pat.text().to_string().trim().to_string()),
                WILDCARD_PAT => None,
                _ => return Err((pat.text_range(), "a loop of a @Differentiable function goes over numbers".into())),
            };
            // `for x in xs` over a `List<Tensor>` parameter: over its
            // indices, `x` read from it at each.
            let over = (iter.kind() == PATH_EXPR)
                .then(|| self.locals.get(iter.text().to_string().trim()).cloned())
                .flatten()
                .filter(|o| o.list);
            if let Some(list) = over {
                let element = index.clone().unwrap_or_else(|| "_".into());
                element_of = Some((element, list.clone()));
                (Some(format!("__ix{}", self.next + 1)), format!("0..<{}.count", list.text()))
            } else {
                (index, self.condition(iter)?)
            }
        };
        let stmts: Vec<SyntaxNode> = body.children().collect();
        let cond = if whiles { kids.first() } else { None };
        self.looped(at, cond, index, iter, element_of, Body::Loop(body.clone(), stmts))
    }

    /// A loop: a `while` over `cond`, or a `for` of `index` over `iter`,
    /// or the gate of a branch holding a loop, which runs once or not at
    /// all (see `gated`).
    fn looped(
        &mut self,
        at: TextRange,
        while_cond: Option<&SyntaxNode>,
        index: Option<String>,
        iter: String,
        element_of: Option<(String, Operand)>,
        body: Body,
    ) -> Result<(), Fail> {
        use SyntaxKind::*;
        let whiles = while_cond.is_some();
        // The `var`s the body changes, in order.
        let mut carried: Vec<String> = Vec::new();
        match &body {
            Body::Loop(block, _) => {
                for a in block.descendants().filter(|n| n.kind() == ASSIGN_STMT) {
                    let name = a.children().next().map(|t| t.text().to_string().trim().to_string()).unwrap_or_default();
                    if self.mutable.contains(&name) && !carried.contains(&name) {
                        carried.push(name);
                    }
                }
            }
            Body::Gate(part, _) => {
                carried = self.assigned_in(part);
            }
        }
        let empty = Vec::new();
        let stmts: &Vec<SyntaxNode> = match &body {
            Body::Loop(_, stmts) => stmts,
            Body::Gate(..) => &empty,
        };
        let saved_mutable = self.mutable.clone();
        self.next += 1;
        let k = self.next;
        let saved_locals = self.locals.clone();
        // A `break` after the top of the body: the rest of the body is the
        // `else` of its `if`, which sets a `var` of the loop's own, and the
        // next iteration stops at the top, before it records anything.
        let top = stmts.iter().take_while(|s| guard(s).is_some()).count();
        let stop = stmts[top..].iter().any(|s| own_jump(s, SyntaxKind::BREAK_EXPR)).then(|| format!("__stop{k}"));
        if let Some(name) = &stop {
            carried.push(name.clone());
            self.mutable.insert(name.clone());
            self.locals.insert(name.clone(), Operand::constant("0.0".into(), false));
        }
        // A `continue` inside a branch: the rest of the iteration is
        // skipped through a `var` of the iteration's own.
        let skip = stmts[top..]
            .iter()
            .any(|s| guard(s).is_none() && own_jump(s, SyntaxKind::CONTINUE_EXPR))
            .then(|| format!("__skip{k}"));
        let outer_jumps = match &body {
            Body::Loop(..) => Some(std::mem::replace(&mut self.jumps, (stop.clone(), skip.clone()))),
            Body::Gate(..) => None,
        };
        let outer_forward = std::mem::take(&mut self.forward);
        let outer_backward = std::mem::take(&mut self.backward);
        // Inside another loop, this loop's lists are kept for each of
        // that loop's iterations.
        let outer_frame = self.frame.replace(Frame::default());
        let mut slots = Vec::new();
        let mut inits = Vec::new();
        if let Some(i) = &index {
            self.forward.push(format!("__li{k}.add({i})"));
            if let Some(f) = &mut self.frame {
                f.lists.push((format!("__li{k}"), "Int".into()));
            }
            self.locals.insert(i.clone(), Operand::constant(i.clone(), false));
            if let Some((x, list)) = &element_of {
                let r = self.element(list, i, at)?;
                if x != "_" {
                    self.locals.insert(x.clone(), r);
                }
            }
        }
        if whiles {
            // Counts the iterations, for the pullback.
            self.forward.push(format!("__li{k}.add(0)"));
            if let Some(f) = &mut self.frame {
                f.lists.push((format!("__li{k}"), "Int".into()));
            }
        }
        // A `while`'s condition reads the `var`s as they are before each
        // iteration.
        let mut cond = String::new();
        if whiles {
            let saved = self.locals.clone();
            for (n, name) in carried.iter().enumerate() {
                let o = self.locals[name].clone();
                let v = self.var_like(format!("__v{k}_{n}"), &o);
                self.locals.insert(name.clone(), v);
            }
            cond = self.condition(while_cond.unwrap_or_else(|| unreachable!()))?;
            self.locals = saved;
        }
        for (n, name) in carried.iter().enumerate() {
            let init = self.locals[name].clone();
            let (v, snap) = (format!("__v{k}_{n}"), format!("__s{k}_{n}"));
            self.forward.push(format!("let {snap} = {v}"));
            let ty = self.ty_of(&init);
            self.record(&snap, ty, Some(init.tensor));
            let o = self.var_like(snap.clone(), &init);
            self.var_like(v.clone(), &init);
            self.locals.insert(name.clone(), o);
            slots.push((v, snap));
            inits.push(init);
        }
        // `if cond { break }` and `if cond { continue }` at the top of
        // the body: checked before the iteration records anything, so the
        // pullback's loop walks the iterations that ran, and only them.
        let mut guards = Vec::new();
        let mut first = 0;
        while let Some(jump) = stmts.get(first).and_then(guard) {
            let (cond, word) = jump;
            let saved = self.locals.clone();
            for (n, name) in carried.iter().enumerate() {
                let o = saved[name].clone();
                let v = self.var_like(format!("__v{k}_{n}"), &o);
                self.locals.insert(name.clone(), v);
            }
            let text = self.condition(&cond)?;
            self.locals = saved;
            guards.push(format!("if {text} {{\n{word}\n}}"));
            first += 1;
        }
        if let Some(name) = &stop {
            let n = carried.iter().position(|c| c == name).unwrap_or_default();
            let v = self.var_like(format!("__v{k}_{n}"), &Operand::constant("0.0".into(), false));
            guards.push(format!("if {} > 0.5 {{\nbreak\n}}", v.text()));
        }
        for g in guards.into_iter().rev() {
            self.forward.insert(0, g);
        }
        if let Some(name) = &skip {
            self.mutable.insert(name.clone());
            self.locals.insert(name.clone(), Operand::constant("0.0".into(), false));
        }
        match &body {
            Body::Loop(..) => self.body_rest(&stmts[first..], stop.as_deref())?,
            Body::Gate(part, outer) => self.part(part, outer.as_deref())?,
        }
        let mut finals = Vec::new();
        for (n, name) in carried.iter().enumerate() {
            let o = self.locals[name].clone();
            if o.tensor != inits[n].tensor || o.mesh != inits[n].mesh {
                return Err((at, format!("`{name}` changes between a scalar and a tensor in the loop")));
            }
            self.forward.push(format!("{} = {}", slots[n].0, o.text()));
            finals.push(o);
        }
        let frame = std::mem::replace(&mut self.frame, outer_frame).unwrap_or_default();
        let body_forward = std::mem::replace(&mut self.forward, outer_forward);
        let body_backward = std::mem::replace(&mut self.backward, outer_backward);
        self.locals = saved_locals;
        self.mutable = saved_mutable;
        if let Some(j) = outer_jumps {
            self.jumps = j;
        }
        // The pullback's loop body: each iteration's adjoints start at
        // their first contribution where they can, later ones are added
        // in place, and a value read back only for its shape, or not at
        // all, is not kept (27.8).
        let mut frame = frame;
        let mut body_forward = body_forward;
        let mut steps: Vec<String> = Vec::new();
        for (n, (v, _)) in slots.iter().enumerate() {
            if finals[n].var {
                let d = Self::adj(finals[n].text());
                if finals[n].mesh.is_some() {
                    steps.push(format!("{d} = {d}.add({}).must()", Self::adj(v)));
                } else {
                    steps.push(format!("{d} += {}", Self::adj(v)));
                }
            }
        }
        steps.extend(body_backward.into_iter().rev());
        let adjoints: Vec<(String, bool)> =
            frame.values.iter().filter_map(|(name, a)| a.map(|t| (name.clone(), t))).collect();
        let started = self.first_writes(&adjoints, &mut steps);
        self.in_place_sums(&adjoints, &mut steps);
        let mut reads = Vec::new();
        for (name, adjoint) in std::mem::take(&mut frame.values) {
            let list = format!("__l{}", name.trim_start_matches("__"));
            let zero = adjoint.filter(|_| !started.contains(&name));
            let kept = format!("{list}.add({name})");
            let line = body_forward.iter().position(|l| *l == kept);
            let slot = frame.lists.iter().position(|(l, _)| *l == list).filter(|at| *at > 0);
            let shape = format!("{name}.shape");
            let named: usize = steps.iter().map(|l| count_words(l, &name)).sum();
            let shapes: usize = steps.iter().map(|l| count_words(l, &shape)).sum();
            match (zero, line, slot) {
                (None, Some(line), Some(slot)) if named == 0 => {
                    body_forward.remove(line);
                    frame.lists.remove(slot);
                }
                (None, Some(line), Some(slot)) if named == shapes && adjoint == Some(true) => {
                    let s = format!("__shape{}", name.trim_start_matches("__"));
                    for l in steps.iter_mut() {
                        *l = l.replace(&shape, &s);
                    }
                    body_forward[line] = format!("{list}.add({shape})");
                    frame.lists[slot].1 = "List<Int>".into();
                    reads.push(format!("let {s} = {list}[{}]", format_args!("__j{k}")));
                }
                _ => {
                    reads.push(format!("let {name} = {list}[{}]", format_args!("__j{k}")));
                    if let Some(t) = zero {
                        reads.push(self.zero(&name, t));
                    }
                }
            }
        }
        // The forward loop.
        for (n, (v, _)) in slots.iter().enumerate() {
            self.forward.push(format!("var {v} = {}", inits[n].text()));
        }
        for (list, ty) in &frame.lists {
            self.forward.push(format!("var {list}: List<{ty}> = []"));
        }
        let index_pat = index.clone().unwrap_or_else(|| "_".into());
        let head = if whiles { format!("while {cond}") } else { format!("for {index_pat} in {iter}") };
        self.forward.push(format!("{head} {{\n{}\n}}", body_forward.join("\n")));
        if self.frame.is_some() {
            for (list, ty) in &frame.lists {
                self.record(list, format!("List<{ty}>"), None);
            }
            for (n, (v, _)) in slots.iter().enumerate() {
                let ty = self.ty_of(&inits[n]);
                self.record(v, ty, Some(inits[n].tensor));
            }
        }
        // The pullback's loop.
        let j = format!("__j{k}");
        let count = frame.lists.first().map(|(l, _)| l.clone());
        let mut back = Vec::new();
        if let Some(count) = count {
            back.push(format!("var {j} = {count}.count - 1"));
            back.push(format!("while {j} >= 0 {{"));
            if let Some(i) = &index {
                back.push(format!("let {i} = __li{k}[{j}]"));
            }
            back.extend(reads);
            back.extend(steps);
            for (v, snap) in &slots {
                back.push(format!("{} = {}", Self::adj(v), Self::adj(snap)));
            }
            back.push(format!("{j} -= 1"));
            back.push("}".into());
        }
        // Written reversed: the loop's pullback, then the initial values'.
        for (n, (v, _)) in slots.iter().enumerate() {
            self.add(&inits[n].clone(), Self::adj(v));
            if self.frame.is_none() {
                self.vars.push((v.clone(), inits[n].tensor));
            }
            let o = self.var_like(v.clone(), &inits[n].clone());
            self.locals.insert(carried[n].clone(), o);
        }
        self.backward.push(back.join("\n"));
        Ok(())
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
            let callee = n.parent().is_some_and(|p| p.kind() == SyntaxKind::CALL_EXPR) && n.prev_sibling().is_none();
            match self.locals.get(&name) {
                Some(op) => names.push((n.text_range(), format!("({})", op.text()))),
                None if callee && matches!(name.as_str(), "f64" | "f32" | "Int") => {}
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
        // In a loop, what the branches declare goes before the `if`, in
        // the loop's body, and is kept for each iteration after it.
        let in_loop = self.frame.is_some() && self.depth == 0;
        let marks = (self.hoisted.len(), self.forward.len());
        let cond = self.condition(&cond)?;
        self.seed(&[then.clone(), other.clone()]);
        self.next += 1;
        let c = format!("__c{}", self.next);
        self.bind(&c, "Bool", "false", cond);
        let r = format!("__t{}", self.next);
        // The result's declaration, typed once the arms are known.
        let decl = self.hoisted.len();
        self.hoisted.push(String::new());
        let saved = std::mem::take(&mut self.backward);
        let marks = (marks.0, self.forward.len().max(marks.1));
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
        if a.tensor != b.tensor {
            return Err((e.text_range(), "both branches of an `if` must give a tensor, or both a scalar".into()));
        }
        let (tensor, mesh) = (a.tensor, a.mesh);
        if a.mesh != b.mesh || !self.can_hold(tensor, mesh) {
            return Err((e.text_range(), SCALAR_BRANCHES.into()));
        }
        let ty = mesh.map_or_else(|| self.ty(tensor), str::to_string);
        self.hoisted[decl] = format!("var {r}: {ty} = {}", self.initial_on(tensor, mesh));
        if mesh.is_some() {
            self.meshes.insert(r.clone());
        }
        if self.frame.is_none() {
            self.vars.push((r.clone(), tensor));
        }
        self.backward = saved;
        let rev = |v: Vec<String>| v.into_iter().rev().collect::<Vec<_>>().join("\n");
        self.backward.push(format!("if {c} {{\n{}\n}} else {{\n{}\n}}", rev(then_back), rev(else_back)));
        if in_loop {
            self.keep_in_loop(&c, marks);
        } else {
            self.place_seeded(marks);
        }
        Ok(Operand { mesh, ..Operand::var(r, tensor) })
    }

    /// The value of a block: `let`s, then the expression it gives.
    fn arm(&mut self, block: &SyntaxNode) -> Result<Operand, Fail> {
        let stmts: Vec<SyntaxNode> = block.children().collect();
        let Some((last, lets)) = stmts.split_last() else {
            return Err((block.text_range(), "an empty branch".into()));
        };
        let before = self.locals.clone();
        for st in lets {
            if st.kind() != SyntaxKind::LOCAL_DECL || st.text().to_string().trim_start().starts_with("var") {
                return Err((
                    st.text_range(),
                    "a branch of an `if` used as a value holds `let`s and then its value, in a @Differentiable function".into(),
                ));
            }
            self.statement(st)?;
        }
        let value = match last.children().next() {
            Some(e) if last.kind() == SyntaxKind::EXPR_STMT => self.expr(&e),
            _ => Err((last.text_range(), "a branch of an `if` used as a value ends with its value".into())),
        };
        self.locals = before;
        value
    }

    fn adj(v: &str) -> String {
        format!("__d{}", v.trim_start_matches("__"))
    }

    /// `adjoint(of) += amount` when `of` is a variable.
    fn add(&mut self, of: &Operand, amount: String) {
        if of.var && of.list {
            // A list's adjoint, element by element.
            let d = Self::adj(&of.text);
            self.next += 1;
            let (g, k) = (format!("__lg{}", self.next), format!("__lk{}", self.next));
            self.backward.push(format!(
                "let {g} = {amount}\nfor {k} in 0..<{g}.count {{\n{d}[{k}] = {d}[{k}].accumulated({g}[{k}])\n}}"
            ));
        } else if of.var && of.mesh.is_some() {
            let d = Self::adj(&of.text);
            self.backward.push(format!("{d} = {d}.add({amount}).must()"));
        } else if of.var {
            self.backward.push(format!("{} += {amount}", Self::adj(&of.text)));
        }
    }

    fn sub(&mut self, of: &Operand, amount: String) {
        if of.var && of.mesh.is_some() {
            let d = Self::adj(&of.text);
            self.backward.push(format!("{d} = {d}.sub({amount}).must()"));
        } else if of.var {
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
                Ok(Operand::constant(text, false))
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
                if !a.var {
                    // `-1`, `f32(-1)`: a constant stays one.
                    return Ok(Operand::constant(format!("(-{})", a.text()), a.tensor));
                }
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
                self.binary(&a, &b, sym, at)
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
            INDEX_EXPR => {
                let kids: Vec<SyntaxNode> = e.children().collect();
                let (Some(recv), Some(index)) = (kids.first(), kids.get(1)) else { return fail("use this expression") };
                let a = self.expr(recv)?;
                if !a.list {
                    return fail("index anything but a `List<Tensor>` parameter");
                }
                let i = self.condition(index)?;
                Ok(self.element(&a, &i, at)?)
            }
            IF_EXPR => self.branch(e),
            _ => fail("use this kind of expression"),
        }
    }

    /// `list[i]` of a `List<Tensor>` parameter: its adjoint goes to the
    /// list's adjoint at `i`.
    fn element(&mut self, list: &Operand, i: &str, at: TextRange) -> Result<Operand, Fail> {
        let r = self.temp(format!("{}[{i}]", list.text()), true, at)?;
        let (d, dr) = (Self::adj(list.text()), Self::adj(r.text()));
        self.backward.push(format!("{d}[{i}] = {d}[{i}].accumulated({dr})"));
        Ok(r)
    }

    fn binary(&mut self, a: &Operand, b: &Operand, sym: &str, at: TextRange) -> Result<Operand, Fail> {
        if a.list || b.list {
            return Err((at, LIST_USE.into()));
        }
        match (a.tensor, b.tensor) {
            (_, _) if sym == "@" => self.matmul(a, b, at),
            (false, false) => self.scalar_op(a, b, sym, at),
            (true, true) => self.tensor_op(a, b, sym, at),
            (true, false) => self.with_scalar(a, b, sym, at),
            (false, true) => self.scalar_left(a, b, sym, at),
        }
    }

    /// A scalar on the left of a tensor (`f32(1) - x`): the scalar's
    /// adjoint sums over every element.
    fn scalar_left(&mut self, a: &Operand, b: &Operand, sym: &str, at: TextRange) -> Result<Operand, Fail> {
        let (ta, tb) = (a.text().to_string(), b.text().to_string());
        let value = match sym {
            "+" | "*" => format!("{tb} {sym} {ta}"),
            "-" => format!("{tb}.subtractedFrom({ta})"),
            _ => format!("{tb}.dividing({ta})"),
        };
        let r = self.temp(value, true, at)?;
        let dr = Self::adj(&r.text);
        match sym {
            "+" => {
                self.add(a, format!("{dr}.sum().item()"));
                self.add(b, dr);
            }
            "-" => {
                self.add(a, format!("{dr}.sum().item()"));
                self.sub(b, dr);
            }
            "*" => {
                self.add(a, format!("({dr} * {tb}).sum().item()"));
                self.add(b, format!("{dr} * {ta}"));
            }
            _ => {
                self.add(a, format!("({dr} / {tb}).sum().item()"));
                self.sub(b, format!("{dr} * {} / {tb}", r.text));
            }
        }
        Ok(r)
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

    /// `a @ b`: `dA = dR @ Bᵀ`, `dB = Aᵀ @ dR` over the last two axes,
    /// each summed back over the batch axes its operand was broadcast
    /// along (`matmulAdjointLeft`, `matmulAdjointRight`).
    fn matmul(&mut self, a: &Operand, b: &Operand, at: TextRange) -> Result<Operand, Fail> {
        if !a.tensor || !b.tensor {
            return Err((at, "`@` multiplies two tensors".into()));
        }
        let r = self.temp(format!("{} @ {}", a.text(), b.text()), true, at)?;
        let dr = Self::adj(&r.text);
        self.add(a, format!("{dr}.matmulAdjointLeft({}, {}.shape)", b.text(), a.text()));
        self.add(b, format!("{dr}.matmulAdjointRight({}, {}.shape)", a.text(), b.text()));
        Ok(r)
    }

    /// `x.sum()`, `x.relu()`, `a.matmul(b)` and the other tensor methods
    /// that are differentiated.
    fn method(&mut self, e: &SyntaxNode, recv: &SyntaxNode, name: &str, args: &[SyntaxNode]) -> Result<Operand, Fail> {
        let at = e.text_range();
        if name == "must" && args.is_empty() {
            return self.mesh_op(recv);
        }
        let mesh_param =
            recv.kind() == SyntaxKind::PATH_EXPR && self.mesh_params.contains(recv.text().to_string().trim());
        let a = if mesh_param { None } else { Some(self.expr(recv)?) };
        if a.as_ref().is_some_and(|a| a.list) {
            return Err((at, LIST_USE.into()));
        }
        if a.as_ref().is_none_or(|a| a.mesh.is_some()) {
            return Err((
                at,
                format!("`.{name}()` on a mesh is written `.{name}(...).must()` in a @Differentiable function"),
            ));
        }
        let a = a.unwrap_or_else(|| unreachable!());
        if !a.tensor {
            return self.scalar_method(&a, name, args, at);
        }
        if name == "matmul" && args.len() == 1 {
            let Some(arg) = args[0].children().last() else { return Err((at, "an empty argument".into())) };
            let b = self.expr(&arg)?;
            return self.matmul(&a, &b, at);
        }
        if matches!(name, "clamp" | "atLeast" | "atMost" | "maximum" | "minimum" | "masked" | "unmasked") {
            return self.selecting(&a, name, args, at);
        }
        if MASKS.contains(&name) {
            // A mask has no gradient: a constant of the forward pass.
            let mut list = Vec::new();
            for arg in args {
                let Some(v) = arg.children().last() else { return Err((at, "an empty argument".into())) };
                list.push(self.condition(&v)?);
            }
            return self.constant_temp(format!("{}.{name}({})", a.text(), list.join(", ")), true);
        }
        if matches!(name, "sum" | "mean") && !args.is_empty() || matches!(name, "softmax" | "max" | "min") {
            return self.along(&a, name, args, at);
        }
        if matches!(name, "reshaped" | "transposed" | "slice") {
            return self.layout(&a, name, args, at);
        }
        if matches!(name, "row" | "rows" | "concatenated" | "at" | "picked") {
            return self.gather(&a, name, args, at);
        }
        if matches!(name, "rowsAdded" | "rowsReplaced" | "placedAt" | "replacedAt" | "addedRows" | "placedPicks") {
            return self.scatter(&a, name, args, at);
        }
        if !args.is_empty() {
            return Err((at, format!("`.{name}()` with arguments is not differentiated yet")));
        }
        let ta = a.text().to_string();
        if name == "contiguous" {
            let r = self.temp(format!("{ta}.contiguous()"), true, at)?;
            let dr = Self::adj(&r.text);
            self.add(&a, dr);
            return Ok(r);
        }
        let scalar = name == "item";
        if !matches!(
            name,
            "sum"
                | "mean"
                | "item"
                | "relu"
                | "exp"
                | "log"
                | "tanh"
                | "sqrt"
                | "neg"
                | "erf"
                | "abs"
                | "gelu"
                | "geluExact"
                | "sin"
                | "cos"
                | "asinh"
                | "log1p"
        ) {
            return Err((at, format!("`.{name}()` is not differentiated ({TENSOR_METHODS} are)")));
        }
        let r = self.temp(format!("{ta}.{name}()"), !scalar, at)?;
        let (dr, tr) = (Self::adj(&r.text), r.text.clone());
        match name {
            "sum" => self.add(&a, format!("{dr}.spread({ta}.shape)")),
            "mean" => self.add(&a, format!("{dr}.spread({ta}.shape, true)")),
            "item" => self.add(&a, format!("{ta}.zerosLike() + {dr}")),
            // Fused: one pass, no tensor in between (27.8).
            "relu" => self.add(&a, format!("{dr}.reluBackward({ta})")),
            "exp" => self.add(&a, format!("{dr} * {tr}")),
            "log" => self.add(&a, format!("{dr} / {ta}")),
            "tanh" => self.add(&a, format!("{dr}.tanhBackward({tr})")),
            "sqrt" => self.add(&a, format!("{dr}.sqrtBackward({tr})")),
            "erf" => self.add(&a, format!("{dr}.erfBackward({ta})")),
            "abs" => self.add(&a, format!("{dr} * {ta}.sign()")),
            "gelu" => self.add(&a, format!("{dr}.geluBackward({ta})")),
            "geluExact" => self.add(&a, format!("{dr}.geluExactBackward({ta})")),
            "sin" | "cos" | "asinh" | "log1p" => self.add(&a, format!("{dr}.{name}Backward({ta})")),
            _ => self.sub(&a, dr),
        }
        Ok(r)
    }

    /// A value of the forward pass with no gradient (a mask), kept for
    /// the pullback.
    fn constant_temp(&mut self, value: String, tensor: bool) -> Result<Operand, Fail> {
        if self.depth > 0 {
            return Ok(Operand::constant(value, tensor));
        }
        self.next += 1;
        let k = format!("__k{}", self.next);
        self.forward.push(format!("let {k} = {value}"));
        if self.frame.is_some() {
            let ty = self.ty(tensor);
            self.record(&k, ty, None);
        }
        Ok(Operand::constant(k, tensor))
    }

    /// `x.clamp(low, high)`, `a.maximum(b)`, `a.minimum(b)` (`b` a tensor
    /// or a scalar), `x.masked(mask)` and `x.unmasked(mask)`: the adjoint
    /// goes to the elements selected, with the subgradients of PyTorch
    /// (1 on a clamp's bounds; a tie of `maximum` or `minimum` to `a`).
    fn selecting(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        let mut values = Vec::new();
        for arg in args {
            if arg.children().any(|c| c.kind() == SyntaxKind::NAME) {
                return Err((arg.text_range(), format!("`.{name}()` takes its arguments by position here")));
            }
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            values.push(value);
        }
        let ta = a.text().to_string();
        if name == "clamp" {
            let [low, high] = values.as_slice() else {
                return Err((at, "`.clamp(low, high)` takes two bounds".into()));
            };
            let (low, high) = (self.condition(low)?, self.condition(high)?);
            let r = self.temp(format!("{ta}.clamp({low}, {high})"), true, at)?;
            let dr = Self::adj(&r.text);
            self.add(a, format!("{dr} * {ta}.inside({low}, {high})"));
            return Ok(r);
        }
        let [other] = values.as_slice() else { return Err((at, format!("`.{name}()` takes one argument"))) };
        if matches!(name, "atLeast" | "atMost") {
            let k = self.condition(other)?;
            let r = self.temp(format!("{ta}.{name}({k})"), true, at)?;
            let dr = Self::adj(&r.text);
            let cut = if name == "atLeast" { "below" } else { "above" };
            self.add(a, format!("{dr}.unmasked({ta}.{cut}({k}))"));
            return Ok(r);
        }
        if matches!(name, "masked" | "unmasked") {
            let mask = self.condition(other)?;
            let r = self.temp(format!("{ta}.{name}({mask})"), true, at)?;
            let dr = Self::adj(&r.text);
            self.add(a, format!("{dr}.{name}({mask}).sumTo({ta}.shape)"));
            return Ok(r);
        }
        let b = self.expr(other)?;
        if !b.tensor {
            let with = if name == "maximum" { "atLeast" } else { "atMost" };
            return Err((at, format!("`.{name}()` takes a tensor; with a scalar, write `.{with}(k)`")));
        }
        let tb = b.text().to_string();
        let r = self.temp(format!("{ta}.{name}({tb})"), true, at)?;
        let dr = Self::adj(&r.text);
        // The elements `b` wins: a tie goes to `a`.
        let lose = if name == "maximum" { "less" } else { "greater" };
        self.next += 1;
        let m = format!("__m{}", self.next);
        if a.var || b.var {
            // Written reversed: the mask, then the adjoints that read it.
            self.add(&b, format!("{dr}.masked({m}).sumTo({tb}.shape)"));
            self.add(a, format!("{dr}.unmasked({m}).sumTo({ta}.shape)"));
            self.backward.push(format!("let {m} = {ta}.{lose}({tb})"));
        }
        Ok(r)
    }

    /// The calls that select between values or make a constant tensor:
    /// `select(mask, a, b)` of tensors, `min`, `max` and `clamp` of
    /// scalars, and the tensor constructors (`zeros<f32>([b, n])`) of
    /// arguments the gradient does not go through.
    fn selected_call(&mut self, e: &SyntaxNode, last: &str, args: &[SyntaxNode]) -> Result<Option<Operand>, Fail> {
        let at = e.text_range();
        let bare = last.split('<').next().unwrap_or(last).trim();
        if TENSOR_MAKERS.contains(&bare) && !self.sigs.contains_key(bare) && !args.iter().any(|a| self.varies(a)) {
            // The callee with its type arguments: the text before the arguments.
            let whole = e.text().to_string();
            let open = e
                .children()
                .find(|c| c.kind() == SyntaxKind::ARG_LIST)
                .map_or(whole.len(), |l| usize::from(l.text_range().start()) - usize::from(e.text_range().start()));
            let callee = whole[..open].to_string();
            let mut list = Vec::new();
            for arg in e.children().filter(|c| c.kind() == SyntaxKind::ARG_LIST).flat_map(|l| l.children()) {
                let Some(v) = arg.children().last() else { continue };
                let text = arg.text().to_string();
                let skip = usize::from(v.text_range().start()) - usize::from(arg.text_range().start());
                list.push(format!("{}{}", &text[..skip], self.condition(&v)?));
            }
            let value = format!("{}({})", callee.trim(), list.join(", "));
            return self.constant_temp(value, true).map(Some);
        }
        match (last, args.len()) {
            ("select", 3) if !self.sigs.contains_key("select") => {
                let mask = self.condition(&args[0])?;
                let (a, b) = (self.expr(&args[1])?, self.expr(&args[2])?);
                if !a.tensor || !b.tensor {
                    return Err((at, "`select(mask, a, b)` selects between two tensors".into()));
                }
                let (ta, tb) = (a.text().to_string(), b.text().to_string());
                let r = self.temp(format!("select({mask}, {ta}, {tb})"), true, at)?;
                let dr = Self::adj(&r.text);
                self.add(&b, format!("{dr}.unmasked({mask}).sumTo({tb}.shape)"));
                self.add(&a, format!("{dr}.masked({mask}).sumTo({ta}.shape)"));
                Ok(Some(r))
            }
            ("min" | "max", 2) | ("clamp", 3) if !self.sigs.contains_key(last) => {
                let mut ops = Vec::new();
                for a in args {
                    ops.push(self.expr(a)?);
                }
                if ops.iter().any(|o| o.tensor) {
                    return Err((
                        at,
                        format!(
                            "`{last}` of tensors: write `.{}()`",
                            if last == "min" {
                                "minimum"
                            } else if last == "max" {
                                "maximum"
                            } else {
                                "clamp"
                            }
                        ),
                    ));
                }
                let texts: Vec<String> = ops.iter().map(|o| o.text().to_string()).collect();
                let r = self.temp(format!("{last}({})", texts.join(", ")), false, at)?;
                let dr = Self::adj(&r.text);
                let (x, y) = (&texts[0], &texts[1]);
                // Subgradients as PyTorch's: a tie goes to the first
                // operand, and a clamp's bounds pass the adjoint through.
                match last {
                    "max" => {
                        self.add(&ops[1], format!("{dr} * (if {x} < {y} {{ 1.0 }} else {{ 0.0 }})"));
                        self.add(&ops[0], format!("{dr} * (if {x} < {y} {{ 0.0 }} else {{ 1.0 }})"));
                    }
                    "min" => {
                        self.add(&ops[1], format!("{dr} * (if {x} > {y} {{ 1.0 }} else {{ 0.0 }})"));
                        self.add(&ops[0], format!("{dr} * (if {x} > {y} {{ 0.0 }} else {{ 1.0 }})"));
                    }
                    _ => {
                        let z = &texts[2];
                        self.add(&ops[2], format!("{dr} * (if {x} > {z} {{ 1.0 }} else {{ 0.0 }})"));
                        self.add(&ops[1], format!("{dr} * (if {x} < {y} {{ 1.0 }} else {{ 0.0 }})"));
                        self.add(&ops[0], format!("{dr} * (if {x} < {y} or {x} > {z} {{ 0.0 }} else {{ 1.0 }})"));
                    }
                }
                Ok(Some(r))
            }
            _ => Ok(None),
        }
    }

    /// Whether `e` reads a value that has an adjoint.
    fn varies(&self, e: &SyntaxNode) -> bool {
        e.descendants().filter(|n| n.kind() == SyntaxKind::PATH_EXPR).any(|n| {
            let name = n.text().to_string();
            self.locals.get(name.trim()).is_some_and(|o| o.var)
        })
    }

    /// `x.exp()` and the other elementary functions of a scalar, as
    /// methods: `exp`, `log`, `sqrt`, `tanh`, `erf`, `abs`, `sin`, `cos`, `asinh`
    /// and `log1p`.
    fn scalar_method(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        if !args.is_empty() || !SCALAR_FUNCTIONS.contains(&name) {
            return Err((
                at,
                format!("`.{name}()` of a scalar is not differentiated ({} are)", SCALAR_FUNCTIONS.join(", ")),
            ));
        }
        let ta = a.text().to_string();
        if !a.var {
            return Ok(Operand::constant(format!("{ta}.{name}()"), false));
        }
        let r = self.temp(format!("{ta}.{name}()"), false, at)?;
        let (dr, tr) = (Self::adj(&r.text), r.text.clone());
        let amount = scalar_slope(name, &ta, &tr, &dr);
        self.add(a, amount);
        Ok(r)
    }

    /// `row(i)`, `rows(indices)`, `at(index)` (one element) and
    /// `picked(indices)` (element `indices[i]` of row `i`), whose indices
    /// are constants or forward values, and `concatenated(other, along)`: the adjoint goes
    /// back to the rows read, or is split between the two parts.
    fn gather(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        let mut values = Vec::new();
        for arg in args {
            if arg.children().any(|c| c.kind() == SyntaxKind::NAME) {
                return Err((arg.text_range(), format!("`.{name}()` takes its arguments by position here")));
            }
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            values.push(value);
        }
        let ta = a.text().to_string();
        if name == "concatenated" {
            let [other, rest @ ..] = values.as_slice() else {
                return Err((at, "`.concatenated()` needs the tensor to join".into()));
            };
            let b = self.expr(other)?;
            if !b.tensor || rest.len() > 1 {
                return Err((at, "`.concatenated(other, along)` joins two tensors".into()));
            }
            let along = match rest.first() {
                Some(v) => self.condition(v)?,
                None => "0".to_string(),
            };
            let r = self.temp(format!("{ta}.concatenated({}, {along})", b.text()), true, at)?;
            self.next += 1;
            let parts = format!("__p{}", self.next);
            // Written reversed: the split, then the parts added.
            self.add(a, format!("{parts}.0"));
            self.add(&b, format!("{parts}.1"));
            if a.var || b.var {
                self.backward.push(format!("let {parts} = {}.concatParts({ta}.shape, {along})", Self::adj(&r.text)));
            }
            return Ok(r);
        }
        let [index] = values.as_slice() else { return Err((at, format!("`.{name}()` takes one argument"))) };
        let v = self.condition(index)?;
        let r = self.temp(format!("{ta}.{name}({v})"), name != "at", at)?;
        let dr = Self::adj(&r.text);
        let back = match name {
            "row" => format!("{dr}.placedRow({ta}.shape, {v})"),
            "rows" => format!("{dr}.addedRows({v}, {ta}.shape)"),
            "at" => format!("{ta}.zerosLike().placedAt({v}, {dr})"),
            _ => format!("{dr}.placedPicks({v}, {ta}.shape)"),
        };
        self.add(a, back);
        Ok(r)
    }

    /// An operation on a mesh (29.10), written `x.op(...).must()`, outside
    /// loops and branches. Collectives go back as their transposes:
    /// `allGather` as `reduceScatter` and the other way, `allReduce` as
    /// itself, `broadcast(from)` as a sum to device `from`, `shard` as
    /// `gather` and `replicate` as a sum of the devices' adjoints. The
    /// operations on shards go back on the shards: a `matmul` by a
    /// replicated right side gives that side the sum over the devices of
    /// each shard's `xᵀ @ dy`.
    fn mesh_op(&mut self, call: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let at = call.text_range();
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
        let mut values = Vec::new();
        for arg in call
            .children()
            .filter(|c| c.kind() == ARG_LIST)
            .flat_map(|l| l.children().filter(|a| a.kind() == ARG).collect::<Vec<_>>())
        {
            if arg.children().any(|c| c.kind() == NAME) {
                return Err((arg.text_range(), format!("`.{name}()` takes its arguments by position here")));
            }
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            values.push(value);
        }
        let plain = |o: &Operand| -> Result<(), Fail> {
            if o.mesh.is_some() || !o.tensor {
                return Err((at, format!("`.{name}()` takes a `Tensor<f32>` here")));
            }
            Ok(())
        };
        let recv_text = recv.text().to_string().trim().to_string();
        if recv.kind() == PATH_EXPR && self.mesh_params.contains(&recv_text) {
            // `mesh.shard(t, axis)` and `mesh.replicate(t)`.
            let Some(first) = values.first() else { return Err((at, format!("`.{name}()` needs a tensor"))) };
            let t = self.expr(first)?;
            plain(&t)?;
            let rest = values[1..].iter().map(|v| self.condition(v)).collect::<Result<Vec<_>, _>>()?;
            let extra: String = rest.iter().map(|r| format!(", {r}")).collect();
            let (kind, back) = match name.as_str() {
                "shard" if rest.len() <= 1 => (SHARDED, "gather"),
                "replicate" if rest.is_empty() => (PER_DEVICE, "summed"),
                _ => {
                    return Err((
                        at,
                        format!("`{recv_text}.{name}()` is not differentiated (shard and replicate are)"),
                    ));
                }
            };
            let r = self.mesh_temp(format!("{recv_text}.{name}({}{extra}).must()", t.text()), kind, at)?;
            self.add(&t, format!("{}.{back}().must()", Self::adj(&r.text)));
            return Ok(r);
        }
        let a = self.expr(&recv)?;
        let Some(kind) = a.mesh else { return wrong() };
        let ta = a.text().to_string();
        let one = |w: &mut Self| -> Result<Operand, Fail> {
            match values.as_slice() {
                [v] => w.expr(v),
                _ => Err((at, format!("`.{name}()` takes one argument"))),
            }
        };
        let optional = |w: &Self, default: &str| -> Result<String, Fail> {
            match values.as_slice() {
                [] => Ok(default.to_string()),
                [v] => w.condition(v),
                _ => Err((at, format!("`.{name}()` takes at most one argument"))),
            }
        };
        let none = |n: &str| -> Result<(), Fail> {
            if values.is_empty() { Ok(()) } else { Err((at, format!("`.{n}()` takes no argument"))) }
        };
        match (kind, name.as_str()) {
            (SHARDED, "add" | "sub" | "mul") | (PER_DEVICE, "add") => {
                let b = one(self)?;
                if b.mesh != Some(kind) {
                    return Err((at, format!("`.{name}()` combines two `{kind}`s")));
                }
                let r = self.mesh_temp(format!("{ta}.{name}({}).must()", b.text()), kind, at)?;
                let dr = Self::adj(&r.text);
                match name.as_str() {
                    "add" => {
                        self.add(&a, dr.clone());
                        self.add(&b, dr);
                    }
                    "sub" => {
                        self.add(&a, dr.clone());
                        self.sub(&b, dr);
                    }
                    _ => {
                        self.add(&a, format!("{dr}.mul({}).must()", b.text()));
                        self.add(&b, format!("{dr}.mul({ta}).must()"));
                    }
                }
                Ok(r)
            }
            (SHARDED, "scaled") => {
                let [v] = values.as_slice() else { return Err((at, "`.scaled()` takes one argument".into())) };
                let c = self.condition(v)?;
                let r = self.mesh_temp(format!("{ta}.scaled({c}).must()"), kind, at)?;
                self.add(&a, format!("{}.scaled({c}).must()", Self::adj(&r.text)));
                Ok(r)
            }
            (SHARDED, "relu" | "exp" | "tanh") => {
                none(&name)?;
                let r = self.mesh_temp(format!("{ta}.{name}().must()"), kind, at)?;
                let (dr, tr) = (Self::adj(&r.text), r.text.clone());
                let slope = match name.as_str() {
                    "relu" => format!("{ta}.step().must()"),
                    "exp" => tr,
                    _ => format!("{tr}.tanhSlope().must()"),
                };
                self.add(&a, format!("{dr}.mul({slope}).must()"));
                Ok(r)
            }
            (SHARDED, "matmul") => {
                let w = one(self)?;
                plain(&w)?;
                let r = self.mesh_temp(format!("{ta}.matmul({}).must()", w.text()), kind, at)?;
                let dr = Self::adj(&r.text);
                self.add(&a, format!("{dr}.matmul({}.t).must()", w.text()));
                self.add(&w, format!("{ta}.transposeTimes({dr}).must()"));
                Ok(r)
            }
            (SHARDED, "sum") => {
                none("sum")?;
                let r = self.temp(format!("{ta}.sum().must()"), false, at)?;
                self.add(&a, format!("{ta}.filled({}).must()", Self::adj(&r.text)));
                Ok(r)
            }
            (SHARDED, "gather") => {
                none("gather")?;
                let r = self.temp(format!("{ta}.gather().must()"), true, at)?;
                self.add(&a, format!("{ta}.reshard({}).must()", Self::adj(&r.text)));
                Ok(r)
            }
            (SHARDED, "allGather") => {
                none("allGather")?;
                let r = self.mesh_temp(format!("{ta}.allGather().must()"), PER_DEVICE, at)?;
                self.add(&a, format!("{}.reduceScatter({ta}.axis).must()", Self::adj(&r.text)));
                Ok(r)
            }
            (PER_DEVICE, "reduceScatter") => {
                let axis = optional(self, "0")?;
                let r = self.mesh_temp(format!("{ta}.reduceScatter({axis}).must()"), SHARDED, at)?;
                self.add(&a, format!("{}.allGather().must()", Self::adj(&r.text)));
                Ok(r)
            }
            (PER_DEVICE, "allReduce") => {
                none("allReduce")?;
                let r = self.mesh_temp(format!("{ta}.allReduce().must()"), PER_DEVICE, at)?;
                self.add(&a, format!("{}.allReduce().must()", Self::adj(&r.text)));
                Ok(r)
            }
            (PER_DEVICE, "broadcast") => {
                let from = optional(self, "0")?;
                let r = self.mesh_temp(format!("{ta}.broadcast({from}).must()"), PER_DEVICE, at)?;
                self.add(&a, format!("{}.reducedTo({from}).must()", Self::adj(&r.text)));
                Ok(r)
            }
            _ => Err((
                at,
                format!(
                    "`.{name}()` of a `{kind}` is not differentiated (add, sub, mul, scaled, relu, exp, tanh, matmul, \
                     sum, gather and allGather of a ShardedTensor; add, reduceScatter, allReduce and broadcast of a \
                     PerDevice are)"
                ),
            )),
        }
    }

    /// A temporary that is a tensor on a mesh.
    fn mesh_temp(&mut self, value: String, kind: &'static str, at: TextRange) -> Result<Operand, Fail> {
        self.temp_on(value, true, Some(kind), at)
    }

    /// Writes at indices (scatter), whose indices are constants or forward
    /// values: `rowsAdded(indices, src)` and `rowsReplaced(indices, src)`
    /// write rows of a tensor `src`, `placedAt(index, value)` and
    /// `replacedAt(index, value)` one scalar, and `addedRows(indices,
    /// shape)` and `placedPicks(indices, shape)` place the receiver into
    /// zeros. The adjoint of what was written is read back at the indices;
    /// a replaced element gets none, and of two writes to one row only the
    /// last.
    fn scatter(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        let mut values = Vec::new();
        for arg in args {
            if arg.children().any(|c| c.kind() == SyntaxKind::NAME) {
                return Err((arg.text_range(), format!("`.{name}()` takes its arguments by position here")));
            }
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            values.push(value);
        }
        let [index, second] = values.as_slice() else { return Err((at, format!("`.{name}()` takes two arguments"))) };
        let v = self.condition(index)?;
        let ta = a.text().to_string();
        if matches!(name, "addedRows" | "placedPicks") {
            let shape = self.condition(second)?;
            let r = self.temp(format!("{ta}.{name}({v}, {shape})"), true, at)?;
            let dr = Self::adj(&r.text);
            let back = if name == "addedRows" { "rows" } else { "picked" };
            self.add(a, format!("{dr}.{back}({v})"));
            return Ok(r);
        }
        let b = self.expr(second)?;
        let rows = name.starts_with("rows");
        if b.tensor != rows {
            let what = if rows { "a tensor of rows" } else { "a scalar" };
            return Err((at, format!("`.{name}()` writes {what}")));
        }
        let r = self.temp(format!("{ta}.{name}({v}, {})", b.text()), true, at)?;
        let dr = Self::adj(&r.text);
        let (back_a, back_b) = match name {
            "rowsAdded" => (dr.clone(), format!("{dr}.rows({v})")),
            "rowsReplaced" => (format!("{dr}.rowsCleared({v})"), format!("{dr}.rowsWritten({v})")),
            "placedAt" => (dr.clone(), format!("{dr}.at({v})")),
            _ => (format!("{dr}.clearedAt({v})"), format!("{dr}.at({v})")),
        };
        self.add(a, back_a);
        self.add(&b, back_b);
        Ok(r)
    }

    /// Methods that move elements without changing them: `reshaped`,
    /// `transposed` and `slice`. Their arguments are constants, or values
    /// the forward pass computed; the adjoint is moved back the other way.
    fn layout(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        let mut values = Vec::new();
        for arg in args {
            if arg.children().any(|c| c.kind() == SyntaxKind::NAME) {
                return Err((arg.text_range(), format!("`.{name}()` takes its arguments by position here")));
            }
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            values.push(self.condition(&value)?);
        }
        let ta = a.text().to_string();
        let wanted = match name {
            "reshaped" => 1,
            "slice" => 3,
            _ => values.len().min(2),
        };
        if values.len() != wanted || (name == "transposed" && values.len() == 1) {
            return Err((
                at,
                format!("`.{name}()` needs {} arguments here", if name == "transposed" { 2 } else { wanted }),
            ));
        }
        let (forward, back) = match name {
            "reshaped" => (format!("{ta}.reshaped({})", values[0]), format!("{{d}}.reshaped({ta}.shape)")),
            "transposed" if values.is_empty() => (format!("{ta}.transposed()"), "{d}.transposed()".to_string()),
            "transposed" => (
                format!("{ta}.transposed({}, {})", values[0], values[1]),
                format!("{{d}}.transposed({}, {})", values[0], values[1]),
            ),
            _ => (
                format!("{ta}.slice({}, {}, {})", values[0], values[1], values[2]),
                format!("{{d}}.placedIn({ta}.shape, {}, {})", values[0], values[1]),
            ),
        };
        let r = self.temp(forward, true, at)?;
        let dr = Self::adj(&r.text);
        self.add(a, back.replace("{d}", &dr));
        Ok(r)
    }

    /// `sum` and `mean` along an axis, and `softmax`: their arguments
    /// are constants, or values the forward pass computed.
    fn along(&mut self, a: &Operand, name: &str, args: &[SyntaxNode], at: TextRange) -> Result<Operand, Fail> {
        let params: &[(&str, &str)] =
            if name == "softmax" { &[("along", "-1")] } else { &[("axis", ""), ("keep", "false")] };
        let mut values: Vec<String> = params.iter().map(|(_, d)| d.to_string()).collect();
        for (i, arg) in args.iter().enumerate() {
            let label = arg.children().find(|c| c.kind() == SyntaxKind::NAME).map(|n| n.text().to_string());
            let Some(value) = arg.children().last() else { return Err((at, "an empty argument".into())) };
            let slot = match &label {
                Some(l) => params.iter().position(|(p, _)| *p == l.trim()),
                None => (i < params.len()).then_some(i),
            };
            let Some(slot) = slot else {
                return Err((arg.text_range(), format!("`.{name}()` has no such argument")));
            };
            values[slot] = self.condition(&value)?;
        }
        let ta = a.text().to_string();
        if name == "softmax" {
            let along = &values[0];
            let r = self.temp(format!("{ta}.softmax({along})"), true, at)?;
            let (dr, tr) = (Self::adj(&r.text), r.text.clone());
            if along == "-1" {
                // Along the last axis, one fused pass over the rows.
                let amount = format!("{tr}.softmaxBackward({dr}, {}(1.0))", self.elem);
                self.add(a, amount);
            } else {
                self.add(a, format!("{tr} * ({dr} - ({dr} * {tr}).sum({along}, true))"));
            }
            return Ok(r);
        }
        let (axis, keep) = (&values[0], &values[1]);
        if matches!(name, "max" | "min") {
            let (forward, along, all) = if axis.is_empty() {
                (String::new(), "0", "true")
            } else {
                (format!("{axis}, {keep}"), axis.as_str(), "false")
            };
            let r = self.temp(format!("{ta}.{name}({forward})"), true, at)?;
            let (dr, tr) = (Self::adj(&r.text), r.text.clone());
            self.add(a, format!("{ta}.extremeGrad({tr}, {dr}, {along}, {all})"));
            return Ok(r);
        }
        if axis.is_empty() {
            return Err((at, format!("`.{name}(keep = ...)` needs an axis")));
        }
        let r = self.temp(format!("{ta}.{name}({axis}, {keep})"), true, at)?;
        let dr = Self::adj(&r.text);
        let mean = if name == "mean" { ", true" } else { "" };
        self.add(a, format!("{dr}.spreadAlong({ta}.shape, {axis}{mean})"));
        Ok(r)
    }

    fn call(&mut self, e: &SyntaxNode) -> Result<Operand, Fail> {
        use SyntaxKind::*;
        let Some(callee) = e.children().next() else { return Err((e.text_range(), "an empty call".into())) };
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
                    return self.method(e, &recv, name.trim(), &arg_nodes);
                }
            }
        }
        let path = callee.text().to_string().trim().to_string();
        let last = path.rsplit('.').next().unwrap_or(&path).to_string();
        let prefix = &path[..path.len() - last.len()];
        if let Some(r) = self.selected_call(e, &last, &args)? {
            return Ok(r);
        }
        // `ml.linear(...)`: a function of another package, by its name.
        let sig = self.sigs.get(&path).or_else(|| (!prefix.is_empty()).then(|| self.sigs.get(&last)).flatten());
        let sig = matches!(callee.kind(), PATH_EXPR | FIELD_EXPR).then_some(sig).flatten();
        let mut ops = Vec::new();
        for (i, a) in args.iter().enumerate() {
            // An `Int` parameter takes a constant, or a value the forward
            // pass computed.
            if sig.is_some_and(|s| s.params.get(i).is_some_and(Ty::constant)) {
                ops.push(Operand::constant(format!("({})", self.condition(a)?), false));
            } else if sig.is_none() && a.kind() == LIST_EXPR {
                // A list given to another function (`vector([1.0, 2.0])`)
                // is a constant.
                ops.push(Operand::constant(format!("({})", self.condition(a)?), false));
            } else {
                ops.push(self.expr(a)?);
            }
        }
        if let Some(sig) = sig {
            if sig.params.len() != ops.len() {
                return Err((e.text_range(), format!("`{path}` takes {} arguments", sig.params.len())));
            }
            for (o, ty) in ops.iter().zip(&sig.params) {
                if o.tensor != ty.tensor || o.mesh != ty.mesh || o.list != ty.list {
                    return Err((e.text_range(), format!("`{path}` takes a `{}` here", ty.text())));
                }
            }
            let tensors = sig.ret.tensor || sig.params.iter().any(|t| t.tensor);
            if tensors && self.depth > 0 && self.placeholder.is_none() {
                return Err((e.text_range(), SCALAR_BRANCHES.into()));
            }
            let held = self.initial(sig.ret.tensor);
            self.next += 1;
            let (t, pb) = (format!("__t{}", self.next), format!("__pb{}", self.next));
            let list = ops.iter().map(|o| o.text().to_string()).collect::<Vec<_>>().join(", ");
            // `@Checkpoint`: the forward pass keeps the call's result only,
            // and the backward pass runs it again for its pullback, so what
            // it computed inside is not held between the two (27.8).
            // In a loop, the result of each iteration is kept, and the
            // pullback's loop runs that iteration's call again.
            // In a branch, the result is kept in a variable declared
            // before the forward pass, and the branch's pullback runs the
            // call again.
            let recompute = sig.checkpoint;
            // Under `@MemoryBudget`: the pullback is kept while the results
            // of the calls kept so far fit the budget, and otherwise the
            // backward pass runs the call again for it (27.8).
            // In a loop, each iteration's pullback is kept while it fits.
            // In a branch, likewise, the kept pullback in a list declared
            // before the forward pass.
            let budgeted = !recompute && self.budget.is_some();
            let kept = format!("__kept{}", self.next);
            if recompute && self.depth > 0 {
                let ret = sig.ret.text();
                self.hoisted.push(format!("var {t}: {ret} = {held}"));
                self.forward.push(format!("{t} = {path}({list})"));
            } else if recompute {
                self.forward.push(format!("let {t} = {path}({list})"));
                if self.frame.is_some() {
                    self.record(&t, sig.ret.text(), Some(sig.ret.tensor));
                }
            } else if budgeted {
                let budget = self.budget.clone().unwrap_or_default();
                let grads = grads_type(&sig.params);
                let ret = sig.ret.text();
                let fresh = format!("__p{}", self.next);
                // In a branch, the result goes to a variable of the function.
                let (value, in_branch) = if self.depth > 0 {
                    self.hoisted.push(format!("var {t}: {ret} = {held}"));
                    self.hoisted.push(format!("var {kept}: List<({ret}) -> {grads}> = []"));
                    (format!("__r{}", self.next), true)
                } else {
                    (t.clone(), false)
                };
                let (site, fname) = (self.sites, self.name.clone());
                self.sites += 1;
                let start = format!("__s{}", self.next);
                self.forward.push(format!("let {start} = __monotonicNanos()"));
                // What the pullback keeps, measured when the function is of
                // this package, its result's size otherwise.
                let size = if self.sizable.contains(&path) {
                    let sz = format!("__sz{}", self.next);
                    self.forward.push(format!("let ({value}, {fresh}, {sz}) = {path}__vjpSized({list})"));
                    sz
                } else {
                    self.forward.push(format!("let ({value}, {fresh}) = {path}__vjp({list})"));
                    if sig.ret.tensor { format!("{t}.count * {}", elem_bytes(&sig.ret.elem)) } else { "8".into() }
                };
                if in_branch {
                    self.forward.push(format!("{t} = {value}"));
                }
                self.forward
                    .push(format!("__budgetPlans.record(\"{fname}\", {site}, {size}, __monotonicNanos() - {start})"));
                if !in_branch {
                    self.forward.push(format!("var {kept}: List<({ret}) -> {grads}> = []"));
                }
                let choice = format!("__c{}", self.next);
                self.forward.push(format!("let {choice} = __budgetPlans.choice(\"{fname}\", {site})"));
                self.forward.push(format!(
                    "if {choice} != 0 and __kept + {size} <= {budget} {{\n        __kept += {size}\n        {kept}.add({fresh})\n    }}"
                ));
                if self.frame.is_some() && !in_branch {
                    self.record(&t, ret.clone(), Some(sig.ret.tensor));
                    self.record(&kept, format!("List<({ret}) -> {grads}>"), None);
                }
            } else if self.frame.is_some() && self.depth == 0 {
                let grads = grads_type(&sig.params);
                let ret = sig.ret.text();
                self.forward.push(format!("let ({t}, {pb}) = {path}__vjp({list})"));
                self.record(&t, ret.clone(), Some(sig.ret.tensor));
                self.record(&pb, format!("({ret}) -> {grads}"), None);
            } else if self.depth == 0 {
                self.forward.push(format!("let ({t}, {pb}) = {path}__vjp({list})"));
            } else {
                // Never called: the pullback is replaced when its branch runs.
                let zeros: Vec<String> =
                    sig.params.iter().filter(|t| !t.constant()).map(|t| self.initial(t.tensor)).collect();
                let ret = sig.ret.text();
                let ty = grads_type(&sig.params);
                let zero = if zeros.len() == 1 { zeros[0].clone() } else { format!("({})", zeros.join(", ")) };
                let whole = format!("__r{}", self.next);
                self.hoisted.push(format!("var {t}: {ret} = {held}"));
                self.hoisted.push(format!("var {pb}: ({ret}) -> {ty} = {{ __s: {ret} -> {zero} }}"));
                self.forward.push(format!("let {whole} = {path}__vjp({list})"));
                self.forward.push(format!("{t} = {whole}.0"));
                self.forward.push(format!("{pb} = {whole}.1"));
            }
            if !recompute && !budgeted {
                let positions: Vec<usize> = (0..sig.params.len()).filter(|&i| !sig.params[i].constant()).collect();
                self.calls.push(Call {
                    n: self.next,
                    path: path.clone(),
                    ret: sig.ret.text(),
                    tys: positions.iter().map(|&i| sig.params[i].clone()).collect(),
                    zeros: positions.iter().map(|&i| self.initial(sig.params[i].tensor)).collect(),
                    positions,
                });
            }
            if self.frame.is_none() {
                self.vars.push((t.clone(), sig.ret.tensor));
            }
            // Written reversed: the adjoints added, after the pullback's call.
            let g = format!("__g{}", self.next);
            let diff: Vec<&Operand> =
                ops.iter().zip(&sig.params).filter(|(_, t)| !t.constant()).map(|(o, _)| o).collect();
            for (i, o) in diff.iter().enumerate() {
                let part = if diff.len() == 1 { g.clone() } else { format!("{g}.{i}") };
                self.add(o, part);
            }
            self.backward.push(format!("let {g} = {pb}({})", Self::adj(&t)));
            if recompute {
                self.backward.push(format!("let (_, {pb}) = {path}__vjp({list})"));
            } else if budgeted {
                self.backward
                    .push(format!("let {pb} = if {kept}.count == 1 {{ {kept}[0] }} else {{ {path}__vjp({list}).1 }}"));
            }
            return Ok(Operand::var(t, sig.ret.tensor));
        }
        if let Some(&tensor) = self.returns.get(&path).filter(|_| ops.iter().all(|o| !o.var)) {
            let list = ops.iter().map(|o| o.text().to_string()).collect::<Vec<_>>().join(", ");
            let value = format!("{path}({list})");
            if self.depth > 0 {
                return Ok(Operand::constant(value, tensor));
            }
            self.next += 1;
            let k = format!("__k{}", self.next);
            self.forward.push(format!("let {k} = {value}"));
            if self.frame.is_some() {
                let ty = self.ty(tensor);
                self.record(&k, ty, None);
            }
            return Ok(Operand::constant(k, tensor));
        }
        if ops.len() != 1 {
            return Err((e.text_range(), format!("`{path}` is not @Differentiable")));
        }
        let a = ops.remove(0);
        if matches!(path.as_str(), "f64" | "f32") && !a.var {
            return Ok(Operand::constant(format!("{path}({})", a.text()), false));
        }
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
            "erf" | "abs" => self.add(&a, scalar_slope(&last, a.text(), &tr, &dr)),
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
                        "`{path}` is not @Differentiable (exp, log, sqrt, tanh, erf and abs of `math.diff`, and sin \
                         and cos called through the package, are)"
                    ),
                ));
            }
        }
        Ok(r)
    }
}

/// The derivatives of one function, or why it has none.
fn derivatives(
    f: &SyntaxNode,
    sigs: &HashMap<String, Signature>,
    returns: &HashMap<String, bool>,
    wrts: &[Vec<usize>],
    stepped: &[(String, Vec<usize>)],
    sizable: &std::collections::HashSet<String>,
    local: &std::collections::HashSet<String>,
) -> Result<(String, Vec<(String, Vec<usize>)>), Fail> {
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
    if params.iter().all(|(_, t)| t.constant()) || ret.constant() {
        return Err((range, format!("@Differentiable `{name}` has no parameter to differentiate")));
    }
    if params.iter().any(|(_, t)| !t.constant() && t.elem != ret.elem) {
        return Err((
            range,
            format!("@Differentiable `{name}`: the parameters and the result must all be `{}`", ret.elem),
        ));
    }
    let mut w = Writer {
        sigs,
        returns,
        elem: ret.elem.clone(),
        forward: Vec::new(),
        backward: Vec::new(),
        vars: Vec::new(),
        locals: params
            .iter()
            .map(|(p, t)| {
                let op = if t.constant() {
                    Operand::constant(p.clone(), false)
                } else {
                    Operand { mesh: t.mesh, list: t.list, ..Operand::var(p.clone(), t.tensor) }
                };
                (p.clone(), op)
            })
            .collect(),
        next: 0,
        depth: 0,
        hoisted: Vec::new(),
        mutable: Default::default(),
        frame: None,
        meshes: params.iter().filter(|(_, t)| t.mesh.is_some()).map(|(p, _)| p.clone()).collect(),
        mesh_params: params.iter().filter(|(_, t)| t.elem == "Mesh").map(|(p, _)| p.clone()).collect(),
        lists: params.iter().filter(|(_, t)| t.list).map(|(p, _)| p.clone()).collect(),
        jumps: (None, None),
        seeds: Vec::new(),
        budget: memory_budget(f),
        sizable,
        name: name.clone(),
        sites: 0,
        placeholder: params.iter().find(|(_, t)| t.tensor && t.mesh.is_none()).map(|(p, _)| p.clone()),
        calls: Vec::new(),
    };
    let body = f.children().find(|c| c.kind() == FUN_BODY).ok_or((range, format!("`{name}` has no body")))?;
    let result = match body.children().next() {
        Some(block) if block.kind() == BLOCK => {
            let mut result = None;
            for st in block.children() {
                if result.is_some() {
                    return Err((st.text_range(), "a statement after `return` is never run".into()));
                }
                result = w.statement(&st)?;
            }
            result.ok_or((range, format!("`{name}` must end with `return`")))?
        }
        Some(e) => w.expr(&e)?,
        None => return Err((range, format!("`{name}` has no body"))),
    };
    if w.sites > 0 {
        // What the kept pullbacks hold, counted from the start of each run.
        w.hoisted.insert(0, "var __kept = 0".into());
        // The calls to keep in the next runs, from what this one measured.
        let budget = w.budget.clone().unwrap_or_default();
        w.forward.push(format!("__budgetPlans.learn(\"{name}\", {}, {budget})", w.sites));
    }
    if ret.mesh.is_some() || result.mesh.is_some() {
        return Err((
            range,
            format!("@Differentiable `{name}` returns a scalar or a `Tensor`; gather a mesh's result first"),
        ));
    }
    if result.tensor != ret.tensor {
        return Err((range, format!("@Differentiable `{name}` must return a `{}`", ret.text())));
    }

    let ret_ty = ret.text();
    let vis = if public(f) { "pub" } else { "internal" };
    let sig = params.iter().map(|(p, t)| format!("{p}: {}", t.text())).collect::<Vec<_>>().join(", ");
    let args = params.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>().join(", ");
    let tys: Vec<Ty> = params.iter().map(|(_, t)| t.clone()).collect();
    let all: Vec<usize> = (0..params.len()).filter(|&i| !params[i].1.constant()).collect();
    let mut out = String::new();
    let mut asked = Vec::new();
    // The whole gradient, then one variant for each `wrt` asked for.
    let variants = std::iter::once(None).chain(wrts.iter().map(Some));
    for wrt in variants {
        let wanted: &[usize] = wrt.map_or(all.as_slice(), Vec::as_slice);
        let suffix = wrt.map_or(String::new(), |m| wrt_suffix(m));
        let chosen: Vec<Ty> = wanted.iter().map(|&i| tys[i].clone()).collect();
        let grads_ty = grads_type(&chosen);
        writeln!(out, "\n{vis} fun {name}__vjp{suffix}({sig}): ({ret_ty}, ({ret_ty}) -> {grads_ty}) {{").unwrap();
        let wanted_names: Vec<String> = wanted.iter().map(|&i| params[i].0.clone()).collect();
        let (shapes, zeros, mut steps) = w.pullback(&params, &result, &wanted_names);
        let mut forward: Vec<String> = w.hoisted.iter().chain(&w.forward).cloned().collect();
        if wrt.is_some() {
            asked.extend(w.narrowed(local, &mut forward, &mut steps));
        }
        for l in &forward {
            writeln!(out, "    {l}").unwrap();
        }
        for l in &shapes {
            writeln!(out, "    {l}").unwrap();
        }
        writeln!(out, "    return ({}, {{ __seed: {ret_ty} ->", result.text()).unwrap();
        for l in &zeros {
            writeln!(out, "        {l}").unwrap();
        }
        for l in steps.iter() {
            writeln!(out, "        {l}").unwrap();
        }
        let diff: Vec<String> = wanted_names.iter().map(|p| Writer::adj(p)).collect();
        let grads = diff.join(", ");
        if diff.len() == 1 {
            writeln!(out, "        {grads}").unwrap();
        } else {
            writeln!(out, "        ({grads})").unwrap();
        }
        writeln!(out, "    }})\n}}").unwrap();
        if wrt.is_none() && sizable.contains(&name) {
            w.sized(&mut out, vis, &name, &sig, &ret_ty, &grads_ty, &shapes, &zeros, &steps, result.text(), &diff);
        }
        if wrt.is_none() {
            gradients(&mut out, vis, &name, &sig, &args, &ret, &tys);
        } else if !ret.tensor {
            writeln!(out, "\n{vis} fun {name}__grad{suffix}({sig}): {grads_ty} {{").unwrap();
            writeln!(out, "    let (_, pullback) = {name}__vjp{suffix}({args})\n    return pullback(1.0)\n}}").unwrap();
            writeln!(out, "\n{vis} fun {name}__valueAndGrad{suffix}({sig}): ({ret_ty}, {grads_ty}) {{").unwrap();
            writeln!(
                out,
                "    let (value, pullback) = {name}__vjp{suffix}({args})\n    return (value, pullback(1.0))\n}}"
            )
            .unwrap();
        }
    }
    // `valueAndStep(f, optimizer)`: one training step, the optimizer
    // given each parameter's gradient as soon as it is complete.
    for (suffix, wanted) in stepped {
        let wanted_names: Vec<String> = wanted.iter().map(|&i| params[i].0.clone()).collect();
        let (shapes, zeros, mut steps) = w.pullback(&params, &result, &wanted_names);
        // After the last statement naming a gradient, it is complete.
        for (k, p) in wanted_names.iter().enumerate().rev() {
            let d = Writer::adj(p);
            let give = format!("__opt.update({k}, {d})");
            match steps.iter().rposition(|l| mentions(l, &d)) {
                Some(i) => steps.insert(i + 1, give),
                None => steps.insert(0, format!("__opt.update({k}, {p}.zerosLike())")),
            }
        }
        let updater = format!("ParameterUpdater<Tensor<{}>>", ret.elem);
        let types = params.iter().map(|(_, t)| t.text()).collect::<Vec<_>>().join(", ");
        writeln!(out, "\n{vis} fun {name}__valueAndStep{suffix}(__opt: any {updater}): ({types}) -> {ret_ty} {{")
            .unwrap();
        writeln!(out, "    return {{ {sig} ->").unwrap();
        for l in w.hoisted.iter().chain(&w.forward).chain(&shapes) {
            writeln!(out, "        {l}").unwrap();
        }
        writeln!(out, "        __opt.begin()").unwrap();
        writeln!(out, "        let __seed: {ret_ty} = 1.0").unwrap();
        for l in zeros.iter().chain(&steps) {
            writeln!(out, "        {l}").unwrap();
        }
        writeln!(out, "        {}\n    }}\n}}", result.text()).unwrap();
    }
    Ok((out, asked))
}

impl Writer<'_> {
    /// `f__vjpSized`: `f__vjp` that also gives the bytes of the tensors
    /// its pullback keeps, the pullbacks of the calls it makes counted by
    /// their own `__vjpSized` where they have one (27.8). What a loop
    /// keeps is counted by its lists of tensors.
    #[allow(clippy::too_many_arguments)]
    fn sized(
        &self,
        out: &mut String,
        vis: &str,
        name: &str,
        sig: &str,
        ret_ty: &str,
        grads_ty: &str,
        shapes: &[String],
        zeros: &[String],
        steps: &[String],
        result: &str,
        diff: &[String],
    ) {
        let bytes = elem_bytes(&self.elem);
        let mut terms: Vec<String> = Vec::new();
        writeln!(out, "\n{vis} fun {name}__vjpSized({sig}): ({ret_ty}, ({ret_ty}) -> {grads_ty}, Int) {{").unwrap();
        for l in self.hoisted.iter().chain(&self.forward) {
            let mut line = l.clone();
            // `let (__t3, __pb3) = g__vjp(...)` of a sizable `g`.
            if let Some(rest) = l.strip_prefix("let (__t")
                && let Some((n, call)) = rest.split_once(", __pb")
                && let Some((_, call)) = call.split_once(") = ")
                && let Some((callee, args)) = call.split_once("__vjp(")
                && self.sizable.contains(callee)
            {
                line = format!("let (__t{n}, __pb{n}, __sz{n}) = {callee}__vjpSized({args}");
                terms.push(format!("__sz{n}"));
            }
            writeln!(out, "    {line}").unwrap();
        }
        for l in shapes {
            writeln!(out, "    {l}").unwrap();
        }
        let read = |v: &str| steps.iter().any(|l| mentions(l, v));
        if self.hoisted.iter().any(|l| l == "var __kept = 0") {
            terms.push("__kept".into());
        }
        for (v, tensor) in &self.vars {
            if *tensor && !self.meshes.contains(v) && read(v) {
                terms.push(format!("{v}.count * {bytes}"));
            }
        }
        for l in &self.forward {
            // `var __lt4: List<Tensor<f32>> = []`: a loop's tensors.
            if let Some(rest) = l.strip_prefix("var ")
                && let Some((list, ty)) = rest.split_once(": ")
                && ty == format!("List<Tensor<{}>> = []", self.elem)
                && read(list)
            {
                terms.push(format!("{list}.sumOf {{ it.count }} * {bytes}"));
            }
        }
        let total = if terms.is_empty() { "0".to_string() } else { terms.join(" + ") };
        writeln!(out, "    let __bytes = {total}").unwrap();
        writeln!(out, "    return ({result}, {{ __seed: {ret_ty} ->").unwrap();
        for l in zeros.iter().chain(steps) {
            writeln!(out, "        {l}").unwrap();
        }
        let grads = diff.join(", ");
        if diff.len() == 1 {
            writeln!(out, "        {grads}").unwrap();
        } else {
            writeln!(out, "        ({grads})").unwrap();
        }
        writeln!(out, "    }}, __bytes)\n}}").unwrap();
    }
}

impl Writer<'_> {
    /// In a variant that gives some of the gradients: each call to a
    /// differentiable function of the same file (`local`) whose pullback is then
    /// read for some of its gradients only, not all and not none, calls
    /// the variant of that function giving those, so its pullback
    /// computes no other (27.8). `forward` and `steps` are changed so;
    /// the variants so asked for, by function and positions.
    fn narrowed(
        &self,
        local: &std::collections::HashSet<String>,
        forward: &mut [String],
        steps: &mut [String],
    ) -> Vec<(String, Vec<usize>)> {
        let mut asked = Vec::new();
        for c in &self.calls {
            if !local.contains(&c.path) || c.positions.len() < 2 {
                continue;
            }
            let g = format!("__g{}", c.n);
            let used: Vec<usize> =
                (0..c.positions.len()).filter(|i| steps.iter().any(|l| mentions(l, &format!("{g}.{i}")))).collect();
            if used.is_empty() || used.len() == c.positions.len() {
                continue;
            }
            // `__gN.k` renumbered, in increasing order: each new number is
            // below the old ones still to replace.
            for (new, old) in used.iter().enumerate() {
                let to = if used.len() == 1 { g.clone() } else { format!("{g}.{new}") };
                for l in steps.iter_mut() {
                    *l = replace_words(l, &format!("{g}.{old}"), &to);
                }
            }
            let positions: Vec<usize> = used.iter().map(|&i| c.positions[i]).collect();
            let suffix = wrt_suffix(&positions);
            let old_ty = grads_type(&c.tys);
            let new_ty = grads_type(&used.iter().map(|&i| c.tys[i].clone()).collect::<Vec<_>>());
            let tuple = |z: Vec<&String>| {
                if z.len() == 1 {
                    z[0].clone()
                } else {
                    format!("({})", z.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
                }
            };
            let old_zero = tuple(c.zeros.iter().collect());
            let new_zero = tuple(used.iter().map(|&i| &c.zeros[i]).collect());
            let (path, n, ret) = (&c.path, c.n, &c.ret);
            let calls = [format!("let (__t{n}, __pb{n}) = {path}__vjp("), format!("let __r{n} = {path}__vjp(")];
            for entry in forward.iter_mut() {
                let lines: Vec<String> = entry
                    .split('\n')
                    .map(|l| {
                        let mut l = l.to_string();
                        for call in &calls {
                            l = l.replace(call, &call.replace("__vjp(", &format!("__vjp{suffix}(")));
                        }
                        if declares_pullback(&l, n) {
                            l = l.replacen(&format!("({ret}) -> {old_ty}"), &format!("({ret}) -> {new_ty}"), 1);
                            l = l.replacen(&format!("-> {old_zero} }}"), &format!("-> {new_zero} }}"), 1);
                        }
                        l
                    })
                    .collect();
                *entry = lines.join("\n");
            }
            asked.push((path.clone(), positions));
        }
        asked
    }
}

/// Whether `line` declares the pullback of call `n`, or a list of them
/// (`var __pbN: ...`, `var __lpbN: ...`, `var __llpbN: ...`).
fn declares_pullback(line: &str, n: usize) -> bool {
    let Some(rest) = line.trim_start().strip_prefix("var __") else { return false };
    let Some((name, _)) = rest.split_once(':') else { return false };
    name.trim_start_matches('l') == format!("pb{n}")
}

/// `text` with each whole-identifier `from` replaced by `to`.
fn replace_words(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = word_at(rest, from) {
        out.push_str(&rest[..at]);
        out.push_str(to);
        rest = &rest[at + from.len()..];
    }
    out.push_str(rest);
    out
}

impl Writer<'_> {
    /// The pullback giving the gradients of `wanted`: the `let`s of the
    /// shapes it keeps, written at the end of the forward pass, the
    /// adjoints that start at zeros, and its statements in the order they
    /// run.
    fn pullback(
        &self,
        params: &[(String, Ty)],
        result: &Operand,
        wanted: &[String],
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut steps: Vec<String> = Vec::new();
        if result.var {
            steps.push(format!("{} += __seed", Self::adj(result.text())));
        }
        steps.extend(self.backward.iter().rev().cloned());
        let mut adjoints: Vec<(String, bool)> =
            params.iter().filter(|(_, t)| !t.constant()).map(|(p, t)| (p.clone(), t.tensor)).collect();
        adjoints.extend(self.vars.iter().cloned());
        let mut steps = needed_steps(&adjoints, wanted, steps);
        adjoints.retain(|(v, _)| wanted.contains(v) || steps.iter().any(|l| mentions(l, &Self::adj(v))));
        let started = self.first_writes(&adjoints, &mut steps);
        self.in_place_sums(&adjoints, &mut steps);
        let shapes = self.shapes_kept(&mut steps, &started);
        let zeros = adjoints.iter().filter(|(v, _)| !started.contains(v)).map(|(v, t)| self.zero(v, *t)).collect();
        (shapes, zeros, steps)
    }
}

/// A branch of an `if` statement: a block, the `if` of an `else if`, the
/// rest of a loop's body after a `break` or `continue`, the `var` a
/// `break` sets, or nothing.
enum Part {
    Block(SyntaxNode),
    Elif(SyntaxNode),
    /// An `if` in a loop's body whose branches `break` or `continue`.
    JumpIf(SyntaxNode),
    Rest(Vec<SyntaxNode>),
    Stop(String),
    Nothing,
}

impl Part {
    /// The nodes it is made of.
    fn nodes(&self) -> Vec<SyntaxNode> {
        match self {
            Part::Block(n) | Part::Elif(n) | Part::JumpIf(n) => vec![n.clone()],
            Part::Rest(stmts) => stmts.clone(),
            Part::Stop(_) | Part::Nothing => Vec::new(),
        }
    }

    /// Whether it holds a loop.
    fn has_loop(&self) -> bool {
        let looping =
            |n: &SyntaxNode| n.descendants().any(|d| matches!(d.kind(), SyntaxKind::FOR_STMT | SyntaxKind::WHILE_STMT));
        match self {
            Part::Block(n) | Part::Elif(n) | Part::JumpIf(n) => looping(n),
            Part::Rest(stmts) => stmts.iter().any(looping),
            Part::Stop(_) | Part::Nothing => false,
        }
    }
}

/// The body of a loop: its block and statements, or the branch a gate
/// runs, with the `var` that stops the loop around it.
enum Body {
    Loop(SyntaxNode, Vec<SyntaxNode>),
    Gate(Part, Option<String>),
}

/// Whether `n` holds a `break` or `continue` (`kind`) of the loop around
/// it, not of a loop of its own.
fn own_jump(n: &SyntaxNode, kind: SyntaxKind) -> bool {
    use SyntaxKind::*;
    if matches!(n.kind(), FOR_STMT | WHILE_STMT) {
        return false;
    }
    n.descendants().any(|d| {
        d.kind() == kind && !d.ancestors().take_while(|a| a != n).any(|a| matches!(a.kind(), FOR_STMT | WHILE_STMT))
    })
}

/// `if cond { break }` or `if cond { continue }`, with no `else`: its
/// condition and its word.
fn guard(st: &SyntaxNode) -> Option<(SyntaxNode, &'static str)> {
    use SyntaxKind::*;
    if st.kind() != EXPR_STMT {
        return None;
    }
    let e = st.children().next().filter(|e| e.kind() == IF_EXPR)?;
    if e.children().any(|c| c.kind() == ELSE_BRANCH) {
        return None;
    }
    let mut kids = e.children();
    let (cond, block) = (kids.next()?, kids.next()?);
    let inner: Vec<SyntaxNode> = block.children().collect();
    let [only] = inner.as_slice() else { return None };
    let jump = only.children().next()?;
    let word = match jump.kind() {
        BREAK_EXPR => "break",
        CONTINUE_EXPR => "continue",
        _ => return None,
    };
    (only.kind() == EXPR_STMT && jump.children().next().is_none()).then_some((cond, word))
}

/// The bytes of one element of a tensor of `elem`.
fn elem_bytes(elem: &str) -> usize {
    match elem {
        "f64" | "Int" => 8,
        "f16" | "bf16" => 2,
        _ => 4,
    }
}

/// The name suffix of the derivatives taken with respect to the
/// parameters at `wrt`: `_0_2`.
fn wrt_suffix(wrt: &[usize]) -> String {
    wrt.iter().map(|i| format!("_{i}")).collect()
}

/// The pullback's statements that lead to the gradients of `wanted`,
/// in the order they run: a statement adding to an adjoint no wanted
/// gradient reads is left out, so frozen parameters and inputs cost
/// nothing in the backward pass (27.8). A statement of several lines (a
/// loop's or a branch's pullback) keeps its lines but those that only
/// add to what nothing reads (see `pruned`), and every adjoint it still
/// names is needed.
fn needed_steps(adjoints: &[(String, bool)], wanted: &[String], steps: Vec<String>) -> Vec<String> {
    let names: Vec<String> = adjoints.iter().map(|(v, _)| Writer::adj(v)).collect();
    let mut needed: std::collections::HashSet<String> = wanted.iter().map(|p| Writer::adj(p)).collect();
    let mut kept: Vec<String> = Vec::new();
    for step in steps.into_iter().rev() {
        let step = if step.contains('\n') { pruned(&step, &names, &needed, &kept) } else { step };
        let target = (!step.contains('\n')).then(|| assigned(&step)).flatten();
        match target {
            Some((d, amount)) if names.contains(&d) => {
                if !needed.contains(&d) {
                    continue;
                }
                for n in &names {
                    if mentions(amount, n) {
                        needed.insert(n.clone());
                    }
                }
            }
            _ => {
                for n in &names {
                    if mentions(&step, n) {
                        needed.insert(n.clone());
                    }
                }
            }
        }
        kept.push(step);
    }
    kept.reverse();
    kept
}

/// A statement of several lines without the lines that only give a
/// value nothing reads: those assigning, adding to or declaring an
/// adjoint of `names` that is not `needed`, or a variable the statement
/// declares, when none of its other lines (in a loop, an iteration reads
/// what the one before wrote) and none of the `later` statements reads
/// it. Only whole lines, their brackets balanced, are left out, until no
/// other can be.
fn pruned(step: &str, names: &[String], needed: &std::collections::HashSet<String>, later: &[String]) -> String {
    let mut lines: Vec<&str> = step.split('\n').collect();
    let declared: Vec<String> = lines.iter().filter_map(|l| declared_in(l.trim_start())).collect();
    loop {
        let targets: Vec<Option<String>> = lines.iter().map(|l| line_target(l.trim_start())).collect();
        let unread = |i: usize| {
            let Some(x) = &targets[i] else { return false };
            (names.contains(x) || declared.contains(x))
                && !needed.contains(x)
                && !later.iter().any(|s| mentions(s, x))
                && !lines.iter().enumerate().any(|(j, l)| targets[j].as_ref() != Some(x) && mentions(l, x))
        };
        let gone: Vec<usize> = (0..lines.len()).filter(|&i| unread(i)).collect();
        if gone.is_empty() {
            return lines.join("\n");
        }
        lines = lines.iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| *l).collect();
    }
}

/// The variable `var x...` or `let x...` declares.
fn declared_in(line: &str) -> Option<String> {
    let rest = line.strip_prefix("var ").or_else(|| line.strip_prefix("let "))?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
    (end > 0).then(|| rest[..end].to_string())
}

/// The variable a whole line gives a value to: `var x: T = v`, `let x =
/// v`, `x += v`, `x -= v`, `x = v`, `x.accumulate(v)` or `x[i] = v`.
fn line_target(line: &str) -> Option<String> {
    let count = |c: char| line.chars().filter(|&k| k == c).count();
    if count('{') != count('}') || count('(') != count(')') || count('[') != count(']') {
        return None;
    }
    if let Some(rest) = line.strip_prefix("var ").or_else(|| line.strip_prefix("let ")) {
        let x = declared_in(line)?;
        let after = &rest[x.len()..];
        return (after.starts_with(':') || after.starts_with(" = ")).then_some(x);
    }
    let end = line.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    let (x, rest) = line.split_at(end);
    let gives = assigned(line).is_some()
        || rest.starts_with(".accumulate(")
        || (rest.starts_with('[') && rest.contains("] = "));
    (end > 0 && gives).then(|| x.to_string())
}

/// `d += amount`, `d -= amount` or `d = amount`: the variable assigned
/// and the amount.
fn assigned(step: &str) -> Option<(String, &str)> {
    let end = step.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    let (d, rest) = step.split_at(end);
    let amount =
        rest.strip_prefix(" += ").or_else(|| rest.strip_prefix(" -= ")).or_else(|| rest.strip_prefix(" = "))?;
    Some((d.to_string(), amount))
}

/// Whether `text` names `name` as a whole identifier.
fn mentions(text: &str, name: &str) -> bool {
    word_at(text, name).is_some()
}

/// How many times `text` names `name` as a whole identifier.
fn count_words(text: &str, name: &str) -> usize {
    let mut n = 0;
    let mut from = 0;
    while let Some(at) = word_at(&text[from..], name) {
        n += 1;
        from += at + name.len();
    }
    n
}

/// The first place `text` names `name` as a whole identifier.
fn word_at(text: &str, name: &str) -> Option<usize> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = text[from..].find(name) {
        let at = from + i;
        let end = at + name.len();
        let before = text[..at].chars().next_back().is_some_and(ident);
        let after = text[end..].chars().next().is_some_and(ident);
        if !before && !after {
            return Some(at);
        }
        from = end;
    }
    None
}

impl Writer<'_> {
    /// Each adjoint starts at its first contribution instead of at zeros
    /// of its value's shape, when that contribution is a statement of the
    /// pullback's own level, `adj += amount`, and nothing before it reads
    /// the adjoint: no zeros are made and added to, and the forward value
    /// is not kept only to give its shape (27.8). The adjoints started so.
    fn first_writes(&self, adjoints: &[(String, bool)], steps: &mut [String]) -> std::collections::HashSet<String> {
        let mut started = std::collections::HashSet::new();
        for (v, tensor) in adjoints {
            if self.meshes.contains(v) {
                continue;
            }
            let d = Self::adj(v);
            let Some(i) = steps.iter().position(|l| mentions(l, &d)) else { continue };
            let (amount, negated) = match steps[i].strip_prefix(&format!("{d} += ")) {
                Some(a) => (a, false),
                None => match steps[i].strip_prefix(&format!("{d} -= ")) {
                    Some(a) => (a, true),
                    None => continue,
                },
            };
            if steps[i].contains('\n') || mentions(amount, &d) {
                continue;
            }
            let ty = self.ty(*tensor);
            steps[i] =
                if negated { format!("var {d}: {ty} = -({amount})") } else { format!("var {d}: {ty} = {amount}") };
            started.insert(v.clone());
        }
        started
    }

    /// The sums into the adjoints of tensors written in place (27.8): `d
    /// += amount` becomes `d.accumulate(amount)`, which adds into `d`'s
    /// own elements when no one else holds them, so the backward pass
    /// makes no new tensor for each contribution. Inside a loop's
    /// pullback too, line by line.
    fn in_place_sums(&self, adjoints: &[(String, bool)], steps: &mut [String]) {
        let names: Vec<String> =
            adjoints.iter().filter(|(v, t)| *t && !self.meshes.contains(v)).map(|(v, _)| Self::adj(v)).collect();
        for step in steps.iter_mut() {
            let lines: Vec<String> = step
                .split('\n')
                .map(|l| {
                    let body = l.trim_start();
                    let indent = &l[..l.len() - body.len()];
                    match body.split_once(" += ") {
                        Some((d, amount)) if names.iter().any(|n| n == d) && !mentions(amount, d) => {
                            format!("{indent}{d}.accumulate({amount})")
                        }
                        _ => l.to_string(),
                    }
                })
                .collect();
            *step = lines.join("\n");
        }
    }

    /// The forward values the pullback reads only for their shapes: each
    /// shape is kept in a `let` of its own and read from there, so the
    /// value itself is freed when the forward pass ends (27.8).
    fn shapes_kept(&self, steps: &mut [String], started: &std::collections::HashSet<String>) -> Vec<String> {
        let mut kept = Vec::new();
        for (v, tensor) in &self.vars {
            if !*tensor || self.meshes.contains(v) || !started.contains(v) {
                continue;
            }
            let shape = format!("{v}.shape");
            if !steps.iter().any(|l| l.contains(&shape)) {
                continue;
            }
            let s = format!("__shape{}", v.trim_start_matches("__t"));
            for l in steps.iter_mut() {
                *l = l.replace(&shape, &s);
            }
            kept.push(format!("let {s} = {shape}"));
        }
        kept
    }
}

/// `f__grad` and `f__valueAndGrad` over `f__vjp`, for a scalar result,
/// and `f__jacobian` for a function of one differentiable parameter.
fn gradients(out: &mut String, vis: &str, name: &str, sig: &str, args: &str, ret: &Ty, tys: &[Ty]) {
    let grads_ty = &grads_type(tys);
    let diff: Vec<&Ty> = tys.iter().filter(|t| !t.constant()).collect();
    if let [x] = diff.as_slice()
        && x.mesh.is_none()
        && !x.list
    {
        // One pullback per element of the result, seeded by the basis.
        let elem = &ret.elem;
        let jac = if ret.tensor || x.tensor { format!("Tensor<{elem}>") } else { elem.clone() };
        writeln!(out, "\n{vis} fun {name}__jacobian({sig}): {jac} {{").unwrap();
        writeln!(out, "    let (__y, __pb) = {name}__vjp({args})").unwrap();
        if !ret.tensor {
            writeln!(out, "    return __pb(1.0)\n}}").unwrap();
        } else {
            let row = if x.tensor { format!("Tensor<{elem}>") } else { elem.clone() };
            writeln!(out, "    var __rows: List<{row}> = []").unwrap();
            writeln!(out, "    for __i in 0..<__y.count {{\n        __rows.add(__pb(__y.basis(__i)))\n    }}").unwrap();
            let build = if x.tensor { "stacked" } else { "withValues" };
            writeln!(out, "    return __y.{build}(__rows)\n}}").unwrap();
        }
    }
    if ret.tensor {
        return;
    }
    let ret_ty = ret.text();
    writeln!(out, "\n{vis} fun {name}__grad({sig}): {grads_ty} {{").unwrap();
    writeln!(out, "    let (_, pullback) = {name}__vjp({args})\n    return pullback(1.0)\n}}").unwrap();
    writeln!(out, "\n{vis} fun {name}__valueAndGrad({sig}): ({ret_ty}, {grads_ty}) {{").unwrap();
    writeln!(out, "    let (value, pullback) = {name}__vjp({args})\n    return (value, pullback(1.0))\n}}").unwrap();
}

/// `@Derivative(of = f) fun g(...)`: `f__vjp` calls `g`, which takes
/// `f`'s parameters and gives `f`'s value and its pullback.
fn supplied(of: &str, g: &SyntaxNode, files: &[dovy_syntax::Parse]) -> Result<String, Fail> {
    let range = g.text_range();
    let f = files
        .iter()
        .flat_map(|p| p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL).collect::<Vec<_>>())
        .find(|f| name_of(f).as_deref() == Some(of))
        .ok_or((range, format!("`@Derivative(of = {of})`: there is no function `{of}`")))?;
    if differentiable(&f) {
        return Err((range, format!("`{of}` is @Differentiable: its derivative is compiled, not supplied")));
    }
    let mut tys = Vec::new();
    let mut params = Vec::new();
    for (p, ty) in params_of(&f) {
        let t = Ty::parse(&ty)
            .ok_or((range, format!("`{of}`: parameter `{p}` must be `f64`, `f32`, a `Tensor` of them, or an `Int`")))?;
        params.push(format!("{p}: {}", t.text()));
        tys.push((p, t));
    }
    let ret = Ty::parse(&ret_of(&f))
        .filter(|t| !t.constant())
        .ok_or((range, format!("`{of}` must return `f64`, `f32` or a `Tensor` of them")))?;
    let g_name = name_of(g).unwrap_or_default();
    let vis = if public(&f) { "pub" } else { "internal" };
    let sig = params.join(", ");
    let args = tys.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>().join(", ");
    let only: Vec<Ty> = tys.iter().map(|(_, t)| t.clone()).collect();
    let grads_ty = grads_type(&only);
    let ret_ty = ret.text();
    let mut out = String::new();
    writeln!(out, "\n{vis} fun {of}__vjp({sig}): ({ret_ty}, ({ret_ty}) -> {grads_ty}) = {g_name}({args})").unwrap();
    gradients(&mut out, vis, of, &sig, &args, &ret, &only);
    Ok(out)
}

/// `grad(f)`, `valueAndGrad(f)` and `vjp(f)` (also through a package
/// name) where `f` names a differentiable function: their range and the
/// generated name, padded to the same length.
fn call_sites(
    p: &dovy_syntax::Parse,
    sigs: &HashMap<String, Signature>,
    no_jvp: &HashMap<String, String>,
    local: &std::collections::HashSet<String>,
    all_tensors: &std::collections::HashSet<String>,
    wrts: &mut HashMap<String, Vec<Vec<usize>>>,
    stepped: &mut HashMap<String, Vec<(String, Vec<usize>)>>,
    errors: &mut Vec<Fail>,
) -> Vec<(TextRange, String)> {
    use SyntaxKind::*;
    let mut out = Vec::new();
    for call in p.syntax().descendants().filter(|n| n.kind() == CALL_EXPR) {
        let Some(callee) = call.children().next() else { continue };
        let path = callee.text().to_string();
        let which = path.rsplit('.').next().unwrap_or("").trim();
        if !matches!(which, "grad" | "valueAndGrad" | "vjp" | "jacobian" | "jvp" | "valueAndStep")
            || !matches!(callee.kind(), PATH_EXPR | FIELD_EXPR)
        {
            continue;
        }
        let mut args: Vec<SyntaxNode> = call
            .children()
            .find(|c| c.kind() == ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == ARG).collect())
            .unwrap_or_default();
        // `valueAndStep(f, optimizer)`: the optimizer is passed on.
        let stepping = which == "valueAndStep";
        let optimizer = if stepping {
            if args.len() < 2 || args[1].children().any(|c| c.kind() == NAME) {
                continue;
            }
            Some(args.remove(1).text().to_string().trim().to_string())
        } else {
            None
        };
        let (arg, wrt_arg) = match args.as_slice() {
            [arg] => (arg, None),
            [arg, w] if w.children().find(|c| c.kind() == NAME).is_some_and(|n| n.text() == "wrt") => (arg, Some(w)),
            _ => continue,
        };
        let name = arg.text().to_string().trim().to_string();
        let last = name.rsplit('.').next().unwrap_or(&name);
        let Some(sig) = sigs.get(&name).or_else(|| sigs.get(last)) else { continue };
        let mut suffix = String::new();
        let mut chosen: Option<Vec<usize>> = None;
        if let Some(w) = wrt_arg {
            // `grad(f, wrt = (0, 2))`: the gradients of those parameters
            // only, from a pullback that computes no other (27.8).
            // A wrong `wrt` is told, and the call written without it.
            if !matches!(which, "grad" | "valueAndGrad" | "vjp" | "valueAndStep") {
                errors.push((w.text_range(), format!("`{which}` takes no `wrt`")));
            } else if !local.contains(&name) {
                let why = format!(
                    "`wrt` is taken for the @Differentiable functions of this package only yet; `{name}` is imported"
                );
                errors.push((w.text_range(), why));
            } else {
                let value = w.children().find(|c| c.kind() != NAME).map(|e| e.text().to_string()).unwrap_or_default();
                let mut picked = Vec::new();
                for part in value.trim().trim_start_matches('(').trim_end_matches(')').split(',') {
                    let part = part.trim();
                    if part.is_empty() {
                        continue;
                    }
                    match part.parse::<usize>() {
                        Ok(i) if i < sig.params.len() && !sig.params[i].constant() => picked.push(i),
                        _ => {
                            picked.clear();
                            break;
                        }
                    }
                }
                picked.sort_unstable();
                picked.dedup();
                if picked.is_empty() {
                    let why = format!(
                        "`wrt` lists the positions of `{name}`'s parameters to differentiate, as `wrt = (0, 2)`; \
                         each must be a parameter with a gradient"
                    );
                    errors.push((w.text_range(), why));
                } else {
                    suffix = wrt_suffix(&picked);
                    if stepping {
                        chosen = Some(picked);
                    } else {
                        let known = wrts.entry(name.clone()).or_default();
                        if !known.contains(&picked) {
                            known.push(picked);
                        }
                    }
                }
            }
        }
        if let Some(why) = no_jvp.get(last).filter(|_| which == "jvp") {
            errors.push((call.text_range(), format!("`jvp({name})`: {why}")));
            continue;
        }
        if matches!(which, "jacobian" | "valueAndStep") && sig.params.iter().any(|t| t.list) {
            errors.push((
                call.text_range(),
                format!("`{which}` of a function of a `List<Tensor>` is not compiled yet; `{name}` takes one"),
            ));
            continue;
        }
        if which == "jacobian"
            && sig.ret.tensor
            && sig.params.iter().any(|t| t.is_value() && !all_tensors.contains(&t.elem))
        {
            errors.push((
                call.text_range(),
                format!(
                    "`jacobian` of a tensor by a value needs every field of the value to be a tensor; `{name}`'s has another"
                ),
            ));
            continue;
        }
        if which == "jacobian" && sig.params.iter().filter(|t| !t.constant()).count() != 1 {
            errors.push((
                call.text_range(),
                format!("`jacobian` takes a function of one differentiable parameter; `{name}` has several"),
            ));
            continue;
        }
        if which == "jvp" && !no_jvp.contains_key(last) && !sigs.contains_key(last) {
            continue;
        }
        if sig.ret.tensor && matches!(which, "grad" | "valueAndGrad") {
            errors.push((
                call.text_range(),
                format!("`{which}` needs a scalar result; `{name}` returns a tensor: use `vjp({name})` with a seed"),
            ));
            continue;
        }
        let mut generated = format!("{name}__{which}{suffix}");
        if let Some(opt) = &optimizer {
            let wanted =
                chosen.unwrap_or_else(|| (0..sig.params.len()).filter(|&i| !sig.params[i].constant()).collect());
            if !local.contains(&name) {
                errors.push((call.text_range(), format!("`valueAndStep` takes the @Differentiable functions of this package only yet; `{name}` is imported")));
                continue;
            }
            if sig.ret.tensor {
                errors.push((
                    call.text_range(),
                    format!("`valueAndStep` needs a scalar result; `{name}` returns a tensor"),
                ));
                continue;
            }
            let steppable = |t: &Ty| (t.tensor && t.mesh.is_none()) || (t.is_value() && all_tensors.contains(&t.elem));
            if let Some(&i) = wanted.iter().find(|&&i| !steppable(&sig.params[i])) {
                errors.push((
                    call.text_range(),
                    format!("`valueAndStep` updates `Tensor` parameters; parameter {i} of `{name}` is not one: leave it out with `wrt`"),
                ));
                continue;
            }
            let known = stepped.entry(name.clone()).or_default();
            if !known.iter().any(|(_, w)| *w == wanted) {
                known.push((suffix.clone(), wanted));
            }
            generated = format!("{generated}({opt})");
        }
        let range = call.text_range();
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
    if !files.iter().any(|p| {
        let text = p.syntax().text().to_string();
        text.contains("@Differentiable") || text.contains("@Derivative")
    }) {
        return None;
    }
    // Value parameters first: their functions are differentiated through
    // a flattened twin.
    let original = files;
    let (flat, values_text) = values::flatten(files);
    let files = &flat.files[..];
    let sigs = signatures(files);
    let returns: HashMap<String, bool> = files
        .iter()
        .filter(|p| !differentiates(p))
        .chain(files.iter().filter(|p| differentiates(p)))
        .flat_map(|p| p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL).collect::<Vec<_>>())
        .filter_map(|f| Some((name_of(&f)?, ret_of(&f).contains("Tensor<"))))
        .collect();
    if sigs.is_empty() {
        return (!flat.errors.is_empty()).then(|| (original.to_vec(), flat.errors.clone()));
    }
    let mut errors = flat.errors.clone();
    // Forward mode, `f__jvp`, for every `@Differentiable` function it can
    // differentiate; why not for the others, told where `jvp(f)` is used.
    let differentiables: Vec<(usize, SyntaxNode)> = files
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL && differentiable(n)).map(move |f| (i, f))
        })
        .collect();
    let forwardable: std::collections::HashSet<String> =
        differentiables.iter().filter_map(|(_, f)| name_of(f)).collect();
    let mut tangents: HashMap<usize, String> = HashMap::new();
    let mut no_jvp: HashMap<String, String> = HashMap::new();
    for (i, f) in &differentiables {
        match forward::jvp(f, &sigs, &returns, &forwardable) {
            Ok(text) => tangents.entry(*i).or_default().push_str(&text),
            Err((_, why)) => {
                no_jvp.insert(name_of(f).unwrap_or_default(), why);
            }
        }
    }
    // Every call site first: the `wrt`s asked for decide which variants
    // of each function's derivatives are written. A function of value
    // types is called by its own name, and has no forward mode yet.
    let mut site_sigs: HashMap<String, Signature> = HashMap::new();
    for (name, w) in &flat.wrapped {
        site_sigs.insert(name.clone(), Signature { params: w.tys(), ret: w.ret(), checkpoint: false });
        if let Some(why) = no_jvp.get(&format!("{name}__flat")).cloned() {
            no_jvp.insert(name.clone(), why);
        }
    }
    let all_tensors = values_text.all_tensors();
    let callable: std::collections::HashSet<String> =
        forwardable.iter().cloned().chain(flat.wrapped.keys().cloned()).collect();
    let mut wrts: HashMap<String, Vec<Vec<usize>>> = HashMap::new();
    let mut stepped: HashMap<String, Vec<(String, Vec<usize>)>> = HashMap::new();
    let all_sites: Vec<Vec<(TextRange, String)>> = files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut wrong = Vec::new();
            let sites = if site_sigs.is_empty() {
                call_sites(p, &sigs, &no_jvp, &forwardable, &all_tensors, &mut wrts, &mut stepped, &mut wrong)
            } else {
                let mut all = HashMap::new();
                for (k, v) in sigs.iter().chain(site_sigs.iter()) {
                    all.insert(
                        k.clone(),
                        Signature { params: v.params.clone(), ret: v.ret.clone(), checkpoint: v.checkpoint },
                    );
                }
                call_sites(p, &all, &no_jvp, &callable, &all_tensors, &mut wrts, &mut stepped, &mut wrong)
            };
            errors.extend(wrong.into_iter().map(|e| (i, e)));
            sites
        })
        .collect();
    // The `wrt`s of a function of value types are those of its twin's
    // leaves.
    for name in &flat.order {
        let w = &flat.wrapped[name];
        for picked in wrts.get(name).cloned().unwrap_or_default() {
            let known = wrts.entry(format!("{name}__flat")).or_default();
            let leaves = w.flat_wrt(&picked);
            if !known.contains(&leaves) {
                known.push(leaves);
            }
        }
        // And so are its steps.
        for (suffix, wanted) in stepped.get(name).cloned().unwrap_or_default() {
            let leaves = w.flat_wanted(&wanted);
            let sf = if suffix.is_empty() { String::new() } else { wrt_suffix(&leaves) };
            let known = stepped.entry(format!("{name}__flat")).or_default();
            if !known.iter().any(|(k, l)| *k == sf && *l == leaves) {
                known.push((sf, leaves));
            }
        }
    }

    // The functions whose pullbacks a budget measures: those a function
    // under `@MemoryBudget` calls, and those they call, of this package.
    let callees = |f: &SyntaxNode| -> Vec<String> {
        f.descendants()
            .filter(|n| n.kind() == SyntaxKind::CALL_EXPR)
            .filter_map(|c| c.children().next())
            .filter(|c| c.kind() == SyntaxKind::PATH_EXPR)
            .map(|c| c.text().to_string().trim().to_string())
            .filter(|n| forwardable.contains(n))
            .collect()
    };
    let mut sizable: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut todo: Vec<String> =
        differentiables.iter().filter(|(_, f)| memory_budget(f).is_some()).flat_map(|(_, f)| callees(f)).collect();
    while let Some(n) = todo.pop() {
        if sizable.insert(n.clone())
            && let Some((_, f)) = differentiables.iter().find(|(_, f)| name_of(f).as_deref() == Some(n.as_str()))
        {
            todo.extend(callees(f));
        }
    }
    // Each function's derivatives. A variant that gives some gradients
    // asks for the variants of the functions of its file it calls that
    // give the gradients it reads (27.8): the functions asked for new ones are
    // written again, until none is asked for.
    let mut made: Vec<Option<Result<String, Fail>>> = vec![None; differentiables.len()];
    loop {
        let mut asked: Vec<(String, Vec<usize>)> = Vec::new();
        for (k, (i, f)) in differentiables.iter().enumerate() {
            if made[k].is_some() {
                continue;
            }
            let name = name_of(f).unwrap_or_default();
            // The functions of the same file: one of another package is
            // imported, and its variants are not.
            let local: std::collections::HashSet<String> =
                differentiables.iter().filter(|(j, _)| j == i).filter_map(|(_, g)| name_of(g)).collect();
            let r = derivatives(
                f,
                &sigs,
                &returns,
                wrts.get(&name).map_or(&[][..], Vec::as_slice),
                stepped.get(&name).map_or(&[][..], Vec::as_slice),
                &sizable,
                &local,
            );
            made[k] = Some(r.map(|(text, more)| {
                asked.extend(more);
                text
            }));
        }
        let mut again = false;
        for (callee, positions) in asked {
            let known = wrts.entry(callee.clone()).or_default();
            if known.contains(&positions) {
                continue;
            }
            known.push(positions);
            again = true;
            for (k, (_, f)) in differentiables.iter().enumerate() {
                if name_of(f).as_deref() == Some(callee.as_str()) {
                    made[k] = None;
                }
            }
        }
        if !again {
            break;
        }
    }
    let out = files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let sites = &all_sites[i];
            let mut extra = String::new();
            for (k, _) in differentiables.iter().enumerate().filter(|(_, (fi, _))| *fi == i) {
                match made[k].clone().expect("written") {
                    Ok(text) => extra.push_str(&text),
                    Err(e) => errors.push((i, e)),
                }
            }
            for (of, g) in custom(p) {
                match supplied(&of, &g, files) {
                    Ok(text) => extra.push_str(&text),
                    Err(e) => errors.push((i, e)),
                }
            }
            if let Some(t) = tangents.get(&i) {
                extra.push_str(t);
            }
            for name in flat.order.iter().filter(|n| flat.wrapped[*n].file() == i) {
                let w = &flat.wrapped[name];
                let jvp = !no_jvp.contains_key(name);
                extra.push_str(&values::wrappers(name, w, None, &values_text, jvp));
                for picked in wrts.get(name).map_or(&[][..], Vec::as_slice) {
                    extra.push_str(&values::wrappers(name, w, Some(picked), &values_text, false));
                }
                for (suffix, wanted) in stepped.get(name).map_or(&[][..], Vec::as_slice) {
                    extra.push_str(&values::stepper(name, w, suffix, wanted));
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
    if std::env::var_os("DOVY_DUMP_DIFF").is_some() {
        for p in &out {
            let p: &dovy_syntax::Parse = p;
            eprintln!("{}", p.syntax().text());
        }
    }
    let errors = errors.into_iter().map(|(i, e)| (i, flat.place(i, e))).collect();
    Some((out, errors))
}

#[cfg(test)]
mod tests {
    /// The text of the function `name` in the derivatives written for `source`.
    fn written(source: &str, name: &str) -> String {
        let (files, errors) = super::with_derivatives(&[dovy_syntax::parse(source)]).expect("derivatives");
        assert!(errors.is_empty(), "{:?}", errors.iter().map(|e| &e.1.1).collect::<Vec<_>>());
        let text = files[0].syntax().text().to_string();
        let start = text.find(&format!("fun {name}(")).expect("the function is written");
        let end = text[start..].find("\n}\n").map_or(text.len(), |e| start + e);
        text[start..end].to_string()
    }

    /// A function of a value type is differentiated through a twin of
    /// its leaves, and its gradient is a value of that type.
    #[test]
    fn value_parameters_are_flattened() {
        let source = "
value Inner(a: f32, t: Tensor<f32>)
value Params(w: Tensor<f32>, inner: Inner)

@Differentiable
fun part(q: Inner, x: Tensor<f32>): f32 = (x * q.t).sum().item() * q.a

@Differentiable
fun loss(p: Params, x: Tensor<f32>, n: Int): f32 = part(p.inner, x @ p.w) + part(Inner(p.inner.a, p.w), x)

fun main() {
    print(grad(loss)(p, x, 2))
    print(grad(loss, wrt = (0))(p, x, 2))
}
";
        if std::env::var_os("DOVY_SHOW_DIFF").is_some() {
            let (files, errors) = super::with_derivatives(&[dovy_syntax::parse(source)]).expect("derivatives");
            eprintln!("{}\n{:?}", files[0].syntax().text(), errors.iter().map(|e| &e.1.1).collect::<Vec<_>>());
        }
        let twin = written(source, "loss__flat");
        assert!(twin.contains("fun loss__flat(p__w: Tensor<f32>, p__inner__a: f32, p__inner__t: Tensor<f32>, x: Tensor<f32>, n: Int): f32"), "{twin}");
        assert!(
            twin.contains("part__flat(p__inner__a, p__inner__t, x @ p__w) + part__flat(p__inner__a, p__w, x)"),
            "{twin}"
        );
        let grad = written(source, "loss__grad");
        assert!(grad.contains("loss__flat__grad(p.w, p.inner.a, p.inner.t, x, n)"), "{grad}");
        assert!(grad.contains("Params(__d.0, Inner(__d.1, __d.2))"), "{grad}");
    }

    const LAYER: &str = "
@Differentiable
fun layer(w: Tensor<f64>, b: Tensor<f64>, x: Tensor<f64>, y: Tensor<f64>): f64 {
    let h = (x @ w + b).relu()
    let d = h.tanh() - y
    return (d * d).mean().item()
}

fun main() {
    print(grad(layer, wrt = (0, 1))(w, b, x, y))
}
";

    /// The pullback reads the values its derivatives need and the shapes
    /// of the others, so those are freed when the forward pass ends.
    #[test]
    fn the_pullback_keeps_only_what_it_reads() {
        let f = written(LAYER, "layer__vjp");
        let pullback = &f[f.find("__seed").unwrap()..];
        // `x @ w` and `relu` are read for their shapes only, `d * d` not at all.
        assert!(f.contains("let __shape1 = __t1.shape"), "{f}");
        for gone in ["__t1", "__t3", "__t6"] {
            assert!(!super::mentions(pullback, gone), "{gone} is kept:\n{f}");
        }
        assert!(!pullback.contains("zerosLike()\n"), "no adjoint starts at zeros:\n{f}");
        assert!(pullback.contains("var __dy: Tensor<f64> = -("), "{f}");
    }

    /// With `wrt`, no gradient of another parameter is computed.
    #[test]
    fn gradients_not_asked_for_are_not_computed() {
        let f = written(LAYER, "layer__vjp_0_1");
        assert!(!f.contains("__dx") && !f.contains("__dy"), "{f}");
        assert!(f.contains("(__dw, __db)"), "{f}");
        let whole = written(LAYER, "layer__vjp");
        assert!(whole.contains("__dx") && whole.contains("__dy"), "{whole}");
    }

    /// With `wrt`, a call to another @Differentiable function calls its
    /// variant giving only the gradients read, in a loop too, and that
    /// variant is written.
    #[test]
    fn calls_compute_only_the_gradients_read() {
        let source = "
import math.diff.{grad}
import tensor.{Tensor}

@Differentiable
fun inner(x: Tensor<f64>, w: Tensor<f64>, m: Tensor<f64>, s: f64): Tensor<f64> = (x @ w * s + m).tanh()

@Differentiable
fun outer(w: Tensor<f64>, x: Tensor<f64>, m: Tensor<f64>, s: f64, steps: Int): f64 {
    var h = x
    for i in 0..<steps {
        h = inner(h, w, m, s)
    }
    return h.sum().item()
}

fun main(w: Tensor<f64>, x: Tensor<f64>, m: Tensor<f64>) {
    print(grad(outer, wrt = 0)(w, x, m, 2.0, 3))
}
";
        // The whole function: its loop's `}` starts a line.
        let (files, _) = super::with_derivatives(&[dovy_syntax::parse(source)]).expect("derivatives");
        let text = files[0].syntax().text().to_string();
        let whole_of = |name: &str| {
            let start = text.find(&format!("fun {name}(")).expect("the function is written");
            let end = text[start..].find("\n    })\n}\n").map_or(text.len(), |e| start + e);
            text[start..end].to_string()
        };
        let f = whole_of("outer__vjp_0");
        assert!(f.contains("= inner__vjp_0_1(__s"), "{f}");
        assert!(f.contains("List<(Tensor<f64>) -> (Tensor<f64>, Tensor<f64>)>"), "{f}");
        assert!(!f.contains("__dm") && !f.contains("__ds ") && !f.contains(".2") && !f.contains(".3"), "{f}");
        let g = written(source, "inner__vjp_0_1");
        assert!(!g.contains("__dm") && !g.contains("__ds"), "{g}");
        let whole = whole_of("outer__vjp");
        assert!(whole.contains("= inner__vjp(__s") && whole.contains("__dm"), "{whole}");
    }

    /// `valueAndStep`: each gradient goes to the optimizer right after
    /// the statement that completes it, before the backward pass goes on.
    #[test]
    fn the_optimizer_takes_each_gradient_once_complete() {
        let source = LAYER.replace("grad(layer, wrt = (0, 1))", "valueAndStep(layer, opt, wrt = (0, 1))");
        let f = written(&source, "layer__valueAndStep_0_1");
        let lines: Vec<&str> = f.lines().map(str::trim).collect();
        let at = |s: &str| lines.iter().position(|l| l.starts_with(s)).unwrap_or_else(|| panic!("no `{s}`:\n{f}"));
        assert_eq!(at("__opt.update(1, __db)"), at("var __db: ") + 1, "{f}");
        assert_eq!(at("__opt.update(0, __dw)"), at("var __dw: ") + 1, "{f}");
        assert!(at("__opt.update(1, __db)") < at("var __dw: "), "{f}");
        assert!(!f.contains("__dx"), "{f}");
    }
}
