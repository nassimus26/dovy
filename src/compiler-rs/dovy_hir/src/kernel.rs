// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions (chapter 27.7). A kernel's first parameter is the
//! `gpu.Thread` it runs as; next to it the compiler declares, written as
//! Dovy source and checked like the rest:
//!
//! - `launchName(params..., on: Device, threads: Int, block: Int = 0)`,
//!   which runs the kernel on a device: on the CPU by calling it once per
//!   thread, elsewhere through `Device.run` with its arguments packed;
//! - `__kernelPtx_name()`, `__kernelMsl_name()`, `__kernelHsaco_name()`
//!   and `__kernelSpirv_name()`, whose text the build replaces with the
//!   kernel's PTX, Metal source, AMD code objects and SPIR-V once the
//!   program is lowered (the `dovy_codegen_gpu` crate).
//!
//! The file of a kernel sees the `gpu` package as `__gpu`, which the
//! generated functions name, whatever the file imports itself.
//!
//! `@Kernel(variantOf = base, on = Cuda, minCapability = sm_90)` declares
//! a variant of another kernel of the same file, with the same
//! parameters: it has no launcher of its own, and `base`'s launcher runs
//! it on a device of that backend (of that capability or a later one),
//! the most specific variant first, and `base` on any other. The code of
//! a variant is made as any kernel's, but for one on the CPU, which is
//! only called.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Source, Vis, child, fun_signature, name_of, vis_of};
use crate::{Annotated, Diagnostic, ExprKind, FuncId, FuncKind, Hir, Ty};
use std::collections::HashMap;

/// The name under which a kernel's file sees the `gpu` package.
pub(crate) const GPU_ALIAS: &str = "__gpu";

/// The text the stub of a kernel's PTX (`ptx`), Metal source (`msl`) or
/// AMD code objects (`hsaco`)
/// gives until the build replaces it.
pub fn placeholder(what: &str, kernel: &str) -> String {
    format!("@@dovy-kernel:{what}:{kernel}@@")
}

/// Whether `decl` is marked `@Kernel`.
pub(crate) fn is_kernel(decl: &SyntaxNode) -> bool {
    decl.kind() == FUN_DECL
        && decl
            .children()
            .filter(|n| n.kind() == ANNOTATION)
            .any(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Kernel"))
}

/// The backends a kernel variant may name with `on`.
pub const BACKENDS: [&str; 6] = ["Cpu", "Cuda", "Rocm", "Metal", "Vulkan", "WebGpu"];

/// The arguments of the annotation `ann` on `decl`, as written: each
/// name and its value, a string without its quotes.
fn annotation_args(decl: &SyntaxNode, ann: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        if !a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == ann) {
            continue;
        }
        let Some(list) = a.children().find(|n| n.kind() == ARG_LIST) else { continue };
        for arg in list.children().filter(|n| n.kind() == ARG) {
            let name = arg.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()).unwrap_or_default();
            let value = arg.children().find(|n| n.kind() != NAME).map(|n| n.text().to_string()).unwrap_or_default();
            out.push((name, value.trim_matches('"').to_string()));
        }
    }
    out
}

