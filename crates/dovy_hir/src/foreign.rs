// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! C functions and types (chapter 15.2): `c.Int` and the other C types,
//! `Ptr<T>`, `c.Str`, and functions declared `@Foreign`, which `import c`
//! generates and binding packages may write.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Item, Source};
use crate::{FuncKind, IntTy, Ty};

/// The `c.` integer types, which may back an enum.
pub(crate) const C_INT_NAMES: &[&str] = &[
    "Char",
    "SChar",
    "UChar",
    "Short",
    "UShort",
    "Int",
    "UInt",
    "Long",
    "ULong",
    "LongLong",
    "ULongLong",
    "Size",
    "SSize",
    "IntPtr",
    "UIntPtr",
    "PtrDiff",
];

pub(crate) const C_TYPES_HELP: &str = "the C types are `c.Char`, `c.Short`, `c.Int`, `c.Long`, `c.LongLong`, their unsigned forms such as `c.UInt`, `c.Size`, `c.SSize`, `c.Float`, `c.Double`, `c.Bool` and `c.Str`";

static LONG_IS_32: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(cfg!(windows));

/// Check for a target whose C `long` has 32 bits (Windows, and where an
/// address has 32) or 64 (the others): the machine the compiler runs on until a cross build says
/// otherwise (chapter 23.4).
pub fn set_long_is_32(yes: bool) {
    LONG_IS_32.store(yes, std::sync::atomic::Ordering::Relaxed);
}

static WORD_IS_32: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Check for a target whose addresses, and so C's `size_t`, `intptr_t` and
/// `ptrdiff_t`, have 32 bits: WebAssembly and the microcontrollers.
pub fn set_word_is_32(yes: bool) {
    WORD_IS_32.store(yes, std::sync::atomic::Ordering::Relaxed);
}

/// Whether an address of the target has 32 bits.
pub fn word_is_32() -> bool {
    WORD_IS_32.load(std::sync::atomic::Ordering::Relaxed)
}

static VECTOR_BYTES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(16);

