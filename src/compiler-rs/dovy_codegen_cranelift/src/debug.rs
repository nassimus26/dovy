// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Debug information (chapter 20.1): DWARF for macOS and Linux, so `lldb`,
//! `gdb` and `dovy dap` see Dovy functions, lines, variables and types as
//! written in the source. Windows objects carry CodeView instead
//! (codeview.rs), from which the linker makes a PDB.
//!
//! Variables of the source live in stack slots in dev builds, so each one
//! has a single location for the whole function: an offset from the frame
//! pointer, which dev builds always keep.

use std::collections::{BTreeMap, HashMap};

use cranelift_codegen::Context;
use cranelift_codegen::isa::TargetIsa;
use cranelift_codegen::isa::unwind::UnwindInfo;
use cranelift_module::FuncId as ClFuncId;
use cranelift_object::ObjectProduct;
use cranelift_object::object::write::{Object, Relocation as ObjRelocation, SectionId as ObjSectionId, SymbolSection};
use cranelift_object::object::{BinaryFormat, RelocationEncoding, RelocationFlags, RelocationKind, SectionKind};
use dovy_mir::{Base, DbgTy, Function, LayoutId, Loc, LocalId, OBJECT_HEADER, Operand, Place, Program, Rvalue, Stmt};
use gimli::constants::*;
use gimli::write::{
    Address, AttributeValue, CommonInformationEntry, DwarfUnit, EndianVec, Expression, FileId, FrameTable, LineProgram,
    LineString, Range, RangeList, RelocateWriter, Relocation, RelocationTarget, Sections, UnitEntryId,
};
use gimli::{Encoding, Format, LineEncoding, Register, RunTimeEndian, SectionId};
use target_lexicon::{Architecture, Triple};

use crate::Error;

/// What debug information needs from one compiled function.
pub struct Compiled {
    /// Bytes of machine code.
    pub size: u32,
    /// Where each source position starts, by code offset; the first row is
    /// at offset 0.
    pub rows: Vec<(u32, Loc)>,
    /// Per variable of `Function::vars`: its offset from the frame pointer.
    pub var_offsets: Vec<Option<i32>>,
    /// Per call with a failure handler: the code offset it returns to, the
    /// handler's code offset, and how far below the frame pointer the
    /// stack pointer is there.
    pub handlers: Vec<(u32, u32, u32)>,
    unwind: Option<UnwindInfo>,
}

impl Compiled {
    pub fn new(ctx: &Context, isa: &dyn TargetIsa, func: &Function, locs: &[Loc]) -> Compiled {
        let code = ctx.compiled_code().expect("the function was compiled");
        let size = code.code_info().total_size;
        let mut rows: Vec<(u32, Loc)> = vec![(0, func.loc)];
        for s in code.buffer.get_srclocs_sorted() {
            if s.start >= s.end || !s.loc.is_abs() {
                continue;
            }
            let bits = s.loc.as_abs().bits();
            let Some(&loc) = (bits as usize).checked_sub(1).and_then(|i| locs.get(i)) else { continue };
            match rows.last_mut() {
                Some((_, last)) if *last == loc => {}
                Some((off, last)) if *off == s.start => *last = loc,
                _ => rows.push((s.start, loc)),
            }
        }
        let layout = code.buffer.frame_layout();
        let var_offsets = func
            .vars
            .iter()
            .map(|v| {
                let layout = layout?;
                let slot = layout.stackslots.values().find(|s| s.key.is_some_and(|k| k.bits() == v.local.0 as u64))?;
                Some(slot.offset as i32 - layout.frame_to_fp_offset as i32)
            })
            .collect();
        let unwind = code.create_unwind_info(isa).ok().flatten();
        let handlers = code
            .buffer
            .call_sites()
            .filter_map(|site| {
                let handler = site.exception_handlers.iter().find_map(|h| match h {
                    cranelift_codegen::MachExceptionHandler::Default(at) => Some(at.as_offset()),
                    _ => None,
                })?;
                Some((site.ret_addr, handler, site.frame_offset.expect("calls with handlers know their frame")))
            })
            .collect();
        Compiled { size, rows, var_offsets, handlers, unwind }
    }
}

