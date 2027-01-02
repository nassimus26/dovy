// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The development backend: MIR to a native object file through Cranelift.
//!
//! Cranelift compiles quickly, which is what dev builds, `dovy run` and the
//! REPL need (chapter 21.1). Release builds go through LLVM (Phase 3) from
//! the same MIR.
//!
//! Calling convention between Dovy functions: scalars are passed as
//! machine values; an aggregate argument is passed as the address of the
//! caller's copy, and the callee copies it on entry; an aggregate result
//! is written through an address passed as a hidden first parameter.
//! Dovy functions use the platform's C convention, as the LLVM backend's
//! do, so that code of both backends links into one program (mixed builds,
//! chapter 21.8). A Dovy function returns its failure, or null, first, and
//! its scalar result after it; the caller tests the failure and goes to its
//! handler or returns it in turn. Nothing unwinds through Dovy code.

use std::collections::HashMap;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{
    AbiParam, ArgumentPurpose, AtomicRmwOp, Block as ClBlock, GlobalValueData, InstBuilder, MemFlagsData, SigRef,
    Signature, SourceLoc, StackSlotData, StackSlotKey, StackSlotKind, TrapCode, Type, UserFuncName, Value, types,
};
use cranelift_codegen::isa::{self, OwnedTargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{
    DataDescription, DataId as ClDataId, FuncId as ClFuncId, Linkage, Module, default_libcall_names,
};
use cranelift_object::{ObjectBuilder, ObjectModule};
use dovy_mir::{
    Abi, Base, BinOp, BlockId, Callee, Const, Function, Loc, MTy, Num, Operand, PROVED, Place, Program, RuntimeFn,
    Rvalue, Site, Stmt, Terminator, TrapKind, UnOp, VTABLE_HEADER_WORDS,
};

mod codeview;
use dovy_codegen::cabi;
mod cache;
mod debug;
mod trace;
pub use target_lexicon::Triple;

/// The runtime's entries that make a failure and give it back.
const TRAP_VALUE_SYMBOL: &str = "dovy_rt_trap_value";
const FAIL_VALUE_SYMBOL: &str = "dovy_rt_fail_value";

use dovy_codegen::{ENTRY_SYMBOL, PREEMPT_SYMBOL};

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err(context: &str) -> impl Fn(&dyn std::fmt::Display) -> Error + '_ {
    move |e| Error(format!("{context}: {e}"))
}

/// Choose the instruction set for `target`, or for this machine.
pub fn target_isa(target: Option<&Triple>) -> Result<OwnedTargetIsa, Error> {
    let builder = match target {
        None => cranelift_native::builder().map_err(|e| Error(format!("this machine is not supported: {e}")))?,
        Some(triple) => {
            isa::lookup(triple.clone()).map_err(|e| Error(format!("target {triple} is not supported: {e}")))?
        }
    };
    let windows = builder.triple().operating_system == target_lexicon::OperatingSystem::Windows;
    let mut flags = settings::builder();
    // Position-independent code on macOS and Linux, where it is required or
    // the system default; PE executables relocate through their base
    // relocation table instead.
    let pic = if windows { "false" } else { "true" };
    flags.set("is_pic", pic).map_err(|e| err("setting is_pic")(&e))?;
    // Dev builds are unoptimized, so every line can hold a breakpoint
    // (chapter 20.1), and keep frame pointers, which failure stack traces
    // walk (20.4).
    flags.set("opt_level", "none").map_err(|e| err("setting opt_level")(&e))?;
    flags.set("preserve_frame_pointers", "true").map_err(|e| err("setting preserve_frame_pointers")(&e))?;
    // Windows gives a stack memory when its guard pages are touched: a
    // frame larger than a page touches each page on its way. The runtime
    // asks for 68 KB of guard pages, but a system may keep fewer under the
    // page last touched (Wine keeps one), so a step is never more than a
    // page.
    if windows {
        flags.set("enable_probestack", "true").map_err(|e| err("setting enable_probestack")(&e))?;
        flags.set("probestack_strategy", "inline").map_err(|e| err("setting probestack_strategy")(&e))?;
        flags.set("probestack_size_log2", "12").map_err(|e| err("setting probestack_size_log2")(&e))?;
    }
    let flags = settings::Flags::new(flags);
    builder.finish(flags).map_err(|e| err("configuring the target")(&e))
}

struct Ctx {
    module: ObjectModule,
    ptr: Type,
    /// On Windows on Arm, Cranelift cannot yet write AArch64 page-relative
    /// relocations to COFF objects, so data is addressed through a 64-bit
    /// absolute relocation instead of `adrp`/`add`.
    absolute_data: bool,
    data: Vec<ClDataId>,
    data_len: Vec<usize>,
    /// The cells of `lazy let`s, [`Const::Global`].
    globals: Vec<ClDataId>,
    /// In a patch for a program MSVC's linker made (30.8): the program's
    /// data, which a DLL reaches only through a pointer the loader fills,
    /// `__imp_<name>`. These are the pointers.
    imported: std::collections::HashSet<ClDataId>,
    pointers: bool,
    /// One read-only object per method table.
    vtables: Vec<ClDataId>,
    /// One read-only object per type information: drop, trace, flags.
    type_infos: Vec<ClDataId>,
    funcs: Vec<ClFuncId>,
    runtime: HashMap<&'static str, ClFuncId>,
    /// The C functions declared, by symbol.
    foreigns: HashMap<String, ClFuncId>,
    /// The runtime's preemption flag, once a function polls it.
    preempt: Option<ClDataId>,
    /// Live reload (30.8): per function, in a hot program or a patch, the
    /// slot its new code is called through once a patch replaces it.
    hot_slots: Vec<Option<ClDataId>>,
    /// The C convention of the target, for `@Layout(C)` values.
    arch: cabi::Arch,
    /// Windows, whose C variadic functions read every variable argument
    /// from the integer registers or the stack.
    windows: bool,
    /// Whether each function checks its stack (chapter 9.6).
    stack_checked: bool,
    /// On x86-64 System V, the stubs that call a C variadic function with
    /// `al` set, by the function's symbol.
    va_stubs: HashMap<String, ClFuncId>,
}

impl Ctx {
    /// Data the running program holds, for a patch: under its name, or the
    /// pointer to it where `pointers` says so.
    fn program_data(&mut self, name: &str) -> Result<ClDataId, Box<cranelift_module::ModuleError>> {
        if !self.pointers {
            return Ok(self.module.declare_data(name, Linkage::Import, true, false)?);
        }
        let id = self.module.declare_data(&format!("__imp_{name}"), Linkage::Import, true, false)?;
        self.imported.insert(id);
        Ok(id)
    }

    fn cl(&self, ty: MTy) -> Type {
        match ty {
            MTy::I8 => types::I8,
            MTy::I16 => types::I16,
            MTy::I32 => types::I32,
            MTy::I64 => types::I64,
            MTy::F32 => types::F32,
            MTy::F64 => types::F64,
            MTy::Ptr | MTy::Agg(_) => self.ptr,
            MTy::Vec(..) => unreachable!("vectors are written out lane by lane"),
        }
    }

    fn signature(&self, program: &Program, func: &Function) -> Result<Signature, Error> {
        if let Some(plan) = self.c_plan_of(program, func)? {
            let params: Vec<(MTy, bool)> = func.params.iter().map(|p| (func.locals[p.0 as usize], false)).collect();
            let export = program.exports.iter().find(|e| program.functions[e.func.0 as usize].symbol == func.symbol);
            let ret = func.ret.map(|r| (r, export.and_then(|e| e.ret_signed) == Some(true)));
            let mut sig = self.planned_signature(&plan, &params, ret);
            // An unsigned narrow result is zero-extended, as before.
            if let (Some(r), cabi::Ret::Scalar) = (func.ret, &plan.ret)
                && export.and_then(|e| e.ret_signed) == Some(false)
                && self.cl(r).bits() < 32
            {
                sig.returns[0] = AbiParam::new(self.cl(r)).uext();
            }
            return Ok(sig);
        }
        let mut sig = self.module.make_signature();
        if func.abi == Abi::Dovy {
            // The failure, or null.
            sig.returns.push(AbiParam::new(self.ptr));
        }
        if func.ret.is_some_and(MTy::is_agg) {
            sig.params.push(AbiParam::new(self.ptr));
        }
        for p in &func.params {
            sig.params.push(AbiParam::new(self.cl(func.locals[p.0 as usize])));
        }
        if let Some(r) = func.ret.filter(|r| !r.is_agg()) {
            // C reads a narrow integer an `@Export` gives as its C type
            // says, which some platforms leave to the callee.
            let export = program.exports.iter().find(|e| program.functions[e.func.0 as usize].symbol == func.symbol);
            let p = AbiParam::new(self.cl(r));
            sig.returns.push(match export.and_then(|e| e.ret_signed) {
                Some(true) => p.sext(),
                Some(false) => p.uext(),
                None => p,
            });
        }
        Ok(sig)
    }

    /// The plan of a function of the C convention that takes or gives a
    /// `@Layout(C)` value; none for one of scalars only.
    fn c_plan_of(&self, program: &Program, func: &Function) -> Result<Option<cabi::Plan>, Error> {
        if func.abi != Abi::C {
            return Ok(None);
        }
        let params: Vec<MTy> = func.params.iter().map(|p| func.locals[p.0 as usize]).collect();
        let plan = cabi::plan(self.arch, program, &params, func.ret).map_err(Error)?;
        Ok(plan.has_structs().then_some(plan))
    }

    /// The plan of a call to the C function `c`.
    fn c_plan(&self, program: &Program, c: &dovy_mir::Foreign) -> Result<cabi::Plan, Error> {
        let params: Vec<MTy> = c.params.iter().map(|p| p.0).collect();
        cabi::plan(self.arch, program, &params, c.ret.map(|r| r.0)).map_err(Error)
    }

