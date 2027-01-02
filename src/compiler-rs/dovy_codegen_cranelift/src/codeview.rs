// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Debug information for Windows (chapter 20.1): CodeView sections in the
//! object file, which the MSVC linker gathers into a PDB with `/DEBUG`.
//! They describe the same things as the DWARF of the other targets:
//! functions, line numbers, variables at their frame-pointer offsets, and
//! the types of those variables.
//!
//! The formats are those of Microsoft's `cvinfo.h` (C13 line tables, symbol
//! and type records), as LLVM and MSVC write them.

use std::collections::HashMap;

use cranelift_module::FuncId as ClFuncId;
use cranelift_object::ObjectProduct;
use cranelift_object::object::write::{Relocation as ObjRelocation, SymbolId};
use cranelift_object::object::{RelocationFlags, SectionKind, pe};
use dovy_mir::{DbgTy, LayoutId, OBJECT_HEADER, Program};
use target_lexicon::{Architecture, Triple};

use crate::Error;
use crate::debug::Compiled;

const CV_SIGNATURE_C13: u32 = 4;

// Subsections of `.debug$S`.
const DEBUG_S_SYMBOLS: u32 = 0xF1;
const DEBUG_S_LINES: u32 = 0xF2;
const DEBUG_S_STRINGTABLE: u32 = 0xF3;
const DEBUG_S_FILECHKSMS: u32 = 0xF4;

// Symbol records.
const S_END: u16 = 0x0006;
const S_OBJNAME: u16 = 0x1101;
const S_LPROC32: u16 = 0x110F;
const S_REGREL32: u16 = 0x1111;
const S_COMPILE3: u16 = 0x113C;

// Type records.
const LF_POINTER: u16 = 0x1002;
const LF_PROCEDURE: u16 = 0x1008;
const LF_ARGLIST: u16 = 0x1201;
const LF_FIELDLIST: u16 = 0x1203;
const LF_ENUMERATE: u16 = 0x1502;
const LF_STRUCTURE: u16 = 0x1505;
const LF_ENUM: u16 = 0x1507;
const LF_MEMBER: u16 = 0x150D;
const LF_ULONG: u16 = 0x8004;

/// A forward reference: the full structure is defined by a later record of
/// the same name.
const PROP_FWDREF: u16 = 0x80;

// Built-in types, which have fixed indices below 0x1000.
const T_VOID: u32 = 0x0003;
const T_64PUCHAR: u32 = 0x0620;

