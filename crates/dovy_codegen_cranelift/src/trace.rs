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
//!          u32 handlers offset
//! function u64 address, u32 code size, u32 name offset, u32 name length,
//!          u32 first row, u32 row count, u32 first handler,
//!          u32 handler count, u32 0                            (40 bytes)
//! file     u32 name offset, u32 name length
//! row      u32 code offset, u32 file, u32 line                 (12 bytes)
//! handler  u32 return offset, u32 handler offset, u32 stack pointer
//!          below the frame pointer                             (12 bytes)
//! names    UTF-8 bytes
//! ```
//!
//! The handlers are what failures unwind to (the runtime's `unwind`).

use cranelift_module::{DataDescription, FuncId as ClFuncId, Linkage, Module};
use dovy_mir::Program;

use crate::Error;
use crate::debug::Compiled;

/// The symbol the runtime looks the table up by.
pub const TABLE_SYMBOL: &str = "dovy_trace_table";

const HEADER: usize = 24;
const FUNCTION: usize = 40;
const FILE: usize = 8;
const ROW: usize = 12;
const HANDLER: usize = 12;

pub fn define_table(
    module: &mut cranelift_object::ObjectModule,
    program: &Program,
    funcs: &[ClFuncId],
    compiled: &[Compiled],
) -> Result<(), Error> {
    let mut names: Vec<u8> = Vec::new();
    let mut name = |s: &str| {
        let off = names.len() as u32;
        names.extend_from_slice(s.as_bytes());
        (off, s.len() as u32)
    };
    // Glue the runtime calls has no name, so traces leave it out.
    let func_names: Vec<(u32, u32)> =
        program.functions.iter().map(|f| if f.abi == dovy_mir::Abi::C { (0, 0) } else { name(&f.name) }).collect();
    let file_names: Vec<(u32, u32)> = program.files.iter().map(|f| name(&f.display)).collect();

    let n = program.functions.len();
    let files_off = HEADER + n * FUNCTION;
    let rows_off = files_off + file_names.len() * FILE;
    let total_rows: usize = compiled.iter().map(|c| c.rows.len()).sum();
    let handlers_off = rows_off + total_rows * ROW;
    let total_handlers: usize = compiled.iter().map(|c| c.handlers.len()).sum();
    let names_off = handlers_off + total_handlers * HANDLER;

    let mut bytes = Vec::with_capacity(names_off + names.len());
    let u32 = |bytes: &mut Vec<u8>, v: usize| bytes.extend_from_slice(&(v as u32).to_le_bytes());
    for v in [n, file_names.len(), files_off, rows_off, names_off, handlers_off] {
        u32(&mut bytes, v);
    }
    let (mut first_row, mut first_handler) = (0, 0);
    for (c, (name_off, name_len)) in compiled.iter().zip(&func_names) {
        bytes.extend_from_slice(&0u64.to_le_bytes());
        let (rows, handlers) = (c.rows.len(), c.handlers.len());
        for v in [c.size as usize, *name_off as usize, *name_len as usize, first_row, rows, first_handler, handlers, 0]
        {
            u32(&mut bytes, v);
        }
        first_row += rows;
        first_handler += handlers;
    }
    for (off, len) in &file_names {
        u32(&mut bytes, *off as usize);
        u32(&mut bytes, *len as usize);
    }
    for c in compiled {
        for (offset, loc) in &c.rows {
            for v in [*offset as usize, loc.file as usize, loc.line as usize] {
                u32(&mut bytes, v);
            }
        }
    }
    for c in compiled {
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
        let f = module.declare_func_in_data(*id, &mut desc);
        desc.write_function_addr((HEADER + i * FUNCTION) as u32, f);
    }
    let id = module
        .declare_data(TABLE_SYMBOL, Linkage::Export, false, false)
        .map_err(|e| Error(format!("declaring the trace table: {e}")))?;
    module.define_data(id, &desc).map_err(|e| Error(format!("defining the trace table: {e}")))
}