/// `sm_90` as 90, the major version times ten plus the minor.
pub fn capability_number(text: &str) -> Option<u32> {
    let digits = text.strip_prefix("sm_")?;
    if digits.len() < 2 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// What `@Kernel` says of a kernel: the kernel it is a variant of, the
/// backend and the capability (0 for none), or why it is wrong.
fn variant_of(decl: &SyntaxNode) -> Result<(String, String, u32), String> {
    backend_args(decl, "Kernel", "variantOf")
}

/// The base named by `key`, the backend and the capability of the
/// annotation `ann` on `decl`, as `variant_of`.
fn backend_args(decl: &SyntaxNode, ann: &str, key: &str) -> Result<(String, String, u32), String> {
    let (mut base, mut on, mut cap) = (String::new(), String::new(), String::new());
    for (name, value) in annotation_args(decl, ann) {
        match name.as_str() {
            n if n == key => base = value,
            "on" => on = value,
            "minCapability" => cap = value,
            // The checks of annotations report the rest.
            _ => {}
        }
    }
    if base.is_empty() {
        if !on.is_empty() || !cap.is_empty() {
            return Err(format!("`on` and `minCapability` go with `{key}`"));
        }
        return Ok((base, on, 0));
    }
    if !BACKENDS.contains(&on.as_str()) {
        return Err(format!(
            "`on = {on}` names no backend: write `Cpu`, `Cuda`, `Rocm`, `Metal`, `Vulkan` or `WebGpu`"
        ));
    }
    let mut number = 0;
    if !cap.is_empty() {
        match capability_number(&cap) {
            Some(n) if on == "Cuda" => number = n,
            _ => return Err("`minCapability` goes with `on = Cuda`, written as `sm_90`".into()),
        }
    }
    Ok((base, on, number))
}

/// The written types of the parameters of `decl` after its first.
fn param_types(decl: &SyntaxNode) -> Vec<String> {
    params_from(decl, 1)
}

/// The written types of the parameters of `decl`, from the one at `skip`.
fn params_from(decl: &SyntaxNode, skip: usize) -> Vec<String> {
    child(decl, PARAM_LIST)
        .map(|l| {
            l.children()
                .filter(|p| p.kind() == PARAM)
                .skip(skip)
                .map(|p| crate::collect::written_type(&p).map(|t| t.text().to_string()).unwrap_or_default())
                .collect()
        })
        .unwrap_or_default()
}

/// The kernel `base` of the file `root`, not itself a variant.
fn base_kernel(root: &SyntaxNode, base: &str) -> Option<SyntaxNode> {
    root.children().find(|d| {
        is_kernel(d) && name_of(d).is_some_and(|(n, _)| n == base) && variant_of(d).is_ok_and(|v| v.0.is_empty())
    })
}

/// Why the variant `decl` of `base` is wrong, if it is.
fn variant_problem(root: &SyntaxNode, decl: &SyntaxNode, name: &str, base: &str) -> Option<String> {
    let Some(b) = base_kernel(root, base) else {
        return Some(format!("kernel `{name}` is a variant of `{base}`, which is no other `@Kernel` of this file"));
    };
    if param_types(&b) != param_types(decl) {
        return Some(format!("kernel `{name}` takes the parameters of `{base}`, the kernel it is a variant of"));
    }
    None
}

/// The variants of kernel `name` in the file `root`, the most specific
/// first: by backend, then the highest capability.
fn variants(root: &SyntaxNode, name: &str) -> Vec<(String, String, u32)> {
    let mut out: Vec<(String, String, u32)> = Vec::new();
    for d in root.children().filter(is_kernel) {
        let Some((vname, _)) = name_of(&d) else { continue };
        let Ok((base, on, cap)) = variant_of(&d) else { continue };
        if base != name || variant_problem(root, &d, &vname, &base).is_some() {
            continue;
        }
        out.push((vname, on, cap));
    }
    let rank = |v: &(String, String, u32)| (BACKENDS.iter().position(|b| *b == v.1).unwrap_or(0), u32::MAX - v.2);
    out.sort_by_key(rank);
    out
}

/// The name of the launch function of kernel `name`: `launchSaxpy`.
pub fn launcher_name(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => format!("launch{}{}", c.to_uppercase(), chars.as_str()),
        None => "launch".to_string(),
    }
}

/// Whether `ty` is the type `name` of the `gpu` package, as `file` sees it.
/// How the generated functions of `file` name the `gpu` package's types:
/// through `__gpu`, or directly in the package itself.
fn gpu_prefix(cx: &Cx, file: usize) -> &'static str {
    if cx.pkgs.find_from(file, "gpu") == Some(cx.pkgs.pkg_of(file)) { "" } else { "__gpu." }
}