    /// The Cranelift signature a plan gives.
    fn planned_signature(&self, plan: &cabi::Plan, params: &[(MTy, bool)], ret: Option<(MTy, bool)>) -> Signature {
        let mut sig = self.module.make_signature();
        let abi = |cx: &Self, (ty, signed): (MTy, bool)| {
            let t = cx.cl(ty);
            let p = AbiParam::new(t);
            match (t.is_int() && t.bits() < 32, signed) {
                (true, true) => p.sext(),
                (true, false) => p.uext(),
                _ => p,
            }
        };
        if plan.ret == cabi::Ret::Sret {
            sig.params.push(AbiParam::special(self.ptr, ArgumentPurpose::StructReturn));
        }
        let extended = |t: Type, signed: bool| {
            let p = AbiParam::new(t);
            match (t.bits() < 32, signed) {
                (true, true) => p.sext(),
                (true, false) => p.uext(),
                _ => p,
            }
        };
        for (pass, p) in plan.params.iter().zip(params) {
            match pass {
                cabi::Pass::Scalar => sig.params.push(abi(self, *p)),
                cabi::Pass::Parts { skip, parts } => {
                    sig.params.extend(skip.iter().map(|t| AbiParam::new(self.cl(*t))));
                    sig.params.extend(parts.iter().map(|(_, t)| AbiParam::new(self.cl(*t))));
                }
                cabi::Pass::Stack(size) => {
                    sig.params.push(AbiParam::special(self.ptr, ArgumentPurpose::StructArgument(*size)))
                }
                cabi::Pass::Ref => sig.params.push(AbiParam::new(self.ptr)),
                cabi::Pass::Enum(t, signed) => sig.params.push(extended(self.cl(*t), *signed)),
            }
        }
        match &plan.ret {
            cabi::Ret::Enum(t, signed) => sig.returns.push(extended(self.cl(*t), *signed)),
            cabi::Ret::Scalar => sig.returns.extend(ret.map(|r| abi(self, r))),
            cabi::Ret::Parts(parts) => sig.returns.extend(parts.iter().map(|(_, t)| AbiParam::new(self.cl(*t)))),
            cabi::Ret::None | cabi::Ret::Sret => {}
        }
        sig
    }

    /// A C function, called with the platform's C convention: narrow
    /// integers are extended as their C type says (chapter 15.2).
    fn foreign(&mut self, program: &Program, c: &dovy_mir::Foreign) -> Result<ClFuncId, Error> {
        if let Some(id) = self.foreigns.get(&c.symbol) {
            return Ok(*id);
        }
        // A variadic function is declared with the parameters C declares.
        let fixed;
        let c = match c.variadic {
            Some(n) => {
                fixed = dovy_mir::Foreign { params: c.params[..n].to_vec(), variadic: None, ..c.clone() };
                &fixed
            }
            None => c,
        };
        let sig = self.c_signature(program, c)?;
        let id = self
            .module
            .declare_function(&c.symbol, Linkage::Import, &sig)
            .map_err(|e| err("declaring a C function")(&e))?;
        self.foreigns.insert(c.symbol.clone(), id);
        Ok(id)
    }

    /// On x86-64 System V, a stub that sets `al`, which a variadic
    /// function reads as how many vector registers hold arguments, to 8,
    /// the most it may be, then jumps to the C function `c`.
    fn va_stub(&mut self, program: &Program, c: &dovy_mir::Foreign) -> Result<ClFuncId, Error> {
        if let Some(id) = self.va_stubs.get(&c.symbol) {
            return Ok(*id);
        }
        let target = self.foreign(program, c)?;
        let sig = self.module.make_signature();
        let name = format!("dovy$va${}", c.symbol);
        let id = self
            .module
            .declare_function(&name, Linkage::Local, &sig)
            .map_err(|e| err("declaring a variadic call stub")(&e))?;
        // mov al, 8; jmp rel32
        let bytes = [0xb0, 0x08, 0xe9, 0, 0, 0, 0];
        let reloc = cranelift_module::ModuleReloc {
            offset: 3,
            kind: cranelift_codegen::binemit::Reloc::X86CallPLTRel4,
            name: cranelift_module::ModuleRelocTarget::user(0, target.as_u32()),
            addend: -4,
        };
        self.module
            .define_function_bytes(id, 16, &bytes, &[reloc])
            .map_err(|e| err("defining a variadic call stub")(&e))?;
        self.va_stubs.insert(c.symbol.clone(), id);
        Ok(id)
    }

    /// The signature of a C function, with narrow integers extended as
    /// their C types say.
    fn c_signature(&self, program: &Program, c: &dovy_mir::Foreign) -> Result<Signature, Error> {
        let plan = self.c_plan(program, c)?;
        Ok(self.planned_signature(&plan, &c.params, c.ret))
    }

    fn import(&mut self, symbol: &'static str, params: &[Type], ret: Option<Type>) -> Result<ClFuncId, Error> {
        if let Some(id) = self.runtime.get(symbol) {
            return Ok(*id);
        }
        let mut sig = self.module.make_signature();
        // The C calling convention widens narrow integer arguments; the
        // runtime, compiled as C ABI code, relies on it.
        sig.params.extend(params.iter().map(|t| {
            let p = AbiParam::new(*t);
            if t.is_int() && t.bits() < 32 { p.uext() } else { p }
        }));
        sig.returns.extend(ret.map(AbiParam::new));
        let id = self
            .module
            .declare_function(symbol, Linkage::Import, &sig)
            .map_err(|e| err("declaring the runtime")(&e))?;
        self.runtime.insert(symbol, id);
        Ok(id)
    }
}

/// The development backend, behind the interface every backend implements
/// (chapter 21.8).
pub struct Cranelift;

impl dovy_codegen::Backend for Cranelift {
    fn name(&self) -> &'static str {
        "Cranelift"
    }

    fn capabilities(&self) -> dovy_codegen::Capabilities {
        dovy_codegen::Capabilities { architectures: vec!["x86_64", "aarch64"], optimizes: false }
    }

    fn compile(&self, program: &Program, options: &dovy_codegen::Options) -> Result<Vec<u8>, dovy_codegen::Error> {
        let isa = target_isa(options.target.as_ref()).map_err(|e| dovy_codegen::Error(e.0))?;
        compile_with(program, isa, options).map_err(|e| dovy_codegen::Error(e.0))
    }
}

/// Compile a program to the bytes of a relocatable object file.
pub fn compile(program: &Program, isa: OwnedTargetIsa, module_name: &str) -> Result<Vec<u8>, Error> {
    compile_with(program, isa, &dovy_codegen::Options::new(module_name))
}

