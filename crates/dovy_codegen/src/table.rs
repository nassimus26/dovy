// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The table the runtime reads to print the stack trace of a failure
//! (chapter 20.4), written the same way by every backend.
//!
//! A failure passes the runtime the frame pointer of the failing function
//! and that function's index. The runtime walks the chain of frame
//! pointers from there; each return address names a function and a line
//! through this table. The walk stops at the first address outside Dovy
//! code, so it never reads a frame the compiler did not lay out.
//!
//! Layout, little-endian on every native target, offsets from the start
//! of the table unless said otherwise:
//!
//! ```text
//! header   u32 count of code entries, u32 file count, u32 files offset,
//!          u32 rows offset, u32 names offset, u32 count of named
//!          functions, u32 inlined frames offset, u32 how the object was
//!          built (`dovy_codegen::built`)                       (32 bytes)
//! code     u64 address, u32 size, u32 named function * 4, plus 1 for a
//!          cold part of it and 2 for an address counted from where it is
//!          written, u32 offset of its rows from the rows, u32 row count
//!                                                              (24 bytes)
//! named    u32 the function's index in the program, u32 name offset
//!          from the names; its name ends where the next one's starts,
//!          and one more entry ends the last                     (8 bytes)
//! file     u32 name offset, u32 name length                     (8 bytes)
//! rows     of each code entry: the bytes of code since the row before *
//!          2, plus 1 when the file or the inlined frame changes; the
//!          signed change of the line; and with that 1 the signed changes
//!          of the file and of the inlined frame
//! inlined  named function, file, line, and how many bytes before this
//!          frame its caller's is (0: the function the code is part of)
//! names    UTF-8 bytes
//! ```
//!
//! Rows and inlined frames are numbers of 7 bits a byte, the low bits
//! first, with the high bit on all bytes but the last (LEB128); a signed
//! one has its sign in its low bit. They are most of the table, and are
//! read only to show a trace, so they are kept small.
//!
//! The inlined frames are for code an optimizer inlined (the LLVM
//! backend): a row's inlined frame, given as its offset from the inlined
//! frames plus 1 (0 for none), says which function its code comes from;
//! that frame's file and line are where its caller called it. Cranelift
//! inlines nothing, so its rows name none.
//!
//! The first named function has no name: it stands for glue, which traces
//! leave out, and for an inlined function the debug information does not
//! name. The others are the functions the object holds and those inlined
//! in its code.

use std::collections::BTreeSet;

use dovy_mir::{Abi, Program};

const HEADER: usize = 32;
const CODE: usize = 24;
const NAMED: usize = 8;
const FILE: usize = 8;

/// The index of a named function that is none of the program's.
const NO_FUNCTION: u32 = u32::MAX;

/// A piece of code of the object: a function, or a part or a clone of one.
pub struct Code<'a> {
    /// The function of the program it is, if any.
    pub function: Option<usize>,
    pub size: u32,
    /// A part split off its function as cold, which runs in a frame of its
    /// own, called from that function.
    pub cold: bool,
    /// Whether its address is written as the distance from its place in
    /// the table, which nothing has to correct when the program starts.
    pub near: bool,
    pub rows: &'a [Row],
}

/// From `offset` on, the code comes from `line` of `file`, in the inlined
/// frame `inlined` (1 for the first, 0 for none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub offset: u32,
    pub file: u32,
    pub line: u32,
    pub inlined: u32,
}

/// A function inlined at one place: where its caller called it, and its
/// caller's inlined frame, which comes before it (0: the function the code
/// is part of).
pub struct Inlined {
    pub function: Option<usize>,
    pub file: u32,
    pub line: u32,
    pub parent: u32,
}

/// Where the address of code entry `i` goes in the table.
pub fn address_at(i: usize) -> usize {
    HEADER + i * CODE
}