/// The width of the target's widest efficient vector registers, in
/// bytes, which `Simd<T, auto>` fills (chapter 27.5): 16 for SSE and
/// NEON, 32 with AVX2. It depends on the target and `--cpu` only, never on
/// the backend, so dev and release builds compute alike.
pub fn set_vector_bytes(bytes: u32) {
    VECTOR_BYTES.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn vector_bytes() -> u32 {
    VECTOR_BYTES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The Dovy type of the C type `c.name`, for the target.
pub(crate) fn c_type(cx: &Cx, name: &str) -> Option<Ty> {
    let narrow = LONG_IS_32.load(std::sync::atomic::Ordering::Relaxed);
    let long = if narrow { IntTy::I32 } else { IntTy::I64 };
    let ulong = if narrow { IntTy::U32 } else { IntTy::U64 };
    let word = if word_is_32() { IntTy::I32 } else { IntTy::I64 };
    let uword = if word_is_32() { IntTy::U32 } else { IntTy::U64 };
    Some(match name {
        "Char" | "SChar" => Ty::Int(IntTy::I8),
        "UChar" => Ty::Int(IntTy::U8),
        "Short" => Ty::Int(IntTy::I16),
        "UShort" => Ty::Int(IntTy::U16),
        "Int" => Ty::Int(IntTy::I32),
        "UInt" => Ty::Int(IntTy::U32),
        "Long" => Ty::Int(long),
        "ULong" => Ty::Int(ulong),
        "LongLong" => Ty::Int(IntTy::I64),
        "ULongLong" => Ty::Int(IntTy::U64),
        "Size" | "UIntPtr" => Ty::Int(uword),
        "SSize" | "IntPtr" | "PtrDiff" => Ty::Int(word),
        "Float" => Ty::Float(crate::FloatTy::F32),
        "Double" => Ty::Float(crate::FloatTy::F64),
        "Bool" => Ty::Bool,
        "Str" => match cx.prelude_item("CStr") {
            Some(Item::Adt(a)) => Ty::Adt(a),
            _ => return None,
        },
        _ => return None,
    })
}

/// `@Foreign` written on the declaration.
pub(crate) fn is_foreign_decl(decl: &SyntaxNode) -> bool {
    has_annotation(decl, "Foreign")
}

fn has_annotation(decl: &SyntaxNode, want: &str) -> bool {
    decl.children().filter(|n| n.kind() == ANNOTATION).any(|a| {
        // Whitespace and line breaks inside the annotation do not count.
        let text: String = a.text().to_string().split_whitespace().collect();
        let name = text.trim_start_matches('@');
        name == want || name.strip_prefix(want).is_some_and(|r| r.starts_with('('))
    })
}

/// Read `@Layout(C)`, `@Layout(Packed)` and `@Align(n)` on a type's
/// declaration, before any type is resolved: a `@Layout(C)` value crosses
/// to C, which signatures need to know as they are read.
pub(crate) fn read_repr(cx: &mut Cx, file: usize, decl: &SyntaxNode, id: crate::AdtId, kind: crate::AdtKind) {
    let mut repr = crate::Repr { file: file as u32, ..Default::default() };
    let mut any = false;
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        let text: String = a.text().to_string().split_whitespace().collect();
        let range = a.text_range();
        let arg = |prefix: &str| text.strip_prefix(prefix).and_then(|r| r.strip_suffix(')')).map(str::to_string);
        if let Some(arg) = arg("@Layout(") {
            any = true;
            match arg.as_str() {
                "C" => repr.c = true,
                "Packed" => repr.packed = true,
                _ => {
                    cx.error(file, range, "`@Layout` takes `C` or `Packed`", Some(LAYOUT_HELP.into()));
                    continue;
                }
            }
        } else if let Some(arg) = arg("@Align(") {
            any = true;
            match arg.parse::<u32>() {
                Ok(n) if n.is_power_of_two() && n <= 4096 => repr.align = Some(n),
                _ => cx.error(file, range, "`@Align` takes a power of two up to 4096, such as `@Align(64)`", None),
            }
        } else {
            continue;
        }
        if kind != crate::AdtKind::Value && !(kind == crate::AdtKind::Enum && text == "@Layout(C)") {
            cx.error(
                file,
                range,
                "only a `value` type chooses its layout",
                Some("a class lives on the heap behind a header; use a `value` for memory C shares".into()),
            );
            return;
        }
    }
    if repr.c && repr.packed {
        let range = decl.text_range();
        cx.error(
            file,
            TextRange::new(range.start(), range.start()),
            "a type is `@Layout(C)` or `@Layout(Packed)`, not both",
            None,
        );
        return;
    }
    if any {
        cx.hir.reprs.insert(id, repr);
        let at = decl.children().find(|n| n.kind() == NAME).map_or(decl.text_range(), |n| n.text_range());
        cx.adt_spans.insert(id, (file, at));
    }
}

const LAYOUT_HELP: &str = "`@Layout(C)` lays the fields out as a C compiler would, so the value crosses to C by value; `@Layout(Packed)` leaves no padding";

/// Each field of a `@Layout(C)` value must have a C layout itself
/// (chapter 25.8).
fn check_c_structs(cx: &mut Cx) {
    let structs: Vec<crate::AdtId> = cx.hir.reprs.iter().filter(|(_, r)| r.c).map(|(a, _)| *a).collect();
    for a in structs {
        let def = &cx.hir.adts[a.0 as usize];
        if def.kind == crate::AdtKind::Enum {
            if cx.hir.c_enum(a).is_none() {
                let name = def.name.clone();
                let Some(at) = cx.adt_spans.get(&a).copied() else { continue };
                cx.error(
                    at.0,
                    at.1,
                    format!("a `@Layout(C)` enum has an integer backing type, which `{name}` lacks"),
                    Some(format!("write it: `enum {name}: c.Int {{ ... }}`; C sees that integer")),
                );
            }
            continue;
        }
        let fields: Vec<(String, Ty)> = def.fields.iter().map(|f| (f.name.clone(), f.ty)).collect();
        let span = cx.hir.funcs[def.ctor.0 as usize].span;
        let (file, range) = (span.file, span.range);
        if !def.generics.is_empty() {
            cx.error(
                file,
                range,
                "a `@Layout(C)` value has no type parameters",
                Some("C structs have one layout".into()),
            );
            continue;
        }
        for (name, ty) in fields {
            if !crosses(cx, ty) {
                let shown = cx.show(ty);
                cx.error(
                    file,
                    range,
                    format!("the field `{name}` is {}, which has no C layout", crate::check::a(&shown)),
                    Some(CROSSING_HELP.into()),
                );
            }
        }
    }
}

/// Record `Ptr`, `c.Str` and the `@Foreign` functions, and check that a C
/// function takes and gives only what crosses the C boundary (25.8).
pub(crate) fn collect(cx: &mut Cx) {
    if let Some(Item::Adt(a)) = cx.prelude_item("Ptr") {
        cx.hir.ptr = Some(a);
    }
    if let Some(Item::Adt(a)) = cx.prelude_item("CStr") {
        cx.hir.cstr = Some(a);
    }
    if let Some(Item::Adt(a)) = cx.prelude_item("CFunction") {
        cx.hir.cfn = Some(a);
    }
    check_c_structs(cx);
    for i in 0..cx.hir.funcs.len() {
        let Source::Fun { file, node } = &cx.sources[i] else { continue };
        if !node.children().any(|n| n.kind() == ANNOTATION) {
            continue;
        }
        // In a Python extension module, `@Export` exports to Python, and
        // the generated glue's `__py` wrappers to C (15.3).
        let short = cx.hir.funcs[i].name.rsplit('.').next().unwrap_or("");
        let python = cx.pkgs.in_python_module(*file) && !short.starts_with("__py");
        // In a Java library, the same for the `__java` wrappers (15.5).
        let python = python || (cx.pkgs.in_java_module(*file) && !short.starts_with("__java"));
        if has_annotation(node, "Export") && !python {
            let (file, node) = (*file, node.clone());
            export(cx, crate::FuncId(i as u32), file, &node);
        }
        let Source::Fun { file, node } = &cx.sources[i] else { continue };
        if has_annotation(node, "Interrupt") {
            let (file, node) = (*file, node.clone());
            interrupt(cx, crate::FuncId(i as u32), file, &node);
        }
        let Source::Fun { file, node } = &cx.sources[i] else { continue };
        if let Some(call) = RUNTIME_CALLS.iter().find(|c| has_annotation(node, c.name)) {
            let (file, node) = (*file, node.clone());
            runtime_call(cx, crate::FuncId(i as u32), file, &node, call);
        }
        let Source::Fun { file, node } = &cx.sources[i] else { continue };
        if !is_foreign_decl(node) {
            continue;
        }
        let (file, node) = (*file, node.clone());
        let f = crate::FuncId(i as u32);
        let def = &cx.hir.funcs[i];
        let name_range = node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range());
        if def.kind != FuncKind::Free || !def.generics.is_empty() {
            cx.error(file, name_range, "only a top-level function without type parameters can be `@Foreign`", None);
            continue;
        }
        if node.children().any(|n| n.kind() == FUN_BODY) {
            cx.error(
                file,
                name_range,
                "a `@Foreign` function is written in C, so it has no body here",
                Some("remove the body, or remove `@Foreign` to write the function in Dovy".into()),
            );
            continue;
        }
        let mut ok = true;
        let params: Vec<(String, Ty)> = def.params.iter().map(|p| (p.name.clone(), p.ty)).collect();
        let ret = def.ret;
        for (pname, ty) in params {
            if !crosses(cx, ty) {
                let shown = cx.show(ty);
                cx.error(
                    file,
                    name_range,
                    format!("the parameter `{pname}` is {}, which cannot cross to C", crate::check::a(&shown)),
                    Some(CROSSING_HELP.into()),
                );
                ok = false;
            }
        }
        if ret != Ty::Unit && !crosses(cx, ret) {
            let shown = cx.show(ret);
            cx.error(
                file,
                name_range,
                format!("the result is {}, which cannot cross from C", crate::check::a(&shown)),
                Some(CROSSING_HELP.into()),
            );
            ok = false;
        }
        match foreign_writes(&node) {
            Some(true) => {}
            Some(false) => {
                ok = reads_only(cx, f, file, name_range) && ok;
                if ok {
                    cx.hir.foreign_reads.insert(f);
                }
            }
            None => {
                cx.error(file, name_range, "`writes` of `@Foreign` is written `true` or `false`", None);
                ok = false;
            }
        }
        if ok {
            cx.hir.foreign.insert(f);
        }
    }
    allocator_pair(cx);
}