/// Compile the function in `ctx` and define it as `id`: from the cache
/// when it holds the same function (`object(instance)`, chapter 21.3).
fn define(
    module: &mut ObjectModule,
    id: ClFuncId,
    ctx: &mut cranelift_codegen::Context,
    cache: Option<&mut cache::DiskCache>,
) -> Result<(), String> {
    let isa = module.isa().to_owned();
    let mut plane = cranelift_codegen::control::ControlPlane::default();
    match cache {
        Some(store) => {
            let (_, hit) = ctx.compile_with_cache(isa, store, &mut plane).map_err(|e| format!("{:?}", e.inner))?;
            if hit {
                store.hits += 1;
            } else {
                store.misses += 1;
            }
        }
        None => {
            ctx.compile(isa, &mut plane).map_err(|e| format!("{:?}", e.inner))?;
        }
    }
    let code = ctx.compiled_code().expect("the function was just compiled");
    let alignment = u64::from(code.buffer.min_alignment);
    let relocs: Vec<cranelift_module::ModuleReloc> =
        code.buffer.relocs().iter().map(|r| cranelift_module::ModuleReloc::from_mach_reloc(r, &ctx.func, id)).collect();
    let bytes = code.buffer.data().to_vec();
    module.define_function_bytes(id, alignment, &bytes, &relocs).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// Compile a program, or the part of it `options` asks for in a mixed
/// build, to the bytes of a relocatable object file.
pub fn compile_with(program: &Program, isa: OwnedTargetIsa, options: &dovy_codegen::Options) -> Result<Vec<u8>, Error> {
    let module_name = options.module_name.as_str();
    let split = options.part.is_some();
    let primary = options.primary();
    let hot = &options.hot;
    let builder =
        ObjectBuilder::new(isa, module_name, default_libcall_names()).map_err(|e| err("creating the object")(&e))?;
    let module = ObjectModule::new(builder);
    let ptr = module.target_config().pointer_type();
    let triple = module.isa().triple().clone();
    let absolute_data = triple.architecture
        == target_lexicon::Architecture::Aarch64(target_lexicon::Aarch64Architecture::Aarch64)
        && triple.binary_format == target_lexicon::BinaryFormat::Coff;
    let arch = dovy_codegen::c_arch(&triple);
    let mut cx = Ctx {
        arch,
        windows: triple.operating_system == target_lexicon::OperatingSystem::Windows,
        stack_checked: dovy_codegen::stack_checked(&triple),
        va_stubs: HashMap::new(),
        module,
        ptr,
        absolute_data,
        data: Vec::new(),
        data_len: Vec::new(),
        globals: Vec::new(),
        imported: std::collections::HashSet::new(),
        pointers: matches!(hot, dovy_codegen::Hot::Patch { .. })
            && triple.environment == target_lexicon::Environment::Msvc,
        vtables: Vec::new(),
        type_infos: Vec::new(),
        funcs: Vec::new(),
        runtime: HashMap::new(),
        foreigns: HashMap::new(),
        preempt: None,
        hot_slots: Vec::new(),
    };

    // Constant data: one read-only object per item, declared now and
    // defined after the functions (see below). In a mixed build, what must
    // exist once has a name the parts share, and the first part defines it.
    let shared = |cx: &mut Ctx, kind: dovy_codegen::Shared, i: usize, writable: bool| {
        if let dovy_codegen::Hot::Patch { n, shared, .. } = hot {
            match shared.get(&(kind, i)) {
                Some(name) => return cx.program_data(name).map_err(|e| err("declaring data")(&e)),
                None => {
                    let name = dovy_codegen::hot_symbol(&dovy_codegen::shared_symbol(kind, i), *n);
                    cx.module.declare_data(&name, Linkage::Export, writable, false)
                }
            }
        } else if split || *hot != dovy_codegen::Hot::Off {
            let name = dovy_codegen::shared_symbol(kind, i);
            let linkage = match (primary, hot) {
                (false, _) => Linkage::Import,
                (true, dovy_codegen::Hot::Exports) => Linkage::Export,
                (true, _) => Linkage::Hidden,
            };
            cx.module.declare_data(&name, linkage, writable, false)
        } else {
            cx.module.declare_anonymous_data(writable, false)
        }
        .map_err(|e| err("declaring data")(&e))
    };
    for i in 0..program.globals {
        let id = shared(&mut cx, dovy_codegen::Shared::Global, i as usize, true)?;
        cx.globals.push(id);
    }
    // A patch has the constants of its own functions only: it names the
    // others, which are empty, and never reads them.
    let used = |i: usize| match hot {
        dovy_codegen::Hot::Patch { data, .. } => data[i],
        _ => true,
    };
    let mut empty = None;
    for (i, bytes) in program.data.iter().enumerate() {
        let id = match empty {
            Some(id) if !used(i) => id,
            _ => cx.module.declare_anonymous_data(false, false).map_err(|e| err("declaring data")(&e))?,
        };
        if !used(i) && empty.is_none() {
            let mut desc = DataDescription::new();
            desc.define_zeroinit(8);
            cx.module.define_data(id, &desc).map_err(|e| err("defining data")(&e))?;
            empty = Some(id);
        }
        cx.data.push(id);
        cx.data_len.push(bytes.len());
    }
    for i in 0..program.vtables.len() {
        let id = shared(&mut cx, dovy_codegen::Shared::VTable, i, false)?;
        cx.vtables.push(id);
    }
    for i in 0..program.type_infos.len() {
        let id = shared(&mut cx, dovy_codegen::Shared::TypeInfo, i, false)?;
        cx.type_infos.push(id);
    }

    // Declare every function before defining any, so calls can go forward.
    for (i, func) in program.functions.iter().enumerate() {
        let sig = cx.signature(program, func)?;
        let exported = program.exports.iter().any(|e| e.func.0 as usize == i);
        // In a mixed build the parts call each other's functions by name.
        let linkage = match (exported, split, options.holds(i)) {
            (true, _, true) => Linkage::Export,
            (_, true, false) => Linkage::Import,
            (_, true, true) => Linkage::Hidden,
            _ => Linkage::Local,
        };
        // Live reload (30.8): a hot program exports every function; a patch
        // defines its own under new names and binds to the rest by name.
        let (name, linkage) = match hot {
            dovy_codegen::Hot::Off => (func.symbol.clone(), linkage),
            dovy_codegen::Hot::Exports => (func.symbol.clone(), Linkage::Export),
            dovy_codegen::Hot::Patch { n, .. } if options.holds(i) => {
                (dovy_codegen::hot_symbol(&func.symbol, *n), Linkage::Export)
            }
            dovy_codegen::Hot::Patch { imports, .. } => {
                (imports.get(&func.symbol).cloned().unwrap_or_else(|| func.symbol.clone()), Linkage::Import)
            }
        };
        let id = cx.module.declare_function(&name, linkage, &sig).map_err(|e| err("declaring a function")(&e))?;
        cx.funcs.push(id);
        // Live reload (30.8): every function a hot program or a patch
        // defines has a slot, `<name>$slot`, empty until a patch replaces
        // the function; the function starts by calling what it holds. A
        // patch writes data only, never code, so it loads where code pages
        // are signed or cannot be written (macOS, Windows).
        let slotted = match hot {
            dovy_codegen::Hot::Off => false,
            dovy_codegen::Hot::Exports => true,
            dovy_codegen::Hot::Patch { .. } => options.holds(i),
        };
        let slot = if slotted {
            let d = cx
                .module
                .declare_data(&dovy_codegen::hot_slot(&name), Linkage::Export, true, false)
                .map_err(|e| err("declaring a reload slot")(&e))?;
            let mut desc = DataDescription::new();
            let bytes = cx.ptr.bytes();
            desc.define_zeroinit(bytes as usize);
            desc.set_align(u64::from(bytes));
            cx.module.define_data(d, &desc).map_err(|e| err("defining a reload slot")(&e))?;
            Some(d)
        } else {
            None
        };
        cx.hot_slots.push(slot);
    }

    let mut ctx = cx.module.make_context();
    let mut fctx = FunctionBuilderContext::new();
    let mut compiled = Vec::with_capacity(program.functions.len());
    let mut cache = options
        .cache
        .as_deref()
        .filter(|_| !matches!(hot, dovy_codegen::Hot::Patch { .. }))
        .and_then(cache::DiskCache::open);
    for (index, func) in program.functions.iter().enumerate() {
        if !options.holds(index) {
            compiled.push(None);
            continue;
        }
        ctx.func.signature = cx.signature(program, func)?;
        ctx.func.name = UserFuncName::user(0, index as u32);
        let locs = {
            let b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            FnGen::run(&mut cx, program, func, index as u32, b)?
        };
        define(&mut cx.module, cx.funcs[index], &mut ctx, cache.as_mut())
            .map_err(|e| Error(format!("compiling `{}`: {e}", func.name)))?;
        compiled.push(Some(debug::Compiled::new(&ctx, cx.module.isa(), func, &locs)));
        cx.module.clear_context(&mut ctx);
    }
    if let (Some(c), Some(root)) = (&cache, &options.cache) {
        if std::env::var_os("DOVY_CACHE_STATS").is_some() {
            eprintln!("cache: {} reused, {} compiled", c.hits, c.misses);
        }
        cache::prune(root, cache::LIMIT_BYTES);
    }
    // Data is defined after the code, so that the code section comes first
    // in the object file and starts at address 0: Mach-O debuggers read
    // the debug information of object files without relocating it, and its
    // function addresses are offsets into that section (debug.rs).
    // `lazy let` cells: writable, zeroed.
    // A patch defines those the running program does not have.
    let defines = |kind: dovy_codegen::Shared, i: usize| match hot {
        dovy_codegen::Hot::Patch { shared, .. } => !shared.contains_key(&(kind, i)),
        _ => primary,
    };
    for (i, id) in cx.globals.iter().enumerate() {
        if !defines(dovy_codegen::Shared::Global, i) {
            continue;
        }
        let mut desc = DataDescription::new();
        desc.define_zeroinit(dovy_mir::GLOBAL_BYTES as usize);
        desc.set_align(8);
        cx.module.define_data(*id, &desc).map_err(|e| err("defining a global")(&e))?;
    }
    for (i, (bytes, id)) in program.data.iter().zip(&cx.data).enumerate() {
        if !used(i) {
            continue;
        }
        let mut desc = DataDescription::new();
        // An empty object would have no address of its own.
        let contents = if bytes.is_empty() { vec![0] } else { bytes.clone() };
        desc.define(contents.into_boxed_slice());
        // String literals start with a block header, read as words.
        desc.set_align(8);
        cx.module.define_data(*id, &desc).map_err(|e| err("defining data")(&e))?;
    }
    let word = program.ptr_bytes as usize;
    for (i, (vt, id)) in program.vtables.iter().zip(&cx.vtables).enumerate() {
        if !defines(dovy_codegen::Shared::VTable, i) {
            continue;
        }
        let mut desc = DataDescription::new();
        let first = VTABLE_HEADER_WORDS as usize;
        let mut bytes = vec![0u8; word * (first + vt.funcs.len())];
        let big_endian = triple.endianness().is_ok_and(|e| e == target_lexicon::Endianness::Big);
        for (i, v) in [vt.type_id, u64::from(vt.obj_offset)].into_iter().enumerate() {
            let at = &mut bytes[i * word..(i + 1) * word];
            if big_endian {
                at.copy_from_slice(&v.to_be_bytes()[8 - word..]);
            } else {
                at.copy_from_slice(&v.to_le_bytes()[..word]);
            }
        }
        desc.define(bytes.into_boxed_slice());
        for (i, f) in vt.funcs.iter().enumerate() {
            let fref = cx.module.declare_func_in_data(cx.funcs[f.0 as usize], &mut desc);
            desc.write_function_addr((word * (first + i)) as u32, fref);
        }
        cx.module.define_data(*id, &desc).map_err(|e| err("defining a method table")(&e))?;
    }
    for (i, (info, id)) in program.type_infos.iter().zip(&cx.type_infos).enumerate() {
        if !defines(dovy_codegen::Shared::TypeInfo, i) {
            continue;
        }
        let mut desc = DataDescription::new();
        // Drop, trace, flags, close, parent: the runtime's `TypeInfo`; then
        // the method table of a class in a hierarchy.
        let first = dovy_mir::TYPE_INFO_WORDS as usize;
        let mut bytes = vec![0u8; word * (first + info.methods.len())];
        let flags = u64::from(info.cyclic) | u64::from(info.shallow) << 1 | u64::from(info.seen) << 2;
        let big_endian = triple.endianness().is_ok_and(|e| e == target_lexicon::Endianness::Big);
        let at = &mut bytes[2 * word..3 * word];
        if big_endian {
            at.copy_from_slice(&flags.to_be_bytes()[8 - word..]);
        } else {
            at.copy_from_slice(&flags.to_le_bytes()[..word]);
        }
        desc.define(bytes.into_boxed_slice());
        for (i, f) in [(0, info.drop), (1, info.trace), (3, info.close)] {
            if let Some(f) = f {
                let fref = cx.module.declare_func_in_data(cx.funcs[f.0 as usize], &mut desc);
                desc.write_function_addr((word * i) as u32, fref);
            }
        }
        if let Some(p) = info.parent {
            let gv = cx.module.declare_data_in_data(cx.type_infos[p.0 as usize], &mut desc);
            desc.write_data_addr((word * 4) as u32, gv, 0);
        }
        for (i, e) in info.methods.iter().enumerate() {
            let at = (word * (first + i)) as u32;
            match e {
                dovy_mir::TableEntry::Func(f) => {
                    let fref = cx.module.declare_func_in_data(cx.funcs[f.0 as usize], &mut desc);
                    desc.write_function_addr(at, fref);
                }
                dovy_mir::TableEntry::VTable(v) => {
                    let gv = cx.module.declare_data_in_data(cx.vtables[v.0 as usize], &mut desc);
                    desc.write_data_addr(at, gv, 0);
                }
            }
        }
        cx.module.define_data(*id, &desc).map_err(|e| err("defining type information")(&e))?;
    }
    let tables: Vec<String> =
        (0..options.part.as_ref().map_or(1, |p| p.count)).map(dovy_codegen::table_symbol).collect();
    let symbol = options.table_symbol();
    let spare = if *hot == dovy_codegen::Hot::Exports { dovy_codegen::HOT_TABLE_SLOTS } else { 0 };
    let built = dovy_codegen::built(dovy_codegen::BUILT_CRANELIFT, options.opt);
    trace::define_table(
        &mut cx.module,
        program,
        &cx.funcs,
        &compiled,
        &symbol,
        primary.then_some(&tables[..]),
        spare,
        built,
    )?;

    // `dovy_entry`, called by the runtime, runs `fun main`.
    if let Some(entry) = program.entry.filter(|_| primary) {
        let sig = cx.module.make_signature();
        let entry_id = cx
            .module
            .declare_function(ENTRY_SYMBOL, Linkage::Export, &sig)
            .map_err(|e| err("declaring the entry point")(&e))?;
        let id = entry_id;
        ctx.func.signature = sig;
        ctx.func.name = UserFuncName::user(0, program.functions.len() as u32);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let block = b.create_block();
            b.switch_to_block(block);
            let main = cx.module.declare_func_in_func(cx.funcs[entry.0 as usize], b.func);
            let call = b.ins().call(main, &[]);
            let failure = b.inst_results(call)[0];
            let (bad, ok) = (b.create_block(), b.create_block());
            b.ins().brif(failure, bad, &[], ok, &[]);
            b.switch_to_block(bad);
            b.set_cold_block(bad);
            let mut sig = cx.module.make_signature();
            sig.params.push(AbiParam::new(cx.ptr));
            let uncaught = cx
                .module
                .declare_function("dovy_rt_uncaught", Linkage::Import, &sig)
                .map_err(|e| err("declaring the runtime")(&e))?;
            let uncaught = cx.module.declare_func_in_func(uncaught, b.func);
            b.ins().call(uncaught, &[failure]);
            b.ins().trap(TrapCode::user(1).unwrap());
            b.switch_to_block(ok);
            b.ins().return_(&[]);
            b.seal_all_blocks();
            b.finalize(cx.module.target_config());
        }
        cx.module.define_function(id, &mut ctx).map_err(|e| Error(format!("compiling the entry point: {e:?}")))?;
        cx.module.clear_context(&mut ctx);

        // The process's `main`, which the C start-up code calls: the
        // runtime's, so that a C library, which has none, links with the
        // same runtime.
        let mut sig = cx.module.make_signature();
        sig.params.push(AbiParam::new(types::I32));
        sig.params.push(AbiParam::new(cx.ptr));
        sig.returns.push(AbiParam::new(types::I32));
        let id = cx.module.declare_function("main", Linkage::Export, &sig).map_err(|e| err("declaring `main`")(&e))?;
        let mut rt_sig = sig.clone();
        rt_sig.params.push(AbiParam::new(cx.ptr));
        let rt = cx
            .module
            .declare_function(dovy_codegen::runtime_main(false), Linkage::Import, &rt_sig)
            .map_err(|e| err("declaring the runtime's main")(&e))?;
        ctx.func.signature = sig;
        ctx.func.name = UserFuncName::user(0, program.functions.len() as u32 + 1);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let block = b.create_block();
            b.append_block_params_for_function_params(block);
            b.switch_to_block(block);
            let mut args = b.block_params(block).to_vec();
            let entry_ref = cx.module.declare_func_in_func(entry_id, b.func);
            if cx.absolute_data {
                b.func.dfg.ext_funcs[entry_ref].colocated = false;
            }
            args.push(b.ins().func_addr(cx.ptr, entry_ref));
            let target = cx.module.declare_func_in_func(rt, b.func);
            if cx.absolute_data {
                b.func.dfg.ext_funcs[target].colocated = false;
            }
            let call = b.ins().call(target, &args);
            let code = b.inst_results(call)[0];
            b.ins().return_(&[code]);
            b.seal_all_blocks();
            b.finalize(cx.module.target_config());
        }
        cx.module.define_function(id, &mut ctx).map_err(|e| Error(format!("compiling `main`: {e:?}")))?;
        cx.module.clear_context(&mut ctx);
    }

    let funcs = cx.funcs.clone();
    let cie = cx.module.isa().create_systemv_cie();
    let mut product = cx.module.finish();
    debug::emit(&mut product, program, &funcs, &compiled, &triple, cie)?;
    product.emit().map_err(|e| err("writing the object file")(&e))
}