fn is_gpu_type(cx: &Cx, file: usize, ty: Ty, name: &str) -> bool {
    let Some((adt, _)) = cx.hir.adt_of(ty) else { return false };
    let Some(pkg) = cx.pkgs.find_from(file, "gpu") else { return false };
    matches!(cx.pkgs.items[pkg].get(name), Some(crate::collect::Item::Adt(a)) if *a == adt)
}

/// Whether kernel `decl`, whose `Thread` parameter is `thread`, calls
/// `thread.sync()` and `thread.shared<T>(n)` in its own body.
pub fn block_calls(decl: &SyntaxNode, thread: &str) -> (bool, bool) {
    let text = decl.text().to_string();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    (compact.contains(&format!("{thread}.sync()")), compact.contains(&format!("{thread}.shared<")))
}

/// Declare the launcher and the code stubs of kernel `id`, declared by
/// `decl` in `file`.
pub(crate) fn expand(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: FuncId) {
    let Some((name, at)) = name_of(decl) else { return };
    let def = cx.hir.funcs[id.0 as usize].clone();
    let refuse = |cx: &mut Cx, range: TextRange, why: String, help: &str| {
        cx.error(file, range, why, (!help.is_empty()).then(|| help.to_string()));
    };
    let root = decl.ancestors().last().unwrap_or_else(|| decl.clone());
    let (base, on) = match variant_of(decl) {
        Ok(v) => (v.0, v.1),
        Err(why) => return refuse(cx, at, why, ""),
    };
    if !base.is_empty()
        && let Some(why) = variant_problem(&root, decl, &name, &base)
    {
        return refuse(cx, at, why, "");
    }
    if !def.generics.is_empty() {
        return refuse(cx, at, format!("kernel `{name}` cannot be generic"), "write one kernel per element type");
    }
    if def.ret != Ty::Unit {
        return refuse(cx, at, format!("kernel `{name}` returns nothing"), "write its results to a `GpuSlice`");
    }
    let params: Vec<SyntaxNode> =
        child(decl, PARAM_LIST).map(|l| l.children().filter(|p| p.kind() == PARAM).collect()).unwrap_or_default();
    if def.params.first().is_none_or(|p| !is_gpu_type(cx, file, p.ty, "Thread")) {
        return refuse(
            cx,
            at,
            format!("the first parameter of kernel `{name}` is the `gpu.Thread` it runs as"),
            &format!("fun {name}(thread: Thread, ...)"),
        );
    }
    let mut sig = Vec::new();
    let mut pass = Vec::new();
    let mut pack = Vec::new();
    // How each slice is compared when a launch compares variants.
    let mut watch = String::new();
    for (p, node) in def.params.iter().zip(&params).skip(1) {
        let range = node.text_range();
        if p.inout || p.lazy || p.variadic || p.default.is_some() {
            return refuse(
                cx,
                range,
                format!("a parameter of kernel `{name}` is a plain value"),
                "a kernel writes through a `GpuSlice`, so it needs no `inout`",
            );
        }
        if ["on", "threads", "block"].contains(&p.name.as_str()) || p.name.starts_with("__") {
            return refuse(
                cx,
                range,
                format!("`{}` names a parameter of `{}`, so a kernel's parameter cannot", p.name, launcher_name(&name)),
                "rename it",
            );
        }
        let Some(ty) = crate::collect::written_type(node) else { return };
        sig.push(format!("{}: {}", p.name, ty.text()));
        pass.push(p.name.clone());
        let is_slice = is_gpu_type(cx, file, p.ty, "GpuSlice");
        if is_slice {
            let element = cx.hir.adt_of(p.ty).and_then(|(_, args)| args.first().copied());
            watch += &match element {
                Some(Ty::Float(_)) => format!("        __check.floats(\"{0}\", {0}) {{ __v -> f64(__v) }}\n", p.name),
                _ => format!("        __check.exact(\"{0}\", {0})\n", p.name),
            };
        }
        let how = if is_slice { "slice" } else { "value" };
        pack.push(format!("    __args.{how}({})\n", p.name));
    }
    let g = gpu_prefix(cx, file);
    let launch = launcher_name(&name);
    let pkg = cx.pkgs.names[cx.pkgs.pkg_of(file)].clone();
    let found = if base.is_empty() { variants(&root, &name) } else { Vec::new() };
    let on_cpu = found.iter().find(|v| v.1 == "Cpu").map(|v| v.0.clone()).unwrap_or_else(|| name.clone());
    let code = |k: &str| {
        format!(
            "{g}KernelCode(\"{k}\", __kernelPtx_{k}(), __kernelMsl_{k}(), __kernelHsaco_{k}(), __kernelSpirv_{k}(), \"{pkg}.{k}\")"
        )
    };
    let mut choose = String::new();
    // The variants this device can run, the most specific last.
    let mut compare: Vec<String> = Vec::new();
    for (vname, on, cap) in found.iter().filter(|v| v.1 != "Cpu") {
        let test = if *cap > 0 {
            format!("on.backend == {g}Backend.{on} and on.reaches({}, {})", cap / 10, cap % 10)
        } else {
            format!("on.backend == {g}Backend.{on}")
        };
        let head = if choose.is_empty() { "    if" } else { " else if" };
        choose += &format!("{head} {test} {{\n        __code = {}\n    }}", code(vname));
        compare.push(format!(
            "        if {test} {{\n            __check.variant(\"{vname}\") {{ -> on.run({}, threads, block, __args) }}\n        }}\n",
            code(vname)
        ));
    }
    let run = if choose.is_empty() {
        format!("    return on.run({}, threads, block, __args)\n", code(&name))
    } else {
        compare.reverse();
        format!(
            "    if on.comparesVariants {{\n        let __check = on.variantCheck(\"{name}\")\n{watch}{}        return __check.run {{ -> on.run({1}, threads, block, __args) }}\n    }}\n\
             \x20   var __code = {1}\n{choose}\n    return on.run(__code, threads, block, __args)\n",
            compare.concat(),
            code(&name)
        )
    };
    let vis = match vis_of(decl) {
        Vis::Pub | Vis::PubRead => "pub ",
        Vis::Internal => "internal ",
        _ => "",
    };
    let sep = if sig.is_empty() { "" } else { ", " };
    let args = if pass.is_empty() { String::new() } else { format!(", {}", pass.join(", ")) };
    // A kernel that calls `sync` or `shared` in its body runs on the CPU
    // block by block, its threads together when it syncs.
    let (syncs, shares) = block_calls(decl, &def.params[0].name);
    let blocks = |k: &str| format!("on.runBlocks(\"{k}\", threads, block, {syncs}) {{ __t -> {k}(__t{args}) }}");
    let compared = if on_cpu == name {
        String::new()
    } else {
        format!(
            "        if on.comparesVariants {{\n        let __check = on.variantCheck(\"{name}\")\n{watch}        __check.variant(\"{on_cpu}\") {{ -> {} }}\n        return __check.run {{ -> {} }}\n        }}\n",
            blocks(&on_cpu),
            blocks(&name)
        )
    };
    let cpu = if syncs || shares {
        format!("        return on.runBlocks(\"{name}\", threads, block, {syncs}) {{ __t -> {on_cpu}(__t{args}) }}\n")
    } else {
        format!(
            "        var __at = 0\n\
             \x20       let __run = catchFailure {{\n\
             \x20           for __i in 0..<threads {{\n\
             \x20               __at = __i\n\
             \x20               {on_cpu}(on.threadAt(__i, threads, block){args})\n\
             \x20           }}\n\
             \x20       }}\n\
             \x20       return match __run {{\n\
             \x20           Ok(_) -> Ok(Unit)\n\
             \x20           Err(e) -> Err({g}GpuError(\"kernel `{name}` failed in thread $__at: ${{e.message}}\"))\n\
             \x20       }}\n"
        )
    };
    let launcher = format!(
        "{vis}fun {launch}({sig}{sep}on: {g}Device, threads: Int, block: Int = 0): Result<Unit, {g}GpuError> {{\n\
         \x20   if on.backend == {g}Backend.Cpu {{\n\
         {compared}{cpu}\
         \x20   }}\n\
         \x20   let __args = {g}Args()\n\
         {pack}\
         {run}\
         }}\n",
        sig = sig.join(", "),
        pack = pack.concat(),
    );
    let ptx = format!("fun __kernelPtx_{name}(): String = \"{}\"\n", placeholder("ptx", &name));
    let msl = format!("fun __kernelMsl_{name}(): String = \"{}\"\n", placeholder("msl", &name));
    let hsaco = format!("fun __kernelHsaco_{name}(): String = \"{}\"\n", placeholder("hsaco", &name));
    let spirv = format!("fun __kernelSpirv_{name}(): String = \"{}\"\n", placeholder("spirv", &name));
    let mut made = vec![
        (format!("__kernelPtx_{name}"), ptx, Vis::Private),
        (format!("__kernelMsl_{name}"), msl, Vis::Private),
        (format!("__kernelHsaco_{name}"), hsaco, Vis::Private),
        (format!("__kernelSpirv_{name}"), spirv, Vis::Private),
    ];
    // No GPU runs a variant for the CPU, which may do what none can.
    if on == "Cpu" {
        made.clear();
    }
    // A variant runs through its base's launcher.
    if base.is_empty() {
        made.insert(0, (launch.clone(), launcher, vis_of(decl)));
    }
    for (fname, text, vis) in made {
        let parse = dovy_syntax::parse(&text);
        assert!(parse.errors().is_empty(), "the generated `{fname}` parses:\n{text}\n{:?}", parse.errors());
        let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { continue };
        if !crate::collect::declare(cx, file, &fname, at) {
            continue;
        }
        let pkg = cx.pkgs.pkg_of(file);
        cx.pkgs.vis[pkg].entry(fname.clone()).or_insert((vis, file));
        let Some(f) = fun_signature(cx, file, &node, fname.clone(), FuncKind::Free, None, false) else { continue };
        cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at };
        cx.hir.funcs[f.0 as usize].span.range = at;
        if fname.starts_with("__kernelPtx_") {
            cx.hir.kernels.insert(f, id);
        }
        cx.insert_item(file, fname, crate::collect::Item::Func(f));
    }
}

