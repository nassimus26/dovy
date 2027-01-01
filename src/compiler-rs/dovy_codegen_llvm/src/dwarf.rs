// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the trace table needs from LLVM's debug information: for each
//! function LLVM wrote, from which address on its code comes from which
//! source line, and of which function LLVM inlined there, called from
//! where. LLVM records both in the DWARF of the object it writes: the
//! line table, and a `DW_TAG_inlined_subroutine` for each inlined call.
//! Reading them back gives stack traces of release builds the frames the
//! source has, as dev builds show them.

use std::collections::HashMap;
use std::rc::Rc;

use dovy_codegen::Error;
use dovy_mir::Program;
use object::{Object, ObjectSection, ObjectSymbol};

/// A function of the object: its symbol, size, and rows.
pub(crate) struct Code {
    pub symbol: String,
    pub size: u64,
    /// Its section, by the object's index, and where it starts there.
    pub section: usize,
    pub start: u64,
    /// Offset in the function, file (an index into `Program::files`),
    /// line, and inlined frame (1 for the first of [`Info::inlined`], 0
    /// for none).
    pub rows: Vec<(u32, u32, u32, u32)>,
}

/// A function LLVM inlined, at one place.
pub(crate) struct Inlined {
    /// The MIR function it is, if known.
    pub function: Option<usize>,
    /// Where its caller called it.
    pub file: u32,
    pub line: u32,
    /// Its caller's inlined frame (1-based), or 0 for the function the code
    /// is part of.
    pub parent: u32,
}

pub(crate) struct Info {
    pub codes: Vec<Code>,
    pub inlined: Vec<Inlined>,
}

/// The relocations of a section of debug information, and for each
/// address among them what tells its section apart ([`apart`]).
#[derive(Debug, Clone, Default)]
struct Relocs(Rc<object::read::RelocationMap>, Rc<HashMap<u64, u64>>);

impl gimli::read::Relocate<usize> for Relocs {
    fn relocate_address(&self, offset: usize, value: u64) -> gimli::Result<u64> {
        let section = self.1.get(&(offset as u64)).copied().unwrap_or(0);
        Ok(self.0.relocate(offset as u64, value).wrapping_add(section))
    }

    fn relocate_offset(&self, offset: usize, value: usize) -> gimli::Result<usize> {
        Ok(self.0.relocate(offset as u64, value as u64) as usize)
    }
}

type R<'a> = gimli::RelocateReader<gimli::EndianSlice<'a, gimli::RunTimeEndian>, Relocs>;

fn err(e: impl std::fmt::Display) -> Error {
    Error(format!("reading LLVM's debug information: {e}"))
}

/// In an ELF object every section starts at address 0, and LLVM puts the
/// functions it finds cold (one that never returns) in a section of their
/// own: an address of the debug information then says where in its section
/// the code is, and the same address names code of two functions. This is
/// added to the addresses of a section of code, in the debug information
/// and in the symbols alike, to keep them apart; nothing for the other
/// formats, whose sections have addresses of their own.
fn apart(file: &object::File<'_>, section: Option<object::SectionIndex>) -> u64 {
    let code = |i| file.section_by_index(i).is_ok_and(|s| s.kind() == object::SectionKind::Text);
    match section {
        Some(i) if file.format() == object::BinaryFormat::Elf && code(i) => (i.0 as u64) << 40,
        _ => 0,
    }
}

/// An inlined call: where its code is, how deep, and its frame.
struct Range {
    begin: u64,
    end: u64,
    depth: u32,
    frame: u32,
}