/// What `writes` of the `@Foreign` on `decl` says, `true` unless written;
/// `None` when it is no literal.
fn foreign_writes(decl: &SyntaxNode) -> Option<bool> {
    let list = decl
        .children()
        .filter(|n| n.kind() == ANNOTATION && n.children().any(|p| p.kind() == PATH && p.text() == "Foreign"))
        .find_map(|a| a.children().find(|n| n.kind() == ARG_LIST));
    let Some(list) = list else { return Some(true) };
    let args: Vec<String> =
        list.children().map(|a| a.text().to_string().split_whitespace().collect::<String>()).collect();
    let named = args.iter().find_map(|a| a.strip_prefix("writes=").or(a.strip_prefix("writes:")));
    let second = args.get(1).map(String::as_str).filter(|a| !a.contains('='));
    match named.or(second) {
        None | Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => None,
    }
}

/// Check a C function declared `writes = false`: a replay gives its result
/// without calling it, so the result is a value and not an address, and it
/// is given nothing it could call.
fn reads_only(cx: &mut Cx, f: crate::FuncId, file: usize, range: TextRange) -> bool {
    let def = &cx.hir.funcs[f.0 as usize];
    let ret = def.ret;
    let calls = def.params.iter().find(|p| {
        let ty = cx.hir.inner(p.ty).unwrap_or(p.ty);
        cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == cx.hir.cfn)
    });
    if let Some(p) = calls {
        let message = format!("`writes = false`, but the parameter `{}` is a function C can call", p.name);
        let help = "a function that calls Dovy back may change any of its memory: leave `writes` out";
        cx.error(file, range, message, Some(help.into()));
        return false;
    }
    let value = matches!(ret, Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_)) || is_c_enum(cx, ret);
    if !value {
        let message = format!("`writes = false`, but the result is {}", crate::check::a(&cx.show(ret)));
        let help = "a replay does not call the function, so an address or a structure it gave would hold nothing: \
             only a number, a `Bool`, a `Char` or a C enum can be the result; leave `writes` out";
        cx.error(file, range, message, Some(help.into()));
        return false;
    }
    true
}