/// What a call calls.
#[derive(Clone, Copy)]
enum Target {
    Direct(cranelift_codegen::ir::FuncRef),
    Indirect(SigRef, Value),
}

/// Where a MIR local lives.
#[derive(Clone, Copy)]
enum Slot {
    Var(Variable),
    Mem(cranelift_codegen::ir::StackSlot),
}

struct FnGen<'c, 'b> {
    cx: &'c mut Ctx,
    program: &'c Program,
    func: &'c Function,
    b: FunctionBuilder<'b>,
    slots: Vec<Slot>,
    blocks: Vec<ClBlock>,
    sret: Option<Value>,
    /// For a function C calls that takes or gives a `@Layout(C)` value: how
    /// the C convention passes them.
    c_plan: Option<cabi::Plan>,
    /// The function's index in the program, which failures pass to the
    /// runtime to name the failing function.
    index: u32,
    /// Source positions; Cranelift's `SourceLoc(n)` is `locs[n - 1]`.
    locs: Vec<Loc>,
    /// The handler of failures the statement being generated raises.
    unwind: Option<BlockId>,
}

/// The locals whose address an operand takes.
fn addressed_locals(func: &Function) -> std::collections::HashSet<u32> {
    let mut out = std::collections::HashSet::new();
    let mut see = |o: &Operand| {
        if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
            out.insert(l.0);
        }
    };
    for block in &func.blocks {
        for s in &block.stmts {
            match &s.kind {
                Stmt::Assign(_, rv) => match rv {
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                        see(o)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                        see(a);
                        see(b);
                    }
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        see(a);
                        see(b);
                        see(c);
                    }
                },
                Stmt::Call { args, .. } => args.iter().for_each(&mut see),
                Stmt::Copy { .. } => {}
            }
        }
        match &block.term {
            Terminator::Branch { cond, .. } => see(cond),
            Terminator::Fail { message, .. } => see(message),
            _ => {}
        }
    }
    out
}

impl<'c, 'b> FnGen<'c, 'b> {
    /// Generate the body; returns the source positions its `SourceLoc`s index.
    fn run(
        cx: &'c mut Ctx,
        program: &'c Program,
        func: &'c Function,
        index: u32,
        mut b: FunctionBuilder<'b>,
    ) -> Result<Vec<Loc>, Error> {
        let mut slots = Vec::with_capacity(func.locals.len());
        let addressed = addressed_locals(func);
        for (i, ty) in func.locals.iter().enumerate() {
            // Variables of the source live in memory, where the debugger
            // finds them at any point (chapter 20.1). The key is the local.
            // So do scalars whose address is taken.
            let var = func.is_var(dovy_mir::LocalId(i as u32)) || addressed.contains(&(i as u32));
            slots.push(if ty.is_agg() || var {
                let size = program.size_of(*ty);
                let align = program.align_of(*ty).max(1);
                Slot::Mem(b.create_sized_stack_slot(StackSlotData::new_with_key(
                    StackSlotKind::ExplicitSlot,
                    size,
                    align.trailing_zeros() as u8,
                    StackSlotKey::new(i as u64),
                )))
            } else {
                Slot::Var(b.declare_var(cx.cl(*ty)))
            });
        }
        b.func.params.ensure_base_srcloc(SourceLoc::new(0));
        let blocks: Vec<ClBlock> = func.blocks.iter().map(|_| b.create_block()).collect();
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        let mut g = FnGen {
            cx,
            program,
            func,
            b,
            slots,
            blocks,
            sret: None,
            c_plan: None,
            index,
            locs: Vec::new(),
            unwind: None,
        };
        g.set_loc(func.loc);
        g.b.switch_to_block(entry);
        // Live reload (30.8): the new code in the function's slot, when a
        // patch put some there, is called with the same arguments and its
        // results returned.
        if let Some(slot) = g.cx.hot_slots.get(index as usize).copied().flatten() {
            let all: Vec<Value> = g.b.block_params(entry).to_vec();
            let at = g.data_addr(slot);
            let ptr = g.cx.ptr;
            let target = g.b.ins().load(ptr, MemFlagsData::trusted(), at, 0);
            let (redirect, body) = (g.b.create_block(), g.b.create_block());
            g.b.ins().brif(target, redirect, &[], body, &[]);
            g.b.switch_to_block(redirect);
            g.b.set_cold_block(redirect);
            let sig = g.b.func.signature.clone();
            let sigref = g.b.import_signature(sig);
            let call = g.b.ins().call_indirect(sigref, target, &all);
            let results = g.b.inst_results(call).to_vec();
            g.b.ins().return_(&results);
            g.b.switch_to_block(body);
        }
        let params: Vec<Value> = g.b.block_params(entry).to_vec();
        let mut params = params.into_iter();
        g.c_plan = g.cx.c_plan_of(program, func)?;
        if func.ret.is_some_and(MTy::is_agg) && g.c_plan.as_ref().is_none_or(|p| p.ret == cabi::Ret::Sret) {
            g.sret = params.next();
        }
        // Deep enough to leave room under this frame (chapter 9.6)? The
        // stack's size is a power of two and so is where it starts, so
        // the low bits of an address in it are the bytes left under it.
        if func.abi == Abi::Dovy && g.c_plan.is_none() && g.cx.stack_checked {
            let frame: u64 = func
                .locals
                .iter()
                .zip(&g.slots)
                .filter(|(_, s)| matches!(s, Slot::Mem(_)))
                .map(|(t, _)| program.size_of(*t).max(1) as u64)
                .sum();
            let room = dovy_codegen::STACK_ROOM + if frame >= dovy_codegen::STACK_FRAME { frame } else { 0 };
            let ptr = g.cx.ptr;
            let fp = g.b.ins().get_frame_pointer(ptr);
            let left = g.b.ins().band_imm_u(fp, (dovy_codegen::STACK_SIZE - 1) as i64);
            let full = g.b.ins().icmp_imm_u(IntCC::UnsignedLessThan, left, room as i64);
            let (bad, ok) = (g.b.create_block(), g.b.create_block());
            g.b.set_cold_block(bad);
            g.b.ins().brif(full, bad, &[], ok, &[]);
            g.b.switch_to_block(bad);
            let f = g.cx.import("dovy_rt_stack_overflow", &[ptr], None)?;
            let fref = g.cx.module.declare_func_in_func(f, g.b.func);
            g.b.ins().call(fref, &[fp]);
            g.b.ins().trap(TrapCode::user(1).unwrap());
            g.b.switch_to_block(ok);
        }
        // Every scalar starts at zero, so no path reads an undefined one.
        for (i, ty) in func.locals.iter().enumerate() {
            if let Slot::Var(v) = g.slots[i] {
                let zero = g.zero(*ty);
                g.b.def_var(v, zero);
            }
        }
        // From C: each `@Layout(C)` value as the C convention passed it.
        if let Some(plan) = g.c_plan.clone() {
            for (p, pass) in func.params.iter().zip(&plan.params) {
                let ty = func.locals[p.0 as usize];
                match pass {
                    cabi::Pass::Scalar => {
                        let value = params.next().expect("a parameter");
                        match g.slots[p.0 as usize] {
                            Slot::Var(v) => g.b.def_var(v, value),
                            Slot::Mem(_) => g.store(Place::local(*p, ty), value),
                        }
                    }
                    cabi::Pass::Parts { skip, parts } => {
                        params.by_ref().take(skip.len()).for_each(drop);
                        let tmp = g.struct_slot(ty);
                        for (off, _) in parts {
                            let v = params.next().expect("a part of a struct");
                            g.b.ins().stack_store(g.cx.ptr, v, tmp, *off as i32);
                        }
                        let (dst, src) = (g.addr(Place::local(*p, ty)), g.b.ins().stack_addr(g.cx.ptr, tmp, 0));
                        g.copy(dst, src, ty);
                    }
                    cabi::Pass::Stack(_) | cabi::Pass::Ref => {
                        let src = params.next().expect("a struct's address");
                        let dst = g.addr(Place::local(*p, ty));
                        g.copy(dst, src, ty);
                    }
                    cabi::Pass::Enum(..) => {
                        let v = params.next().expect("an enum's value");
                        let dst = g.addr(Place::local(*p, ty));
                        g.b.ins().store(MemFlagsData::trusted(), v, dst, 0);
                    }
                }
            }
        }
        let plain = if g.c_plan.is_some() { &[][..] } else { &func.params[..] };
        for (p, value) in plain.iter().zip(params) {
            let ty = func.locals[p.0 as usize];
            match g.slots[p.0 as usize] {
                Slot::Var(v) => g.b.def_var(v, value),
                Slot::Mem(_) if ty.is_agg() => {
                    let dst = g.addr(Place::local(*p, ty));
                    g.copy(dst, value, ty);
                }
                Slot::Mem(_) => g.store(Place::local(*p, ty), value),
            }
        }
        let first = g.blocks[0];
        g.b.ins().jump(first, &[]);
        for (i, block) in func.blocks.iter().enumerate() {
            g.b.switch_to_block(g.blocks[i]);
            for s in &block.stmts {
                g.set_loc(s.loc);
                g.unwind = s.unwind;
                g.stmt(&s.kind)?;
            }
            g.set_loc(block.term_loc);
            g.unwind = block.unwind;
            g.term(&block.term)?;
        }
        g.b.seal_all_blocks();
        g.b.finalize(g.cx.module.target_config());
        Ok(g.locs)
    }