/// The backend of `@BackendOnly` on the function `decl`, when it names
/// none.
pub(crate) fn check_backend_only(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        if !a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "BackendOnly") {
            continue;
        }
        let Some(list) = a.children().find(|n| n.kind() == ARG_LIST) else { continue };
        let Some(arg) = list.children().find(|n| n.kind() == ARG) else { continue };
        let Some(value) = arg.children().find(|n| n.kind() != NAME) else { continue };
        let on = value.text().to_string().trim_matches('"').to_string();
        if !BACKENDS.contains(&on.as_str()) {
            cx.error(
                file,
                value.text_range(),
                format!("`on = {on}` names no backend: write `Cpu`, `Cuda`, `Rocm`, `Metal`, `Vulkan` or `WebGpu`"),
                None,
            );
        }
    }
}

/// `@BackendOnly(on = "Cuda")`: a call to such a function is an error
/// unless the caller is a `@Kernel` variant on that backend or another
/// function only that backend runs (27.7).
pub(crate) fn check_backends(hir: &Hir, diags: &mut Vec<Diagnostic>) {
    let mut runs_on: HashMap<FuncId, String> = HashMap::new();
    let mut only: HashMap<FuncId, String> = HashMap::new();
    for u in &hir.annotations {
        let Annotated::Func(f) = u.owner else { continue };
        let d = &hir.annotation_defs[u.ann.0 as usize];
        if !d.builtin {
            continue;
        }
        match d.name.as_str() {
            "Kernel" if !hir.annotation_str(u, 0).unwrap_or_default().is_empty() => {
                runs_on.insert(f, hir.annotation_str(u, 1).unwrap_or_default());
            }
            "OpImpl" => {
                runs_on.insert(f, hir.annotation_str(u, 1).unwrap_or_default());
            }
            "BackendOnly" => {
                // `check_backend_only` reports a backend that is none.
                let on = hir.annotation_str(u, 0).unwrap_or_default();
                if !BACKENDS.contains(&on.as_str()) {
                    continue;
                }
                runs_on.insert(f, on.clone());
                only.insert(f, on);
            }
            _ => {}
        }
    }
    if only.is_empty() {
        return;
    }
    for (i, def) in hir.funcs.iter().enumerate() {
        let Some(body) = &def.body else { continue };
        let caller = FuncId(i as u32);
        for x in &body.exprs {
            let ExprKind::Call { func, .. } = &x.kind else { continue };
            let Some(on) = only.get(func) else { continue };
            if runs_on.get(&caller) == Some(on) {
                continue;
            }
            let name = &hir.funcs[func.0 as usize].name;
            diags.push(Diagnostic {
                file: x.span.file,
                range: x.span.range,
                message: format!("`{name}` runs only on {on}, and `{}` may run elsewhere", def.name),
                help: Some(format!(
                    "call it from a kernel variant, `@Kernel(variantOf = ..., on = \"{on}\")`, or a `@BackendOnly(on = \"{on}\")` function"
                )),
            });
        }
    }
}

