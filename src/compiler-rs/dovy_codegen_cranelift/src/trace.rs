// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The table the runtime reads to print the stack trace of a failure
//! (chapter 20.4).
//!
//! A failure passes the runtime the frame pointer of the failing function
//! and that function's index. The runtime walks the chain of frame
//! pointers from there; each return address names a function and a line
//! through this table. The walk stops at the first address outside Dovy
//! code, so it never reads a frame the compiler did not lay out.
//!
//! Layout, little-endian on every native target, offsets from the start
//! of the table:
//!
//! ```text
//! header   u32 function count, u32 file count,
//!          u32 files offset, u32 rows offset, u32 names offset,
//!          u32 handlers offset, u32 inlined frames offset, u32 how the
//!          object was built (`dovy_codegen::built`)
//!                                                              (32 bytes)
//! function u64 address, u32 code size, u32 name offset, u32 name length,
//!          u32 first row, u32 row count, u32 first handler,
//!          u32 handler count, u32 1 when the address is a distance
//!          from the start of this entry, as the LLVM backend writes on
//!          ELF, else 0                                         (40 bytes)
//! file     u32 name offset, u32 name length
//! row      u32 code offset, u32 file, u32 line, u32 inlined frame
//!                                                              (16 bytes)
//! handler  u32 return offset, u32 handler offset, u32 stack pointer
//!          below the frame pointer                             (12 bytes)
//! inlined  u32 function, u32 file, u32 line, u32 caller      (16 bytes)
//! names    UTF-8 bytes
//! ```
//!
//! The inlined frames are for code an optimizer inlined (the LLVM
//! backend): a row's inlined frame (1 for the first, 0 for none) says
//! which function its code comes from; that frame's file and line are
//! where its caller called it, and its caller is the inlined frame
//! `caller`, or with 0 the function the code is part of. Cranelift
//! inlines nothing, so its rows name none.
//!
//! The first table of a program has an entry for every function, in the
//! program's order, which the index a failure passes counts in. The LLVM
//! backend's other tables, one for each part of a release build, leave out
//! the functions whose code they neither hold nor inline.
//!
//! The handler fields are kept in the layout but empty: failures are
//! returned, not unwound (chapter 21.8). The LLVM backend's header has in
//! the place of their offset how many ends of the code come just before the
//! table, none but on ELF: for each section of the object's code, its first
//! and its last piece of code by address, each a u64 address, its u32 size
//! and a u32 that is 1 when the address is a distance from there. From them
//! the runtime finds where Dovy code lies without reading the entries.

use cranelift_module::{DataDescription, FuncId as ClFuncId, Linkage, Module};
use dovy_mir::Program;

use crate::Error;
use crate::debug::Compiled;

const HEADER: usize = 32;
const FUNCTION: usize = 40;
const FILE: usize = 8;
const ROW: usize = 16;
const HANDLER: usize = 12;