/// Add `.debug$S` and `.debug$T` to a COFF object.
pub fn emit(
    product: &mut ObjectProduct,
    program: &Program,
    funcs: &[ClFuncId],
    compiled: &[Option<Compiled>],
    triple: &Triple,
) -> Result<(), Error> {
    let (machine, frame_reg, secrel, section) = match triple.architecture {
        // CV_CFL_X64, CV_AMD64_RBP.
        Architecture::X86_64 => (0xD0u16, 334u16, pe::IMAGE_REL_AMD64_SECREL, pe::IMAGE_REL_AMD64_SECTION),
        // CV_CFL_ARM64, CV_ARM64_FP (x29).
        Architecture::Aarch64(_) => (0xF6, 79, pe::IMAGE_REL_ARM64_SECREL, pe::IMAGE_REL_ARM64_SECTION),
        _ => return Ok(()),
    };

    let mut types = Types::new(program);
    let proc_type = types.procedure();

    let mut s = Writer::default();
    s.u32(CV_SIGNATURE_C13);
    // Relocations of `.debug$S`: offset, function, SECREL or SECTION.
    let mut relocs: Vec<(u32, usize, pe::RelocationType)> = Vec::new();

    // The compiler, once.
    let start = s.begin_subsection(DEBUG_S_SYMBOLS);
    s.record(S_OBJNAME, |w| {
        w.u32(0);
        w.cstr("");
    });
    s.record(S_COMPILE3, |w| {
        // Language C (no CodeView code exists for Dovy), no flags.
        w.u32(0);
        w.u16(machine);
        for _ in 0..8 {
            w.u16(0);
        }
        w.cstr(&format!("dovy {}", env!("CARGO_PKG_VERSION")));
    });
    s.end_subsection(start);

    // Each function: its symbol with its variables, then its lines.
    for (i, (func, c)) in
        program.functions.iter().zip(compiled).enumerate().filter_map(|(i, (f, c))| Some((i, (f, c.as_ref()?))))
    {
        let start = s.begin_subsection(DEBUG_S_SYMBOLS);
        let mut at = 0;
        let base = s.record(S_LPROC32, |w| {
            w.u32(0); // parent, filled by the linker
            w.u32(0); // end
            w.u32(0); // next
            w.u32(c.size); // code length
            w.u32(0); // debug start
            w.u32(c.size); // debug end
            w.u32(proc_type);
            at = w.bytes.len() as u32;
            w.u32(0); // offset: SECREL
            w.u16(0); // section: SECTION
            w.u8(0); // flags
            w.cstr(&func.name);
        });
        relocs.push((base + at, i, secrel));
        relocs.push((base + at + 4, i, section));
        for (var, offset) in func.vars.iter().zip(&c.var_offsets) {
            let Some(offset) = offset else { continue };
            let mut ty = types.ty(var.ty);
            if var.by_ref {
                ty = types.pointer(ty);
            }
            s.record(S_REGREL32, |w| {
                w.u32(*offset as u32);
                w.u32(ty);
                w.u16(frame_reg);
                w.cstr(&var.name);
            });
        }
        s.record(S_END, |_| {});
        s.end_subsection(start);

        if !c.rows.is_empty() {
            let start = s.begin_subsection(DEBUG_S_LINES);
            relocs.push((s.bytes.len() as u32, i, secrel));
            s.u32(0); // offset: SECREL
            relocs.push((s.bytes.len() as u32, i, section));
            s.u16(0); // section: SECTION
            s.u16(0); // flags: no columns
            s.u32(c.size);
            // One block per run of rows in the same file.
            let mut k = 0;
            while k < c.rows.len() {
                let file = c.rows[k].1.file;
                let end = (k..c.rows.len()).find(|&j| c.rows[j].1.file != file).unwrap_or(c.rows.len());
                let n = (end - k) as u32;
                s.u32(file * 8); // the file's entry in the checksum table
                s.u32(n);
                s.u32(12 + 8 * n);
                for (offset, loc) in &c.rows[k..end] {
                    s.u32(*offset);
                    // The line, as a statement.
                    s.u32((loc.line & 0x00FF_FFFF) | 0x8000_0000);
                }
                k = end;
            }
            s.end_subsection(start);
        }
    }

    // The files: names in the string table, entries in the checksum table.
    let mut strings = Writer::default();
    strings.u8(0);
    let mut name_offsets = Vec::new();
    for f in &program.files {
        name_offsets.push(strings.bytes.len() as u32);
        strings.cstr(&f.path);
    }
    let start = s.begin_subsection(DEBUG_S_FILECHKSMS);
    for off in name_offsets {
        s.u32(off);
        s.u8(0); // no checksum
        s.u8(0);
        s.u16(0); // padding to 4 bytes
    }
    s.end_subsection(start);
    let start = s.begin_subsection(DEBUG_S_STRINGTABLE);
    s.bytes.extend_from_slice(&strings.bytes);
    s.end_subsection(start);

    let types = types.finish();

    let obj = &mut product.object;
    let sym_section = obj.add_section(Vec::new(), b".debug$S".to_vec(), SectionKind::Debug);
    obj.set_section_data(sym_section, s.bytes, 4);
    for (offset, f, typ) in relocs {
        let symbol: SymbolId = product.function_symbol(funcs[f]);
        let flags = RelocationFlags::Coff { typ };
        product
            .object
            .add_relocation(sym_section, ObjRelocation { offset: offset as u64, symbol, addend: 0, flags })
            .map_err(|e| Error(format!("relocating debug information: {e}")))?;
    }
    let type_section = product.object.add_section(Vec::new(), b".debug$T".to_vec(), SectionKind::Debug);
    product.object.set_section_data(type_section, types, 4);
    Ok(())
}

