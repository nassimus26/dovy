// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Differentiable` functions of value types made of differentiable
//! fields (27.8), by flattening. For `@Differentiable fun f(p: Params,
//! x: Tensor<f32>)` with `value Params(w: Tensor<f32>, b: f32)`, the file
//! gets `f__flat(p__w: Tensor<f32>, p__b: f32, x: Tensor<f32>)`, the same
//! body with `p.w` read as `p__w`, which the rest of the transform
//! differentiates like any other function; `f` itself is no longer marked,
//! and `f__vjp`, `f__grad` and `f__valueAndGrad` call those of `f__flat`
//! and give the gradient of `p` as a `Params`. A value type's fields may
//! be value types too. In the body a value parameter is read through its
//! fields, or passed whole (or one of its value fields, or a constructor
//! call `Params(...)`) to another such function.
//!
//! The annotation of `f` is replaced by spaces and the new functions are
//! written after the file's text, so every position in the file stays
//! where it was; an error in a `__flat` function is told at `f`'s name.

use std::collections::HashMap;

use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

use super::{Fail, Ty, name_of, params_of, public, ret_of, wrt_suffix};

/// A parameter of a flattened function: as written, and its leaves (one
/// for a parameter that is not a value).
pub(super) struct Param {
    name: String,
    ty: String,
    /// The value type's name, or None.
    value: Option<String>,
    /// Name and type of each leaf, in the order of the fields.
    leaves: Vec<(String, Ty)>,
}

/// A function whose derivatives go through its `__flat` twin.
pub(super) struct Wrapped {
    pub(super) params: Vec<Param>,
    ret: Ty,
    vis: &'static str,
    /// The file it is declared in.
    file: usize,
}

impl Wrapped {
    /// Its parameters as `call_sites` sees them: a value parameter is a
    /// `Ty` named after its type, with a gradient of that type.
    pub(super) fn tys(&self) -> Vec<Ty> {
        self.params
            .iter()
            .map(|p| match &p.value {
                Some(v) => Ty { elem: v.clone(), tensor: false, mesh: None, list: false },
                None => p.leaves[0].1.clone(),
            })
            .collect()
    }

    pub(super) fn ret(&self) -> Ty {
        self.ret.clone()
    }

    /// The positions of the twin's parameters each of `picked` stands for.
    pub(super) fn flat_wrt(&self, picked: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = 0;
        for (i, p) in self.params.iter().enumerate() {
            if picked.contains(&i) {
                out.extend(at..at + p.leaves.len());
            }
            at += p.leaves.len();
        }
        out
    }
}

/// The files with value parameters flattened.
pub(super) struct Flattened {
    pub(super) files: Vec<dovy_syntax::Parse>,
    pub(super) wrapped: HashMap<String, Wrapped>,
    /// The names of `wrapped`, in the order of the files.
    pub(super) order: Vec<String>,
    /// Per file: the range of each twin, and the name of its function.
    spans: Vec<Vec<(usize, usize, TextRange)>>,
    pub(super) errors: Vec<(usize, Fail)>,
}

impl Flattened {
    /// An error found in a twin, told at its function's name.
    pub(super) fn place(&self, file: usize, e: Fail) -> Fail {
        let (range, why) = e;
        let start = usize::from(range.start());
        for &(from, to, name) in &self.spans[file] {
            if start >= from && start < to {
                return (name, why);
            }
        }
        (range, why)
    }
}

/// The value types of the files whose fields are all differentiable: by
/// name, each field's name and the text of its type.
fn value_types(files: &[dovy_syntax::Parse]) -> HashMap<String, Vec<(String, String)>> {
    let mut all: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for p in files {
        for v in p.syntax().children().filter(|n| n.kind() == SyntaxKind::VALUE_DECL) {
            let Some(name) = name_of(&v) else { continue };
            let Some(header) = v.children().find(|c| c.kind() == SyntaxKind::HEADER) else { continue };
            let fields: Vec<(String, String)> = header
                .children()
                .filter(|f| f.kind() == SyntaxKind::FIELD)
                .map(|f| {
                    let n = f.children().find(|c| c.kind() == SyntaxKind::NAME).map(|n| n.text().to_string());
                    let t = f.children().find(|c| c.kind() == SyntaxKind::PATH_TYPE).map(|t| t.text().to_string());
                    (n.unwrap_or_default(), t.unwrap_or_default().chars().filter(|c| !c.is_whitespace()).collect())
                })
                .collect();
            if !fields.is_empty() {
                all.insert(name, fields);
            }
        }
    }
    // Keep those whose fields are differentiable or such value types.
    let mut kept: HashMap<String, Vec<(String, String)>> = HashMap::new();
    loop {
        let before = kept.len();
        for (name, fields) in &all {
            if kept.contains_key(name) {
                continue;
            }
            let ok = fields.iter().all(|(_, t)| {
                Ty::parse(t).is_some_and(|t| !t.constant() && t.mesh.is_none()) || kept.contains_key(t.as_str())
            });
            if ok {
                kept.insert(name.clone(), fields.clone());
            }
        }
        if kept.len() == before {
            return kept;
        }
    }
}