    fn set_loc(&mut self, loc: Loc) {
        if loc.line == 0 {
            return;
        }
        let n = match self.locs.iter().rposition(|l| *l == loc) {
            Some(i) => i,
            None => {
                self.locs.push(loc);
                self.locs.len() - 1
            }
        };
        self.b.set_srcloc(SourceLoc::new(n as u32 + 1));
    }

    /// The address held in a pointer local.
    fn pointer(&mut self, l: dovy_mir::LocalId) -> Value {
        match self.slots[l.0 as usize] {
            Slot::Var(v) => self.b.use_var(v),
            Slot::Mem(ss) => self.b.ins().stack_load(self.cx.ptr, self.cx.ptr, ss, 0),
        }
    }

    fn zero(&mut self, ty: MTy) -> Value {
        match ty {
            MTy::F32 => self.b.ins().f32const(0.0),
            MTy::F64 => self.b.ins().f64const(0.0),
            t => self.b.ins().iconst(self.cx.cl(t), 0),
        }
    }

    // -------------------------------------------------------------- places

    fn addr(&mut self, p: Place) -> Value {
        match p.base {
            Base::Local(l) => match self.slots[l.0 as usize] {
                Slot::Mem(ss) => self.b.ins().stack_addr(self.cx.ptr, ss, p.offset as i32),
                Slot::Var(_) => panic!("the address of scalar local _{} was taken", l.0),
            },
            Base::Deref(l) => {
                let base = self.pointer(l);
                if p.offset == 0 { base } else { self.b.ins().iadd_imm_s(base, p.offset as i64) }
            }
        }
    }

    fn load(&mut self, p: Place) -> Value {
        let ty = self.cx.cl(p.ty);
        match p.base {
            Base::Local(l) => match self.slots[l.0 as usize] {
                Slot::Var(v) => self.b.use_var(v),
                Slot::Mem(ss) => self.b.ins().stack_load(self.cx.ptr, ty, ss, p.offset as i32),
            },
            Base::Deref(l) => {
                let base = self.pointer(l);
                self.b.ins().load(ty, MemFlagsData::trusted(), base, p.offset as i32)
            }
        }
    }

    fn store(&mut self, p: Place, value: Value) {
        match p.base {
            Base::Local(l) => match self.slots[l.0 as usize] {
                Slot::Var(v) => self.b.def_var(v, value),
                Slot::Mem(ss) => {
                    self.b.ins().stack_store(self.cx.ptr, value, ss, p.offset as i32);
                }
            },
            Base::Deref(l) => {
                let base = self.pointer(l);
                self.b.ins().store(MemFlagsData::trusted(), value, base, p.offset as i32);
            }
        }
    }

    fn copy(&mut self, dst: Value, src: Value, ty: MTy) {
        let size = self.program.size_of(ty) as u64;
        let align = self.program.align_of(ty).clamp(1, 8) as u8;
        let config = self.cx.module.target_config();
        self.b.emit_small_memory_copy(config, dst, src, size, align, align, false, MemFlagsData::trusted());
    }

    fn operand(&mut self, o: &Operand) -> Value {
        match *o {
            Operand::Copy(p) => self.load(p),
            Operand::Addr(p) => self.addr(p),
            Operand::Const(Const::Int(v, ty)) => {
                let t = self.cx.cl(ty);
                let bits = t.bits();
                let v = if bits < 64 { v & ((1i64 << bits) - 1) } else { v };
                self.b.ins().iconst(t, v)
            }
            Operand::Const(Const::F32(v)) => self.b.ins().f32const(v),
            Operand::Const(Const::F64(v)) => self.b.ins().f64const(v),
            Operand::Const(Const::Data(d)) => self.data_addr(self.cx.data[d.0 as usize]),
            Operand::Const(Const::DataAt(d, off)) => {
                let base = self.data_addr(self.cx.data[d.0 as usize]);
                self.b.ins().iadd_imm_s(base, i64::from(off))
            }
            Operand::Const(Const::VTable(v)) => self.data_addr(self.cx.vtables[v.0 as usize]),
            Operand::Const(Const::TypeInfo(id)) => self.data_addr(self.cx.type_infos[id.0 as usize]),
            Operand::Const(Const::Global(g)) => self.data_addr(self.cx.globals[g as usize]),
            Operand::Const(Const::FuncAddr(id)) => {
                let fref = self.cx.module.declare_func_in_func(self.cx.funcs[id.0 as usize], self.b.func);
                if self.cx.absolute_data {
                    self.b.func.dfg.ext_funcs[fref].colocated = false;
                }
                self.b.ins().func_addr(self.cx.ptr, fref)
            }
            Operand::Const(Const::ForeignAddr(id)) => {
                let c = self.program.foreigns[id.0 as usize].clone();
                let cl = self.cx.foreign(self.program, &c).expect("declaring a C function");
                let fref = self.cx.module.declare_func_in_func(cl, self.b.func);
                self.b.func.dfg.ext_funcs[fref].colocated = false;
                self.b.ins().func_addr(self.cx.ptr, fref)
            }
        }
    }

    /// The Cranelift type of an operand.
    fn operand_ty(&self, o: &Operand) -> Type {
        match *o {
            Operand::Copy(p) => self.cx.cl(p.ty),
            Operand::Const(Const::Int(_, ty)) => self.cx.cl(ty),
            Operand::Const(Const::F32(_)) => types::F32,
            Operand::Const(Const::F64(_)) => types::F64,
            Operand::Addr(_)
            | Operand::Const(
                Const::Data(_)
                | Const::DataAt(..)
                | Const::VTable(_)
                | Const::FuncAddr(_)
                | Const::ForeignAddr(_)
                | Const::TypeInfo(_)
                | Const::Global(_),
            ) => self.cx.ptr,
        }
    }

    fn data_addr(&mut self, id: ClDataId) -> Value {
        let gv = self.cx.module.declare_data_in_func(id, self.b.func);
        if self.cx.absolute_data
            && let GlobalValueData::Symbol { colocated, .. } = &mut self.b.func.global_values[gv]
        {
            *colocated = false;
        }
        let at = self.b.ins().symbol_value(self.cx.ptr, gv);
        if self.cx.imported.contains(&id) {
            return self.b.ins().load(self.cx.ptr, MemFlagsData::trusted(), at, 0);
        }
        at
    }

    /// A preemption poll (chapter 11.1): read the runtime's flag, and
    /// only when it is set call the slow path, which may yield.
    /// An atomic operation on an element of a `List<Int>`'s block, as an
    /// instruction rather than a call into the runtime (chapter 28.4).
    fn atomic(&mut self, rt: RuntimeFn, dest: Option<Place>, args: &[Operand]) {
        let list = self.operand(&args[0]);
        let index = self.operand(&args[1]);
        let offset = self.b.ins().ishl_imm_u(index, 3);
        let base = self.b.ins().iadd(list, offset);
        let at = self.b.ins().iadd_imm_s(base, dovy_codegen::LIST_HEAD);
        let flags = MemFlagsData::trusted();
        let value = match rt {
            RuntimeFn::AtomicLoad => Some(self.b.ins().atomic_load(types::I64, flags, at)),
            RuntimeFn::AtomicStore => {
                let v = self.operand(&args[2]);
                self.b.ins().atomic_store(flags, v, at);
                None
            }
            RuntimeFn::AtomicSwap | RuntimeFn::AtomicAdd => {
                let v = self.operand(&args[2]);
                let op = if rt == RuntimeFn::AtomicAdd { AtomicRmwOp::Add } else { AtomicRmwOp::Xchg };
                Some(self.b.ins().atomic_rmw(types::I64, flags, op, at, v))
            }
            _ => {
                let (e, x) = (self.operand(&args[2]), self.operand(&args[3]));
                Some(self.b.ins().atomic_cas(flags, at, e, x))
            }
        };
        if let (Some(d), Some(v)) = (dest, value) {
            self.store(d, v);
        }
    }

    fn poll(&mut self) -> Result<(), Error> {
        let id = match self.cx.preempt {
            Some(id) => id,
            None => {
                let id = self.cx.program_data(PREEMPT_SYMBOL).map_err(|e| err("declaring the preemption flag")(&e))?;
                self.cx.preempt = Some(id);
                id
            }
        };
        let flag = self.data_addr(id);
        let set = self.b.ins().load(types::I8, MemFlagsData::trusted(), flag, 0);
        let (slow, go_on) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(slow);
        self.b.ins().brif(set, slow, &[], go_on, &[]);
        self.b.switch_to_block(slow);
        let f = self.cx.import(RuntimeFn::Poll.symbol(), &[], None)?;
        let fref = self.cx.module.declare_func_in_func(f, self.b.func);
        self.b.ins().call(fref, &[]);
        self.b.ins().jump(go_on, &[]);
        self.b.switch_to_block(go_on);
        Ok(())
    }

    // -------------------------------------------------------------- checks

    /// Fail with `kind` at `site` when `cond` is not zero.
    fn check(&mut self, cond: Value, kind: TrapKind, site: Site) -> Result<(), Error> {
        if site == PROVED {
            return Ok(());
        }
        let (bad, ok) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(bad);
        self.b.ins().brif(cond, bad, &[], ok, &[]);
        self.b.switch_to_block(bad);
        self.trap(kind, site)?;
        self.b.switch_to_block(ok);
        Ok(())
    }

    /// The site, then what the runtime needs for the stack trace: this
    /// frame's frame pointer and this function's index.
    fn site_args(&mut self, site: Site) -> [Value; 4] {
        let p = self.data_addr(self.cx.data[site.0 as usize]);
        let len = self.b.ins().iconst(self.cx.ptr, self.cx.data_len[site.0 as usize] as i64);
        let fp = self.b.ins().get_frame_pointer(self.cx.ptr);
        let index = self.b.ins().iconst(types::I32, self.index as i64);
        [p, len, fp, index]
    }