/// Check an `@Interrupt(line)` function (chapter 23.8). A microcontroller's
/// program gives it to the linker, whose table of handlers takes it.
fn interrupt(cx: &mut Cx, f: crate::FuncId, file: usize, node: &SyntaxNode) {
    let def = &cx.hir.funcs[f.0 as usize];
    let range = node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range());
    let name = def.name.clone();
    let free = def.kind == FuncKind::Free && def.generics.is_empty() && !is_foreign_decl(node);
    if !free || !def.params.is_empty() || def.ret != Ty::Unit || has_annotation(node, "Export") {
        let message = "only a top-level function written in Dovy, with no parameter and no result, can be `@Interrupt`";
        cx.error(file, range, message, None);
        return;
    }
    if !has_annotation(node, "NoAlloc") || !has_annotation(node, "NoSuspend") {
        cx.error(
            file,
            range,
            format!("`{name}` is `@Interrupt`, so it must be `@NoAlloc` and `@NoSuspend`"),
            Some("it runs in the middle of any other code: write both, and the compiler proves them".into()),
        );
        return;
    }
    let written = node
        .children()
        .filter(|n| n.kind() == ANNOTATION && n.children().any(|p| p.kind() == PATH && p.text() == "Interrupt"))
        .find_map(|a| a.children().find(|n| n.kind() == ARG_LIST));
    let text: String = written.map(|a| a.text().to_string().split_whitespace().collect()).unwrap_or_default();
    let text = text.trim_start_matches('(').trim_end_matches(')').trim_start_matches("line=").replace('_', "");
    let lines = match crate::facts::arch().as_str() {
        "thumbv6m" => 32,
        "riscv32" => 128,
        _ => 240,
    };
    let Some(line) = text.parse::<u32>().ok().filter(|n| *n < lines) else {
        let help = "write it as the chip's manual numbers it, like `@Interrupt(28)`";
        cx.error(file, range, format!("an interrupt line is a number from 0 to {}", lines - 1), Some(help.into()));
        return;
    };
    if let Some(other) = cx.hir.interrupts.get(&line) {
        let other = &cx.hir.funcs[other.0 as usize].name;
        let message = format!("`{other}` is the function of the interrupt line {line} already");
        cx.error(file, range, message, None);
        return;
    }
    cx.hir.interrupts.insert(line, f);
    if crate::facts::os() == "none" {
        cx.hir.exports.push(f);
    }
}