/// A section being written, with the relocations it needs.
#[derive(Clone)]
struct Section {
    data: EndianVec<RunTimeEndian>,
    relocs: Vec<Relocation>,
}

impl Section {
    fn new() -> Section {
        Section { data: EndianVec::new(RunTimeEndian::Little), relocs: Vec::new() }
    }
}

impl RelocateWriter for Section {
    type Writer = EndianVec<RunTimeEndian>;

    fn writer(&self) -> &Self::Writer {
        &self.data
    }

    fn writer_mut(&mut self) -> &mut Self::Writer {
        &mut self.data
    }

    fn relocate(&mut self, relocation: Relocation) {
        self.relocs.push(relocation);
    }
}

/// Add DWARF sections (and `.eh_frame` on ELF) to the object. In
/// `Address::Symbol`, the symbol is the index of a program function.
pub fn emit(
    product: &mut ObjectProduct,
    program: &Program,
    funcs: &[ClFuncId],
    compiled: &[Option<Compiled>],
    triple: &Triple,
    cie: Option<CommonInformationEntry>,
) -> Result<(), Error> {
    let format = product.object.format();
    if format == BinaryFormat::Coff && !program.files.is_empty() {
        return crate::codeview::emit(product, program, funcs, compiled, triple);
    }
    if !matches!(format, BinaryFormat::Elf | BinaryFormat::MachO) || program.files.is_empty() {
        return Ok(());
    }
    let fp = match triple.architecture {
        Architecture::X86_64 => gimli::X86_64::RBP,
        Architecture::Aarch64(_) => gimli::AArch64::X29,
        _ => return Ok(()),
    };
    let dwarf = Dwarf::build(program, compiled, fp);
    let mut sections = Sections::new(Section::new());
    let mut dwarf = dwarf;
    dwarf.write(&mut sections).map_err(|e| Error(format!("writing debug information: {e}")))?;

    let macho = format == BinaryFormat::MachO;
    let mut written: Vec<(ObjSectionId, Section)> = Vec::new();
    let mut ids: HashMap<SectionId, ObjSectionId> = HashMap::new();
    sections.for_each(|id, section: &Section| -> Result<(), Error> {
        if section.data.slice().is_empty() {
            return Ok(());
        }
        let (segment, name) = if macho {
            (&b"__DWARF"[..], id.name().replacen('.', "__", 1).into_bytes())
        } else {
            (&b""[..], id.name().as_bytes().to_vec())
        };
        let sid = product.object.add_section(segment.to_vec(), name, SectionKind::Debug);
        let mut data = section.data.slice().to_vec();
        // Mach-O debug sections are never linked: an offset between them is
        // read as it is written here.
        for r in section.relocs.iter().filter(|r| macho && matches!(r.target, RelocationTarget::Section(_))) {
            let (at, size) = (r.offset, usize::from(r.size));
            data[at..at + size].copy_from_slice(&r.addend.to_le_bytes()[..size]);
        }
        product.object.set_section_data(sid, data, 1);
        ids.insert(id, sid);
        written.push((sid, section.clone()));
        Ok(())
    })?;

    // Unwind tables let debuggers step out of a function from any
    // instruction. On Mach-O the linker derives them from the frame
    // pointer chain.
    if format == BinaryFormat::Elf
        && let Some(mut cie) = cie
    {
        cie.fde_address_encoding = DW_EH_PE_pcrel | DW_EH_PE_sdata4;
        let mut table = FrameTable::default();
        let cie_id = table.add_cie(cie);
        for (i, c) in compiled.iter().enumerate().filter_map(|(i, c)| Some((i, c.as_ref()?))) {
            if let Some(UnwindInfo::SystemV(info)) = &c.unwind {
                table.add_fde(cie_id, info.to_fde(Address::Symbol { symbol: i, addend: 0 }));
            }
        }
        let mut eh = gimli::write::EhFrame(Section::new());
        table.write_eh_frame(&mut eh).map_err(|e| Error(format!("writing unwind information: {e}")))?;
        let sid = product.object.add_section(Vec::new(), b".eh_frame".to_vec(), SectionKind::ReadOnlyData);
        product.object.set_section_data(sid, eh.0.data.slice().to_vec(), 8);
        written.push((sid, eh.0));
    }

    for (sid, section) in &written {
        for r in &section.relocs {
            let (symbol, addend) = match r.target {
                RelocationTarget::Symbol(i) => {
                    let sym = product.function_symbol(funcs[i]);
                    let s = product.object.symbol(sym);
                    // Against the section, at the function's offset: Mach-O
                    // debuggers read the addresses of the object file as
                    // they are written there.
                    let SymbolSection::Section(text) = s.section else { continue };
                    let value = s.value as i64;
                    (product.object.section_symbol(text), r.addend + value)
                }
                // Written above.
                RelocationTarget::Section(_) if macho => continue,
                RelocationTarget::Section(id) => {
                    let Some(&target) = ids.get(&id) else { continue };
                    (product.object.section_symbol(target), r.addend)
                }
            };
            let relative = r.eh_pe.is_some_and(|pe| pe.application() == DW_EH_PE_pcrel);
            let kind = if relative { RelocationKind::Relative } else { RelocationKind::Absolute };
            add_relocation(&mut product.object, *sid, r.offset as u64, symbol, addend, kind, r.size)?;
        }
    }
    Ok(())
}