/// Define this object's table as `symbol`; `compiled` has `None` for the
/// functions another object of a mixed build holds. With `tables`, also
/// define the list of every object's table the runtime reads.
#[allow(clippy::too_many_arguments)]
pub fn define_table(
    module: &mut cranelift_object::ObjectModule,
    program: &Program,
    funcs: &[ClFuncId],
    compiled: &[Option<Compiled>],
    symbol: &str,
    tables: Option<&[String]>,
    spare: usize,
    built: usize,
) -> Result<(), Error> {
    let mut names: Vec<u8> = Vec::new();
    let mut name = |s: &str| {
        let off = names.len() as u32;
        names.extend_from_slice(s.as_bytes());
        (off, s.len() as u32)
    };
    // Glue the runtime calls has no name, so traces leave it out; a drop
    // function's tells the runtime which type it is of.
    let func_names: Vec<(u32, u32)> = program
        .functions
        .iter()
        .map(|f| if f.abi == dovy_mir::Abi::C && !f.name.starts_with("drop ") { (0, 0) } else { name(&f.name) })
        .collect();
    let file_names: Vec<(u32, u32)> = program.table_files().iter().map(|f| name(f)).collect();

    let n = program.functions.len();
    let files_off = HEADER + n * FUNCTION;
    let rows_off = files_off + file_names.len() * FILE;
    let total_rows: usize = compiled.iter().flatten().map(|c| c.rows.len()).sum();
    let handlers_off = rows_off + total_rows * ROW;
    let total_handlers: usize = compiled.iter().flatten().map(|c| c.handlers.len()).sum();
    let names_off = handlers_off + total_handlers * HANDLER;

    let mut bytes = Vec::with_capacity(names_off + names.len());
    let u32 = |bytes: &mut Vec<u8>, v: usize| bytes.extend_from_slice(&(v as u32).to_le_bytes());
    let inlines_off = names_off;
    for v in [n, file_names.len(), files_off, rows_off, names_off, handlers_off, inlines_off, built] {
        u32(&mut bytes, v);
    }
    let (mut first_row, mut first_handler) = (0, 0);
    for (c, (name_off, name_len)) in compiled.iter().zip(&func_names) {
        bytes.extend_from_slice(&0u64.to_le_bytes());
        let (size, rows, handlers) =
            c.as_ref().map_or((0, 0, 0), |c| (c.size as usize, c.rows.len(), c.handlers.len()));
        for v in [size, *name_off as usize, *name_len as usize, first_row, rows, first_handler, handlers, 0] {
            u32(&mut bytes, v);
        }
        first_row += rows;
        first_handler += handlers;
    }
    for (off, len) in &file_names {
        u32(&mut bytes, *off as usize);
        u32(&mut bytes, *len as usize);
    }
    for c in compiled.iter().flatten() {
        for (offset, loc) in &c.rows {
            for v in [*offset as usize, loc.file as usize, loc.line as usize, 0] {
                u32(&mut bytes, v);
            }
        }
    }
    for c in compiled.iter().flatten() {
        for (ret, handler, below) in &c.handlers {
            for v in [*ret, *handler, *below] {
                u32(&mut bytes, v as usize);
            }
        }
    }
    bytes.extend_from_slice(&names);

    let mut desc = DataDescription::new();
    desc.define(bytes.into_boxed_slice());
    desc.set_align(8);
    for (i, id) in funcs.iter().enumerate() {
        if compiled[i].is_some() {
            let f = module.declare_func_in_data(*id, &mut desc);
            desc.write_function_addr((HEADER + i * FUNCTION) as u32, f);
        }
    }
    let id = module
        .declare_data(symbol, Linkage::Export, false, false)
        .map_err(|e| Error(format!("declaring the trace table: {e}")))?;
    module.define_data(id, &desc).map_err(|e| Error(format!("defining the trace table: {e}")))?;
    let Some(tables) = tables else { return Ok(()) };
    // The list: each table's address, then null.
    let word = program.ptr_bytes as usize;
    let mut list = DataDescription::new();
    // A hot program (30.8) leaves `spare` empty slots after its own
    // tables, which patches fill with theirs as they are loaded.
    list.define(vec![0u8; word * (tables.len() + 1 + spare)].into_boxed_slice());
    list.set_align(8);
    for (i, t) in tables.iter().enumerate() {
        let tid = if t == symbol {
            id
        } else {
            module
                .declare_data(t, Linkage::Import, false, false)
                .map_err(|e| Error(format!("declaring a trace table: {e}")))?
        };
        let gv = module.declare_data_in_data(tid, &mut list);
        list.write_data_addr((i * word) as u32, gv, 0);
    }
    let lid = module
        .declare_data(dovy_codegen::TRACE_TABLES_SYMBOL, Linkage::Export, spare > 0, false)
        .map_err(|e| Error(format!("declaring the trace tables: {e}")))?;
    module.define_data(lid, &list).map_err(|e| Error(format!("defining the trace tables: {e}")))
}