/// The leaves of `prefix`, of value type `ty`: `p__w` and so on.
fn leaves(prefix: &str, ty: &str, values: &HashMap<String, Vec<(String, String)>>, out: &mut Vec<(String, Ty)>) {
    for (field, t) in &values[ty] {
        let name = format!("{prefix}__{field}");
        if values.contains_key(t.as_str()) {
            leaves(&name, t, values, out);
        } else if let Some(t) = Ty::parse(t) {
            out.push((name, t));
        }
    }
}

/// `Ty(a, Inner(b, c))` of value type `ty`, from its leaves' texts in order.
fn pack(ty: &str, values: &HashMap<String, Vec<(String, String)>>, parts: &mut std::slice::Iter<'_, String>) -> String {
    let mut args = Vec::new();
    for (_, t) in &values[ty] {
        if values.contains_key(t.as_str()) {
            args.push(pack(t, values, parts));
        } else {
            args.push(parts.next().cloned().unwrap_or_default());
        }
    }
    format!("{ty}({})", args.join(", "))
}

/// What an expression of a twin's body is, read through a value
/// parameter.
enum Reading {
    /// A leaf: the twin's parameter that holds it.
    Leaf(String),
    /// A value: its type and the prefix of its leaves.
    Value(String, String),
    /// Not a read of a value parameter.
    Other,
}

struct Rewriter<'a> {
    values: &'a HashMap<String, Vec<(String, String)>>,
    /// The function's value parameters: name and type.
    params: HashMap<String, String>,
    /// The flattened functions: the value type of each parameter.
    wrapped: &'a HashMap<String, Vec<Option<String>>>,
}

