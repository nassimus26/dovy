//! The development backend: MIR to a native object file through Cranelift.
//!
//! Cranelift compiles quickly, which is what dev builds, `dovy run` and the
//! REPL need (chapter 21.1). Release builds go through LLVM (Phase 2) from
//! the same MIR.

use cranelift_codegen::ir::{AbiParam, GlobalValueData, InstBuilder, Type, UserFuncName};
use cranelift_codegen::isa::{self, OwnedTargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use dovy_mir::{Callee, Inst, Operand, Program, RuntimeFn, Scalar, Terminator};
pub use target_lexicon::Triple;

/// The function the runtime's `main` calls.
pub const ENTRY_SYMBOL: &str = "dovy_entry";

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
    flags.set("opt_level", "speed").map_err(|e| err("setting opt_level")(&e))?;
    let flags = settings::Flags::new(flags);
    builder.finish(flags).map_err(|e| err("configuring the target")(&e))
}

/// Compile a program to the bytes of a relocatable object file.
pub fn compile(program: &Program, isa: OwnedTargetIsa, module_name: &str) -> Result<Vec<u8>, Error> {
    let builder =
        ObjectBuilder::new(isa, module_name, default_libcall_names()).map_err(|e| err("creating the object")(&e))?;
    let mut module = ObjectModule::new(builder);
    let ptr = module.target_config().pointer_type();
    // Cranelift cannot yet write AArch64 page-relative relocations to COFF
    // objects, so on Windows on Arm data is addressed through a 64-bit
    // absolute relocation instead of `adrp`/`add`.
    let triple = module.isa().triple().clone();
    let absolute_data = triple.architecture
        == target_lexicon::Architecture::Aarch64(target_lexicon::Aarch64Architecture::Aarch64)
        && triple.binary_format == target_lexicon::BinaryFormat::Coff;

    // Constant data: one read-only object per item.
    let mut data_ids = Vec::with_capacity(program.data.len());
    for bytes in &program.data {
        let id = module.declare_anonymous_data(false, false).map_err(|e| err("declaring data")(&e))?;
        let mut desc = DataDescription::new();
        desc.define(bytes.clone().into_boxed_slice());
        module.define_data(id, &desc).map_err(|e| err("defining data")(&e))?;
        data_ids.push(id);
    }

    // Declare every function before defining any, so calls can go forward.
    let unit_sig = module.make_signature();
    let mut func_ids = Vec::with_capacity(program.functions.len());
    for func in &program.functions {
        let id = module
            .declare_function(&func.symbol, Linkage::Local, &unit_sig)
            .map_err(|e| err("declaring a function")(&e))?;
        func_ids.push(id);
    }
    let runtime = |module: &mut ObjectModule, rt: RuntimeFn| {
        let mut sig = module.make_signature();
        for p in rt.params() {
            sig.params.push(AbiParam::new(scalar_type(*p, ptr)));
        }
        module.declare_function(rt.symbol(), Linkage::Import, &sig).map_err(|e| err("declaring the runtime")(&e))
    };

    let mut ctx = module.make_context();
    let mut fctx = FunctionBuilderContext::new();
    for (index, func) in program.functions.iter().enumerate() {
        ctx.func.signature = unit_sig.clone();
        ctx.func.name = UserFuncName::user(0, index as u32);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blocks: Vec<_> = func.blocks.iter().map(|_| b.create_block()).collect();
            for (block, mir) in blocks.iter().zip(&func.blocks) {
                b.switch_to_block(*block);
                for inst in &mir.insts {
                    match inst {
                        Inst::Call { callee, args } => {
                            let target = match callee {
                                Callee::Func(id) => func_ids[id.0 as usize],
                                Callee::Runtime(rt) => runtime(&mut module, *rt)?,
                            };
                            let fref = module.declare_func_in_func(target, b.func);
                            let values: Vec<_> = args
                                .iter()
                                .map(|a| match a {
                                    Operand::DataAddr(d) => {
                                        let gv = module.declare_data_in_func(data_ids[d.0 as usize], b.func);
                                        if absolute_data
                                            && let GlobalValueData::Symbol { colocated, .. } =
                                                &mut b.func.global_values[gv]
                                        {
                                            *colocated = false;
                                        }
                                        b.ins().symbol_value(ptr, gv)
                                    }
                                    Operand::Size(n) => b.ins().iconst(ptr, *n as i64),
                                })
                                .collect();
                            b.ins().call(fref, &values);
                        }
                    }
                }
                match mir.terminator {
                    Terminator::Return => {
                        b.ins().return_(&[]);
                    }
                }
            }
            b.seal_all_blocks();
            b.finalize(module.target_config());
        }
        module
            .define_function(func_ids[index], &mut ctx)
            .map_err(|e| Error(format!("compiling `{}`: {e:?}", func.name)))?;
        module.clear_context(&mut ctx);
    }

    // `dovy_entry`, called by the runtime, runs `fun main`.
    if let Some(entry) = program.entry {
        let id = module
            .declare_function(ENTRY_SYMBOL, Linkage::Export, &unit_sig)
            .map_err(|e| err("declaring the entry point")(&e))?;
        ctx.func.signature = unit_sig.clone();
        ctx.func.name = UserFuncName::user(0, program.functions.len() as u32);
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let block = b.create_block();
            b.switch_to_block(block);
            let main = module.declare_func_in_func(func_ids[entry.0 as usize], b.func);
            b.ins().call(main, &[]);
            b.ins().return_(&[]);
            b.seal_all_blocks();
            b.finalize(module.target_config());
        }
        module.define_function(id, &mut ctx).map_err(|e| Error(format!("compiling the entry point: {e:?}")))?;
        module.clear_context(&mut ctx);
    }

    module.finish().emit().map_err(|e| err("writing the object file")(&e))
}

fn scalar_type(s: Scalar, ptr: Type) -> Type {
    match s {
        Scalar::Ptr | Scalar::Size => ptr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dovy_mir::{Block, Callee, FuncId, Function, Inst, Operand, RuntimeFn};
    use std::str::FromStr;

    fn hello() -> Program {
        let mut program = Program::default();
        let text = program.add_data(b"Hello".to_vec());
        program.functions.push(Function {
            name: "main".into(),
            symbol: "_DV5hello4main".into(),
            blocks: vec![Block {
                insts: vec![Inst::Call {
                    callee: Callee::Runtime(RuntimeFn::Print),
                    args: vec![Operand::DataAddr(text), Operand::Size(5)],
                }],
                ..Block::default()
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
}