/// Little-endian bytes being written.
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.bytes.push(v);
    }

    fn u16(&mut self, v: u16) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    fn cstr(&mut self, s: &str) {
        self.bytes.extend_from_slice(s.as_bytes());
        self.bytes.push(0);
    }

    /// A numeric leaf: a small number in place, a larger one tagged.
    fn numeric(&mut self, v: u32) {
        if v < 0x8000 {
            self.u16(v as u16);
        } else {
            self.u16(LF_ULONG);
            self.u32(v);
        }
    }

    /// Start a subsection; returns where its length goes.
    fn begin_subsection(&mut self, kind: u32) -> usize {
        self.u32(kind);
        self.u32(0);
        self.bytes.len()
    }

    /// Set the subsection's length and pad it to 4 bytes.
    fn end_subsection(&mut self, start: usize) {
        let len = (self.bytes.len() - start) as u32;
        self.bytes[start - 4..start].copy_from_slice(&len.to_le_bytes());
        while !self.bytes.len().is_multiple_of(4) {
            self.u8(0);
        }
    }

    /// A symbol record, padded to 4 bytes with zeros. Returns where its
    /// kind field is: offsets in the body are relative to it.
    fn record(&mut self, kind: u16, body: impl FnOnce(&mut Writer)) -> u32 {
        let mut w = Writer::default();
        w.u16(kind);
        body(&mut w);
        while !(w.bytes.len() + 2).is_multiple_of(4) {
            w.u8(0);
        }
        self.u16(w.bytes.len() as u16);
        let base = self.bytes.len() as u32;
        self.bytes.extend_from_slice(&w.bytes);
        base
    }
}

/// The type records of `.debug$T`, numbered from 0x1000.
struct Types<'p> {
    program: &'p Program,
    out: Writer,
    next: u32,
    map: HashMap<DbgTy, u32>,
    structs: HashMap<(LayoutId, u32), u32>,
    pointers: HashMap<u32, u32>,
    /// Classes referred to by forward references, defined at the end.
    pending: Vec<LayoutId>,
    defined: Vec<LayoutId>,
}