impl Rewriter<'_> {
    fn reading(&self, n: &SyntaxNode) -> Reading {
        let path = match path_of(n) {
            Some(p) => p,
            None => return Reading::Other,
        };
        let Some(mut ty) = self.params.get(&path[0]).cloned() else { return Reading::Other };
        let mut prefix = path[0].clone();
        for field in &path[1..] {
            let Some((_, t)) = self.values[&ty].iter().find(|(f, _)| f == field) else { return Reading::Other };
            prefix = format!("{prefix}__{field}");
            if self.values.contains_key(t.as_str()) {
                ty = t.clone();
            } else {
                return if field == path.last().unwrap() { Reading::Leaf(prefix) } else { Reading::Other };
            }
        }
        Reading::Value(ty, prefix)
    }

    /// The text of `n` with reads of value parameters flattened.
    fn text(&self, n: &SyntaxNode) -> Result<String, Fail> {
        match self.reading(n) {
            Reading::Leaf(name) => return Ok(name),
            Reading::Value(ty, _) => {
                let shown = n.text().to_string();
                return Err((
                    n.text_range(),
                    format!(
                        "`{shown}` is a `{ty}`: in a @Differentiable function, read a value parameter through its \
                         fields, or pass it whole to another @Differentiable function"
                    ),
                ));
            }
            Reading::Other => {}
        }
        if n.kind() == SyntaxKind::CALL_EXPR
            && let Some(callee) = n.children().next()
            && callee.kind() == SyntaxKind::PATH_EXPR
            && let Some(kinds) = self.wrapped.get(callee.text().to_string().trim())
        {
            return self.call(n, &callee.text().to_string(), kinds);
        }
        self.joined(n)
    }

    /// The text of `n` with the text of each node inside rewritten.
    fn joined(&self, n: &SyntaxNode) -> Result<String, Fail> {
        let start = usize::from(n.text_range().start());
        let whole = n.text().to_string();
        let mut out = String::new();
        let mut at = 0;
        for c in n.children() {
            let r = c.text_range();
            let (from, to) = (usize::from(r.start()) - start, usize::from(r.end()) - start);
            out.push_str(&whole[at..from]);
            out.push_str(&self.text(&c)?);
            at = to;
        }
        out.push_str(&whole[at..]);
        Ok(out)
    }

    /// A call to a flattened function: its twin, each value argument
    /// spread into its leaves.
    fn call(&self, n: &SyntaxNode, callee: &str, kinds: &[Option<String>]) -> Result<String, Fail> {
        let args: Vec<SyntaxNode> = n
            .children()
            .find(|c| c.kind() == SyntaxKind::ARG_LIST)
            .map(|l| l.children().filter(|a| a.kind() == SyntaxKind::ARG).collect())
            .unwrap_or_default();
        let callee = callee.trim();
        if args.len() != kinds.len() || args.iter().any(|a| a.children().any(|c| c.kind() == SyntaxKind::NAME)) {
            return Err((
                n.text_range(),
                format!(
                    "`{callee}` takes a value type: in a @Differentiable function, pass each of its arguments by position"
                ),
            ));
        }
        let mut parts = Vec::new();
        for (a, kind) in args.iter().zip(kinds) {
            let Some(e) = a.children().next() else { continue };
            match kind {
                Some(ty) => self.spread(&e, ty, &mut parts)?,
                None => parts.push(self.text(&e)?),
            }
        }
        Ok(format!("{callee}__flat({})", parts.join(", ")))
    }

    /// The leaves of `e`, a value of type `ty`: a value parameter or one
    /// of its value fields, or a constructor call.
    fn spread(&self, e: &SyntaxNode, ty: &str, parts: &mut Vec<String>) -> Result<(), Fail> {
        if let Reading::Value(t, prefix) = self.reading(e)
            && t == ty
        {
            let mut ls = Vec::new();
            leaves(&prefix, ty, self.values, &mut ls);
            parts.extend(ls.into_iter().map(|(n, _)| n));
            return Ok(());
        }
        if e.kind() == SyntaxKind::CALL_EXPR
            && e.children().next().is_some_and(|c| c.kind() == SyntaxKind::PATH_EXPR && c.text() == ty)
        {
            let args: Vec<SyntaxNode> = e
                .children()
                .find(|c| c.kind() == SyntaxKind::ARG_LIST)
                .map(|l| l.children().filter(|a| a.kind() == SyntaxKind::ARG).collect())
                .unwrap_or_default();
            let fields = &self.values[ty];
            if args.len() == fields.len() && args.iter().all(|a| !a.children().any(|c| c.kind() == SyntaxKind::NAME)) {
                for (a, (_, t)) in args.iter().zip(fields) {
                    let Some(x) = a.children().next() else { continue };
                    if self.values.contains_key(t.as_str()) {
                        self.spread(&x, t, parts)?;
                    } else {
                        parts.push(self.text(&x)?);
                    }
                }
                return Ok(());
            }
        }
        Err((
            e.text_range(),
            format!(
                "a `{ty}` passed to a @Differentiable function must be a value parameter, one of its fields, or \
                 `{ty}(...)` with every field by position"
            ),
        ))
    }
}

/// `p`, `p.a` or `p.a.b`: the names, when `n` is such a path.
fn path_of(n: &SyntaxNode) -> Option<Vec<String>> {
    match n.kind() {
        SyntaxKind::PATH_EXPR => {
            let t = n.text().to_string();
            let t = t.trim();
            (!t.contains('.') && !t.is_empty()).then(|| vec![t.to_string()])
        }
        SyntaxKind::FIELD_EXPR => {
            let mut out = path_of(&n.children().next()?)?;
            out.push(n.children().filter(|c| c.kind() == SyntaxKind::NAME_REF).last()?.text().to_string());
            Some(out)
        }
        _ => None,
    }
}