    fn trap(&mut self, kind: TrapKind, site: Site) -> Result<(), Error> {
        let ptr = self.cx.ptr;
        let f = self.cx.import(TRAP_VALUE_SYMBOL, &[types::I32, ptr, ptr, ptr, types::I32], Some(ptr))?;
        let fref = self.cx.module.declare_func_in_func(f, self.b.func);
        let k = self.b.ins().iconst(types::I32, kind as i64);
        let [p, len, fp, index] = self.site_args(site);
        let failure = self.call(Target::Direct(fref), &[k, p, len, fp, index])[0];
        self.raise(failure)
    }

    /// Go on with `failure`: to the handler of the current statement, which
    /// finds it in the function's `exn` local, or out of the function. The
    /// current block ends.
    fn raise(&mut self, failure: Value) -> Result<(), Error> {
        if let Some(h) = self.unwind {
            let exn = self.func.exn.expect("a function with handlers has an `exn` local");
            self.store(Place::local(exn, MTy::Ptr), failure);
            let target = self.blocks[h.0 as usize];
            self.b.ins().jump(target, &[]);
        } else if self.func.abi == Abi::Dovy {
            match self.func.ret.filter(|t| !t.is_agg()) {
                Some(t) => {
                    let zero = self.zero(t);
                    self.b.ins().return_(&[failure, zero]);
                }
                None => {
                    self.b.ins().return_(&[failure]);
                }
            }
        } else {
            // Glue the runtime or C calls: a failure cannot go further.
            let f = self.cx.import("dovy_rt_uncaught", &[self.cx.ptr], None)?;
            let fref = self.cx.module.declare_func_in_func(f, self.b.func);
            self.b.ins().call(fref, &[failure]);
            self.b.ins().trap(TrapCode::user(1).unwrap());
        }
        Ok(())
    }

    /// What a Dovy function returns first when it did not fail: null. Glue
    /// for C returns nothing more.
    fn no_failure(&mut self) -> Vec<Value> {
        if self.func.abi == Abi::Dovy { vec![self.b.ins().iconst(self.cx.ptr, 0)] } else { Vec::new() }
    }

    /// Raise `failure` when it is not null; the code after goes on in a new
    /// block.
    fn check_failure(&mut self, failure: Value) -> Result<(), Error> {
        let (bad, ok) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(failure, bad, &[], ok, &[]);
        self.b.switch_to_block(bad);
        self.b.set_cold_block(bad);
        self.raise(failure)?;
        self.b.switch_to_block(ok);
        Ok(())
    }

    /// A plain call: the results.
    fn call(&mut self, target: Target, args: &[Value]) -> Vec<Value> {
        let inst = match target {
            Target::Direct(f) => self.b.ins().call(f, args),
            Target::Indirect(sig, callee) => self.b.ins().call_indirect(sig, callee, args),
        };
        self.b.inst_results(inst).to_vec()
    }

    /// A call of a C function, directly or through a pointer, with its
    /// `@Layout(C)` values passed as the platform's C convention says.
    fn c_call(
        &mut self,
        id: dovy_mir::ForeignId,
        callee: &Callee,
        dest: Option<Place>,
        args: &[Operand],
    ) -> Result<(), Error> {
        let c = &self.program.foreigns[id.0 as usize];
        if let Some(n) = c.variadic {
            return self.c_variadic_call(c, n, dest, args);
        }
        let plan = self.cx.c_plan(self.program, c)?;
        let mut values = Vec::new();
        if plan.ret == cabi::Ret::Sret {
            values.push(self.addr(dest.expect("a struct result has a destination")));
        }
        for ((a, (ty, _)), pass) in args.iter().zip(&c.params).zip(&plan.params) {
            let v = self.operand(a);
            match pass {
                cabi::Pass::Scalar => values.push(v),
                cabi::Pass::Parts { skip, parts } => {
                    for t in skip {
                        let t = self.cx.cl(*t);
                        let zero = if t.is_float() { self.b.ins().f64const(0.0) } else { self.b.ins().iconst(t, 0) };
                        values.push(zero);
                    }
                    let tmp = self.struct_copy(v, *ty);
                    for (off, t) in parts {
                        let t = self.cx.cl(*t);
                        values.push(self.b.ins().stack_load(self.cx.ptr, t, tmp, *off as i32));
                    }
                }
                cabi::Pass::Stack(_) | cabi::Pass::Ref => {
                    let tmp = self.struct_copy(v, *ty);
                    values.push(self.b.ins().stack_addr(self.cx.ptr, tmp, 0));
                }
                cabi::Pass::Enum(t, _) => values.push(self.b.ins().load(self.cx.cl(*t), MemFlagsData::trusted(), v, 0)),
            }
        }
        let results = match callee {
            Callee::ForeignPtr(_, p) => {
                let sig = self.cx.c_signature(self.program, c)?;
                let sigref = self.b.import_signature(sig);
                let target = self.load(*p);
                self.call(Target::Indirect(sigref, target), &values)
            }
            _ => {
                let f = self.cx.foreign(self.program, c)?;
                let fref = self.cx.module.declare_func_in_func(f, self.b.func);
                self.call(Target::Direct(fref), &values)
            }
        };
        match (&plan.ret, dest) {
            (cabi::Ret::Scalar, Some(d)) => self.store(d, results[0]),
            (cabi::Ret::Enum(..), Some(d)) => {
                let at = self.addr(d);
                self.b.ins().store(MemFlagsData::trusted(), results[0], at, 0);
            }
            (cabi::Ret::Parts(parts), Some(d)) => {
                let tmp = self.struct_slot(d.ty);
                for ((off, _), r) in parts.iter().zip(results) {
                    self.b.ins().stack_store(self.cx.ptr, r, tmp, *off as i32);
                }
                let (dst, src) = (self.addr(d), self.b.ins().stack_addr(self.cx.ptr, tmp, 0));
                self.copy(dst, src, d.ty);
            }
            _ => {}
        }
        Ok(())
    }

    /// A call of a C variadic function: its declared parameters as for any
    /// C call, then its variable arguments, already promoted, where the
    /// platform's convention for `...` puts them.
    fn c_variadic_call(
        &mut self,
        c: &dovy_mir::Foreign,
        n: usize,
        dest: Option<Place>,
        args: &[Operand],
    ) -> Result<(), Error> {
        let fixed = dovy_mir::Foreign { params: c.params[..n].to_vec(), variadic: None, ..c.clone() };
        let plan = self.cx.c_plan(self.program, &fixed)?;
        let scalar = |p: &cabi::Pass| matches!(p, cabi::Pass::Scalar | cabi::Pass::Enum(..));
        if !plan.params.iter().all(scalar)
            || !matches!(plan.ret, cabi::Ret::None | cabi::Ret::Scalar | cabi::Ret::Enum(..))
        {
            return Err(Error(format!(
                "`{}` is variadic and takes or gives a struct by value, which is not compiled yet",
                c.symbol
            )));
        }
        let mut sig = self.cx.planned_signature(&plan, &fixed.params, fixed.ret);
        let mut values = Vec::new();
        for (a, pass) in args[..n].iter().zip(&plan.params) {
            let v = self.operand(a);
            values.push(match pass {
                cabi::Pass::Enum(t, _) => self.b.ins().load(self.cx.cl(*t), MemFlagsData::trusted(), v, 0),
                _ => v,
            });
        }
        if let cabi::Arch::Aapcs64 { apple: true } = self.cx.arch {
            // Apple passes every variable argument on the stack, in 8 bytes:
            // fill the argument registers first.
            let gp = sig.params.iter().filter(|p| p.value_type.is_int()).count();
            let fp = sig.params.iter().filter(|p| p.value_type.is_float()).count();
            for _ in gp..8 {
                sig.params.push(AbiParam::new(types::I64));
                values.push(self.b.ins().iconst(types::I64, 0));
            }
            for _ in fp..8 {
                sig.params.push(AbiParam::new(types::F64));
                values.push(self.b.ins().f64const(0.0));
            }
        }
        for (a, (ty, signed)) in args[n..].iter().zip(&c.params[n..]) {
            let mut v = self.operand(a);
            let mut t = self.cx.cl(*ty);
            if self.cx.windows && t.is_float() {
                // Windows reads a variable `double` from an integer register.
                v = self.b.ins().bitcast(types::I64, MemFlagsData::new(), v);
                t = types::I64;
            } else if matches!(self.cx.arch, cabi::Arch::Aapcs64 { apple: true }) && t.is_int() && t.bits() < 64 {
                v = if *signed { self.b.ins().sextend(types::I64, v) } else { self.b.ins().uextend(types::I64, v) };
                t = types::I64;
            }
            sig.params.push(AbiParam::new(t));
            values.push(v);
        }
        let callee = if self.cx.arch == cabi::Arch::SysV64 {
            self.cx.va_stub(self.program, c)?
        } else {
            self.cx.foreign(self.program, c)?
        };
        let fref = self.cx.module.declare_func_in_func(callee, self.b.func);
        let target = self.b.ins().func_addr(self.cx.ptr, fref);
        let sigref = self.b.import_signature(sig);
        let results = self.call(Target::Indirect(sigref, target), &values);
        match (&plan.ret, dest, results.first()) {
            (cabi::Ret::Enum(..), Some(d), Some(r)) => {
                let at = self.addr(d);
                self.b.ins().store(MemFlagsData::trusted(), *r, at, 0);
            }
            (_, Some(d), Some(r)) => self.store(d, *r),
            _ => {}
        }
        Ok(())
    }