/// The bytes of the table, with zero for the address of each entry of
/// `codes`. `held` says which functions the object holds.
pub fn bytes(
    program: &Program,
    codes: &[Code],
    inlined: &[Inlined],
    held: &dyn Fn(usize) -> bool,
    built: usize,
) -> Vec<u8> {
    let functions = &program.functions;
    // Glue the runtime calls has no name, so traces leave it out; a drop
    // function's tells the runtime which type it is of.
    let named = |f: usize| functions[f].abi != Abi::C || functions[f].name.starts_with("drop ");
    let mut used: BTreeSet<usize> = (0..functions.len()).filter(|f| held(*f)).collect();
    used.extend(codes.iter().filter_map(|c| c.function));
    used.extend(inlined.iter().filter_map(|i| i.function));
    used.retain(|f| named(*f));
    let mut names: Vec<u8> = Vec::new();
    let mut entries: Vec<(u32, u32)> = vec![(NO_FUNCTION, 0)];
    let mut index_of = vec![0usize; functions.len()];
    for f in used {
        index_of[f] = entries.len();
        entries.push((f as u32, names.len() as u32));
        names.extend_from_slice(functions[f].name.as_bytes());
    }
    let named_count = entries.len();
    entries.push((NO_FUNCTION, names.len() as u32));
    let entry_of = |f: Option<usize>| f.map_or(0, |f| index_of[f]);

    let mut frames: Vec<u8> = Vec::new();
    let mut frame_at: Vec<usize> = Vec::new();
    for i in inlined {
        let at = frames.len();
        let up = if i.parent == 0 { 0 } else { at - frame_at[i.parent as usize - 1] };
        for v in [entry_of(i.function), i.file as usize, i.line as usize, up] {
            number(&mut frames, v as u64);
        }
        frame_at.push(at);
    }
    let mut rows: Vec<u8> = Vec::new();
    let mut code_entries: Vec<[u32; 4]> = Vec::new();
    for c in codes {
        let first = rows.len();
        let (mut offset, mut file, mut line, mut frame) = (0u32, 0i64, 0i64, 0i64);
        for r in c.rows {
            let here = if r.inlined == 0 { 0 } else { frame_at[r.inlined as usize - 1] as i64 + 1 };
            let moved = i64::from(r.file) != file || here != frame;
            number(&mut rows, u64::from(r.offset - offset) << 1 | u64::from(moved));
            signed(&mut rows, i64::from(r.line) - line);
            if moved {
                signed(&mut rows, i64::from(r.file) - file);
                signed(&mut rows, here - frame);
            }
            (offset, file, line, frame) = (r.offset, i64::from(r.file), i64::from(r.line), here);
        }
        let named = (entry_of(c.function) << 2 | usize::from(c.near) << 1 | usize::from(c.cold)) as u32;
        code_entries.push([c.size, named, first as u32, c.rows.len() as u32]);
    }

    let files: Vec<(u32, u32)> = program
        .table_files()
        .iter()
        .map(|f| {
            let at = names.len() as u32;
            names.extend_from_slice(f.as_bytes());
            (at, f.len() as u32)
        })
        .collect();
    let files_off = HEADER + codes.len() * CODE + entries.len() * NAMED;
    let rows_off = files_off + files.len() * FILE;
    let inlines_off = rows_off + rows.len();
    let names_off = inlines_off + frames.len();
    let mut out = Vec::with_capacity(names_off + names.len());
    let u32 = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    for v in [codes.len(), files.len(), files_off, rows_off, names_off, named_count, inlines_off, built] {
        u32(&mut out, v as u32);
    }
    for entry in code_entries {
        out.extend_from_slice(&[0; 8]);
        entry.into_iter().for_each(|v| u32(&mut out, v));
    }
    for (a, b) in entries.into_iter().chain(files) {
        u32(&mut out, a);
        u32(&mut out, b);
    }
    out.extend(rows);
    out.extend(frames);
    out.extend(names);
    out
}

fn number(out: &mut Vec<u8>, mut v: u64) {
    while v > 0x7f {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// A signed number, its sign in the low bit.
fn signed(out: &mut Vec<u8>, v: i64) {
    number(out, (v << 1 ^ v >> 63) as u64);
}