/// The derivatives of `f`, through those of its twin, for `picked`
/// parameters (None: all that have one).
pub(super) fn wrappers(
    name: &str,
    w: &Wrapped,
    picked: Option<&[usize]>,
    values_text: &ValuesText,
    jvp: bool,
) -> String {
    let all: Vec<usize> = (0..w.params.len()).filter(|&i| !w.params[i].leaves.iter().all(|l| l.1.constant())).collect();
    let chosen: Vec<usize> = picked.map_or(all, <[usize]>::to_vec);
    let flat = w.flat_wrt(&chosen);
    let flat_diff: Vec<usize> = flat.iter().copied().filter(|&i| !w.flat_ty(i).constant()).collect();
    let (so, sf) = match picked {
        Some(p) => (wrt_suffix(p), wrt_suffix(&flat_diff)),
        None => (String::new(), String::new()),
    };
    let sig: Vec<String> = w.params.iter().map(|p| format!("{}: {}", p.name, p.ty)).collect();
    let sig = sig.join(", ");
    let mut args = Vec::new();
    for p in &w.params {
        match &p.value {
            Some(_) => args.extend(p.leaves.iter().map(|(l, _)| {
                // `p__a__b` is read as `p.a.b`.
                let rest = &l[p.name.len()..];
                format!("{}{}", p.name, rest.replace("__", "."))
            })),
            None => args.push(p.name.clone()),
        }
    }
    let args = args.join(", ");
    let element = |k: usize| if flat_diff.len() == 1 { "__d".to_string() } else { format!("__d.{k}") };
    let mut k = 0;
    let mut grads = Vec::new();
    let mut tys = Vec::new();
    for &i in &chosen {
        let p = &w.params[i];
        match &p.value {
            Some(v) => {
                let parts: Vec<String> = p
                    .leaves
                    .iter()
                    .map(|_| {
                        let e = element(k);
                        k += 1;
                        e
                    })
                    .collect();
                grads.push(pack(v, &values_text.0, &mut parts.iter()));
                tys.push(v.clone());
            }
            None => {
                grads.push(element(k));
                k += 1;
                tys.push(p.leaves[0].1.text());
            }
        }
    }
    let one = |xs: &[String]| if xs.len() == 1 { xs[0].clone() } else { format!("({})", xs.join(", ")) };
    let (grads, grads_ty) = (one(&grads), one(&tys));
    let ret = w.ret.text();
    let vis = w.vis;
    let mut out = String::new();
    out.push_str(&format!(
        "\n{vis} fun {name}__vjp{so}({sig}): ({ret}, ({ret}) -> {grads_ty}) {{\n    let (__y, __pb) = {name}__flat__vjp{sf}({args})\n    return (__y, {{ __g ->\n        let __d = __pb(__g)\n        {grads}\n    }})\n}}\n"
    ));
    if !w.ret.tensor {
        out.push_str(&format!(
            "\n{vis} fun {name}__grad{so}({sig}): {grads_ty} {{\n    let __d = {name}__flat__grad{sf}({args})\n    return {grads}\n}}\n"
        ));
        out.push_str(&format!(
            "\n{vis} fun {name}__valueAndGrad{so}({sig}): ({ret}, {grads_ty}) {{\n    let (__y, __d) = {name}__flat__valueAndGrad{sf}({args})\n    return (__y, {grads})\n}}\n"
        ));
    }
    if picked.is_some() {
        return out;
    }
    // Forward mode: the tangent of a value is a value of its type.
    if jvp {
        let mut sig_t = vec![sig.clone()];
        let mut args_t = vec![args.clone()];
        for p in w.params.iter().filter(|p| !p.leaves.iter().all(|l| l.1.constant())) {
            let d = format!("__d{}", p.name.trim_start_matches("__"));
            sig_t.push(format!("{d}: {}", p.ty));
            match &p.value {
                Some(_) => {
                    args_t.extend(p.leaves.iter().map(|(l, _)| format!("{d}{}", l[p.name.len()..].replace("__", "."))))
                }
                None => args_t.push(d),
            }
        }
        out.push_str(&format!(
            "\n{vis} fun {name}__jvp({}): ({ret}, {ret}) {{\n    return {name}__flat__jvp({})\n}}\n",
            sig_t.join(", "),
            args_t.join(", ")
        ));
    }
    // `jacobian` of a function of one value: a value of its type, each
    // field the jacobian of the result by that field.
    if let [i] = chosen[..]
        && let Some(v) = &w.params[i].value
        && (!w.ret.tensor || values_text.all_tensors().contains(v))
    {
        let leaves = w.params[i].leaves.len();
        let jac: Vec<String> = if w.ret.tensor {
            (0..leaves).map(|k| format!("__y.stacked(__r{k})")).collect()
        } else {
            (0..leaves).map(element).collect()
        };
        let jac = pack(v, &values_text.0, &mut jac.iter());
        out.push_str(&format!(
            "\n{vis} fun {name}__jacobian({sig}): {v} {{\n    let (__y, __pb) = {name}__flat__vjp({args})\n"
        ));
        if w.ret.tensor {
            for (k, (_, t)) in w.params[i].leaves.iter().enumerate() {
                out.push_str(&format!("    var __r{k}: List<{}> = []\n", t.text()));
            }
            out.push_str("    for __i in 0..<__y.count {\n        let __d = __pb(__y.basis(__i))\n");
            for k in 0..leaves {
                out.push_str(&format!("        __r{k}.add({})\n", element(k)));
            }
            out.push_str("    }\n");
        } else {
            out.push_str("    let __d = __pb(1.0)\n");
        }
        out.push_str(&format!("    return {jac}\n}}\n"));
    }
    out
}