/// Whether `decl` is a `fun` marked with the annotation `ann`.
fn annotated(decl: &SyntaxNode, ann: &str) -> bool {
    decl.kind() == FUN_DECL
        && decl
            .children()
            .filter(|n| n.kind() == ANNOTATION)
            .any(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == ann))
}

/// Whether `decl` is a `fun` marked `@Op`, `@OpImpl` or `@OpGrad`.
pub(crate) fn is_op_part(decl: &SyntaxNode) -> bool {
    annotated(decl, "Op") || annotated(decl, "OpImpl") || annotated(decl, "OpGrad")
}

/// Whether the file of `decl` needs `gpu` as `__gpu`: a kernel or an
/// operation's.
pub(crate) fn uses_gpu(decl: &SyntaxNode) -> bool {
    is_kernel(decl) || annotated(decl, "Op")
}

/// The written result type of the function `decl`, `""` for none.
fn result_type(decl: &SyntaxNode) -> String {
    child(decl, RET_TYPE)
        .and_then(|r| r.children().find(|n| crate::collect::is_type_node(n.kind())))
        .map(|t| t.text().to_string())
        .unwrap_or_default()
}

/// The `@Op` `name` of the file `root`.
fn op_decl(root: &SyntaxNode, name: &str) -> Option<SyntaxNode> {
    root.children().find(|d| annotated(d, "Op") && name_of(d).is_some_and(|(n, _)| n == name))
}