/// Read the functions, rows and inlined frames of an object file.
pub(crate) fn read(program: &Program, bytes: &[u8]) -> Result<Info, Error> {
    let file = object::File::parse(bytes).map_err(err)?;
    let macho = file.format() == object::BinaryFormat::MachO;
    // Neither Mach-O nor COFF symbols have a size.
    let sizeless = macho || file.format() == object::BinaryFormat::Coff;
    let endian = if file.is_little_endian() { gimli::RunTimeEndian::Little } else { gimli::RunTimeEndian::Big };
    // The sections' bytes, which the readers borrow.
    let mut kept: HashMap<gimli::SectionId, (Vec<u8>, Relocs)> = HashMap::new();
    for id in [
        gimli::SectionId::DebugAbbrev,
        gimli::SectionId::DebugAddr,
        gimli::SectionId::DebugInfo,
        gimli::SectionId::DebugLine,
        gimli::SectionId::DebugLineStr,
        gimli::SectionId::DebugRanges,
        gimli::SectionId::DebugRngLists,
        gimli::SectionId::DebugStr,
        gimli::SectionId::DebugStrOffsets,
    ] {
        if let Some(s) = file.section_by_name(id.name()) {
            let data = s.uncompressed_data().map_err(err)?.into_owned();
            let sections: HashMap<u64, u64> = s
                .relocations()
                .filter_map(|(offset, r)| match r.target() {
                    object::RelocationTarget::Symbol(i) => {
                        Some((offset, apart(&file, file.symbol_by_index(i).ok()?.section_index())))
                    }
                    _ => None,
                })
                .collect();
            let relocs = Relocs(Rc::new(s.relocation_map().unwrap_or_default()), Rc::new(sections));
            kept.insert(id, (data, relocs));
        }
    }
    let empty: &[u8] = &[];
    let load = |id: gimli::SectionId| -> Result<R<'_>, gimli::Error> {
        Ok(match kept.get(&id) {
            Some((data, relocs)) => gimli::RelocateReader::new(gimli::EndianSlice::new(data, endian), relocs.clone()),
            None => gimli::RelocateReader::new(gimli::EndianSlice::new(empty, endian), Relocs::default()),
        })
    };
    let dwarf = gimli::Dwarf::load(load).map_err(err)?;

    let by_symbol: HashMap<&str, usize> =
        program.functions.iter().enumerate().map(|(i, f)| (f.symbol.as_str(), i)).collect();
    // The assembler takes a path apart and `/` joins it again, so on
    // Windows the separator may differ.
    let key = crate::residue::path_key;
    let keys: Vec<String> =
        program.files.iter().map(|f| key(if f.path.is_empty() { &f.display } else { &f.path })).collect();
    let file_index = |path: &str| -> Option<u32> {
        let path = key(path);
        keys.iter().position(|k| *k == path).map(|i| i as u32)
    };

    // Line rows: address, file, line.
    let mut lines: Vec<(u64, u32, u32)> = Vec::new();
    let mut inlined: Vec<Inlined> = Vec::new();
    let mut ranges: Vec<Range> = Vec::new();
    let mut units = dwarf.units();
    while let Some(header) = units.next().map_err(err)? {
        let unit = dwarf.unit(header).map_err(err)?;
        let unit = unit.unit_ref(&dwarf);
        // The program's file indices of the line program's files.
        let mut files: Vec<u32> = Vec::new();
        if let Some(program_lines) = unit.line_program.clone() {
            let header = program_lines.header().clone();
            let count = header.file_names().len() as u64 + 1;
            for i in 0..count {
                let path = header.file(i).map(|f| {
                    let name = unit
                        .attr_string(f.path_name())
                        .map(|r| String::from_utf8_lossy(r.inner().slice()).into_owned())
                        .unwrap_or_default();
                    let dir = f
                        .directory(&header)
                        .and_then(|d| unit.attr_string(d).ok())
                        .map(|r| String::from_utf8_lossy(r.inner().slice()).into_owned())
                        .unwrap_or_default();
                    // A generated file of a project has a path of its own
                    // (`<test runner>` in the project's directory); the
                    // prelude and other generated code have a name only.
                    let whole =
                        if name.starts_with('/') || dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
                    file_index(&whole).or_else(|| file_index(&name)).unwrap_or(0)
                });
                files.push(path.unwrap_or(0));
            }
            let mut rows = program_lines.rows();
            while let Some((_, row)) = rows.next_row().map_err(err)? {
                if row.end_sequence() {
                    continue;
                }
                let Some(line) = row.line() else { continue };
                let file = files.get(row.file_index() as usize).copied().unwrap_or(0);
                lines.push((row.address(), file, line.get() as u32));
            }
        }
        // The inlined calls, depth first.
        // Each open entry's tree depth, with its inlined frame and how
        // deeply inlined that is.
        let mut cursor = unit.entries();
        let mut open: Vec<(isize, u32, u32)> = Vec::new();
        while let Some(entry) = cursor.next_dfs().map_err(err)? {
            let at = entry.depth();
            while open.last().is_some_and(|o| o.0 >= at) {
                open.pop();
            }
            let (depth, parent) = open.last().map_or((0, 0), |o| (o.2, o.1));
            let mut frame = parent;
            let mut next_depth = depth;
            if entry.tag() == gimli::DW_TAG_inlined_subroutine {
                let function = entry
                    .attr_value(gimli::DW_AT_abstract_origin)
                    .and_then(|v| match v {
                        gimli::AttributeValue::UnitRef(off) => unit.entry(off).ok(),
                        _ => None,
                    })
                    .and_then(|origin| {
                        let name = |at| {
                            origin
                                .attr_value(at)
                                .and_then(|v| unit.attr_string(v).ok())
                                .map(|r| String::from_utf8_lossy(r.inner().slice()).into_owned())
                        };
                        let linkage = name(gimli::DW_AT_linkage_name);
                        let plain = name(gimli::DW_AT_name);
                        linkage
                            .as_deref()
                            .and_then(|l| by_symbol.get(l).copied())
                            .or_else(|| plain.as_deref().and_then(|n| by_symbol.get(n).copied()))
                            .or_else(|| plain.and_then(|n| program.functions.iter().position(|f| f.name == n)))
                    });
                let call_file = match entry.attr_value(gimli::DW_AT_call_file) {
                    Some(gimli::AttributeValue::FileIndex(i)) | Some(gimli::AttributeValue::Udata(i)) => {
                        files.get(i as usize).copied().unwrap_or(0)
                    }
                    _ => 0,
                };
                let call_line = match entry.attr_value(gimli::DW_AT_call_line) {
                    Some(gimli::AttributeValue::Udata(l)) => l as u32,
                    Some(v) => v.udata_value().unwrap_or(0) as u32,
                    None => 0,
                };
                inlined.push(Inlined { function, file: call_file, line: call_line, parent });
                frame = inlined.len() as u32;
                next_depth = depth + 1;
                let mut rs = unit.die_ranges(entry).map_err(err)?;
                while let Some(r) = rs.next().map_err(err)? {
                    ranges.push(Range { begin: r.begin, end: r.end, depth: next_depth, frame });
                }
            }
            open.push((at, frame, next_depth));
        }
    }
    lines.sort_by_key(|l| l.0);

    // The functions, with their rows. Mach-O and COFF symbols have no
    // size: a function ends where the next one of its section starts. Assembler
    // temporaries (`ltmp0`, which recent Apple assemblers put at the start
    // of each section, and other `l`/`L` labels) are not functions and do
    // not end one.
    let temporary = |n: &str| macho && (n.starts_with('l') || n.starts_with('L'));
    let starts: Vec<(Option<object::SectionIndex>, u64)> = file
        .symbols()
        .filter(|s| s.is_definition() && s.name().is_ok_and(|n| !temporary(n)))
        .map(|s| (s.section_index(), s.address()))
        .collect();
    let size_of = |s: &object::Symbol<'_, '_>| -> u64 {
        if !sizeless || s.size() != 0 {
            return s.size();
        }
        let section = s.section_index();
        let next =
            starts.iter().filter(|(i, a)| *i == section && *a > s.address()).map(|(_, a)| *a).min().or_else(|| {
                let sec = file.section_by_index(section?).ok()?;
                Some(sec.address() + sec.size())
            });
        next.map_or(0, |n| n - s.address())
    };
    let mut codes = Vec::new();
    for s in file.symbols() {
        if s.kind() != object::SymbolKind::Text || !s.is_definition() {
            continue;
        }
        let Ok(name) = s.name() else { continue };
        if temporary(name) {
            continue;
        }
        let size = size_of(&s);
        if size == 0 {
            continue;
        }
        let name = if macho { name.strip_prefix('_').unwrap_or(name) } else { name };
        let start = s.address() + apart(&file, s.section_index());
        let end = start + size;
        // Where the row or the inlined frame changes.
        let mut points: Vec<u64> = lines.iter().map(|l| l.0).filter(|a| *a >= start && *a < end).collect();
        for r in &ranges {
            for a in [r.begin, r.end] {
                if a >= start && a < end {
                    points.push(a);
                }
            }
        }
        points.push(start);
        points.sort_unstable();
        points.dedup();
        let mut rows: Vec<(u32, u32, u32, u32)> = Vec::new();
        for a in points {
            let i = lines.partition_point(|l| l.0 <= a);
            let Some(&(at, file, line)) = i.checked_sub(1).map(|i| &lines[i]) else { continue };
            if at < start {
                continue;
            }
            let frame =
                ranges.iter().filter(|r| r.begin <= a && a < r.end).max_by_key(|r| r.depth).map_or(0, |r| r.frame);
            let row = ((a - start) as u32, file, line, frame);
            if rows.last().is_none_or(|l| (l.1, l.2, l.3) != (row.1, row.2, row.3)) {
                rows.push(row);
            }
        }
        let section = s.section_index().map_or(0, |i| i.0);
        codes.push(Code { symbol: name.to_string(), size, section, start, rows });
    }
    Ok(Info { codes, inlined })
}