fn add_relocation(
    object: &mut Object<'static>,
    section: ObjSectionId,
    offset: u64,
    symbol: cranelift_object::object::write::SymbolId,
    addend: i64,
    kind: RelocationKind,
    size: u8,
) -> Result<(), Error> {
    let flags = RelocationFlags::Generic { kind, encoding: RelocationEncoding::Generic, size: size * 8 };
    object
        .add_relocation(section, ObjRelocation { offset, symbol, addend, flags })
        .map_err(|e| Error(format!("relocating debug information: {e}")))
}

/// The file that the code of `func` is in, and the line it starts after:
/// the function's own, but for code that an annotation made, which the
/// debugger shows in the generated file.
fn code_file(func: &Function) -> (u32, u32) {
    // Per file: how many statements, and the first line.
    let mut lines: BTreeMap<u32, (usize, u32)> = BTreeMap::new();
    for s in func.blocks.iter().flat_map(|b| &b.stmts).filter(|s| s.loc.line != 0) {
        let (n, first) = lines.entry(s.loc.file).or_insert((0, s.loc.line));
        (*n, *first) = (*n + 1, s.loc.line.min(*first));
    }
    let own = func.loc.file;
    let Some((&file, &(_, first))) = lines.iter().max_by_key(|(f, (n, _))| (*n, **f == own)) else {
        return (own, func.loc.line);
    };
    (file, if file == own && func.loc.line <= first { func.loc.line } else { first - 1 })
}

/// Per variable of `func`: the first line of its `file`, after `start`,
/// that writes it. None for a parameter, and where no such line is known.
fn declared_lines(func: &Function, file: u32, start: u32) -> Vec<Option<u32>> {
    let mut first: HashMap<LocalId, Option<u32>> =
        func.vars.iter().filter(|v| !v.param && !v.by_ref).map(|v| (v.local, None)).collect();
    // Those emptied on the first line of generated code, which has no line
    // for the function itself: another line gives them their value.
    let mut emptied: Vec<LocalId> = Vec::new();
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        // A call may also fill in a variable through its address.
        let address = |o: &Operand| if let Operand::Addr(p) = o { Some(*p) } else { None };
        let written: Vec<Place> = match &s.kind {
            Stmt::Assign(dst, Rvalue::Use(o)) => [Some(*dst), address(o)].into_iter().flatten().collect(),
            Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => vec![*dst],
            Stmt::Call { dest, args, .. } => dest.iter().copied().chain(args.iter().filter_map(address)).collect(),
        };
        // Code of another file, as a quote's, has lines of its own: the
        // variable then shows everywhere. Where the function starts, its
        // variables are only emptied.
        let at = if s.loc.file == file { s.loc.line } else { 0 };
        let on_entry = s.loc.file == func.loc.file && s.loc.line == func.loc.line;
        if s.loc.line == 0 || on_entry || at != 0 && at <= start {
            continue;
        }
        for place in written {
            if let Base::Local(l) = place.base
                && let Some(line) = first.get_mut(&l)
            {
                if at == start + 1 && start != func.loc.line {
                    emptied.push(l);
                    continue;
                }
                *line = Some(line.map_or(at, |l| l.min(at)));
            }
        }
    }
    let line = |l: LocalId| first.get(&l).copied().flatten().or(emptied.contains(&l).then_some(start + 1));
    func.vars.iter().map(|v| line(v.local).filter(|l| *l > 0)).collect()
}

