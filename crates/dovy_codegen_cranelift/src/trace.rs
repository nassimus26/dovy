// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The table the runtime reads to print the stack trace of a failure
//! (chapter 20.4), as a Cranelift object holds it: `dovy_codegen::table`
//! has its layout.

use cranelift_module::{DataDescription, FuncId as ClFuncId, Linkage, Module};
use dovy_mir::Program;

use crate::Error;
use crate::debug::Compiled;
use dovy_codegen::table::{self, Code, Row};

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
    // Failures are returned, not unwound (chapter 21.8): a handler is a
    // branch of its function, and the table says nothing of it.
    let held: Vec<(usize, &Compiled)> =
        compiled.iter().enumerate().filter_map(|(i, c)| Some((i, c.as_ref()?))).collect();
    let rows: Vec<Vec<Row>> = held
        .iter()
        .map(|(_, c)| {
            c.rows.iter().map(|(offset, l)| Row { offset: *offset, file: l.file, line: l.line, inlined: 0 }).collect()
        })
        .collect();
    let codes: Vec<Code> = held
        .iter()
        .zip(&rows)
        .map(|((i, c), rows)| Code { function: Some(*i), size: c.size, cold: false, near: false, rows })
        .collect();
    let bytes = table::bytes(program, &codes, &[], &|f| compiled[f].is_some(), built);

    let mut desc = DataDescription::new();
    desc.define(bytes.into_boxed_slice());
    desc.set_align(8);
    for (at, (i, _)) in held.iter().enumerate() {
        let f = module.declare_func_in_data(funcs[*i], &mut desc);
        desc.write_function_addr(table::address_at(at) as u32, f);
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
