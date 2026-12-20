// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Kernel` functions (chapter 27.7). A kernel's first parameter is the
//! `gpu.Thread` it runs as; next to it the compiler declares, written as
//! Dovy source and checked like the rest:
//!
//! - `launchName(params..., on: Device, threads: Int, block: Int = 0)`,
//!   which runs the kernel on a device: on the CPU by calling it once per
//!   thread, elsewhere through `Device.run` with its arguments packed;
//! - `__kernelPtx_name()` and `__kernelMsl_name()`, whose text the build
//!   replaces with the kernel's PTX and Metal source once the program is
//!   lowered (the `dovy_codegen_gpu` crate).
//!
//! The file of a kernel sees the `gpu` package as `__gpu`, which the
//! generated functions name, whatever the file imports itself.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Source, Vis, child, fun_signature, name_of, vis_of};
use crate::{FuncId, FuncKind, Ty};

/// The name under which a kernel's file sees the `gpu` package.
pub(crate) const GPU_ALIAS: &str = "__gpu";

/// The text the stub of a kernel's PTX (`ptx`) or Metal source (`msl`)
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

/// The name of the launch function of kernel `name`: `launchSaxpy`.
pub fn launcher_name(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => format!("launch{}{}", c.to_uppercase(), chars.as_str()),
        None => "launch".to_string(),
    }
}

/// Whether `ty` is the type `name` of the `gpu` package, as `file` sees it.
fn is_gpu_type(cx: &Cx, file: usize, ty: Ty, name: &str) -> bool {
    let Some((adt, _)) = cx.hir.adt_of(ty) else { return false };
    let Some(pkg) = cx.pkgs.find_from(file, "gpu") else { return false };
    matches!(cx.pkgs.items[pkg].get(name), Some(crate::collect::Item::Adt(a)) if *a == adt)
}

/// Declare the launcher and the code stubs of kernel `id`, declared by
/// `decl` in `file`.
pub(crate) fn expand(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: FuncId) {
    let Some((name, at)) = name_of(decl) else { return };
    let def = cx.hir.funcs[id.0 as usize].clone();
    let refuse = |cx: &mut Cx, range: TextRange, why: String, help: &str| {
        cx.error(file, range, why, (!help.is_empty()).then(|| help.to_string()));
    };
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
        let how = if is_gpu_type(cx, file, p.ty, "GpuSlice") { "slice" } else { "value" };
        pack.push(format!("    __args.{how}({})\n", p.name));
    }
    let g = GPU_ALIAS;
    let launch = launcher_name(&name);
    let vis = match vis_of(decl) {
        Vis::Pub | Vis::PubRead => "pub ",
        Vis::Internal => "internal ",
        _ => "",
    };
    let sep = if sig.is_empty() { "" } else { ", " };
    let args = if pass.is_empty() { String::new() } else { format!(", {}", pass.join(", ")) };
    let launcher = format!(
        "{vis}fun {launch}({sig}{sep}on: {g}.Device, threads: Int, block: Int = 0): Result<Unit, {g}.GpuError> {{\n\
         \x20   if on.backend == {g}.Backend.Cpu {{\n\
         \x20       var __at = 0\n\
         \x20       let __run = catchFailure {{\n\
         \x20           for __i in 0..<threads {{\n\
         \x20               __at = __i\n\
         \x20               {name}(on.threadAt(__i, threads, block){args})\n\
         \x20           }}\n\
         \x20       }}\n\
         \x20       return match __run {{\n\
         \x20           Ok(_) -> Ok(Unit)\n\
         \x20           Err(e) -> Err({g}.GpuError(\"kernel `{name}` failed in thread $__at: ${{e.message}}\"))\n\
         \x20       }}\n\
         \x20   }}\n\
         \x20   let __args = {g}.Args()\n\
         {pack}\
         \x20   return on.run({g}.KernelCode(\"{name}\", __kernelPtx_{name}(), __kernelMsl_{name}()), threads, block, __args)\n\
         }}\n",
        sig = sig.join(", "),
        pack = pack.concat(),
    );
    let ptx = format!("fun __kernelPtx_{name}(): String = \"{}\"\n", placeholder("ptx", &name));
    let msl = format!("fun __kernelMsl_{name}(): String = \"{}\"\n", placeholder("msl", &name));
    for (fname, text, vis) in [
        (launch.clone(), launcher, vis_of(decl)),
        (format!("__kernelPtx_{name}"), ptx, Vis::Private),
        (format!("__kernelMsl_{name}"), msl, Vis::Private),
    ] {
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
        cx.insert_item(file, fname, crate::collect::Item::Func(f));
    }
    cx.hir.kernels.push(id);
}