/// `valueAndStep(f, opt)` of a function of value types: through the
/// twin's, the optimizer given the leaves in order.
pub(super) fn stepper(name: &str, w: &Wrapped, suffix: &str, wanted: &[usize]) -> String {
    let flat = w.flat_wanted(wanted);
    let sf = if suffix.is_empty() { String::new() } else { wrt_suffix(&flat) };
    let sig: Vec<String> = w.params.iter().map(|p| format!("{}: {}", p.name, p.ty)).collect();
    let types: Vec<String> = w.params.iter().map(|p| p.ty.clone()).collect();
    let mut args = Vec::new();
    for p in &w.params {
        match &p.value {
            Some(_) => {
                args.extend(p.leaves.iter().map(|(l, _)| format!("{}{}", p.name, l[p.name.len()..].replace("__", "."))))
            }
            None => args.push(p.name.clone()),
        }
    }
    let (vis, ret) = (w.vis, w.ret.text());
    format!(
        "\n{vis} fun {name}__valueAndStep{suffix}(__opt: any ParameterUpdater<Tensor<{}>>): ({}) -> {ret} {{\n    let __step = {name}__flat__valueAndStep{sf}(__opt)\n    return {{ {} -> __step({}) }}\n}}\n",
        w.ret.elem,
        types.join(", "),
        sig.join(", "),
        args.join(", ")
    )
}

impl ValuesText {
    /// The value types whose leaves are all tensors.
    pub(super) fn all_tensors(&self) -> std::collections::HashSet<String> {
        self.0
            .keys()
            .filter(|v| {
                let mut ls = Vec::new();
                leaves("x", v, &self.0, &mut ls);
                ls.iter().all(|(_, t)| t.tensor && t.mesh.is_none())
            })
            .cloned()
            .collect()
    }
}

/// The value types, kept for the wrappers.
pub(super) struct ValuesText(HashMap<String, Vec<(String, String)>>);

impl Wrapped {
    /// The twin's parameter positions for `wanted`, its own differentiable
    /// leaves only.
    pub(super) fn flat_wanted(&self, wanted: &[usize]) -> Vec<usize> {
        self.flat_wrt(wanted).into_iter().filter(|&i| !self.flat_ty(i).constant()).collect()
    }

    fn flat_ty(&self, i: usize) -> Ty {
        self.params.iter().flat_map(|p| p.leaves.iter()).nth(i).map(|l| l.1.clone()).unwrap()
    }

    pub(super) fn file(&self) -> usize {
        self.file
    }
}