    /// A stack slot for a C struct, at least 16 bytes and a multiple of 8,
    /// so that its registers' worth may be read or written whole.
    fn struct_slot(&mut self, ty: MTy) -> cranelift_codegen::ir::StackSlot {
        let size = self.program.size_of(ty).max(16).next_multiple_of(8);
        let align = self.program.align_of(ty).max(8);
        self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            size,
            align.trailing_zeros() as u8,
        ))
    }

    /// A copy of the C struct at `src` in a new [`Self::struct_slot`].
    fn struct_copy(&mut self, src: Value, ty: MTy) -> cranelift_codegen::ir::StackSlot {
        let tmp = self.struct_slot(ty);
        let dst = self.b.ins().stack_addr(self.cx.ptr, tmp, 0);
        self.copy(dst, src, ty);
        tmp
    }

    // ---------------------------------------------------------- statements

    fn stmt(&mut self, s: &Stmt) -> Result<(), Error> {
        // Vectors are written out lane by lane: the release backend keeps
        // them whole.
        if let Some(lanes) = dovy_mir::vector::lanes(s) {
            for s in &lanes {
                self.stmt(s)?;
            }
            return Ok(());
        }
        match s {
            Stmt::Assign(dst, rv) => {
                let v = self.rvalue(rv)?;
                self.store(*dst, v);
            }
            Stmt::Copy { dst, src } => {
                let (d, s) = (self.addr(*dst), self.addr(*src));
                self.copy(d, s, dst.ty);
            }
            Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. } => self.poll()?,
            Stmt::Call { dest, callee: Callee::Runtime(rt), args }
                if atomic_op(*rt) && self.cx.ptr == types::I64 && !dovy_codegen::recorded_build() =>
            {
                self.atomic(*rt, *dest, args);
            }
            Stmt::Call { dest, callee, args } => {
                let mut values = Vec::with_capacity(args.len() + 1);
                let sret = dest.is_some_and(|d| d.ty.is_agg());
                if sret {
                    values.push(self.addr(dest.unwrap()));
                }
                for a in args {
                    values.push(self.operand(a));
                }
                if let Callee::Foreign(id) | Callee::ForeignPtr(id, _) = callee {
                    return self.c_call(*id, callee, *dest, args);
                }
                if let Callee::Indirect(p) | Callee::IndirectC(p) = callee {
                    let dovy = matches!(callee, Callee::Indirect(_));
                    let mut sig = self.cx.module.make_signature();
                    if dovy {
                        sig.returns.push(AbiParam::new(self.cx.ptr));
                    }
                    if sret {
                        sig.params.push(AbiParam::new(self.cx.ptr));
                    }
                    sig.params.extend(args.iter().map(|a| AbiParam::new(self.operand_ty(a))));
                    if let Some(d) = dest.filter(|d| !d.ty.is_agg()) {
                        sig.returns.push(AbiParam::new(self.cx.cl(d.ty)));
                    }
                    let sigref = self.b.import_signature(sig);
                    let target = self.load(*p);
                    let mut results = self.call(Target::Indirect(sigref, target), &values);
                    if dovy {
                        let failure = results.remove(0);
                        self.check_failure(failure)?;
                    }
                    if let Some(d) = dest
                        && !sret
                    {
                        self.store(*d, results[0]);
                    }
                    return Ok(());
                }
                if let Callee::Runtime(RuntimeFn::Rethrow) = callee {
                    let failure = values[0];
                    self.raise(failure)?;
                    let dead = self.b.create_block();
                    self.b.switch_to_block(dead);
                    return Ok(());
                }
                // Whether the call gives a failure first.
                let mut fails = false;
                let target = match callee {
                    Callee::Func(id) => {
                        fails = true;
                        self.cx.funcs[id.0 as usize]
                    }
                    Callee::Runtime(rt) if rt.raises() => {
                        // The functions that park give a failure, or null.
                        fails = true;
                        let (params, _) = rt.signature();
                        let params: Vec<Type> = params.iter().map(|t| self.cx.cl(*t)).collect();
                        let symbol: &'static str = Box::leak(format!("{}_value", rt.symbol()).into_boxed_str());
                        self.cx.import(symbol, &params, Some(self.cx.ptr))?
                    }
                    Callee::Runtime(rt) => {
                        let (params, ret) = rt.signature();
                        let params: Vec<Type> = params.iter().map(|t| self.cx.cl(*t)).collect();
                        let ret = ret.map(|t| self.cx.cl(t));
                        self.cx.import(rt.symbol(), &params, ret)?
                    }
                    Callee::Indirect(_) | Callee::IndirectC(_) | Callee::Foreign(_) | Callee::ForeignPtr(..) => {
                        unreachable!("handled above")
                    }
                };
                let fref = self.cx.module.declare_func_in_func(target, self.b.func);
                let mut results = self.call(Target::Direct(fref), &values);
                if fails {
                    let failure = results.remove(0);
                    self.check_failure(failure)?;
                }
                if let Some(d) = dest
                    && !sret
                {
                    self.store(*d, results[0]);
                }
            }
        }
        Ok(())
    }

    fn rvalue(&mut self, rv: &Rvalue) -> Result<Value, Error> {
        Ok(match rv {
            Rvalue::Use(o) => self.operand(o),
            Rvalue::Splat(_) => unreachable!("vectors are written out lane by lane"),
            Rvalue::Bin(op, num, a, b, site) => {
                let (a, b) = (self.operand(a), self.operand(b));
                self.binary(*op, *num, a, b, *site)?
            }
            Rvalue::Offset(a, b, k) => {
                let (a, b) = (self.operand(a), self.operand(b));
                let off = self.b.ins().imul_imm_u(b, i64::from(*k));
                self.b.ins().iadd(a, off)
            }
            Rvalue::Fma(_, a, b, c) => {
                let (a, b, c) = (self.operand(a), self.operand(b), self.operand(c));
                self.b.ins().fma(a, b, c)
            }
            Rvalue::Select(_, c, a, b) => {
                let (c, a, b) = (self.operand(c), self.operand(a), self.operand(b));
                self.b.ins().select(c, a, b)
            }
            Rvalue::Un(op, num, a, site) => {
                let a = self.operand(a);
                match (op, num) {
                    (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
                    (UnOp::Neg, Num::Float { .. }) => self.b.ins().fneg(a),
                    (UnOp::Neg, Num::Int { bits, signed }) => {
                        if *signed {
                            let min = self.b.ins().iconst(self.cx.cl(num.mty()), int_min(*bits));
                            let is_min = self.b.ins().icmp(IntCC::Equal, a, min);
                            self.check(is_min, TrapKind::Overflow, *site)?;
                        }
                        self.b.ins().ineg(a)
                    }
                    (UnOp::Not, _) => self.b.ins().bnot(a),
                    (UnOp::Sqrt, _) => self.b.ins().sqrt(a),
                }
            }
            Rvalue::Cast { from, to, value, site } => {
                let v = self.operand(value);
                self.cast(*from, *to, v, *site)?
            }
        })
    }

    fn binary(&mut self, op: BinOp, num: Num, a: Value, b: Value, site: Site) -> Result<Value, Error> {
        Ok(match num {
            Num::Half { .. } => unreachable!("halves are written out in lowering"),
            Num::Float { .. } => match op {
                BinOp::Add => self.b.ins().fadd(a, b),
                BinOp::Sub => self.b.ins().fsub(a, b),
                BinOp::Mul => self.b.ins().fmul(a, b),
                BinOp::Div => self.b.ins().fdiv(a, b),
                BinOp::Eq => self.b.ins().fcmp(FloatCC::Equal, a, b),
                BinOp::Ne => self.b.ins().fcmp(FloatCC::NotEqual, a, b),
                BinOp::Lt => self.b.ins().fcmp(FloatCC::LessThan, a, b),
                BinOp::Le => self.b.ins().fcmp(FloatCC::LessThanOrEqual, a, b),
                BinOp::Gt => self.b.ins().fcmp(FloatCC::GreaterThan, a, b),
                BinOp::Ge => self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, a, b),
                other => panic!("{other:?} on floats"),
            },
            Num::Int { bits, signed } => {
                let ty = self.cx.cl(num.mty());
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul => {
                        let (r, of) = match (op, signed) {
                            (BinOp::Add, true) => self.b.ins().sadd_overflow(a, b),
                            (BinOp::Add, false) => self.b.ins().uadd_overflow(a, b),
                            (BinOp::Sub, true) => self.b.ins().ssub_overflow(a, b),
                            (BinOp::Sub, false) => self.b.ins().usub_overflow(a, b),
                            (_, true) => self.b.ins().smul_overflow(a, b),
                            (_, false) => self.b.ins().umul_overflow(a, b),
                        };
                        self.check(of, TrapKind::Overflow, site)?;
                        r
                    }
                    BinOp::Div | BinOp::Rem => {
                        let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                        self.check(zero, TrapKind::DivideByZero, site)?;
                        if !signed {
                            return Ok(if op == BinOp::Div {
                                self.b.ins().udiv(a, b)
                            } else {
                                self.b.ins().urem(a, b)
                            });
                        }
                        let minus_one = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                        if op == BinOp::Div {
                            let min = self.b.ins().iconst(ty, int_min(bits));
                            let is_min = self.b.ins().icmp(IntCC::Equal, a, min);
                            let of = self.b.ins().band(is_min, minus_one);
                            self.check(of, TrapKind::Overflow, site)?;
                            self.b.ins().sdiv(a, b)
                        } else {
                            // `x % -1` is 0, as `x % 1`; the machine instruction
                            // would fault for the most negative `x`.
                            let one = self.b.ins().iconst(ty, 1);
                            let d = self.b.ins().select(minus_one, one, b);
                            self.b.ins().srem(a, d)
                        }
                    }
                    BinOp::Shl | BinOp::Shr => {
                        let out = self.b.ins().icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, b, bits as i64);
                        self.check(out, TrapKind::ShiftOutOfRange, site)?;
                        match (op, signed) {
                            (BinOp::Shl, _) => self.b.ins().ishl(a, b),
                            (_, true) => self.b.ins().sshr(a, b),
                            (_, false) => self.b.ins().ushr(a, b),
                        }
                    }
                    BinOp::And => self.b.ins().band(a, b),
                    BinOp::Or => self.b.ins().bor(a, b),
                    BinOp::Xor => self.b.ins().bxor(a, b),
                    BinOp::AddWrap => self.b.ins().iadd(a, b),
                    BinOp::SubWrap => self.b.ins().isub(a, b),
                    BinOp::MulWrap => self.b.ins().imul(a, b),
                    BinOp::Eq => self.b.ins().icmp(IntCC::Equal, a, b),
                    BinOp::Ne => self.b.ins().icmp(IntCC::NotEqual, a, b),
                    BinOp::Lt => {
                        self.b.ins().icmp(if signed { IntCC::SignedLessThan } else { IntCC::UnsignedLessThan }, a, b)
                    }
                    BinOp::Le => self.b.ins().icmp(
                        if signed { IntCC::SignedLessThanOrEqual } else { IntCC::UnsignedLessThanOrEqual },
                        a,
                        b,
                    ),
                    BinOp::Gt => self.b.ins().icmp(
                        if signed { IntCC::SignedGreaterThan } else { IntCC::UnsignedGreaterThan },
                        a,
                        b,
                    ),
                    BinOp::Ge => self.b.ins().icmp(
                        if signed { IntCC::SignedGreaterThanOrEqual } else { IntCC::UnsignedGreaterThanOrEqual },
                        a,
                        b,
                    ),
                }
            }
        })
    }

    fn cast(&mut self, from: Num, to: Num, v: Value, site: Site) -> Result<Value, Error> {
        let to_ty = self.cx.cl(to.mty());
        let lossy = TrapKind::LossyConversion;
        Ok(match (from, to) {
            (Num::Half { .. }, _) | (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
            (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
                let wide = match (fb < 64, fs) {
                    (false, _) => v,
                    (true, true) => self.b.ins().sextend(types::I64, v),
                    (true, false) => self.b.ins().uextend(types::I64, v),
                };
                let (tmin, tmax) = int_range(tb, ts);
                let (fmin, fmax) = int_range(fb, fs);
                if fs {
                    if tmin > fmin {
                        let low = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, wide, tmin as i64);
                        self.check(low, lossy, site)?;
                    }
                    if tmax < fmax {
                        let high = self.b.ins().icmp_imm_s(IntCC::SignedGreaterThan, wide, tmax as i64);
                        self.check(high, lossy, site)?;
                    }
                } else if tmax < fmax {
                    let high = self.b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, wide, tmax as i64);
                    self.check(high, lossy, site)?;
                }
                if tb < 64 { self.b.ins().ireduce(to_ty, wide) } else { wide }
            }
            (Num::Int { bits, signed }, Num::Float { .. }) => {
                let wide = match (bits < 64, signed) {
                    (false, _) => v,
                    (true, true) => self.b.ins().sextend(types::I64, v),
                    (true, false) => self.b.ins().uextend(types::I64, v),
                };
                if signed { self.b.ins().fcvt_from_sint(to_ty, wide) } else { self.b.ins().fcvt_from_uint(to_ty, wide) }
            }
            (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
                // Fails for NaN, for a fraction and for a value out of range.
                let x = if fb == 32 { self.b.ins().fpromote(types::F64, v) } else { v };
                let t = self.b.ins().trunc(x);
                let frac = self.b.ins().fcmp(FloatCC::NotEqual, t, x);
                self.check(frac, lossy, site)?;
                let (lo, hi) = if signed {
                    (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
                } else {
                    (0.0, 2f64.powi(bits as i32))
                };
                let lo_v = self.b.ins().f64const(lo);
                let hi_v = self.b.ins().f64const(hi);
                let below = self.b.ins().fcmp(FloatCC::LessThan, x, lo_v);
                let above = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, x, hi_v);
                let out = self.b.ins().bor(below, above);
                self.check(out, lossy, site)?;
                let r = if signed {
                    self.b.ins().fcvt_to_sint(types::I64, x)
                } else {
                    self.b.ins().fcvt_to_uint(types::I64, x)
                };
                if bits < 64 { self.b.ins().ireduce(to_ty, r) } else { r }
            }
            (Num::Float { bits: 32 }, Num::Float { .. }) => self.b.ins().fpromote(types::F64, v),
            (Num::Float { .. }, Num::Float { .. }) => {
                // Rounds to the nearest `f32`; fails only when it is too large.
                let r = self.b.ins().fdemote(types::F32, v);
                let ar = self.b.ins().fabs(r);
                let av = self.b.ins().fabs(v);
                let inf32 = self.b.ins().f32const(f32::INFINITY);
                let inf64 = self.b.ins().f64const(f64::INFINITY);
                let r_inf = self.b.ins().fcmp(FloatCC::Equal, ar, inf32);
                let v_fin = self.b.ins().fcmp(FloatCC::LessThan, av, inf64);
                let over = self.b.ins().band(r_inf, v_fin);
                self.check(over, lossy, site)?;
                r
            }
        })
    }

    // --------------------------------------------------------- terminators

    fn term(&mut self, t: &Terminator) -> Result<(), Error> {
        match t {
            Terminator::Goto(b) => {
                self.b.ins().jump(self.blocks[b.0 as usize], &[]);
            }
            Terminator::Branch { cond, then, els } => {
                let c = self.operand(cond);
                let (t, e) = (self.blocks[then.0 as usize], self.blocks[els.0 as usize]);
                self.b.ins().brif(c, t, &[], e, &[]);
            }
            Terminator::Return => match (self.func.ret, self.func.ret_local) {
                (Some(ty), Some(r)) if ty.is_agg() && self.sret.is_none() => {
                    // To C, in registers.
                    let parts = match self.c_plan.clone() {
                        Some(cabi::Plan { ret: cabi::Ret::Parts(parts), .. }) => parts,
                        Some(cabi::Plan { ret: cabi::Ret::Enum(t, _), .. }) => vec![(0, t)],
                        _ => unreachable!("an aggregate result goes through a hidden parameter or C registers"),
                    };
                    let src = self.addr(Place::local(r, ty));
                    let tmp = self.struct_copy(src, ty);
                    let values: Vec<Value> = parts
                        .iter()
                        .map(|(off, t)| self.b.ins().stack_load(self.cx.ptr, self.cx.cl(*t), tmp, *off as i32))
                        .collect();
                    self.b.ins().return_(&values);
                }
                (Some(ty), Some(r)) if ty.is_agg() => {
                    let src = self.addr(Place::local(r, ty));
                    let dst = self.sret.expect("aggregate results have a hidden parameter");
                    self.copy(dst, src, ty);
                    let ok = self.no_failure();
                    self.b.ins().return_(&ok);
                }
                (Some(ty), Some(r)) => {
                    let v = self.load(Place::local(r, ty));
                    let mut values = self.no_failure();
                    values.push(v);
                    self.b.ins().return_(&values);
                }
                _ => {
                    let ok = self.no_failure();
                    self.b.ins().return_(&ok);
                }
            },
            Terminator::Fail { message, site } => {
                let ptr = self.cx.ptr;
                let f = self.cx.import(FAIL_VALUE_SYMBOL, &[ptr, ptr, ptr, ptr, types::I32], Some(ptr))?;
                let fref = self.cx.module.declare_func_in_func(f, self.b.func);
                let m = self.operand(message);
                let [p, len, fp, index] = self.site_args(*site);
                let failure = self.call(Target::Direct(fref), &[m, p, len, fp, index])[0];
                self.raise(failure)?;
            }
            Terminator::Trap { kind, site } => self.trap(*kind, *site)?,
            Terminator::Unreachable => {
                self.b.ins().trap(TrapCode::user(2).unwrap());
            }
        }
        Ok(())
    }
}