impl<'p> Types<'p> {
    fn new(program: &'p Program) -> Types<'p> {
        let mut out = Writer::default();
        out.u32(CV_SIGNATURE_C13);
        Types {
            program,
            out,
            next: 0x1000,
            map: HashMap::new(),
            structs: HashMap::new(),
            pointers: HashMap::new(),
            pending: Vec::new(),
            defined: Vec::new(),
        }
    }

    /// Write a type record, padded with `LF_PAD` bytes; returns its index.
    fn record(&mut self, kind: u16, body: impl FnOnce(&mut Writer)) -> u32 {
        let mut w = Writer::default();
        w.u16(kind);
        body(&mut w);
        pad(&mut w, 2);
        self.out.u16(w.bytes.len() as u16);
        self.out.bytes.extend_from_slice(&w.bytes);
        self.next += 1;
        self.next - 1
    }

    /// The type of every function: no parameters described, no result.
    fn procedure(&mut self) -> u32 {
        let args = self.record(LF_ARGLIST, |w| w.u32(0));
        self.record(LF_PROCEDURE, |w| {
            w.u32(T_VOID);
            w.u8(0); // near C call
            w.u8(0);
            w.u16(0);
            w.u32(args);
        })
    }

    fn pointer(&mut self, to: u32) -> u32 {
        if let Some(&p) = self.pointers.get(&to) {
            return p;
        }
        // A 64-bit near pointer (CV_PTR_64), 8 bytes.
        let p = self.record(LF_POINTER, |w| {
            w.u32(to);
            w.u32(0x0C | (8 << 13));
        });
        self.pointers.insert(to, p);
        p
    }

    fn ty(&mut self, ty: DbgTy) -> u32 {
        if let Some(&t) = self.map.get(&ty) {
            return t;
        }
        let t = match ty {
            DbgTy::Bool => 0x0030,
            DbgTy::Char => 0x007B,
            DbgTy::Int { bits, signed } => match (bits, signed) {
                (8, true) => 0x0068,
                (8, false) => 0x0069,
                (16, true) => 0x0072,
                (16, false) => 0x0073,
                (32, true) => 0x0074,
                (32, false) => 0x0075,
                (_, true) => 0x0076,
                (_, false) => 0x0077,
            },
            DbgTy::Float { bits: 32 } => 0x0040,
            DbgTy::Float { .. } => 0x0041,
            DbgTy::Bytes | DbgTy::List(_) => T_64PUCHAR,
            DbgTy::String => self.structure(dovy_mir::STRING, 0),
            DbgTy::Value(l) => self.structure(l, 0),
            DbgTy::Class(l) => {
                // Classes may refer to themselves: point at a forward
                // reference, and define the structure at the end.
                let name = self.program.layout(l).name.clone();
                let fwd = self.record(LF_STRUCTURE, |w| {
                    w.u16(0);
                    w.u16(PROP_FWDREF);
                    w.u32(0);
                    w.u32(0);
                    w.u32(0);
                    w.numeric(0);
                    w.cstr(&name);
                });
                if !self.pending.contains(&l) {
                    self.pending.push(l);
                }
                self.pointer(fwd)
            }
            DbgTy::Tag(t) => {
                let tag = self.program.tags[t as usize].clone();
                let under = self.ty(DbgTy::Int { bits: 8 * tag.bytes, signed: false });
                let fields = self.record(LF_FIELDLIST, |w| {
                    for (i, v) in tag.variants.iter().enumerate() {
                        w.u16(LF_ENUMERATE);
                        w.u16(3); // public
                        w.numeric(tag.values.get(i).copied().unwrap_or(i as i64) as u32);
                        w.cstr(v);
                        pad(w, 2);
                    }
                });
                self.record(LF_ENUM, |w| {
                    w.u16(tag.variants.len() as u16);
                    w.u16(0);
                    w.u32(under);
                    w.u32(fields);
                    w.cstr(&tag.name);
                })
            }
        };
        self.map.insert(ty, t);
        t
    }

    /// A structure for a layout; class fields follow the object header.
    fn structure(&mut self, l: LayoutId, header: u32) -> u32 {
        if let Some(&t) = self.structs.get(&(l, header)) {
            return t;
        }
        let layout = self.program.layout(l).clone();
        let members: Vec<(String, u32, u32)> =
            layout.fields.iter().map(|f| (f.name.clone(), self.ty(f.ty), header + f.offset)).collect();
        // A record holds 64 KB at most: of a large array, a debugger shows
        // the elements that fit.
        let mut shown = 0u16;
        let fields = self.record(LF_FIELDLIST, |w| {
            for (name, ty, offset) in &members {
                if w.bytes.len() + name.len() > 0xF000 {
                    break;
                }
                shown += 1;
                w.u16(LF_MEMBER);
                w.u16(3); // public
                w.u32(*ty);
                w.numeric(*offset);
                w.cstr(name);
                pad(w, 2);
            }
        });
        let t = self.record(LF_STRUCTURE, |w| {
            w.u16(shown);
            w.u16(0);
            w.u32(fields);
            w.u32(0);
            w.u32(0);
            w.numeric(header + layout.size);
            w.cstr(&layout.name);
        });
        self.structs.insert((l, header), t);
        t
    }

    /// Define the classes that forward references name, and give the bytes.
    fn finish(mut self) -> Vec<u8> {
        while let Some(l) = self.pending.pop() {
            if !self.defined.contains(&l) {
                self.defined.push(l);
                self.structure(l, OBJECT_HEADER);
            }
        }
        self.out.bytes
    }
}

/// Pad a record to 4 bytes with `LF_PAD` bytes, counting `extra` bytes
/// written before `w` (its length field).
fn pad(w: &mut Writer, extra: usize) {
    loop {
        let rem = (w.bytes.len() + extra) % 4;
        if rem == 0 {
            break;
        }
        w.u8(0xF0 | (4 - rem) as u8);
    }
}