/// The code of `func` where a variable declared on `line` has its value:
/// that of the lines after it, or from that line on when it is the last.
fn visible(file: u32, c: &Compiled, line: u32, symbol: usize) -> Vec<Range> {
    let here = |l: &Loc| l.file == file;
    let last = !c.rows.iter().any(|(_, l)| here(l) && l.line > line);
    let shows = |l: &Loc| !here(l) || l.line > line || last && l.line == line;
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for (i, (from, loc)) in c.rows.iter().enumerate() {
        let to = c.rows.get(i + 1).map_or(c.size, |r| r.0);
        if !shows(loc) || to <= *from {
            continue;
        }
        match ranges.last_mut() {
            Some(r) if r.1 == *from => r.1 = to,
            _ => ranges.push((*from, to)),
        }
    }
    let at = |offset: u32| Address::Symbol { symbol, addend: i64::from(offset) };
    ranges.into_iter().map(|(from, to)| Range::StartLength { begin: at(from), length: u64::from(to - from) }).collect()
}

/// Builds the compilation unit of the program.
struct Dwarf<'p> {
    unit: DwarfUnit,
    program: &'p Program,
    types: HashMap<DbgTy, UnitEntryId>,
    structs: HashMap<LayoutId, UnitEntryId>,
}

impl<'p> Dwarf<'p> {
    fn build(program: &'p Program, compiled: &[Option<Compiled>], fp: Register) -> DwarfUnit {
        let encoding = Encoding { format: Format::Dwarf32, version: 4, address_size: 8 };
        let main = std::path::Path::new(&program.files[0].path);
        let comp_dir = main.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let name = |s: &str| LineString::String(s.as_bytes().to_vec());
        let mut line = LineProgram::new(
            encoding,
            LineEncoding::default(),
            name(&comp_dir),
            None,
            name(&program.files[0].path),
            None,
        );
        let files: Vec<FileId> = program
            .files
            .iter()
            .map(|f| {
                let p = std::path::Path::new(&f.path);
                // A file without a directory, such as the prelude, is placed
                // in the directory of the main file.
                let dir = p.parent().map(|d| d.display().to_string()).filter(|d| !d.is_empty());
                let dir = dir.unwrap_or_else(|| if comp_dir.is_empty() { ".".into() } else { comp_dir.clone() });
                let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.path.clone());
                let dir = line.add_directory(name(&dir));
                line.add_file(name(&file), dir, None)
            })
            .collect();

        let mut unit = DwarfUnit::new(encoding);
        let mut ranges = Vec::new();
        for (i, c) in compiled.iter().enumerate().filter_map(|(i, c)| Some((i, c.as_ref()?))) {
            let begin = Address::Symbol { symbol: i, addend: 0 };
            ranges.push(Range::StartLength { begin, length: c.size as u64 });
            line.begin_sequence(Some(begin));
            for (k, (offset, loc)) in c.rows.iter().enumerate() {
                let row = line.row();
                row.address_offset = *offset as u64;
                row.file = files[loc.file as usize];
                row.line = loc.line as u64;
                row.column = loc.col as u64;
                row.is_statement = true;
                // The first row covers the prologue and the parameters
                // being stored; a breakpoint on the function stops after it.
                row.prologue_end = k == 1;
                line.generate_row();
            }
            line.end_sequence(c.size as u64);
        }
        unit.unit.line_program = line;
        let range_list = unit.unit.ranges.add(RangeList(ranges));