/// The arguments of an operation as one value: the parameter's type, or
/// a tuple of them.
fn op_args_type(types: &[String]) -> String {
    if types.len() == 1 { types[0].clone() } else { format!("({})", types.join(", ")) }
}

/// Whether `decl` takes the parameters of the operation `op` and the
/// cotangent of its result, and gives the cotangents of its parameters.
fn grad_shaped(op: &SyntaxNode, decl: &SyntaxNode) -> bool {
    let types = params_from(op, 0);
    let mut want = types.clone();
    want.push(result_type(op));
    params_from(decl, 0) == want && result_type(decl) == op_args_type(&types)
}

/// Why the `@OpImpl` or `@OpGrad` `decl` is wrong, if it is.
fn op_part_problem(root: &SyntaxNode, decl: &SyntaxNode, name: &str, grad: bool) -> Option<String> {
    let (of, _, _) = if grad {
        let of = annotation_args(decl, "OpGrad").into_iter().find(|a| a.0 == "of").map(|a| a.1).unwrap_or_default();
        (of, String::new(), 0)
    } else {
        match backend_args(decl, "OpImpl", "of") {
            Ok(v) => v,
            Err(why) => return Some(why),
        }
    };
    let which = if grad { "OpGrad" } else { "OpImpl" };
    if of.is_empty() {
        return Some(format!("`@{which}` names its operation: `@{which}(of = \"name\")`"));
    }
    let Some(op) = op_decl(root, &of) else {
        return Some(format!("`{name}` belongs to `{of}`, which is no `@Op` of this file"));
    };
    let types = params_from(&op, 0);
    let ret = result_type(&op);
    if grad {
        if !grad_shaped(&op, decl) {
            return Some(format!(
                "`{name}`, the derivative of `{of}`, takes its parameters and the cotangent of its result, a `{ret}`, and returns the cotangents of its parameters, a `{}`",
                op_args_type(&types)
            ));
        }
        // The first derivative of the right shape is the operation's.
        let first = root
            .children()
            .filter(|d| annotated(d, "OpGrad"))
            .find(|d| annotation_args(d, "OpGrad").iter().any(|a| a.0 == "of" && a.1 == of) && grad_shaped(&op, d));
        if first.is_some_and(|d| d.text_range() != decl.text_range()) {
            return Some(format!("operation `{of}` has one derivative"));
        }
    } else if params_from(decl, 0) != types || result_type(decl) != ret {
        return Some(format!("`{name}` takes the parameters of the operation `{of}` and returns its result"));
    }
    None
}