/// A function the runtime of a microcontroller calls (chapter 23.8).
struct RuntimeCall {
    /// Its annotation.
    name: &'static str,
    /// How many `Int`s it takes, and whether it gives one.
    takes: usize,
    gives: bool,
    shape: &'static str,
    /// Why it can neither allocate nor wait.
    why: &'static str,
}

const RUNTIME_CALLS: [RuntimeCall; 3] = [
    RuntimeCall {
        name: "PanicHandler",
        takes: 0,
        gives: false,
        shape: "no parameter and no result",
        why: "it runs when the program can no longer go on",
    },
    RuntimeCall {
        name: "Allocate",
        takes: 1,
        gives: true,
        shape: "an `Int` as parameter and as result",
        why: "it runs each time the program allocates",
    },
    RuntimeCall {
        name: "Deallocate",
        takes: 2,
        gives: false,
        shape: "two `Int`s as parameters and no result",
        why: "it runs each time the program frees memory",
    },
];

/// Check a function marked as `call` says.
fn runtime_call(cx: &mut Cx, f: crate::FuncId, file: usize, node: &SyntaxNode, call: &RuntimeCall) {
    let mark = call.name;
    let def = &cx.hir.funcs[f.0 as usize];
    let range = node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range());
    let name = def.name.clone();
    let free = def.kind == FuncKind::Free && def.generics.is_empty() && !is_foreign_decl(node);
    let int = Ty::Int(IntTy::I64);
    let params = def.params.len() == call.takes && def.params.iter().all(|p| p.ty == int);
    let ret = def.ret == if call.gives { int } else { Ty::Unit };
    let marks = ["Export", "Interrupt"].into_iter().chain(RUNTIME_CALLS.iter().map(|c| c.name));
    if !free || !params || !ret || marks.filter(|m| has_annotation(node, m)).count() > 1 {
        let message = format!("only a top-level function written in Dovy, with {}, can be `@{mark}`", call.shape);
        cx.error(file, range, message, None);
        return;
    }
    if !has_annotation(node, "NoAlloc") || !has_annotation(node, "NoSuspend") {
        cx.error(
            file,
            range,
            format!("`{name}` is `@{mark}`, so it must be `@NoAlloc` and `@NoSuspend`"),
            Some(format!("{}: write both, and the compiler proves them", call.why)),
        );
        return;
    }
    if let Some(other) = cx.hir.runtime_calls.get(mark) {
        let other = &cx.hir.funcs[other.0 as usize].name;
        let message = format!("`{other}` is the `@{mark}` of the program already");
        cx.error(file, range, message, None);
        return;
    }
    cx.hir.runtime_calls.insert(mark, f);
    if crate::facts::os() == "none" {
        cx.hir.exports.push(f);
    }
}

/// `@Allocate` and `@Deallocate` go together.
fn allocator_pair(cx: &mut Cx) {
    for (mark, other) in [("Allocate", "Deallocate"), ("Deallocate", "Allocate")] {
        let Some(f) = cx.hir.runtime_calls.get(mark).copied() else { continue };
        if cx.hir.runtime_calls.contains_key(other) {
            continue;
        }
        let Source::Fun { file, node } = &cx.sources[f.0 as usize] else { continue };
        let def = &cx.hir.funcs[f.0 as usize];
        let range = node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range());
        let message = format!("`{}` is `@{mark}`, and the program has no `@{other}` function", def.name);
        cx.error(*file, range, message, Some("a program that gives its own memory also takes it back".into()));
    }
}