/// Flatten the value parameters of the files' `@Differentiable` functions.
pub(super) fn flatten(files: &[dovy_syntax::Parse]) -> (Flattened, ValuesText) {
    let values = value_types(files);
    let mut wrapped: HashMap<String, Wrapped> = HashMap::new();
    let mut kinds: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let mut found: Vec<(usize, SyntaxNode)> = Vec::new();
    if !values.is_empty() {
        for (i, p) in files.iter().enumerate() {
            for f in p.syntax().children().filter(|n| n.kind() == SyntaxKind::FUN_DECL && super::differentiable(n)) {
                let ps = params_of(&f);
                let ty_of = |t: &str| -> String { t.chars().filter(|c| !c.is_whitespace()).collect() };
                if !ps.iter().any(|(_, t)| values.contains_key(&ty_of(t))) {
                    continue;
                }
                let Some(ret) = Ty::parse(&ret_of(&f)).filter(|t| !t.constant()) else { continue };
                let Some(name) = name_of(&f) else { continue };
                let mut params = Vec::new();
                for (pn, t) in &ps {
                    let t = ty_of(t);
                    if values.contains_key(&t) {
                        let mut ls = Vec::new();
                        leaves(pn, &t, &values, &mut ls);
                        params.push(Param { name: pn.clone(), ty: t.clone(), value: Some(t), leaves: ls });
                    } else {
                        // Not differentiable: the twin's own check tells it.
                        let leaf =
                            Ty::parse(&t).unwrap_or(Ty { elem: t.clone(), tensor: false, mesh: None, list: false });
                        params.push(Param { name: pn.clone(), ty: t, value: None, leaves: vec![(pn.clone(), leaf)] });
                    }
                }
                kinds.insert(name.clone(), params.iter().map(|p| p.value.clone()).collect());
                let vis = if public(&f) { "pub" } else { "internal" };
                wrapped.insert(name, Wrapped { params, ret, vis, file: i });
                found.push((i, f));
            }
        }
    }
    let mut out = Flattened {
        files: files.to_vec(),
        wrapped,
        order: Vec::new(),
        spans: vec![Vec::new(); files.len()],
        errors: Vec::new(),
    };
    if found.is_empty() {
        return (out, ValuesText(values));
    }
    for (i, p) in files.iter().enumerate() {
        let mine: Vec<&SyntaxNode> = found.iter().filter(|(fi, _)| *fi == i).map(|(_, f)| f).collect();
        if mine.is_empty() {
            continue;
        }
        let mut text = p.syntax().text().to_string();
        let mut twins = String::new();
        for f in &mine {
            // The function itself is no longer differentiated.
            for a in f.children().filter(|a| a.kind() == SyntaxKind::ANNOTATION) {
                if a.text().to_string().trim() == "@Differentiable" {
                    let r = a.text_range();
                    let (from, to) = (usize::from(r.start()), usize::from(r.end()));
                    let blank: String = text[from..to].chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect();
                    text.replace_range(from..to, &blank);
                }
            }
        }
        for f in &mine {
            let name = name_of(f).unwrap_or_default();
            let w = &out.wrapped[&name];
            let rw = Rewriter {
                values: &values,
                params: w.params.iter().filter_map(|p| Some((p.name.clone(), p.value.clone()?))).collect(),
                wrapped: &kinds,
            };
            let name_range =
                f.children().find(|c| c.kind() == SyntaxKind::NAME).map_or(f.text_range(), |n| n.text_range());
            let mut twin = String::new();
            let start = usize::from(f.text_range().start());
            let whole = f.text().to_string();
            let mut at = 0;
            let mut failed = None;
            for c in f.children() {
                let r = c.text_range();
                let (from, to) = (usize::from(r.start()) - start, usize::from(r.end()) - start);
                twin.push_str(&whole[at..from]);
                at = to;
                match c.kind() {
                    SyntaxKind::NAME => twin.push_str(&format!("{name}__flat")),
                    SyntaxKind::PARAM_LIST => {
                        let flat: Vec<String> = w
                            .params
                            .iter()
                            .flat_map(|p| match &p.value {
                                Some(_) => {
                                    p.leaves.iter().map(|(l, t)| format!("{l}: {}", t.text())).collect::<Vec<_>>()
                                }
                                None => vec![format!("{}: {}", p.name, p.ty)],
                            })
                            .collect();
                        twin.push_str(&format!("({})", flat.join(", ")));
                    }
                    SyntaxKind::FUN_BODY => match rw.text(&c) {
                        Ok(t) => twin.push_str(&t),
                        Err(e) => {
                            failed = Some(e);
                            break;
                        }
                    },
                    _ => twin.push_str(&c.text().to_string()),
                }
            }
            if let Some(e) = failed {
                out.errors.push((i, e));
                out.wrapped.remove(&name);
                continue;
            }
            out.order.push(name.clone());
            twin.push_str(&whole[at..]);
            let from = text.len() + twins.len() + 2;
            twins.push_str("\n\n");
            twins.push_str(&twin);
            twins.push('\n');
            out.spans[i].push((from, text.len() + twins.len(), name_range));
        }
        text.push_str(&twins);
        let full = dovy_syntax::parse(&text);
        out.files[i] = if full.errors().is_empty() { full } else { dovy_syntax::parse_snippet(&text) };
    }
    (out, ValuesText(values))
}