        let root = unit.unit.root();
        let cu = unit.unit.get_mut(root);
        let producer = format!("dovy {}", env!("CARGO_PKG_VERSION"));
        cu.set(DW_AT_producer, AttributeValue::String(producer.into_bytes()));
        // No language code is registered for Dovy yet; debuggers treat C
        // as plain data and names, which is what is described here.
        cu.set(DW_AT_language, AttributeValue::Language(DW_LANG_C11));
        cu.set(DW_AT_name, AttributeValue::String(program.files[0].path.clone().into_bytes()));
        cu.set(DW_AT_comp_dir, AttributeValue::String(comp_dir.into_bytes()));
        cu.set(DW_AT_low_pc, AttributeValue::Address(Address::Constant(0)));
        cu.set(DW_AT_ranges, AttributeValue::RangeListRef(range_list));
        cu.set(DW_AT_stmt_list, AttributeValue::LineProgramRef);

        let mut d = Dwarf { unit, program, types: HashMap::new(), structs: HashMap::new() };
        for (i, (func, c)) in
            program.functions.iter().zip(compiled).enumerate().filter_map(|(i, (f, c))| Some((i, (f, c.as_ref()?))))
        {
            d.function(root, i, func, c, &files, fp);
        }
        d.unit
    }

    fn function(
        &mut self,
        root: UnitEntryId,
        index: usize,
        func: &Function,
        c: &Compiled,
        files: &[FileId],
        fp: Register,
    ) {
        let sp = self.unit.unit.add(root, DW_TAG_subprogram);
        let e = self.unit.unit.get_mut(sp);
        e.set(DW_AT_name, AttributeValue::String(func.name.clone().into_bytes()));
        e.set(DW_AT_external, AttributeValue::Flag(true));
        e.set(DW_AT_low_pc, AttributeValue::Address(Address::Symbol { symbol: index, addend: 0 }));
        e.set(DW_AT_high_pc, AttributeValue::Udata(c.size as u64));
        let mut base = Expression::new();
        base.op_breg(fp, 0);
        e.set(DW_AT_frame_base, AttributeValue::Exprloc(base));
        if func.loc.line != 0 {
            e.set(DW_AT_decl_file, AttributeValue::FileIndex(Some(files[func.loc.file as usize])));
            e.set(DW_AT_decl_line, AttributeValue::Udata(func.loc.line as u64));
        }
        // A variable shows from the line after its declaration on: before
        // that its place in the frame holds whatever was there. Each
        // declaring line has a block, inside the one of the line before.
        let (file, start) = code_file(func);
        let declared = declared_lines(func, file, start);
        let mut blocks: BTreeMap<u32, UnitEntryId> = declared.iter().flatten().map(|l| (*l, sp)).collect();
        let mut parent = sp;
        for (line, block) in &mut blocks {
            let ranges = visible(file, c, *line, index);
            if !ranges.is_empty() {
                let list = self.unit.unit.ranges.add(RangeList(ranges));
                parent = self.unit.unit.add(parent, DW_TAG_lexical_block);
                self.unit.unit.get_mut(parent).set(DW_AT_ranges, AttributeValue::RangeListRef(list));
            }
            *block = parent;
        }
        for ((var, offset), line) in func.vars.iter().zip(&c.var_offsets).zip(&declared) {
            let Some(offset) = offset else { continue };
            let ty = self.ty(var.ty);
            let tag = if var.param { DW_TAG_formal_parameter } else { DW_TAG_variable };
            let v = self.unit.unit.add(line.map_or(sp, |l| blocks[&l]), tag);
            let e = self.unit.unit.get_mut(v);
            e.set(DW_AT_name, AttributeValue::String(var.name.clone().into_bytes()));
            e.set(DW_AT_type, AttributeValue::UnitRef(ty));
            let mut loc = Expression::new();
            loc.op_fbreg(*offset as i64);
            if var.by_ref {
                loc.op_deref();
            }
            e.set(DW_AT_location, AttributeValue::Exprloc(loc));
        }
    }

    fn base(&mut self, name: &str, encoding: DwAte, size: u8) -> UnitEntryId {
        let root = self.unit.unit.root();
        let id = self.unit.unit.add(root, DW_TAG_base_type);
        let e = self.unit.unit.get_mut(id);
        e.set(DW_AT_name, AttributeValue::String(name.as_bytes().to_vec()));
        e.set(DW_AT_encoding, AttributeValue::Encoding(encoding));
        e.set(DW_AT_byte_size, AttributeValue::Data1(size));
        // Debuggers with a C type system show base types under their C
        // names; a typedef keeps the Dovy name visible.
        let named = self.unit.unit.add(root, DW_TAG_typedef);
        let e = self.unit.unit.get_mut(named);
        e.set(DW_AT_name, AttributeValue::String(name.as_bytes().to_vec()));
        e.set(DW_AT_type, AttributeValue::UnitRef(id));
        named
    }

    fn pointer(&mut self, to: UnitEntryId) -> UnitEntryId {
        let root = self.unit.unit.root();
        let id = self.unit.unit.add(root, DW_TAG_pointer_type);
        let e = self.unit.unit.get_mut(id);
        e.set(DW_AT_type, AttributeValue::UnitRef(to));
        e.set(DW_AT_byte_size, AttributeValue::Data1(self.program.ptr_bytes as u8));
        id
    }

    fn ty(&mut self, ty: DbgTy) -> UnitEntryId {
        if let Some(&id) = self.types.get(&ty) {
            return id;
        }
        let id = match ty {
            DbgTy::Bool => self.base("Bool", DW_ATE_boolean, 1),
            DbgTy::Char => self.base("Char", DW_ATE_UTF, 4),
            DbgTy::Int { bits, signed } => {
                let name = match (bits, signed) {
                    (64, true) => "Int".to_string(),
                    (b, true) => format!("i{b}"),
                    (b, false) => format!("u{b}"),
                };
                let enc = if signed { DW_ATE_signed } else { DW_ATE_unsigned };
                self.base(&name, enc, bits / 8)
            }
            DbgTy::Float { bits } => self.base(if bits == 64 { "Float" } else { "f32" }, DW_ATE_float, bits / 8),
            DbgTy::Bytes => {
                let byte = self.ty(DbgTy::Int { bits: 8, signed: false });
                self.pointer(byte)
            }
            // The address of the list's block, as a pointer to what its
            // elements are: `dovy dap` knows where they are in the block.
            DbgTy::List(l) => {
                let list = self.program.lists[l as usize].clone();
                let root = self.unit.unit.root();
                let id = self.unit.unit.add(root, DW_TAG_structure_type);
                // A list may hold what holds such a list.
                self.types.insert(ty, id);
                let e = self.unit.unit.get_mut(id);
                e.set(DW_AT_name, AttributeValue::String(list.name.into_bytes()));
                e.set(DW_AT_byte_size, AttributeValue::Udata(u64::from(self.program.ptr_bytes)));
                let elem = self.ty(list.elem.unwrap_or(DbgTy::Bytes));
                let block = self.pointer(elem);
                let m = self.unit.unit.add(id, DW_TAG_member);
                let e = self.unit.unit.get_mut(m);
                e.set(DW_AT_name, AttributeValue::String(b"block".to_vec()));
                e.set(DW_AT_type, AttributeValue::UnitRef(block));
                e.set(DW_AT_data_member_location, AttributeValue::Udata(0));
                id
            }
            DbgTy::String => self.structure(dovy_mir::STRING, 0),
            DbgTy::Value(l) => self.structure(l, 0),
            DbgTy::Class(l) => {
                let s = self.structure(l, OBJECT_HEADER);
                self.pointer(s)
            }
            DbgTy::Tag(t) => {
                let tag = self.program.tags[t as usize].clone();
                let root = self.unit.unit.root();
                let id = self.unit.unit.add(root, DW_TAG_enumeration_type);
                let e = self.unit.unit.get_mut(id);
                e.set(DW_AT_name, AttributeValue::String(tag.name.into_bytes()));
                e.set(DW_AT_byte_size, AttributeValue::Udata(tag.bytes as u64));
                let under = self.ty(DbgTy::Int { bits: 8 * tag.bytes, signed: false });
                self.unit.unit.get_mut(id).set(DW_AT_type, AttributeValue::UnitRef(under));
                for (i, v) in tag.variants.iter().enumerate() {
                    let c = self.unit.unit.add(id, DW_TAG_enumerator);
                    let e = self.unit.unit.get_mut(c);
                    e.set(DW_AT_name, AttributeValue::String(v.clone().into_bytes()));
                    let value = tag.values.get(i).copied().unwrap_or(i as i64);
                    e.set(DW_AT_const_value, AttributeValue::Sdata(value));
                }
                id
            }
        };
        self.types.insert(ty, id);
        id
    }

    /// A structure for a layout; class fields follow the object header.
    fn structure(&mut self, l: LayoutId, header: u32) -> UnitEntryId {
        if let Some(&id) = self.structs.get(&l) {
            return id;
        }
        let layout = self.program.layout(l).clone();
        let root = self.unit.unit.root();
        let id = self.unit.unit.add(root, DW_TAG_structure_type);
        self.structs.insert(l, id);
        let e = self.unit.unit.get_mut(id);
        e.set(DW_AT_name, AttributeValue::String(layout.name.clone().into_bytes()));
        e.set(DW_AT_byte_size, AttributeValue::Udata((header + layout.size) as u64));
        for f in &layout.fields {
            let ty = self.ty(f.ty);
            let m = self.unit.unit.add(id, DW_TAG_member);
            let e = self.unit.unit.get_mut(m);
            e.set(DW_AT_name, AttributeValue::String(f.name.clone().into_bytes()));
            e.set(DW_AT_type, AttributeValue::UnitRef(ty));
            e.set(DW_AT_data_member_location, AttributeValue::Udata((header + f.offset) as u64));
        }
        if !layout.variants.is_empty() {
            self.variant_part(id, &layout);
        }
        id
    }

    /// The variants of an enum, as DWARF 4 describes a tagged union: the
    /// tag member is the discriminant, and each variant holds one member,
    /// a structure with the variant's fields at their offsets in the enum
    /// (the form debuggers recognize for such unions).
    fn variant_part(&mut self, id: UnitEntryId, layout: &dovy_mir::Layout) {
        // The tag stays a plain member: LLDB shows it as the variant's name
        // and skips the variant part, which GDB uses to show the fields.
        let tag = self.unit.unit.get(id).children().next().copied().expect("the tag member comes first");
        let part = self.unit.unit.add(id, DW_TAG_variant_part);
        self.unit.unit.get_mut(part).set(DW_AT_discr, AttributeValue::UnitRef(tag));
        let root = self.unit.unit.root();
        for (i, (name, fields)) in layout.variants.iter().enumerate() {
            let st = self.unit.unit.add(root, DW_TAG_structure_type);
            let e = self.unit.unit.get_mut(st);
            // By this name `dovy dap` finds the fields of the variant.
            e.set(DW_AT_name, AttributeValue::String(format!("{}.{name}", layout.name).into_bytes()));
            e.set(DW_AT_byte_size, AttributeValue::Udata(layout.size as u64));
            for f in fields {
                let ty = self.ty(f.ty);
                let m = self.unit.unit.add(st, DW_TAG_member);
                let e = self.unit.unit.get_mut(m);
                e.set(DW_AT_name, AttributeValue::String(f.name.clone().into_bytes()));
                e.set(DW_AT_type, AttributeValue::UnitRef(ty));
                e.set(DW_AT_data_member_location, AttributeValue::Udata(f.offset as u64));
            }
            let v = self.unit.unit.add(part, DW_TAG_variant);
            self.unit.unit.get_mut(v).set(DW_AT_discr_value, AttributeValue::Udata(i as u64));
            let m = self.unit.unit.add(v, DW_TAG_member);
            let e = self.unit.unit.get_mut(m);
            e.set(DW_AT_name, AttributeValue::String(name.clone().into_bytes()));
            e.set(DW_AT_type, AttributeValue::UnitRef(st));
            e.set(DW_AT_data_member_location, AttributeValue::Udata(0));
        }
    }
}