/// Check an `@Export` function: C calls it with values that cross.
fn export(cx: &mut Cx, f: crate::FuncId, file: usize, node: &SyntaxNode) {
    let def = &cx.hir.funcs[f.0 as usize];
    // A component gives it (chapter 23.5): what is written for it in
    // `witGiven0` and so on is what the host calls.
    let of_component = |a: &SyntaxNode| a.text().to_string().trim_start_matches("@Export").contains('#');
    if !def.name.starts_with("witGiven")
        && node
            .children()
            .any(|a| a.kind() == ANNOTATION && a.text().to_string().starts_with("@Export") && of_component(&a))
    {
        return;
    }
    let name_range = node.children().find(|n| n.kind() == NAME).map_or(def.span.range, |n| n.text_range());
    if def.kind != FuncKind::Free || !def.generics.is_empty() {
        cx.error(file, name_range, "only a top-level function without type parameters can be `@Export`", None);
        return;
    }
    if is_foreign_decl(node) {
        cx.error(file, name_range, "a function is `@Foreign` or `@Export`, not both", None);
        return;
    }
    let params: Vec<(String, Ty)> = def.params.iter().map(|p| (p.name.clone(), p.ty)).collect();
    let ret = def.ret;
    let mut ok = true;
    for (pname, ty) in params {
        if !crosses(cx, ty) {
            let shown = cx.show(ty);
            cx.error(
                file,
                name_range,
                format!("the parameter `{pname}` is {}, which C cannot pass", crate::check::a(&shown)),
                Some(CROSSING_HELP.into()),
            );
            ok = false;
        }
    }
    if ret != Ty::Unit && !crosses(cx, ret) {
        let shown = cx.show(ret);
        cx.error(
            file,
            name_range,
            format!("the result is {}, which cannot cross to C", crate::check::a(&shown)),
            Some(CROSSING_HELP.into()),
        );
        ok = false;
    }
    if ok {
        cx.hir.exports.push(f);
        crate::gates::add(cx, f, file, node, name_range);
    }
}

pub(crate) const CROSSING_HELP: &str = "C sees numbers, `Bool`, `Char`, `Ptr<T>`, `c.Str`, their nullable pointer forms and `@Layout(C)` values; pass text as `c.Str` and other data through `Ptr`";

/// Whether a value of `ty` may cross the C boundary by value (25.8).
pub(crate) fn crosses(cx: &Cx, ty: Ty) -> bool {
    match ty {
        Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) => true,
        Ty::Nullable(_) => cx.hir.inner(ty).is_some_and(|t| is_pointer(cx, t)),
        _ => is_pointer(cx, ty) || cx.hir.c_struct(ty).is_some() || is_c_enum(cx, ty),
    }
}

fn is_c_enum(cx: &Cx, ty: Ty) -> bool {
    cx.hir.adt_of(ty).is_some_and(|(a, _)| cx.hir.c_enum(a).is_some())
}

/// [`crosses`], before `collect` has found the prelude's pointer types,
/// as when a signature's types are read.
pub(crate) fn crosses_early(cx: &Cx, ty: Ty) -> bool {
    let pointer = |t: Ty| {
        cx.hir.adt_of(t).is_some_and(|(a, _)| {
            ["Ptr", "CStr", "CFunction"].iter().any(|n| matches!(cx.prelude_item(n), Some(Item::Adt(p)) if p == a))
        })
    };
    match ty {
        Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Error => true,
        Ty::Nullable(_) => cx.hir.inner(ty).is_some_and(pointer),
        // Backing values are read with the type, after signatures: a
        // `@Layout(C)` enum is known by its annotation here.
        _ => {
            pointer(ty)
                || cx.hir.c_struct(ty).is_some()
                || cx.hir.adt_of(ty).is_some_and(|(a, _)| {
                    cx.hir.adts[a.0 as usize].kind == crate::AdtKind::Enum && cx.hir.reprs.get(&a).is_some_and(|r| r.c)
                })
        }
    }
}

/// `Ptr<T>`, `c.Str` or a C function pointer: an address, not counted.
pub(crate) fn is_pointer(cx: &Cx, ty: Ty) -> bool {
    cx.hir.adt_of(ty).is_some_and(|(a, _)| [cx.hir.ptr, cx.hir.cstr, cx.hir.cfn].contains(&Some(a)))
}