fn int_min(bits: u8) -> i64 {
    if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) }
}

/// The range of an integer type, as `i128`.
fn int_range(bits: u8, signed: bool) -> (i128, i128) {
    if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) }
}

/// The runtime functions that are atomic operations on a list's element,
/// emitted as instructions.
fn atomic_op(rt: RuntimeFn) -> bool {
    matches!(
        rt,
        RuntimeFn::AtomicLoad
            | RuntimeFn::AtomicStore
            | RuntimeFn::AtomicSwap
            | RuntimeFn::AtomicCas
            | RuntimeFn::AtomicAdd
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dovy_mir::{
        Block, Const, FuncId, Function, Loc, MTy, Operand, Place, Program, RuntimeFn, STRING, SourceFile, Statement,
        Stmt,
    };
    use std::str::FromStr;

    fn hello() -> Program {
        let mut program = Program::new(8);
        program.files.push(SourceFile { display: "main.dovy".into(), path: "/src/main.dovy".into() });
        let at_line = |line| Loc { file: 0, line, col: 5 };
        let text = program.add_data(b"Hello".to_vec());
        let s = MTy::Agg(STRING);
        let at = |off, ty| Place::local(dovy_mir::LocalId(0), s).field(off, ty);
        program.functions.push(Function {
            name: "main".into(),
            symbol: "_DV5hello4main".into(),
            locals: vec![s],
            params: vec![],
            ret: None,
            ret_local: None,
            ret_refs: Vec::new(),
            local_refs: Default::default(),
            by_ref: Default::default(),
            given: Vec::new(),
            optimize: false,
            inline: dovy_mir::Inline::Default,
            hot: false,
            marks: Default::default(),
            fields: Default::default(),
            vcalls: Default::default(),
            field_at: Default::default(),
            list_blocks: Default::default(),
            list_elems: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
            blocks: vec![Block {
                stmts: vec![
                    Stmt::Assign(at(0, MTy::Ptr), Rvalue::Use(Operand::Const(Const::Data(text)))),
                    Stmt::Assign(at(8, MTy::Ptr), Rvalue::Use(Operand::Const(Const::Int(5, MTy::Ptr)))),
                    Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::Print),
                        args: vec![Operand::Addr(Place::local(dovy_mir::LocalId(0), s))],
                    },
                ]
                .into_iter()
                .map(|kind| Statement { kind, loc: at_line(2), unwind: None })
                .collect(),
                term: Terminator::Return,
                term_loc: at_line(3),
                unwind: None,
            }],
            abi: Abi::Dovy,
            exn: None,
            loc: at_line(1),
            vars: vec![dovy_mir::Var {
                name: "greeting".into(),
                local: dovy_mir::LocalId(0),
                ty: dovy_mir::DbgTy::String,
                param: false,
                by_ref: false,
            }],
        });
        program.entry = Some(FuncId(0));
        program
    }

    /// Every native tier-1 target gets an object file, whatever the host.
    #[test]
    fn objects_for_every_native_target() {
        for triple in [
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc",
        ] {
            let isa = target_isa(Some(&Triple::from_str(triple).unwrap())).unwrap();
            let object = compile(&hello(), isa, "hello").unwrap_or_else(|e| panic!("{triple}: {e}"));
            assert!(!object.is_empty(), "{triple}");
        }
    }

    /// Windows objects carry CodeView symbols and types for the linker's PDB.
    #[test]
    fn coff_carries_codeview() {
        use object::{Object, ObjectSection};
        for triple in ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"] {
            let isa = target_isa(Some(&Triple::from_str(triple).unwrap())).unwrap();
            let bytes = compile(&hello(), isa, "hello").unwrap();
            let file = object::File::parse(&*bytes).unwrap();
            for name in [".debug$S", ".debug$T"] {
                let section = file.section_by_name(name).unwrap_or_else(|| panic!("{triple}: no {name}"));
                let data = section.data().unwrap();
                // The CodeView C13 signature.
                assert_eq!(&data[..4], &4u32.to_le_bytes(), "{triple} {name}");
            }
            let symbols = file.section_by_name(".debug$S").unwrap();
            assert_eq!(symbols.relocations().count(), 4, "{triple}: the function's symbol and lines");
        }
    }

    /// Mach-O debuggers read DWARF from the object file without relocating
    /// it, so function addresses there must be addresses in the object:
    /// the code section has to start at 0.
    #[test]
    fn macho_code_starts_at_zero_and_carries_dwarf() {
        use object::{Object, ObjectSection};
        for triple in ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu"] {
            let isa = target_isa(Some(&Triple::from_str(triple).unwrap())).unwrap();
            let bytes = compile(&hello(), isa, "hello").unwrap();
            let file = object::File::parse(&*bytes).unwrap();
            let text = file.section_by_name(if triple.contains("apple") { "__text" } else { ".text" }).unwrap();
            assert_eq!(text.address(), 0, "{triple}");
            let info = if triple.contains("apple") { "__debug_info" } else { ".debug_info" };
            assert!(file.section_by_name(info).is_some(), "{triple}");
        }
    }
}