/// Report what is wrong with the `@OpImpl` or `@OpGrad` `decl`.
pub(crate) fn check_op_part(cx: &mut Cx, file: usize, decl: &SyntaxNode) {
    let Some((name, at)) = name_of(decl) else { return };
    let root = decl.ancestors().last().unwrap_or_else(|| decl.clone());
    for grad in [false, true] {
        if annotated(decl, if grad { "OpGrad" } else { "OpImpl" })
            && let Some(why) = op_part_problem(&root, decl, &name, grad)
        {
            cx.error(file, at, why, None);
        }
    }
}

/// Declare `nameOn(params..., on)` and `nameOp()` next to the `@Op`
/// function `id`, declared at `decl` in `file`.
pub(crate) fn expand_op(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: FuncId) {
    let Some((name, at)) = name_of(decl) else { return };
    // Without the `gpu` package there is no `gpu.Op` to declare.
    if cx.pkgs.find_from(file, "gpu").is_none_or(|p| p == cx.pkgs.pkg_of(file)) {
        return;
    }
    let def = cx.hir.funcs[id.0 as usize].clone();
    let root = decl.ancestors().last().unwrap_or_else(|| decl.clone());
    if !def.generics.is_empty() {
        return cx.error(file, at, format!("operation `{name}` cannot be generic"), None);
    }
    let ret = result_type(decl);
    if ret.is_empty() {
        return cx.error(file, at, format!("operation `{name}` returns a value"), None);
    }
    let params: Vec<SyntaxNode> =
        child(decl, PARAM_LIST).map(|l| l.children().filter(|p| p.kind() == PARAM).collect()).unwrap_or_default();
    if def.params.is_empty() {
        return cx.error(file, at, format!("operation `{name}` takes at least one parameter"), None);
    }
    let mut sig = Vec::new();
    let mut pass = Vec::new();
    for (p, node) in def.params.iter().zip(&params) {
        if p.inout || p.lazy || p.variadic || p.default.is_some() || p.name == "on" || p.name.starts_with("__") {
            return cx.error(
                file,
                node.text_range(),
                format!("a parameter of operation `{name}` is a plain value, not named `on`"),
                None,
            );
        }
        let Some(ty) = crate::collect::written_type(node) else { return };
        sig.push(format!("{}: {}", p.name, ty.text()));
        pass.push(p.name.clone());
    }
    let types = params_from(decl, 0);
    let args_ty = op_args_type(&types);
    let unpack = if pass.len() == 1 {
        "__a".to_string()
    } else {
        (0..pass.len()).map(|i| format!("__a.{i}")).collect::<Vec<_>>().join(", ")
    };
    // The implementations, the most specific first, and the derivative.
    let mut impls: Vec<(String, String, u32)> = Vec::new();
    let mut grad = None;
    for d in root.children().filter(is_op_part) {
        let Some((pname, _)) = name_of(&d) else { continue };
        if annotated(&d, "OpImpl")
            && op_part_problem(&root, &d, &pname, false).is_none()
            && let Ok((of, on, cap)) = backend_args(&d, "OpImpl", "of")
            && of == name
        {
            impls.push((pname.clone(), on, cap));
        }
        if annotated(&d, "OpGrad")
            && grad.is_none()
            && annotation_args(&d, "OpGrad").iter().any(|a| a.0 == "of" && a.1 == name)
            && op_part_problem(&root, &d, &pname, true).is_none()
        {
            grad = Some(pname);
        }
    }
    impls.sort_by_key(|v| (BACKENDS.iter().position(|b| *b == v.1).unwrap_or(0), u32::MAX - v.2));
    let g = gpu_prefix(cx, file);
    let call = pass.join(", ");
    let mut on_fn = format!("fun {name}On({}, on: {g}Device): {ret} {{\n", sig.join(", "));
    let mut op_fn = format!(
        "fun {name}Op(): {g}Op<{args_ty}, {ret}> {{\n    let __op: {g}Op<{args_ty}, {ret}> = {g}Op(\"{name}\", {{ __a -> {name}({unpack}) }})\n"
    );
    for (iname, on, cap) in &impls {
        let (test, min) = if *cap > 0 {
            (
                format!("on.backend == {g}Backend.{on} and on.reaches({}, {})", cap / 10, cap % 10),
                format!(", minCapability = {g}Capability({}, {})", cap / 10, cap % 10),
            )
        } else {
            (format!("on.backend == {g}Backend.{on}"), String::new())
        };
        on_fn += &format!("    if {test} {{\n        return {iname}({call})\n    }}\n");
        op_fn += &format!("    __op.impl({g}Backend.{on}, {{ __a -> {iname}({unpack}) }}{min}, name = \"{iname}\")\n");
    }
    on_fn += &format!("    return {name}({call})\n}}\n");
    if let Some(gname) = &grad {
        op_fn += &format!("    __op.grad {{ __a, __r -> {gname}({unpack}, __r) }}\n");
    }
    op_fn += "    return __op\n}\n";
    let vis = match vis_of(decl) {
        Vis::Pub | Vis::PubRead => "pub ",
        Vis::Internal => "internal ",
        _ => "",
    };
    let made = vec![(format!("{name}On"), format!("{vis}{on_fn}")), (format!("{name}Op"), format!("{vis}{op_fn}"))];
    for (fname, text) in made {
        let parse = dovy_syntax::parse(&text);
        assert!(parse.errors().is_empty(), "the generated `{fname}` parses:\n{text}\n{:?}", parse.errors());
        let Some(node) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { continue };
        if !crate::collect::declare(cx, file, &fname, at) {
            continue;
        }
        let pkg = cx.pkgs.pkg_of(file);
        cx.pkgs.vis[pkg].entry(fname.clone()).or_insert((vis_of(decl), file));
        let Some(f) = fun_signature(cx, file, &node, fname.clone(), FuncKind::Free, None, false) else { continue };
        cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at };
        cx.hir.funcs[f.0 as usize].span.range = at;
        cx.insert_item(file, fname, crate::collect::Item::Func(f));
    }
}
